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
//! Skripte führt der Parser nicht aus. Für ein Dokument, das ein
//! Browsing-Kontext lädt, hält [`DocumentParser`] aber nach jedem
//! HTML-`script` an, und der Aufrufer kann es ausführen (*XML scripting
//! support enabled*); [`parse`] und [`parse_into`] lesen ohne Skripte
//! (*XML scripting support disabled*), etwa für den `DOMParser`.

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

/// Warum [`DocumentParser::resume`] zurückkehrt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pause {
    /// Nur mit [`DocumentParser::pause_at_scripts`]: Der Endtag eines
    /// HTML-`script` ist gelesen, oder es stand als `<script/>` da (HTML,
    /// „Parsing XML documents“: *when the element's end tag is subsequently
    /// parsed*). Jetzt bereitet der Aufrufer es vor und führt es aus, dann
    /// setzt er fort.
    Script(NodeId),
    /// Nur mit [`DocumentParser::pause_at_connections`]: Mit dem letzten
    /// Stück Markup kam ein Element in das Dokument, dessen Schritte danach
    /// jetzt laufen ([`Document::has_post_connection`],
    /// [`Document::has_removed_frames`]), etwa ein `iframe`. Der Aufrufer
    /// arbeitet sie ab und setzt fort.
    Connected,
    /// Das Dokument ist zu Ende gelesen, oder ein fataler Fehler kam
    /// ([`DocumentParser::error`]); jetzt kommt beim Aufrufer *the end*.
    Finished,
}

/// Der XML-Parser für ein Dokument, das ein Browsing-Kontext lädt: Er liest
/// in Abschnitten und hält auf Wunsch nach jedem HTML-`script` und nach
/// Elementen mit Schritten nach dem Einfügen an, wie der HTML-Parser in
/// `mb_html::DocumentParser`. Zwischen zwei Abschnitten dürfen Skripte das
/// Dokument verändern; der Parser hängt neue Knoten trotzdem an die
/// Elemente, die er offen hat, auch wenn sie nicht mehr im Dokument stehen.
pub struct DocumentParser {
    /// Ohne Parser ließ sich der Text nicht dekodieren, oder das Dokument
    /// ist zu Ende gelesen.
    parser: Option<Box<parser::Parser>>,
    /// Der Dokumentknoten, in den der Parser baut; ohne Angabe der von
    /// [`Document::root`].
    target: Option<NodeId>,
    encoding: Option<Encoding>,
    error: Option<XmlError>,
}

impl DocumentParser {
    /// Ein Parser für das Dokument in `bytes`. Die Kodierung bestimmt er wie
    /// [`parse`].
    pub fn new(bytes: &[u8], options: &Options) -> DocumentParser {
        match encoding::decode(bytes) {
            Ok((text, encoding)) => {
                let store = Document::new();
                let root = store.root();
                DocumentParser {
                    parser: Some(Box::new(parser::Parser::new(
                        store,
                        root,
                        &text,
                        options.namespaces,
                    ))),
                    target: None,
                    encoding: Some(encoding),
                    error: None,
                }
            }
            Err(message) => DocumentParser {
                parser: None,
                target: None,
                encoding: None,
                error: Some(XmlError {
                    line: 1,
                    column: 1,
                    message,
                }),
            },
        }
    }

    /// Lässt den Parser in den leeren Dokumentknoten `document` statt in
    /// [`Document::root`] bauen, etwa für das Dokument eines Frames. Vor
    /// dem ersten [`DocumentParser::resume`] aufzurufen.
    pub fn build_into(&mut self, document: NodeId) {
        self.target = Some(document);
    }

    /// Von jetzt an hält der Parser nach jedem HTML-`script` an
    /// ([`Pause::Script`]).
    pub fn pause_at_scripts(&mut self) {
        if let Some(parser) = &mut self.parser {
            parser.pause_at_scripts = true;
        }
    }

    /// Von jetzt an hält der Parser nach jedem Stück Markup an, mit dem das
    /// Dokument Schritte nach dem Einfügen oder Entfernen meldet
    /// ([`Pause::Connected`]). Ohne das sammelt das Dokument sie bis zur
    /// nächsten Pause.
    pub fn pause_at_connections(&mut self) {
        if let Some(parser) = &mut self.parser {
            parser.pause_at_connections = true;
        }
    }

    /// Setzt eine Grenze für den Speicher, den die Knoten des Parsers
    /// ungefähr belegen ([`mb_dom::TreeSize::bytes`]); darüber endet das
    /// Lesen mit einem Fehler. Entitäten dürfen dann nur so viel Text
    /// einsetzen, wie in die Grenze passt.
    pub fn limit_bytes(&mut self, bytes: u64) {
        if let Some(parser) = &mut self.parser {
            parser.limit_bytes(bytes);
        }
    }

    /// Liest in `document` weiter bis zur nächsten Pause oder bis zum Ende.
    /// Beim ersten Aufruf ist der Dokumentknoten leer, danach ist `document`
    /// immer derselbe Speicher. Nach [`Pause::Finished`] tut der Parser
    /// nichts mehr.
    pub fn resume(&mut self, document: &mut Document) -> Pause {
        let Some(parser) = &mut self.parser else {
            return Pause::Finished;
        };
        std::mem::swap(&mut parser.document, document);
        parser.document_node = self.target.unwrap_or_else(|| parser.document.root());
        let step = parser.resume();
        std::mem::swap(&mut parser.document, document);
        match step {
            parser::Step::Script(node) => Pause::Script(node),
            parser::Step::Connected => Pause::Connected,
            parser::Step::Done => {
                self.error = parser.failure;
                self.parser = None;
                Pause::Finished
            }
        }
    }

    /// Die Zeichenkodierung; keine, wenn sich der Text nicht dekodieren
    /// ließ.
    pub fn encoding(&self) -> Option<Encoding> {
        self.encoding
    }

    /// Der erste fatale Fehler, sobald der Parser zu Ende ist; bis dahin
    /// steht der Baum im Dokument.
    pub fn error(&self) -> Option<XmlError> {
        self.error
    }
}
