//! `Node` (DOM Standard, Abschnitt 4.4) und die Wrapper der Knoten:
//!
//! ```webidl
//! [Exposed=Window]
//! interface Node : EventTarget {
//!   const unsigned short ELEMENT_NODE = 1;
//!   const unsigned short ATTRIBUTE_NODE = 2;
//!   const unsigned short TEXT_NODE = 3;
//!   const unsigned short CDATA_SECTION_NODE = 4;
//!   const unsigned short ENTITY_REFERENCE_NODE = 5; // legacy
//!   const unsigned short ENTITY_NODE = 6; // legacy
//!   const unsigned short PROCESSING_INSTRUCTION_NODE = 7;
//!   const unsigned short COMMENT_NODE = 8;
//!   const unsigned short DOCUMENT_NODE = 9;
//!   const unsigned short DOCUMENT_TYPE_NODE = 10;
//!   const unsigned short DOCUMENT_FRAGMENT_NODE = 11;
//!   const unsigned short NOTATION_NODE = 12; // legacy
//!   readonly attribute unsigned short nodeType;
//!   readonly attribute DOMString nodeName;
//!   readonly attribute USVString baseURI;
//!   readonly attribute boolean isConnected;
//!   readonly attribute Document? ownerDocument;
//!   Node getRootNode(optional GetRootNodeOptions options = {});
//!   readonly attribute Node? parentNode;
//!   readonly attribute Element? parentElement;
//!   boolean hasChildNodes();
//!   [SameObject] readonly attribute NodeList childNodes;
//!   readonly attribute Node? firstChild;
//!   readonly attribute Node? lastChild;
//!   readonly attribute Node? previousSibling;
//!   readonly attribute Node? nextSibling;
//!   [CEReactions] attribute DOMString? nodeValue;
//!   [CEReactions] attribute DOMString? textContent;
//!   [CEReactions] undefined normalize();
//!   [CEReactions, NewObject] Node cloneNode(optional boolean subtree = false);
//!   boolean isEqualNode(Node? otherNode);
//!   boolean isSameNode(Node? otherNode); // legacy alias of ===
//!   const unsigned short DOCUMENT_POSITION_DISCONNECTED = 0x01;
//!   const unsigned short DOCUMENT_POSITION_PRECEDING = 0x02;
//!   const unsigned short DOCUMENT_POSITION_FOLLOWING = 0x04;
//!   const unsigned short DOCUMENT_POSITION_CONTAINS = 0x08;
//!   const unsigned short DOCUMENT_POSITION_CONTAINED_BY = 0x10;
//!   const unsigned short DOCUMENT_POSITION_IMPLEMENTATION_SPECIFIC = 0x20;
//!   unsigned short compareDocumentPosition(Node other);
//!   boolean contains(Node? other);
//!   DOMString? lookupPrefix(DOMString? namespace);
//!   DOMString? lookupNamespaceURI(DOMString? prefix);
//!   boolean isDefaultNamespace(DOMString? namespace);
//!   [CEReactions] Node insertBefore(Node node, Node? child);
//!   [CEReactions] Node appendChild(Node node);
//!   [CEReactions] Node replaceChild(Node node, Node child);
//!   [CEReactions] Node removeChild(Node child);
//! };
//! dictionary GetRootNodeOptions {
//!   boolean composed = false;
//! };
//! ```
//!
//! `lookupPrefix`, `lookupNamespaceURI` und `isDefaultNamespace` (seit
//! 20a) gehen die Elternelemente hinauf und bezahlen jedes
//! ([`Document::locate_namespace`]).
//!
//! Ein Wrapper hat am Platz [`INDEX`] die Nummer seines Knotens, am Platz
//! [`GENERATION`] dessen Generation und am Platz
//! [`super::event_target::LISTENERS`] seine Listener. Der Host hält zu
//! jedem Knoten genau einen Wrapper ([`wrap`]), damit
//! `a.firstChild === a.firstChild` gilt.

#![forbid(unsafe_code)]

use std::rc::Rc;

