//! Die Unterklassen von `Event` aus DOM, HTML, UI Events und CSSOM View,
//! die Skripte selbst anlegen: `CustomEvent` (DOM, Abschnitt 2.4),
//! `UIEvent`, `FocusEvent`, `MouseEvent`, `WheelEvent`, `KeyboardEvent`,
//! `CompositionEvent` und `TextEvent` (UI Events), `HashChangeEvent` und
//! `BeforeUnloadEvent` (HTML, Abschnitt 7.4.6), dazu
//! `document.createEvent()` (DOM, Abschnitt 4.5):
//!
//! ```webidl
//! [Exposed=*]
//! interface CustomEvent : Event {
//!   constructor(DOMString type, optional CustomEventInit eventInitDict = {});
//!   readonly attribute any detail;
//!   undefined initCustomEvent(DOMString type, optional boolean bubbles = false, optional boolean cancelable = false, optional any detail = null); // legacy
//! };
//! dictionary CustomEventInit : EventInit { any detail = null; };
//!
//! [Exposed=Window]
//! interface UIEvent : Event {
//!   constructor(DOMString type, optional UIEventInit eventInitDict = {});
//!   readonly attribute Window? view;
//!   readonly attribute long detail;
//!   undefined initUIEvent(DOMString typeArg, optional boolean bubblesArg = false, optional boolean cancelableArg = false, optional Window? viewArg = null, optional long detailArg = 0); // legacy
//!   readonly attribute unsigned long which; // legacy
//! };
//! dictionary UIEventInit : EventInit {
//!   Window? view = null;
//!   long detail = 0;
//!   unsigned long which = 0;
//! };
//!
//! [Exposed=Window]
//! interface FocusEvent : UIEvent {
//!   constructor(DOMString type, optional FocusEventInit eventInitDict = {});
//!   readonly attribute EventTarget? relatedTarget;
//! };
//! dictionary FocusEventInit : UIEventInit { EventTarget? relatedTarget = null; };
//!
//! [Exposed=Window]
//! interface MouseEvent : UIEvent {
//!   constructor(DOMString type, optional MouseEventInit eventInitDict = {});
//!   readonly attribute double screenX;   // CSSOM View: double
//!   readonly attribute double screenY;
//!   readonly attribute double clientX;
//!   readonly attribute double clientY;
//!   readonly attribute boolean ctrlKey;
//!   readonly attribute boolean shiftKey;
//!   readonly attribute boolean altKey;
//!   readonly attribute boolean metaKey;
//!   readonly attribute short button;
//!   readonly attribute unsigned short buttons;
//!   readonly attribute EventTarget? relatedTarget;
//!   boolean getModifierState(DOMString keyArg);
//!   undefined initMouseEvent(DOMString typeArg, optional boolean bubblesArg = false, optional boolean cancelableArg = false, optional Window? viewArg = null, optional long detailArg = 0, optional long screenXArg = 0, optional long screenYArg = 0, optional long clientXArg = 0, optional long clientYArg = 0, optional boolean ctrlKeyArg = false, optional boolean altKeyArg = false, optional boolean shiftKeyArg = false, optional boolean metaKeyArg = false, optional short buttonArg = 0, optional EventTarget? relatedTargetArg = null); // legacy
//!   // CSSOM View
//!   readonly attribute double pageX;
//!   readonly attribute double pageY;
//!   readonly attribute double x;
//!   readonly attribute double y;
//!   readonly attribute double offsetX;
//!   readonly attribute double offsetY;
//! };
//! dictionary EventModifierInit : UIEventInit {
//!   boolean ctrlKey = false;
//!   boolean shiftKey = false;
//!   boolean altKey = false;
//!   boolean metaKey = false;
//!   boolean modifierAltGraph = false;
//!   boolean modifierCapsLock = false;
//!   boolean modifierFn = false;
//!   boolean modifierFnLock = false;
//!   boolean modifierHyper = false;
//!   boolean modifierNumLock = false;
//!   boolean modifierScrollLock = false;
//!   boolean modifierSuper = false;
//!   boolean modifierSymbol = false;
//!   boolean modifierSymbolLock = false;
//! };
//! dictionary MouseEventInit : EventModifierInit {
//!   double screenX = 0.0;
//!   double screenY = 0.0;
//!   double clientX = 0.0;
//!   double clientY = 0.0;
//!   short button = 0;
//!   unsigned short buttons = 0;
//!   EventTarget? relatedTarget = null;
//! };
//!
//! [Exposed=Window]
//! interface WheelEvent : MouseEvent {
//!   constructor(DOMString type, optional WheelEventInit eventInitDict = {});
//!   const unsigned long DOM_DELTA_PIXEL = 0x00;
//!   const unsigned long DOM_DELTA_LINE  = 0x01;
//!   const unsigned long DOM_DELTA_PAGE  = 0x02;
//!   readonly attribute double deltaX;
//!   readonly attribute double deltaY;
//!   readonly attribute double deltaZ;
//!   readonly attribute unsigned long deltaMode;
//! };
//! dictionary WheelEventInit : MouseEventInit {
//!   double deltaX = 0.0;
//!   double deltaY = 0.0;
//!   double deltaZ = 0.0;
//!   unsigned long deltaMode = 0;
//! };
//!
//! [Exposed=Window]
//! interface KeyboardEvent : UIEvent {
//!   constructor(DOMString type, optional KeyboardEventInit eventInitDict = {});
//!   const unsigned long DOM_KEY_LOCATION_STANDARD = 0x00;
//!   const unsigned long DOM_KEY_LOCATION_LEFT = 0x01;
//!   const unsigned long DOM_KEY_LOCATION_RIGHT = 0x02;
//!   const unsigned long DOM_KEY_LOCATION_NUMPAD = 0x03;
//!   readonly attribute DOMString key;
//!   readonly attribute DOMString code;
//!   readonly attribute unsigned long location;
//!   readonly attribute boolean ctrlKey;
//!   readonly attribute boolean shiftKey;
//!   readonly attribute boolean altKey;
//!   readonly attribute boolean metaKey;
//!   readonly attribute boolean repeat;
//!   readonly attribute boolean isComposing;
//!   boolean getModifierState(DOMString keyArg);
//!   undefined initKeyboardEvent(DOMString typeArg, optional boolean bubblesArg = false, optional boolean cancelableArg = false, optional Window? viewArg = null, optional DOMString keyArg = "", optional unsigned long locationArg = 0, optional boolean ctrlKey = false, optional boolean altKey = false, optional boolean shiftKey = false, optional boolean metaKey = false); // legacy
//!   readonly attribute unsigned long charCode; // legacy
//!   readonly attribute unsigned long keyCode;  // legacy
//! };
//! dictionary KeyboardEventInit : EventModifierInit {
//!   DOMString key = "";
//!   DOMString code = "";
//!   unsigned long location = 0;
//!   boolean repeat = false;
//!   boolean isComposing = false;
//!   unsigned long charCode = 0;
//!   unsigned long keyCode = 0;
//! };
//!
//! [Exposed=Window]
//! interface CompositionEvent : UIEvent {
//!   constructor(DOMString type, optional CompositionEventInit eventInitDict = {});
//!   readonly attribute DOMString data;
//!   undefined initCompositionEvent(DOMString typeArg, optional boolean bubblesArg = false, optional boolean cancelableArg = false, optional WindowProxy? viewArg = null, optional DOMString dataArg = ""); // legacy
//! };
//! dictionary CompositionEventInit : UIEventInit { DOMString data = ""; };
//!
//! [Exposed=Window]
//! interface TextEvent : UIEvent { // legacy, ohne Konstruktor
//!   readonly attribute DOMString data;
//!   undefined initTextEvent(DOMString type, optional boolean bubbles = false, optional boolean cancelable = false, optional Window? view = null, optional DOMString data = "undefined");
//! };
//!
//! [Exposed=Window]
//! interface HashChangeEvent : Event {
//!   constructor(DOMString type, optional HashChangeEventInit eventInitDict = {});
//!   readonly attribute USVString oldURL;
//!   readonly attribute USVString newURL;
//! };
//! dictionary HashChangeEventInit : EventInit {
//!   USVString oldURL = "";
//!   USVString newURL = "";
//! };
//!
//! [Exposed=Window]
//! interface BeforeUnloadEvent : Event { // ohne Konstruktor
//!   attribute DOMString returnValue;
//! };
//!
//! [Exposed=Window]
//! interface SubmitEvent : Event {
//!   constructor(DOMString type, optional SubmitEventInit eventInitDict = {});
//!   readonly attribute HTMLElement? submitter;
//! };
//! dictionary SubmitEventInit : EventInit {
//!   HTMLElement? submitter = null;
//! };
//! ```
//!
//! Die Felder liegen in derselben Zelle wie die von `Event`
//! ([`super::event::RECORD`]), ab Feld 6; eine Unterklasse nutzt die
//! Felder ihrer Vorfahren mit. Die Tasten zum Umschalten (`ctrlKey` und
//! die zehn aus `getModifierState`), `repeat` und `isComposing` stehen als
//! Bits in einem Feld. Ohne Layout gibt es keine Bildlaufposition und keine
//! Ränder: `pageX` ist `clientX`, `offsetX` ebenso.

