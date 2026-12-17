//! Ereignishandler (HTML, Abschnitt 8.1.8.1) als IDL-Attribute: `onclick`,
//! `onload` und die übrigen aus den Mixins GlobalEventHandlers und
//! WindowEventHandlers, dazu `onreadystatechange` und `onvisibilitychange`
//! am Dokument und `onslotchange` am Shadow Root (DOM, Abschnitt 4.8):
//!
//! ```webidl
//! [LegacyTreatNonObjectAsNull]
//! callback EventHandlerNonNull = any (Event event);
//! typedef EventHandlerNonNull? EventHandler;
//!
//! [LegacyTreatNonObjectAsNull]
//! callback OnErrorEventHandlerNonNull = any ((Event or DOMString) event, optional DOMString source, optional unsigned long lineno, optional unsigned long colno, optional any error);
//! typedef OnErrorEventHandlerNonNull? OnErrorEventHandler;
//!
//! interface mixin GlobalEventHandlers { attribute EventHandler onabort; … };
//! interface mixin WindowEventHandlers { attribute EventHandler onafterprint; … };
//! HTMLElement includes GlobalEventHandlers;
//! Document includes GlobalEventHandlers;
//! Window includes GlobalEventHandlers;
//! Window includes WindowEventHandlers;
//! HTMLBodyElement includes WindowEventHandlers;
//! HTMLFrameSetElement includes WindowEventHandlers;
//! partial interface ShadowRoot { attribute EventHandler onslotchange; };
//! ```
//!
//! Die Namen stehen in der Reihenfolge von `html.idl` aus webref, die von
//! GlobalEventHandlers gefolgt von den Erweiterungen aus CSS Animations,
//! CSS Transitions, Pointer Events und der Selection API. Die Handler für
//! Berührungen (`ontouchstart` usw.) fehlen wie in den Browsern auf dem
//! Desktop, die für Gamepads, weil es die API nicht gibt.
//!
//! Gespeichert ist ein Handler als Listener mit Flag in der Liste seines
//! Ziels ([`super::event_target`]). Jede Schnittstelle hat ihre eigene
//! Tabelle eines Mixins, weil die Funktionen die Marke ihrer Schnittstelle
//! prüfen; Getter und Setter sind generisch über den Ort und den Index des
//! Namens.
//!
//! Ein Inhaltsattribut wie `<p onclick="…">` setzt den Wert des Handlers
//! auf einen rohen Handler (*internal raw uncompiled handler*, eine
//! interne Zelle mit Rumpf und Name). Übersetzt wird er erst, wenn jemand
//! den Wert braucht, der Getter oder der Versand ([`current_value`]), mit
//! `compile_event_handler` aus mb-js. Wann ein Attribut zum Handler wird:
//!
//! - Setzt, ändert oder entfernt ein Skript es, sofort
//!   ([`attribute_changed`], aus den Bindings der Attribute).
//! - Hat das Element noch keinen Wrapper, mit dem ersten Wrapper
//!   ([`activate_on_wrap`]): Vorher kann niemand einen Listener an das
//!   Element hängen, die Reihenfolge bleibt also dieselbe. Das deckt den
//!   Parser, `document.write()` und `cloneNode()` ab.
//! - Die Handler des Fensters an `body` und `frameset` und was der Parser
//!   bei einem zweiten `<html>` oder `<body>` hinzufügt, bevor nach dem
//!   Parser wieder JavaScript läuft ([`apply_parsed`]). Welche davon schon
//!   gelten, hält der Host fest.
//!
//! Handler an Elementen in anderen Namensräumen (SVG, MathML) gibt es noch
//! nicht, ebenso wenig die Zeile des Attributs für Fehlerberichte.

#![forbid(unsafe_code)]

use std::rc::Rc;

