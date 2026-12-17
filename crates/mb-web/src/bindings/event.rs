//! `Event` (DOM Standard, Abschnitt 2.2) mit den Unterklassen `ErrorEvent`
//! und `PromiseRejectionEvent` aus HTML (Abschnitte 8.1.4.7 und 8.1.6.7):
//!
//! ```webidl
//! [Exposed=*]
//! interface Event {
//!   constructor(DOMString type, optional EventInit eventInitDict = {});
//!   readonly attribute DOMString type;
//!   readonly attribute EventTarget? target;
//!   readonly attribute EventTarget? srcElement; // legacy
//!   readonly attribute EventTarget? currentTarget;
//!   sequence<EventTarget> composedPath();
//!   const unsigned short NONE = 0;
//!   const unsigned short CAPTURING_PHASE = 1;
//!   const unsigned short AT_TARGET = 2;
//!   const unsigned short BUBBLING_PHASE = 3;
//!   readonly attribute unsigned short eventPhase;
//!   undefined stopPropagation();
//!            attribute boolean cancelBubble; // legacy alias of .stopPropagation()
//!   undefined stopImmediatePropagation();
//!   readonly attribute boolean bubbles;
//!   readonly attribute boolean cancelable;
//!            attribute boolean returnValue;  // legacy
//!   undefined preventDefault();
//!   readonly attribute boolean defaultPrevented;
//!   readonly attribute boolean composed;
//!   [LegacyUnforgeable] readonly attribute boolean isTrusted;
//!   readonly attribute DOMHighResTimeStamp timeStamp;
//!   undefined initEvent(DOMString type, optional boolean bubbles = false, optional boolean cancelable = false); // legacy
//! };
//! dictionary EventInit {
//!   boolean bubbles = false;
//!   boolean cancelable = false;
//!   boolean composed = false;
//! };
//!
//! [Exposed=*]
//! interface ErrorEvent : Event {
//!   constructor(DOMString type, optional ErrorEventInit eventInitDict = {});
//!   readonly attribute DOMString message;
//!   readonly attribute USVString filename;
//!   readonly attribute unsigned long lineno;
//!   readonly attribute unsigned long colno;
//!   readonly attribute any error;
//! };
//! dictionary ErrorEventInit : EventInit {
//!   DOMString message = "";
//!   USVString filename = "";
//!   unsigned long lineno = 0;
//!   unsigned long colno = 0;
//!   any error;
//! };
//!
//! [Exposed=*]
//! interface PromiseRejectionEvent : Event {
//!   constructor(DOMString type, PromiseRejectionEventInit eventInitDict);
//!   readonly attribute object promise;
//!   readonly attribute any reason;
//! };
//! dictionary PromiseRejectionEventInit : EventInit {
//!   required object promise;
//!   any reason;
//! };
//! ```
//!
//! Der Zustand eines Ereignisses liegt in einer internen Zelle am ersten
//! Platz des Objekts ([`RECORD`]): die Flags des DOM Standard und die
//! Phase als ganze Zahl, dazu Art, Ziele, Zeitstempel, der Pfad während
//! des Versands und die Attribute der Unterklassen.

#![forbid(unsafe_code)]

