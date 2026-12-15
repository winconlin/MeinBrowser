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
#[cfg(any(
    windows,
    all(
        any(target_os = "linux", target_os = "macos"),
        any(target_arch = "x86_64", target_arch = "aarch64")
    )
))]
/// Lokale HTTP-Testseite mit eigenem Speicher. Die Fetch-Schnittstelle kann
/// keine geänderte Basis-URL übermitteln und verwirft deshalb solche Antworten.
pub fn local_http(page: &mb_url::Url) -> Option<Fetch> {
    Some(local_resources(page)?.0)
}

#[cfg(any(
    windows,
    all(
        any(target_os = "linux", target_os = "macos"),
        any(target_arch = "x86_64", target_arch = "aarch64")
    )
))]
/// Lädt eine Loopback-Testseite mit Skripten und gemeinsamem Cookie-Speicher.
pub fn load_local_with_scripts(url: mb_url::Url, bytes: u64, scripting: Scripting) -> Option<Page> {
    let (fetch, cookies, request) = local_resources(&url)?;
    Page::load_inner(
        url,
        fetch,
        bytes,
        Some(scripting),
        Some(cookies),
        Some(request),
    )
}

#[cfg(any(
    windows,
    all(
        any(target_os = "linux", target_os = "macos"),
        any(target_arch = "x86_64", target_arch = "aarch64")
    )
))]
fn local_resources(page: &mb_url::Url) -> Option<(Fetch, page::CookieAccess, page::ScriptFetch)> {
    use std::sync::{Arc, Mutex};
    let local = Arc::new(Mutex::new(mb_net::fetch::Local::new(page)?));
    let state = Arc::clone(&local);
    let cookies: page::CookieAccess =
        Arc::new(move |url, write| state.lock().ok()?.document_cookie(url, write));
    let request: page::ScriptFetch = Arc::new(move |url, limit| {
        let (final_url, r) = local
            .lock()
            .ok()?
            .get(
                url,
                usize::try_from(limit).ok()?,
                &mb_base::Budget::new(10_000_000),
            )
            .ok()?;
        Some((final_url, r.status, r.body))
    });
    let resource = Arc::clone(&request);
    let fetch: Fetch = Box::new(move |url, limit| {
        let (final_url, status, body) = resource(url, limit)?;
        (final_url.serialize(true) == url.serialize(true) && (200..300).contains(&status))
            .then_some(body)
    });
    Some((fetch, cookies, request))
}
