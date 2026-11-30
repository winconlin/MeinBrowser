//! %Temporal.PlainDateTime% und %Temporal.PlainDateTime.prototype% (Anker
//! sec-temporal-plaindatetime-objects). Ein Temporal.PlainDateTime ist ein
//! Objekt der Klasse
//! [`ObjectClass::Temporal`](crate::heap::ObjectClass::Temporal) mit
//! [`Class::PlainDateTime`] und zehn Numbers: Jahr, Monat, Tag und die
//! Nummer des Kalenders wie bei einem Temporal.PlainDate, danach [[Hour]]
//! bis [[Nanosecond]]. Gerechnet wird in [`mb_temporal::date_time`] und
//! [`mb_temporal::relative`].

use super::duration::{create_duration, to_temporal_duration};
use super::plain_date::{create_plain_date, plain_date_of};
use super::plain_time::{create_plain_time, to_temporal_time};
use super::zoned_date_time::{create_zoned_date_time, plain_date_time_in_zone, zoned_date_time_of};
use super::{
    Class, DATE_KEYS, Required, TIME_KEYS, UnitValue, calendar_date_numbers, calendar_date_of,
    calendar_id_value, create_constructor, create_object, fields_error, get_choice_option,
    get_difference_settings, get_fractional_second_digits_option, get_options_object,
    get_rounding_increment_option, get_rounding_mode_option,
    get_temporal_calendar_identifier_with_iso_default, get_temporal_overflow_option,
    get_temporal_show_calendar_name_option, get_temporal_unit_valued_option,
    is_partial_temporal_object, method, month_code_value, numbers, prepare_calendar_fields,
    range_error, read_overflow, string_units, to_integer_with_truncation,
    to_temporal_calendar_identifier, to_temporal_time_zone, validate_temporal_unit_value,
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
use mb_temporal::calendar::{self, Calendar, Fields, ShowCalendar};
use mb_temporal::date::{self, DateTime, IsoDate};
use mb_temporal::date_time::{self, PlainDateTime};
use mb_temporal::duration::{Precision, seconds_precision};
use mb_temporal::parse::date_time::{Goal, parse_iso_date_time};
use mb_temporal::relative::PlainDate;
use mb_temporal::time::{self, Overflow, Time};
use mb_temporal::unit::{UnitGroup, validate_rounding_increment};
use mb_temporal::zoned::{self, Disambiguation, ZonedDateTime};
use mb_temporal::{RoundingMode, Unit};

static CONSTRUCTOR: Builtin = method("PlainDateTime", 3, plain_date_time_constructor, true);

static CONSTRUCTOR_FUNCTIONS: [Builtin; 2] = [
    method("from", 1, from, false),
    method("compare", 2, compare, false),
];

/// Die Getter in der Reihenfolge der Spezifikation.
static GETTERS: [(&str, Builtin); 22] = [
    (
        "calendarId",
        method("get calendarId", 0, calendar_id, false),
    ),
    ("era", method("get era", 0, era, false)),
    ("eraYear", method("get eraYear", 0, era, false)),
    ("year", method("get year", 0, year, false)),
    ("month", method("get month", 0, month, false)),
    ("monthCode", method("get monthCode", 0, month_code, false)),
    ("day", method("get day", 0, day, false)),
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
    ("dayOfWeek", method("get dayOfWeek", 0, day_of_week, false)),
    ("dayOfYear", method("get dayOfYear", 0, day_of_year, false)),
    (
        "weekOfYear",
        method("get weekOfYear", 0, week_of_year, false),
    ),
    (
        "yearOfWeek",
        method("get yearOfWeek", 0, year_of_week, false),
    ),
    (
        "daysInWeek",
        method("get daysInWeek", 0, days_in_week, false),
    ),
    (
        "daysInMonth",
        method("get daysInMonth", 0, days_in_month, false),
    ),
    (
        "daysInYear",
        method("get daysInYear", 0, days_in_year, false),
    ),
    (
        "monthsInYear",
        method("get monthsInYear", 0, months_in_year, false),
    ),
    (
        "inLeapYear",
        method("get inLeapYear", 0, in_leap_year, false),
    ),
];

/// Die Methoden in der Reihenfolge der Spezifikation.
static FUNCTIONS: [Builtin; 16] = [
    method("with", 1, with, false),
    method("withPlainTime", 0, with_plain_time, false),
    method("withCalendar", 1, with_calendar, false),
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
    method("toZonedDateTime", 1, to_zoned_date_time, false),
    method("toPlainDate", 0, to_plain_date, false),
    method("toPlainTime", 0, to_plain_time, false),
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
        "PlainDateTime",
        &CONSTRUCTOR,
        &CONSTRUCTOR_FUNCTIONS,
        &GETTERS,
        &FUNCTIONS,
        (
            Intrinsic::TemporalPlainDateTime,
            Intrinsic::TemporalPlainDateTimePrototype,
        ),
    )
}

