//! %Temporal.PlainMonthDay% und %Temporal.PlainMonthDay.prototype% (Anker
//! sec-temporal-plainmonthday-objects). Ein Temporal.PlainMonthDay ist ein
//! Objekt der Klasse
//! [`ObjectClass::Temporal`](crate::heap::ObjectClass::Temporal) mit
//! [`Class::PlainMonthDay`] und wie ein Temporal.PlainDate dem Jahr (dem
//! Bezugsjahr), dem Monat, dem Tag und der Nummer des Kalenders. Gerechnet
//! wird in [`mb_temporal::calendar`] und [`mb_temporal::year_month`].

use super::plain_date::create_plain_date;
use super::{
    Class, DATE_KEYS, Required, calendar_date_numbers, calendar_date_of, calendar_id_value,
    create_constructor, create_object, fields_error, get_options_object,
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
use mb_temporal::calendar::{
    self, Calendar, FieldKey, FieldsType, MONTH_DAY_REFERENCE_YEAR, ShowCalendar,
};
use mb_temporal::date::{self, IsoDate};
use mb_temporal::parse::date_time::{Goal, parse_iso_date_time};
use mb_temporal::relative::PlainDate;
use mb_temporal::time::Overflow;
use mb_temporal::year_month;

static CONSTRUCTOR: Builtin = method("PlainMonthDay", 2, plain_month_day_constructor, true);

static CONSTRUCTOR_FUNCTIONS: [Builtin; 1] = [method("from", 1, from, false)];

/// Die Getter in der Reihenfolge der Spezifikation.
static GETTERS: [(&str, Builtin); 3] = [
    (
        "calendarId",
        method("get calendarId", 0, calendar_id, false),
    ),
    ("monthCode", method("get monthCode", 0, month_code, false)),
    ("day", method("get day", 0, day, false)),
];

/// Die Methoden in der Reihenfolge der Spezifikation.
static FUNCTIONS: [Builtin; 7] = [
    method("with", 1, with, false),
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
        "PlainMonthDay",
        &CONSTRUCTOR,
        &CONSTRUCTOR_FUNCTIONS,
        &GETTERS,
        &FUNCTIONS,
        (
            Intrinsic::TemporalPlainMonthDay,
            Intrinsic::TemporalPlainMonthDayPrototype,
        ),
    )
}

// Tage im Jahr als Objekte

/// CreateTemporalMonthDay: ein RangeError außerhalb von
/// ISODateWithinLimits, sonst ein neues Objekt mit `new_target` oder
/// %Temporal.PlainMonthDay% aus `realm`.
pub(super) fn create_plain_month_day<'s>(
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
        Class::PlainMonthDay,
        &calendar_date_numbers(plain),
        new_target,
        Intrinsic::TemporalPlainMonthDayPrototype,
        realm,
    )
}

/// Das Datum in `value`, wenn es ein Temporal.PlainMonthDay ist.
fn month_day_of(agent: &Agent, value: Local<'_>) -> Option<PlainDate> {
    calendar_date_of(agent, value, Class::PlainMonthDay)
}

/// RequireInternalSlot(*this*, [[InitializedTemporalMonthDay]]).
fn this_month_day(agent: &mut Agent, arguments: &BuiltinCall<'_, '_>) -> Completion<PlainDate> {
    month_day_of(agent, arguments.this).ok_or_else(|| agent.throw_error(ErrorKind::TypeError))
}

/// ToTemporalMonthDay: `options` ist das Argument, `None`, wenn es fehlt.
fn to_temporal_month_day(
    agent: &mut Agent,
    scope: &Scope,
    item: Local<'_>,
    options: Option<Local<'_>>,
) -> Completion<PlainDate> {
    if let Some(plain) = month_day_of(agent, item) {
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
            &DATE_KEYS,
            &[],
            Required::Fields(&[]),
        )?;
        let overflow = read_overflow(agent, scope, options)?;
        let date = calendar::month_day_from_fields(calendar, &mut fields, overflow)
            .map_err(|error| fields_error(agent, error))?;
        return Ok(PlainDate { date, calendar });
    }
    let Some(text) = string_units(agent, item) else {
        return Err(agent.throw_error(ErrorKind::TypeError));
    };
    let result =
        parse_iso_date_time(&text, &[Goal::MonthDay]).map_err(|error| range_error(agent, error))?;
    let calendar = Calendar::canonicalize(result.calendar.as_deref().unwrap_or("iso8601"))
        .map_err(|error| range_error(agent, error))?;
    read_overflow(agent, scope, options)?;
    match calendar {
        // Für iso8601 zählt das Jahr im Text nicht; es gilt das Bezugsjahr.
        Calendar::Iso8601 => Ok(PlainDate {
            date: IsoDate {
                year: MONTH_DAY_REFERENCE_YEAR,
                month: result.month,
                day: result.day,
            },
            calendar,
        }),
    }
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

