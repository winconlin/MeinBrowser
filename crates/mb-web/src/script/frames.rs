//! Frames (HTML, Abschnitte 4.8.5, 7.3.1 und 7.4.2): Kommt ein `iframe` in
//! ein Dokument mit Browsing-Kontext, bekommt es ein eigenes Fenster mit
//! neuem Realm und einem Dokument `about:blank` (*create a new child
//! navigable*); verlässt es das Dokument, endet das Fenster (*destroy a
//! child navigable*), mit allen Fenstern darin.
//!
//! Danach entscheiden die Attribute (*process the iframe attributes*):
//! Ohne `srcdoc` und mit fehlendem, leerem oder `about:blank` als `src`
//! bleibt das erste `about:blank`, und `load` kommt gleich beim Einfügen
//! an das Element. Sonst navigiert der Frame: zu `about:srcdoc` mit dem
//! Inhalt von `srcdoc` oder zu der URL aus `src`, auch wenn sich eins der
//! beiden später ändert. Die Navigation läuft in einer eigenen Task
//! ([`Task::Navigate`], `event_loop/navigation.rs`); eine neuere
//! verdrängt eine ältere, die noch wartet. Bis das neue Dokument geladen
//! ist, hält der Frame `load` im Dokument darum auf (*delay the load
//! event*); danach kommt `load` an das `iframe`.
//!
//! Geladen werden nur Dokumente gleicher Herkunft wie die Seite, bei
//! lokalen Dateien jede lokale Datei; Frames anderer Herkunft und
//! `javascript:`-URLs bleiben bis M3 und 20d beim ersten `about:blank`,
//! und der Bericht sagt es. Die Rekursion, ein Frame mit der URL eines
//! seiner Vorfahren, navigiert nicht. Der Name des Browsing-Kontexts
//! (`window.name`) kommt beim Anlegen aus dem Attribut `name` und folgt
//! ihm, wenn es sich ändert.
//!
//! Wie viele Fenster eine Seite anlegen kann und wie tief sie stecken,
//! begrenzen [`MAX_FRAMES`] und [`MAX_FRAME_DEPTH`]. Darüber bleibt das
//! `iframe` ohne Fenster, wie in den Browsern. Ein neuer Realm kostet die
//! Quote [`REALM_STEPS`] und seinen Platz im Heap, sein Dokument die Bytes
//! seiner Knoten.

#![forbid(unsafe_code)]

use std::rc::Rc;

use mb_base::DomString;
use mb_dom::{FrameAttribute, NodeId};
use mb_encoding::Encoding;
use mb_js::agent::{Agent, Completion};
use mb_js::heap::Scope;
use mb_url::{Origin, Url};

use super::host::{Task, WindowHost, about_blank, fire_at_element};
use super::windows::{MAX_FRAME_DEPTH, MAX_FRAMES, NewWindow, WindowState};
use super::{DocumentReadiness, ReportKind};
use crate::page::BaseTracker;

/// So viele Arbeitsschritte kostet ein neuer Realm mit allen
/// Schnittstellen. Festgelegt von diesem Browser, nach Messung etwa so
/// viel wie ein Skript, das ebenso viele Objekte anlegt.
pub(crate) const REALM_STEPS: u64 = 20_000;

/// Wohin ein Frame navigiert.
#[derive(Clone, Debug)]
pub(crate) enum NavigationTarget {
    /// `about:srcdoc` mit dem Inhalt des Attributs `srcdoc`.
    Srcdoc(DomString),
    /// Ein neues `about:blank`, vielleicht mit Anfrage oder Fragment.
    Blank(Url),
    /// Ein Dokument gleicher Herkunft.
    Url(Url),
}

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
    let name = attribute(host, iframe, "name").unwrap_or_default();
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
        name,
    });
    process_iframe_attributes(agent, scope, host, iframe, true)
}