use mb_base::DomString;
use mb_dom::{Document, Element, Namespace, NodeId};
use mb_js::agent::{Abrupt, Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::heap::{Local, Scope};
use mb_js::operations::{call, is_callable};
use mb_js::platform::idl;
use mb_js::platform::{Attribute, compile_event_handler, implements, this_object};
use mb_js::value::Kind;

use super::document::DOCUMENT;
use super::element::{HTML_BODY_ELEMENT, HTML_ELEMENT, HTML_FRAME_SET_ELEMENT};
use super::event::{self, ERROR_EVENT};
use super::event_target::{
    clear_handler, handler_value, listener_callback, set_handler, set_listener_callback,
};
use super::node::{node_of, wrap};
use super::shadow_root::SHADOW_ROOT;
use super::ui_events::{self, BEFORE_UNLOAD_EVENT};
use super::window::WINDOW;
use super::{
    cell_get, cell_set, dom_string_value, entry, is_cell, is_object, measure, new_cell, null,
    spend_nodes, str_value,
};
use crate::script::host::{WindowHost, report_exception_at, window_host};
use crate::script::windows::window_id;

/// Ruft `$callback!` mit den Namen von GlobalEventHandlers auf.
macro_rules! global_event_handlers {
    ($callback:ident ! ( $($args:tt)* )) => {
        $callback!($($args)*
            // html.idl
            "onabort" "onauxclick" "onbeforeinput" "onbeforematch" "onbeforetoggle"
            "onblur" "oncancel" "oncanplay" "oncanplaythrough" "onchange" "onclick"
            "onclose" "oncommand" "oncontextlost" "oncontextmenu" "oncontextrestored"
            "oncopy" "oncuechange" "oncut" "ondblclick" "ondrag" "ondragend"
            "ondragenter" "ondragleave" "ondragover" "ondragstart" "ondrop"
            "ondurationchange" "onemptied" "onended" "onerror" "onfocus" "onformdata"
            "oninput" "oninvalid" "onkeydown" "onkeypress" "onkeyup" "onload"
            "onloadeddata" "onloadedmetadata" "onloadstart" "onmousedown"
            "onmouseenter" "onmouseleave" "onmousemove" "onmouseout" "onmouseover"
            "onmouseup" "onpaste" "onpause" "onplay" "onplaying" "onprogress"
            "onratechange" "onreset" "onresize" "onscroll" "onscrollend"
            "onsecuritypolicyviolation" "onseeked" "onseeking" "onselect"
            "onslotchange" "onstalled" "onsubmit" "onsuspend" "ontimeupdate"
            "ontoggle" "onvolumechange" "onwaiting" "onwebkitanimationend"
            "onwebkitanimationiteration" "onwebkitanimationstart"
            "onwebkittransitionend" "onwheel"
            // CSS Animations, CSS Transitions
            "onanimationstart" "onanimationiteration" "onanimationend"
            "onanimationcancel" "ontransitionrun" "ontransitionstart"
            "ontransitionend" "ontransitioncancel"
            // Pointer Events
            "onpointerover" "onpointerenter" "onpointerdown" "onpointermove"
            "onpointerrawupdate" "onpointerup" "onpointercancel" "onpointerout"
            "onpointerleave" "ongotpointercapture" "onlostpointercapture"
            // Selection API
            "onselectstart" "onselectionchange"
        )
    };
}

/// Ruft `$callback!` mit den Namen von WindowEventHandlers auf.
macro_rules! window_event_handlers {
    ($callback:ident ! ( $($args:tt)* )) => {
        $callback!($($args)*
            "onafterprint" "onbeforeprint" "onbeforeunload" "onhashchange"
            "onlanguagechange" "onmessage" "onmessageerror" "onoffline" "ononline"
            "onpagehide" "onpagereveal" "onpageshow" "onpageswap" "onpopstate"
            "onrejectionhandled" "onstorage" "onunhandledrejection" "onunload"
        )
    };
}

/// Ruft `$callback!` mit dem Handler von `ShadowRoot` auf.
macro_rules! shadow_root_event_handlers {
    ($callback:ident ! ( $($args:tt)* )) => {
        $callback!($($args)* "onslotchange")
    };
}

/// Ruft `$callback!` mit den Handlern aus `partial interface Document`
/// auf.
macro_rules! document_event_handlers {
    ($callback:ident ! ( $($args:tt)* )) => {
        $callback!($($args)* "onreadystatechange" "onvisibilitychange")
    };
}

macro_rules! names {
    ($($name:literal)*) => {
        [$($name),*]
    };
}

/// Die Getter (`get`) oder Setter (`set`) einer Tabelle für den Ort `$at`.
macro_rules! accessors {
    (get, $at:expr, $behaviour:ident, $names:ident; $($name:literal)*) => {
        [$(entry(concat!("get ", $name), 0, $behaviour::<{ $at }, { position(&$names, $name) }>)),*]
    };
    (set, $at:expr, $behaviour:ident, $names:ident; $($name:literal)*) => {
        [$(entry(concat!("set ", $name), 1, $behaviour::<{ $at }, { position(&$names, $name) }>)),*]
    };
}

/// Die Attribute einer Tabelle aus ihren Gettern und Settern.
macro_rules! attributes {
    ($getters:ident, $setters:ident, $names:ident; $($name:literal)*) => {
        [$(Attribute::writable(
            $name,
            &$getters[position(&$names, $name)],
            &$setters[position(&$names, $name)],
        )),*]
    };
}

/// Eine Tabelle eines Mixins für eine Schnittstelle.
macro_rules! table {
    ($mixin:ident, $at:expr, $names:ident, $getter:ident, $setter:ident,
     $getters:ident, $setters:ident, $attributes:ident) => {
static $getters: [Builtin; $names.len()] = $mixin!(accessors!(get, $at, $getter, $names;));
static $setters: [Builtin; $names.len()] = $mixin!(accessors!(set, $at, $setter, $names;));
        pub(crate) static $attributes: [Attribute; $names.len()] =
    $mixin!(attributes!($getters, $setters, $names;));
    };
}

/// Die Namen von GlobalEventHandlers.
pub(crate) const GLOBAL: [&str; 97] = global_event_handlers!(names!());
/// Die Namen von WindowEventHandlers.
pub(crate) const WINDOW_HANDLERS: [&str; 18] = window_event_handlers!(names!());
/// Die Handler, die nur das Dokument hat.
const DOCUMENT_HANDLERS: [&str; 2] = document_event_handlers!(names!());
/// Der Handler von `ShadowRoot`.
const SHADOW_ROOT_HANDLERS: [&str; 1] = shadow_root_event_handlers!(names!());

/// *Window-reflecting body element event handler set*: Diese Handler aus
/// GlobalEventHandlers gehören bei `body` und `frameset` dem Fenster.
const WINDOW_REFLECTING: [&str; 6] = [
    "onblur", "onerror", "onfocus", "onload", "onresize", "onscroll",
];

// Wo ein Attribut steht.
const AT_WINDOW: u8 = 0;
const AT_DOCUMENT: u8 = 1;
const AT_HTML_ELEMENT: u8 = 2;
const AT_BODY: u8 = 3;
const AT_FRAME_SET: u8 = 4;
const AT_SHADOW_ROOT: u8 = 5;

table!(
    global_event_handlers,
    AT_WINDOW,
    GLOBAL,
    get_global,
    set_global,
    WINDOW_GLOBAL_GETTERS,
    WINDOW_GLOBAL_SETTERS,
    WINDOW_GLOBAL
);
table!(
    window_event_handlers,
    AT_WINDOW,
    WINDOW_HANDLERS,
    get_window,
    set_window,
    WINDOW_WINDOW_GETTERS,
    WINDOW_WINDOW_SETTERS,
    WINDOW_WINDOW
);
table!(
    document_event_handlers,
    AT_DOCUMENT,
    DOCUMENT_HANDLERS,
    get_document,
    set_document,
    DOCUMENT_OWN_GETTERS,
    DOCUMENT_OWN_SETTERS,
    DOCUMENT_OWN
);
table!(
    global_event_handlers,
    AT_DOCUMENT,
    GLOBAL,
    get_global,
    set_global,
    DOCUMENT_GLOBAL_GETTERS,
    DOCUMENT_GLOBAL_SETTERS,
    DOCUMENT_GLOBAL
);
table!(
    global_event_handlers,
    AT_HTML_ELEMENT,
    GLOBAL,
    get_global,
    set_global,
    HTML_ELEMENT_GLOBAL_GETTERS,
    HTML_ELEMENT_GLOBAL_SETTERS,
    HTML_ELEMENT_GLOBAL
);
table!(
    window_event_handlers,
    AT_BODY,
    WINDOW_HANDLERS,
    get_window,
    set_window,
    BODY_WINDOW_GETTERS,
    BODY_WINDOW_SETTERS,
    BODY_WINDOW
);
table!(
    window_event_handlers,
    AT_FRAME_SET,
    WINDOW_HANDLERS,
    get_window,
    set_window,
    FRAME_SET_WINDOW_GETTERS,
    FRAME_SET_WINDOW_SETTERS,
    FRAME_SET_WINDOW
);

table!(
    shadow_root_event_handlers,
    AT_SHADOW_ROOT,
    SHADOW_ROOT_HANDLERS,
    get_shadow_root,
    set_shadow_root,
    SHADOW_ROOT_GETTERS,
    SHADOW_ROOT_SETTERS,
    SHADOW_ROOT_OWN
);

/// Die Mixins von `Window`: GlobalEventHandlers und WindowEventHandlers.
pub(crate) static WINDOW_MIXINS: [&[Attribute]; 2] = [&WINDOW_GLOBAL, &WINDOW_WINDOW];
// Die Handler von `Document`, `HTMLElement`, `HTMLBodyElement`,
// `HTMLFrameSetElement` und `ShadowRoot` stehen mit deren übrigen
// Attributen in `document.rs`, `html_element.rs` und `shadow_root.rs`.

/// Die Stelle von `name` in `names`; ein Name, den es nicht gibt, hält
/// schon das Übersetzen an.
const fn position(names: &[&str], name: &str) -> usize {
    let mut index = 0;
    while index < names.len() {
        if same(names[index], name) {
            return index;
        }
        index += 1;
    }
    panic!("unbekannter Ereignishandler");
}

const fn same(first: &str, second: &str) -> bool {
    let (first, second) = (first.as_bytes(), second.as_bytes());
    if first.len() != second.len() {
        return false;
    }
    let mut index = 0;
    while index < first.len() {
        if first[index] != second[index] {
            return false;
        }
        index += 1;
    }
    true
}

/// Die Art der Ereignisse eines Handlers (*event handler event type*): der
/// Name ohne `on`, bei den alten Namen mit `webkit` in gemischter
/// Schreibung.
pub(crate) fn event_type(name: &'static str) -> &'static str {
    match name {
        "onwebkitanimationend" => "webkitAnimationEnd",
        "onwebkitanimationiteration" => "webkitAnimationIteration",
        "onwebkitanimationstart" => "webkitAnimationStart",
        "onwebkittransitionend" => "webkitTransitionEnd",
        _ => name.strip_prefix("on").unwrap_or(name),
    }
}

fn get_global<'s, const AT: u8, const INDEX: usize>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    get(agent, scope, call, AT, GLOBAL[INDEX])
}

fn set_global<'s, const AT: u8, const INDEX: usize>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    set(agent, scope, call, AT, GLOBAL[INDEX])
}

