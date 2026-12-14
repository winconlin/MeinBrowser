//! Navigation (HTML, Abschnitt 7.4.2, *navigate*): `location`, Links,
//! `iframe` und `javascript:`-URLs bringen ein Fenster zu einem anderen
//! Dokument oder zu einem Fragment seines Dokuments.
//!
//! [`navigate`] entscheidet, was geschieht. Ein Sprung zu einem Fragment
//! desselben Dokuments geschieht sofort ([`location::navigate_to_fragment`]).
//! Eine `javascript:`-URL läuft in einer Task im Realm des Ziels, wenn das
//! Dokument, von dem die Navigation ausgeht, dieselbe Herkunft hat; ergibt
//! sie einen String, wird er das neue Dokument (*evaluate a javascript:
//! URL*). Sonst fragt die Navigation erst, ob das Entladen abgebrochen
//! wird: `beforeunload` kommt sofort an das Fenster und an alle Fenster
//! darin, wie in den Browsern (WPT `beforeunload-synchronous.html`), und
//! ohne Aktivierung durch den Benutzer bricht nichts ab (*checking if
//! unloading is canceled*). Dann holt eine Task das neue Dokument
//! (`event_loop/navigation.rs`); bevor es das alte ersetzt, bekommen das
//! alte und die Dokumente seiner Frames `pagehide` und `unload`, die Frames
//! zuerst (*unload a document and its descendants*).
//!
//! Solange eins dieser Ereignisse läuft, navigiert das Fenster nicht
//! (*unload counter*). Eine neuere Navigation verdrängt eine ältere, deren
//! Task noch wartet (*ongoing navigation*).
//!
//! Der Verlauf ist nur ein Zähler (`history.length`): Eine Navigation, die
//! einen Eintrag hinzufügt (*push*), zählt einen mehr, wenn ihr Dokument
//! kommt; eine, die ihn ersetzt (*replace*), nicht. Ersetzt wird beim ersten
//! `about:blank` eines Frames, bei `javascript:`-URLs, bei derselben URL
//! von derselben Herkunft und bei `location` und `iframe`, solange das
//! Dokument noch nicht fertig geladen ist. Zurück und vor geht es noch
//! nicht.
//!
//! Abweichungen: Das erste `about:blank` eines Frames bekommt weder
//! `beforeunload` noch `pagehide` und `unload`; sein `Window` bleibt ja oft
//! dasselbe. `beforeunload` hat nach der Spezifikation das Fenster als
//! Ziel; die Browser nehmen das Dokument. Eine neuere
//! Navigation verdrängt auch eine `javascript:`-URL, deren Task noch
//! wartet; nach der Spezifikation liefe sie trotzdem und bräche ihrerseits
//! die neuere ab. Ein anderes Dokument im obersten Fenster lädt der
//! Einbetter ([`crate::Page::requested_navigation`]); hier bleibt die
//! Seite, wie sie ist, und der Bericht sagt es. Ein neues Fenster
//! (`_blank`, unbekannte Namen) gibt es noch nicht.

#![forbid(unsafe_code)]

use std::rc::Rc;

use mb_dom::NodeId;
use mb_js::agent::{Agent, Completion};
use mb_js::heap::Scope;
use mb_url::Url;

use super::ReportKind;
use super::frames::{NavigationTarget, matches_about_blank, unloadable};
use super::host::{Task, WindowHost};
use super::messaging::window_origin;
use super::submission::RequestBody;
use super::windows::WindowState;
use crate::bindings::event::{self};
use crate::bindings::event_target::dispatch;
use crate::bindings::{location, spend_nodes, ui_events};

/// Wie eine Navigation den Verlauf ändert (*history handling behavior*).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HistoryHandling {
    /// Je nach Ziel einen Eintrag hinzufügen oder den aktuellen ersetzen.
    Auto,
    /// Einen Eintrag hinzufügen.
    Push,
    /// Den aktuellen Eintrag ersetzen.
    Replace,
    /// Das Dokument neu laden (`location.reload()`); der Verlauf bleibt.
    Reload,
}

/// *navigate*: bringt das Fenster `target` zu `request`. Die Navigation
/// geht vom Dokument des Fensters `source` aus; seine Herkunft entscheidet
/// über `javascript:`-URLs und darüber, ob dieselbe URL den Eintrag
/// ersetzt.
pub(crate) fn navigate(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    target: &WindowState,
    request: NavigationTarget,
    source: &WindowState,
    history: HistoryHandling,
) -> Completion<()> {
    navigate_frame(agent, scope, host, target, request, source, history, false)
}

