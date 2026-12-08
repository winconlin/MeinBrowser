//! Parser für XML, XHTML und SVG.
//!
//! Siehe `docs/architektur.md`, Abschnitt 4.4. Grundlage sind XML 1.0
//! (Fifth Edition, REC-xml-20081126), Namespaces in XML 1.0 (Third Edition,
//! REC-xml-names-20091208) und der Abschnitt „Parsing XML documents“ im HTML
//! Standard. Der Parser prüft nicht auf Gültigkeit und liest keine externen
//! Entitäten (Abschnitt 5.1); für XHTML kennt er die Entitäten des HTML
//! Standard. Beim ersten fatalen Fehler hört er auf. Was er bis dahin
//! gelesen hat, steht im Dokument; was ein Browser dann zeigt, lässt der
//! HTML Standard offen.
//!
//! Skripte führt der Parser nicht aus (*XML scripting support disabled*).

#![forbid(unsafe_code)]

mod chars;
mod encoding;
mod namespaces;
mod parser;
mod serialize;

#[cfg(test)]
mod conformance;
#[cfg(test)]
mod tests;

use mb_dom::{ContentType, Document, NodeId};
use mb_encoding::Encoding;

pub use serialize::{SerializeError, serialize, serialize_children};

/// Ob `name` die Produktion `Name` aus XML 1.0 (Abschnitt 2.3) erfüllt,
/// etwa für das Ziel einer Verarbeitungsanweisung, die ein Skript anlegt
/// (DOM, `createProcessingInstruction`). Ein einzelnes Surrogat ist kein
/// Zeichen und passt nie.
pub fn is_name(name: &[u16]) -> bool {
    let mut characters = char::decode_utf16(name.iter().copied());
    match characters.next() {
        Some(Ok(first)) if chars::is_name_start_char(first) => {
            characters.all(|character| character.is_ok_and(chars::is_name_char))
        }
        _ => false,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// Namensräume auflösen und ihre Bedingungen prüfen. Ohne heißen
    /// Elemente und Attribute so, wie sie dastehen, und haben keinen
    /// Namensraum. Browser lesen immer mit Namensräumen.
    pub namespaces: bool,
}

impl Default for Options {
    fn default() -> Options {
        Options { namespaces: true }
    }
}

/// Ein fataler Fehler mit seiner Stelle im Dokument, gezählt ab 1 in
/// Zeichen nach dem Vereinheitlichen der Zeilenenden. Liegt der Fehler im
/// Ersetzungstext einer Entität, ist die Stelle die nach dem Verweis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct XmlError {
    pub line: usize,
    pub column: usize,
    pub message: &'static str,
}

impl std::fmt::Display for XmlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Zeile {}, Spalte {}: {}",
            self.line, self.column, self.message
        )
    }
}

impl std::error::Error for XmlError {}

/// Das Ergebnis von [`parse`].
pub struct Parsed {
    /// Ein XML-Dokument (DOM: *type* „xml“).
    pub document: Document,
    /// Die Zeichenkodierung; keine, wenn sich der Text nicht dekodieren ließ.
    pub encoding: Option<Encoding>,
    pub error: Option<XmlError>,
}

/// Liest ein Dokument aus Bytes.
pub fn parse(bytes: &[u8], options: &Options) -> Parsed {
    let mut document = Document::new();
    let root = document.root();
    document.set_html_document(root, false);
    document.set_content_type(root, ContentType::ApplicationXml);
    match encoding::decode(bytes) {
        Ok((text, encoding)) => {
            let (document, error, _) = parser::run(document, root, &text, options.namespaces);
            Parsed {
                document,
                encoding: Some(encoding),
                error,
            }
        }
        Err(message) => Parsed {
            document,
            encoding: None,
            error: Some(XmlError {
                line: 1,
                column: 1,
                message,
            }),
        },
    }
}

/// Das Ergebnis von [`parse_into`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParsedInto {
    /// Der erste fatale Fehler; bis dahin steht der Baum im Dokument.
    pub error: Option<XmlError>,
    /// Wie viele Zeichen Entitäten eingesetzt haben; so kann der Aufrufer
    /// die Arbeit bezahlen, die über die Länge des Textes hinausging.
    pub expanded: usize,
}

/// Liest den schon dekodierten Text `text` in den leeren Dokumentknoten
/// `document_node` des Speichers `document`, etwa für den `DOMParser`.
pub fn parse_into(
    document: &mut Document,
    document_node: NodeId,
    text: &str,
    options: &Options,
) -> ParsedInto {
    let store = std::mem::take(document);
    let (store, error, expanded) = parser::run(store, document_node, text, options.namespaces);
    *document = store;
    ParsedInto { error, expanded }
}
