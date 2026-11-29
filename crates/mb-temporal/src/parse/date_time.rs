//! Texte für Datum, Uhrzeit, Abstände zu UTC und Zeitzonen nach ISO 8601
//! und RFC 9557 (Grammatik im Abschnitt „ISO 8601 grammar“ der
//! Spezifikation): ParseISODateTime mit den Zielen |TemporalDateTimeString|,
//! |TemporalInstantString|, |TemporalTimeString|, |TemporalMonthDayString|
//! und |TemporalYearMonthString|, dazu ParseDateTimeUTCOffset,
//! IsOffsetTimeZoneIdentifier, ParseTimeZoneIdentifier,
//! ParseTemporalTimeZoneString und ParseTemporalCalendarString.
//!
//! Der Leser geht die Bytes von links nach rechts durch, ohne Rekursion.
//! Die Grammatik ist bis auf eine Stelle eindeutig, wenn jedes Stück so
//! viel nimmt, wie es kann: Nach einer Uhrzeit oder einem Abstand kann nur
//! ein Vorzeichen, eine Klammer oder das Ende kommen, nie eine Ziffer.
//! Die eine Stelle ist |AnnotatedTime| ohne `T`: Wie die frühen Fehler der
//! Grammatik verlangen, darf die Uhrzeit mit Abstand dann nicht auch als
//! |DateSpecMonthDay| oder |DateSpecYearMonth| lesbar sein.
//!
//! Alles außer ASCII passt nicht zur Grammatik.

use crate::RangeError;
use crate::date;
use crate::time::Time;

/// Ein Ziel von ParseISODateTime.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goal {
    /// |TemporalDateTimeString[Zoned]|; mit `zoned` darf `Z` stehen und
    /// die Anmerkung mit der Zeitzone muss stehen.
    DateTime { zoned: bool },
    /// |TemporalInstantString|.
    Instant,
    /// |TemporalTimeString|.
    Time,
    /// |TemporalMonthDayString|.
    MonthDay,
    /// |TemporalYearMonthString|.
    YearMonth,
}

/// Ein ISO String Time Zone Parse Record.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TimeZoneParse {
    /// [[Z]]: ob `Z` stand.
    pub z: bool,
    /// [[OffsetString]]: der Abstand zu UTC, wie er stand.
    pub offset: Option<String>,
    /// [[TimeZoneAnnotation]]: der Bezeichner aus der Anmerkung.
    pub annotation: Option<String>,
}

/// Ein ISO Date-Time Parse Record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DateTimeParse {
    /// [[Year]]; `None`, wenn ein Monat mit Tag ohne Jahr stand.
    pub year: Option<i64>,
    pub month: u8,
    pub day: u8,
    /// [[Time]]; `None` für ~start-of-day~.
    pub time: Option<Time>,
    pub time_zone: TimeZoneParse,
    /// [[Calendar]]: der Wert der ersten Anmerkung `u-ca`.
    pub calendar: Option<String>,
}

/// Ein Time Zone Identifier Parse Record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TimeZoneIdentifier {
    /// [[Name]]: ein Name, den es nicht geben muss.
    Name(String),
    /// [[OffsetMinutes]]: ein fester Abstand in Minuten, −1439 bis 1439.
    OffsetMinutes(i16),
}

/// Eine |Annotation|.
struct Annotation<'t> {
    critical: bool,
    key: &'t [u8],
    value: &'t [u8],
}

/// Was ein Ziel aus dem Text liest, vor der Auswertung.
#[derive(Default)]
struct Parsed<'t> {
    year: Option<i64>,
    month: Option<u8>,
    day: Option<u8>,
    time: Option<Time>,
    z: bool,
    offset: Option<&'t [u8]>,
    annotation: Option<&'t [u8]>,
    annotations: Vec<Annotation<'t>>,
}

/// Der Text als ASCII-Bytes, `None`, wenn eine Codeeinheit kein ASCII ist.
fn ascii(text: &[u16]) -> Option<Vec<u8>> {
    text.iter()
        .map(|&unit| u8::try_from(unit).ok().filter(u8::is_ascii))
        .collect()
}

