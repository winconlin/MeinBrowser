//! `Element` (DOM Standard, Abschnitt 4.9) und `HTMLElement` (HTML,
//! Abschnitt 3.2.8), soweit es der erste Teil von Schritt 17d braucht:
//!
//! ```webidl
//! [Exposed=Window]
//! interface Element : Node {
//!   readonly attribute DOMString? namespaceURI;
//!   readonly attribute DOMString? prefix;
//!   readonly attribute DOMString localName;
//!   readonly attribute DOMString tagName;
//!   HTMLCollection getElementsByTagName(DOMString qualifiedName);
//!   HTMLCollection getElementsByTagNameNS(DOMString? namespace, DOMString localName);
//!   HTMLCollection getElementsByClassName(DOMString classNames);
//! };
//! Element includes ParentNode; // die Attribute, siehe `parent_node.rs`
//! Element includes NonDocumentTypeChildNode;
//!
//! [Exposed=Window]
//! interface HTMLElement : Element {
//!   [HTMLConstructor] constructor();
//! };
//! ```
//!
//! Ohne Custom Elements wirft der Konstruktor von `HTMLElement` immer einen
//! TypeError, wie [HTMLConstructor] für eine Klasse, die niemand definiert
//! hat. Die Attribute der Elemente (`getAttribute` und die übrigen) und die
//! Selektoren kommen später.

#![forbid(unsafe_code)]

use mb_base::DomString;
use mb_dom::{Document, Namespace, NodeId};
use mb_js::agent::{Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::heap::{Local, Scope};
use mb_js::platform::{Attribute, Interface, illegal_constructor};

use super::node::{NODE, this_node};
use super::parent_node::{self, IN_ELEMENT};
use super::{dom_string_value, entry, interface_object, null, nullable_string, str_value};

static OBJECT: Builtin = interface_object("Element", 0, illegal_constructor);

static NAMESPACE_URI_GETTER: Builtin = entry("get namespaceURI", 0, get_namespace_uri);
static PREFIX_GETTER: Builtin = entry("get prefix", 0, get_prefix);
static LOCAL_NAME_GETTER: Builtin = entry("get localName", 0, get_local_name);
static TAG_NAME_GETTER: Builtin = entry("get tagName", 0, get_tag_name);

static ATTRIBUTES: [Attribute; 10] = [
    Attribute::readonly("namespaceURI", &NAMESPACE_URI_GETTER),
    Attribute::readonly("prefix", &PREFIX_GETTER),
    Attribute::readonly("localName", &LOCAL_NAME_GETTER),
    Attribute::readonly("tagName", &TAG_NAME_GETTER),
    Attribute::readonly("children", &parent_node::ELEMENT_CHILDREN),
    Attribute::readonly(
        "firstElementChild",
        &parent_node::ELEMENT_FIRST_ELEMENT_CHILD,
    ),
    Attribute::readonly("lastElementChild", &parent_node::ELEMENT_LAST_ELEMENT_CHILD),
    Attribute::readonly(
        "childElementCount",
        &parent_node::ELEMENT_CHILD_ELEMENT_COUNT,
    ),
    Attribute::readonly(
        "previousElementSibling",
        &parent_node::ELEMENT_PREVIOUS_ELEMENT_SIBLING,
    ),
    Attribute::readonly(
        "nextElementSibling",
        &parent_node::ELEMENT_NEXT_ELEMENT_SIBLING,
    ),
];

static OPERATIONS: [Builtin; 3] = [
    entry(
        "getElementsByTagName",
        1,
        parent_node::get_elements_by_tag_name::<IN_ELEMENT>,
    ),
    entry(
        "getElementsByTagNameNS",
        2,
        parent_node::get_elements_by_tag_name_ns::<IN_ELEMENT>,
    ),
    entry(
        "getElementsByClassName",
        1,
        parent_node::get_elements_by_class_name::<IN_ELEMENT>,
    ),
];

/// Die Schnittstelle `Element`.
pub(crate) static ELEMENT: Interface = Interface {
    parent: Some(&NODE),
    attributes: &ATTRIBUTES,
    operations: &OPERATIONS,
    ..Interface::new("Element", &OBJECT)
};

static HTML_OBJECT: Builtin = interface_object("HTMLElement", 0, illegal_constructor);

/// Die Schnittstelle `HTMLElement`.
pub(crate) static HTML_ELEMENT: Interface = Interface {
    parent: Some(&ELEMENT),
    ..Interface::new("HTMLElement", &HTML_OBJECT)
};

/// Der *HTML-uppercased qualified name*: in einem HTML-Dokument für ein
/// Element aus HTML in ASCII-Großbuchstaben, sonst der *qualified name*.
/// Das ist `tagName` und `nodeName` eines Elements.
pub(crate) fn html_uppercased_qualified_name(document: &Document, node: NodeId) -> DomString {
    let name = document.qualified_name(node).unwrap_or_default();
    let html = document
        .element(node)
        .is_some_and(|element| element.namespace == Some(Namespace::Html));
    if !(html && document.is_html_document()) {
        return name;
    }
    let units: Vec<u16> = name
        .code_units()
        .map(|unit| match unit {
            0x61..=0x7A => unit - 0x20,
            _ => unit,
        })
        .collect();
    DomString::from_code_units(&units)
}

fn get_namespace_uri<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ELEMENT)?;
    let url = {
        let document = host.document.borrow();
        document
            .element(node)
            .and_then(|element| element.namespace)
            .and_then(|namespace| {
                namespace
                    .url()
                    .or_else(|| document.namespace_url(namespace))
                    .map(str::to_owned)
            })
    };
    match url {
        Some(url) => str_value(agent, scope, &url),
        None => Ok(null(agent, scope)),
    }
}

fn get_prefix<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ELEMENT)?;
    let prefix = host
        .document
        .borrow()
        .element(node)
        .and_then(|element| element.prefix.clone());
    nullable_string(agent, scope, prefix.as_ref())
}

fn get_local_name<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ELEMENT)?;
    let name = host
        .document
        .borrow()
        .element(node)
        .map(|element| element.local_name.clone())
        .unwrap_or_default();
    dom_string_value(agent, scope, &name)
}

fn get_tag_name<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ELEMENT)?;
    let name = html_uppercased_qualified_name(&host.document.borrow(), node);
    dom_string_value(agent, scope, &name)
}
