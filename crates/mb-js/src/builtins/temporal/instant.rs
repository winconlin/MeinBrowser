//! %Temporal.Instant% und %Temporal.Instant.prototype% (Anker
//! sec-temporal-instant-objects). Ein Temporal.Instant ist ein Objekt der
//! Klasse [`ObjectClass::Temporal`](crate::heap::ObjectClass::Temporal)
//! mit [`Class::Instant`] und [[EpochNanoseconds]] als zwei Numbers, den
//! ganzen Sekunden und den Nanosekunden darin
//! ([`mb_temporal::instant::to_parts`]); so ist jeder Wert genau. Gerechnet
//! wird in [`mb_temporal::instant`] mit `i128`.

use super::duration::{create_duration, to_temporal_duration};
use super::zoned_date_time::{create_zoned_date_time, zoned_date_time_of};
use super::{
    Class, UnitValue, create_constructor, create_object, get_difference_settings,
    get_fractional_second_digits_option, get_options_object, get_property,
    get_rounding_increment_option, get_rounding_mode_option, get_temporal_unit_valued_option,
    method, numbers, range_error, string_units, to_temporal_time_zone,
    validate_temporal_unit_value,
};
use crate::agent::{Agent, Completion, ErrorKind};
use crate::bigint::{self, BigInt};
use crate::builtin::{Builtin, BuiltinCall};
use crate::builtins::string::{new_string, number};
use crate::builtins::units;
use crate::conversion::{PreferredType, to_bigint, to_number, to_primitive};
use crate::heap::{Local, Scope};
use crate::object::ordinary_object_create;
use crate::operations::create_data_property_or_throw;
use crate::realm::{Intrinsic, RealmId};
use crate::value::{Kind, Value};
use mb_temporal::calendar::Calendar;
use mb_temporal::duration::seconds_precision;
use mb_temporal::instant;
use mb_temporal::parse::date_time::{Goal, parse_iso_date_time};
use mb_temporal::unit::{UnitGroup, validate_rounding_increment};
use mb_temporal::zoned::ZonedDateTime;
use mb_temporal::{RoundingMode, Unit};

static CONSTRUCTOR: Builtin = method("Instant", 1, instant_constructor, true);

static CONSTRUCTOR_FUNCTIONS: [Builtin; 4] = [
    method("from", 1, from, false),
    method("fromEpochMilliseconds", 1, from_epoch_milliseconds, false),
    method("fromEpochNanoseconds", 1, from_epoch_nanoseconds, false),
    method("compare", 2, compare, false),
];

static GETTERS: [(&str, Builtin); 2] = [
    (
        "epochMilliseconds",
        method("get epochMilliseconds", 0, epoch_milliseconds, false),
    ),
    (
        "epochNanoseconds",
        method("get epochNanoseconds", 0, epoch_nanoseconds, false),
    ),
];

/// Die Methoden in der Reihenfolge der Spezifikation.
static FUNCTIONS: [Builtin; 11] = [
    method("add", 1, add, false),
    method("subtract", 1, subtract, false),
    method("until", 1, until, false),
    method("since", 1, since, false),
    method("round", 1, round, false),
    method("equals", 1, equals, false),
    method("toString", 0, to_string_method, false),
    method("toLocaleString", 0, to_json, false),
    method("toJSON", 0, to_json, false),
    method("valueOf", 0, value_of, false),
    method("toZonedDateTimeISO", 1, to_zoned_date_time_iso, false),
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
        "Instant",
        &CONSTRUCTOR,
        &CONSTRUCTOR_FUNCTIONS,
        &GETTERS,
        &FUNCTIONS,
        (
            Intrinsic::TemporalInstant,
            Intrinsic::TemporalInstantPrototype,
        ),
    )
}

// Zeitpunkte als Objekte

/// CreateTemporalInstant: ein neues Objekt mit den gültigen
/// Nanosekunden `epoch_nanoseconds`, mit `new_target` oder
/// %Temporal.Instant% aus `realm`.
pub(in crate::builtins) fn create_instant<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    epoch_nanoseconds: i128,
    new_target: Option<Local<'_>>,
    realm: RealmId,
) -> Completion<Local<'s>> {
    create_object(
        agent,
        scope,
        Class::Instant,
        &instant::to_parts(epoch_nanoseconds),
        new_target,
        Intrinsic::TemporalInstantPrototype,
        realm,
    )
}

