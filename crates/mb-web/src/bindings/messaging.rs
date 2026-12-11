//! Nachrichten zwischen Fenstern aus HTML: `MessageEvent` (Abschnitt 9.1),
//! `postMessage` am `Window` (Abschnitt 9.3) und `structuredClone`
//! (*structured cloning API*):
//!
//! ```webidl
//! [Exposed=(Window,Worker,AudioWorklet)]
//! interface MessageEvent : Event {
//!   constructor(DOMString type, optional MessageEventInit eventInitDict = {});
//!   readonly attribute any data;
//!   readonly attribute USVString origin;
//!   readonly attribute DOMString lastEventId;
//!   readonly attribute MessageEventSource? source;
//!   readonly attribute FrozenArray<MessagePort> ports;
//!   undefined initMessageEvent(DOMString type, optional boolean bubbles = false, optional boolean cancelable = false, optional any data = null, optional USVString origin = "", optional DOMString lastEventId = "", optional MessageEventSource? source = null, optional sequence<MessagePort> ports = []);
//! };
//! dictionary MessageEventInit : EventInit {
//!   any data = null;
//!   USVString origin = "";
//!   DOMString lastEventId = "";
//!   MessageEventSource? source = null;
//!   sequence<MessagePort> ports = [];
//! };
//! typedef (WindowProxy or MessagePort or ServiceWorker) MessageEventSource;
//!
//! partial interface Window {
//!   undefined postMessage(any message, USVString targetOrigin, optional sequence<object> transfer = []);
//!   undefined postMessage(any message, optional WindowPostMessageOptions options = {});
//!   any structuredClone(any value, optional StructuredSerializeOptions options = {});
//! };
//! dictionary StructuredSerializeOptions { sequence<object> transfer = []; };
//! dictionary WindowPostMessageOptions : StructuredSerializeOptions {
//!   USVString targetOrigin = "/";
//! };
//! ```
//!
//! Es gibt noch keine `MessagePort` und keine `ServiceWorker`: `source` ist
//! ein `WindowProxy` oder *null*, und jedes Element in `ports` ist ein
//! TypeError, also ist `ports` immer leer. Das eingefrorene Array legt der
//! Getter beim ersten Lesen an und behält es, bis `initMessageEvent` es
//! verwirft. Den Wert klonen [`mb_js::platform::structured_serialize`] und
//! [`mb_js::platform::structured_deserialize`]; die Herkunft, das Ziel und
//! die Task einer Nachricht stehen in [`crate::script::messaging`]. Der
//! Absender (*incumbent settings object*) ist das Fenster des Skripts, das
//! `postMessage` rief, auch über eingebaute Funktionen wie `call` aus einem
//! anderen Realm ([`mb_js::builtin::BuiltinCall::caller_realm`]).

#![forbid(unsafe_code)]

use mb_js::agent::{Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::heap::{Local, Scope};
use mb_js::platform::idl;
use mb_js::platform::{
    Attribute, Interface, create_frozen_array, implements, structured_deserialize,
    structured_serialize, throw_dom_exception, throw_type_error,
};
use mb_js::realm::RealmId;

use super::event::{self, EVENT};
use super::window::{WINDOW, this_window};
use super::{
    cell_get, cell_set, entry, interface_object, is_object, null, optional_boolean,
    require_arguments, str_value, string_value,
};
use crate::script::messaging::{queue_message, target_origin, window_origin};

// Die Felder der Zelle ab 6.
/// `MessageEvent.data`.
const DATA: usize = 6;
/// `MessageEvent.origin`.
const ORIGIN: usize = 7;
/// `MessageEvent.lastEventId`.
const LAST_EVENT_ID: usize = 8;
/// `MessageEvent.source`.
const SOURCE: usize = 9;
/// `MessageEvent.ports`: das eingefrorene Array, sobald der Getter es
/// angelegt hat, sonst *undefined*.
const PORTS: usize = 10;

static MESSAGE_EVENT_OBJECT: Builtin = interface_object("MessageEvent", 1, construct_message_event);
static DATA_GETTER: Builtin = entry("get data", 0, get_data);
static ORIGIN_GETTER: Builtin = entry("get origin", 0, get_origin);
static LAST_EVENT_ID_GETTER: Builtin = entry("get lastEventId", 0, get_last_event_id);
static SOURCE_GETTER: Builtin = entry("get source", 0, get_source);
static PORTS_GETTER: Builtin = entry("get ports", 0, get_ports);
static MESSAGE_EVENT_ATTRIBUTES: [Attribute; 5] = [
    Attribute::readonly("data", &DATA_GETTER),
    Attribute::readonly("origin", &ORIGIN_GETTER),
    Attribute::readonly("lastEventId", &LAST_EVENT_ID_GETTER),
    Attribute::readonly("source", &SOURCE_GETTER),
    Attribute::readonly("ports", &PORTS_GETTER),
];
static MESSAGE_EVENT_OPERATIONS: [Builtin; 1] = [entry("initMessageEvent", 1, init_message_event)];

/// Die Schnittstelle `MessageEvent`.
pub(crate) static MESSAGE_EVENT: Interface = Interface {
    parent: Some(&EVENT),
    attributes: &MESSAGE_EVENT_ATTRIBUTES,
    operations: &MESSAGE_EVENT_OPERATIONS,
    ..Interface::new("MessageEvent", &MESSAGE_EVENT_OBJECT)
};

fn get_data<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    event::field(agent, scope, call, &MESSAGE_EVENT, DATA)
}