fn get_window<'s, const AT: u8, const INDEX: usize>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    get(agent, scope, call, AT, WINDOW_HANDLERS[INDEX])
}

fn set_window<'s, const AT: u8, const INDEX: usize>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    set(agent, scope, call, AT, WINDOW_HANDLERS[INDEX])
}

fn get_shadow_root<'s, const AT: u8, const INDEX: usize>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    get(agent, scope, call, AT, SHADOW_ROOT_HANDLERS[INDEX])
}

fn set_shadow_root<'s, const AT: u8, const INDEX: usize>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    set(agent, scope, call, AT, SHADOW_ROOT_HANDLERS[INDEX])
}

/// Die Handler des Dokuments; `onreadystatechange` hat
/// [LegacyLenientThis]: Ist `this` kein Dokument, gibt der Getter
/// *undefined* zurück, und der Setter tut nichts.
fn get_document<'s, const AT: u8, const INDEX: usize>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let name = DOCUMENT_HANDLERS[INDEX];
    if name == "onreadystatechange" && !implements(agent, call.this, &DOCUMENT) {
        return Ok(idl::undefined(agent, scope));
    }
    get(agent, scope, call, AT, name)
}

fn set_document<'s, const AT: u8, const INDEX: usize>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let name = DOCUMENT_HANDLERS[INDEX];
    if name == "onreadystatechange" && !implements(agent, call.this, &DOCUMENT) {
        return Ok(idl::undefined(agent, scope));
    }
    set(agent, scope, call, AT, name)
}

