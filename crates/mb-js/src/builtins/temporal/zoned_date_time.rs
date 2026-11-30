//! %Temporal.ZonedDateTime% und %Temporal.ZonedDateTime.prototype% (Anker
//! sec-temporal-zoneddatetime-objects). Ein Temporal.ZonedDateTime ist ein
//! Objekt der Klasse
//! [`ObjectClass::Temporal`](crate::heap::ObjectClass::Temporal) mit
//! [`Class::ZonedDateTime`] und vier Numbers: [[EpochNanoseconds]] als
//! ganze Sekunden und Nanosekunden darin wie bei einem Temporal.Instant,
//! die Zeitzone als Zahl ([`TimeZone::code`]) und die Nummer des
//! Kalenders. Gerechnet wird in [`mb_temporal::zoned`].
//!
//! `until` und `since` kamen mit Teil 16e-2.

use super::duration::{create_duration, to_temporal_duration};
use super::instant::{create_instant, i128_to_bigint, to_epoch_nanoseconds};
use super::plain_date::create_plain_date;
use super::plain_date_time::create_plain_date_time;
use super::plain_time::{create_plain_time, to_temporal_time};
use super::{
    Class, DATE_KEYS, Required, UnitValue, calendar_id_value, create_constructor, create_object,
    fields_error, get_choice_option, get_difference_settings, get_fractional_second_digits_option,
    get_options_object, get_rounding_increment_option, get_rounding_mode_option, get_string_option,
    get_temporal_calendar_identifier_with_iso_default, get_temporal_overflow_option,
    get_temporal_show_calendar_name_option, get_temporal_unit_valued_option, is_object,
    is_partial_temporal_object, method, month_code_value, numbers, prepare_calendar_fields,
    range_error, string_units, to_temporal_calendar_identifier, to_temporal_time_zone,
    validate_temporal_unit_value,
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
use mb_temporal::calendar::{self, Calendar, FieldKey, Fields};
use mb_temporal::date::{self, DateTime, IsoDate};
use mb_temporal::date_time::{self, PlainDateTime};
use mb_temporal::duration::seconds_precision;
use mb_temporal::instant;
use mb_temporal::parse::date_time::{
    Goal, offset_has_seconds, parse_iso_date_time, parse_offset_nanoseconds,
};
use mb_temporal::relative::PlainDate;
use mb_temporal::time::Overflow;
use mb_temporal::time_zone::{TimeZone, format_utc_offset_nanoseconds};
use mb_temporal::unit::{UnitGroup, validate_rounding_increment};
use mb_temporal::zoned::{
    self, Disambiguation, OffsetBehaviour, OffsetOption, ShowOffset, ShowTimeZone, ToStringOptions,
    ZonedDateTime,
};
use mb_temporal::{RoundingMode, Unit};

static CONSTRUCTOR: Builtin = method("ZonedDateTime", 2, zoned_date_time_constructor, true);

static CONSTRUCTOR_FUNCTIONS: [Builtin; 2] = [
    method("from", 1, from, false),
    method("compare", 2, compare, false),
];

/// Die Getter in der Reihenfolge der Spezifikation.
static GETTERS: [(&str, Builtin); 28] = [
    (
        "calendarId",
        method("get calendarId", 0, calendar_id, false),
    ),
    (
        "timeZoneId",
        method("get timeZoneId", 0, time_zone_id, false),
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
    (
        "epochMilliseconds",
        method("get epochMilliseconds", 0, epoch_milliseconds, false),
    ),
    (
        "epochNanoseconds",
        method("get epochNanoseconds", 0, epoch_nanoseconds, false),
    ),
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
        "hoursInDay",
        method("get hoursInDay", 0, hours_in_day, false),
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
    (
        "offsetNanoseconds",
        method("get offsetNanoseconds", 0, offset_nanoseconds, false),
    ),
    ("offset", method("get offset", 0, offset, false)),
];

/// Die Methoden in der Reihenfolge der Spezifikation.
static FUNCTIONS: [Builtin; 20] = [
    method("with", 1, with, false),
    method("withPlainTime", 0, with_plain_time, false),
    method("withTimeZone", 1, with_time_zone, false),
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
    method("startOfDay", 0, start_of_day, false),
    method("getTimeZoneTransition", 1, get_time_zone_transition, false),
    method("toInstant", 0, to_instant, false),
    method("toPlainDate", 0, to_plain_date, false),
    method("toPlainTime", 0, to_plain_time, false),
    method("toPlainDateTime", 0, to_plain_date_time, false),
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
        "ZonedDateTime",
        &CONSTRUCTOR,
        &CONSTRUCTOR_FUNCTIONS,
        &GETTERS,
        &FUNCTIONS,
        (
            Intrinsic::TemporalZonedDateTime,
            Intrinsic::TemporalZonedDateTimePrototype,
        ),
    )
}

// Daten mit Uhrzeit und Zeitzone als Objekte

/// CreateTemporalZonedDateTime: ein neues Objekt mit dem gültigen
/// Zeitpunkt, mit `new_target` oder %Temporal.ZonedDateTime% aus `realm`.
pub(super) fn create_zoned_date_time<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    zoned: ZonedDateTime,
    new_target: Option<Local<'_>>,
    realm: RealmId,
) -> Completion<Local<'s>> {
    let [seconds, nanoseconds] = instant::to_parts(zoned.epoch_nanoseconds);
    create_object(
        agent,
        scope,
        Class::ZonedDateTime,
        &[
            seconds,
            nanoseconds,
            zoned.time_zone.code(),
            f64::from(zoned.calendar.index()),
        ],
        new_target,
        Intrinsic::TemporalZonedDateTimePrototype,
        realm,
    )
}

