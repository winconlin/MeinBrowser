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
//! Dazu die Methoden (seit 17d, Teil 2b):
//!
//! ```webidl
//! interface mixin NonElementParentNode {
//!   Element? getElementById(DOMString elementId);
//! };
//! Document includes NonElementParentNode;
//! DocumentFragment includes NonElementParentNode;
//!
//! partial interface mixin ParentNode {
//!   [CEReactions, Unscopable] undefined prepend((Node or DOMString)... nodes);
//!   [CEReactions, Unscopable] undefined append((Node or DOMString)... nodes);
//!   [CEReactions, Unscopable] undefined replaceChildren((Node or DOMString)... nodes);
//!   Element? querySelector(DOMString selectors);
//!   [NewObject] NodeList querySelectorAll(DOMString selectors);
//! };
//!
//! interface mixin ChildNode {
//!   [CEReactions, Unscopable] undefined before((Node or DOMString)... nodes);
//!   [CEReactions, Unscopable] undefined after((Node or DOMString)... nodes);
//!   [CEReactions, Unscopable] undefined replaceWith((Node or DOMString)... nodes);
//!   [CEReactions, Unscopable] undefined remove();
//! };
//! DocumentType includes ChildNode;
//! Element includes ChildNode;
//! CharacterData includes ChildNode;
//! ```
//!
//! `moveBefore` fehlt noch. Die Algorithmen stehen in `mb-dom`
//! (`node_api.rs`), die Selektoren in [`super::selectors`].
//!
//! Ein Mitglied eines Mixins ist auf jedem Prototyp eine eigene Funktion,
//! die `this` gegen ihre eigene Schnittstelle prüft. Darum sind die
//! Funktionen hier generisch über die Nummer der Schnittstelle
//! ([`IN_DOCUMENT`] und die übrigen), und jede Schnittstelle bekommt ihre
//! eigenen Einträge.

#![forbid(unsafe_code)]

use mb_dom::{Document, DomError, ElementFilter, NodeId, NodeKind, NodeOrText};
use mb_js::agent::{Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::heap::{Local, Scope};
use mb_js::platform::{Interface, idl};

use super::character_data::CHARACTER_DATA;
use super::collections::{Members, collection, static_list};
use super::document::DOCUMENT;
use super::document_fragment::DOCUMENT_FRAGMENT;
use super::document_type::DOCUMENT_TYPE;
use super::element::ELEMENT;
use super::node::{charge_mutation, finish_mutation, node_of, this_node, wrap_option};
use super::{
    entry, measure, number, require_arguments, selectors, throw_dom_error, to_dom_string,
    to_nullable_dom_string,
};
use crate::script::host::WindowHost;

/// Die Nummer von `Document` für die generischen Funktionen.
pub(crate) const IN_DOCUMENT: usize = 0;
/// Die Nummer von `DocumentFragment`.
pub(crate) const IN_FRAGMENT: usize = 1;
/// Die Nummer von `Element`.
pub(crate) const IN_ELEMENT: usize = 2;
/// Die Nummer von `CharacterData`.
pub(crate) const IN_CHARACTER_DATA: usize = 3;
/// Die Nummer von `DocumentType`.
pub(crate) const IN_DOCUMENT_TYPE: usize = 4;

/// Die Mitglieder mit [Unscopable] aus `ParentNode`.
pub(crate) const PARENT_NODE_UNSCOPABLES: [&str; 3] = ["prepend", "append", "replaceChildren"];
/// Die Mitglieder mit [Unscopable] aus `ChildNode`.
pub(crate) const CHILD_NODE_UNSCOPABLES: [&str; 4] = ["before", "after", "replaceWith", "remove"];

/// So viele Knoten meldet ein Durchlauf auf einmal an die Quote, wie die
/// Zählungen in mb-dom.
const BATCH: usize = 64;

fn interface(index: usize) -> &'static Interface {
    match index {
        IN_DOCUMENT => &DOCUMENT,
        IN_FRAGMENT => &DOCUMENT_FRAGMENT,
        IN_ELEMENT => &ELEMENT,
        IN_CHARACTER_DATA => &CHARACTER_DATA,
        _ => &DOCUMENT_TYPE,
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

// NonElementParentNode

/// `getElementById(elementId)`
pub(crate) fn get_element_by_id<'s, const I: usize>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, interface(I))?;
    require_arguments(agent, call, 1)?;
    let id = to_dom_string(agent, scope, call.arguments[0])?;
    let found = {
        let document = host.document.borrow();
        measure(agent, |work| document.element_by_id(node, &id, work))?
    };
    wrap_option(agent, scope, &host, found)
}

// Selektoren

/// `querySelector(selectors)`
pub(crate) fn query_selector<'s, const I: usize>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, interface(I))?;
    require_arguments(agent, call, 1)?;
    let text = to_dom_string(agent, scope, call.arguments[0])?;
    let list = selectors::parse(agent, scope, call.realm, &text)?;
    let found = selectors::scope_match(agent, &host, &list, node, true)?;
    wrap_option(agent, scope, &host, found.first().copied())
}

