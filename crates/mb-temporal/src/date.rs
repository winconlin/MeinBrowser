//! Kalenderdaten im Kalender iso8601: ISO Date Records mit den
//! Gleichungen für Tage seit der Epoche (Abschnitt „Date Equations“ und
//! ISODateToEpochDays), IsValidISODate, RegulateISODate, AddDaysToISODate,
//! BalanceISOYearMonth, ISODayOfWeek, ISODayOfYear, ISOWeekOfYear, den
//! Grenzen (ISODateWithinLimits, ISODateTimeWithinLimits),
//! GetUTCEpochNanoseconds, PadISOYear und den Rechnungen von
//! CalendarDateAdd und CalendarDateUntil für iso8601.
//!
//! Jahre sind `i64`. Was aus JavaScript kommt, ist eine ganze Number
//! beliebiger Größe; [`clamp_year`] begrenzt sie auf ±2⁴⁰. Ein so großes
//! Jahr liegt weit außerhalb der Grenzen von Temporal, und jeder Weg, auf
//! dem es vorkommt, prüft die Grenzen, bevor ein Ergebnis sichtbar wird;
//! das Begrenzen ändert also kein Ergebnis, auch nicht, ob ein 29. Februar
//! gültig ist, denn dann folgt ohnehin ein RangeError.

use crate::RangeError;
use crate::duration::DateDuration;
use crate::time::{Overflow, Time};
use crate::unit::{NS_PER_DAY, Unit};

/// Die Grenze für Jahre aus JavaScript, siehe [`clamp_year`].
const YEAR_LIMIT: f64 = (1_i64 << 40) as f64;

/// Die Tage von der Epoche bis zur Grenze von Temporal.Instant
/// (nsMaxInstant = 10⁸ Tage).
const EPOCH_DAY_LIMIT: i64 = 100_000_000;

/// nsMaxInstant = 8,64 × 10²¹.
pub const NS_MAX_INSTANT: i128 = EPOCH_DAY_LIMIT as i128 * NS_PER_DAY;

/// Ein ISO Date Record. Die Reihenfolge der Felder macht den abgeleiteten
/// Vergleich zu CompareISODate. Ein Datum, das so entsteht, ist gültig
/// (IsValidISODate), aber nicht unbedingt in den Grenzen von Temporal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IsoDate {
    pub year: i64,
    pub month: u8,
    pub day: u8,
}

/// Ein ISO Date-Time Record.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DateTime {
    pub date: IsoDate,
    pub time: Time,
}

/// Ein Year-Week Record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct YearWeek {
    pub week: u8,
    pub year: i64,
}

/// Ein Jahr aus JavaScript (eine ganze Number) als `i64`, begrenzt auf
/// ±2⁴⁰.
pub fn clamp_year(year: f64) -> i64 {
    year.clamp(-YEAR_LIMIT, YEAR_LIMIT) as i64
}