/// [`navigate`] für ein `iframe`; `initial_insertion` sagt, ob es gerade
/// eingefügt wurde (*initialInsertion*). Dann bekommt es sein `load` auch,
/// wenn eine `javascript:`-URL kein Dokument ergibt.
#[expect(clippy::too_many_arguments, reason = "die Parameter von *navigate*")]
pub(crate) fn navigate_frame(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    target: &WindowState,
    request: NavigationTarget,
    source: &WindowState,
    history: HistoryHandling,
    initial_insertion: bool,
) -> Completion<()> {
    if !target.is_active() || target.unload_counter.get() > 0 {
        return Ok(());
    }
    // Ein `about:blank` holt nichts; es ist leer (*navigate*, Schritt
    // „documentResource“, *populate a history entry's document*).
    let request = match request {
        NavigationTarget::Url(url) | NavigationTarget::Post(url, _)
            if matches_about_blank(&url) =>
        {
            NavigationTarget::Blank(url)
        }
        other => other,
    };
    let same_origin = window_origin(host, target).same(&window_origin(host, source));
    let (url, body) = match &request {
        NavigationTarget::Url(url) | NavigationTarget::Blank(url) => (Some(url.clone()), None),
        NavigationTarget::Post(url, body) => (Some(url.clone()), Some(body)),
        NavigationTarget::Srcdoc(_) => (None, None),
    };
    let history = resolve_history(target, url.as_ref(), same_origin, history);
    if let Some(url) = &url {
        // Mit einem Körper ist es nie ein Sprung zu einem Fragment.
        if history != HistoryHandling::Reload
            && body.is_none()
            && url.fragment().is_some()
            && url.equals(&target.url(), true)
        {
            location::navigate_to_fragment(agent, scope, host, target, url.clone(), history);
            return Ok(());
        }
        if url.scheme() == "javascript" {
            if same_origin {
                let id = host.next_navigation();
                target.navigation.set(id);
                if target.container.is_some() {
                    target.loading.set(true);
                }
                host.state.borrow_mut().queue(Task::JavascriptUrl {
                    window: target.id,
                    id,
                    url: url.clone(),
                    initial_insertion,
                });
            }
            return Ok(());
        }
        // Eine andere Navigation verdrängt die geplanten Absendungen an
        // dieses Fenster.
        if !host.form_navigation.replace(false) {
            host.planned_navigations
                .borrow_mut()
                .retain(|_, &mut (_, window)| window != target.id);
        }
        if target.container.is_none() {
            request_top_navigation(host, url, body.cloned());
            return Ok(());
        }
        if let Some(reason) = unloadable(host, url) {
            host.report(
                ReportKind::Unsupported,
                format!("{reason}: {}", url.serialize(false)),
            );
            return Ok(());
        }
    }
    if !target.is_initial_blank() {
        check_unloading(agent, scope, host, target)?;
        if !target.is_active() {
            return Ok(());
        }
    }
    queue_navigation(host, target, request, history);
    Ok(())
}

/// Wie die Navigation von `target` zu `url` den Verlauf ändert: *auto*
/// ersetzt bei derselben URL von derselben Herkunft, sonst kommt ein
/// Eintrag hinzu. Das erste `about:blank` und `javascript:`-URLs ersetzen
/// immer (*the navigation must be a replace*).
fn resolve_history(
    target: &WindowState,
    url: Option<&Url>,
    same_origin: bool,
    history: HistoryHandling,
) -> HistoryHandling {
    if history == HistoryHandling::Reload {
        return history;
    }
    if target.is_initial_blank() || url.is_some_and(|url| url.scheme() == "javascript") {
        return HistoryHandling::Replace;
    }
    match history {
        HistoryHandling::Auto
            if same_origin && url.is_some_and(|url| url.equals(&target.url(), false)) =>
        {
            HistoryHandling::Replace
        }
        HistoryHandling::Auto => HistoryHandling::Push,
        other => other,
    }
}

/// Stellt die Task der Navigation des Frames `window` zu `request` in die
/// Warteschlange: Sie bekommt eine neue Nummer, die jede ältere verdrängt,
/// und hält ab jetzt `load` im Elternfenster auf.
pub(crate) fn queue_navigation(
    host: &WindowHost,
    window: &WindowState,
    request: NavigationTarget,
    history: HistoryHandling,
) {
    let id = host.next_navigation();
    window.navigation.set(id);
    window.loading.set(true);
    host.state.borrow_mut().queue(Task::Navigate {
        window: window.id,
        id,
        target: request,
        history,
    });
}

