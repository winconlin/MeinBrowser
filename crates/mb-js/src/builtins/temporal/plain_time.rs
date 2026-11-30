//! %Temporal.PlainTime% und %Temporal.PlainTime.prototype% (Anker
//! sec-temporal-plaintime-objects). Ein Temporal.PlainTime ist ein Objekt
//! der Klasse [`ObjectClass::Temporal`](crate::heap::ObjectClass::Temporal)
//! mit [`Class::PlainTime`] und den sechs Feldern [[Hour]] bis
//! [[Nanosecond]] als Numbers. Gerechnet wird in [`mb_temporal::time`].

use super::duration::{create_duration, to_temporal_duration};
use super::plain_date_time::plain_date_time_of;
use super::zoned_date_time::{plain_date_time_in_zone, zoned_date_time_of};
use super::{
    Class, UnitValue, create_constructor, create_object, get_difference_settings,
    get_fractional_second_digits_option, get_options_object, get_property,
    get_rounding_increment_option, get_rounding_mode_option, get_temporal_overflow_option,
    get_temporal_unit_valued_option, is_partial_temporal_object, method, numbers, range_error,
    read_overflow, string_units, to_integer_with_truncation, validate_temporal_unit_value,
};
use crate::agent::{Agent, Completion, ErrorKind};
use crate::builtin::{Builtin, BuiltinCall};
use crate::builtins::string::{new_string, number};
use crate::builtins::units;
use crate::heap::{Local, Scope};
use crate::object::ordinary_object_create;
use crate::operations::create_data_property_or_throw;
use crate::realm::{Intrinsic, RealmId};
use crate::value::{Kind, Value};
use mb_temporal::duration::{self, DateDuration, Precision, seconds_precision};
use mb_temporal::parse::date_time::{Goal, parse_iso_date_time};
use mb_temporal::time::{self, Time};
use mb_temporal::unit::UnitGroup;
use mb_temporal::{RoundingMode, Unit};

static CONSTRUCTOR: Builtin = method("PlainTime", 0, plain_time_constructor, true);

static CONSTRUCTOR_FUNCTIONS: [Builtin; 2] = [
    method("from", 1, from, false),
    method("compare", 2, compare, false),
];

/// Die Getter von [[Hour]] bis [[Nanosecond]].
static GETTERS: [(&str, Builtin); 6] = [
    ("hour", method("get hour", 0, hour, false)),
    ("minute", method("get minute", 0, minute, false)),
    ("second", method("get second", 0, second, false)),
    (
        "millisecond",
        method("get millisecond", 0, millisecond, false),
    ),
    (
        "microsecond",
        method("get microsecond", 0, microsecond, false),
    ),
    ("nanosecond", method("get nanosecond", 0, nanosecond, false)),
];

/// Die Methoden in der Reihenfolge der Spezifikation.
static FUNCTIONS: [Builtin; 11] = [
    method("add", 1, add, false),
    method("subtract", 1, subtract, false),
    method("with", 1, with, false),
    method("until", 1, until, false),
    method("since", 1, since, false),
    method("round", 1, round, false),
    method("equals", 1, equals, false),
    method("toString", 0, to_string_method, false),
    method("toLocaleString", 0, to_json, false),
    method("toJSON", 0, to_json, false),
    method("valueOf", 0, value_of, false),
];

/// Die Namen der Felder in der Reihenfolge, in der ToTemporalTimeRecord
/// sie liest, mit ihrer Stelle unter den sechs Feldern.
const RECORD_FIELDS: [(&str, usize); 6] = [
    ("hour", 0),
    ("microsecond", 4),
    ("millisecond", 3),
    ("minute", 1),
    ("nanosecond", 5),
    ("second", 2),
];

pub(super) fn create(
    agent: &mut Agent,
    scope: &Scope,
    realm: RealmId,
    temporal: Local<'_>,
) -> Completion<()> {
    create_constructor(
        agent,
        scope,
        realm,
        temporal,
        "PlainTime",
        &CONSTRUCTOR,
        &CONSTRUCTOR_FUNCTIONS,
        &GETTERS,
        &FUNCTIONS,
        (
            Intrinsic::TemporalPlainTime,
            Intrinsic::TemporalPlainTimePrototype,
        ),
    )
}