/// Das Datum mit Uhrzeit und Zeitzone in `value`, wenn es ein
/// Temporal.ZonedDateTime ist.
pub(super) fn zoned_date_time_of(agent: &Agent, value: Local<'_>) -> Option<ZonedDateTime> {
    let [seconds, nanoseconds, time_zone, calendar] =
        numbers::<4>(agent, value, Class::ZonedDateTime)?;
    Some(ZonedDateTime {
        epoch_nanoseconds: instant::from_parts([seconds, nanoseconds]),
        time_zone: TimeZone::from_code(time_zone)?,
        calendar: Calendar::from_index(calendar as u8)?,
    })
}

/// RequireInternalSlot(*this*, [[InitializedTemporalZonedDateTime]]).
fn this_zoned(agent: &mut Agent, arguments: &BuiltinCall<'_, '_>) -> Completion<ZonedDateTime> {
    zoned_date_time_of(agent, arguments.this).ok_or_else(|| agent.throw_error(ErrorKind::TypeError))
}

/// Datum und Uhrzeit von *this* in seiner Zeitzone (GetISODateTimeFor).
fn this_date_time(agent: &mut Agent, arguments: &BuiltinCall<'_, '_>) -> Completion<DateTime> {
    let zoned = this_zoned(agent, arguments)?;
    Ok(zoned::date_time_for(
        zoned.time_zone,
        zoned.epoch_nanoseconds,
    ))
}

/// Das Datum mit dem Kalender von *this* in seiner Zeitzone, für die
/// Getter des Datums.
fn this_date(agent: &mut Agent, arguments: &BuiltinCall<'_, '_>) -> Completion<PlainDate> {
    let zoned = this_zoned(agent, arguments)?;
    Ok(PlainDate {
        date: zoned::date_time_for(zoned.time_zone, zoned.epoch_nanoseconds).date,
        calendar: zoned.calendar,
    })
}

/// Datum und Uhrzeit eines Temporal.ZonedDateTime in seiner Zeitzone mit
/// seinem Kalender, wie ToTemporalDate, ToTemporalTime und
/// ToTemporalDateTime es lesen.
pub(super) fn plain_date_time_in_zone(zoned: ZonedDateTime) -> PlainDateTime {
    PlainDateTime {
        date_time: zoned::date_time_for(zoned.time_zone, zoned.epoch_nanoseconds),
        calendar: zoned.calendar,
    }
}

