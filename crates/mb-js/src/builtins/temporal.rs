//! %Temporal% (Anker sec-temporal-objects) aus dem Vorschlag Temporal
//! (TC39, Stand b038883), dazu die Operationen zum Lesen von Optionen und
//! Zahlen, die alle Konstruktoren von Temporal teilen. Die Rechnung selbst
//! steht in der Crate [`mb_temporal`]; hier wird nur gelesen, geprüft, was
//! beobachtbar ist, und das Ergebnis zurückgegeben.
//!
//! Alle Objekte von Temporal sind Objekte der Klasse
//! [`ObjectClass::Temporal`]. Ihr erstes internes Feld sagt, welches es
//! ist ([`Class`]); RequireInternalSlot mit [[InitializedTemporalDuration]]
//! und den übrigen Feldern prüft diese Zahl. Danach folgen bis zu zehn
//! Zahlen, bei einer Dauer [[Years]] bis [[Nanoseconds]].
//!
//! Bis jetzt (Schritt 16a) gibt es %Temporal.Duration% ohne `relativeTo`:
//! Ein `relativeTo`, das ein String oder ein Objekt ist, wirft vorerst
//! einen RangeError, weil Temporal.PlainDate und Temporal.ZonedDateTime
//! noch fehlen (Teile 16b und 16e).

mod duration;

use super::{define_to_string_tag, units};
use crate::agent::{Agent, Completion, ErrorKind};
use crate::conversion::{to_number, to_string};
use crate::heap::{Local, ObjectClass, Scope};
use crate::object::{INLINE, get_prototype_from_constructor, ordinary_object_create};
use crate::operations::get;
use crate::realm::{Intrinsic, RealmId};
use crate::value::{Kind, Value};
use mb_temporal::unit::UnitGroup;
use mb_temporal::{RoundingMode, Unit};

/// Welches Objekt von Temporal ein Objekt der Klasse
/// [`ObjectClass::Temporal`] ist, im ersten internen Feld.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Duration = 0,
}

/// Das interne Feld mit der [`Class`].
const CLASS: usize = 0;
/// Das erste der Felder mit Zahlen.
const FIRST: usize = 1;

pub(super) fn create(agent: &mut Agent, scope: &Scope, realm: RealmId) -> Completion<()> {
    let object = agent.intrinsic(scope, realm, Intrinsic::ObjectPrototype);
    let temporal = ordinary_object_create(agent, scope, Some(object))?;
    define_to_string_tag(agent, scope, temporal, "Temporal")?;
    agent.set_intrinsic(realm, Intrinsic::Temporal, temporal);
    duration::create(agent, scope, realm, temporal)
}

// Objekte von Temporal

/// Ein neues Objekt der Art `class` mit den Zahlen `numbers`.
/// OrdinaryCreateFromConstructor mit `new_target`, sonst mit dem Prototyp
/// `fallback` aus `realm`; der Aufrufer hat die Werte schon geprüft, wie
/// es die Operationen Create… vor OrdinaryCreateFromConstructor tun.
fn create_object<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    class: Class,
    numbers: &[f64],
    new_target: Option<Local<'_>>,
    fallback: Intrinsic,
    realm: RealmId,
) -> Completion<Local<'s>> {
    let prototype = match new_target {
        Some(target) => get_prototype_from_constructor(agent, scope, target, fallback, realm)?,
        None => agent.intrinsic(scope, realm, fallback),
    };
    let shape = agent.empty_shape(scope);
    let object = agent.heap_mut().alloc_object(
        scope,
        ObjectClass::Temporal,
        INLINE,
        shape,
        Some(prototype),
    )?;
    let heap = agent.heap();
    if let Kind::Object(reference) = heap.get(object).kind() {
        heap.set_temporal_field(reference, CLASS, Value::int32(class as i32));
        for (index, &number) in numbers.iter().enumerate() {
            heap.set_temporal_field(reference, FIRST + index, Value::number(number));
        }
    }
    Ok(object)
}

