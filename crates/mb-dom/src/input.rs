//! Werte der Formularsteuerelemente (HTML, Abschnitte 4.10.5 bis 4.10.18):
//! die Zustände des Attributs `type` von `input` mit ihren Modi für
//! `value` und ihren Algorithmen zur Bereinigung (*value sanitization
//! algorithm*), der Wert (*value*) mit *dirty value flag*, der *raw value*
//! eines `textarea`, der *default value override* eines `output`, die
//! Auswahl im Text (Abschnitt 4.10.20) und das Zurücksetzen (*reset
//! algorithm*).
//!
//! Der *raw value* eines `textarea` ohne *dirty value flag* ist immer sein
//! *child text content*, denn die *children changed steps* setzen ihn bei
//! jeder Änderung neu. Das Dokument merkt sich ihn darum erst, wenn er
//! davon abweicht (Setter, Klon), und rechnet ihn sonst beim Lesen aus;
//! so kostet ein großes `textarea` beim Aufbau nichts extra.
//!
//! Eine Farbe ist ohne CSS hier nur eine Hexadezimalfarbe (`#rgb`,
//! `#rgba`, `#rrggbb`, `#rrggbbaa`); `alpha` und `colorspace` gibt es noch
//! nicht. Zahlen rechnet das Dokument in `f64`; bei `step` rundet es auf so
//! viele Nachkommastellen, wie `step` und die Basis haben, damit aus `0.1`
//! nicht `0.30000000000000004` wird.

use mb_base::DomString;

use crate::html::State;
use crate::{Attribute, Document, NodeId};

/// Ein Zustand des Attributs `type` eines `input`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InputKind {
    Hidden,
    #[default]
    Text,
    Search,
    Tel,
    Url,
    Email,
    Password,
    Date,
    Month,
    Week,
    Time,
    DateTimeLocal,
    Number,
    Range,
    Color,
    Checkbox,
    Radio,
    File,
    Submit,
    Image,
    Reset,
    Button,
}

/// Wie `value` an einem `input` arbeitet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueMode {
    /// *value*: der Wert des Elements.
    Value,
    /// *default*: das Attribut `value`, sonst leer.
    Default,
    /// *default/on*: das Attribut `value`, sonst „on“.
    DefaultOn,
    /// *filename*: der Name der ersten gewählten Datei.
    Filename,
}

/// Die Richtung einer Auswahl im Text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SelectionDirection {
    Forward,
    Backward,
    #[default]
    None,
}

impl SelectionDirection {
    /// „forward“ und „backward“ gelten, alles andere ist „none“.
    pub fn parse(value: Option<&DomString>) -> SelectionDirection {
        match value.and_then(DomString::as_ascii) {
            Some("forward") => SelectionDirection::Forward,
            Some("backward") => SelectionDirection::Backward,
            _ => SelectionDirection::None,
        }
    }

    pub fn keyword(self) -> &'static str {
        match self {
            SelectionDirection::Forward => "forward",
            SelectionDirection::Backward => "backward",
            SelectionDirection::None => "none",
        }
    }
}

/// Eine Auswahl im Text: Anfang und Ende in Codeeinheiten des Werts.
/// Liegen sie hinter dem Ende des Werts, gelten sie als das Ende.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    pub start: usize,
    pub end: usize,
    pub direction: SelectionDirection,
}

/// Wie `setRangeText` die Auswahl danach setzt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectMode {
    Select,
    Start,
    End,
    Preserve,
}

/// Was `setRangeText` ablehnt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RangeTextError {
    /// Das Element hat keine Auswahl („InvalidStateError“).
    InvalidState,
    /// Der Anfang liegt hinter dem Ende („IndexSizeError“).
    IndexSize,
}

const KINDS: [(&str, InputKind); 22] = [
    ("hidden", InputKind::Hidden),
    ("text", InputKind::Text),
    ("search", InputKind::Search),
    ("tel", InputKind::Tel),
    ("url", InputKind::Url),
    ("email", InputKind::Email),
    ("password", InputKind::Password),
    ("date", InputKind::Date),
    ("month", InputKind::Month),
    ("week", InputKind::Week),
    ("time", InputKind::Time),
    ("datetime-local", InputKind::DateTimeLocal),
    ("number", InputKind::Number),
    ("range", InputKind::Range),
    ("color", InputKind::Color),
    ("checkbox", InputKind::Checkbox),
    ("radio", InputKind::Radio),
    ("file", InputKind::File),
    ("submit", InputKind::Submit),
    ("image", InputKind::Image),
    ("reset", InputKind::Reset),
    ("button", InputKind::Button),
];

impl InputKind {
    /// Der Zustand zum Wert des Attributs `type`: ohne Rücksicht auf
    /// ASCII-Groß- und Kleinschreibung, fehlend oder unbekannt „text“.
    pub fn from_attribute(value: Option<&DomString>) -> InputKind {
        let Some(value) = value else {
            return InputKind::Text;
        };
        KINDS
            .iter()
            .find(|(keyword, _)| value.eq_ignore_ascii_case(keyword))
            .map_or(InputKind::Text, |&(_, kind)| kind)
    }

    pub fn keyword(self) -> &'static str {
        KINDS
            .iter()
            .find(|&&(_, kind)| kind == self)
            .map_or("text", |&(keyword, _)| keyword)
    }

    pub fn value_mode(self) -> ValueMode {
        match self {
            InputKind::Hidden
            | InputKind::Submit
            | InputKind::Image
            | InputKind::Reset
            | InputKind::Button => ValueMode::Default,
            InputKind::Checkbox | InputKind::Radio => ValueMode::DefaultOn,
            InputKind::File => ValueMode::Filename,
            _ => ValueMode::Value,
        }
    }

    /// Ob `selectionStart`, `setRangeText()` und die übrigen Teile der
    /// Auswahl im Text gelten: Text, Suche, URL, Telefon und Passwort.
    pub fn has_selection(self) -> bool {
        matches!(
            self,
            InputKind::Text
                | InputKind::Search
                | InputKind::Url
                | InputKind::Tel
                | InputKind::Password
        )
    }

    /// Ob `select()` gilt: die Zustände mit Auswahl, dazu E-Mail, Zahl,
    /// Farbe und Datei (wo es nichts tut) sowie die Zeiten.
    pub fn has_select(self) -> bool {
        self.has_selection()
            || matches!(
                self,
                InputKind::Email
                    | InputKind::Date
                    | InputKind::Month
                    | InputKind::Week
                    | InputKind::Time
                    | InputKind::DateTimeLocal
                    | InputKind::Number
                    | InputKind::Color
                    | InputKind::File
            )
    }

    /// Ob `valueAsDate` gilt: Datum, Monat, Woche und Zeit.
    pub fn has_date_value(self) -> bool {
        matches!(
            self,
            InputKind::Date | InputKind::Month | InputKind::Week | InputKind::Time
        )
    }

    /// Ob `valueAsNumber`, `stepUp()` und `stepDown()` gelten: die
    /// Zustände mit `valueAsDate`, dazu lokale Zeit, Zahl und Bereich.
    pub fn has_number_value(self) -> bool {
        self.has_date_value()
            || matches!(
                self,
                InputKind::DateTimeLocal | InputKind::Number | InputKind::Range
            )
    }

    /// Ob das Element im Zustand Text hat, den man auswählen kann; nur dann
    /// tut `select()` etwas.
    fn has_selectable_text(self) -> bool {
        self.has_selection() || matches!(self, InputKind::Email | InputKind::Number)
    }
}

// Zahlen

/// Ob `units` eine *valid floating-point number* ist: optional „-“, Ziffern
/// und/oder „.“ mit Ziffern, optional ein Exponent.
pub fn is_valid_float(input: &DomString) -> bool {
    let units: Vec<u16> = input.code_units().collect();
    let mut position = 0;
    let digit = |unit: Option<&u16>| unit.is_some_and(|unit| (0x30..=0x39).contains(unit));
    if units.first() == Some(&0x2D) {
        position = 1;
    }
    let mut digits = 0;
    while digit(units.get(position)) {
        position = position.saturating_add(1);
        digits += 1;
    }
    if units.get(position) == Some(&0x2E) {
        position = position.saturating_add(1);
        let mut fraction = 0;
        while digit(units.get(position)) {
            position = position.saturating_add(1);
            fraction += 1;
        }
        if fraction == 0 {
            return false;
        }
    } else if digits == 0 {
        return false;
    }
    if matches!(units.get(position), Some(0x45 | 0x65)) {
        position = position.saturating_add(1);
        if matches!(units.get(position), Some(0x2B | 0x2D)) {
            position = position.saturating_add(1);
        }
        let mut exponent = 0;
        while digit(units.get(position)) {
            position = position.saturating_add(1);
            exponent += 1;
        }
        if exponent == 0 {
            return false;
        }
    }
    position == units.len()
}