// Uhrzeiten als Objekte

/// CreateTemporalTime: ein neues Objekt mit `time`, mit `new_target` oder
/// %Temporal.PlainTime% aus `realm`.
pub(super) fn create_plain_time<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    time: Time,
    new_target: Option<Local<'_>>,
    realm: RealmId,
) -> Completion<Local<'s>> {
    create_object(
        agent,
        scope,
        Class::PlainTime,
        &time.fields(),
        new_target,
        Intrinsic::TemporalPlainTimePrototype,
        realm,
    )
}

/// Die Uhrzeit in `value`, wenn es ein Temporal.PlainTime ist.
pub(super) fn time_of(agent: &Agent, value: Local<'_>) -> Option<Time> {
    numbers::<6>(agent, value, Class::PlainTime).map(Time::from_fields)
}

/// RequireInternalSlot(*this*, [[InitializedTemporalTime]]).
fn this_time(agent: &mut Agent, arguments: &BuiltinCall<'_, '_>) -> Completion<Time> {
    time_of(agent, arguments.this).ok_or_else(|| agent.throw_error(ErrorKind::TypeError))
}

/// ToTemporalTimeRecord: die sechs Felder, die das Objekt nennt; mit
/// `partial` bleiben die übrigen leer, sonst sind sie 0. Ein TypeError,
/// wenn keines dasteht.
fn to_temporal_time_record(
    agent: &mut Agent,
    scope: &Scope,
    item: Local<'_>,
) -> Completion<[Option<f64>; 6]> {
    let mut fields = [None; 6];
    for (name, index) in RECORD_FIELDS {
        let value = get_property(agent, scope, item, name)?;
        if !agent.heap().get(value).is_undefined() {
            fields[index] = Some(to_integer_with_truncation(agent, scope, value)?);
        }
    }
    if fields.iter().all(Option::is_none) {
        return Err(agent.throw_error(ErrorKind::TypeError));
    }
    Ok(fields)
}

/// ToTemporalTime: `options` ist das Argument, `None`, wenn es fehlt.
pub(super) fn to_temporal_time(
    agent: &mut Agent,
    scope: &Scope,
    item: Local<'_>,
    options: Option<Local<'_>>,
) -> Completion<Time> {
    if let Some(time) = time_of(agent, item) {
        read_overflow(agent, scope, options)?;
        return Ok(time);
    }
    if let Some(plain) = plain_date_time_of(agent, item) {
        read_overflow(agent, scope, options)?;
        return Ok(plain.date_time.time);
    }
    if let Some(zoned) = zoned_date_time_of(agent, item) {
        let time = plain_date_time_in_zone(zoned).date_time.time;
        read_overflow(agent, scope, options)?;
        return Ok(time);
    }
    if matches!(agent.heap().get(item).kind(), Kind::Object(_)) {
        let record = to_temporal_time_record(agent, scope, item)?;
        let overflow = read_overflow(agent, scope, options)?;
        return time::regulate(record.map(|field| field.unwrap_or(0.0)), overflow)
            .map_err(|error| range_error(agent, error));
    }
    let Some(text) = string_units(agent, item) else {
        return Err(agent.throw_error(ErrorKind::TypeError));
    };
    let result =
        parse_iso_date_time(&text, &[Goal::Time]).map_err(|error| range_error(agent, error))?;
    read_overflow(agent, scope, options)?;
    Ok(result.time.unwrap_or(Time::MIDNIGHT))
}

/// Das Argument `index`, `None`, wenn es fehlt.
fn optional_argument<'s>(
    agent: &Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
    index: usize,
) -> Option<Local<'s>> {
    (index < arguments.arguments.len()).then(|| arguments.argument(agent, scope, index))
}

// Der Konstruktor und seine Funktionen

/// Temporal.PlainTime ( [ hour [ , minute [ , … ] ] ] ).
fn plain_time_constructor<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let Some(new_target) = arguments.new_target else {
        return Err(agent.throw_error(ErrorKind::TypeError));
    };
    let mut fields = [0.0; 6];
    for (index, field) in fields.iter_mut().enumerate() {
        let value = arguments.argument(agent, scope, index);
        if !agent.heap().get(value).is_undefined() {
            *field = to_integer_with_truncation(agent, scope, value)?;
        }
    }
    if !time::is_valid(fields) {
        return Err(agent.throw_error(ErrorKind::RangeError));
    }
    create_plain_time(
        agent,
        scope,
        Time::from_fields(fields),
        Some(new_target),
        arguments.realm,
    )
}

