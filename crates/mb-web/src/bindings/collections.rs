//! `NodeList` und `HTMLCollection` (DOM Standard, Abschnitt 4.2.10), die
//! lebenden Sammlungen von `childNodes`, `children` und
//! `getElementsBy…`:
//!
//! ```webidl
//! [Exposed=Window]
//! interface NodeList {
//!   getter Node? item(unsigned long index);
//!   readonly attribute unsigned long length;
//!   iterable<Node>;
//! };
//!
//! [Exposed=Window, LegacyUnenumerableNamedProperties]
//! interface HTMLCollection {
//!   readonly attribute unsigned long length;
//!   getter Element? item(unsigned long index);
//!   getter Element? namedItem(DOMString name);
//! };
//! ```
//!
//! Eine Sammlung ist eine Wurzel und ein Filter ([`Members`]); dazu
//! gehören auch `document.images`, `forms` und die anderen Sammlungen des
//! Dokuments und `getElementsByName`. Der Host
//! hält zu jedem Paar genau einen Wrapper ([`collection`]), so lange wie
//! die Wrapper der Knoten; also gilt `a.childNodes === a.childNodes`, und
//! `getElementsByTagName` mit demselben Namen gibt dieselbe Sammlung.
//! Jede neue Sammlung zählt gegen [`crate::DOM_BYTES`].
//!
//! `querySelectorAll` gibt dagegen ein festes `NodeList` ([`static_list`]).
//! Seine Knoten liegen als Zahlen in einer internen Zelle im Heap von mb-js;
//! der Garbage Collector gibt sie mit dem Wrapper frei, und der Host merkt
//! sich nichts.
//!
//! Die Elemente einer Sammlung rechnet die Seite aus, wenn ein Skript sie
//! liest, und hält die letzten [`RECENT`] Listen vor, solange sich weder
//! Baum noch Attribute ändern ([`mb_dom::Document::tree_version`]). Eine
//! Schleife über `length` und Indizes geht so nur einmal durch den Baum.
//! Das Ausrechnen kostet Quote wie jeder Durchlauf eines Bindings.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;

use mb_base::DomString;
use mb_dom::{ElementFilter, NodeId};
use mb_js::agent::{Abrupt, Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::heap::{Local, Persistent, Scope};
use mb_js::platform::idl::{self, Integer};
use mb_js::platform::{
    Attribute, Indexed, Interface, Named, create_platform_object, illegal_constructor, slot,
    this_object, throw_type_error,
};
use mb_js::value::Value;

use super::event_target::realm_of;
use super::node::wrap;
use super::{
    cell_len, cell_number, cell_set_number, entry, interface_object, is_cell, measure, new_cell,
    null, number, require_arguments, spend_nodes, spend_units, to_dom_string,
};
use crate::script::host::{WindowHost, window_host};

/// So viele ausgerechnete Listen hält die Seite vor. Festgelegt von diesem
/// Browser.
const RECENT: usize = 8;

/// So viele Bytes zählt eine neue Sammlung gegen [`crate::DOM_BYTES`],
/// ohne den Text ihres Filters: Wrapper, Eintrag und Schlüssel, großzügig
/// gerundet. Festgelegt von diesem Browser.
const COLLECTION_BYTES: u64 = 128;

/// Der Platz mit der Nummer einer lebenden Sammlung oder der Zelle mit den
/// Knoten eines festen `NodeList`.
const ID: usize = 0;

/// Was eine Sammlung enthält.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Members {
    /// Alle Kinder der Wurzel (`childNodes`, ein `NodeList`).
    ChildNodes,
    /// Elemente nach einem Filter (eine `HTMLCollection`).
    Elements(ElementFilter),
    /// Elemente nach einem Filter als `NodeList` (`getElementsByName`).
    ElementNodes(ElementFilter),
}

impl Members {
    /// Die Codeeinheiten im Filter.
    fn units(&self) -> usize {
        let (Members::Elements(filter) | Members::ElementNodes(filter)) = self else {
            return 0;
        };
        match filter {
            ElementFilter::Children | ElementFilter::Html { .. } => 0,
            ElementFilter::QualifiedName(text)
            | ElementFilter::ClassNames(text)
            | ElementFilter::Name(text) => text.len(),
            ElementFilter::NamespaceAndLocalName {
                namespace,
                local_name,
            } => namespace
                .as_ref()
                .map_or(0, DomString::len)
                .saturating_add(local_name.len()),
        }
    }
}

/// Eine Sammlung, die es schon gibt.
struct Entry {
    root: NodeId,
    members: Members,
    /// Ihr Wrapper; er lebt so lange wie der Realm.
    wrapper: Persistent,
}