/// Die Schritte, wenn sich `src`, `srcdoc` oder `name` eines `iframe` mit
/// Frame ändert: `name` gibt dem Browsing-Kontext den neuen Namen, `src`
/// ohne `srcdoc` und `srcdoc` navigieren (*process the iframe
/// attributes*).
pub(crate) fn frame_attribute_changed(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    iframe: NodeId,
    changed: FrameAttribute,
) -> Completion<()> {
    let Some(window) = host.frame_window(iframe) else {
        return Ok(());
    };
    match changed {
        FrameAttribute::Name => {
            window.set_name(attribute(host, iframe, "name").unwrap_or_default());
            Ok(())
        }
        FrameAttribute::Src if attribute(host, iframe, "srcdoc").is_some() => Ok(()),
        FrameAttribute::Src | FrameAttribute::Srcdoc => {
            process_iframe_attributes(agent, scope, host, iframe, false)
        }
    }
}

/// Der Wert des Attributs `name` an `element`, wenn es eins hat.
fn attribute(host: &WindowHost, element: NodeId, name: &str) -> Option<DomString> {
    host.document
        .borrow()
        .element(element)
        .and_then(|element| element.attribute(name).cloned())
}

/// *process the iframe attributes*: Mit `srcdoc` navigiert der Frame zu
/// `about:srcdoc`. Sonst nennt `src` die URL (*shared attribute
/// processing steps for iframe and frame elements*); ist sie
/// `about:blank` und das `iframe` gerade eingefügt, kommt `load` gleich
/// (*iframe load event steps*), sonst navigiert der Frame.
fn process_iframe_attributes(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    iframe: NodeId,
    initial: bool,
) -> Completion<()> {
    let Some(window) = host.frame_window(iframe) else {
        return Ok(());
    };
    if let Some(srcdoc) = attribute(host, iframe, "srcdoc") {
        navigate(host, &window, iframe, NavigationTarget::Srcdoc(srcdoc));
        return Ok(());
    }
    let Some(url) = shared_attribute_processing(host, &window, iframe, initial) else {
        return Ok(());
    };
    if matches_about_blank(&url) {
        if initial {
            return iframe_load_event_steps(agent, scope, host, iframe);
        }
        navigate(host, &window, iframe, NavigationTarget::Blank(url));
    } else {
        navigate(host, &window, iframe, NavigationTarget::Url(url));
    }
    Ok(())
}

/// *iframe load event steps*: `load` an `iframe`, außer `document.open()`
/// kam während des letzten (*mute iframe load flag*); sonst öffnete ein
/// Handler, der das Dokument des Frames neu schreibt, eine Schleife.
pub(crate) fn iframe_load_event_steps(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    iframe: NodeId,
) -> Completion<()> {
    let Some(window) = host.frame_window(iframe) else {
        return Ok(());
    };
    if window.mute_iframe_load.get() {
        return Ok(());
    }
    window.iframe_load_in_progress.set(true);
    let result = fire_at_element(agent, scope, host, iframe, "load");
    window.iframe_load_in_progress.set(false);
    result
}

/// *shared attribute processing steps for iframe and frame elements*: die
/// URL aus `src`, relativ zum Dokument des `iframe`; fehlt `src`, ist es
/// leer oder keine URL, ist es `about:blank`. `None`, wenn schon ein
/// Vorfahr diese URL zeigt (ohne Fragment), sonst endete die Rekursion
/// erst an [`MAX_FRAME_DEPTH`]. Wie Chromium und die WPT nimmt das
/// `about:`-URLs aus, die nichts nachladen: Ein `iframe` in einem Frame mit
/// `about:blank` bekommt sein `load`. Beim ersten Einfügen bekommt das
/// erste `about:blank` die URL aus `src`, etwa mit Fragment (*URL and
/// history update steps*).
fn shared_attribute_processing(
    host: &WindowHost,
    window: &WindowState,
    iframe: NodeId,
    initial: bool,
) -> Option<Url> {
    let mut url = about_blank();
    if let Some(src) = attribute(host, iframe, "src").filter(|src| !src.is_empty()) {
        let base = host.base_of(iframe);
        let encoding = host.encoding_of(iframe);
        if let Ok(parsed) = Url::parse_with_encoding(&src.to_string_lossy(), Some(&base), encoding)
        {
            url = parsed;
        }
    }
    let mut ancestor = host
        .browsing_window(iframe)
        .filter(|_| url.scheme() != "about");
    while let Some(current) = ancestor {
        if current.url().equals(&url, true) {
            return None;
        }
        ancestor = current.parent.and_then(|parent| host.window(parent));
    }
    if matches_about_blank(&url) && initial {
        window.set_blank_url(url.clone());
    }
    Some(url)
}