/// Das oberste Fenster soll ein anderes Dokument zeigen, bei einem
/// Formular mit POST mit dem Körper `body`. Das lädt der Einbetter; die
/// Seite merkt sich URL und Körper und meldet es.
fn request_top_navigation(host: &WindowHost, url: &Url, body: Option<RequestBody>) {
    let method = if body.is_some() { " mit POST" } else { "" };
    host.report(
        ReportKind::Unsupported,
        format!(
            "Navigation des obersten Fensters{method} (lädt der Einbetter): {}",
            url.serialize(false)
        ),
    );
    *host.requested_navigation.borrow_mut() = Some(url.clone());
    *host.requested_body.borrow_mut() = body;
}

/// `location.reload()` im Fenster `window`: lädt das Dokument von seiner
/// URL neu, einen Frame mit `srcdoc` aus dem Attribut seines `iframe`.
pub(crate) fn reload(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    window: &WindowState,
) -> Completion<()> {
    if !window.is_active() || window.unload_counter.get() > 0 {
        return Ok(());
    }
    let url = window.url();
    let Some(container) = window.container else {
        request_top_navigation(host, &url, None);
        return Ok(());
    };
    let request = if url.scheme() == "about" && url.pathname() == "srcdoc" {
        let srcdoc = host
            .document
            .borrow()
            .element(container)
            .and_then(|element| element.attribute("srcdoc").cloned())
            .unwrap_or_default();
        NavigationTarget::Srcdoc(srcdoc)
    } else if matches_about_blank(&url) {
        NavigationTarget::Blank(url)
    } else {
        NavigationTarget::Url(url)
    };
    navigate(
        agent,
        scope,
        host,
        window,
        request,
        window,
        HistoryHandling::Reload,
    )
}

/// *checking if unloading is canceled*: `beforeunload` an `window` und an
/// alle Fenster darin, in Baumreihenfolge. Ohne Aktivierung durch den
/// Benutzer fragt der Browser nicht nach, also bricht nichts das Entladen
/// ab.
fn check_unloading(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    window: &WindowState,
) -> Completion<()> {
    for id in inclusive_descendants(host, window, false) {
        let Some(window) = host.window(id).filter(|window| window.is_active()) else {
            continue;
        };
        let (event, record) = ui_events::create_before_unload(agent, scope, window.realm)?;
        event::set_trusted(agent, record);
        let target = agent.global_this(scope, window.realm);
        with_unload_counter(&window, || {
            dispatch(agent, scope, host, event, target, false).map(|_| ())
        })?;
    }
    Ok(())
}

/// *unload a document and its descendants*: `pagehide` (wenn sich das
/// Dokument zeigt, *page showing*) und `unload` an den Fenstern der Frames
/// im Dokument von `window`, die tiefsten zuerst, dann an `window` selbst,
/// jeweils mit dem Dokument als Ziel.
pub(crate) fn unload_document(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    window: &WindowState,
) -> Completion<()> {
    for id in inclusive_descendants(host, window, true) {
        let Some(window) = host.window(id).filter(|window| window.is_active()) else {
            continue;
        };
        if window.is_initial_blank() {
            continue;
        }
        let target = agent.global_this(scope, window.realm);
        with_unload_counter(&window, || -> Completion<()> {
            if window.page_showing.replace(false) {
                let (event, record) = ui_events::create_page_transition(
                    agent,
                    scope,
                    window.realm,
                    "pagehide",
                    false,
                )?;
                event::set_trusted(agent, record);
                dispatch(agent, scope, host, event, target, true)?;
            }
            if window.is_active() {
                let (event, record) = event::create_event(
                    agent,
                    scope,
                    window.realm,
                    &event::EVENT,
                    "unload",
                    false,
                    false,
                )?;
                event::set_trusted(agent, record);
                dispatch(agent, scope, host, event, target, true)?;
            }
            Ok(())
        })?;
    }
    Ok(())
}

/// Führt `steps` aus, während der *unload counter* von `window` erhöht ist.
fn with_unload_counter<T>(window: &WindowState, steps: impl FnOnce() -> T) -> T {
    window
        .unload_counter
        .set(window.unload_counter.get().saturating_add(1));
    let result = steps();
    window
        .unload_counter
        .set(window.unload_counter.get().saturating_sub(1));
    result
}

/// Die Nummern von `window` und allen Fenstern darin: in Baumreihenfolge,
/// mit `children_first` die Kinder vor ihrem Elternfenster. Ohne Rekursion.
fn inclusive_descendants(
    host: &WindowHost,
    window: &WindowState,
    children_first: bool,
) -> Vec<usize> {
    let mut order = Vec::new();
    let mut stack = vec![(window.id, false)];
    while let Some((id, expanded)) = stack.pop() {
        if expanded {
            order.push(id);
            continue;
        }
        let Some(current) = host.window(id) else {
            continue;
        };
        if children_first {
            stack.push((id, true));
        } else {
            order.push(id);
        }
        let children = current.children.borrow().clone();
        stack.extend(children.into_iter().rev().map(|child| (child, false)));
    }
    order
}

