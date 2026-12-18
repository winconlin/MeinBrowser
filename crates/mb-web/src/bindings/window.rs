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
//!   attribute DOMString name;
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
//!   readonly attribute History history; // siehe `history.rs`
//!   readonly attribute CustomElementRegistry customElements; // siehe `custom_elements.rs`
//!
//!   undefined postMessage(any message, USVString targetOrigin, optional sequence<object> transfer = []); // siehe `messaging.rs`
//!   undefined postMessage(any message, optional WindowPostMessageOptions options = {});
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
//!   any structuredClone(any value, optional StructuredSerializeOptions options = {}); // siehe `messaging.rs`
//! };
//! ```
//!
//! Benannte Elemente (HTML, Abschnitt 7.2.2.3, *named access on the
//! Window object*): Ein Element mit einer ID und ein `embed`, `form`, `img`
//! oder `object` mit einem Attribut `name` im Dokument des Fensters
//! erscheinen unter diesem Namen am Objekt der benannten Eigenschaften
//! (`WindowProperties`, WebIDL Abschnitt 3.7.4) zwischen `Window.prototype`
//! und `EventTarget.prototype`; ein Name mit mehreren Elementen gibt eine
//! lebende `HTMLCollection`. Eigene Eigenschaften des globalen Objekts,
//! etwa aus `var`, und alles an `Window.prototype` gehen vor, was an
//! `EventTarget.prototype` und `Object.prototype` steht, auch. Vor den
//! Elementen kommen die Frames im Dokument mit diesem Namen (*document-tree
//! child navigable target name property set*): Der Name eines Frames ist
//! der seines Browsing-Kontexts (`window.name`), der beim Anlegen aus dem
//! Attribut `name` des `iframe` kommt und ihm folgt
//! ([`crate::script::frames`]). Ein Skript im Frame kann ihn ändern.
//!
//! Jedes Fenster der Seite ([`crate::script::windows`]) hat sein `Window`
//! in seinem Realm; Skripte sehen es nur durch seinen `WindowProxy`
//! ([`mb_js::platform::create_window_proxy`]). So geben `window`, `self`,
//! `frames`, `top` und `parent` immer einen `WindowProxy`, ebenso
//! `contentWindow` und `defaultView`. `length` ist die Zahl der Frames im
//! Dokument, `frameElement` das `iframe` des Fensters, im obersten *null*.
//! Hat das Fenster keinen Browsing-Kontext mehr, weil sein `iframe` das
//! Dokument verließ, sind `top`, `parent` und `frameElement` *null* und
//! `length` 0. Einen Öffner gibt es nicht: `opener` ist *null*.
//! testharness.js geht die Kette der Fenster bis oben (`while (w !=
//! w.parent)`). Die Listener des Fensters liegen wie bei jedem
//! `EventTarget` an seinem Platz [`super::event_target::LISTENERS`], das
//! Ereignis, das gerade ein Listener bekommt (*current event*, für
//! `window.event`), an [`CURRENT_EVENT`], die Nummer des Fensters an
//! [`crate::script::windows::WINDOW_ID`].

#![forbid(unsafe_code)]

use std::rc::Rc;

