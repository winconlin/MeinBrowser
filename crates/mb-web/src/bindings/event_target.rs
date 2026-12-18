//! `EventTarget` (DOM Standard, Abschnitt 2.7) und der Versand von
//! Ereignissen (Abschnitt 2.9):
//!
//! ```webidl
//! [Exposed=*]
//! interface EventTarget {
//!   constructor();
//!   undefined addEventListener(DOMString type, EventListener? callback, optional (AddEventListenerOptions or boolean) options = {});
//!   undefined removeEventListener(DOMString type, EventListener? callback, optional (EventListenerOptions or boolean) options = {});
//!   boolean dispatchEvent(Event event);
//! };
//! callback interface EventListener {
//!   undefined handleEvent(Event event);
//! };
//! dictionary EventListenerOptions {
//!   boolean capture = false;
//! };
//! dictionary AddEventListenerOptions : EventListenerOptions {
//!   boolean passive;
//!   boolean once = false;
//!   AbortSignal signal;
//! };
//! ```
//!
//! Die Liste der Listener (*event listener list*) liegt am Platz
//! [`LISTENERS`] jedes Ziels als interne Zelle: im ersten Feld die Zahl der
//! Listener, dahinter die Listener, jeder selbst eine Zelle aus Art,
//! Callback und Flags. Angehängt wird an Ort und Stelle, solange Platz ist;
//! entfernt wird in eine neue Zelle. Ein Versand, der eine Liste mit ihrer
//! Länge zu Beginn durchläuft, sieht also die Liste, wie sie war (*clone*),
//! und das Flag *removed* eines Listeners, das er an ihm selbst prüft.
//!
//! Ein Ereignishandler wie `onclick` ([`super::event_handlers`]) ist ein
//! Listener derselben Liste mit dem Flag [`HANDLER`]: Am Platz des
//! Callbacks steht dann der Wert des Handlers, und der Versand ruft ihn mit
//! dem *event handler processing algorithm*. So hält der Handler seine
//! Stelle in der Liste, auch wenn sein Wert wechselt, und `document.open()`
//! löscht ihn mit den übrigen Listenern. Der Wert kann auch ein roher
//! Handler aus einem Inhaltsattribut sein; den übersetzt der Versand, wenn
//! er an die Reihe kommt.
//!
//! `AbortSignal` gibt es noch nicht (es gehört zu Codex' Spur); eine
//! Option `signal` wirft deshalb immer einen TypeError, wie für jeden Wert,
//! der kein `AbortSignal` ist.

#![forbid(unsafe_code)]

use std::rc::Rc;

use mb_dom::{Document, NodeId, NodeKind, ShadowRootMode};
use mb_js::agent::{Abrupt, Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::compare::{is_strictly_equal, same_value};
use mb_js::heap::{Local, Scope};
use mb_js::operations::{call, function_realm, get, is_callable};
use mb_js::platform::idl;
use mb_js::platform::{
    Interface, create_platform_object_for, implements, set_slot, slot, this_object,
    throw_dom_exception, throw_type_error,
};
use mb_js::realm::RealmId;
use mb_js::value::Kind;

use super::activation::{self, Activation};
use super::event::{self, EVENT, Phase};
use super::event_handlers;
use super::node::{node_of, wrap};
use super::ui_events::{self, MOUSE_EVENT};
use super::window::{CURRENT_EVENT, WINDOW};
use super::{
    boolean, cell_get, cell_int, cell_len, cell_set, cell_set_int, entry, interface_object,
    is_object, measure, new_cell, require_arguments, spend_nodes, spend_units,
};
use crate::script::host::{WindowHost, report_exception, window_host};
use crate::script::windows::window_id;

/// Der Platz eines Ziels mit seiner Liste der Listener.
pub(crate) const LISTENERS: usize = 1;

// Die Felder eines Listeners.
const LISTENER_TYPE: usize = 0;
const LISTENER_CALLBACK: usize = 1;
const LISTENER_FLAGS: usize = 2;

// Die Flags eines Listeners.
const CAPTURE: i32 = 1;
const PASSIVE: i32 = 1 << 1;
const ONCE: i32 = 1 << 2;
const REMOVED: i32 = 1 << 3;
/// Der Listener eines Ereignishandlers; `removeEventListener` erreicht ihn
/// nicht.
const HANDLER: i32 = 1 << 4;

/// So viele Listener passen in eine neue Liste, bevor sie wächst.
const INITIAL_CAPACITY: usize = 4;

static OBJECT: Builtin = interface_object("EventTarget", 0, construct);

static OPERATIONS: [Builtin; 3] = [
    entry("addEventListener", 2, add_event_listener),
    entry("removeEventListener", 2, remove_event_listener),
    entry("dispatchEvent", 1, dispatch_event),
];

/// Die Schnittstelle `EventTarget`.
pub(crate) static EVENT_TARGET: Interface = Interface {
    operations: &OPERATIONS,
    ..Interface::new("EventTarget", &OBJECT)
};

/// `new EventTarget()`: ein Ziel ohne Elternteil.
fn construct<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    create_platform_object_for(agent, scope, call, &EVENT_TARGET, &[])
}

/// Die Optionen eines Listeners: `capture`, `passive` (`None`, wenn nicht
/// angegeben) und `once`.
struct Options {
    capture: bool,
    passive: Option<bool>,
    once: bool,
}