/// *rules for parsing floating-point number values*: führender Leerraum,
/// Vorzeichen, Ziffern, Bruch und Exponent; was danach kommt, bleibt
/// unbeachtet. Gerundet wird wie beim Lesen einer Zahl in Rust auf das
/// nächste `f64`; −0 wird 0, zu große Beträge sind ein Fehler.
pub fn parse_float(input: &DomString) -> Option<f64> {
    let units: Vec<u16> = input.code_units().collect();
    let mut position = 0;
    while units
        .get(position)
        .is_some_and(|&unit| matches!(unit, 0x09 | 0x0A | 0x0C | 0x0D | 0x20))
    {
        position = position.saturating_add(1);
    }
    let digit = |position: usize| {
        units
            .get(position)
            .filter(|unit| (0x30..=0x39).contains(*unit))
    };
    let mut text = String::new();
    match units.get(position) {
        None => return None,
        Some(0x2D) => {
            text.push('-');
            position = position.saturating_add(1);
        }
        Some(0x2B) => position = position.saturating_add(1),
        Some(_) => {}
    }
    let fraction_first =
        units.get(position) == Some(&0x2E) && digit(position.saturating_add(1)).is_some();
    if fraction_first {
        text.push('0');
    } else {
        digit(position)?;
        while let Some(&unit) = digit(position) {
            text.push(char::from(u8::try_from(unit).ok()?));
            position = position.saturating_add(1);
        }
    }
    if units.get(position) == Some(&0x2E) && digit(position.saturating_add(1)).is_some() {
        text.push('.');
        position = position.saturating_add(1);
        while let Some(&unit) = digit(position) {
            text.push(char::from(u8::try_from(unit).ok()?));
            position = position.saturating_add(1);
        }
    }
    if matches!(units.get(position), Some(0x45 | 0x65)) {
        let mut exponent = String::from("e");
        let mut next = position.saturating_add(1);
        match units.get(next) {
            Some(0x2D) => {
                exponent.push('-');
                next = next.saturating_add(1);
            }
            Some(0x2B) => next = next.saturating_add(1),
            _ => {}
        }
        if digit(next).is_some() {
            while let Some(&unit) = digit(next) {
                exponent.push(char::from(u8::try_from(unit).ok()?));
                next = next.saturating_add(1);
            }
            text.push_str(&exponent);
        }
    }
    let value: f64 = text.parse().ok()?;
    if value.is_infinite() || value.is_nan() {
        return None;
    }
    Some(if value == 0.0 { 0.0 } else { value })
}

/// *best representation of the number as a floating-point number*: wie
/// `Number::toString` in JavaScript.
pub fn float_to_string(value: f64) -> String {
    if value.is_nan() {
        return "NaN".into();
    }
    if value == 0.0 {
        return "0".into();
    }
    if value.is_infinite() {
        return if value > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    let scientific = format!("{:e}", value.abs());
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let exponent: i64 = exponent.parse().unwrap_or(0);
    let k = i64::try_from(digits.len()).unwrap_or(i64::MAX);
    let n = exponent.saturating_add(1);
    let mut text = String::new();
    if value < 0.0 {
        text.push('-');
    }
    let zeros = |count: i64| "0".repeat(usize::try_from(count).unwrap_or(0));
    if k <= n && n <= 21 {
        text.push_str(&digits);
        text.push_str(&zeros(n.saturating_sub(k)));
    } else if 0 < n && n <= 21 {
        let split = usize::try_from(n).unwrap_or(0);
        text.push_str(digits.get(..split).unwrap_or(""));
        text.push('.');
        text.push_str(digits.get(split..).unwrap_or(""));
    } else if -6 < n && n <= 0 {
        text.push_str("0.");
        text.push_str(&zeros(n.saturating_neg()));
        text.push_str(&digits);
    } else {
        let mut chars = digits.chars();
        if let Some(first) = chars.next() {
            text.push(first);
        }
        let rest: String = chars.collect();
        if !rest.is_empty() {
            text.push('.');
            text.push_str(&rest);
        }
        let shown = n.saturating_sub(1);
        text.push('e');
        text.push(if shown < 0 { '-' } else { '+' });
        text.push_str(&shown.unsigned_abs().to_string());
    }
    text
}

/// Wie viele Nachkommastellen eine Zahl im Text hat, mit Exponent
/// verrechnet; für das Runden bei `step`.
fn decimals(input: &DomString) -> usize {
    let text = input.to_string_lossy();
    let text = text.trim_matches(|c: char| c.is_ascii_whitespace());
    let (mantissa, exponent) = match text.find(['e', 'E']) {
        Some(index) => (
            text.get(..index).unwrap_or(""),
            text.get(index.saturating_add(1)..)
                .and_then(|exponent| exponent.trim_start_matches('+').parse::<i64>().ok())
                .unwrap_or(0),
        ),
        None => (text, 0),
    };
    let fraction = mantissa
        .split_once('.')
        .map_or(0, |(_, fraction)| fraction.len());
    let fraction = i64::try_from(fraction).unwrap_or(i64::MAX);
    usize::try_from(fraction.saturating_sub(exponent).clamp(0, 20)).unwrap_or(0)
}

/// Rundet auf `places` Nachkommastellen über die Darstellung im Text.
fn round_to(value: f64, places: usize) -> f64 {
    format!("{value:.places$}").parse().unwrap_or(value)
}

fn attribute<'a>(attributes: &'a [Attribute], name: &str) -> Option<&'a DomString> {
    attributes
        .iter()
        .find(|attribute| attribute.namespace.is_none() && attribute.local_name == *name)
        .map(|attribute| &attribute.value)
}

/// Der Wert eines `input` im Zustand Range nach seiner Bereinigung: eine
/// Zahl zwischen `min` (Vorgabe 0) und `max` (Vorgabe 100) auf einem
/// Schritt von `step` (Vorgabe 1) ab der Basis.
fn sanitize_range(value: &DomString, attributes: &[Attribute]) -> DomString {
    let parsed = |name| attribute(attributes, name).and_then(parse_float);
    let minimum = parsed("min").unwrap_or(0.0);
    let maximum = parsed("max").unwrap_or(100.0);
    let mut number = match is_valid_float(value).then(|| parse_float(value)).flatten() {
        Some(number) => number,
        None if maximum < minimum => minimum,
        None => minimum + (maximum - minimum) / 2.0,
    };
    if number < minimum {
        number = minimum;
    }
    if number > maximum && maximum >= minimum {
        number = maximum;
    }
    let step_text = attribute(attributes, "step");
    let any = step_text.is_some_and(|step| step.eq_ignore_ascii_case("any"));
    if !any {
        let step = step_text
            .and_then(parse_float)
            .filter(|&step| step > 0.0)
            .unwrap_or(1.0);
        let (base, base_text) = match parsed("min") {
            Some(base) => (base, attribute(attributes, "min")),
            None => match parsed("value") {
                Some(base) => (base, attribute(attributes, "value")),
                None => (0.0, None),
            },
        };
        let places = decimals(
            step_text
                .filter(|step| parse_float(step).is_some_and(|step| step > 0.0))
                .unwrap_or(&DomString::from("1")),
        )
        .max(base_text.map_or(0, decimals));
        let steps = (number - base) / step;
        if (steps - steps.round()).abs() > 1e-9 {
            let lower = round_to(base + steps.floor() * step, places);
            let upper = round_to(base + steps.ceil() * step, places);
            let fits = |candidate: f64| {
                candidate >= minimum && (maximum < minimum || candidate <= maximum)
            };
            number = match (fits(lower), fits(upper)) {
                (true, true) if number - lower < upper - number => lower,
                (_, true) => upper,
                (true, false) => lower,
                (false, false) => number,
            };
        }
    }
    DomString::from(float_to_string(number).as_str())
}

// Datum und Zeit

/// Liest ASCII-Ziffern ab `position`; gibt Wert und Anzahl.
fn digits(units: &[u16], position: usize) -> (u64, usize) {
    let mut value: u64 = 0;
    let mut count = 0usize;
    while let Some(&unit) = units.get(position.saturating_add(count)) {
        if !(0x30..=0x39).contains(&unit) {
            break;
        }
        value = value
            .saturating_mul(10)
            .saturating_add(u64::from(unit.saturating_sub(0x30)));
        count = count.saturating_add(1);
    }
    (value, count)
}

fn is_leap_year(year: u64) -> bool {
    (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400)
}

fn days_in_month(year: u64, month: u64) -> u64 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