#![forbid(unsafe_code)]

use mb_js::agent::{Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::heap::{Local, Scope};
use mb_js::platform::idl::{self, Integer};
use mb_js::platform::{
    Attribute, Constant, Interface, create_platform_object, illegal_constructor, implements,
    throw_type_error,
};
use mb_js::realm::RealmId;

use super::element::HTML_ELEMENT;
use super::event::{self, EVENT};
use super::event_target::EVENT_TARGET;
use super::messaging::{self, MESSAGE_EVENT};
use super::window::WINDOW;
use super::{
    boolean, cell_get, cell_int, cell_set, cell_set_int, entry, interface_object, null, number,
    optional_boolean, require_arguments, str_value, string_value,
};

// Die Felder der Zelle ab 6.
/// `CustomEvent.detail`.
const CUSTOM_DETAIL: usize = 6;
/// `UIEvent.view`.
const VIEW: usize = 6;
/// `UIEvent.detail`.
const DETAIL: usize = 7;
const WHICH: usize = 8;
/// `relatedTarget` von `FocusEvent` und `MouseEvent`.
const RELATED_TARGET: usize = 9;

/// Ob das Ereignis ein `relatedTarget` hat (`FocusEvent`, `MouseEvent`);
/// für alle anderen ist es im DOM immer *null*.
pub(crate) fn has_related_target(agent: &Agent, event: Local<'_>) -> bool {
    implements(agent, event, &FOCUS_EVENT) || implements(agent, event, &MOUSE_EVENT)
}

/// Das `relatedTarget` des Ereignisses, `None` für *null* und für
/// Ereignisse ohne.
pub(crate) fn related_target<'s>(
    agent: &Agent,
    scope: &'s Scope,
    event: Local<'_>,
    record: Local<'_>,
) -> Option<Local<'s>> {
    if !has_related_target(agent, event) {
        return None;
    }
    let value = cell_get(agent, scope, record, RELATED_TARGET);
    (!agent.heap().get(value).is_null()).then_some(value)
}

/// Setzt das `relatedTarget` eines Ereignisses, von dem der Aufrufer weiß,
/// dass es eines hat ([`has_related_target`]).
pub(crate) fn store_related_target(agent: &Agent, record: Local<'_>, value: Local<'_>) {
    cell_set(agent, record, RELATED_TARGET, value);
}

/// Setzt das `relatedTarget` eines Ereignisses, das eines hat.
pub(crate) fn set_related_target(
    agent: &Agent,
    event: Local<'_>,
    record: Local<'_>,
    value: Local<'_>,
) {
    if has_related_target(agent, event) {
        cell_set(agent, record, RELATED_TARGET, value);
    }
}
const SCREEN_X: usize = 10;
const SCREEN_Y: usize = 11;
const CLIENT_X: usize = 12;
const CLIENT_Y: usize = 13;
const BUTTON: usize = 14;
const BUTTONS: usize = 15;
/// Die Bits aus [`MODIFIERS`] und dazu `repeat` und `isComposing`, für
/// `MouseEvent` und `KeyboardEvent`.
const MODIFIER_BITS: usize = 16;
const DELTA_X: usize = 17;
const DELTA_Y: usize = 18;
const DELTA_Z: usize = 19;
const DELTA_MODE: usize = 20;
const KEY: usize = 9;
const CODE: usize = 10;
const LOCATION: usize = 11;
const CHAR_CODE: usize = 12;
const KEY_CODE: usize = 13;
/// `data` von `CompositionEvent` und `TextEvent`.
const DATA: usize = 9;
const OLD_URL: usize = 6;
const NEW_URL: usize = 7;
const RETURN_VALUE: usize = 6;
const PERSISTED: usize = 6;
/// `SubmitEvent.submitter`.
const SUBMITTER: usize = 6;

const CTRL: i32 = 1;
const SHIFT: i32 = 1 << 1;
const ALT: i32 = 1 << 2;
const META: i32 = 1 << 3;
const REPEAT: i32 = 1 << 14;
const IS_COMPOSING: i32 = 1 << 15;

/// Die Mitglieder von `EventModifierInit` in lexikographischer
/// Reihenfolge mit ihrem Bit, und die Namen, nach denen
/// `getModifierState` fragt.
const MODIFIERS: [(&str, &str, i32); 14] = [
    ("altKey", "Alt", ALT),
    ("ctrlKey", "Control", CTRL),
    ("metaKey", "Meta", META),
    ("modifierAltGraph", "AltGraph", 1 << 4),
    ("modifierCapsLock", "CapsLock", 1 << 5),
    ("modifierFn", "Fn", 1 << 6),
    ("modifierFnLock", "FnLock", 1 << 7),
    ("modifierHyper", "Hyper", 1 << 8),
    ("modifierNumLock", "NumLock", 1 << 9),
    ("modifierScrollLock", "ScrollLock", 1 << 10),
    ("modifierSuper", "Super", 1 << 11),
    ("modifierSymbol", "Symbol", 1 << 12),
    ("modifierSymbolLock", "SymbolLock", 1 << 13),
    ("shiftKey", "Shift", SHIFT),
];

/// Ein Getter, der ein Feld der Zelle liest, nach der Markenprüfung für
/// eine Schnittstelle.
macro_rules! field_getter {
    ($name:ident, $interface:expr, $field:expr) => {
        fn $name<'s>(
            agent: &mut Agent,
            scope: &'s Scope,
            call: &BuiltinCall<'_, '_>,
        ) -> Completion<Local<'s>> {
            event::field(agent, scope, call, &$interface, $field)
        }
    };
}

/// Ein Getter für ein Bit aus [`MODIFIER_BITS`].
macro_rules! modifier_getter {
    ($name:ident, $interface:expr, $bit:expr) => {
        fn $name<'s>(
            agent: &mut Agent,
            scope: &'s Scope,
            call: &BuiltinCall<'_, '_>,
        ) -> Completion<Local<'s>> {
            let record = event::this_record(agent, scope, call, &$interface)?;
            let bits = cell_int(agent, record, MODIFIER_BITS);
            Ok(boolean(agent, scope, bits & $bit != 0))
        }
    };
}

// CustomEvent

static CUSTOM_EVENT_OBJECT: Builtin = interface_object("CustomEvent", 1, construct_custom_event);
static CUSTOM_DETAIL_GETTER: Builtin = entry("get detail", 0, get_custom_detail);
static CUSTOM_EVENT_ATTRIBUTES: [Attribute; 1] =
    [Attribute::readonly("detail", &CUSTOM_DETAIL_GETTER)];
static CUSTOM_EVENT_OPERATIONS: [Builtin; 1] = [entry("initCustomEvent", 1, init_custom_event)];

/// Die Schnittstelle `CustomEvent`.
pub(crate) static CUSTOM_EVENT: Interface = Interface {
    parent: Some(&EVENT),
    attributes: &CUSTOM_EVENT_ATTRIBUTES,
    operations: &CUSTOM_EVENT_OPERATIONS,
    ..Interface::new("CustomEvent", &CUSTOM_EVENT_OBJECT)
};

field_getter!(get_custom_detail, CUSTOM_EVENT, CUSTOM_DETAIL);

// UIEvent