use mb_base::DomString;
use mb_dom::{Document, Namespace, NodeId, NodeKind};
use mb_js::agent::{Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::heap::{Local, Scope};
use mb_js::platform::idl;
use mb_js::platform::{
    Attribute, Constant, Interface, create_platform_object, create_platform_object_for,
    illegal_constructor, implements, slot, this_object, throw_type_error,
};
use mb_js::value::Value;

use super::attr::{ATTR, attr_name, set_existing_value};
use super::character_data::{CDATA_SECTION, COMMENT, PROCESSING_INSTRUCTION, TEXT};
use super::collections::{Members, collection};
use super::document::DOCUMENT;
use super::document_fragment::DOCUMENT_FRAGMENT;
use super::document_type::DOCUMENT_TYPE;
use super::element::{ELEMENT, html_uppercased_qualified_name};
use super::event_handlers;
use super::event_target::EVENT_TARGET;
use super::html_element::html_interface;
use super::shadow_root::SHADOW_ROOT;
use super::slots;
use super::{
    boolean, dom_string_value, entry, interface_object, measure, null, nullable_string, number,
    optional_boolean, require_arguments, spend_nodes, spend_units, str_value, throw_dom_error,
    to_nullable_dom_string, tree_bytes,
};
use crate::script::host::{WindowHost, window_host};
use crate::script::inserted::run_post_connection;

/// Der Platz mit der Nummer des Knotens.
pub(crate) const INDEX: usize = 0;
/// Der Platz mit der Generation des Knotens.
pub(crate) const GENERATION: usize = 2;

static OBJECT: Builtin = interface_object("Node", 0, illegal_constructor);

static NODE_TYPE_GETTER: Builtin = entry("get nodeType", 0, get_node_type);
static NODE_NAME_GETTER: Builtin = entry("get nodeName", 0, get_node_name);
static BASE_URI_GETTER: Builtin = entry("get baseURI", 0, get_base_uri);
static IS_CONNECTED_GETTER: Builtin = entry("get isConnected", 0, get_is_connected);
static OWNER_DOCUMENT_GETTER: Builtin = entry("get ownerDocument", 0, get_owner_document);
static PARENT_NODE_GETTER: Builtin = entry("get parentNode", 0, get_parent_node);
static PARENT_ELEMENT_GETTER: Builtin = entry("get parentElement", 0, get_parent_element);
static FIRST_CHILD_GETTER: Builtin = entry("get firstChild", 0, get_first_child);
static LAST_CHILD_GETTER: Builtin = entry("get lastChild", 0, get_last_child);
static PREVIOUS_SIBLING_GETTER: Builtin = entry("get previousSibling", 0, get_previous_sibling);
static NEXT_SIBLING_GETTER: Builtin = entry("get nextSibling", 0, get_next_sibling);
static NODE_VALUE_GETTER: Builtin = entry("get nodeValue", 0, get_node_value);
static NODE_VALUE_SETTER: Builtin = entry("set nodeValue", 1, ce_reactions!(set_node_value));
static TEXT_CONTENT_GETTER: Builtin = entry("get textContent", 0, get_text_content);
static TEXT_CONTENT_SETTER: Builtin = entry("set textContent", 1, ce_reactions!(set_text_content));
static CHILD_NODES_GETTER: Builtin = entry("get childNodes", 0, get_child_nodes);

static ATTRIBUTES: [Attribute; 14] = [
    Attribute::readonly("nodeType", &NODE_TYPE_GETTER),
    Attribute::readonly("nodeName", &NODE_NAME_GETTER),
    Attribute::readonly("baseURI", &BASE_URI_GETTER),
    Attribute::readonly("isConnected", &IS_CONNECTED_GETTER),
    Attribute::readonly("ownerDocument", &OWNER_DOCUMENT_GETTER),
    Attribute::readonly("parentNode", &PARENT_NODE_GETTER),
    Attribute::readonly("parentElement", &PARENT_ELEMENT_GETTER),
    Attribute::readonly("childNodes", &CHILD_NODES_GETTER),
    Attribute::readonly("firstChild", &FIRST_CHILD_GETTER),
    Attribute::readonly("lastChild", &LAST_CHILD_GETTER),
    Attribute::readonly("previousSibling", &PREVIOUS_SIBLING_GETTER),
    Attribute::readonly("nextSibling", &NEXT_SIBLING_GETTER),
    Attribute::writable("nodeValue", &NODE_VALUE_GETTER, &NODE_VALUE_SETTER),
    Attribute::writable("textContent", &TEXT_CONTENT_GETTER, &TEXT_CONTENT_SETTER),
];

static OPERATIONS: [Builtin; 15] = [
    entry("getRootNode", 0, get_root_node),
    entry("hasChildNodes", 0, has_child_nodes),
    entry("normalize", 0, ce_reactions!(normalize)),
    entry("cloneNode", 0, ce_reactions!(clone_node)),
    entry("isEqualNode", 1, is_equal_node),
    entry("isSameNode", 1, is_same_node),
    entry("compareDocumentPosition", 1, compare_document_position),
    entry("contains", 1, contains),
    entry("lookupPrefix", 1, lookup_prefix),
    entry("lookupNamespaceURI", 1, lookup_namespace_uri),
    entry("isDefaultNamespace", 1, is_default_namespace),
    entry("insertBefore", 2, ce_reactions!(insert_before)),
    entry("appendChild", 1, ce_reactions!(append_child)),
    entry("replaceChild", 2, ce_reactions!(replace_child)),
    entry("removeChild", 1, ce_reactions!(remove_child)),
];

const fn constant(name: &'static str, value: f64) -> Constant {
    Constant { name, value }
}

static CONSTANTS: [Constant; 18] = [
    constant("ELEMENT_NODE", 1.0),
    constant("ATTRIBUTE_NODE", 2.0),
    constant("TEXT_NODE", 3.0),
    constant("CDATA_SECTION_NODE", 4.0),
    constant("ENTITY_REFERENCE_NODE", 5.0),
    constant("ENTITY_NODE", 6.0),
    constant("PROCESSING_INSTRUCTION_NODE", 7.0),
    constant("COMMENT_NODE", 8.0),
    constant("DOCUMENT_NODE", 9.0),
    constant("DOCUMENT_TYPE_NODE", 10.0),
    constant("DOCUMENT_FRAGMENT_NODE", 11.0),
    constant("NOTATION_NODE", 12.0),
    constant("DOCUMENT_POSITION_DISCONNECTED", 1.0),
    constant("DOCUMENT_POSITION_PRECEDING", 2.0),
    constant("DOCUMENT_POSITION_FOLLOWING", 4.0),
    constant("DOCUMENT_POSITION_CONTAINS", 8.0),
    constant("DOCUMENT_POSITION_CONTAINED_BY", 16.0),
    constant("DOCUMENT_POSITION_IMPLEMENTATION_SPECIFIC", 32.0),
];

/// Die Schnittstelle `Node`.
pub(crate) static NODE: Interface = Interface {
    parent: Some(&EVENT_TARGET),
    constants: &CONSTANTS,
    attributes: &ATTRIBUTES,
    operations: &OPERATIONS,
    ..Interface::new("Node", &OBJECT)
};

// Wrapper

/// Die Schnittstelle, die der Wrapper eines Knotens implementiert. Ein
/// Element im HTML-Namensraum hat die aus dem Index der Elemente
/// ([`html_interface`]), jedes andere ist ein `Element`.
fn interface_for(document: &Document, node: NodeId) -> Option<&'static Interface> {
    Some(match document.kind(node)? {
        NodeKind::Document if document.is_xml_document_interface(node) => {
            &super::dom_implementation::XML_DOCUMENT
        }
        NodeKind::Document => &DOCUMENT,
        NodeKind::DocumentType => &DOCUMENT_TYPE,
        NodeKind::DocumentFragment if document.is_shadow_root(node) => &SHADOW_ROOT,
        NodeKind::DocumentFragment => &DOCUMENT_FRAGMENT,
        NodeKind::Element => {
            let element = document.element(node)?;
            if element.namespace == Some(Namespace::Html) {
                html_interface(&element.local_name)
            } else {
                &ELEMENT
            }
        }
        NodeKind::Text => &TEXT,
        NodeKind::CdataSection => &CDATA_SECTION,
        NodeKind::Comment => &COMMENT,
        NodeKind::ProcessingInstruction => &PROCESSING_INSTRUCTION,
        NodeKind::Attribute => &ATTR,
    })
}

