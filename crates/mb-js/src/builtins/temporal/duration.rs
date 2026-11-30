//! %Temporal.Duration% und %Temporal.Duration.prototype% (Anker
//! sec-temporal-duration-objects). Ein Temporal.Duration ist ein Objekt
//! der Klasse [`ObjectClass::Temporal`](crate::heap::ObjectClass::Temporal)
//! mit [`Class::Duration`] und den zehn Feldern [[Years]] bis
//! [[Nanoseconds]] als Numbers. Gerechnet wird in
//! [`mb_temporal::duration`].
//!
//! `relativeTo` kann ein Temporal.PlainDate oder ein
//! Temporal.ZonedDateTime sein oder etwas, das eines wird; dann rechnen
//! `compare`, `round` und `total` in [`mb_temporal::relative`], mit einer
//! Zeitzone weiter in [`mb_temporal::zoned`].

use super::{
    Class, UnitValue, create_object, get_fractional_second_digits_option, get_options_object,
    get_rounding_increment_option, get_rounding_mode_option, get_temporal_relative_to_option,
    get_temporal_unit_valued_option, method, numbers, range_error, to_integer_if_integral,
    validate_temporal_unit_value,
};
use crate::agent::{Agent, Completion, ErrorKind};
use crate::builtin::{Builtin, BuiltinCall, create_builtin_function};
use crate::builtins::string::{new_string, number};
use crate::builtins::{
    define_functions, define_getter, define_to_string_tag, link_constructor, units,
};
use crate::descriptor::PropertyDescriptor;
use crate::heap::{Local, Scope};
use crate::object::ordinary_object_create;
use crate::operations::{create_data_property_or_throw, define_property_or_throw};
use crate::realm::{Intrinsic, RealmId};
use crate::value::{Kind, Value};
use mb_temporal::duration::{
    self, LargestUnit, Precision, RoundOptions, seconds_precision, to_string_rounded,
};
use mb_temporal::parse::parse_duration;
use mb_temporal::relative;
use mb_temporal::unit::UnitGroup;
use mb_temporal::{Duration, RoundingMode, Unit};

static CONSTRUCTOR: Builtin = method("Duration", 0, duration_constructor, true);

static CONSTRUCTOR_FUNCTIONS: [Builtin; 2] = [
    method("from", 1, from, false),
    method("compare", 2, compare, false),
];

/// Die Getter von [[Years]] bis [[Nanoseconds]] in der Reihenfolge der
/// Felder, danach `sign` und `blank`.
static GETTERS: [Builtin; 12] = [
    method("get years", 0, years, false),
    method("get months", 0, months, false),
    method("get weeks", 0, weeks, false),
    method("get days", 0, days, false),
    method("get hours", 0, hours, false),
    method("get minutes", 0, minutes, false),
    method("get seconds", 0, seconds, false),
    method("get milliseconds", 0, milliseconds, false),
    method("get microseconds", 0, microseconds, false),
    method("get nanoseconds", 0, nanoseconds, false),
    method("get sign", 0, sign, false),
    method("get blank", 0, blank, false),
];

/// Die Methoden in der Reihenfolge der Spezifikation.
static FUNCTIONS: [Builtin; 11] = [
    method("with", 1, with, false),
    method("negated", 0, negated, false),
    method("abs", 0, abs, false),
    method("add", 1, add, false),
    method("subtract", 1, subtract, false),
    method("round", 1, round, false),
    method("total", 1, total, false),
    method("toString", 0, to_string_method, false),
    method("toJSON", 0, to_json, false),
    method("toLocaleString", 0, to_json, false),
    method("valueOf", 0, value_of, false),
];

/// Die Namen der Felder in der Reihenfolge, in der
/// ToTemporalPartialDurationRecord sie liest, mit ihrer Stelle unter den
/// zehn Feldern.
const PARTIAL_FIELDS: [(&str, usize); 10] = [
    ("days", 3),
    ("hours", 4),
    ("microseconds", 8),
    ("milliseconds", 7),
    ("minutes", 5),
    ("months", 1),
    ("nanoseconds", 9),
    ("seconds", 6),
    ("weeks", 2),
    ("years", 0),
];