/// Wochentag des 1. Januar (0 = Montag … 6 = Sonntag).
fn january_first_weekday(year: u64) -> u64 {
    // Der 1. Januar des Jahres 1 war ein Montag; jedes Jahr rückt den Tag
    // um 1, ein Schaltjahr um 2 weiter.
    let previous = year.saturating_sub(1);
    let leap_days = previous / 4 - previous / 100 + previous / 400;
    (previous % 7 + leap_days % 7) % 7
}

/// Ob `year` 53 Wochen hat (*week-number-of-the-last-day*).
fn has_53_weeks(year: u64) -> bool {
    let weekday = january_first_weekday(year);
    weekday == 3 || (weekday == 2 && is_leap_year(year))
}

/// Ein Jahr mit mindestens vier Ziffern größer null; gibt Jahr und Ende.
fn parse_year(units: &[u16], position: usize) -> Option<(u64, usize)> {
    let (year, count) = digits(units, position);
    (count >= 4 && year > 0 && count <= 18).then_some((year, position.saturating_add(count)))
}

/// Genau zwei Ziffern ab `position`.
fn two_digits(units: &[u16], position: usize) -> Option<u64> {
    let (value, count) = digits(units, position);
    (count == 2).then_some(value)
}

/// *parse a month component*: gibt Jahr, Monat und Ende.
fn parse_month_component(units: &[u16], position: usize) -> Option<(u64, u64, usize)> {
    let (year, position) = parse_year(units, position)?;
    if units.get(position) != Some(&0x2D) {
        return None;
    }
    let month = two_digits(units, position.saturating_add(1))?;
    (1..=12)
        .contains(&month)
        .then_some((year, month, position.saturating_add(3)))
}

/// *parse a date component*: gibt Jahr, Monat, Tag und das Ende.
fn parse_date_component(units: &[u16], position: usize) -> Option<(u64, u64, u64, usize)> {
    let (year, month, position) = parse_month_component(units, position)?;
    if units.get(position) != Some(&0x2D) {
        return None;
    }
    let day = two_digits(units, position.saturating_add(1))?;
    (1..=days_in_month(year, month)).contains(&day).then_some((
        year,
        month,
        day,
        position.saturating_add(3),
    ))
}

/// *parse a time component*: gibt die Zeit in kürzester Form als Text,
/// die Millisekunden seit Mitternacht und das Ende.
fn parse_time_component(units: &[u16], position: usize) -> Option<(String, u64, usize)> {
    let hour = two_digits(units, position)?;
    if hour > 23 || units.get(position.saturating_add(2)) != Some(&0x3A) {
        return None;
    }
    let minute = two_digits(units, position.saturating_add(3))?;
    if minute > 59 {
        return None;
    }
    let mut position = position.saturating_add(5);
    let mut text = format!("{hour:02}:{minute:02}");
    let mut milliseconds = hour
        .saturating_mul(3_600_000)
        .saturating_add(minute.saturating_mul(60_000));
    if units.get(position) == Some(&0x3A) {
        let second = two_digits(units, position.saturating_add(1))?;
        if second > 59 {
            return None;
        }
        milliseconds = milliseconds.saturating_add(second.saturating_mul(1000));
        position = position.saturating_add(3);
        let mut fraction = String::new();
        if units.get(position) == Some(&0x2E) {
            let (_, count) = digits(units, position.saturating_add(1));
            if !(1..=3).contains(&count) {
                return None;
            }
            for offset in 1..=count {
                let unit = *units.get(position.saturating_add(offset))?;
                fraction.push(char::from(u8::try_from(unit).ok()?));
            }
            position = position.saturating_add(count).saturating_add(1);
            // Ein bis drei Ziffern, auf Millisekunden aufgefüllt.
            let padded = format!("{fraction:0<3}");
            milliseconds = milliseconds.saturating_add(padded.parse::<u64>().unwrap_or(0));
        }
        let fraction = fraction.trim_end_matches('0');
        if second != 0 || !fraction.is_empty() {
            text.push_str(&format!(":{second:02}"));
            if !fraction.is_empty() {
                text.push('.');
                text.push_str(fraction);
            }
        }
    }
    Some((text, milliseconds, position))
}

fn is_valid_date(units: &[u16]) -> bool {
    parse_date_component(units, 0).is_some_and(|(_, _, _, end)| end == units.len())
}

fn is_valid_month(units: &[u16]) -> bool {
    parse_month_component(units, 0).is_some_and(|(_, _, end)| end == units.len())
}

/// *parse a week string*: Jahr und Woche.
fn parse_week(units: &[u16]) -> Option<(u64, u64)> {
    let (year, position) = parse_year(units, 0)?;
    if units.get(position) != Some(&0x2D) || units.get(position.saturating_add(1)) != Some(&0x57) {
        return None;
    }
    let week = two_digits(units, position.saturating_add(2))?;
    let last = if has_53_weeks(year) { 53 } else { 52 };
    ((1..=last).contains(&week) && position.saturating_add(4) == units.len())
        .then_some((year, week))
}

fn is_valid_week(units: &[u16]) -> bool {
    parse_week(units).is_some()
}

fn is_valid_time(units: &[u16]) -> bool {
    parse_time_component(units, 0).is_some_and(|(_, _, end)| end == units.len())
}

/// Ein *valid normalized local date and time string* zu `units`, wenn es
/// ein *valid local date and time string* ist.
fn normalized_local_date_time(units: &[u16]) -> Option<DomString> {
    let (_, _, _, date_end) = parse_date_component(units, 0)?;
    if !matches!(units.get(date_end), Some(0x54 | 0x20)) {
        return None;
    }
    let (time, _, end) = parse_time_component(units, date_end.saturating_add(1))?;
    if end != units.len() {
        return None;
    }
    let mut text = DomString::from_code_units(units.get(..date_end)?);
    text.push('T');
    text.push_str(&time);
    Some(text)
}

// Umwandlung in Zahlen

/// Die Millisekunden eines Tages.
const DAY: i128 = 86_400_000;

/// Die Tage vom 1. Januar 1970 bis zum angegebenen Tag im proleptischen
/// gregorianischen Kalender (Howard Hinnant, „days_from_civil“). Jahre
/// haben höchstens 18 Ziffern, also bleibt alles weit unter den Grenzen
/// von `i128`.
fn days_from_civil(year: u64, month: u64, day: u64) -> i128 {
    let year = i128::from(year).saturating_sub(i128::from(month <= 2));
    let era = year.div_euclid(400);
    let year_of_era = year.saturating_sub(era.saturating_mul(400));
    // Monate ab März, damit der Schalttag am Ende des Jahres liegt.
    let month = i128::from(month).saturating_add(9) % 12;
    let day_of_year = month
        .saturating_mul(153)
        .saturating_add(2)
        .saturating_div(5)
        .saturating_add(i128::from(day))
        .saturating_sub(1);
    let day_of_era = year_of_era
        .saturating_mul(365)
        .saturating_add(year_of_era / 4)
        .saturating_sub(year_of_era / 100)
        .saturating_add(day_of_year);
    era.saturating_mul(146_097)
        .saturating_add(day_of_era)
        .saturating_sub(719_468)
}

/// Eine ganze Zahl als `f64`; bei großen Beträgen gerundet.
fn to_f64(value: i128) -> f64 {
    // Ohne Verlust bis 2⁵³; darüber genügt der nächste Wert.
    value as f64
}

/// *convert a string to a number* des Zustands `kind` (HTML, Abschnitt
/// 4.10.5.1): Millisekunden seit 1970 für *Date*, *Week* und *Local Date
/// and Time*, Monate seit Januar 1970 für *Month*, Millisekunden seit
/// Mitternacht für *Time*, die Zahl für *Number* und *Range*. `None` für
/// einen Fehler und für Zustände ohne Umwandlung.
pub fn string_to_number(kind: InputKind, value: &DomString) -> Option<f64> {
    let units: Vec<u16> = value.code_units().collect();
    let end = units.len();
    match kind {
        InputKind::Date => {
            let (year, month, day, position) = parse_date_component(&units, 0)?;
            (position == end).then(|| to_f64(days_from_civil(year, month, day).saturating_mul(DAY)))
        }
        InputKind::Month => {
            let (year, month, position) = parse_month_component(&units, 0)?;
            let months = i128::from(year)
                .saturating_sub(1970)
                .saturating_mul(12)
                .saturating_add(i128::from(month))
                .saturating_sub(1);
            (position == end).then(|| to_f64(months))
        }
        InputKind::Week => {
            let (year, week) = parse_week(&units)?;
            // Woche 1 enthält den ersten Donnerstag; sie beginnt am Montag
            // davor.
            let weekday = january_first_weekday(year);
            let first_monday = days_from_civil(year, 1, 1)
                .saturating_sub(i128::from(weekday))
                .saturating_add(if weekday <= 3 { 0 } else { 7 });
            let monday =
                first_monday.saturating_add(i128::from(week.saturating_sub(1)).saturating_mul(7));
            Some(to_f64(monday.saturating_mul(DAY)))
        }
        InputKind::Time => {
            let (_, milliseconds, position) = parse_time_component(&units, 0)?;
            (position == end).then(|| to_f64(i128::from(milliseconds)))
        }
        InputKind::DateTimeLocal => {
            let (year, month, day, date_end) = parse_date_component(&units, 0)?;
            if !matches!(units.get(date_end), Some(0x54 | 0x20)) {
                return None;
            }
            let (_, milliseconds, position) =
                parse_time_component(&units, date_end.saturating_add(1))?;
            let total = days_from_civil(year, month, day)
                .saturating_mul(DAY)
                .saturating_add(i128::from(milliseconds));
            (position == end).then(|| to_f64(total))
        }
        InputKind::Number | InputKind::Range => parse_float(value),
        _ => None,
    }
}