/// Der Wrapper von `node`: beim ersten Mal neu, im Realm des Dokuments,
/// in dem der Knoten entstand ([`WindowHost::node_realm`]), danach immer
/// derselbe. Einen unbekannten Knoten gibt es nicht; dann wirft es einen
/// TypeError. Der erste Wrapper eines Elements aktiviert die Handler aus
/// seinen Attributen ([`event_handlers::activate_on_wrap`]).
pub(crate) fn wrap<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    host: &WindowHost,
    node: NodeId,
) -> Completion<Local<'s>> {
    if let Some(handle) = host.wrappers.borrow().get(&node) {
        let heap = agent.heap();
        return Ok(heap.local(scope, heap.get_persistent(handle)));
    }
    let interface = interface_for(&host.document.borrow(), node);
    let Some(interface) = interface else {
        return Err(throw_type_error(agent));
    };
    create_wrapper(agent, scope, host, node, interface)
}

/// Wie [`wrap`], aber ein neuer Wrapper implementiert `interface` statt der
/// Schnittstelle, die aus dem Namen folgt: `HTMLUnknownElement` für ein
/// Custom Element, dessen Konstruktor in *create an element* scheiterte.
pub(crate) fn wrap_as<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    host: &WindowHost,
    node: NodeId,
    interface: &'static Interface,
) -> Completion<Local<'s>> {
    if let Some(handle) = host.wrappers.borrow().get(&node) {
        let heap = agent.heap();
        return Ok(heap.local(scope, heap.get_persistent(handle)));
    }
    create_wrapper(agent, scope, host, node, interface)
}

/// Der erste Wrapper eines Knotens, im Realm seines Dokuments.
fn create_wrapper<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    host: &WindowHost,
    node: NodeId,
    interface: &'static Interface,
) -> Completion<Local<'s>> {
    let realm = host.node_realm(node);
    let (index, generation) = node.to_parts();
    let heap = agent.heap();
    let index = heap.local(scope, Value::number(f64::from(index)));
    let listeners = heap.local(scope, Value::UNDEFINED);
    let generation = heap.local(scope, Value::number(f64::from(generation)));
    let object = create_platform_object(
        agent,
        scope,
        realm,
        interface,
        &[index, listeners, generation],
    )?;
    // Erst die Handler, dann gilt der Wrapper: Reicht die Quote dafür nicht,
    // versucht es der nächste Aufruf mit einem neuen Wrapper noch einmal.
    let element = host.document.borrow().kind(node) == Some(NodeKind::Element);
    if element {
        event_handlers::activate_on_wrap(agent, scope, host, node, object)?;
    }
    let handle = agent.heap_mut().persist(object);
    host.wrappers.borrow_mut().insert(node, handle);
    Ok(object)
}

