//! Die Rechnung von Temporal (TC39, Stand des Vorschlags b038883) ohne
//! JavaScript. Die Engine ([`mb-js`], `builtins/temporal`) liest Argumente
//! und Optionen in der Reihenfolge der Spezifikation und ruft dann diese
//! Crate; was hier steht, ist nicht beobachtbar außer durch sein Ergebnis.
//!
//! Bis jetzt (Schritte 16a bis 16e des Plans) gibt es:
//!
//! - [`unit`]: die Einheiten von Temporal mit ihren Längen und Grenzen
//!   (Tabelle „Temporal units by descending magnitude“).
//! - [`rounding`]: die neun Rundungsarten, RoundNumberToIncrement und die
//!   genaue Division für TotalTimeDuration.
//! - [`duration`]: Temporal.Duration mit IsValidDuration, Zeitdauern als
//!   `i128` in Nanosekunden, TemporalDurationFromInternal und den
//!   Rechnungen von `add`, `compare`, `round`, `total` und `toString` ohne
//!   `relativeTo`.
//! - [`time`]: die Uhrzeit mit RegulateTime, BalanceTime, AddTime,
//!   DifferenceTime, RoundTime und FormatTimeString.
//! - [`date`]: das Datum nach ISO 8601 mit Tagen seit 1970, Wochentag,
//!   Woche, den Grenzen von Temporal, AddISODate und der Differenz.
//! - [`calendar`]: der Kalender `iso8601` mit Monatscodes und den Feldern
//!   für PrepareCalendarFields, CalendarMergeFields,
//!   CalendarDateFromFields, CalendarYearMonthFromFields und
//!   CalendarMonthDayFromFields.
//! - [`date_time`]: Datum mit Uhrzeit für Temporal.PlainDateTime mit
//!   RoundISODateTime, ISODateTimeToString, Addition und Differenz.
//! - [`year_month`]: Jahr mit Monat und Monat mit Tag für
//!   Temporal.PlainYearMonth und Temporal.PlainMonthDay mit Addition,
//!   Differenz und den Zeichenketten.
//! - [`instant`]: exakte Zeitpunkte für Temporal.Instant in Nanosekunden
//!   seit der Epoche mit AddInstant, DifferenceInstant,
//!   RoundTemporalInstant und TemporalInstantToString.
//! - [`relative`]: die Rechnung mit einem Ausgangspunkt für `relativeTo`,
//!   RoundRelativeDuration und TotalRelativeDuration.
//! - [`time_zone`]: die Bezeichner von Zeitzonen ohne die Datenbank der
//!   IANA, also `UTC` und feste Abstände, mit ihren Abständen.
//! - [`zoned`]: Datum mit Uhrzeit in einer Zeitzone für
//!   Temporal.ZonedDateTime mit GetEpochNanosecondsFor,
//!   InterpretISODateTimeOffset, AddZonedDateTime,
//!   DifferenceZonedDateTime mit Rundung und Summe und
//!   TemporalZonedDateTimeToString.
//! - [`parse`]: die Leser für Dauern nach ISO 8601
//!   (ParseTemporalDurationString) und für Datum und Uhrzeit nach RFC 9557
//!   (ParseISODateTime und die Leser für Abstände, Zeitzonen und Kalender).
//!
//! Felder einer Dauer sind wie in der Spezifikation ganze Zahlen, die eine
//! Number genau darstellt („float64-representable integers“), hier also
//! `f64`. Zeitdauern („time durations“) sind ganze Zahlen von Nanosekunden
//! bis ±(2⁵³ × 10⁹ − 1); sie passen in `i128`, ebenso jede Summe von
//! Feldern gültiger Dauern. Fehler sind immer ein [`RangeError`]; was ein
//! TypeError wird, entscheidet die Engine, bevor sie hierher ruft.
//!
//! [`mb-js`]: ../mb_js/index.html

#![forbid(unsafe_code)]

pub mod calendar;
pub mod date;
pub mod date_time;
pub mod duration;
pub mod instant;
pub mod parse;
pub mod relative;
pub mod rounding;
pub mod time;
pub mod time_zone;
pub mod unit;
pub mod year_month;
pub mod zoned;

pub use duration::Duration;
pub use rounding::RoundingMode;
pub use unit::Unit;

/// Ein Wert außerhalb dessen, was Temporal zulässt. In der Engine wird
/// daraus ein RangeError.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RangeError;

impl std::fmt::Display for RangeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Wert außerhalb der Grenzen von Temporal")
    }
}

impl std::error::Error for RangeError {}