fn get_origin<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    event::field(agent, scope, call, &MESSAGE_EVENT, ORIGIN)
}

fn get_last_event_id<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    event::field(agent, scope, call, &MESSAGE_EVENT, LAST_EVENT_ID)
}

fn get_source<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    event::field(agent, scope, call, &MESSAGE_EVENT, SOURCE)
}

/// `ports`: immer dasselbe eingefrorene Array, bis `initMessageEvent` ein
/// neues verlangt.
fn get_ports<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let record = event::this_record(agent, scope, call, &MESSAGE_EVENT)?;
    let ports = cell_get(agent, scope, record, PORTS);
    if is_object(agent, ports) {
        return Ok(ports);
    }
    let ports = create_frozen_array(agent, scope, call.realm, &[])?;
    cell_set(agent, record, PORTS, ports);
    Ok(ports)
}

/// Setzt die Felder auf ihre Vorgaben, für `createEvent`.
pub(crate) fn defaults(agent: &mut Agent, scope: &Scope, record: Local<'_>) -> Completion<()> {
    let null = null(agent, scope);
    let empty = string_value(agent, scope, &[])?;
    let undefined = idl::undefined(agent, scope);
    cell_set(agent, record, DATA, null);
    cell_set(agent, record, ORIGIN, empty);
    cell_set(agent, record, LAST_EVENT_ID, empty);
    cell_set(agent, record, SOURCE, null);
    cell_set(agent, record, PORTS, undefined);
    Ok(())
}

/// Ein Wert vom Typ `MessageEventSource?`: *null* oder ein `WindowProxy`.
fn to_source<'s>(agent: &mut Agent, scope: &'s Scope, value: Local<'s>) -> Completion<Local<'s>> {
    if idl::is_nullish(agent, value) {
        return Ok(null(agent, scope));
    }
    if implements(agent, value, &WINDOW) {
        return Ok(value);
    }
    Err(throw_type_error(agent))
}

/// Ein Wert vom Typ `sequence<MessagePort>`. Es gibt noch keine
/// `MessagePort`, also ist jedes Element ein TypeError.
fn to_ports(agent: &mut Agent, scope: &Scope, value: Local<'_>) -> Completion<()> {
    idl::to_sequence(agent, scope, value, |agent, _, _| {
        Err::<(), _>(throw_type_error(agent))
    })?;
    Ok(())
}

/// Ein Wert vom Typ `USVString`.
fn to_usv<'s>(agent: &mut Agent, scope: &'s Scope, value: Local<'_>) -> Completion<Local<'s>> {
    idl::to_usv_string(agent, scope, value)
}

