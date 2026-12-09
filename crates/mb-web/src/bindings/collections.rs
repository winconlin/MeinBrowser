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
//! Baum noch Attribute noch die Auswahl einer `option` ändern
//! ([`mb_dom::Document::tree_version`]). Eine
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
    cell_len, cell_number, cell_set_number, dom_string_value, entry, interface_object, is_cell,
    measure, new_cell, null, number, require_arguments, spend_nodes, spend_units, to_dom_string,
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
    /// Elemente nach einem Filter als `NodeList` (`getElementsByName`,
    /// `labels`).
    ElementNodes(ElementFilter),
    /// Die Elemente eines `form` als `HTMLFormControlsCollection`
    /// (`form.elements`).
    FormControls,
    /// Die Optionen eines `select` als `HTMLOptionsCollection`
    /// (`select.options`).
    Options,
    /// Elemente nach einem Filter als `RadioNodeList`.
    Radio(ElementFilter),
}

impl Members {
    /// Die Codeeinheiten im Filter.
    fn units(&self) -> usize {
        let (Members::Elements(filter) | Members::ElementNodes(filter) | Members::Radio(filter)) =
            self
        else {
            return 0;
        };
        match filter {
            ElementFilter::Children
            | ElementFilter::Html { .. }
            | ElementFilter::FormElements
            | ElementFilter::Listed
            | ElementFilter::Labels
            | ElementFilter::Options
            | ElementFilter::SelectedOptions => 0,
            ElementFilter::QualifiedName(text)
            | ElementFilter::ClassNames(text)
            | ElementFilter::Name(text)
            | ElementFilter::FormNamed(text)
            | ElementFilter::FormNamedImages(text)
            | ElementFilter::WindowNamed(text) => text.len(),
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

/// Was ein Name am `window` bedeutet ([`window_named`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WindowNamed {
    /// Kein Element trägt ihn.
    None,
    /// Genau eins.
    One(NodeId),
    /// Mehrere; der Wert ist eine `HTMLCollection`.
    Many,
}

/// Ein nachgeschlagener Name am `window`.
struct WindowLookup {
    /// [`mb_dom::Document::tree_version`] beim Nachschlagen.
    version: u64,
    root: NodeId,
    name: DomString,
    found: WindowNamed,
}

/// Die Sammlungen einer Seite.
#[derive(Default)]
pub(crate) struct Collections {
    by_key: BTreeMap<(NodeId, Members), usize>,
    entries: Vec<Entry>,
    /// Die zuletzt ausgerechneten Listen, die jüngste vorn.
    recent: VecDeque<Computed>,
    /// Die zuletzt nachgeschlagenen Namen am `window`, der jüngste vorn.
    window_lookups: VecDeque<WindowLookup>,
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
        Members::FormControls => &HTML_FORM_CONTROLS_COLLECTION,
        Members::Options => &HTML_OPTIONS_COLLECTION,
        Members::Radio(_) => &RADIO_NODE_LIST,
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
        Members::Elements(filter) | Members::ElementNodes(filter) | Members::Radio(filter) => {
            measure(agent, |work| {
                document.filter_elements(entry.root, filter, work)
            })?
        }
        Members::FormControls => measure(agent, |work| {
            document.filter_elements(entry.root, &ElementFilter::FormElements, work)
        })?,
        Members::Options => measure(agent, |work| {
            document.filter_elements(entry.root, &ElementFilter::Options, work)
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

/// Die benannten Objekte des Fensters mit dem Namen `name` im Dokument
/// `root` (HTML §7.2.2.3), soweit sie Elemente sind. Ein Zugriff über den
/// Namen fragt oft mehrmals hintereinander (HasBinding, dann
/// GetBindingValue); darum hält die Seite die letzten [`RECENT`] Antworten
/// vor, solange sich der Baum nicht ändert. Das Ausrechnen geht einmal
/// durch das ganze Dokument und kostet wie eine Sammlung.
pub(crate) fn window_named(
    agent: &Agent,
    host: &WindowHost,
    root: NodeId,
    name: &DomString,
) -> Completion<WindowNamed> {
    spend_units(agent, name.len())?;
    let document = host.document.borrow();
    let version = document.tree_version();
    let mut collections = host.collections.borrow_mut();
    let lookups = &mut collections.window_lookups;
    lookups.retain(|lookup| lookup.version == version);
    if let Some(position) = lookups
        .iter()
        .position(|lookup| lookup.root == root && lookup.name == *name)
        && let Some(lookup) = lookups.remove(position)
    {
        let found = lookup.found;
        lookups.push_front(lookup);
        return Ok(found);
    }
    let filter = ElementFilter::WindowNamed(name.clone());
    let nodes = measure(agent, |work| document.filter_elements(root, &filter, work))?;
    let found = match nodes[..] {
        [] => WindowNamed::None,
        [node] => WindowNamed::One(node),
        _ => WindowNamed::Many,
    };
    lookups.push_front(WindowLookup {
        version,
        root,
        name: name.clone(),
        found,
    });
    lookups.truncate(RECENT);
    Ok(found)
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

// Die Sammlungen der Formulare (HTML, Abschnitte 2.6.2.2 und 2.6.2.3)

/// Die Knoten der Sammlung mit `members` unter `root`; beim ersten Mal
/// entsteht sie dafür.
pub(crate) fn members_of(
    agent: &mut Agent,
    scope: &Scope,
    host: &WindowHost,
    root: NodeId,
    members: Members,
) -> Completion<Rc<[NodeId]>> {
    let object = collection(agent, scope, host, root, members)?;
    let id = id_of(agent, scope, object)?;
    nodes(agent, host, id)
}

/// Die Wurzel der lebenden Sammlung hinter `object`.
fn root_of(
    agent: &mut Agent,
    scope: &Scope,
    host: &WindowHost,
    object: Local<'_>,
) -> Completion<NodeId> {
    let id = id_of(agent, scope, object)?;
    let root = host
        .collections
        .borrow()
        .entries
        .get(id)
        .map(|entry| entry.root);
    root.ok_or_else(|| throw_type_error(agent))
}

/// Das erste Element unter `nodes` mit der ID oder dem Namen `name`
/// (`namedItem` einer `HTMLCollection`); `None` für den leeren Namen.
pub(crate) fn first_named(
    agent: &Agent,
    host: &WindowHost,
    nodes: &[NodeId],
    name: &DomString,
) -> Completion<Option<NodeId>> {
    if name.is_empty() {
        return Ok(None);
    }
    spend_nodes(agent, nodes.len())?;
    spend_units(agent, nodes.len().saturating_mul(name.len()))?;
    let document = host.document.borrow();
    Ok(nodes
        .iter()
        .copied()
        .find(|&node| document.has_id_or_name(node, name)))
}

// HTMLFormControlsCollection

static CONTROLS_OBJECT: Builtin =
    interface_object("HTMLFormControlsCollection", 0, illegal_constructor);
static CONTROLS_OPERATIONS: [Builtin; 1] = [entry("namedItem", 1, controls_named_item)];
static CONTROLS_NAMED: Named = Named {
    names: supported_names,
    getter: controls_named_getter,
    setter: None,
    deleter: None,
    unenumerable: true,
    override_builtins: false,
};

/// Die Schnittstelle `HTMLFormControlsCollection` (`form.elements`):
///
/// ```webidl
/// [Exposed=Window]
/// interface HTMLFormControlsCollection : HTMLCollection {
///   getter (RadioNodeList or Element)? namedItem(DOMString name);
/// };
/// ```
pub(crate) static HTML_FORM_CONTROLS_COLLECTION: Interface = Interface {
    parent: Some(&HTML_COLLECTION),
    operations: &CONTROLS_OPERATIONS,
    named: Some(&CONTROLS_NAMED),
    ..Interface::new("HTMLFormControlsCollection", &CONTROLS_OBJECT)
};

/// `namedItem(name)` der Elemente eines Formulars: das eine Element mit
/// der ID oder dem Namen, bei mehreren eine lebende `RadioNodeList`.
fn controls_lookup<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    object: Local<'_>,
    name: DomString,
) -> Completion<Option<Local<'s>>> {
    if name.is_empty() {
        return Ok(None);
    }
    let host = window_host(agent)?;
    let root = root_of(agent, scope, &host, object)?;
    let id = id_of(agent, scope, object)?;
    let nodes = nodes(agent, &host, id)?;
    spend_nodes(agent, nodes.len())?;
    spend_units(agent, nodes.len().saturating_mul(name.len()))?;
    let found: Vec<NodeId> = {
        let document = host.document.borrow();
        nodes
            .iter()
            .copied()
            .filter(|&node| document.has_id_or_name(node, &name))
            .take(2)
            .collect()
    };
    match found.as_slice() {
        [] => Ok(None),
        [node] => {
            let realm = realm_of(agent, &host)?;
            wrap(agent, scope, &host, realm, *node).map(Some)
        }
        _ => collection(
            agent,
            scope,
            &host,
            root,
            Members::Radio(ElementFilter::FormNamed(name)),
        )
        .map(Some),
    }
}

fn controls_named_item<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &HTML_FORM_CONTROLS_COLLECTION)?;
    require_arguments(agent, call, 1)?;
    let name = to_dom_string(agent, scope, call.arguments[0])?;
    let found = controls_lookup(agent, scope, this, name)?;
    Ok(found.unwrap_or_else(|| null(agent, scope)))
}

fn controls_named_getter<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    object: Local<'_>,
    name: &[u16],
) -> Completion<Option<Local<'s>>> {
    spend_units(agent, name.len())?;
    controls_lookup(agent, scope, object, DomString::from_code_units(name))
}

