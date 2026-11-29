//! Die Einheiten von Temporal (Tabelle „Temporal units by descending
//! magnitude“ im Abschnitt über Units) und was die Operationen über sie
//! wissen müssen: LargerOfTwoTemporalUnits, IsCalendarUnit,
//! TemporalUnitCategory, MaximumTemporalDurationRoundingIncrement und
//! ValidateTemporalRoundingIncrement.

use crate::RangeError;

/// Nanosekunden in einem Tag zu 24 Stunden (nsPerDay).
pub const NS_PER_DAY: i128 = 86_400_000_000_000;

/// Eine Einheit von Temporal. Die Reihenfolge ist die der Tabelle, von
/// der größten zur kleinsten; `Ord` vergleicht also umgekehrt zur Größe.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Unit {
    Year,
    Month,
    Week,
    Day,
    Hour,
    Minute,
    Second,
    Millisecond,
    Microsecond,
    Nanosecond,
}

/// Die Gruppe von Einheiten, die ValidateTemporalUnitValue erlaubt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnitGroup {
    Date,
    Time,
    DateTime,
}

impl Unit {
    /// Alle Einheiten in der Reihenfolge der Tabelle.
    pub const ALL: [Unit; 10] = [
        Unit::Year,
        Unit::Month,
        Unit::Week,
        Unit::Day,
        Unit::Hour,
        Unit::Minute,
        Unit::Second,
        Unit::Millisecond,
        Unit::Microsecond,
        Unit::Nanosecond,
    ];

    /// Der Name in der Einzahl, etwa `"hour"`.
    pub fn singular(self) -> &'static str {
        match self {
            Unit::Year => "year",
            Unit::Month => "month",
            Unit::Week => "week",
            Unit::Day => "day",
            Unit::Hour => "hour",
            Unit::Minute => "minute",
            Unit::Second => "second",
            Unit::Millisecond => "millisecond",
            Unit::Microsecond => "microsecond",
            Unit::Nanosecond => "nanosecond",
        }
    }

    /// Der Name in der Mehrzahl, etwa `"hours"`; zugleich der Name des
    /// Felds einer Dauer.
    pub fn plural(self) -> &'static str {
        match self {
            Unit::Year => "years",
            Unit::Month => "months",
            Unit::Week => "weeks",
            Unit::Day => "days",
            Unit::Hour => "hours",
            Unit::Minute => "minutes",
            Unit::Second => "seconds",
            Unit::Millisecond => "milliseconds",
            Unit::Microsecond => "microseconds",
            Unit::Nanosecond => "nanoseconds",
        }
    }

    /// Die Einheit zu einem Namen in Einzahl oder Mehrzahl, wie
    /// GetTemporalUnitValuedOption sie annimmt. Groß- und Kleinschreibung
    /// zählen.
    pub fn from_name(name: &str) -> Option<Unit> {
        Unit::ALL
            .into_iter()
            .find(|unit| unit.singular() == name || unit.plural() == name)
    }

    /// IsCalendarUnit: Jahre, Monate und Wochen brauchen zum Runden einen
    /// Kalender.
    pub fn is_calendar(self) -> bool {
        matches!(self, Unit::Year | Unit::Month | Unit::Week)
    }

    /// Ob TemporalUnitCategory ~date~ ergibt, also Jahre bis Tage.
    pub fn is_date(self) -> bool {
        self <= Unit::Day
    }

    /// Ob die Einheit zur Gruppe gehört (ValidateTemporalUnitValue ohne
    /// zusätzliche Werte).
    pub fn is_in(self, group: UnitGroup) -> bool {
        match group {
            UnitGroup::Date => self.is_date(),
            UnitGroup::Time => !self.is_date(),
            UnitGroup::DateTime => true,
        }
    }

    /// Die Länge in Nanosekunden, für einen Tag nsPerDay; `None` für die
    /// Einheiten, deren Länge vom Kalender abhängt.
    pub fn nanoseconds(self) -> Option<i128> {
        match self {
            Unit::Year | Unit::Month | Unit::Week => None,
            Unit::Day => Some(NS_PER_DAY),
            Unit::Hour => Some(3_600_000_000_000),
            Unit::Minute => Some(60_000_000_000),
            Unit::Second => Some(1_000_000_000),
            Unit::Millisecond => Some(1_000_000),
            Unit::Microsecond => Some(1_000),
            Unit::Nanosecond => Some(1),
        }
    }

    /// MaximumTemporalDurationRoundingIncrement; `None` für ~unset~ bei
    /// Jahren bis Tagen.
    pub fn maximum_increment(self) -> Option<i128> {
        match self {
            Unit::Year | Unit::Month | Unit::Week | Unit::Day => None,
            Unit::Hour => Some(24),
            Unit::Minute | Unit::Second => Some(60),
            Unit::Millisecond | Unit::Microsecond | Unit::Nanosecond => Some(1000),
        }
    }

    /// LargerOfTwoTemporalUnits.
    pub fn larger(self, other: Unit) -> Unit {
        self.min(other)
    }
}

/// ValidateTemporalRoundingIncrement: `increment` muss `dividend` ohne
/// Rest teilen und darf ihn nur erreichen, wenn `inclusive` gilt.
pub fn validate_rounding_increment(
    increment: i128,
    dividend: i128,
    inclusive: bool,
) -> Result<(), RangeError> {
    let maximum = if inclusive { dividend } else { dividend - 1 };
    if increment < 1 || increment > maximum || dividend % increment != 0 {
        return Err(RangeError);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_in_both_numbers() {
        for unit in Unit::ALL {
            assert_eq!(Unit::from_name(unit.singular()), Some(unit));
            assert_eq!(Unit::from_name(unit.plural()), Some(unit));
        }
        assert_eq!(Unit::from_name("Hour"), None);
        assert_eq!(Unit::from_name("auto"), None);
        assert_eq!(Unit::from_name(""), None);
    }

    #[test]
    fn categories_and_order() {
        assert_eq!(Unit::Hour.larger(Unit::Day), Unit::Day);
        assert_eq!(Unit::Nanosecond.larger(Unit::Second), Unit::Second);
        assert!(Unit::Week.is_calendar() && !Unit::Day.is_calendar());
        assert!(Unit::Day.is_date() && !Unit::Hour.is_date());
        assert!(Unit::Hour.is_in(UnitGroup::Time) && !Unit::Day.is_in(UnitGroup::Time));
        assert_eq!(Unit::Day.nanoseconds(), Some(NS_PER_DAY));
        assert_eq!(Unit::Week.nanoseconds(), None);
    }

    #[test]
    fn rounding_increments() {
        assert!(validate_rounding_increment(12, 24, false).is_ok());
        assert!(validate_rounding_increment(24, 24, false).is_err());
        assert!(validate_rounding_increment(24, 24, true).is_ok());
        assert!(validate_rounding_increment(7, 24, false).is_err());
        assert!(validate_rounding_increment(0, 24, true).is_err());
    }
}
