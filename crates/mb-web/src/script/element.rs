//! `script`-Elemente, die der Parser einfügt (HTML, Abschnitt 4.12.1.1):
//! *prepare the script element*, soweit es ohne Netzwerk und ohne
//! DOM-Bindings geht.
//!
//! Der Parser hält am Ende jedes HTML-`script` an
//! ([`mb_html::DocumentParser`]); die Seite ruft dann [`prepare`] und führt
//! aus, was es ergibt. Weil der Parser jedes Element nur einmal meldet,
//! braucht es die Flags *already started* und *parser document* erst, wenn
//! Skripte Elemente selbst einfügen (Schritt 17d). Lokale Dateien liegen
//! sofort vor, also ist ein externes Skript immer gleich bereit (*ready to
//! be parser-executed*).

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

/// *prepare the script element* für ein HTML-`script`,
/// das der Parser gerade eingefügt hat, mit `base` als Basis-URL des
/// Dokuments.
pub(crate) fn prepare(document: &Document, node: NodeId, base: &Url) -> Prepared {
    let Some(element) = document.element(node) else {
        return Prepared::Skip;
    };
    // Kein Quelltext und kein `src`, oder nicht im Dokument.
    let source = child_text_units(document, node);
    let src = element.attribute("src");
    if src.is_none() && source.is_empty() {
        return Prepared::Skip;
    }
    if !document.is_connected(node) {
        return Prepared::Skip;
    }
    let Some(kind) = script_type(element) else {
        return Prepared::Skip;
    };
    // `nomodule` gilt nur für klassische Skripte.
    if kind == ScriptType::Classic && element.attribute("nomodule").is_some() {
        return Prepared::Skip;
    }
    // Das alte `for`/`event`.
    if kind == ScriptType::Classic && !legacy_event_matches(element) {
        return Prepared::Skip;
    }
    // Die Kodierung aus `charset`.
    let encoding = element
        .attribute("charset")
        .and_then(|label| Encoding::for_label(label.to_string_lossy().as_bytes()));
    // Mit `src`.
    if let Some(src) = src {
        if kind == ScriptType::ImportMap {
            return Prepared::Error("Importmap mit src".to_owned());
        }
        let src = src.to_string_lossy();
        if src.is_empty() {
            return Prepared::Error("src ist leer".to_owned());
        }
        let Ok(url) = Url::parse(&src, Some(base)) else {
            return Prepared::Error(format!("src ist keine URL: {src}"));
        };
        // Ein Element aus dem Parser hat nie *force async*.
        let asynchronous = element.attribute("async").is_some();
        if kind == ScriptType::Module {
            return Prepared::Module {
                source: ModuleSource::External(url),
                timing: module_timing(asynchronous),
            };
        }
        let timing = if asynchronous {
            Timing::Async
        } else if element.attribute("defer").is_some() {
            Timing::Defer
        } else {
            Timing::Blocking
        };
        return Prepared::External {
            url,
            encoding,
            timing,
        };
    }
    // Ohne `src`. `defer` und `async` gelten hier nur für Module.
    match kind {
        ScriptType::Classic => Prepared::Inline(source),
        ScriptType::Module => Prepared::Module {
            source: ModuleSource::Inline(source),
            timing: module_timing(element.attribute("async").is_some()),
        },
        ScriptType::ImportMap => Prepared::ImportMap(source),
    }
}

/// Ein Modulskript läuft mit `async` in einer eigenen Task, sonst nach dem
/// Parsen; `defer` ändert daran nichts.
fn module_timing(asynchronous: bool) -> Timing {
    if asynchronous {
        Timing::Async
    } else {
        Timing::Defer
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