/// [[EpochNanoseconds]] von `value`, wenn es ein Temporal.Instant ist.
fn epoch_nanoseconds_of(agent: &Agent, value: Local<'_>) -> Option<i128> {
    numbers::<2>(agent, value, Class::Instant).map(instant::from_parts)
}

/// RequireInternalSlot(*this*, [[InitializedTemporalInstant]]).
fn this_instant(agent: &mut Agent, arguments: &BuiltinCall<'_, '_>) -> Completion<i128> {
    epoch_nanoseconds_of(agent, arguments.this)
        .ok_or_else(|| agent.throw_error(ErrorKind::TypeError))
}

/// Ein BigInt als `i128`, `None`, wenn es nicht hineinpasst; dann ist es
/// auch kein gültiger Wert für [[EpochNanoseconds]].
fn bigint_to_i128(value: &BigInt) -> Option<i128> {
    let magnitude = match value.magnitude() {
        [] => 0,
        [low] => u128::from(*low),
        [low, high] => u128::from(*low) | (u128::from(*high) << 64),
        _ => return None,
    };
    let magnitude = i128::try_from(magnitude).ok()?;
    Some(if value.is_negative() {
        -magnitude
    } else {
        magnitude
    })
}

/// Ein `i128` als BigInt im Heap.
pub(super) fn i128_to_bigint<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    value: i128,
) -> Completion<Local<'s>> {
    let magnitude = value.unsigned_abs();
    let words = vec![magnitude as u64, (magnitude >> 64) as u64];
    let value = BigInt::from_parts(value < 0, words)
        .map_err(|_| agent.throw_error(ErrorKind::RangeError))?;
    bigint::allocate(agent, scope, &value)
}

/// ToBigInt mit IsValidEpochNanoseconds: ein RangeError außerhalb der
/// Grenzen.
pub(super) fn to_epoch_nanoseconds(
    agent: &mut Agent,
    scope: &Scope,
    value: Local<'_>,
) -> Completion<i128> {
    let value = to_bigint(agent, scope, value)?;
    bigint::value_of(agent, value)
        .as_ref()
        .and_then(bigint_to_i128)
        .filter(|&nanoseconds| instant::is_valid_epoch_nanoseconds(nanoseconds))
        .ok_or_else(|| agent.throw_error(ErrorKind::RangeError))
}

/// ToTemporalInstant: ein Temporal.Instant und ein Temporal.ZonedDateTime
/// geben ihren Zeitpunkt, alles andere geht über ToPrimitive mit
/// ~string~ und muss ein String nach |TemporalInstantString| sein.
pub(super) fn to_temporal_instant(
    agent: &mut Agent,
    scope: &Scope,
    item: Local<'_>,
) -> Completion<i128> {
    if let Some(epoch_nanoseconds) = epoch_nanoseconds_of(agent, item) {
        return Ok(epoch_nanoseconds);
    }
    if let Some(zoned) = zoned_date_time_of(agent, item) {
        return Ok(zoned.epoch_nanoseconds);
    }
    let primitive = to_primitive(agent, scope, item, Some(PreferredType::String))?;
    let Some(text) = string_units(agent, primitive) else {
        return Err(agent.throw_error(ErrorKind::TypeError));
    };
    let parse =
        parse_iso_date_time(&text, &[Goal::Instant]).map_err(|error| range_error(agent, error))?;
    instant::from_parse(&parse).map_err(|error| range_error(agent, error))
}

/// Millisekunden aus einer Number als Nanosekunden (NumberToBigInt und
/// IsValidEpochNanoseconds): ein RangeError für eine Zahl, die keine ganze
/// ist, und außerhalb der Grenzen.
pub(in crate::builtins) fn epoch_milliseconds_to_nanoseconds(
    agent: &mut Agent,
    milliseconds: f64,
) -> Completion<i128> {
    match instant::from_epoch_milliseconds(milliseconds) {
        Some(Ok(nanoseconds)) => Ok(nanoseconds),
        Some(Err(error)) => Err(range_error(agent, error)),
        None => Err(agent.throw_error(ErrorKind::RangeError)),
    }
}