/// Der Getter eines Handlers (*event handler IDL attribute*): das Ziel
/// bestimmen, dann sein Wert oder *null*.
fn get<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    at: u8,
    name: &'static str,
) -> Completion<Local<'s>> {
    let Some(target) = target(agent, scope, call, at, name)? else {
        return Ok(null(agent, scope));
    };
    let host = window_host(agent)?;
    Ok(
        handler_value(agent, scope, &host, target, event_type(name))?
            .unwrap_or_else(|| null(agent, scope)),
    )
}

/// Der Setter: Ein Objekt wird der Wert des Handlers, auch eines, das sich
/// nicht aufrufen lässt ([LegacyTreatNonObjectAsNull]); alles andere ist
/// *null* und entfernt ihn.
fn set<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    at: u8,
    name: &'static str,
) -> Completion<Local<'s>> {
    let value = call.argument(agent, scope, 0);
    if let Some(target) = target(agent, scope, call, at, name)? {
        if is_object(agent, value) {
            set_handler(agent, scope, target, event_type(name), value)?;
        } else {
            clear_handler(agent, scope, target, event_type(name))?;
        }
    }
    Ok(idl::undefined(agent, scope))
}

/// *determine the target of an event handler* nach der Markenprüfung: Bei
/// `body` und `frameset` gehören WindowEventHandlers und die Handler aus
/// [`WINDOW_REFLECTING`] dem Fenster. Ist ihr Dokument nicht das aktive
/// des Fensters, gibt es kein Ziel (`None`).
fn target<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    at: u8,
    name: &'static str,
) -> Completion<Option<Local<'s>>> {
    let this = match at {
        AT_WINDOW => return this_object(agent, scope, call, &WINDOW).map(Some),
        AT_DOCUMENT => return this_object(agent, scope, call, &DOCUMENT).map(Some),
        AT_SHADOW_ROOT => return this_object(agent, scope, call, &SHADOW_ROOT).map(Some),
        AT_HTML_ELEMENT => this_object(agent, scope, call, &HTML_ELEMENT)?,
        AT_BODY => this_object(agent, scope, call, &HTML_BODY_ELEMENT)?,
        _ => this_object(agent, scope, call, &HTML_FRAME_SET_ELEMENT)?,
    };
    let body_or_frame_set = implements(agent, this, &HTML_BODY_ELEMENT)
        || implements(agent, this, &HTML_FRAME_SET_ELEMENT);
    let for_window = WINDOW_HANDLERS.contains(&name) || WINDOW_REFLECTING.contains(&name);
    if !(body_or_frame_set && for_window) {
        return Ok(Some(this));
    }
    let host = window_host(agent)?;
    let Some(node) = node_of(agent, scope, this) else {
        return Ok(None);
    };
    Ok(window_of(agent, scope, &host, node))
}