/// *flatten more* für `addEventListener`, mit `add` auch für
/// `removeEventListener` (dann nur `capture`). Die Umwandlung in den
/// Union-Typ: *undefined*, *null* und Objekte sind das Dictionary, andere
/// Werte ein `boolean`.
fn flatten(agent: &mut Agent, scope: &Scope, value: Local<'_>, add: bool) -> Completion<Options> {
    let mut options = Options {
        capture: false,
        passive: None,
        once: false,
    };
    let found = agent.heap().get(value);
    if !(found.is_undefined() || found.is_null() || matches!(found.kind(), Kind::Object(_))) {
        options.capture = idl::to_boolean(agent, value);
        return Ok(options);
    }
    if let Some(capture) = idl::dictionary_member(agent, scope, value, "capture")? {
        options.capture = idl::to_boolean(agent, capture);
    }
    if !add {
        return Ok(options);
    }
    if let Some(once) = idl::dictionary_member(agent, scope, value, "once")? {
        options.once = idl::to_boolean(agent, once);
    }
    if let Some(passive) = idl::dictionary_member(agent, scope, value, "passive")? {
        options.passive = Some(idl::to_boolean(agent, passive));
    }
    // Es gibt noch kein `AbortSignal`, also passt kein Wert.
    if idl::dictionary_member(agent, scope, value, "signal")?.is_some() {
        return Err(throw_type_error(agent));
    }
    Ok(options)
}

/// `EventListener?`: *null* und *undefined* sind `None`, ein Objekt bleibt
/// (aufrufbar oder mit `handleEvent`), alles andere wirft einen TypeError.
fn callback_argument<'s>(agent: &mut Agent, value: Local<'s>) -> Completion<Option<Local<'s>>> {
    if idl::is_nullish(agent, value) {
        return Ok(None);
    }
    if is_object(agent, value) {
        return Ok(Some(value));
    }
    Err(throw_type_error(agent))
}

/// *default passive value*: wahr für Berührungen und das Mausrad am
/// Fenster, am Dokument, am Dokumentelement und an `body`.
fn default_passive(
    agent: &mut Agent,
    scope: &Scope,
    event_type: &[u16],
    target: Local<'_>,
) -> Completion<bool> {
    let types = ["touchstart", "touchmove", "wheel", "mousewheel"];
    if !types
        .iter()
        .any(|name| name.encode_utf16().eq(event_type.iter().copied()))
    {
        return Ok(false);
    }
    if implements(agent, target, &WINDOW) {
        return Ok(true);
    }
    let Some(node) = node_of(agent, scope, target) else {
        return Ok(false);
    };
    let host = window_host(agent)?;
    let document = host.document.borrow();
    // `body` sucht unter den Kindern des Dokuments und von `html`; es
    // zählt das Dokument des Knotens.
    let root = document.document_of(node);
    measure(agent, |work| document.measure_children(root, work))?;
    if let Some(html) = document.html_element(root) {
        measure(agent, |work| document.measure_children(html, work))?;
    }
    Ok(node == root
        || Some(node) == document.document_element(root)
        || Some(node) == document.body(root))
}

/// Bezahlt einen Durchlauf über `count` Listener, die mit der Art
/// `event_type` verglichen werden: einen Knoten je Listener und die
/// Codeeinheiten der Art für jeden Vergleich.
fn spend_listeners(agent: &Agent, count: usize, event_type: Local<'_>) -> Completion<()> {
    spend_nodes(agent, count)?;
    let heap = agent.heap();
    let length = match heap.get(event_type).kind() {
        Kind::String(string) => heap.string_len(string),
        _ => 0,
    };
    spend_units(agent, count.saturating_mul(length))
}

/// Die Liste der Listener eines Ziels, *undefined*, wenn es noch keine hat.
fn listeners<'s>(agent: &Agent, scope: &'s Scope, target: Local<'_>) -> Local<'s> {
    slot(agent, scope, target, LISTENERS)
}

/// *add an event listener*: hängt den Listener an, wenn es nicht schon
/// einen mit derselben Art, demselben Callback und demselben `capture`
/// gibt.
fn add_listener(
    agent: &mut Agent,
    scope: &Scope,
    target: Local<'_>,
    event_type: Local<'_>,
    callback: Local<'_>,
    flags: i32,
) -> Completion<()> {
    let list = listeners(agent, scope, target);
    let count = usize::try_from(cell_int(agent, list, 0)).unwrap_or(0);
    spend_listeners(agent, count, event_type)?;
    for index in 0..count {
        let listener = cell_get(agent, scope, list, index + 1);
        if matches_listener(
            agent,
            scope,
            listener,
            event_type,
            callback,
            flags & CAPTURE,
        ) {
            return Ok(());
        }
    }
    append_listener(agent, scope, target, event_type, callback, flags)
}

/// Hängt einen Listener ans Ende der Liste von `target`, an Ort und
/// Stelle, solange Platz ist.
fn append_listener(
    agent: &mut Agent,
    scope: &Scope,
    target: Local<'_>,
    event_type: Local<'_>,
    callback: Local<'_>,
    flags: i32,
) -> Completion<()> {
    let mut list = listeners(agent, scope, target);
    let count = usize::try_from(cell_int(agent, list, 0)).unwrap_or(0);
    if count + 1 >= cell_len(agent, list) {
        let capacity = count.saturating_mul(2).max(INITIAL_CAPACITY);
        let grown = new_cell(agent, scope, capacity + 1)?;
        for index in 0..count {
            let listener = cell_get(agent, scope, list, index + 1);
            cell_set(agent, grown, index + 1, listener);
        }
        set_slot(agent, target, LISTENERS, grown);
        list = grown;
    }
    let listener = new_cell(agent, scope, 3)?;
    cell_set(agent, listener, LISTENER_TYPE, event_type);
    cell_set(agent, listener, LISTENER_CALLBACK, callback);
    cell_set_int(agent, listener, LISTENER_FLAGS, flags);
    cell_set(agent, list, count + 1, listener);
    cell_set_int(agent, list, 0, i32::try_from(count + 1).unwrap_or(i32::MAX));
    Ok(())
}

/// Ob ein Listener noch gilt und Art, Callback und `capture` passen.
fn matches_listener(
    agent: &Agent,
    scope: &Scope,
    listener: Local<'_>,
    event_type: Local<'_>,
    callback: Local<'_>,
    capture: i32,
) -> bool {
    let flags = cell_int(agent, listener, LISTENER_FLAGS);
    if flags & (REMOVED | HANDLER) != 0 || flags & CAPTURE != capture {
        return false;
    }
    let heap = agent.heap();
    let found_type = cell_get(agent, scope, listener, LISTENER_TYPE);
    let found_callback = cell_get(agent, scope, listener, LISTENER_CALLBACK);
    is_strictly_equal(heap, heap.get(found_type), heap.get(event_type))
        && same_value(heap, heap.get(found_callback), heap.get(callback))
}