// Daten mit Uhrzeit als Objekte

/// CreateTemporalDateTime: ein RangeError außerhalb von
/// ISODateTimeWithinLimits, sonst ein neues Objekt mit `new_target` oder
/// %Temporal.PlainDateTime% aus `realm`.
pub(super) fn create_plain_date_time<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    plain: PlainDateTime,
    new_target: Option<Local<'_>>,
    realm: RealmId,
) -> Completion<Local<'s>> {
    if !date::date_time_within_limits(plain.date_time) {
        return Err(agent.throw_error(ErrorKind::RangeError));
    }
    let mut numbers = [0.0; 10];
    numbers[..4].copy_from_slice(&calendar_date_numbers(PlainDate {
        date: plain.date_time.date,
        calendar: plain.calendar,
    }));
    numbers[4..].copy_from_slice(&plain.date_time.time.fields());
    create_object(
        agent,
        scope,
        Class::PlainDateTime,
        &numbers,
        new_target,
        Intrinsic::TemporalPlainDateTimePrototype,
        realm,
    )
}

/// Das Datum mit Uhrzeit in `value`, wenn es ein Temporal.PlainDateTime
/// ist.
pub(super) fn plain_date_time_of(agent: &Agent, value: Local<'_>) -> Option<PlainDateTime> {
    let plain = calendar_date_of(agent, value, Class::PlainDateTime)?;
    let numbers = numbers::<10>(agent, value, Class::PlainDateTime)?;
    let mut time = [0.0; 6];
    time.copy_from_slice(&numbers[4..]);
    Some(PlainDateTime {
        date_time: DateTime {
            date: plain.date,
            time: Time::from_fields(time),
        },
        calendar: plain.calendar,
    })
}

/// RequireInternalSlot(*this*, [[InitializedTemporalDateTime]]).
fn this_date_time(agent: &mut Agent, arguments: &BuiltinCall<'_, '_>) -> Completion<PlainDateTime> {
    plain_date_time_of(agent, arguments.this).ok_or_else(|| agent.throw_error(ErrorKind::TypeError))
}

/// Das Datum mit dem Kalender von *this*, für die Getter des Datums.
fn this_date(agent: &mut Agent, arguments: &BuiltinCall<'_, '_>) -> Completion<PlainDate> {
    let plain = this_date_time(agent, arguments)?;
    Ok(PlainDate {
        date: plain.date_time.date,
        calendar: plain.calendar,
    })
}

/// Ein RangeError, wenn das Ergebnis von ToTemporalDateTime außerhalb der
/// Grenzen liegt, wie CreateTemporalDateTime ihn wirft.
fn within_limits(agent: &mut Agent, plain: PlainDateTime) -> Completion<PlainDateTime> {
    if date::date_time_within_limits(plain.date_time) {
        Ok(plain)
    } else {
        Err(agent.throw_error(ErrorKind::RangeError))
    }
}

