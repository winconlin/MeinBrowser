//! Jahr mit Monat und Monat mit Tag für Temporal.PlainYearMonth und
//! Temporal.PlainMonthDay (Anker sec-temporal-plainyearmonth-abstract-ops
//! und sec-temporal-plainmonthday-abstract-ops): die Rechnung von
//! AddDurationToYearMonth und DifferenceTemporalPlainYearMonth nach dem
//! Lesen der Optionen, TemporalYearMonthToString und
//! TemporalMonthDayToString.
//!
//! Beide speichern ein ganzes Datum nach ISO 8601: ein Jahr mit Monat den
//! Tag, an dem der Monat im Kalender beginnt (für iso8601 den ersten oder
//! den Tag, den der Konstruktor bekam), ein Monat mit Tag das Bezugsjahr
//! ([`calendar::MONTH_DAY_REFERENCE_YEAR`]). Die Felder und Grenzen stehen
//! in [`crate::calendar`] und [`crate::date`].

use crate::RangeError;
use crate::calendar::{self, Calendar, FieldsError, FieldsType, ShowCalendar};
use crate::date::{self, DateTime, IsoDate};
use crate::duration::{Duration, from_internal};
use crate::relative::{self, InternalDuration};
use crate::rounding::RoundingMode;
use crate::time::{Overflow, Time};
use crate::unit::Unit;

/// Der erste Tag des Monats von `date` nach CalendarDateFromFields mit
/// ~constrain~: ein RangeError, wenn er außerhalb von ISODateWithinLimits
/// liegt, wie für den April −271821.
fn first_day(calendar: Calendar, date: IsoDate) -> Result<IsoDate, RangeError> {
    let mut fields = calendar::iso_date_to_fields(calendar, date, FieldsType::YearMonth);
    fields.day = Some(1.0);
    calendar::date_from_fields(calendar, &mut fields, Overflow::Constrain).map_err(|_| RangeError)
}

/// AddDurationToYearMonth nach dem Lesen der Dauer und der Optionen:
/// Wochen, Tage und Uhrzeit sind ein RangeError, sonst zählen Jahre und
/// Monate vom ersten Tag des Monats.
pub fn add_duration(
    calendar: Calendar,
    date: IsoDate,
    duration: &Duration,
    overflow: Overflow,
) -> Result<IsoDate, FieldsError> {
    let internal = relative::to_internal(duration);
    if internal.date.weeks != 0.0 || internal.date.days != 0.0 || internal.time != 0 {
        return Err(FieldsError::Range);
    }
    let start = first_day(calendar, date)?;
    let added = relative::add_date(calendar, start, &internal.date, overflow)?;
    let mut fields = calendar::iso_date_to_fields(calendar, added, FieldsType::YearMonth);
    calendar::year_month_from_fields(calendar, &mut fields, overflow)
}

/// DifferenceTemporalPlainYearMonth nach GetDifferenceSettings, für
/// `until`: vom ersten Tag des einen Monats bis zum ersten des anderen,
/// nur in Jahren und Monaten, gerundet, wenn die kleinste Einheit nicht
/// der Monat oder die Schrittweite nicht 1 ist.
#[allow(clippy::too_many_arguments)]
pub fn difference(
    calendar: Calendar,
    one: IsoDate,
    two: IsoDate,
    largest_unit: Unit,
    increment: i128,
    smallest_unit: Unit,
    mode: RoundingMode,
) -> Result<Duration, RangeError> {
    if one == two {
        return Ok(Duration::default());
    }
    let this_date = first_day(calendar, one)?;
    let other_date = first_day(calendar, two)?;
    let difference = relative::date_until(calendar, this_date, other_date, largest_unit);
    let years_months = relative::adjust_date_duration(&difference, 0.0, Some(0.0), None)?;
    let mut duration = InternalDuration {
        date: years_months,
        time: 0,
    };
    if smallest_unit != Unit::Month || increment != 1 {
        let start = DateTime {
            date: this_date,
            time: Time::MIDNIGHT,
        };
        let end = DateTime {
            date: other_date,
            time: Time::MIDNIGHT,
        };
        duration = relative::round_relative(
            duration,
            date::utc_epoch_nanoseconds(start),
            date::utc_epoch_nanoseconds(end),
            start,
            calendar,
            largest_unit,
            increment,
            smallest_unit,
            mode,
        )?;
    }
    from_internal(duration.date, duration.time, Unit::Day)
}