/// GetOptionsObject, GetTemporalDisambiguationOption,
/// GetTemporalOffsetOption mit `fallback` und GetTemporalOverflowOption in
/// dieser (alphabetischen) Reihenfolge. Für *undefined* und ein fehlendes
/// Argument gibt es nichts zu lesen.
fn read_zoned_options(
    agent: &mut Agent,
    scope: &Scope,
    options: Option<Local<'_>>,
    fallback: OffsetOption,
) -> Completion<(Disambiguation, OffsetOption, Overflow)> {
    let options = match options {
        Some(options) if !agent.heap().get(options).is_undefined() => options,
        _ => return Ok((Disambiguation::Compatible, fallback, Overflow::Constrain)),
    };
    let options = get_options_object(agent, scope, options)?;
    let disambiguation = get_choice_option(
        agent,
        scope,
        options,
        "disambiguation",
        Disambiguation::from_name,
        Disambiguation::Compatible,
    )?;
    let offset = get_choice_option(
        agent,
        scope,
        options,
        "offset",
        OffsetOption::from_name,
        fallback,
    )?;
    let overflow = get_temporal_overflow_option(agent, scope, options)?;
    Ok((disambiguation, offset, overflow))
}

/// Die Felder der Uhrzeit mit dem Abstand, die ToTemporalZonedDateTime und
/// `with` lesen; ToTemporalZonedDateTime liest dazu die Zeitzone.
const ZONED_KEYS: [FieldKey; 8] = [
    FieldKey::Hour,
    FieldKey::Minute,
    FieldKey::Second,
    FieldKey::Millisecond,
    FieldKey::Microsecond,
    FieldKey::Nanosecond,
    FieldKey::Offset,
    FieldKey::TimeZone,
];

/// Die Zeitzone aus dem Feld `timeZone`, das PrepareCalendarFields mit
/// ToTemporalTimeZoneIdentifier gelesen hat.
fn field_time_zone(agent: &mut Agent, fields: &Fields) -> Completion<TimeZone> {
    let Some(identifier) = &fields.time_zone else {
        return Err(agent.throw_error(ErrorKind::TypeError));
    };
    TimeZone::from_identifier(&units(identifier)).map_err(|error| range_error(agent, error))
}

/// ParseDateTimeUTCOffset für ein Feld `offset`, das PrepareCalendarFields
/// schon geprüft hat.
fn field_offset(agent: &mut Agent, offset: &str) -> Completion<i64> {
    parse_offset_nanoseconds(&units(offset)).map_err(|error| range_error(agent, error))
}

