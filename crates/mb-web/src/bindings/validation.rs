//! Die Prüfung von Formularen (HTML, Abschnitt 4.10.20.3 „The constraint
//! validation API“): `ValidityState` und die Mitglieder an `button`,
//! `fieldset`, `input`, `object`, `output`, `select` und `textarea`, dazu
//! `checkValidity()` und `reportValidity()` an `form`:
//!
//! ```webidl
//! [Exposed=Window]
//! interface ValidityState {
//!   readonly attribute boolean valueMissing;
//!   readonly attribute boolean typeMismatch;
//!   readonly attribute boolean patternMismatch;
//!   readonly attribute boolean tooLong;
//!   readonly attribute boolean tooShort;
//!   readonly attribute boolean rangeUnderflow;
//!   readonly attribute boolean rangeOverflow;
//!   readonly attribute boolean stepMismatch;
//!   readonly attribute boolean badInput;
//!   readonly attribute boolean customError;
//!   readonly attribute boolean valid;
//! };
//! // an HTMLButtonElement, HTMLFieldSetElement, HTMLInputElement,
//! // HTMLObjectElement, HTMLOutputElement, HTMLSelectElement und
//! // HTMLTextAreaElement:
//!   readonly attribute boolean willValidate;
//!   readonly attribute ValidityState validity;
//!   readonly attribute DOMString validationMessage;
//!   boolean checkValidity();
//!   boolean reportValidity();
//!   undefined setCustomValidity(DOMString error);
//! // an HTMLFormElement:
//!   boolean checkValidity();
//!   boolean reportValidity();
//! ```
//!
//! Dieselben Schritte nutzt `ElementInternals` für formularzugeordnete
//! Custom Elements (`element_internals.rs`).
//!
//! Die Zustände rechnet mb-dom aus ([`mb_dom::validity`]). Ein
//! `ValidityState` gehört zu einem Element ([`associated`]) und liest bei
//! jedem Zugriff neu. `reportValidity()` zeigt keine Meldung, denn eine
//! Oberfläche für Formulare gibt es noch nicht; es feuert `invalid` wie
//! `checkValidity()`. Die Meldungen in `validationMessage` sind deutsch.

#![forbid(unsafe_code)]

use std::rc::Rc;

use mb_dom::NodeId;
use mb_dom::validity::Validity;
use mb_js::agent::{Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::heap::{Local, Scope};
use mb_js::platform::{Attribute, Interface, illegal_constructor};

use super::associated::{Associated, associated, this_associated};
use super::event_target::fire_event;
use super::html_element::{
    HTML_BUTTON_ELEMENT, HTML_FIELD_SET_ELEMENT, HTML_FORM_ELEMENT, HTML_INPUT_ELEMENT,
    HTML_OBJECT_ELEMENT, HTML_OUTPUT_ELEMENT, HTML_SELECT_ELEMENT, HTML_TEXT_AREA_ELEMENT,
};
use super::node::{charge_data_change, this_node, wrap};
use super::{
    boolean, dom_string_value, entry, interface_object, measure, require_arguments, spend_units,
    to_dom_string,
};
use crate::script::host::WindowHost;

// ValidityState

static VALIDITY_STATE_OBJECT: Builtin = interface_object("ValidityState", 0, illegal_constructor);

/// Die Attribute von `ValidityState` in der Reihenfolge der IDL, je mit
/// dem Zustand, den es zeigt; `valid` zeigt, dass keiner zutrifft.
macro_rules! flags {
    ($($name:literal => $getter:ident($flag:expr);)*) => {
        $(
            fn $getter<'s>(
                agent: &mut Agent,
                scope: &'s Scope,
                call: &BuiltinCall<'_, '_>,
            ) -> Completion<Local<'s>> {
                let validity = validity_of(agent, scope, call)?;
                let flag: Option<Validity> = $flag;
                let value = match flag {
                    Some(flag) => validity.contains(flag),
                    None => validity.is_valid(),
                };
                Ok(boolean(agent, scope, value))
            }
        )*
        static VALIDITY_ATTRIBUTES: [Attribute; [$($name),*].len()] = [$({
            static GETTER: Builtin = entry(concat!("get ", $name), 0, $getter);
            Attribute::readonly($name, &GETTER)
        }),*];
    };
}