use mb_js::agent::{Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::compare::is_strictly_equal;
use mb_js::heap::{Local, Scope};
use mb_js::operations::create_array_from_list;
use mb_js::platform::idl::{self, Integer};
use mb_js::platform::{
    Attribute, Constant, Interface, create_platform_object, create_platform_object_for, slot,
    this_object, throw_type_error,
};
use mb_js::realm::RealmId;
use mb_js::value::Value;

use super::{
    boolean, cell_get, cell_int, cell_len, cell_set, cell_set_int, entry, interface_object,
    new_cell, null, number, optional_boolean, require_arguments, spend_nodes, str_value,
    string_value,
};
use crate::script::host::window_host;

/// Der Platz des Objekts mit der internen Zelle des Zustands.
pub(crate) const RECORD: usize = 0;

// Die Felder der Zelle.
pub(crate) const FLAGS: usize = 0;
pub(crate) const TYPE: usize = 1;
pub(crate) const TARGET: usize = 2;
pub(crate) const CURRENT_TARGET: usize = 3;
const TIME_STAMP: usize = 4;
/// Der Pfad während des Versands, sonst *undefined*: eine Zelle mit
/// [`PATH_STRIDE`] Feldern je Eintrag (DOM: *struct*), siehe
/// [`PATH_INVOCATION_TARGET`] bis [`PATH_FLAGS`].
pub(crate) const PATH: usize = 5;
// `ErrorEvent`
const MESSAGE: usize = 6;
const FILENAME: usize = 7;
const LINENO: usize = 8;
const COLNO: usize = 9;
const ERROR: usize = 10;
// `PromiseRejectionEvent`
const PROMISE: usize = 6;
const REASON: usize = 7;
/// So viele Felder hat die Zelle; die ab 6 gehören den Unterklassen, auch
/// denen in [`super::ui_events`].
pub(crate) const FIELDS: usize = 21;

// Die Felder eines Eintrags im Pfad.
/// *invocation target*
pub(crate) const PATH_INVOCATION_TARGET: usize = 0;
/// *shadow-adjusted target*, sonst *null*.
pub(crate) const PATH_ADJUSTED_TARGET: usize = 1;
/// *relatedTarget*, sonst *null*.
pub(crate) const PATH_RELATED_TARGET: usize = 2;
/// Die Bits [`IN_SHADOW_TREE`], [`ROOT_OF_CLOSED_TREE`] und
/// [`SLOT_IN_CLOSED_TREE`] als ganze Zahl.
pub(crate) const PATH_FLAGS: usize = 3;
pub(crate) const PATH_STRIDE: usize = 4;
/// *invocation-target-in-shadow-tree*
pub(crate) const IN_SHADOW_TREE: i32 = 1;
/// *root-of-closed-tree*
pub(crate) const ROOT_OF_CLOSED_TREE: i32 = 1 << 1;
/// *slot-in-closed-tree*
pub(crate) const SLOT_IN_CLOSED_TREE: i32 = 1 << 2;

// Die Flags (DOM, Abschnitt 2.2), dazu `bubbles`, `cancelable` und
// `isTrusted`.
pub(crate) const STOP_PROPAGATION: i32 = 1;
pub(crate) const STOP_IMMEDIATE_PROPAGATION: i32 = 1 << 1;
pub(crate) const CANCELED: i32 = 1 << 2;
pub(crate) const IN_PASSIVE_LISTENER: i32 = 1 << 3;
pub(crate) const COMPOSED: i32 = 1 << 4;
pub(crate) const INITIALIZED: i32 = 1 << 5;
pub(crate) const DISPATCH: i32 = 1 << 6;
pub(crate) const BUBBLES: i32 = 1 << 7;
pub(crate) const CANCELABLE: i32 = 1 << 8;
pub(crate) const TRUSTED: i32 = 1 << 9;
/// Die Phase steht in den Bits ab hier.
const PHASE_SHIFT: i32 = 10;
const PHASE_MASK: i32 = 3 << PHASE_SHIFT;

/// `eventPhase`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    None = 0,
    Capturing = 1,
    AtTarget = 2,
    Bubbling = 3,
}

static OBJECT: Builtin = interface_object("Event", 1, construct_event);

