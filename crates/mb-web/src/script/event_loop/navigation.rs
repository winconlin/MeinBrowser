//! Die Navigation eines Frames (HTML, Abschnitt 7.4.2, *navigate*, und
//! 7.5.1, *populate a history entry's document by fetching*) und sein
//! Laden bis `load` (*the end*, *completely finish loading*).
//!
//! Die Task einer Navigation ([`Task::Navigate`](super::Task::Navigate))
//! holt das Dokument, wenn es keine neuere Navigation gibt: den Inhalt von
//! `srcdoc`, ein leeres `about:blank` oder die Bytes hinter der URL aus dem
//! Budget der Seite. Lässt es sich nicht holen, bekommt der Frame ein
//! leeres Dokument, wie die Fehlerseite der Browser, und `load` kommt
//! trotzdem. Zeigt der Frame noch sein erstes `about:blank`, bleibt sein
//! `Window` mit Realm, und nur das Dokument wechselt (*initialize the
//! document object*); sonst bekommt der Browsing-Kontext ein neues `Window`
//! in einem neuen Realm, und sein `WindowProxy` zeigt darauf. Das alte
//! Fenster verliert dann seinen Browsing-Kontext.
//!
//! Der Parser des Frames läuft in derselben Task bis zum Dateiende, mit
//! den Skripten darin wie der Parser der Seite ([`crate::page`]): Er hält
//! an jedem `script` und an jedem `iframe` an. Die Kodierung bestimmt er
//! aus den Bytes, ohne Angabe gilt die des Elternfensters (*encoding
//! sniffing algorithm*, Schritt 8). `srcdoc` ist schon Text, und sein
//! Dokument bleibt ohne DOCTYPE im No-Quirks-Modus (*iframe srcdoc
//! document*). Danach kommt *the end* wie im obersten Fenster: `defer`,
//! `DOMContentLoaded`, und wenn nichts mehr aufhält, `load` am Fenster des
//! Frames und an seinem `iframe`.

#![forbid(unsafe_code)]

use std::rc::Rc;

use mb_base::DomString;
use mb_dom::{ContentType, NodeId};
use mb_encoding::Encoding;
use mb_html::encoding::Confidence;
use mb_html::{DocumentParser, Options, Pause, ScriptingMode};
use mb_url::Url;

use super::Scripts;
use crate::page::BaseTracker;
use crate::script::element::{self, Prepared};
use crate::script::frames::{
    NavigationTarget, REALM_STEPS, iframe_load_event_steps, matches_about_blank, retire_window,
};
use crate::script::host::{fire_load, update_readiness};
use crate::script::windows::{DocumentInfo, MAX_FRAMES, NewWindow, WindowState};
use crate::script::{DocumentReadiness, ReportKind};

/// Was der Parser eines Frames liest: schon dekodierten Text (`srcdoc`,
/// `about:blank`) oder Bytes, deren Kodierung er bestimmt.
enum Input {
    Text(DomString),
    Bytes(Vec<u8>),
}

/// Die Einstellungen des Parsers eines Frames.
const OPTIONS: Options = Options {
    scripting: ScriptingMode::Normal,
    collect_errors: false,
};

/// `about:srcdoc`, die URL jedes *iframe srcdoc document*.
fn about_srcdoc() -> Url {
    Url::parse("about:srcdoc", None).expect("about:srcdoc ist eine gültige URL")
}