fn construct_message_event<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    mb_js::platform::require_new_target(agent, call)?;
    require_arguments(agent, call, 1)?;
    let event_type = call.argument(agent, scope, 0);
    let event_type = idl::to_dom_string(agent, scope, event_type)?;
    let init = call.argument(agent, scope, 1);
    let flags = event::event_init(agent, scope, init)?;
    // Die eigenen Mitglieder in lexikographischer Reihenfolge.
    let data =
        idl::dictionary_member(agent, scope, init, "data")?.unwrap_or_else(|| null(agent, scope));
    let last_event_id = match idl::dictionary_member(agent, scope, init, "lastEventId")? {
        Some(value) => idl::to_dom_string(agent, scope, value)?,
        None => string_value(agent, scope, &[])?,
    };
    let origin = match idl::dictionary_member(agent, scope, init, "origin")? {
        Some(value) => to_usv(agent, scope, value)?,
        None => string_value(agent, scope, &[])?,
    };
    if let Some(ports) = idl::dictionary_member(agent, scope, init, "ports")? {
        to_ports(agent, scope, ports)?;
    }
    let source = match idl::dictionary_member(agent, scope, init, "source")? {
        Some(value) => to_source(agent, scope, value)?,
        None => null(agent, scope),
    };
    let (event, record) = event::construct(agent, scope, call, &MESSAGE_EVENT, event_type, flags)?;
    cell_set(agent, record, DATA, data);
    cell_set(agent, record, ORIGIN, origin);
    cell_set(agent, record, LAST_EVENT_ID, last_event_id);
    cell_set(agent, record, SOURCE, source);
    Ok(event)
}

/// Das Argument `index`, wenn es da und nicht *undefined* ist.
fn present<'s>(
    agent: &Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    index: usize,
) -> Option<Local<'s>> {
    let value = call.argument(agent, scope, index);
    (!agent.heap().get(value).is_undefined()).then_some(value)
}

fn init_message_event<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let record = event::this_record(agent, scope, call, &MESSAGE_EVENT)?;
    require_arguments(agent, call, 1)?;
    let event_type = call.argument(agent, scope, 0);
    let event_type = idl::to_dom_string(agent, scope, event_type)?;
    let bubbles = optional_boolean(agent, call, 1);
    let cancelable = optional_boolean(agent, call, 2);
    let data = present(agent, scope, call, 3).unwrap_or_else(|| null(agent, scope));
    let origin = match present(agent, scope, call, 4) {
        Some(value) => to_usv(agent, scope, value)?,
        None => string_value(agent, scope, &[])?,
    };
    let last_event_id = match present(agent, scope, call, 5) {
        Some(value) => idl::to_dom_string(agent, scope, value)?,
        None => string_value(agent, scope, &[])?,
    };
    let source = match present(agent, scope, call, 6) {
        Some(value) => to_source(agent, scope, value)?,
        None => null(agent, scope),
    };
    if let Some(ports) = present(agent, scope, call, 7) {
        to_ports(agent, scope, ports)?;
    }
    if event::initialize(agent, scope, record, event_type, bubbles, cancelable) {
        let undefined = idl::undefined(agent, scope);
        cell_set(agent, record, DATA, data);
        cell_set(agent, record, ORIGIN, origin);
        cell_set(agent, record, LAST_EVENT_ID, last_event_id);
        cell_set(agent, record, SOURCE, source);
        cell_set(agent, record, PORTS, undefined);
    }
    Ok(idl::undefined(agent, scope))
}

/// Ein `MessageEvent` des Browsers namens `event_type` (`message` oder
/// `messageerror`) mit `data`, `origin` und `source`, schon initialisiert,
/// im Realm des Fensters, das es bekommt.
pub(crate) fn create_message_event<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    realm: RealmId,
    event_type: &str,
    data: Local<'_>,
    origin: &str,
    source: Local<'_>,
) -> Completion<(Local<'s>, Local<'s>)> {
    let (event, record) = event::create_event(
        agent,
        scope,
        realm,
        &MESSAGE_EVENT,
        event_type,
        false,
        false,
    )?;
    defaults(agent, scope, record)?;
    let origin = str_value(agent, scope, origin)?;
    cell_set(agent, record, DATA, data);
    cell_set(agent, record, ORIGIN, origin);
    cell_set(agent, record, SOURCE, source);
    Ok((event, record))
}

