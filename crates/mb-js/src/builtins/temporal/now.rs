//! %Temporal.Now% (Anker sec-temporal-now-object): ein gewöhnliches
//! Objekt mit den Funktionen, die die aktuelle Zeit lesen. Die Uhr ist
//! HostSystemUTCEpochNanoseconds ([`crate::host::Host::current_time_nanoseconds`]),
//! die Zeitzone der Umgebung SystemTimeZoneIdentifier aus
//! [`crate::host::Host::time_zone`].
//!
//! `zonedDateTimeISO` kommt mit Temporal.ZonedDateTime (Teil 16e).

use super::instant::create_instant;
use super::plain_date::create_plain_date;
use super::plain_date_time::create_plain_date_time;
use super::plain_time::create_plain_time;
use super::{method, range_error, to_temporal_time_zone_identifier};
use crate::agent::{Agent, Completion};
use crate::builtin::{Builtin, BuiltinCall};
use crate::builtins::string::new_string;
use crate::builtins::{define_functions, define_to_string_tag, units};
use crate::date::TimeZone;
use crate::descriptor::PropertyDescriptor;
use crate::heap::{Local, Scope};
use crate::host;
use crate::object::ordinary_object_create;
use crate::operations::define_property_or_throw;
use crate::realm::{Intrinsic, RealmId};
use mb_temporal::calendar::Calendar;
use mb_temporal::date::DateTime;
use mb_temporal::date_time::PlainDateTime;
use mb_temporal::relative::PlainDate;
use mb_temporal::{instant, time_zone};

/// Die Funktionen in der Reihenfolge der Spezifikation, ohne
/// `zonedDateTimeISO` (Teil 16e).
static FUNCTIONS: [Builtin; 5] = [
    method("timeZoneId", 0, time_zone_id, false),
    method("instant", 0, now_instant, false),
    method("plainDateTimeISO", 0, plain_date_time_iso, false),
    method("plainDateISO", 0, plain_date_iso, false),
    method("plainTimeISO", 0, plain_time_iso, false),
];

/// Legt %Temporal.Now% an und trägt es als `Now` in %Temporal% ein.
pub(super) fn create(
    agent: &mut Agent,
    scope: &Scope,
    realm: RealmId,
    temporal: Local<'_>,
) -> Completion<()> {
    let prototype = agent.intrinsic(scope, realm, Intrinsic::ObjectPrototype);
    let now = ordinary_object_create(agent, scope, Some(prototype))?;
    define_to_string_tag(agent, scope, now, "Temporal.Now")?;
    define_functions(agent, scope, realm, now, &FUNCTIONS)?;
    let key = agent.key_from_units(scope, &units("Now"))?;
    let descriptor = PropertyDescriptor::data(now, true, false, true);
    define_property_or_throw(agent, scope, temporal, key, &descriptor)?;
    Ok(())
}

/// SystemTimeZoneIdentifier: *"UTC"* oder der feste Abstand der Umgebung
/// in ganzen Minuten.
fn system_time_zone_identifier(agent: &Agent) -> String {
    match host::time_zone(agent) {
        TimeZone::Utc => time_zone::system_identifier(None),
        TimeZone::Offset(offset) => time_zone::system_identifier(Some(offset)),
    }
}

/// SystemDateTime: Datum und Uhrzeit jetzt in der Zeitzone
/// `temporalTimeZoneLike`, ohne sie in der Zeitzone der Umgebung.
fn system_date_time(
    agent: &mut Agent,
    scope: &Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<DateTime> {
    let like = arguments.argument(agent, scope, 0);
    let identifier = if agent.heap().get(like).is_undefined() {
        system_time_zone_identifier(agent)
    } else {
        to_temporal_time_zone_identifier(agent, like)?
    };
    let offset =
        time_zone::offset_nanoseconds(&identifier).map_err(|error| range_error(agent, error))?;
    let epoch_nanoseconds = host::current_epoch_nanoseconds(agent);
    Ok(instant::date_time_for(epoch_nanoseconds, offset))
}

/// Temporal.Now.timeZoneId ( ).
fn time_zone_id<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    _arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let identifier = system_time_zone_identifier(agent);
    new_string(agent, scope, &units(&identifier))
}

/// Temporal.Now.instant ( ).
fn now_instant<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let epoch_nanoseconds = host::current_epoch_nanoseconds(agent);
    create_instant(agent, scope, epoch_nanoseconds, None, arguments.realm)
}

/// Temporal.Now.plainDateTimeISO ( [ temporalTimeZoneLike ] ).
fn plain_date_time_iso<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let date_time = system_date_time(agent, scope, arguments)?;
    let plain = PlainDateTime {
        date_time,
        calendar: Calendar::Iso8601,
    };
    create_plain_date_time(agent, scope, plain, None, arguments.realm)
}

/// Temporal.Now.plainDateISO ( [ temporalTimeZoneLike ] ).
fn plain_date_iso<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let date_time = system_date_time(agent, scope, arguments)?;
    let plain = PlainDate {
        date: date_time.date,
        calendar: Calendar::Iso8601,
    };
    create_plain_date(agent, scope, plain, None, arguments.realm)
}

/// Temporal.Now.plainTimeISO ( [ temporalTimeZoneLike ] ).
fn plain_time_iso<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let date_time = system_date_time(agent, scope, arguments)?;
    create_plain_time(agent, scope, date_time.time, None, arguments.realm)
}
