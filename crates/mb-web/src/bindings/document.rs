//! `Document` (DOM Standard, Abschnitt 4.5, mit den Teilen aus HTML,
//! Abschnitt 3.1.3), soweit es der erste Teil von Schritt 17d braucht:
//!
//! ```webidl
//! [Exposed=Window]
//! interface Document : Node {
//!   constructor();
//!   readonly attribute USVString URL;
//!   readonly attribute USVString documentURI;
//!   readonly attribute DOMString compatMode;
//!   readonly attribute DOMString characterSet;
//!   readonly attribute DOMString charset; // legacy alias of .characterSet
//!   readonly attribute DOMString inputEncoding; // legacy alias of .characterSet
//!   readonly attribute DOMString contentType;
//!   readonly attribute DocumentType? doctype;
//!   readonly attribute Element? documentElement;
//!   HTMLCollection getElementsByTagName(DOMString qualifiedName);
//!   HTMLCollection getElementsByTagNameNS(DOMString? namespace, DOMString localName);
//!   HTMLCollection getElementsByClassName(DOMString classNames);
//!   [CEReactions, NewObject] Element createElement(DOMString localName, optional (DOMString or ElementCreationOptions) options = {});
//!   [NewObject] DocumentFragment createDocumentFragment();
//!   [NewObject] Text createTextNode(DOMString data);
//!   [NewObject] Comment createComment(DOMString data);
//! };
//! dictionary ElementCreationOptions {
//!   CustomElementRegistry? customElementRegistry;
//!   DOMString is;
//! };
//! Document includes NonElementParentNode; // getElementById
//! Document includes ParentNode; // siehe `parent_node.rs`
//!
//! enum DocumentReadyState { "loading", "interactive", "complete" };
//! partial interface Document {
//!   readonly attribute DocumentReadyState readyState;
//!   [CEReactions] attribute DOMString title;
//!   [CEReactions] attribute HTMLElement? body;
//!   readonly attribute HTMLHeadElement? head;
//!   readonly attribute HTMLOrSVGScriptElement? currentScript;
//!   readonly attribute WindowProxy? defaultView;
//! };
//! ```
//!
//! Abweichungen, bis es mehrere Dokumente je Seite gibt: Der Konstruktor
//! wirft *NotSupportedError*, und von `ElementCreationOptions` liest
//! `createElement` nur `is`; ohne Custom Elements bleibt der Wert
//! ungenutzt, und `customElementRegistry` gibt es noch nicht. `head`
//! und `body` sind bisher `HTMLElement`, `currentScript` eins oder *null*.

#![forbid(unsafe_code)]

