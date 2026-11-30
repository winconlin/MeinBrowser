//! %Temporal.PlainDate% und %Temporal.PlainDate.prototype% (Anker
//! sec-temporal-plaindate-objects). Ein Temporal.PlainDate ist ein Objekt
//! der Klasse [`ObjectClass::Temporal`](crate::heap::ObjectClass::Temporal)
//! mit [`Class::PlainDate`], dem Jahr, dem Monat, dem Tag und der Nummer
//! des Kalenders als Numbers. Gerechnet wird in [`mb_temporal::date`],
//! [`mb_temporal::calendar`] und [`mb_temporal::relative`].

use super::duration::{create_duration, to_temporal_duration};
use super::plain_date_time::{create_plain_date_time, plain_date_time_of};
use super::plain_month_day::create_plain_month_day;
use super::plain_time::to_temporal_time;
use super::plain_year_month::create_plain_year_month;
use super::zoned_date_time::{create_zoned_date_time, plain_date_time_in_zone, zoned_date_time_of};
use super::{
    Class, DATE_KEYS, Required, calendar_date_numbers, calendar_date_of, calendar_id_value,
    create_constructor, create_object, fields_error, get_difference_settings, get_options_object,
    get_property, get_temporal_calendar_identifier_with_iso_default, get_temporal_overflow_option,
    get_temporal_show_calendar_name_option, is_object, is_partial_temporal_object, method,
    month_code_value, prepare_calendar_fields, range_error, read_overflow, string_units,
    to_integer_with_truncation, to_temporal_calendar_identifier, to_temporal_time_zone,
};
use crate::agent::{Agent, Completion, ErrorKind};
use crate::builtin::{Builtin, BuiltinCall};
use crate::builtins::string::{new_string, number};
use crate::builtins::units;
use crate::heap::{Local, Scope};
use crate::realm::{Intrinsic, RealmId};
use crate::value::{Kind, Value};
use mb_temporal::calendar::{self, Calendar, ShowCalendar};
use mb_temporal::date::{self, DateTime, IsoDate};
use mb_temporal::date_time::PlainDateTime;
use mb_temporal::duration::from_internal;
use mb_temporal::parse::date_time::{Goal, parse_iso_date_time};
use mb_temporal::relative::{self, InternalDuration, PlainDate, date_duration_without_time};
use mb_temporal::time::Time;
use mb_temporal::unit::UnitGroup;
use mb_temporal::zoned::{self, Disambiguation, ZonedDateTime};
use mb_temporal::{Duration, Unit};

static CONSTRUCTOR: Builtin = method("PlainDate", 3, plain_date_constructor, true);

static CONSTRUCTOR_FUNCTIONS: [Builtin; 2] = [
    method("from", 1, from, false),
    method("compare", 2, compare, false),
];

/// Die Getter in der Reihenfolge der Spezifikation.
static GETTERS: [(&str, Builtin); 16] = [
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
static FUNCTIONS: [Builtin; 15] = [
    method("toPlainYearMonth", 0, to_plain_year_month, false),
    method("toPlainMonthDay", 0, to_plain_month_day, false),
    method("add", 1, add, false),
    method("subtract", 1, subtract, false),
    method("with", 1, with, false),
    method("withCalendar", 1, with_calendar, false),
    method("until", 1, until, false),
    method("since", 1, since, false),
    method("equals", 1, equals, false),
    method("toPlainDateTime", 0, to_plain_date_time, false),
    method("toZonedDateTime", 1, to_zoned_date_time, false),
    method("toString", 0, to_string_method, false),
    method("toLocaleString", 0, to_json, false),
    method("toJSON", 0, to_json, false),
    method("valueOf", 0, value_of, false),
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
        "PlainDate",
        &CONSTRUCTOR,
        &CONSTRUCTOR_FUNCTIONS,
        &GETTERS,
        &FUNCTIONS,
        (
            Intrinsic::TemporalPlainDate,
            Intrinsic::TemporalPlainDatePrototype,
        ),
    )
}

// Daten als Objekte

/// CreateTemporalDate: ein RangeError außerhalb der Grenzen, sonst ein
/// neues Objekt mit `new_target` oder %Temporal.PlainDate% aus `realm`.
pub(super) fn create_plain_date<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    plain: PlainDate,
    new_target: Option<Local<'_>>,
    realm: RealmId,
) -> Completion<Local<'s>> {
    if !date::within_limits(plain.date) {
        return Err(agent.throw_error(ErrorKind::RangeError));
    }
    create_object(
        agent,
        scope,
        Class::PlainDate,
        &calendar_date_numbers(plain),
        new_target,
        Intrinsic::TemporalPlainDatePrototype,
        realm,
    )
}