/// Temporal.PlainTime.from ( item [ , options ] ).
fn from<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let item = arguments.argument(agent, scope, 0);
    let options = optional_argument(agent, scope, arguments, 1);
    let time = to_temporal_time(agent, scope, item, options)?;
    create_plain_time(agent, scope, time, None, arguments.realm)
}

/// Temporal.PlainTime.compare ( one, two ).
fn compare<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let one = arguments.argument(agent, scope, 0);
    let one = to_temporal_time(agent, scope, one, None)?;
    let two = arguments.argument(agent, scope, 1);
    let two = to_temporal_time(agent, scope, two, None)?;
    Ok(number(agent, scope, f64::from(one.cmp(&two) as i8)))
}

// Getter

macro_rules! getters {
    ($($name:ident = $index:expr),* $(,)?) => {
        $(
            fn $name<'s>(
                agent: &mut Agent,
                scope: &'s Scope,
                arguments: &BuiltinCall<'_, '_>,
            ) -> Completion<Local<'s>> {
                let time = this_time(agent, arguments)?;
                Ok(number(agent, scope, time.fields()[$index]))
            }
        )*
    };
}

getters!(
    hour = 0,
    minute = 1,
    second = 2,
    millisecond = 3,
    microsecond = 4,
    nanosecond = 5,
);

// Methoden

/// AddDurationToTime für `add` und `subtract`.
fn add_duration<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
    subtract: bool,
) -> Completion<Local<'s>> {
    let time = this_time(agent, arguments)?;
    let like = arguments.argument(agent, scope, 0);
    let mut duration = to_temporal_duration(agent, scope, like)?;
    if subtract {
        duration = duration.negated();
    }
    let (_, result) = time::add(time, duration.time());
    create_plain_time(agent, scope, result, None, arguments.realm)
}

/// Temporal.PlainTime.prototype.add ( temporalDurationLike ).
fn add<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    add_duration(agent, scope, arguments, false)
}

/// Temporal.PlainTime.prototype.subtract ( temporalDurationLike ).
fn subtract<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    add_duration(agent, scope, arguments, true)
}

/// Temporal.PlainTime.prototype.with ( temporalTimeLike [ , options ] ).
fn with<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let time = this_time(agent, arguments)?;
    let like = arguments.argument(agent, scope, 0);
    if !is_partial_temporal_object(agent, scope, like)? {
        return Err(agent.throw_error(ErrorKind::TypeError));
    }
    let partial = to_temporal_time_record(agent, scope, like)?;
    let mut fields = time.fields();
    for (field, replacement) in fields.iter_mut().zip(partial) {
        if let Some(replacement) = replacement {
            *field = replacement;
        }
    }
    let options = arguments.argument(agent, scope, 1);
    let options = get_options_object(agent, scope, options)?;
    let overflow = get_temporal_overflow_option(agent, scope, options)?;
    let result = time::regulate(fields, overflow).map_err(|error| range_error(agent, error))?;
    create_plain_time(agent, scope, result, None, arguments.realm)
}

/// DifferenceTemporalPlainTime für `until` und `since`.
fn difference<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
    since: bool,
) -> Completion<Local<'s>> {
    let time = this_time(agent, arguments)?;
    let other = arguments.argument(agent, scope, 0);
    let other = to_temporal_time(agent, scope, other, None)?;
    let options = arguments.argument(agent, scope, 1);
    let options = get_options_object(agent, scope, options)?;
    let settings = get_difference_settings(
        agent,
        scope,
        since,
        options,
        UnitGroup::Time,
        &[],
        Unit::Nanosecond,
        Unit::Hour,
    )?;
    let difference = time::difference(time, other);
    let rounded = duration::round_time(
        difference,
        settings.increment,
        settings.smallest_unit,
        settings.mode,
    )
    .map_err(|error| range_error(agent, error))?;
    let mut result =
        duration::from_internal(DateDuration::default(), rounded, settings.largest_unit)
            .map_err(|error| range_error(agent, error))?;
    if since {
        result = result.negated();
    }
    create_duration(agent, scope, &result, None, arguments.realm)
}

