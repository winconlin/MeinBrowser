//! Temporal.Duration ohne JavaScript: die zehn Felder ([`Duration`]),
//! IsValidDuration, Zeitdauern in Nanosekunden, TemporalDurationFromInternal,
//! TemporalDurationToString und die Rechnungen der Methoden ohne
//! `relativeTo`.
//!
//! Eine Zeitdauer („time duration“) ist eine ganze Zahl von Nanosekunden
//! bis ±[`MAX_TIME_DURATION`]; hier ein `i128`. Die Spezifikation rechnet
//! mit mathematischen Werten; `i128` genügt, weil jedes Feld einer gültigen
//! Dauer kleiner als 2⁸⁴ ist (mit IsValidDuration sind es höchstens
//! 2⁵³ × 10⁹ Nanosekunden) und jede Einheit höchstens nsPerDay lang ist.

use crate::RangeError;
use crate::rounding::{RoundingMode, divide_to_f64, round_quotient, round_to_increment};
use crate::unit::{NS_PER_DAY, Unit, validate_rounding_increment};

/// maxTimeDuration = 2⁵³ × 10⁹ − 1.
pub const MAX_TIME_DURATION: i128 = (1 << 53) * 1_000_000_000 - 1;

/// Die Längen der Einheiten von Stunden bis Nanosekunden, in der
/// Reihenfolge der Felder.
const TIME_UNITS: [i128; 6] = [
    3_600_000_000_000,
    60_000_000_000,
    1_000_000_000,
    1_000_000,
    1_000,
    1,
];

/// Die Felder eines Temporal.Duration: [[Years]] bis [[Nanoseconds]], jedes
/// eine ganze Zahl, die eine Number genau darstellt.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Duration {
    pub years: f64,
    pub months: f64,
    pub weeks: f64,
    pub days: f64,
    pub hours: f64,
    pub minutes: f64,
    pub seconds: f64,
    pub milliseconds: f64,
    pub microseconds: f64,
    pub nanoseconds: f64,
}

/// Ein Date Duration Record: Jahre, Monate, Wochen und Tage.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DateDuration {
    pub years: f64,
    pub months: f64,
    pub weeks: f64,
    pub days: f64,
}

/// Wie viele Stellen nach dem Komma die Sekunden einer Zeichenkette haben:
/// ~auto~ (ohne Nullen am Ende), eine feste Zahl von 0 bis 9 oder ~minute~
/// (ganz ohne Sekunden, nur für Uhrzeiten).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Precision {
    Auto,
    Digits(u8),
    Minute,
}

/// Was ToSecondsStringPrecisionRecord liefert: die Genauigkeit, die
/// kleinste Einheit, die zur Zeichenkette beiträgt, und die Schrittweite,
/// auf die diese Einheit gerundet wird.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SecondsPrecision {
    pub precision: Precision,
    pub unit: Unit,
    pub increment: i128,
}

/// Was `round` als `largestUnit` bekommen hat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LargestUnit {
    /// Die Option fehlt (~unset~).
    Unset,
    /// `"auto"`.
    Auto,
    Unit(Unit),
}

/// Die Optionen von `round` ohne `relativeTo`, gelesen und einzeln geprüft.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoundOptions {
    pub largest_unit: LargestUnit,
    /// `None` für ~unset~.
    pub smallest_unit: Option<Unit>,
    pub increment: i128,
    pub mode: RoundingMode,
}

impl Duration {
    /// Die Dauer aus den zehn Feldern in der Reihenfolge der Spezifikation,
    /// ohne Prüfung.
    pub fn from_fields(fields: [f64; 10]) -> Duration {
        let [
            years,
            months,
            weeks,
            days,
            hours,
            minutes,
            seconds,
            milliseconds,
            microseconds,
            nanoseconds,
        ] = fields;
        Duration {
            years,
            months,
            weeks,
            days,
            hours,
            minutes,
            seconds,
            milliseconds,
            microseconds,
            nanoseconds,
        }
    }