/// Das Datum in `value`, wenn es ein Temporal.PlainDate ist.
pub(super) fn plain_date_of(agent: &Agent, value: Local<'_>) -> Option<PlainDate> {
    calendar_date_of(agent, value, Class::PlainDate)
}

/// RequireInternalSlot(*this*, [[InitializedTemporalDate]]).
fn this_date(agent: &mut Agent, arguments: &BuiltinCall<'_, '_>) -> Completion<PlainDate> {
    plain_date_of(agent, arguments.this).ok_or_else(|| agent.throw_error(ErrorKind::TypeError))
}

/// ToTemporalDate: `options` ist das Argument, `None`, wenn es fehlt.
pub(super) fn to_temporal_date(
    agent: &mut Agent,
    scope: &Scope,
    item: Local<'_>,
    options: Option<Local<'_>>,
) -> Completion<PlainDate> {
    if let Some(plain) = plain_date_of(agent, item) {
        read_overflow(agent, scope, options)?;
        return Ok(plain);
    }
    if let Some(zoned) = zoned_date_time_of(agent, item) {
        let plain = plain_date_time_in_zone(zoned);
        read_overflow(agent, scope, options)?;
        return Ok(PlainDate {
            date: plain.date_time.date,
            calendar: plain.calendar,
        });
    }
    if let Some(plain) = plain_date_time_of(agent, item) {
        read_overflow(agent, scope, options)?;
        return Ok(PlainDate {
            date: plain.date_time.date,
            calendar: plain.calendar,
        });
    }
    if matches!(agent.heap().get(item).kind(), Kind::Object(_)) {
        let calendar = get_temporal_calendar_identifier_with_iso_default(agent, scope, item)?;
        let mut fields = prepare_calendar_fields(
            agent,
            scope,
            calendar,
            item,
            &DATE_KEYS,
            &[],
            Required::Fields(&[]),
        )?;
        let overflow = read_overflow(agent, scope, options)?;
        let date = calendar::date_from_fields(calendar, &mut fields, overflow)
            .map_err(|error| fields_error(agent, error))?;
        return Ok(PlainDate { date, calendar });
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
    if !date::within_limits(date) {
        return Err(agent.throw_error(ErrorKind::RangeError));
    }
    Ok(PlainDate { date, calendar })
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

/// Temporal.PlainDate ( isoYear, isoMonth, isoDay [ , calendar ] ).
fn plain_date_constructor<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let Some(new_target) = arguments.new_target else {
        return Err(agent.throw_error(ErrorKind::TypeError));
    };
    let mut fields = [0.0; 3];
    for (index, field) in fields.iter_mut().enumerate() {
        let value = arguments.argument(agent, scope, index);
        *field = to_integer_with_truncation(agent, scope, value)?;
    }
    let calendar = arguments.argument(agent, scope, 3);
    let calendar = if agent.heap().get(calendar).is_undefined() {
        Calendar::Iso8601
    } else {
        let Some(text) = string_units(agent, calendar) else {
            return Err(agent.throw_error(ErrorKind::TypeError));
        };
        Calendar::canonicalize(&String::from_utf16_lossy(&text))
            .map_err(|error| range_error(agent, error))?
    };
    let [year, month, day] = fields;
    if !date::is_valid(year, month, day) {
        return Err(agent.throw_error(ErrorKind::RangeError));
    }
    let date = date::regulate(year, month, day, mb_temporal::time::Overflow::Reject)
        .map_err(|error| range_error(agent, error))?;
    create_plain_date(
        agent,
        scope,
        PlainDate { date, calendar },
        Some(new_target),
        arguments.realm,
    )
}

/// Temporal.PlainDate.from ( item [ , options ] ).
fn from<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let item = arguments.argument(agent, scope, 0);
    let options = optional_argument(agent, scope, arguments, 1);
    let plain = to_temporal_date(agent, scope, item, options)?;
    create_plain_date(agent, scope, plain, None, arguments.realm)
}

/// Temporal.PlainDate.compare ( one, two ).
fn compare<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let one = arguments.argument(agent, scope, 0);
    let one = to_temporal_date(agent, scope, one, None)?;
    let two = arguments.argument(agent, scope, 1);
    let two = to_temporal_date(agent, scope, two, None)?;
    Ok(number(
        agent,
        scope,
        f64::from(one.date.cmp(&two.date) as i8),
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

/// get Temporal.PlainDate.prototype.calendarId.
fn calendar_id<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_date(agent, arguments)?;
    calendar_id_value(agent, scope, plain)
}

/// get Temporal.PlainDate.prototype.era und eraYear: im Kalender iso8601
/// *undefined*.
fn era<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    this_date(agent, arguments)?;
    Ok(agent.heap().local(scope, Value::UNDEFINED))
}

/// get Temporal.PlainDate.prototype.monthCode.
fn month_code<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_date(agent, arguments)?;
    month_code_value(agent, scope, plain)
}