/// Die benannten Elemente einer `HTMLCollection`.
struct NamedItems {
    /// Die unterstützten Namen in Reihenfolge.
    order: Vec<DomString>,
    by_name: BTreeMap<DomString, NodeId>,
}

/// Eine ausgerechnete Liste.
struct Computed {
    id: usize,
    /// [`mb_dom::Document::tree_version`], als sie entstand.
    version: u64,
    nodes: Rc<[NodeId]>,
    /// Die Namen, sobald jemand nach einem gefragt hat.
    named: Option<Rc<NamedItems>>,
}

/// Die Sammlungen einer Seite.
#[derive(Default)]
pub(crate) struct Collections {
    by_key: BTreeMap<(NodeId, Members), usize>,
    entries: Vec<Entry>,
    /// Die zuletzt ausgerechneten Listen, die jüngste vorn.
    recent: VecDeque<Computed>,
}

static LIST_OBJECT: Builtin = interface_object("NodeList", 0, illegal_constructor);
static LIST_LENGTH_GETTER: Builtin = entry("get length", 0, get_list_length);
static LIST_ATTRIBUTES: [Attribute; 1] = [Attribute::readonly("length", &LIST_LENGTH_GETTER)];
static LIST_OPERATIONS: [Builtin; 1] = [entry("item", 1, list_item)];
static INDEXED: Indexed = Indexed {
    length: indexed_length,
    getter: indexed_item,
};

/// Die Schnittstelle `NodeList`.
pub(crate) static NODE_LIST: Interface = Interface {
    attributes: &LIST_ATTRIBUTES,
    operations: &LIST_OPERATIONS,
    indexed: Some(&INDEXED),
    value_iterable: true,
    ..Interface::new("NodeList", &LIST_OBJECT)
};

static COLLECTION_OBJECT: Builtin = interface_object("HTMLCollection", 0, illegal_constructor);
static COLLECTION_LENGTH_GETTER: Builtin = entry("get length", 0, get_collection_length);
static COLLECTION_ATTRIBUTES: [Attribute; 1] =
    [Attribute::readonly("length", &COLLECTION_LENGTH_GETTER)];
static COLLECTION_OPERATIONS: [Builtin; 2] = [
    entry("item", 1, collection_item),
    entry("namedItem", 1, named_item),
];
static NAMED: Named = Named {
    names: supported_names,
    getter: named_getter,
    setter: None,
    deleter: None,
    unenumerable: true,
    override_builtins: false,
};

/// Die Schnittstelle `HTMLCollection`.
pub(crate) static HTML_COLLECTION: Interface = Interface {
    attributes: &COLLECTION_ATTRIBUTES,
    operations: &COLLECTION_OPERATIONS,
    indexed: Some(&INDEXED),
    named: Some(&NAMED),
    ..Interface::new("HTMLCollection", &COLLECTION_OBJECT)
};

/// Die Sammlung mit `members` unter `root`: beim ersten Mal neu, danach
/// immer dieselbe.
pub(crate) fn collection<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    host: &WindowHost,
    root: NodeId,
    members: Members,
) -> Completion<Local<'s>> {
    let key = (root, members);
    let existing = host.collections.borrow().by_key.get(&key).copied();
    if let Some(id) = existing {
        let collections = host.collections.borrow();
        if let Some(entry) = collections.entries.get(id) {
            let heap = agent.heap();
            return Ok(heap.local(scope, heap.get_persistent(&entry.wrapper)));
        }
    }
    let units = u64::try_from(key.1.units()).unwrap_or(u64::MAX);
    host.charge_dom_bytes(COLLECTION_BYTES.saturating_add(units.saturating_mul(2)))?;
    let id = host.collections.borrow().entries.len();
    let number_id = u32::try_from(id).map_err(|_| Abrupt::OutOfMemory)?;
    let realm = realm_of(agent, host)?;
    let interface = match key.1 {
        Members::ChildNodes | Members::ElementNodes(_) => &NODE_LIST,
        Members::Elements(_) => &HTML_COLLECTION,
    };
    let id_value = agent
        .heap()
        .local(scope, Value::number(f64::from(number_id)));
    let object = create_platform_object(agent, scope, realm, interface, &[id_value])?;
    let wrapper = agent.heap_mut().persist(object);
    let mut collections = host.collections.borrow_mut();
    collections.entries.push(Entry {
        root,
        members: key.1.clone(),
        wrapper,
    });
    collections.by_key.insert(key, id);
    Ok(object)
}