static UI_EVENT_OBJECT: Builtin = interface_object("UIEvent", 1, construct_ui_event);
static VIEW_GETTER: Builtin = entry("get view", 0, get_view);
static DETAIL_GETTER: Builtin = entry("get detail", 0, get_detail);
static WHICH_GETTER: Builtin = entry("get which", 0, get_which);
static UI_EVENT_ATTRIBUTES: [Attribute; 3] = [
    Attribute::readonly("view", &VIEW_GETTER),
    Attribute::readonly("detail", &DETAIL_GETTER),
    Attribute::readonly("which", &WHICH_GETTER),
];
static UI_EVENT_OPERATIONS: [Builtin; 1] = [entry("initUIEvent", 1, init_ui_event)];

/// Die Schnittstelle `UIEvent`.
pub(crate) static UI_EVENT: Interface = Interface {
    parent: Some(&EVENT),
    attributes: &UI_EVENT_ATTRIBUTES,
    operations: &UI_EVENT_OPERATIONS,
    ..Interface::new("UIEvent", &UI_EVENT_OBJECT)
};

field_getter!(get_view, UI_EVENT, VIEW);
field_getter!(get_detail, UI_EVENT, DETAIL);
field_getter!(get_which, UI_EVENT, WHICH);

// FocusEvent

static FOCUS_EVENT_OBJECT: Builtin = interface_object("FocusEvent", 1, construct_focus_event);
static FOCUS_RELATED_TARGET_GETTER: Builtin = entry("get relatedTarget", 0, get_focus_related);
static FOCUS_EVENT_ATTRIBUTES: [Attribute; 1] = [Attribute::readonly(
    "relatedTarget",
    &FOCUS_RELATED_TARGET_GETTER,
)];

/// Die Schnittstelle `FocusEvent`.
pub(crate) static FOCUS_EVENT: Interface = Interface {
    parent: Some(&UI_EVENT),
    attributes: &FOCUS_EVENT_ATTRIBUTES,
    ..Interface::new("FocusEvent", &FOCUS_EVENT_OBJECT)
};

field_getter!(get_focus_related, FOCUS_EVENT, RELATED_TARGET);

// MouseEvent

static MOUSE_EVENT_OBJECT: Builtin = interface_object("MouseEvent", 1, construct_mouse_event);
static SCREEN_X_GETTER: Builtin = entry("get screenX", 0, get_screen_x);
static SCREEN_Y_GETTER: Builtin = entry("get screenY", 0, get_screen_y);
static CLIENT_X_GETTER: Builtin = entry("get clientX", 0, get_client_x);
static CLIENT_Y_GETTER: Builtin = entry("get clientY", 0, get_client_y);
static MOUSE_CTRL_GETTER: Builtin = entry("get ctrlKey", 0, get_mouse_ctrl);
static MOUSE_SHIFT_GETTER: Builtin = entry("get shiftKey", 0, get_mouse_shift);
static MOUSE_ALT_GETTER: Builtin = entry("get altKey", 0, get_mouse_alt);
static MOUSE_META_GETTER: Builtin = entry("get metaKey", 0, get_mouse_meta);
static BUTTON_GETTER: Builtin = entry("get button", 0, get_button);
static BUTTONS_GETTER: Builtin = entry("get buttons", 0, get_buttons);
static MOUSE_RELATED_TARGET_GETTER: Builtin = entry("get relatedTarget", 0, get_mouse_related);
static PAGE_X_GETTER: Builtin = entry("get pageX", 0, get_client_x);
static PAGE_Y_GETTER: Builtin = entry("get pageY", 0, get_client_y);
static X_GETTER: Builtin = entry("get x", 0, get_client_x);
static Y_GETTER: Builtin = entry("get y", 0, get_client_y);
static OFFSET_X_GETTER: Builtin = entry("get offsetX", 0, get_client_x);
static OFFSET_Y_GETTER: Builtin = entry("get offsetY", 0, get_client_y);
static MOUSE_EVENT_ATTRIBUTES: [Attribute; 17] = [
    Attribute::readonly("screenX", &SCREEN_X_GETTER),
    Attribute::readonly("screenY", &SCREEN_Y_GETTER),
    Attribute::readonly("clientX", &CLIENT_X_GETTER),
    Attribute::readonly("clientY", &CLIENT_Y_GETTER),
    Attribute::readonly("ctrlKey", &MOUSE_CTRL_GETTER),
    Attribute::readonly("shiftKey", &MOUSE_SHIFT_GETTER),
    Attribute::readonly("altKey", &MOUSE_ALT_GETTER),
    Attribute::readonly("metaKey", &MOUSE_META_GETTER),
    Attribute::readonly("button", &BUTTON_GETTER),
    Attribute::readonly("buttons", &BUTTONS_GETTER),
    Attribute::readonly("relatedTarget", &MOUSE_RELATED_TARGET_GETTER),
    Attribute::readonly("pageX", &PAGE_X_GETTER),
    Attribute::readonly("pageY", &PAGE_Y_GETTER),
    Attribute::readonly("x", &X_GETTER),
    Attribute::readonly("y", &Y_GETTER),
    Attribute::readonly("offsetX", &OFFSET_X_GETTER),
    Attribute::readonly("offsetY", &OFFSET_Y_GETTER),
];
static MOUSE_EVENT_OPERATIONS: [Builtin; 2] = [
    entry("getModifierState", 1, get_mouse_modifier_state),
    entry("initMouseEvent", 1, init_mouse_event),
];

/// Die Schnittstelle `MouseEvent`.
pub(crate) static MOUSE_EVENT: Interface = Interface {
    parent: Some(&UI_EVENT),
    attributes: &MOUSE_EVENT_ATTRIBUTES,
    operations: &MOUSE_EVENT_OPERATIONS,
    ..Interface::new("MouseEvent", &MOUSE_EVENT_OBJECT)
};

field_getter!(get_screen_x, MOUSE_EVENT, SCREEN_X);
field_getter!(get_screen_y, MOUSE_EVENT, SCREEN_Y);
field_getter!(get_client_x, MOUSE_EVENT, CLIENT_X);
field_getter!(get_client_y, MOUSE_EVENT, CLIENT_Y);
field_getter!(get_button, MOUSE_EVENT, BUTTON);
field_getter!(get_buttons, MOUSE_EVENT, BUTTONS);
field_getter!(get_mouse_related, MOUSE_EVENT, RELATED_TARGET);
modifier_getter!(get_mouse_ctrl, MOUSE_EVENT, CTRL);
modifier_getter!(get_mouse_shift, MOUSE_EVENT, SHIFT);
modifier_getter!(get_mouse_alt, MOUSE_EVENT, ALT);
modifier_getter!(get_mouse_meta, MOUSE_EVENT, META);

// WheelEvent

static WHEEL_EVENT_OBJECT: Builtin = interface_object("WheelEvent", 1, construct_wheel_event);
static DELTA_X_GETTER: Builtin = entry("get deltaX", 0, get_delta_x);
static DELTA_Y_GETTER: Builtin = entry("get deltaY", 0, get_delta_y);
static DELTA_Z_GETTER: Builtin = entry("get deltaZ", 0, get_delta_z);
static DELTA_MODE_GETTER: Builtin = entry("get deltaMode", 0, get_delta_mode);
static WHEEL_EVENT_ATTRIBUTES: [Attribute; 4] = [
    Attribute::readonly("deltaX", &DELTA_X_GETTER),
    Attribute::readonly("deltaY", &DELTA_Y_GETTER),
    Attribute::readonly("deltaZ", &DELTA_Z_GETTER),
    Attribute::readonly("deltaMode", &DELTA_MODE_GETTER),
];
static WHEEL_EVENT_CONSTANTS: [Constant; 3] = [
    Constant {
        name: "DOM_DELTA_PIXEL",
        value: 0.0,
    },
    Constant {
        name: "DOM_DELTA_LINE",
        value: 1.0,
    },
    Constant {
        name: "DOM_DELTA_PAGE",
        value: 2.0,
    },
];

/// Die Schnittstelle `WheelEvent`.
pub(crate) static WHEEL_EVENT: Interface = Interface {
    parent: Some(&MOUSE_EVENT),
    constants: &WHEEL_EVENT_CONSTANTS,
    attributes: &WHEEL_EVENT_ATTRIBUTES,
    ..Interface::new("WheelEvent", &WHEEL_EVENT_OBJECT)
};

field_getter!(get_delta_x, WHEEL_EVENT, DELTA_X);
field_getter!(get_delta_y, WHEEL_EVENT, DELTA_Y);
field_getter!(get_delta_z, WHEEL_EVENT, DELTA_Z);
field_getter!(get_delta_mode, WHEEL_EVENT, DELTA_MODE);