static TYPE_GETTER: Builtin = entry("get type", 0, get_type);
static TARGET_GETTER: Builtin = entry("get target", 0, get_target);
static SRC_ELEMENT_GETTER: Builtin = entry("get srcElement", 0, get_target);
static CURRENT_TARGET_GETTER: Builtin = entry("get currentTarget", 0, get_current_target);
static EVENT_PHASE_GETTER: Builtin = entry("get eventPhase", 0, get_event_phase);
static CANCEL_BUBBLE_GETTER: Builtin = entry("get cancelBubble", 0, get_cancel_bubble);
static CANCEL_BUBBLE_SETTER: Builtin = entry("set cancelBubble", 1, set_cancel_bubble);
static BUBBLES_GETTER: Builtin = entry("get bubbles", 0, get_bubbles);
static CANCELABLE_GETTER: Builtin = entry("get cancelable", 0, get_cancelable);
static RETURN_VALUE_GETTER: Builtin = entry("get returnValue", 0, get_return_value);
static RETURN_VALUE_SETTER: Builtin = entry("set returnValue", 1, set_return_value);
static DEFAULT_PREVENTED_GETTER: Builtin = entry("get defaultPrevented", 0, get_default_prevented);
static COMPOSED_GETTER: Builtin = entry("get composed", 0, get_composed);
static IS_TRUSTED_GETTER: Builtin = entry("get isTrusted", 0, get_is_trusted);
static TIME_STAMP_GETTER: Builtin = entry("get timeStamp", 0, get_time_stamp);

static ATTRIBUTES: [Attribute; 13] = [
    Attribute::readonly("type", &TYPE_GETTER),
    Attribute::readonly("target", &TARGET_GETTER),
    Attribute::readonly("srcElement", &SRC_ELEMENT_GETTER),
    Attribute::readonly("currentTarget", &CURRENT_TARGET_GETTER),
    Attribute::readonly("eventPhase", &EVENT_PHASE_GETTER),
    Attribute::writable("cancelBubble", &CANCEL_BUBBLE_GETTER, &CANCEL_BUBBLE_SETTER),
    Attribute::readonly("bubbles", &BUBBLES_GETTER),
    Attribute::readonly("cancelable", &CANCELABLE_GETTER),
    Attribute::writable("returnValue", &RETURN_VALUE_GETTER, &RETURN_VALUE_SETTER),
    Attribute::readonly("defaultPrevented", &DEFAULT_PREVENTED_GETTER),
    Attribute::readonly("composed", &COMPOSED_GETTER),
    Attribute {
        name: "isTrusted",
        getter: &IS_TRUSTED_GETTER,
        setter: None,
        unforgeable: true,
    },
    Attribute::readonly("timeStamp", &TIME_STAMP_GETTER),
];

static OPERATIONS: [Builtin; 5] = [
    entry("composedPath", 0, composed_path),
    entry("stopPropagation", 0, stop_propagation),
    entry("stopImmediatePropagation", 0, stop_immediate_propagation),
    entry("preventDefault", 0, prevent_default),
    entry("initEvent", 1, init_event),
];

static CONSTANTS: [Constant; 4] = [
    Constant {
        name: "NONE",
        value: 0.0,
    },
    Constant {
        name: "CAPTURING_PHASE",
        value: 1.0,
    },
    Constant {
        name: "AT_TARGET",
        value: 2.0,
    },
    Constant {
        name: "BUBBLING_PHASE",
        value: 3.0,
    },
];

/// Die Schnittstelle `Event`.
pub(crate) static EVENT: Interface = Interface {
    constants: &CONSTANTS,
    attributes: &ATTRIBUTES,
    operations: &OPERATIONS,
    ..Interface::new("Event", &OBJECT)
};

static ERROR_EVENT_OBJECT: Builtin = interface_object("ErrorEvent", 1, construct_error_event);
static MESSAGE_GETTER: Builtin = entry("get message", 0, get_message);
static FILENAME_GETTER: Builtin = entry("get filename", 0, get_filename);
static LINENO_GETTER: Builtin = entry("get lineno", 0, get_lineno);
static COLNO_GETTER: Builtin = entry("get colno", 0, get_colno);
static ERROR_GETTER: Builtin = entry("get error", 0, get_error);

static ERROR_EVENT_ATTRIBUTES: [Attribute; 5] = [
    Attribute::readonly("message", &MESSAGE_GETTER),
    Attribute::readonly("filename", &FILENAME_GETTER),
    Attribute::readonly("lineno", &LINENO_GETTER),
    Attribute::readonly("colno", &COLNO_GETTER),
    Attribute::readonly("error", &ERROR_GETTER),
];

