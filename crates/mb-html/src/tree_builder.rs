//! Der Baumaufbau (HTML Standard, Abschnitt „Tree construction“) und das
//! Fragment-Parsing („Parsing HTML fragments“).
//!
//! Wie der Tokenizer von Hand nach dem Wortlaut des Standards: Jeder
//! Einfügemodus ist eine Methode in `modes.rs`, die Regeln für Fremdinhalt
//! (SVG und MathML) stehen in `foreign.rs`, die gemeinsamen Algorithmen hier.
//! Die Kommentare nennen die Abschnitte und Begriffe des Standards.
//!
//! Deklarative Shadow Roots (`<template shadowrootmode>`) legt ein Parser
//! an, wenn das Dokument, in das er baut, es erlaubt
//! ([`Document::allows_declarative_shadow_roots`]); beim Fragment-Parsing
//! nur nach [`FragmentParser::allow_declarative_shadow_roots`], wie für
//! `setHTMLUnsafe()`.
//!
//! Ein `script` bereitet der Aufrufer von [`DocumentParser`] vor, wenn der
//! Parser an seinem Ende anhält. Für `document.write()` führt der Parser die
//! Einfügestelle (*insertion point*) und die Verschachtelung der Skripte
//! (*script nesting level*); was ein Skript schreibt, verarbeitet er bis
//! zur Einfügestelle. Wann Skripte laufen und warten (*pending
//! parsing-blocking script*), entscheidet der Aufrufer.
//!
//! Jeder Parser zählt ungefähr, wie viel Speicher die Knoten belegen, die
//! er anlegt ([`mb_dom::TreeSize::bytes`]). Über seiner Grenze
//! ([`MAX_PARSED_BYTES`], bei [`DocumentParser::limit_bytes`] eine andere)
//! verwirft er den Rest der Eingabe und endet wie am Dateiende. Das
//! Wiederherstellen der Formatierungselemente (*reconstruct the active
//! formatting elements*) kann mit einem Zeichen viele Knoten samt ihren
//! Attributen anlegen; ohne Grenze wüchse das Dokument dann viel schneller
//! als die Eingabe. Wer in Stücken parst, kann den Parser außerdem nach
//! einer Menge neuer Knoten anhalten lassen und sie bezahlen.
//!
//! Ebenso hat jeder Parser eine Arbeitsgrenze ([`WORK_BASE`] Schritte und
//! [`WORK_PER_CHAR`] je gelesenes Zeichen). Der Stapel offener Elemente
//! zählt, was in ihm steht, so beantworten die häufigen Fragen („ist ein
//! `p` im Bereich?“) sich ohne Suche, wenn kein solches Element offen ist.
//! Was trotzdem sucht, zählt seine Schritte: durch den Stapel, durch die
//! Liste aktiver Formatierungselemente und die Wege durch den Baum beim
//! Einfügen und Verschieben ([`Document::visits`]). Über der Grenze endet
//! der Parser wie über der Speichergrenze. Gewöhnliche Seiten brauchen nur
//! einen Bruchteil davon; ohne Grenze wüchse die Arbeit bei tief
//! verschachtelten Eingaben mit dem Quadrat ihrer Tiefe.
//!
//! Custom Elements (*create an element for a token*): JavaScript ruft der
//! Parser nicht selbst. Hat beim Parsen eines Dokuments mit
//! [`DocumentParser::pause_at_connections`] die Registry des Dokuments an
//! der Einfügestelle eine Definition für ein Start-Tag im HTML-Namensraum
//! ([`Document::has_custom_element_definition`]), wäre *will execute
//! script* wahr. Dann legt der Parser einen Platzhalter ohne Attribute an,
//! mit dem der Rest des Tokens arbeitet (Stapel, Liste aktiver
//! Formatierungselemente, Zeiger auf `head` und `form`), und hält nach dem
//! Token an. Der Aufrufer legt das Element mit dem Konstruktor an, hängt
//! die Attribute an ([`PendingElement`]) und gibt es zurück
//! ([`DocumentParser::place_custom_element`]); es tritt an die Stelle des
//! Platzhalters und kommt an den Ort, den der Parser dann neu bestimmt,
//! danach das, was im Platzhalter entstand. Beim Fragment-Parsing gibt es
//! keinen Konstruktor; dort wird jedes neue Element gleich ein Kandidat
//! für ein Upgrade ([`Document::note_custom_element_candidate`]), wie
//! *create an element* ohne *synchronous custom elements flag* es
//! einreiht.
//!
//! Abweichung: `html`, `script`, `template` und die Elemente, die das
//! Wiederherstellen in der *adoption agency* neu anlegt, entstehen ohne
//! Konstruktor; ihr Upgrade kommt beim Einfügen ins Dokument.
//!
//! Noch nicht umgesetzt, weil die übrigen Teile fehlen:
//!
//! - Der Sanitizer (*parser sanitizer configuration* bleibt null).
//! - Das Patchen von Inhalten (`<template for>`): Die *insertion target*
//!   eines `template` bleibt null, und ein `template` mit `for` wird wie
//!   beim Scheitern von *prepare content patching* normal eingefügt.
//! - Das Zurücksetzen (*reset algorithm*).
//! - *parser cannot change the mode flag*: Es gilt als nicht gesetzt. Ein
//!   *iframe srcdoc document* kennt der Parser nur, wenn der Aufrufer es
//!   sagt ([`DocumentParser::iframe_srcdoc`]).

use std::borrow::Cow;
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use mb_base::{CodePoint, DomString};
use mb_dom::{self as dom, Document, Namespace, NodeId, NodeKind};
use mb_encoding::Encoding;

use crate::encoding::{self, Confidence};
use crate::error::{ErrorCode, ParseError};
use crate::tokenizer::{Tag, Token, Tokenizer, TokenizerState};

mod foreign;
mod modes;
#[cfg(test)]
mod tests;

/// Der Skriptmodus des Parsers (*parser scripting mode*).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScriptingMode {
    /// Skripte laufen beim Einfügen; `noscript` ist Rohtext.
    Normal,
    /// Skripte sind abgeschaltet; `noscript` enthält normales Markup.
    Disabled,
    /// Skripte gelten als schon gestartet (Standard beim Fragment-Parsing).
    Inert,
    /// Skripte laufen, sobald das Fragment in ein Dokument kommt
    /// (`setHTMLUnsafe()` mit `runScripts`): Sie haben keinen Parser und
    /// ohne `async` *force async*, wie nach dem Vorbereiten am End-Tag
    /// außerhalb eines Dokuments. Ein `script` ohne End-Tag gilt als
    /// gestartet.
    Fragment,
}

/// Einstellungen für einen Durchlauf des Parsers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    pub scripting: ScriptingMode,
    /// Parse-Fehler sammeln und zurückgeben.
    pub collect_errors: bool,
}

/// Parst ein ganzes Dokument in `document`, das noch leer sein sollte. Gibt
/// die Parse-Fehler zurück, falls [`Options::collect_errors`] gesetzt ist.
/// Ein `script` hält den Parser nicht an; dafür gibt es
/// [`DocumentParser`].
///
/// Mikroaufgaben, die beim Aufbau entstehen (etwa beim Umhängen einer
/// `option`), bleiben im Dokument liegen, bis der Aufrufer
/// [`Document::perform_microtask_checkpoint`] aufruft; bei einer Seite tut
/// das die Ereignisschleife nach der Aufgabe des Parsers.
pub fn parse_document(
    document: &mut Document,
    input: impl IntoIterator<Item = CodePoint>,
    options: Options,
) -> Vec<ParseError> {
    let mut tokenizer = Tokenizer::from_code_points(input);
    if options.collect_errors {
        tokenizer.collect_errors();
    }
    let mut builder = TreeBuilder::new(std::mem::take(document), tokenizer, options.scripting);
    builder.run();
    let errors = builder.tokenizer.take_errors();
    *document = builder.document;
    errors
}

/// Das Ergebnis von [`parse_bytes`].
pub struct Parsed {
    /// Ein HTML-Dokument.
    pub document: Document,
    /// Die Zeichenkodierung, mit der es dekodiert wurde.
    pub encoding: Encoding,
    /// Die Parse-Fehler, falls [`Options::collect_errors`] gesetzt ist.
    pub errors: Vec<ParseError>,
}

/// Parst ein ganzes Dokument aus Bytes. Die Kodierung bestimmt
/// [`encoding::sniff`] mit `fallback` als Ersatzkodierung. Ist sie nicht
/// sicher und nennt ein `meta` im Dokument eine andere, wird mit dieser neu
/// geparst (*change the encoding*); danach ist sie sicher, es gibt also
/// höchstens zwei Durchläufe.
///
/// Für Mikroaufgaben gilt dasselbe wie bei [`parse_document`].
pub fn parse_bytes(bytes: &[u8], fallback: Encoding, options: Options) -> Parsed {
    let (encoding, confidence) = encoding::sniff(bytes, fallback);
    match parse_with_encoding(bytes, encoding, confidence, options) {
        (_, Some(new)) => parse_with_encoding(bytes, new, Confidence::Certain, options).0,
        (parsed, None) => parsed,
    }
}

/// Ein Durchlauf von [`parse_bytes`], dazu die neue Kodierung, wenn ein
/// `meta` den Durchlauf abgebrochen hat; das Dokument ist dann unfertig.
fn parse_with_encoding(
    bytes: &[u8],
    encoding: Encoding,
    confidence: Confidence,
    options: Options,
) -> (Parsed, Option<Encoding>) {
    let (text, encoding) = mb_encoding::decode(bytes, encoding);
    let mut tokenizer = Tokenizer::from_code_points(text.chars().map(CodePoint::from));
    if options.collect_errors {
        tokenizer.collect_errors();
    }
    let mut builder = TreeBuilder::new(Document::new(), tokenizer, options.scripting);
    builder.encoding = Some((encoding, confidence));
    builder.run();
    let restart = builder.restart;
    let errors = builder.tokenizer.take_errors();
    let parsed = Parsed {
        document: builder.document,
        encoding,
        errors,
    };
    (parsed, restart)
}

/// Wo [`DocumentParser::resume`] anhält.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pause {
    /// Am End-Tag eines HTML-`script` (*tree construction*, Modus „text“,
    /// „An end tag whose tag name is "script"“): Das Element ist vom Stapel
    /// genommen. Jetzt bereitet der Aufrufer es vor und führt es aus
    /// (*prepare the script element*), dann setzt er fort.
    Script(NodeId),
    /// Ein `meta` nennt eine andere Kodierung, und die bisherige war nicht
    /// sicher (*change the encoding*). Der Aufrufer verwirft das Dokument
    /// und alles, was seine Skripte getan haben, und parst mit
    /// [`DocumentParser::with_encoding`] und [`Confidence::Certain`] neu, so
    /// wie der Standard das Dokument neu lädt.
    ChangeEncoding(Encoding),
    /// Nur mit [`DocumentParser::pause_at_connections`]: Mit dem letzten
    /// Token kam ein Element in das Dokument oder ging, dessen Schritte
    /// danach jetzt laufen ([`Document::has_post_connection`],
    /// [`Document::has_removed_frames`]), etwa ein `iframe`, das sein
    /// Fenster bekommt, oder es wartet ein Custom Element
    /// ([`DocumentParser::pending_custom_element`]). Der Aufrufer legt
    /// erst die Custom Elements an, arbeitet dann die Schritte ab und
    /// setzt fort.
    Connected,
    /// Das Dateiende ist verarbeitet (*stop parsing*); jetzt kommt beim
    /// Aufrufer *the end*.
    Finished,
}

/// Wo [`DocumentParser::resume_to_insertion_point`] und
/// [`DocumentParser::resume_to_end`] anhalten.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Written {
    /// Am End-Tag eines HTML-`script` im Geschriebenen, wie bei
    /// [`Pause::Script`].
    Script(NodeId),
    /// An der Einfügestelle, oder am Ende der Eingabe, wenn es keine gibt
    /// oder bis dorthin verarbeitet werden soll: Was davor steht, ist
    /// verarbeitet, bis auf ein Token, das erst mit weiteren Zeichen fertig
    /// wird.
    InsertionPoint,
    /// Nach so vielen Zeichen, wie der Aufrufer am Stück zulässt; davor
    /// steht noch mehr.
    More,
    /// Wie [`Pause::Connected`]: Der Aufrufer legt die Custom Elements an,
    /// arbeitet die Schritte nach dem Einfügen ab und setzt fort.
    Connected,
    /// Das explizite Dateiende ([`DocumentParser::close`]) ist verarbeitet
    /// (*stop parsing*), oder ein Parser von `document.open()` endete
    /// vorher an seiner Grenze ([`DocumentParser::limit_bytes`]); jetzt
    /// kommt beim Aufrufer *the end*.
    Finished,
}