/// *remove an event listener*: setzt *removed* und schreibt die Liste ohne
/// ihn neu, damit ein laufender Versand seine alte Liste behält.
fn remove_listener(
    agent: &mut Agent,
    scope: &Scope,
    target: Local<'_>,
    listener: Local<'_>,
) -> Completion<()> {
    let flags = cell_int(agent, listener, LISTENER_FLAGS);
    cell_set_int(agent, listener, LISTENER_FLAGS, flags | REMOVED);
    let list = listeners(agent, scope, target);
    let count = usize::try_from(cell_int(agent, list, 0)).unwrap_or(0);
    spend_nodes(agent, count)?;
    let heap = agent.heap();
    let kept: Vec<Local<'_>> = (0..count)
        .map(|index| cell_get(agent, scope, list, index + 1))
        .filter(|&other| !same_value(heap, heap.get(other), heap.get(listener)))
        .collect();
    let fresh = new_cell(agent, scope, cell_len(agent, list).max(1))?;
    for (index, &other) in kept.iter().enumerate() {
        cell_set(agent, fresh, index + 1, other);
    }
    cell_set_int(
        agent,
        fresh,
        0,
        i32::try_from(kept.len()).unwrap_or(i32::MAX),
    );
    set_slot(agent, target, LISTENERS, fresh);
    Ok(())
}

/// *erase all event listeners and handlers* (HTML, für `document.open()`):
/// Jeder Listener von `target` gilt danach als entfernt (*removed*), auch
/// für einen Versand, der gerade läuft, und die Liste ist leer. Die
/// Ereignishandler sind Listener derselben Liste, ihr Wert ist damit
/// ebenfalls weg.
pub(crate) fn erase_listeners(agent: &Agent, scope: &Scope, target: Local<'_>) -> Completion<()> {
    let list = listeners(agent, scope, target);
    let count = usize::try_from(cell_int(agent, list, 0)).unwrap_or(0);
    if count == 0 {
        return Ok(());
    }
    spend_nodes(agent, count)?;
    for index in 0..count {
        let listener = cell_get(agent, scope, list, index + 1);
        let flags = cell_int(agent, listener, LISTENER_FLAGS);
        cell_set_int(agent, listener, LISTENER_FLAGS, flags | REMOVED);
    }
    set_slot(agent, target, LISTENERS, idl::undefined(agent, scope));
    Ok(())
}

/// Der Listener des Ereignishandlers für die Art `event_type` an
/// `target`, wenn es einen gibt. Kostet einen Durchlauf über die Liste.
fn handler_listener<'s>(
    agent: &Agent,
    scope: &'s Scope,
    target: Local<'_>,
    event_type: &str,
) -> Completion<Option<Local<'s>>> {
    let list = listeners(agent, scope, target);
    let count = usize::try_from(cell_int(agent, list, 0)).unwrap_or(0);
    spend_nodes(agent, count)?;
    for index in 0..count {
        let listener = cell_get(agent, scope, list, index + 1);
        let flags = cell_int(agent, listener, LISTENER_FLAGS);
        if flags & HANDLER == 0 || flags & REMOVED != 0 {
            continue;
        }
        let found = cell_get(agent, scope, listener, LISTENER_TYPE);
        let heap = agent.heap();
        let same = match heap.get(found).kind() {
            Kind::String(string) => heap.string_len(string) == event_type.encode_utf16().count(),
            _ => false,
        } && idl::string_units(agent, found)
            .iter()
            .copied()
            .eq(event_type.encode_utf16());
        if same {
            return Ok(Some(listener));
        }
    }
    Ok(None)
}

/// Der Wert des Ereignishandlers für `event_type` an `target`, `None` für
/// *null* (*getting the current value of the event handler*): Ein roher
/// Handler aus einem Inhaltsattribut wird dabei übersetzt
/// ([`event_handlers::current_value`]).
pub(crate) fn handler_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    host: &Rc<WindowHost>,
    target: Local<'_>,
    event_type: &str,
) -> Completion<Option<Local<'s>>> {
    match handler_listener(agent, scope, target, event_type)? {
        Some(listener) => event_handlers::current_value(agent, scope, host, target, listener),
        None => Ok(None),
    }
}

/// Der Wert am Platz des Callbacks eines Listeners; bei einem Handler sein
/// Wert, roh, als Funktion oder *null*.
pub(crate) fn listener_callback<'s>(
    agent: &Agent,
    scope: &'s Scope,
    listener: Local<'_>,
) -> Local<'s> {
    cell_get(agent, scope, listener, LISTENER_CALLBACK)
}

/// Setzt den Wert eines Handlers, ohne dass sein Listener die Stelle
/// wechselt.
pub(crate) fn set_listener_callback(agent: &Agent, listener: Local<'_>, value: Local<'_>) {
    cell_set(agent, listener, LISTENER_CALLBACK, value);
}

/// Setzt den Wert des Ereignishandlers für `event_type` an `target` und
/// aktiviert ihn (*activate an event handler*): Gibt es seinen Listener
/// schon, behält er seine Stelle; sonst kommt ein neuer ans Ende, passiv
/// nach *default passive value*.
pub(crate) fn set_handler(
    agent: &mut Agent,
    scope: &Scope,
    target: Local<'_>,
    event_type: &str,
    value: Local<'_>,
) -> Completion<()> {
    if let Some(listener) = handler_listener(agent, scope, target, event_type)? {
        cell_set(agent, listener, LISTENER_CALLBACK, value);
        return Ok(());
    }
    let units: Vec<u16> = event_type.encode_utf16().collect();
    let passive = default_passive(agent, scope, &units, target)?;
    let type_value = agent.heap_mut().alloc_string(scope, &units)?;
    let flags = HANDLER | if passive { PASSIVE } else { 0 };
    append_listener(agent, scope, target, type_value, value, flags)
}