/// Die Schnittstelle `ErrorEvent`.
pub(crate) static ERROR_EVENT: Interface = Interface {
    parent: Some(&EVENT),
    attributes: &ERROR_EVENT_ATTRIBUTES,
    ..Interface::new("ErrorEvent", &ERROR_EVENT_OBJECT)
};

static PROMISE_REJECTION_EVENT_OBJECT: Builtin = interface_object(
    "PromiseRejectionEvent",
    2,
    construct_promise_rejection_event,
);
static PROMISE_GETTER: Builtin = entry("get promise", 0, get_promise);
static REASON_GETTER: Builtin = entry("get reason", 0, get_reason);

static PROMISE_REJECTION_EVENT_ATTRIBUTES: [Attribute; 2] = [
    Attribute::readonly("promise", &PROMISE_GETTER),
    Attribute::readonly("reason", &REASON_GETTER),
];

/// Die Schnittstelle `PromiseRejectionEvent`.
pub(crate) static PROMISE_REJECTION_EVENT: Interface = Interface {
    parent: Some(&EVENT),
    attributes: &PROMISE_REJECTION_EVENT_ATTRIBUTES,
    ..Interface::new("PromiseRejectionEvent", &PROMISE_REJECTION_EVENT_OBJECT)
};

// Zugriff auf den Zustand

/// Die interne Zelle eines Ereignisses.
pub(crate) fn record<'s>(agent: &Agent, scope: &'s Scope, event: Local<'_>) -> Local<'s> {
    slot(agent, scope, event, RECORD)
}

pub(crate) fn flags(agent: &Agent, record: Local<'_>) -> i32 {
    cell_int(agent, record, FLAGS)
}

pub(crate) fn set_flags(agent: &Agent, record: Local<'_>, flags: i32) {
    cell_set_int(agent, record, FLAGS, flags);
}

/// Setzt die Flags `set` und löscht `clear`.
pub(crate) fn update_flags(agent: &Agent, record: Local<'_>, set: i32, clear: i32) {
    let flags = (flags(agent, record) | set) & !clear;
    set_flags(agent, record, flags);
}

pub(crate) fn set_phase(agent: &Agent, record: Local<'_>, phase: Phase) {
    let flags = (flags(agent, record) & !PHASE_MASK) | ((phase as i32) << PHASE_SHIFT);
    set_flags(agent, record, flags);
}

/// *set the canceled flag* (DOM, Abschnitt 2.2).
pub(crate) fn set_canceled(agent: &Agent, record: Local<'_>) {
    let flags = flags(agent, record);
    if flags & CANCELABLE != 0 && flags & IN_PASSIVE_LISTENER == 0 {
        set_flags(agent, record, flags | CANCELED);
    }
}

/// Ein neues Ereignis aus `interface` (*create an event* ohne
/// Konstruktor), schon initialisiert, mit `type`, `bubbles` und
/// `cancelable`, im Realm `realm`. Der Aufrufer setzt weitere Felder und
/// `isTrusted` ([`set_trusted`]).
pub(crate) fn create_event<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    realm: RealmId,
    interface: &'static Interface,
    event_type: &str,
    bubbles: bool,
    cancelable: bool,
) -> Completion<(Local<'s>, Local<'s>)> {
    let event_type = str_value(agent, scope, event_type)?;
    let record = new_record(agent, scope, event_type)?;
    let mut flags = INITIALIZED;
    if bubbles {
        flags |= BUBBLES;
    }
    if cancelable {
        flags |= CANCELABLE;
    }
    set_flags(agent, record, flags);
    let event = create_platform_object(agent, scope, realm, interface, &[record])?;
    Ok((event, record))
}

/// Macht ein Ereignis zu einem des Browsers (`isTrusted`), wie *fire an
/// event* es verlangt.
pub(crate) fn set_trusted(agent: &Agent, record: Local<'_>) {
    update_flags(agent, record, TRUSTED, 0);
}