/// ToTemporalDateTime: `options` ist das Argument, `None`, wenn es fehlt.
pub(super) fn to_temporal_date_time(
    agent: &mut Agent,
    scope: &Scope,
    item: Local<'_>,
    options: Option<Local<'_>>,
) -> Completion<PlainDateTime> {
    if let Some(plain) = plain_date_time_of(agent, item) {
        read_overflow(agent, scope, options)?;
        return Ok(plain);
    }
    if let Some(zoned) = zoned_date_time_of(agent, item) {
        let plain = plain_date_time_in_zone(zoned);
        read_overflow(agent, scope, options)?;
        return within_limits(agent, plain);
    }
    if let Some(plain) = plain_date_of(agent, item) {
        read_overflow(agent, scope, options)?;
        let result = PlainDateTime {
            date_time: DateTime {
                date: plain.date,
                time: Time::MIDNIGHT,
            },
            calendar: plain.calendar,
        };
        return within_limits(agent, result);
    }
    if matches!(agent.heap().get(item).kind(), Kind::Object(_)) {
        let calendar = get_temporal_calendar_identifier_with_iso_default(agent, scope, item)?;
        let mut fields = prepare_calendar_fields(
            agent,
            scope,
            calendar,
            item,
            &DATE_KEYS,
            &TIME_KEYS,
            Required::Fields(&[]),
        )?;
        let overflow = read_overflow(agent, scope, options)?;
        let date_time = date_time::interpret_fields(calendar, &mut fields, overflow)
            .map_err(|error| fields_error(agent, error))?;
        return within_limits(
            agent,
            PlainDateTime {
                date_time,
                calendar,
            },
        );
    }
    let Some(text) = string_units(agent, item) else {
        return Err(agent.throw_error(ErrorKind::TypeError));
    };
    let result = parse_iso_date_time(&text, &[Goal::DateTime { zoned: false }])
        .map_err(|error| range_error(agent, error))?;
    let calendar = Calendar::canonicalize(result.calendar.as_deref().unwrap_or("iso8601"))
        .map_err(|error| range_error(agent, error))?;
    read_overflow(agent, scope, options)?;
    let date = IsoDate {
        year: result.year.unwrap_or(0),
        month: result.month,
        day: result.day,
    };
    within_limits(
        agent,
        PlainDateTime {
            date_time: DateTime {
                date,
                time: result.time.unwrap_or(Time::MIDNIGHT),
            },
            calendar,
        },
    )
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

/// Temporal.PlainDateTime ( isoYear, isoMonth, isoDay [ , hour [ , …
/// [ , calendar ] ] ] ).
fn plain_date_time_constructor<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let Some(new_target) = arguments.new_target else {
        return Err(agent.throw_error(ErrorKind::TypeError));
    };
    let mut fields = [0.0; 9];
    for (index, field) in fields.iter_mut().enumerate() {
        let value = arguments.argument(agent, scope, index);
        if index < 3 || !agent.heap().get(value).is_undefined() {
            *field = to_integer_with_truncation(agent, scope, value)?;
        }
    }
    let calendar = arguments.argument(agent, scope, 9);
    let calendar = if agent.heap().get(calendar).is_undefined() {
        Calendar::Iso8601
    } else {
        let Some(text) = string_units(agent, calendar) else {
            return Err(agent.throw_error(ErrorKind::TypeError));
        };
        Calendar::canonicalize(&String::from_utf16_lossy(&text))
            .map_err(|error| range_error(agent, error))?
    };
    let [
        year,
        month,
        day,
        hour,
        minute,
        second,
        millisecond,
        microsecond,
        nanosecond,
    ] = fields;
    if !date::is_valid(year, month, day) {
        return Err(agent.throw_error(ErrorKind::RangeError));
    }
    let date = date::regulate(year, month, day, Overflow::Reject)
        .map_err(|error| range_error(agent, error))?;
    let time_fields = [hour, minute, second, millisecond, microsecond, nanosecond];
    if !time::is_valid(time_fields) {
        return Err(agent.throw_error(ErrorKind::RangeError));
    }
    create_plain_date_time(
        agent,
        scope,
        PlainDateTime {
            date_time: DateTime {
                date,
                time: Time::from_fields(time_fields),
            },
            calendar,
        },
        Some(new_target),
        arguments.realm,
    )
}

/// Temporal.PlainDateTime.from ( item [ , options ] ).
fn from<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let item = arguments.argument(agent, scope, 0);
    let options = optional_argument(agent, scope, arguments, 1);
    let plain = to_temporal_date_time(agent, scope, item, options)?;
    create_plain_date_time(agent, scope, plain, None, arguments.realm)
}