pub(super) fn create(
    agent: &mut Agent,
    scope: &Scope,
    realm: RealmId,
    temporal: Local<'_>,
) -> Completion<()> {
    let object = agent.intrinsic(scope, realm, Intrinsic::ObjectPrototype);
    let prototype = ordinary_object_create(agent, scope, Some(object))?;
    let constructor = create_builtin_function(agent, scope, realm, &CONSTRUCTOR)?;
    link_constructor(agent, scope, constructor, prototype)?;
    define_functions(agent, scope, realm, constructor, &CONSTRUCTOR_FUNCTIONS)?;
    define_to_string_tag(agent, scope, prototype, "Temporal.Duration")?;
    for (getter, name) in GETTERS.iter().zip(
        Unit::ALL
            .map(Unit::plural)
            .into_iter()
            .chain(["sign", "blank"]),
    ) {
        define_getter(agent, scope, realm, prototype, name, getter)?;
    }
    define_functions(agent, scope, realm, prototype, &FUNCTIONS)?;
    let key = agent.key_from_units(scope, &units("Duration"))?;
    let descriptor = PropertyDescriptor::data(constructor, true, false, true);
    define_property_or_throw(agent, scope, temporal, key, &descriptor)?;
    agent.set_intrinsic(realm, Intrinsic::TemporalDuration, constructor);
    agent.set_intrinsic(realm, Intrinsic::TemporalDurationPrototype, prototype);
    Ok(())
}

// Dauern als Objekte

/// CreateTemporalDuration nach IsValidDuration: ein neues Objekt mit den
/// Feldern von `duration`, mit `new_target` oder %Temporal.Duration% aus
/// `realm`.
pub(super) fn create_duration<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    duration: &Duration,
    new_target: Option<Local<'_>>,
    realm: RealmId,
) -> Completion<Local<'s>> {
    create_object(
        agent,
        scope,
        Class::Duration,
        &duration.fields(),
        new_target,
        Intrinsic::TemporalDurationPrototype,
        realm,
    )
}

/// Ein Ergebnis der Rechnung als neues Objekt in `realm`.
fn result<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    duration: Result<Duration, mb_temporal::RangeError>,
    realm: RealmId,
) -> Completion<Local<'s>> {
    let duration = duration.map_err(|error| range_error(agent, error))?;
    create_duration(agent, scope, &duration, None, realm)
}

/// Die Dauer in `value`, wenn es ein Temporal.Duration ist.
fn duration_of(agent: &Agent, value: Local<'_>) -> Option<Duration> {
    numbers::<10>(agent, value, Class::Duration).map(Duration::from_fields)
}

/// RequireInternalSlot(*this*, [[InitializedTemporalDuration]]).
fn this_duration(agent: &mut Agent, arguments: &BuiltinCall<'_, '_>) -> Completion<Duration> {
    duration_of(agent, arguments.this).ok_or_else(|| agent.throw_error(ErrorKind::TypeError))
}

/// ToTemporalDuration.
pub(super) fn to_temporal_duration(
    agent: &mut Agent,
    scope: &Scope,
    item: Local<'_>,
) -> Completion<Duration> {
    if let Some(duration) = duration_of(agent, item) {
        return Ok(duration);
    }
    let text = match agent.heap().get(item).kind() {
        Kind::Object(_) => None,
        Kind::String(string) => Some(agent.heap().string_units(string)),
        _ => return Err(agent.throw_error(ErrorKind::TypeError)),
    };
    if let Some(text) = text {
        return parse_duration(&text).map_err(|error| range_error(agent, error));
    }
    let partial = to_temporal_partial_duration_record(agent, scope, item)?;
    Duration::new(partial.map(|field| field.unwrap_or(0.0)))
        .map_err(|error| range_error(agent, error))
}

/// ToTemporalPartialDurationRecord: die Felder, die das Objekt nennt, in
/// der Reihenfolge der Felder einer Dauer; ein TypeError für etwas anderes
/// als ein Objekt und für ein Objekt ohne eines der Felder.
fn to_temporal_partial_duration_record(
    agent: &mut Agent,
    scope: &Scope,
    item: Local<'_>,
) -> Completion<[Option<f64>; 10]> {
    if !matches!(agent.heap().get(item).kind(), Kind::Object(_)) {
        return Err(agent.throw_error(ErrorKind::TypeError));
    }
    let mut fields = [None; 10];
    for (name, index) in PARTIAL_FIELDS {
        let key = agent.key_from_units(scope, &units(name))?;
        let value = crate::operations::get(agent, scope, item, key)?;
        if !agent.heap().get(value).is_undefined() {
            fields[index] = Some(to_integer_if_integral(agent, scope, value)?);
        }
    }
    if fields.iter().all(Option::is_none) {
        return Err(agent.throw_error(ErrorKind::TypeError));
    }
    Ok(fields)
}

/// Ein neues Objekt ohne Prototyp mit der Zeichenkette `value` unter
/// `name`, wie `round` und `total` es für einen String als Argument
/// anlegen.
fn options_with<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    name: &str,
    value: Local<'_>,
) -> Completion<Local<'s>> {
    let options = ordinary_object_create(agent, scope, None)?;
    let key = agent.key_from_units(scope, &units(name))?;
    create_data_property_or_throw(agent, scope, options, key, value)?;
    Ok(options)
}