/// Ein Custom Element, das der Parser anlegen lassen will (*create an
/// element for a token* mit *will execute script*, siehe oben), nach
/// [`Pause::Connected`] oder [`Written::Connected`]. Der Aufrufer zählt
/// den *throw-on-dynamic-markup-insertion counter* von `document` und
/// `parser_document` hoch, führt ohne laufendes Skript einen
/// Microtask-Checkpoint aus, legt das Element in `document` mit dem
/// Konstruktor an (*create an element* mit *synchronous custom elements
/// flag*), hängt `attributes` an, arbeitet die Reaktionen ab, zählt
/// herunter und gibt das Element mit
/// [`DocumentParser::place_custom_element`] zurück.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingElement {
    /// Das Dokument des Elternknotens an der Einfügestelle; seine Registry
    /// hat die Definition.
    pub document: NodeId,
    /// Das Dokument, in das der Parser baut (*parserDocument*).
    pub parser_document: NodeId,
    pub local_name: DomString,
    /// Der Wert des Attributs `is`, wenn es eins gibt.
    pub is: Option<DomString>,
    /// Die Attribute des Tokens in ihrer Reihenfolge, ohne Namensraum.
    pub attributes: Vec<dom::Attribute>,
}

/// So viele Zeichen verarbeitet [`DocumentParser::resume_to_insertion_point`]
/// mindestens am Stück: mehr, als der Tokenizer vorausschaut, damit jedes
/// Stück vorankommt.
const MIN_CHUNK: usize = 64;

/// So viele Bytes darf ein Parser ungefähr anlegen
/// ([`mb_dom::TreeSize::bytes`]), wenn nichts anderes gesetzt ist; darüber
/// verwirft er den Rest der Eingabe und endet wie am Dateiende. Festgelegt
/// von diesem Browser, so groß wie die Grenze für Skripte in mb-web
/// (`DOM_BYTES`); große echte Seiten bleiben weit darunter.
pub const MAX_PARSED_BYTES: u64 = 256 << 20;

/// Die Arbeitsgrenze: So viele Schritte durch den Stapel offener Elemente
/// und die Liste aktiver Formatierungselemente darf jeder Parser machen.
/// Festgelegt von diesem Browser.
const WORK_BASE: u64 = 1 << 24;

/// Und so viele Schritte mehr je Zeichen, das der Tokenizer gelesen hat.
/// Echte Seiten brauchen nur einen Bruchteil davon, weil die gezählten
/// offenen Elemente die meisten Fragen ohne Suche beantworten.
const WORK_PER_CHAR: u64 = 16;

/// Ein Parser für ein ganzes Dokument, der am Ende jedes HTML-`script`
/// anhält (*parser pause flag*), damit der Aufrufer es ausführen kann,
/// bevor der Rest des Dokuments entsteht. Das Dokument gehört dem
/// Aufrufer; der Parser leiht es sich für jeden Schritt.
pub struct DocumentParser {
    builder: TreeBuilder,
    encoding: Encoding,
    finished: bool,
    /// *insertion point*: vor dem Zeichen an dieser Stelle des
    /// Eingabestroms; `None` heißt undefiniert.
    insertion_point: Option<usize>,
    /// Die Einfügestellen der Skripte, die gerade laufen, von außen nach
    /// innen (*old insertion point*); ihre Zahl ist das *script nesting
    /// level*.
    outer: Vec<Option<usize>>,
    /// Ein Parser von `document.open()` (*script-created parser*): Das
    /// Dateiende kommt erst mit [`DocumentParser::close`].
    script_created: bool,
    /// Das explizite Dateiende steht am Ende des Eingabestroms.
    closed: bool,
}

impl std::fmt::Debug for DocumentParser {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("DocumentParser")
            .field("encoding", &self.encoding)
            .field("finished", &self.finished)
            .field("script_created", &self.script_created)
            .finish_non_exhaustive()
    }
}

impl DocumentParser {
    /// Ein Parser für Zeichen, die schon dekodiert sind; die Kodierung gilt
    /// als sicher UTF-8.
    pub fn new(input: impl IntoIterator<Item = CodePoint>, options: Options) -> DocumentParser {
        let mut tokenizer = Tokenizer::from_code_points(input);
        if options.collect_errors {
            tokenizer.collect_errors();
        }
        let mut builder = TreeBuilder::new(Document::new(), tokenizer, options.scripting);
        builder.pause_at_scripts = true;
        DocumentParser {
            builder,
            encoding: Encoding::Utf8,
            finished: false,
            insertion_point: None,
            outer: Vec::new(),
            script_created: false,
            closed: false,
        }
    }

    /// Der Parser, den `document.open()` anlegt (*document open steps*,
    /// Schritte 16 und 17): ein *script-created parser* ohne Eingabe, die
    /// Einfügestelle am Ende des Eingabestroms. Was geschrieben wird,
    /// verarbeitet [`DocumentParser::resume_to_insertion_point`]; das
    /// Dateiende kommt erst nach [`DocumentParser::close`]. Die Kodierung
    /// spielt keine Rolle, also lässt kein `meta` neu parsen.
    pub fn script_created(options: Options) -> DocumentParser {
        let mut parser = DocumentParser::new(std::iter::empty(), options);
        parser.script_created = true;
        parser.insertion_point = Some(0);
        parser
    }

    /// Lässt den Parser in den Dokumentknoten `document` statt in das
    /// Dokument der Seite bauen ([`Document::create_document`]), etwa für
    /// den `DOMParser`. Vor dem ersten Durchlauf aufzurufen.
    pub fn build_into(&mut self, document: NodeId) {
        self.builder.document_node = document;
    }

    /// Ob `document.open()` den Parser angelegt hat.
    pub fn is_script_created(&self) -> bool {
        self.script_created
    }

    /// Setzt die Grenze für den Speicher, den der Parser anlegt, statt
    /// [`MAX_PARSED_BYTES`]; darüber endet er wie am Dateiende.
    pub fn limit_bytes(&mut self, bytes: u64) {
        self.builder.limit = bytes;
    }

    /// Ob der Parser an seiner Grenze den Rest der Eingabe verworfen hat.
    pub fn is_aborted(&self) -> bool {
        self.builder.aborted
    }

    /// `document.close()`, Schritt 4: ein explizites Dateiende am Ende des
    /// Eingabestroms. Nur ein Parser von `document.open()` wartet darauf;
    /// bei den übrigen geschieht nichts.
    pub fn close(&mut self) {
        if self.script_created {
            self.closed = true;
        }
    }

    /// Ein Parser für Bytes, deren Kodierung [`encoding::sniff`] mit
    /// `fallback` als Ersatzkodierung bestimmt, wie bei [`parse_bytes`].
    pub fn from_bytes(bytes: &[u8], fallback: Encoding, options: Options) -> DocumentParser {
        let (encoding, confidence) = encoding::sniff(bytes, fallback);
        DocumentParser::with_encoding(bytes, encoding, confidence, options)
    }

    /// Ein Parser für Bytes in der Kodierung `encoding`, wie sicher sie
    /// auch ist; eine BOM geht vor.
    pub fn with_encoding(
        bytes: &[u8],
        encoding: Encoding,
        confidence: Confidence,
        options: Options,
    ) -> DocumentParser {
        let (text, encoding) = mb_encoding::decode(bytes, encoding);
        let mut parser = DocumentParser::new(text.chars().map(CodePoint::from), options);
        parser.builder.encoding = Some((encoding, confidence));
        parser.encoding = encoding;
        parser
    }

    /// Die Kodierung des Dokuments.
    pub fn encoding(&self) -> Encoding {
        self.encoding
    }

    /// Das Dokument ist ein *iframe srcdoc document*: Ohne DOCTYPE oder mit
    /// einem alten bleibt es im No-Quirks-Modus, und das Fehlen ist kein
    /// Parse-Fehler (Modus „initial“). Vor dem ersten Durchlauf aufzurufen.
    pub fn iframe_srcdoc(&mut self) {
        self.builder.iframe_srcdoc = true;
    }

    /// Von jetzt an hält der Parser nach jedem Token an, mit dem das
    /// Dokument Schritte nach dem Einfügen oder Entfernen meldet
    /// ([`Pause::Connected`], [`Written::Connected`]): Die *post-connection
    /// steps* eines Elements laufen gleich, wenn der Parser es einfügt,
    /// etwa die eines `iframe` mit `load`, bevor das Markup danach im
    /// Dokument steht. Ohne das sammelt das Dokument sie bis zur nächsten
    /// Pause. Ebenso nach einem Token, für das ein Custom Element mit
    /// Konstruktor entstehen soll ([`PendingElement`]); ohne den Schalter
    /// legt der Parser jedes Element selbst an.
    pub fn pause_at_connections(&mut self) {
        self.builder.pause_at_connections = true;
    }

    /// Parst in `document` weiter, bis zum nächsten `script` oder zum
    /// Dateiende. Beim ersten Aufruf ist `document` leer, danach ist es
    /// immer dasselbe Dokument. Nach [`Pause::Finished`] und
    /// [`Pause::ChangeEncoding`] tut der Parser nichts mehr.
    pub fn resume(&mut self, document: &mut Document) -> Pause {
        if self.finished {
            return Pause::Finished;
        }
        std::mem::swap(&mut self.builder.document, document);
        self.builder.place_all();
        self.builder.run();
        std::mem::swap(&mut self.builder.document, document);
        if let Some(script) = self.builder.paused.take() {
            return Pause::Script(script);
        }
        if !self.builder.placeholders.is_empty() {
            self.builder.connected = false;
            return Pause::Connected;
        }
        if std::mem::take(&mut self.builder.connected) && !self.builder.ended {
            return Pause::Connected;
        }
        self.finished = true;
        self.insertion_point = None;
        match self.builder.restart {
            Some(encoding) => Pause::ChangeEncoding(encoding),
            None => Pause::Finished,
        }
    }

    /// Ob der Parser das Dateiende verarbeitet hat oder neu parsen muss;
    /// dann tut er nichts mehr.
    pub fn is_finished(&self) -> bool {
        self.finished
    }

    /// Das nächste Custom Element, das der Parser anlegen lassen will,
    /// nach [`Pause::Connected`] oder [`Written::Connected`], bis der
    /// Aufrufer jedes eingesetzt hat; in der Reihenfolge der Start-Tags.
    pub fn pending_custom_element(&self) -> Option<&PendingElement> {
        self.builder
            .placeholders
            .front()
            .map(|placeholder| &placeholder.element)
    }

    /// Setzt `element` für [`DocumentParser::pending_custom_element`] ein
    /// (*insert an element at the adjusted insertion location*): Es tritt
    /// an die Stelle des Platzhalters, kommt an den Ort, den der Parser
    /// jetzt neu bestimmt, wenn es dort hinpasst, und bekommt danach, was
    /// im Platzhalter entstand. Ohne `element`, etwa wenn die Quote
    /// verbraucht ist, kommt der Platzhalter selbst mit den Attributen des
    /// Tokens dorthin, ohne Konstruktor; um wie viel er dabei wächst, zählt
    /// [`DocumentParser::take_growth`].
    pub fn place_custom_element(&mut self, document: &mut Document, element: Option<NodeId>) {
        std::mem::swap(&mut self.builder.document, document);
        self.builder.place_next(element);
        std::mem::swap(&mut self.builder.document, document);
    }

    /// Setzt alle Platzhalter, die noch warten, ohne Konstruktor ein, wie
    /// [`DocumentParser::place_custom_element`] ohne Element. Das tut der
    /// Parser auch selbst, bevor er weiterparst.
    pub fn place_custom_elements(&mut self, document: &mut Document) {
        if self.builder.placeholders.is_empty() {
            return;
        }
        std::mem::swap(&mut self.builder.document, document);
        self.builder.place_all();
        std::mem::swap(&mut self.builder.document, document);
    }

    /// Bevor ein Skript des Parsers läuft, am End-Tag eines `script` oder
    /// für ein *pending parsing-blocking script*: Die alte Einfügestelle
    /// bleibt für danach, die neue liegt vor dem nächsten Eingabezeichen,
    /// und das *script nesting level* steigt um eins.
    pub fn enter_script(&mut self) {
        self.outer.push(self.insertion_point);
        self.insertion_point = Some(self.builder.tokenizer.position());
    }

    /// Nachdem das Skript gelaufen ist: Das *script nesting level* sinkt um
    /// eins, und die Einfügestelle ist wieder die alte (vielleicht
    /// undefiniert).
    pub fn leave_script(&mut self) {
        self.insertion_point = self.outer.pop().flatten();
    }

    /// Die Einfügestelle wird undefiniert, nachdem ein *pending
    /// parsing-blocking script* ohne äußeres Skript gelaufen ist (Modus
    /// „text“, `</script>`, „Otherwise“, Schritt 13).
    pub fn forget_insertion_point(&mut self) {
        self.insertion_point = None;
    }

    /// *script nesting level*: wie viele Skripte des Parsers gerade laufen.
    pub fn nesting_level(&self) -> usize {
        self.outer.len()
    }

    /// Ob es eine Einfügestelle gibt; ohne sie öffnet `document.write()`
    /// das Dokument neu.
    pub fn has_insertion_point(&self) -> bool {
        self.insertion_point.is_some()
    }