// Umwandlung in Text

/// Die größte Zeit eines Date-Objekts im Betrag (TimeClip), in
/// Millisekunden; spätere und frühere Zeiten haben keinen Text.
const MAX_TIME: f64 = 8.64e15;

/// Jahr, Monat und Tag zu den Tagen seit dem 1. Januar 1970 (Howard
/// Hinnant, „civil_from_days“), die Umkehrung von [`days_from_civil`].
fn civil_from_days(days: i64) -> (i64, u64, u64) {
    let days = days.saturating_add(719_468);
    let era = days.div_euclid(146_097);
    let day_of_era = days.rem_euclid(146_097);
    let year_of_era = day_of_era
        .saturating_sub(day_of_era / 1460)
        .saturating_add(day_of_era / 36_524)
        .saturating_sub(day_of_era / 146_096)
        / 365;
    let day_of_year = day_of_era.saturating_sub(
        year_of_era
            .saturating_mul(365)
            .saturating_add(year_of_era / 4)
            .saturating_sub(year_of_era / 100),
    );
    // Monate ab März wie in `days_from_civil`.
    let month_from_march = day_of_year.saturating_mul(5).saturating_add(2) / 153;
    let day = day_of_year
        .saturating_sub(month_from_march.saturating_mul(153).saturating_add(2) / 5)
        .saturating_add(1);
    let month = if month_from_march < 10 {
        month_from_march.saturating_add(3)
    } else {
        month_from_march.saturating_sub(9)
    };
    let year = year_of_era
        .saturating_add(era.saturating_mul(400))
        .saturating_add(i64::from(month <= 2));
    (
        year,
        u64::try_from(month).unwrap_or(1),
        u64::try_from(day).unwrap_or(1),
    )
}

/// Die ganzen Tage seit 1970 und die Millisekunden im Tag zur Zeit
/// `time`, wenn ein Date-Objekt sie halten kann.
fn split_time(time: f64) -> Option<(i64, u64)> {
    if !time.is_finite() || time.abs() > MAX_TIME {
        return None;
    }
    // Ganz und im Betrag unter 2⁵³: verlustfrei als ganze Zahl.
    let time = time.floor() as i64;
    let day = i64::try_from(DAY).ok()?;
    Some((
        time.div_euclid(day),
        u64::try_from(time.rem_euclid(day)).ok()?,
    ))
}

/// Ein *valid date string*; `None` vor dem Jahr 1.
fn date_text(year: i64, month: u64, day: u64) -> Option<String> {
    (year >= 1).then(|| format!("{year:04}-{month:02}-{day:02}"))
}

/// Ein *valid time string* in kürzester Form: ohne Sekunden, wenn sie
/// null sind, und ohne Nullen am Ende des Bruchteils.
fn time_text(milliseconds: u64) -> String {
    let hour = milliseconds / 3_600_000;
    let minute = milliseconds / 60_000 % 60;
    let second = milliseconds / 1000 % 60;
    let fraction = milliseconds % 1000;
    let mut text = format!("{hour:02}:{minute:02}");
    if second != 0 || fraction != 0 {
        text.push_str(&format!(":{second:02}"));
        if fraction != 0 {
            let digits = format!("{fraction:03}");
            text.push('.');
            text.push_str(digits.trim_end_matches('0'));
        }
    }
    text
}

/// Ein *valid week string* für die Woche, die den Tag `days` (seit 1970)
/// enthält: Die Woche beginnt am Montag, Woche 1 enthält den ersten
/// Donnerstag des Jahres.
fn week_text(days: i64) -> Option<String> {
    // Der 1. Januar 1970 war ein Donnerstag (0 = Montag).
    let weekday = days.saturating_add(3).rem_euclid(7);
    let thursday = days.saturating_sub(weekday).saturating_add(3);
    let (year, _, _) = civil_from_days(thursday);
    let first = days_from_civil(u64::try_from(year).ok()?, 1, 1);
    let ordinal = i128::from(thursday).saturating_sub(first);
    let week = ordinal / 7 + 1;
    (year >= 1).then(|| format!("{year:04}-W{week:02}"))
}

/// *convert a number to a string* des Zustands `kind` (HTML, Abschnitt
/// 4.10.5.1): der Text, den `valueAsNumber` und `stepUp()` setzen.
/// Datum, Woche und lokale Zeit nehmen Millisekunden seit 1970, Monat die
/// Monate seit Januar 1970, Zeit die Millisekunden seit Mitternacht, die
/// über einen Tag hinaus umlaufen (wie in den Browsern). `None`, wenn es
/// keinen gültigen Text gibt: vor dem Jahr 1, jenseits der Zeiten eines
/// Date-Objekts und für Zustände ohne Umwandlung.
pub fn number_to_string(kind: InputKind, number: f64) -> Option<DomString> {
    if !number.is_finite() {
        return None;
    }
    let text = match kind {
        InputKind::Date => {
            let (days, _) = split_time(number)?;
            let (year, month, day) = civil_from_days(days);
            date_text(year, month, day)?
        }
        InputKind::Month => {
            // Monate seit 1970 bis zum Ende der Zeiten eines Date-Objekts.
            if number.abs() > 3_300_000.0 {
                return None;
            }
            let months = number.floor() as i64;
            let year = months.div_euclid(12).saturating_add(1970);
            let month = u64::try_from(months.rem_euclid(12)).ok()?.saturating_add(1);
            let first = days_from_civil(u64::try_from(year).ok()?, month, 1);
            if to_f64(first.saturating_mul(DAY)) > MAX_TIME {
                return None;
            }
            (year >= 1).then(|| format!("{year:04}-{month:02}"))?
        }
        InputKind::Week => week_text(split_time(number)?.0)?,
        InputKind::Time => {
            let milliseconds = number.floor().rem_euclid(to_f64(DAY));
            time_text(milliseconds as u64)
        }
        InputKind::DateTimeLocal => {
            let (days, milliseconds) = split_time(number)?;
            let (year, month, day) = civil_from_days(days);
            let mut text = date_text(year, month, day)?;
            text.push('T');
            text.push_str(&time_text(milliseconds));
            text
        }
        InputKind::Number | InputKind::Range => float_to_string(number),
        _ => return None,
    };
    Some(DomString::from(text.as_str()))
}

/// *convert a string to a Date object* des Zustands `kind`: die Zeit des
/// Date-Objekts in Millisekunden seit 1970 (UTC), bei Monaten der Beginn
/// des ersten Tages, bei Zeiten der 1. Januar 1970. `None` für einen
/// Fehler, für Zeiten, die ein Date-Objekt nicht halten kann, und für
/// Zustände ohne `valueAsDate`.
pub fn string_to_date(kind: InputKind, value: &DomString) -> Option<f64> {
    let time = match kind {
        InputKind::Date | InputKind::Week | InputKind::Time => string_to_number(kind, value)?,
        InputKind::Month => {
            let units: Vec<u16> = value.code_units().collect();
            let (year, month, end) = parse_month_component(&units, 0)?;
            if end != units.len() {
                return None;
            }
            to_f64(days_from_civil(year, month, 1).saturating_mul(DAY))
        }
        _ => return None,
    };
    (time.abs() <= MAX_TIME).then_some(time)
}