/// Der `WindowProxy` des Fensters, dessen Dokument `node` enthält; ohne
/// Browsing-Kontext `None`.
fn window_of<'s>(
    agent: &Agent,
    scope: &'s Scope,
    host: &WindowHost,
    node: NodeId,
) -> Option<Local<'s>> {
    let window = host.browsing_window(node)?;
    Some(agent.global_this(scope, window.realm))
}

/// *event handler processing algorithm* für den Wert `callback` am Ziel
/// `current`. Ein Objekt, das sich nicht aufrufen lässt, ergibt
/// *undefined* (WebIDL, *invoke a callback function*). Ein `ErrorEvent`
/// namens `error` am Fenster geht mit fünf Argumenten an `onerror`, und
/// *true* bricht es ab; sonst bricht *false* das Ereignis ab. Wirft der
/// Handler, meldet der Versand das wie bei jedem Listener.
pub(crate) fn process(
    agent: &mut Agent,
    scope: &Scope,
    callback: Local<'_>,
    current: Local<'_>,
    event: Local<'_>,
    record: Local<'_>,
) -> Completion<()> {
    if !is_callable(agent.heap(), agent.heap().get(callback)) {
        return Ok(());
    }
    let event_type = idl::string_units(agent, cell_get(agent, scope, record, event::TYPE));
    let special = implements(agent, event, &ERROR_EVENT)
        && implements(agent, current, &WINDOW)
        && event_type.iter().copied().eq("error".encode_utf16());
    let result = if special {
        let arguments = event::error_arguments(agent, scope, record);
        call(agent, scope, callback, current, &arguments)?
    } else {
        call(agent, scope, callback, current, &[event])?
    };
    // Ein Handler für `beforeunload` ist `onbeforeunload`
    // (OnBeforeUnloadEventHandler): Seine Rückgabe wird zu `DOMString?`.
    // Ist sie nicht null, bricht sie ein `BeforeUnloadEvent` ab und wird
    // dessen `returnValue`, wenn der leer war. Bei einem anderen Ereignis
    // ist eine Zeichenkette nie *false* und bricht nichts ab.
    if event_type.iter().copied().eq("beforeunload".encode_utf16()) {
        if idl::is_nullish(agent, result) {
            return Ok(());
        }
        let value = idl::to_dom_string(agent, scope, result)?;
        if implements(agent, event, &BEFORE_UNLOAD_EVENT) {
            event::set_canceled(agent, record);
            if ui_events::before_unload_return_value(agent, scope, record).is_empty() {
                ui_events::set_before_unload_return_value(agent, record, value);
            }
        }
        return Ok(());
    }
    // Bei `onerror` bricht *true* ab, sonst *false*.
    if agent.heap().get(result).kind() == Kind::Boolean(special) {
        event::set_canceled(agent, record);
    }
    Ok(())
}

// Handler aus Inhaltsattributen (`<body onload="…">`)

// Die Felder eines rohen Handlers (*internal raw uncompiled handler*): der
// Rumpf aus dem Attribut und der Name des Handlers.
const RAW_BODY: usize = 0;
const RAW_NAME: usize = 1;
const RAW_FIELDS: usize = 2;

/// Die Parameter eines Handlers aus einem Inhaltsattribut.
const EVENT_PARAMETERS: [&str; 1] = ["event"];
/// Die Parameter von `onerror` am Fenster (OnErrorEventHandler).
const ERROR_PARAMETERS: [&str; 5] = ["event", "source", "lineno", "colno", "error"];