/// *deactivate an event handler*: Der Wert ist *null*, und sein Listener
/// verschwindet aus der Liste.
pub(crate) fn clear_handler(
    agent: &mut Agent,
    scope: &Scope,
    target: Local<'_>,
    event_type: &str,
) -> Completion<()> {
    match handler_listener(agent, scope, target, event_type)? {
        Some(listener) => remove_listener(agent, scope, target, listener),
        None => Ok(()),
    }
}

fn add_event_listener<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &EVENT_TARGET)?;
    require_arguments(agent, call, 2)?;
    let event_type = call.argument(agent, scope, 0);
    let event_type = idl::to_dom_string(agent, scope, event_type)?;
    let callback = call.argument(agent, scope, 1);
    let callback = callback_argument(agent, callback)?;
    let options = call.argument(agent, scope, 2);
    let options = flatten(agent, scope, options, true)?;
    let Some(callback) = callback else {
        return Ok(idl::undefined(agent, scope));
    };
    let passive = match options.passive {
        Some(passive) => passive,
        None => {
            spend_listeners(agent, 1, event_type)?;
            let units = idl::string_units(agent, event_type);
            default_passive(agent, scope, &units, this)?
        }
    };
    let mut flags = 0;
    if options.capture {
        flags |= CAPTURE;
    }
    if passive {
        flags |= PASSIVE;
    }
    if options.once {
        flags |= ONCE;
    }
    add_listener(agent, scope, this, event_type, callback, flags)?;
    Ok(idl::undefined(agent, scope))
}

fn remove_event_listener<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &EVENT_TARGET)?;
    require_arguments(agent, call, 2)?;
    let event_type = call.argument(agent, scope, 0);
    let event_type = idl::to_dom_string(agent, scope, event_type)?;
    let callback = call.argument(agent, scope, 1);
    let callback = callback_argument(agent, callback)?;
    let options = call.argument(agent, scope, 2);
    let options = flatten(agent, scope, options, false)?;
    let Some(callback) = callback else {
        return Ok(idl::undefined(agent, scope));
    };
    let capture = if options.capture { CAPTURE } else { 0 };
    let list = listeners(agent, scope, this);
    let count = usize::try_from(cell_int(agent, list, 0)).unwrap_or(0);
    spend_listeners(agent, count, event_type)?;
    for index in 0..count {
        let listener = cell_get(agent, scope, list, index + 1);
        if matches_listener(agent, scope, listener, event_type, callback, capture) {
            remove_listener(agent, scope, this, listener)?;
            break;
        }
    }
    Ok(idl::undefined(agent, scope))
}

/// `dispatchEvent(event)`: wirft *InvalidStateError*, wenn das Ereignis
/// gerade versandt wird oder nicht initialisiert ist; sonst ist es kein
/// Ereignis des Browsers mehr und geht an `this`.
fn dispatch_event<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &EVENT_TARGET)?;
    require_arguments(agent, call, 1)?;
    let event = call.argument(agent, scope, 0);
    if !implements(agent, event, &EVENT) {
        return Err(throw_type_error(agent));
    }
    let record = event::record(agent, scope, event);
    if !event::can_dispatch(agent, record) {
        return Err(throw_dom_exception(
            agent,
            scope,
            call.realm,
            "InvalidStateError",
            "Das Ereignis wird gerade versandt oder ist nicht initialisiert.",
        ));
    }
    event::clear_trusted(agent, record);
    let host = window_host(agent)?;
    let not_canceled = dispatch(agent, scope, &host, event, this, false)?;
    Ok(boolean(agent, scope, not_canceled))
}

/// *get the parent* eines Ziels (DOM, Abschnitt 2.7; HTML für `Document`):
/// für einen Knoten sein Slot, wenn er einem zugeordnet ist (*assigned*),
/// sonst sein Elternknoten; für einen Shadow Root sein Host,
/// außer das Ereignis ist nicht *composed* und der Shadow Root ist die
/// Wurzel des ersten Ziels (`first_root`); für ein Dokument mit
/// Browsing-Kontext der `WindowProxy` seines Fensters, außer bei `load`;
/// sonst nichts.
fn get_the_parent<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    host: &WindowHost,
    target: Local<'_>,
    is_load: bool,
    composed: bool,
    first_root: Option<NodeId>,
) -> Completion<Option<(Local<'s>, Option<NodeId>)>> {
    let Some(node) = node_of(agent, scope, target) else {
        return Ok(None);
    };
    let (parent, is_document) = {
        let document = host.document.borrow();
        let parent = document
            .assigned_slot(node)
            .or_else(|| document.parent(node))
            .or_else(|| {
                document
                    .shadow_host(node)
                    .filter(|_| composed || first_root != Some(node))
            });
        (parent, document.kind(node) == Some(NodeKind::Document))
    };
    match parent {
        Some(parent) => Ok(Some((wrap(agent, scope, host, parent)?, Some(parent)))),
        None if is_document && !is_load => {
            let window = host
                .window_of_document(node)
                .filter(|window| window.is_active());
            Ok(window.map(|window| (agent.global_this(scope, window.realm), None)))
        }
        None => Ok(None),
    }
}

/// Die Bäume über einem Knoten, von außen nach innen: zuerst die Wurzel
/// seines Dokuments oder losgelösten Baums, zuletzt die seines eigenen
/// Baums; zu jeder Wurzel der Knoten, wie ihn dieser Baum sieht (`node`,
/// *retarget* bis dorthin). Eine Wurzel steht immer auf derselben Stufe;
/// eine Wurzel ist also genau dann ein *shadow-including inclusive
/// ancestor* eines anderen Knotens, wenn sie auf ihrer Stufe auch in
/// dessen Liste steht. Der Weg kostet die Tiefe über alle Shadow Trees
/// ([`mb_dom::Document::measure_ancestors`]).
fn tree_levels(document: &Document, node: NodeId) -> Vec<(NodeId, NodeId)> {
    let mut levels = Vec::new();
    let mut current = node;
    loop {
        let root = document.root_of(current);
        levels.push((root, current));
        match document.shadow_host(root) {
            Some(host) => current = host,
            None => break,
        }
    }
    levels.reverse();
    levels
}