    /// Die zehn Felder in der Reihenfolge der Spezifikation.
    pub fn fields(&self) -> [f64; 10] {
        [
            self.years,
            self.months,
            self.weeks,
            self.days,
            self.hours,
            self.minutes,
            self.seconds,
            self.milliseconds,
            self.microseconds,
            self.nanoseconds,
        ]
    }

    /// Was CreateTemporalDuration in die Felder schreibt: ein RangeError,
    /// wenn IsValidDuration scheitert, sonst die Werte mit +0 statt −0
    /// (ℝ(𝔽(x)) kennt keine negative Null).
    pub fn new(fields: [f64; 10]) -> Result<Duration, RangeError> {
        if !is_valid(&fields) {
            return Err(RangeError);
        }
        Ok(Duration::from_fields(fields.map(|field| field + 0.0)))
    }

    /// DurationSign.
    pub fn sign(&self) -> i32 {
        sign_of(&self.fields())
    }

    /// DefaultTemporalLargestUnit: die größte Einheit, deren Feld nicht 0
    /// ist, sonst Nanosekunden.
    pub fn default_largest_unit(&self) -> Unit {
        Unit::ALL
            .into_iter()
            .zip(self.fields())
            .find(|&(_, field)| field != 0.0)
            .map_or(Unit::Nanosecond, |(unit, _)| unit)
    }

    /// CreateNegatedTemporalDuration.
    pub fn negated(&self) -> Duration {
        Duration::from_fields(self.fields().map(|field| -field + 0.0))
    }

    /// Die Dauer mit den Beträgen aller Felder, für `abs`.
    pub fn abs(&self) -> Duration {
        Duration::from_fields(self.fields().map(f64::abs))
    }

    /// Jahre, Monate, Wochen und Tage als Date Duration Record.
    pub fn date(&self) -> DateDuration {
        DateDuration {
            years: self.years,
            months: self.months,
            weeks: self.weeks,
            days: self.days,
        }
    }

    /// TimeDurationFromComponents mit den Stunden bis Nanosekunden, die
    /// Zeitdauer von ToInternalDurationRecord.
    pub fn time(&self) -> i128 {
        let fields = self.fields();
        TIME_UNITS
            .iter()
            .zip(&fields[4..])
            .map(|(&unit, &field)| integer(field).saturating_mul(unit))
            .fold(0_i128, i128::saturating_add)
    }

    /// Die Zeitdauer von ToInternalDurationRecordWith24HourDays: die
    /// Stunden bis Nanosekunden und die Tage zu je 24 Stunden. Für eine
    /// gültige Dauer kann Add24HourDaysToTimeDuration nicht scheitern.
    pub fn time_with_days(&self) -> i128 {
        integer(self.days)
            .saturating_mul(NS_PER_DAY)
            .saturating_add(self.time())
    }

    /// TemporalDurationToString mit der Genauigkeit `precision` (~auto~
    /// oder 0 bis 9 Stellen).
    pub fn to_iso_string(&self, precision: Precision) -> String {
        let mut result = String::new();
        if self.sign() < 0 {
            result.push('-');
        }
        result.push('P');
        let date = [
            (self.years, 'Y'),
            (self.months, 'M'),
            (self.weeks, 'W'),
            (self.days, 'D'),
        ];
        for (field, designator) in date {
            if field != 0.0 {
                push_integer(&mut result, field);
                result.push(designator);
            }
        }
        let mut time = String::new();
        for (field, designator) in [(self.hours, 'H'), (self.minutes, 'M')] {
            if field != 0.0 {
                push_integer(&mut time, field);
                time.push(designator);
            }
        }
        let zero_minutes_and_higher = self.default_largest_unit() >= Unit::Second;
        let seconds = Duration {
            seconds: self.seconds,
            milliseconds: self.milliseconds,
            microseconds: self.microseconds,
            nanoseconds: self.nanoseconds,
            ..Duration::default()
        }
        .time()
        .unsigned_abs();
        if seconds != 0 || zero_minutes_and_higher || precision != Precision::Auto {
            time.push_str(&(seconds / 1_000_000_000).to_string());
            let fraction = u32::try_from(seconds % 1_000_000_000).unwrap_or(0);
            time.push_str(&format_fractional_seconds(fraction, precision));
            time.push('S');
        }
        if !time.is_empty() {
            result.push('T');
            result.push_str(&time);
        }
        result
    }
}