/// Ein festes `NodeList` mit `nodes` (`querySelectorAll`): ein neues
/// Objekt, dessen Knoten sich nicht mehr ändern.
pub(crate) fn static_list<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    host: &WindowHost,
    nodes: &[NodeId],
) -> Completion<Local<'s>> {
    let realm = realm_of(agent, host)?;
    let len = nodes.len().checked_mul(2).ok_or(Abrupt::OutOfMemory)?;
    let cell = new_cell(agent, scope, len)?;
    for (position, node) in nodes.iter().enumerate() {
        let (index, generation) = node.to_parts();
        let at = position.saturating_mul(2);
        cell_set_number(agent, cell, at, f64::from(index));
        cell_set_number(agent, cell, at.saturating_add(1), f64::from(generation));
    }
    create_platform_object(agent, scope, realm, &NODE_LIST, &[cell])
}

/// Was hinter einem Wrapper steht.
enum Source<'s> {
    /// Die Nummer einer lebenden Sammlung.
    Live(usize),
    /// Die Zelle eines festen `NodeList`.
    Static(Local<'s>),
}

fn source_of<'s>(agent: &mut Agent, scope: &'s Scope, object: Local<'_>) -> Completion<Source<'s>> {
    let value = slot(agent, scope, object, ID);
    if is_cell(agent, value) {
        return Ok(Source::Static(value));
    }
    id_of(agent, scope, object).map(Source::Live)
}

/// Die Nummer der Sammlung hinter `object`.
fn id_of(agent: &mut Agent, scope: &Scope, object: Local<'_>) -> Completion<usize> {
    let number = agent.heap().get(slot(agent, scope, object, ID)).as_number();
    // Den Platz schreibt nur `collection`, mit Werten aus `u32`.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let id = number.map(|number| number as u32);
    match id.and_then(|id| usize::try_from(id).ok()) {
        Some(id) => Ok(id),
        None => Err(throw_type_error(agent)),
    }
}

/// Die Knoten der Sammlung `id` jetzt, ausgerechnet oder vorgehalten.
fn nodes(agent: &Agent, host: &WindowHost, id: usize) -> Completion<Rc<[NodeId]>> {
    let document = host.document.borrow();
    let version = document.tree_version();
    let mut collections = host.collections.borrow_mut();
    if let Some(position) = collections.recent.iter().position(|item| item.id == id) {
        let item = collections.recent.remove(position);
        if let Some(item) = item.filter(|item| item.version == version) {
            let nodes = Rc::clone(&item.nodes);
            collections.recent.push_front(item);
            return Ok(nodes);
        }
    }
    // Eine Nummer aus `id_of` steht immer in `entries`.
    let entry = collections.entries.get(id).ok_or(Abrupt::OutOfMemory)?;
    let nodes: Vec<NodeId> = match &entry.members {
        Members::ChildNodes => {
            measure(agent, |work| document.measure_children(entry.root, work))?;
            document.children(entry.root).collect()
        }
        Members::Elements(filter) | Members::ElementNodes(filter) => measure(agent, |work| {
            document.filter_elements(entry.root, filter, work)
        })?,
    };
    let nodes: Rc<[NodeId]> = nodes.into();
    collections.recent.push_front(Computed {
        id,
        version,
        nodes: Rc::clone(&nodes),
        named: None,
    });
    collections.recent.truncate(RECENT);
    Ok(nodes)
}

/// Die benannten Elemente der Sammlung `id`.
fn named_items(agent: &Agent, host: &WindowHost, id: usize) -> Completion<Rc<NamedItems>> {
    let nodes = nodes(agent, host, id)?;
    // `nodes` hat die Liste eben nach vorn gelegt.
    if let Some(named) = host
        .collections
        .borrow()
        .recent
        .front()
        .and_then(|item| item.named.as_ref())
    {
        return Ok(Rc::clone(named));
    }
    spend_nodes(agent, nodes.len())?;
    let items = host.document.borrow().named_items(&nodes);
    let units = items
        .iter()
        .fold(0usize, |sum, (name, _)| sum.saturating_add(name.len()));
    spend_units(agent, units)?;
    let mut named = NamedItems {
        order: Vec::with_capacity(items.len()),
        by_name: BTreeMap::new(),
    };
    for (name, node) in items {
        named.order.push(name.clone());
        named.by_name.insert(name, node);
    }
    let named = Rc::new(named);
    if let Some(item) = host.collections.borrow_mut().recent.front_mut() {
        item.named = Some(Rc::clone(&named));
    }
    Ok(named)
}

