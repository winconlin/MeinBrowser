//! Uhrzeiten ohne Datum: Time Records (Abschnitt „Time Records“ unter
//! Temporal.PlainTime) mit IsValidTime, RegulateTime, BalanceTime,
//! AddTime, DifferenceTime, RoundTime, CompareTimeRecord und
//! FormatTimeString.
//!
//! Eine Uhrzeit ist hier immer gültig; BalanceTime und die Operationen,
//! die es benutzen, geben die übergelaufenen Tage ([[Days]]) getrennt
//! zurück. Gerechnet wird über die Nanosekunden seit Mitternacht: Das
//! Zusammenfassen mit `floor` und `modulo` von den Nanosekunden bis zu
//! den Stunden ist dasselbe wie das Teilen der Summe durch die Länge
//! eines Tages.

use crate::RangeError;
use crate::duration::{Precision, format_fractional_seconds};
use crate::rounding::{RoundingMode, round_to_increment};
use crate::unit::{NS_PER_DAY, Unit};

/// Wie ein Wert außerhalb seines Bereichs behandelt wird
/// (GetTemporalOverflowOption).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overflow {
    /// ~constrain~: auf den Bereich begrenzen.
    Constrain,
    /// ~reject~: ein RangeError.
    Reject,
}

impl Overflow {
    /// Der Wert zu `"constrain"` oder `"reject"`.
    pub fn from_name(name: &str) -> Option<Overflow> {
        match name {
            "constrain" => Some(Overflow::Constrain),
            "reject" => Some(Overflow::Reject),
            _ => None,
        }
    }
}

/// Ein Time Record ohne [[Days]]; die Felder sind immer in ihren
/// Bereichen. Die Reihenfolge der Felder macht den abgeleiteten
/// Vergleich zu CompareTimeRecord.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Time {
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub millisecond: u16,
    pub microsecond: u16,
    pub nanosecond: u16,
}

/// Die Obergrenzen der sechs Felder, für IsValidTime und RegulateTime.
const MAXIMA: [f64; 6] = [23.0, 59.0, 59.0, 999.0, 999.0, 999.0];

/// Die Längen der sechs Felder in Nanosekunden.
const LENGTHS: [i128; 6] = [
    3_600_000_000_000,
    60_000_000_000,
    1_000_000_000,
    1_000_000,
    1_000,
    1,
];

impl Time {
    /// MidnightTimeRecord.
    pub const MIDNIGHT: Time = Time {
        hour: 0,
        minute: 0,
        second: 0,
        millisecond: 0,
        microsecond: 0,
        nanosecond: 0,
    };

    /// NoonTimeRecord.
    pub const NOON: Time = Time {
        hour: 12,
        ..Time::MIDNIGHT
    };

    /// Die Uhrzeit aus sechs Feldern, die schon gültig sind
    /// (CreateTimeRecord ohne Prüfung); andere Werte werden begrenzt.
    pub fn from_fields(fields: [f64; 6]) -> Time {
        let [hour, minute, second, millisecond, microsecond, nanosecond] =
            clamp(fields).map(|field| field as u16);
        Time {
            hour: hour as u8,
            minute: minute as u8,
            second: second as u8,
            millisecond,
            microsecond,
            nanosecond,
        }
    }

    /// Die sechs Felder von [[Hour]] bis [[Nanosecond]].
    pub fn fields(&self) -> [f64; 6] {
        [
            f64::from(self.hour),
            f64::from(self.minute),
            f64::from(self.second),
            f64::from(self.millisecond),
            f64::from(self.microsecond),
            f64::from(self.nanosecond),
        ]
    }

    /// Die Nanosekunden seit Mitternacht.
    pub fn nanoseconds(&self) -> i128 {
        self.fields()
            .iter()
            .zip(LENGTHS)
            .map(|(&field, length)| field as i128 * length)
            .sum()
    }

