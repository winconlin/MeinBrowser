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
//! Zahlen, bei einer Dauer [[Years]] bis [[Nanoseconds]], bei einer
//! Uhrzeit [[Hour]] bis [[Nanosecond]]. Bei allem mit einem Datum
//! (Temporal.PlainDate, Temporal.PlainDateTime, Temporal.PlainYearMonth
//! und Temporal.PlainMonthDay) sind die ersten vier Zahlen Jahr, Monat,
//! Tag und die Nummer des Kalenders, bei einem Datum mit Uhrzeit folgen
//! [[Hour]] bis [[Nanosecond]].
//!
//! Seit Teil 16e-2 gibt es %Temporal.Duration%, %Temporal.PlainTime%,
//! %Temporal.PlainDate%, %Temporal.PlainDateTime%,
//! %Temporal.PlainYearMonth%, %Temporal.PlainMonthDay%,
//! %Temporal.Instant%, %Temporal.ZonedDateTime% und %Temporal.Now%
//! vollständig, mit UTC und festen Abständen als Zeitzonen. Ein
//! Temporal.Instant speichert [[EpochNanoseconds]] als zwei Zahlen, die
//! ganzen Sekunden und die Nanosekunden darin; ein Temporal.ZonedDateTime
//! hat danach die Zeitzone und den Kalender. Ein `relativeTo` ist ein
//! Temporal.PlainDate oder ein Temporal.ZonedDateTime.

/// Getter, die eine Zahl aus dem Datum in *this* berechnen. `$this` liest
/// das Datum mit dem Kalender (RequireInternalSlot) und gibt ein
/// [`PlainDate`] zurück.
macro_rules! date_getters {
    ($this:ident; $($name:ident = $field:expr),* $(,)?) => {
        $(
            fn $name<'s>(
                agent: &mut Agent,
                scope: &'s Scope,
                arguments: &BuiltinCall<'_, '_>,
            ) -> Completion<Local<'s>> {
                let plain = $this(agent, arguments)?;
                let field: fn(mb_temporal::date::IsoDate) -> f64 = $field;
                Ok(crate::builtins::string::number(agent, scope, field(plain.date)))
            }
        )*
    };
}

mod duration;
pub(super) mod instant;
mod now;
mod plain_date;
mod plain_date_time;
mod plain_month_day;
mod plain_time;
mod plain_year_month;
mod zoned_date_time;

use super::{define_to_string_tag, units};
use crate::agent::{Abrupt, Agent, Completion, ErrorKind};
use crate::conversion::{PreferredType, to_number, to_primitive, to_string};
use crate::heap::{Local, ObjectClass, Scope};
use crate::object::{INLINE, get_prototype_from_constructor, ordinary_object_create};
use crate::operations::get;
use crate::realm::{Intrinsic, RealmId};
use crate::value::{Kind, Value};
use mb_temporal::calendar::{
    self, Calendar, Conversion, FieldKey, FieldValue, Fields, FieldsError, MonthCode, ShowCalendar,
};
use mb_temporal::parse::date_time::{
    Goal, offset_has_seconds, parse_calendar_string, parse_iso_date_time, parse_offset_nanoseconds,
};
use mb_temporal::relative::{PlainDate, RelativeTo};
use mb_temporal::time::Overflow;
use mb_temporal::time_zone::TimeZone;
use mb_temporal::unit::{UnitGroup, validate_rounding_increment};
use mb_temporal::zoned::{self, Disambiguation, OffsetBehaviour, OffsetOption, ZonedDateTime};
use mb_temporal::{RoundingMode, Unit, date, date_time};

/// Welches Objekt von Temporal ein Objekt der Klasse
/// [`ObjectClass::Temporal`] ist, im ersten internen Feld.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Duration = 0,
    PlainTime = 1,
    PlainDate = 2,
    PlainDateTime = 3,
    PlainYearMonth = 4,
    PlainMonthDay = 5,
    Instant = 6,
    ZonedDateTime = 7,
}