/// *convert a Date object to a string* des Zustands `kind` für die Zeit
/// `time` eines Date-Objekts: das Datum, der Monat, die Woche oder die
/// Uhrzeit in UTC. `None` für eine ungültige Zeit, vor dem Jahr 1 und für
/// Zustände ohne `valueAsDate`.
pub fn date_to_string(kind: InputKind, time: f64) -> Option<DomString> {
    let (days, milliseconds) = split_time(time)?;
    let text = match kind {
        InputKind::Date | InputKind::Week => return number_to_string(kind, time),
        InputKind::Month => {
            let (year, month, _) = civil_from_days(days);
            (year >= 1).then(|| format!("{year:04}-{month:02}"))?
        }
        InputKind::Time => time_text(milliseconds),
        _ => return None,
    };
    Some(DomString::from(text.as_str()))
}

/// Ob `units` eine Hexadezimalfarbe ist; gibt sie als `#rrggbb` klein.
fn hex_color(units: &[u16]) -> Option<DomString> {
    if units.first() != Some(&0x23) {
        return None;
    }
    let hex: Vec<u8> = units
        .get(1..)?
        .iter()
        .map(|&unit| {
            let byte = u8::try_from(unit).ok()?;
            char::from(byte)
                .to_digit(16)
                .and_then(|digit| u8::try_from(digit).ok())
        })
        .collect::<Option<_>>()?;
    let channels: Vec<u8> = match hex.len() {
        3 | 4 => hex
            .iter()
            .take(3)
            .map(|&digit| digit.saturating_mul(17))
            .collect(),
        6 | 8 => hex
            .chunks(2)
            .take(3)
            .map(|pair| {
                pair.first()
                    .copied()
                    .unwrap_or(0)
                    .saturating_mul(16)
                    .saturating_add(pair.get(1).copied().unwrap_or(0))
            })
            .collect(),
        _ => return None,
    };
    let mut text = String::from("#");
    for channel in channels {
        text.push_str(&format!("{channel:02x}"));
    }
    Some(DomString::from(text.as_str()))
}

/// Ohne die Zeilenumbrüche LF und CR (*strip newlines*).
fn strip_newlines(value: &DomString) -> DomString {
    let units: Vec<u16> = value
        .code_units()
        .filter(|&unit| unit != 0x0A && unit != 0x0D)
        .collect();
    DomString::from_code_units(&units)
}

/// Ohne ASCII-Leerraum am Anfang und Ende.
fn strip_whitespace(value: &DomString) -> DomString {
    let units: Vec<u16> = value.code_units().collect();
    let space = |unit: &u16| matches!(unit, 0x09 | 0x0A | 0x0C | 0x0D | 0x20);
    let start = units
        .iter()
        .position(|unit| !space(unit))
        .unwrap_or(units.len());
    let end = units
        .iter()
        .rposition(|unit| !space(unit))
        .map_or(start, |end| end.saturating_add(1));
    DomString::from_code_units(units.get(start..end).unwrap_or(&[]))
}

/// Der *value sanitization algorithm* des Zustands `kind` für `value`;
/// `attributes` sind die des Elements (`multiple`, `min`, `max`, `step`).
pub fn sanitize(kind: InputKind, value: &DomString, attributes: &[Attribute]) -> DomString {
    let units = || value.code_units().collect::<Vec<u16>>();
    let valid_or_empty = |valid: bool| {
        if valid {
            value.clone()
        } else {
            DomString::new()
        }
    };
    match kind {
        InputKind::Text | InputKind::Search | InputKind::Tel | InputKind::Password => {
            strip_newlines(value)
        }
        InputKind::Url => strip_whitespace(&strip_newlines(value)),
        InputKind::Email if attribute(attributes, "multiple").is_some() => {
            let mut joined = DomString::new();
            let mut first = true;
            let mut token = Vec::new();
            for unit in value.code_units().chain(std::iter::once(0x2C)) {
                if unit == 0x2C {
                    if !first {
                        joined.push(',');
                    }
                    first = false;
                    joined.push_dom_string(&strip_whitespace(&DomString::from_code_units(&token)));
                    token.clear();
                } else {
                    token.push(unit);
                }
            }
            joined
        }
        InputKind::Email => strip_whitespace(&strip_newlines(value)),
        InputKind::Date => valid_or_empty(is_valid_date(&units())),
        InputKind::Month => valid_or_empty(is_valid_month(&units())),
        InputKind::Week => valid_or_empty(is_valid_week(&units())),
        InputKind::Time => valid_or_empty(is_valid_time(&units())),
        InputKind::DateTimeLocal => normalized_local_date_time(&units()).unwrap_or_default(),
        // Wie in den Browsern auch leer, wenn die Zahl über `f64` hinaus
        // geht („2e308“).
        InputKind::Number => valid_or_empty(is_valid_float(value) && parse_float(value).is_some()),
        InputKind::Range => sanitize_range(value, attributes),
        InputKind::Color => hex_color(&units()).unwrap_or_else(|| DomString::from("#000000")),
        _ => value.clone(),
    }
}

impl State {
    /// Der Zustand eines neuen `input`: Wert aus dem Attribut `value`,
    /// bereinigt („when an input element is first created“).
    /// Die Codeeinheiten der Werte, die ein Formularelement neben seinen
    /// Attributen hält (Wert eines `input`, *raw value* eines `textarea`,
    /// *default value override* eines `output`); sie zählen wie Text mit.
    pub(crate) fn value_units(&self) -> usize {
        match self {
            State::Input { value, .. } => value.len(),
            State::TextArea { raw, .. } => raw.as_ref().map_or(0, DomString::len),
            State::Output { default_override } => {
                default_override.as_ref().map_or(0, DomString::len)
            }
            _ => 0,
        }
    }

    pub(crate) fn new_input(attributes: &[Attribute]) -> State {
        let kind = InputKind::from_attribute(attribute(attributes, "type"));
        let value = attribute(attributes, "value").cloned().unwrap_or_default();
        State::Input {
            checked: attribute(attributes, "checked").is_some(),
            dirty: false,
            indeterminate: false,
            kind,
            value: sanitize(kind, &value, attributes),
            value_dirty: false,
            selection: Selection::default(),
        }
    }
}

impl Document {
    // input

    /// Der Zustand des Attributs `type` eines `input`.
    pub fn input_kind(&self, input: NodeId) -> Option<InputKind> {
        match self.state(input)? {
            State::Input { kind, .. } => Some(*kind),
            _ => None,
        }
    }

    /// Der Wert eines `input` im Modus *value* (*value*); für die anderen
    /// Modi und andere Elemente `None`.
    pub fn input_value(&self, input: NodeId) -> Option<&DomString> {
        match self.state(input)? {
            State::Input { kind, value, .. } if kind.value_mode() == ValueMode::Value => {
                Some(value)
            }
            _ => None,
        }
    }

    /// Setzt den Wert eines `input` im Modus *value* wie der Setter von
    /// `value`: *dirty value flag*, Bereinigung und, wenn sich der Wert
    /// ändert, die Einfügemarke ans Ende ohne Auswahl und Richtung.
    pub fn set_input_value(&mut self, input: NodeId, new: DomString) {
        let Some(element) = self.element(input) else {
            return;
        };
        let Some(State::Input { kind, value, .. }) = self.state(input) else {
            return;
        };
        if kind.value_mode() != ValueMode::Value {
            return;
        }
        let sanitized = sanitize(*kind, &new, &element.attributes);
        let changed = *value != sanitized;
        let length = sanitized.len();
        if let Some(State::Input {
            value,
            value_dirty,
            selection,
            ..
        }) = self.state_mut(input)
        {
            *value = sanitized;
            *value_dirty = true;
            if changed {
                *selection = Selection {
                    start: length,
                    end: length,
                    direction: SelectionDirection::None,
                };
            }
        }
    }

    /// Bereinigt den Wert eines `input` neu, wie nach einer Änderung von
    /// `multiple`, `min`, `max` oder `step`, und klemmt die Auswahl an sein
    /// Ende.
    fn sanitize_input(&mut self, input: NodeId) {
        let Some(element) = self.element(input) else {
            return;
        };
        let Some(State::Input { kind, value, .. }) = self.state(input) else {
            return;
        };
        let sanitized = sanitize(*kind, value, &element.attributes);
        if let Some(State::Input { value, .. }) = self.state_mut(input) {
            *value = sanitized;
        }
        self.clamp_selection(input);
    }

    /// Die *attribute change steps* eines `input` für `value`, `type`,
    /// `multiple`, `min`, `max` und `step`; `checked` steht in `html.rs`.
    pub(crate) fn input_attribute_changed(&mut self, input: NodeId, local_name: &str) {
        match local_name {
            "value" => {
                let attribute = self
                    .element(input)
                    .and_then(|element| element.attribute("value"))
                    .cloned()
                    .unwrap_or_default();
                if let Some(State::Input {
                    value,
                    value_dirty: false,
                    ..
                }) = self.state_mut(input)
                {
                    *value = attribute;
                    self.sanitize_input(input);
                }
            }
            "type" => self.update_input_type(input),
            "multiple" | "min" | "max" | "step" => {
                if matches!(
                    self.input_kind(input),
                    Some(InputKind::Email | InputKind::Range)
                ) {
                    self.sanitize_input(input);
                }
            }
            _ => {}
        }
    }