/// ToTemporalZonedDateTime: `options` ist das Argument, `None`, wenn es
/// fehlt.
pub(super) fn to_temporal_zoned_date_time(
    agent: &mut Agent,
    scope: &Scope,
    item: Local<'_>,
    options: Option<Local<'_>>,
) -> Completion<ZonedDateTime> {
    if let Some(zoned) = zoned_date_time_of(agent, item) {
        read_zoned_options(agent, scope, options, OffsetOption::Reject)?;
        return Ok(zoned);
    }
    if is_object(agent, item) {
        let calendar = get_temporal_calendar_identifier_with_iso_default(agent, scope, item)?;
        let mut fields = prepare_calendar_fields(
            agent,
            scope,
            calendar,
            item,
            &DATE_KEYS,
            &ZONED_KEYS,
            Required::Fields(&[FieldKey::TimeZone]),
        )?;
        let time_zone = field_time_zone(agent, &fields)?;
        let offset = fields.offset.clone();
        let (disambiguation, option, overflow) =
            read_zoned_options(agent, scope, options, OffsetOption::Reject)?;
        let date_time = date_time::interpret_fields(calendar, &mut fields, overflow)
            .map_err(|error| fields_error(agent, error))?;
        let (behaviour, offset) = match offset {
            Some(offset) => (OffsetBehaviour::Option, field_offset(agent, &offset)?),
            None => (OffsetBehaviour::Wall, 0),
        };
        let epoch_nanoseconds = zoned::interpret_offset(
            date_time.date,
            Some(date_time.time),
            behaviour,
            offset,
            time_zone,
            disambiguation,
            option,
            false,
        )
        .map_err(|error| range_error(agent, error))?;
        return Ok(ZonedDateTime {
            epoch_nanoseconds,
            time_zone,
            calendar,
        });
    }
    let Some(text) = string_units(agent, item) else {
        return Err(agent.throw_error(ErrorKind::TypeError));
    };
    let result = parse_iso_date_time(&text, &[Goal::DateTime { zoned: true }])
        .map_err(|error| range_error(agent, error))?;
    let Some(annotation) = &result.time_zone.annotation else {
        return Err(agent.throw_error(ErrorKind::RangeError));
    };
    let time_zone =
        TimeZone::from_string(&units(annotation)).map_err(|error| range_error(agent, error))?;
    let calendar = Calendar::canonicalize(result.calendar.as_deref().unwrap_or("iso8601"))
        .map_err(|error| range_error(agent, error))?;
    let offset_text = result.time_zone.offset.as_deref().map(units);
    let match_minutes = !offset_text.as_deref().is_some_and(offset_has_seconds);
    let (disambiguation, option, _) =
        read_zoned_options(agent, scope, options, OffsetOption::Reject)?;
    let date = IsoDate {
        year: result.year.unwrap_or(0),
        month: result.month,
        day: result.day,
    };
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
    let epoch_nanoseconds = zoned::interpret_offset(
        date,
        result.time,
        behaviour,
        offset,
        time_zone,
        disambiguation,
        option,
        match_minutes,
    )
    .map_err(|error| range_error(agent, error))?;
    Ok(ZonedDateTime {
        epoch_nanoseconds,
        time_zone,
        calendar,
    })
}

// Der Konstruktor und seine Funktionen

/// Temporal.ZonedDateTime ( epochNanoseconds, timeZone [ , calendar ] ).
fn zoned_date_time_constructor<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let Some(new_target) = arguments.new_target else {
        return Err(agent.throw_error(ErrorKind::TypeError));
    };
    let value = arguments.argument(agent, scope, 0);
    let epoch_nanoseconds = to_epoch_nanoseconds(agent, scope, value)?;
    let time_zone = arguments.argument(agent, scope, 1);
    let Some(time_zone) = string_units(agent, time_zone) else {
        return Err(agent.throw_error(ErrorKind::TypeError));
    };
    let time_zone =
        TimeZone::from_identifier(&time_zone).map_err(|error| range_error(agent, error))?;
    let calendar = arguments.argument(agent, scope, 2);
    let calendar = if agent.heap().get(calendar).is_undefined() {
        Calendar::Iso8601
    } else {
        let Some(text) = string_units(agent, calendar) else {
            return Err(agent.throw_error(ErrorKind::TypeError));
        };
        Calendar::canonicalize(&String::from_utf16_lossy(&text))
            .map_err(|error| range_error(agent, error))?
    };
    create_zoned_date_time(
        agent,
        scope,
        ZonedDateTime {
            epoch_nanoseconds,
            time_zone,
            calendar,
        },
        Some(new_target),
        arguments.realm,
    )
}

/// Temporal.ZonedDateTime.from ( item [ , options ] ).
fn from<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let item = arguments.argument(agent, scope, 0);
    let options = arguments.argument(agent, scope, 1);
    let zoned = to_temporal_zoned_date_time(agent, scope, item, Some(options))?;
    create_zoned_date_time(agent, scope, zoned, None, arguments.realm)
}