use mb_base::DomString;
use mb_dom::{Document, DomError, Namespace, NodeId, NodeKind, is_valid_element_local_name};
use mb_js::agent::{Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::heap::{Local, Scope};
use mb_js::platform::idl;
use mb_js::platform::{Attribute, Interface, throw_dom_exception};

use super::node::{NODE, charge_mutation, nullable_node_argument, this_node, wrap_option};
use super::parent_node::{self, IN_DOCUMENT};
use super::{
    entry, interface_object, measure, require_arguments, str_value, throw_dom_error, to_dom_string,
};
use crate::DocumentReadiness;
use crate::script::host::WindowHost;

static OBJECT: Builtin = interface_object("Document", 0, construct);

static URL_GETTER: Builtin = entry("get URL", 0, get_url);
static DOCUMENT_URI_GETTER: Builtin = entry("get documentURI", 0, get_url);
static COMPAT_MODE_GETTER: Builtin = entry("get compatMode", 0, get_compat_mode);
static CHARACTER_SET_GETTER: Builtin = entry("get characterSet", 0, get_character_set);
static CHARSET_GETTER: Builtin = entry("get charset", 0, get_character_set);
static INPUT_ENCODING_GETTER: Builtin = entry("get inputEncoding", 0, get_character_set);
static CONTENT_TYPE_GETTER: Builtin = entry("get contentType", 0, get_content_type);
static DOCTYPE_GETTER: Builtin = entry("get doctype", 0, get_doctype);
static DOCUMENT_ELEMENT_GETTER: Builtin = entry("get documentElement", 0, get_document_element);
static READY_STATE_GETTER: Builtin = entry("get readyState", 0, get_ready_state);
static TITLE_GETTER: Builtin = entry("get title", 0, get_title);
static TITLE_SETTER: Builtin = entry("set title", 1, set_title);
static BODY_GETTER: Builtin = entry("get body", 0, get_body);
static BODY_SETTER: Builtin = entry("set body", 1, set_body);
static HEAD_GETTER: Builtin = entry("get head", 0, get_head);
static CURRENT_SCRIPT_GETTER: Builtin = entry("get currentScript", 0, get_current_script);
static DEFAULT_VIEW_GETTER: Builtin = entry("get defaultView", 0, get_default_view);

static ATTRIBUTES: [Attribute; 19] = [
    Attribute::readonly("URL", &URL_GETTER),
    Attribute::readonly("documentURI", &DOCUMENT_URI_GETTER),
    Attribute::readonly("compatMode", &COMPAT_MODE_GETTER),
    Attribute::readonly("characterSet", &CHARACTER_SET_GETTER),
    Attribute::readonly("charset", &CHARSET_GETTER),
    Attribute::readonly("inputEncoding", &INPUT_ENCODING_GETTER),
    Attribute::readonly("contentType", &CONTENT_TYPE_GETTER),
    Attribute::readonly("doctype", &DOCTYPE_GETTER),
    Attribute::readonly("documentElement", &DOCUMENT_ELEMENT_GETTER),
    Attribute::readonly("readyState", &READY_STATE_GETTER),
    Attribute::writable("title", &TITLE_GETTER, &TITLE_SETTER),
    Attribute::writable("body", &BODY_GETTER, &BODY_SETTER),
    Attribute::readonly("head", &HEAD_GETTER),
    Attribute::readonly("currentScript", &CURRENT_SCRIPT_GETTER),
    Attribute::readonly("defaultView", &DEFAULT_VIEW_GETTER),
    Attribute::readonly("children", &parent_node::DOCUMENT_CHILDREN),
    Attribute::readonly(
        "firstElementChild",
        &parent_node::DOCUMENT_FIRST_ELEMENT_CHILD,
    ),
    Attribute::readonly(
        "lastElementChild",
        &parent_node::DOCUMENT_LAST_ELEMENT_CHILD,
    ),
    Attribute::readonly(
        "childElementCount",
        &parent_node::DOCUMENT_CHILD_ELEMENT_COUNT,
    ),
];

static OPERATIONS: [Builtin; 13] = [
    entry(
        "getElementById",
        1,
        parent_node::get_element_by_id::<IN_DOCUMENT>,
    ),
    entry("prepend", 0, parent_node::prepend::<IN_DOCUMENT>),
    entry("append", 0, parent_node::append::<IN_DOCUMENT>),
    entry(
        "replaceChildren",
        0,
        parent_node::replace_children::<IN_DOCUMENT>,
    ),
    entry(
        "querySelector",
        1,
        parent_node::query_selector::<IN_DOCUMENT>,
    ),
    entry(
        "querySelectorAll",
        1,
        parent_node::query_selector_all::<IN_DOCUMENT>,
    ),
    entry(
        "getElementsByTagName",
        1,
        parent_node::get_elements_by_tag_name::<IN_DOCUMENT>,
    ),
    entry(
        "getElementsByTagNameNS",
        2,
        parent_node::get_elements_by_tag_name_ns::<IN_DOCUMENT>,
    ),
    entry(
        "getElementsByClassName",
        1,
        parent_node::get_elements_by_class_name::<IN_DOCUMENT>,
    ),
    entry("createElement", 1, create_element),
    entry("createDocumentFragment", 0, create_document_fragment),
    entry("createTextNode", 1, create_text_node),
    entry("createComment", 1, create_comment),
];

/// Die Schnittstelle `Document`.
pub(crate) static DOCUMENT: Interface = Interface {
    parent: Some(&NODE),
    attributes: &ATTRIBUTES,
    operations: &OPERATIONS,
    unscopables: &parent_node::PARENT_NODE_UNSCOPABLES,
    ..Interface::new("Document", &OBJECT)
};

/// `new Document()`: Es gibt bisher ein Dokument je Seite.
fn construct<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    mb_js::platform::require_new_target(agent, call)?;
    Err(throw_dom_error(
        agent,
        scope,
        call.realm,
        DomError::NotSupported,
    ))
}