// KeyboardEvent

static KEYBOARD_EVENT_OBJECT: Builtin =
    interface_object("KeyboardEvent", 1, construct_keyboard_event);
static KEY_GETTER: Builtin = entry("get key", 0, get_key);
static CODE_GETTER: Builtin = entry("get code", 0, get_code);
static LOCATION_GETTER: Builtin = entry("get location", 0, get_location);
static KEY_CTRL_GETTER: Builtin = entry("get ctrlKey", 0, get_key_ctrl);
static KEY_SHIFT_GETTER: Builtin = entry("get shiftKey", 0, get_key_shift);
static KEY_ALT_GETTER: Builtin = entry("get altKey", 0, get_key_alt);
static KEY_META_GETTER: Builtin = entry("get metaKey", 0, get_key_meta);
static REPEAT_GETTER: Builtin = entry("get repeat", 0, get_repeat);
static IS_COMPOSING_GETTER: Builtin = entry("get isComposing", 0, get_is_composing);
static CHAR_CODE_GETTER: Builtin = entry("get charCode", 0, get_char_code);
static KEY_CODE_GETTER: Builtin = entry("get keyCode", 0, get_key_code);
static KEYBOARD_EVENT_ATTRIBUTES: [Attribute; 11] = [
    Attribute::readonly("key", &KEY_GETTER),
    Attribute::readonly("code", &CODE_GETTER),
    Attribute::readonly("location", &LOCATION_GETTER),
    Attribute::readonly("ctrlKey", &KEY_CTRL_GETTER),
    Attribute::readonly("shiftKey", &KEY_SHIFT_GETTER),
    Attribute::readonly("altKey", &KEY_ALT_GETTER),
    Attribute::readonly("metaKey", &KEY_META_GETTER),
    Attribute::readonly("repeat", &REPEAT_GETTER),
    Attribute::readonly("isComposing", &IS_COMPOSING_GETTER),
    Attribute::readonly("charCode", &CHAR_CODE_GETTER),
    Attribute::readonly("keyCode", &KEY_CODE_GETTER),
];
static KEYBOARD_EVENT_OPERATIONS: [Builtin; 2] = [
    entry("getModifierState", 1, get_key_modifier_state),
    entry("initKeyboardEvent", 1, init_keyboard_event),
];
static KEYBOARD_EVENT_CONSTANTS: [Constant; 4] = [
    Constant {
        name: "DOM_KEY_LOCATION_STANDARD",
        value: 0.0,
    },
    Constant {
        name: "DOM_KEY_LOCATION_LEFT",
        value: 1.0,
    },
    Constant {
        name: "DOM_KEY_LOCATION_RIGHT",
        value: 2.0,
    },
    Constant {
        name: "DOM_KEY_LOCATION_NUMPAD",
        value: 3.0,
    },
];

/// Die Schnittstelle `KeyboardEvent`.
pub(crate) static KEYBOARD_EVENT: Interface = Interface {
    parent: Some(&UI_EVENT),
    constants: &KEYBOARD_EVENT_CONSTANTS,
    attributes: &KEYBOARD_EVENT_ATTRIBUTES,
    operations: &KEYBOARD_EVENT_OPERATIONS,
    ..Interface::new("KeyboardEvent", &KEYBOARD_EVENT_OBJECT)
};

field_getter!(get_key, KEYBOARD_EVENT, KEY);
field_getter!(get_code, KEYBOARD_EVENT, CODE);
field_getter!(get_location, KEYBOARD_EVENT, LOCATION);
field_getter!(get_char_code, KEYBOARD_EVENT, CHAR_CODE);
field_getter!(get_key_code, KEYBOARD_EVENT, KEY_CODE);
modifier_getter!(get_key_ctrl, KEYBOARD_EVENT, CTRL);
modifier_getter!(get_key_shift, KEYBOARD_EVENT, SHIFT);
modifier_getter!(get_key_alt, KEYBOARD_EVENT, ALT);
modifier_getter!(get_key_meta, KEYBOARD_EVENT, META);
modifier_getter!(get_repeat, KEYBOARD_EVENT, REPEAT);
modifier_getter!(get_is_composing, KEYBOARD_EVENT, IS_COMPOSING);

// CompositionEvent und TextEvent

static COMPOSITION_EVENT_OBJECT: Builtin =
    interface_object("CompositionEvent", 1, construct_composition_event);
static COMPOSITION_DATA_GETTER: Builtin = entry("get data", 0, get_composition_data);
static COMPOSITION_EVENT_ATTRIBUTES: [Attribute; 1] =
    [Attribute::readonly("data", &COMPOSITION_DATA_GETTER)];
static COMPOSITION_EVENT_OPERATIONS: [Builtin; 1] =
    [entry("initCompositionEvent", 1, init_composition_event)];

/// Die Schnittstelle `CompositionEvent`.
pub(crate) static COMPOSITION_EVENT: Interface = Interface {
    parent: Some(&UI_EVENT),
    attributes: &COMPOSITION_EVENT_ATTRIBUTES,
    operations: &COMPOSITION_EVENT_OPERATIONS,
    ..Interface::new("CompositionEvent", &COMPOSITION_EVENT_OBJECT)
};

field_getter!(get_composition_data, COMPOSITION_EVENT, DATA);

static TEXT_EVENT_OBJECT: Builtin = interface_object("TextEvent", 0, illegal_constructor);
static TEXT_DATA_GETTER: Builtin = entry("get data", 0, get_text_data);
static TEXT_EVENT_ATTRIBUTES: [Attribute; 1] = [Attribute::readonly("data", &TEXT_DATA_GETTER)];
static TEXT_EVENT_OPERATIONS: [Builtin; 1] = [entry("initTextEvent", 1, init_text_event)];

/// Die Schnittstelle `TextEvent`.
pub(crate) static TEXT_EVENT: Interface = Interface {
    parent: Some(&UI_EVENT),
    attributes: &TEXT_EVENT_ATTRIBUTES,
    operations: &TEXT_EVENT_OPERATIONS,
    ..Interface::new("TextEvent", &TEXT_EVENT_OBJECT)
};

field_getter!(get_text_data, TEXT_EVENT, DATA);

// HashChangeEvent und BeforeUnloadEvent

static HASH_CHANGE_EVENT_OBJECT: Builtin =
    interface_object("HashChangeEvent", 1, construct_hash_change_event);
static OLD_URL_GETTER: Builtin = entry("get oldURL", 0, get_old_url);
static NEW_URL_GETTER: Builtin = entry("get newURL", 0, get_new_url);
static HASH_CHANGE_EVENT_ATTRIBUTES: [Attribute; 2] = [
    Attribute::readonly("oldURL", &OLD_URL_GETTER),
    Attribute::readonly("newURL", &NEW_URL_GETTER),
];

/// Die Schnittstelle `HashChangeEvent`.
pub(crate) static HASH_CHANGE_EVENT: Interface = Interface {
    parent: Some(&EVENT),
    attributes: &HASH_CHANGE_EVENT_ATTRIBUTES,
    ..Interface::new("HashChangeEvent", &HASH_CHANGE_EVENT_OBJECT)
};

field_getter!(get_old_url, HASH_CHANGE_EVENT, OLD_URL);
field_getter!(get_new_url, HASH_CHANGE_EVENT, NEW_URL);

static BEFORE_UNLOAD_EVENT_OBJECT: Builtin =
    interface_object("BeforeUnloadEvent", 0, illegal_constructor);
static RETURN_VALUE_GETTER: Builtin = entry("get returnValue", 0, get_return_value);
static RETURN_VALUE_SETTER: Builtin = entry("set returnValue", 1, set_return_value);
static BEFORE_UNLOAD_EVENT_ATTRIBUTES: [Attribute; 1] = [Attribute::writable(
    "returnValue",
    &RETURN_VALUE_GETTER,
    &RETURN_VALUE_SETTER,
)];

/// Die Schnittstelle `BeforeUnloadEvent`.
pub(crate) static BEFORE_UNLOAD_EVENT: Interface = Interface {
    parent: Some(&EVENT),
    attributes: &BEFORE_UNLOAD_EVENT_ATTRIBUTES,
    ..Interface::new("BeforeUnloadEvent", &BEFORE_UNLOAD_EVENT_OBJECT)
};

