//! Frames (HTML, Abschnitt 4.8.5 und 7.3.1): Kommt ein `iframe` in ein
//! Dokument mit Browsing-Kontext, bekommt es ein eigenes Fenster mit neuem
//! Realm und einem Dokument `about:blank` (*create a new child navigable*);
//! verlässt es das Dokument, endet das Fenster (*destroy a child
//! navigable*), mit allen Fenstern darin.
//!
//! Bisher zeigt jeder Frame sein erstes `about:blank`. Hat das `iframe`
//! kein `src`, ein leeres oder eins, das `about:blank` ist, kommt `load`
//! gleich beim Einfügen an das Element (*process the iframe attributes*
//! mit *initialInsertion*, *iframe load event steps*). `srcdoc`, Dateien
//! und Navigation in Frames kommen später; Frames anderer Herkunft lädt
//! die Seite bis M3 nicht.
//!
//! Wie viele Fenster eine Seite anlegen kann und wie tief sie stecken,
//! begrenzen [`MAX_FRAMES`] und [`MAX_FRAME_DEPTH`]. Darüber bleibt das
//! `iframe` ohne Fenster, wie in den Browsern. Ein neuer Realm kostet die
//! Quote [`REALM_STEPS`] und seinen Platz im Heap, sein Dokument die Bytes
//! seiner Knoten.

#![forbid(unsafe_code)]

use std::rc::Rc;

use mb_dom::NodeId;
use mb_encoding::Encoding;
use mb_js::agent::{Agent, Completion};
use mb_js::heap::Scope;
use mb_url::Url;

use super::DocumentReadiness;
use super::host::{WindowHost, about_blank, fire_at_element};
use super::windows::{MAX_FRAME_DEPTH, MAX_FRAMES, NewWindow};
use crate::page::BaseTracker;

/// So viele Arbeitsschritte kostet ein neuer Realm mit allen
/// Schnittstellen. Festgelegt von diesem Browser, nach Messung etwa so
/// viel wie ein Skript, das ebenso viele Objekte anlegt.
pub(crate) const REALM_STEPS: u64 = 20_000;

/// *the iframe HTML element post-connection steps*: Steckt `iframe` noch
/// in einem Dokument mit Browsing-Kontext und hat es noch kein Fenster,
/// bekommt es eins (*create a new child navigable*), dann *process the
/// iframe attributes* mit *initialInsertion*.
pub(crate) fn connect_frame(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    iframe: NodeId,
) -> Completion<()> {
    if !host.document.borrow().is_connected(iframe) || host.frames.borrow().contains_key(&iframe) {
        return Ok(());
    }
    let Some(parent) = host.browsing_window(iframe) else {
        return Ok(());
    };
    let depth = parent.depth.saturating_add(1);
    if depth > MAX_FRAME_DEPTH || host.created_windows.get() >= MAX_FRAMES {
        return Ok(());
    }
    agent.spend_host_steps(REALM_STEPS)?;
    // *about base URL*: die Basis-URL des Dokuments, in dem der Frame
    // entsteht, als *fallback base URL* seines `about:blank`.
    let base = host.window_base(&parent);
    let document = host.document.borrow_mut().create_blank_document();
    host.charge_growth()?;
    let realm = agent.create_realm()?;
    host.add_window(NewWindow {
        realm,
        document,
        parent: Some(parent.id),
        container: Some(iframe),
        depth,
        url: about_blank(),
        encoding: Encoding::Utf8,
        base: BaseTracker::new(&base),
        readiness: DocumentReadiness::Complete,
    });
    if shows_initial_document(host, iframe, &base) {
        // *iframe load event steps*
        fire_at_element(agent, scope, host, iframe, "load")?;
    }
    Ok(())
}

/// Ob *process the iframe attributes* beim ersten Einfügen beim ersten
/// `about:blank` bleibt: ohne `srcdoc`, und `src` fehlt, ist leer oder
/// eine URL, die `about:blank` ist (*matches about:blank*). Dann kommt
/// `load` sofort.
fn shows_initial_document(host: &WindowHost, iframe: NodeId, base: &Url) -> bool {
    let src = {
        let document = host.document.borrow();
        let Some(element) = document.element(iframe) else {
            return false;
        };
        if element.attribute("srcdoc").is_some() {
            return false;
        }
        match element.attribute("src") {
            Some(src) if !src.is_empty() => src.to_string_lossy(),
            _ => return true,
        }
    };
    let encoding = host.encoding_of(iframe);
    Url::parse_with_encoding(&src, Some(base), encoding).is_ok_and(|url| matches_about_blank(&url))
}

/// *matches about:blank*: Schema `about`, Pfad `blank`, ohne Benutzer,
/// Passwort und Host; Anfrage und Fragment dürfen sein.
fn matches_about_blank(url: &Url) -> bool {
    url.scheme() == "about"
        && url.pathname() == "blank"
        && url.username().is_empty()
        && url.password().is_empty()
        && url.host().is_none()
}

/// *the iframe HTML element removing steps*: *destroy a child navigable*
/// für das Fenster von `iframe`. Es verliert seinen Browsing-Kontext und
/// seine Zeitgeber, ebenso alle Fenster darin; seine Tasks laufen nicht
/// mehr. Das `Window` und das Dokument bleiben, solange Skripte sie
/// halten.
pub(crate) fn disconnect_frame(agent: &mut Agent, host: &WindowHost, iframe: NodeId) {
    let Some(id) = host.frames.borrow_mut().remove(&iframe) else {
        return;
    };
    let mut pending = vec![id];
    while let Some(id) = pending.pop() {
        let Some(window) = host.window(id) else {
            continue;
        };
        if !window.is_active() {
            continue;
        }
        window.deactivate();
        if let Some(container) = window.container {
            host.frames.borrow_mut().remove(&container);
        }
        if let Some(parent) = window.parent.and_then(|parent| host.window(parent)) {
            parent.children.borrow_mut().retain(|&child| child != id);
            parent.ordered.borrow_mut().take();
        }
        host.clear_window_timers(agent, id);
        pending.extend(window.children.borrow_mut().drain(..));
    }
}
