//! Die Mixins `ParentNode` und `NonDocumentTypeChildNode` (DOM Standard,
//! Abschnitte 4.2.6 und 4.2.7) und die Suche nach Elementen, die
//! `Document` und `Element` gleich haben (Abschnitte 4.5 und 4.9), soweit
//! es sie bisher gibt:
//!
//! ```webidl
//! interface mixin ParentNode {
//!   [SameObject] readonly attribute HTMLCollection children;
//!   readonly attribute Element? firstElementChild;
//!   readonly attribute Element? lastElementChild;
//!   readonly attribute unsigned long childElementCount;
//! };
//! Document includes ParentNode;
//! DocumentFragment includes ParentNode;
//! Element includes ParentNode;
//!
//! interface mixin NonDocumentTypeChildNode {
//!   readonly attribute Element? previousElementSibling;
//!   readonly attribute Element? nextElementSibling;
//! };
//! Element includes NonDocumentTypeChildNode;
//! CharacterData includes NonDocumentTypeChildNode;
//!
//! partial interface Document {
//!   HTMLCollection getElementsByTagName(DOMString qualifiedName);
//!   HTMLCollection getElementsByTagNameNS(DOMString? namespace, DOMString localName);
//!   HTMLCollection getElementsByClassName(DOMString classNames);
//! };
//! partial interface Element { /* dieselben drei */ };
//! ```
//!
//! Die Methoden von `ParentNode` (`append`, `querySelector` und die
//! übrigen) kommen später in Schritt 17d.
//!
//! Ein Mitglied eines Mixins ist auf jedem Prototyp eine eigene Funktion,
//! die `this` gegen ihre eigene Schnittstelle prüft. Darum sind die
//! Funktionen hier generisch über die Nummer der Schnittstelle
//! ([`IN_DOCUMENT`] und die übrigen), und jede Schnittstelle bekommt ihre
//! eigenen Einträge.

#![forbid(unsafe_code)]

use mb_dom::{Document, ElementFilter, NodeId, NodeKind};
use mb_js::agent::{Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::heap::{Local, Scope};
use mb_js::platform::Interface;

use super::character_data::CHARACTER_DATA;
use super::collections::{Members, collection};
use super::document::DOCUMENT;
use super::document_fragment::DOCUMENT_FRAGMENT;
use super::element::ELEMENT;
use super::node::{this_node, wrap_option};
use super::{entry, measure, number, require_arguments, to_dom_string, to_nullable_dom_string};

/// Die Nummer von `Document` für die generischen Funktionen.
pub(crate) const IN_DOCUMENT: usize = 0;
/// Die Nummer von `DocumentFragment`.
pub(crate) const IN_FRAGMENT: usize = 1;
/// Die Nummer von `Element`.
pub(crate) const IN_ELEMENT: usize = 2;
/// Die Nummer von `CharacterData`.
pub(crate) const IN_CHARACTER_DATA: usize = 3;

/// So viele Knoten meldet ein Durchlauf auf einmal an die Quote, wie die
/// Zählungen in mb-dom.
const BATCH: usize = 64;

fn interface(index: usize) -> &'static Interface {
    match index {
        IN_DOCUMENT => &DOCUMENT,
        IN_FRAGMENT => &DOCUMENT_FRAGMENT,
        IN_ELEMENT => &ELEMENT,
        _ => &CHARACTER_DATA,
    }
}

// ParentNode

pub(crate) static DOCUMENT_CHILDREN: Builtin =
    entry("get children", 0, get_children::<IN_DOCUMENT>);
pub(crate) static DOCUMENT_FIRST_ELEMENT_CHILD: Builtin = entry(
    "get firstElementChild",
    0,
    get_first_element_child::<IN_DOCUMENT>,
);
pub(crate) static DOCUMENT_LAST_ELEMENT_CHILD: Builtin = entry(
    "get lastElementChild",
    0,
    get_last_element_child::<IN_DOCUMENT>,
);
pub(crate) static DOCUMENT_CHILD_ELEMENT_COUNT: Builtin = entry(
    "get childElementCount",
    0,
    get_child_element_count::<IN_DOCUMENT>,
);

pub(crate) static FRAGMENT_CHILDREN: Builtin =
    entry("get children", 0, get_children::<IN_FRAGMENT>);
pub(crate) static FRAGMENT_FIRST_ELEMENT_CHILD: Builtin = entry(
    "get firstElementChild",
    0,
    get_first_element_child::<IN_FRAGMENT>,
);
pub(crate) static FRAGMENT_LAST_ELEMENT_CHILD: Builtin = entry(
    "get lastElementChild",
    0,
    get_last_element_child::<IN_FRAGMENT>,
);
pub(crate) static FRAGMENT_CHILD_ELEMENT_COUNT: Builtin = entry(
    "get childElementCount",
    0,
    get_child_element_count::<IN_FRAGMENT>,
);