field_getter!(get_return_value, BEFORE_UNLOAD_EVENT, RETURN_VALUE);

fn set_return_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let record = event::this_record(agent, scope, call, &BEFORE_UNLOAD_EVENT)?;
    require_arguments(agent, call, 1)?;
    let value = call.argument(agent, scope, 0);
    let value = idl::to_dom_string(agent, scope, value)?;
    cell_set(agent, record, RETURN_VALUE, value);
    Ok(idl::undefined(agent, scope))
}

/// Ein `BeforeUnloadEvent` des Browsers (`beforeunload`, steigt nicht
/// auf, abbrechbar) mit leerem `returnValue`, schon initialisiert
/// (*checking if unloading is canceled*, Schritt 3.4.2).
pub(crate) fn create_before_unload<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    realm: RealmId,
) -> Completion<(Local<'s>, Local<'s>)> {
    let (event, record) = event::create_event(
        agent,
        scope,
        realm,
        &BEFORE_UNLOAD_EVENT,
        "beforeunload",
        false,
        true,
    )?;
    let empty = string_value(agent, scope, &[])?;
    cell_set(agent, record, RETURN_VALUE, empty);
    Ok((event, record))
}

/// Liest `returnValue` eines `BeforeUnloadEvent` als Codeeinheiten.
pub(crate) fn before_unload_return_value(
    agent: &Agent,
    scope: &Scope,
    record: Local<'_>,
) -> Vec<u16> {
    idl::string_units(agent, cell_get(agent, scope, record, RETURN_VALUE))
}

/// Setzt `returnValue` eines `BeforeUnloadEvent`.
pub(crate) fn set_before_unload_return_value(agent: &Agent, record: Local<'_>, value: Local<'_>) {
    cell_set(agent, record, RETURN_VALUE, value);
}

// PageTransitionEvent

static PAGE_TRANSITION_EVENT_OBJECT: Builtin =
    interface_object("PageTransitionEvent", 1, construct_page_transition_event);
static PERSISTED_GETTER: Builtin = entry("get persisted", 0, get_persisted);
static PAGE_TRANSITION_EVENT_ATTRIBUTES: [Attribute; 1] =
    [Attribute::readonly("persisted", &PERSISTED_GETTER)];

/// Die Schnittstelle `PageTransitionEvent` (HTML, Abschnitt 7.4.6.2).
pub(crate) static PAGE_TRANSITION_EVENT: Interface = Interface {
    parent: Some(&EVENT),
    attributes: &PAGE_TRANSITION_EVENT_ATTRIBUTES,
    ..Interface::new("PageTransitionEvent", &PAGE_TRANSITION_EVENT_OBJECT)
};

field_getter!(get_persisted, PAGE_TRANSITION_EVENT, PERSISTED);

fn construct_page_transition_event<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (event_type, init, flags) = constructor_start(agent, scope, call)?;
    let persisted = match member(agent, scope, init, "persisted")? {
        Some(value) => idl::to_boolean(agent, value),
        None => false,
    };
    let (event, record) = event::construct(
        agent,
        scope,
        call,
        &PAGE_TRANSITION_EVENT,
        event_type,
        flags,
    )?;
    let persisted = boolean(agent, scope, persisted);
    cell_set(agent, record, PERSISTED, persisted);
    Ok(event)
}

/// Ein `PageTransitionEvent` des Browsers (steigt auf, abbrechbar, wie
/// *fire a page transition event* in HTML, Abschnitt 7.4.6.2), schon
/// initialisiert.
pub(crate) fn create_page_transition<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    realm: RealmId,
    event_type: &str,
    persisted: bool,
) -> Completion<(Local<'s>, Local<'s>)> {
    let (event, record) = event::create_event(
        agent,
        scope,
        realm,
        &PAGE_TRANSITION_EVENT,
        event_type,
        true,
        true,
    )?;
    let persisted = boolean(agent, scope, persisted);
    cell_set(agent, record, PERSISTED, persisted);
    Ok((event, record))
}

// SubmitEvent

static SUBMIT_EVENT_OBJECT: Builtin = interface_object("SubmitEvent", 1, construct_submit_event);
static SUBMITTER_GETTER: Builtin = entry("get submitter", 0, get_submitter);
static SUBMIT_EVENT_ATTRIBUTES: [Attribute; 1] =
    [Attribute::readonly("submitter", &SUBMITTER_GETTER)];

/// Die Schnittstelle `SubmitEvent` (HTML, Abschnitt 4.10.21.4).
pub(crate) static SUBMIT_EVENT: Interface = Interface {
    parent: Some(&EVENT),
    attributes: &SUBMIT_EVENT_ATTRIBUTES,
    ..Interface::new("SubmitEvent", &SUBMIT_EVENT_OBJECT)
};

field_getter!(get_submitter, SUBMIT_EVENT, SUBMITTER);

fn construct_submit_event<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (event_type, init, flags) = constructor_start(agent, scope, call)?;
    let submitter = match member(agent, scope, init, "submitter")? {
        Some(value) if !idl::is_nullish(agent, value) => {
            if !implements(agent, value, &HTML_ELEMENT) {
                return Err(throw_type_error(agent));
            }
            value
        }
        _ => null(agent, scope),
    };
    let (event, record) = event::construct(agent, scope, call, &SUBMIT_EVENT, event_type, flags)?;
    cell_set(agent, record, SUBMITTER, submitter);
    Ok(event)
}

/// Ein `SubmitEvent` des Browsers (`submit`, steigt auf, abbrechbar) mit
/// `submitter`, schon initialisiert (*submit*, Schritt 6.5).
pub(crate) fn create_submit_event<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    realm: RealmId,
    submitter: Local<'_>,
) -> Completion<(Local<'s>, Local<'s>)> {
    let (event, record) =
        event::create_event(agent, scope, realm, &SUBMIT_EVENT, "submit", true, true)?;
    cell_set(agent, record, SUBMITTER, submitter);
    Ok((event, record))
}

// createEvent

/// Die Tabelle von `createEvent` (DOM, Abschnitt 4.5): Name in ASCII-
/// Kleinbuchstaben und Schnittstelle. Es fehlen die, die es hier noch
/// nicht gibt (`DeviceMotionEvent`, `DeviceOrientationEvent`,
/// `DragEvent`, `StorageEvent`, `TouchEvent`); für sie wirft
/// `createEvent` wie für unbekannte Namen.
const CREATE_EVENT: [(&str, &Interface); 16] = [
    ("beforeunloadevent", &BEFORE_UNLOAD_EVENT),
    ("compositionevent", &COMPOSITION_EVENT),
    ("customevent", &CUSTOM_EVENT),
    ("event", &EVENT),
    ("events", &EVENT),
    ("focusevent", &FOCUS_EVENT),
    ("hashchangeevent", &HASH_CHANGE_EVENT),
    ("htmlevents", &EVENT),
    ("keyboardevent", &KEYBOARD_EVENT),
    ("messageevent", &MESSAGE_EVENT),
    ("mouseevent", &MOUSE_EVENT),
    ("mouseevents", &MOUSE_EVENT),
    ("svgevents", &EVENT),
    ("textevent", &TEXT_EVENT),
    ("uievent", &UI_EVENT),
    ("uievents", &UI_EVENT),
];

/// Die Schnittstelle zu `name` aus `createEvent`, ohne Rücksicht auf
/// ASCII-Groß- und Kleinschreibung.
pub(crate) fn create_event_interface(name: &[u16]) -> Option<&'static Interface> {
    CREATE_EVENT.iter().find_map(|&(candidate, interface)| {
        let same = candidate.len() == name.len()
            && candidate
                .encode_utf16()
                .zip(name)
                .all(|(expected, &unit)| expected == ascii_lowercase(unit));
        same.then_some(interface)
    })
}

fn ascii_lowercase(unit: u16) -> u16 {
    if (0x41..=0x5A).contains(&unit) {
        unit + 0x20
    } else {
        unit
    }
}

/// *create an event* (DOM, Abschnitt 2.5) für `createEvent`: ein Objekt
/// von `interface` mit `type` "" und den Vorgaben seiner Felder, nicht
/// initialisiert.
pub(crate) fn create_blank_event<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    realm: RealmId,
    interface: &'static Interface,
) -> Completion<Local<'s>> {
    let empty = string_value(agent, scope, &[])?;
    let record = event::new_record(agent, scope, empty)?;
    defaults(agent, scope, record, interface)?;
    create_platform_object(agent, scope, realm, interface, &[record])
}