// postMessage und structuredClone

/// Ein Wert vom Typ `sequence<object>` für `transfer`.
fn to_transfer<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    value: Local<'_>,
) -> Completion<Vec<Local<'s>>> {
    idl::to_sequence(agent, scope, value, |agent, _, item| {
        if is_object(agent, item) {
            Ok(item)
        } else {
            Err(throw_type_error(agent))
        }
    })
}

/// Das Mitglied `transfer` von `StructuredSerializeOptions`.
fn transfer_member<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    options: Local<'_>,
) -> Completion<Vec<Local<'s>>> {
    match idl::dictionary_member(agent, scope, options, "transfer")? {
        Some(value) => to_transfer(agent, scope, value),
        None => Ok(Vec::new()),
    }
}

/// Ein `USVString` als Rust-Text.
fn usv_text(agent: &mut Agent, scope: &Scope, value: Local<'_>) -> Completion<String> {
    let value = idl::to_usv_string(agent, scope, value)?;
    let units = idl::string_units_charged(agent, value)?;
    Ok(String::from_utf16_lossy(&units))
}

/// `targetOrigin` und `transfer` aus den Argumenten nach der Auflösung der
/// Overloads (WebIDL, *overload resolution algorithm*): Mit drei
/// Argumenten bleibt nur die Form mit `targetOrigin`; mit zweien
/// entscheidet das zweite, ob ein Objekt, *undefined* und *null* die
/// Optionen sind und alles andere `targetOrigin`; mit einem gelten die
/// Vorgaben der Optionen.
fn post_message_arguments<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<(String, Vec<Local<'s>>)> {
    let second = call.argument(agent, scope, 1);
    let options =
        call.arguments.len() < 3 && (is_object(agent, second) || idl::is_nullish(agent, second));
    if options {
        let transfer = transfer_member(agent, scope, second)?;
        let target = match idl::dictionary_member(agent, scope, second, "targetOrigin")? {
            Some(value) => usv_text(agent, scope, value)?,
            None => "/".to_owned(),
        };
        return Ok((target, transfer));
    }
    let target = usv_text(agent, scope, second)?;
    let transfer = match present(agent, scope, call, 2) {
        Some(value) => to_transfer(agent, scope, value)?,
        None => Vec::new(),
    };
    Ok((target, transfer))
}

/// `postMessage(message, targetOrigin, transfer)` und
/// `postMessage(message, options)` (*window post message steps*): prüft
/// das Ziel, serialisiert die Nachricht mit den übertragenen ArrayBuffern
/// und stellt eine Task für das Fenster in die Warteschlange.
pub(crate) fn post_message<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, window) = this_window(agent, scope, call)?;
    require_arguments(agent, call, 1)?;
    let message = call.argument(agent, scope, 0);
    let (target, transfer) = post_message_arguments(agent, scope, call)?;
    let incumbent = host.window_or_top(call.caller_realm.unwrap_or(call.realm));
    let Ok(target) = target_origin(&host, &incumbent, &target) else {
        return Err(throw_dom_exception(
            agent,
            scope,
            call.realm,
            "SyntaxError",
            "targetOrigin ist weder \"*\" noch \"/\" noch eine URL.",
        ));
    };
    let serialized = structured_serialize(agent, scope, call.realm, message, &transfer)?;
    let origin = window_origin(&host, &incumbent).serialize();
    queue_message(
        agent,
        scope,
        call.realm,
        &host,
        &window,
        serialized,
        origin,
        incumbent.realm,
        target,
    )?;
    Ok(idl::undefined(agent, scope))
}

/// `structuredClone(value, options)`: serialisiert `value` mit den
/// übertragenen ArrayBuffern und deserialisiert es gleich im Realm des
/// Fensters.
pub(crate) fn structured_clone<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (_, window) = this_window(agent, scope, call)?;
    require_arguments(agent, call, 1)?;
    let value = call.argument(agent, scope, 0);
    let options = call.argument(agent, scope, 1);
    let transfer = transfer_member(agent, scope, options)?;
    let serialized = structured_serialize(agent, scope, call.realm, value, &transfer)?;
    structured_deserialize(agent, scope, serialized, window.realm)
}