impl DateDuration {
    /// DateDurationSign.
    pub fn sign(&self) -> i32 {
        sign_of(&[self.years, self.months, self.weeks, self.days])
    }
}

/// Das Vorzeichen des ersten Felds, das nicht 0 ist.
fn sign_of(fields: &[f64]) -> i32 {
    for &field in fields {
        if field < 0.0 {
            return -1;
        }
        if field > 0.0 {
            return 1;
        }
    }
    0
}

/// Eine ganze Zahl als `f64` als `i128`. Für Werte über 2¹²⁷ ist es die
/// Grenze; so groß wird kein Feld einer gültigen Dauer.
fn integer(field: f64) -> i128 {
    field as i128
}

/// Hängt den Betrag der ganzen Zahl `field` dezimal und genau an, ohne
/// Exponent („formatted as a decimal number“). Felder gültiger Dauern sind
/// kleiner als 2⁸⁴, `u128` fasst sie also genau.
fn push_integer(text: &mut String, field: f64) {
    text.push_str(&(field.abs() as u128).to_string());
}

/// IsValidDuration für die zehn Felder.
pub fn is_valid(fields: &[f64; 10]) -> bool {
    if fields
        .iter()
        .any(|field| !field.is_finite() || field.fract() != 0.0)
    {
        return false;
    }
    let mut sign = 0;
    for &field in fields {
        if field < 0.0 {
            if sign > 0 {
                return false;
            }
            sign = -1;
        } else if field > 0.0 {
            if sign < 0 {
                return false;
            }
            sign = 1;
        }
    }
    const LIMIT: f64 = 4_294_967_296.0;
    if fields[..3].iter().any(|field| field.abs() >= LIMIT) {
        return false;
    }
    // Alle Felder haben dasselbe Vorzeichen, die Beträge der Beiträge
    // addieren sich also zum Betrag der Summe. Ein Betrag ab 2¹²⁸ wird zu
    // `u128::MAX`, sonst genau; läuft ein Produkt oder die Summe über, ist
    // die Summe größer als `u128::MAX` und damit weit über maxTimeDuration.
    let units = std::iter::once(NS_PER_DAY).chain(TIME_UNITS);
    let mut total: u128 = 0;
    for (unit, &field) in units.zip(&fields[3..]) {
        let part = (field.abs() as u128).checked_mul(unit.unsigned_abs());
        match part.and_then(|part| total.checked_add(part)) {
            Some(sum) => total = sum,
            None => return false,
        }
    }
    total <= MAX_TIME_DURATION.unsigned_abs()
}

/// FormatFractionalSeconds: ein Punkt und die Stellen der Nanosekunden
/// `subsecond` (0 bis 999.999.999), bei ~auto~ ohne Nullen am Ende, sonst
/// auf `precision` Stellen abgeschnitten; leer bei 0 Stellen oder bei
/// ~auto~ und 0.
pub fn format_fractional_seconds(subsecond: u32, precision: Precision) -> String {
    let digits = format!("{subsecond:09}");
    let fraction = match precision {
        Precision::Auto => digits.trim_end_matches('0'),
        Precision::Digits(count) => digits.get(..usize::from(count.min(9))).unwrap_or(""),
        Precision::Minute => "",
    };
    if fraction.is_empty() {
        String::new()
    } else {
        format!(".{fraction}")
    }
}

