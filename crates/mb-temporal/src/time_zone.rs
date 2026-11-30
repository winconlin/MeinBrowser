//! Zeitzonen, soweit es sie ohne Zeitzonendatenbank gibt:
//! ToTemporalTimeZoneIdentifier ab dem String, SystemTimeZoneIdentifier,
//! FormatOffsetTimeZoneIdentifier, FormatUTCOffsetNanoseconds,
//! FormatDateTimeUTCOffsetRounded, GetAvailableNamedTimeZoneIdentifier,
//! GetOffsetNanosecondsFor und TimeZoneEquals.
//!
//! Bis die Zeitzonen der IANA mit einer eigenen Kopie unter `data/`
//! kommen, ist *"UTC"* die einzige benannte Zeitzone; feste Abstände wie
//! *"+01:00"* gibt es alle. Eine verfügbare Zeitzone ist deshalb ein
//! [`TimeZone`]: UTC oder ein Abstand in ganzen Minuten.

use crate::RangeError;
use crate::parse::date_time::{
    TimeZoneIdentifier, parse_time_zone_identifier, parse_time_zone_string,
};
use crate::rounding::{RoundingMode, round_to_increment};

/// Nanosekunden einer Minute.
const NS_PER_MINUTE: i64 = 60_000_000_000;

/// Eine verfügbare Zeitzone (an available time zone identifier): die
/// benannte Zeitzone *"UTC"* oder ein fester Abstand in Minuten von −1439
/// bis 1439. Zwei Zeitzonen sind nach TimeZoneEquals gleich, wenn sie
/// gleich sind; *"UTC"* und *"+00:00"* sind es nicht.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TimeZone {
    Utc,
    Offset(i16),
}

/// Die Zahl für UTC in [`TimeZone::code`]; kein Abstand ist so groß.
const UTC_CODE: f64 = 1440.0;

impl TimeZone {
    /// Der Bezeichner: *"UTC"* oder ±HH:MM.
    pub fn identifier(self) -> String {
        match self {
            TimeZone::Utc => "UTC".to_string(),
            TimeZone::Offset(minutes) => format_offset_identifier(minutes),
        }
    }

    /// GetOffsetNanosecondsFor; ohne die Daten der IANA hängt der Abstand
    /// nicht vom Zeitpunkt ab.
    pub fn offset_nanoseconds(self) -> i64 {
        match self {
            TimeZone::Utc => 0,
            TimeZone::Offset(minutes) => i64::from(minutes) * NS_PER_MINUTE,
        }
    }

    /// IsOffsetTimeZoneIdentifier für den Bezeichner.
    pub fn is_offset(self) -> bool {
        matches!(self, TimeZone::Offset(_))
    }

    /// Die Zeitzone zu einem Bezeichner, wie ToTemporalTimeZoneIdentifier
    /// ihn liefert, oder zu einem Text, den der Konstruktor von
    /// Temporal.ZonedDateTime bekommt: ParseTimeZoneIdentifier und
    /// GetAvailableNamedTimeZoneIdentifier, ein RangeError, wenn es die
    /// Zeitzone nicht gibt.
    pub fn from_identifier(text: &[u16]) -> Result<TimeZone, RangeError> {
        Self::from_parse(parse_time_zone_identifier(text)?)
    }

    /// ToTemporalTimeZoneIdentifier für einen String
    /// (ParseTemporalTimeZoneString).
    pub fn from_string(text: &[u16]) -> Result<TimeZone, RangeError> {
        Self::from_parse(parse_time_zone_string(text)?)
    }

    fn from_parse(parse: TimeZoneIdentifier) -> Result<TimeZone, RangeError> {
        match parse {
            TimeZoneIdentifier::OffsetMinutes(minutes) => Ok(TimeZone::Offset(minutes)),
            TimeZoneIdentifier::Name(name) => available_named_time_zone(&name)
                .map(|_| TimeZone::Utc)
                .ok_or(RangeError),
        }
    }

    /// Die Zeitzone als eine Zahl, wie die Engine sie in einem Objekt
    /// speichert: der Abstand in Minuten, UTC als 1440.
    pub fn code(self) -> f64 {
        match self {
            TimeZone::Utc => UTC_CODE,
            TimeZone::Offset(minutes) => f64::from(minutes),
        }
    }

    /// Die Umkehrung von [`TimeZone::code`].
    pub fn from_code(code: f64) -> Option<TimeZone> {
        if code == UTC_CODE {
            return Some(TimeZone::Utc);
        }
        let minutes = code as i16;
        (f64::from(minutes) == code && minutes.unsigned_abs() < 1440)
            .then_some(TimeZone::Offset(minutes))
    }
}

/// FormatUTCOffsetNanoseconds: ±HH:MM, mit Sekunden und Bruchteilen nur,
/// wenn es sie gibt (dem Betrag nach unter einem Tag).
pub fn format_utc_offset_nanoseconds(offset: i64) -> String {
    let sign = if offset >= 0 { '+' } else { '-' };
    let absolute = offset.unsigned_abs();
    let hour = absolute / 3_600_000_000_000;
    let minute = absolute / 60_000_000_000 % 60;
    let second = absolute / 1_000_000_000 % 60;
    let subsecond = absolute % 1_000_000_000;
    if second == 0 && subsecond == 0 {
        return format!("{sign}{hour:02}:{minute:02}");
    }
    let mut text = format!("{sign}{hour:02}:{minute:02}:{second:02}");
    if subsecond != 0 {
        let digits = format!("{subsecond:09}");
        text.push('.');
        text.push_str(digits.trim_end_matches('0'));
    }
    text
}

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