use mb_base::DomString;
use mb_dom::{ElementFilter, NodeId};
use mb_js::agent::{Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::heap::{Local, Scope};
use mb_js::key::PropertyKey;
use mb_js::operations::{create_data_property_or_throw, is_callable};
use mb_js::platform::idl::{self, Integer};
use mb_js::platform::{
    Attribute, Interface, Named, illegal_constructor, slot, this_object, throw_type_error,
};
use mb_js::value::Value;

use super::collections::{Members, WindowNamed, collection, window_named};
use super::custom_elements;
use super::event_handlers;
use super::event_target::EVENT_TARGET;
use super::history;
use super::location;
use super::messaging;
use super::node::{wrap, wrap_option};
use super::{
    dom_string_value, entry, interface_object, measure, require_arguments, spend_units,
    to_dom_string,
};
use crate::script::host::{WindowHost, report_value, window_host};
use crate::script::windows::{WindowState, window_id};

/// Der Platz des globalen Objekts mit dem *current event*.
pub(crate) const CURRENT_EVENT: usize = 2;

static OBJECT: Builtin = interface_object("Window", 0, illegal_constructor);

static WINDOW_GETTER: Builtin = entry("get window", 0, window);
static SELF_GETTER: Builtin = entry("get self", 0, window);
static SELF_SETTER: Builtin = entry("set self", 1, replace_self);
static DOCUMENT_GETTER: Builtin = entry("get document", 0, document);
static NAME_GETTER: Builtin = entry("get name", 0, name);
static NAME_SETTER: Builtin = entry("set name", 1, set_name);
static FRAMES_GETTER: Builtin = entry("get frames", 0, window);
static FRAMES_SETTER: Builtin = entry("set frames", 1, replace_frames);
static LENGTH_GETTER: Builtin = entry("get length", 0, length);
static LENGTH_SETTER: Builtin = entry("set length", 1, replace_length);
static TOP_GETTER: Builtin = entry("get top", 0, top);
static OPENER_GETTER: Builtin = entry("get opener", 0, null);
static OPENER_SETTER: Builtin = entry("set opener", 1, set_opener);
static PARENT_GETTER: Builtin = entry("get parent", 0, parent);
static PARENT_SETTER: Builtin = entry("set parent", 1, replace_parent);
static FRAME_ELEMENT_GETTER: Builtin = entry("get frameElement", 0, frame_element);
static EVENT_GETTER: Builtin = entry("get event", 0, current_event);
static EVENT_SETTER: Builtin = entry("set event", 1, replace_event);

static ATTRIBUTES: [Attribute; 14] = [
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
    Attribute::writable("name", &NAME_GETTER, &NAME_SETTER),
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
    Attribute::readonly("history", &history::HISTORY_GETTER),
    Attribute::readonly("customElements", &custom_elements::CUSTOM_ELEMENTS_GETTER),
];

static OPERATIONS: [Builtin; 8] = [
    entry("postMessage", 1, messaging::post_message),
    entry("reportError", 1, report_error),
    entry("setTimeout", 1, set_timeout),
    entry("clearTimeout", 0, clear_timer),
    entry("setInterval", 1, set_interval),
    entry("clearInterval", 0, clear_timer),
    entry("queueMicrotask", 1, queue_microtask),
    entry("structuredClone", 1, messaging::structured_clone),
];

/// [LegacyUnenumerableNamedProperties] und `getter object (DOMString
/// name)` ohne Bezeichner.
static NAMED: Named = Named {
    names: supported_names,
    getter: named_value,
    setter: None,
    deleter: None,
    unenumerable: true,
    override_builtins: false,
};

/// Die Schnittstelle `Window`.
pub(crate) static WINDOW: Interface = Interface {
    parent: Some(&EVENT_TARGET),
    attributes: &ATTRIBUTES,
    mixin_attributes: &event_handlers::WINDOW_MIXINS,
    operations: &OPERATIONS,
    global: true,
    named: Some(&NAMED),
    ..Interface::new("Window", &OBJECT)
};

/// Das Dokument des Fensters von `window`, für die benannten Elemente.
fn named_root(agent: &mut Agent, scope: &Scope, host: &WindowHost, window: Local<'_>) -> NodeId {
    window_id(agent, scope, window)
        .and_then(|id| host.window(id))
        .map_or_else(|| host.top().document(), |window| window.document())
}

/// Die Frames im Dokument des Fensters von `window` mit ihrem Namen, in
/// Baumreihenfolge und ohne die mit leerem Namen: die Nummer des Fensters
/// und das Attribut `name` seines `iframe` (*target name*). Jeder Frame
/// kostet einen Arbeitsschritt, jeder Name seine Länge.
fn named_frames(
    agent: &mut Agent,
    scope: &Scope,
    host: &WindowHost,
    window: Local<'_>,
) -> Completion<Vec<(usize, DomString)>> {
    let Some(state) = window_id(agent, scope, window).and_then(|id| host.window(id)) else {
        return Ok(Vec::new());
    };
    let children = host.child_windows(agent, &state)?;
    agent.spend_host_steps(u64::try_from(children.len()).unwrap_or(u64::MAX))?;
    let mut named = Vec::new();
    let mut units = 0usize;
    for id in children {
        let Some(name) = host.window(id).map(|child| child.name()) else {
            continue;
        };
        if name.is_empty() {
            continue;
        }
        units = units.saturating_add(name.len());
        named.push((id, name));
    }
    spend_units(agent, units)?;
    Ok(named)
}

/// Die *supported property names* des Fensters (HTML, Abschnitt
/// 7.2.2.3): erst die Namen der Frames, dann die der benannten Elemente im
/// Dokument, je in Baumreihenfolge und ohne Doppelte. Das Objekt der
/// benannten Eigenschaften zählt sie nicht als eigene Schlüssel; sie
/// stehen hier für die Vollständigkeit der Schnittstelle.
fn supported_names(
    agent: &mut Agent,
    scope: &Scope,
    window: Local<'_>,
) -> Completion<Vec<Vec<u16>>> {
    let host = window_host(agent)?;
    let frames = named_frames(agent, scope, &host, window)?;
    let root = named_root(agent, scope, &host, window);
    let names = {
        let document = host.document.borrow();
        measure(agent, |work| document.window_names(root, work))?
    };
    let units = names
        .iter()
        .fold(0usize, |sum, name| sum.saturating_add(name.len()));
    spend_units(agent, units)?;
    let mut seen = std::collections::BTreeSet::new();
    let mut list = Vec::new();
    for name in frames.into_iter().map(|(_, name)| name).chain(names) {
        let units: Vec<u16> = name.code_units().collect();
        if seen.insert(units.clone()) {
            list.push(units);
        }
    }
    Ok(list)
}

/// *determine the value of a named property* (HTML, Abschnitt 7.2.2.3):
/// der `WindowProxy` des ersten Frames mit dem Namen, sonst das eine
/// Element mit dem Namen, bei mehreren eine `HTMLCollection` am Dokument,
/// deren Filter genau sie findet, sonst `None`.
fn named_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    window: Local<'_>,
    name: &[u16],
) -> Completion<Option<Local<'s>>> {
    if name.is_empty() {
        return Ok(None);
    }
    let host = window_host(agent)?;
    let name = DomString::from_code_units(name);
    let frames = named_frames(agent, scope, &host, window)?;
    if let Some(frame) = frames
        .iter()
        .find(|(_, frame)| *frame == name)
        .and_then(|(id, _)| host.window(*id))
    {
        return Ok(Some(proxy(agent, scope, &frame)));
    }
    let root = named_root(agent, scope, &host, window);
    match window_named(agent, &host, root, &name)? {
        WindowNamed::None => Ok(None),
        WindowNamed::One(node) => wrap(agent, scope, &host, node).map(Some),
        WindowNamed::Many => {
            let members = Members::Elements(ElementFilter::WindowNamed(name));
            collection(agent, scope, &host, root, members).map(Some)
        }
    }
}

