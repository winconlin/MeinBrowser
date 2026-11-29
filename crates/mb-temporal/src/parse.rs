//! Texte nach ISO 8601 und RFC 9557 (Abschnitt über die Grammatik in der
//! Spezifikation von Temporal): hier Dauern mit
//! ParseTemporalDurationString und dem Ziel |TemporalDurationString|, in
//! [`date_time`] Datum, Uhrzeit, Abstände, Zeitzonen und Kalender.
//!
//! Der Leser geht die Zeichen einmal von links nach rechts durch, ohne
//! Rekursion. Er nimmt Codeeinheiten, wie die Engine sie hat; alles außer
//! ASCII passt nicht zur Grammatik.

pub mod date_time;

use crate::RangeError;
use crate::duration::Duration;

/// Die Bezeichner des Datumsteils in ihrer Reihenfolge.
const DATE_DESIGNATORS: [u8; 4] = *b"YMWD";
/// Die Bezeichner des Zeitteils mit der Länge ihrer Einheit.
const TIME_DESIGNATORS: [(u8, u64); 3] = [
    (b'H', 3_600_000_000_000),
    (b'M', 60_000_000_000),
    (b'S', 1_000_000_000),
];

/// ParseTemporalDurationString: die Dauer aus `text` oder ein
/// RangeError, wenn der Text nicht zur Grammatik passt oder die Dauer
/// ungültig ist.
///
/// Ganze Teile werden wie mit ToIntegerWithTruncation zur Number, also
/// gerundet, wenn sie mehr als 2⁵³ sind; ein Teil, der zur Unendlichkeit
/// wird, ist ein RangeError. Ein Bruch an der letzten Zeiteinheit ist
/// genau: Er geht als ganze Zahl von Nanosekunden in die kleineren
/// Einheiten.
pub fn parse_duration(text: &[u16]) -> Result<Duration, RangeError> {
    let mut reader = Reader { text, position: 0 };
    let negative = match reader.peek() {
        Some(b'-') => {
            reader.position += 1;
            true
        }
        Some(b'+') => {
            reader.position += 1;
            false
        }
        _ => false,
    };
    if !reader.eat_letter(b'P') {
        return Err(RangeError);
    }
    // Jahre, Monate, Wochen, Tage, Stunden, Minuten, Sekunden,
    // Millisekunden, Mikrosekunden, Nanosekunden.
    let mut fields = [0.0_f64; 10];
    let mut parts = 0;
    let mut next = 0;
    while reader.peek().is_some_and(|byte| byte.is_ascii_digit()) {
        let digits = reader.digits();
        let designator = reader.letter().ok_or(RangeError)?;
        let index = DATE_DESIGNATORS[next..]
            .iter()
            .position(|&found| found == designator)
            .ok_or(RangeError)?
            + next;
        fields[index] = integer(digits)?;
        next = index + 1;
        parts += 1;
    }
    if reader.eat_letter(b'T') {
        let mut next = 0;
        let mut time_parts = 0;
        while reader.peek().is_some_and(|byte| byte.is_ascii_digit()) {
            let digits = reader.digits();
            let fraction = reader.fraction()?;
            let designator = reader.letter().ok_or(RangeError)?;
            let index = TIME_DESIGNATORS[next..]
                .iter()
                .position(|&(found, _)| found == designator)
                .ok_or(RangeError)?
                + next;
            fields[4 + index] = integer(digits)?;
            next = index + 1;
            time_parts += 1;
            if let Some((value, scale)) = fraction {
                // Nach einem Bruch kommt nichts mehr.
                let nanoseconds = TIME_DESIGNATORS[index].1 / 10_u64.pow(scale) * value;
                spread(&mut fields, index, nanoseconds);
                break;
            }
        }
        if time_parts == 0 {
            return Err(RangeError);
        }
        parts += time_parts;
    }
    if parts == 0 || reader.position != text.len() {
        return Err(RangeError);
    }
    if negative {
        fields = fields.map(|field| -field);
    }
    Duration::new(fields)
}

/// Verteilt die Nanosekunden eines Bruchs an der Zeiteinheit `index`
/// (0 für Stunden) auf die kleineren Felder.
fn spread(fields: &mut [f64; 10], index: usize, nanoseconds: u64) {
    let smaller: [(usize, u64); 6] = [
        (5, 60_000_000_000),
        (6, 1_000_000_000),
        (7, 1_000_000),
        (8, 1_000),
        (9, 1),
        (10, 0),
    ];
    let mut rest = nanoseconds;
    for &(field, length) in &smaller[index..] {
        if length == 0 {
            break;
        }
        fields[field] = (rest / length) as f64;
        rest %= length;
    }
}

/// ToIntegerWithTruncation für eine Folge von Ziffern: die nächste Number,
/// ein RangeError für die Unendlichkeit.
fn integer(digits: &[u16]) -> Result<f64, RangeError> {
    let text: String = digits
        .iter()
        .filter_map(|&unit| char::from_u32(u32::from(unit)))
        .collect();
    let value = text.parse::<f64>().map_err(|_| RangeError)?;
    if value.is_finite() {
        Ok(value)
    } else {
        Err(RangeError)
    }
}