    /// *update an input element's type*, wenn sich der Zustand von `type`
    /// ändert.
    fn update_input_type(&mut self, input: NodeId) {
        let Some(element) = self.element(input) else {
            return;
        };
        let new_kind = InputKind::from_attribute(element.attribute("type"));
        let default_value = element.attribute("value").cloned();
        let Some(State::Input { kind, value, .. }) = self.state(input) else {
            return;
        };
        let old_kind = *kind;
        if old_kind == new_kind {
            return;
        }
        let old_mode = old_kind.value_mode();
        let new_mode = new_kind.value_mode();
        let value = value.clone();
        if old_mode == ValueMode::Value
            && !value.is_empty()
            && matches!(new_mode, ValueMode::Default | ValueMode::DefaultOn)
        {
            self.set_value_attribute(input, value);
        } else if old_mode != ValueMode::Value && new_mode == ValueMode::Value {
            if let Some(State::Input {
                value, value_dirty, ..
            }) = self.state_mut(input)
            {
                *value = default_value.unwrap_or_default();
                *value_dirty = false;
            }
        } else if new_mode == ValueMode::Value
            && let Some(State::Input {
                value,
                value_dirty: false,
                ..
            }) = self.state_mut(input)
        {
            // Ohne *dirty value flag* folgt der Wert wie in den Browsern
            // wieder dem Attribut, bevor der neue Zustand ihn bereinigt;
            // sonst bliebe etwa das `#000000` aus *Color* in *Text* stehen.
            *value = default_value.unwrap_or_default();
        } else if old_mode != ValueMode::Filename
            && new_mode == ValueMode::Filename
            && let Some(State::Input { value, .. }) = self.state_mut(input)
        {
            *value = DomString::new();
        }
        if let Some(State::Input { kind, .. }) = self.state_mut(input) {
            *kind = new_kind;
        }
        self.sanitize_input(input);
        if !old_kind.has_selection()
            && new_kind.has_selection()
            && let Some(State::Input { selection, .. }) = self.state_mut(input)
        {
            *selection = Selection::default();
        }
        self.settle_radio_group(input);
    }

    /// Setzt das Attribut `value` (*set an attribute value*); seine
    /// Schritte folgen wie bei jedem anderen Setzen.
    fn set_value_attribute(&mut self, element: NodeId, value: DomString) {
        let index = self.attributes(element).iter().position(|attribute| {
            attribute.namespace.is_none() && attribute.local_name == *"value"
        });
        match index {
            Some(index) => {
                self.change_attribute(element, index, value);
            }
            None => {
                self.append_new_attribute(element, Attribute::new(DomString::from("value"), value))
            }
        }
    }

    // textarea

    /// Der *raw value* eines `textarea`.
    pub fn textarea_raw_value(&self, textarea: NodeId) -> Option<DomString> {
        match self.state(textarea)? {
            State::TextArea { raw: Some(raw), .. } => Some(raw.clone()),
            State::TextArea { raw: None, .. } => Some(self.child_text_content(textarea)),
            _ => None,
        }
    }

    /// Der *API value* eines `textarea`: der *raw value* mit CR LF und CR
    /// als LF (*normalize newlines*).
    pub fn textarea_api_value(&self, textarea: NodeId) -> Option<DomString> {
        self.textarea_raw_value(textarea)
            .map(|raw| normalize_newlines(&raw))
    }

    /// Der Setter von `value` an einem `textarea`.
    pub fn set_textarea_value(&mut self, textarea: NodeId, new: DomString) {
        let Some(old) = self.textarea_api_value(textarea) else {
            return;
        };
        let changed = old != normalize_newlines(&new);
        let length = normalize_newlines(&new).len();
        if let Some(State::TextArea {
            raw,
            dirty,
            selection,
        }) = self.state_mut(textarea)
        {
            *raw = Some(new);
            *dirty = true;
            if changed {
                *selection = Selection {
                    start: length,
                    end: length,
                    direction: SelectionDirection::None,
                };
            }
        }
    }

    /// Die *children changed steps* eines `textarea`: Ohne *dirty value
    /// flag* ist der *raw value* wieder der Text der Kinder. Eine Auswahl
    /// hinter dessen Ende rückt an das Ende; dafür geht es nur durch die
    /// Kinder, wenn die Auswahl nicht am Anfang steht (die Bindings
    /// bezahlen das mit der Änderung).
    pub(crate) fn textarea_children_changed(&mut self, textarea: NodeId) {
        let Some(State::TextArea {
            raw,
            dirty: false,
            selection,
        }) = self.state_mut(textarea)
        else {
            return;
        };
        *raw = None;
        if selection.start == 0 && selection.end == 0 {
            return;
        }
        self.visit(self.children(textarea).count());
        self.clamp_selection(textarea);
    }

    // output

    /// Der *default value override* eines `output`.
    pub fn output_default_override(&self, output: NodeId) -> Option<&DomString> {
        match self.state(output)? {
            State::Output { default_override } => default_override.as_ref(),
            _ => None,
        }
    }

    pub fn set_output_default_override(&mut self, output: NodeId, value: Option<DomString>) {
        if let Some(State::Output { default_override }) = self.state_mut(output) {
            *default_override = value;
        }
    }

    // Zurücksetzen

    /// Der *reset algorithm* eines `input`, `textarea` oder `select`. Das
    /// `output` braucht *string replace all*, das macht der Aufrufer mit
    /// seinen Kosten; hier vergisst es nur den *default value override*.
    /// Ein Radio mit dem Attribut `checked` geht danach durch seinen Baum
    /// (die Regel der Radiogruppe); auch das bezahlt der Aufrufer.
    pub fn reset_control(&mut self, element: NodeId) {
        match self.html_name(element) {
            Some("input") => {
                let Some(data) = self.element(element) else {
                    return;
                };
                let default = data.attribute("value").cloned().unwrap_or_default();
                let checked_attribute = data.attribute("checked").is_some();
                if let Some(State::Input {
                    checked,
                    dirty,
                    value,
                    value_dirty,
                    ..
                }) = self.state_mut(element)
                {
                    *checked = checked_attribute;
                    *dirty = false;
                    *value = default;
                    *value_dirty = false;
                }
                self.sanitize_input(element);
                self.settle_radio_group(element);
            }
            Some("textarea") => {
                if let Some(State::TextArea { raw, dirty, .. }) = self.state_mut(element) {
                    *raw = None;
                    *dirty = false;
                }
                self.clamp_selection(element);
            }
            Some("select") => self.reset_select(element),
            Some("output") => self.set_output_default_override(element, None),
            _ => {}
        }
    }

    // Auswahl im Text

    /// Die Länge des Werts, in dem die Auswahl liegt (*relevant value*).
    fn relevant_length(&self, element: NodeId) -> Option<usize> {
        match self.state(element)? {
            State::Input { kind, value, .. } if kind.has_selection() => Some(value.len()),
            State::TextArea { .. } => self.textarea_api_value(element).map(|value| value.len()),
            _ => None,
        }
    }

    /// Ob `select()` an `element` etwas tut.
    pub fn has_selectable_text(&self, element: NodeId) -> bool {
        match self.state(element) {
            Some(State::Input { kind, .. }) => kind.has_selectable_text(),
            Some(State::TextArea { .. }) => true,
            _ => false,
        }
    }

    /// Die Auswahl eines `textarea` oder eines `input`, für das sie gilt,
    /// an das Ende des Werts geklemmt.
    pub fn selection(&self, element: NodeId) -> Option<Selection> {
        let length = self.relevant_length(element)?;
        let selection = match self.state(element)? {
            State::Input { selection, .. } | State::TextArea { selection, .. } => *selection,
            _ => return None,
        };
        Some(Selection {
            start: selection.start.min(length),
            end: selection.end.min(length),
            direction: selection.direction,
        })
    }

    /// Klemmt die gespeicherte Auswahl an das Ende des *relevant value*,
    /// wie es HTML verlangt, wann immer er sich ändert („If the start of
    /// the selection is now past the end of the relevant value, set it to
    /// the end“). Ohne das käme eine alte Auswahl zurück, sobald der Wert
    /// wieder länger wird.
    fn clamp_selection(&mut self, element: NodeId) {
        let Some(clamped) = self.selection(element) else {
            return;
        };
        if let Some(State::Input { selection, .. } | State::TextArea { selection, .. }) =
            self.state_mut(element)
        {
            *selection = clamped;
        }
    }