flags! {
    "valueMissing" => get_value_missing(Some(Validity::VALUE_MISSING));
    "typeMismatch" => get_type_mismatch(Some(Validity::TYPE_MISMATCH));
    "patternMismatch" => get_pattern_mismatch(Some(Validity::PATTERN_MISMATCH));
    "tooLong" => get_too_long(Some(Validity::TOO_LONG));
    "tooShort" => get_too_short(Some(Validity::TOO_SHORT));
    "rangeUnderflow" => get_range_underflow(Some(Validity::RANGE_UNDERFLOW));
    "rangeOverflow" => get_range_overflow(Some(Validity::RANGE_OVERFLOW));
    "stepMismatch" => get_step_mismatch(Some(Validity::STEP_MISMATCH));
    "badInput" => get_bad_input(Some(Validity::BAD_INPUT));
    "customError" => get_custom_error(Some(Validity::CUSTOM_ERROR));
    "valid" => get_valid(None);
}

/// Die Schnittstelle `ValidityState`.
pub(crate) static VALIDITY_STATE: Interface = Interface {
    attributes: &VALIDITY_ATTRIBUTES,
    ..Interface::new("ValidityState", &VALIDITY_STATE_OBJECT)
};

/// Die Zustände des Elements hinter einem `ValidityState`.
fn validity_of(
    agent: &mut Agent,
    scope: &Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Validity> {
    let (host, _, element) = this_associated(agent, scope, call, &VALIDITY_STATE)?;
    element_validity(agent, &host, element)
}

fn element_validity(agent: &Agent, host: &WindowHost, element: NodeId) -> Completion<Validity> {
    let document = host.document.borrow();
    measure(agent, |work| document.validity(element, work))
}

// Die Mitglieder an den Elementen

fn get_will_validate<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    interface: &'static Interface,
) -> Completion<Local<'s>> {
    let (host, element) = this_node(agent, scope, call, interface)?;
    let candidate = will_validate(agent, &host, element)?;
    Ok(boolean(agent, scope, candidate))
}

/// Ob `element` geprüft wird (*candidate for constraint validation*).
pub(crate) fn will_validate(agent: &Agent, host: &WindowHost, element: NodeId) -> Completion<bool> {
    let document = host.document.borrow();
    measure(agent, |work| document.will_validate(element, work))
}

/// `validity`: immer derselbe `ValidityState` ([SameObject]).
fn get_validity<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    interface: &'static Interface,
) -> Completion<Local<'s>> {
    let (host, element) = this_node(agent, scope, call, interface)?;
    validity_state(agent, scope, &host, element)
}

/// Der `ValidityState` von `element`, für jedes Element immer derselbe;
/// auch für `validity` an `ElementInternals`.
pub(crate) fn validity_state<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    host: &Rc<WindowHost>,
    element: NodeId,
) -> Completion<Local<'s>> {
    associated(
        agent,
        scope,
        host,
        element,
        Associated::Validity,
        &VALIDITY_STATE,
        &[],
    )
}

/// `validationMessage`: leer, wenn das Element nicht geprüft wird oder
/// gültig ist; sonst die eigene Meldung aus `setCustomValidity()` oder
/// eine Meldung zum ersten Zustand, der zutrifft.
fn get_validation_message<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    interface: &'static Interface,
) -> Completion<Local<'s>> {
    let (host, element) = this_node(agent, scope, call, interface)?;
    if !will_validate(agent, &host, element)? {
        return dom_string_value(agent, scope, &mb_base::DomString::new());
    }
    let validity = element_validity(agent, &host, element)?;
    let custom = host.document.borrow().custom_validity(element).cloned();
    let message = match custom {
        Some(custom) => custom,
        None => mb_base::DomString::from(message(validity)),
    };
    dom_string_value(agent, scope, &message)
}