impl Class {
    fn from_number(number: i32) -> Option<Class> {
        match number {
            0 => Some(Class::Duration),
            1 => Some(Class::PlainTime),
            2 => Some(Class::PlainDate),
            3 => Some(Class::PlainDateTime),
            4 => Some(Class::PlainYearMonth),
            5 => Some(Class::PlainMonthDay),
            6 => Some(Class::Instant),
            7 => Some(Class::ZonedDateTime),
            _ => None,
        }
    }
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
    duration::create(agent, scope, realm, temporal)?;
    instant::create(agent, scope, realm, temporal)?;
    now::create(agent, scope, realm, temporal)?;
    plain_date::create(agent, scope, realm, temporal)?;
    plain_date_time::create(agent, scope, realm, temporal)?;
    plain_month_day::create(agent, scope, realm, temporal)?;
    plain_time::create(agent, scope, realm, temporal)?;
    plain_year_month::create(agent, scope, realm, temporal)?;
    zoned_date_time::create(agent, scope, realm, temporal)
}

/// Ein Eintrag einer Tabelle eingebauter Funktionen.
const fn method(
    name: &'static str,
    length: u32,
    behaviour: crate::builtin::Behaviour,
    constructor: bool,
) -> crate::builtin::Builtin {
    crate::builtin::Builtin {
        name,
        length,
        constructor,
        behaviour,
    }
}

/// Legt einen Konstruktor von Temporal mit Prototyp, Funktionen, Gettern
/// und @@toStringTag an und trägt ihn in %Temporal% ein.
#[allow(clippy::too_many_arguments)]
fn create_constructor(
    agent: &mut Agent,
    scope: &Scope,
    realm: RealmId,
    temporal: Local<'_>,
    name: &str,
    constructor: &'static crate::builtin::Builtin,
    constructor_functions: &'static [crate::builtin::Builtin],
    getters: &'static [(&'static str, crate::builtin::Builtin)],
    functions: &'static [crate::builtin::Builtin],
    intrinsics: (Intrinsic, Intrinsic),
) -> Completion<()> {
    use crate::builtins::{define_functions, define_getter, link_constructor};
    use crate::descriptor::PropertyDescriptor;
    use crate::operations::define_property_or_throw;
    let object = agent.intrinsic(scope, realm, Intrinsic::ObjectPrototype);
    let prototype = ordinary_object_create(agent, scope, Some(object))?;
    let constructor = crate::builtin::create_builtin_function(agent, scope, realm, constructor)?;
    link_constructor(agent, scope, constructor, prototype)?;
    define_functions(agent, scope, realm, constructor, constructor_functions)?;
    define_to_string_tag(agent, scope, prototype, &format!("Temporal.{name}"))?;
    for (property, getter) in getters {
        define_getter(agent, scope, realm, prototype, property, getter)?;
    }
    define_functions(agent, scope, realm, prototype, functions)?;
    let key = agent.key_from_units(scope, &units(name))?;
    let descriptor = PropertyDescriptor::data(constructor, true, false, true);
    define_property_or_throw(agent, scope, temporal, key, &descriptor)?;
    agent.set_intrinsic(realm, intrinsics.0, constructor);
    agent.set_intrinsic(realm, intrinsics.1, prototype);
    Ok(())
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

/// Die Art eines Objekts von Temporal, `None` für jeden anderen Wert.
fn class_of(agent: &Agent, value: Local<'_>) -> Option<Class> {
    let heap = agent.heap();
    let Kind::Object(object) = heap.get(value).kind() else {
        return None;
    };
    Class::from_number(heap.temporal_field(object, CLASS)?.as_int32()?)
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

/// Das Datum mit Kalender eines Objekts der Art `class`, deren erste vier
/// Zahlen Jahr, Monat, Tag und Kalender sind.
fn calendar_date_of(agent: &Agent, value: Local<'_>, class: Class) -> Option<PlainDate> {
    let [year, month, day, calendar] = numbers::<4>(agent, value, class)?;
    Some(PlainDate {
        date: date::IsoDate {
            year: year as i64,
            month: month as u8,
            day: day as u8,
        },
        calendar: Calendar::from_index(calendar as u8)?,
    })
}

/// Die Zahlen eines Datums mit Kalender für [`create_object`].
fn calendar_date_numbers(plain: PlainDate) -> [f64; 4] {
    [
        plain.date.year as f64,
        f64::from(plain.date.month),
        f64::from(plain.date.day),
        f64::from(plain.calendar.index()),
    ]
}

/// get …calendarId: der Bezeichner des Kalenders.
fn calendar_id_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    plain: PlainDate,
) -> Completion<Local<'s>> {
    crate::builtins::string::new_string(agent, scope, &units(plain.calendar.identifier()))
}

