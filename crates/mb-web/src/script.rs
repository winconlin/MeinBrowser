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
//! - Ausnahmen, die kein Skript fängt, gehen als `ErrorEvent` namens
//!   `error` an das Fenster, abgelehnte Promises ohne Handler als
//!   `PromiseRejectionEvent` namens `unhandledrejection`; bricht kein
//!   Listener sie ab, meldet die Seite sie in ihren Berichten
//!   ([`ScriptReport`]).
//! - Skripte sehen das Dokument über die Bindings (`crate::bindings`).
//!   Was die Bindings außerhalb von JavaScript tun, bezahlen sie aus der
//!   Quote der Task, und was Skripte dem Dokument hinzufügen, aus
//!   [`DOM_BYTES`].
//!
//! Der Parser hält am Ende jedes `script` an; was dann läuft, entscheidet
//! *prepare the script element* (`element.rs`). Eingebettete und externe
//! klassische Skripte laufen, auch mit `defer` und `async`, dazu
//! Modulskripte mit Importmaps (`modules.rs`, `import_map.rs`). Nach dem
//! Parsen kommt *the end*: die `defer`-Skripte und Module ohne `async`,
//! dann Tasks für `DOMContentLoaded` und `load`, die den Zustand des
//! Dokuments weiterschalten ([`DocumentReadiness`], mit
//! `readystatechange`). Ein `script` bekommt `load`, wenn es extern war und
//! lief, und `error`, wenn es sich nicht laden oder vorbereiten ließ;
//! `document.currentScript` ist das klassische Skript, das gerade läuft.
//! Skripte, die ein Skript ins Dokument bringt, bereitet `inserted.rs` vor:
//! eingebettete laufen sofort im Aufruf, der sie einfügt, externe und
//! Module in einer eigenen Task. Was ein Skript mit `document.write()`
//! schreibt, verarbeitet der Parser an der Einfügestelle (`parser.rs`),
//! mit den Skripten darin. Dort stehen auch `document.open()` und
//! `close()`: Nach dem Laden ersetzen sie das Dokument durch das, was ein
//! Skript schreibt, und es lädt von Neuem.

#![forbid(unsafe_code)]

pub(crate) mod element;
mod event_loop;
pub(crate) mod frames;
pub(crate) mod host;
pub(crate) mod import_map;
pub(crate) mod inserted;
pub(crate) mod json;
pub(crate) mod messaging;
mod modules;
pub(crate) mod navigate;
pub(crate) mod parser;
pub(crate) mod submission;
pub(crate) mod windows;

#[cfg(test)]
mod tests;

pub(crate) use event_loop::{Deferred, Scripts};
pub(crate) use host::HostDocument;
pub(crate) use modules::LoadFile;
pub use submission::RequestBody;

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

/// So viele Arbeitsschritte dürfen alle Tasks und Skripte einer Seite
/// zusammen kosten ([`Scripting::page_steps`]); vorgabemäßig ohne Grenze,
/// denn eine Seite darf so lange laufen, wie sie offen ist. Das Fuzzing
/// setzt eine Grenze, damit jede Seite ein Ende findet.
pub const PAGE_STEPS: u64 = u64::MAX;

/// Was jede Task und jedes Skript die Quote der Seite außer seinen
/// Schritten kostet, für die Arbeit des Hosts darum herum, die keine
/// Schritte zählt: Ereignisse, Berichte, Zeitgeber und Checkpoints. Sonst
/// hielte eine Seite mit vielen Tasks, die je kaum Schritte brauchen, ihren
/// Aufrufer trotz der Quote lange auf. Festgelegt von diesem Browser: Im
/// Build zum Fuzzing dauert eine leere Task etwa so lange wie 250
/// Schritte, eine, die eine Ausnahme meldet, etwa wie 1.250.
pub const TASK_COST: u64 = 1_000;

/// So viele Bytes darf der Heap einer Seite belegen. Festgelegt von diesem
/// Browser.
pub const HEAP_BYTES: usize = 256 << 20;

/// So viele Bytes dürfen Skripte dem Dokument einer Seite vorgabemäßig
/// hinzufügen ([`Scripting::dom_bytes`]): neue
/// Knoten, geschätzt, und ihre Texte. Darüber ist der Speicher der Seite
/// erschöpft wie bei vollem Heap. Festgelegt von diesem Browser, so groß
/// wie [`HEAP_BYTES`]: Der Speicher des Dokuments gibt Knoten nie frei, und
/// ohne Grenze könnte ein Skript mit wenigen Arbeitsschritten beliebig viel
/// belegen, etwa mit `cloneNode(true)` in einer Schleife.
pub const DOM_BYTES: u64 = 256 << 20;