/// Die Meldung zu den Zuständen ohne eigene Meldung. Festgelegt von diesem
/// Browser.
fn message(validity: Validity) -> &'static str {
    const MESSAGES: [(Validity, &str); 9] = [
        (Validity::VALUE_MISSING, "Bitte füllen Sie dieses Feld aus."),
        (
            Validity::TYPE_MISMATCH,
            "Bitte geben Sie einen gültigen Wert ein.",
        ),
        (
            Validity::PATTERN_MISMATCH,
            "Bitte halten Sie sich an das verlangte Format.",
        ),
        (Validity::TOO_LONG, "Bitte kürzen Sie den Text."),
        (Validity::TOO_SHORT, "Bitte verlängern Sie den Text."),
        (Validity::RANGE_UNDERFLOW, "Der Wert ist zu klein."),
        (Validity::RANGE_OVERFLOW, "Der Wert ist zu groß."),
        (
            Validity::STEP_MISMATCH,
            "Der Wert passt nicht zur Schrittweite.",
        ),
        (
            Validity::BAD_INPUT,
            "Bitte geben Sie einen gültigen Wert ein.",
        ),
    ];
    MESSAGES
        .iter()
        .find(|(flag, _)| validity.contains(*flag))
        .map_or("", |(_, message)| message)
}

/// `checkValidity()` und `reportValidity()`; ohne Oberfläche gleich.
fn check_validity<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    interface: &'static Interface,
) -> Completion<Local<'s>> {
    let (host, element) = this_node(agent, scope, call, interface)?;
    let valid = check_element(agent, scope, &host, element)?;
    Ok(boolean(agent, scope, valid))
}

/// *check validity* eines Elements: Wird es geprüft und erfüllt seine
/// Einschränkungen nicht, feuert es `invalid` (absagbar, ohne Wirkung)
/// und schlägt fehl. Ohne Oberfläche auch *report validity*.
pub(crate) fn check_element(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    element: NodeId,
) -> Completion<bool> {
    let invalid = {
        let document = host.document.borrow();
        measure(agent, |work| document.is_invalid(element, work))?
    };
    if !invalid {
        return Ok(true);
    }
    let target = wrap(agent, scope, host, element)?;
    fire_event(agent, scope, host, target, "invalid", false, true, false)?;
    Ok(false)
}

/// `setCustomValidity(error)`: setzt die eigene Meldung.
fn set_custom_validity<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    interface: &'static Interface,
) -> Completion<Local<'s>> {
    let (host, element) = this_node(agent, scope, call, interface)?;
    require_arguments(agent, call, 1)?;
    let message = to_dom_string(agent, scope, call.arguments[0])?;
    spend_units(agent, message.len())?;
    let old = custom_validity_len(&host, element);
    host.document
        .borrow_mut()
        .set_custom_validity(element, message);
    charge_data_change(&host, old, custom_validity_len(&host, element))?;
    Ok(mb_js::platform::idl::undefined(agent, scope))
}

fn custom_validity_len(host: &WindowHost, element: NodeId) -> usize {
    host.document
        .borrow()
        .custom_validity(element)
        .map_or(0, mb_base::DomString::len)
}