/// Ob der Teil, den der Typ allein nicht braucht, mit in die Zeichenkette
/// kommt: mit ~always~ und ~critical~ und für jeden Kalender außer
/// iso8601.
fn shows_reference(calendar: Calendar, show: ShowCalendar) -> bool {
    matches!(show, ShowCalendar::Always | ShowCalendar::Critical) || calendar != Calendar::Iso8601
}

/// TemporalYearMonthToString.
pub fn year_month_to_string(date: IsoDate, calendar: Calendar, show: ShowCalendar) -> String {
    let mut result = format!("{}-{:02}", date::pad_year(date.year), date.month);
    if shows_reference(calendar, show) {
        result.push_str(&format!("-{:02}", date.day));
    }
    result.push_str(&calendar::format_annotation(calendar, show));
    result
}

/// TemporalMonthDayToString.
pub fn month_day_to_string(date: IsoDate, calendar: Calendar, show: ShowCalendar) -> String {
    let mut result = format!("{:02}-{:02}", date.month, date.day);
    if shows_reference(calendar, show) {
        result = format!("{}-{result}", date::pad_year(date.year));
    }
    result.push_str(&calendar::format_annotation(calendar, show));
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    const ISO: Calendar = Calendar::Iso8601;

    fn date(year: i64, month: u8, day: u8) -> IsoDate {
        IsoDate { year, month, day }
    }

    fn years_months(years: f64, months: f64) -> Duration {
        Duration::new([years, months, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]).unwrap()
    }

    #[test]
    fn adding_to_year_months() {
        assert_eq!(
            add_duration(
                ISO,
                date(2019, 11, 1),
                &years_months(1.0, 3.0),
                Overflow::Constrain
            ),
            Ok(date(2021, 2, 1))
        );
        assert_eq!(
            add_duration(
                ISO,
                date(2019, 11, 1),
                &years_months(0.0, -11.0),
                Overflow::Reject
            ),
            Ok(date(2018, 12, 1))
        );
        let one_day = Duration::new([0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]).unwrap();
        assert_eq!(
            add_duration(ISO, date(2019, 11, 1), &one_day, Overflow::Constrain),
            Err(FieldsError::Range)
        );
        // Der erste April −271821 liegt vor den Grenzen von PlainDate.
        assert_eq!(
            add_duration(
                ISO,
                date(-271_821, 4, 1),
                &years_months(0.0, 1.0),
                Overflow::Constrain
            ),
            Err(FieldsError::Range)
        );
        assert_eq!(
            add_duration(
                ISO,
                date(275_760, 9, 1),
                &years_months(0.0, 1.0),
                Overflow::Constrain
            ),
            Err(FieldsError::Range)
        );
    }

    #[test]
    fn differences_of_year_months() {
        let until = |one, two, largest, smallest, mode| {
            difference(ISO, one, two, largest, 1, smallest, mode).map(|d| (d.years, d.months))
        };
        let (one, two) = (date(2019, 11, 1), date(2021, 2, 1));
        assert_eq!(
            until(one, two, Unit::Year, Unit::Month, RoundingMode::Trunc),
            Ok((1.0, 3.0))
        );
        assert_eq!(
            until(one, two, Unit::Month, Unit::Month, RoundingMode::Trunc),
            Ok((0.0, 15.0))
        );
        assert_eq!(
            until(one, two, Unit::Year, Unit::Year, RoundingMode::HalfExpand),
            Ok((1.0, 0.0))
        );
        assert_eq!(
            until(two, one, Unit::Year, Unit::Year, RoundingMode::Floor),
            Ok((-2.0, 0.0))
        );
        // Der Tag des Bezugs zählt nicht mit.
        assert_eq!(
            until(
                date(2019, 11, 30),
                date(2019, 12, 1),
                Unit::Year,
                Unit::Month,
                RoundingMode::Trunc
            ),
            Ok((0.0, 1.0))
        );
    }

    #[test]
    fn strings() {
        assert_eq!(
            year_month_to_string(date(2019, 11, 1), ISO, ShowCalendar::Auto),
            "2019-11"
        );
        assert_eq!(
            year_month_to_string(date(-1, 2, 3), ISO, ShowCalendar::Critical),
            "-000001-02-03[!u-ca=iso8601]"
        );
        assert_eq!(
            month_day_to_string(date(1972, 12, 25), ISO, ShowCalendar::Never),
            "12-25"
        );
        assert_eq!(
            month_day_to_string(date(1972, 12, 25), ISO, ShowCalendar::Always),
            "1972-12-25[u-ca=iso8601]"
        );
    }
}