    /// *set the selection range*: `None` als Ende heißt unendlich. Gibt
    /// zurück, ob sich die Auswahl geändert hat; dann feuert der Aufrufer
    /// `select`.
    pub fn set_selection_range(
        &mut self,
        element: NodeId,
        start: usize,
        end: Option<usize>,
        direction: SelectionDirection,
    ) -> bool {
        let Some(length) = self.relevant_length(element) else {
            return false;
        };
        let Some(old) = self.selection(element) else {
            return false;
        };
        let end = end.unwrap_or(length).min(length);
        let start = start.min(length).min(end);
        let new = Selection {
            start,
            end,
            direction,
        };
        if let Some(State::Input { selection, .. } | State::TextArea { selection, .. }) =
            self.state_mut(element)
        {
            *selection = new;
        }
        old != new
    }

    /// `setRangeText(replacement, start, end, selectMode)`; ohne `range`
    /// gilt die Auswahl. Gibt zurück, ob sich die Auswahl geändert hat.
    pub fn set_range_text(
        &mut self,
        element: NodeId,
        replacement: &DomString,
        range: Option<(usize, usize)>,
        mode: SelectMode,
    ) -> Result<bool, RangeTextError> {
        let Some(current) = self.selection(element) else {
            return Err(RangeTextError::InvalidState);
        };
        let value = match self.state(element) {
            Some(State::Input { value, .. }) => value.clone(),
            _ => self.textarea_api_value(element).unwrap_or_default(),
        };
        let length = value.len();
        let (start, end) = range.unwrap_or((current.start, current.end));
        if start > end {
            return Err(RangeTextError::IndexSize);
        }
        let start = start.min(length);
        let end = end.min(length);
        let units: Vec<u16> = value.code_units().collect();
        let mut new: Vec<u16> = units.get(..start).unwrap_or(&[]).to_vec();
        new.extend(replacement.code_units());
        new.extend_from_slice(units.get(end..).unwrap_or(&[]));
        let new_length = replacement.len();
        let new_end = start.saturating_add(new_length);
        let (mut selection_start, mut selection_end) = (current.start, current.end);
        match mode {
            SelectMode::Select => (selection_start, selection_end) = (start, new_end),
            SelectMode::Start => (selection_start, selection_end) = (start, start),
            SelectMode::End => (selection_start, selection_end) = (new_end, new_end),
            SelectMode::Preserve => {
                let old_length = end.saturating_sub(start);
                let shift = |position: usize, inside: usize| {
                    if position > end {
                        position
                            .saturating_sub(old_length)
                            .saturating_add(new_length)
                    } else if position > start {
                        inside
                    } else {
                        position
                    }
                };
                selection_start = shift(selection_start, start);
                selection_end = shift(selection_end, new_end);
            }
        }
        let new = DomString::from_code_units(&new);
        match self.state_mut(element) {
            Some(State::Input {
                value, value_dirty, ..
            }) => {
                *value = new;
                *value_dirty = true;
            }
            Some(State::TextArea { raw, dirty, .. }) => {
                *raw = Some(new);
                *dirty = true;
            }
            _ => {}
        }
        Ok(self.set_selection_range(
            element,
            selection_start,
            Some(selection_end),
            current.direction,
        ))
    }
}