/// Wie viele Stufen zweier Listen aus [`tree_levels`] von außen her
/// dieselbe Wurzel haben.
fn shared_levels(related: &[(NodeId, NodeId)], chain: &[NodeId]) -> usize {
    related
        .iter()
        .zip(chain)
        .take_while(|((root, _), other)| root == *other)
        .count()
}

/// *retarget* des `relatedTarget` (DOM, Abschnitt 4.8.1) gegen ein Ziel,
/// mit dem die Liste `levels` des `relatedTarget` `shared` Stufen teilt:
/// Der Knoten auf der innersten gemeinsamen Stufe, ohne gemeinsame Stufe
/// (ein Fenster, ein anderer Baum) der auf der äußersten. Was kein Knoten
/// ist, bleibt.
fn retarget_related<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    host: &WindowHost,
    original: Option<Local<'s>>,
    levels: Option<&[(NodeId, NodeId)]>,
    shared: usize,
) -> Completion<Option<Local<'s>>> {
    let (Some(original), Some(levels)) = (original, levels) else {
        return Ok(original);
    };
    let last = levels.len().saturating_sub(1);
    let index = shared.saturating_sub(1).min(last);
    match levels.get(index) {
        Some(&(_, node)) if index < last => wrap(agent, scope, host, node).map(Some),
        _ => Ok(Some(original)),
    }
}

/// Ob zwei Werte dasselbe Objekt sind.
fn same_object(agent: &Agent, a: Local<'_>, b: Local<'_>) -> bool {
    let heap = agent.heap();
    is_strictly_equal(heap, heap.get(a), heap.get(b))
}

/// Ein Eintrag des Ereignispfads (DOM: *struct*, ohne die Berührungsziele,
/// die es ohne `TouchEvent` nicht gibt).
struct PathEntry<'s> {
    invocation: Local<'s>,
    adjusted: Option<Local<'s>>,
    related: Option<Local<'s>>,
    flags: i32,
}

/// *append to an event path*: Die Bits für Shadow Trees ergeben sich aus
/// dem Aufrufziel und den Wurzeln über ihm (`chain`, siehe
/// [`tree_levels`]).
#[allow(clippy::too_many_arguments)]
fn path_entry<'s>(
    host: &WindowHost,
    invocation: Local<'s>,
    node: Option<NodeId>,
    chain: &[NodeId],
    adjusted: Option<Local<'s>>,
    related: Option<Local<'s>>,
    slot_in_closed_tree: bool,
) -> PathEntry<'s> {
    let mut flags = 0;
    if let Some(node) = node {
        let document = host.document.borrow();
        if chain
            .last()
            .is_some_and(|&root| document.is_shadow_root(root))
        {
            flags |= event::IN_SHADOW_TREE;
        }
        if document
            .shadow_root_data(node)
            .is_some_and(|shadow| shadow.mode == ShadowRootMode::Closed)
        {
            flags |= event::ROOT_OF_CLOSED_TREE;
        }
    }
    if slot_in_closed_tree {
        flags |= event::SLOT_IN_CLOSED_TREE;
    }
    PathEntry {
        invocation,
        adjusted,
        related,
        flags,
    }
}

/// Das Ziel, wie Skripte es sehen: für ein `Window` sein `WindowProxy`
/// (HTML, Abschnitt 7.2.3), sonst `target` selbst. So ist etwa
/// `event.target` nach `window.dispatchEvent()` wieder `window`.
pub(crate) fn exposed_target<'s>(
    agent: &Agent,
    scope: &'s Scope,
    host: &WindowHost,
    target: Local<'_>,
) -> Local<'s> {
    match window_id(agent, scope, target).and_then(|id| host.window(id)) {
        Some(window) => agent.global_this(scope, window.realm),
        None => {
            let heap = agent.heap();
            heap.local(scope, heap.get(target))
        }
    }
}

/// Der Realm von `target` (*relevant realm*): für einen Knoten der seines
/// Wrappers, für ein `Window` sein eigener; für andere Ziele kennt der Host
/// ihn nicht und nimmt den des obersten Fensters.
pub(crate) fn relevant_realm(
    agent: &Agent,
    scope: &Scope,
    host: &WindowHost,
    target: Local<'_>,
) -> RealmId {
    if let Some(node) = node_of(agent, scope, target) {
        return host.node_realm(node);
    }
    match window_id(agent, scope, target).and_then(|id| host.window(id)) {
        Some(window) => window.realm,
        None => host.top().realm,
    }
}

/// *dispatch* (DOM, Abschnitt 2.9) ohne Berührungsziele: den Pfad über
/// Shadow Trees und Slots hinweg bauen, mit den Zielen und
/// `relatedTarget` so, wie sie jeder Eintrag sieht (*retarget*), erst von
/// außen nach innen (Capture), dann von innen nach außen (Bubble) die
/// Listener aufrufen, zuletzt aufräumen. Ein `click` als `MouseEvent`
/// aktiviert dabei das Ziel oder einen Vorfahren ([`activation`]). Mit
/// `legacy_target_override` ist `target` das Fenster und `event.target`
/// sein Dokument (für `load`). Gibt zurück, ob das Ereignis nicht
/// abgebrochen wurde.
pub(crate) fn dispatch(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    event: Local<'_>,
    target: Local<'_>,
    legacy_target_override: bool,
) -> Completion<bool> {
    let target = exposed_target(agent, scope, host, target);
    let record = event::record(agent, scope, event);
    event::update_flags(agent, record, event::DISPATCH, 0);
    let mut activated = None;
    let mut clear_targets = false;
    let result = dispatch_steps(
        agent,
        scope,
        host,
        event,
        record,
        target,
        legacy_target_override,
        &mut activated,
        &mut clear_targets,
    );
    // Schritte 7 bis 11, auch wenn die Task abbricht.
    event::set_phase(agent, record, Phase::None);
    let null = super::null(agent, scope);
    cell_set(agent, record, event::CURRENT_TARGET, null);
    let undefined = idl::undefined(agent, scope);
    cell_set(agent, record, event::PATH, undefined);
    event::update_flags(
        agent,
        record,
        0,
        event::DISPATCH | event::STOP_PROPAGATION | event::STOP_IMMEDIATE_PROPAGATION,
    );
    if clear_targets {
        cell_set(agent, record, event::TARGET, null);
        ui_events::set_related_target(agent, event, record, null);
    }
    result?;
    let canceled = event::flags(agent, record) & event::CANCELED != 0;
    // Schritt 12: das Aktivierungsverhalten oder sein Rückgängigmachen.
    if let Some(activated) = activated {
        activation::finish(agent, scope, host, &activated, canceled)?;
    }
    Ok(!canceled)
}