/// ToSecondsStringPrecisionRecord. `digits` ist `None` für ~auto~, sonst 0
/// bis 9; `smallest_unit` ist `None` für ~unset~ und sonst eine Einheit
/// von Minuten bis Nanosekunden.
pub fn seconds_precision(smallest_unit: Option<Unit>, digits: Option<u8>) -> SecondsPrecision {
    let record = |precision, unit, increment| SecondsPrecision {
        precision,
        unit,
        increment,
    };
    match smallest_unit {
        Some(Unit::Minute) => record(Precision::Minute, Unit::Minute, 1),
        Some(Unit::Second) => record(Precision::Digits(0), Unit::Second, 1),
        Some(Unit::Millisecond) => record(Precision::Digits(3), Unit::Millisecond, 1),
        Some(Unit::Microsecond) => record(Precision::Digits(6), Unit::Microsecond, 1),
        Some(_) => record(Precision::Digits(9), Unit::Nanosecond, 1),
        None => match digits {
            None => record(Precision::Auto, Unit::Nanosecond, 1),
            Some(0) => record(Precision::Digits(0), Unit::Second, 1),
            Some(count @ 1..=3) => record(
                Precision::Digits(count),
                Unit::Millisecond,
                10_i128.pow(3 - u32::from(count)),
            ),
            Some(count @ 4..=6) => record(
                Precision::Digits(count),
                Unit::Microsecond,
                10_i128.pow(6 - u32::from(count)),
            ),
            Some(count) => record(
                Precision::Digits(count.min(9)),
                Unit::Nanosecond,
                10_i128.pow(9 - u32::from(count.min(9))),
            ),
        },
    }
}

/// AddTimeDuration.
pub fn add_time(one: i128, two: i128) -> Result<i128, RangeError> {
    let result = one.saturating_add(two);
    if result.unsigned_abs() > MAX_TIME_DURATION.unsigned_abs() {
        return Err(RangeError);
    }
    Ok(result)
}

/// RoundTimeDuration: die Zeitdauer auf ein Vielfaches von `increment`
/// mal der Länge von `unit` gerundet. `unit` ist eine Zeiteinheit oder
/// ein Tag.
pub fn round_time(
    time: i128,
    increment: i128,
    unit: Unit,
    mode: RoundingMode,
) -> Result<i128, RangeError> {
    let divisor = unit.nanoseconds().ok_or(RangeError)?;
    let rounded = round_to_increment(time, divisor.saturating_mul(increment), mode);
    if rounded.unsigned_abs() > MAX_TIME_DURATION.unsigned_abs() {
        return Err(RangeError);
    }
    Ok(rounded)
}

/// TotalTimeDuration: die Zeitdauer in `unit` (eine Zeiteinheit oder ein
/// Tag), genau gerundet zur nächsten Number.
pub fn total_time(time: i128, unit: Unit) -> f64 {
    divide_to_f64(time, unit.nanoseconds().unwrap_or(NS_PER_DAY))
}

/// TemporalDurationFromInternal: der Datumsteil und die Zeitdauer `time`,
/// deren Einheiten bis `largest_unit` zusammengefasst werden. Für die
/// Einheiten unter einer Sekunde kann ein Feld eine Zahl werden, die eine
/// Number nur gerundet darstellt; CreateTemporalDuration rundet sie wie
/// ℝ(𝔽(x)), und das Ergebnis kann ungültig sein.
pub fn from_internal(
    date: DateDuration,
    time: i128,
    largest_unit: Unit,
) -> Result<Duration, RangeError> {
    /// Wie viele Einheiten eines Felds eine des Felds davor ergeben, von
    /// Tagen bis Nanosekunden.
    const FACTORS: [u128; 6] = [24, 60, 60, 1000, 1000, 1000];
    let sign = if time < 0 { -1.0 } else { 1.0 };
    // Tage bis Nanosekunden; `top` ist das Feld der größten Einheit, bei
    // Datumseinheiten die Tage.
    let top = (largest_unit.max(Unit::Day) as usize) - (Unit::Day as usize);
    let mut parts = [0_u128; 7];
    let mut rest = time.unsigned_abs();
    for index in (top..FACTORS.len()).rev() {
        parts[index + 1] = rest % FACTORS[index];
        rest /= FACTORS[index];
    }
    parts[top] = rest;
    let [
        days,
        hours,
        minutes,
        seconds,
        milliseconds,
        microseconds,
        nanoseconds,
    ] = parts.map(|part| part as f64 * sign);
    Duration::new([
        date.years,
        date.months,
        date.weeks,
        date.days + days,
        hours,
        minutes,
        seconds,
        milliseconds,
        microseconds,
        nanoseconds,
    ])
}