/// Die Zahlen eines Objekts der Art `class`, `None` für jeden anderen
/// Wert (RequireInternalSlot).
fn numbers<const N: usize>(agent: &Agent, value: Local<'_>, class: Class) -> Option<[f64; N]> {
    let heap = agent.heap();
    let Kind::Object(object) = heap.get(value).kind() else {
        return None;
    };
    let found = heap.temporal_field(object, CLASS)?.as_int32()?;
    if found != class as i32 {
        return None;
    }
    let mut numbers = [0.0; N];
    for (index, number) in numbers.iter_mut().enumerate() {
        *number = heap.temporal_field(object, FIRST + index)?.as_number()?;
    }
    Some(numbers)
}

/// Ein RangeError aus der Rechnung in [`mb_temporal`].
fn range_error(agent: &mut Agent, _error: mb_temporal::RangeError) -> crate::agent::Abrupt {
    agent.throw_error(ErrorKind::RangeError)
}

// Zahlen

/// ToIntegerIfIntegral: ein RangeError, wenn die Number keine ganze Zahl
/// ist, sonst ihr mathematischer Wert, −0 also als +0.
fn to_integer_if_integral(agent: &mut Agent, scope: &Scope, value: Local<'_>) -> Completion<f64> {
    let number = to_number(agent, scope, value)?;
    if !number.is_finite() || number.fract() != 0.0 {
        return Err(agent.throw_error(ErrorKind::RangeError));
    }
    Ok(number + 0.0)
}

/// ToIntegerWithTruncation: ein RangeError für NaN und ±∞, sonst der
/// abgeschnittene Wert.
fn to_integer_with_truncation(
    agent: &mut Agent,
    scope: &Scope,
    value: Local<'_>,
) -> Completion<f64> {
    let number = to_number(agent, scope, value)?;
    if !number.is_finite() {
        return Err(agent.throw_error(ErrorKind::RangeError));
    }
    Ok(number.trunc() + 0.0)
}

// Optionen

/// GetOptionsObject: *undefined* wird ein neues Objekt ohne Prototyp, ein
/// Objekt bleibt, alles andere ist ein TypeError.
fn get_options_object<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    options: Local<'_>,
) -> Completion<Local<'s>> {
    match agent.heap().get(options).kind() {
        Kind::Undefined => Ok(ordinary_object_create(agent, scope, None)?),
        Kind::Object(_) => Ok(agent.heap().local(scope, agent.heap().get(options))),
        _ => Err(agent.throw_error(ErrorKind::TypeError)),
    }
}

/// Get(options, name) für eine Option.
fn get_property<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    options: Local<'_>,
    name: &str,
) -> Completion<Local<'s>> {
    let key = agent.key_from_units(scope, &units(name))?;
    get(agent, scope, options, key)
}

/// GetOption mit ~string~ ohne Liste: `None` für *undefined*, sonst der
/// Wert nach ToString als Rust-String. Einzelne Surrogate werden U+FFFD;
/// keine erlaubte Zeichenkette enthält eines.
fn get_string_option(
    agent: &mut Agent,
    scope: &Scope,
    options: Local<'_>,
    name: &str,
) -> Completion<Option<String>> {
    let value = get_property(agent, scope, options, name)?;
    if agent.heap().get(value).is_undefined() {
        return Ok(None);
    }
    let string = to_string(agent, scope, value)?;
    Ok(Some(rust_string(agent, string)))
}

/// Die Zeichenkette `string` als Rust-String.
fn rust_string(agent: &Agent, string: Local<'_>) -> String {
    match agent.heap().get(string).kind() {
        Kind::String(string) => String::from_utf16_lossy(&agent.heap().string_units(string)),
        _ => String::new(),
    }
}

/// Was GetTemporalUnitValuedOption liefert.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UnitValue {
    Unset,
    Auto,
    Unit(Unit),
}

/// GetTemporalUnitValuedOption: Einheiten in Einzahl oder Mehrzahl und
/// `"auto"`. Mit `required` ist eine fehlende Option ein RangeError.
fn get_temporal_unit_valued_option(
    agent: &mut Agent,
    scope: &Scope,
    options: Local<'_>,
    name: &str,
    required: bool,
) -> Completion<UnitValue> {
    let Some(text) = get_string_option(agent, scope, options, name)? else {
        if required {
            return Err(agent.throw_error(ErrorKind::RangeError));
        }
        return Ok(UnitValue::Unset);
    };
    if text == "auto" {
        return Ok(UnitValue::Auto);
    }
    match Unit::from_name(&text) {
        Some(unit) => Ok(UnitValue::Unit(unit)),
        None => Err(agent.throw_error(ErrorKind::RangeError)),
    }
}

