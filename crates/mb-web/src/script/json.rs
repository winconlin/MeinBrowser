//! JSON-Text als Wert nach Infra (*parse a JSON string to an Infra value*),
//! für Importmaps: wie `JSON.parse`, aber ohne den Heap von `mb-js`.
//!
//! Objekte behalten die Reihenfolge ihrer Schlüssel; kommt ein Schlüssel
//! zweimal vor, gilt der letzte Wert an der Stelle des ersten, wie bei
//! `JSON.parse`. Ein einzelnes Surrogat aus `\u` wird zu U+FFFD, weil die
//! Werte hier nur als URL und Bezeichner dienen, die ohnehin Unicode-Skalare
//! sind. Der Parser arbeitet mit einem eigenen Stapel statt mit Rekursion
//! und bricht ab [`MAX_DEPTH`] verschachtelten Werten ab.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

/// So tief dürfen Arrays und Objekte verschachtelt sein. Festgelegt von
/// diesem Browser.
pub(crate) const MAX_DEPTH: usize = 1000;

/// Ein JSON-Wert.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Json {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<Json>),
    /// Die Einträge in der Reihenfolge, in der die Schlüssel zuerst kamen.
    Object(Vec<(String, Json)>),
}

impl Json {
    /// Die Einträge, wenn der Wert ein Objekt ist (*is a map*).
    pub(crate) fn as_object(&self) -> Option<&[(String, Json)]> {
        match self {
            Json::Object(entries) => Some(entries),
            _ => None,
        }
    }

    /// Der Text, wenn der Wert eine Zeichenkette ist.
    pub(crate) fn as_str(&self) -> Option<&str> {
        match self {
            Json::String(text) => Some(text),
            _ => None,
        }
    }

    /// Der Wert unter `key`, wenn der Wert ein Objekt ist.
    pub(crate) fn get(&self, key: &str) -> Option<&Json> {
        self.as_object()?
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value)
    }
}

/// Ein Objekt im Aufbau: die Einträge, wo jeder Schlüssel steht, und der
/// Schlüssel für den nächsten Wert.
struct ObjectFrame {
    entries: Vec<(String, Json)>,
    index: BTreeMap<String, usize>,
    key: String,
}

impl ObjectFrame {
    fn insert(&mut self, value: Json) {
        let key = std::mem::take(&mut self.key);
        if let Some(entry) = self
            .index
            .get(&key)
            .and_then(|&position| self.entries.get_mut(position))
        {
            entry.1 = value;
        } else {
            self.index.insert(key.clone(), self.entries.len());
            self.entries.push((key, value));
        }
    }
}

enum Frame {
    Array(Vec<Json>),
    Object(ObjectFrame),
}

/// Liest `text` als JSON. Der Fehler nennt die Stelle in Bytes.
pub(crate) fn parse(text: &str) -> Result<Json, String> {
    Parser {
        text,
        bytes: text.as_bytes(),
        at: 0,
    }
    .parse()
}

struct Parser<'a> {
    text: &'a str,
    bytes: &'a [u8],
    at: usize,
}