/// get Temporal.PlainDate.prototype.inLeapYear.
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

/// Temporal.PlainDate.prototype.toPlainYearMonth ( ).
fn to_plain_year_month<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_date(agent, arguments)?;
    let mut fields = calendar::date_to_fields(plain.calendar, plain.date);
    let date = calendar::year_month_from_fields(
        plain.calendar,
        &mut fields,
        mb_temporal::time::Overflow::Constrain,
    )
    .map_err(|error| fields_error(agent, error))?;
    create_plain_year_month(
        agent,
        scope,
        PlainDate {
            date,
            calendar: plain.calendar,
        },
        None,
        arguments.realm,
    )
}

/// Temporal.PlainDate.prototype.toPlainMonthDay ( ).
fn to_plain_month_day<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_date(agent, arguments)?;
    let mut fields = calendar::date_to_fields(plain.calendar, plain.date);
    let date = calendar::month_day_from_fields(
        plain.calendar,
        &mut fields,
        mb_temporal::time::Overflow::Constrain,
    )
    .map_err(|error| fields_error(agent, error))?;
    create_plain_month_day(
        agent,
        scope,
        PlainDate {
            date,
            calendar: plain.calendar,
        },
        None,
        arguments.realm,
    )
}

/// Temporal.PlainDate.prototype.toPlainDateTime ( [ temporalTime ] ) mit
/// ToTimeRecordOrMidnight.
fn to_plain_date_time<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_date(agent, arguments)?;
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
                date: plain.date,
                time,
            },
            calendar: plain.calendar,
        },
        None,
        arguments.realm,
    )
}

/// Temporal.PlainDate.prototype.toZonedDateTime ( item ): `item` ist eine
/// Zeitzone oder ein Objekt mit `timeZone` und `plainTime`.
fn to_zoned_date_time<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_date(agent, arguments)?;
    let item = arguments.argument(agent, scope, 0);
    let (time_zone, time) = if is_object(agent, item) {
        let like = get_property(agent, scope, item, "timeZone")?;
        if agent.heap().get(like).is_undefined() {
            (to_temporal_time_zone(agent, item)?, None)
        } else {
            let time_zone = to_temporal_time_zone(agent, like)?;
            let time = get_property(agent, scope, item, "plainTime")?;
            (time_zone, Some(time))
        }
    } else {
        (to_temporal_time_zone(agent, item)?, None)
    };
    let time = match time {
        Some(time) if !agent.heap().get(time).is_undefined() => {
            Some(to_temporal_time(agent, scope, time, None)?)
        }
        _ => None,
    };
    let epoch_nanoseconds = match time {
        None => zoned::start_of_day(time_zone, plain.date),
        Some(time) => {
            let date_time = DateTime {
                date: plain.date,
                time,
            };
            if !date::date_time_within_limits(date_time) {
                return Err(agent.throw_error(ErrorKind::RangeError));
            }
            zoned::epoch_nanoseconds_for(time_zone, date_time, Disambiguation::Compatible)
        }
    }
    .map_err(|error| range_error(agent, error))?;
    let zoned = ZonedDateTime {
        epoch_nanoseconds,
        time_zone,
        calendar: plain.calendar,
    };
    create_zoned_date_time(agent, scope, zoned, None, arguments.realm)
}

/// AddDurationToDate für `add` und `subtract`.
fn add_duration<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
    subtract: bool,
) -> Completion<Local<'s>> {
    let plain = this_date(agent, arguments)?;
    let like = arguments.argument(agent, scope, 0);
    let mut duration = to_temporal_duration(agent, scope, like)?;
    if subtract {
        duration = duration.negated();
    }
    let date_duration = date_duration_without_time(&duration);
    let options = arguments.argument(agent, scope, 1);
    let options = get_options_object(agent, scope, options)?;
    let overflow = get_temporal_overflow_option(agent, scope, options)?;
    let date = relative::add_date(plain.calendar, plain.date, &date_duration, overflow)
        .map_err(|error| range_error(agent, error))?;
    create_plain_date(
        agent,
        scope,
        PlainDate {
            date,
            calendar: plain.calendar,
        },
        None,
        arguments.realm,
    )
}

/// Temporal.PlainDate.prototype.add ( temporalDurationLike [ , options ] ).
fn add<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    add_duration(agent, scope, arguments, false)
}

/// Temporal.PlainDate.prototype.subtract ( temporalDurationLike [ , options ] ).
fn subtract<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    add_duration(agent, scope, arguments, true)
}

