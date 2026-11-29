//! Die Rechnung von Temporal (TC39, Stand des Vorschlags b038883) ohne
//! JavaScript. Die Engine ([`mb-js`], `builtins/temporal`) liest Argumente
//! und Optionen in der Reihenfolge der Spezifikation und ruft dann diese
//! Crate; was hier steht, ist nicht beobachtbar außer durch sein Ergebnis.
//!
//! Bis jetzt (Schritt 16a des Plans) gibt es:
//!
//! - [`unit`]: die Einheiten von Temporal mit ihren Längen und Grenzen
//!   (Tabelle „Temporal units by descending magnitude“).
//! - [`rounding`]: die neun Rundungsarten, RoundNumberToIncrement und die
//!   genaue Division für TotalTimeDuration.
//! - [`duration`]: Temporal.Duration mit IsValidDuration, Zeitdauern als
//!   `i128` in Nanosekunden, TemporalDurationFromInternal und den
//!   Rechnungen von `add`, `compare`, `round`, `total` und `toString` ohne
//!   `relativeTo`.
//! - [`parse`]: der Leser für Dauern nach ISO 8601
//!   (ParseTemporalDurationString).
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

pub mod duration;
pub mod parse;
pub mod rounding;
pub mod unit;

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