impl Scripts {
    /// Die Task einer Navigation des Frames von `iframe` mit der Nummer
    /// `id` zu `target`: holt das Dokument, gibt es dem Fenster des Frames
    /// oder einem neuen und parst es mit seinen Skripten bis *the end*.
    pub(super) fn navigate_frame(&mut self, iframe: NodeId, id: u64, target: NavigationTarget) {
        let Some(window) = self.host.frame_window(iframe) else {
            return;
        };
        if window.navigation.get() != id {
            return;
        }
        // Ab hier wartet keine Navigation mehr (*ongoing navigation*).
        window.navigation.set(0);
        let (url, input, srcdoc) = match target {
            NavigationTarget::Srcdoc(text) => (about_srcdoc(), Input::Text(text), true),
            NavigationTarget::Blank(url) => (url, Input::Text(DomString::new()), false),
            NavigationTarget::Url(url) => {
                let bytes = self.host.load_file(&url);
                if bytes.is_none() {
                    self.host.report(
                        ReportKind::LoadFailed,
                        format!("Dokument nicht geladen: {}", url.serialize(false)),
                    );
                }
                (url, Input::Bytes(bytes.unwrap_or_default()), false)
            }
        };
        // `srcdoc` und `about:blank` lösen gegen die Basis-URL des
        // Dokuments auf, in dem der Frame steckt (*about base URL*).
        let base = if srcdoc || matches_about_blank(&url) {
            BaseTracker::new(&self.host.base_of(iframe))
        } else {
            BaseTracker::new(&url)
        };
        let fallback = window
            .parent
            .and_then(|parent| self.host.window(parent))
            .map_or(Encoding::Utf8, |parent| parent.encoding());
        let mut parser = match &input {
            Input::Text(text) => DocumentParser::new(text.code_points(), OPTIONS),
            Input::Bytes(bytes) => DocumentParser::from_bytes(bytes, fallback, OPTIONS),
        };
        let document =
            self.host
                .document
                .borrow_mut()
                .create_document(true, ContentType::TextHtml, false);
        self.prepare_parser(&mut parser, document, srcdoc);
        let info = DocumentInfo {
            url,
            encoding: parser.encoding(),
            base,
        };
        let window = if window.is_initial_blank() {
            self.replace_document(&window, document, info);
            window
        } else {
            match self.renew_window(&window, document, info) {
                Some(window) => window,
                None => {
                    // Ohne neues Fenster bleibt der Frame beim alten
                    // Dokument und hält nichts mehr auf.
                    window.loading.set(false);
                    return;
                }
            }
        };
        let bytes = match input {
            Input::Bytes(bytes) => Some(bytes),
            Input::Text(_) => None,
        };
        self.parse_frame(&window, parser, bytes.as_deref(), srcdoc);
    }

    /// Gibt dem Fenster `window` das Dokument `document`. Das alte wird
    /// entladen: Die Frames darin verlieren ihren Browsing-Kontext, mit
    /// allen Fenstern darin (*unload a document and its descendants*,
    /// *destroy a child navigable*).
    fn replace_document(&mut self, window: &WindowState, document: NodeId, info: DocumentInfo) {
        let children = window.children.borrow().clone();
        for child in children {
            retire_window(&mut self.agent, &self.host, child);
        }
        self.host.replace_window_document(window, document, info);
    }

    /// Stellt den Parser eines Frames ein: Er baut in `document`, hat die
    /// Grenze der Seite für Parser und hält an Frames an.
    fn prepare_parser(&self, parser: &mut DocumentParser, document: NodeId, srcdoc: bool) {
        parser.build_into(document);
        if srcdoc {
            parser.iframe_srcdoc();
        }
        parser.limit_bytes(self.host.parser_limit);
        parser.pause_at_connections();
    }

    /// Ein neues `Window` in einem neuen Realm für den Browsing-Kontext von
    /// `old`, mit dem Dokument `document`; der `WindowProxy` bleibt und
    /// zeigt auf das neue. `old` verliert danach seinen Browsing-Kontext.
    /// `None`, wenn die Seite kein Fenster mehr anlegen darf
    /// ([`MAX_FRAMES`]) oder die Quote oder der Heap nicht reicht.
    fn renew_window(
        &mut self,
        old: &Rc<WindowState>,
        document: NodeId,
        info: DocumentInfo,
    ) -> Option<Rc<WindowState>> {
        if self.host.created_windows.get() >= MAX_FRAMES {
            return None;
        }
        let realm = old.realm;
        let host = Rc::clone(&self.host);
        let budget = Rc::clone(&self.budget);
        let created = self.agent.with_execution_budget(budget, |agent| {
            agent.spend_host_steps(REALM_STEPS)?;
            agent.scope(|agent, scope| {
                let proxy = agent.global_this(scope, realm);
                let handle = agent.heap_mut().persist(proxy);
                *host.reused_proxy.borrow_mut() = Some(handle);
            });
            agent.create_realm()
        });
        if let Some(handle) = self.host.reused_proxy.borrow_mut().take() {
            self.agent.heap_mut().release(handle);
        }
        let realm = match created {
            Ok(realm) => realm,
            Err(abrupt) => {
                self.abrupt(abrupt);
                return None;
            }
        };
        let window = self.host.add_window(NewWindow {
            realm,
            document,
            parent: old.parent,
            container: old.container,
            depth: old.depth,
            url: info.url,
            encoding: info.encoding,
            base: info.base,
            readiness: DocumentReadiness::Loading,
            name: old.name(),
        });
        window.clear_initial_blank();
        window.loading.set(true);
        retire_window(&mut self.agent, &self.host, old.id);
        Some(window)
    }