    /// *Insert input into the input stream just before the insertion
    /// point*, für `document.write()`. Die Einfügestelle liegt danach
    /// hinter dem Geschriebenen, ebenso jede alte, die dort oder dahinter
    /// lag: Was ein Skript innen schreibt, steht vor dem, was eins außen
    /// danach schreibt. Ohne Einfügestelle geschieht nichts.
    ///
    /// Nach dem ersten Schreiben ist die Kodierung sicher, auch wenn ein
    /// `meta` danach eine andere nennt. Der Standard würde dann neu laden und
    /// die Skripte noch einmal laufen lassen; Browser übergehen ein `meta`
    /// im Geschriebenen.
    pub fn write(&mut self, text: impl IntoIterator<Item = CodePoint>) {
        let Some(at) = self.insertion_point else {
            return;
        };
        let count = self.builder.tokenizer.insert(at, text);
        if let Some((encoding, _)) = self.builder.encoding {
            self.builder.encoding = Some((encoding, Confidence::Certain));
        }
        let shift = |point: &mut usize| {
            if *point >= at {
                *point = point.saturating_add(count);
            }
        };
        self.insertion_point.iter_mut().for_each(shift);
        self.outer.iter_mut().flatten().for_each(shift);
    }

    /// Verarbeitet die Eingabe, bis der Tokenizer die Einfügestelle
    /// erreicht oder ein `script` endet (`document.write()`, Schritt 6),
    /// höchstens `max` Zeichen am Stück (mindestens 64). Nach dem Token, mit
    /// dem die neuen Knoten so viel belegen wie `max` Knoten ohne Text
    /// ([`mb_dom::NODE_BYTES`]), hält er ebenfalls an ([`Written::More`]).
    /// So kann der Aufrufer zwischendurch die neuen Knoten bezahlen, und mit
    /// [`DocumentParser::take_growth`], was ältere Knoten dazubekamen.
    ///
    /// Ohne Einfügestelle verarbeitet ein Parser von `document.open()` bis
    /// zum Ende der Eingabe: So geht es weiter, nachdem er ein *pending
    /// parsing-blocking script* ohne äußeres Skript ausgeführt hat. Jeder
    /// andere tut dann nichts, ebenso ein fertiger.
    pub fn resume_to_insertion_point(&mut self, document: &mut Document, max: usize) -> Written {
        match self.insertion_point {
            Some(point) => self.process(document, point, max),
            None if self.script_created => self.resume_to_end(document, max),
            None => Written::InsertionPoint,
        }
    }

    /// `document.close()`, Schritt 6: Verarbeitet die Eingabe bis zu ihrem
    /// Ende, beim Parser von `document.open()` nach
    /// [`DocumentParser::close`] samt dem Dateiende, sonst wartet er dort.
    /// Sonst wie [`DocumentParser::resume_to_insertion_point`].
    pub fn resume_to_end(&mut self, document: &mut Document, max: usize) -> Written {
        if !self.script_created {
            return Written::InsertionPoint;
        }
        let end = self.builder.tokenizer.input_len();
        self.process(document, end, max)
    }

    /// Verarbeitet bis `target`, höchstens `max` Zeichen am Stück; liegt
    /// `target` am Ende eines geschlossenen Eingabestroms, auch das
    /// Dateiende.
    fn process(&mut self, document: &mut Document, target: usize, max: usize) -> Written {
        if self.finished {
            return Written::Finished;
        }
        let start = self.builder.tokenizer.position();
        let limit = target.min(start.saturating_add(max.max(MIN_CHUNK)));
        let to_end = self.closed && limit >= self.builder.tokenizer.input_len();
        self.builder
            .tokenizer
            .set_limit(if to_end { None } else { Some(limit) });
        self.builder.counted = Some(document.len());
        self.builder.stop_after(max.max(MIN_CHUNK));
        std::mem::swap(&mut self.builder.document, document);
        self.builder.place_all();
        self.builder.run();
        std::mem::swap(&mut self.builder.document, document);
        self.builder.counted = None;
        self.builder.stop_at = None;
        self.builder.tokenizer.set_limit(None);
        if let Some(script) = self.builder.paused.take() {
            return Written::Script(script);
        }
        if !self.builder.placeholders.is_empty() {
            self.builder.connected = false;
            return Written::Connected;
        }
        if std::mem::take(&mut self.builder.connected) && !self.builder.ended {
            return Written::Connected;
        }
        if self.builder.ended {
            // Der Parser einer geladenen Seite kommt hier nur an seiner
            // Grenze zum Dateiende; fertig ist er erst in
            // [`DocumentParser::resume`], wo die Seite ihr Ende bekommt.
            if !self.script_created {
                return Written::InsertionPoint;
            }
            self.finished = true;
            self.insertion_point = None;
            return Written::Finished;
        }
        if self.builder.full || limit < target {
            Written::More
        } else {
            Written::InsertionPoint
        }
    }

    /// Um wie viele Codeeinheiten Knoten, die es vor dem jeweiligen
    /// Durchlauf schon gab, seit dem letzten Aufruf in
    /// [`DocumentParser::resume_to_insertion_point`] gewachsen sind: Text,
    /// der an einen Textknoten kam, und Attribute, die `html` oder `body`
    /// dazubekamen, jedes mit [`mb_dom::ATTRIBUTE_UNITS`] wie in
    /// [`Document::measure_node`]. Die neuen Knoten misst
    /// [`Document::measure_created`].
    pub fn take_growth(&mut self) -> usize {
        std::mem::take(&mut self.builder.grown)
    }

    /// Die Parse-Fehler bis jetzt, falls [`Options::collect_errors`]
    /// gesetzt ist.
    pub fn take_errors(&mut self) -> Vec<ParseError> {
        self.builder.tokenizer.take_errors()
    }
}

/// „HTML fragment parsing algorithm“ mit dem Element `context` aus
/// `document` als Kontext. Das Ergebnis ist ein neues `DocumentFragment` in
/// `document` mit den geparsten Knoten, dazu die Parse-Fehler wie bei
/// [`parse_document`]. Ist `context` kein Element, gibt es kein Ergebnis.
///
/// [`Options::scripting`] ist nach dem Standard [`ScriptingMode::Inert`]
/// oder [`ScriptingMode::Fragment`], oder [`ScriptingMode::Disabled`], wenn
/// Skripte im Dokument des Kontexts abgeschaltet sind.
///
/// Der Standard parst in ein eigenes, neues Dokument und übernimmt das
/// Fragment danach (*adopt*). Hier entsteht alles gleich im Dokument des
/// Kontexts; der Modus des neuen Dokuments wäre ohnehin dessen. Das Wurzel-
/// element `html`, das der Algorithmus anlegt, bleibt ohne Elternknoten.
/// In Stücken parst [`FragmentParser`].
pub fn parse_fragment(
    document: &mut Document,
    context: NodeId,
    input: impl IntoIterator<Item = CodePoint>,
    options: Options,
) -> Option<(NodeId, Vec<ParseError>)> {
    let mut parser = FragmentParser::new(document, context, input, options)?;
    parser.resume(document, usize::MAX);
    Some((parser.fragment(), parser.take_errors()))
}

/// Das „HTML fragment parsing algorithm“ wie [`parse_fragment`], aber in
/// Stücken: Jeder Aufruf von [`FragmentParser::resume`] verarbeitet nur
/// einen Teil der Eingabe, damit der Aufrufer dazwischen bezahlen kann,
/// was entstanden ist (`innerHTML` und Verwandte). Das Dokument gehört dem
/// Aufrufer; der Parser leiht es sich für jeden Schritt.
pub struct FragmentParser {
    builder: TreeBuilder,
    fragment: NodeId,
    finished: bool,
}

impl std::fmt::Debug for FragmentParser {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("FragmentParser")
            .field("fragment", &self.fragment)
            .field("finished", &self.finished)
            .finish_non_exhaustive()
    }
}

impl FragmentParser {
    /// Bereitet das Parsen vor: legt das Fragment und das Wurzelelement
    /// `html` in `document` an und stellt Tokenizer und Einfügemodus nach
    /// dem Kontext ein. Ist `context` kein Element, gibt es keinen Parser.
    pub fn new(
        document: &mut Document,
        context: NodeId,
        input: impl IntoIterator<Item = CodePoint>,
        options: Options,
    ) -> Option<FragmentParser> {
        let context_element = document.element(context)?;
        let html_context = |name: &str| context_element.is_html(name);
        let state = if html_context("title") || html_context("textarea") {
            Some(TokenizerState::Rcdata)
        } else if ["style", "xmp", "iframe", "noembed", "noframes"]
            .iter()
            .any(|name| html_context(name))
            || (html_context("noscript") && options.scripting != ScriptingMode::Disabled)
        {
            Some(TokenizerState::Rawtext)
        } else if html_context("script") {
            Some(TokenizerState::ScriptData)
        } else if html_context("plaintext") {
            Some(TokenizerState::Plaintext)
        } else {
            None
        };
        // Das „falsche“ Start-Tag des Kontexts entscheidet, ob er ein
        // HTML-Integrationspunkt ist.
        let integration_point = context_element.is(Namespace::MathMl, "annotation-xml")
            && context_element
                .attribute("encoding")
                .is_some_and(is_html_encoding);
        let is_template = context_element.is_html("template");

        let mut tokenizer = Tokenizer::from_code_points(input);
        if options.collect_errors {
            tokenizer.collect_errors();
        }
        if let Some(state) = state {
            tokenizer.set_state(state);
        }
        let owner = document.document_of(context);
        let (root, fragment) = document.in_document(owner, |document| {
            let root =
                document.create_element(Some(Namespace::Html), DomString::from("html"), Vec::new());
            (root, document.create_fragment())
        });
        let mut builder = TreeBuilder::new(std::mem::take(document), tokenizer, options.scripting);
        builder.document_node = owner;
        builder.context = Some(context);
        if integration_point {
            builder.integration_points.insert(context);
        }
        builder.push_open(root);
        builder.redirects.insert(
            root,
            Location {
                parent: fragment,
                before: None,
            },
        );
        if is_template {
            builder.template_modes.push(Mode::InTemplate);
        }
        builder.reset_insertion_mode();
        // Das nächste `form` auf dem Weg vom Kontext nach oben, er selbst
        // eingeschlossen.
        let mut node = Some(context);
        while let Some(current) = node {
            if builder.is_html(current, "form") {
                builder.form = Some(current);
                break;
            }
            node = builder.document.parent(current);
        }
        std::mem::swap(&mut builder.document, document);
        Some(FragmentParser {
            builder,
            fragment,
            finished: false,
        })
    }

    /// Der Parser legt deklarative Shadow Roots an (*allow declarative
    /// shadow roots*), wie für `setHTMLUnsafe()`; `innerHTML` und
    /// Verwandte tun das nicht. Vor dem ersten Durchlauf aufzurufen.
    pub fn allow_declarative_shadow_roots(&mut self) {
        self.builder.fragment_shadow_roots = true;
    }

    /// Das `DocumentFragment` mit den Knoten, die bis jetzt entstanden
    /// sind.
    pub fn fragment(&self) -> NodeId {
        self.fragment
    }

    /// Verarbeitet höchstens `max` weitere Zeichen der Eingabe (wenigstens
    /// so viele, dass es vorangeht), am Ende samt Dateiende. Belegen die
    /// neuen Knoten so viel wie `max` Knoten ohne Text
    /// ([`mb_dom::NODE_BYTES`]), hält der Parser nach dem Token an, das sie
    /// anlegte. Ein Token legt höchstens so viele Knoten an, wie die Liste
    /// aktiver Formatierungselemente Einträge hat, und noch einige dazu;
    /// jeder Eintrag steht für ein Element samt Attributen, das ein früherer
    /// Aufruf angelegt hat. Was ein Aufruf anlegt, ist also durch `max` und
    /// das schon Angelegte begrenzt, auch wo das Wiederherstellen der
    /// Formatierungselemente (*reconstruct the active formatting elements*)
    /// mit jedem Zeichen viele Knoten anlegt.
    ///
    /// Gibt zurück, ob das Parsen fertig ist; danach tut der Aufruf nichts
    /// mehr.
    pub fn resume(&mut self, document: &mut Document, max: usize) -> bool {
        if self.finished {
            return true;
        }
        let start = self.builder.tokenizer.position();
        let limit = start.saturating_add(max.max(MIN_CHUNK));
        let to_end = limit >= self.builder.tokenizer.input_len();
        self.builder
            .tokenizer
            .set_limit(if to_end { None } else { Some(limit) });
        self.builder.counted = Some(document.len());
        self.builder.stop_after(max.max(MIN_CHUNK));
        std::mem::swap(&mut self.builder.document, document);
        self.builder.run();
        std::mem::swap(&mut self.builder.document, document);
        self.builder.counted = None;
        self.builder.stop_at = None;
        self.builder.tokenizer.set_limit(None);
        if self.builder.ended {
            self.finished = true;
        }
        self.finished
    }

    /// Um wie viele Codeeinheiten Knoten, die es vor dem jeweiligen
    /// Durchlauf schon gab, seit dem letzten Aufruf gewachsen sind, wie
    /// bei [`DocumentParser::take_growth`]; neue Knoten misst
    /// [`Document::measure_created`].
    pub fn take_growth(&mut self) -> usize {
        std::mem::take(&mut self.builder.grown)
    }