/// *normalize newlines*: CR LF und CR werden LF.
pub fn normalize_newlines(value: &DomString) -> DomString {
    let mut units = Vec::with_capacity(value.len());
    let mut previous_cr = false;
    for unit in value.code_units() {
        if unit == 0x0D {
            units.push(0x0A);
            previous_cr = true;
            continue;
        }
        if !(unit == 0x0A && previous_cr) {
            units.push(unit);
        }
        previous_cr = false;
    }
    DomString::from_code_units(&units)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Namespace;

    fn string(text: &str) -> DomString {
        DomString::from(text)
    }

    fn sanitized(kind: InputKind, value: &str, attributes: &[(&str, &str)]) -> String {
        let attributes: Vec<Attribute> = attributes
            .iter()
            .map(|&(name, value)| Attribute::new(string(name), string(value)))
            .collect();
        sanitize(kind, &string(value), &attributes).to_string_lossy()
    }

    fn number_text(kind: InputKind, number: f64) -> Option<String> {
        number_to_string(kind, number).map(|text| text.to_string_lossy())
    }

    #[test]
    fn numbers_become_text_by_state() {
        use InputKind::{Date, DateTimeLocal, Month, Number, Range, Text, Time, Week};
        for (kind, number, text) in [
            (Date, 0.0, Some("1970-01-01")),
            (Date, -1.0, Some("1969-12-31")),
            (Date, 951_782_400_000.0, Some("2000-02-29")),
            // Der erste und der letzte Tag mit Text: das Jahr 1 und das
            // Ende der Zeiten eines Date-Objekts.
            (Date, -62_135_596_800_000.0, Some("0001-01-01")),
            (Date, -62_135_596_800_001.0, None),
            (Date, 8.64e15, Some("275760-09-13")),
            (Date, 8.64e15 + 1.0, None),
            (Month, 0.0, Some("1970-01")),
            (Month, -1.5, Some("1969-11")),
            (Month, 12.0 * 2026.0, Some("3996-01")),
            (Month, -12.0 * 1970.0, None),
            (Month, 3_285_488.0, Some("275760-09")),
            (Month, 3_285_489.0, None),
            (Week, 0.0, Some("1970-W01")),
            (Week, -4.0 * 86_400_000.0, Some("1969-W52")),
            // Der 31. Dezember 2026 liegt in Woche 53, der 1. Januar 2027
            // noch in derselben.
            (Week, 1_798_675_200_000.0, Some("2026-W53")),
            (Week, 1_798_761_600_000.0, Some("2026-W53")),
            (Week, 1_799_020_800_000.0, Some("2027-W01")),
            (Time, 0.0, Some("00:00")),
            (Time, 1000.0, Some("00:00:01")),
            (Time, 1_234.5, Some("00:00:01.234")),
            (Time, 45_296_780.0, Some("12:34:56.78")),
            (Time, -3_600_000.0, Some("23:00")),
            (Time, 2.734_333_707_189_448e26, Some("10:54:10.944")),
            (DateTimeLocal, 0.0, Some("1970-01-01T00:00")),
            (DateTimeLocal, 90_061_001.0, Some("1970-01-02T01:01:01.001")),
            (DateTimeLocal, 1e20, None),
            (Number, 0.1 + 0.2, Some("0.30000000000000004")),
            (Number, 1e21, Some("1e+21")),
            (Range, -0.0, Some("0")),
            (Number, f64::NAN, None),
            (Date, f64::INFINITY, None),
            (Text, 1.0, None),
        ] {
            assert_eq!(
                number_text(kind, number).as_deref(),
                text,
                "{kind:?} {number}"
            );
        }
    }

    #[test]
    fn dates_convert_both_ways() {
        use InputKind::{Date, DateTimeLocal, Month, Number, Time, Week};
        assert_eq!(
            string_to_date(Date, &string("2000-02-29")),
            Some(951_782_400_000.0)
        );
        assert_eq!(
            string_to_date(Month, &string("1970-03")),
            Some(5_097_600_000.0)
        );
        assert_eq!(
            string_to_date(Week, &string("1970-W02")),
            Some(345_600_000.0)
        );
        assert_eq!(
            string_to_date(Time, &string("01:02:03.5")),
            Some(3_723_500.0)
        );
        assert_eq!(string_to_date(Month, &string("1970-03-01")), None);
        assert_eq!(string_to_date(Date, &string("275760-09-14")), None);
        assert_eq!(
            string_to_date(DateTimeLocal, &string("1970-01-01T00:00")),
            None
        );
        assert_eq!(string_to_date(Number, &string("1")), None);
        let text = |kind, time| date_to_string(kind, time).map(|text| text.to_string_lossy());
        assert_eq!(text(Date, 951_782_400_000.0).as_deref(), Some("2000-02-29"));
        assert_eq!(
            text(Month, 5_097_600_000.0 - 1.0).as_deref(),
            Some("1970-02")
        );
        assert_eq!(text(Week, 1_797_379_200_000.0).as_deref(), Some("2026-W51"));
        // Nur die Uhrzeit des Tages zählt, auch vor 1970.
        assert_eq!(text(Time, -1.0).as_deref(), Some("23:59:59.999"));
        assert_eq!(text(Time, f64::NAN), None);
        assert_eq!(text(DateTimeLocal, 0.0), None);
    }

    #[test]
    fn floats_parse_and_print_like_html() {
        for (text, valid) in [
            ("1", true),
            ("-1.5", true),
            (".5", true),
            ("5.", false),
            ("+1", false),
            ("1e5", true),
            ("1E-5", true),
            ("1e", false),
            (" 1", false),
            ("", false),
        ] {
            assert_eq!(is_valid_float(&string(text)), valid, "{text}");
        }
        assert_eq!(parse_float(&string("  +12.5xyz")), Some(12.5));
        assert_eq!(parse_float(&string("-.5")), Some(-0.5));
        assert_eq!(parse_float(&string("-0")), Some(0.0));
        assert_eq!(parse_float(&string("1e400")), None);
        assert_eq!(parse_float(&string("abc")), None);
        for (value, text) in [
            (60.0, "60"),
            (0.5, "0.5"),
            (-2.25, "-2.25"),
            (1e21, "1e+21"),
            (1e-7, "1e-7"),
            (123_456_789.0, "123456789"),
            (0.000_001, "0.000001"),
            (1.5e-10, "1.5e-10"),
        ] {
            assert_eq!(float_to_string(value), text);
        }
    }

    #[test]
    fn values_are_sanitized_per_type() {
        assert_eq!(
            sanitized(InputKind::Text, "  foo\rbar\n  ", &[]),
            "  foobar  "
        );
        assert_eq!(sanitized(InputKind::Url, "  foo\rbar  ", &[]), "foobar");
        assert_eq!(
            sanitized(InputKind::Email, " a@b , c@d ", &[("multiple", "")]),
            "a@b,c@d"
        );
        assert_eq!(sanitized(InputKind::Number, "1e3", &[]), "1e3");
        assert_eq!(sanitized(InputKind::Number, "1x", &[]), "");
        assert_eq!(sanitized(InputKind::Number, "2e308", &[]), "");
        assert_eq!(sanitized(InputKind::Range, "", &[]), "50");
        assert_eq!(
            sanitized(
                InputKind::Range,
                "50",
                &[("min", "0"), ("max", "100"), ("step", "20")]
            ),
            "60"
        );
        assert_eq!(
            sanitized(InputKind::Range, "0.25", &[("step", "0.1")]),
            "0.3"
        );
        assert_eq!(sanitized(InputKind::Range, "500", &[]), "100");
        assert_eq!(
            sanitized(InputKind::Range, "5", &[("min", "10"), ("max", "0")]),
            "10"
        );
        assert_eq!(sanitized(InputKind::Color, "#ABCDEF", &[]), "#abcdef");
        assert_eq!(sanitized(InputKind::Color, "#abc", &[]), "#aabbcc");
        assert_eq!(sanitized(InputKind::Color, "red", &[]), "#000000");
        assert_eq!(sanitized(InputKind::Date, "2024-02-29", &[]), "2024-02-29");
        assert_eq!(sanitized(InputKind::Date, "2023-02-29", &[]), "");
        assert_eq!(sanitized(InputKind::Month, "2024-13", &[]), "");
        assert_eq!(sanitized(InputKind::Month, "12345-01", &[]), "12345-01");
        assert_eq!(sanitized(InputKind::Week, "2020-W53", &[]), "2020-W53");
        assert_eq!(sanitized(InputKind::Week, "2021-W53", &[]), "");
        assert_eq!(
            sanitized(InputKind::Time, "23:59:59.999", &[]),
            "23:59:59.999"
        );
        assert_eq!(sanitized(InputKind::Time, "24:00", &[]), "");
        assert_eq!(
            sanitized(InputKind::DateTimeLocal, "2000-01-01 10:00:00.500", &[]),
            "2000-01-01T10:00:00.5"
        );
        assert_eq!(
            sanitized(InputKind::DateTimeLocal, "2000-01-01T10:00:00", &[]),
            "2000-01-01T10:00"
        );
    }

    #[test]
    fn type_changes_keep_or_restore_the_value() {
        let mut document = Document::new();
        let attributes = vec![Attribute::new(string("type"), string("color"))];
        let input = document.create_element(Some(Namespace::Html), string("input"), attributes);
        let set_type = |document: &mut Document, value: &str| {
            document.change_attribute(input, 0, string(value));
        };
        let value = |document: &Document| {
            document
                .input_value(input)
                .map(DomString::to_string_lossy)
                .unwrap_or_default()
        };
        assert_eq!(value(&document), "#000000");
        // Ohne *dirty value flag* folgt der Wert wieder dem Attribut.
        set_type(&mut document, "text");
        assert_eq!(value(&document), "");
        set_type(&mut document, "color");
        document.set_input_value(input, string("#FFFFFF"));
        set_type(&mut document, "text");
        assert_eq!(value(&document), "#ffffff");
        // Aus dem Modus *default* heraus gilt wieder das Attribut, nicht
        // mehr dirty.
        set_type(&mut document, "hidden");
        assert_eq!(
            document
                .element(input)
                .and_then(|element| element.attribute("value"))
                .map(DomString::to_string_lossy),
            Some("#ffffff".into())
        );
        set_type(&mut document, "text");
        assert_eq!(value(&document), "#ffffff");
    }

    #[test]
    fn a_shorter_value_clamps_the_stored_selection() {
        let mut document = Document::new();
        let attributes = vec![Attribute::new(string("value"), string("abcdef"))];
        let input = document.create_element(Some(Namespace::Html), string("input"), attributes);
        let selection = |document: &Document, element: NodeId| {
            document
                .selection(element)
                .map(|selection| (selection.start, selection.end))
        };
        document.set_selection_range(input, 5, Some(6), SelectionDirection::None);
        // Ein kürzerer Wert aus dem Attribut klemmt die Auswahl, und sie
        // bleibt so, wenn der Wert wieder länger wird.
        document.change_attribute(input, 0, string("x"));
        assert_eq!(selection(&document, input), Some((1, 1)));
        document.change_attribute(input, 0, string("abcdef"));
        assert_eq!(selection(&document, input), Some((1, 1)));
        // Ebenso beim Zurücksetzen eines `textarea` auf seine Kinder.
        let textarea = document.create_element(Some(Namespace::Html), string("textarea"), vec![]);
        let text = document.create_text(string("ab"));
        document.append(textarea, text).expect("einfügen");
        document.set_textarea_value(textarea, string("abcdef"));
        document.set_selection_range(textarea, 4, Some(6), SelectionDirection::None);
        document.reset_control(textarea);
        assert_eq!(selection(&document, textarea), Some((2, 2)));
        let more = document.create_text(string("cdef"));
        document.append(textarea, more).expect("einfügen");
        assert_eq!(selection(&document, textarea), Some((2, 2)));
    }

    #[test]
    fn strings_convert_to_numbers_per_type() {
        let number = |kind, value: &str| string_to_number(kind, &string(value));
        assert_eq!(number(InputKind::Date, "1970-01-02"), Some(86_400_000.0));
        assert_eq!(number(InputKind::Date, "1969-12-31"), Some(-86_400_000.0));
        assert_eq!(
            number(InputKind::Date, "2000-03-01"),
            Some(951_868_800_000.0)
        );
        assert_eq!(number(InputKind::Date, "2000-02-30"), None);
        assert_eq!(number(InputKind::Date, "2000-01-01 "), None);
        assert_eq!(number(InputKind::Month, "1970-01"), Some(0.0));
        assert_eq!(number(InputKind::Month, "1969-12"), Some(-1.0));
        assert_eq!(number(InputKind::Month, "2000-03"), Some(362.0));
        // Woche 1 von 1970 beginnt am Montag, dem 29. Dezember 1969.
        assert_eq!(number(InputKind::Week, "1970-W01"), Some(-259_200_000.0));
        assert_eq!(
            number(InputKind::Week, "2021-W01"),
            Some(1_609_718_400_000.0)
        );
        assert_eq!(number(InputKind::Week, "2021-W53"), None);
        assert_eq!(number(InputKind::Time, "00:00"), Some(0.0));
        assert_eq!(number(InputKind::Time, "12:34:56.7"), Some(45_296_700.0));
        assert_eq!(number(InputKind::Time, "12:34:56.007"), Some(45_296_007.0));
        assert_eq!(number(InputKind::Time, "24:00"), None);
        assert_eq!(
            number(InputKind::DateTimeLocal, "1970-01-02 00:00:01"),
            Some(86_401_000.0)
        );
        assert_eq!(number(InputKind::DateTimeLocal, "1970-01-02T"), None);
        assert_eq!(number(InputKind::Number, " 1.5e1x"), Some(15.0));
        assert_eq!(number(InputKind::Text, "1"), None);
    }

    #[test]
    fn newlines_normalize() {
        assert_eq!(
            normalize_newlines(&string("a\r\nb\rc\nd")).to_string_lossy(),
            "a\nb\nc\nd"
        );
    }
}