#[allow(clippy::too_many_arguments)]
fn dispatch_steps(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    event: Local<'_>,
    record: Local<'_>,
    target: Local<'_>,
    legacy_target_override: bool,
    activated: &mut Option<Activation>,
    clear_targets: &mut bool,
) -> Completion<()> {
    let target_override = match window_id(agent, scope, target).and_then(|id| host.window(id)) {
        Some(window) if legacy_target_override => wrap(agent, scope, host, window.document())?,
        _ => target,
    };
    let event_type = cell_get(agent, scope, record, event::TYPE);
    // Nur eine Art mit vier Codeeinheiten kann `load` sein; so kostet eine
    // lange Art keine Kopie.
    let four = {
        let heap = agent.heap();
        matches!(heap.get(event_type).kind(), Kind::String(string) if heap.string_len(string) == 4)
    };
    let is_load = four
        && idl::string_units(agent, event_type)
            .iter()
            .copied()
            .eq("load".encode_utf16());
    let target_node = node_of(agent, scope, target);
    if let Some(node) = target_node {
        // Der Pfad ist höchstens so lang wie die Vorfahren über alle Shadow
        // Trees, dazu Dokument und Fenster. Jeder Eintrag kostet einen
        // Schritt (zwei Aufrufe mit Ziel, `relatedTarget` und der Liste der
        // Listener), mehr als ein Knoten auf einem bloßen Weg nach oben.
        let depth = {
            let document = host.document.borrow();
            measure(agent, |work| document.measure_ancestors(node, work))?
        };
        agent.spend_host_steps(u64::try_from(depth).unwrap_or(u64::MAX))?;
    }
    let flags = event::flags(agent, record);
    let composed = flags & event::COMPOSED != 0;
    let bubbles = flags & event::BUBBLES != 0;
    // Schritte 4 bis 6. Wer zu welchem Baum gehört, folgt aus den Wurzeln
    // über dem Ziel (`chain`) und über dem `relatedTarget`; beide Listen
    // entstehen einmal, danach ändert ein Schritt sie nur am inneren Ende.
    // So kostet der Pfad die Tiefe über alle Shadow Trees, nicht ihr
    // Quadrat.
    let mut chain: Vec<NodeId> = match target_node {
        Some(node) => tree_levels(&host.document.borrow(), node)
            .into_iter()
            .map(|(root, _)| root)
            .collect(),
        None => Vec::new(),
    };
    let original_related = ui_events::related_target(agent, scope, event, record);
    let related_levels = match original_related.and_then(|value| node_of(agent, scope, value)) {
        Some(node) => {
            let document = host.document.borrow();
            measure(agent, |work| document.measure_ancestors(node, work))?;
            Some(tree_levels(&document, node))
        }
        None => None,
    };
    let mut shared = related_levels
        .as_deref()
        .map_or(0, |levels| shared_levels(levels, &chain));
    let related = retarget_related(
        agent,
        scope,
        host,
        original_related,
        related_levels.as_deref(),
        shared,
    )?;
    let target_is_related = related.is_some_and(|related| same_object(agent, related, target));
    let target_is_original =
        original_related.is_some_and(|original| same_object(agent, original, target));
    if target_is_related && !target_is_original {
        return Ok(());
    }
    let first_root = chain.last().copied();
    // Schritt 6.8: Ein zugeordnetes Ziel geht zuerst zu seinem Slot.
    let mut slottable =
        target_node.filter(|&node| host.document.borrow().assigned_slot(node).is_some());
    let mut path = vec![path_entry(
        host,
        target,
        target_node,
        &chain,
        Some(target_override),
        related,
        false,
    )];
    let is_activation = is_activation_event(agent, event, event_type);
    let mut activation_target = None;
    if is_activation && let Some(node) = target_node {
        activation_target = activation::behavior(&host.document.borrow(), node).map(|b| (node, b));
    }
    // Schritt 6.9: die Elternziele. `current` ist das Ziel, wie es der
    // Baum des gerade angehängten Eintrags sieht; `current_level` ist die
    // Stufe seiner Wurzel und die Wurzel selbst.
    let mut current_level = chain.len().checked_sub(1).zip(first_root);
    let mut previous = target_node;
    let mut parent = get_the_parent(agent, scope, host, target, is_load, composed, first_root)?;
    while let Some((next, next_node)) = parent {
        let mut slot_in_closed_tree = false;
        {
            let document = host.document.borrow();
            match next_node {
                // Ein Elternknoten liegt im selben Baum.
                Some(node) if previous.and_then(|p| document.parent(p)) == Some(node) => {}
                // Vom Shadow Root zum Host: eine Stufe weiter außen.
                Some(node) if previous.and_then(|p| document.shadow_host(p)) == Some(node) => {
                    chain.pop();
                    shared = shared.min(chain.len());
                }
                // Sonst ein Slot oder ein anderer Baum: Von hier kann der
                // Pfad so lang werden wie die Vorfahren des Knotens, das
                // bezahlt der Versand wie am Anfang.
                Some(node) => {
                    let depth = measure(agent, |work| document.measure_ancestors(node, work))?;
                    agent.spend_host_steps(u64::try_from(depth).unwrap_or(u64::MAX))?;
                    chain = tree_levels(&document, node)
                        .into_iter()
                        .map(|(root, _)| root)
                        .collect();
                    shared = related_levels
                        .as_deref()
                        .map_or(0, |levels| shared_levels(levels, &chain));
                }
                None => {
                    chain.clear();
                    shared = 0;
                }
            }
            // Schritte 6.9.1 und 6.9.2: Der Eintrag nach einem
            // zugeordneten Knoten ist sein Slot; liegt der in einem
            // geschlossenen Baum, merkt sich das der Eintrag.
            if slottable.take().is_some() {
                slot_in_closed_tree = chain.last().is_some_and(|&root| {
                    document
                        .shadow_root_data(root)
                        .is_some_and(|shadow| shadow.mode == ShadowRootMode::Closed)
                });
            }
            slottable = next_node.filter(|&node| document.assigned_slot(node).is_some());
        }
        previous = next_node;
        let related = retarget_related(
            agent,
            scope,
            host,
            original_related,
            related_levels.as_deref(),
            shared,
        )?;
        let same_tree = match next_node {
            Some(_) => current_level.is_some_and(|(level, root)| chain.get(level) == Some(&root)),
            None => window_id(agent, scope, next).is_some(),
        };
        let behavior = next_node.filter(|_| is_activation).and_then(|node| {
            activation::behavior(&host.document.borrow(), node).map(|found| (node, found))
        });
        if same_tree {
            if is_activation && bubbles && activation_target.is_none() {
                activation_target = behavior;
            }
            path.push(path_entry(
                host,
                next,
                next_node,
                &chain,
                None,
                related,
                slot_in_closed_tree,
            ));
        } else if related.is_some_and(|related| same_object(agent, related, next)) {
            break;
        } else {
            current_level = chain.len().checked_sub(1).zip(chain.last().copied());
            if is_activation && activation_target.is_none() {
                activation_target = behavior;
            }
            path.push(path_entry(
                host,
                next,
                next_node,
                &chain,
                Some(next),
                related,
                slot_in_closed_tree,
            ));
        }
        parent = get_the_parent(agent, scope, host, next, is_load, composed, first_root)?;
    }
    // Schritte 6.10 und 6.11: Liegen Ziel oder `relatedTarget` am Ende
    // noch in einem Shadow Tree, sieht sie nach dem Versand niemand.
    if let Some(last) = path.iter().rev().find(|entry| entry.adjusted.is_some()) {
        let document = host.document.borrow();
        let in_shadow = |value: Option<Local<'_>>| {
            value
                .and_then(|value| node_of(agent, scope, value))
                .is_some_and(|node| document.is_shadow_root(document.root_of(node)))
        };
        *clear_targets = in_shadow(last.adjusted) || in_shadow(last.related);
    }
    let cell = new_cell(agent, scope, path.len().saturating_mul(event::PATH_STRIDE))?;
    let null = super::null(agent, scope);
    for (index, entry) in path.iter().enumerate() {
        let base = index * event::PATH_STRIDE;
        cell_set(
            agent,
            cell,
            base + event::PATH_INVOCATION_TARGET,
            entry.invocation,
        );
        cell_set(
            agent,
            cell,
            base + event::PATH_ADJUSTED_TARGET,
            entry.adjusted.unwrap_or(null),
        );
        cell_set(
            agent,
            cell,
            base + event::PATH_RELATED_TARGET,
            entry.related.unwrap_or(null),
        );
        cell_set_int(agent, cell, base + event::PATH_FLAGS, entry.flags);
    }
    cell_set(agent, record, event::PATH, cell);
    // Schritt 6.12: das *legacy-pre-activation behavior*.
    if let Some((node, found)) = activation_target {
        *activated = Some(activation::pre_activation(agent, host, node, found)?);
    }
    // Ob es ein `relatedTarget` gibt, steht für den ganzen Versand fest.
    let has_related = ui_events::has_related_target(agent, event);
    // *invoke*, Schritt 1: das Ziel des letzten Eintrags bis hier, der
    // eines hat.
    let mut targets = Vec::with_capacity(path.len());
    let mut last_target = target_override;
    for entry in &path {
        if let Some(adjusted) = entry.adjusted {
            last_target = adjusted;
        }
        targets.push(last_target);
    }
    for (index, entry) in path.iter().enumerate().rev() {
        let phase = if entry.adjusted.is_some() {
            Phase::AtTarget
        } else {
            Phase::Capturing
        };
        event::set_phase(agent, record, phase);
        invoke(
            agent,
            scope,
            host,
            event,
            record,
            event_type,
            entry,
            targets[index],
            has_related,
            true,
        )?;
    }
    for (index, entry) in path.iter().enumerate() {
        let phase = if entry.adjusted.is_some() {
            Phase::AtTarget
        } else if bubbles {
            Phase::Bubbling
        } else {
            continue;
        };
        event::set_phase(agent, record, phase);
        invoke(
            agent,
            scope,
            host,
            event,
            record,
            event_type,
            entry,
            targets[index],
            has_related,
            false,
        )?;
    }
    Ok(())
}