/// Ein Inhaltsattribut eines Handlers: der Name des Handlers und ob er dem
/// Fenster gehört.
#[derive(Clone, Copy)]
struct ContentHandler {
    name: &'static str,
    window: bool,
}

/// Ob ein Attribut (`namespace`, `local_name`) an `element` das
/// Inhaltsattribut eines Handlers ist (*event handler content
/// attribute*): ohne Namensraum an einem HTML-Element ein Name aus
/// GlobalEventHandlers, an `body` und `frameset` auch aus
/// WindowEventHandlers. Dort gehören diese und die aus
/// [`WINDOW_REFLECTING`] dem Fenster (*determining the target of an event
/// handler*).
fn content_handler(
    element: &Element,
    namespace: Option<Namespace>,
    local_name: &DomString,
) -> Option<ContentHandler> {
    if namespace.is_some() || element.namespace != Some(Namespace::Html) {
        return None;
    }
    let local_name = local_name
        .as_ascii()
        .filter(|name| name.starts_with("on"))?;
    let body_or_frame_set = element.is_html("body") || element.is_html("frameset");
    if let Some(&name) = GLOBAL.iter().find(|&&name| name == local_name) {
        let window = body_or_frame_set && WINDOW_REFLECTING.contains(&name);
        return Some(ContentHandler { name, window });
    }
    if !body_or_frame_set {
        return None;
    }
    let name = *WINDOW_HANDLERS.iter().find(|&&name| name == local_name)?;
    Some(ContentHandler { name, window: true })
}

/// Ob der Host für `element` festhält, welche Handler aus Attributen
/// schon gelten: Nur an `html` und `body` fügt der Parser später noch
/// Attribute hinzu, und nur die Handler von `body` und `frameset` können
/// dem Fenster gehören.
fn recorded(element: &Element) -> bool {
    element.is_html("html") || element.is_html("body") || element.is_html("frameset")
}

/// Die Handler unter den Attributen von `node`, mit ihren Werten, und ob
/// der Host sie festhält. Kostet einen Durchlauf über die Attribute.
fn content_handlers(
    agent: &Agent,
    host: &WindowHost,
    node: NodeId,
) -> Completion<(Vec<(ContentHandler, DomString)>, bool)> {
    let document = host.document.borrow();
    let Some(element) = document.element(node) else {
        return Ok((Vec::new(), false));
    };
    let attributes = document.attributes(node);
    spend_nodes(agent, attributes.len())?;
    let handlers = attributes
        .iter()
        .filter_map(|attribute| {
            content_handler(element, attribute.namespace, &attribute.local_name)
                .map(|handler| (handler, attribute.value.clone()))
        })
        .collect();
    Ok((handlers, recorded(element)))
}

/// Das Ziel eines Handlers aus einem Attribut von `node`: das Fenster
/// oder der Wrapper des Elements.
fn content_target<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    host: &WindowHost,
    node: NodeId,
    window: bool,
) -> Completion<Option<Local<'s>>> {
    if !window {
        return wrap(agent, scope, host, node).map(Some);
    }
    // Ein `body` in einem Dokument ohne Browsing-Kontext ist in keinem
    // aktiven Dokument: Sein Ziel ist *null*.
    Ok(window_of(agent, scope, host, node))
}

/// Setzt den Wert des Handlers `name` an `target` auf einen rohen Handler
/// mit dem Rumpf `body` und aktiviert ihn ([`set_handler`]): Übersetzt
/// wird erst, wenn jemand den Wert braucht ([`current_value`]).
fn set_raw(
    agent: &mut Agent,
    scope: &Scope,
    target: Local<'_>,
    name: &'static str,
    body: &DomString,
) -> Completion<()> {
    let raw = new_cell(agent, scope, RAW_FIELDS)?;
    let body = dom_string_value(agent, scope, body)?;
    let name_value = str_value(agent, scope, name)?;
    cell_set(agent, raw, RAW_BODY, body);
    cell_set(agent, raw, RAW_NAME, name_value);
    set_handler(agent, scope, target, event_type(name), raw)
}

/// Hält fest, dass der Handler `name` aus dem Attribut an `node` gilt
/// (`true`) oder nicht mehr (`false`).
fn record(host: &WindowHost, node: NodeId, name: &'static str, applies: bool) {
    let mut applied = host.handler_attributes.borrow_mut();
    if applies {
        applied.insert((node, name));
    } else {
        applied.remove(&(node, name));
    }
}