/// ParseISODateTime: das erste Ziel aus `goals`, zu dem der ganze Text
/// passt, ausgewertet; ein RangeError, wenn keines passt oder eine
/// Anmerkung es verbietet.
pub fn parse_iso_date_time(text: &[u16], goals: &[Goal]) -> Result<DateTimeParse, RangeError> {
    let bytes = ascii(text).ok_or(RangeError)?;
    let (goal, parsed) = goals
        .iter()
        .find_map(|&goal| parse_goal(&bytes, goal).map(|parsed| (goal, parsed)))
        .ok_or(RangeError)?;
    let mut calendar: Option<&[u8]> = None;
    let mut calendar_was_critical = false;
    for annotation in &parsed.annotations {
        if annotation.key == b"u-ca" {
            if calendar.is_none() {
                calendar = Some(annotation.value);
                calendar_was_critical = annotation.critical;
            } else if annotation.critical || calendar_was_critical {
                return Err(RangeError);
            }
        } else if annotation.critical {
            return Err(RangeError);
        }
    }
    let calendar = calendar.map(|value| String::from_utf8_lossy(value).into_owned());
    let not_iso = calendar
        .as_deref()
        .is_some_and(|calendar| !calendar.eq_ignore_ascii_case("iso8601"));
    let mut year_absent = false;
    if goal == Goal::YearMonth && parsed.day.is_none() && not_iso {
        return Err(RangeError);
    }
    if goal == Goal::MonthDay && parsed.year.is_none() {
        if not_iso {
            return Err(RangeError);
        }
        year_absent = true;
    }
    let text =
        |slice: Option<&[u8]>| slice.map(|slice| String::from_utf8_lossy(slice).into_owned());
    Ok(DateTimeParse {
        year: if year_absent {
            None
        } else {
            Some(parsed.year.unwrap_or(0))
        },
        month: parsed.month.unwrap_or(1),
        day: parsed.day.unwrap_or(1),
        time: parsed.time,
        time_zone: TimeZoneParse {
            z: parsed.z,
            offset: text(parsed.offset),
            annotation: text(parsed.annotation),
        },
        calendar,
    })
}

/// Liest den ganzen Text mit einem Ziel.
fn parse_goal(bytes: &[u8], goal: Goal) -> Option<Parsed<'_>> {
    let mut reader = Reader { bytes, position: 0 };
    let parsed = match goal {
        Goal::DateTime { zoned } => {
            let mut parsed = reader.annotated_date_time(zoned, false)?;
            reader.suffixes(&mut parsed, zoned)?;
            parsed
        }
        Goal::Instant => {
            let (year, month, day) = reader.date()?;
            if !reader.date_time_separator() {
                return None;
            }
            let time = reader.time()?;
            let mut parsed = Parsed {
                year: Some(year),
                month: Some(month),
                day: Some(day),
                time: Some(time),
                ..Parsed::default()
            };
            if !reader.date_time_offset(&mut parsed, true)? {
                return None;
            }
            reader.suffixes(&mut parsed, false)?;
            parsed
        }
        Goal::Time => {
            if let Some(parsed) = parse_whole(bytes, |reader| {
                let mut parsed = reader.annotated_date_time(false, true)?;
                reader.suffixes(&mut parsed, false)?;
                Some(parsed)
            }) {
                return Some(parsed);
            }
            let designator = reader.eat(|byte| matches!(byte, b'T' | b't'));
            let time = reader.time()?;
            let mut parsed = Parsed {
                time: Some(time),
                ..Parsed::default()
            };
            reader.date_time_offset(&mut parsed, false)?;
            if !designator {
                let start_and_offset = &bytes[..reader.position];
                if is_month_day(start_and_offset) || is_year_month(start_and_offset) {
                    return None;
                }
            }
            reader.suffixes(&mut parsed, false)?;
            parsed
        }
        Goal::MonthDay => {
            if let Some(parsed) = parse_whole(bytes, |reader| {
                let (month, day) = reader.month_day()?;
                let mut parsed = Parsed {
                    month: Some(month),
                    day: Some(day),
                    ..Parsed::default()
                };
                reader.suffixes(&mut parsed, false)?;
                Some(parsed)
            }) {
                return Some(parsed);
            }
            let mut parsed = reader.annotated_date_time(false, false)?;
            reader.suffixes(&mut parsed, false)?;
            parsed
        }
        Goal::YearMonth => {
            if let Some(parsed) = parse_whole(bytes, |reader| {
                let (year, month) = reader.year_month()?;
                let mut parsed = Parsed {
                    year: Some(year),
                    month: Some(month),
                    ..Parsed::default()
                };
                reader.suffixes(&mut parsed, false)?;
                Some(parsed)
            }) {
                return Some(parsed);
            }
            let mut parsed = reader.annotated_date_time(false, false)?;
            reader.suffixes(&mut parsed, false)?;
            parsed
        }
    };
    reader.at_end().then_some(parsed)
}

