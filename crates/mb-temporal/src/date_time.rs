//! Datum mit Uhrzeit ohne Zeitzone für Temporal.PlainDateTime (Anker
//! sec-temporal-plaindatetime-abstract-ops): InterpretTemporalDateTimeFields,
//! RoundISODateTime, ISODateTimeToString, die Rechnung von
//! AddDurationToDateTime und DifferenceTemporalPlainDateTime nach dem
//! Lesen der Optionen.
//!
//! ISO Date-Time Records sind [`DateTime`]; ihre Grenzen
//! (ISODateTimeWithinLimits) und GetUTCEpochNanoseconds stehen in
//! [`crate::date`], DifferenceISODateTime und
//! DifferencePlainDateTimeWithRounding in [`crate::relative`].

use crate::RangeError;
use crate::calendar::{self, Calendar, Fields, FieldsError, ShowCalendar};
use crate::date::{self, DateTime};
use crate::duration::{Duration, Precision, from_internal};
use crate::relative;
use crate::rounding::RoundingMode;
use crate::time::{self, Overflow};
use crate::unit::Unit;

/// Ein Temporal.PlainDateTime: Datum mit Uhrzeit und Kalender.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlainDateTime {
    pub date_time: DateTime,
    pub calendar: Calendar,
}

/// InterpretTemporalDateTimeFields: erst das Datum, dann die Uhrzeit, beide
/// mit `overflow`.
pub fn interpret_fields(
    calendar: Calendar,
    fields: &mut Fields,
    overflow: Overflow,
) -> Result<DateTime, FieldsError> {
    let date = calendar::date_from_fields(calendar, fields, overflow)?;
    let time = time::regulate(fields.time(), overflow)?;
    Ok(DateTime { date, time })
}

/// RoundISODateTime: rundet die Uhrzeit, ein Überlauf geht in das Datum.
/// `unit` ist ein Tag oder eine Zeiteinheit.
pub fn round(date_time: DateTime, increment: i128, unit: Unit, mode: RoundingMode) -> DateTime {
    let (days, time) = time::round(date_time.time, increment, unit, mode);
    DateTime {
        date: date::add_days(date_time.date, days as i64),
        time,
    }
}

/// ISODateTimeToString.
pub fn to_iso_string(
    date_time: DateTime,
    calendar: Calendar,
    precision: Precision,
    show: ShowCalendar,
) -> String {
    format!(
        "{}T{}{}",
        date_time.date.to_iso_string(),
        date_time.time.to_iso_string(precision),
        calendar::format_annotation(calendar, show)
    )
}

/// AddDurationToDateTime nach dem Lesen der Dauer und der Optionen: die
/// Uhrzeit mit Tagen zu je 24 Stunden, dann das Datum mit den
/// übergelaufenen Tagen nach dem Kalender. Ein RangeError außerhalb von
/// ISODateTimeWithinLimits.
pub fn add_duration(
    plain: PlainDateTime,
    duration: &Duration,
    overflow: Overflow,
) -> Result<DateTime, RangeError> {
    let internal = relative::to_internal_with_24_hour_days(duration);
    let (days, time) = time::add(plain.date_time.time, internal.time);
    let date_duration = relative::adjust_date_duration(&internal.date, days as f64, None, None)?;
    let date = relative::add_date(
        plain.calendar,
        plain.date_time.date,
        &date_duration,
        overflow,
    )?;
    let result = DateTime { date, time };
    if !date::date_time_within_limits(result) {
        return Err(RangeError);
    }
    Ok(result)
}