// RadioNodeList

static RADIO_OBJECT: Builtin = interface_object("RadioNodeList", 0, illegal_constructor);
static RADIO_VALUE_GETTER: Builtin = entry("get value", 0, get_radio_value);
static RADIO_VALUE_SETTER: Builtin = entry("set value", 1, set_radio_value);
static RADIO_ATTRIBUTES: [Attribute; 1] = [Attribute::writable(
    "value",
    &RADIO_VALUE_GETTER,
    &RADIO_VALUE_SETTER,
)];

/// Die Schnittstelle `RadioNodeList`:
///
/// ```webidl
/// [Exposed=Window]
/// interface RadioNodeList : NodeList {
///   attribute DOMString value;
/// };
/// ```
pub(crate) static RADIO_NODE_LIST: Interface = Interface {
    parent: Some(&NODE_LIST),
    attributes: &RADIO_ATTRIBUTES,
    ..Interface::new("RadioNodeList", &RADIO_OBJECT)
};

/// Die Knoten einer `RadioNodeList` mit ihrem Host.
fn radio_nodes(
    agent: &mut Agent,
    scope: &Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<(Rc<WindowHost>, Rc<[NodeId]>)> {
    let this = this_object(agent, scope, call, &RADIO_NODE_LIST)?;
    let id = id_of(agent, scope, this)?;
    let host = window_host(agent)?;
    let nodes = nodes(agent, &host, id)?;
    spend_nodes(agent, nodes.len())?;
    Ok((host, nodes))
}

/// `value`: der Wert des ersten gewählten Radios, `on` ohne Attribut
/// `value`, sonst leer.
fn get_radio_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, nodes) = radio_nodes(agent, scope, call)?;
    let value = {
        let document = host.document.borrow();
        nodes
            .iter()
            .find(|&&node| document.is_input_of_type(node, "radio") && document.checkedness(node))
            .map(|&node| {
                document
                    .element(node)
                    .and_then(|element| element.attribute("value"))
                    .cloned()
                    .unwrap_or_else(|| DomString::from("on"))
            })
            .unwrap_or_default()
    };
    dom_string_value(agent, scope, &value)
}