    /// Parst das Dokument des Frames `window` mit seinen Skripten wie die
    /// Seite ([`crate::page`]); danach *the end*. Verlangt ein `meta` eine
    /// andere Kodierung, beginnt der Frame mit einem neuen Dokument von
    /// vorn. Verliert das Fenster dabei seinen Browsing-Kontext, endet das
    /// Parsen.
    fn parse_frame(
        &mut self,
        window: &Rc<WindowState>,
        mut parser: DocumentParser,
        bytes: Option<&[u8]>,
        srcdoc: bool,
    ) {
        loop {
            if self.stopped || !window.is_active() {
                return;
            }
            let pause = parser.resume(&mut self.host.document.borrow_mut());
            match pause {
                Pause::Script(node) => {
                    // *tree construction*, „text“, `</script>`: erst die
                    // Mikroaufgaben, dann das Skript.
                    self.host
                        .document
                        .borrow_mut()
                        .perform_microtask_checkpoint();
                    self.run_post_connection();
                    if self.stopped || !window.is_active() {
                        return;
                    }
                    let base = self.host.module_base(window);
                    let prepared = {
                        let mut document = self.host.document.borrow_mut();
                        let scripting = document.node_document(node) == Some(window.document());
                        element::prepare(&mut document, node, &base, scripting)
                    };
                    if prepared == Prepared::Skip {
                        continue;
                    }
                    match self.run_parser_script(window, parser, node, prepared, &base) {
                        Some(back) => parser = back,
                        None => return,
                    }
                }
                Pause::ChangeEncoding(encoding) => {
                    let Some(bytes) = bytes else {
                        return;
                    };
                    parser = DocumentParser::with_encoding(
                        bytes,
                        encoding,
                        Confidence::Certain,
                        OPTIONS,
                    );
                    let document = self.host.document.borrow_mut().create_document(
                        true,
                        ContentType::TextHtml,
                        false,
                    );
                    self.prepare_parser(&mut parser, document, srcdoc);
                    let info = DocumentInfo {
                        url: window.url(),
                        encoding: parser.encoding(),
                        base: BaseTracker::new(&window.fallback_base()),
                    };
                    self.replace_document(window, document, info);
                }
                Pause::Connected => self.run_post_connection(),
                Pause::Finished => break,
            }
        }
        self.host
            .document
            .borrow_mut()
            .perform_microtask_checkpoint();
        self.run_post_connection();
        if self.stopped || !window.is_active() {
            return;
        }
        self.finish_parsing(window);
    }

    /// *the end* ab Schritt 7 für das Fenster `window`: Das Dokument wird
    /// `complete`, und `load` kommt an das Fenster. Ein Frame hält das
    /// Elternfenster dann nicht mehr auf, und `load` kommt an sein `iframe`
    /// (*completely finish loading*, *iframe load event steps*), auch nach
    /// `document.open()` und `close()`.
    pub(super) fn load_window(&mut self, window: &Rc<WindowState>) {
        // Vor den Ereignissen: Navigiert ein Handler den Frame neu, hält er
        // das Elternfenster wieder auf.
        window.loading.set(false);
        self.run_host_steps(|agent, scope, host| {
            update_readiness(agent, scope, host, window, DocumentReadiness::Complete)?;
            fire_load(agent, scope, host, window)
        });
        let Some(container) = window.container else {
            return;
        };
        if window.is_active() {
            self.run_host_steps(|agent, scope, host| {
                iframe_load_event_steps(agent, scope, host, container)
            });
        }
    }
}