/// Der Wrapper eines Knotens, den ein Konstruktor eben angelegt hat, mit
/// dem Prototyp von new.target (WebIDL, *internally create a new object
/// implementing the interface*).
pub(crate) fn wrap_new<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    host: &WindowHost,
    interface: &'static Interface,
    node: NodeId,
) -> Completion<Local<'s>> {
    let (index, generation) = node.to_parts();
    let heap = agent.heap();
    let index = heap.local(scope, Value::number(f64::from(index)));
    let listeners = heap.local(scope, Value::UNDEFINED);
    let generation = heap.local(scope, Value::number(f64::from(generation)));
    let object = create_platform_object_for(
        agent,
        scope,
        call,
        interface,
        &[index, listeners, generation],
    )?;
    let handle = agent.heap_mut().persist(object);
    if let Some(old) = host.wrappers.borrow_mut().insert(node, handle) {
        agent.heap_mut().release(old);
    }
    Ok(object)
}

/// Bezahlt eine Änderung am Baum, bevor sie geschieht: die Vorfahren von
/// `parent` (Prüfungen, nächstes `select`), den Teilbaum von `node`
/// (Schritte beim Einfügen und Entfernen) und, stehen darin `option` oder
/// `selectedcontent`, für jedes die Bäume, in denen sein `select` liegen
/// kann.
pub(crate) fn charge_mutation(
    agent: &Agent,
    document: &Document,
    node: NodeId,
    parent: Option<NodeId>,
) -> Completion<()> {
    if let Some(parent) = parent {
        measure(agent, |work| document.measure_ancestors(parent, work))?;
    }
    charge_textarea(agent, document, parent.or_else(|| document.parent(node)))?;
    let tree = measure(agent, |work| document.measure_tree(node, work))?;
    if tree.options == 0 {
        return Ok(());
    }
    measure(agent, |work| document.measure_ancestors(node, work))?;
    let mut nodes = 0usize;
    let roots = [
        Some(document.root_of(node)),
        parent.map(|parent| document.root_of(parent)),
    ];
    for root in roots.into_iter().flatten() {
        let size = measure(agent, |work| document.measure_tree(root, work))?;
        nodes = nodes.saturating_add(size.nodes);
    }
    spend_nodes(agent, tree.options.saturating_mul(nodes))
}

/// Ist `parent` ein `textarea`, bezahlt das seine Kinder: Ändern sie
/// sich, rechnet es seinen Wert für die Auswahl neu aus.
fn charge_textarea(agent: &Agent, document: &Document, parent: Option<NodeId>) -> Completion<()> {
    if let Some(parent) = parent
        && document
            .element(parent)
            .is_some_and(|element| element.is_html("textarea"))
    {
        measure(agent, |work| document.measure_children(parent, work))?;
        let units = document.children(parent).fold(0usize, |sum, child| {
            sum.saturating_add(document.data(child).map_or(0, DomString::len))
        });
        spend_units(agent, units)?;
    }
    Ok(())
}

/// Nach einem Algorithmus, der den Baum oder Daten ändert: bezahlt neue
/// Knoten aus [`crate::DOM_BYTES`], räumt die Frames ab, die das Dokument
/// verließen, bereitet die `script` vor und legt die Frames an, die es
/// dabei gemeldet hat; eingebettete Skripte laufen gleich
/// ([`crate::script::inserted`]). Danach kann JavaScript gelaufen sein,
/// also hält der Aufrufer dabei keine Anleihe am Dokument. Ist der
/// Speicher erschöpft, fallen die gemeldeten Skripte und neuen Frames weg;
/// die Frames, die gingen, räumt der nächste Aufruf ab.
pub(crate) fn finish_mutation(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
) -> Completion<()> {
    if let Err(abrupt) = host.charge_growth() {
        drop(host.document.borrow_mut().take_post_connection());
        return Err(abrupt);
    }
    // Die Mikroaufgabe für `slotchange` kommt vor allem, was Skripte
    // dabei einreihen.
    if let Err(abrupt) = slots::queue_slot_changes(agent, scope, host) {
        drop(host.document.borrow_mut().take_post_connection());
        return Err(abrupt);
    }
    // Was das Nachrechnen formularzugeordneter Custom Elements besuchte.
    let work = host.document.borrow().take_form_associated_work();
    if let Err(abrupt) = spend_nodes(agent, usize::try_from(work).unwrap_or(usize::MAX)) {
        drop(host.document.borrow_mut().take_post_connection());
        return Err(abrupt);
    }
    run_post_connection(agent, scope, host)
}

/// Zählt den Unterschied zwischen alten und neuen Daten eines Knotens
/// gegen [`crate::DOM_BYTES`]: Die alten Daten sind danach frei.
pub(crate) fn charge_data_change(host: &WindowHost, old: usize, new: usize) -> Completion<()> {
    let units = |count: usize| u64::try_from(count).unwrap_or(u64::MAX).saturating_mul(2);
    match new.checked_sub(old) {
        Some(more) => host.charge_dom_bytes(units(more)),
        None => {
            host.credit_dom_bytes(units(old.saturating_sub(new)));
            Ok(())
        }
    }
}

