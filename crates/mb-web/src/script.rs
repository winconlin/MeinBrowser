//! Skripte einer Seite: ein Agent von mb-js je Seite, ein Realm je
//! Dokument mit `Window` als globalem Objekt, und die Ereignisschleife
//! nach HTML (Abschnitt 8.1.7) mit Tasks, Microtask-Checkpoints und
//! Zeitgebern.
//!
//! - Die Seite ist der Host von mb-js ([`host::WindowHost`]). Die
//!   eingebauten Funktionen von `Window` (`crate::bindings::window`)
//!   erreichen ihn über den Agent.
//! - Eine Warteschlange für alle Tasks; HTML überlässt die Wahl zwischen
//!   den Taskquellen dem Browser, hier läuft die älteste Task zuerst. Nach
//!   jeder Task und jedem Skript kommt ein Microtask-Checkpoint
//!   (*perform a microtask checkpoint*, *clean up after running script*).
//!   Promise-Jobs und `queueMicrotask` stehen in derselben Warteschlange
//!   des Agents ([`mb_js::agent::Agent::enqueue_host_job`]).
//! - Die Uhr ist austauschbar ([`Clock`]): die des Systems im Programm,
//!   eine virtuelle in Tests und Läufern, die erst springt, wenn nichts
//!   anderes mehr wartet ([`crate::Page::run_until_idle`]).
//! - Jede Task hat eine eigene Quote an Arbeitsschritten
//!   ([`Scripting::task_steps`]), mit dem Checkpoint danach; ist sie
//!   verbraucht, bricht die Task ab, und die Seite läuft weiter. Die Seite
//!   hat eine Grenze für den Heap ([`Scripting::heap_bytes`]); ist er voll,
//!   führt sie keine Skripte mehr aus.
//! - Ausnahmen, die kein Skript fängt, und abgelehnte Promises ohne Handler
//!   meldet die Seite in ihren Berichten ([`ScriptReport`]). Die Ereignisse
//!   `error` und `unhandledrejection` am globalen Objekt kommen mit
//!   `EventTarget` (Schritt 17d).
//!
//! Bis der Parser an jedem `script` anhält (Schritt 17c), laufen die
//! eingebetteten klassischen Skripte nach dem Parsen in Baumreihenfolge.
//! Externe Skripte und Module fehlen noch.

#![forbid(unsafe_code)]

mod event_loop;
pub(crate) mod host;

#[cfg(test)]
mod tests;

pub(crate) use event_loop::Scripts;

use mb_dom::{Document, NodeId, NodeKind};

/// Die Uhr einer Seite.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clock {
    /// Die Uhr des Systems: Ein Zeitgeber läuft ab, wenn seine Zeit
    /// vergangen ist.
    System,
    /// Eine Uhr, die steht, solange Tasks laufen, und erst dann zum
    /// nächsten Zeitgeber springt, wenn nichts anderes mehr wartet. So ist
    /// jeder Lauf gleich und dauert nicht länger als die Arbeit selbst.
    /// `Date.now` folgt ihr.
    Virtual,
}

/// So viele Arbeitsschritte darf eine Task kosten, mit dem
/// Microtask-Checkpoint danach (siehe `mb_base::budget`). Festgelegt von
/// diesem Browser, wie die Grenze des WPT-Läufers für eine ganze Datei.
pub const TASK_STEPS: u64 = 50_000_000;

/// So viele Bytes darf der Heap einer Seite belegen. Festgelegt von diesem
/// Browser.
pub const HEAP_BYTES: usize = 256 << 20;

/// So viele Zeitgeber darf eine Seite zugleich haben; darüber wirft
/// `setTimeout` einen RangeError. Festgelegt von diesem Browser: HTML
/// nennt keine Grenze, aber jeder Zeitgeber belegt außerhalb des Heaps
/// Speicher.
pub const MAX_TIMERS: usize = 1 << 16;

/// So viele Berichte behält eine Seite; weitere zählt sie nur.
pub const MAX_REPORTS: usize = 1024;

/// Wie eine Seite Skripte ausführt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scripting {
    pub clock: Clock,
    /// Die Quote je Task, siehe [`TASK_STEPS`].
    pub task_steps: u64,
    /// Die Grenze des Heaps, siehe [`HEAP_BYTES`].
    pub heap_bytes: usize,
}

impl Default for Scripting {
    fn default() -> Scripting {
        Scripting {
            clock: Clock::System,
            task_steps: TASK_STEPS,
            heap_bytes: HEAP_BYTES,
        }
    }
}

/// Was ein Bericht meldet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReportKind {
    /// Eine Ausnahme, die kein Skript fing, auch ein früher Fehler in
    /// einem Skript und ein Wert aus `reportError`.
    Exception,
    /// Ein abgelehntes Promise, das bis zum Ende seines Checkpoints keinen
    /// Handler bekam.
    UnhandledRejection,
    /// Eine Task hat ihre Arbeitsschritte verbraucht.
    Exhausted,
    /// Der Heap ist voll; die Seite führt keine Skripte mehr aus.
    OutOfMemory,
    /// Etwas, das mb-js noch nicht übersetzen kann.
    Unsupported,
}

/// Ein Bericht über einen Fehler in einem Skript.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptReport {
    pub kind: ReportKind,
    pub message: String,
}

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

/// Die Art eines `script`-Elements (HTML, *prepare the script element*,
/// Schritte 7 bis 12).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ScriptType {
    Classic,
    Module,
    ImportMap,
}

/// Die Art eines `script`-Elements nach seinen Attributen `type` und
/// `language`; `None` für einen Block mit Daten, den der Browser nicht
/// ausführt.
pub(crate) fn script_type(element: &mb_dom::Element) -> Option<ScriptType> {
    let type_string = match element.attribute("type") {
        Some(value) if value.is_empty() => return Some(ScriptType::Classic),
        Some(value) => value.to_string_lossy(),
        None => match element.attribute("language") {
            Some(value) if !value.is_empty() => format!("text/{}", value.to_string_lossy()),
            _ => return Some(ScriptType::Classic),
        },
    };
    let type_string = type_string
        .trim_matches(|c: char| matches!(c, '\u{9}' | '\u{A}' | '\u{C}' | '\u{D}' | ' '));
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

/// Der Quelltext der eingebetteten klassischen Skripte in Baumreihenfolge:
/// HTML-`script`-Elemente ohne `src` und ohne `nomodule`, deren Art
/// klassisch ist, mit dem Text ihrer Kinder (*child text content*).
pub(crate) fn inline_classic_scripts(document: &Document) -> Vec<Vec<u16>> {
    let mut scripts = Vec::new();
    let mut stack = vec![document.root()];
    while let Some(node) = stack.pop() {
        let children: Vec<NodeId> = document.children(node).collect();
        stack.extend(children.into_iter().rev());
        let Some(element) = document.element(node) else {
            continue;
        };
        if !element.is_html("script")
            || element.attribute("src").is_some()
            || element.attribute("nomodule").is_some()
            || script_type(element) != Some(ScriptType::Classic)
        {
            continue;
        }
        scripts.push(child_text_units(document, node));
    }
    scripts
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