    /// Die Parse-Fehler bis jetzt, falls [`Options::collect_errors`]
    /// gesetzt ist.
    pub fn take_errors(&mut self) -> Vec<ParseError> {
        self.builder.tokenizer.take_errors()
    }
}

/// Die Einfügemodi (*insertion mode*).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Initial,
    BeforeHtml,
    BeforeHead,
    InHead,
    InHeadNoscript,
    AfterHead,
    InBody,
    Text,
    InTable,
    InTableText,
    InCaption,
    InColumnGroup,
    InTableBody,
    InRow,
    InCell,
    InTemplate,
    AfterBody,
    InFrameset,
    AfterFrameset,
    AfterAfterBody,
    AfterAfterFrameset,
}

/// Eine Einfügestelle (*insertion location*): der Elternknoten und das Kind,
/// vor dem eingefügt wird (am Ende, wenn keins).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Location {
    parent: NodeId,
    before: Option<NodeId>,
}

/// Ein Platzhalter für ein [`PendingElement`]: ein Element ohne Attribute,
/// das für das echte im Stapel und in der Liste aktiver
/// Formatierungselemente steht, bis der Aufrufer es anlegt. Eingefügt wird
/// erst dann, an einem neu bestimmten Ort (*insert an element at the
/// adjusted insertion location*); dafür merkt er sich das Ziel und ob
/// Pflegeeltern galten, dazu den Zeiger auf `form` für die Zuordnung.
struct Placeholder {
    element: PendingElement,
    node: NodeId,
    target: NodeId,
    foster_parenting: bool,
    form: Option<NodeId>,
}

/// Ein Eintrag der Liste aktiver Formatierungselemente mit dem Token, für
/// das das Element entstand.
#[derive(Clone, Debug)]
enum Formatting {
    Marker,
    Element { node: NodeId, tag: Tag },
}

/// Wie es nach einem Token weitergeht: fertig, oder das Token noch einmal
/// durch den Verteiler (*reprocess the token*).
enum Flow {
    Done,
    Reprocess(Token),
}

/// Die Bereiche für „has an element in … scope“.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scope {
    Default,
    ListItem,
    Button,
    Table,
}

const LINE_FEED: CodePoint = CodePoint::from_char('\n');

/// „Generate implied end tags“
const IMPLIED_END_TAGS: [&str; 10] = [
    "dd", "dt", "li", "optgroup", "option", "p", "rb", "rp", "rt", "rtc",
];

/// „Generate all implied end tags thoroughly“
const IMPLIED_END_TAGS_THOROUGHLY: [&str; 18] = [
    "caption", "colgroup", "dd", "dt", "li", "optgroup", "option", "p", "rb", "rp", "rt", "rtc",
    "tbody", "td", "tfoot", "th", "thead", "tr",
];

/// Die HTML-Elemente der Kategorie *special*.
const SPECIAL: [&str; 83] = [
    "address",
    "applet",
    "area",
    "article",
    "aside",
    "base",
    "basefont",
    "bgsound",
    "blockquote",
    "body",
    "br",
    "button",
    "caption",
    "center",
    "col",
    "colgroup",
    "dd",
    "details",
    "dir",
    "div",
    "dl",
    "dt",
    "embed",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "frame",
    "frameset",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "head",
    "header",
    "hgroup",
    "hr",
    "html",
    "iframe",
    "img",
    "input",
    "keygen",
    "li",
    "link",
    "listing",
    "main",
    "marquee",
    "menu",
    "meta",
    "nav",
    "noembed",
    "noframes",
    "noscript",
    "object",
    "ol",
    "p",
    "param",
    "plaintext",
    "pre",
    "script",
    "search",
    "section",
    "select",
    "source",
    "style",
    "summary",
    "table",
    "tbody",
    "td",
    "template",
    "textarea",
    "tfoot",
    "th",
    "thead",
    "title",
    "tr",
    "track",
    "ul",
    "wbr",
    "xmp",
];

/// Wer im Stapel steht, wenn „in body“ das Ende von `body` oder der Datei
/// sieht, ohne dass es ein Parse-Fehler ist.
const CLOSABLE_AT_END: [&str; 18] = [
    "dd", "dt", "li", "optgroup", "option", "p", "rb", "rp", "rt", "rtc", "tbody", "td", "tfoot",
    "th", "thead", "tr", "body", "html",
];

/// ASCII-Leerraum, wie ihn die Einfügemodi bei Zeichen-Tokens prüfen.
fn is_whitespace(c: CodePoint) -> bool {
    matches!(c.value(), 0x09 | 0x0A | 0x0C | 0x0D | 0x20)
}

/// Ob ein `encoding`-Attribut ein `annotation-xml` zum HTML-
/// Integrationspunkt macht.
fn is_html_encoding(value: &DomString) -> bool {
    value.eq_ignore_ascii_case("text/html") || value.eq_ignore_ascii_case("application/xhtml+xml")
}

impl Tag {
    /// Ein Start-Tag ohne Attribute, wie es der Baumaufbau an manchen
    /// Stellen selbst erzeugt („a … start tag token with no attributes“).
    fn named(name: &str) -> Tag {
        Tag {
            name: DomString::from(name),
            self_closing: false,
            attributes: Vec::new(),
        }
    }

    fn attribute(&self, name: &str) -> Option<&DomString> {
        self.attributes
            .iter()
            .find(|attribute| attribute.name == *name)
            .map(|attribute| &attribute.value)
    }

    /// Die Kodierung, die ein `meta` mit diesen Attributen angibt: aus
    /// `charset`, sonst aus `content` bei `http-equiv="Content-Type"`.
    fn meta_encoding(&self) -> Option<Encoding> {
        if let Some(encoding) = self
            .attribute("charset")
            .and_then(encoding::encoding_for_label)
        {
            return Some(encoding);
        }
        let pragma = self.attribute("http-equiv")?;
        if !pragma.eq_ignore_ascii_case("content-type") {
            return None;
        }
        encoding::content_encoding(self.attribute("content")?)
    }
}

struct TreeBuilder {
    /// Das Dokument; bei [`DocumentParser`] nur während eines Schritts.
    document: Document,
    /// Der Dokumentknoten, in den der Parser baut; beim Fragment-Parsen
    /// das Dokument des Kontexts. Neue Knoten gehören zu ihm.
    document_node: NodeId,
    tokenizer: Tokenizer,
    mode: Mode,
    original_mode: Mode,
    template_modes: Vec<Mode>,
    /// Der Stapel offener Elemente; das letzte ist der aktuelle Knoten.
    /// Geändert wird er nur über die Methoden, die `open_count` nachführen.
    open: Vec<NodeId>,
    /// Was im Stapel steht, gezählt, damit Fragen wie „ist ein `p` offen?“
    /// keine Suche brauchen.
    open_count: OpenCount,
    /// Die Liste aktiver Formatierungselemente; geändert wird sie nur über
    /// die Methoden, die `formatting_nodes` nachführen.
    formatting: Vec<Formatting>,
    /// Wie oft jeder Knoten in `formatting` steht.
    formatting_nodes: BTreeMap<NodeId, usize>,
    /// Die Schritte, die Suchen im Stapel und in der Liste bisher gemacht
    /// haben ([`WORK_BASE`], [`WORK_PER_CHAR`]); eine `Cell`, weil die
    /// Suchen nur lesen.
    work: Cell<u64>,
    /// Die Arbeitsgrenze, in Tests kleiner.
    work_base: u64,
    work_per_char: u64,
    /// [`Document::visits`] bei der letzten Zählung.
    visits_seen: u64,
    head: Option<NodeId>,
    form: Option<NodeId>,
    /// Das Kontextelement beim Fragment-Parsing.
    context: Option<NodeId>,
    /// Beim Fragment-Parsing *allow declarative shadow roots*
    /// ([`FragmentParser::allow_declarative_shadow_roots`]).
    fragment_shadow_roots: bool,
    scripting: ScriptingMode,
    frameset_ok: bool,
    foster_parenting: bool,
    /// *insertion target redirection map*
    redirects: BTreeMap<NodeId, Location>,
    /// Die `annotation-xml`-Elemente, deren Start-Tag ein passendes
    /// `encoding` hatte.
    integration_points: BTreeSet<NodeId>,
    /// *pending table character tokens*
    pending_table_characters: Vec<CodePoint>,
    /// Ein LF als nächstes Token wird übergangen (nach `pre`, `listing`,
    /// `textarea`).
    skip_line_feed: bool,
    /// Das aktuelle Start-Tag hat den Schrägstrich, und der Baumaufbau hat
    /// ihn noch nicht bestätigt (*acknowledge the self-closing flag*).
    self_closing_pending: bool,
    /// Die Kodierung der Bytes und wie sicher sie ist; keine, wenn die
    /// Eingabe schon aus Zeichen besteht.
    encoding: Option<(Encoding, Confidence)>,
    /// Ein `meta` verlangt, mit dieser Kodierung neu zu parsen; der
    /// Durchlauf endet dann.
    restart: Option<Encoding>,
    /// Ob der Durchlauf am Ende jedes HTML-`script` anhält
    /// ([`DocumentParser`]).
    pause_at_scripts: bool,
    /// Das `script`, an dessen Ende der Durchlauf angehalten hat.
    paused: Option<NodeId>,
    /// Ob der Durchlauf nach einem Token anhält, mit dem das Dokument
    /// Schritte nach dem Einfügen oder Entfernen meldet
    /// ([`DocumentParser::pause_at_connections`]).
    pause_at_connections: bool,
    /// Ob das Dokument ein *iframe srcdoc document* ist
    /// ([`DocumentParser::iframe_srcdoc`]).
    pub(super) iframe_srcdoc: bool,
    /// Der letzte Durchlauf hielt deshalb an.
    connected: bool,
    /// Das Dateiende ist verarbeitet (*stop parsing*).
    ended: bool,
    /// Beim Schreiben ([`DocumentParser::resume_to_insertion_point`]): Ab
    /// dieser Nummer gelten Knoten als neu
    /// ([`Document::measure_created`]); um wie viele Codeeinheiten ältere
    /// Knoten dabei wachsen, zählt `grown`.
    counted: Option<usize>,
    grown: usize,
    /// Wie viele Bytes die Knoten ungefähr belegen, die dieser Parser
    /// angelegt hat ([`mb_dom::TreeSize::bytes`]), samt dem, um das ältere
    /// Knoten dabei wuchsen.
    created: u64,
    /// Ab dieser Nummer sind Knoten neu und noch nicht in `created`.
    measured: usize,
    /// Ist `created` größer, verwirft der Parser den Rest der Eingabe
    /// ([`MAX_PARSED_BYTES`]).
    limit: u64,
    /// Der Parser hat den Rest der Eingabe an `limit` verworfen.
    aborted: bool,
    /// Der Durchlauf hält nach dem Token an, mit dem `created` so groß ist
    /// ([`FragmentParser::resume`], [`DocumentParser::resume_to_insertion_point`]).
    stop_at: Option<u64>,
    /// Der letzte Durchlauf hielt an `stop_at` an.
    full: bool,
    /// Die Namen der Attribute an `html` und `body`, wie ein `<html>` oder
    /// `<body>` im Modus „in body“ sie zuletzt sah (höchstens zwei Einträge).
    present_names: Vec<PresentNames>,
    /// Die Platzhalter für Custom Elements aus dem letzten Token, in der
    /// Reihenfolge ihrer Start-Tags ([`PendingElement`]).
    placeholders: VecDeque<Placeholder>,
    /// Welche Platzhalter ihr Element schon bekamen, solange noch welche
    /// warten: Ein späterer kann im früheren stehen.
    replaced: BTreeMap<NodeId, NodeId>,
}

/// Zählungen über den Stapel offener Elemente. Namen und Namensräume von
/// Elementen ändern sich nie, deshalb zählt das Gehen eines Elements
/// dasselbe ab, was sein Kommen dazugezählt hat.
#[derive(Default)]
struct OpenCount {
    /// HTML-Elemente je lokalem Namen ([`name_key`]); Namen mit null
    /// Elementen fehlen.
    names: BTreeMap<String, usize>,
    /// Jeder offene Knoten, wie oft er im Stapel steht.
    nodes: BTreeMap<NodeId, usize>,
    /// Elemente der Kategorie *special*.
    special: usize,
    /// Elemente, die „in body“ am Ende nicht erwartet
    /// ([`CLOSABLE_AT_END`]).
    unclosed: usize,
}

/// Der Schlüssel eines lokalen Namens in [`OpenCount::names`]: ASCII-Namen
/// wie sie sind, andere verlustbehaftet. Gleiche Namen haben so immer
/// denselben Schlüssel; dass verschiedene ihn teilen, kostet höchstens eine
/// Suche.
fn name_key(name: &DomString) -> Cow<'_, str> {
    match name.as_ascii() {
        Some(ascii) => Cow::Borrowed(ascii),
        None => Cow::Owned(name.to_string_lossy()),
    }
}

/// Die qualifizierten Namen der Attribute eines Elements, solange sie
/// gelten: bis sich seine Attribute ändern ([`Document::attribute_version`]).
/// So muss nicht jedes `<body>` alle Attribute von `body` durchsuchen.
struct PresentNames {
    node: NodeId,
    version: u64,
    names: BTreeSet<DomString>,
}

