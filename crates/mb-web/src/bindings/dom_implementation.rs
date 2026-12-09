//! `DOMImplementation` und `XMLDocument` (DOM Standard, Abschnitte 4.5
//! und 4.5.1):
//!
//! ```webidl
//! [Exposed=Window]
//! interface DOMImplementation {
//!   [NewObject] DocumentType createDocumentType(DOMString name, DOMString publicId, DOMString systemId);
//!   [NewObject] XMLDocument createDocument(DOMString? namespace, [LegacyNullToEmptyString] DOMString qualifiedName, optional DocumentType? doctype = null);
//!   [NewObject] Document createHTMLDocument(optional DOMString title);
//!
//!   boolean hasFeature(); // useless; always returns true
//! };
//!
//! [Exposed=Window]
//! interface XMLDocument : Document {};
//! ```
//!
//! `document.implementation` ist für jedes Dokument immer dasselbe Objekt
//! ([`super::associated`]); seine Methoden legen neue Dokumente im
//! Speicher der Seite an (`documents.rs` in mb-dom). Die haben keinen
//! Browsing-Kontext: Ihre Skripte laufen nicht, `defaultView` und
//! `location` sind *null*.

#![forbid(unsafe_code)]

use mb_base::DomString;
use mb_dom::{ContentType, Doctype, NameContext, NodeKind, validate_and_extract};
use mb_js::agent::{Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::heap::{Local, Scope};
use mb_js::platform::{Interface, illegal_constructor, throw_type_error};

use super::associated::{Associated, associated, this_associated};
use super::document::{DOCUMENT, intern_namespace};
use super::node::{
    charge_mutation, finish_mutation, nullable_node_argument, this_node, wrap_option,
};
use super::{
    boolean, entry, interface_object, require_arguments, throw_dom_error, to_dom_string,
    to_dom_string_null_empty, to_nullable_dom_string,
};

static OBJECT: Builtin = interface_object("DOMImplementation", 0, illegal_constructor);

static OPERATIONS: [Builtin; 4] = [
    entry("createDocumentType", 3, create_document_type),
    entry("createDocument", 2, create_document),
    entry("createHTMLDocument", 0, create_html_document),
    entry("hasFeature", 0, has_feature),
];

/// Die Schnittstelle `DOMImplementation`.
pub(crate) static DOM_IMPLEMENTATION: Interface = Interface {
    operations: &OPERATIONS,
    ..Interface::new("DOMImplementation", &OBJECT)
};

static XML_DOCUMENT_OBJECT: Builtin = interface_object("XMLDocument", 0, illegal_constructor);

/// Die Schnittstelle `XMLDocument`: ein `Document` ohne eigene Mitglieder.
pub(crate) static XML_DOCUMENT: Interface = Interface {
    parent: Some(&DOCUMENT),
    ..Interface::new("XMLDocument", &XML_DOCUMENT_OBJECT)
};

/// Der Getter `document.implementation` ([SameObject]).
pub(crate) static IMPLEMENTATION_GETTER: Builtin =
    entry("get implementation", 0, get_implementation);

fn get_implementation<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, document) = this_node(agent, scope, call, &DOCUMENT)?;
    associated(
        agent,
        scope,
        &host,
        document,
        Associated::Implementation,
        &DOM_IMPLEMENTATION,
        &[],
    )
}

/// Ob `name` ein *valid doctype name* ist: ohne ASCII-Leerraum, U+0000
/// und „>“.
fn is_valid_doctype_name(name: &DomString) -> bool {
    !name
        .code_units()
        .any(|unit| matches!(unit, 0x00 | 0x09 | 0x0A | 0x0C | 0x0D | 0x20 | 0x3E))
}

/// `createDocumentType(name, publicId, systemId)`: Ein Name, der kein
/// *valid doctype name* ist, wirft `InvalidCharacterError`. Der Doctype
/// gehört zum Dokument dieses Objekts.
fn create_document_type<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, _, document) = this_associated(agent, scope, call, &DOM_IMPLEMENTATION)?;
    require_arguments(agent, call, 3)?;
    let mut strings = Vec::with_capacity(3);
    for index in 0..3 {
        let value = call.argument(agent, scope, index);
        strings.push(to_dom_string(agent, scope, value)?);
    }
    let [name, public_id, system_id] =
        <[DomString; 3]>::try_from(strings).map_err(|_| throw_type_error(agent))?;
    if !is_valid_doctype_name(&name) {
        return Err(throw_dom_error(
            agent,
            scope,
            call.realm,
            mb_dom::DomError::InvalidCharacter,
        ));
    }
    let node = host.document.borrow_mut().in_document(document, |store| {
        store.create_doctype(Doctype {
            name,
            public_id,
            system_id,
        })
    });
    host.charge_growth()?;
    wrap_option(agent, scope, &host, Some(node))
}