/// Wie viele Knoten hinter einem Wrapper stehen.
fn length_of(agent: &mut Agent, scope: &Scope, object: Local<'_>) -> Completion<usize> {
    match source_of(agent, scope, object)? {
        Source::Live(id) => {
            let host = window_host(agent)?;
            Ok(nodes(agent, &host, id)?.len())
        }
        Source::Static(cell) => Ok(cell_len(agent, cell) / 2),
    }
}

/// Der Knoten am Index hinter einem Wrapper als Wrapper, `None` dahinter.
fn wrap_at<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    object: Local<'_>,
    index: u32,
) -> Completion<Option<Local<'s>>> {
    let host = window_host(agent)?;
    let Ok(index) = usize::try_from(index) else {
        return Ok(None);
    };
    let node = match source_of(agent, scope, object)? {
        Source::Live(id) => nodes(agent, &host, id)?.get(index).copied(),
        Source::Static(cell) => {
            let at = index.saturating_mul(2);
            let part = |at| {
                // Die Zelle schreibt nur `static_list`, mit Werten aus `u32`.
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                cell_number(agent, cell, at).map(|number| number as u32)
            };
            match (part(at), part(at.saturating_add(1))) {
                (Some(index), Some(generation)) => Some(NodeId::from_parts(index, generation)),
                _ => None,
            }
        }
    };
    let Some(node) = node else {
        return Ok(None);
    };
    let realm = realm_of(agent, &host)?;
    wrap(agent, scope, &host, realm, node).map(Some)
}

/// Die Länge als `unsigned long`.
fn length_value<'s>(agent: &Agent, scope: &'s Scope, length: usize) -> Local<'s> {
    let length = u32::try_from(length).unwrap_or(u32::MAX);
    number(agent, scope, f64::from(length))
}

// Indizierte und benannte Eigenschaften

fn indexed_length(agent: &mut Agent, scope: &Scope, object: Local<'_>) -> Completion<u32> {
    let length = length_of(agent, scope, object)?;
    Ok(u32::try_from(length).unwrap_or(u32::MAX))
}

fn indexed_item<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    object: Local<'_>,
    index: u32,
) -> Completion<Local<'s>> {
    let node = wrap_at(agent, scope, object, index)?;
    Ok(node.unwrap_or_else(|| idl::undefined(agent, scope)))
}

fn supported_names(
    agent: &mut Agent,
    scope: &Scope,
    object: Local<'_>,
) -> Completion<Vec<Vec<u16>>> {
    let id = id_of(agent, scope, object)?;
    let host = window_host(agent)?;
    let named = named_items(agent, &host, id)?;
    Ok(named
        .order
        .iter()
        .map(|name| name.code_units().collect())
        .collect())
}

fn named_getter<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    object: Local<'_>,
    name: &[u16],
) -> Completion<Option<Local<'s>>> {
    let id = id_of(agent, scope, object)?;
    let host = window_host(agent)?;
    let named = named_items(agent, &host, id)?;
    spend_units(agent, name.len())?;
    match named.by_name.get(&DomString::from_code_units(name)) {
        Some(&node) => {
            let realm = realm_of(agent, &host)?;
            wrap(agent, scope, &host, realm, node).map(Some)
        }
        None => Ok(None),
    }
}

// Attribute und Operationen

fn get_list_length<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &NODE_LIST)?;
    let length = length_of(agent, scope, this)?;
    Ok(length_value(agent, scope, length))
}

fn get_collection_length<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &HTML_COLLECTION)?;
    let length = length_of(agent, scope, this)?;
    Ok(length_value(agent, scope, length))
}

/// `item(index)`: Erst kommt das Argument, das JavaScript ausführen kann,
/// dann die Liste.
fn item<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    interface: &'static Interface,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, interface)?;
    require_arguments(agent, call, 1)?;
    let index = idl::to_unsigned_long(agent, scope, call.arguments[0], Integer::Wrap)?;
    let node = wrap_at(agent, scope, this, index)?;
    Ok(node.unwrap_or_else(|| null(agent, scope)))
}

fn list_item<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    item(agent, scope, call, &NODE_LIST)
}

fn collection_item<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    item(agent, scope, call, &HTML_COLLECTION)
}

/// `namedItem(key)`: das erste Element mit der ID oder dem Namen `key`.
fn named_item<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &HTML_COLLECTION)?;
    require_arguments(agent, call, 1)?;
    let key = to_dom_string(agent, scope, call.arguments[0])?;
    let id = id_of(agent, scope, this)?;
    let host = window_host(agent)?;
    let named = named_items(agent, &host, id)?;
    match named.by_name.get(&key) {
        Some(&node) => {
            let realm = realm_of(agent, &host)?;
            wrap(agent, scope, &host, realm, node)
        }
        None => Ok(null(agent, scope)),
    }
}