/// `this` als `Window`, mit dem Host und seinem Fenster.
pub(super) fn this_window(
    agent: &mut Agent,
    scope: &Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<(Rc<WindowHost>, Rc<WindowState>)> {
    let this = this_object(agent, scope, call, &WINDOW)?;
    let host = window_host(agent)?;
    match window_id(agent, scope, this).and_then(|id| host.window(id)) {
        Some(window) => Ok((host, window)),
        None => Err(throw_type_error(agent)),
    }
}

/// Der `WindowProxy` eines Fensters.
fn proxy<'s>(agent: &Agent, scope: &'s Scope, window: &WindowState) -> Local<'s> {
    agent.global_this(scope, window.realm)
}

/// Die Getter von `window`, `self` und `frames`: der `WindowProxy` des
/// Fensters.
fn window<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (_, window) = this_window(agent, scope, call)?;
    Ok(proxy(agent, scope, &window))
}

/// Der Getter von `top`: der `WindowProxy` des obersten Fensters über
/// diesem, ohne Browsing-Kontext *null*.
fn top<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, window) = this_window(agent, scope, call)?;
    if !window.is_active() {
        return Ok(agent.heap().local(scope, Value::NULL));
    }
    Ok(proxy(agent, scope, &host.top()))
}

/// Der Getter von `parent`: der `WindowProxy` des Fensters, in dessen
/// Dokument der Frame steckt, im obersten Fenster es selbst, ohne
/// Browsing-Kontext *null*.
fn parent<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, window) = this_window(agent, scope, call)?;
    if !window.is_active() {
        return Ok(agent.heap().local(scope, Value::NULL));
    }
    let parent = window.parent.and_then(|parent| host.window(parent));
    Ok(proxy(agent, scope, parent.as_deref().unwrap_or(&window)))
}