/// Die *event handler content attribute change steps*, wenn ein Skript an
/// `node` ein Attribut (`namespace`, `local_name`) gesetzt oder geändert
/// hat (`value`) oder entfernt (`None`): Ist es das Attribut eines
/// Handlers, wird dessen Wert roh, oder er wird deaktiviert.
pub(crate) fn attribute_changed(
    agent: &mut Agent,
    scope: &Scope,
    host: &WindowHost,
    node: NodeId,
    namespace: Option<Namespace>,
    local_name: &DomString,
    value: Option<&DomString>,
) -> Completion<()> {
    let found = {
        let document = host.document.borrow();
        document.element(node).and_then(|element| {
            content_handler(element, namespace, local_name)
                .map(|handler| (handler, recorded(element)))
        })
    };
    let Some((handler, recorded)) = found else {
        return Ok(());
    };
    let Some(target) = content_target(agent, scope, host, node, handler.window)? else {
        return Ok(());
    };
    match value {
        Some(value) => set_raw(agent, scope, target, handler.name, value)?,
        None => clear_handler(agent, scope, target, event_type(handler.name))?,
    }
    if recorded {
        record(host, node, handler.name, value.is_some());
    }
    Ok(())
}

/// Aktiviert beim ersten Wrapper eines Elements die Handler aus seinen
/// Attributen. Bis dahin konnte niemand einen Listener an das Element
/// hängen; sie stehen also vorn in der Liste, wie wenn sie beim Setzen der
/// Attribute aktiviert worden wären (Parser, `innerHTML`, `cloneNode`).
/// Die des Fensters kommen nur dazu, wenn sie noch nicht gelten, etwa bei
/// einer Kopie von `body`. Hat `document.open()` die Handler des Elements
/// gelöscht ([`erase_unwrapped`]), kommt keiner.
pub(crate) fn activate_on_wrap(
    agent: &mut Agent,
    scope: &Scope,
    host: &WindowHost,
    node: NodeId,
    wrapper: Local<'_>,
) -> Completion<()> {
    if host.erased_handlers.borrow_mut().remove(&node) {
        return Ok(());
    }
    let (handlers, recorded) = content_handlers(agent, host, node)?;
    for (handler, value) in handlers {
        let target = if handler.window {
            if host
                .handler_attributes
                .borrow()
                .contains(&(node, handler.name))
            {
                continue;
            }
            match content_target(agent, scope, host, node, true)? {
                Some(target) => target,
                None => continue,
            }
        } else {
            wrapper
        };
        set_raw(agent, scope, target, handler.name, &value)?;
        if recorded {
            record(host, node, handler.name, true);
        }
    }
    Ok(())
}

/// *erase all event listeners and handlers* für ein Element ohne Wrapper
/// (`document.open()`): Listener hat es noch keine, aber die Handler aus
/// seinen Attributen gälten mit dem ersten Wrapper ([`activate_on_wrap`]).
/// Hat es solche Attribute, merkt sich der Host das Element, und sie
/// gelten nicht; erst ein Attribut, das danach gesetzt wird, gilt wieder.
pub(crate) fn erase_unwrapped(agent: &Agent, host: &WindowHost, node: NodeId) -> Completion<()> {
    let document = host.document.borrow();
    let Some(element) = document.element(node) else {
        return Ok(());
    };
    let attributes = document.attributes(node);
    spend_nodes(agent, attributes.len())?;
    if attributes.iter().any(|attribute| {
        content_handler(element, attribute.namespace, &attribute.local_name).is_some()
    }) {
        host.erased_handlers.borrow_mut().insert(node);
    }
    Ok(())
}

/// Was der Parser an `html` und `body` (oder `frameset`) an Attributen von
/// Handlern setzte und noch nicht gilt, beim Anlegen oder bei einem
/// zweiten Tag `<html>` oder `<body>`, in den Dokumenten aller Fenster
/// mit Browsing-Kontext, also auch der Frames: Die Seite ruft das, bevor
/// nach dem Parser wieder JavaScript läuft. Die Handler des Fensters
/// gelten dann; die eines Elements ohne Wrapper kommen mit dem Wrapper
/// ([`activate_on_wrap`]).
pub(crate) fn apply_parsed(agent: &mut Agent, scope: &Scope, host: &WindowHost) -> Completion<()> {
    let windows = host.active_windows();
    spend_nodes(agent, windows.len())?;
    let elements: Vec<NodeId> = {
        let document = host.document.borrow();
        windows
            .iter()
            .flat_map(|window| {
                let root = window.document();
                [document.document_element(root), document.body(root)]
            })
            .flatten()
            .collect()
    };
    for node in elements {
        let (handlers, _) = content_handlers(agent, host, node)?;
        for (handler, value) in handlers {
            if host
                .handler_attributes
                .borrow()
                .contains(&(node, handler.name))
            {
                continue;
            }
            let target = if handler.window {
                match content_target(agent, scope, host, node, true)? {
                    Some(target) => target,
                    None => continue,
                }
            } else {
                let wrapper = host.wrappers.borrow().get(&node).map(|handle| {
                    let heap = agent.heap();
                    heap.local(scope, heap.get_persistent(handle))
                });
                match wrapper {
                    Some(wrapper) => wrapper,
                    None => continue,
                }
            };
            set_raw(agent, scope, target, handler.name, &value)?;
            record(host, node, handler.name, true);
        }
    }
    Ok(())
}