    /// Die Nanosekunden unterhalb der Sekunde (subSecondNanoseconds).
    pub fn subsecond_nanoseconds(&self) -> u32 {
        u32::from(self.millisecond) * 1_000_000
            + u32::from(self.microsecond) * 1_000
            + u32::from(self.nanosecond)
    }

    /// TimeRecordToString mit FormatTimeString.
    pub fn to_iso_string(&self, precision: Precision) -> String {
        let mut text = format!("{:02}:{:02}", self.hour, self.minute);
        if precision != Precision::Minute {
            text.push_str(&format!(":{:02}", self.second));
            text.push_str(&format_fractional_seconds(
                self.subsecond_nanoseconds(),
                precision,
            ));
        }
        text
    }
}

/// Begrenzt die sechs Felder auf ihre Bereiche (RegulateTime mit
/// ~constrain~).
fn clamp(fields: [f64; 6]) -> [f64; 6] {
    let mut result = fields;
    for (field, maximum) in result.iter_mut().zip(MAXIMA) {
        *field = field.clamp(0.0, maximum);
    }
    result
}

/// IsValidTime für sechs ganze Zahlen.
pub fn is_valid(fields: [f64; 6]) -> bool {
    fields
        .iter()
        .zip(MAXIMA)
        .all(|(&field, maximum)| (0.0..=maximum).contains(&field))
}

/// RegulateTime: begrenzt mit ~constrain~, ein RangeError mit ~reject~,
/// wenn ein Feld außerhalb seines Bereichs liegt.
pub fn regulate(fields: [f64; 6], overflow: Overflow) -> Result<Time, RangeError> {
    if overflow == Overflow::Reject && !is_valid(fields) {
        return Err(RangeError);
    }
    Ok(Time::from_fields(clamp(fields)))
}

/// BalanceTime für eine Zahl von Nanosekunden seit Mitternacht: die
/// übergelaufenen Tage ([[Days]], abgerundet) und die Uhrzeit.
pub fn balance(nanoseconds: i128) -> (i128, Time) {
    let days = nanoseconds.div_euclid(NS_PER_DAY);
    let mut rest = nanoseconds.rem_euclid(NS_PER_DAY);
    let mut fields = [0.0; 6];
    for (field, length) in fields.iter_mut().zip(LENGTHS) {
        *field = (rest / length) as f64;
        rest %= length;
    }
    (days, Time::from_fields(fields))
}

/// AddTime: die Uhrzeit nach der Zeitdauer `duration` (Nanosekunden) mit
/// den übergelaufenen Tagen.
pub fn add(time: Time, duration: i128) -> (i128, Time) {
    balance(time.nanoseconds().saturating_add(duration))
}

/// DifferenceTime: die Zeitdauer von `one` bis `two` in Nanosekunden,
/// dem Betrag nach kleiner als ein Tag.
pub fn difference(one: Time, two: Time) -> i128 {
    two.nanoseconds() - one.nanoseconds()
}

