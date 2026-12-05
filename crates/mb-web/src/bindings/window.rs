//! `Window` (HTML, Abschnitt 7.2.2) als globales Objekt, bisher mit
//! `window`, `self`, `document`, den Verweisen auf andere Fenster und den
//! Teilen von `WindowOrWorkerGlobalScope` (Abschnitt 8.1.7.1 und 8.6), die
//! zur Ereignisschleife gehören:
//!
//! ```webidl
//! [Global=Window, Exposed=Window, LegacyUnenumerableNamedProperties]
//! interface Window : EventTarget {
//!   [LegacyUnforgeable] readonly attribute WindowProxy window;
//!   [Replaceable] readonly attribute WindowProxy self;
//!   [LegacyUnforgeable] readonly attribute Document document;
//!
//!   // other browsing contexts
//!   [Replaceable] readonly attribute WindowProxy frames;
//!   [Replaceable] readonly attribute unsigned long length;
//!   [LegacyUnforgeable] readonly attribute WindowProxy? top;
//!   attribute any opener;
//!   [Replaceable] readonly attribute WindowProxy? parent;
//!   readonly attribute Element? frameElement;
//!
//!   [Replaceable] readonly attribute (Event or undefined) event; // legacy
//!   [PutForwards=href, LegacyUnforgeable] readonly attribute Location location; // siehe `location.rs`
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
//! unterscheiden; `window` und `self` geben das globale Objekt. Die Seite
//! ist immer ein Fenster der obersten Ebene ohne Frames und ohne Öffner:
//! `frames`, `top` und `parent` geben das globale Objekt, `length` ist 0,
//! `opener` und `frameElement` sind *null*. testharness.js geht so die
//! Kette der Fenster bis oben (`while (w != w.parent)`). Die Listener des
//! Fensters liegen wie bei jedem `EventTarget` an seinem Platz
//! [`super::event_target::LISTENERS`], das Ereignis, das gerade ein
//! Listener bekommt (*current event*, für `window.event`), an
//! [`CURRENT_EVENT`].

#![forbid(unsafe_code)]

use mb_js::agent::{Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::heap::{Local, Scope};
use mb_js::key::PropertyKey;
use mb_js::operations::{create_data_property_or_throw, is_callable};
use mb_js::platform::idl::{self, Integer};
use mb_js::platform::{
    Attribute, Interface, illegal_constructor, slot, this_object, throw_type_error,
};
use mb_js::value::Value;

use super::event_handlers;
use super::event_target::EVENT_TARGET;
use super::location;
use super::node::wrap_option;
use super::{entry, interface_object, require_arguments};
use crate::script::host::{report_value, window_host};

/// Der Platz des globalen Objekts mit dem *current event*.
pub(crate) const CURRENT_EVENT: usize = 2;

static OBJECT: Builtin = interface_object("Window", 0, illegal_constructor);

static WINDOW_GETTER: Builtin = entry("get window", 0, window);
static SELF_GETTER: Builtin = entry("get self", 0, window);
static SELF_SETTER: Builtin = entry("set self", 1, replace_self);
static DOCUMENT_GETTER: Builtin = entry("get document", 0, document);
static FRAMES_GETTER: Builtin = entry("get frames", 0, window);
static FRAMES_SETTER: Builtin = entry("set frames", 1, replace_frames);
static LENGTH_GETTER: Builtin = entry("get length", 0, length);
static LENGTH_SETTER: Builtin = entry("set length", 1, replace_length);
static TOP_GETTER: Builtin = entry("get top", 0, window);
static OPENER_GETTER: Builtin = entry("get opener", 0, null);
static OPENER_SETTER: Builtin = entry("set opener", 1, set_opener);
static PARENT_GETTER: Builtin = entry("get parent", 0, window);
static PARENT_SETTER: Builtin = entry("set parent", 1, replace_parent);
static FRAME_ELEMENT_GETTER: Builtin = entry("get frameElement", 0, null);
static EVENT_GETTER: Builtin = entry("get event", 0, current_event);
static EVENT_SETTER: Builtin = entry("set event", 1, replace_event);

static ATTRIBUTES: [Attribute; 11] = [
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
    Attribute::writable("frames", &FRAMES_GETTER, &FRAMES_SETTER),
    Attribute::writable("length", &LENGTH_GETTER, &LENGTH_SETTER),
    Attribute {
        name: "top",
        getter: &TOP_GETTER,
        setter: None,
        unforgeable: true,
    },
    Attribute::writable("opener", &OPENER_GETTER, &OPENER_SETTER),
    Attribute::writable("parent", &PARENT_GETTER, &PARENT_SETTER),
    Attribute::readonly("frameElement", &FRAME_ELEMENT_GETTER),
    Attribute::writable("event", &EVENT_GETTER, &EVENT_SETTER),
    Attribute {
        name: "location",
        getter: &location::LOCATION_GETTER,
        setter: Some(&location::LOCATION_SETTER),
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
    mixin_attributes: &event_handlers::WINDOW_MIXINS,
    operations: &OPERATIONS,
    global: true,
    ..Interface::new("Window", &OBJECT)
};

/// Die Getter von `window`, `self`, `frames`, `top` und `parent`: das
/// globale Objekt selbst. Ohne Frames ist die Seite ihr eigenes oberstes
/// Fenster und ihr eigener Elternteil.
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

/// Der Getter von `length`: die Zahl der Frames im Dokument, also 0.
fn length<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    this_object(agent, scope, call, &WINDOW)?;
    Ok(agent.heap().local(scope, Value::int32(0)))
}

/// Die Getter von `opener` und `frameElement`: Die Seite hat keinen
/// Öffner und steckt in keinem Frame.
fn null<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    this_object(agent, scope, call, &WINDOW)?;
    Ok(agent.heap().local(scope, Value::NULL))
}

/// Ein Setter mit [Replaceable] (WebIDL, Abschnitt 3.7.6, *attribute
/// setter*): Eine eigene Dateneigenschaft namens `name` ersetzt den
/// Accessor. Die Markenprüfung kommt vorher, wie in den Browsern.
fn replace<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    name: &str,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &WINDOW)?;
    let value = call.argument(agent, scope, 0);
    let key: PropertyKey<'_> =
        agent.key_from_units(scope, &name.encode_utf16().collect::<Vec<u16>>())?;
    create_data_property_or_throw(agent, scope, this, key, value)?;
    Ok(idl::undefined(agent, scope))
}

fn replace_self<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    replace(agent, scope, call, "self")
}

fn replace_frames<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    replace(agent, scope, call, "frames")
}

fn replace_length<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    replace(agent, scope, call, "length")
}

fn replace_parent<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    replace(agent, scope, call, "parent")
}

/// Der Getter von `event`: das *current event* des Fensters, sonst
/// *undefined*.
fn current_event<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &WINDOW)?;
    Ok(slot(agent, scope, this, CURRENT_EVENT))
}

fn replace_event<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    replace(agent, scope, call, "event")
}

/// Der Setter von `opener` (HTML, Abschnitt 7.2.2.1): *null* trennt vom
/// Öffner, den es hier nie gibt; jeder andere Wert wird zu einer eigenen
/// Dateneigenschaft, die den Accessor ersetzt.
fn set_opener<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    this_object(agent, scope, call, &WINDOW)?;
    let value = call.argument(agent, scope, 0);
    if agent.heap().get(value).is_null() {
        return Ok(idl::undefined(agent, scope));
    }
    replace(agent, scope, call, "opener")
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
