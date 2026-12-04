//! Ereignishandler (HTML, Abschnitt 8.1.8.1) als IDL-Attribute: `onclick`,
//! `onload` und die übrigen aus den Mixins GlobalEventHandlers und
//! WindowEventHandlers, dazu `onreadystatechange` und `onvisibilitychange`
//! am Dokument:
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
//! Namens. Handler als Inhaltsattribute (`<body onload="…">`) kommen mit
//! dem zweiten Teil von Schritt 18.

#![forbid(unsafe_code)]

use std::rc::Rc;

use mb_js::agent::{Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::heap::{Local, Scope};
use mb_js::operations::{call, is_callable};
use mb_js::platform::idl;
use mb_js::platform::{Attribute, implements, this_object};
use mb_js::value::Kind;

use super::document::DOCUMENT;
use super::element::{HTML_BODY_ELEMENT, HTML_ELEMENT, HTML_FRAME_SET_ELEMENT};
use super::event::{self, ERROR_EVENT};
use super::event_target::{clear_handler, handler_value, realm_of, set_handler};
use super::window::WINDOW;
use super::{cell_get, entry, is_object, null};
use crate::script::host::{WindowHost, window_host};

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

/// Die Mixins von `Window`: GlobalEventHandlers und WindowEventHandlers.
pub(crate) static WINDOW_MIXINS: [&[Attribute]; 2] = [&WINDOW_GLOBAL, &WINDOW_WINDOW];
/// Die Handler von `Document`: die eigenen, dann GlobalEventHandlers.
pub(crate) static DOCUMENT_MIXINS: [&[Attribute]; 2] = [&DOCUMENT_OWN, &DOCUMENT_GLOBAL];
/// Die Mixins von `HTMLElement`.
pub(crate) static HTML_ELEMENT_MIXINS: [&[Attribute]; 1] = [&HTML_ELEMENT_GLOBAL];
/// Die Mixins von `HTMLBodyElement`.
pub(crate) static BODY_MIXINS: [&[Attribute]; 1] = [&BODY_WINDOW];
/// Die Mixins von `HTMLFrameSetElement`.
pub(crate) static FRAME_SET_MIXINS: [&[Attribute]; 1] = [&FRAME_SET_WINDOW];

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
    Ok(
        handler_value(agent, scope, target, event_type(name))?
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
/// [`WINDOW_REFLECTING`] dem Fenster. Die Seite hat nur ein Dokument, und
/// es ist aktiv; `None` kommt also nie vor, solange das Fenster lebt.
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
    window_of(agent, scope, &host).map(Some)
}

/// Das globale Objekt der Seite.
fn window_of<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    host: &Rc<WindowHost>,
) -> Completion<Local<'s>> {
    let realm = realm_of(agent, host)?;
    Ok(agent.global_object(scope, realm))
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
    let special = implements(agent, event, &ERROR_EVENT)
        && implements(agent, current, &WINDOW)
        && idl::string_units(agent, cell_get(agent, scope, record, event::TYPE))
            .iter()
            .copied()
            .eq("error".encode_utf16());
    let result = if special {
        let arguments = event::error_arguments(agent, scope, record);
        call(agent, scope, callback, current, &arguments)?
    } else {
        call(agent, scope, callback, current, &[event])?
    };
    // Bei `onerror` bricht *true* ab, sonst *false*.
    if agent.heap().get(result).kind() == Kind::Boolean(special) {
        event::set_canceled(agent, record);
    }
    Ok(())
}
