//! Exakte Zeitpunkte für Temporal.Instant (Anker
//! sec-temporal-instant-abstract-ops): IsValidEpochNanoseconds,
//! AddInstant, AddDurationToInstant nach dem Lesen der Dauer,
//! DifferenceInstant, RoundTemporalInstant, TemporalInstantToString und
//! die Rechnung von ToTemporalInstant nach ParseISODateTime.
//!
//! [[EpochNanoseconds]] ist hier ein `i128`. Gültige Werte liegen
//! zwischen nsMinInstant und nsMaxInstant (±8,64 × 10²¹, gut 2⁷²); jede
//! Summe mit einer Zeitdauer (höchstens 2⁵³ × 10⁹, gut 2⁸³) und jede
//! Differenz zweier gültiger Werte passt also ohne Überlauf.
//!
//! Zeitzonen gibt es bis zu den Daten der IANA nur als UTC und als festen
//! Abstand ([`crate::time_zone`]); GetISODateTimeFor und
//! GetOffsetNanosecondsFor nehmen deshalb den Abstand in Nanosekunden.

use crate::RangeError;
use crate::calendar::{Calendar, ShowCalendar};
use crate::date::{self, DateTime, IsoDate, NS_MAX_INSTANT};
use crate::date_time;
use crate::duration::{self, DateDuration, Duration, Precision};
use crate::parse::date_time::{DateTimeParse, parse_offset_nanoseconds};
use crate::rounding::{RoundingMode, round_to_increment_as_if_positive};
use crate::time;
use crate::time_zone::format_offset_rounded;
use crate::unit::{NS_PER_DAY, Unit};

/// Die Tage von der Epoche bis zur Grenze, die CheckISODaysRange prüft.
const DAYS_RANGE: i64 = 100_000_000;

/// IsValidEpochNanoseconds.
pub fn is_valid_epoch_nanoseconds(epoch_nanoseconds: i128) -> bool {
    (-NS_MAX_INSTANT..=NS_MAX_INSTANT).contains(&epoch_nanoseconds)
}

/// AddInstant: `time` ist eine Zeitdauer in Nanosekunden; ein RangeError,
/// wenn das Ergebnis außerhalb der Grenzen liegt.
pub fn add_time(epoch_nanoseconds: i128, time: i128) -> Result<i128, RangeError> {
    let result = epoch_nanoseconds.checked_add(time).ok_or(RangeError)?;
    if !is_valid_epoch_nanoseconds(result) {
        return Err(RangeError);
    }
    Ok(result)
}

/// AddDurationToInstant nach ToTemporalDuration; bei `subtract` ist die
/// Dauer schon negiert. Eine Dauer mit Tagen oder größeren Einheiten ist
/// ein RangeError (TemporalUnitCategory von DefaultTemporalLargestUnit ist
/// dann ~date~).
pub fn add_duration(epoch_nanoseconds: i128, duration: &Duration) -> Result<i128, RangeError> {
    if duration.default_largest_unit().is_date() {
        return Err(RangeError);
    }
    // ToInternalDurationRecordWith24HourDays: Tage gibt es hier keine.
    add_time(epoch_nanoseconds, duration.time())
}

/// DifferenceInstant mit TemporalDurationFromInternal: die Dauer von `one`
/// bis `two`, gerundet und bis `largest_unit` zusammengefasst. Die
/// Einheiten sind Zeiteinheiten.
pub fn difference(
    one: i128,
    two: i128,
    increment: i128,
    smallest_unit: Unit,
    mode: RoundingMode,
    largest_unit: Unit,
) -> Result<Duration, RangeError> {
    // TimeDurationFromEpochNanosecondsDifference: dem Betrag nach höchstens
    // 2 × nsMaxInstant, weit unter maxTimeDuration.
    let time = two - one;
    let rounded = duration::round_time(time, increment, smallest_unit, mode)?;
    duration::from_internal(DateDuration::default(), rounded, largest_unit)
}

/// RoundTemporalInstant: `unit` ist eine Zeiteinheit. Teilt `increment`
/// die Länge eines Tags, wie es `round` und `toString` sicherstellen,
/// bleibt das Ergebnis eines gültigen Werts gültig, denn nsMaxInstant ist
/// ein Vielfaches eines Tags.
pub fn round(epoch_nanoseconds: i128, increment: i128, unit: Unit, mode: RoundingMode) -> i128 {
    let length = unit.nanoseconds().unwrap_or(NS_PER_DAY);
    round_to_increment_as_if_positive(epoch_nanoseconds, increment.saturating_mul(length), mode)
}