/// Temporal.PlainTime.prototype.until ( other [ , options ] ).
fn until<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    difference(agent, scope, arguments, false)
}

/// Temporal.PlainTime.prototype.since ( other [ , options ] ).
fn since<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    difference(agent, scope, arguments, true)
}

/// Temporal.PlainTime.prototype.round ( roundTo ). Die Optionen werden in
/// alphabetischer Reihenfolge gelesen und einzeln geprüft.
fn round<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let time = this_time(agent, arguments)?;
    let round_to = arguments.argument(agent, scope, 0);
    let round_to = match agent.heap().get(round_to).kind() {
        Kind::Undefined => return Err(agent.throw_error(ErrorKind::TypeError)),
        Kind::String(_) => {
            let options = ordinary_object_create(agent, scope, None)?;
            let key = agent.key_from_units(scope, &units("smallestUnit"))?;
            create_data_property_or_throw(agent, scope, options, key, round_to)?;
            options
        }
        _ => get_options_object(agent, scope, round_to)?,
    };
    let increment = get_rounding_increment_option(agent, scope, round_to)?;
    let mode = get_rounding_mode_option(agent, scope, round_to, RoundingMode::HalfExpand)?;
    let smallest_unit =
        get_temporal_unit_valued_option(agent, scope, round_to, "smallestUnit", true)?;
    validate_temporal_unit_value(agent, smallest_unit, UnitGroup::Time, &[])?;
    let UnitValue::Unit(smallest_unit) = smallest_unit else {
        return Err(agent.throw_error(ErrorKind::RangeError));
    };
    let maximum = smallest_unit.maximum_increment().unwrap_or(1);
    mb_temporal::unit::validate_rounding_increment(increment, maximum, false)
        .map_err(|error| range_error(agent, error))?;
    let (_, result) = time::round(time, increment, smallest_unit, mode);
    create_plain_time(agent, scope, result, None, arguments.realm)
}

/// Temporal.PlainTime.prototype.equals ( other ).
fn equals<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let time = this_time(agent, arguments)?;
    let other = arguments.argument(agent, scope, 0);
    let other = to_temporal_time(agent, scope, other, None)?;
    Ok(agent.heap().local(scope, Value::boolean(time == other)))
}

/// Temporal.PlainTime.prototype.toString ( [ options ] ).
fn to_string_method<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let time = this_time(agent, arguments)?;
    let options = arguments.argument(agent, scope, 0);
    let options = get_options_object(agent, scope, options)?;
    let digits = get_fractional_second_digits_option(agent, scope, options)?;
    let mode = get_rounding_mode_option(agent, scope, options, RoundingMode::Trunc)?;
    let smallest_unit =
        get_temporal_unit_valued_option(agent, scope, options, "smallestUnit", false)?;
    validate_temporal_unit_value(agent, smallest_unit, UnitGroup::Time, &[])?;
    let smallest_unit = match smallest_unit {
        UnitValue::Unit(Unit::Hour) => return Err(agent.throw_error(ErrorKind::RangeError)),
        UnitValue::Unit(unit) => Some(unit),
        UnitValue::Unset | UnitValue::Auto => None,
    };
    let precision = seconds_precision(smallest_unit, digits);
    let (_, rounded) = time::round(time, precision.increment, precision.unit, mode);
    new_string(
        agent,
        scope,
        &units(&rounded.to_iso_string(precision.precision)),
    )
}

/// Temporal.PlainTime.prototype.toJSON ( ) und, ohne ECMA-402,
/// Temporal.PlainTime.prototype.toLocaleString ( ).
fn to_json<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let time = this_time(agent, arguments)?;
    new_string(agent, scope, &units(&time.to_iso_string(Precision::Auto)))
}

/// Temporal.PlainTime.prototype.valueOf ( ): immer ein TypeError; für
/// Vergleiche gibt es Temporal.PlainTime.compare.
fn value_of<'s>(
    agent: &mut Agent,
    _scope: &'s Scope,
    _arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    Err(agent.throw_error(ErrorKind::TypeError))
}