/// `value = text`: wählt das erste Radio mit diesem Wert; `on` passt auch
/// zu einem ohne Attribut `value`.
fn set_radio_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    require_arguments(agent, call, 1)?;
    let (host, nodes) = radio_nodes(agent, scope, call)?;
    let value = to_dom_string(agent, scope, call.arguments[0])?;
    spend_units(agent, nodes.len().saturating_mul(value.len()))?;
    let on = value == *"on";
    let found = {
        let document = host.document.borrow();
        nodes.iter().copied().find(|&node| {
            document.is_input_of_type(node, "radio")
                && match document
                    .element(node)
                    .and_then(|element| element.attribute("value"))
                {
                    Some(own) => *own == value,
                    None => on,
                }
        })
    };
    if let Some(radio) = found {
        super::activation::check_radio(agent, &host, radio)?;
    }
    Ok(idl::undefined(agent, scope))
}

// HTMLOptionsCollection

static OPTIONS_OBJECT: Builtin = interface_object("HTMLOptionsCollection", 0, illegal_constructor);
static OPTIONS_LENGTH_GETTER: Builtin = entry("get length", 0, get_options_length);
static OPTIONS_LENGTH_SETTER: Builtin = entry("set length", 1, set_options_length);
static OPTIONS_SELECTED_INDEX_GETTER: Builtin =
    entry("get selectedIndex", 0, get_options_selected_index);
