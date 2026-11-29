//! %Temporal.PlainYearMonth% und %Temporal.PlainYearMonth.prototype%
//! (Anker sec-temporal-plainyearmonth-objects). Ein
//! Temporal.PlainYearMonth ist ein Objekt der Klasse
//! [`ObjectClass::Temporal`](crate::heap::ObjectClass::Temporal) mit
//! [`Class::PlainYearMonth`] und wie ein Temporal.PlainDate dem Jahr, dem
//! Monat, dem Tag (dem Bezugstag) und der Nummer des Kalenders. Gerechnet
//! wird in [`mb_temporal::year_month`] und [`mb_temporal::calendar`].

use super::duration::{create_duration, to_temporal_duration};
use super::plain_date::create_plain_date;
use super::{
    Class, Required, YEAR_MONTH_KEYS, calendar_date_numbers, calendar_date_of, calendar_id_value,
    create_constructor, create_object, fields_error, get_difference_settings, get_options_object,
    get_temporal_calendar_identifier_with_iso_default, get_temporal_overflow_option,
    get_temporal_show_calendar_name_option, is_object, is_partial_temporal_object, method,
    month_code_value, prepare_calendar_fields, range_error, read_overflow, string_units,
    to_integer_with_truncation,
};
use crate::agent::{Agent, Completion, ErrorKind};
use crate::builtin::{Builtin, BuiltinCall};
use crate::builtins::string::{new_string, number};
use crate::builtins::units;
use crate::heap::{Local, Scope};
use crate::realm::{Intrinsic, RealmId};
use crate::value::Value;
use mb_temporal::calendar::{self, Calendar, FieldKey, FieldsType, ShowCalendar};
use mb_temporal::date::{self, IsoDate};
use mb_temporal::parse::date_time::{Goal, parse_iso_date_time};
use mb_temporal::relative::PlainDate;
use mb_temporal::time::Overflow;
use mb_temporal::unit::UnitGroup;
use mb_temporal::{Unit, year_month};

static CONSTRUCTOR: Builtin = method("PlainYearMonth", 2, plain_year_month_constructor, true);

static CONSTRUCTOR_FUNCTIONS: [Builtin; 2] = [
    method("from", 1, from, false),
    method("compare", 2, compare, false),
];

/// Die Getter in der Reihenfolge der Spezifikation.
static GETTERS: [(&str, Builtin); 10] = [
    (
        "calendarId",
        method("get calendarId", 0, calendar_id, false),
    ),
    ("era", method("get era", 0, era, false)),
    ("eraYear", method("get eraYear", 0, era, false)),
    ("year", method("get year", 0, year, false)),
    ("month", method("get month", 0, month, false)),
    ("monthCode", method("get monthCode", 0, month_code, false)),
    (
        "daysInYear",
        method("get daysInYear", 0, days_in_year, false),
    ),
    (
        "daysInMonth",
        method("get daysInMonth", 0, days_in_month, false),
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
static FUNCTIONS: [Builtin; 11] = [
    method("with", 1, with, false),
    method("add", 1, add, false),
    method("subtract", 1, subtract, false),
    method("until", 1, until, false),
    method("since", 1, since, false),
    method("equals", 1, equals, false),
    method("toString", 0, to_string_method, false),
    method("toLocaleString", 0, to_json, false),
    method("toJSON", 0, to_json, false),
    method("valueOf", 0, value_of, false),
    method("toPlainDate", 1, to_plain_date, false),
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
        "PlainYearMonth",
        &CONSTRUCTOR,
        &CONSTRUCTOR_FUNCTIONS,
        &GETTERS,
        &FUNCTIONS,
        (
            Intrinsic::TemporalPlainYearMonth,
            Intrinsic::TemporalPlainYearMonthPrototype,
        ),
    )
}

// Monate als Objekte

/// CreateTemporalYearMonth: ein RangeError außerhalb von
/// ISOYearMonthWithinLimits, sonst ein neues Objekt mit `new_target` oder
/// %Temporal.PlainYearMonth% aus `realm`.
pub(super) fn create_plain_year_month<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    plain: PlainDate,
    new_target: Option<Local<'_>>,
    realm: RealmId,
) -> Completion<Local<'s>> {
    if !date::year_month_within_limits(plain.date) {
        return Err(agent.throw_error(ErrorKind::RangeError));
    }
    create_object(
        agent,
        scope,
        Class::PlainYearMonth,
        &calendar_date_numbers(plain),
        new_target,
        Intrinsic::TemporalPlainYearMonthPrototype,
        realm,
    )
}