// Der Konstruktor und seine Funktionen

/// Temporal.Instant ( epochNanoseconds ).
fn instant_constructor<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let Some(new_target) = arguments.new_target else {
        return Err(agent.throw_error(ErrorKind::TypeError));
    };
    let value = arguments.argument(agent, scope, 0);
    let epoch_nanoseconds = to_epoch_nanoseconds(agent, scope, value)?;
    create_instant(
        agent,
        scope,
        epoch_nanoseconds,
        Some(new_target),
        arguments.realm,
    )
}

/// Temporal.Instant.from ( item ).
fn from<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let item = arguments.argument(agent, scope, 0);
    let epoch_nanoseconds = to_temporal_instant(agent, scope, item)?;
    create_instant(agent, scope, epoch_nanoseconds, None, arguments.realm)
}

/// Temporal.Instant.fromEpochMilliseconds ( epochMilliseconds ).
fn from_epoch_milliseconds<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let value = arguments.argument(agent, scope, 0);
    let milliseconds = to_number(agent, scope, value)?;
    let epoch_nanoseconds = epoch_milliseconds_to_nanoseconds(agent, milliseconds)?;
    create_instant(agent, scope, epoch_nanoseconds, None, arguments.realm)
}

/// Temporal.Instant.fromEpochNanoseconds ( epochNanoseconds ).
fn from_epoch_nanoseconds<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let value = arguments.argument(agent, scope, 0);
    let epoch_nanoseconds = to_epoch_nanoseconds(agent, scope, value)?;
    create_instant(agent, scope, epoch_nanoseconds, None, arguments.realm)
}

/// Temporal.Instant.compare ( one, two ).
fn compare<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let one = arguments.argument(agent, scope, 0);
    let one = to_temporal_instant(agent, scope, one)?;
    let two = arguments.argument(agent, scope, 1);
    let two = to_temporal_instant(agent, scope, two)?;
    Ok(number(agent, scope, f64::from(one.cmp(&two) as i8)))
}

// Getter

/// get Temporal.Instant.prototype.epochMilliseconds.
fn epoch_milliseconds<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let epoch_nanoseconds = this_instant(agent, arguments)?;
    Ok(number(
        agent,
        scope,
        instant::epoch_milliseconds(epoch_nanoseconds),
    ))
}

/// get Temporal.Instant.prototype.epochNanoseconds.
fn epoch_nanoseconds<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let epoch_nanoseconds = this_instant(agent, arguments)?;
    i128_to_bigint(agent, scope, epoch_nanoseconds)
}

// Methoden

/// AddDurationToInstant für `add` und `subtract`.
fn add_duration<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
    subtract: bool,
) -> Completion<Local<'s>> {
    let epoch_nanoseconds = this_instant(agent, arguments)?;
    let like = arguments.argument(agent, scope, 0);
    let mut duration = to_temporal_duration(agent, scope, like)?;
    if subtract {
        duration = duration.negated();
    }
    let result = instant::add_duration(epoch_nanoseconds, &duration)
        .map_err(|error| range_error(agent, error))?;
    create_instant(agent, scope, result, None, arguments.realm)
}

/// Temporal.Instant.prototype.add ( temporalDurationLike ).
fn add<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    add_duration(agent, scope, arguments, false)
}

/// Temporal.Instant.prototype.subtract ( temporalDurationLike ).
fn subtract<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    add_duration(agent, scope, arguments, true)
}

/// DifferenceTemporalInstant für `until` und `since`.
fn difference<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
    since: bool,
) -> Completion<Local<'s>> {
    let epoch_nanoseconds = this_instant(agent, arguments)?;
    let other = arguments.argument(agent, scope, 0);
    let other = to_temporal_instant(agent, scope, other)?;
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
        Unit::Second,
    )?;
    let mut result = instant::difference(
        epoch_nanoseconds,
        other,
        settings.increment,
        settings.smallest_unit,
        settings.mode,
        settings.largest_unit,
    )
    .map_err(|error| range_error(agent, error))?;
    if since {
        result = result.negated();
    }
    create_duration(agent, scope, &result, None, arguments.realm)
}