/// RoundTime: `unit` ist ein Tag oder eine Zeiteinheit. Für einen Tag ist
/// die Uhrzeit Mitternacht und die Tage sind das gerundete Ergebnis; sonst
/// wird der Teil ab `unit` gerundet und mit den größeren Feldern wieder
/// zusammengefasst.
pub fn round(time: Time, increment: i128, unit: Unit, mode: RoundingMode) -> (i128, Time) {
    let total = time.nanoseconds();
    let length = unit.nanoseconds().unwrap_or(NS_PER_DAY);
    // Die größeren Felder bleiben; gerundet wird der Rest ab `unit`. Für
    // Tage und Stunden ist das die ganze Uhrzeit.
    let above = match unit {
        Unit::Day | Unit::Hour => 0,
        _ => {
            let index = (unit as usize) - (Unit::Hour as usize);
            total - total % LENGTHS[index - 1]
        }
    };
    let quantity = total - above;
    let rounded = round_to_increment(quantity, increment.saturating_mul(length), mode);
    if unit == Unit::Day {
        return (rounded / NS_PER_DAY, Time::MIDNIGHT);
    }
    balance(above + rounded)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn time(fields: [f64; 6]) -> Time {
        Time::from_fields(fields)
    }

    #[test]
    fn validity_and_regulation() {
        assert!(is_valid([23.0, 59.0, 59.0, 999.0, 999.0, 999.0]));
        assert!(!is_valid([24.0, 0.0, 0.0, 0.0, 0.0, 0.0]));
        assert!(!is_valid([0.0, 0.0, 60.0, 0.0, 0.0, 0.0]));
        assert!(!is_valid([0.0, 0.0, 0.0, 0.0, 0.0, -1.0]));
        assert_eq!(
            regulate([25.0, -3.0, 61.0, 1e300, 5.0, 1000.0], Overflow::Constrain),
            Ok(time([23.0, 0.0, 59.0, 999.0, 5.0, 999.0]))
        );
        assert_eq!(
            regulate([25.0, 0.0, 0.0, 0.0, 0.0, 0.0], Overflow::Reject),
            Err(RangeError)
        );
    }

    #[test]
    fn balancing_and_adding() {
        let noon = Time::NOON;
        assert_eq!(
            add(noon, 13 * 3_600_000_000_000),
            (1, Time::MIDNIGHT.with_hour(1))
        );
        assert_eq!(
            add(noon, -13 * 3_600_000_000_000),
            (-1, Time::MIDNIGHT.with_hour(23))
        );
        assert_eq!(
            balance(-1),
            (-1, time([23.0, 59.0, 59.0, 999.0, 999.0, 999.0]))
        );
        assert_eq!(
            difference(
                time([10.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
                time([9.0, 59.0, 0.0, 0.0, 0.0, 1.0])
            ),
            -59_999_999_999
        );
    }

    #[test]
    fn rounding() {
        let t = time([3.0, 34.0, 56.0, 987.0, 654.0, 321.0]);
        assert_eq!(
            round(t, 1, Unit::Hour, RoundingMode::HalfExpand),
            (0, Time::MIDNIGHT.with_hour(4))
        );
        assert_eq!(
            round(t, 15, Unit::Minute, RoundingMode::HalfExpand),
            (0, time([3.0, 30.0, 0.0, 0.0, 0.0, 0.0]))
        );
        assert_eq!(
            round(t, 1, Unit::Second, RoundingMode::Ceil),
            (0, time([3.0, 34.0, 57.0, 0.0, 0.0, 0.0]))
        );
        assert_eq!(
            round(t, 10, Unit::Nanosecond, RoundingMode::Trunc),
            (0, time([3.0, 34.0, 56.0, 987.0, 654.0, 320.0]))
        );
        let late = time([23.0, 59.0, 59.0, 999.0, 0.0, 0.0]);
        assert_eq!(
            round(late, 1, Unit::Second, RoundingMode::HalfExpand),
            (1, Time::MIDNIGHT)
        );
        assert_eq!(
            round(Time::NOON, 1, Unit::Day, RoundingMode::HalfExpand),
            (1, Time::MIDNIGHT)
        );
        assert_eq!(
            round(Time::NOON, 1, Unit::Day, RoundingMode::HalfTrunc),
            (0, Time::MIDNIGHT)
        );
    }

    #[test]
    fn strings() {
        let t = time([3.0, 4.0, 5.0, 6.0, 0.0, 0.0]);
        assert_eq!(t.to_iso_string(Precision::Auto), "03:04:05.006");
        assert_eq!(t.to_iso_string(Precision::Minute), "03:04");
        assert_eq!(t.to_iso_string(Precision::Digits(0)), "03:04:05");
        assert_eq!(t.to_iso_string(Precision::Digits(5)), "03:04:05.00600");
        assert_eq!(Time::MIDNIGHT.to_iso_string(Precision::Auto), "00:00:00");
    }

    impl Time {
        fn with_hour(self, hour: u8) -> Time {
            Time { hour, ..self }
        }
    }
}