/// Temporal.ZonedDateTime.compare ( one, two ).
fn compare<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let one = arguments.argument(agent, scope, 0);
    let one = to_temporal_zoned_date_time(agent, scope, one, None)?;
    let two = arguments.argument(agent, scope, 1);
    let two = to_temporal_zoned_date_time(agent, scope, two, None)?;
    Ok(number(
        agent,
        scope,
        f64::from(one.epoch_nanoseconds.cmp(&two.epoch_nanoseconds) as i8),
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
                let date_time = this_date_time(agent, arguments)?;
                Ok(number(agent, scope, date_time.time.fields()[$index]))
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

/// get Temporal.ZonedDateTime.prototype.calendarId.
fn calendar_id<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_date(agent, arguments)?;
    calendar_id_value(agent, scope, plain)
}

/// get Temporal.ZonedDateTime.prototype.timeZoneId.
fn time_zone_id<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let zoned = this_zoned(agent, arguments)?;
    new_string(agent, scope, &units(&zoned.time_zone.identifier()))
}

/// get Temporal.ZonedDateTime.prototype.era und eraYear: im Kalender
/// iso8601 *undefined*.
fn era<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    this_zoned(agent, arguments)?;
    Ok(agent.heap().local(scope, Value::UNDEFINED))
}

/// get Temporal.ZonedDateTime.prototype.monthCode.
fn month_code<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_date(agent, arguments)?;
    month_code_value(agent, scope, plain)
}

/// get Temporal.ZonedDateTime.prototype.inLeapYear.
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

/// get Temporal.ZonedDateTime.prototype.epochMilliseconds.
fn epoch_milliseconds<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let zoned = this_zoned(agent, arguments)?;
    Ok(number(
        agent,
        scope,
        instant::epoch_milliseconds(zoned.epoch_nanoseconds),
    ))
}

/// get Temporal.ZonedDateTime.prototype.epochNanoseconds.
fn epoch_nanoseconds<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let zoned = this_zoned(agent, arguments)?;
    i128_to_bigint(agent, scope, zoned.epoch_nanoseconds)
}

/// get Temporal.ZonedDateTime.prototype.hoursInDay.
fn hours_in_day<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let zoned = this_zoned(agent, arguments)?;
    let hours = zoned::hours_in_day(zoned).map_err(|error| range_error(agent, error))?;
    Ok(number(agent, scope, hours))
}

/// get Temporal.ZonedDateTime.prototype.offsetNanoseconds.
fn offset_nanoseconds<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let zoned = this_zoned(agent, arguments)?;
    Ok(number(
        agent,
        scope,
        zoned.time_zone.offset_nanoseconds() as f64,
    ))
}

/// get Temporal.ZonedDateTime.prototype.offset.
fn offset<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let zoned = this_zoned(agent, arguments)?;
    let text = format_utc_offset_nanoseconds(zoned.time_zone.offset_nanoseconds());
    new_string(agent, scope, &units(&text))
}

// Methoden

/// Ein neues Objekt mit dem Zeitpunkt `epoch_nanoseconds`, der Zeitzone
/// und dem Kalender von `zoned`.
fn create_moved<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    zoned: ZonedDateTime,
    epoch_nanoseconds: i128,
    realm: RealmId,
) -> Completion<Local<'s>> {
    create_zoned_date_time(
        agent,
        scope,
        ZonedDateTime {
            epoch_nanoseconds,
            ..zoned
        },
        None,
        realm,
    )
}