/// `this` als Dokument.
fn this_document(
    agent: &mut Agent,
    scope: &Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<std::rc::Rc<WindowHost>> {
    this_node(agent, scope, call, &DOCUMENT).map(|(host, _)| host)
}

/// Bezahlt die Kinder des Dokuments und, wenn es eins gibt, die des
/// `html`-Elements, durch die `head`, `body` und das Dokumentelement
/// gesucht werden.
fn charge_top_level(agent: &Agent, document: &Document) -> Completion<()> {
    let root = document.root();
    measure(agent, |work| document.measure_children(root, work))?;
    if let Some(html) = document.html_element() {
        measure(agent, |work| document.measure_children(html, work))?;
    }
    Ok(())
}

/// Ein Getter, der einen Knoten der obersten Ebene findet.
fn top_level<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    find: fn(&Document) -> Option<NodeId>,
) -> Completion<Local<'s>> {
    let host = this_document(agent, scope, call)?;
    let found = {
        let document = host.document.borrow();
        charge_top_level(agent, &document)?;
        find(&document)
    };
    wrap_option(agent, scope, &host, found)
}

fn get_url<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let host = this_document(agent, scope, call)?;
    let url = host.url().serialize(false);
    str_value(agent, scope, &url)
}

fn get_compat_mode<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let host = this_document(agent, scope, call)?;
    let quirks = host.document.borrow().quirks_mode() == mb_dom::QuirksMode::Quirks;
    str_value(
        agent,
        scope,
        if quirks { "BackCompat" } else { "CSS1Compat" },
    )
}

fn get_character_set<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let host = this_document(agent, scope, call)?;
    str_value(agent, scope, host.encoding().name())
}

/// `contentType`: Seiten mit Skripten kommen bisher nur aus dem
/// HTML-Parser.
fn get_content_type<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let host = this_document(agent, scope, call)?;
    let html = host.document.borrow().is_html_document();
    str_value(
        agent,
        scope,
        if html { "text/html" } else { "application/xml" },
    )
}

fn get_doctype<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    top_level(agent, scope, call, |document| {
        document
            .children(document.root())
            .find(|&child| document.kind(child) == Some(NodeKind::DocumentType))
    })
}

fn get_document_element<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    top_level(agent, scope, call, Document::document_element)
}

fn get_head<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    top_level(agent, scope, call, Document::head)
}

fn get_body<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    top_level(agent, scope, call, Document::body)
}

/// `body = value` (HTML, Abschnitt 3.1.3): Ein neues `body` oder
/// `frameset` ersetzt das alte oder kommt ans Ende des Dokumentelements.
fn set_body<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let host = this_document(agent, scope, call)?;
    require_arguments(agent, call, 1)?;
    let value = call.argument(agent, scope, 0);
    // `HTMLElement?`: Ein anderer Wert als ein HTML-Element wirft einen
    // TypeError, *null* gilt als kein Element.
    let node = nullable_node_argument(agent, scope, value)?;
    let (is_body, current, document_element) = {
        let document = host.document.borrow();
        charge_top_level(agent, &document)?;
        let element = node.and_then(|node| document.element(node));
        if node.is_some()
            && element.is_none_or(|element| element.namespace != Some(Namespace::Html))
        {
            drop(document);
            return Err(mb_js::platform::throw_type_error(agent));
        }
        (
            element.is_some_and(|element| element.is_html("body") || element.is_html("frameset")),
            document.body(),
            document.document_element(),
        )
    };
    let Some(node) = node.filter(|_| is_body) else {
        return Err(throw_dom_error(
            agent,
            scope,
            call.realm,
            DomError::HierarchyRequest,
        ));
    };
    if current == Some(node) {
        return Ok(idl::undefined(agent, scope));
    }
    let result = match (current, document_element) {
        (Some(current), _) => {
            let parent = host.document.borrow().parent(current);
            match parent {
                Some(parent) => {
                    {
                        let document = host.document.borrow();
                        charge_mutation(agent, &document, node, Some(parent))?;
                        charge_mutation(agent, &document, current, None)?;
                    }
                    host.document
                        .borrow_mut()
                        .replace_child(current, node, parent)
                }
                None => Err(DomError::HierarchyRequest),
            }
        }
        (None, Some(element)) => {
            charge_mutation(agent, &host.document.borrow(), node, Some(element))?;
            host.document.borrow_mut().pre_insert(node, element, None)
        }
        (None, None) => Err(DomError::HierarchyRequest),
    };
    host.charge_growth()?;
    match result {
        Ok(_) => Ok(idl::undefined(agent, scope)),
        Err(error) => Err(throw_dom_error(agent, scope, call.realm, error)),
    }
}

