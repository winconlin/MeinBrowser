//! `script`-Elemente (HTML, Abschnitt 4.12.1.1): *prepare the script
//! element*, soweit es ohne Netzwerk geht.
//!
//! Der Parser hält am Ende jedes HTML-`script` an
//! ([`mb_html::DocumentParser`]); die Seite ruft dann [`prepare`] und führt
//! aus, was es ergibt. Fügen Skripte ein `script` ein oder ändern seine
//! Kinder, meldet das Dokument es ([`Document::take_post_connection`]),
//! und `super::inserted` bereitet es vor. Die Merkmale *already started*,
//! *parser-inserted* und *force async* hält das Dokument
//! ([`mb_dom::ScriptFlags`]). Lokale Dateien liegen sofort vor, also ist ein
//! externes Skript immer gleich bereit (*ready to be parser-executed*).

#![forbid(unsafe_code)]

use mb_dom::{Document, Element, NodeId, NodeKind};
use mb_encoding::Encoding;
use mb_url::Url;

/// Die JavaScript-MIME-Typen (MIME Sniffing, *JavaScript MIME type*).
const JAVASCRIPT_TYPES: [&str; 16] = [
    "application/ecmascript",
    "application/javascript",
    "application/x-ecmascript",
    "application/x-javascript",
    "text/ecmascript",
    "text/javascript",
    "text/javascript1.0",
    "text/javascript1.1",
    "text/javascript1.2",
    "text/javascript1.3",
    "text/javascript1.4",
    "text/javascript1.5",
    "text/jscript",
    "text/livescript",
    "text/x-ecmascript",
    "text/x-javascript",
];

/// Die Art eines `script`-Elements (*the script's type*).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ScriptType {
    Classic,
    Module,
    ImportMap,
}

/// Wann ein externes klassisches Skript oder ein Modulskript läuft.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Timing {
    /// Es hält den Parser an (*pending parsing-blocking script*) und läuft,
    /// sobald es geladen ist, also hier gleich.
    Blocking,
    /// Nach dem Parsen in Dokumentreihenfolge (`defer` und jedes
    /// Modulskript ohne `async`, *list of scripts that will execute when
    /// the document has finished parsing*).
    Defer,
    /// Sobald es geladen ist, in einer eigenen Task (`async`, *set of
    /// scripts that will execute as soon as possible*).
    Async,
    /// Ein Skript, das kein Parser eingefügt hat, ohne `async` und ohne
    /// *force async*: in der Reihenfolge des Einfügens, jedes in einer
    /// eigenen Task (*list of scripts that will execute in order as soon
    /// as possible*). Weil Dateien sofort geladen sind, ist das die
    /// Reihenfolge der Warteschlange, wie bei [`Timing::Async`].
    InOrder,
}

/// Was *prepare the script element* für ein Element ergibt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Prepared {
    /// Das Element läuft nicht: leer, nicht im Dokument, ein Datenblock,
    /// `nomodule` oder ein altes `for`/`event`, das nicht passt.
    Skip,
    /// Ein eingebettetes klassisches Skript mit seinem Quelltext; es läuft
    /// sofort.
    Inline(Vec<u16>),
    /// Ein externes klassisches Skript. `encoding` kommt aus `charset`.
    External {
        url: Url,
        encoding: Option<Encoding>,
        timing: Timing,
    },
    /// Ein Modulskript; `timing` ist [`Timing::Defer`] oder
    /// [`Timing::Async`].
    Module {
        source: ModuleSource,
        timing: Timing,
    },
    /// Eine eingebettete Importmap mit ihrem Text; sie gilt sofort.
    ImportMap(Vec<u16>),
    /// `src` ist leer oder keine URL, oder eine Importmap hat `src`: Der
    /// Standard feuert dann `error` am Element.
    Error(String),
}

/// Woher ein Modulskript kommt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ModuleSource {
    Inline(Vec<u16>),
    External(Url),
}