/// Temporal.PlainDate.prototype.with ( temporalDateLike [ , options ] ).
fn with<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_date(agent, arguments)?;
    let like = arguments.argument(agent, scope, 0);
    if !is_partial_temporal_object(agent, scope, like)? {
        return Err(agent.throw_error(ErrorKind::TypeError));
    }
    let fields = calendar::date_to_fields(plain.calendar, plain.date);
    let partial = prepare_calendar_fields(
        agent,
        scope,
        plain.calendar,
        like,
        &DATE_KEYS,
        &[],
        Required::Partial,
    )?;
    let mut fields = calendar::merge_fields(plain.calendar, &fields, &partial);
    let options = arguments.argument(agent, scope, 1);
    let options = get_options_object(agent, scope, options)?;
    let overflow = get_temporal_overflow_option(agent, scope, options)?;
    let date = calendar::date_from_fields(plain.calendar, &mut fields, overflow)
        .map_err(|error| fields_error(agent, error))?;
    create_plain_date(
        agent,
        scope,
        PlainDate {
            date,
            calendar: plain.calendar,
        },
        None,
        arguments.realm,
    )
}

/// Temporal.PlainDate.prototype.withCalendar ( calendarLike ).
fn with_calendar<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_date(agent, arguments)?;
    let like = arguments.argument(agent, scope, 0);
    let calendar = to_temporal_calendar_identifier(agent, scope, like)?;
    create_plain_date(
        agent,
        scope,
        PlainDate {
            date: plain.date,
            calendar,
        },
        None,
        arguments.realm,
    )
}

/// DifferenceTemporalPlainDate für `until` und `since`.
fn difference<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
    since: bool,
) -> Completion<Local<'s>> {
    let plain = this_date(agent, arguments)?;
    let other = arguments.argument(agent, scope, 0);
    let other = to_temporal_date(agent, scope, other, None)?;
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
        UnitGroup::Date,
        &[],
        Unit::Day,
        Unit::Day,
    )?;
    if plain.date == other.date {
        return create_duration(agent, scope, &Duration::default(), None, arguments.realm);
    }
    let date_difference = relative::date_until(
        plain.calendar,
        plain.date,
        other.date,
        settings.largest_unit,
    );
    let mut internal = InternalDuration {
        date: date_difference,
        time: 0,
    };
    if settings.smallest_unit != Unit::Day || settings.increment != 1 {
        let start = DateTime {
            date: plain.date,
            time: Time::MIDNIGHT,
        };
        let end = DateTime {
            date: other.date,
            time: Time::MIDNIGHT,
        };
        internal = relative::round_relative(
            internal,
            date::utc_epoch_nanoseconds(start),
            date::utc_epoch_nanoseconds(end),
            start,
            plain.calendar,
            settings.largest_unit,
            settings.increment,
            settings.smallest_unit,
            settings.mode,
        )
        .map_err(|error| range_error(agent, error))?;
    }
    let mut result = from_internal(internal.date, internal.time, Unit::Day)
        .map_err(|error| range_error(agent, error))?;
    if since {
        result = result.negated();
    }
    create_duration(agent, scope, &result, None, arguments.realm)
}

/// Temporal.PlainDate.prototype.until ( other [ , options ] ).
fn until<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    difference(agent, scope, arguments, false)
}

/// Temporal.PlainDate.prototype.since ( other [ , options ] ).
fn since<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    difference(agent, scope, arguments, true)
}

/// Temporal.PlainDate.prototype.equals ( other ).
fn equals<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_date(agent, arguments)?;
    let other = arguments.argument(agent, scope, 0);
    let other = to_temporal_date(agent, scope, other, None)?;
    Ok(agent.heap().local(scope, Value::boolean(plain == other)))
}

/// TemporalDateToString.
fn date_to_string(plain: PlainDate, show: ShowCalendar) -> String {
    format!(
        "{}{}",
        plain.date.to_iso_string(),
        calendar::format_annotation(plain.calendar, show)
    )
}

/// Temporal.PlainDate.prototype.toString ( [ options ] ).
fn to_string_method<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_date(agent, arguments)?;
    let options = arguments.argument(agent, scope, 0);
    let options = get_options_object(agent, scope, options)?;
    let show = get_temporal_show_calendar_name_option(agent, scope, options)?;
    new_string(agent, scope, &units(&date_to_string(plain, show)))
}

/// Temporal.PlainDate.prototype.toJSON ( ) und, ohne ECMA-402,
/// Temporal.PlainDate.prototype.toLocaleString ( ).
fn to_json<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_date(agent, arguments)?;
    new_string(
        agent,
        scope,
        &units(&date_to_string(plain, ShowCalendar::Auto)),
    )
}

/// Temporal.PlainDate.prototype.valueOf ( ): immer ein TypeError; für
/// Vergleiche gibt es Temporal.PlainDate.compare.
fn value_of<'s>(
    agent: &mut Agent,
    _scope: &'s Scope,
    _arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    Err(agent.throw_error(ErrorKind::TypeError))
}