static OPTIONS_SELECTED_INDEX_SETTER: Builtin =
    entry("set selectedIndex", 1, set_options_selected_index);
static OPTIONS_ATTRIBUTES: [Attribute; 2] = [
    Attribute::writable("length", &OPTIONS_LENGTH_GETTER, &OPTIONS_LENGTH_SETTER),
    Attribute::writable(
        "selectedIndex",
        &OPTIONS_SELECTED_INDEX_GETTER,
        &OPTIONS_SELECTED_INDEX_SETTER,
    ),
];
static OPTIONS_OPERATIONS: [Builtin; 2] = [
    entry("add", 1, options_add),
    entry("remove", 1, options_remove),
];

/// Die Schnittstelle `HTMLOptionsCollection` (`select.options`); den
/// Setter für Indizes gibt es noch nicht:
///
/// ```webidl
/// [Exposed=Window]
/// interface HTMLOptionsCollection : HTMLCollection {
///   [CEReactions] attribute unsigned long length;
///   [CEReactions] setter undefined (unsigned long index, HTMLOptionElement? option);
///   [CEReactions] undefined add((HTMLOptionElement or HTMLOptGroupElement) element, optional (HTMLElement or long)? before = null);
///   [CEReactions] undefined remove(long index);
///   attribute long selectedIndex;
/// };
/// ```
pub(crate) static HTML_OPTIONS_COLLECTION: Interface = Interface {
    parent: Some(&HTML_COLLECTION),
    attributes: &OPTIONS_ATTRIBUTES,
    operations: &OPTIONS_OPERATIONS,
    ..Interface::new("HTMLOptionsCollection", &OPTIONS_OBJECT)
};

/// Der `select` hinter einem `HTMLOptionsCollection`.
fn options_select(
    agent: &mut Agent,
    scope: &Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<(Rc<WindowHost>, NodeId)> {
    let this = this_object(agent, scope, call, &HTML_OPTIONS_COLLECTION)?;
    let host = window_host(agent)?;
    let select = root_of(agent, scope, &host, this)?;
    Ok((host, select))
}

fn get_options_length<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &HTML_OPTIONS_COLLECTION)?;
    let length = length_of(agent, scope, this)?;
    Ok(length_value(agent, scope, length))
}

fn set_options_length<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, select) = options_select(agent, scope, call)?;
    require_arguments(agent, call, 1)?;
    let length = idl::to_unsigned_long(agent, scope, call.arguments[0], Integer::Wrap)?;
    super::forms::set_options_length(agent, scope, &host, select, length)?;
    Ok(idl::undefined(agent, scope))
}

fn get_options_selected_index<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, select) = options_select(agent, scope, call)?;
    super::forms::selected_index(agent, scope, &host, select)
}

fn set_options_selected_index<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, select) = options_select(agent, scope, call)?;
    require_arguments(agent, call, 1)?;
    let index = idl::to_long(agent, scope, call.arguments[0], Integer::Wrap)?;
    super::forms::set_selected_index(agent, scope, &host, select, index)?;
    Ok(idl::undefined(agent, scope))
}

fn options_add<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, select) = options_select(agent, scope, call)?;
    super::forms::add_option(agent, scope, call, &host, select)
}

fn options_remove<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, select) = options_select(agent, scope, call)?;
    require_arguments(agent, call, 1)?;
    let index = idl::to_long(agent, scope, call.arguments[0], Integer::Wrap)?;
    super::forms::remove_option(agent, scope, &host, select, index)?;
    Ok(idl::undefined(agent, scope))
}