impl Parser<'_> {
    fn error<T>(&self) -> Result<T, String> {
        Err(format!("kein gültiges JSON bei Byte {}", self.at))
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    fn skip_whitespace(&mut self) {
        while matches!(self.peek(), Some(b'\t' | b'\n' | b'\r' | b' ')) {
            self.at += 1;
        }
    }

    fn expect(&mut self, byte: u8) -> Result<(), String> {
        self.skip_whitespace();
        if self.peek() == Some(byte) {
            self.at += 1;
            Ok(())
        } else {
            self.error()
        }
    }

    fn parse(mut self) -> Result<Json, String> {
        let mut stack: Vec<Frame> = Vec::new();
        loop {
            // Ein Wert, oder der Anfang eines Arrays oder Objekts.
            self.skip_whitespace();
            if matches!(self.peek(), Some(b'[' | b'{')) && stack.len() >= MAX_DEPTH {
                return Err(format!("JSON tiefer als {MAX_DEPTH} bei Byte {}", self.at));
            }
            let mut value = match self.peek() {
                Some(b'[') => {
                    self.at += 1;
                    self.skip_whitespace();
                    if self.peek() == Some(b']') {
                        self.at += 1;
                        Json::Array(Vec::new())
                    } else {
                        stack.push(Frame::Array(Vec::new()));
                        continue;
                    }
                }
                Some(b'{') => {
                    self.at += 1;
                    self.skip_whitespace();
                    if self.peek() == Some(b'}') {
                        self.at += 1;
                        Json::Object(Vec::new())
                    } else {
                        let key = self.key()?;
                        let frame = ObjectFrame {
                            entries: Vec::new(),
                            index: BTreeMap::new(),
                            key,
                        };
                        stack.push(Frame::Object(frame));
                        continue;
                    }
                }
                Some(b'"') => Json::String(self.string()?),
                Some(b't') => self.literal("true", Json::Bool(true))?,
                Some(b'f') => self.literal("false", Json::Bool(false))?,
                Some(b'n') => self.literal("null", Json::Null)?,
                Some(b'-' | b'0'..=b'9') => Json::Number(self.number()?),
                _ => return self.error(),
            };
            // Den Wert einhängen und fertige Arrays und Objekte schließen.
            loop {
                self.skip_whitespace();
                match stack.last_mut() {
                    None => {
                        return if self.at == self.bytes.len() {
                            Ok(value)
                        } else {
                            self.error()
                        };
                    }
                    Some(Frame::Array(items)) => {
                        items.push(value);
                        match self.peek() {
                            Some(b',') => {
                                self.at += 1;
                                break;
                            }
                            Some(b']') => {
                                self.at += 1;
                                let Some(Frame::Array(items)) = stack.pop() else {
                                    return self.error();
                                };
                                value = Json::Array(items);
                            }
                            _ => return self.error(),
                        }
                    }
                    Some(Frame::Object(frame)) => {
                        frame.insert(value);
                        match self.peek() {
                            Some(b',') => {
                                self.at += 1;
                                self.skip_whitespace();
                                let key = self.key()?;
                                if let Some(Frame::Object(frame)) = stack.last_mut() {
                                    frame.key = key;
                                }
                                break;
                            }
                            Some(b'}') => {
                                self.at += 1;
                                let Some(Frame::Object(frame)) = stack.pop() else {
                                    return self.error();
                                };
                                value = Json::Object(frame.entries);
                            }
                            _ => return self.error(),
                        }
                    }
                }
            }
        }
    }

    /// Ein Schlüssel und der Doppelpunkt danach.
    fn key(&mut self) -> Result<String, String> {
        if self.peek() != Some(b'"') {
            return self.error();
        }
        let key = self.string()?;
        self.expect(b':')?;
        Ok(key)
    }

    fn literal(&mut self, word: &str, value: Json) -> Result<Json, String> {
        if self
            .bytes
            .get(self.at..)
            .is_some_and(|rest| rest.starts_with(word.as_bytes()))
        {
            self.at += word.len();
            Ok(value)
        } else {
            self.error()
        }
    }

    fn digits(&mut self) -> usize {
        let start = self.at;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.at += 1;
        }
        self.at - start
    }

    fn number(&mut self) -> Result<f64, String> {
        let start = self.at;
        if self.peek() == Some(b'-') {
            self.at += 1;
        }
        match self.peek() {
            Some(b'0') => self.at += 1,
            Some(b'1'..=b'9') => {
                self.digits();
            }
            _ => return self.error(),
        }
        if self.peek() == Some(b'.') {
            self.at += 1;
            if self.digits() == 0 {
                return self.error();
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.at += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.at += 1;
            }
            if self.digits() == 0 {
                return self.error();
            }
        }
        match self.text.get(start..self.at).map(str::parse::<f64>) {
            Some(Ok(number)) => Ok(number),
            _ => self.error(),
        }
    }

    /// Vier Hexziffern nach `\u`.
    fn hex4(&mut self) -> Result<u16, String> {
        let digits = self
            .text
            .get(self.at..)
            .and_then(|rest| rest.get(..4))
            .filter(|digits| digits.bytes().all(|byte| byte.is_ascii_hexdigit()));
        let Some(unit) = digits.and_then(|digits| u16::from_str_radix(digits, 16).ok()) else {
            return self.error();
        };
        self.at += 4;
        Ok(unit)
    }

    fn string(&mut self) -> Result<String, String> {
        // Das öffnende Anführungszeichen.
        self.at += 1;
        let mut text = String::new();
        loop {
            let start = self.at;
            while matches!(self.peek(), Some(byte) if byte != b'"' && byte != b'\\' && byte >= 0x20)
            {
                self.at += 1;
            }
            // Angehalten wird nur an ASCII, also an einer Zeichengrenze.
            match self.text.get(start..self.at) {
                Some(run) => text.push_str(run),
                None => return self.error(),
            }
            match self.peek() {
                Some(b'"') => {
                    self.at += 1;
                    return Ok(text);
                }
                Some(b'\\') => {
                    self.at += 1;
                    let escape = self.peek();
                    self.at += 1;
                    match escape {
                        Some(b'"') => text.push('"'),
                        Some(b'\\') => text.push('\\'),
                        Some(b'/') => text.push('/'),
                        Some(b'b') => text.push('\u{8}'),
                        Some(b'f') => text.push('\u{C}'),
                        Some(b'n') => text.push('\n'),
                        Some(b'r') => text.push('\r'),
                        Some(b't') => text.push('\t'),
                        Some(b'u') => {
                            let unit = self.hex4()?;
                            let mut units = vec![unit];
                            // Ein hohes Surrogat mit einem tiefen danach.
                            if (0xD800..0xDC00).contains(&unit)
                                && self.bytes.get(self.at..self.at + 2) == Some(b"\\u")
                            {
                                let back = self.at;
                                self.at += 2;
                                let low = self.hex4()?;
                                if (0xDC00..0xE000).contains(&low) {
                                    units.push(low);
                                } else {
                                    self.at = back;
                                }
                            }
                            text.extend(
                                char::decode_utf16(units)
                                    .map(|unit| unit.unwrap_or(char::REPLACEMENT_CHARACTER)),
                            );
                        }
                        _ => {
                            self.at -= 1;
                            return self.error();
                        }
                    }
                }
                _ => return self.error(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Json, MAX_DEPTH, parse};

    fn object(entries: &[(&str, Json)]) -> Json {
        Json::Object(
            entries
                .iter()
                .map(|(key, value)| ((*key).to_owned(), value.clone()))
                .collect(),
        )
    }

    #[test]
    fn values_like_json_parse() {
        assert_eq!(parse(" null "), Ok(Json::Null));
        assert_eq!(parse("true"), Ok(Json::Bool(true)));
        assert_eq!(parse("-0.5e2"), Ok(Json::Number(-50.0)));
        assert_eq!(
            parse("[1, [], {}]").map(|value| value.as_object().is_none()),
            Ok(true)
        );
        assert_eq!(
            parse(r#"{"a": "x\u00e4\ud83d\ude00\ud800y", "b": [false], "a": 2}"#),
            Ok(object(&[
                ("a", Json::Number(2.0)),
                ("b", Json::Array(vec![Json::Bool(false)])),
            ]))
        );
        assert_eq!(
            parse(r#""\ud83d\ude00\ud800y\"""#),
            Ok(Json::String("😀\u{FFFD}y\"".to_owned()))
        );
        assert_eq!(parse(r#""grüße""#), Ok(Json::String("grüße".to_owned())));
    }

    #[test]
    fn invalid_text_is_an_error() {
        for text in [
            "",
            "{",
            "[1,]",
            "{\"a\" 1}",
            "{\"a\":1,}",
            "01",
            "1.",
            "-",
            "1e",
            "tru",
            "'a'",
            "\"a",
            "\"\u{1}\"",
            "\"\\x\"",
            "\"\\u12\"",
            "[1] 2",
            "{1: 2}",
            "NaN",
        ] {
            assert!(parse(text).is_err(), "{text:?}");
        }
    }

    #[test]
    fn nesting_has_a_limit() {
        let deep = |depth: usize| format!("{}{}", "[".repeat(depth), "]".repeat(depth));
        assert!(parse(&deep(MAX_DEPTH)).is_ok());
        assert!(parse(&deep(MAX_DEPTH + 1)).is_err());
        // Ohne Rekursion: Auch sehr tiefe Eingaben enden mit einem Fehler.
        assert!(parse(&"[".repeat(1_000_000)).is_err());
    }
}
