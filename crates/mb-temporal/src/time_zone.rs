//! Zeitzonen, soweit es sie ohne Zeitzonendatenbank gibt:
//! ToTemporalTimeZoneIdentifier ab dem String, FormatOffsetTimeZoneIdentifier
//! und GetAvailableNamedTimeZoneIdentifier.
//!
//! Bis die Zeitzonen der IANA mit einer eigenen Kopie unter `data/`
//! kommen, ist *"UTC"* die einzige benannte Zeitzone; feste Abstände wie
//! *"+01:00"* gibt es alle.

use crate::RangeError;
use crate::parse::date_time::{TimeZoneIdentifier, parse_time_zone_string};

/// GetAvailableNamedTimeZoneIdentifier: der Bezeichner in der Schreibung
/// der Datenbank, wenn es die Zeitzone gibt; Groß- und Kleinschreibung
/// zählen nicht.
pub fn available_named_time_zone(name: &str) -> Option<&'static str> {
    name.eq_ignore_ascii_case("UTC").then_some("UTC")
}

/// FormatOffsetTimeZoneIdentifier mit ~separated~: ±HH:MM.
pub fn format_offset_identifier(minutes: i16) -> String {
    let sign = if minutes >= 0 { '+' } else { '-' };
    let minutes = minutes.unsigned_abs();
    format!("{sign}{:02}:{:02}", minutes / 60, minutes % 60)
}

/// ToTemporalTimeZoneIdentifier für einen String: ein RangeError, wenn
/// der Text keine Zeitzone nennt oder es die benannte Zeitzone nicht gibt.
pub fn identifier_from_string(text: &[u16]) -> Result<String, RangeError> {
    match parse_time_zone_string(text)? {
        TimeZoneIdentifier::OffsetMinutes(minutes) => Ok(format_offset_identifier(minutes)),
        TimeZoneIdentifier::Name(name) => available_named_time_zone(&name)
            .map(str::to_string)
            .ok_or(RangeError),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identifier(text: &str) -> Result<String, RangeError> {
        identifier_from_string(&text.encode_utf16().collect::<Vec<_>>())
    }

    #[test]
    fn identifiers() {
        assert_eq!(identifier("utc"), Ok("UTC".to_string()));
        assert_eq!(identifier("+0130"), Ok("+01:30".to_string()));
        assert_eq!(identifier("-00:00"), Ok("+00:00".to_string()));
        assert_eq!(
            identifier("2020-01-01T00:00-05:00"),
            Ok("-05:00".to_string())
        );
        assert_eq!(identifier("2020-01-01[Utc]"), Ok("UTC".to_string()));
        assert_eq!(identifier("Europe/Berlin"), Err(RangeError));
        assert_eq!(identifier("+01:00:00"), Err(RangeError));
    }
}
