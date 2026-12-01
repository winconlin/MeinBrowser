//! Reine Konvertierungsbausteine nach dem WebIDL-Stand 296213a1.
//!
//! Diese Funktionen erwarten das Ergebnis eines bereits erfolgten JavaScript-
//! `ToNumber`. Dessen beobachtbare Aufrufe und Ausnahmen führt später der Host
//! aus; eine vorgezogene Konvertierung aller Argumente wäre nicht korrekt.
//! Jede Zahlenoperation hat konstante Arbeit und benötigt keinen Eingabestapel.

pub mod numeric;
pub mod strings;