/// Liest mit `read` und verlangt, dass danach der ganze Text gelesen ist.
fn parse_whole<'t>(
    bytes: &'t [u8],
    read: impl FnOnce(&mut Reader<'t>) -> Option<Parsed<'t>>,
) -> Option<Parsed<'t>> {
    let mut reader = Reader { bytes, position: 0 };
    let parsed = read(&mut reader)?;
    reader.at_end().then_some(parsed)
}

/// Ob der ganze Text ein |DateSpecMonthDay| ist.
fn is_month_day(bytes: &[u8]) -> bool {
    let mut reader = Reader { bytes, position: 0 };
    reader.month_day().is_some() && reader.at_end()
}

/// Ob der ganze Text ein |DateSpecYearMonth| ist.
fn is_year_month(bytes: &[u8]) -> bool {
    let mut reader = Reader { bytes, position: 0 };
    reader.year_month().is_some() && reader.at_end()
}

/// ParseDateTimeUTCOffset: der Abstand in Nanosekunden; ein RangeError,
/// wenn der Text kein |UTCOffset[+SubMinutePrecision]| ist.
pub fn parse_offset_nanoseconds(text: &[u16]) -> Result<i64, RangeError> {
    let bytes = ascii(text).ok_or(RangeError)?;
    let mut reader = Reader {
        bytes: &bytes,
        position: 0,
    };
    let offset = reader.utc_offset(true).ok_or(RangeError)?;
    if !reader.at_end() {
        return Err(RangeError);
    }
    Ok(offset.nanoseconds)
}

/// Ob der Text als Abstand Sekunden hat (mehr als ein |MinuteSecond|);
/// `false` für Text, der kein Abstand ist.
pub fn offset_has_seconds(text: &[u16]) -> bool {
    let Some(bytes) = ascii(text) else {
        return false;
    };
    let mut reader = Reader {
        bytes: &bytes,
        position: 0,
    };
    reader
        .utc_offset(true)
        .is_some_and(|offset| offset.has_seconds && reader.at_end())
}

/// IsOffsetTimeZoneIdentifier: ob der Text ein
/// |UTCOffset[~SubMinutePrecision]| ist.
pub fn is_offset_time_zone_identifier(text: &[u16]) -> bool {
    let Some(bytes) = ascii(text) else {
        return false;
    };
    let mut reader = Reader {
        bytes: &bytes,
        position: 0,
    };
    reader.utc_offset(false).is_some() && reader.at_end()
}

/// ParseTimeZoneIdentifier.
pub fn parse_time_zone_identifier(text: &[u16]) -> Result<TimeZoneIdentifier, RangeError> {
    let bytes = ascii(text).ok_or(RangeError)?;
    let mut reader = Reader {
        bytes: &bytes,
        position: 0,
    };
    let identifier = reader.time_zone_identifier().ok_or(RangeError)?;
    if !reader.at_end() {
        return Err(RangeError);
    }
    Ok(identifier)
}

/// ParseTemporalTimeZoneString: ein Bezeichner oder ein Text nach ISO 8601
/// mit einer Zeitzone, `Z` oder einem Abstand.
pub fn parse_time_zone_string(text: &[u16]) -> Result<TimeZoneIdentifier, RangeError> {
    if let Ok(identifier) = parse_time_zone_identifier(text) {
        return Ok(identifier);
    }
    let result = parse_iso_date_time(text, &ALL_GOALS)?;
    let units = |text: &str| -> Vec<u16> { text.encode_utf16().collect() };
    if let Some(annotation) = result.time_zone.annotation {
        return parse_time_zone_identifier(&units(&annotation));
    }
    if result.time_zone.z {
        return Ok(TimeZoneIdentifier::Name("UTC".to_string()));
    }
    if let Some(offset) = result.time_zone.offset {
        return parse_time_zone_identifier(&units(&offset));
    }
    Err(RangeError)
}