fn get_ready_state<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let host = this_document(agent, scope, call)?;
    let state = match host.readiness() {
        DocumentReadiness::Loading => "loading",
        DocumentReadiness::Interactive => "interactive",
        DocumentReadiness::Complete => "complete",
    };
    str_value(agent, scope, state)
}

fn get_title<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let host = this_document(agent, scope, call)?;
    let title = {
        let document = host.document.borrow();
        let root = document.root();
        measure(agent, |work| document.measure_tree(root, work))?;
        document.title()
    };
    super::dom_string_value(agent, scope, &title)
}

fn set_title<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let host = this_document(agent, scope, call)?;
    require_arguments(agent, call, 1)?;
    let value = call.argument(agent, scope, 0);
    let value = to_dom_string(agent, scope, value)?;
    {
        let document = host.document.borrow();
        let root = document.root();
        measure(agent, |work| document.measure_tree(root, work))?;
        if let Some(target) = document.title_target() {
            charge_mutation(agent, &document, target, Some(target))?;
        }
    }
    host.document.borrow_mut().set_title(value);
    host.charge_growth()?;
    Ok(idl::undefined(agent, scope))
}

fn get_current_script<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let host = this_document(agent, scope, call)?;
    let script = host.current_script.get();
    wrap_option(agent, scope, &host, script)
}

fn get_default_view<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    this_document(agent, scope, call)?;
    Ok(agent.global_object(scope, call.realm))
}

/// `createElement(localName, options)` (DOM, Abschnitt 4.5).
fn create_element<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let host = this_document(agent, scope, call)?;
    require_arguments(agent, call, 1)?;
    let local_name = call.argument(agent, scope, 0);
    let local_name = to_dom_string(agent, scope, local_name)?;
    // `(DOMString or ElementCreationOptions)`: *undefined*, *null* und
    // Objekte sind das Dictionary, alles andere wird ein String.
    let options = call.argument(agent, scope, 1);
    if idl::is_nullish(agent, options) || super::is_object(agent, options) {
        if let Some(is) = idl::dictionary_member(agent, scope, options, "is")? {
            to_dom_string(agent, scope, is)?;
        }
    } else {
        to_dom_string(agent, scope, options)?;
    }
    let units: Vec<u16> = local_name.code_units().collect();
    if !is_valid_element_local_name(&units) {
        return Err(throw_dom_exception(
            agent,
            scope,
            call.realm,
            DomError::InvalidCharacter.name(),
            "Der Name enthält ein ungültiges Zeichen.",
        ));
    }
    let html = host.document.borrow().is_html_document();
    let local_name = if html {
        local_name.to_ascii_lowercase()
    } else {
        local_name
    };
    // Ohne `application/xhtml+xml` (Seiten mit Skripten sind bisher HTML)
    // liegt ein Element eines XML-Dokuments in keinem Namensraum.
    let namespace = html.then_some(Namespace::Html);
    let node = host
        .document
        .borrow_mut()
        .create_element(namespace, local_name, Vec::new());
    // Mit dem Fragment eines `template`.
    host.charge_growth()?;
    wrap_option(agent, scope, &host, Some(node))
}

fn create_document_fragment<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let host = this_document(agent, scope, call)?;
    let node = host.document.borrow_mut().create_fragment();
    host.charge_growth()?;
    wrap_option(agent, scope, &host, Some(node))
}

/// `createTextNode(data)` und `createComment(data)`.
fn create_character_data<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    create: fn(&mut Document, DomString) -> NodeId,
) -> Completion<Local<'s>> {
    let host = this_document(agent, scope, call)?;
    require_arguments(agent, call, 1)?;
    let data = call.argument(agent, scope, 0);
    let data = to_dom_string(agent, scope, data)?;
    let node = create(&mut host.document.borrow_mut(), data);
    host.charge_growth()?;
    wrap_option(agent, scope, &host, Some(node))
}

fn create_text_node<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    create_character_data(agent, scope, call, Document::create_text)
}

fn create_comment<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    create_character_data(agent, scope, call, Document::create_comment)
}