/// So viele Bytes darf der Parser einer Seite vorgabemäßig anlegen
/// ([`Scripting::parser_bytes`]), wie [`mb_html::MAX_PARSED_BYTES`].
pub const PARSER_BYTES: u64 = mb_html::MAX_PARSED_BYTES;

/// So viele Zeitgeber darf eine Seite zugleich haben; darüber wirft
/// `setTimeout` einen RangeError. Festgelegt von diesem Browser: HTML
/// nennt keine Grenze, aber jeder Zeitgeber belegt außerhalb des Heaps
/// Speicher.
pub const MAX_TIMERS: usize = 1 << 16;

/// So viele Bytes dürfen die Nachrichten von `postMessage`, die noch nicht
/// angekommen sind, außerhalb des Heaps belegen, geschätzt mit
/// [`mb_js::platform::Serialized::size`] und ihrer Task; darüber wirft
/// `postMessage` einen DataCloneError, wie Chromium bei zu wenig Speicher.
/// Festgelegt von diesem Browser: HTML nennt keine Grenze, aber ohne sie
/// könnte ein Skript mit vielen Nachrichten in einer Task beliebig viel
/// Speicher belegen.
pub const MAX_MESSAGE_BYTES: usize = 64 << 20;

/// So viele Berichte behält eine Seite; weitere zählt sie nur.
pub const MAX_REPORTS: usize = 1024;

/// Wie eine Seite Skripte ausführt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scripting {
    pub clock: Clock,
    /// Die Quote je Task, siehe [`TASK_STEPS`].
    pub task_steps: u64,
    /// Die Quote aller Tasks und Skripte zusammen, siehe [`PAGE_STEPS`]; jede
    /// Task kostet zusätzlich [`TASK_COST`]. Ist sie verbraucht, führt die
    /// Seite keine Skripte mehr aus, wie bei vollem Heap, und meldet das als
    /// [`ReportKind::Exhausted`].
    pub page_steps: u64,
    /// Die Grenze des Heaps, siehe [`HEAP_BYTES`].
    pub heap_bytes: usize,
    /// Die Grenze für das, was Skripte dem Dokument hinzufügen, siehe
    /// [`DOM_BYTES`].
    pub dom_bytes: u64,
    /// Die Grenze für das, was der Parser der Seite anlegt, auch aus
    /// Geschriebenem, und ebenso ein Parser von `document.open()`, siehe
    /// [`PARSER_BYTES`]. Darüber verwirft er den Rest der
    /// Eingabe und endet wie am Dateiende. Was ein Parser anlegt, zählt
    /// nicht gegen `dom_bytes`, außer es kommt aus Geschriebenem.
    pub parser_bytes: u64,
}

impl Default for Scripting {
    fn default() -> Scripting {
        Scripting {
            clock: Clock::System,
            task_steps: TASK_STEPS,
            page_steps: PAGE_STEPS,
            heap_bytes: HEAP_BYTES,
            dom_bytes: DOM_BYTES,
            parser_bytes: PARSER_BYTES,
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
    /// Eine Task hat ihre Arbeitsschritte verbraucht, und die Seite geht
    /// weiter. Oder die Seite hat alle ihre verbraucht
    /// ([`Scripting::page_steps`]); dann führt sie keine Skripte mehr aus.
    Exhausted,
    /// Der Heap ist voll; die Seite führt keine Skripte mehr aus.
    OutOfMemory,
    /// Etwas, das mb-js noch nicht übersetzen kann, oder ein Modulskript.
    Unsupported,
    /// Ein externes Skript ließ sich nicht laden, oder sein `src` taugt
    /// nicht; der Standard feuert dann `error` am Element.
    LoadFailed,
}

/// Ein Bericht über einen Fehler in einem Skript.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptReport {
    pub kind: ReportKind,
    pub message: String,
}

/// Wie weit das Dokument geladen ist (HTML, *current document readiness*,
/// in Skripten später `document.readyState`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocumentReadiness {
    /// Der Parser läuft noch.
    Loading,
    /// Der Parser ist fertig; `defer`-Skripte, `async`-Skripte oder das
    /// Ereignis `load` stehen noch aus.
    Interactive,
    /// Nach dem Ereignis `load`.
    Complete,
}
