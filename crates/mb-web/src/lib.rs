//! Laden und Darstellen von Seiten, Web-APIs, Ereignisschleife und Worker.
//!
//! Siehe `docs/architektur.md`, Abschnitt 4.10. Bisher gibt es das Laden
//! und Darstellen einer Seite: Dokument, Stylesheets, Bilder, Layout und
//! Szene an einer Scrollposition ([`Page`]), dazu das Lesen der lokalen
//! Dateien, die eine Seite laden darf ([`read_file`]). Mit
//! [`Page::load_with_scripts`] führt eine Seite ihre Skripte und Module aus,
//! wie es HTML für den Parser vorsieht, und hat eine Ereignisschleife mit
//! Zeitgebern (`script.rs`); die Bindings dafür, mit `EventTarget`,
//! `Event` und den Grundlagen von `Node`, `Document` und `Element`, stehen
//! in `bindings.rs`.

#![forbid(unsafe_code)]

mod bindings;
mod files;
mod page;
mod pattern;
mod script;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod resource_tests;

#[cfg(test)]
mod image_tests;

#[cfg(test)]
mod dom_tests;

pub use files::{MAX_FILE_BYTES, read_file, read_file_within};
pub use page::{Fetch, MAX_IMPORTS, PAGE_BYTES, Page, RENDER_STEPS, Viewport, file_url};
pub use script::{
    Clock, DOM_BYTES, DocumentReadiness, HEAP_BYTES, MAX_REPORTS, MAX_TIMERS, PAGE_STEPS,
    PARSER_BYTES, ReportKind, RequestBody, ScriptReport, Scripting, TASK_COST, TASK_STEPS,
};