/// Temporal.ZonedDateTime.prototype.with ( temporalZonedDateTimeLike
/// [ , options ] ).
fn with<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let zoned = this_zoned(agent, arguments)?;
    let like = arguments.argument(agent, scope, 0);
    if !is_partial_temporal_object(agent, scope, like)? {
        return Err(agent.throw_error(ErrorKind::TypeError));
    }
    let date_time = zoned::date_time_for(zoned.time_zone, zoned.epoch_nanoseconds);
    let [hour, minute, second, millisecond, microsecond, nanosecond] =
        date_time.time.fields().map(Some);
    let fields = Fields {
        hour,
        minute,
        second,
        millisecond,
        microsecond,
        nanosecond,
        offset: Some(format_utc_offset_nanoseconds(
            zoned.time_zone.offset_nanoseconds(),
        )),
        ..calendar::date_to_fields(zoned.calendar, date_time.date)
    };
    let partial = prepare_calendar_fields(
        agent,
        scope,
        zoned.calendar,
        like,
        &DATE_KEYS,
        &ZONED_KEYS[..7],
        Required::Partial,
    )?;
    let mut fields = calendar::merge_fields(zoned.calendar, &fields, &partial);
    let options = arguments.argument(agent, scope, 1);
    let options = get_options_object(agent, scope, options)?;
    let (disambiguation, option, overflow) =
        read_zoned_options(agent, scope, Some(options), OffsetOption::Prefer)?;
    let result = date_time::interpret_fields(zoned.calendar, &mut fields, overflow)
        .map_err(|error| fields_error(agent, error))?;
    let offset = fields.offset.clone().unwrap_or_default();
    let offset = field_offset(agent, &offset)?;
    let epoch_nanoseconds = zoned::interpret_offset(
        result.date,
        Some(result.time),
        OffsetBehaviour::Option,
        offset,
        zoned.time_zone,
        disambiguation,
        option,
        false,
    )
    .map_err(|error| range_error(agent, error))?;
    create_moved(agent, scope, zoned, epoch_nanoseconds, arguments.realm)
}

/// Temporal.ZonedDateTime.prototype.withPlainTime ( [ plainTimeLike ] ):
/// ohne Argument der Anfang des Tags.
fn with_plain_time<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let zoned = this_zoned(agent, arguments)?;
    let date_time = zoned::date_time_for(zoned.time_zone, zoned.epoch_nanoseconds);
    let item = arguments.argument(agent, scope, 0);
    let epoch_nanoseconds = if agent.heap().get(item).is_undefined() {
        zoned::start_of_day(zoned.time_zone, date_time.date)
    } else {
        let time = to_temporal_time(agent, scope, item, None)?;
        zoned::epoch_nanoseconds_for(
            zoned.time_zone,
            DateTime {
                date: date_time.date,
                time,
            },
            Disambiguation::Compatible,
        )
    }
    .map_err(|error| range_error(agent, error))?;
    create_moved(agent, scope, zoned, epoch_nanoseconds, arguments.realm)
}

/// Temporal.ZonedDateTime.prototype.withTimeZone ( timeZoneLike ).
fn with_time_zone<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let zoned = this_zoned(agent, arguments)?;
    let like = arguments.argument(agent, scope, 0);
    let time_zone = to_temporal_time_zone(agent, like)?;
    create_zoned_date_time(
        agent,
        scope,
        ZonedDateTime { time_zone, ..zoned },
        None,
        arguments.realm,
    )
}

/// Temporal.ZonedDateTime.prototype.withCalendar ( calendarLike ).
fn with_calendar<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let zoned = this_zoned(agent, arguments)?;
    let like = arguments.argument(agent, scope, 0);
    let calendar = to_temporal_calendar_identifier(agent, scope, like)?;
    create_zoned_date_time(
        agent,
        scope,
        ZonedDateTime { calendar, ..zoned },
        None,
        arguments.realm,
    )
}

/// AddDurationToZonedDateTime für `add` und `subtract`.
fn add_duration<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
    subtract: bool,
) -> Completion<Local<'s>> {
    let zoned = this_zoned(agent, arguments)?;
    let like = arguments.argument(agent, scope, 0);
    let mut duration = to_temporal_duration(agent, scope, like)?;
    if subtract {
        duration = duration.negated();
    }
    let options = arguments.argument(agent, scope, 1);
    let options = get_options_object(agent, scope, options)?;
    let overflow = get_temporal_overflow_option(agent, scope, options)?;
    let epoch_nanoseconds =
        zoned::add(zoned, &duration, overflow).map_err(|error| range_error(agent, error))?;
    create_moved(agent, scope, zoned, epoch_nanoseconds, arguments.realm)
}