/// *isActivationEvent*: ein `MouseEvent` der Art `click`.
fn is_activation_event(agent: &Agent, event: Local<'_>, event_type: Local<'_>) -> bool {
    if !implements(agent, event, &MOUSE_EVENT) {
        return false;
    }
    let heap = agent.heap();
    let five =
        matches!(heap.get(event_type).kind(), Kind::String(string) if heap.string_len(string) == 5);
    five && idl::string_units(agent, event_type)
        .iter()
        .copied()
        .eq("click".encode_utf16())
}

/// *invoke* und *inner invoke* für einen Eintrag des Pfads, mit `target`
/// als Ziel, wie es der Eintrag sieht.
#[allow(clippy::too_many_arguments)]
fn invoke(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    event: Local<'_>,
    record: Local<'_>,
    event_type: Local<'_>,
    entry: &PathEntry<'_>,
    target: Local<'_>,
    has_related: bool,
    capturing: bool,
) -> Completion<()> {
    cell_set(agent, record, event::TARGET, target);
    if has_related {
        let related = entry.related.unwrap_or_else(|| super::null(agent, scope));
        ui_events::store_related_target(agent, record, related);
    }
    if event::flags(agent, record) & event::STOP_PROPAGATION != 0 {
        return Ok(());
    }
    let current = entry.invocation;
    let in_shadow_tree = entry.flags & event::IN_SHADOW_TREE != 0;
    cell_set(agent, record, event::CURRENT_TARGET, current);
    let list = listeners(agent, scope, current);
    let count = usize::try_from(cell_int(agent, list, 0)).unwrap_or(0);
    spend_listeners(agent, count, event_type)?;
    for index in 0..count {
        let listener = cell_get(agent, scope, list, index + 1);
        let flags = cell_int(agent, listener, LISTENER_FLAGS);
        if flags & REMOVED != 0 {
            continue;
        }
        let found_type = cell_get(agent, scope, listener, LISTENER_TYPE);
        let heap = agent.heap();
        if !is_strictly_equal(heap, heap.get(found_type), heap.get(event_type)) {
            continue;
        }
        if capturing != (flags & CAPTURE != 0) {
            continue;
        }
        if flags & ONCE != 0 {
            remove_listener(agent, scope, current, listener)?;
        }
        // *inner invoke*, Schritte 8 bis 10: Das Fenster des Listeners
        // merkt sich das Ereignis für `window.event`, außer der Listener
        // hängt in einem Shadow Tree. Der Realm eines Handlers ist der
        // seines Ziels.
        let realm = if flags & HANDLER != 0 {
            relevant_realm(agent, scope, host, current)
        } else {
            let callback = cell_get(agent, scope, listener, LISTENER_CALLBACK);
            function_realm(agent, callback, host.top().realm)
        };
        let global = (!in_shadow_tree).then(|| agent.global_object(scope, realm));
        let previous_event = global.map(|global| slot(agent, scope, global, CURRENT_EVENT));
        if let Some(global) = global {
            set_slot(agent, global, CURRENT_EVENT, event);
        }
        let passive = flags & PASSIVE != 0;
        if passive {
            event::update_flags(agent, record, event::IN_PASSIVE_LISTENER, 0);
        }
        let result = if flags & HANDLER != 0 {
            match event_handlers::current_value(agent, scope, host, current, listener) {
                Ok(Some(callback)) => {
                    event_handlers::process(agent, scope, callback, current, event, record)
                }
                Ok(None) => Ok(()),
                Err(abrupt) => Err(abrupt),
            }
        } else {
            let callback = cell_get(agent, scope, listener, LISTENER_CALLBACK);
            call_listener(agent, scope, callback, current, event)
        };
        if passive {
            event::update_flags(agent, record, 0, event::IN_PASSIVE_LISTENER);
        }
        // Schritt 15, auch wenn der Listener warf.
        if let (Some(global), Some(previous)) = (global, previous_event) {
            set_slot(agent, global, CURRENT_EVENT, previous);
        }
        match result {
            Ok(()) => {}
            // *report an exception* und weiter mit dem nächsten Listener.
            Err(Abrupt::Throw) => report_exception(agent, scope, host, realm)?,
            Err(abrupt) => return Err(abrupt),
        }
        clean_up_after_callback(agent, scope, host, realm)?;
        if event::flags(agent, record) & event::STOP_IMMEDIATE_PROPAGATION != 0 {
            break;
        }
    }
    Ok(())
}

