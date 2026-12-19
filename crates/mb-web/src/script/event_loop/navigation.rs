//! Die Navigation eines Frames (HTML, Abschnitt 7.4.2, *navigate*, und
//! 7.5.1, *populate a history entry's document by fetching*) und sein
//! Laden bis `load` (*the end*, *completely finish loading*). Wann eine
//! Navigation beginnt, entscheidet [`crate::script::navigate`].
//!
//! Die Task einer Navigation ([`Task::Navigate`](super::Task::Navigate))
//! holt das Dokument, wenn es keine neuere Navigation gibt: den Inhalt von
//! `srcdoc`, ein leeres `about:blank` oder die Bytes hinter der URL aus dem
//! Budget der Seite. Lässt es sich nicht holen, bekommt der Frame ein
//! leeres Dokument, wie die Fehlerseite der Browser, und `load` kommt
//! trotzdem. Die Task einer `javascript:`-URL
//! ([`Task::JavascriptUrl`](super::Task::JavascriptUrl)) führt deren
//! Quelltext aus; ein String als Ergebnis wird das Dokument. Bevor das
//! neue Dokument das alte ersetzt, bekommt das alte `pagehide` und
//! `unload`. Zeigt der Frame noch sein erstes `about:blank`, bleibt sein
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
//! document*). Geholte Dateien mit einer XML-Endung
//! ([`crate::page::xml_content_type`]) liest der XML-Parser in ein
//! XML-Dokument (*page load processing model for XML files*); er hält
//! ebenso an HTML-`script` und an `iframe` an. Danach kommt *the end* wie
//! im obersten Fenster: `defer`, `DOMContentLoaded`, und wenn nichts mehr
//! aufhält, `load` und `pageshow` am Fenster des Frames und `load` an
//! seinem `iframe`.

#![forbid(unsafe_code)]

use std::rc::Rc;

use mb_base::DomString;
use mb_dom::{ContentType, NodeId};
use mb_encoding::Encoding;
use mb_html::encoding::Confidence;
use mb_html::{DocumentParser, Options, Pause, ScriptingMode};
use mb_js::platform::idl;
use mb_js::value::Kind;
use mb_url::Url;

use super::Scripts;
use crate::bindings::dom_parsing::show_parse_error;
use crate::page::{BaseTracker, xml_content_type};
use crate::script::element::{self, Prepared};
use crate::script::frames::{
    NavigationTarget, REALM_STEPS, iframe_load_event_steps, matches_about_blank, retire_window,
};
use crate::script::host::{WindowHost, fire_load, fire_page_show, update_readiness};
use crate::script::navigate::{self, HistoryHandling};
use crate::script::windows::{DocumentInfo, MAX_FRAMES, NewWindow, WindowState};
use crate::script::{DocumentReadiness, ReportKind};

/// Was der Parser eines Frames liest: schon dekodierten Text (`srcdoc`,
/// `about:blank`) oder Bytes, deren Kodierung er bestimmt.
enum Input {
    Text(DomString),
    Bytes(Vec<u8>),
}

/// Woher die Basis-URL eines neuen Dokuments kommt: bei einem geholten
/// Dokument, ob es ein `srcdoc` ist (dann und bei `about:blank` gilt die
/// Basis-URL des Dokuments, in dem der Frame steckt); bei dem Dokument
/// einer `javascript:`-URL die *about base URL* des alten Dokuments, falls
/// es eine hatte.
enum DocumentBase {
    Fetched(bool),
    About(Option<Url>),
}