/// Das Datum in `value`, wenn es ein Temporal.PlainYearMonth ist.
fn year_month_of(agent: &Agent, value: Local<'_>) -> Option<PlainDate> {
    calendar_date_of(agent, value, Class::PlainYearMonth)
}

/// RequireInternalSlot(*this*, [[InitializedTemporalYearMonth]]).
fn this_year_month(agent: &mut Agent, arguments: &BuiltinCall<'_, '_>) -> Completion<PlainDate> {
    year_month_of(agent, arguments.this).ok_or_else(|| agent.throw_error(ErrorKind::TypeError))
}

/// ToTemporalYearMonth: `options` ist das Argument, `None`, wenn es fehlt.
fn to_temporal_year_month(
    agent: &mut Agent,
    scope: &Scope,
    item: Local<'_>,
    options: Option<Local<'_>>,
) -> Completion<PlainDate> {
    if let Some(plain) = year_month_of(agent, item) {
        read_overflow(agent, scope, options)?;
        return Ok(plain);
    }
    if is_object(agent, item) {
        let calendar = get_temporal_calendar_identifier_with_iso_default(agent, scope, item)?;
        let mut fields = prepare_calendar_fields(
            agent,
            scope,
            calendar,
            item,
            &YEAR_MONTH_KEYS,
            &[],
            Required::Fields(&[]),
        )?;
        let overflow = read_overflow(agent, scope, options)?;
        let date = calendar::year_month_from_fields(calendar, &mut fields, overflow)
            .map_err(|error| fields_error(agent, error))?;
        return Ok(PlainDate { date, calendar });
    }
    let Some(text) = string_units(agent, item) else {
        return Err(agent.throw_error(ErrorKind::TypeError));
    };
    let result = parse_iso_date_time(&text, &[Goal::YearMonth])
        .map_err(|error| range_error(agent, error))?;
    let calendar = Calendar::canonicalize(result.calendar.as_deref().unwrap_or("iso8601"))
        .map_err(|error| range_error(agent, error))?;
    read_overflow(agent, scope, options)?;
    let date = IsoDate {
        year: result.year.unwrap_or(0),
        month: result.month,
        day: result.day,
    };
    if !date::year_month_within_limits(date) {
        return Err(agent.throw_error(ErrorKind::RangeError));
    }
    // Mit ~constrain~, welchen Wert overflow auch hat: Der Kalender legt
    // damit den Bezugstag fest.
    let mut fields = calendar::iso_date_to_fields(calendar, date, FieldsType::YearMonth);
    let date = calendar::year_month_from_fields(calendar, &mut fields, Overflow::Constrain)
        .map_err(|error| fields_error(agent, error))?;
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

/// Temporal.PlainYearMonth ( isoYear, isoMonth [ , calendar
/// [ , referenceISODay ] ] ).
fn plain_year_month_constructor<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let Some(new_target) = arguments.new_target else {
        return Err(agent.throw_error(ErrorKind::TypeError));
    };
    let value = arguments.argument(agent, scope, 0);
    let year = to_integer_with_truncation(agent, scope, value)?;
    let value = arguments.argument(agent, scope, 1);
    let month = to_integer_with_truncation(agent, scope, value)?;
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
    let reference = arguments.argument(agent, scope, 3);
    let day = if agent.heap().get(reference).is_undefined() {
        1.0
    } else {
        to_integer_with_truncation(agent, scope, reference)?
    };
    if !date::is_valid(year, month, day) {
        return Err(agent.throw_error(ErrorKind::RangeError));
    }
    let date = date::regulate(year, month, day, Overflow::Reject)
        .map_err(|error| range_error(agent, error))?;
    create_plain_year_month(
        agent,
        scope,
        PlainDate { date, calendar },
        Some(new_target),
        arguments.realm,
    )
}