/// Die größte Schrittweite für `round` mit `unit`: so viele Einheiten hat
/// ein Tag (HoursPerDay bis nsPerDay). `unit` ist eine Zeiteinheit.
pub fn maximum_round_increment(unit: Unit) -> i128 {
    NS_PER_DAY / unit.nanoseconds().unwrap_or(NS_PER_DAY)
}

/// GetISODateTimeFor mit dem Abstand `offset` in Nanosekunden: Datum und
/// Uhrzeit an der Wanduhr (GetISOPartsFromEpoch und BalanceISODateTime).
pub fn date_time_for(epoch_nanoseconds: i128, offset: i64) -> DateTime {
    let local = epoch_nanoseconds + i128::from(offset);
    let (days, time) = time::balance(local);
    DateTime {
        // Dem Betrag nach höchstens 10⁸ + 1 Tage.
        date: date::from_epoch_days(days as i64),
        time,
    }
}

/// TemporalInstantToString: mit `offset` (in Nanosekunden, aus der
/// Zeitzone der Option `timeZone`) an der Wanduhr dieser Zeitzone und mit
/// ihrem Abstand, auf Minuten gerundet (FormatDateTimeUTCOffsetRounded),
/// sonst in UTC mit `Z`.
pub fn to_iso_string(epoch_nanoseconds: i128, offset: Option<i64>, precision: Precision) -> String {
    let date_time = date_time_for(epoch_nanoseconds, offset.unwrap_or(0));
    let text =
        date_time::to_iso_string(date_time, Calendar::Iso8601, precision, ShowCalendar::Never);
    match offset {
        None => format!("{text}Z"),
        Some(offset) => format!("{text}{}", format_offset_rounded(offset)),
    }
}

/// ToTemporalInstant nach ParseISODateTime mit |TemporalInstantString|:
/// die Uhrzeit minus dem Abstand (BalanceISODateTime), CheckISODaysRange,
/// GetUTCEpochNanoseconds und IsValidEpochNanoseconds.
pub fn from_parse(parse: &DateTimeParse) -> Result<i128, RangeError> {
    let offset = if parse.time_zone.z {
        0
    } else {
        let text = parse.time_zone.offset.as_deref().ok_or(RangeError)?;
        parse_offset_nanoseconds(&text.encode_utf16().collect::<Vec<_>>())?
    };
    let time = parse.time.ok_or(RangeError)?;
    let date = IsoDate {
        year: parse.year.ok_or(RangeError)?,
        month: parse.month,
        day: parse.day,
    };
    let (days, time) = time::balance(time.nanoseconds() - i128::from(offset));
    // Der Abstand ist kleiner als ein Tag, also ist `days` −1, 0 oder 1.
    let date = date::add_days(date, days as i64);
    if date::epoch_days(date).abs() > DAYS_RANGE {
        return Err(RangeError);
    }
    let epoch_nanoseconds = date::utc_epoch_nanoseconds(DateTime { date, time });
    if !is_valid_epoch_nanoseconds(epoch_nanoseconds) {
        return Err(RangeError);
    }
    Ok(epoch_nanoseconds)
}

/// [[EpochNanoseconds]] als zwei Numbers, die beide genau darstellbar
/// sind: die ganzen Sekunden (abgerundet, dem Betrag nach höchstens
/// 8,64 × 10¹²) und die Nanosekunden darin (0 bis 10⁹ − 1).
pub fn to_parts(epoch_nanoseconds: i128) -> [f64; 2] {
    const NS_PER_SECOND: i128 = 1_000_000_000;
    [
        epoch_nanoseconds.div_euclid(NS_PER_SECOND) as f64,
        epoch_nanoseconds.rem_euclid(NS_PER_SECOND) as f64,
    ]
}

/// Die Umkehrung von [`to_parts`].
pub fn from_parts(parts: [f64; 2]) -> i128 {
    parts[0] as i128 * 1_000_000_000 + parts[1] as i128
}