/// Temporal.ZonedDateTime.prototype.add ( temporalDurationLike
/// [ , options ] ).
fn add<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    add_duration(agent, scope, arguments, false)
}

/// Temporal.ZonedDateTime.prototype.subtract ( temporalDurationLike
/// [ , options ] ).
fn subtract<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    add_duration(agent, scope, arguments, true)
}

/// DifferenceTemporalZonedDateTime für `until` und `since`.
fn difference<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
    since: bool,
) -> Completion<Local<'s>> {
    let zoned = this_zoned(agent, arguments)?;
    let other = arguments.argument(agent, scope, 0);
    let other = to_temporal_zoned_date_time(agent, scope, other, None)?;
    if zoned.calendar != other.calendar {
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
        Unit::Hour,
    )?;
    let mut result = zoned::until(
        zoned,
        other,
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

/// Temporal.ZonedDateTime.prototype.until ( other [ , options ] ).
fn until<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    difference(agent, scope, arguments, false)
}

/// Temporal.ZonedDateTime.prototype.since ( other [ , options ] ).
fn since<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    difference(agent, scope, arguments, true)
}

/// Ein Objekt für Optionen aus dem Argument `value`: ein String wird ein
/// neues Objekt ohne Prototyp mit der Eigenschaft `name`, *undefined* ist
/// ein TypeError, sonst GetOptionsObject.
fn options_or_string<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    value: Local<'_>,
    name: &str,
) -> Completion<Local<'s>> {
    match agent.heap().get(value).kind() {
        Kind::Undefined => Err(agent.throw_error(ErrorKind::TypeError)),
        Kind::String(_) => {
            let options = ordinary_object_create(agent, scope, None)?;
            let key = agent.key_from_units(scope, &units(name))?;
            create_data_property_or_throw(agent, scope, options, key, value)?;
            Ok(options)
        }
        _ => get_options_object(agent, scope, value),
    }
}

/// Temporal.ZonedDateTime.prototype.round ( roundTo ). Die Optionen werden
/// in alphabetischer Reihenfolge gelesen und einzeln geprüft.
fn round<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let zoned = this_zoned(agent, arguments)?;
    let round_to = arguments.argument(agent, scope, 0);
    let round_to = options_or_string(agent, scope, round_to, "smallestUnit")?;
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
    if smallest_unit == Unit::Nanosecond && increment == 1 {
        return create_zoned_date_time(agent, scope, zoned, None, arguments.realm);
    }
    let epoch_nanoseconds = zoned::round(zoned, increment, smallest_unit, mode)
        .map_err(|error| range_error(agent, error))?;
    create_moved(agent, scope, zoned, epoch_nanoseconds, arguments.realm)
}

/// Temporal.ZonedDateTime.prototype.equals ( other ).
fn equals<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let zoned = this_zoned(agent, arguments)?;
    let other = arguments.argument(agent, scope, 0);
    let other = to_temporal_zoned_date_time(agent, scope, other, None)?;
    Ok(agent.heap().local(scope, Value::boolean(zoned == other)))
}