impl TreeBuilder {
    fn new(document: Document, tokenizer: Tokenizer, scripting: ScriptingMode) -> TreeBuilder {
        TreeBuilder {
            document_node: document.root(),
            document,
            tokenizer,
            mode: Mode::Initial,
            original_mode: Mode::Initial,
            template_modes: Vec::new(),
            open: Vec::new(),
            open_count: OpenCount::default(),
            formatting: Vec::new(),
            formatting_nodes: BTreeMap::new(),
            work: Cell::new(0),
            work_base: WORK_BASE,
            work_per_char: WORK_PER_CHAR,
            visits_seen: 0,
            head: None,
            form: None,
            context: None,
            fragment_shadow_roots: false,
            scripting,
            frameset_ok: true,
            foster_parenting: false,
            redirects: BTreeMap::new(),
            integration_points: BTreeSet::new(),
            pending_table_characters: Vec::new(),
            skip_line_feed: false,
            self_closing_pending: false,
            encoding: None,
            restart: None,
            pause_at_scripts: false,
            paused: None,
            pause_at_connections: false,
            iframe_srcdoc: false,
            connected: false,
            ended: false,
            counted: None,
            grown: 0,
            created: 0,
            measured: 0,
            limit: MAX_PARSED_BYTES,
            aborted: false,
            stop_at: None,
            full: false,
            present_names: Vec::new(),
            placeholders: VecDeque::new(),
            replaced: BTreeMap::new(),
        }
    }

    /// Zählt `units` Codeeinheiten, um die `node` wächst: in `created`, wenn
    /// der Knoten nicht erst seit der letzten Messung da ist, und in
    /// `grown`, wenn er beim Schreiben schon vor diesem Durchlauf da war.
    fn count_growth(&mut self, node: NodeId, units: usize) {
        if !self.document.is_created_since(node, self.measured) {
            let bytes = u64::try_from(units).unwrap_or(u64::MAX).saturating_mul(2);
            self.created = self.created.saturating_add(bytes);
        }
        if let Some(since) = self.counted
            && !self.document.is_created_since(node, since)
        {
            self.grown = self.grown.saturating_add(units);
        }
    }

    /// *allow declarative shadow roots* des Parsers: beim Fragment-Parsing
    /// die Einstellung des Aufrufers, sonst die des Dokuments, in das er
    /// baut. Der Standard kopiert sie beim Anlegen des Parsers aus dem
    /// Dokument; sie ändert sich danach nicht.
    fn allows_declarative_shadow_roots(&self) -> bool {
        if self.context.is_some() {
            self.fragment_shadow_roots
        } else {
            self.document
                .allows_declarative_shadow_roots(self.document_node)
        }
    }

    /// Ob das Dokument Schritte nach dem Einfügen oder Entfernen meldet.
    fn waiting_connections(&self) -> bool {
        self.document.has_post_connection() || self.document.has_removed_frames()
    }

    /// Der nächste Durchlauf hält an, sobald neue Knoten so viel belegen
    /// wie `nodes` Knoten ohne Text.
    fn stop_after(&mut self, nodes: usize) {
        let nodes = u64::try_from(nodes).unwrap_or(u64::MAX);
        self.stop_at = Some(
            self.created
                .saturating_add(nodes.saturating_mul(dom::NODE_BYTES)),
        );
    }

    /// Misst die Knoten, die seit der letzten Messung dazukamen, und
    /// verwirft über der Speicher- oder der Arbeitsgrenze den Rest der
    /// Eingabe; dann kommt als Nächstes das Dateiende.
    fn account(&mut self) {
        let len = self.document.len();
        if len > self.measured {
            let size = self.document.measure_created(self.measured);
            self.measured = len;
            self.created = self.created.saturating_add(size.bytes());
        }
        // Die Wege durch den Baum beim Einfügen zählen wie Schritte im
        // Stapel.
        let visits = self.document.visits();
        self.work.set(
            self.work
                .get()
                .saturating_add(visits.saturating_sub(self.visits_seen)),
        );
        self.visits_seen = visits;
        let read = u64::try_from(self.tokenizer.position()).unwrap_or(u64::MAX);
        let allowed = self
            .work_base
            .saturating_add(self.work_per_char.saturating_mul(read));
        if (self.created > self.limit || self.work.get() > allowed) && !self.aborted {
            self.aborted = true;
            self.tokenizer.abort();
        }
    }

    /// Verarbeitet Token um Token bis zum Dateiende. Jeder Einfügemodus
    /// beendet das Parsen beim Dateiende („stop parsing“). Mit
    /// `pause_at_scripts` hält der Durchlauf nach dem End-Tag eines
    /// `script` an und geht beim nächsten Aufruf mit dem nächsten Token
    /// weiter, ebenso an der Grenze des Tokenizers.
    fn run(&mut self) {
        // Nach dem Dateiende kommt nichts mehr, auch kein zweites.
        if self.ended {
            return;
        }
        // Alle neuen Knoten gehören zum Dokument dieses Parsers.
        let previous = self.document.set_creation_document(self.document_node);
        self.run_tokens();
        self.document.set_creation_document(previous);
    }

    fn run_tokens(&mut self) {
        // Beim Fragment-Parsen ist der Kontext schon vor dem ersten Token der
        // angepasste aktuelle Knoten; ein `<![CDATA[` am Anfang braucht das.
        self.update_foreign_content();
        // Was vor diesem Durchlauf ins Dokument kam, etwa von Skripten,
        // hat nicht dieser Parser angelegt, und die Wege dafür hat er nicht
        // gemacht.
        self.measured = self.document.len();
        self.visits_seen = self.document.visits();
        self.full = false;
        // Mit einer Grenze (der Einfügestelle) wartet der Tokenizer an ihr;
        // ohne liefert er immer ein Token.
        while let Some(token) = self.tokenizer.poll() {
            let end = token == Token::Eof;
            // Was schon vor dem Token wartete, hält den Parser nicht an;
            // sonst käme er nicht voran.
            let waiting = self.pause_at_connections && self.waiting_connections();
            self.process(token);
            if end {
                self.ended = true;
            }
            self.account();
            self.full = self.stop_at.is_some_and(|stop| self.created >= stop);
            self.connected = self.pause_at_connections && !waiting && self.waiting_connections();
            if end
                || self.restart.is_some()
                || self.paused.is_some()
                || self.full
                || self.connected
                || !self.placeholders.is_empty()
            {
                break;
            }
        }
    }

    /// Ein neues Token vom Tokenizer.
    fn process(&mut self, token: Token) {
        if std::mem::take(&mut self.skip_line_feed) && token == Token::Character(LINE_FEED) {
            return;
        }
        self.self_closing_pending = matches!(&token, Token::StartTag(tag) if tag.self_closing);
        let mut token = token;
        loop {
            // „Tree construction dispatcher“
            let flow = if self.in_html_content(&token) {
                self.html_content(token)
            } else {
                self.foreign_content(token)
            };
            match flow {
                Flow::Done => break,
                Flow::Reprocess(next) => token = next,
            }
        }
        if std::mem::take(&mut self.self_closing_pending) {
            self.tokenizer.report(Some(
                ErrorCode::NonVoidHtmlElementStartTagWithTrailingSolidus,
            ));
        }
        self.update_foreign_content();
    }

    /// Sagt dem Tokenizer, ob der angepasste aktuelle Knoten außerhalb des
    /// HTML-Namensraums liegt (für CDATA-Abschnitte).
    fn update_foreign_content(&mut self) {
        let foreign = self
            .adjusted_current_node()
            .is_some_and(|node| !self.is_html_element(node));
        self.tokenizer.set_foreign_content(foreign);
    }

    /// Ob der Verteiler das Token nach den Regeln für HTML-Inhalt
    /// verarbeitet.
    fn in_html_content(&self, token: &Token) -> bool {
        let Some(node) = self.adjusted_current_node() else {
            return true;
        };
        if self.is_html_element(node) || *token == Token::Eof {
            return true;
        }
        let text_point = self.is_mathml_text_integration_point(node);
        let html_point = self.is_html_integration_point(node);
        match token {
            Token::StartTag(tag) => {
                (text_point && tag.name != "mglyph" && tag.name != "malignmark")
                    || (self.is_element(node, Namespace::MathMl, "annotation-xml")
                        && tag.name == "svg")
                    || html_point
            }
            Token::Character(_) => text_point || html_point,
            _ => false,
        }
    }

    /// Die Regeln des aktuellen Einfügemodus für HTML-Inhalt.
    fn html_content(&mut self, token: Token) -> Flow {
        match self.mode {
            Mode::Initial => self.initial(token),
            Mode::BeforeHtml => self.before_html(token),
            Mode::BeforeHead => self.before_head(token),
            Mode::InHead => self.in_head(token),
            Mode::InHeadNoscript => self.in_head_noscript(token),
            Mode::AfterHead => self.after_head(token),
            Mode::InBody => self.in_body(token),
            Mode::Text => self.text(token),
            Mode::InTable => self.in_table(token),
            Mode::InTableText => self.in_table_text(token),
            Mode::InCaption => self.in_caption(token),
            Mode::InColumnGroup => self.in_column_group(token),
            Mode::InTableBody => self.in_table_body(token),
            Mode::InRow => self.in_row(token),
            Mode::InCell => self.in_cell(token),
            Mode::InTemplate => self.in_template(token),
            Mode::AfterBody => self.after_body(token),
            Mode::InFrameset => self.in_frameset(token),
            Mode::AfterFrameset => self.after_frameset(token),
            Mode::AfterAfterBody => self.after_after_body(token),
            Mode::AfterAfterFrameset => self.after_after_frameset(token),
        }
    }

    fn parse_error(&mut self) {
        self.tokenizer.report(None);
    }

    /// „Acknowledge the token's self-closing flag, if it is set.“
    fn acknowledge_self_closing(&mut self) {
        self.self_closing_pending = false;
    }

    // Elemente erkennen

    /// Namensraum und lokaler Name. Namen außerhalb von ASCII ergeben die
    /// leere Zeichenkette; sie gleicht keinem Namen, den der Standard prüft.
    fn element_name(&self, node: NodeId) -> Option<(Namespace, &str)> {
        let element = self.document.element(node)?;
        Some((
            element.namespace?,
            element.local_name.as_ascii().unwrap_or(""),
        ))
    }

    /// Der lokale Name eines HTML-Elements.
    fn html_name(&self, node: NodeId) -> Option<&str> {
        match self.element_name(node)? {
            (Namespace::Html, name) => Some(name),
            _ => None,
        }
    }

    fn is_html(&self, node: NodeId, name: &str) -> bool {
        self.html_name(node) == Some(name)
    }

    fn is_html_element(&self, node: NodeId) -> bool {
        self.html_name(node).is_some()
    }

    /// Ein HTML-Element mit demselben Namen wie ein Token.
    fn is_html_named(&self, node: NodeId, name: &DomString) -> bool {
        self.document.element(node).is_some_and(|element| {
            element.namespace == Some(Namespace::Html) && element.local_name == *name
        })
    }

    fn is_element(&self, node: NodeId, namespace: Namespace, name: &str) -> bool {
        self.element_name(node) == Some((namespace, name))
    }

    fn is_special(&self, node: NodeId) -> bool {
        match self.element_name(node) {
            Some((Namespace::Html, name)) => SPECIAL.contains(&name),
            Some((Namespace::MathMl, name)) => {
                matches!(name, "mi" | "mo" | "mn" | "ms" | "mtext" | "annotation-xml")
            }
            Some((Namespace::Svg, name)) => matches!(name, "foreignObject" | "desc" | "title"),
            _ => false,
        }
    }

    /// *MathML text integration point*
    fn is_mathml_text_integration_point(&self, node: NodeId) -> bool {
        matches!(
            self.element_name(node),
            Some((Namespace::MathMl, "mi" | "mo" | "mn" | "ms" | "mtext"))
        )
    }

    /// *HTML integration point*
    fn is_html_integration_point(&self, node: NodeId) -> bool {
        match self.element_name(node) {
            Some((Namespace::MathMl, "annotation-xml")) => self.integration_points.contains(&node),
            Some((Namespace::Svg, name)) => matches!(name, "foreignObject" | "desc" | "title"),
            _ => false,
        }
    }

    fn context_is_html(&self, name: &str) -> bool {
        self.context
            .is_some_and(|context| self.is_html(context, name))
    }

    // Der Stapel offener Elemente

    fn current_node(&self) -> Option<NodeId> {
        self.open.last().copied()
    }

    /// *adjusted current node*
    fn adjusted_current_node(&self) -> Option<NodeId> {
        match self.context {
            Some(context) if self.open.len() == 1 => Some(context),
            _ => self.current_node(),
        }
    }

    fn current_is_html(&self, name: &str) -> bool {
        self.current_node()
            .is_some_and(|node| self.is_html(node, name))
    }

    /// Ob ein HTML-Element dieses Namens offen ist; ohne Suche.
    fn has_open_html(&self, name: &str) -> bool {
        self.open_count.names.contains_key(name)
    }