/// Der größte Betrag eines Bezeichners mit festem Abstand in Minuten:
/// 23:59, weil die Stunden eines |UTCOffset| höchstens 23 sind.
const MAX_OFFSET_MINUTES: i128 = 23 * 60 + 59;

impl TimeZone {
    /// SystemTimeZoneIdentifier für die Zeitzone der Umgebung: UTC ohne
    /// Abstand (`None`), sonst der Abstand in Nanosekunden in ganzen
    /// Minuten, gerundet wie FormatDateTimeUTCOffsetRounded; ein
    /// Bezeichner mit festem Abstand hat keine Sekunden. Die Spezifikation
    /// verlangt einen gültigen Bezeichner; ab 23:59:30 ergäbe die Rundung
    /// 24:00, deshalb bleibt es dann bei 23:59.
    pub fn system(offset: Option<i64>) -> TimeZone {
        match offset {
            None => TimeZone::Utc,
            Some(offset) => {
                let rounded = round_to_increment(
                    i128::from(offset),
                    i128::from(NS_PER_MINUTE),
                    RoundingMode::HalfExpand,
                ) / i128::from(NS_PER_MINUTE);
                let minutes = rounded.clamp(-MAX_OFFSET_MINUTES, MAX_OFFSET_MINUTES);
                TimeZone::Offset(minutes as i16)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identifier(text: &str) -> Result<String, RangeError> {
        TimeZone::from_string(&text.encode_utf16().collect::<Vec<_>>()).map(TimeZone::identifier)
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
    fn time_zones() {
        let zone = |text: &str| TimeZone::from_identifier(&text.encode_utf16().collect::<Vec<_>>());
        let string = |text: &str| TimeZone::from_string(&text.encode_utf16().collect::<Vec<_>>());
        assert_eq!(zone("UTC"), Ok(TimeZone::Utc));
        assert_eq!(zone("utc"), Ok(TimeZone::Utc));
        assert_eq!(zone("+01:30"), Ok(TimeZone::Offset(90)));
        assert_eq!(zone("-0130"), Ok(TimeZone::Offset(-90)));
        assert_eq!(zone("-00:00"), Ok(TimeZone::Offset(0)));
        assert_eq!(zone("+01:00:00"), Err(RangeError));
        assert_eq!(zone("Europe/Berlin"), Err(RangeError));
        assert_eq!(zone("2020-01-01T00:00Z"), Err(RangeError));
        assert_eq!(string("2020-01-01T00:00Z"), Ok(TimeZone::Utc));
        assert_eq!(
            string("2020-01-01T00:00+05:00[-03:00]"),
            Ok(TimeZone::Offset(-180))
        );
        assert_ne!(TimeZone::Utc, TimeZone::Offset(0));
        assert_eq!(TimeZone::Offset(-90).identifier(), "-01:30");
        assert_eq!(TimeZone::Utc.identifier(), "UTC");
        assert_eq!(
            TimeZone::Offset(-90).offset_nanoseconds(),
            -90 * NS_PER_MINUTE
        );
        for zone in [
            TimeZone::Utc,
            TimeZone::Offset(0),
            TimeZone::Offset(1439),
            TimeZone::Offset(-1439),
        ] {
            assert_eq!(TimeZone::from_code(zone.code()), Some(zone));
        }
        assert_eq!(TimeZone::from_code(1441.0), None);
        assert_eq!(TimeZone::from_code(0.5), None);
        assert_eq!(format_utc_offset_nanoseconds(0), "+00:00");
        assert_eq!(format_utc_offset_nanoseconds(-90 * NS_PER_MINUTE), "-01:30");
        assert_eq!(
            format_utc_offset_nanoseconds(3_661_000_000_000),
            "+01:01:01"
        );
        assert_eq!(format_utc_offset_nanoseconds(-1_500_000_000), "-00:00:01.5");
        assert_eq!(format_utc_offset_nanoseconds(1), "+00:00:00.000000001");
    }

    #[test]
    fn offsets() {
        assert_eq!(format_offset_rounded(29_999_999_999), "+00:00");
        assert_eq!(format_offset_rounded(30_000_000_000), "+00:01");
        assert_eq!(format_offset_rounded(-30_000_000_000), "-00:01");
        assert_eq!(format_offset_rounded(-29_999_999_999), "+00:00");
        assert_eq!(format_offset_rounded(86_399_999_999_999), "+24:00");
        let system = |offset| TimeZone::system(offset).identifier();
        assert_eq!(system(None), "UTC");
        assert_eq!(system(Some(3_600_000_000_000)), "+01:00");
        assert_eq!(system(Some(0)), "+00:00");
        assert_eq!(system(Some(-30_000_000_000)), "-00:01");
        // Ab 23:59:30 bleibt der Bezeichner bei 23:59, damit er gültig ist.
        assert_eq!(system(Some(86_369_999_999_999)), "+23:59");
        assert_eq!(system(Some(86_370_000_000_000)), "+23:59");
        assert_eq!(system(Some(-86_399_999_999_999)), "-23:59");
        for offset in [
            86_370_000_000_000,
            86_399_999_999_999,
            -86_370_000_000_000,
            -86_399_999_999_999,
        ] {
            let identifier = system(Some(offset));
            let zone = TimeZone::from_identifier(&identifier.encode_utf16().collect::<Vec<_>>());
            assert_eq!(
                zone.map(TimeZone::offset_nanoseconds),
                Ok(offset.signum() * 1439 * NS_PER_MINUTE),
                "{identifier}"
            );
        }
    }
}