// Der Konstruktor und seine Funktionen

/// Temporal.Duration ( [ years [ , months [ , … ] ] ] ).
fn duration_constructor<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let Some(new_target) = arguments.new_target else {
        return Err(agent.throw_error(ErrorKind::TypeError));
    };
    let mut fields = [0.0; 10];
    for (index, field) in fields.iter_mut().enumerate() {
        let value = arguments.argument(agent, scope, index);
        if !agent.heap().get(value).is_undefined() {
            *field = to_integer_if_integral(agent, scope, value)?;
        }
    }
    let duration = Duration::new(fields).map_err(|error| range_error(agent, error))?;
    create_duration(agent, scope, &duration, Some(new_target), arguments.realm)
}

/// Temporal.Duration.from ( item ).
fn from<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let item = arguments.argument(agent, scope, 0);
    let duration = to_temporal_duration(agent, scope, item)?;
    create_duration(agent, scope, &duration, None, arguments.realm)
}

/// Temporal.Duration.compare ( one, two [ , options ] ).
fn compare<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let one = arguments.argument(agent, scope, 0);
    let one = to_temporal_duration(agent, scope, one)?;
    let two = arguments.argument(agent, scope, 1);
    let two = to_temporal_duration(agent, scope, two)?;
    let options = arguments.argument(agent, scope, 2);
    let options = get_options_object(agent, scope, options)?;
    let relative_to = get_temporal_relative_to_option(agent, scope, options)?;
    let order =
        relative::compare(&one, &two, relative_to).map_err(|error| range_error(agent, error))?;
    Ok(number(agent, scope, f64::from(order)))
}

// Getter

/// Das Feld `index` der Dauer in *this*.
fn field<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
    index: usize,
) -> Completion<Local<'s>> {
    let duration = this_duration(agent, arguments)?;
    Ok(number(agent, scope, duration.fields()[index]))
}

macro_rules! getters {
    ($($name:ident = $index:expr),* $(,)?) => {
        $(
            fn $name<'s>(
                agent: &mut Agent,
                scope: &'s Scope,
                arguments: &BuiltinCall<'_, '_>,
            ) -> Completion<Local<'s>> {
                field(agent, scope, arguments, $index)
            }
        )*
    };
}

getters!(
    years = 0,
    months = 1,
    weeks = 2,
    days = 3,
    hours = 4,
    minutes = 5,
    seconds = 6,
    milliseconds = 7,
    microseconds = 8,
    nanoseconds = 9,
);

/// get Temporal.Duration.prototype.sign.
fn sign<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let duration = this_duration(agent, arguments)?;
    Ok(number(agent, scope, f64::from(duration.sign())))
}

/// get Temporal.Duration.prototype.blank.
fn blank<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let duration = this_duration(agent, arguments)?;
    Ok(agent
        .heap()
        .local(scope, Value::boolean(duration.sign() == 0)))
}

// Methoden

/// Temporal.Duration.prototype.with ( temporalDurationLike ).
fn with<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let duration = this_duration(agent, arguments)?;
    let like = arguments.argument(agent, scope, 0);
    let partial = to_temporal_partial_duration_record(agent, scope, like)?;
    let mut fields = duration.fields();
    for (field, replacement) in fields.iter_mut().zip(partial) {
        if let Some(replacement) = replacement {
            *field = replacement;
        }
    }
    result(agent, scope, Duration::new(fields), arguments.realm)
}

/// Temporal.Duration.prototype.negated ( ).
fn negated<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let duration = this_duration(agent, arguments)?;
    create_duration(agent, scope, &duration.negated(), None, arguments.realm)
}

/// Temporal.Duration.prototype.abs ( ).
fn abs<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let duration = this_duration(agent, arguments)?;
    create_duration(agent, scope, &duration.abs(), None, arguments.realm)
}

/// AddDurations für `add` und `subtract`.
fn add_durations<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
    subtract: bool,
) -> Completion<Local<'s>> {
    let duration = this_duration(agent, arguments)?;
    let other = arguments.argument(agent, scope, 0);
    let mut other = to_temporal_duration(agent, scope, other)?;
    if subtract {
        other = other.negated();
    }
    result(
        agent,
        scope,
        duration::add(&duration, &other),
        arguments.realm,
    )
}

/// Temporal.Duration.prototype.add ( other ).
fn add<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    add_durations(agent, scope, arguments, false)
}

/// Temporal.Duration.prototype.subtract ( other ).
fn subtract<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    add_durations(agent, scope, arguments, true)
}