/// *matches about:blank*: Schema `about`, Pfad `blank`, ohne Benutzer,
/// Passwort und Host; Anfrage und Fragment dürfen sein.
pub(crate) fn matches_about_blank(url: &Url) -> bool {
    url.scheme() == "about"
        && url.pathname() == "blank"
        && url.username().is_empty()
        && url.password().is_empty()
        && url.host().is_none()
}

/// *navigate* für den Frame von `iframe` zu `target`: Die Navigation
/// bekommt eine neue Nummer, die jede ältere verdrängt, hält ab jetzt
/// `load` im Elternfenster auf und läuft in einer Task
/// ([`Task::Navigate`]). Was die Seite nicht laden kann, meldet sie und
/// lässt den Frame, wie er ist.
fn navigate(host: &WindowHost, window: &WindowState, iframe: NodeId, target: NavigationTarget) {
    if let NavigationTarget::Url(url) = &target
        && let Some(reason) = unloadable(host, url)
    {
        host.report(
            ReportKind::Unsupported,
            format!("{reason}: {}", url.serialize(false)),
        );
        return;
    }
    let id = host.next_navigation();
    window.navigation.set(id);
    window.loading.set(true);
    host.state
        .borrow_mut()
        .queue(Task::Navigate { iframe, id, target });
}

/// Warum die Seite das Dokument hinter `url` nicht in einen Frame lädt:
/// `javascript:`-URLs kommen mit Schritt 20d, andere Herkünfte mit M3
/// (auch `data:`, deren Herkunft opak ist).
/// Lokale Dateien laden jede lokale Datei, wie bei Stylesheets und Bildern
/// ([`crate::read_file`]).
fn unloadable(host: &WindowHost, url: &Url) -> Option<&'static str> {
    match url.scheme() {
        "javascript" => return Some("javascript:-URL in einem Frame noch nicht"),
        // Andere `about:`-URLs als `about:blank` lassen sich nicht holen;
        // der Frame zeigt dann ein leeres Dokument wie eine Fehlerseite.
        "about" => return None,
        _ => {}
    }
    let page = host.top().url();
    let same = match (url.origin(), page.origin()) {
        _ if url.scheme() == "file" && page.scheme() == "file" => true,
        (Origin::Opaque(_), _) | (_, Origin::Opaque(_)) => false,
        (origin, page) => origin == page,
    };
    (!same).then_some("Frame anderer Herkunft (bis M3 nicht geladen)")
}

/// *the iframe HTML element removing steps*: *destroy a child navigable*
/// für das Fenster von `iframe`.
pub(crate) fn disconnect_frame(agent: &mut Agent, host: &WindowHost, iframe: NodeId) {
    let Some(id) = host.frames.borrow_mut().remove(&iframe) else {
        return;
    };
    retire_window(agent, host, id);
}

/// Das Fenster `id` und alle Fenster darin verlieren ihren
/// Browsing-Kontext und ihre Zeitgeber; ihre Tasks laufen nicht mehr. Das
/// `Window` und das Dokument bleiben, solange Skripte sie halten.
pub(crate) fn retire_window(agent: &mut Agent, host: &WindowHost, id: usize) {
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
            let mut frames = host.frames.borrow_mut();
            if frames.get(&container) == Some(&id) {
                frames.remove(&container);
            }
        }
        if let Some(parent) = window.parent.and_then(|parent| host.window(parent)) {
            parent.children.borrow_mut().retain(|&child| child != id);
            parent.ordered.borrow_mut().take();
        }
        host.clear_window_timers(agent, id);
        pending.extend(window.children.borrow_mut().drain(..));
    }
}