struct Reader<'t> {
    text: &'t [u16],
    position: usize,
}

impl<'t> Reader<'t> {
    /// Das nächste Zeichen, wenn es ASCII ist.
    fn peek(&self) -> Option<u8> {
        let unit = *self.text.get(self.position)?;
        u8::try_from(unit).ok().filter(u8::is_ascii)
    }

    /// Ein Buchstabe, groß zurückgegeben.
    fn letter(&mut self) -> Option<u8> {
        let byte = self.peek().filter(u8::is_ascii_alphabetic)?;
        self.position += 1;
        Some(byte.to_ascii_uppercase())
    }

    /// Ob als Nächstes `letter` in Groß- oder Kleinschreibung steht; wenn
    /// ja, ist er gelesen.
    fn eat_letter(&mut self, letter: u8) -> bool {
        if self.peek().map(|byte| byte.to_ascii_uppercase()) == Some(letter) {
            self.position += 1;
            true
        } else {
            false
        }
    }

    /// Eine Folge von Ziffern, mindestens eine, wenn der Aufrufer vorher
    /// eine gesehen hat (|DecimalDigits[~Sep]|).
    fn digits(&mut self) -> &'t [u16] {
        let start = self.position;
        while self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
            self.position += 1;
        }
        &self.text[start..self.position]
    }

    /// |TemporalDecimalFraction|: Punkt oder Komma und 1 bis 9 Ziffern, als
    /// Wert und Zahl der Stellen. `None`, wenn keiner folgt.
    fn fraction(&mut self) -> Result<Option<(u64, u32)>, RangeError> {
        if !matches!(self.peek(), Some(b'.' | b',')) {
            return Ok(None);
        }
        self.position += 1;
        let digits = self.digits();
        if digits.is_empty() || digits.len() > 9 {
            return Err(RangeError);
        }
        let value = digits.iter().fold(0_u64, |value, &digit| {
            value * 10 + u64::from(digit - u16::from(b'0'))
        });
        Ok(Some((value, u32::try_from(digits.len()).unwrap_or(9))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<[f64; 10], RangeError> {
        let units: Vec<u16> = text.encode_utf16().collect();
        parse_duration(&units).map(|duration| duration.fields())
    }

    #[test]
    fn whole_durations() {
        assert_eq!(
            parse("P1Y2M3W4DT5H6M7S"),
            Ok([1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 0.0, 0.0, 0.0])
        );
        assert_eq!(
            parse("-p1y1d"),
            Ok([-1.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0])
        );
        assert_eq!(parse("+PT0S"), Ok([0.0; 10]));
        assert_eq!(
            parse("pt1m"),
            Ok([0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0])
        );
        assert_eq!(
            parse("P1M1W1D"),
            Ok([0.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0])
        );
        // −0 wird zu +0.
        assert_eq!(
            parse("-PT0S").map(|fields| fields[6].is_sign_positive()),
            Ok(true)
        );
    }

    #[test]
    fn fractions() {
        assert_eq!(
            parse("PT1,00H"),
            Ok([0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0])
        );
        assert_eq!(
            parse("PT1.5H"),
            Ok([0.0, 0.0, 0.0, 0.0, 1.0, 30.0, 0.0, 0.0, 0.0, 0.0])
        );
        assert_eq!(
            parse("PT0.123456789H"),
            Ok([0.0, 0.0, 0.0, 0.0, 0.0, 7.0, 24.0, 444.0, 440.0, 400.0])
        );
        assert_eq!(
            parse("PT1.5M"),
            Ok([0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 30.0, 0.0, 0.0, 0.0])
        );
        assert_eq!(
            parse("PT46H66M71.50040904S"),
            Ok([0.0, 0.0, 0.0, 0.0, 46.0, 66.0, 71.0, 500.0, 409.0, 40.0])
        );
    }

    #[test]
    fn rejected_texts() {
        for text in [
            "",
            "P",
            "PT",
            "P1YT",
            "1Y",
            "P1",
            "PT1",
            "P1H",
            "PT1Y",
            "P1D1Y",
            "PT1S1M",
            "P1.5Y",
            "PT1.5H1M",
            "PT1.5M1S",
            "PT1.S",
            "PT1.1234567891S",
            "P 1D",
            "P1D ",
            "P-1D",
            "--P1D",
            "P1DT",
            "\u{2212}P1D",
            "PT1H1H",
            "P1Y1Y",
            "P1W1M",
        ] {
            assert_eq!(parse(text), Err(RangeError), "{text:?}");
        }
    }

    #[test]
    fn limits() {
        assert!(parse("P4294967295Y").is_ok());
        assert_eq!(parse("P4294967296Y"), Err(RangeError));
        assert!(parse("PT9007199254740991S").is_ok());
        assert_eq!(parse("PT9007199254740992S"), Err(RangeError));
        let infinite = format!("PT{}S", "9".repeat(400));
        assert_eq!(parse(&infinite), Err(RangeError));
        // Ganze Teile über 2⁵³ werden zur nächsten Number, hier 2⁵³.
        assert_eq!(parse("PT9007199254740993S"), Err(RangeError));
        assert_eq!(parse("PT0.000000001S").map(|fields| fields[9]), Ok(1.0));
    }
}