/// Temporal.PlainDateTime.compare ( one, two ).
fn compare<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let one = arguments.argument(agent, scope, 0);
    let one = to_temporal_date_time(agent, scope, one, None)?;
    let two = arguments.argument(agent, scope, 1);
    let two = to_temporal_date_time(agent, scope, two, None)?;
    Ok(number(
        agent,
        scope,
        f64::from(one.date_time.cmp(&two.date_time) as i8),
    ))
}

// Getter

date_getters!(
    this_date;
    year = |date: IsoDate| date.year as f64,
    month = |date: IsoDate| f64::from(date.month),
    day = |date: IsoDate| f64::from(date.day),
    day_of_week = |date: IsoDate| f64::from(date::day_of_week(date)),
    day_of_year = |date: IsoDate| f64::from(date::day_of_year(date)),
    week_of_year = |date: IsoDate| f64::from(date::week_of_year(date).week),
    year_of_week = |date: IsoDate| date::week_of_year(date).year as f64,
    days_in_week = |_| 7.0,
    days_in_month = |date: IsoDate| f64::from(date::days_in_month(date.year, date.month)),
    days_in_year = |date: IsoDate| f64::from(date::days_in_year(date.year)),
    months_in_year = |_| 12.0,
);

macro_rules! time_getters {
    ($($name:ident = $index:expr),* $(,)?) => {
        $(
            fn $name<'s>(
                agent: &mut Agent,
                scope: &'s Scope,
                arguments: &BuiltinCall<'_, '_>,
            ) -> Completion<Local<'s>> {
                let plain = this_date_time(agent, arguments)?;
                Ok(number(agent, scope, plain.date_time.time.fields()[$index]))
            }
        )*
    };
}

time_getters!(
    hour = 0,
    minute = 1,
    second = 2,
    millisecond = 3,
    microsecond = 4,
    nanosecond = 5,
);

/// get Temporal.PlainDateTime.prototype.calendarId.
fn calendar_id<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_date(agent, arguments)?;
    calendar_id_value(agent, scope, plain)
}

/// get Temporal.PlainDateTime.prototype.era und eraYear: im Kalender
/// iso8601 *undefined*.
fn era<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    this_date_time(agent, arguments)?;
    Ok(agent.heap().local(scope, Value::UNDEFINED))
}

/// get Temporal.PlainDateTime.prototype.monthCode.
fn month_code<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_date(agent, arguments)?;
    month_code_value(agent, scope, plain)
}

/// get Temporal.PlainDateTime.prototype.inLeapYear.
fn in_leap_year<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_date(agent, arguments)?;
    Ok(agent
        .heap()
        .local(scope, Value::boolean(date::is_leap_year(plain.date.year))))
}

// Methoden

/// Die Felder von Datum und Uhrzeit, wie `with` sie zusammenführt.
fn date_time_fields(plain: PlainDateTime) -> Fields {
    let [hour, minute, second, millisecond, microsecond, nanosecond] =
        plain.date_time.time.fields().map(Some);
    Fields {
        hour,
        minute,
        second,
        millisecond,
        microsecond,
        nanosecond,
        ..calendar::date_to_fields(plain.calendar, plain.date_time.date)
    }
}

/// Temporal.PlainDateTime.prototype.with ( temporalDateTimeLike
/// [ , options ] ).
fn with<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_date_time(agent, arguments)?;
    let like = arguments.argument(agent, scope, 0);
    if !is_partial_temporal_object(agent, scope, like)? {
        return Err(agent.throw_error(ErrorKind::TypeError));
    }
    let fields = date_time_fields(plain);
    let partial = prepare_calendar_fields(
        agent,
        scope,
        plain.calendar,
        like,
        &DATE_KEYS,
        &TIME_KEYS,
        Required::Partial,
    )?;
    let mut fields = calendar::merge_fields(plain.calendar, &fields, &partial);
    let options = arguments.argument(agent, scope, 1);
    let options = get_options_object(agent, scope, options)?;
    let overflow = get_temporal_overflow_option(agent, scope, options)?;
    let date_time = date_time::interpret_fields(plain.calendar, &mut fields, overflow)
        .map_err(|error| fields_error(agent, error))?;
    create_plain_date_time(
        agent,
        scope,
        PlainDateTime {
            date_time,
            calendar: plain.calendar,
        },
        None,
        arguments.realm,
    )
}