/// Temporal.Duration.prototype.round ( roundTo ). Die Optionen werden in
/// alphabetischer Reihenfolge gelesen und einzeln geprüft.
fn round<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let duration = this_duration(agent, arguments)?;
    let round_to = arguments.argument(agent, scope, 0);
    let round_to = match agent.heap().get(round_to).kind() {
        Kind::Undefined => return Err(agent.throw_error(ErrorKind::TypeError)),
        Kind::String(_) => options_with(agent, scope, "smallestUnit", round_to)?,
        _ => get_options_object(agent, scope, round_to)?,
    };
    let largest_unit =
        get_temporal_unit_valued_option(agent, scope, round_to, "largestUnit", false)?;
    let relative_to = get_temporal_relative_to_option(agent, scope, round_to)?;
    let increment = get_rounding_increment_option(agent, scope, round_to)?;
    let mode = get_rounding_mode_option(agent, scope, round_to, RoundingMode::HalfExpand)?;
    let smallest_unit =
        get_temporal_unit_valued_option(agent, scope, round_to, "smallestUnit", false)?;
    validate_temporal_unit_value(agent, smallest_unit, UnitGroup::DateTime, &[])?;
    let options = RoundOptions {
        largest_unit: match largest_unit {
            UnitValue::Unset => LargestUnit::Unset,
            UnitValue::Auto => LargestUnit::Auto,
            UnitValue::Unit(unit) => LargestUnit::Unit(unit),
        },
        smallest_unit: match smallest_unit {
            UnitValue::Unit(unit) => Some(unit),
            UnitValue::Unset | UnitValue::Auto => None,
        },
        increment,
        mode,
    };
    result(
        agent,
        scope,
        relative::round(&duration, options, relative_to),
        arguments.realm,
    )
}

/// Temporal.Duration.prototype.total ( totalOf ).
fn total<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let duration = this_duration(agent, arguments)?;
    let total_of = arguments.argument(agent, scope, 0);
    let total_of = match agent.heap().get(total_of).kind() {
        Kind::Undefined => return Err(agent.throw_error(ErrorKind::TypeError)),
        Kind::String(_) => options_with(agent, scope, "unit", total_of)?,
        _ => get_options_object(agent, scope, total_of)?,
    };
    let relative_to = get_temporal_relative_to_option(agent, scope, total_of)?;
    let unit = get_temporal_unit_valued_option(agent, scope, total_of, "unit", true)?;
    validate_temporal_unit_value(agent, unit, UnitGroup::DateTime, &[])?;
    let UnitValue::Unit(unit) = unit else {
        return Err(agent.throw_error(ErrorKind::RangeError));
    };
    let total =
        relative::total(&duration, unit, relative_to).map_err(|error| range_error(agent, error))?;
    Ok(number(agent, scope, total))
}

/// Temporal.Duration.prototype.toString ( [ options ] ).
fn to_string_method<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let duration = this_duration(agent, arguments)?;
    let options = arguments.argument(agent, scope, 0);
    let options = get_options_object(agent, scope, options)?;
    let digits = get_fractional_second_digits_option(agent, scope, options)?;
    let mode = get_rounding_mode_option(agent, scope, options, RoundingMode::Trunc)?;
    let smallest_unit =
        get_temporal_unit_valued_option(agent, scope, options, "smallestUnit", false)?;
    validate_temporal_unit_value(agent, smallest_unit, UnitGroup::Time, &[])?;
    let smallest_unit = match smallest_unit {
        UnitValue::Unit(Unit::Hour | Unit::Minute) => {
            return Err(agent.throw_error(ErrorKind::RangeError));
        }
        UnitValue::Unit(unit) => Some(unit),
        UnitValue::Unset | UnitValue::Auto => None,
    };
    let precision = seconds_precision(smallest_unit, digits);
    let text =
        to_string_rounded(&duration, precision, mode).map_err(|error| range_error(agent, error))?;
    new_string(agent, scope, &units(&text))
}

/// Temporal.Duration.prototype.toJSON ( ) und, ohne ECMA-402,
/// Temporal.Duration.prototype.toLocaleString ( ).
fn to_json<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let duration = this_duration(agent, arguments)?;
    new_string(
        agent,
        scope,
        &units(&duration.to_iso_string(Precision::Auto)),
    )
}

/// Temporal.Duration.prototype.valueOf ( ): immer ein TypeError, damit
/// Vergleiche mit `<` nicht über Zeichenketten laufen; dafür gibt es
/// Temporal.Duration.compare.
fn value_of<'s>(
    agent: &mut Agent,
    _scope: &'s Scope,
    _arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    Err(agent.throw_error(ErrorKind::TypeError))
}