/// Temporal.ZonedDateTime.prototype.toString ( [ options ] ). Die
/// Optionen werden in alphabetischer Reihenfolge gelesen und einzeln
/// geprüft.
fn to_string_method<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let zoned = this_zoned(agent, arguments)?;
    let options = arguments.argument(agent, scope, 0);
    let options = get_options_object(agent, scope, options)?;
    let show_calendar = get_temporal_show_calendar_name_option(agent, scope, options)?;
    let digits = get_fractional_second_digits_option(agent, scope, options)?;
    let show_offset = get_choice_option(
        agent,
        scope,
        options,
        "offset",
        ShowOffset::from_name,
        ShowOffset::Auto,
    )?;
    let mode = get_rounding_mode_option(agent, scope, options, RoundingMode::Trunc)?;
    let smallest_unit =
        get_temporal_unit_valued_option(agent, scope, options, "smallestUnit", false)?;
    let show_time_zone = get_choice_option(
        agent,
        scope,
        options,
        "timeZoneName",
        ShowTimeZone::from_name,
        ShowTimeZone::Auto,
    )?;
    validate_temporal_unit_value(agent, smallest_unit, UnitGroup::Time, &[])?;
    let smallest_unit = match smallest_unit {
        UnitValue::Unit(Unit::Hour) => return Err(agent.throw_error(ErrorKind::RangeError)),
        UnitValue::Unit(unit) => Some(unit),
        UnitValue::Unset | UnitValue::Auto => None,
    };
    let precision = seconds_precision(smallest_unit, digits);
    let text = zoned::to_iso_string(
        zoned,
        ToStringOptions {
            precision: precision.precision,
            show_calendar,
            show_time_zone,
            show_offset,
            increment: precision.increment,
            unit: precision.unit,
            mode,
        },
    );
    new_string(agent, scope, &units(&text))
}

/// Temporal.ZonedDateTime.prototype.toJSON ( ) und, ohne ECMA-402,
/// Temporal.ZonedDateTime.prototype.toLocaleString ( ).
fn to_json<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let zoned = this_zoned(agent, arguments)?;
    let text = zoned::to_iso_string(zoned, ToStringOptions::AUTO);
    new_string(agent, scope, &units(&text))
}

/// Temporal.ZonedDateTime.prototype.valueOf ( ): immer ein TypeError; für
/// Vergleiche gibt es Temporal.ZonedDateTime.compare.
fn value_of<'s>(
    agent: &mut Agent,
    _scope: &'s Scope,
    _arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    Err(agent.throw_error(ErrorKind::TypeError))
}

/// Temporal.ZonedDateTime.prototype.startOfDay ( ).
fn start_of_day<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let zoned = this_zoned(agent, arguments)?;
    let date = zoned::date_time_for(zoned.time_zone, zoned.epoch_nanoseconds).date;
    let epoch_nanoseconds =
        zoned::start_of_day(zoned.time_zone, date).map_err(|error| range_error(agent, error))?;
    create_moved(agent, scope, zoned, epoch_nanoseconds, arguments.realm)
}

/// Temporal.ZonedDateTime.prototype.getTimeZoneTransition ( directionParam
/// ): GetDirectionOption verlangt `next` oder `previous`. Weder UTC noch
/// ein fester Abstand hat Übergänge, also ist das Ergebnis immer *null*.
fn get_time_zone_transition<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    this_zoned(agent, arguments)?;
    let direction = arguments.argument(agent, scope, 0);
    let direction = options_or_string(agent, scope, direction, "direction")?;
    match get_string_option(agent, scope, direction, "direction")?.as_deref() {
        Some("next" | "previous") => Ok(agent.heap().local(scope, Value::NULL)),
        _ => Err(agent.throw_error(ErrorKind::RangeError)),
    }
}

/// Temporal.ZonedDateTime.prototype.toInstant ( ).
fn to_instant<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let zoned = this_zoned(agent, arguments)?;
    create_instant(agent, scope, zoned.epoch_nanoseconds, None, arguments.realm)
}

/// Temporal.ZonedDateTime.prototype.toPlainDate ( ).
fn to_plain_date<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_date(agent, arguments)?;
    create_plain_date(agent, scope, plain, None, arguments.realm)
}

/// Temporal.ZonedDateTime.prototype.toPlainTime ( ).
fn to_plain_time<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let date_time = this_date_time(agent, arguments)?;
    create_plain_time(agent, scope, date_time.time, None, arguments.realm)
}

/// Temporal.ZonedDateTime.prototype.toPlainDateTime ( ).
fn to_plain_date_time<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let zoned = this_zoned(agent, arguments)?;
    create_plain_date_time(
        agent,
        scope,
        plain_date_time_in_zone(zoned),
        None,
        arguments.realm,
    )
}