/// `querySelectorAll(selectors)`: ein festes `NodeList`.
pub(crate) fn query_selector_all<'s, const I: usize>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, interface(I))?;
    require_arguments(agent, call, 1)?;
    let text = to_dom_string(agent, scope, call.arguments[0])?;
    let list = selectors::parse(agent, scope, call.realm, &text)?;
    let found = selectors::scope_match(agent, &host, &list, node, false)?;
    let realm = host.node_realm(node);
    static_list(agent, scope, realm, &found)
}

// Knoten einfügen

/// Die Argumente `(Node or DOMString)... nodes` der Reihe nach: Knoten
/// bleiben Knoten, alles andere wird Text; das kann JavaScript ausführen.
fn nodes_arguments(
    agent: &mut Agent,
    scope: &Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Vec<NodeOrText>> {
    let mut nodes = Vec::with_capacity(call.arguments.len());
    for &argument in call.arguments {
        nodes.push(match node_of(agent, scope, argument) {
            Some(node) => NodeOrText::Node(node),
            None => NodeOrText::Text(to_dom_string(agent, scope, argument)?),
        });
    }
    Ok(nodes)
}

/// Bezahlt das Einfügen der Knoten aus `nodes` in `parent`, wie
/// `appendChild` je Knoten.
fn charge_nodes(
    agent: &Agent,
    host: &WindowHost,
    nodes: &[NodeOrText],
    parent: NodeId,
) -> Completion<()> {
    let document = host.document.borrow();
    measure(agent, |work| document.measure_ancestors(parent, work))?;
    for item in nodes {
        if let NodeOrText::Node(node) = item {
            charge_mutation(agent, &document, *node, Some(parent))?;
        }
    }
    Ok(())
}

/// Führt eine Methode aus `ParentNode` oder `ChildNode` aus: `this`
/// prüfen, die Argumente umwandeln, bezahlen, `apply` am Dokument, neue
/// Knoten abrechnen und einen Fehler als `DOMException` werfen.
/// `parent_of` sagt, in welchen Knoten eingefügt wird; ohne ihn geschieht
/// nichts, was kostet.
fn insert_nodes<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    interface: &'static Interface,
    parent_of: fn(&Document, NodeId) -> Option<NodeId>,
    apply: fn(&mut Document, NodeId, Vec<NodeOrText>) -> Result<(), DomError>,
) -> Completion<Local<'s>> {
    let (host, this) = this_node(agent, scope, call, interface)?;
    let nodes = nodes_arguments(agent, scope, call)?;
    let parent = parent_of(&host.document.borrow(), this);
    if let Some(parent) = parent {
        charge_nodes(agent, &host, &nodes, parent)?;
    }
    let result = apply(&mut host.document.borrow_mut(), this, nodes);
    finish_mutation(agent, scope, &host)?;
    match result {
        Ok(()) => Ok(idl::undefined(agent, scope)),
        Err(error) => Err(throw_dom_error(agent, scope, call.realm, error)),
    }
}

/// Der Knoten selbst als Ziel (`ParentNode`).
fn itself(_: &Document, node: NodeId) -> Option<NodeId> {
    Some(node)
}

pub(crate) fn prepend<'s, const I: usize>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    insert_nodes(
        agent,
        scope,
        call,
        interface(I),
        itself,
        Document::prepend_nodes,
    )
}

pub(crate) fn append<'s, const I: usize>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    insert_nodes(
        agent,
        scope,
        call,
        interface(I),
        itself,
        Document::append_nodes,
    )
}

/// `replaceChildren(nodes)`: Die alten Kinder zu entfernen kostet wie ihr
/// Teilbaum.
pub(crate) fn replace_children<'s, const I: usize>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, this) = this_node(agent, scope, call, interface(I))?;
    {
        let document = host.document.borrow();
        let tree = measure(agent, |work| document.measure_tree(this, work))?;
        if tree.options > 0 {
            charge_mutation(agent, &document, this, None)?;
        }
    }
    insert_nodes(
        agent,
        scope,
        call,
        interface(I),
        itself,
        Document::replace_children,
    )
}

pub(crate) fn before<'s, const I: usize>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    insert_nodes(
        agent,
        scope,
        call,
        interface(I),
        Document::parent,
        Document::before_nodes,
    )
}

pub(crate) fn after<'s, const I: usize>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    insert_nodes(
        agent,
        scope,
        call,
        interface(I),
        Document::parent,
        Document::after_nodes,
    )
}

/// `replaceWith(nodes)`: Den Knoten zu entfernen kostet wie sein Teilbaum.
pub(crate) fn replace_with<'s, const I: usize>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, this) = this_node(agent, scope, call, interface(I))?;
    charge_mutation(agent, &host.document.borrow(), this, None)?;
    insert_nodes(
        agent,
        scope,
        call,
        interface(I),
        Document::parent,
        Document::replace_with_nodes,
    )
}

/// `remove()`
pub(crate) fn remove<'s, const I: usize>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, this) = this_node(agent, scope, call, interface(I))?;
    let parent = host.document.borrow().parent(this);
    if parent.is_some() {
        charge_mutation(agent, &host.document.borrow(), this, parent)?;
        host.document.borrow_mut().remove(this);
        finish_mutation(agent, scope, &host)?;
    }
    Ok(idl::undefined(agent, scope))
}