// Der Konstruktor und seine Funktion

/// Temporal.PlainMonthDay ( isoMonth, isoDay [ , calendar
/// [ , referenceISOYear ] ] ).
fn plain_month_day_constructor<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let Some(new_target) = arguments.new_target else {
        return Err(agent.throw_error(ErrorKind::TypeError));
    };
    let value = arguments.argument(agent, scope, 0);
    let month = to_integer_with_truncation(agent, scope, value)?;
    let value = arguments.argument(agent, scope, 1);
    let day = to_integer_with_truncation(agent, scope, value)?;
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
    let year = if agent.heap().get(reference).is_undefined() {
        MONTH_DAY_REFERENCE_YEAR as f64
    } else {
        to_integer_with_truncation(agent, scope, reference)?
    };
    if !date::is_valid(year, month, day) {
        return Err(agent.throw_error(ErrorKind::RangeError));
    }
    let date = date::regulate(year, month, day, Overflow::Reject)
        .map_err(|error| range_error(agent, error))?;
    create_plain_month_day(
        agent,
        scope,
        PlainDate { date, calendar },
        Some(new_target),
        arguments.realm,
    )
}

/// Temporal.PlainMonthDay.from ( item [ , options ] ).
fn from<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let item = arguments.argument(agent, scope, 0);
    let options = optional_argument(agent, scope, arguments, 1);
    let plain = to_temporal_month_day(agent, scope, item, options)?;
    create_plain_month_day(agent, scope, plain, None, arguments.realm)
}

// Getter

/// get Temporal.PlainMonthDay.prototype.calendarId.
fn calendar_id<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_month_day(agent, arguments)?;
    calendar_id_value(agent, scope, plain)
}

/// get Temporal.PlainMonthDay.prototype.monthCode.
fn month_code<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_month_day(agent, arguments)?;
    month_code_value(agent, scope, plain)
}

/// get Temporal.PlainMonthDay.prototype.day.
fn day<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_month_day(agent, arguments)?;
    Ok(number(agent, scope, f64::from(plain.date.day)))
}

// Methoden

/// Temporal.PlainMonthDay.prototype.with ( temporalMonthDayLike
/// [ , options ] ).
fn with<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_month_day(agent, arguments)?;
    let like = arguments.argument(agent, scope, 0);
    if !is_partial_temporal_object(agent, scope, like)? {
        return Err(agent.throw_error(ErrorKind::TypeError));
    }
    let fields = calendar::iso_date_to_fields(plain.calendar, plain.date, FieldsType::MonthDay);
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
    let date = calendar::month_day_from_fields(plain.calendar, &mut fields, overflow)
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

/// Temporal.PlainMonthDay.prototype.equals ( other ).
fn equals<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_month_day(agent, arguments)?;
    let other = arguments.argument(agent, scope, 0);
    let other = to_temporal_month_day(agent, scope, other, None)?;
    Ok(agent.heap().local(scope, Value::boolean(plain == other)))
}

/// Temporal.PlainMonthDay.prototype.toString ( [ options ] ).
fn to_string_method<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_month_day(agent, arguments)?;
    let options = arguments.argument(agent, scope, 0);
    let options = get_options_object(agent, scope, options)?;
    let show = get_temporal_show_calendar_name_option(agent, scope, options)?;
    new_string(
        agent,
        scope,
        &units(&year_month::month_day_to_string(
            plain.date,
            plain.calendar,
            show,
        )),
    )
}

/// Temporal.PlainMonthDay.prototype.toJSON ( ) und, ohne ECMA-402,
/// Temporal.PlainMonthDay.prototype.toLocaleString ( ).
fn to_json<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_month_day(agent, arguments)?;
    new_string(
        agent,
        scope,
        &units(&year_month::month_day_to_string(
            plain.date,
            plain.calendar,
            ShowCalendar::Auto,
        )),
    )
}

/// Temporal.PlainMonthDay.prototype.valueOf ( ): immer ein TypeError.
fn value_of<'s>(
    agent: &mut Agent,
    _scope: &'s Scope,
    _arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    Err(agent.throw_error(ErrorKind::TypeError))
}

/// Temporal.PlainMonthDay.prototype.toPlainDate ( item ).
fn to_plain_date<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let plain = this_month_day(agent, arguments)?;
    let item = arguments.argument(agent, scope, 0);
    if !is_object(agent, item) {
        return Err(agent.throw_error(ErrorKind::TypeError));
    }
    let fields = calendar::iso_date_to_fields(plain.calendar, plain.date, FieldsType::MonthDay);
    let input = prepare_calendar_fields(
        agent,
        scope,
        plain.calendar,
        item,
        &[FieldKey::Year],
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