/// ValidateTemporalUnitValue: ~unset~ und die Werte aus `extra` sind
/// erlaubt, sonst nur Einheiten der Gruppe `group`.
fn validate_temporal_unit_value(
    agent: &mut Agent,
    value: UnitValue,
    group: UnitGroup,
    extra: &[UnitValue],
) -> Completion<()> {
    let allowed = match value {
        UnitValue::Unset => true,
        _ if extra.contains(&value) => true,
        UnitValue::Auto => false,
        UnitValue::Unit(unit) => unit.is_in(group),
    };
    if allowed {
        Ok(())
    } else {
        Err(agent.throw_error(ErrorKind::RangeError))
    }
}

/// GetRoundingModeOption mit `fallback`, wenn die Option fehlt.
fn get_rounding_mode_option(
    agent: &mut Agent,
    scope: &Scope,
    options: Local<'_>,
    fallback: RoundingMode,
) -> Completion<RoundingMode> {
    match get_string_option(agent, scope, options, "roundingMode")? {
        None => Ok(fallback),
        Some(text) => match RoundingMode::from_name(&text) {
            Some(mode) => Ok(mode),
            None => Err(agent.throw_error(ErrorKind::RangeError)),
        },
    }
}

/// GetRoundingIncrementOption: 1, wenn die Option fehlt, sonst eine ganze
/// Zahl von 1 bis 10⁹.
fn get_rounding_increment_option(
    agent: &mut Agent,
    scope: &Scope,
    options: Local<'_>,
) -> Completion<i128> {
    let value = get_property(agent, scope, options, "roundingIncrement")?;
    if agent.heap().get(value).is_undefined() {
        return Ok(1);
    }
    let increment = to_integer_with_truncation(agent, scope, value)?;
    if !(1.0..=1e9).contains(&increment) {
        return Err(agent.throw_error(ErrorKind::RangeError));
    }
    Ok(increment as i128)
}

/// GetTemporalFractionalSecondDigitsOption: `None` für ~auto~, sonst 0
/// bis 9.
fn get_fractional_second_digits_option(
    agent: &mut Agent,
    scope: &Scope,
    options: Local<'_>,
) -> Completion<Option<u8>> {
    let value = get_property(agent, scope, options, "fractionalSecondDigits")?;
    let number = match agent.heap().get(value).kind() {
        Kind::Undefined => return Ok(None),
        Kind::Number(number) => number,
        _ => {
            let string = to_string(agent, scope, value)?;
            if rust_string(agent, string) != "auto" {
                return Err(agent.throw_error(ErrorKind::RangeError));
            }
            return Ok(None);
        }
    };
    if !number.is_finite() {
        return Err(agent.throw_error(ErrorKind::RangeError));
    }
    let digits = number.floor();
    if !(0.0..=9.0).contains(&digits) {
        return Err(agent.throw_error(ErrorKind::RangeError));
    }
    Ok(Some(digits as u8))
}

/// GetTemporalRelativeToOption, soweit es sie schon gibt: *undefined*
/// heißt ohne `relativeTo`; ein Wert, der weder String noch Objekt ist,
/// ist ein TypeError wie in der Spezifikation. Für Strings und Objekte
/// bräuchte es Temporal.PlainDate oder Temporal.ZonedDateTime; bis dahin
/// ist das ein RangeError.
fn get_temporal_relative_to_option(
    agent: &mut Agent,
    scope: &Scope,
    options: Local<'_>,
) -> Completion<()> {
    let value = get_property(agent, scope, options, "relativeTo")?;
    match agent.heap().get(value).kind() {
        Kind::Undefined => Ok(()),
        Kind::String(_) | Kind::Object(_) => Err(agent.throw_error(ErrorKind::RangeError)),
        _ => Err(agent.throw_error(ErrorKind::TypeError)),
    }
}