/// Der Parser eines Frames: der HTML-Parser oder, für Dateien mit einer
/// XML-Endung, der XML-Parser.
enum FrameParser {
    Html(Box<DocumentParser>),
    Xml(mb_xml::DocumentParser),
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

/// Ein neues Dokument für eine Navigation (*create and initialize a
/// Document object*): *type* „html“, wenn `html`, und *allow declarative
/// shadow roots* wahr.
fn create_navigated_document(host: &WindowHost, html: bool, content_type: ContentType) -> NodeId {
    let mut store = host.document.borrow_mut();
    let document = store.create_document(html, content_type, false);
    store.set_allow_declarative_shadow_roots(document, true);
    document
}

impl Scripts {
    /// Die Task einer Navigation des Frames `window` mit der Nummer `id` zu
    /// `target`: holt das Dokument, wenn keine neuere Navigation wartet,
    /// und lädt es ([`Scripts::load_document`]).
    pub(super) fn navigate_window(
        &mut self,
        window: usize,
        id: u64,
        target: NavigationTarget,
        history: HistoryHandling,
    ) {
        let Some(window) = self.host.window(window).filter(|w| w.is_active()) else {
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
            // Den Körper eines POST kann der Lader noch nicht schicken; er
            // liefert die Datei wie für GET.
            NavigationTarget::Url(url) | NavigationTarget::Post(url, _) => {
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
        self.load_document(&window, url, input, DocumentBase::Fetched(srcdoc), history);
    }

    /// Die Task der geplanten Navigation von `form` mit der Nummer `id`
    /// (*plan to navigate*): Wartet keine neuere Absendung desselben
    /// Formulars und zeigt das Fenster, von dem sie ausging, noch das
    /// Dokument des Formulars von damals, navigiert sie ihr Ziel
    /// ([`navigate::navigate`], [`super::host::PlannedNavigation`]).
    pub(super) fn run_planned_navigation(&mut self, form: NodeId, id: u64) {
        let Some(planned) = self.host.take_planned_navigation(form, id) else {
            return;
        };
        // Eine Task gehört zu ihrem Dokument (*element task*); ist es nicht
        // mehr aktiv, läuft sie nicht.
        let Some(source) = self
            .host
            .window(planned.window)
            .filter(|source| source.is_active() && source.document() == planned.document)
        else {
            return;
        };
        let Some(target) = self
            .host
            .window(planned.target)
            .filter(|target| target.is_active())
        else {
            return;
        };
        let (request, history) = (planned.request, planned.history);
        self.host.form_navigation.set(true);
        self.run_host_steps(|agent, scope, host| {
            navigate::navigate(agent, scope, host, &target, request, &source, history)
        });
        self.host.form_navigation.set(false);
    }

    /// Die Task einer `javascript:`-URL im Fenster `window` mit der Nummer
    /// `id` (*navigate to a javascript: URL*, *evaluate a javascript:
    /// URL*): Ihr Quelltext läuft als klassisches Skript im Realm des
    /// Fensters. Ergibt er einen String, wird der als UTF-8 das neue
    /// Dokument mit der URL des alten; sonst bleibt alles, wie es ist, und
    /// beim ersten Einfügen eines `iframe`, dessen Frame noch das erste
    /// `about:blank` zeigt, kommt sein `load`. Im obersten Fenster lädt das
    /// neue Dokument der Einbetter, und der Bericht sagt es.
    pub(super) fn run_javascript_url(
        &mut self,
        window: usize,
        id: u64,
        url: Url,
        initial_insertion: bool,
    ) {
        let Some(window) = self.host.window(window).filter(|w| w.is_active()) else {
            return;
        };
        if window.navigation.get() != id {
            return;
        }
        window.navigation.set(0);
        let initial_blank = window.is_initial_blank();
        let source = navigate::javascript_source(&url);
        let realm = window.realm;
        let previous = std::mem::replace(&mut self.task_realm, realm);
        let budget = Rc::clone(&self.budget);
        let result = self.agent.scope(|agent, scope| {
            agent
                .evaluate_script_within(scope, realm, &source, budget)
                .map(|value| {
                    matches!(agent.heap().get(value).kind(), Kind::String(_))
                        .then(|| idl::scalar_values(&idl::string_units(agent, value)))
                })
        });
        let text = match result {
            Ok(text) => text,
            Err(error) => {
                self.script_result(Err(error));
                None
            }
        };
        self.checkpoint();
        self.task_realm = previous;
        // Hat das Skript den Frame entfernt oder neu navigiert, bleibt es
        // dabei.
        if self.stopped || !window.is_active() || window.navigation.get() != 0 {
            return;
        }
        let Some(text) = text else {
            window.loading.set(false);
            if let Some(container) = window.container
                && initial_insertion
                && initial_blank
                && window.is_initial_blank()
            {
                self.run_host_steps(|agent, scope, host| {
                    iframe_load_event_steps(agent, scope, host, container)
                });
            }
            return;
        };
        if window.container.is_none() {
            self.host.report(
                ReportKind::Unsupported,
                "Neues Dokument aus javascript: im obersten Fenster (lädt der Einbetter)"
                    .to_owned(),
            );
            return;
        }
        // Das neue Dokument erbt die *about base URL* des alten, so löst es
        // in einem `srcdoc` oder `about:blank` weiter gegen die Basis-URL
        // auf, in der das alte entstand.
        let text = DomString::from_code_units(&text);
        let about_base = (window.url().scheme() == "about").then(|| window.fallback_base());
        self.load_document(
            &window,
            window.url(),
            Input::Text(text),
            DocumentBase::About(about_base),
            HistoryHandling::Replace,
        );
    }

    /// Lädt das Dokument eines Frames (*finalize a cross-document
    /// navigation*): Erst bekommen das alte Dokument und die Dokumente
    /// seiner Frames `pagehide` und `unload` ([`navigate::unload_document`]).
    /// Zeigt der Frame danach noch sein erstes `about:blank`, bleibt sein
    /// `Window` mit Realm, und nur das Dokument wechselt (*initialize the
    /// document object*); sonst bekommt er ein neues `Window`. Fügt die
    /// Navigation dem Verlauf einen Eintrag hinzu, zählt `history.length`
    /// einen mehr. Dann parst der Frame das Dokument mit seinen Skripten bis
    /// *the end*.
    fn load_document(
        &mut self,
        window: &Rc<WindowState>,
        url: Url,
        input: Input,
        base: DocumentBase,
        history: HistoryHandling,
    ) {
        let Some(container) = window.container else {
            return;
        };
        self.run_host_steps(|agent, scope, host| {
            navigate::unload_document(agent, scope, host, window)
        });
        if self.stopped || !window.is_active() {
            return;
        }
        // `srcdoc` und `about:blank` lösen gegen die Basis-URL des
        // Dokuments auf, in dem der Frame steckt (*about base URL*).
        let (srcdoc, about_base) = match base {
            DocumentBase::Fetched(srcdoc) => {
                let about = srcdoc || matches_about_blank(&url);
                (srcdoc, about.then(|| self.host.base_of(container)))
            }
            DocumentBase::About(about_base) => (false, about_base),
        };
        let base = BaseTracker::new(about_base.as_ref().unwrap_or(&url));
        let fallback = window
            .parent
            .and_then(|parent| self.host.window(parent))
            .map_or(Encoding::Utf8, |parent| parent.encoding());
        // Bis M3 MIME-Typen bringt, entscheidet die Endung.
        let xml = match &input {
            Input::Bytes(_) => xml_content_type(&url),
            Input::Text(_) => None,
        };
        let content_type = xml.unwrap_or(ContentType::TextHtml);
        let document = create_navigated_document(&self.host, xml.is_none(), content_type);
        let (parser, encoding) = match &input {
            Input::Bytes(bytes) if xml.is_some() => {
                let mut parser = mb_xml::DocumentParser::new(bytes, &mb_xml::Options::default());
                parser.build_into(document);
                parser.pause_at_scripts();
                parser.pause_at_connections();
                parser.limit_bytes(self.host.parser_limit);
                let encoding = parser.encoding().unwrap_or(Encoding::Utf8);
                (FrameParser::Xml(parser), encoding)
            }
            Input::Bytes(bytes) => {
                let mut parser = DocumentParser::from_bytes(bytes, fallback, OPTIONS);
                self.prepare_parser(&mut parser, document, srcdoc);
                let encoding = parser.encoding();
                (FrameParser::Html(Box::new(parser)), encoding)
            }
            Input::Text(text) => {
                let mut parser = DocumentParser::new(text.code_points(), OPTIONS);
                self.prepare_parser(&mut parser, document, srcdoc);
                let encoding = parser.encoding();
                (FrameParser::Html(Box::new(parser)), encoding)
            }
        };
        let info = DocumentInfo {
            url,
            encoding,
            base,
        };
        let window = if window.is_initial_blank() {
            self.replace_document(window, document, info);
            Rc::clone(window)
        } else {
            match self.renew_window(window, document, info) {
                Some(window) => window,
                None => {
                    // Ohne neues Fenster bleibt der Frame beim alten
                    // Dokument und hält nichts mehr auf.
                    window.loading.set(false);
                    return;
                }
            }
        };
        if history == HistoryHandling::Push {
            let length = &self.host.history_length;
            length.set(length.get().saturating_add(1));
        }
        let bytes = match input {
            Input::Bytes(bytes) => Some(bytes),
            Input::Text(_) => None,
        };
        match parser {
            FrameParser::Html(parser) => {
                self.parse_frame(&window, *parser, bytes.as_deref(), srcdoc);
            }
            FrameParser::Xml(parser) => self.parse_xml_frame(&window, parser),
        }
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
                    // *tree construction*, „text“, `</script>`.
                    let (prepared, base) = match self.prepare_parser_script(window, node) {
                        Some(Some(prepared)) => prepared,
                        Some(None) => continue,
                        None => return,
                    };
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
                    let document =
                        create_navigated_document(&self.host, true, ContentType::TextHtml);
                    self.prepare_parser(&mut parser, document, srcdoc);
                    let info = DocumentInfo {
                        url: window.url(),
                        encoding: parser.encoding(),
                        base: BaseTracker::new(&window.fallback_base()),
                    };
                    self.replace_document(window, document, info);
                }
                Pause::Connected => {
                    self.create_parser_elements(&mut parser);
                    self.run_post_connection();
                }
                Pause::Finished => break,
            }
        }
        self.finish_frame_parsing(window);
    }

