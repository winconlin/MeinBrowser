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

use mb_dom::NodeKind;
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
use super::ui_events::MOUSE_EVENT;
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
/// für einen Knoten sein Elternknoten, für ein Dokument mit
/// Browsing-Kontext der `WindowProxy` seines Fensters, außer bei `load`;
/// sonst nichts.
fn get_the_parent<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    host: &WindowHost,
    target: Local<'_>,
    is_load: bool,
) -> Completion<Option<Local<'s>>> {
    let Some(node) = node_of(agent, scope, target) else {
        return Ok(None);
    };
    let (parent, is_document) = {
        let document = host.document.borrow();
        (
            document.parent(node),
            document.kind(node) == Some(NodeKind::Document),
        )
    };
    match parent {
        Some(parent) => wrap(agent, scope, host, parent).map(Some),
        None if is_document && !is_load => {
            let window = host
                .window_of_document(node)
                .filter(|window| window.is_active());
            Ok(window.map(|window| agent.global_this(scope, window.realm)))
        }
        None => Ok(None),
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

/// *dispatch* (DOM, Abschnitt 2.9) ohne Shadow Trees, `relatedTarget` und
/// Berührungsziele: den Pfad bauen, erst von außen nach innen (Capture),
/// dann von innen nach außen (Bubble) die Listener aufrufen, zuletzt
/// aufräumen. Ein `click` als `MouseEvent` aktiviert dabei das Ziel oder
/// einen Vorfahren ([`activation`]). Mit `legacy_target_override` ist
/// `target` das Fenster und `event.target` sein Dokument (für `load`).
/// Gibt zurück, ob das Ereignis nicht abgebrochen wurde.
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
    let result = dispatch_steps(
        agent,
        scope,
        host,
        event,
        record,
        target,
        legacy_target_override,
        &mut activated,
    );
    // Schritte 6 bis 9, auch wenn die Task abbricht.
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
    result?;
    let canceled = event::flags(agent, record) & event::CANCELED != 0;
    // Schritt 11: das Aktivierungsverhalten oder sein Rückgängigmachen.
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
    if let Some(node) = node_of(agent, scope, target) {
        let document = host.document.borrow();
        measure(agent, |work| document.measure_ancestors(node, work))?;
    }
    let mut path = vec![target];
    let mut parent = get_the_parent(agent, scope, host, target, is_load)?;
    while let Some(next) = parent {
        path.push(next);
        parent = get_the_parent(agent, scope, host, next, is_load)?;
    }
    let cell = new_cell(agent, scope, path.len())?;
    for (index, &item) in path.iter().enumerate() {
        cell_set(agent, cell, index, item);
    }
    cell_set(agent, record, event::PATH, cell);
    // Schritte 5.3, 5.4 und 5.9.3.1: das Ziel der Aktivierung, dann sein
    // *legacy-pre-activation behavior*.
    if is_activation_event(agent, event, event_type) {
        let bubbles = event::flags(agent, record) & event::BUBBLES != 0;
        for (index, &item) in path.iter().enumerate() {
            if index > 0 && !bubbles {
                break;
            }
            let Some(node) = node_of(agent, scope, item) else {
                continue;
            };
            let found = activation::behavior(&host.document.borrow(), node);
            if let Some(found) = found {
                *activated = Some(activation::pre_activation(agent, host, node, found)?);
                break;
            }
        }
    }
    // *invoke*, Schritt 1: Ohne Shadow Trees ist das Ziel immer das des
    // ersten Eintrags.
    cell_set(agent, record, event::TARGET, target_override);
    for (index, &item) in path.iter().enumerate().rev() {
        let phase = if index == 0 {
            Phase::AtTarget
        } else {
            Phase::Capturing
        };
        event::set_phase(agent, record, phase);
        invoke(agent, scope, host, event, record, event_type, item, true)?;
    }
    let bubbles = event::flags(agent, record) & event::BUBBLES != 0;
    for (index, &item) in path.iter().enumerate() {
        let phase = if index == 0 {
            Phase::AtTarget
        } else if bubbles {
            Phase::Bubbling
        } else {
            continue;
        };
        event::set_phase(agent, record, phase);
        invoke(agent, scope, host, event, record, event_type, item, false)?;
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

/// *invoke* und *inner invoke* für einen Eintrag des Pfads.
#[allow(clippy::too_many_arguments)]
fn invoke(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    event: Local<'_>,
    record: Local<'_>,
    event_type: Local<'_>,
    current: Local<'_>,
    capturing: bool,
) -> Completion<()> {
    if event::flags(agent, record) & event::STOP_PROPAGATION != 0 {
        return Ok(());
    }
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
        // merkt sich das Ereignis für `window.event`. Der Realm eines
        // Handlers ist der seines Ziels.
        let realm = if flags & HANDLER != 0 {
            relevant_realm(agent, scope, host, current)
        } else {
            let callback = cell_get(agent, scope, listener, LISTENER_CALLBACK);
            function_realm(agent, callback, host.top().realm)
        };
        let global = Some(agent.global_object(scope, realm));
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
fn clean_up_after_callback(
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