/// Setzt die Felder von `interface` auf ihre Vorgaben.
fn defaults(
    agent: &mut Agent,
    scope: &Scope,
    record: Local<'_>,
    interface: &'static Interface,
) -> Completion<()> {
    let null = null(agent, scope);
    let zero = number(agent, scope, 0.0);
    let empty = string_value(agent, scope, &[])?;
    if interface.inherits(&CUSTOM_EVENT) {
        cell_set(agent, record, CUSTOM_DETAIL, null);
    }
    if interface.inherits(&HASH_CHANGE_EVENT) {
        cell_set(agent, record, OLD_URL, empty);
        cell_set(agent, record, NEW_URL, empty);
    }
    if interface.inherits(&BEFORE_UNLOAD_EVENT) {
        cell_set(agent, record, RETURN_VALUE, empty);
    }
    if interface.inherits(&UI_EVENT) {
        cell_set(agent, record, VIEW, null);
        cell_set(agent, record, DETAIL, zero);
        cell_set(agent, record, WHICH, zero);
    }
    if interface.inherits(&FOCUS_EVENT) {
        cell_set(agent, record, RELATED_TARGET, null);
    }
    if interface.inherits(&MOUSE_EVENT) {
        cell_set(agent, record, RELATED_TARGET, null);
        for field in [SCREEN_X, SCREEN_Y, CLIENT_X, CLIENT_Y, BUTTON, BUTTONS] {
            cell_set(agent, record, field, zero);
        }
        cell_set_int(agent, record, MODIFIER_BITS, 0);
    }
    if interface.inherits(&WHEEL_EVENT) {
        for field in [DELTA_X, DELTA_Y, DELTA_Z, DELTA_MODE] {
            cell_set(agent, record, field, zero);
        }
    }
    if interface.inherits(&KEYBOARD_EVENT) {
        cell_set(agent, record, KEY, empty);
        cell_set(agent, record, CODE, empty);
        for field in [LOCATION, CHAR_CODE, KEY_CODE] {
            cell_set(agent, record, field, zero);
        }
        cell_set_int(agent, record, MODIFIER_BITS, 0);
    }
    if interface.inherits(&COMPOSITION_EVENT) || interface.inherits(&TEXT_EVENT) {
        cell_set(agent, record, DATA, empty);
    }
    if interface.inherits(&MESSAGE_EVENT) {
        messaging::defaults(agent, scope, record)?;
    }
    Ok(())
}

// Umwandlungen

/// Ein Wert vom Typ `Window?`: *null* oder das globale Objekt eines
/// Fensters; alles andere ist ein TypeError.
fn to_window<'s>(agent: &mut Agent, scope: &'s Scope, value: Local<'s>) -> Completion<Local<'s>> {
    if idl::is_nullish(agent, value) {
        return Ok(null(agent, scope));
    }
    if implements(agent, value, &WINDOW) {
        return Ok(value);
    }
    Err(throw_type_error(agent))
}

/// Ein Wert vom Typ `EventTarget?`.
fn to_event_target<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    value: Local<'s>,
) -> Completion<Local<'s>> {
    if idl::is_nullish(agent, value) {
        return Ok(null(agent, scope));
    }
    if implements(agent, value, &EVENT_TARGET) {
        return Ok(value);
    }
    Err(throw_type_error(agent))
}

/// Ein Mitglied eines Wörterbuchs, wenn es da ist.
fn member<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    init: Local<'_>,
    name: &str,
) -> Completion<Option<Local<'s>>> {
    idl::dictionary_member(agent, scope, init, name)
}

/// Ein Mitglied vom Typ `long` oder einer anderen ganzen Zahl als Zahl,
/// 0 ohne Mitglied.
fn integer_member<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    init: Local<'_>,
    name: &str,
    convert: fn(&mut Agent, &Scope, Local<'_>) -> Completion<f64>,
) -> Completion<Local<'s>> {
    let value = match member(agent, scope, init, name)? {
        Some(value) => convert(agent, scope, value)?,
        None => 0.0,
    };
    Ok(number(agent, scope, value))
}

fn long(agent: &mut Agent, scope: &Scope, value: Local<'_>) -> Completion<f64> {
    Ok(f64::from(idl::to_long(agent, scope, value, Integer::Wrap)?))
}

fn unsigned_long(agent: &mut Agent, scope: &Scope, value: Local<'_>) -> Completion<f64> {
    Ok(f64::from(idl::to_unsigned_long(
        agent,
        scope,
        value,
        Integer::Wrap,
    )?))
}

fn short(agent: &mut Agent, scope: &Scope, value: Local<'_>) -> Completion<f64> {
    Ok(f64::from(idl::to_short(
        agent,
        scope,
        value,
        Integer::Wrap,
    )?))
}

fn unsigned_short(agent: &mut Agent, scope: &Scope, value: Local<'_>) -> Completion<f64> {
    Ok(f64::from(idl::to_unsigned_short(
        agent,
        scope,
        value,
        Integer::Wrap,
    )?))
}

fn double(agent: &mut Agent, scope: &Scope, value: Local<'_>) -> Completion<f64> {
    idl::to_double(agent, scope, value)
}

/// Ein Mitglied vom Typ `DOMString`, "" ohne Mitglied.
fn string_member<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    init: Local<'_>,
    name: &str,
) -> Completion<Local<'s>> {
    match member(agent, scope, init, name)? {
        Some(value) => idl::to_dom_string(agent, scope, value),
        None => string_value(agent, scope, &[]),
    }
}

/// Ein Mitglied vom Typ `USVString`, "" ohne Mitglied.
fn usv_string_member<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    init: Local<'_>,
    name: &str,
) -> Completion<Local<'s>> {
    match member(agent, scope, init, name)? {
        Some(value) => idl::to_usv_string(agent, scope, value),
        None => string_value(agent, scope, &[]),
    }
}

/// Ein Mitglied vom Typ `boolean` als Bit.
fn bit_member(
    agent: &mut Agent,
    scope: &Scope,
    init: Local<'_>,
    name: &str,
    bit: i32,
) -> Completion<i32> {
    Ok(match member(agent, scope, init, name)? {
        Some(value) if idl::to_boolean(agent, value) => bit,
        _ => 0,
    })
}

/// Die Mitglieder von `UIEventInit` in lexikographischer Reihenfolge.
fn ui_event_init<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    init: Local<'_>,
) -> Completion<[Local<'s>; 3]> {
    let detail = integer_member(agent, scope, init, "detail", long)?;
    let view = match member(agent, scope, init, "view")? {
        Some(value) => to_window(agent, scope, value)?,
        None => null(agent, scope),
    };
    let which = integer_member(agent, scope, init, "which", unsigned_long)?;
    Ok([view, detail, which])
}

fn set_ui_fields(agent: &Agent, record: Local<'_>, [view, detail, which]: [Local<'_>; 3]) {
    cell_set(agent, record, VIEW, view);
    cell_set(agent, record, DETAIL, detail);
    cell_set(agent, record, WHICH, which);
}

/// Die Mitglieder von `EventModifierInit` als Bits.
fn modifier_init(agent: &mut Agent, scope: &Scope, init: Local<'_>) -> Completion<i32> {
    let mut bits = 0;
    for (name, _, bit) in MODIFIERS {
        bits |= bit_member(agent, scope, init, name, bit)?;
    }
    Ok(bits)
}

/// Ein Mitglied vom Typ `EventTarget?`.
fn related_target_member<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    init: Local<'_>,
) -> Completion<Local<'s>> {
    match member(agent, scope, init, "relatedTarget")? {
        Some(value) => to_event_target(agent, scope, value),
        None => Ok(null(agent, scope)),
    }
}

/// Der Anfang jedes Konstruktors: `type` und `EventInit`.
fn constructor_start<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<(Local<'s>, Local<'s>, i32)> {
    mb_js::platform::require_new_target(agent, call)?;
    require_arguments(agent, call, 1)?;
    let event_type = call.argument(agent, scope, 0);
    let event_type = idl::to_dom_string(agent, scope, event_type)?;
    let init = call.argument(agent, scope, 1);
    let flags = event::event_init(agent, scope, init)?;
    Ok((event_type, init, flags))
}