/// Temporal.PlainYearMonth.from ( item [ , options ] ).
fn from<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let item = arguments.argument(agent, scope, 0);
    let options = optional_argument(agent, scope, arguments, 1);
    let plain = to_temporal_year_month(agent, scope, item, options)?;
    create_plain_year_month(agent, scope, plain, None, arguments.realm)
}

/// Temporal.PlainYearMonth.compare ( one, two ).
fn compare<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let one = arguments.argument(agent, scope, 0);
    let one = to_temporal_year_month(agent, scope, one, None)?;
    let two = arguments.argument(agent, scope, 1);
    let two = to_temporal_year_month(agent, scope, two, None)?;
    Ok(number(
        agent,
        scope,
        f64::from(one.date.cmp(&two.date) as i8),
    ))
}

// Getter

date_getters!(
    this_year_month;
    year = |date: IsoDate| date.year as f64,
    month = |date: IsoDate| f64::from(date.month),
    days_in_year = |date: IsoDate| f64::from(date::days_in_year(date.year)),
    days_in_month = |date: IsoDate| f64::from(date::days_in_month(date.year, date.month)),
    months_in_year = |_| 12.0,
);

/// get Temporal.PlainYearMonth.prototype.calendarId.
fn calendar_id<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_year_month(agent, arguments)?;
    calendar_id_value(agent, scope, plain)
}

/// get Temporal.PlainYearMonth.prototype.era und eraYear: im Kalender
/// iso8601 *undefined*.
fn era<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    this_year_month(agent, arguments)?;
    Ok(agent.heap().local(scope, Value::UNDEFINED))
}

/// get Temporal.PlainYearMonth.prototype.monthCode.
fn month_code<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_year_month(agent, arguments)?;
    month_code_value(agent, scope, plain)
}

/// get Temporal.PlainYearMonth.prototype.inLeapYear.
fn in_leap_year<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_year_month(agent, arguments)?;
    Ok(agent
        .heap()
        .local(scope, Value::boolean(date::is_leap_year(plain.date.year))))
}

// Methoden

/// Temporal.PlainYearMonth.prototype.with ( temporalYearMonthLike
/// [ , options ] ).
fn with<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_year_month(agent, arguments)?;
    let like = arguments.argument(agent, scope, 0);
    if !is_partial_temporal_object(agent, scope, like)? {
        return Err(agent.throw_error(ErrorKind::TypeError));
    }
    let fields = calendar::iso_date_to_fields(plain.calendar, plain.date, FieldsType::YearMonth);
    let partial = prepare_calendar_fields(
        agent,
        scope,
        plain.calendar,
        like,
        &YEAR_MONTH_KEYS,
        &[],
        Required::Partial,
    )?;
    let mut fields = calendar::merge_fields(plain.calendar, &fields, &partial);
    let options = arguments.argument(agent, scope, 1);
    let options = get_options_object(agent, scope, options)?;
    let overflow = get_temporal_overflow_option(agent, scope, options)?;
    let date = calendar::year_month_from_fields(plain.calendar, &mut fields, overflow)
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