/// Setzt die Daten eines Zeichenknotens und zählt den Unterschied gegen
/// [`crate::DOM_BYTES`]. Ist der Knoten Kind eines `script`, kann das
/// Skript danach laufen.
pub(crate) fn replace_data(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    node: NodeId,
    value: DomString,
) -> Completion<()> {
    let old = host.document.borrow().data(node).map_or(0, DomString::len);
    {
        let document = host.document.borrow();
        charge_textarea(agent, &document, document.parent(node))?;
    }
    charge_data_change(host, old, value.len())?;
    host.document.borrow_mut().set_data(node, value);
    finish_mutation(agent, scope, host)
}

/// *replace data* (DOM §4.10) an einem Zeichenknoten: höchstens `count`
/// Codeeinheiten ab `offset` durch `data`. Hinter dem Ende wirft es
/// `IndexSizeError`. Die neuen Daten entstehen als Kopie, also kostet es
/// Quote nach ihrer Länge, und der Unterschied zählt gegen
/// [`crate::DOM_BYTES`].
pub(crate) fn replace_data_at(
    agent: &mut Agent,
    scope: &Scope,
    call: &BuiltinCall<'_, '_>,
    host: &Rc<WindowHost>,
    node: NodeId,
    (offset, count): (u32, u32),
    data: &DomString,
) -> Completion<()> {
    let old = host.document.borrow().data(node).map_or(0, DomString::len);
    let offset = usize::try_from(offset).unwrap_or(usize::MAX);
    if offset > old {
        return Err(throw_dom_error(
            agent,
            scope,
            call.realm,
            mb_dom::DomError::IndexSize,
        ));
    }
    let count = usize::try_from(count)
        .unwrap_or(usize::MAX)
        .min(old.saturating_sub(offset));
    let new = old.saturating_sub(count).saturating_add(data.len());
    spend_units(agent, old.saturating_add(new))?;
    {
        let document = host.document.borrow();
        charge_textarea(agent, &document, document.parent(node))?;
    }
    charge_data_change(host, old, new)?;
    let result = host
        .document
        .borrow_mut()
        .replace_data(node, offset, count, data);
    match result {
        Ok(_) => finish_mutation(agent, scope, host),
        Err(error) => Err(throw_dom_error(agent, scope, call.realm, error)),
    }
}

/// Wie [`wrap`], *null* für `None`.
pub(crate) fn wrap_option<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    host: &WindowHost,
    node: Option<NodeId>,
) -> Completion<Local<'s>> {
    match node {
        Some(node) => wrap(agent, scope, host, node),
        None => Ok(null(agent, scope)),
    }
}

/// Der Knoten hinter einem Wrapper, `None` für andere Werte.
pub(crate) fn node_of(agent: &Agent, scope: &Scope, value: Local<'_>) -> Option<NodeId> {
    if !implements(agent, value, &NODE) {
        return None;
    }
    let part = |index| {
        let number = agent
            .heap()
            .get(slot(agent, scope, value, index))
            .as_number()?;
        // Die Plätze schreibt nur `wrap`, mit Werten aus `u32`.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        Some(number as u32)
    };
    Some(NodeId::from_parts(part(INDEX)?, part(GENERATION)?))
}

/// `this` als Knoten von `interface`, mit dem Host.
pub(crate) fn this_node(
    agent: &mut Agent,
    scope: &Scope,
    call: &BuiltinCall<'_, '_>,
    interface: &'static Interface,
) -> Completion<(Rc<WindowHost>, NodeId)> {
    let this = this_object(agent, scope, call, interface)?;
    let node = node_of(agent, scope, this).ok_or_else(|| throw_type_error(agent))?;
    Ok((window_host(agent)?, node))
}

/// Ein Argument vom Typ `Node`.
pub(crate) fn node_argument(
    agent: &mut Agent,
    scope: &Scope,
    value: Local<'_>,
) -> Completion<NodeId> {
    node_of(agent, scope, value).ok_or_else(|| throw_type_error(agent))
}

/// Ein Argument vom Typ `Node?`.
pub(crate) fn nullable_node_argument(
    agent: &mut Agent,
    scope: &Scope,
    value: Local<'_>,
) -> Completion<Option<NodeId>> {
    if idl::is_nullish(agent, value) {
        return Ok(None);
    }
    node_argument(agent, scope, value).map(Some)
}

// Attribute

/// Ein Getter, der aus Dokument und Knoten einen anderen Knoten liest.
fn related<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    find: fn(&Document, NodeId) -> Option<NodeId>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &NODE)?;
    let found = find(&host.document.borrow(), node);
    wrap_option(agent, scope, &host, found)
}

fn get_node_type<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &NODE)?;
    let kind = host.document.borrow().kind(node);
    let value = match kind {
        Some(NodeKind::Element) => 1,
        Some(NodeKind::Attribute) => 2,
        Some(NodeKind::Text) => 3,
        Some(NodeKind::CdataSection) => 4,
        Some(NodeKind::ProcessingInstruction) => 7,
        Some(NodeKind::Comment) => 8,
        Some(NodeKind::Document) => 9,
        Some(NodeKind::DocumentType) => 10,
        Some(NodeKind::DocumentFragment) => 11,
        None => return Err(throw_type_error(agent)),
    };
    Ok(number(agent, scope, f64::from(value)))
}