/// get …monthCode: der Monatscode des Datums im Kalender.
fn month_code_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    plain: PlainDate,
) -> Completion<Local<'s>> {
    let code = MonthCode {
        number: plain.date.month,
        leap: false,
    };
    crate::builtins::string::new_string(agent, scope, &units(&code.to_code()))
}

/// Ein RangeError aus der Rechnung in [`mb_temporal`].
fn range_error(agent: &mut Agent, _error: mb_temporal::RangeError) -> Abrupt {
    agent.throw_error(ErrorKind::RangeError)
}

/// Ein Fehler beim Auflösen von Feldern: ein fehlendes Feld ist ein
/// TypeError, sonst ein RangeError.
fn fields_error(agent: &mut Agent, error: FieldsError) -> Abrupt {
    match error {
        FieldsError::Missing => agent.throw_error(ErrorKind::TypeError),
        FieldsError::Range => agent.throw_error(ErrorKind::RangeError),
    }
}

/// Die Codeeinheiten eines Strings, `None` für jeden anderen Wert.
fn string_units(agent: &Agent, value: Local<'_>) -> Option<Vec<u16>> {
    match agent.heap().get(value).kind() {
        Kind::String(string) => Some(agent.heap().string_units(string)),
        _ => None,
    }
}

/// Ob der Wert ein Objekt ist.
fn is_object(agent: &Agent, value: Local<'_>) -> bool {
    matches!(agent.heap().get(value).kind(), Kind::Object(_))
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

/// ToPositiveIntegerWithTruncation: wie ToIntegerWithTruncation, dazu ein
/// RangeError für Werte kleiner als 1.
fn to_positive_integer_with_truncation(
    agent: &mut Agent,
    scope: &Scope,
    value: Local<'_>,
) -> Completion<f64> {
    let integer = to_integer_with_truncation(agent, scope, value)?;
    if integer <= 0.0 {
        return Err(agent.throw_error(ErrorKind::RangeError));
    }
    Ok(integer)
}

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

/// GetOption mit ~string~ und einer Liste erlaubter Werte: `fallback`
/// für *undefined*, ein RangeError für einen Wert außerhalb der Liste.
fn get_choice_option<T>(
    agent: &mut Agent,
    scope: &Scope,
    options: Local<'_>,
    name: &str,
    parse: impl Fn(&str) -> Option<T>,
    fallback: T,
) -> Completion<T> {
    match get_string_option(agent, scope, options, name)? {
        None => Ok(fallback),
        Some(text) => parse(&text).ok_or_else(|| agent.throw_error(ErrorKind::RangeError)),
    }
}

/// GetTemporalOverflowOption.
fn get_temporal_overflow_option(
    agent: &mut Agent,
    scope: &Scope,
    options: Local<'_>,
) -> Completion<Overflow> {
    get_choice_option(
        agent,
        scope,
        options,
        "overflow",
        Overflow::from_name,
        Overflow::Constrain,
    )
}

/// GetOptionsObject und GetTemporalOverflowOption für das Argument
/// `options`, wie die Operationen To… sie lesen. Ohne Argument wird kein
/// Objekt angelegt; gelesen würde ohnehin nichts.
fn read_overflow(
    agent: &mut Agent,
    scope: &Scope,
    options: Option<Local<'_>>,
) -> Completion<Overflow> {
    let Some(options) = options else {
        return Ok(Overflow::Constrain);
    };
    if agent.heap().get(options).is_undefined() {
        return Ok(Overflow::Constrain);
    }
    let options = get_options_object(agent, scope, options)?;
    get_temporal_overflow_option(agent, scope, options)
}

/// GetTemporalShowCalendarNameOption.
fn get_temporal_show_calendar_name_option(
    agent: &mut Agent,
    scope: &Scope,
    options: Local<'_>,
) -> Completion<ShowCalendar> {
    get_choice_option(
        agent,
        scope,
        options,
        "calendarName",
        ShowCalendar::from_name,
        ShowCalendar::Auto,
    )
}

/// IsPartialTemporalObject.
fn is_partial_temporal_object(
    agent: &mut Agent,
    scope: &Scope,
    value: Local<'_>,
) -> Completion<bool> {
    if !is_object(agent, value) {
        return Ok(false);
    }
    // Eine Dauer und ein Zeitpunkt zählen nicht zu den Typen, die
    // IsPartialTemporalObject ausschließt.
    if class_of(agent, value)
        .is_some_and(|class| !matches!(class, Class::Duration | Class::Instant))
    {
        return Ok(false);
    }
    for name in ["calendar", "timeZone"] {
        let property = get_property(agent, scope, value, name)?;
        if !agent.heap().get(property).is_undefined() {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Was GetDifferenceSettings liefert.
#[derive(Clone, Copy, Debug)]
struct DifferenceSettings {
    smallest_unit: Unit,
    largest_unit: Unit,
    mode: RoundingMode,
    increment: i128,
}

/// GetDifferenceSettings; `since` negiert die Rundungsart. Die Einheiten
/// in `disallowed` sind ein RangeError; die Prüfung nach den beiden
/// Prüfungen der Gruppe ist nicht anders beobachtbar als die Reihenfolge
/// der Spezifikation, weil dazwischen nichts gelesen wird.
#[allow(clippy::too_many_arguments)]
fn get_difference_settings(
    agent: &mut Agent,
    scope: &Scope,
    since: bool,
    options: Local<'_>,
    group: UnitGroup,
    disallowed: &[Unit],
    fallback_smallest_unit: Unit,
    smallest_largest_default_unit: Unit,
) -> Completion<DifferenceSettings> {
    let largest_unit =
        get_temporal_unit_valued_option(agent, scope, options, "largestUnit", false)?;
    let increment = get_rounding_increment_option(agent, scope, options)?;
    let mode = get_rounding_mode_option(agent, scope, options, RoundingMode::Trunc)?;
    let smallest_unit =
        get_temporal_unit_valued_option(agent, scope, options, "smallestUnit", false)?;
    validate_temporal_unit_value(agent, largest_unit, group, &[UnitValue::Auto])?;
    validate_temporal_unit_value(agent, smallest_unit, group, &[])?;
    if matches!(largest_unit, UnitValue::Unit(unit) if disallowed.contains(&unit)) {
        return Err(agent.throw_error(ErrorKind::RangeError));
    }
    let smallest_unit = match smallest_unit {
        UnitValue::Unit(unit) => unit,
        _ => fallback_smallest_unit,
    };
    if disallowed.contains(&smallest_unit) {
        return Err(agent.throw_error(ErrorKind::RangeError));
    }
    let default_largest_unit = smallest_largest_default_unit.larger(smallest_unit);
    let largest_unit = match largest_unit {
        UnitValue::Unit(unit) => unit,
        _ => default_largest_unit,
    };
    if largest_unit.larger(smallest_unit) != largest_unit {
        return Err(agent.throw_error(ErrorKind::RangeError));
    }
    if let Some(maximum) = smallest_unit.maximum_increment() {
        validate_rounding_increment(increment, maximum, false)
            .map_err(|error| range_error(agent, error))?;
    }
    Ok(DifferenceSettings {
        smallest_unit,
        largest_unit,
        mode: if since { mode.negate() } else { mode },
        increment,
    })
}

// Kalender und Felder

/// Der Kalender eines Objekts von Temporal mit Kalender.
fn calendar_of(agent: &Agent, value: Local<'_>) -> Option<Calendar> {
    let class = class_of(agent, value)?;
    match class {
        Class::PlainDate | Class::PlainDateTime | Class::PlainYearMonth | Class::PlainMonthDay => {
            calendar_date_of(agent, value, class).map(|plain| plain.calendar)
        }
        Class::ZonedDateTime => {
            zoned_date_time::zoned_date_time_of(agent, value).map(|zoned| zoned.calendar)
        }
        Class::Duration | Class::PlainTime | Class::Instant => None,
    }
}

/// ToTemporalCalendarIdentifier.
fn to_temporal_calendar_identifier(
    agent: &mut Agent,
    _scope: &Scope,
    value: Local<'_>,
) -> Completion<Calendar> {
    if let Some(calendar) = calendar_of(agent, value) {
        return Ok(calendar);
    }
    let Some(text) = string_units(agent, value) else {
        return Err(agent.throw_error(ErrorKind::TypeError));
    };
    let identifier = parse_calendar_string(&text).map_err(|error| range_error(agent, error))?;
    Calendar::canonicalize(&identifier).map_err(|error| range_error(agent, error))
}

/// GetTemporalCalendarIdentifierWithISODefault.
fn get_temporal_calendar_identifier_with_iso_default(
    agent: &mut Agent,
    scope: &Scope,
    item: Local<'_>,
) -> Completion<Calendar> {
    if let Some(calendar) = calendar_of(agent, item) {
        return Ok(calendar);
    }
    let calendar = get_property(agent, scope, item, "calendar")?;
    if agent.heap().get(calendar).is_undefined() {
        return Ok(Calendar::Iso8601);
    }
    to_temporal_calendar_identifier(agent, scope, calendar)
}

/// Welche Felder PrepareCalendarFields verlangt.
#[derive(Clone, Copy)]
enum Required<'a> {
    /// ~partial~: mindestens eines.
    Partial,
    /// Diese Felder; die übrigen bekommen ihren Vorgabewert.
    Fields(&'a [FieldKey]),
}

/// ToPrimitive mit ~string~ und ein TypeError, wenn das Ergebnis kein
/// String ist, wie ParseMonthCode und ToOffsetString es verlangen.
fn to_primitive_string(agent: &mut Agent, scope: &Scope, value: Local<'_>) -> Completion<Vec<u16>> {
    let primitive = to_primitive(agent, scope, value, Some(PreferredType::String))?;
    string_units(agent, primitive).ok_or_else(|| agent.throw_error(ErrorKind::TypeError))
}

/// PrepareCalendarFields: liest die Felder in der Reihenfolge ihrer
/// Namen und wandelt jedes, das nicht *undefined* ist, um.
fn prepare_calendar_fields(
    agent: &mut Agent,
    scope: &Scope,
    calendar: Calendar,
    object: Local<'_>,
    calendar_keys: &[FieldKey],
    other_keys: &[FieldKey],
    required: Required<'_>,
) -> Completion<Fields> {
    let mut result = Fields::default();
    let mut any = false;
    for key in calendar::sorted_fields(calendar, calendar_keys, other_keys) {
        let value = get_property(agent, scope, object, key.property())?;
        if agent.heap().get(value).is_undefined() {
            if let Required::Fields(required) = required {
                if required.contains(&key) {
                    return Err(agent.throw_error(ErrorKind::TypeError));
                }
                if key.has_default() {
                    result.set(key, FieldValue::Number(0.0));
                }
            }
            continue;
        }
        any = true;
        let value = match key.conversion() {
            Conversion::ToIntegerWithTruncation => {
                FieldValue::Number(to_integer_with_truncation(agent, scope, value)?)
            }
            Conversion::ToPositiveIntegerWithTruncation => {
                FieldValue::Number(to_positive_integer_with_truncation(agent, scope, value)?)
            }
            Conversion::ToString => {
                let string = to_string(agent, scope, value)?;
                FieldValue::String(rust_string(agent, string))
            }
            Conversion::ToTimeZoneIdentifier => {
                FieldValue::String(to_temporal_time_zone_identifier(agent, value)?)
            }
            Conversion::ToMonthCode => {
                let text = to_primitive_string(agent, scope, value)?;
                FieldValue::MonthCode(
                    MonthCode::parse(&text).map_err(|error| range_error(agent, error))?,
                )
            }
            Conversion::ToOffsetString => {
                let text = to_primitive_string(agent, scope, value)?;
                parse_offset_nanoseconds(&text).map_err(|error| range_error(agent, error))?;
                FieldValue::String(String::from_utf16_lossy(&text))
            }
        };
        result.set(key, value);
    }
    if matches!(required, Required::Partial) && !any {
        return Err(agent.throw_error(ErrorKind::TypeError));
    }
    Ok(result)
}

/// ToTemporalTimeZoneIdentifier: die Zeitzone eines
/// Temporal.ZonedDateTime, sonst ein TypeError für alles außer Strings
/// und ein RangeError, wenn der String keine verfügbare Zeitzone nennt.
fn to_temporal_time_zone(agent: &mut Agent, value: Local<'_>) -> Completion<TimeZone> {
    if let Some(zoned) = zoned_date_time::zoned_date_time_of(agent, value) {
        return Ok(zoned.time_zone);
    }
    let Some(text) = string_units(agent, value) else {
        return Err(agent.throw_error(ErrorKind::TypeError));
    };
    TimeZone::from_string(&text).map_err(|error| range_error(agent, error))
}

/// ToTemporalTimeZoneIdentifier mit dem Bezeichner als Ergebnis, wie
/// PrepareCalendarFields ihn im Feld `timeZone` speichert.
fn to_temporal_time_zone_identifier(agent: &mut Agent, value: Local<'_>) -> Completion<String> {
    to_temporal_time_zone(agent, value).map(TimeZone::identifier)
}

/// Die Felder des Datums eines Ausgangspunkts.
const DATE_KEYS: [FieldKey; 4] = [
    FieldKey::Year,
    FieldKey::Month,
    FieldKey::MonthCode,
    FieldKey::Day,
];

/// Die Felder der Uhrzeit, die ToTemporalDateTime und `with` lesen.
const TIME_KEYS: [FieldKey; 6] = [
    FieldKey::Hour,
    FieldKey::Minute,
    FieldKey::Second,
    FieldKey::Millisecond,
    FieldKey::Microsecond,
    FieldKey::Nanosecond,
];

/// Die Felder eines Jahres mit Monat.
const YEAR_MONTH_KEYS: [FieldKey; 3] = [FieldKey::Year, FieldKey::Month, FieldKey::MonthCode];

/// Die übrigen Felder, die GetTemporalRelativeToOption liest.
const RELATIVE_TO_KEYS: [FieldKey; 8] = [
    FieldKey::Hour,
    FieldKey::Minute,
    FieldKey::Second,
    FieldKey::Millisecond,
    FieldKey::Microsecond,
    FieldKey::Nanosecond,
    FieldKey::Offset,
    FieldKey::TimeZone,
];

/// GetTemporalRelativeToOption: `None` für *undefined*, sonst ein
/// Temporal.PlainDate oder, mit einer Zeitzone, ein Temporal.ZonedDateTime.
fn get_temporal_relative_to_option(
    agent: &mut Agent,
    scope: &Scope,
    options: Local<'_>,
) -> Completion<Option<RelativeTo>> {
    let value = get_property(agent, scope, options, "relativeTo")?;
    if agent.heap().get(value).is_undefined() {
        return Ok(None);
    }
    let (date, time, time_zone, calendar, behaviour, offset, match_minutes) =
        if is_object(agent, value) {
            if let Some(zoned) = zoned_date_time::zoned_date_time_of(agent, value) {
                return Ok(Some(RelativeTo::Zoned(zoned)));
            }
            if let Some(plain) = plain_date::plain_date_of(agent, value) {
                return Ok(Some(RelativeTo::Plain(plain)));
            }
            if let Some(plain) = plain_date_time::plain_date_time_of(agent, value) {
                return Ok(Some(RelativeTo::Plain(PlainDate {
                    date: plain.date_time.date,
                    calendar: plain.calendar,
                })));
            }
            let calendar = get_temporal_calendar_identifier_with_iso_default(agent, scope, value)?;
            let mut fields = prepare_calendar_fields(
                agent,
                scope,
                calendar,
                value,
                &DATE_KEYS,
                &RELATIVE_TO_KEYS,
                Required::Fields(&[]),
            )?;
            let date_time = date_time::interpret_fields(calendar, &mut fields, Overflow::Constrain)
                .map_err(|error| fields_error(agent, error))?;
            let time_zone = match &fields.time_zone {
                Some(identifier) => Some(
                    TimeZone::from_identifier(&units(identifier))
                        .map_err(|error| range_error(agent, error))?,
                ),
                None => None,
            };
            let (behaviour, offset) = match &fields.offset {
                Some(text) => (
                    OffsetBehaviour::Option,
                    parse_offset_nanoseconds(&units(text))
                        .map_err(|error| range_error(agent, error))?,
                ),
                None => (OffsetBehaviour::Wall, 0),
            };
            (
                date_time.date,
                Some(date_time.time),
                time_zone,
                calendar,
                behaviour,
                offset,
                false,
            )
        } else {
            let Some(text) = string_units(agent, value) else {
                return Err(agent.throw_error(ErrorKind::TypeError));
            };
            let result = parse_iso_date_time(
                &text,
                &[
                    Goal::DateTime { zoned: true },
                    Goal::DateTime { zoned: false },
                ],
            )
            .map_err(|error| range_error(agent, error))?;
            let time_zone = match &result.time_zone.annotation {
                Some(annotation) => Some(
                    TimeZone::from_string(&units(annotation))
                        .map_err(|error| range_error(agent, error))?,
                ),
                None => None,
            };
            let offset_text = result.time_zone.offset.as_deref().map(units);
            let (behaviour, offset) = if result.time_zone.z {
                (OffsetBehaviour::Exact, 0)
            } else if let Some(text) = &offset_text {
                (
                    OffsetBehaviour::Option,
                    parse_offset_nanoseconds(text).map_err(|error| range_error(agent, error))?,
                )
            } else {
                (OffsetBehaviour::Wall, 0)
            };
            let match_minutes = !offset_text.as_deref().is_some_and(offset_has_seconds);
            let calendar = Calendar::canonicalize(result.calendar.as_deref().unwrap_or("iso8601"))
                .map_err(|error| range_error(agent, error))?;
            let date = date::IsoDate {
                year: result.year.unwrap_or(0),
                month: result.month,
                day: result.day,
            };
            (
                date,
                result.time,
                time_zone,
                calendar,
                behaviour,
                offset,
                match_minutes,
            )
        };
    let Some(time_zone) = time_zone else {
        if !date::within_limits(date) {
            return Err(agent.throw_error(ErrorKind::RangeError));
        }
        return Ok(Some(RelativeTo::Plain(PlainDate { date, calendar })));
    };
    let epoch_nanoseconds = zoned::interpret_offset(
        date,
        time,
        behaviour,
        offset,
        time_zone,
        Disambiguation::Compatible,
        OffsetOption::Reject,
        match_minutes,
    )
    .map_err(|error| range_error(agent, error))?;
    Ok(Some(RelativeTo::Zoned(ZonedDateTime {
        epoch_nanoseconds,
        time_zone,
        calendar,
    })))
}