/// Ob der Parser an `body` oder `frameset` Handler des Fensters gesetzt
/// hat; dann braucht die Seite JavaScript, auch ohne `script`.
pub(crate) fn has_window_handlers(document: &Document) -> bool {
    let Some(body) = document.body(document.root()) else {
        return false;
    };
    let Some(element) = document.element(body) else {
        return false;
    };
    document.attributes(body).iter().any(|attribute| {
        content_handler(element, attribute.namespace, &attribute.local_name)
            .is_some_and(|handler| handler.window)
    })
}

/// *getting the current value of the event handler* für `listener` an
/// `target`: Ein roher Handler wird jetzt übersetzt, mit `event` als
/// Parameter, bei `onerror` am Fenster mit fünf. Der Handler eines
/// Elements sieht Dokument, Formularbesitzer und Element wie mit `with`,
/// einer des Fensters nur die globale Umgebung. Lässt sich der Rumpf nicht
/// übersetzen, wird der Wert *null*, der Listener bleibt, und der
/// SyntaxError wird mit der URL des Dokuments gemeldet. `None` steht für
/// *null*. In einem Dokument ohne Browsing-Kontext sind Skripte
/// abgeschaltet: Ein roher Handler bleibt roh und gilt als *null*.
pub(crate) fn current_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    host: &Rc<WindowHost>,
    target: Local<'_>,
    listener: Local<'_>,
) -> Completion<Option<Local<'s>>> {
    let value = listener_callback(agent, scope, listener);
    if is_object(agent, value) {
        return Ok(Some(value));
    }
    if !is_cell(agent, value) {
        return Ok(None);
    }
    let body = idl::string_units(agent, cell_get(agent, scope, value, RAW_BODY));
    let name = idl::string_units(agent, cell_get(agent, scope, value, RAW_NAME));
    let name = String::from_utf16_lossy(&name);
    let window = implements(agent, target, &WINDOW);
    if !window
        && let Some(node) = node_of(agent, scope, target)
        && !host.has_browsing_context(node)
    {
        return Ok(None);
    }
    let parameters: &[&str] = if window && name == "onerror" {
        &ERROR_PARAMETERS
    } else {
        &EVENT_PARAMETERS
    };
    // Übersetzt wird im Realm des Dokuments (*relevant settings object*
    // des Dokuments oder des Fensters), die Datei ist seine URL.
    let window_state = window_id(agent, scope, target).and_then(|id| host.window(id));
    let mut objects = Vec::new();
    let (realm, document) = match (&window_state, node_of(agent, scope, target)) {
        (Some(window), _) => (window.realm, window.document()),
        (None, Some(node)) => {
            let (root, form) = {
                let document = host.document.borrow();
                (
                    document.document_of(node),
                    form_owner(agent, &document, node)?,
                )
            };
            objects.push(wrap(agent, scope, host, root)?);
            if let Some(form) = form {
                objects.push(wrap(agent, scope, host, form)?);
            }
            objects.push(target);
            (host.node_realm(root), root)
        }
        (None, None) => return Ok(None),
    };
    match compile_event_handler(agent, scope, realm, &name, parameters, &body, &objects) {
        Ok(function) => {
            set_listener_callback(agent, listener, function);
            Ok(Some(function))
        }
        Err(Abrupt::Throw) => {
            set_listener_callback(agent, listener, null(agent, scope));
            let filename = host.document_url(document).serialize(false);
            report_exception_at(agent, scope, host, realm, &filename)?;
            Ok(None)
        }
        Err(abrupt) => Err(abrupt),
    }
}

/// Der Formularbesitzer (*form owner*) von `node`, wenn es zu einem
/// Formular gehören kann ([`Document::form_owner`]).
fn form_owner(agent: &Agent, document: &Document, node: NodeId) -> Completion<Option<NodeId>> {
    measure(agent, |work| document.form_owner(node, work))
}