// Konstruktoren

fn construct_custom_event<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (event_type, init, flags) = constructor_start(agent, scope, call)?;
    let detail = member(agent, scope, init, "detail")?.unwrap_or_else(|| null(agent, scope));
    let (event, record) = event::construct(agent, scope, call, &CUSTOM_EVENT, event_type, flags)?;
    cell_set(agent, record, CUSTOM_DETAIL, detail);
    Ok(event)
}

fn construct_ui_event<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (event_type, init, flags) = constructor_start(agent, scope, call)?;
    let ui = ui_event_init(agent, scope, init)?;
    let (event, record) = event::construct(agent, scope, call, &UI_EVENT, event_type, flags)?;
    set_ui_fields(agent, record, ui);
    Ok(event)
}

fn construct_focus_event<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (event_type, init, flags) = constructor_start(agent, scope, call)?;
    let ui = ui_event_init(agent, scope, init)?;
    let related = related_target_member(agent, scope, init)?;
    let (event, record) = event::construct(agent, scope, call, &FOCUS_EVENT, event_type, flags)?;
    set_ui_fields(agent, record, ui);
    cell_set(agent, record, RELATED_TARGET, related);
    Ok(event)
}

/// Die Felder aus `MouseEventInit` ohne die von `UIEventInit`.
struct MouseFields<'s> {
    modifiers: i32,
    button: Local<'s>,
    buttons: Local<'s>,
    client_x: Local<'s>,
    client_y: Local<'s>,
    related: Local<'s>,
    screen_x: Local<'s>,
    screen_y: Local<'s>,
}

fn mouse_event_init<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    init: Local<'_>,
) -> Completion<MouseFields<'s>> {
    let modifiers = modifier_init(agent, scope, init)?;
    let button = integer_member(agent, scope, init, "button", short)?;
    let buttons = integer_member(agent, scope, init, "buttons", unsigned_short)?;
    let client_x = integer_member(agent, scope, init, "clientX", double)?;
    let client_y = integer_member(agent, scope, init, "clientY", double)?;
    let related = related_target_member(agent, scope, init)?;
    let screen_x = integer_member(agent, scope, init, "screenX", double)?;
    let screen_y = integer_member(agent, scope, init, "screenY", double)?;
    Ok(MouseFields {
        modifiers,
        button,
        buttons,
        client_x,
        client_y,
        related,
        screen_x,
        screen_y,
    })
}

fn set_mouse_fields(agent: &Agent, record: Local<'_>, fields: &MouseFields<'_>) {
    cell_set_int(agent, record, MODIFIER_BITS, fields.modifiers);
    cell_set(agent, record, BUTTON, fields.button);
    cell_set(agent, record, BUTTONS, fields.buttons);
    cell_set(agent, record, CLIENT_X, fields.client_x);
    cell_set(agent, record, CLIENT_Y, fields.client_y);
    cell_set(agent, record, RELATED_TARGET, fields.related);
    cell_set(agent, record, SCREEN_X, fields.screen_x);
    cell_set(agent, record, SCREEN_Y, fields.screen_y);
}

fn construct_mouse_event<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (event_type, init, flags) = constructor_start(agent, scope, call)?;
    let ui = ui_event_init(agent, scope, init)?;
    let mouse = mouse_event_init(agent, scope, init)?;
    let (event, record) = event::construct(agent, scope, call, &MOUSE_EVENT, event_type, flags)?;
    set_ui_fields(agent, record, ui);
    set_mouse_fields(agent, record, &mouse);
    Ok(event)
}

fn construct_wheel_event<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (event_type, init, flags) = constructor_start(agent, scope, call)?;
    let ui = ui_event_init(agent, scope, init)?;
    let mouse = mouse_event_init(agent, scope, init)?;
    let delta_mode = integer_member(agent, scope, init, "deltaMode", unsigned_long)?;
    let delta_x = integer_member(agent, scope, init, "deltaX", double)?;
    let delta_y = integer_member(agent, scope, init, "deltaY", double)?;
    let delta_z = integer_member(agent, scope, init, "deltaZ", double)?;
    let (event, record) = event::construct(agent, scope, call, &WHEEL_EVENT, event_type, flags)?;
    set_ui_fields(agent, record, ui);
    set_mouse_fields(agent, record, &mouse);
    cell_set(agent, record, DELTA_MODE, delta_mode);
    cell_set(agent, record, DELTA_X, delta_x);
    cell_set(agent, record, DELTA_Y, delta_y);
    cell_set(agent, record, DELTA_Z, delta_z);
    Ok(event)
}

fn construct_keyboard_event<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (event_type, init, flags) = constructor_start(agent, scope, call)?;
    let ui = ui_event_init(agent, scope, init)?;
    let mut modifiers = modifier_init(agent, scope, init)?;
    let char_code = integer_member(agent, scope, init, "charCode", unsigned_long)?;
    let code = string_member(agent, scope, init, "code")?;
    modifiers |= bit_member(agent, scope, init, "isComposing", IS_COMPOSING)?;
    let key = string_member(agent, scope, init, "key")?;
    let key_code = integer_member(agent, scope, init, "keyCode", unsigned_long)?;
    let location = integer_member(agent, scope, init, "location", unsigned_long)?;
    modifiers |= bit_member(agent, scope, init, "repeat", REPEAT)?;
    let (event, record) = event::construct(agent, scope, call, &KEYBOARD_EVENT, event_type, flags)?;
    set_ui_fields(agent, record, ui);
    cell_set_int(agent, record, MODIFIER_BITS, modifiers);
    cell_set(agent, record, CHAR_CODE, char_code);
    cell_set(agent, record, CODE, code);
    cell_set(agent, record, KEY, key);
    cell_set(agent, record, KEY_CODE, key_code);
    cell_set(agent, record, LOCATION, location);
    Ok(event)
}

fn construct_composition_event<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (event_type, init, flags) = constructor_start(agent, scope, call)?;
    let ui = ui_event_init(agent, scope, init)?;
    let data = string_member(agent, scope, init, "data")?;
    let (event, record) =
        event::construct(agent, scope, call, &COMPOSITION_EVENT, event_type, flags)?;
    set_ui_fields(agent, record, ui);
    cell_set(agent, record, DATA, data);
    Ok(event)
}

fn construct_hash_change_event<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (event_type, init, flags) = constructor_start(agent, scope, call)?;
    let new_url = usv_string_member(agent, scope, init, "newURL")?;
    let old_url = usv_string_member(agent, scope, init, "oldURL")?;
    let (event, record) =
        event::construct(agent, scope, call, &HASH_CHANGE_EVENT, event_type, flags)?;
    cell_set(agent, record, NEW_URL, new_url);
    cell_set(agent, record, OLD_URL, old_url);
    Ok(event)
}

/// Ein `HashChangeEvent` des Browsers mit `oldURL` und `newURL`, schon
/// initialisiert, für *update document for history step application*.
pub(crate) fn create_hash_change<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    realm: RealmId,
    old_url: &str,
    new_url: &str,
) -> Completion<(Local<'s>, Local<'s>)> {
    let (event, record) = event::create_event(
        agent,
        scope,
        realm,
        &HASH_CHANGE_EVENT,
        "hashchange",
        false,
        false,
    )?;
    let old_url = str_value(agent, scope, old_url)?;
    let new_url = str_value(agent, scope, new_url)?;
    cell_set(agent, record, OLD_URL, old_url);
    cell_set(agent, record, NEW_URL, new_url);
    Ok((event, record))
}

/// Ein `MouseEvent` des Browsers ohne Koordinaten und Tasten, schon
/// initialisiert, mit `view` als `view` (*fire a synthetic pointer
/// event*).
pub(crate) fn create_mouse_event<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    realm: RealmId,
    event_type: &str,
    view: Local<'_>,
) -> Completion<(Local<'s>, Local<'s>)> {
    let (event, record) =
        event::create_event(agent, scope, realm, &MOUSE_EVENT, event_type, true, true)?;
    defaults(agent, scope, record, &MOUSE_EVENT)?;
    cell_set(agent, record, VIEW, view);
    let detail = number(agent, scope, 1.0);
    cell_set(agent, record, DETAIL, detail);
    Ok((event, record))
}