    /// Parst das XML-Dokument des Frames `window` wie
    /// [`Scripts::parse_frame`]: Der XML-Parser hält an jedem HTML-`script`
    /// (HTML, „Parsing XML documents“, *when the element's end tag is
    /// subsequently parsed*) und an jedem `iframe` an. Den Parser leiht
    /// niemand aus, weil `document.write()` in einem XML-Dokument wirft.
    /// Nach einem fatalen Fehler zeigt das Dokument nur noch `parsererror`.
    fn parse_xml_frame(&mut self, window: &Rc<WindowState>, mut parser: mb_xml::DocumentParser) {
        loop {
            if self.stopped || !window.is_active() {
                return;
            }
            let pause = parser.resume(&mut self.host.document.borrow_mut());
            match pause {
                mb_xml::Pause::Script(node) => {
                    let (prepared, base) = match self.prepare_parser_script(window, node) {
                        Some(Some(prepared)) => prepared,
                        Some(None) => continue,
                        None => return,
                    };
                    self.run_parser_script_steps(window, node, prepared, &base);
                }
                mb_xml::Pause::Connected => self.run_post_connection(),
                mb_xml::Pause::Finished => break,
            }
        }
        if let Some(error) = parser.error() {
            show_parse_error(
                &mut self.host.document.borrow_mut(),
                window.document(),
                &error,
            );
        }
        self.finish_frame_parsing(window);
    }