/// DifferenceTemporalPlainDateTime nach GetDifferenceSettings, für
/// `until`; `since` negiert das Ergebnis und die Rundungsart.
#[allow(clippy::too_many_arguments)]
pub fn difference(
    one: DateTime,
    two: DateTime,
    calendar: Calendar,
    largest_unit: Unit,
    increment: i128,
    smallest_unit: Unit,
    mode: RoundingMode,
) -> Result<Duration, RangeError> {
    if one == two {
        return Ok(Duration::default());
    }
    let internal = relative::difference_with_rounding(
        one,
        two,
        calendar,
        largest_unit,
        increment,
        smallest_unit,
        mode,
    )?;
    from_internal(internal.date, internal.time, largest_unit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::date::IsoDate;
    use crate::time::Time;

    fn at(year: i64, month: u8, day: u8, fields: [f64; 6]) -> DateTime {
        DateTime {
            date: IsoDate { year, month, day },
            time: Time::from_fields(fields),
        }
    }

    fn iso(date_time: DateTime) -> PlainDateTime {
        PlainDateTime {
            date_time,
            calendar: Calendar::Iso8601,
        }
    }

    fn duration(fields: [f64; 10]) -> Duration {
        Duration::new(fields).unwrap()
    }

    #[test]
    fn strings_and_rounding() {
        let value = at(1976, 11, 18, [15.0, 23.0, 30.0, 123.0, 456.0, 789.0]);
        assert_eq!(
            to_iso_string(
                value,
                Calendar::Iso8601,
                Precision::Auto,
                ShowCalendar::Auto
            ),
            "1976-11-18T15:23:30.123456789"
        );
        assert_eq!(
            to_iso_string(
                value,
                Calendar::Iso8601,
                Precision::Minute,
                ShowCalendar::Always
            ),
            "1976-11-18T15:23[u-ca=iso8601]"
        );
        let late = at(1999, 12, 31, [23.0, 59.0, 59.0, 999.0, 0.0, 0.0]);
        assert_eq!(
            round(late, 1, Unit::Second, RoundingMode::HalfExpand),
            at(2000, 1, 1, [0.0; 6])
        );
        assert_eq!(
            round(value, 1, Unit::Day, RoundingMode::HalfExpand),
            at(1976, 11, 19, [0.0; 6])
        );
        assert_eq!(
            round(value, 1, Unit::Day, RoundingMode::Trunc),
            at(1976, 11, 18, [0.0; 6])
        );
    }

    #[test]
    fn adding_durations() {
        // Die Uhrzeit läuft über, dann zählt der Monat vom neuen Tag aus.
        let start = at(2020, 1, 31, [23.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        let one_month_two_hours = duration([0.0, 1.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(
            add_duration(iso(start), &one_month_two_hours, Overflow::Constrain),
            Ok(at(2020, 3, 1, [1.0, 0.0, 0.0, 0.0, 0.0, 0.0]))
        );
        assert_eq!(
            add_duration(iso(start), &one_month_two_hours, Overflow::Reject),
            Err(RangeError)
        );
        let back = duration([0.0, 0.0, 0.0, -1.0, -1.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(
            add_duration(
                iso(at(2020, 3, 1, [0.0, 30.0, 0.0, 0.0, 0.0, 0.0])),
                &back,
                Overflow::Constrain
            ),
            Ok(at(2020, 2, 28, [23.0, 30.0, 0.0, 0.0, 0.0, 0.0]))
        );
        // Am Rand: ein Tag nach dem letzten darstellbaren Augenblick.
        let edge = at(275_760, 9, 13, [0.0; 6]);
        let nanosecond = duration([0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
        assert_eq!(
            add_duration(iso(edge), &nanosecond, Overflow::Constrain),
            Ok(at(275_760, 9, 13, [0.0, 0.0, 0.0, 0.0, 0.0, 1.0]))
        );
        let day = duration([0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(
            add_duration(iso(edge), &day, Overflow::Constrain),
            Err(RangeError)
        );
    }

    #[test]
    fn differences() {
        let one = at(2019, 1, 8, [8.0, 22.0, 36.0, 123.0, 456.0, 789.0]);
        let two = at(2021, 9, 7, [12.0, 39.0, 40.0, 987.0, 654.0, 321.0]);
        let result = difference(
            one,
            two,
            Calendar::Iso8601,
            Unit::Year,
            1,
            Unit::Nanosecond,
            RoundingMode::Trunc,
        )
        .unwrap();
        assert_eq!(
            result.fields(),
            [2.0, 7.0, 0.0, 30.0, 4.0, 17.0, 4.0, 864.0, 197.0, 532.0]
        );
        let result = difference(
            one,
            two,
            Calendar::Iso8601,
            Unit::Day,
            1,
            Unit::Hour,
            RoundingMode::HalfExpand,
        )
        .unwrap();
        assert_eq!((result.days, result.hours), (973.0, 4.0));
        assert_eq!(
            difference(
                one,
                one,
                Calendar::Iso8601,
                Unit::Year,
                1,
                Unit::Nanosecond,
                RoundingMode::Trunc
            ),
            Ok(Duration::default())
        );
    }
}