/// Ein `FocusEvent` des Browsers (*fire a focus event*): `focus` und
/// `blur` steigen nicht auf, `focusin` und `focusout` schon; keins lässt
/// sich abbrechen.
pub(crate) fn create_focus_event<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    realm: RealmId,
    event_type: &str,
    bubbles: bool,
    view: Local<'_>,
    related: Local<'_>,
) -> Completion<(Local<'s>, Local<'s>)> {
    let (event, record) = event::create_event(
        agent,
        scope,
        realm,
        &FOCUS_EVENT,
        event_type,
        bubbles,
        false,
    )?;
    defaults(agent, scope, record, &FOCUS_EVENT)?;
    cell_set(agent, record, VIEW, view);
    cell_set(agent, record, RELATED_TARGET, related);
    Ok((event, record))
}

// getModifierState

fn modifier_state<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    interface: &'static Interface,
) -> Completion<Local<'s>> {
    let record = event::this_record(agent, scope, call, interface)?;
    require_arguments(agent, call, 1)?;
    let key = call.argument(agent, scope, 0);
    let key = idl::to_dom_string(agent, scope, key)?;
    let key = idl::string_units_charged(agent, key)?;
    let bits = cell_int(agent, record, MODIFIER_BITS);
    let state = MODIFIERS
        .iter()
        .any(|&(_, name, bit)| bits & bit != 0 && name.encode_utf16().eq(key.iter().copied()));
    Ok(boolean(agent, scope, state))
}

fn get_mouse_modifier_state<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    modifier_state(agent, scope, call, &MOUSE_EVENT)
}

fn get_key_modifier_state<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    modifier_state(agent, scope, call, &KEYBOARD_EVENT)
}

// init…Event

/// Ein optionales Argument vom Typ `boolean`.
fn boolean_argument(agent: &Agent, call: &BuiltinCall<'_, '_>, index: usize) -> bool {
    optional_boolean(agent, call, index)
}

/// Ein optionales Argument, umgewandelt mit `convert`, sonst 0.
fn integer_argument<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    index: usize,
    convert: fn(&mut Agent, &Scope, Local<'_>) -> Completion<f64>,
) -> Completion<Local<'s>> {
    let value = match call.arguments.get(index) {
        Some(&value) if !agent.heap().get(value).is_undefined() => convert(agent, scope, value)?,
        _ => 0.0,
    };
    Ok(number(agent, scope, value))
}

/// Ein optionales Argument vom Typ `Window?` oder `EventTarget?`.
fn nullable_argument<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    index: usize,
    convert: fn(&mut Agent, &'s Scope, Local<'s>) -> Completion<Local<'s>>,
) -> Completion<Local<'s>> {
    let value = call.argument(agent, scope, index);
    convert(agent, scope, value)
}

/// Ein optionales Argument vom Typ `DOMString` mit der Vorgabe `default`.
fn string_argument<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    index: usize,
    default: &str,
) -> Completion<Local<'s>> {
    match call.arguments.get(index) {
        Some(&value) if !agent.heap().get(value).is_undefined() => {
            idl::to_dom_string(agent, scope, value)
        }
        _ => str_value(agent, scope, default),
    }
}

/// Die ersten drei Argumente jedes `init…Event`.
fn init_start<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    interface: &'static Interface,
) -> Completion<(Local<'s>, Local<'s>, bool, bool)> {
    let record = event::this_record(agent, scope, call, interface)?;
    require_arguments(agent, call, 1)?;
    let event_type = call.argument(agent, scope, 0);
    let event_type = idl::to_dom_string(agent, scope, event_type)?;
    let bubbles = boolean_argument(agent, call, 1);
    let cancelable = boolean_argument(agent, call, 2);
    Ok((record, event_type, bubbles, cancelable))
}

fn init_custom_event<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (record, event_type, bubbles, cancelable) = init_start(agent, scope, call, &CUSTOM_EVENT)?;
    let detail = match call.arguments.get(3) {
        Some(&value) if !agent.heap().get(value).is_undefined() => value,
        _ => null(agent, scope),
    };
    if event::initialize(agent, scope, record, event_type, bubbles, cancelable) {
        cell_set(agent, record, CUSTOM_DETAIL, detail);
    }
    Ok(idl::undefined(agent, scope))
}

fn init_ui_event<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (record, event_type, bubbles, cancelable) = init_start(agent, scope, call, &UI_EVENT)?;
    let view = nullable_argument(agent, scope, call, 3, to_window)?;
    let detail = integer_argument(agent, scope, call, 4, long)?;
    if event::initialize(agent, scope, record, event_type, bubbles, cancelable) {
        cell_set(agent, record, VIEW, view);
        cell_set(agent, record, DETAIL, detail);
    }
    Ok(idl::undefined(agent, scope))
}

fn init_mouse_event<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (record, event_type, bubbles, cancelable) = init_start(agent, scope, call, &MOUSE_EVENT)?;
    let view = nullable_argument(agent, scope, call, 3, to_window)?;
    let detail = integer_argument(agent, scope, call, 4, long)?;
    let mut coordinates = Vec::with_capacity(4);
    for index in 5..9 {
        coordinates.push(integer_argument(agent, scope, call, index, long)?);
    }
    let mut modifiers = 0;
    for (index, bit) in [CTRL, ALT, SHIFT, META].into_iter().enumerate() {
        if boolean_argument(agent, call, 9 + index) {
            modifiers |= bit;
        }
    }
    let button = integer_argument(agent, scope, call, 13, short)?;
    let related = nullable_argument(agent, scope, call, 14, to_event_target)?;
    if event::initialize(agent, scope, record, event_type, bubbles, cancelable) {
        cell_set(agent, record, VIEW, view);
        cell_set(agent, record, DETAIL, detail);
        for (field, value) in [SCREEN_X, SCREEN_Y, CLIENT_X, CLIENT_Y]
            .into_iter()
            .zip(coordinates)
        {
            cell_set(agent, record, field, value);
        }
        // `initMouseEvent` lässt die übrigen Tasten aus `getModifierState`
        // und `buttons` wie sie sind.
        let kept = cell_int(agent, record, MODIFIER_BITS) & !(CTRL | ALT | SHIFT | META);
        cell_set_int(agent, record, MODIFIER_BITS, kept | modifiers);
        cell_set(agent, record, BUTTON, button);
        cell_set(agent, record, RELATED_TARGET, related);
    }
    Ok(idl::undefined(agent, scope))
}

fn init_keyboard_event<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (record, event_type, bubbles, cancelable) =
        init_start(agent, scope, call, &KEYBOARD_EVENT)?;
    let view = nullable_argument(agent, scope, call, 3, to_window)?;
    let key = string_argument(agent, scope, call, 4, "")?;
    let location = integer_argument(agent, scope, call, 5, unsigned_long)?;
    let mut modifiers = 0;
    for (index, bit) in [CTRL, ALT, SHIFT, META].into_iter().enumerate() {
        if boolean_argument(agent, call, 6 + index) {
            modifiers |= bit;
        }
    }
    if event::initialize(agent, scope, record, event_type, bubbles, cancelable) {
        cell_set(agent, record, VIEW, view);
        cell_set(agent, record, KEY, key);
        cell_set(agent, record, LOCATION, location);
        let kept = cell_int(agent, record, MODIFIER_BITS) & !(CTRL | ALT | SHIFT | META);
        cell_set_int(agent, record, MODIFIER_BITS, kept | modifiers);
    }
    Ok(idl::undefined(agent, scope))
}

fn init_composition_event<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    init_data_event(agent, scope, call, &COMPOSITION_EVENT, "")
}

fn init_text_event<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    init_data_event(agent, scope, call, &TEXT_EVENT, "undefined")
}

/// `initCompositionEvent` und `initTextEvent`: wie `initUIEvent`, dann
/// `data` statt `detail`.
fn init_data_event<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    interface: &'static Interface,
    default: &str,
) -> Completion<Local<'s>> {
    let (record, event_type, bubbles, cancelable) = init_start(agent, scope, call, interface)?;
    let view = nullable_argument(agent, scope, call, 3, to_window)?;
    let data = string_argument(agent, scope, call, 4, default)?;
    if event::initialize(agent, scope, record, event_type, bubbles, cancelable) {
        cell_set(agent, record, VIEW, view);
        cell_set(agent, record, DATA, data);
    }
    Ok(idl::undefined(agent, scope))
}