/// Was die *rules for choosing a navigable* für einen Namen ergeben.
pub(crate) enum Chosen {
    /// Ein bestehendes Fenster.
    Existing(Rc<WindowState>),
    /// Ein neues Fenster; das gibt es noch nicht.
    New,
}

/// *the rules for choosing a navigable* für den Namen `name` aus dem
/// Fenster `current`: `""` und `_self` meinen es selbst, `_parent` und
/// `_top` sein Elternfenster und das oberste. Sonst sucht es wie Chromium
/// erst unter sich selbst und den Fenstern darin, dann in der ganzen Seite
/// nach einem Fenster mit diesem Namen. `_blank` und unbekannte Namen
/// verlangen ein neues Fenster.
pub(crate) fn choose_navigable(host: &WindowHost, current: &Rc<WindowState>, name: &str) -> Chosen {
    if name.is_empty() || name.eq_ignore_ascii_case("_self") {
        return Chosen::Existing(Rc::clone(current));
    }
    if name.eq_ignore_ascii_case("_parent") {
        let parent = current.parent.and_then(|parent| host.window(parent));
        return Chosen::Existing(parent.unwrap_or_else(|| Rc::clone(current)));
    }
    if name.eq_ignore_ascii_case("_top") {
        return Chosen::Existing(host.top());
    }
    if name.eq_ignore_ascii_case("_blank") {
        return Chosen::New;
    }
    let top = host.top();
    for root in [current, &top] {
        for id in inclusive_descendants(host, root, false) {
            if let Some(window) = host.window(id).filter(|window| window.is_active())
                && window.name() == *name
            {
                return Chosen::Existing(window);
            }
        }
    }
    Chosen::New
}

/// Meldet, dass eine Navigation ein neues Fenster verlangt hätte.
pub(crate) fn report_new_window(host: &WindowHost, url: &Url) {
    host.report(
        ReportKind::Unsupported,
        format!("Navigation in ein neues Fenster: {}", url.serialize(false)),
    );
}

/// *get an element's target*: das Attribut `target` von `element`, sonst
/// das des ersten `base` mit `target` in seinem Dokument, sonst `""`. Ein
/// Name mit Tabulator oder Zeilenumbruch und `<` wird `_blank`, wie
/// Markup, das aus einem Attribut ausbricht (*dangling markup*). Die Suche
/// bezahlt ihre Knoten aus der Arbeitsquote.
pub(crate) fn element_target(
    agent: &Agent,
    host: &WindowHost,
    element: NodeId,
) -> Completion<String> {
    element_target_with(agent, host, element, None)
}

/// [`element_target`] mit einem Ziel, das vorgeht, wenn es eins gibt (beim
/// Absenden `formtarget` der Schaltfläche).
pub(crate) fn element_target_with(
    agent: &Agent,
    host: &WindowHost,
    element: NodeId,
    target: Option<String>,
) -> Completion<String> {
    let target = match target {
        Some(target) => target,
        None => target_attribute(agent, host, element)?,
    };
    if target.contains(['\t', '\n', '\r']) && target.contains('<') {
        return Ok("_blank".to_owned());
    }
    Ok(target)
}

fn target_attribute(agent: &Agent, host: &WindowHost, element: NodeId) -> Completion<String> {
    const BATCH: usize = 256;
    let document = host.document.borrow();
    if let Some(target) = document
        .element(element)
        .and_then(|data| data.attribute("target"))
    {
        return Ok(target.to_string_lossy());
    }
    let Some(root) = document.node_document(element) else {
        return Ok(String::new());
    };
    let mut node = Some(root);
    let mut seen = 0usize;
    while let Some(current) = node {
        seen = seen.saturating_add(1);
        if seen.is_multiple_of(BATCH) {
            spend_nodes(agent, BATCH)?;
        }
        if let Some(data) = document.element(current)
            && data.is_html("base")
            && let Some(target) = data.attribute("target")
        {
            return Ok(target.to_string_lossy());
        }
        node = document.following(current, root);
    }
    spend_nodes(agent, seen % BATCH)?;
    Ok(String::new())
}

/// Der Quelltext einer `javascript:`-URL (*evaluate a javascript: URL*,
/// Schritte 2 und 3): alles nach dem Schema, prozentdekodiert und als UTF-8
/// gelesen.
pub(crate) fn javascript_source(url: &Url) -> Vec<u16> {
    let serialized = url.serialize(false);
    let encoded = serialized
        .strip_prefix("javascript:")
        .unwrap_or(&serialized);
    let bytes = mb_url::percent::percent_decode(encoded.as_bytes());
    String::from_utf8_lossy(&bytes).encode_utf16().collect()
}