/// `createDocument(namespace, qualifiedName, doctype)`: ein neues
/// `XMLDocument`, mit dem Doctype und einem Element aus *validate and
/// extract*, wenn `qualifiedName` nicht leer ist. Der *content type* folgt
/// aus dem Namensraum. Der Doctype verlässt dabei seinen Elternknoten.
fn create_document<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, _, owner) = this_associated(agent, scope, call, &DOM_IMPLEMENTATION)?;
    require_arguments(agent, call, 2)?;
    let namespace = call.argument(agent, scope, 0);
    let namespace = to_nullable_dom_string(agent, scope, namespace)?;
    let qualified_name = call.argument(agent, scope, 1);
    let qualified_name = to_dom_string_null_empty(agent, scope, qualified_name)?;
    let doctype = call.argument(agent, scope, 2);
    let doctype = nullable_node_argument(agent, scope, doctype)?;
    if doctype
        .is_some_and(|doctype| host.document.borrow().kind(doctype) != Some(NodeKind::DocumentType))
    {
        return Err(throw_type_error(agent));
    }
    // Erst das Element prüfen: Ein ungültiger Name wirft, bevor etwas
    // entsteht.
    let element = if qualified_name.is_empty() {
        None
    } else {
        let name =
            match validate_and_extract(namespace.as_ref(), &qualified_name, NameContext::Element) {
                Ok(name) => name,
                Err(error) => return Err(throw_dom_error(agent, scope, call.realm, error)),
            };
        let element_namespace = match &name.namespace {
            Some(url) => Some(intern_namespace(&host, url)?),
            None => None,
        };
        Some((element_namespace, name.prefix, name.local_name))
    };
    let content_type = match namespace
        .as_ref()
        .map(DomString::to_string_lossy)
        .as_deref()
    {
        Some("http://www.w3.org/1999/xhtml") => ContentType::ApplicationXhtmlXml,
        Some("http://www.w3.org/2000/svg") => ContentType::ImageSvgXml,
        _ => ContentType::ApplicationXml,
    };
    let (document, element) = {
        let mut store = host.document.borrow_mut();
        let document = store.create_document(false, content_type, true);
        let element = element.map(|(namespace, prefix, local_name)| {
            store.in_document(document, |store| {
                store.create_element_ns(namespace, prefix, local_name, Vec::new())
            })
        });
        (document, element)
    };
    // Das neue Dokument gehört zum Realm des Dokuments von `implementation`.
    host.set_document_realm(document, host.node_realm(owner));
    host.charge_growth()?;
    if let Some(doctype) = doctype {
        charge_mutation(agent, &host.document.borrow(), doctype, Some(document))?;
        let appended = host
            .document
            .borrow_mut()
            .pre_insert(doctype, document, None);
        finish_mutation(agent, scope, &host)?;
        if let Err(error) = appended {
            return Err(throw_dom_error(agent, scope, call.realm, error));
        }
    }
    if let Some(element) = element {
        let appended = host.document.borrow_mut().append(document, element);
        debug_assert!(appended.is_ok(), "ein neues Dokument hat Platz");
        finish_mutation(agent, scope, &host)?;
    }
    wrap_option(agent, scope, &host, Some(document))
}

/// `createHTMLDocument(title)`: ein neues HTML-Dokument mit `html`,
/// `head` und `body`, mit `title`, wenn das Argument nicht fehlt.
fn create_html_document<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, _, owner) = this_associated(agent, scope, call, &DOM_IMPLEMENTATION)?;
    let title = match call.arguments.first() {
        Some(&value) if !agent.heap().get(value).is_undefined() => {
            Some(to_dom_string(agent, scope, value)?)
        }
        _ => None,
    };
    let document = host.document.borrow_mut().create_html_document(title);
    host.set_document_realm(document, host.node_realm(owner));
    host.charge_growth()?;
    finish_mutation(agent, scope, &host)?;
    wrap_option(agent, scope, &host, Some(document))
}

/// `hasFeature()`: immer *true*.
fn has_feature<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    this_associated(agent, scope, call, &DOM_IMPLEMENTATION)?;
    Ok(boolean(agent, scope, true))
}