/// Die Attribute eines `ErrorEvent` aus *report an exception*.
pub(crate) fn set_error_fields(
    agent: &mut Agent,
    scope: &Scope,
    record: Local<'_>,
    message: &str,
    filename: &str,
    error: Local<'_>,
) -> Completion<()> {
    let message = str_value(agent, scope, message)?;
    let filename = str_value(agent, scope, filename)?;
    cell_set(agent, record, MESSAGE, message);
    cell_set(agent, record, FILENAME, filename);
    cell_set(agent, record, ERROR, error);
    Ok(())
}

/// Die Attribute eines `PromiseRejectionEvent`.
pub(crate) fn set_rejection_fields(
    agent: &Agent,
    record: Local<'_>,
    promise: Local<'_>,
    reason: Local<'_>,
) {
    cell_set(agent, record, PROMISE, promise);
    cell_set(agent, record, REASON, reason);
}

/// Eine neue Zelle mit `type`, Zielen *null*, dem Zeitstempel von jetzt
/// und den Vorgaben der Unterklassen.
pub(crate) fn new_record<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    event_type: Local<'_>,
) -> Completion<Local<'s>> {
    let record = new_cell(agent, scope, FIELDS)?;
    let now = window_host(agent)?.now();
    let null = null(agent, scope);
    let zero = number(agent, scope, 0.0);
    let empty = string_value(agent, scope, &[])?;
    cell_set(agent, record, TYPE, event_type);
    cell_set(agent, record, TARGET, null);
    cell_set(agent, record, CURRENT_TARGET, null);
    let time = number(agent, scope, now);
    cell_set(agent, record, TIME_STAMP, time);
    // Die Vorgaben von `ErrorEvent`; `error` bleibt *undefined*, und
    // `PromiseRejectionEvent` setzt seine Felder selbst.
    cell_set(agent, record, MESSAGE, empty);
    cell_set(agent, record, FILENAME, empty);
    cell_set(agent, record, LINENO, zero);
    cell_set(agent, record, COLNO, zero);
    Ok(record)
}

/// `this` als Ereignis von `interface` und seine Zelle.
pub(crate) fn this_record<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    interface: &'static Interface,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, interface)?;
    Ok(record(agent, scope, this))
}

/// Ob ein Flag in `this` gesetzt ist.
fn flag<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    mask: i32,
) -> Completion<Local<'s>> {
    let record = this_record(agent, scope, call, &EVENT)?;
    Ok(boolean(agent, scope, flags(agent, record) & mask != 0))
}

/// Ein Feld von `this`.
pub(crate) fn field<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    interface: &'static Interface,
    index: usize,
) -> Completion<Local<'s>> {
    let record = this_record(agent, scope, call, interface)?;
    Ok(cell_get(agent, scope, record, index))
}

// Konstruktoren

/// Die Mitglieder von `EventInit` in lexikographischer Reihenfolge, als
/// Flags.
pub(crate) fn event_init(agent: &mut Agent, scope: &Scope, init: Local<'_>) -> Completion<i32> {
    let mut flags = INITIALIZED;
    for (name, mask) in [
        ("bubbles", BUBBLES),
        ("cancelable", CANCELABLE),
        ("composed", COMPOSED),
    ] {
        if let Some(value) = idl::dictionary_member(agent, scope, init, name)?
            && idl::to_boolean(agent, value)
        {
            flags |= mask;
        }
    }
    Ok(flags)
}

/// Die Schritte von *constructing events* nach dem Umwandeln der
/// Argumente: das Objekt für new.target, Zeitstempel, `type` und Flags.
pub(crate) fn construct<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    interface: &'static Interface,
    event_type: Local<'_>,
    flags: i32,
) -> Completion<(Local<'s>, Local<'s>)> {
    let record = new_record(agent, scope, event_type)?;
    set_flags(agent, record, flags);
    let event = create_platform_object_for(agent, scope, call, interface, &[record])?;
    Ok((event, record))
}