/// Temporal.PlainDateTime.prototype.withPlainTime ( [ plainTimeLike ] )
/// mit ToTimeRecordOrMidnight.
fn with_plain_time<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_date_time(agent, arguments)?;
    let item = arguments.argument(agent, scope, 0);
    let time = if agent.heap().get(item).is_undefined() {
        Time::MIDNIGHT
    } else {
        to_temporal_time(agent, scope, item, None)?
    };
    create_plain_date_time(
        agent,
        scope,
        PlainDateTime {
            date_time: DateTime {
                date: plain.date_time.date,
                time,
            },
            calendar: plain.calendar,
        },
        None,
        arguments.realm,
    )
}

/// Temporal.PlainDateTime.prototype.withCalendar ( calendarLike ).
fn with_calendar<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_date_time(agent, arguments)?;
    let like = arguments.argument(agent, scope, 0);
    let calendar = to_temporal_calendar_identifier(agent, scope, like)?;
    create_plain_date_time(
        agent,
        scope,
        PlainDateTime { calendar, ..plain },
        None,
        arguments.realm,
    )
}

/// AddDurationToDateTime für `add` und `subtract`.
fn add_duration<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
    subtract: bool,
) -> Completion<Local<'s>> {
    let plain = this_date_time(agent, arguments)?;
    let like = arguments.argument(agent, scope, 0);
    let mut duration = to_temporal_duration(agent, scope, like)?;
    if subtract {
        duration = duration.negated();
    }
    let options = arguments.argument(agent, scope, 1);
    let options = get_options_object(agent, scope, options)?;
    let overflow = get_temporal_overflow_option(agent, scope, options)?;
    let date_time = date_time::add_duration(plain, &duration, overflow)
        .map_err(|error| range_error(agent, error))?;
    create_plain_date_time(
        agent,
        scope,
        PlainDateTime {
            date_time,
            calendar: plain.calendar,
        },
        None,
        arguments.realm,
    )
}

/// Temporal.PlainDateTime.prototype.add ( temporalDurationLike
/// [ , options ] ).
fn add<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    add_duration(agent, scope, arguments, false)
}

/// Temporal.PlainDateTime.prototype.subtract ( temporalDurationLike
/// [ , options ] ).
fn subtract<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    add_duration(agent, scope, arguments, true)
}

/// DifferenceTemporalPlainDateTime für `until` und `since`.
fn difference<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
    since: bool,
) -> Completion<Local<'s>> {
    let plain = this_date_time(agent, arguments)?;
    let other = arguments.argument(agent, scope, 0);
    let other = to_temporal_date_time(agent, scope, other, None)?;
    if plain.calendar != other.calendar {
        return Err(agent.throw_error(ErrorKind::RangeError));
    }
    let options = arguments.argument(agent, scope, 1);
    let options = get_options_object(agent, scope, options)?;
    let settings = get_difference_settings(
        agent,
        scope,
        since,
        options,
        UnitGroup::DateTime,
        &[],
        Unit::Nanosecond,
        Unit::Day,
    )?;
    let mut result = date_time::difference(
        plain.date_time,
        other.date_time,
        plain.calendar,
        settings.largest_unit,
        settings.increment,
        settings.smallest_unit,
        settings.mode,
    )
    .map_err(|error| range_error(agent, error))?;
    if since {
        result = result.negated();
    }
    create_duration(agent, scope, &result, None, arguments.realm)
}

/// Temporal.PlainDateTime.prototype.until ( other [ , options ] ).
fn until<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    difference(agent, scope, arguments, false)
}

/// Temporal.PlainDateTime.prototype.since ( other [ , options ] ).
fn since<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    difference(agent, scope, arguments, true)
}

