//! Reine Konvertierungsbausteine nach dem WebIDL-Stand 296213a1.
//!
//! numeric/strings erwarten bereits erfolgtes ToNumber/ToString; beobachtbare
//! Aufrufe und Ausnahmen bleiben beim Host. literals liest dagegen IDL-Tokens
//! für Defaults/Konstanten ohne JS-Rundung. numeric benötigt feste Arbeit,
//! literals begrenzte lineare Arbeit; beide benötigen keinen Eingabestapel.

pub mod literals;
pub mod model;
pub mod numeric;
pub mod strings;