/// Temporal.Instant.prototype.until ( other [ , options ] ).
fn until<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    difference(agent, scope, arguments, false)
}

/// Temporal.Instant.prototype.since ( other [ , options ] ).
fn since<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    difference(agent, scope, arguments, true)
}

/// Temporal.Instant.prototype.round ( roundTo ). Die Optionen werden in
/// alphabetischer Reihenfolge gelesen und einzeln geprüft; die
/// Schrittweite muss die Einheiten eines Tags teilen.
fn round<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let epoch_nanoseconds = this_instant(agent, arguments)?;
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
    let maximum = instant::maximum_round_increment(smallest_unit);
    validate_rounding_increment(increment, maximum, true)
        .map_err(|error| range_error(agent, error))?;
    let rounded = instant::round(epoch_nanoseconds, increment, smallest_unit, mode);
    create_instant(agent, scope, rounded, None, arguments.realm)
}

/// Temporal.Instant.prototype.equals ( other ).
fn equals<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let epoch_nanoseconds = this_instant(agent, arguments)?;
    let other = arguments.argument(agent, scope, 0);
    let other = to_temporal_instant(agent, scope, other)?;
    Ok(agent
        .heap()
        .local(scope, Value::boolean(epoch_nanoseconds == other)))
}

/// Temporal.Instant.prototype.toString ( [ options ] ).
fn to_string_method<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let epoch_nanoseconds = this_instant(agent, arguments)?;
    let options = arguments.argument(agent, scope, 0);
    let options = get_options_object(agent, scope, options)?;
    let digits = get_fractional_second_digits_option(agent, scope, options)?;
    let mode = get_rounding_mode_option(agent, scope, options, RoundingMode::Trunc)?;
    let smallest_unit =
        get_temporal_unit_valued_option(agent, scope, options, "smallestUnit", false)?;
    let time_zone = get_property(agent, scope, options, "timeZone")?;
    validate_temporal_unit_value(agent, smallest_unit, UnitGroup::Time, &[])?;
    let smallest_unit = match smallest_unit {
        UnitValue::Unit(Unit::Hour) => return Err(agent.throw_error(ErrorKind::RangeError)),
        UnitValue::Unit(unit) => Some(unit),
        UnitValue::Unset | UnitValue::Auto => None,
    };
    let offset = if agent.heap().get(time_zone).is_undefined() {
        None
    } else {
        Some(to_temporal_time_zone(agent, time_zone)?.offset_nanoseconds())
    };
    let precision = seconds_precision(smallest_unit, digits);
    let rounded = instant::round(epoch_nanoseconds, precision.increment, precision.unit, mode);
    let text = instant::to_iso_string(rounded, offset, precision.precision);
    new_string(agent, scope, &units(&text))
}

/// Temporal.Instant.prototype.toJSON ( ) und, ohne ECMA-402,
/// Temporal.Instant.prototype.toLocaleString ( ).
fn to_json<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let epoch_nanoseconds = this_instant(agent, arguments)?;
    let text = instant::to_iso_string(
        epoch_nanoseconds,
        None,
        mb_temporal::duration::Precision::Auto,
    );
    new_string(agent, scope, &units(&text))
}

/// Temporal.Instant.prototype.valueOf ( ): immer ein TypeError; für
/// Vergleiche gibt es Temporal.Instant.compare.
fn value_of<'s>(
    agent: &mut Agent,
    _scope: &'s Scope,
    _arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    Err(agent.throw_error(ErrorKind::TypeError))
}

/// Temporal.Instant.prototype.toZonedDateTimeISO ( timeZone ).
fn to_zoned_date_time_iso<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let epoch_nanoseconds = this_instant(agent, arguments)?;
    let time_zone = arguments.argument(agent, scope, 0);
    let time_zone = to_temporal_time_zone(agent, time_zone)?;
    create_zoned_date_time(
        agent,
        scope,
        ZonedDateTime {
            epoch_nanoseconds,
            time_zone,
            calendar: Calendar::Iso8601,
        },
        None,
        arguments.realm,
    )
}
