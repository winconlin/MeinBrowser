//! `Window` (HTML, Abschnitt 7.2.2) als globales Objekt, bisher mit
//! `window`, `self`, `document` und den Teilen von
//! `WindowOrWorkerGlobalScope` (Abschnitt 8.1.7.1 und 8.6), die zur
//! Ereignisschleife gehören:
//!
//! ```webidl
//! [Global=Window, Exposed=Window, LegacyUnenumerableNamedProperties]
//! interface Window : EventTarget {
//!   [LegacyUnforgeable] readonly attribute WindowProxy window;
//!   [Replaceable] readonly attribute WindowProxy self;
//!   [LegacyUnforgeable] readonly attribute Document document;
//! };
//! Window includes WindowOrWorkerGlobalScope;
//!
//! interface mixin WindowOrWorkerGlobalScope {
//!   undefined reportError(any e);
//!   long setTimeout(TimerHandler handler, optional long timeout = 0, any... arguments);
//!   undefined clearTimeout(optional long id = 0);
//!   long setInterval(TimerHandler handler, optional long timeout = 0, any... arguments);
//!   undefined clearInterval(optional long id = 0);
//!   undefined queueMicrotask(VoidFunction callback);
//! };
//! ```
//!
//! Ohne Navigation und Frames ist WindowProxy nicht vom `Window` zu
//! unterscheiden; `window` und `self` geben das globale Objekt. Die
//! Listener des Fensters liegen wie bei jedem `EventTarget` an seinem Platz
//! [`super::event_target::LISTENERS`].

#![forbid(unsafe_code)]

use mb_js::agent::{Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::heap::{Local, Scope};
use mb_js::key::PropertyKey;
use mb_js::operations::{create_data_property_or_throw, is_callable};
use mb_js::platform::idl::{self, Integer};
use mb_js::platform::{Attribute, Interface, illegal_constructor, this_object, throw_type_error};
use mb_js::value::Value;

use super::event_target::EVENT_TARGET;
use super::node::wrap_option;
use super::{entry, interface_object, require_arguments};
use crate::script::host::{report_value, window_host};

static OBJECT: Builtin = interface_object("Window", 0, illegal_constructor);

static WINDOW_GETTER: Builtin = entry("get window", 0, window);
static SELF_GETTER: Builtin = entry("get self", 0, window);
static SELF_SETTER: Builtin = entry("set self", 1, replace_self);
static DOCUMENT_GETTER: Builtin = entry("get document", 0, document);

static ATTRIBUTES: [Attribute; 3] = [
    Attribute {
        name: "window",
        getter: &WINDOW_GETTER,
        setter: None,
        unforgeable: true,
    },
    Attribute::writable("self", &SELF_GETTER, &SELF_SETTER),
    Attribute {
        name: "document",
        getter: &DOCUMENT_GETTER,
        setter: None,
        unforgeable: true,
    },
];

static OPERATIONS: [Builtin; 6] = [
    entry("reportError", 1, report_error),
    entry("setTimeout", 1, set_timeout),
    entry("clearTimeout", 0, clear_timer),
    entry("setInterval", 1, set_interval),
    entry("clearInterval", 0, clear_timer),
    entry("queueMicrotask", 1, queue_microtask),
];

/// Die Schnittstelle `Window`.
pub(crate) static WINDOW: Interface = Interface {
    parent: Some(&EVENT_TARGET),
    attributes: &ATTRIBUTES,
    operations: &OPERATIONS,
    global: true,
    ..Interface::new("Window", &OBJECT)
};

/// Die Getter von `window` und `self`: das globale Objekt selbst.
fn window<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    this_object(agent, scope, call, &WINDOW)
}

/// Der Getter von `document`: der Wrapper des Dokuments der Seite.
fn document<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    this_object(agent, scope, call, &WINDOW)?;
    let host = window_host(agent)?;
    let root = host.document.borrow().root();
    wrap_option(agent, scope, &host, Some(root))
}

/// Der Setter von `self` mit [Replaceable] (WebIDL, Abschnitt 3.7.6,
/// *attribute setter*): Eine eigene Dateneigenschaft ersetzt den Accessor.
/// Die Markenprüfung kommt vorher, wie in den Browsern.
fn replace_self<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &WINDOW)?;
    let value = call.argument(agent, scope, 0);
    let key: PropertyKey<'_> =
        agent.key_from_units(scope, &"self".encode_utf16().collect::<Vec<u16>>())?;
    create_data_property_or_throw(agent, scope, this, key, value)?;
    Ok(idl::undefined(agent, scope))
}

/// `reportError(e)`: *report an exception* für `e`.
fn report_error<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    this_object(agent, scope, call, &WINDOW)?;
    require_arguments(agent, call, 1)?;
    let value = call.argument(agent, scope, 0);
    let host = window_host(agent)?;
    report_value(agent, scope, &host, value)?;
    Ok(idl::undefined(agent, scope))
}

/// `TimerHandler`, also `(TrustedScript or Function)` ohne Trusted Types:
/// eine aufrufbare Funktion bleibt, alles andere wird mit ToString zum
/// Quelltext (WebIDL, Umwandlung in einen Union-Typ).
fn timer_handler<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    value: Local<'_>,
) -> Completion<Local<'s>> {
    if is_callable(agent.heap(), agent.heap().get(value)) {
        return Ok(agent.heap().local(scope, agent.heap().get(value)));
    }
    idl::to_dom_string(agent, scope, value)
}

/// `setTimeout` und `setInterval`: die *timer initialization steps*.
fn start_timer<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    repeat: bool,
) -> Completion<Local<'s>> {
    this_object(agent, scope, call, &WINDOW)?;
    require_arguments(agent, call, 1)?;
    let handler = call.argument(agent, scope, 0);
    let handler = timer_handler(agent, scope, handler)?;
    let timeout = call.argument(agent, scope, 1);
    let timeout = idl::to_long(agent, scope, timeout, Integer::Wrap)?;
    let arguments = call.arguments.get(2..).unwrap_or_default();
    let host = window_host(agent)?;
    let id = host.initialize_timer(agent, handler, timeout, arguments, repeat)?;
    Ok(agent.heap().local(scope, Value::int32(id)))
}

fn set_timeout<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    start_timer(agent, scope, call, false)
}

fn set_interval<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    start_timer(agent, scope, call, true)
}

/// `clearTimeout(id)` und `clearInterval(id)`: Beide nehmen den Zeitgeber
/// aus derselben Liste.
fn clear_timer<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    this_object(agent, scope, call, &WINDOW)?;
    let id = call.argument(agent, scope, 0);
    let id = idl::to_long(agent, scope, id, Integer::Wrap)?;
    let host = window_host(agent)?;
    host.clear_timer(agent, id);
    Ok(idl::undefined(agent, scope))
}

/// `queueMicrotask(callback)`: eine Mikroaufgabe in derselben
/// Warteschlange wie die Promise-Jobs (HTML, Abschnitt 8.1.7.3).
fn queue_microtask<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    this_object(agent, scope, call, &WINDOW)?;
    require_arguments(agent, call, 1)?;
    let callback = call.argument(agent, scope, 0);
    let Some(callback) = idl::to_callback_function(agent, scope, callback, false)? else {
        return Err(throw_type_error(agent));
    };
    agent.enqueue_host_job(scope, call.realm, callback)?;
    Ok(idl::undefined(agent, scope))
}
