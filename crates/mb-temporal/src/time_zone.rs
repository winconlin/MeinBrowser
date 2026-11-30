//! Zeitzonen, soweit es sie ohne Zeitzonendatenbank gibt:
//! ToTemporalTimeZoneIdentifier ab dem String, FormatOffsetTimeZoneIdentifier,
//! FormatDateTimeUTCOffsetRounded, GetAvailableNamedTimeZoneIdentifier und
//! GetOffsetNanosecondsFor.
//!
//! Bis die Zeitzonen der IANA mit einer eigenen Kopie unter `data/`
//! kommen, ist *"UTC"* die einzige benannte Zeitzone; feste Abstände wie
//! *"+01:00"* gibt es alle.

use crate::RangeError;
use crate::parse::date_time::{
    TimeZoneIdentifier, parse_time_zone_identifier, parse_time_zone_string,
};
use crate::rounding::{RoundingMode, round_to_increment};

/// Nanosekunden einer Minute.
const NS_PER_MINUTE: i64 = 60_000_000_000;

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

/// FormatDateTimeUTCOffsetRounded: der Abstand `offset` in Nanosekunden
/// (dem Betrag nach unter einem Tag) auf Minuten gerundet, halb nach
/// außen, als ±HH:MM.
pub fn format_offset_rounded(offset: i64) -> String {
    let rounded = round_to_increment(
        i128::from(offset),
        i128::from(NS_PER_MINUTE),
        RoundingMode::HalfExpand,
    );
    // Ein Tag hat 1.440 Minuten; der gerundete Betrag ist höchstens so groß.
    format_offset_identifier((rounded / i128::from(NS_PER_MINUTE)) as i16)
}

/// GetOffsetNanosecondsFor für einen Bezeichner, wie
/// ToTemporalTimeZoneIdentifier ihn liefert: 0 für UTC, sonst der feste
/// Abstand. Ohne die Daten der IANA hängt er nicht vom Zeitpunkt ab.
pub fn offset_nanoseconds(identifier: &str) -> Result<i64, RangeError> {
    let units: Vec<u16> = identifier.encode_utf16().collect();
    match parse_time_zone_identifier(&units)? {
        TimeZoneIdentifier::OffsetMinutes(minutes) => Ok(i64::from(minutes) * NS_PER_MINUTE),
        TimeZoneIdentifier::Name(name) => available_named_time_zone(&name)
            .map(|_| 0)
            .ok_or(RangeError),
    }
}

/// Der größte Betrag eines Bezeichners mit festem Abstand in Minuten:
/// 23:59, weil die Stunden eines |UTCOffset| höchstens 23 sind.
const MAX_OFFSET_MINUTES: i128 = 23 * 60 + 59;

/// SystemTimeZoneIdentifier für die Zeitzone der Umgebung: *"UTC"* ohne
/// Abstand (`None`), sonst der Abstand in Nanosekunden als Bezeichner mit
/// ganzen Minuten, auf Minuten gerundet wie FormatDateTimeUTCOffsetRounded;
/// ein Bezeichner mit festem Abstand hat keine Sekunden. Die Spezifikation
/// verlangt einen gültigen Bezeichner; ab 23:59:30 ergäbe die Rundung
/// 24:00, deshalb bleibt es dann bei 23:59.
pub fn system_identifier(offset: Option<i64>) -> String {
    match offset {
        None => "UTC".to_string(),
        Some(offset) => {
            let rounded = round_to_increment(
                i128::from(offset),
                i128::from(NS_PER_MINUTE),
                RoundingMode::HalfExpand,
            ) / i128::from(NS_PER_MINUTE);
            let minutes = rounded.clamp(-MAX_OFFSET_MINUTES, MAX_OFFSET_MINUTES);
            format_offset_identifier(minutes as i16)
        }
    }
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

    #[test]
    fn offsets() {
        assert_eq!(offset_nanoseconds("UTC"), Ok(0));
        assert_eq!(offset_nanoseconds("+01:30"), Ok(90 * NS_PER_MINUTE));
        assert_eq!(offset_nanoseconds("-23:59"), Ok(-1439 * NS_PER_MINUTE));
        assert_eq!(offset_nanoseconds("Europe/Berlin"), Err(RangeError));
        assert_eq!(format_offset_rounded(29_999_999_999), "+00:00");
        assert_eq!(format_offset_rounded(30_000_000_000), "+00:01");
        assert_eq!(format_offset_rounded(-30_000_000_000), "-00:01");
        assert_eq!(format_offset_rounded(-29_999_999_999), "+00:00");
        assert_eq!(format_offset_rounded(86_399_999_999_999), "+24:00");
        assert_eq!(system_identifier(None), "UTC");
        assert_eq!(system_identifier(Some(3_600_000_000_000)), "+01:00");
        assert_eq!(system_identifier(Some(0)), "+00:00");
        assert_eq!(system_identifier(Some(-30_000_000_000)), "-00:01");
        // Ab 23:59:30 bleibt der Bezeichner bei 23:59, damit er gültig ist.
        assert_eq!(system_identifier(Some(86_369_999_999_999)), "+23:59");
        assert_eq!(system_identifier(Some(86_370_000_000_000)), "+23:59");
        assert_eq!(system_identifier(Some(-86_399_999_999_999)), "-23:59");
        for offset in [
            86_370_000_000_000,
            86_399_999_999_999,
            -86_370_000_000_000,
            -86_399_999_999_999,
        ] {
            let identifier = system_identifier(Some(offset));
            assert_eq!(
                offset_nanoseconds(&identifier),
                Ok(offset.signum() * 1439 * NS_PER_MINUTE),
                "{identifier}"
            );
        }
    }
}