/// MathematicalInLeapYear(EpochTimeForYear(year)) = 1.
pub fn is_leap_year(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

/// ISODaysInMonth.
pub fn days_in_month(year: i64, month: u8) -> u8 {
    match month {
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 31,
    }
}

/// MathematicalDaysInYear.
pub fn days_in_year(year: i64) -> u16 {
    if is_leap_year(year) { 366 } else { 365 }
}

/// IsValidISODate für ganze Numbers.
pub fn is_valid(year: f64, month: f64, day: f64) -> bool {
    if !(1.0..=12.0).contains(&month) {
        return false;
    }
    let days = days_in_month(clamp_year(year), month as u8);
    (1.0..=f64::from(days)).contains(&day)
}

/// RegulateISODate für ganze Numbers: mit ~constrain~ werden Monat und
/// Tag begrenzt, mit ~reject~ ist ein ungültiges Datum ein RangeError.
pub fn regulate(
    year: f64,
    month: f64,
    day: f64,
    overflow: Overflow,
) -> Result<IsoDate, RangeError> {
    if overflow == Overflow::Reject && !is_valid(year, month, day) {
        return Err(RangeError);
    }
    let year = clamp_year(year);
    let month = month.clamp(1.0, 12.0) as u8;
    let day = day.clamp(1.0, f64::from(days_in_month(year, month))) as u8;
    Ok(IsoDate { year, month, day })
}

/// RegulateISODate mit ~constrain~ für einen gültigen Monat.
fn constrain(year: i64, month: u8, day: u8) -> IsoDate {
    IsoDate {
        year,
        month,
        day: day.min(days_in_month(year, month)),
    }
}

/// BalanceISOYearMonth.
pub fn balance_year_month(year: i64, month: i64) -> (i64, u8) {
    let index = month - 1;
    (
        year.saturating_add(index.div_euclid(12)),
        (index.rem_euclid(12) + 1) as u8,
    )
}

/// ISODateToEpochDays(year, month − 1, day) für ein gültiges Datum: die
/// Tage seit dem 1. Januar 1970 im gregorianischen Kalender, auch vor
/// seiner Einführung.
pub fn epoch_days(date: IsoDate) -> i64 {
    // Die Jahre beginnen am 1. März, damit der Schalttag am Ende steht.
    let month = i64::from(date.month);
    let year = if month <= 2 { date.year - 1 } else { date.year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let day_of_year =
        (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(date.day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// Das Datum zu einer Zahl von Tagen seit der Epoche (EpochTimeToEpochYear,
/// EpochTimeToMonthInYear und EpochTimeToDate).
pub fn from_epoch_days(days: i64) -> IsoDate {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    IsoDate {
        year,
        month: month as u8,
        day: day as u8,
    }
}

/// AddDaysToISODate.
pub fn add_days(date: IsoDate, days: i64) -> IsoDate {
    from_epoch_days(epoch_days(date).saturating_add(days))
}

/// ISODayOfWeek: 1 für Montag bis 7 für Sonntag.
pub fn day_of_week(date: IsoDate) -> u8 {
    // Der 1. Januar 1970 war ein Donnerstag.
    ((epoch_days(date) + 3).rem_euclid(7) + 1) as u8
}

/// ISODayOfYear: 1 bis 366.
pub fn day_of_year(date: IsoDate) -> u16 {
    let first = IsoDate {
        year: date.year,
        month: 1,
        day: 1,
    };
    (epoch_days(date) - epoch_days(first) + 1) as u16
}

/// ISOWeekOfYear: die Woche nach ISO 8601 und das Jahr, zu dem sie
/// gehört.
pub fn week_of_year(date: IsoDate) -> YearWeek {
    const WEDNESDAY: i64 = 3;
    const THURSDAY: i64 = 4;
    const FRIDAY: u8 = 5;
    const SATURDAY: u8 = 6;
    const MAX_WEEK: u8 = 53;
    let year = date.year;
    let day_of_year = i64::from(day_of_year(date));
    let weekday = i64::from(day_of_week(date));
    let week = (day_of_year + 7 - weekday + WEDNESDAY).div_euclid(7);
    if week < 1 {
        let january_first = day_of_week(IsoDate {
            year,
            month: 1,
            day: 1,
        });
        let week =
            if january_first == FRIDAY || (january_first == SATURDAY && is_leap_year(year - 1)) {
                MAX_WEEK
            } else {
                MAX_WEEK - 1
            };
        return YearWeek {
            week,
            year: year - 1,
        };
    }
    if week == i64::from(MAX_WEEK) {
        let later_in_year = i64::from(days_in_year(year)) - day_of_year;
        if later_in_year < THURSDAY - weekday {
            return YearWeek {
                week: 1,
                year: year + 1,
            };
        }
    }
    YearWeek {
        week: week as u8,
        year,
    }
}

/// GetUTCEpochNanoseconds.
pub fn utc_epoch_nanoseconds(date_time: DateTime) -> i128 {
    i128::from(epoch_days(date_time.date)) * NS_PER_DAY + date_time.time.nanoseconds()
}

/// ISODateTimeWithinLimits: höchstens einen Tag vor oder nach den Grenzen
/// von Temporal.Instant.
pub fn date_time_within_limits(date_time: DateTime) -> bool {
    if epoch_days(date_time.date).abs() > EPOCH_DAY_LIMIT + 1 {
        return false;
    }
    let nanoseconds = utc_epoch_nanoseconds(date_time);
    nanoseconds > -NS_MAX_INSTANT - NS_PER_DAY && nanoseconds < NS_MAX_INSTANT + NS_PER_DAY
}

/// ISODateWithinLimits: das Datum am Mittag in den Grenzen von
/// Temporal.PlainDateTime.
pub fn within_limits(date: IsoDate) -> bool {
    date_time_within_limits(DateTime {
        date,
        time: Time::NOON,
    })
}

/// ISOYearMonthWithinLimits: jeder Monat, der einen Tag enthält, den
/// ein Temporal.PlainDate darstellen kann.
pub fn year_month_within_limits(date: IsoDate) -> bool {
    match date.year {
        year if !(-271_821..=275_760).contains(&year) => false,
        -271_821 => date.month >= 4,
        275_760 => date.month <= 9,
        _ => true,
    }
}

/// PadISOYear: vier Stellen von 0 bis 9999, sonst ein Vorzeichen und
/// sechs Stellen.
pub fn pad_year(year: i64) -> String {
    if (0..=9999).contains(&year) {
        format!("{year:04}")
    } else {
        let sign = if year > 0 { '+' } else { '-' };
        format!("{sign}{:06}", year.unsigned_abs())
    }
}

impl IsoDate {
    /// Das Datum wie in TemporalDateToString, ohne Kalender.
    pub fn to_iso_string(&self) -> String {
        format!("{}-{:02}-{:02}", pad_year(self.year), self.month, self.day)
    }
}

/// CalendarDateAdd für iso8601: Jahre und Monate zuerst, dann begrenzt
/// oder abgelehnt mit `overflow`, dann Wochen und Tage; ein RangeError,
/// wenn das Ergebnis außerhalb der Grenzen liegt.
pub fn add_duration(
    date: IsoDate,
    duration: &DateDuration,
    overflow: Overflow,
) -> Result<IsoDate, RangeError> {
    let years = duration.years as i64;
    let months = duration.months as i64;
    let (year, month) = balance_year_month(
        date.year.saturating_add(years),
        i64::from(date.month) + months,
    );
    let intermediate = regulate(year as f64, f64::from(month), f64::from(date.day), overflow)?;
    let days = (duration.days as i64).saturating_add((duration.weeks as i64).saturating_mul(7));
    let result = add_days(intermediate, days);
    if !within_limits(result) {
        return Err(RangeError);
    }
    Ok(result)
}

/// CompareSurpasses für ein Datum, das es nicht geben muss: ob
/// `(year, month, day)` in Richtung `sign` über `target` hinausgeht.
fn surpasses(sign: i64, year: i64, month: i64, day: i64, target: IsoDate) -> bool {
    let order =
        (year, month, day).cmp(&(target.year, i64::from(target.month), i64::from(target.day)));
    sign * (order as i64) > 0
}

/// CalendarDateUntil für iso8601: die Dauer von `one` bis `two`, ohne
/// Felder über `largest_unit`.
///
/// Die Spezifikation zählt in Schleifen mit ISODateSurpasses, Jahr für
/// Jahr, Monat für Monat und Tag für Tag; über die Grenzen von Temporal
/// wären das bis zu 2 × 10⁸ Durchläufe. Hier wird jede Zahl geschlossen
/// berechnet, wie im Polyfill des Vorschlags: Jahre und Monate sind der
/// Abstand der Jahre und Monatsindizes, eins weniger, wenn der Rest des
/// Datums darüber hinausginge; Tage sind der Abstand vom begrenzten
/// Zwischendatum in Tagen seit der Epoche, Wochen davon ein Siebtel.
/// Die Tests vergleichen das mit den Schleifen der Spezifikation.
///
/// Lesart: ISODateSurpasses gibt im Text (Stand b038883) schon *false*
/// zurück, wenn `months` 0 ist, bevor es Wochen und Tage prüft; dann
/// endeten die Schleifen für Wochen und Tage ohne Monate nie. Gemeint ist,
/// wie im Polyfill, dass nur der Vergleich nach den Monaten entfällt.
pub fn until(one: IsoDate, two: IsoDate, largest_unit: Unit) -> DateDuration {
    let sign: i64 = match two.cmp(&one) {
        std::cmp::Ordering::Equal => return DateDuration::default(),
        std::cmp::Ordering::Greater => 1,
        std::cmp::Ordering::Less => -1,
    };
    let month = i64::from(one.month);
    let day = i64::from(one.day);
    let mut years = 0;
    let mut months = 0;
    if matches!(largest_unit, Unit::Year | Unit::Month) {
        let mut candidate = two.year - one.year;
        if surpasses(sign, one.year + candidate, month, day, two) {
            candidate -= sign;
        }
        if candidate * sign > 0 {
            years = candidate;
        }
        let start = (one.year + years) * 12 + month - 1;
        let target = two.year * 12 + i64::from(two.month) - 1;
        let mut candidate = target - start;
        let (year, month) = balance_year_month(one.year + years, month + candidate);
        if surpasses(sign, year, i64::from(month), day, two) {
            candidate -= sign;
        }
        if candidate * sign > 0 {
            months = candidate;
        }
        if largest_unit == Unit::Month {
            months += years * 12;
            years = 0;
        }
    }
    let (year, month) = balance_year_month(one.year + years, i64::from(one.month) + months);
    let intermediate = constrain(year, month, one.day);
    let mut days = epoch_days(two) - epoch_days(intermediate);
    let mut weeks = 0;
    if largest_unit == Unit::Week {
        weeks = days / 7;
        days %= 7;
    }
    DateDuration {
        years: years as f64,
        months: months as f64,
        weeks: weeks as f64,
        days: days as f64,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(year: i64, month: u8, day: u8) -> IsoDate {
        IsoDate { year, month, day }
    }

    #[test]
    fn epoch_days_round_trip() {
        assert_eq!(epoch_days(date(1970, 1, 1)), 0);
        assert_eq!(epoch_days(date(2000, 3, 1)), 11_017);
        assert_eq!(epoch_days(date(-271_821, 4, 20)), -100_000_000);
        assert_eq!(epoch_days(date(275_760, 9, 13)), 100_000_000);
        for days in (-800_000..800_000).step_by(997) {
            assert_eq!(epoch_days(from_epoch_days(days)), days);
        }
        let start = epoch_days(date(-1, 12, 25));
        let mut current = date(-1, 12, 25);
        for days in start..start + 2000 {
            assert_eq!(from_epoch_days(days), current);
            current = if current.day < days_in_month(current.year, current.month) {
                date(current.year, current.month, current.day + 1)
            } else if current.month < 12 {
                date(current.year, current.month + 1, 1)
            } else {
                date(current.year + 1, 1, 1)
            };
        }
    }

    #[test]
    fn calendar_fields() {
        assert!(is_leap_year(2000) && is_leap_year(-4) && is_leap_year(0));
        assert!(!is_leap_year(1900) && !is_leap_year(-1));
        assert_eq!(day_of_week(date(1970, 1, 1)), 4);
        assert_eq!(day_of_week(date(2024, 12, 1)), 7);
        assert_eq!(day_of_year(date(2024, 12, 31)), 366);
        assert_eq!(
            week_of_year(date(2019, 12, 31)),
            YearWeek {
                week: 1,
                year: 2020
            }
        );
        assert_eq!(
            week_of_year(date(2021, 1, 1)),
            YearWeek {
                week: 53,
                year: 2020
            }
        );
        assert_eq!(
            week_of_year(date(2022, 1, 1)),
            YearWeek {
                week: 52,
                year: 2021
            }
        );
        assert_eq!(
            week_of_year(date(2020, 6, 15)),
            YearWeek {
                week: 25,
                year: 2020
            }
        );
        assert!(is_valid(2024.0, 2.0, 29.0) && !is_valid(2023.0, 2.0, 29.0));
        assert_eq!(
            regulate(2023.0, 13.0, 40.0, Overflow::Constrain),
            Ok(date(2023, 12, 31))
        );
        assert_eq!(
            regulate(2023.0, 2.0, 29.0, Overflow::Reject),
            Err(RangeError)
        );
        assert_eq!(balance_year_month(2020, 0), (2019, 12));
        assert_eq!(balance_year_month(2020, 25), (2022, 1));
    }

    #[test]
    fn limits_and_strings() {
        assert!(within_limits(date(-271_821, 4, 19)));
        assert!(!within_limits(date(-271_821, 4, 18)));
        assert!(within_limits(date(275_760, 9, 13)));
        assert!(!within_limits(date(275_760, 9, 14)));
        assert_eq!(date(2020, 1, 5).to_iso_string(), "2020-01-05");
        assert_eq!(date(-1, 1, 5).to_iso_string(), "-000001-01-05");
        assert_eq!(date(10_000, 1, 5).to_iso_string(), "+010000-01-05");
    }

    #[test]
    fn adding() {
        let duration = |years, months, weeks, days| DateDuration {
            years,
            months,
            weeks,
            days,
        };
        let jan31 = date(2020, 1, 31);
        assert_eq!(
            add_duration(jan31, &duration(0.0, 1.0, 0.0, 0.0), Overflow::Constrain),
            Ok(date(2020, 2, 29))
        );
        assert_eq!(
            add_duration(jan31, &duration(0.0, 1.0, 0.0, 0.0), Overflow::Reject),
            Err(RangeError)
        );
        assert_eq!(
            add_duration(jan31, &duration(1.0, -13.0, 1.0, 1.0), Overflow::Constrain),
            Ok(date(2020, 1, 8))
        );
        assert_eq!(
            add_duration(
                jan31,
                &duration(300_000.0, 0.0, 0.0, 0.0),
                Overflow::Constrain
            ),
            Err(RangeError)
        );
    }

    /// CalendarDateUntil mit den Schleifen der Spezifikation, als
    /// Vergleich.
    fn until_by_loops(one: IsoDate, two: IsoDate, largest_unit: Unit) -> DateDuration {
        let sign: i64 = match two.cmp(&one) {
            std::cmp::Ordering::Equal => return DateDuration::default(),
            std::cmp::Ordering::Greater => 1,
            std::cmp::Ordering::Less => -1,
        };
        let surpass = |years: i64, months: i64, weeks: i64, days: i64| {
            let y0 = one.year + years;
            if surpasses(sign, y0, i64::from(one.month), i64::from(one.day), two) {
                return true;
            }
            let (year, month) = balance_year_month(y0, i64::from(one.month) + months);
            if months != 0 && surpasses(sign, year, i64::from(month), i64::from(one.day), two) {
                return true;
            }
            if weeks == 0 && days == 0 {
                return false;
            }
            let regulated = constrain(year, month, one.day);
            let balanced = add_days(regulated, 7 * weeks + days);
            surpasses(
                sign,
                balanced.year,
                i64::from(balanced.month),
                i64::from(balanced.day),
                two,
            )
        };
        let (mut years, mut months, mut weeks, mut days) = (0, 0, 0, 0);
        if largest_unit == Unit::Year {
            while !surpass(years + sign, 0, 0, 0) {
                years += sign;
            }
        }
        if matches!(largest_unit, Unit::Year | Unit::Month) {
            while !surpass(years, months + sign, 0, 0) {
                months += sign;
            }
        }
        if largest_unit == Unit::Week {
            while !surpass(years, months, weeks + sign, 0) {
                weeks += sign;
            }
        }
        while !surpass(years, months, weeks, days + sign) {
            days += sign;
        }
        DateDuration {
            years: years as f64,
            months: months as f64,
            weeks: weeks as f64,
            days: days as f64,
        }
    }

    #[test]
    fn until_matches_the_loops() {
        let mut dates = Vec::new();
        for year in [2019, 2020, 2021, 2024] {
            for month in [1, 2, 3, 12] {
                for day in [1, 28, 29, 30, 31] {
                    if u8::try_from(day).is_ok_and(|day| day <= days_in_month(year, month)) {
                        dates.push(date(year, month, day as u8));
                    }
                }
            }
        }
        for &one in &dates {
            for &two in &dates {
                for unit in [Unit::Year, Unit::Month, Unit::Week, Unit::Day] {
                    assert_eq!(
                        until(one, two, unit),
                        until_by_loops(one, two, unit),
                        "{one:?} {two:?} {unit:?}"
                    );
                }
            }
        }
        assert_eq!(
            until(date(2020, 1, 31), date(2020, 3, 1), Unit::Month),
            DateDuration {
                years: 0.0,
                months: 1.0,
                weeks: 0.0,
                days: 1.0,
            }
        );
    }
}