/// AddDurations ohne Kalender: `other` ist schon negiert, wenn
/// subtrahiert wird.
pub fn add(duration: &Duration, other: &Duration) -> Result<Duration, RangeError> {
    let largest_unit = duration
        .default_largest_unit()
        .larger(other.default_largest_unit());
    if largest_unit.is_calendar() {
        return Err(RangeError);
    }
    let time = add_time(duration.time_with_days(), other.time_with_days())?;
    from_internal(DateDuration::default(), time, largest_unit)
}

/// Temporal.Duration.compare ohne `relativeTo`, nach dem Lesen der
/// Argumente: gleiche Felder ergeben 0, Kalendereinheiten einen
/// RangeError, sonst zählen Tage zu 24 Stunden.
pub fn compare(one: &Duration, two: &Duration) -> Result<i32, RangeError> {
    if one.fields() == two.fields() {
        return Ok(0);
    }
    if one.default_largest_unit().is_calendar() || two.default_largest_unit().is_calendar() {
        return Err(RangeError);
    }
    Ok(match one.time_with_days().cmp(&two.time_with_days()) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    })
}

/// Temporal.Duration.prototype.round ohne `relativeTo`, ab den Prüfungen
/// nach dem Lesen der Optionen.
pub fn round(duration: &Duration, options: RoundOptions) -> Result<Duration, RangeError> {
    let smallest_unit = options.smallest_unit.unwrap_or(Unit::Nanosecond);
    let existing_largest_unit = duration.default_largest_unit();
    let default_largest_unit = existing_largest_unit.larger(smallest_unit);
    let largest_unit = match options.largest_unit {
        LargestUnit::Unset if options.smallest_unit.is_none() => return Err(RangeError),
        LargestUnit::Unset | LargestUnit::Auto => default_largest_unit,
        LargestUnit::Unit(unit) => unit,
    };
    if largest_unit.larger(smallest_unit) != largest_unit {
        return Err(RangeError);
    }
    if let Some(maximum) = smallest_unit.maximum_increment() {
        validate_rounding_increment(options.increment, maximum, false)?;
    }
    if options.increment > 1 && largest_unit != smallest_unit && smallest_unit.is_date() {
        return Err(RangeError);
    }
    if existing_largest_unit.is_calendar() || largest_unit.is_calendar() {
        return Err(RangeError);
    }
    let time = duration.time_with_days();
    if smallest_unit == Unit::Day {
        let increment = options.increment;
        let days = round_quotient(time, NS_PER_DAY.saturating_mul(increment), options.mode)
            .saturating_mul(increment);
        let days = days as f64;
        if !is_valid(&[0.0, 0.0, 0.0, days, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]) {
            return Err(RangeError);
        }
        let date = DateDuration {
            days,
            ..DateDuration::default()
        };
        return from_internal(date, 0, largest_unit);
    }
    let time = round_time(time, options.increment, smallest_unit, options.mode)?;
    from_internal(DateDuration::default(), time, largest_unit)
}

/// Temporal.Duration.prototype.total ohne `relativeTo`.
pub fn total(duration: &Duration, unit: Unit) -> Result<f64, RangeError> {
    if duration.default_largest_unit().is_calendar() || unit.is_calendar() {
        return Err(RangeError);
    }
    Ok(total_time(duration.time_with_days(), unit))
}