fn construct_event<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    mb_js::platform::require_new_target(agent, call)?;
    require_arguments(agent, call, 1)?;
    let event_type = call.argument(agent, scope, 0);
    let event_type = idl::to_dom_string(agent, scope, event_type)?;
    let init = call.argument(agent, scope, 1);
    let flags = event_init(agent, scope, init)?;
    let (event, _) = construct(agent, scope, call, &EVENT, event_type, flags)?;
    Ok(event)
}

fn construct_error_event<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    mb_js::platform::require_new_target(agent, call)?;
    require_arguments(agent, call, 1)?;
    let event_type = call.argument(agent, scope, 0);
    let event_type = idl::to_dom_string(agent, scope, event_type)?;
    let init = call.argument(agent, scope, 1);
    let flags = event_init(agent, scope, init)?;
    // Die eigenen Mitglieder in lexikographischer Reihenfolge.
    let colno = match idl::dictionary_member(agent, scope, init, "colno")? {
        Some(value) => idl::to_unsigned_long(agent, scope, value, Integer::Wrap)?,
        None => 0,
    };
    let error = idl::dictionary_member(agent, scope, init, "error")?;
    let filename = match idl::dictionary_member(agent, scope, init, "filename")? {
        Some(value) => Some(idl::to_usv_string(agent, scope, value)?),
        None => None,
    };
    let lineno = match idl::dictionary_member(agent, scope, init, "lineno")? {
        Some(value) => idl::to_unsigned_long(agent, scope, value, Integer::Wrap)?,
        None => 0,
    };
    let message = match idl::dictionary_member(agent, scope, init, "message")? {
        Some(value) => Some(idl::to_dom_string(agent, scope, value)?),
        None => None,
    };
    let (event, record) = construct(agent, scope, call, &ERROR_EVENT, event_type, flags)?;
    if let Some(message) = message {
        cell_set(agent, record, MESSAGE, message);
    }
    if let Some(filename) = filename {
        cell_set(agent, record, FILENAME, filename);
    }
    let lineno = number(agent, scope, f64::from(lineno));
    cell_set(agent, record, LINENO, lineno);
    let colno = number(agent, scope, f64::from(colno));
    cell_set(agent, record, COLNO, colno);
    if let Some(error) = error {
        cell_set(agent, record, ERROR, error);
    }
    Ok(event)
}

fn construct_promise_rejection_event<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    mb_js::platform::require_new_target(agent, call)?;
    require_arguments(agent, call, 2)?;
    let event_type = call.argument(agent, scope, 0);
    let event_type = idl::to_dom_string(agent, scope, event_type)?;
    let init = call.argument(agent, scope, 1);
    let flags = event_init(agent, scope, init)?;
    // `promise` ist Pflicht.
    let Some(promise) = idl::dictionary_member(agent, scope, init, "promise")? else {
        return Err(throw_type_error(agent));
    };
    let promise = idl::to_object_value(agent, scope, promise)?;
    let reason = idl::dictionary_member(agent, scope, init, "reason")?
        .unwrap_or_else(|| idl::undefined(agent, scope));
    let (event, record) = construct(
        agent,
        scope,
        call,
        &PROMISE_REJECTION_EVENT,
        event_type,
        flags,
    )?;
    set_rejection_fields(agent, record, promise, reason);
    Ok(event)
}

// Attribute

fn get_type<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    field(agent, scope, call, &EVENT, TYPE)
}

fn get_target<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    field(agent, scope, call, &EVENT, TARGET)
}

fn get_current_target<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    field(agent, scope, call, &EVENT, CURRENT_TARGET)
}

fn get_event_phase<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let record = this_record(agent, scope, call, &EVENT)?;
    let phase = (flags(agent, record) & PHASE_MASK) >> PHASE_SHIFT;
    Ok(agent.heap().local(scope, Value::int32(phase)))
}

fn get_cancel_bubble<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    flag(agent, scope, call, STOP_PROPAGATION)
}

/// `cancelBubble = true` hält die Weitergabe an; `false` tut nichts.
fn set_cancel_bubble<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let record = this_record(agent, scope, call, &EVENT)?;
    require_arguments(agent, call, 1)?;
    if optional_boolean(agent, call, 0) {
        update_flags(agent, record, STOP_PROPAGATION, 0);
    }
    Ok(idl::undefined(agent, scope))
}