/// AddDurationToYearMonth für `add` und `subtract`.
fn add_duration<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
    subtract: bool,
) -> Completion<Local<'s>> {
    let plain = this_year_month(agent, arguments)?;
    let like = arguments.argument(agent, scope, 0);
    let mut duration = to_temporal_duration(agent, scope, like)?;
    if subtract {
        duration = duration.negated();
    }
    let options = arguments.argument(agent, scope, 1);
    let options = get_options_object(agent, scope, options)?;
    let overflow = get_temporal_overflow_option(agent, scope, options)?;
    let date = year_month::add_duration(plain.calendar, plain.date, &duration, overflow)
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

/// Temporal.PlainYearMonth.prototype.add ( temporalDurationLike
/// [ , options ] ).
fn add<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    add_duration(agent, scope, arguments, false)
}

/// Temporal.PlainYearMonth.prototype.subtract ( temporalDurationLike
/// [ , options ] ).
fn subtract<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    add_duration(agent, scope, arguments, true)
}

/// DifferenceTemporalPlainYearMonth für `until` und `since`.
fn difference<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
    since: bool,
) -> Completion<Local<'s>> {
    let plain = this_year_month(agent, arguments)?;
    let other = arguments.argument(agent, scope, 0);
    let other = to_temporal_year_month(agent, scope, other, None)?;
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
        &[Unit::Week, Unit::Day],
        Unit::Month,
        Unit::Year,
    )?;
    let mut result = year_month::difference(
        plain.calendar,
        plain.date,
        other.date,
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

/// Temporal.PlainYearMonth.prototype.until ( other [ , options ] ).
fn until<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    difference(agent, scope, arguments, false)
}

/// Temporal.PlainYearMonth.prototype.since ( other [ , options ] ).
fn since<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    difference(agent, scope, arguments, true)
}

/// Temporal.PlainYearMonth.prototype.equals ( other ).
fn equals<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_year_month(agent, arguments)?;
    let other = arguments.argument(agent, scope, 0);
    let other = to_temporal_year_month(agent, scope, other, None)?;
    Ok(agent.heap().local(scope, Value::boolean(plain == other)))
}

/// Temporal.PlainYearMonth.prototype.toString ( [ options ] ).
fn to_string_method<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_year_month(agent, arguments)?;
    let options = arguments.argument(agent, scope, 0);
    let options = get_options_object(agent, scope, options)?;
    let show = get_temporal_show_calendar_name_option(agent, scope, options)?;
    new_string(
        agent,
        scope,
        &units(&year_month::year_month_to_string(
            plain.date,
            plain.calendar,
            show,
        )),
    )
}

/// Temporal.PlainYearMonth.prototype.toJSON ( ) und, ohne ECMA-402,
/// Temporal.PlainYearMonth.prototype.toLocaleString ( ).
fn to_json<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_year_month(agent, arguments)?;
    new_string(
        agent,
        scope,
        &units(&year_month::year_month_to_string(
            plain.date,
            plain.calendar,
            ShowCalendar::Auto,
        )),
    )
}

/// Temporal.PlainYearMonth.prototype.valueOf ( ): immer ein TypeError; für
/// Vergleiche gibt es Temporal.PlainYearMonth.compare.
fn value_of<'s>(
    agent: &mut Agent,
    _scope: &'s Scope,
    _arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    Err(agent.throw_error(ErrorKind::TypeError))
}

/// Temporal.PlainYearMonth.prototype.toPlainDate ( item ).
fn to_plain_date<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_year_month(agent, arguments)?;
    let item = arguments.argument(agent, scope, 0);
    if !is_object(agent, item) {
        return Err(agent.throw_error(ErrorKind::TypeError));
    }
    let fields = calendar::iso_date_to_fields(plain.calendar, plain.date, FieldsType::YearMonth);
    let input = prepare_calendar_fields(
        agent,
        scope,
        plain.calendar,
        item,
        &[FieldKey::Day],
        &[],
        Required::Fields(&[]),
    )?;
    let mut merged = calendar::merge_fields(plain.calendar, &fields, &input);
    let date = calendar::date_from_fields(plain.calendar, &mut merged, Overflow::Constrain)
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