/// Temporal.Duration.prototype.toString nach dem Lesen der Optionen:
/// `precision` aus [`seconds_precision`] und die Rundungsart.
pub fn to_string_rounded(
    duration: &Duration,
    precision: SecondsPrecision,
    mode: RoundingMode,
) -> Result<String, RangeError> {
    if precision.unit == Unit::Nanosecond && precision.increment == 1 {
        return Ok(duration.to_iso_string(precision.precision));
    }
    let largest_unit = duration.default_largest_unit();
    let time = round_time(duration.time(), precision.increment, precision.unit, mode)?;
    let rounded = from_internal(duration.date(), time, largest_unit.larger(Unit::Second))?;
    Ok(rounded.to_iso_string(precision.precision))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn duration(fields: [f64; 10]) -> Duration {
        Duration::new(fields).expect("gültig")
    }

    #[test]
    fn validity() {
        let max_seconds = 9_007_199_254_740_991.0;
        assert!(is_valid(&[
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            max_seconds,
            999.0,
            999.0,
            999.0
        ]));
        assert!(!is_valid(&[
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            max_seconds + 1.0,
            0.0,
            0.0,
            0.0
        ]));
        assert!(!is_valid(&[
            1.0, -1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0
        ]));
        assert!(!is_valid(&[
            4_294_967_296.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0
        ]));
        assert!(is_valid(&[
            -4_294_967_295.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0
        ]));
        assert!(!is_valid(&[
            0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1e300
        ]));
        assert!(!is_valid(&[
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            f64::INFINITY
        ]));
        assert!(!is_valid(&[
            0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.5
        ]));
        // Die größte Zeitdauer in Nanosekunden ist keine Number; gerundet
        // ist sie 2⁵³ × 10⁹ und damit zu groß.
        let max = MAX_TIME_DURATION as f64;
        assert!(!is_valid(&[
            0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, max
        ]));
        assert_eq!(
            Duration::new([-0.0; 10]).map(|d| d.years.is_sign_positive()),
            Ok(true)
        );
    }

    #[test]
    fn validity_without_overflow() {
        // Ein Feld unter 2¹⁰⁰, dessen Produkt mit der Einheit nicht in
        // `i128` passt, und Felder, deren Summe genau 2¹²⁸ Nanosekunden ist,
        // also in 128 Bits zu 0 würde.
        let days_2_99 = 633_825_300_114_114_700_748_351_602_688.0;
        let mut fields = [0.0; 10];
        for sign in [1.0, -1.0] {
            fields[3] = sign * days_2_99;
            assert!(!is_valid(&fields));
        }
        let mut wrapping = [0.0; 10];
        wrapping[3] = 3.938453320844195e24;
        wrapping[9] = 1.0280192988231768e22;
        assert_eq!(
            (wrapping[3] as u128)
                .wrapping_mul(NS_PER_DAY as u128)
                .wrapping_add(wrapping[9] as u128),
            0,
            "die Felder ergeben genau 2¹²⁸",
        );
        assert!(!is_valid(&wrapping));
        assert!(!is_valid(&wrapping.map(|field| -field)));
        let mut largest = [0.0; 10];
        largest[3] = f64::MAX;
        assert!(!is_valid(&largest));
    }

    #[test]
    fn balancing_from_internal() {
        let time = 90_061_001_001_001; // 1 Tag, 1 h, 1 min, 1 s, 1 ms, 1 µs, 1 ns
        let date = DateDuration::default();
        let day = from_internal(date, time, Unit::Day).map(|d| d.fields());
        assert_eq!(day, Ok([0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0]));
        let year = from_internal(date, -time, Unit::Year).map(|d| d.fields());
        assert_eq!(
            year,
            Ok([0.0, 0.0, 0.0, -1.0, -1.0, -1.0, -1.0, -1.0, -1.0, -1.0])
        );
        let hour = from_internal(date, time, Unit::Hour).map(|d| d.fields());
        assert_eq!(
            hour,
            Ok([0.0, 0.0, 0.0, 0.0, 25.0, 1.0, 1.0, 1.0, 1.0, 1.0])
        );
        let second = from_internal(date, time, Unit::Second).map(|d| d.fields());
        assert_eq!(
            second,
            Ok([0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 90_061.0, 1.0, 1.0, 1.0])
        );
        let ns = from_internal(date, time, Unit::Nanosecond).map(|d| d.fields());
        assert_eq!(
            ns,
            Ok([0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, time as f64])
        );
        // Die größte Zeitdauer in Nanosekunden wird gerundet ungültig.
        assert_eq!(
            from_internal(date, MAX_TIME_DURATION, Unit::Nanosecond),
            Err(RangeError)
        );
        assert!(from_internal(date, MAX_TIME_DURATION, Unit::Second).is_ok());
    }

    #[test]
    fn iso_strings() {
        let all = duration([1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 987.0, 654.0, 321.0]);
        assert_eq!(
            all.to_iso_string(Precision::Auto),
            "P1Y2M3W4DT5H6M7.987654321S"
        );
        assert_eq!(
            all.negated().to_iso_string(Precision::Digits(2)),
            "-P1Y2M3W4DT5H6M7.98S"
        );
        assert_eq!(Duration::default().to_iso_string(Precision::Auto), "PT0S");
        assert_eq!(
            Duration::default().to_iso_string(Precision::Digits(3)),
            "PT0.000S"
        );
        let days = duration([0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(days.to_iso_string(Precision::Auto), "P1D");
        assert_eq!(days.to_iso_string(Precision::Digits(0)), "P1DT0S");
        // Unterschiedliche Einheiten unter einer Sekunde fassen sich zu
        // Sekunden zusammen, auch über mehrere Sekunden.
        let sub = duration([0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1_500.0, 0.0, 1.0]);
        assert_eq!(sub.to_iso_string(Precision::Auto), "PT1.500000001S");
        // Große Felder genau und ohne Exponent.
        let big = duration([0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 2f64.powi(80)]);
        assert_eq!(
            big.to_iso_string(Precision::Auto),
            "PT1208925819614629.174706176S"
        );
    }

    #[test]
    fn rounding_without_relative_to() {
        let d = duration([0.0, 0.0, 0.0, 1.0, 12.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        let options = RoundOptions {
            largest_unit: LargestUnit::Unset,
            smallest_unit: Some(Unit::Day),
            increment: 1,
            mode: RoundingMode::HalfExpand,
        };
        assert_eq!(round(&d, options).map(|d| d.days), Ok(2.0));
        let hours = RoundOptions {
            largest_unit: LargestUnit::Unit(Unit::Hour),
            smallest_unit: None,
            ..options
        };
        assert_eq!(round(&d, hours).map(|d| d.hours), Ok(36.0));
        let none = RoundOptions {
            smallest_unit: None,
            ..options
        };
        assert_eq!(round(&d, none), Err(RangeError));
        let calendar = RoundOptions {
            largest_unit: LargestUnit::Unit(Unit::Month),
            ..options
        };
        assert_eq!(round(&d, calendar), Err(RangeError));
        let increment = RoundOptions {
            smallest_unit: Some(Unit::Hour),
            increment: 24,
            ..options
        };
        assert_eq!(round(&d, increment), Err(RangeError));
    }

    #[test]
    fn totals_and_sums() {
        let d = duration([0.0, 0.0, 0.0, 1.0, 12.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(total(&d, Unit::Day), Ok(1.5));
        assert_eq!(total(&d, Unit::Minute), Ok(2160.0));
        assert_eq!(total(&d, Unit::Week), Err(RangeError));
        let one_hour = duration([0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        let sum = add(&d, &one_hour.negated()).map(|d| d.fields());
        assert_eq!(sum, Ok([0.0, 0.0, 0.0, 1.0, 11.0, 0.0, 0.0, 0.0, 0.0, 0.0]));
        assert_eq!(compare(&d, &one_hour), Ok(1));
        assert_eq!(compare(&one_hour, &one_hour), Ok(0));
        let year = duration([1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(compare(&year, &one_hour), Err(RangeError));
        assert_eq!(compare(&year, &year), Ok(0));
    }

    #[test]
    fn strings_with_precision() {
        let d = duration([0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 59.0, 999.0, 999.0, 999.0]);
        let millis = seconds_precision(Some(Unit::Millisecond), None);
        assert_eq!(
            to_string_rounded(&d, millis, RoundingMode::Trunc),
            Ok("PT59.999S".into())
        );
        assert_eq!(
            to_string_rounded(&d, millis, RoundingMode::Ceil),
            Ok("PT60.000S".into())
        );
        let digits = seconds_precision(None, Some(0));
        assert_eq!(
            to_string_rounded(&d, digits, RoundingMode::HalfExpand),
            Ok("PT60S".into())
        );
        let auto = seconds_precision(None, None);
        assert_eq!(
            to_string_rounded(&d, auto, RoundingMode::Trunc),
            Ok("PT59.999999999S".into())
        );
        assert_eq!(seconds_precision(None, Some(2)).increment, 10);
        assert_eq!(seconds_precision(None, Some(7)).increment, 100);
    }
}