    /// Ob ein HTML-Element mit dem Namen eines Tokens offen sein kann;
    /// `false` heißt sicher keins.
    fn may_have_open_named(&self, name: &DomString) -> bool {
        self.open_count.names.contains_key(name_key(name).as_ref())
    }

    /// Ob der Knoten im Stapel steht; ohne Suche.
    fn is_open(&self, node: NodeId) -> bool {
        self.open_count.nodes.contains_key(&node)
    }

    /// Zählt Schritte einer Suche für die Arbeitsgrenze.
    fn spend(&self, steps: usize) {
        let steps = u64::try_from(steps).unwrap_or(u64::MAX);
        self.work.set(self.work.get().saturating_add(steps));
    }

    /// Führt `f` aus, ohne seine Schritte zu zählen; für Prüfungen, die es
    /// nur in Debug-Builds gibt.
    fn unmetered<R>(&self, f: impl FnOnce() -> R) -> R {
        let work = self.work.get();
        let result = f();
        self.work.set(work);
        result
    }

    /// Der Stapel von oben (dem aktuellen Knoten) nach unten, mit der
    /// Stelle jedes Eintrags; jeder gelesene Eintrag zählt als Schritt.
    fn open_from_top(&self) -> impl Iterator<Item = (usize, NodeId)> + '_ {
        self.open
            .iter()
            .copied()
            .enumerate()
            .rev()
            .inspect(|_| self.spend(1))
    }

    /// Die Stelle des obersten Eintrags für `node` im Stapel.
    fn open_position(&self, node: NodeId) -> Option<usize> {
        if !self.is_open(node) {
            return None;
        }
        self.open_from_top()
            .find(|&(_, open)| open == node)
            .map(|(index, _)| index)
    }

    /// Zählt `node` in `open_count` dazu (`add`) oder ab.
    fn count_open(&mut self, node: NodeId, add: bool) {
        fn step(count: &mut usize, add: bool) {
            *count = if add {
                count.saturating_add(1)
            } else {
                count.saturating_sub(1)
            };
        }
        if self.is_special(node) {
            step(&mut self.open_count.special, add);
        }
        if !self
            .html_name(node)
            .is_some_and(|name| CLOSABLE_AT_END.contains(&name))
        {
            step(&mut self.open_count.unclosed, add);
        }
        let nodes = &mut self.open_count.nodes;
        if add {
            step(nodes.entry(node).or_default(), true);
        } else if let Some(count) = nodes.get_mut(&node) {
            step(count, false);
            if *count == 0 {
                nodes.remove(&node);
            }
        }
        let Some(element) = self.document.element(node) else {
            return;
        };
        if element.namespace != Some(Namespace::Html) {
            return;
        }
        let key = name_key(&element.local_name);
        let names = &mut self.open_count.names;
        if let Some(count) = names.get_mut(key.as_ref()) {
            step(count, add);
            if *count == 0 {
                names.remove(key.as_ref());
            }
        } else if add {
            names.insert(key.into_owned(), 1);
        }
    }

    /// Legt ein Element auf den Stapel.
    fn push_open(&mut self, node: NodeId) {
        self.count_open(node, true);
        self.open.push(node);
    }

    /// Entfernt den Eintrag an `index` aus dem Stapel.
    fn remove_open_at(&mut self, index: usize) {
        if index < self.open.len() {
            self.spend(self.open.len().saturating_sub(index));
            let node = self.open.remove(index);
            self.count_open(node, false);
        }
    }

    /// Fügt `node` an `index` in den Stapel ein.
    fn insert_open_at(&mut self, index: usize, node: NodeId) {
        let index = index.min(self.open.len());
        self.spend(self.open.len().saturating_sub(index));
        self.count_open(node, true);
        self.open.insert(index, node);
    }

    /// Entfernt die Einträge an diesen Stellen auf einmal aus dem Stapel.
    fn remove_open_all(&mut self, indices: &BTreeSet<usize>) {
        if indices.is_empty() {
            return;
        }
        for &index in indices {
            if let Some(&node) = self.open.get(index) {
                self.count_open(node, false);
            }
        }
        self.spend(self.open.len());
        let mut index = 0usize;
        self.open.retain(|_| {
            let keep = !indices.contains(&index);
            index = index.saturating_add(1);
            keep
        });
    }

    /// Ersetzt den Eintrag an `index` durch `node`.
    fn replace_open_at(&mut self, index: usize, node: NodeId) {
        let Some(&old) = self.open.get(index) else {
            return;
        };
        self.count_open(old, false);
        self.count_open(node, true);
        if let Some(open) = self.open.get_mut(index) {
            *open = node;
        }
    }

    /// *parsing template contents*
    fn parsing_template_contents(&self) -> bool {
        self.has_open_html("template") || self.context_is_html("template")
    }

    /// Ob der Knoten den Bereich begrenzt (*has an element in specific
    /// scope*).
    fn is_scope_boundary(&self, node: NodeId, scope: Scope) -> bool {
        let Some((namespace, name)) = self.element_name(node) else {
            return false;
        };
        if scope == Scope::Table {
            return namespace == Namespace::Html && matches!(name, "html" | "table" | "template");
        }
        let basic = match namespace {
            Namespace::Html => matches!(
                name,
                "applet"
                    | "caption"
                    | "html"
                    | "table"
                    | "td"
                    | "th"
                    | "marquee"
                    | "object"
                    | "select"
                    | "template"
            ),
            Namespace::MathMl => {
                matches!(name, "mi" | "mo" | "mn" | "ms" | "mtext" | "annotation-xml")
            }
            Namespace::Svg => matches!(name, "foreignObject" | "desc" | "title"),
            _ => false,
        };
        basic
            || match scope {
                Scope::ListItem => namespace == Namespace::Html && matches!(name, "ol" | "ul"),
                Scope::Button => namespace == Namespace::Html && name == "button",
                Scope::Default | Scope::Table => false,
            }
    }

    /// „The stack of open elements has an element target node in a specific
    /// scope“, mit dem ersten Element von unten, für das `target` gilt.
    fn in_scope(&self, scope: Scope, target: impl Fn(NodeId) -> bool) -> bool {
        for (_, node) in self.open_from_top() {
            if target(node) {
                return true;
            }
            if self.is_scope_boundary(node, scope) {
                return false;
            }
        }
        false
    }

    /// Ein HTML-Element dieses Namens im Bereich. Ist keins offen, ist auch
    /// keins im Bereich; dann braucht es keine Suche.
    fn has_in_scope(&self, name: &str, scope: Scope) -> bool {
        self.has_open_html(name) && self.in_scope(scope, |node| self.is_html(node, name))
    }

    /// Ein HTML-Element mit einem dieser Namen im Bereich.
    fn has_any_in_scope(&self, names: &[&str], scope: Scope) -> bool {
        names.iter().any(|name| self.has_open_html(name))
            && self.in_scope(scope, |node| {
                self.html_name(node)
                    .is_some_and(|name| names.contains(&name))
            })
    }

    fn has_named_in_scope(&self, name: &DomString, scope: Scope) -> bool {
        self.may_have_open_named(name)
            && self.in_scope(scope, |node| self.is_html_named(node, name))
    }

    /// Nimmt den aktuellen Knoten vom Stapel („pop the current node off the
    /// stack of open elements“); der Dokumentspeicher führt die Schritte
    /// dafür aus. Das Entfernen mitten aus dem Stapel („remove … from the
    /// stack“) zählt nicht dazu.
    fn pop(&mut self) -> Option<NodeId> {
        let node = self.open.pop()?;
        self.count_open(node, false);
        self.document.popped_by_parser(node);
        Some(node)
    }

    /// Nimmt Elemente vom Stapel, bis noch `len` übrig sind.
    fn pop_to(&mut self, len: usize) {
        while self.open.len() > len {
            self.pop();
        }
    }

    /// Nimmt Elemente vom Stapel, bis eins genommen ist, für das `done` gilt.
    fn pop_until(&mut self, done: impl Fn(&Self, NodeId) -> bool) {
        while let Some(node) = self.pop() {
            if done(self, node) {
                break;
            }
        }
    }

    fn pop_until_html(&mut self, name: &str) {
        self.pop_until(|builder, node| builder.is_html(node, name));
    }

    fn pop_until_named(&mut self, name: &DomString) {
        self.pop_until(|builder, node| builder.is_html_named(node, name));
    }

    /// Entfernt einen Knoten an beliebiger Stelle aus dem Stapel.
    fn remove_from_stack(&mut self, node: NodeId) {
        if let Some(index) = self.open_position(node) {
            self.remove_open_at(index);
        }
    }

    /// „Generate implied end tags“, ohne die HTML-Elemente namens `except`.
    fn generate_implied_end_tags(&mut self, except: Option<&str>) {
        while let Some(node) = self.current_node()
            && let Some(name) = self.html_name(node)
            && IMPLIED_END_TAGS.contains(&name)
            && Some(name) != except
        {
            self.pop();
        }
    }

    /// „Generate all implied end tags thoroughly“
    fn generate_implied_end_tags_thoroughly(&mut self) {
        while let Some(node) = self.current_node()
            && let Some(name) = self.html_name(node)
            && IMPLIED_END_TAGS_THOROUGHLY.contains(&name)
        {
            self.pop();
        }
    }

    /// Ob ein Element offen ist, das „in body“ am Ende nicht erwartet.
    fn has_unclosed_elements(&self) -> bool {
        self.open_count.unclosed > 0
    }

    /// „Close a p element“
    fn close_p_element(&mut self) {
        self.generate_implied_end_tags(Some("p"));
        if !self.current_is_html("p") {
            self.parse_error();
        }
        self.pop_until_html("p");
    }

    /// „If the stack of open elements has a p element in button scope, then
    /// close a p element.“
    fn close_p_in_button_scope(&mut self) {
        if self.has_in_scope("p", Scope::Button) {
            self.close_p_element();
        }
    }

    /// „Reset the insertion mode appropriately“
    fn reset_insertion_mode(&mut self) {
        let mut index = self.open.len();
        while let Some(previous) = index.checked_sub(1) {
            index = previous;
            let Some(&open) = self.open.get(index) else {
                break;
            };
            self.spend(1);
            let last = index == 0;
            let node = match self.context {
                Some(context) if last => context,
                _ => open,
            };
            let mode = match self.html_name(node) {
                Some("td" | "th") if !last => Some(Mode::InCell),
                Some("tr") => Some(Mode::InRow),
                Some("tbody" | "thead" | "tfoot") => Some(Mode::InTableBody),
                Some("caption") => Some(Mode::InCaption),
                Some("colgroup") => Some(Mode::InColumnGroup),
                Some("table") => Some(Mode::InTable),
                Some("template") => self.template_modes.last().copied(),
                Some("head") if !last => Some(Mode::InHead),
                Some("body") => Some(Mode::InBody),
                Some("frameset") => Some(Mode::InFrameset),
                Some("html") => Some(if self.head.is_none() {
                    Mode::BeforeHead
                } else {
                    Mode::AfterHead
                }),
                _ if last => Some(Mode::InBody),
                _ => None,
            };
            if let Some(mode) = mode {
                self.mode = mode;
                return;
            }
        }
    }

    /// „Stop parsing“: Von „The end“ bleibt ohne Skripte und Ereignisse nur,
    /// alle Knoten vom Stapel zu nehmen.
    fn stop_parsing(&mut self) {
        self.pop_to(0);
    }

    // Die Liste aktiver Formatierungselemente

    /// Zählt den Knoten eines Eintrags in `formatting_nodes` dazu (`add`)
    /// oder ab.
    fn count_formatting(&mut self, entry: &Formatting, add: bool) {
        if let Formatting::Element { node, .. } = entry {
            self.count_formatting_node(*node, add);
        }
    }

    fn count_formatting_node(&mut self, node: NodeId, add: bool) {
        if add {
            let count = self.formatting_nodes.entry(node).or_default();
            *count = count.saturating_add(1);
        } else if let Some(count) = self.formatting_nodes.get_mut(&node) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                self.formatting_nodes.remove(&node);
            }
        }
    }

    /// Hängt einen Eintrag an die Liste an.
    fn formatting_push(&mut self, entry: Formatting) {
        self.count_formatting(&entry, true);
        self.formatting.push(entry);
    }

    /// Nimmt den letzten Eintrag von der Liste.
    fn formatting_pop(&mut self) -> Option<Formatting> {
        let entry = self.formatting.pop()?;
        self.count_formatting(&entry, false);
        Some(entry)
    }

    /// Entfernt den Eintrag an `index` aus der Liste.
    fn formatting_remove(&mut self, index: usize) {
        if index < self.formatting.len() {
            self.spend(self.formatting.len().saturating_sub(index));
            let entry = self.formatting.remove(index);
            self.count_formatting(&entry, false);
        }
    }

    /// Entfernt die Einträge an diesen Stellen auf einmal aus der Liste.
    fn formatting_remove_all(&mut self, indices: &BTreeSet<usize>) {
        if indices.is_empty() {
            return;
        }
        for &index in indices {
            if let Some(Formatting::Element { node, .. }) = self.formatting.get(index) {
                let node = *node;
                self.count_formatting_node(node, false);
            }
        }
        self.spend(self.formatting.len());
        let mut index = 0usize;
        self.formatting.retain(|_| {
            let keep = !indices.contains(&index);
            index = index.saturating_add(1);
            keep
        });
    }

    /// Fügt einen Eintrag an `index` ein, hinter dem Ende angehängt.
    fn formatting_insert(&mut self, index: usize, entry: Formatting) {
        let index = index.min(self.formatting.len());
        self.spend(self.formatting.len().saturating_sub(index));
        self.count_formatting(&entry, true);
        self.formatting.insert(index, entry);
    }

    /// Ersetzt den Eintrag an `index`.
    fn formatting_replace(&mut self, index: usize, entry: Formatting) {
        if index >= self.formatting.len() {
            return;
        }
        self.count_formatting(&entry, true);
        if let Some(slot) = self.formatting.get_mut(index) {
            let old = std::mem::replace(slot, entry);
            self.count_formatting(&old, false);
        }
    }

    /// Die Liste vom Ende her, mit der Stelle jedes Eintrags; jeder
    /// gelesene Eintrag zählt als Schritt.
    fn formatting_from_end(&self) -> impl Iterator<Item = (usize, &Formatting)> + '_ {
        self.formatting
            .iter()
            .enumerate()
            .rev()
            .inspect(|_| self.spend(1))
    }

    /// Die Stelle des letzten Eintrags für `node`; ohne Suche, wenn der
    /// Knoten nicht in der Liste steht.
    fn formatting_index(&self, node: NodeId) -> Option<usize> {
        if !self.formatting_nodes.contains_key(&node) {
            return None;
        }
        self.formatting_from_end()
            .find(|(_, entry)| matches!(entry, Formatting::Element { node: element, .. } if *element == node))
            .map(|(index, _)| index)
    }

    /// Wo die Einträge nach der letzten Marke beginnen.
    fn formatting_start(&self) -> usize {
        self.formatting_from_end()
            .find(|(_, entry)| matches!(entry, Formatting::Marker))
            .map_or(0, |(index, _)| index.saturating_add(1))
    }

    /// „Push onto the list of active formatting elements“: Stehen nach der
    /// letzten Marke schon drei gleiche Einträge, geht der früheste.
    fn push_formatting(&mut self, node: NodeId, tag: Tag) {
        let mut same = 0usize;
        let mut earliest = None;
        for (index, entry) in self.formatting_from_end() {
            match entry {
                Formatting::Marker => break,
                Formatting::Element { tag: other, .. } if self.same_token(other, &tag) => {
                    same = same.saturating_add(1);
                    earliest = Some(index);
                }
                Formatting::Element { .. } => {}
            }
        }
        if same >= 3
            && let Some(earliest) = earliest
        {
            self.formatting_remove(earliest);
        }
        self.formatting_push(Formatting::Element { node, tag });
    }

    /// Gleicher Name und gleiche Attribute, in beliebiger Reihenfolge (für
    /// die „Noah's Ark“-Regel); jedes weitere verglichene Attribut zählt
    /// als Schritt. Der Tokenizer verwirft doppelte Attributnamen.
    fn same_token(&self, a: &Tag, b: &Tag) -> bool {
        if a.name != b.name || a.attributes.len() != b.attributes.len() {
            return false;
        }
        self.spend(a.attributes.len().saturating_sub(1));
        if a.attributes.iter().zip(&b.attributes).all(|(a, b)| a == b) {
            return true;
        }
        // Meist fehlt schon das erste Attribut; erst sonst lohnt die Menge.
        let Some(first) = a.attributes.first() else {
            return true;
        };
        if !b.attributes.contains(first) {
            return false;
        }
        let values: BTreeMap<&DomString, &DomString> = b
            .attributes
            .iter()
            .map(|attribute| (&attribute.name, &attribute.value))
            .collect();
        a.attributes
            .iter()
            .all(|attribute| values.get(&attribute.name) == Some(&&attribute.value))
    }

    /// Eine Marke oder ein Element, das noch im Stapel steht.
    fn is_marker_or_open(&self, index: usize) -> bool {
        self.spend(1);
        match self.formatting.get(index) {
            Some(Formatting::Element { node, .. }) => self.is_open(*node),
            Some(Formatting::Marker) | None => true,
        }
    }

    /// „Reconstruct the active formatting elements“
    fn reconstruct_formatting(&mut self) {
        let Some(last) = self.formatting.len().checked_sub(1) else {
            return;
        };
        if self.is_marker_or_open(last) {
            return;
        }
        // Rewind
        let mut index = last;
        while let Some(previous) = index.checked_sub(1) {
            if self.is_marker_or_open(previous) {
                break;
            }
            index = previous;
        }
        // Advance und Create
        while let Some(Formatting::Element { tag, .. }) = self.formatting.get(index) {
            let tag = tag.clone();
            let element = self.insert_html_element(&tag);
            self.formatting_replace(index, Formatting::Element { node: element, tag });
            if index >= last {
                break;
            }
            index = index.saturating_add(1);
        }
    }

    /// „Clear the list of active formatting elements up to the last marker“
    fn clear_formatting_to_marker(&mut self) {
        while let Some(entry) = self.formatting_pop() {
            if matches!(entry, Formatting::Marker) {
                break;
            }
        }
    }

    // Knoten anlegen und einfügen

    /// „Appropriate place for inserting a node“, ohne Stapel kein Ort.
    fn appropriate_place(&self, override_target: Option<NodeId>) -> Option<Location> {
        let target = match override_target {
            Some(target) => target,
            None => self.current_node()?,
        };
        self.appropriate_place_for(target, self.foster_parenting)
    }

    /// „Appropriate place for inserting a node“ mit dem Ziel `target` und
    /// dem Zustand von *foster parenting*.
    fn appropriate_place_for(&self, target: NodeId, foster_parenting: bool) -> Option<Location> {
        let mut parent = target;
        let mut before = None;
        if foster_parenting
            && matches!(
                self.html_name(target),
                Some("table" | "tbody" | "tfoot" | "thead" | "tr")
            )
        {
            let last = if self.has_open_html("template") || self.has_open_html("table") {
                self.open_from_top()
                    .find(|&(_, node)| matches!(self.html_name(node), Some("template" | "table")))
                    .map(|(index, _)| index)
            } else {
                None
            };
            let Some(last) = last else {
                return Some(Location {
                    parent: *self.open.first()?,
                    before: None,
                });
            };
            let node = *self.open.get(last)?;
            if self.is_html(node, "template") {
                parent = node;
            } else if let Some(table_parent) = self.document.parent(node) {
                parent = table_parent;
                before = Some(node);
            } else {
                parent = *self.open.get(last.checked_sub(1)?)?;
            }
        }
        if !self.is_html(parent, "template") {
            return Some(Location { parent, before });
        }
        // Ohne Patchen ist die *insertion target* eines `template` null.
        Some(Location {
            parent: self.document.template_contents(parent)?,
            before: None,
        })
    }

    /// „Adjusted insertion location“
    fn adjusted_location(&self, location: Option<Location>) -> Option<Location> {
        let location = match location {
            Some(location) => location,
            None => self.appropriate_place(None)?,
        };
        Some(
            self.redirects
                .get(&location.parent)
                .copied()
                .unwrap_or(location),
        )
    }

    fn document_location(&self) -> Location {
        Location {
            parent: self.document_node,
            before: None,
        }
    }

    fn is_document_with_element(&self, node: NodeId) -> bool {
        self.document.kind(node) == Some(NodeKind::Document)
            && self
                .document
                .children(node)
                .any(|child| self.document.kind(child) == Some(NodeKind::Element))
    }

    /// „Create an element for the token“. Mit `adjust_foreign` werden
    /// vorher die Attribute nach „adjust foreign attributes“ in ihre
    /// Namensräume gelegt. Das Attribut `is` wird der *is value*, in jedem
    /// Namensraum. Ein Custom Element mit Konstruktor wird vorher ein
    /// Platzhalter ([`TreeBuilder::insert_placeholder`]); was hier
    /// entsteht, wird beim Fragment-Parsing ein Kandidat für ein Upgrade,
    /// sonst beim Einfügen ins Dokument.
    fn create_element_for_token(
        &mut self,
        tag: &Tag,
        namespace: Namespace,
        adjust_foreign: bool,
    ) -> NodeId {
        let attributes = tag
            .attributes
            .iter()
            .map(|attribute| {
                if adjust_foreign {
                    foreign::adjust_foreign_attribute(attribute)
                } else {
                    dom::Attribute::new(attribute.name.clone(), attribute.value.clone())
                }
            })
            .collect();
        let element = self
            .document
            .create_element(Some(namespace), tag.name.clone(), attributes);
        if let Some(is) = tag.attribute("is") {
            self.document.set_is_value(element, Some(is.clone()));
        }
        // *create an element* ohne *synchronous custom elements flag*
        // reiht das Upgrade eines Elements mit Definition gleich ein.
        if self.context.is_some() {
            self.document.note_custom_element_candidate(element);
        }
        let mut errors = 0;
        if let Some(created) = self.document.element(element) {
            let xmlns = |prefix: Option<&str>, local_name: &str| {
                created.attributes.iter().find(|attribute| {
                    attribute.namespace == Some(Namespace::Xmlns)
                        && attribute.prefix.as_ref().map(|prefix| prefix.as_ascii())
                            == prefix.map(Some)
                        && attribute.local_name == *local_name
                })
            };
            let differs = |attribute: &dom::Attribute, namespace: Namespace| {
                namespace.url().is_some_and(|url| attribute.value != *url)
            };
            if xmlns(None, "xmlns").is_some_and(|attribute| differs(attribute, namespace)) {
                errors += 1;
            }
            if xmlns(Some("xmlns"), "xlink")
                .is_some_and(|attribute| differs(attribute, Namespace::XLink))
            {
                errors += 1;
            }
        }
        for _ in 0..errors {
            self.parse_error();
        }
        if namespace == Namespace::MathMl
            && tag.name == "annotation-xml"
            && tag.attribute("encoding").is_some_and(is_html_encoding)
        {
            self.integration_points.insert(element);
        }
        element
    }

    /// „Insert an element at the adjusted insertion location“
    fn insert_element_at(&mut self, element: NodeId, location: Option<Location>) {
        let Some(Location { parent, before }) = self.adjusted_location(location) else {
            return;
        };
        if self.document.parent(element).is_some()
            || self
                .document
                .is_host_including_inclusive_ancestor(element, parent)
            || self.is_document_with_element(parent)
        {
            return;
        }
        // „Create an element for the token“: Ein formularzugeordnetes
        // Element gehört dem `form`, auf das der Zeiger zeigt, außer in
        // Template-Inhalten und Fragmenten.
        if let Some(form) = self.form
            && self.context.is_none()
            && !self.parsing_template_contents()
        {
            self.document.set_parser_form_owner(element, form, parent);
        }
        let inserted = self.document.insert_before(parent, element, before);
        debug_assert!(inserted.is_ok(), "Einfügen nach dem Standard gültig");
    }

    /// „Insert a foreign element“. Für ein Custom Element mit Konstruktor
    /// kommt ein Platzhalter auf den Stapel ([`TreeBuilder::insert_placeholder`]).
    fn insert_foreign_element(
        &mut self,
        tag: &Tag,
        namespace: Namespace,
        adjust_foreign: bool,
    ) -> NodeId {
        if let Some(placeholder) = self.insert_placeholder(tag, namespace) {
            self.push_open(placeholder);
            return placeholder;
        }
        let element = self.create_element_for_token(tag, namespace, adjust_foreign);
        self.insert_element_at(element, None);
        self.push_open(element);
        element
    }

    /// *create an element for a token* mit *will execute script*: beim
    /// Parsen eines Dokuments mit Pausen an Verbindungen, ohne
    /// Fragment-Kontext, für ein Start-Tag im HTML-Namensraum, wenn die
    /// Registry des Dokuments an der Einfügestelle eine Definition hat. Dann
    /// entsteht nur ein Platzhalter ohne Attribute, noch nicht eingefügt;
    /// das Element legt der Aufrufer nach dem Token an ([`PendingElement`]).
    /// Sonst `None`.
    fn insert_placeholder(&mut self, tag: &Tag, namespace: Namespace) -> Option<NodeId> {
        if !self.pause_at_connections || self.context.is_some() || namespace != Namespace::Html {
            return None;
        }
        let target = self.current_node()?;
        let Location { parent, .. } = self.adjusted_location(None)?;
        let document = self.document.document_of(parent);
        let is = tag.attribute("is");
        if !self.document.has_custom_element_definition(
            document,
            Some(Namespace::Html),
            &tag.name,
            is,
        ) {
            return None;
        }
        let node =
            self.document
                .create_element(Some(Namespace::Html), tag.name.clone(), Vec::new());
        if let Some(is) = is {
            self.document.set_is_value(node, Some(is.clone()));
        }
        // Wie in [`TreeBuilder::insert_element_at`]: nicht in
        // Template-Inhalten; einen Fragment-Kontext gibt es hier nicht.
        let form = self.form.filter(|_| !self.parsing_template_contents());
        let attributes = tag
            .attributes
            .iter()
            .map(|attribute| dom::Attribute::new(attribute.name.clone(), attribute.value.clone()))
            .collect();
        self.placeholders.push_back(Placeholder {
            element: PendingElement {
                document,
                parser_document: self.document_node,
                local_name: tag.name.clone(),
                is: is.cloned(),
                attributes,
            },
            node,
            target,
            foster_parenting: self.foster_parenting,
            form,
        });
        Some(node)
    }

    /// Setzt alle wartenden Platzhalter ohne Konstruktor ein.
    fn place_all(&mut self) {
        while !self.placeholders.is_empty() {
            self.place_next(None);
        }
    }

    /// Setzt `element` für den ersten wartenden Platzhalter ein, ohne
    /// Element den Platzhalter selbst mit den Attributen des Tokens
    /// ([`DocumentParser::place_custom_element`]). Eingefügt wird nach
    /// *insert an element at the adjusted insertion location*, mit dem Ort
    /// neu bestimmt, weil der Konstruktor den Baum ändern konnte.
    fn place_next(&mut self, element: Option<NodeId>) {
        let Some(Placeholder {
            element: pending,
            node: stand_in,
            target,
            foster_parenting,
            form,
        }) = self.placeholders.pop_front()
        else {
            return;
        };
        let node = match element {
            Some(element) => {
                self.replace_placeholder(stand_in, element);
                element
            }
            None => {
                for attribute in pending.attributes {
                    let units =
                        dom::attribute_units(&attribute).saturating_add(dom::ATTRIBUTE_UNITS);
                    self.document.append_attribute(stand_in, attribute);
                    let bytes = u64::try_from(units).unwrap_or(u64::MAX).saturating_mul(2);
                    self.created = self.created.saturating_add(bytes);
                    self.grown = self.grown.saturating_add(units);
                }
                stand_in
            }
        };
        let target = self.replaced.get(&target).copied().unwrap_or(target);
        let location = self
            .appropriate_place_for(target, foster_parenting)
            .and_then(|location| self.adjusted_location(Some(location)));
        if let Some(Location { parent, before }) = location
            && self.document.parent(node).is_none()
            && !self
                .document
                .is_host_including_inclusive_ancestor(node, parent)
            && !self.is_document_with_element(parent)
            && before.is_none_or(|before| self.document.parent(before) == Some(parent))
        {
            if let Some(form) = form {
                let form = self.replaced.get(&form).copied().unwrap_or(form);
                self.document.set_parser_form_owner(node, form, parent);
            }
            let inserted = self.document.insert_before(parent, node, before);
            debug_assert!(inserted.is_ok(), "Einfügen nach den Prüfungen gültig");
        }
        // Was im Platzhalter entstand, etwa Text nach dem Wiederherstellen
        // der Formatierungselemente, kommt danach ins Element.
        if node != stand_in {
            while let Some(child) = self.document.first_child(stand_in) {
                if self.document.append(node, child).is_err() {
                    break;
                }
            }
        }
        if self.placeholders.is_empty() {
            self.replaced.clear();
        }
    }

    /// Das Element `element` tritt an die Stelle des Platzhalters
    /// `placeholder`: im Stapel, in der Liste aktiver
    /// Formatierungselemente, in den Zeigern auf `head` und `form` und in
    /// den Umleitungen.
    fn replace_placeholder(&mut self, placeholder: NodeId, element: NodeId) {
        while let Some(index) = self.open_position(placeholder) {
            self.replace_open_at(index, element);
        }
        while let Some(index) = self.formatting_index(placeholder)
            && let Some(Formatting::Element { tag, .. }) = self.formatting.get(index).cloned()
        {
            self.formatting_replace(index, Formatting::Element { node: element, tag });
        }
        if self.head == Some(placeholder) {
            self.head = Some(element);
        }
        if self.form == Some(placeholder) {
            self.form = Some(element);
        }
        if let Some(location) = self.redirects.remove(&placeholder) {
            self.redirects.insert(element, location);
        }
        for location in self.redirects.values_mut() {
            if location.parent == placeholder {
                location.parent = element;
            }
            if location.before == Some(placeholder) {
                location.before = Some(element);
            }
        }
        self.replaced.insert(placeholder, element);
    }

    /// „Insert an HTML element“
    fn insert_html_element(&mut self, tag: &Tag) -> NodeId {
        self.insert_foreign_element(tag, Namespace::Html, false)
    }

    /// „Insert a character“
    fn insert_character(&mut self, c: CodePoint) {
        let Some(Location { parent, before }) = self.adjusted_location(None) else {
            return;
        };
        if self.document.kind(parent) == Some(NodeKind::Document) {
            return;
        }
        let previous = match before {
            Some(before) => self.document.previous_sibling(before),
            None => self.document.last_child(parent),
        };
        if let Some(previous) = previous
            && self.document.kind(previous) == Some(NodeKind::Text)
        {
            self.document.append_data(previous, c);
            self.count_growth(previous, if c.value() > 0xFFFF { 2 } else { 1 });
            return;
        }
        let mut data = DomString::new();
        data.push_code_point(c);
        let text = self.document.create_text(data);
        let inserted = self.document.insert_before(parent, text, before);
        debug_assert!(inserted.is_ok(), "Einfügen nach dem Standard gültig");
    }

    /// „Insert a comment“
    fn insert_comment(&mut self, data: DomString, location: Option<Location>) {
        let Some(Location { parent, before }) = self.adjusted_location(location) else {
            return;
        };
        let comment = self.document.create_comment(data);
        let inserted = self.document.insert_before(parent, comment, before);
        debug_assert!(inserted.is_ok(), "Einfügen nach dem Standard gültig");
    }

    /// „Insert a processing instruction“
    fn insert_processing_instruction(
        &mut self,
        target: DomString,
        data: DomString,
        location: Option<Location>,
    ) {
        let Some(Location { parent, before }) = self.adjusted_location(location) else {
            return;
        };
        let instruction = self.document.create_processing_instruction(target, data);
        let inserted = self.document.insert_before(parent, instruction, before);
        debug_assert!(inserted.is_ok(), "Einfügen nach dem Standard gültig");
    }

    /// „Generic raw text element parsing algorithm“ und „generic RCDATA
    /// element parsing algorithm“
    fn parse_text_element(&mut self, tag: &Tag, state: TokenizerState) {
        self.insert_html_element(tag);
        self.tokenizer.set_state(state);
        self.original_mode = self.mode;
        self.mode = Mode::Text;
    }

    // Der Adoption-Agency-Algorithmus

    /// „The adoption agency algorithm“ für ein Token namens `subject`.
    fn adoption_agency(&mut self, subject: &DomString) {
        if let Some(current) = self.current_node()
            && self.is_html_named(current, subject)
            && self.formatting_index(current).is_none()
        {
            self.pop();
            return;
        }
        for _ in 0..8 {
            let start = self.formatting_start();
            let found = self
                .formatting_from_end()
                .take_while(|&(index, _)| index >= start)
                .find_map(|(index, entry)| match entry {
                    Formatting::Element { node, .. } if self.is_html_named(*node, subject) => {
                        Some((index, *node))
                    }
                    _ => None,
                });
            let Some((formatting_index, formatting_element)) = found else {
                self.any_other_end_tag(subject);
                return;
            };
            let Some(formatting_position) = self.open_position(formatting_element) else {
                self.parse_error();
                self.formatting_remove(formatting_index);
                return;
            };
            if !self.in_scope(Scope::Default, |node| node == formatting_element) {
                self.parse_error();
                return;
            }
            if self.current_node() != Some(formatting_element) {
                self.parse_error();
            }
            let furthest = self
                .open
                .iter()
                .enumerate()
                .skip(formatting_position.saturating_add(1))
                .inspect(|_| self.spend(1))
                .find(|(_, node)| self.is_special(**node))
                .map(|(index, node)| (index, *node));
            let Some((furthest_position, furthest_block)) = furthest else {
                self.pop_to(formatting_position);
                self.formatting_remove(formatting_index);
                return;
            };
            let Some(&common_ancestor) = formatting_position
                .checked_sub(1)
                .and_then(|index| self.open.get(index))
            else {
                return;
            };
            // Das Lesezeichen: `None` steht für den Platz des
            // Formatierungselements, sonst „direkt hinter diesem Element“.
            let mut bookmark: Option<NodeId> = None;
            let mut last_node = furthest_block;
            let mut position = furthest_position;
            let mut inner = 0;
            // Was die innere Schleife aus Liste und Stapel nimmt, geht erst
            // nach ihr auf einmal; bis dahin bleiben die Stellen gleich.
            // Die Schleife liest nur Stellen unter denen, die sie nimmt.
            let mut dropped = BTreeSet::new();
            let mut removed = BTreeSet::new();
            loop {
                inner += 1;
                let Some(above) = position.checked_sub(1) else {
                    break;
                };
                position = above;
                self.spend(1);
                let Some(&node) = self.open.get(position) else {
                    break;
                };
                if node == formatting_element {
                    break;
                }
                let mut entry = self.formatting_index(node);
                if inner > 3
                    && let Some(index) = entry
                {
                    dropped.insert(index);
                    entry = None;
                }
                let Some(index) = entry else {
                    removed.insert(position);
                    continue;
                };
                let Some(Formatting::Element { tag, .. }) = self.formatting.get(index) else {
                    break;
                };
                let tag = tag.clone();
                let element = self.create_element_for_token(&tag, Namespace::Html, false);
                self.formatting_replace(index, Formatting::Element { node: element, tag });
                self.replace_open_at(position, element);
                if bookmark.is_none() {
                    bookmark = Some(element);
                }
                let appended = self.document.append(element, last_node);
                debug_assert!(appended.is_ok(), "Einfügen nach dem Standard gültig");
                last_node = element;
            }
            self.formatting_remove_all(&dropped);
            self.remove_open_all(&removed);
            let place = self.appropriate_place(Some(common_ancestor));
            let Some(Location {
                parent: target,
                before,
            }) = self.adjusted_location(place)
            else {
                return;
            };
            self.document.remove(last_node);
            if !self
                .document
                .is_host_including_inclusive_ancestor(last_node, target)
                && !self.is_document_with_element(target)
                && before.is_none_or(|before| self.document.parent(before) == Some(target))
            {
                let inserted = self.document.insert_before(target, last_node, before);
                debug_assert!(inserted.is_ok(), "Einfügen nach dem Standard gültig");
            }
            let Some(index) = self.formatting_index(formatting_element) else {
                return;
            };
            let Some(Formatting::Element { tag, .. }) = self.formatting.get(index) else {
                return;
            };
            let tag = tag.clone();
            let new_element = self.create_element_for_token(&tag, Namespace::Html, false);
            self.formatting_remove(index);
            let insert_at = match bookmark {
                None => Some(index),
                Some(node) => self
                    .formatting_index(node)
                    .map(|index| index.saturating_add(1)),
            };
            let entry = Formatting::Element {
                node: new_element,
                tag,
            };
            match insert_at {
                Some(at) if at <= self.formatting.len() => self.formatting_insert(at, entry),
                _ => self.formatting_push(entry),
            }
            self.remove_from_stack(formatting_element);
            let below = self
                .open_position(furthest_block)
                .map_or(self.open.len(), |index| index.saturating_add(1));
            self.insert_open_at(below, new_element);
            while let Some(child) = self.document.first_child(furthest_block) {
                if self.document.append(new_element, child).is_err() {
                    break;
                }
            }
            if let Some(Location { parent, before }) = self.adjusted_location(Some(Location {
                parent: furthest_block,
                before: None,
            })) {
                let inserted = self.document.insert_before(parent, new_element, before);
                debug_assert!(inserted.is_ok(), "Einfügen nach dem Standard gültig");
            }
            let mut below = self
                .open_position(new_element)
                .and_then(|index| index.checked_add(1));
            while let Some(index) = below
                && let Some(&node) = self.open.get(index)
                && self.redirects.contains_key(&node)
            {
                self.spend(1);
                if let Some(location) = self.adjusted_location(Some(Location {
                    parent: new_element,
                    before: None,
                })) {
                    self.redirects.insert(node, location);
                }
                below = index.checked_add(1);
            }
        }
    }

    /// „Any other end tag“ in „in body“. Ist kein Element des Namens offen,
    /// endet die Schleife am obersten besonderen Element oder ohne Fehler am
    /// Boden des Stapels; das sagen die Zählungen ohne Suche.
    fn any_other_end_tag(&mut self, name: &DomString) {
        if !self.may_have_open_named(name) {
            if self.open_count.special > 0 {
                self.parse_error();
            }
            return;
        }
        let mut index = self.open.len();
        while let Some(previous) = index.checked_sub(1) {
            index = previous;
            self.spend(1);
            let Some(&node) = self.open.get(index) else {
                return;
            };
            if self.is_html_named(node, name) {
                self.generate_implied_end_tags(name.as_ascii());
                if self.current_node() != Some(node) {
                    self.parse_error();
                }
                self.pop_to(index);
                return;
            }
            if self.is_special(node) {
                self.parse_error();
                return;
            }
        }
    }
}