/// Ganze Millisekunden seit der Epoche als Nanosekunden, wie
/// Temporal.Instant.fromEpochMilliseconds und
/// Date.prototype.toTemporalInstant sie rechnen: `None`, wenn die Zahl
/// keine ganze ist (NumberToBigInt wirft dann einen RangeError), ein
/// RangeError, wenn das Ergebnis außerhalb der Grenzen liegt.
pub fn from_epoch_milliseconds(milliseconds: f64) -> Option<Result<i128, RangeError>> {
    if !milliseconds.is_finite() || milliseconds.fract() != 0.0 {
        return None;
    }
    // nsMaxInstant sind 8,64 × 10¹⁵ Millisekunden; jede ganze Number
    // darunter ist als i128 genau.
    if milliseconds.abs() > 8.64e15 {
        return Some(Err(RangeError));
    }
    Some(Ok(milliseconds as i128 * 1_000_000))
}

/// floor(ns / 10⁶) als Number für `epochMilliseconds`; dem Betrag nach
/// höchstens 8,64 × 10¹⁵, also genau.
pub fn epoch_milliseconds(epoch_nanoseconds: i128) -> f64 {
    epoch_nanoseconds.div_euclid(1_000_000) as f64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::date_time::{Goal, parse_iso_date_time};

    fn parse(text: &str) -> Result<i128, RangeError> {
        let units: Vec<u16> = text.encode_utf16().collect();
        from_parse(&parse_iso_date_time(&units, &[Goal::Instant])?)
    }

    #[test]
    fn limits() {
        assert!(is_valid_epoch_nanoseconds(NS_MAX_INSTANT));
        assert!(is_valid_epoch_nanoseconds(-NS_MAX_INSTANT));
        assert!(!is_valid_epoch_nanoseconds(NS_MAX_INSTANT + 1));
        assert!(!is_valid_epoch_nanoseconds(-NS_MAX_INSTANT - 1));
        assert_eq!(add_time(NS_MAX_INSTANT, 0), Ok(NS_MAX_INSTANT));
        assert_eq!(add_time(NS_MAX_INSTANT, 1), Err(RangeError));
        assert_eq!(add_time(-NS_MAX_INSTANT, -1), Err(RangeError));
        assert_eq!(
            add_time(-NS_MAX_INSTANT, 2 * NS_MAX_INSTANT),
            Ok(NS_MAX_INSTANT)
        );
    }

    #[test]
    fn strings() {
        assert_eq!(parse("1970-01-01T00:00Z"), Ok(0));
        assert_eq!(parse("1970-01-01T00:00:00.000000001+00:00"), Ok(1));
        assert_eq!(parse("1970-01-01T01:00+01:00"), Ok(0));
        assert_eq!(parse("1969-12-31T23:59:59.999999999Z"), Ok(-1));
        // Eine Schaltsekunde wird 59.
        assert_eq!(parse("2016-12-31T23:59:60Z"), parse("2016-12-31T23:59:59Z"));
        assert_eq!(parse("+275760-09-13T00:00Z"), Ok(NS_MAX_INSTANT));
        assert_eq!(parse("-271821-04-20T00:00Z"), Ok(-NS_MAX_INSTANT));
        assert_eq!(parse("+275760-09-13T00:00:00.000000001Z"), Err(RangeError));
        assert_eq!(parse("-271821-04-19T23:59:59.999999999Z"), Err(RangeError));
        // Mit dem Abstand wieder in den Grenzen.
        assert_eq!(parse("+275760-09-13T01:00+01:00"), Ok(NS_MAX_INSTANT));
        assert_eq!(parse("-271821-04-19T23:00-01:00"), Ok(-NS_MAX_INSTANT));
        // CheckISODaysRange vor GetUTCEpochNanoseconds.
        assert_eq!(parse("+999999-12-31T23:59Z"), Err(RangeError));
        assert_eq!(parse("-999999-01-01T00:00Z"), Err(RangeError));
        // Ohne Abstand oder Z ist es kein Instant.
        assert_eq!(parse("1970-01-01T00:00"), Err(RangeError));
        assert_eq!(parse("1970-01-01T00:00Z[UTC][u-ca=iso8601]"), Ok(0));
    }

    #[test]
    fn rounding_and_text() {
        let ns = 1_000_000_123_987_500_i128;
        assert_eq!(
            round(ns, 1, Unit::Microsecond, RoundingMode::HalfExpand),
            1_000_000_123_988_000
        );
        assert_eq!(
            round(-ns, 1, Unit::Microsecond, RoundingMode::HalfExpand),
            -1_000_000_123_987_000
        );
        assert_eq!(
            round(-ns, 1, Unit::Microsecond, RoundingMode::Floor),
            -1_000_000_123_988_000
        );
        assert_eq!(
            round(-ns, 1, Unit::Microsecond, RoundingMode::Trunc),
            -1_000_000_123_988_000
        );
        assert_eq!(
            round(NS_MAX_INSTANT - 1, 1, Unit::Hour, RoundingMode::Ceil),
            NS_MAX_INSTANT
        );
        assert_eq!(maximum_round_increment(Unit::Hour), 24);
        assert_eq!(maximum_round_increment(Unit::Nanosecond), NS_PER_DAY);
        assert_eq!(
            to_iso_string(ns, None, Precision::Auto),
            "1970-01-12T13:46:40.1239875Z"
        );
        assert_eq!(
            to_iso_string(ns, Some(-5 * 3_600_000_000_000), Precision::Minute),
            "1970-01-12T08:46-05:00"
        );
        assert_eq!(
            to_iso_string(-1, None, Precision::Digits(3)),
            "1969-12-31T23:59:59.999Z"
        );
        assert_eq!(
            to_iso_string(
                NS_MAX_INSTANT,
                Some(23 * 3_600_000_000_000 + 59 * 60_000_000_000),
                Precision::Auto
            ),
            "+275760-09-13T23:59:00+23:59"
        );
        assert_eq!(
            to_iso_string(
                -NS_MAX_INSTANT,
                Some(-(23 * 3_600_000_000_000)),
                Precision::Digits(0)
            ),
            "-271821-04-19T01:00:00-23:00"
        );
    }

    #[test]
    fn differences() {
        let hour = 3_600_000_000_000_i128;
        let result = difference(
            0,
            25 * hour + 1,
            1,
            Unit::Nanosecond,
            RoundingMode::Trunc,
            Unit::Hour,
        )
        .unwrap();
        assert_eq!(
            result.fields(),
            [0.0, 0.0, 0.0, 0.0, 25.0, 0.0, 0.0, 0.0, 0.0, 1.0]
        );
        let result = difference(
            0,
            -90 * 60_000_000_000,
            1,
            Unit::Hour,
            RoundingMode::HalfExpand,
            Unit::Hour,
        )
        .unwrap();
        assert_eq!(result.fields()[4], -2.0);
        // Die größte Differenz in Sekunden ist noch eine gültige Dauer.
        let result = difference(
            -NS_MAX_INSTANT,
            NS_MAX_INSTANT,
            1,
            Unit::Nanosecond,
            RoundingMode::Trunc,
            Unit::Second,
        )
        .unwrap();
        assert_eq!(result.fields()[6], 17_280_000_000_000.0);
        // In Nanosekunden wird sie eine ungenaue Number, aber gültig.
        assert!(
            difference(
                -NS_MAX_INSTANT,
                NS_MAX_INSTANT,
                1,
                Unit::Nanosecond,
                RoundingMode::Trunc,
                Unit::Nanosecond
            )
            .is_ok()
        );
    }

    #[test]
    fn durations() {
        let duration = Duration::new([0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0]).unwrap();
        assert_eq!(add_duration(0, &duration), Ok(3_600_000_000_000));
        assert_eq!(add_duration(NS_MAX_INSTANT, &duration), Err(RangeError));
        let days = Duration::new([0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]).unwrap();
        assert_eq!(add_duration(0, &days), Err(RangeError));
        let zero_days = Duration::new([0.0; 10]).unwrap();
        assert_eq!(add_duration(5, &zero_days), Ok(5));
    }

    #[test]
    fn parts_and_milliseconds() {
        for ns in [
            0,
            1,
            -1,
            999_999_999,
            -1_000_000_000,
            NS_MAX_INSTANT,
            -NS_MAX_INSTANT,
            -NS_MAX_INSTANT + 1,
        ] {
            assert_eq!(from_parts(to_parts(ns)), ns);
        }
        assert_eq!(to_parts(-1), [-1.0, 999_999_999.0]);
        assert_eq!(epoch_milliseconds(-1), -1.0);
        assert_eq!(epoch_milliseconds(-1_000_000), -1.0);
        assert_eq!(epoch_milliseconds(-1_000_001), -2.0);
        assert_eq!(from_epoch_milliseconds(1.5), None);
        assert_eq!(from_epoch_milliseconds(f64::NAN), None);
        assert_eq!(from_epoch_milliseconds(8.64e15), Some(Ok(NS_MAX_INSTANT)));
        assert_eq!(
            from_epoch_milliseconds(-8.64e15 - 1.0),
            Some(Err(RangeError))
        );
        assert_eq!(from_epoch_milliseconds(-0.0), Some(Ok(0)));
    }
}