fn get_bubbles<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    flag(agent, scope, call, BUBBLES)
}

fn get_cancelable<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    flag(agent, scope, call, CANCELABLE)
}

/// `returnValue`: `false`, wenn das Ereignis abgebrochen ist.
fn get_return_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let record = this_record(agent, scope, call, &EVENT)?;
    Ok(boolean(agent, scope, flags(agent, record) & CANCELED == 0))
}

/// `returnValue = false` bricht ab, wie `preventDefault()`; `true` tut
/// nichts.
fn set_return_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let record = this_record(agent, scope, call, &EVENT)?;
    require_arguments(agent, call, 1)?;
    if !optional_boolean(agent, call, 0) {
        set_canceled(agent, record);
    }
    Ok(idl::undefined(agent, scope))
}

fn get_default_prevented<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    flag(agent, scope, call, CANCELED)
}

fn get_composed<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    flag(agent, scope, call, COMPOSED)
}

fn get_is_trusted<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    flag(agent, scope, call, TRUSTED)
}

fn get_time_stamp<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    field(agent, scope, call, &EVENT, TIME_STAMP)
}

// Operationen

/// `composedPath()` (DOM, Abschnitt 2.2): die Aufrufziele des Pfads um das
/// aktuelle Ziel herum, ohne die in geschlossenen Shadow Trees, in die das
/// aktuelle Ziel nicht hineinsieht; außerhalb des Versands nichts.
fn composed_path<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let record = this_record(agent, scope, call, &EVENT)?;
    let path = cell_get(agent, scope, record, PATH);
    let size = cell_len(agent, path) / PATH_STRIDE;
    spend_nodes(agent, size)?;
    if size == 0 {
        return create_array_from_list(agent, scope, call.realm, &[]);
    }
    let flags = |index: usize| cell_int(agent, path, index * PATH_STRIDE + PATH_FLAGS);
    let invocation = |index: usize| {
        cell_get(
            agent,
            scope,
            path,
            index * PATH_STRIDE + PATH_INVOCATION_TARGET,
        )
    };
    let current_target = cell_get(agent, scope, record, CURRENT_TARGET);
    // Schritte 7 bis 10: die Stelle des aktuellen Ziels und wie tief es in
    // geschlossenen Bäumen steckt.
    let mut current_index = 0;
    let mut current_level: i64 = 0;
    for index in (0..size).rev() {
        if flags(index) & ROOT_OF_CLOSED_TREE != 0 {
            current_level += 1;
        }
        let heap = agent.heap();
        if is_strictly_equal(heap, heap.get(invocation(index)), heap.get(current_target)) {
            current_index = index;
            break;
        }
        if flags(index) & SLOT_IN_CLOSED_TREE != 0 {
            current_level -= 1;
        }
    }
    // Schritte 11 bis 13: nach innen.
    let mut before = Vec::new();
    let (mut level, mut max_level) = (current_level, current_level);
    for index in (0..current_index).rev() {
        if flags(index) & ROOT_OF_CLOSED_TREE != 0 {
            level += 1;
        }
        if level <= max_level {
            before.push(invocation(index));
        }
        if flags(index) & SLOT_IN_CLOSED_TREE != 0 {
            level -= 1;
            max_level = max_level.min(level);
        }
    }
    before.reverse();
    before.push(current_target);
    // Schritte 14 bis 16: nach außen.
    let (mut level, mut max_level) = (current_level, current_level);
    for index in current_index.saturating_add(1)..size {
        if flags(index) & SLOT_IN_CLOSED_TREE != 0 {
            level += 1;
        }
        if level <= max_level {
            before.push(invocation(index));
        }
        if flags(index) & ROOT_OF_CLOSED_TREE != 0 {
            level -= 1;
            max_level = max_level.min(level);
        }
    }
    create_array_from_list(agent, scope, call.realm, &before)
}