/// *prepare the script element* für ein HTML-`script` mit `base` als
/// Basis-URL des Dokuments; `scripting` sagt, ob sein Dokument einen
/// Browsing-Kontext hat. Setzt die Merkmale des Elements, wie der Standard
/// es verlangt; was ausgeführt wird, entscheidet der Aufrufer nach dem
/// Ergebnis.
pub(crate) fn prepare(
    document: &mut Document,
    node: NodeId,
    base: &Url,
    scripting: bool,
) -> Prepared {
    let Some(mut flags) = document.script_flags(node) else {
        return Prepared::Skip;
    };
    if flags.already_started {
        return Prepared::Skip;
    }
    // *parser document* fällt weg, solange das Skript nicht läuft; so kann
    // ein anderes Skript es später ändern und starten, dann wie mit `async`.
    let parser_inserted = flags.parser_inserted;
    let Some(element) = document.element(node) else {
        return Prepared::Skip;
    };
    let asynchronous = element.attribute("async").is_some();
    flags.parser_inserted = false;
    if parser_inserted && !asynchronous {
        flags.force_async = true;
    }
    document.set_script_flags(node, flags);
    // Kein Quelltext und kein `src`, oder nicht im Dokument.
    let source = child_text_units(document, node);
    let Some(element) = document.element(node) else {
        return Prepared::Skip;
    };
    let src = element.attribute("src").cloned();
    if src.is_none() && source.is_empty() {
        return Prepared::Skip;
    }
    if !document.is_connected(node) {
        return Prepared::Skip;
    }
    let Some(kind) = script_type(element) else {
        return Prepared::Skip;
    };
    let nomodule = element.attribute("nomodule").is_some();
    let defer = element.attribute("defer").is_some();
    let legacy_event = legacy_event_matches(element);
    // Die Kodierung aus `charset`.
    let encoding = element
        .attribute("charset")
        .and_then(|label| Encoding::for_label(label.to_string_lossy().as_bytes()));
    // Ab hier ist das Skript gestartet, auch wenn es nicht läuft.
    if parser_inserted {
        flags.parser_inserted = true;
        flags.force_async = false;
    }
    flags.already_started = true;
    flags.preparation_document = document.node_document(node);
    document.set_script_flags(node, flags);
    // Skripte laufen nur in Dokumenten mit Fenster; in den anderen ohne
    // Browsing-Kontext sind sie abgeschaltet (*scripting is disabled*).
    if !scripting {
        return Prepared::Skip;
    }
    // `nomodule` und das alte `for`/`event` gelten nur für klassische
    // Skripte.
    if kind == ScriptType::Classic && (nomodule || !legacy_event) {
        return Prepared::Skip;
    }
    let timing = timing(
        kind,
        asynchronous || flags.force_async,
        parser_inserted,
        defer,
    );
    // Mit `src`.
    if let Some(src) = src {
        if kind == ScriptType::ImportMap {
            return Prepared::Error("Skript nicht geladen: Importmap mit src".to_owned());
        }
        let src = src.to_string_lossy();
        if src.is_empty() {
            return Prepared::Error("Skript nicht geladen: src ist leer".to_owned());
        }
        let Ok(url) = Url::parse(&src, Some(base)) else {
            return Prepared::Error(format!("Skript nicht geladen: src ist keine URL: {src}"));
        };
        if kind == ScriptType::Module {
            return Prepared::Module {
                source: ModuleSource::External(url),
                timing,
            };
        }
        return Prepared::External {
            url,
            encoding,
            timing,
        };
    }
    // Ohne `src` läuft ein klassisches Skript sofort; `defer` und `async`
    // gelten hier nur für Module.
    match kind {
        ScriptType::Classic => Prepared::Inline(source),
        ScriptType::Module => Prepared::Module {
            source: ModuleSource::Inline(source),
            timing,
        },
        ScriptType::ImportMap => Prepared::ImportMap(source),
    }
}

/// Wann ein externes klassisches Skript oder ein Modulskript läuft: mit
/// `async` oder *force async* sobald es geht, ohne Parser in der
/// Reihenfolge des Einfügens, sonst nach dem Parsen (mit `defer` und jedes
/// Modul) oder gleich, und dann hält es den Parser an.
fn timing(kind: ScriptType, asynchronous: bool, parser_inserted: bool, defer: bool) -> Timing {
    if asynchronous {
        Timing::Async
    } else if !parser_inserted {
        Timing::InOrder
    } else if defer || kind == ScriptType::Module {
        Timing::Defer
    } else {
        Timing::Blocking
    }
}

/// Die Art eines `script`-Elements nach seinen Attributen `type` und
/// `language`; `None` für einen Block mit Daten, den
/// der Browser nicht ausführt.
pub(crate) fn script_type(element: &Element) -> Option<ScriptType> {
    let type_string = match element.attribute("type") {
        Some(value) if value.is_empty() => return Some(ScriptType::Classic),
        Some(value) => value.to_string_lossy(),
        None => match element.attribute("language") {
            Some(value) if !value.is_empty() => format!("text/{}", value.to_string_lossy()),
            _ => return Some(ScriptType::Classic),
        },
    };
    let type_string = trim_ascii_whitespace(&type_string);
    if JAVASCRIPT_TYPES
        .iter()
        .any(|known| known.eq_ignore_ascii_case(type_string))
    {
        Some(ScriptType::Classic)
    } else if type_string.eq_ignore_ascii_case("module") {
        Some(ScriptType::Module)
    } else if type_string.eq_ignore_ascii_case("importmap") {
        Some(ScriptType::ImportMap)
    } else {
        None
    }
}

/// Hat ein klassisches Skript `for` und `event`, läuft es nur
/// mit `for="window"` und `event="onload"` oder `event="onload()"`, ohne
/// Rücksicht auf Groß- und Kleinschreibung und Leerraum am Rand.
fn legacy_event_matches(element: &Element) -> bool {
    let (Some(for_), Some(event)) = (element.attribute("for"), element.attribute("event")) else {
        return true;
    };
    let for_ = for_.to_string_lossy();
    let event = event.to_string_lossy();
    let event = trim_ascii_whitespace(&event);
    trim_ascii_whitespace(&for_).eq_ignore_ascii_case("window")
        && (event.eq_ignore_ascii_case("onload") || event.eq_ignore_ascii_case("onload()"))
}

/// Ohne ASCII-Leerraum (Infra) an Anfang und Ende.
fn trim_ascii_whitespace(text: &str) -> &str {
    text.trim_matches(|c: char| matches!(c, '\u{9}' | '\u{A}' | '\u{C}' | '\u{D}' | ' '))
}

/// *child text content* als UTF-16, ohne Verlust bei einzelnen Surrogaten;
/// CDATA-Abschnitte sind Textknoten.
fn child_text_units(document: &Document, node: NodeId) -> Vec<u16> {
    document
        .children(node)
        .filter(|&child| {
            matches!(
                document.kind(child),
                Some(NodeKind::Text | NodeKind::CdataSection)
            )
        })
        .filter_map(|child| document.data(child))
        .flat_map(|data| data.code_units())
        .collect()
}