pub(crate) static ELEMENT_CHILDREN: Builtin = entry("get children", 0, get_children::<IN_ELEMENT>);
pub(crate) static ELEMENT_FIRST_ELEMENT_CHILD: Builtin = entry(
    "get firstElementChild",
    0,
    get_first_element_child::<IN_ELEMENT>,
);
pub(crate) static ELEMENT_LAST_ELEMENT_CHILD: Builtin = entry(
    "get lastElementChild",
    0,
    get_last_element_child::<IN_ELEMENT>,
);
pub(crate) static ELEMENT_CHILD_ELEMENT_COUNT: Builtin = entry(
    "get childElementCount",
    0,
    get_child_element_count::<IN_ELEMENT>,
);

// NonDocumentTypeChildNode

pub(crate) static ELEMENT_PREVIOUS_ELEMENT_SIBLING: Builtin = entry(
    "get previousElementSibling",
    0,
    get_previous_element_sibling::<IN_ELEMENT>,
);
pub(crate) static ELEMENT_NEXT_ELEMENT_SIBLING: Builtin = entry(
    "get nextElementSibling",
    0,
    get_next_element_sibling::<IN_ELEMENT>,
);

pub(crate) static CHARACTER_DATA_PREVIOUS_ELEMENT_SIBLING: Builtin = entry(
    "get previousElementSibling",
    0,
    get_previous_element_sibling::<IN_CHARACTER_DATA>,
);
pub(crate) static CHARACTER_DATA_NEXT_ELEMENT_SIBLING: Builtin = entry(
    "get nextElementSibling",
    0,
    get_next_element_sibling::<IN_CHARACTER_DATA>,
);

/// Der erste Knoten ab `start`, der ein Element ist, Schritt für Schritt
/// mit `step`; jeder besuchte Knoten kostet.
fn find_element(
    agent: &Agent,
    document: &Document,
    start: Option<NodeId>,
    step: fn(&Document, NodeId) -> Option<NodeId>,
) -> Completion<Option<NodeId>> {
    measure(agent, |work| {
        let mut pending = 0usize;
        let mut current = start;
        while let Some(node) = current {
            pending = pending.saturating_add(1);
            if pending == BATCH {
                if !work(pending) {
                    return None;
                }
                pending = 0;
            }
            if document.kind(node) == Some(NodeKind::Element) {
                break;
            }
            current = step(document, node);
        }
        (pending == 0 || work(pending)).then_some(current)
    })
}

fn get_children<'s, const I: usize>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, interface(I))?;
    let members = Members::Elements(ElementFilter::Children);
    collection(agent, scope, &host, node, members)
}

fn get_first_element_child<'s, const I: usize>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, interface(I))?;
    let found = {
        let document = host.document.borrow();
        let start = document.first_child(node);
        find_element(agent, &document, start, Document::next_sibling)?
    };
    wrap_option(agent, scope, &host, found)
}

fn get_last_element_child<'s, const I: usize>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, interface(I))?;
    let found = {
        let document = host.document.borrow();
        let start = document.last_child(node);
        find_element(agent, &document, start, Document::previous_sibling)?
    };
    wrap_option(agent, scope, &host, found)
}

fn get_child_element_count<'s, const I: usize>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, interface(I))?;
    let count = {
        let document = host.document.borrow();
        let children = &ElementFilter::Children;
        measure(agent, |work| document.filter_elements(node, children, work))?.len()
    };
    let count = u32::try_from(count).unwrap_or(u32::MAX);
    Ok(number(agent, scope, f64::from(count)))
}

fn get_previous_element_sibling<'s, const I: usize>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, interface(I))?;
    let found = {
        let document = host.document.borrow();
        let start = document.previous_sibling(node);
        find_element(agent, &document, start, Document::previous_sibling)?
    };
    wrap_option(agent, scope, &host, found)
}

fn get_next_element_sibling<'s, const I: usize>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, interface(I))?;
    let found = {
        let document = host.document.borrow();
        let start = document.next_sibling(node);
        find_element(agent, &document, start, Document::next_sibling)?
    };
    wrap_option(agent, scope, &host, found)
}

// Suche

/// `getElementsByTagName(qualifiedName)`
pub(crate) fn get_elements_by_tag_name<'s, const I: usize>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, interface(I))?;
    require_arguments(agent, call, 1)?;
    let name = to_dom_string(agent, scope, call.arguments[0])?;
    let members = Members::Elements(ElementFilter::QualifiedName(name));
    collection(agent, scope, &host, node, members)
}

/// `getElementsByTagNameNS(namespace, localName)`; der leere Namensraum
/// ist *null*, also dieselbe Sammlung.
pub(crate) fn get_elements_by_tag_name_ns<'s, const I: usize>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, interface(I))?;
    require_arguments(agent, call, 2)?;
    let namespace = to_nullable_dom_string(agent, scope, call.arguments[0])?
        .filter(|namespace| !namespace.is_empty());
    let local_name = to_dom_string(agent, scope, call.arguments[1])?;
    let members = Members::Elements(ElementFilter::NamespaceAndLocalName {
        namespace,
        local_name,
    });
    collection(agent, scope, &host, node, members)
}

/// `getElementsByClassName(classNames)`
pub(crate) fn get_elements_by_class_name<'s, const I: usize>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, interface(I))?;
    require_arguments(agent, call, 1)?;
    let classes = to_dom_string(agent, scope, call.arguments[0])?;
    let members = Members::Elements(ElementFilter::ClassNames(classes));
    collection(agent, scope, &host, node, members)
}