fn get_node_name<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &NODE)?;
    let name = {
        let document = host.document.borrow();
        match document.kind(node) {
            Some(NodeKind::Element) => html_uppercased_qualified_name(&document, node),
            Some(NodeKind::Text) => DomString::from("#text"),
            Some(NodeKind::CdataSection) => DomString::from("#cdata-section"),
            Some(NodeKind::ProcessingInstruction) => {
                document.target(node).cloned().unwrap_or_default()
            }
            Some(NodeKind::Comment) => DomString::from("#comment"),
            Some(NodeKind::Document) => DomString::from("#document"),
            Some(NodeKind::DocumentType) => document
                .doctype(node)
                .map(|doctype| doctype.name.clone())
                .unwrap_or_default(),
            Some(NodeKind::DocumentFragment) => DomString::from("#document-fragment"),
            Some(NodeKind::Attribute) => attr_name(&document, node).unwrap_or_default(),
            None => DomString::default(),
        }
    };
    dom_string_value(agent, scope, &name)
}

/// `baseURI`: die Basis-URL des Dokuments.
fn get_base_uri<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &NODE)?;
    let base = host.base_of(node).serialize(false);
    str_value(agent, scope, &base)
}

fn get_is_connected<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &NODE)?;
    let document = host.document.borrow();
    measure(agent, |work| document.measure_ancestors(node, work))?;
    let connected = document.is_connected(node);
    drop(document);
    Ok(boolean(agent, scope, connected))
}

/// `ownerDocument`: das Dokument des Knotens (*node document*), für ein
/// Dokument *null*.
fn get_owner_document<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    related(agent, scope, call, |document, node| {
        (document.kind(node) != Some(NodeKind::Document))
            .then(|| document.node_document(node))
            .flatten()
    })
}

/// `getRootNode(options)`: die Wurzel des eigenen Baums, mit `composed`
/// die über alle Shadow Roots hinweg (*shadow-including root*).
fn get_root_node<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &NODE)?;
    let options = call.argument(agent, scope, 0);
    let composed = match idl::dictionary_member(agent, scope, options, "composed")? {
        Some(composed) => idl::to_boolean(agent, composed),
        None => false,
    };
    let root = {
        let document = host.document.borrow();
        measure(agent, |work| document.measure_ancestors(node, work))?;
        document.get_root_node(node, composed)
    };
    wrap_option(agent, scope, &host, Some(root))
}

fn get_parent_node<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    related(agent, scope, call, Document::parent)
}

fn get_parent_element<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    related(agent, scope, call, |document, node| {
        document
            .parent(node)
            .filter(|&parent| document.kind(parent) == Some(NodeKind::Element))
    })
}

/// `childNodes`: immer dieselbe lebende Liste der Kinder.
fn get_child_nodes<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &NODE)?;
    collection(agent, scope, &host, node, Members::ChildNodes)
}

fn has_child_nodes<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &NODE)?;
    let has = host.document.borrow().first_child(node).is_some();
    Ok(boolean(agent, scope, has))
}

fn get_first_child<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    related(agent, scope, call, Document::first_child)
}

fn get_last_child<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    related(agent, scope, call, Document::last_child)
}

fn get_previous_sibling<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    related(agent, scope, call, Document::previous_sibling)
}

fn get_next_sibling<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    related(agent, scope, call, Document::next_sibling)
}

/// `nodeValue`: die Daten eines Zeichenknotens, der Wert eines Attr,
/// sonst *null*.
fn get_node_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &NODE)?;
    let value = {
        let document = host.document.borrow();
        document
            .data(node)
            .or_else(|| document.attr_value(node))
            .cloned()
    };
    nullable_string(agent, scope, value.as_ref())
}

/// `nodeValue = value`: ändert die Daten eines Zeichenknotens oder den
/// Wert eines Attr (*set an existing attribute value*); *null* gilt als
/// leere Zeichenkette.
fn set_node_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &NODE)?;
    require_arguments(agent, call, 1)?;
    let value = call.argument(agent, scope, 0);
    let value = to_nullable_dom_string(agent, scope, value)?.unwrap_or_default();
    let kind = host.document.borrow().kind(node);
    if kind == Some(NodeKind::Attribute) {
        set_existing_value(agent, scope, &host, node, value)?;
    } else if host.document.borrow().data(node).is_some() {
        replace_data(agent, scope, &host, node, value)?;
    }
    Ok(idl::undefined(agent, scope))
}

fn get_text_content<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &NODE)?;
    let value = {
        let document = host.document.borrow();
        measure(agent, |work| document.measure_tree(node, work))?;
        document.text_content(node)
    };
    nullable_string(agent, scope, value.as_ref())
}