/// Bindet die allgemeinen Mitglieder an die Schnittstellen und legt je
/// eine Tabelle der drei Attribute an.
macro_rules! members {
    ($($table:ident: $interface:ident {
        $will:ident, $validity:ident, $message:ident, $check:ident, $custom:ident
    })*) => {$(
        fn $will<'s>(agent: &mut Agent, scope: &'s Scope, call: &BuiltinCall<'_, '_>) -> Completion<Local<'s>> {
            get_will_validate(agent, scope, call, &$interface)
        }
        fn $validity<'s>(agent: &mut Agent, scope: &'s Scope, call: &BuiltinCall<'_, '_>) -> Completion<Local<'s>> {
            get_validity(agent, scope, call, &$interface)
        }
        fn $message<'s>(agent: &mut Agent, scope: &'s Scope, call: &BuiltinCall<'_, '_>) -> Completion<Local<'s>> {
            get_validation_message(agent, scope, call, &$interface)
        }
        /// `checkValidity()` und `reportValidity()`.
        pub(crate) fn $check<'s>(agent: &mut Agent, scope: &'s Scope, call: &BuiltinCall<'_, '_>) -> Completion<Local<'s>> {
            check_validity(agent, scope, call, &$interface)
        }
        /// `setCustomValidity()`.
        pub(crate) fn $custom<'s>(agent: &mut Agent, scope: &'s Scope, call: &BuiltinCall<'_, '_>) -> Completion<Local<'s>> {
            set_custom_validity(agent, scope, call, &$interface)
        }
        /// `willValidate`, `validity` und `validationMessage`.
        pub(crate) static $table: [Attribute; 3] = [
            {
                static GETTER: Builtin = entry("get willValidate", 0, $will);
                Attribute::readonly("willValidate", &GETTER)
            },
            {
                static GETTER: Builtin = entry("get validity", 0, $validity);
                Attribute::readonly("validity", &GETTER)
            },
            {
                static GETTER: Builtin = entry("get validationMessage", 0, $message);
                Attribute::readonly("validationMessage", &GETTER)
            },
        ];
    )*};
}

members! {
    BUTTON_ATTRIBUTES: HTML_BUTTON_ELEMENT {
        button_will_validate, button_validity, button_message, button_check, button_custom
    }
    FIELD_SET_ATTRIBUTES: HTML_FIELD_SET_ELEMENT {
        fieldset_will_validate, fieldset_validity, fieldset_message, fieldset_check, fieldset_custom
    }
    INPUT_ATTRIBUTES: HTML_INPUT_ELEMENT {
        input_will_validate, input_validity, input_message, input_check, input_custom
    }
    OBJECT_ATTRIBUTES: HTML_OBJECT_ELEMENT {
        object_will_validate, object_validity, object_message, object_check, object_custom
    }
    OUTPUT_ATTRIBUTES: HTML_OUTPUT_ELEMENT {
        output_will_validate, output_validity, output_message, output_check, output_custom
    }
    SELECT_ATTRIBUTES: HTML_SELECT_ELEMENT {
        select_will_validate, select_validity, select_message, select_check, select_custom
    }
    TEXT_AREA_ATTRIBUTES: HTML_TEXT_AREA_ELEMENT {
        textarea_will_validate, textarea_validity, textarea_message, textarea_check, textarea_custom
    }
}

// HTMLFormElement

/// `checkValidity()` und `reportValidity()` an `form`: wahr, wenn
/// *statically validate the constraints* positiv ausgeht.
pub(crate) fn form_check_validity<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, form) = this_node(agent, scope, call, &HTML_FORM_ELEMENT)?;
    let unhandled = statically_validate(agent, scope, &host, form)?;
    Ok(boolean(agent, scope, unhandled.is_none()))
}

/// *statically validate the constraints* eines `form`: `None` für ein
/// positives Ergebnis; sonst feuert es `invalid` an jedem ungültigen
/// Element und gibt die, bei denen niemand abgesagt hat (*unhandled
/// invalid controls*).
pub(crate) fn statically_validate(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    form: NodeId,
) -> Completion<Option<Vec<NodeId>>> {
    let invalid = {
        let document = host.document.borrow();
        measure(agent, |work| document.invalid_controls(form, work))?
    };
    if invalid.is_empty() {
        return Ok(None);
    }
    let mut unhandled = Vec::new();
    for element in invalid {
        let target = wrap(agent, scope, host, element)?;
        if fire_event(agent, scope, host, target, "invalid", false, true, false)? {
            unhandled.push(element);
        }
    }
    Ok(Some(unhandled))
}