fn stop_propagation<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let record = this_record(agent, scope, call, &EVENT)?;
    update_flags(agent, record, STOP_PROPAGATION, 0);
    Ok(idl::undefined(agent, scope))
}

fn stop_immediate_propagation<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let record = this_record(agent, scope, call, &EVENT)?;
    update_flags(
        agent,
        record,
        STOP_PROPAGATION | STOP_IMMEDIATE_PROPAGATION,
        0,
    );
    Ok(idl::undefined(agent, scope))
}

fn prevent_default<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let record = this_record(agent, scope, call, &EVENT)?;
    set_canceled(agent, record);
    Ok(idl::undefined(agent, scope))
}

/// `initEvent(type, bubbles, cancelable)`: Während des Versands tut es
/// nichts, sonst setzt es das Ereignis zurück (*initialize*).
fn init_event<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let record = this_record(agent, scope, call, &EVENT)?;
    require_arguments(agent, call, 1)?;
    let event_type = call.argument(agent, scope, 0);
    let event_type = idl::to_dom_string(agent, scope, event_type)?;
    let bubbles = optional_boolean(agent, call, 1);
    let cancelable = optional_boolean(agent, call, 2);
    initialize(agent, scope, record, event_type, bubbles, cancelable);
    Ok(idl::undefined(agent, scope))
}

/// Die Schritte von `initEvent` und der anderen `init…Event` nach dem
/// Umwandeln der Argumente: Während des Versands geschieht nichts, und es
/// kommt `false`; sonst *initialize*: Flags zurück, `isTrusted` aus, Ziel
/// *null*, `composed` bleibt; dann `true`.
pub(crate) fn initialize(
    agent: &Agent,
    scope: &Scope,
    record: Local<'_>,
    event_type: Local<'_>,
    bubbles: bool,
    cancelable: bool,
) -> bool {
    let old = flags(agent, record);
    if old & DISPATCH != 0 {
        return false;
    }
    let mut flags = INITIALIZED | (old & COMPOSED);
    if bubbles {
        flags |= BUBBLES;
    }
    if cancelable {
        flags |= CANCELABLE;
    }
    set_flags(agent, record, flags);
    cell_set(agent, record, TYPE, event_type);
    let null = null(agent, scope);
    cell_set(agent, record, TARGET, null);
    true
}

/// Ob das Ereignis initialisiert ist und nicht gerade versandt wird, wie
/// `dispatchEvent` es verlangt.
pub(crate) fn can_dispatch(agent: &Agent, record: Local<'_>) -> bool {
    let flags = flags(agent, record);
    flags & INITIALIZED != 0 && flags & DISPATCH == 0
}

/// Löscht `isTrusted`, wie `dispatchEvent` es tut.
pub(crate) fn clear_trusted(agent: &Agent, record: Local<'_>) {
    update_flags(agent, record, 0, TRUSTED);
}

// `ErrorEvent`

/// Die fünf Argumente eines Handlers `onerror` am Fenster: `message`,
/// `filename`, `lineno`, `colno` und `error` des Ereignisses.
pub(crate) fn error_arguments<'s>(
    agent: &Agent,
    scope: &'s Scope,
    record: Local<'_>,
) -> [Local<'s>; 5] {
    [MESSAGE, FILENAME, LINENO, COLNO, ERROR].map(|index| cell_get(agent, scope, record, index))
}

fn get_message<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    field(agent, scope, call, &ERROR_EVENT, MESSAGE)
}

fn get_filename<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    field(agent, scope, call, &ERROR_EVENT, FILENAME)
}

fn get_lineno<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    field(agent, scope, call, &ERROR_EVENT, LINENO)
}

fn get_colno<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    field(agent, scope, call, &ERROR_EVENT, COLNO)
}

fn get_error<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    field(agent, scope, call, &ERROR_EVENT, ERROR)
}

// `PromiseRejectionEvent`

fn get_promise<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    field(agent, scope, call, &PROMISE_REJECTION_EVENT, PROMISE)
}

fn get_reason<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    field(agent, scope, call, &PROMISE_REJECTION_EVENT, REASON)
}