fn set_text_content<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &NODE)?;
    require_arguments(agent, call, 1)?;
    let value = call.argument(agent, scope, 0);
    let value = to_nullable_dom_string(agent, scope, value)?.unwrap_or_default();
    let kind = host.document.borrow().kind(node);
    match kind {
        Some(NodeKind::Element | NodeKind::DocumentFragment) => {
            charge_mutation(agent, &host.document.borrow(), node, Some(node))?;
            host.document.borrow_mut().set_text_content(node, value);
            finish_mutation(agent, scope, &host)?;
        }
        Some(
            NodeKind::Text
            | NodeKind::CdataSection
            | NodeKind::Comment
            | NodeKind::ProcessingInstruction,
        ) => replace_data(agent, scope, &host, node, value)?,
        Some(NodeKind::Attribute) => set_existing_value(agent, scope, &host, node, value)?,
        _ => {}
    }
    Ok(idl::undefined(agent, scope))
}

// Operationen

/// `normalize()`: Den Teilbaum zu durchlaufen und Daten zusammenzulegen
/// kostet nach seinen Knoten und Codeeinheiten; was die verbliebenen
/// Textknoten dazubekommen, zählt gegen [`crate::DOM_BYTES`].
fn normalize<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &NODE)?;
    let size = {
        let document = host.document.borrow();
        measure(agent, |work| document.measure_tree(node, work))?
    };
    spend_units(agent, size.units)?;
    let grown = host.document.borrow_mut().normalize(node);
    charge_data_change(&host, 0, grown)?;
    finish_mutation(agent, scope, &host)?;
    Ok(idl::undefined(agent, scope))
}

/// `cloneNode(subtree)`. Ein Dokument lässt sich noch nicht klonen, weil
/// es nur ein Dokument je Seite gibt; das wirft *NotSupportedError*.
fn clone_node<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &NODE)?;
    let subtree = optional_boolean(agent, call, 0);
    clone(agent, scope, call, &host, node, subtree, None)
}

/// *clone a node* für `cloneNode` und `importNode`: Was die Kopie kostet,
/// wird vorher geprüft und bezahlt. Die Kopie gehört zu `document`, ohne
/// es zum Dokument von `node`. Die Kopie eines Dokuments ist ein neues
/// Dokument mit derselben URL. Kopien mit einer Definition bekommen ein
/// Upgrade in der *element queue* des Aufrufers.
pub(crate) fn clone<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    host: &WindowHost,
    node: NodeId,
    subtree: bool,
    document: Option<NodeId>,
) -> Completion<Local<'s>> {
    let size = {
        let document = host.document.borrow();
        measure(agent, |work| document.measure_clone(node, subtree, work))?
    };
    // Kopien von `option` in einer Kopie ihres `select` suchen beim
    // Einfügen ihr `select` und dessen Optionen.
    spend_nodes(agent, size.options.saturating_mul(size.nodes))?;
    // Zu große Kopien gar nicht erst anlegen; bezahlt wird danach, was
    // wirklich neu ist.
    host.check_dom_bytes(tree_bytes(size))?;
    let clone = {
        let mut store = host.document.borrow_mut();
        match document {
            Some(document) => store.clone_node_into(node, subtree, document),
            None => store.clone_node(node, subtree),
        }
    };
    host.charge_growth()?;
    // *clone a single node* reiht für Kopien mit Definition ein Upgrade ein.
    super::custom_elements::enqueue_tree_reactions(agent, scope, host)?;
    match clone {
        Some(clone) => {
            if host.document.borrow().kind(clone) == Some(NodeKind::Document) {
                host.set_other_document_url(clone, host.document_url(node));
            }
            wrap_option(agent, scope, host, Some(clone))
        }
        None => Err(throw_dom_error(
            agent,
            scope,
            call.realm,
            mb_dom::DomError::NotSupported,
        )),
    }
}

/// `isEqualNode(otherNode)`: Der Vergleich kostet wie ein Durchlauf durch
/// beide Bäume, mit den verglichenen Namen und Daten.
fn is_equal_node<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &NODE)?;
    require_arguments(agent, call, 1)?;
    let other = call.argument(agent, scope, 0);
    let other = nullable_node_argument(agent, scope, other)?;
    let equal = match other {
        Some(other) => {
            let document = host.document.borrow();
            measure(agent, |work| document.is_equal_node(node, other, work))?
        }
        None => false,
    };
    Ok(boolean(agent, scope, equal))
}

fn is_same_node<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (_, node) = this_node(agent, scope, call, &NODE)?;
    require_arguments(agent, call, 1)?;
    let other = call.argument(agent, scope, 0);
    let other = nullable_node_argument(agent, scope, other)?;
    Ok(boolean(agent, scope, other == Some(node)))
}

/// `lookupPrefix(namespace)`: das Präfix, das für den Namensraum gilt;
/// ohne oder mit leerem Namensraum *null*.
fn lookup_prefix<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &NODE)?;
    require_arguments(agent, call, 1)?;
    let namespace = call.argument(agent, scope, 0);
    let namespace = to_nullable_dom_string(agent, scope, namespace)?;
    let Some(namespace) = namespace.filter(|namespace| !namespace.is_empty()) else {
        return Ok(null(agent, scope));
    };
    let prefix = {
        let document = host.document.borrow();
        measure(agent, |work| {
            document.locate_namespace_prefix(node, &namespace, &mut || work(1))
        })?
    };
    nullable_string(agent, scope, prefix.as_ref())
}