    /// Am Ende eines `script` des Parsers im Frame `window`: erst die
    /// Mikroaufgaben und die gemeldeten Schritte nach dem Einfügen, dann
    /// bereitet es `node` vor (*prepare the script element*). Gibt das
    /// Vorbereitete mit der Basis-URL zurück, innen `None`, wenn das Skript
    /// nicht läuft, und außen `None`, wenn das Parsen enden muss, weil die
    /// Seite angehalten hat oder das Fenster seinen Browsing-Kontext
    /// verloren hat.
    fn prepare_parser_script(
        &mut self,
        window: &Rc<WindowState>,
        node: NodeId,
    ) -> Option<Option<(Prepared, Url)>> {
        self.host
            .document
            .borrow_mut()
            .perform_microtask_checkpoint();
        self.run_post_connection();
        if self.stopped || !window.is_active() {
            return None;
        }
        let base = self.host.module_base(window);
        let prepared = {
            let mut document = self.host.document.borrow_mut();
            let scripting = document.node_document(node) == Some(window.document());
            element::prepare(&mut document, node, &base, scripting)
        };
        Some((prepared != Prepared::Skip).then_some((prepared, base)))
    }

    /// Nach dem Dateiende im Frame `window`: die letzten Mikroaufgaben und
    /// Schritte nach dem Einfügen, dann *the end*.
    fn finish_frame_parsing(&mut self, window: &Rc<WindowState>) {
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
            fire_load(agent, scope, host, window)?;
            fire_page_show(agent, scope, host, window)
        });
        // *completely finish loading*: Ab jetzt ersetzt eine Navigation von
        // `location` oder vom `iframe` den Eintrag nicht mehr.
        window.completely_loaded.set(true);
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