/// *clean up after running a callback* (HTML, Abschnitt 8.1.4.4): Läuft
/// kein Skript mehr, etwa bei einem Ereignis des Browsers, kommt gleich ein
/// Microtask-Checkpoint; [`Agent::run_jobs`] tut aus einem Skript heraus
/// nichts. Wirft eine Mikroaufgabe, wird das gemeldet, und die übrigen
/// laufen weiter.
pub(crate) fn clean_up_after_callback(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    realm: RealmId,
) -> Completion<()> {
    loop {
        match agent.run_jobs() {
            Ok(()) => return Ok(()),
            Err(Abrupt::Throw) => report_exception(agent, scope, host, realm)?,
            Err(abrupt) => return Err(abrupt),
        }
    }
}

/// *call a user object's operation* mit `handleEvent`: Eine Funktion wird
/// mit dem aktuellen Ziel als `this` aufgerufen, ein anderes Objekt über
/// seine Methode `handleEvent`.
fn call_listener(
    agent: &mut Agent,
    scope: &Scope,
    callback: Local<'_>,
    current: Local<'_>,
    event: Local<'_>,
) -> Completion<()> {
    if is_callable(agent.heap(), agent.heap().get(callback)) {
        call(agent, scope, callback, current, &[event])?;
        return Ok(());
    }
    let key = agent.key_from_units(scope, &"handleEvent".encode_utf16().collect::<Vec<u16>>())?;
    let method = get(agent, scope, callback, key)?;
    if !is_callable(agent.heap(), agent.heap().get(method)) {
        return Err(throw_type_error(agent));
    }
    call(agent, scope, method, callback, &[event])?;
    Ok(())
}

/// *fire an event* (DOM, Abschnitt 2.10) mit einem `Event` des Browsers an
/// `target`, im Realm des Ziels ([`relevant_realm`]). Gibt zurück, ob es
/// nicht abgebrochen wurde.
#[allow(clippy::too_many_arguments)]
pub(crate) fn fire_event(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    target: Local<'_>,
    event_type: &str,
    bubbles: bool,
    cancelable: bool,
    legacy_target_override: bool,
) -> Completion<bool> {
    let realm = relevant_realm(agent, scope, host, target);
    let (event, record) =
        event::create_event(agent, scope, realm, &EVENT, event_type, bubbles, cancelable)?;
    event::set_trusted(agent, record);
    dispatch(agent, scope, host, event, target, legacy_target_override)
}