/// Temporal.PlainDateTime.prototype.round ( roundTo ). Die Optionen werden
/// in alphabetischer Reihenfolge gelesen und einzeln geprüft.
fn round<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_date_time(agent, arguments)?;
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
    validate_temporal_unit_value(
        agent,
        smallest_unit,
        UnitGroup::Time,
        &[UnitValue::Unit(Unit::Day)],
    )?;
    let UnitValue::Unit(smallest_unit) = smallest_unit else {
        return Err(agent.throw_error(ErrorKind::RangeError));
    };
    let (maximum, inclusive) = if smallest_unit == Unit::Day {
        (1, true)
    } else {
        (smallest_unit.maximum_increment().unwrap_or(1), false)
    };
    validate_rounding_increment(increment, maximum, inclusive)
        .map_err(|error| range_error(agent, error))?;
    let result = if smallest_unit == Unit::Nanosecond && increment == 1 {
        plain.date_time
    } else {
        date_time::round(plain.date_time, increment, smallest_unit, mode)
    };
    create_plain_date_time(
        agent,
        scope,
        PlainDateTime {
            date_time: result,
            calendar: plain.calendar,
        },
        None,
        arguments.realm,
    )
}

/// Temporal.PlainDateTime.prototype.equals ( other ).
fn equals<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_date_time(agent, arguments)?;
    let other = arguments.argument(agent, scope, 0);
    let other = to_temporal_date_time(agent, scope, other, None)?;
    Ok(agent.heap().local(scope, Value::boolean(plain == other)))
}

/// Temporal.PlainDateTime.prototype.toString ( [ options ] ).
fn to_string_method<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_date_time(agent, arguments)?;
    let options = arguments.argument(agent, scope, 0);
    let options = get_options_object(agent, scope, options)?;
    let show = get_temporal_show_calendar_name_option(agent, scope, options)?;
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
    let result = date_time::round(plain.date_time, precision.increment, precision.unit, mode);
    if !date::date_time_within_limits(result) {
        return Err(agent.throw_error(ErrorKind::RangeError));
    }
    new_string(
        agent,
        scope,
        &units(&date_time::to_iso_string(
            result,
            plain.calendar,
            precision.precision,
            show,
        )),
    )
}

/// Temporal.PlainDateTime.prototype.toJSON ( ) und, ohne ECMA-402,
/// Temporal.PlainDateTime.prototype.toLocaleString ( ).
fn to_json<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_date_time(agent, arguments)?;
    new_string(
        agent,
        scope,
        &units(&date_time::to_iso_string(
            plain.date_time,
            plain.calendar,
            Precision::Auto,
            ShowCalendar::Auto,
        )),
    )
}

/// Temporal.PlainDateTime.prototype.valueOf ( ): immer ein TypeError; für
/// Vergleiche gibt es Temporal.PlainDateTime.compare.
fn value_of<'s>(
    agent: &mut Agent,
    _scope: &'s Scope,
    _arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    Err(agent.throw_error(ErrorKind::TypeError))
}

/// Temporal.PlainDateTime.prototype.toZonedDateTime ( temporalTimeZoneLike
/// [ , options ] ).
fn to_zoned_date_time<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_date_time(agent, arguments)?;
    let like = arguments.argument(agent, scope, 0);
    let time_zone = to_temporal_time_zone(agent, like)?;
    let options = arguments.argument(agent, scope, 1);
    let options = get_options_object(agent, scope, options)?;
    let disambiguation = get_choice_option(
        agent,
        scope,
        options,
        "disambiguation",
        Disambiguation::from_name,
        Disambiguation::Compatible,
    )?;
    let epoch_nanoseconds =
        zoned::epoch_nanoseconds_for(time_zone, plain.date_time, disambiguation)
            .map_err(|error| range_error(agent, error))?;
    let zoned = ZonedDateTime {
        epoch_nanoseconds,
        time_zone,
        calendar: plain.calendar,
    };
    create_zoned_date_time(agent, scope, zoned, None, arguments.realm)
}

/// Temporal.PlainDateTime.prototype.toPlainDate ( ).
fn to_plain_date<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_date(agent, arguments)?;
    create_plain_date(agent, scope, plain, None, arguments.realm)
}

/// Temporal.PlainDateTime.prototype.toPlainTime ( ).
fn to_plain_time<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_date_time(agent, arguments)?;
    create_plain_time(agent, scope, plain.date_time.time, None, arguments.realm)
}