/// Der Getter von `frameElement`: das `iframe` des Fensters; im obersten
/// und ohne Browsing-Kontext *null*. Frames anderer Herkunft gibt es noch
/// nicht.
fn frame_element<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, window) = this_window(agent, scope, call)?;
    let container = window.container.filter(|_| window.is_active());
    wrap_option(agent, scope, &host, container)
}

/// Der Getter von `document`: der Wrapper des Dokuments des Fensters.
fn document<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, window) = this_window(agent, scope, call)?;
    wrap(agent, scope, &host, window.document())
}

/// Der Getter von `name`: der Name des Browsing-Kontexts (*navigable
/// target name*), ohne Browsing-Kontext leer.
fn name<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (_, window) = this_window(agent, scope, call)?;
    let name = if window.is_active() {
        window.name()
    } else {
        DomString::new()
    };
    dom_string_value(agent, scope, &name)
}

/// Der Setter von `name`: ein neuer Name für den Browsing-Kontext; ohne
/// ihn geschieht nichts.
fn set_name<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (_, window) = this_window(agent, scope, call)?;
    let value = call.argument(agent, scope, 0);
    let name = to_dom_string(agent, scope, value)?;
    if window.is_active() {
        window.set_name(name);
    }
    Ok(idl::undefined(agent, scope))
}

/// Der Getter von `length`: die Zahl der Frames im Dokument des Fensters
/// (*document-tree child navigables*), ohne Browsing-Kontext 0.
fn length<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, window) = this_window(agent, scope, call)?;
    let count = if window.is_active() {
        host.child_windows(agent, &window)?.len()
    } else {
        0
    };
    let count = u32::try_from(count).unwrap_or(u32::MAX);
    Ok(agent.heap().local(scope, Value::number(f64::from(count))))
}

/// Der Getter von `opener`: Kein Fenster hat einen Öffner.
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

/// `reportError(e)`: *report an exception* für `e` an diesem Fenster.
fn report_error<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, window) = this_window(agent, scope, call)?;
    require_arguments(agent, call, 1)?;
    let value = call.argument(agent, scope, 0);
    report_value(agent, scope, &host, window.realm, value)?;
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
    let (host, window) = this_window(agent, scope, call)?;
    require_arguments(agent, call, 1)?;
    let handler = call.argument(agent, scope, 0);
    let handler = timer_handler(agent, scope, handler)?;
    let timeout = call.argument(agent, scope, 1);
    let timeout = idl::to_long(agent, scope, timeout, Integer::Wrap)?;
    let arguments = call.arguments.get(2..).unwrap_or_default();
    let id = host.initialize_timer(agent, window.id, handler, timeout, arguments, repeat)?;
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
    let (host, window) = this_window(agent, scope, call)?;
    let id = call.argument(agent, scope, 0);
    let id = idl::to_long(agent, scope, id, Integer::Wrap)?;
    host.clear_timer(agent, window.id, id);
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