/// Die Ziele, die ParseTemporalTimeZoneString und
/// ParseTemporalCalendarString versuchen, in ihrer Reihenfolge.
const ALL_GOALS: [Goal; 6] = [
    Goal::DateTime { zoned: true },
    Goal::DateTime { zoned: false },
    Goal::Instant,
    Goal::Time,
    Goal::MonthDay,
    Goal::YearMonth,
];

/// ParseTemporalCalendarString: der Kalender aus einem Text nach ISO 8601
/// (*"iso8601"* ohne Anmerkung) oder der Text selbst, wenn er ein
/// |AnnotationValue| ist.
pub fn parse_calendar_string(text: &[u16]) -> Result<String, RangeError> {
    if let Ok(result) = parse_iso_date_time(text, &ALL_GOALS) {
        return Ok(result.calendar.unwrap_or_else(|| "iso8601".to_string()));
    }
    let bytes = ascii(text).ok_or(RangeError)?;
    let mut reader = Reader {
        bytes: &bytes,
        position: 0,
    };
    if reader.annotation_value().is_none() || !reader.at_end() {
        return Err(RangeError);
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Ein gelesener Abstand zu UTC.
struct Offset {
    nanoseconds: i64,
    has_seconds: bool,
}

struct Reader<'t> {
    bytes: &'t [u8],
    position: usize,
}

impl<'t> Reader<'t> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.position).copied()
    }

    fn at_end(&self) -> bool {
        self.position == self.bytes.len()
    }

    /// Liest ein Byte, wenn es zu `test` passt.
    fn eat(&mut self, test: impl Fn(u8) -> bool) -> bool {
        if self.peek().is_some_and(test) {
            self.position += 1;
            true
        } else {
            false
        }
    }

    fn eat_byte(&mut self, byte: u8) -> bool {
        self.eat(|found| found == byte)
    }

    /// `count` Ziffern als Zahl.
    fn digits(&mut self, count: usize) -> Option<u32> {
        let slice = self.bytes.get(self.position..self.position + count)?;
        if !slice.iter().all(u8::is_ascii_digit) {
            return None;
        }
        self.position += count;
        Some(
            slice
                .iter()
                .fold(0, |value, &digit| value * 10 + u32::from(digit - b'0')),
        )
    }

    /// Zwei Ziffern von `low` bis `high`.
    fn two_digits(&mut self, low: u32, high: u32) -> Option<u8> {
        let start = self.position;
        match self.digits(2) {
            Some(value) if (low..=high).contains(&value) => Some(value as u8),
            _ => {
                self.position = start;
                None
            }
        }
    }

    fn next_is_digit(&self) -> bool {
        self.peek().is_some_and(|byte| byte.is_ascii_digit())
    }

    /// |DateYear|: vier Ziffern oder ein Vorzeichen und sechs, nicht
    /// `-000000`.
    fn year(&mut self) -> Option<i64> {
        let start = self.position;
        let result = match self.peek()? {
            sign @ (b'+' | b'-') => {
                self.position += 1;
                match self.digits(6) {
                    Some(0) if sign == b'-' => None,
                    Some(value) if sign == b'-' => Some(-i64::from(value)),
                    Some(value) => Some(i64::from(value)),
                    None => None,
                }
            }
            _ => self.digits(4).map(i64::from),
        };
        if result.is_none() {
            self.position = start;
        }
        result
    }

    /// |DateSpec| in erweiterter oder einfacher Form, mit IsValidDate.
    fn date(&mut self) -> Option<(i64, u8, u8)> {
        let start = self.position;
        let result = (|| {
            let year = self.year()?;
            let extended = self.eat_byte(b'-');
            let month = self.two_digits(1, 12)?;
            if extended && !self.eat_byte(b'-') {
                return None;
            }
            let day = self.two_digits(1, 31)?;
            (day <= date::days_in_month(year, month)).then_some((year, month, day))
        })();
        if result.is_none() {
            self.position = start;
        }
        result
    }

    /// |DateSpecYearMonth|.
    fn year_month(&mut self) -> Option<(i64, u8)> {
        let year = self.year()?;
        self.eat_byte(b'-');
        let month = self.two_digits(1, 12)?;
        Some((year, month))
    }

    /// |DateSpecMonthDay| mit IsValidMonthDay.
    fn month_day(&mut self) -> Option<(u8, u8)> {
        if self.bytes[self.position..].starts_with(b"--") {
            self.position += 2;
        }
        let month = self.two_digits(1, 12)?;
        self.eat_byte(b'-');
        let day = self.two_digits(1, 31)?;
        let valid = match month {
            2 => day <= 29,
            4 | 6 | 9 | 11 => day <= 30,
            _ => true,
        };
        valid.then_some((month, day))
    }

    /// |DateTimeSeparator|.
    fn date_time_separator(&mut self) -> bool {
        self.eat(|byte| matches!(byte, b' ' | b'T' | b't'))
    }

    /// |TemporalDecimalFraction| als Nanosekunden, `Some(None)`, wenn
    /// keiner folgt.
    fn fraction(&mut self) -> Option<Option<u32>> {
        if !self.eat(|byte| matches!(byte, b'.' | b',')) {
            return Some(None);
        }
        let start = self.position;
        while self.next_is_digit() {
            self.position += 1;
        }
        let digits = &self.bytes[start..self.position];
        if digits.is_empty() || digits.len() > 9 {
            return None;
        }
        let mut value = digits
            .iter()
            .fold(0_u32, |value, &digit| value * 10 + u32::from(digit - b'0'));
        for _ in digits.len()..9 {
            value *= 10;
        }
        Some(Some(value))
    }

    /// |Time| in erweiterter oder einfacher Form; eine Sekunde 60 wird 59.
    fn time(&mut self) -> Option<Time> {
        let hour = self.two_digits(0, 23)?;
        let mut fields = [f64::from(hour), 0.0, 0.0, 0.0, 0.0, 0.0];
        let extended = self.peek() == Some(b':');
        let separator = |reader: &mut Reader<'_>| {
            if extended {
                reader.eat_byte(b':')
            } else {
                reader.next_is_digit()
            }
        };
        if separator(self) {
            fields[1] = f64::from(self.two_digits(0, 59)?);
            if separator(self) {
                let second = self.two_digits(0, 60)?;
                fields[2] = f64::from(second.min(59));
                if let Some(nanoseconds) = self.fraction()? {
                    fields[3] = f64::from(nanoseconds / 1_000_000);
                    fields[4] = f64::from(nanoseconds / 1_000 % 1_000);
                    fields[5] = f64::from(nanoseconds % 1_000);
                }
            }
        }
        Some(Time::from_fields(fields))
    }

    /// |UTCOffset[SubMinutePrecision]|.
    fn utc_offset(&mut self, sub_minute: bool) -> Option<Offset> {
        let start = self.position;
        let result = (|| {
            let negative = match self.peek()? {
                b'+' => false,
                b'-' => true,
                _ => return None,
            };
            self.position += 1;
            let hours = i64::from(self.two_digits(0, 23)?);
            let mut minutes = 0;
            let mut seconds = 0;
            let mut nanoseconds = 0;
            let mut has_seconds = false;
            let extended = self.peek() == Some(b':');
            let separator = |reader: &mut Reader<'_>| {
                if extended {
                    reader.eat_byte(b':')
                } else {
                    reader.next_is_digit()
                }
            };
            if separator(self) {
                minutes = i64::from(self.two_digits(0, 59)?);
                let before = self.position;
                if sub_minute && separator(self) {
                    match self.two_digits(0, 59) {
                        Some(value) => {
                            seconds = i64::from(value);
                            has_seconds = true;
                            nanoseconds = i64::from(self.fraction()?.unwrap_or(0));
                        }
                        None => self.position = before,
                    }
                }
            }
            let total = ((hours * 60 + minutes) * 60 + seconds) * 1_000_000_000 + nanoseconds;
            Some(Offset {
                nanoseconds: if negative { -total } else { total },
                has_seconds,
            })
        })();
        if result.is_none() {
            self.position = start;
        }
        result
    }

    /// Ein optionales |DateTimeUTCOffset[Z]|: `Some(true)`, wenn eines
    /// gelesen ist, `Some(false)`, wenn keines folgt, `None`, wenn etwas
    /// folgt, das nicht passt.
    fn date_time_offset(&mut self, parsed: &mut Parsed<'t>, z: bool) -> Option<bool> {
        match self.peek() {
            Some(b'Z' | b'z') if z => {
                self.position += 1;
                parsed.z = true;
                Some(true)
            }
            Some(b'+' | b'-') => {
                let start = self.position;
                self.utc_offset(true)?;
                parsed.offset = Some(&self.bytes[start..self.position]);
                Some(true)
            }
            _ => Some(false),
        }
    }

    /// |AnnotatedDateTime| ohne die Anmerkungen: ein Datum, mit
    /// `time_required` oder nach einem Trenner eine Uhrzeit, danach ein
    /// optionaler Abstand (`Z` nur mit `zoned`).
    fn annotated_date_time(&mut self, zoned: bool, time_required: bool) -> Option<Parsed<'t>> {
        let (year, month, day) = self.date()?;
        let mut parsed = Parsed {
            year: Some(year),
            month: Some(month),
            day: Some(day),
            ..Parsed::default()
        };
        if self.date_time_separator() {
            parsed.time = Some(self.time()?);
            self.date_time_offset(&mut parsed, zoned)?;
        } else if time_required {
            return None;
        }
        Some(parsed)
    }

    /// Die Anmerkung mit der Zeitzone (Pflicht mit `zoned`) und die übrigen
    /// Anmerkungen.
    fn suffixes(&mut self, parsed: &mut Parsed<'t>, zoned: bool) -> Option<()> {
        match self.time_zone_annotation() {
            Some(identifier) => parsed.annotation = Some(identifier),
            None if zoned => return None,
            None => {}
        }
        while self.peek() == Some(b'[') {
            parsed.annotations.push(self.annotation()?);
        }
        Some(())
    }

    /// |TimeZoneAnnotation| ohne Merker: der Bezeichner. Liest nichts, wenn
    /// keine folgt.
    fn time_zone_annotation(&mut self) -> Option<&'t [u8]> {
        let start = self.position;
        let result = (|| {
            if !self.eat_byte(b'[') {
                return None;
            }
            self.eat_byte(b'!');
            let identifier_start = self.position;
            self.time_zone_identifier()?;
            let identifier = &self.bytes[identifier_start..self.position];
            self.eat_byte(b']').then_some(identifier)
        })();
        if result.is_none() {
            self.position = start;
        }
        result
    }

    /// |TimeZoneIdentifier|.
    fn time_zone_identifier(&mut self) -> Option<TimeZoneIdentifier> {
        if matches!(self.peek(), Some(b'+' | b'-')) {
            let offset = self.utc_offset(false)?;
            return Some(TimeZoneIdentifier::OffsetMinutes(
                (offset.nanoseconds / 60_000_000_000) as i16,
            ));
        }
        let start = self.position;
        loop {
            let leading = |byte: u8| byte.is_ascii_alphabetic() || matches!(byte, b'.' | b'_');
            if !self.eat(leading) {
                self.position = start;
                return None;
            }
            while self.eat(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-' | b'+')
            }) {}
            if !self.eat_byte(b'/') {
                break;
            }
        }
        Some(TimeZoneIdentifier::Name(
            String::from_utf8_lossy(&self.bytes[start..self.position]).into_owned(),
        ))
    }

    /// |Annotation|.
    fn annotation(&mut self) -> Option<Annotation<'t>> {
        if !self.eat_byte(b'[') {
            return None;
        }
        let critical = self.eat_byte(b'!');
        let key_start = self.position;
        if !self.eat(|byte| byte.is_ascii_lowercase() || byte == b'_') {
            return None;
        }
        while self.eat(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-')
        }) {}
        let key = &self.bytes[key_start..self.position];
        if !self.eat_byte(b'=') {
            return None;
        }
        let value = self.annotation_value()?;
        self.eat_byte(b']').then_some(Annotation {
            critical,
            key,
            value,
        })
    }

    /// |AnnotationValue|: Teile aus Buchstaben und Ziffern, mit `-`
    /// getrennt.
    fn annotation_value(&mut self) -> Option<&'t [u8]> {
        let start = self.position;
        loop {
            if !self.eat(|byte| byte.is_ascii_alphanumeric()) {
                return None;
            }
            while self.eat(|byte| byte.is_ascii_alphanumeric()) {}
            if !self.eat_byte(b'-') {
                break;
            }
        }
        Some(&self.bytes[start..self.position])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn units(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    fn parse(text: &str, goals: &[Goal]) -> Result<DateTimeParse, RangeError> {
        parse_iso_date_time(&units(text), goals)
    }

    fn time(fields: [f64; 6]) -> Time {
        Time::from_fields(fields)
    }

    const DATE: [Goal; 1] = [Goal::DateTime { zoned: false }];
    const TIME: [Goal; 1] = [Goal::Time];

    #[test]
    fn dates() {
        let result = parse("2020-01-31", &DATE).unwrap();
        assert_eq!((result.year, result.month, result.day), (Some(2020), 1, 31));
        assert_eq!(result.time, None);
        for good in [
            "20200131",
            "+002020-01-31",
            "-002020-01-31",
            "2020-02-29",
            "2020-01-31T10",
            "2020-01-31 10:20:30.123456789",
            "2020-01-31t102030,5",
            "2020-01-31T10:20+01:00",
            "2020-01-31T10:20-0130",
            "2020-01-31T10:20+01:00:30.5",
            "2020-01-31[Europe/Berlin]",
            "2020-01-31[!+01:00][u-ca=iso8601][foo=bar-baz]",
            "2020-01-31[_x=1]",
        ] {
            assert!(parse(good, &DATE).is_ok(), "{good}");
        }
        for bad in [
            "2020-0131",
            "202001-31",
            "2021-02-29",
            "2020-04-31",
            "-000000-01-01",
            "2020-01-31T10:20Z",
            "2020-01-31T1020:30",
            "2020-01-31T24:00",
            "2020-01-31T10:20+01:00:30.1234567890",
            "2020-01-31[+01:00:30]",
            "2020-01-31[u-ca=iso8601][UTC]",
            "2020-01-31[!foo=bar]",
            "2020-01-31[u-ca=iso8601][!u-ca=gregory]",
            "2020-01-31[!u-ca=iso8601][u-ca=gregory]",
            "2020-01-31[FOO=bar]",
            "2020-01-31[foo=]",
            "2020-01-31[foo=a--b]",
            "２０２０-01-31",
            "2020-01-31 ",
        ] {
            assert_eq!(parse(bad, &DATE), Err(RangeError), "{bad}");
        }
        let result = parse("2020-01-31[u-ca=iso8601][u-ca=gregory]", &DATE).unwrap();
        assert_eq!(result.calendar.as_deref(), Some("iso8601"));
        let result = parse("2020-01-31T10:00:60.5+01:00[Europe/Berlin]", &DATE).unwrap();
        assert_eq!(result.time, Some(time([10.0, 0.0, 59.0, 500.0, 0.0, 0.0])));
        assert_eq!(result.time_zone.offset.as_deref(), Some("+01:00"));
        assert_eq!(
            result.time_zone.annotation.as_deref(),
            Some("Europe/Berlin")
        );
    }

    #[test]
    fn zoned_and_instant() {
        let zoned = [Goal::DateTime { zoned: true }];
        assert!(parse("2020-01-31T10:00Z[UTC]", &zoned).unwrap().time_zone.z);
        assert_eq!(parse("2020-01-31T10:00Z", &zoned), Err(RangeError));
        assert_eq!(parse("2020-01-31", &zoned), Err(RangeError));
        assert!(parse("2020-01-31T10:00Z", &[Goal::Instant]).is_ok());
        assert!(parse("2020-01-31T10:00+01:00[UTC]", &[Goal::Instant]).is_ok());
        assert_eq!(parse("2020-01-31T10:00", &[Goal::Instant]), Err(RangeError));
    }

    #[test]
    fn times() {
        let result = parse("12:34:56.789", &TIME).unwrap();
        assert_eq!(result.time, Some(time([12.0, 34.0, 56.0, 789.0, 0.0, 0.0])));
        for good in [
            "T12",
            "t1234",
            "12:34",
            "123456.000000001",
            "12:34+01:00",
            "12:34:56[UTC]",
            "2020-01-31T12:34",
            "T2021-12",
            "1232",
            "2021-13",
            "202113[-13:00]",
            "0000-00",
            "000000[UTC]",
            "13-14",
            "0230",
            "0631",
            "0000",
            "00-00",
        ] {
            assert!(parse(good, &TIME).is_ok(), "{good}");
        }
        for bad in [
            "2020-01-31",
            "2021-12",
            "2021-12[-12:00]",
            "1214",
            "0229",
            "1130",
            "12-14",
            "12-14[-14:00]",
            "202112[UTC]",
            "1214[u-ca=iso8601]",
            " 1214",
            "12-32",
            "--12-14",
            "202112",
            "12:34Z",
            "T12:34Z",
            "12:3456",
            "24:00",
        ] {
            assert_eq!(parse(bad, &TIME), Err(RangeError), "{bad}");
        }
    }

    #[test]
    fn month_days_and_year_months() {
        let result = parse("--12-25", &[Goal::MonthDay]).unwrap();
        assert_eq!((result.year, result.month, result.day), (None, 12, 25));
        assert!(parse("1225", &[Goal::MonthDay]).is_ok());
        assert_eq!(parse("02-30", &[Goal::MonthDay]), Err(RangeError));
        assert_eq!(
            parse("12-25[u-ca=gregory]", &[Goal::MonthDay]),
            Err(RangeError)
        );
        let result = parse("2020-12", &[Goal::YearMonth]).unwrap();
        assert_eq!((result.year, result.month, result.day), (Some(2020), 12, 1));
        assert!(parse("202012", &[Goal::YearMonth]).is_ok());
        assert!(parse("2020-12-25[u-ca=gregory]", &[Goal::YearMonth]).is_ok());
        assert_eq!(
            parse("2020-12[u-ca=gregory]", &[Goal::YearMonth]),
            Err(RangeError)
        );
    }

    #[test]
    fn offsets_and_time_zones() {
        let offset = |text: &str| parse_offset_nanoseconds(&units(text));
        assert_eq!(offset("+01:00"), Ok(3_600_000_000_000));
        assert_eq!(offset("-0130"), Ok(-5_400_000_000_000));
        assert_eq!(offset("+01"), Ok(3_600_000_000_000));
        assert_eq!(offset("+00:00:00.000000001"), Ok(1));
        assert_eq!(offset("+01:0030"), Err(RangeError));
        assert_eq!(offset("+24:00"), Err(RangeError));
        assert!(offset_has_seconds(&units("+01:00:00")));
        assert!(!offset_has_seconds(&units("+01:00")));
        assert!(is_offset_time_zone_identifier(&units("-01:30")));
        assert!(!is_offset_time_zone_identifier(&units("-01:30:00")));
        let zone = |text: &str| parse_time_zone_string(&units(text));
        assert_eq!(zone("UTC"), Ok(TimeZoneIdentifier::Name("UTC".into())));
        assert_eq!(zone("+01:00"), Ok(TimeZoneIdentifier::OffsetMinutes(60)));
        assert_eq!(
            zone("2020-01-01T00:00Z"),
            Ok(TimeZoneIdentifier::Name("UTC".into()))
        );
        assert_eq!(
            zone("2020-01-01T00:00-02:30"),
            Ok(TimeZoneIdentifier::OffsetMinutes(-150))
        );
        assert_eq!(
            zone("2020-01-01[America/New_York]"),
            Ok(TimeZoneIdentifier::Name("America/New_York".into()))
        );
        assert_eq!(zone("2020-01-01"), Err(RangeError));
        assert_eq!(zone("2020-01-01T00:00+01:00:30"), Err(RangeError));
    }

    #[test]
    fn calendars() {
        let calendar = |text: &str| parse_calendar_string(&units(text));
        assert_eq!(calendar("iso8601"), Ok("iso8601".into()));
        assert_eq!(calendar("2020-01-01"), Ok("iso8601".into()));
        assert_eq!(calendar("2020-01-01[u-ca=ISO8601]"), Ok("ISO8601".into()));
        assert_eq!(calendar("2020-01-01[u-ca=gregory]"), Ok("gregory".into()));
        assert_eq!(calendar("12:00[u-ca=japanese]"), Ok("japanese".into()));
        assert_eq!(calendar("not a calendar"), Err(RangeError));
        assert_eq!(calendar("a-b-c1"), Ok("a-b-c1".into()));
    }
}