/// `lookupNamespaceURI(prefix)`: der Namensraum, an den das Präfix (leer
/// oder *null*: der Standardnamensraum) gebunden ist.
fn lookup_namespace_uri<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &NODE)?;
    require_arguments(agent, call, 1)?;
    let prefix = call.argument(agent, scope, 0);
    let prefix = to_nullable_dom_string(agent, scope, prefix)?;
    let prefix = prefix.filter(|prefix| !prefix.is_empty());
    let namespace = {
        let document = host.document.borrow();
        measure(agent, |work| {
            document.locate_namespace(node, prefix.as_ref(), &mut || work(1))
        })?
    };
    nullable_string(agent, scope, namespace.as_ref())
}

/// `isDefaultNamespace(namespace)`: ob er der Standardnamensraum ist; der
/// leere String steht für *null*.
fn is_default_namespace<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &NODE)?;
    require_arguments(agent, call, 1)?;
    let namespace = call.argument(agent, scope, 0);
    let namespace = to_nullable_dom_string(agent, scope, namespace)?;
    let namespace = namespace.filter(|namespace| !namespace.is_empty());
    let default = {
        let document = host.document.borrow();
        measure(agent, |work| {
            document.locate_namespace(node, None, &mut || work(1))
        })?
    };
    Ok(boolean(agent, scope, default == namespace))
}

/// `compareDocumentPosition(other)`: kostet nach den Vorfahren beider und
/// den Geschwistern, die es vergleicht.
fn compare_document_position<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &NODE)?;
    require_arguments(agent, call, 1)?;
    let other = call.argument(agent, scope, 0);
    let other = node_argument(agent, scope, other)?;
    let position = {
        let document = host.document.borrow();
        measure(agent, |work| {
            document.compare_document_position(node, other, work)
        })?
    };
    Ok(number(agent, scope, f64::from(position)))
}

fn contains<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &NODE)?;
    require_arguments(agent, call, 1)?;
    let other = call.argument(agent, scope, 0);
    let other = nullable_node_argument(agent, scope, other)?;
    let contains = match other {
        Some(other) => {
            let document = host.document.borrow();
            measure(agent, |work| document.measure_ancestors(other, work))?;
            document.is_inclusive_ancestor(node, other)
        }
        None => false,
    };
    Ok(boolean(agent, scope, contains))
}

/// Gibt den Wrapper von `result` zurück oder wirft den Fehler des DOM.
fn node_result<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    host: &WindowHost,
    result: Result<NodeId, mb_dom::DomError>,
) -> Completion<Local<'s>> {
    match result {
        Ok(node) => wrap_option(agent, scope, host, Some(node)),
        Err(error) => Err(throw_dom_error(agent, scope, call.realm, error)),
    }
}

fn insert_before<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, parent) = this_node(agent, scope, call, &NODE)?;
    require_arguments(agent, call, 2)?;
    let node = call.argument(agent, scope, 0);
    let node = node_argument(agent, scope, node)?;
    let child = call.argument(agent, scope, 1);
    let child = nullable_node_argument(agent, scope, child)?;
    charge_mutation(agent, &host.document.borrow(), node, Some(parent))?;
    let result = host.document.borrow_mut().pre_insert(node, parent, child);
    finish_mutation(agent, scope, &host)?;
    node_result(agent, scope, call, &host, result)
}

fn append_child<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, parent) = this_node(agent, scope, call, &NODE)?;
    require_arguments(agent, call, 1)?;
    let node = call.argument(agent, scope, 0);
    let node = node_argument(agent, scope, node)?;
    charge_mutation(agent, &host.document.borrow(), node, Some(parent))?;
    let result = host.document.borrow_mut().pre_insert(node, parent, None);
    finish_mutation(agent, scope, &host)?;
    node_result(agent, scope, call, &host, result)
}

fn replace_child<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, parent) = this_node(agent, scope, call, &NODE)?;
    require_arguments(agent, call, 2)?;
    let node = call.argument(agent, scope, 0);
    let node = node_argument(agent, scope, node)?;
    let child = call.argument(agent, scope, 1);
    let child = node_argument(agent, scope, child)?;
    {
        let document = host.document.borrow();
        charge_mutation(agent, &document, node, Some(parent))?;
        charge_mutation(agent, &document, child, None)?;
    }
    let result = host
        .document
        .borrow_mut()
        .replace_child(child, node, parent);
    finish_mutation(agent, scope, &host)?;
    node_result(agent, scope, call, &host, result)
}

fn remove_child<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, parent) = this_node(agent, scope, call, &NODE)?;
    require_arguments(agent, call, 1)?;
    let child = call.argument(agent, scope, 0);
    let child = node_argument(agent, scope, child)?;
    charge_mutation(agent, &host.document.borrow(), child, None)?;
    let result = host.document.borrow_mut().pre_remove(child, parent);
    finish_mutation(agent, scope, &host)?;
    node_result(agent, scope, call, &host, result)
}
