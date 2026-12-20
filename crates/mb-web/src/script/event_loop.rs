//! Die Ereignisschleife einer Seite (HTML, Abschnitt 8.1.7): Tasks,
//! Microtask-Checkpoints und Zeitgeber, mit einer Quote je Task.

#![forbid(unsafe_code)]

mod navigation;

use std::rc::Rc;

use mb_base::{Budget, DomString};
use mb_dom::NodeId;
use mb_html::DocumentParser;
use mb_js::PromiseState;
use mb_js::agent::{Abrupt, Agent, Completion};
use mb_js::heap::{Local, Options, Persistent, Scope};
use mb_js::operations::{call, is_callable};
use mb_js::platform::idl::string_units;
use mb_js::realm::RealmId;
use mb_js::script::ScriptError;
use mb_js::value::Value;

use mb_url::Url;

use super::element::Prepared;
use super::host::{
    HostDocument, Task, WindowHost, fire_at_document, fire_at_element, notify_rejection,
    release_timer, report_error, report_exception, report_value, update_readiness,
};
use super::inserted;
use super::messaging;
use super::modules::{LoadFile, ModuleScript};
use super::parser::{self, with_parser};
use super::submission::RequestBody;
use super::windows::{NewWindow, WindowState};
use super::{Clock, DocumentReadiness, ReportKind, ScriptReport, Scripting, TASK_COST};
use crate::bindings::custom_elements;
use crate::bindings::event_handlers;

/// Ein Skript in der Liste, die nach dem Parsen läuft (*list of scripts
/// that will execute when the document has finished parsing*), mit seinem
/// Element: ein klassisches mit `defer`, geladen oder nicht, mit seiner URL,
/// oder ein Modulskript, dessen Graph sich laden ließ oder nicht
/// (*result* ist *null*).
pub(crate) enum Deferred {
    Classic {
        element: NodeId,
        source: Option<Vec<u16>>,
        url: String,
    },
    Module {
        element: NodeId,
        external: bool,
        script: Option<ModuleScript>,
    },
}

/// So viele Millisekunden kostet eine Task, die ihre Quote verbraucht, auf
/// der virtuellen Uhr. So endet [`Scripts::run_until_idle`] auch bei
/// endlosen Mikroaufgaben an seiner Grenze.
const EXHAUSTED_MS: f64 = 1.0;

/// Die Skripte einer Seite: der Agent mit dem Realm des Dokuments und
/// seinem Host.
pub(crate) struct Scripts {
    agent: Agent,
    /// Der Realm des obersten Fensters.
    realm: RealmId,
    /// Der Realm, an dessen Fenster eine Ausnahme der laufenden Task kommt
    /// (*report an exception*): der des Skripts oder Zeitgebers, sonst der
    /// des obersten Fensters.
    task_realm: RealmId,
    host: Rc<WindowHost>,
    task_steps: u64,
    /// Die Quote der Task oder des Skripts, das gerade läuft. Auch die
    /// Listener von `error` und `unhandledrejection` bezahlen aus ihr.
    budget: Rc<Budget>,
    /// Wie viele Schritte `budget` hatte, als die Seite zuletzt abrechnete.
    budget_steps: u64,
    /// Was von der Quote der Seite noch übrig ist, ohne das, was `budget`
    /// seit der letzten Abrechnung verbraucht hat.
    page_left: u64,
    /// Ob der Heap voll war oder die Quote der Seite verbraucht ist; dann
    /// laufen keine Skripte mehr.
    stopped: bool,
    /// Die Promises aus Evaluate von Modulskripten, die noch offen sind
    /// (Top-Level-`await`), mit dem Realm des Moduls; eine Ablehnung kommt
    /// in den Bericht.
    evaluations: Vec<(Persistent, RealmId)>,
}

impl std::fmt::Debug for Scripts {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Scripts")
            .field("stopped", &self.stopped)
            .finish_non_exhaustive()
    }
}

impl Drop for Scripts {
    fn drop(&mut self) {
        self.release_all();
    }
}

impl Scripts {
    /// Ein Agent mit einem Realm, dessen globales Objekt `Window` ist, für
    /// das Dokument aus `info`; `None`, wenn der Heap dafür nicht reicht.
    /// Module lädt er mit `load`, relativ zur Basis-URL des Dokuments.
    pub(crate) fn new(scripting: Scripting, load: LoadFile, info: HostDocument) -> Option<Scripts> {
        let mut agent = Agent::with_options(Options {
            limit: scripting.heap_bytes,
            ..Options::default()
        })
        .ok()?;
        let host = Rc::new(WindowHost::new(scripting.clock, Rc::from(load), &info));
        agent.set_host(Rc::<WindowHost>::clone(&host));
        let realm = agent.create_realm().ok()?;
        let document = info.document.borrow().root();
        host.add_window(NewWindow {
            realm,
            document,
            parent: None,
            container: None,
            depth: 0,
            url: info.url,
            encoding: info.encoding,
            base: info.base,
            readiness: DocumentReadiness::Loading,
            name: DomString::default(),
        });
        let steps = scripting.task_steps.min(scripting.page_steps);
        Some(Scripts {
            agent,
            realm,
            task_realm: realm,
            host,
            task_steps: scripting.task_steps,
            budget: Rc::new(Budget::new(steps)),
            budget_steps: steps,
            page_left: scripting.page_steps,
            stopped: false,
            evaluations: Vec::new(),
        })
    }

    /// Gibt alle Handles frei, die der Host und die Skripte halten.
    fn release_all(&mut self) {
        self.host.release_all(&mut self.agent);
        for (promise, _) in std::mem::take(&mut self.evaluations) {
            self.agent.heap_mut().release(promise);
        }
    }

    /// Die Basis-URL des Dokuments nach den Änderungen bis jetzt.
    pub(crate) fn document_base(&self) -> Url {
        self.host.document_base()
    }

    /// *execute the script element* für ein Modulskript mit der Quote, die
    /// gerade gilt, im Fenster `window` seines Dokuments: Zog es seit dem
    /// Vorbereiten um oder hat das Fenster keinen Browsing-Kontext mehr,
    /// etwa weil ein `defer`-Skript davor den Frame entfernte, läuft es
    /// nicht. Ließ sich sein Graph nicht laden, kommt `error` an das
    /// Element. Sonst *run a module script*: den *error to rethrow* melden
    /// oder das Modul ausführen, mit einem Microtask-Checkpoint danach; lehnt
    /// Evaluate ab, jetzt oder nach einem Top-Level-`await`, wird der Grund
    /// gemeldet. Ein externes Modul bekommt danach `load`.
    fn run_module(
        &mut self,
        window: &WindowState,
        element: NodeId,
        external: bool,
        script: Option<ModuleScript>,
    ) {
        if self.stopped || !window.is_active() || self.host.moved_since_preparation(element) {
            return;
        }
        let Some(script) = script else {
            self.run_host_steps(|agent, scope, host| {
                fire_at_element(agent, scope, host, element, "error")
            });
            return;
        };
        match script.0 {
            // *error to rethrow*: ohne den Wert selbst, nur mit der Meldung.
            Err(failure) if failure.kind == ReportKind::Exception => {
                let realm = window.realm;
                self.run_host_steps(|agent, scope, host| {
                    let null = agent.heap().local(scope, Value::NULL);
                    report_error(agent, scope, host, realm, failure.message, null)
                });
            }
            Err(failure) => self.host.report(failure.kind, failure.message),
            Ok(module) => {
                let budget = Rc::clone(&self.budget);
                let agent = &mut self.agent;
                let result = self.host.ignoring_destructive_writes(window, || {
                    agent.with_execution_budget(budget, |agent| {
                        agent.scope(|agent, scope| {
                            let promise = agent.evaluate_module(scope, module)?;
                            agent.mark_promise_handled(scope, promise);
                            Ok(agent.heap_mut().persist(promise))
                        })
                    })
                });
                match result {
                    Ok(promise) => self.evaluations.push((promise, window.realm)),
                    Err(abrupt) => self.abrupt(abrupt),
                }
            }
        }
        self.checkpoint();
        if external {
            self.run_host_steps(|agent, scope, host| {
                fire_at_element(agent, scope, host, element, "load")
            });
        }
    }

    /// Meldet die Modulskripte, deren Evaluate inzwischen abgelehnt ist.
    fn report_evaluations(&mut self) {
        let mut index = 0;
        while index < self.evaluations.len() && !self.stopped {
            let host = Rc::clone(&self.host);
            let evaluations = &self.evaluations;
            let budget = Rc::clone(&self.budget);
            let result = self.agent.with_execution_budget(budget, |agent| {
                agent.scope(|agent, scope| {
                    let Some((handle, realm)) = evaluations.get(index) else {
                        return Ok(None);
                    };
                    let realm = *realm;
                    let promise = agent.heap().get_persistent(handle);
                    let promise = agent.heap().local(scope, promise);
                    match agent.promise_state(promise) {
                        Some(PromiseState::Pending) => Ok(None),
                        Some(PromiseState::Rejected) => {
                            let reason = agent.promise_result(scope, promise);
                            if let Some(reason) = reason {
                                report_value(agent, scope, &host, realm, reason)?;
                            }
                            Ok(Some(()))
                        }
                        _ => Ok(Some(())),
                    }
                })
            });
            match result {
                Ok(None) => index += 1,
                Ok(Some(())) => {
                    let (handle, _) = self.evaluations.swap_remove(index);
                    self.agent.heap_mut().release(handle);
                }
                Err(abrupt) => self.abrupt(abrupt),
            }
        }
    }

    /// Wie weit das Dokument geladen ist.
    pub(crate) fn readiness(&self) -> DocumentReadiness {
        self.host.top().readiness()
    }

    /// Die URL, zu der das oberste Fenster zuletzt navigieren sollte.
    pub(crate) fn requested_navigation(&self) -> Option<Url> {
        self.host.requested_navigation.borrow().clone()
    }

    /// Der Körper zu [`Scripts::requested_navigation`], wenn ein Formular
    /// mit POST navigieren wollte.
    pub(crate) fn requested_body(&self) -> Option<RequestBody> {
        self.host.requested_body.borrow().clone()
    }

    /// *execute the script element* für ein klassisches Skript des Parsers,
    /// mit einer eigenen Quote: eingebettet ohne `url`, extern mit seiner
    /// URL und `None` als Quelltext, wenn es sich nicht laden ließ.
    pub(crate) fn execute_script(
        &mut self,
        element: NodeId,
        source: Option<&[u16]>,
        url: Option<&str>,
    ) {
        if self.stopped {
            return;
        }
        self.host.skip_parser_nodes();
        self.start_budget();
        if self.stopped {
            return;
        }
        self.apply_parsed_handlers();
        self.execute_classic(element, source, url);
    }

    /// Lässt gelten, was der Parser an `html` und `body` an Handlern aus
    /// Attributen setzte, bevor wieder JavaScript läuft
    /// ([`event_handlers::apply_parsed`]).
    fn apply_parsed_handlers(&mut self) {
        self.run_host_steps(|agent, scope, host| event_handlers::apply_parsed(agent, scope, host));
    }

    /// *execute the script element* für ein klassisches Skript mit der
    /// Quote, die gerade gilt, im Fenster seines Dokuments: Zog es seit dem
    /// Vorbereiten in ein anderes Dokument oder hat seins keinen
    /// Browsing-Kontext mehr, läuft es nicht. Ließ es sich nicht laden,
    /// kommt `error` an das Element (mit der URL im Bericht). Sonst läuft
    /// es mit dem Element als `document.currentScript`, und ein externes
    /// bekommt danach `load`.
    fn execute_classic(&mut self, element: NodeId, source: Option<&[u16]>, url: Option<&str>) {
        if self.host.moved_since_preparation(element) {
            return;
        }
        let Some(window) = self.host.browsing_window(element) else {
            return;
        };
        let Some(source) = source else {
            self.host.report(
                ReportKind::LoadFailed,
                format!("Skript nicht geladen: {}", url.unwrap_or_default()),
            );
            self.run_host_steps(|agent, scope, host| {
                fire_at_element(agent, scope, host, element, "error")
            });
            return;
        };
        // In einem Shadow Tree bleibt `currentScript` *null*.
        let current = {
            let document = self.host.document.borrow();
            (!document.is_shadow_root(document.root_of(element))).then_some(element)
        };
        let old = window.current_script.replace(current);
        let previous = std::mem::replace(&mut self.task_realm, window.realm);
        if url.is_some() {
            let host = Rc::clone(&self.host);
            host.ignoring_destructive_writes(&window, || {
                self.run_classic_script(window.realm, source)
            });
        } else {
            self.run_classic_script(window.realm, source);
        }
        self.task_realm = previous;
        window.current_script.set(old);
        if url.is_some() {
            self.run_host_steps(|agent, scope, host| {
                fire_at_element(agent, scope, host, element, "load")
            });
        }
    }

    /// Das Ende eines `script` des Parsers (*tree construction*, Modus
    /// „text“, `</script>`), wenn kein anderes Skript läuft, nach dem
    /// Microtask-Checkpoint: Der Host bekommt den Parser geliehen, die
    /// Einfügestelle rückt vor das nächste Zeichen, und das vorbereitete
    /// Skript läuft mit eigener Quote oder wartet
    /// ([`parser::schedule`]). Danach läuft jedes *pending parsing-blocking
    /// script*, auch eins, das ein Skript dabei geschrieben hat, ebenso mit
    /// eigener Quote. Gibt den Parser zurück; behält ihn der Host, ist er
    /// verloren (die Bindings legen ihn immer zurück).
    pub(crate) fn run_parser_script(
        &mut self,
        window: &Rc<WindowState>,
        mut parser: DocumentParser,
        element: NodeId,
        prepared: Prepared,
        base: &Url,
    ) -> Option<DocumentParser> {
        parser.enter_script();
        window.parser.borrow_mut().lend(parser);
        self.run_parser_script_steps(window, element, prepared, base);
        window.parser.borrow_mut().take()
    }

    /// Die Schritte von [`Scripts::run_parser_script`] ohne geliehenen
    /// Parser, so wie ein Skript des XML-Parsers läuft (HTML, „Parsing XML
    /// documents“): `element` ist vorbereitet; ein eingebettetes klassisches
    /// Skript läuft gleich, ein externes ohne `async` und `defer` wird das
    /// *pending parsing-blocking script* und läuft danach. In einem
    /// XML-Dokument wirft `document.write()`, also braucht niemand den
    /// Parser.
    pub(crate) fn run_parser_script_steps(
        &mut self,
        window: &Rc<WindowState>,
        element: NodeId,
        prepared: Prepared,
        base: &Url,
    ) {
        match prepared {
            Prepared::Inline(source) => self.execute_script(element, Some(&source), None),
            prepared => {
                // Module und Importmaps arbeiten mit JavaScript und haben
                // eine eigene Quote.
                if matches!(prepared, Prepared::Module { .. } | Prepared::ImportMap(_)) {
                    self.start_budget();
                }
                self.run_host_steps(|agent, _, host| {
                    parser::schedule(agent, host, window, element, prepared, base).map(drop)
                });
            }
        }
        with_parser(window, DocumentParser::leave_script);
        loop {
            let blocking = window.parser.borrow_mut().blocking.take();
            let Some(blocking) = blocking else {
                break;
            };
            with_parser(window, DocumentParser::enter_script);
            self.execute_script(
                blocking.element,
                blocking.source.as_deref(),
                Some(&blocking.url),
            );
            with_parser(window, DocumentParser::leave_script);
        }
    }

    /// *the end*, soweit es nach dem Dateiende sofort geschieht: Das
    /// Dokument wird `interactive` (mit `readystatechange`), die
    /// `defer`-Skripte und Module laufen in ihrer Reihenfolge, jedes mit
    /// eigener Quote, und eine Task für `DOMContentLoaded` kommt in die
    /// Warteschlange. Die Mikroaufgaben des Dokuments hat die Seite schon
    /// ausgeführt.
    pub(crate) fn finish_parsing(&mut self, window: &Rc<WindowState>) {
        self.host.skip_parser_nodes();
        self.start_budget();
        self.apply_parsed_handlers();
        self.run_host_steps(|agent, scope, host| {
            update_readiness(agent, scope, host, window, DocumentReadiness::Interactive)
        });
        self.run_deferred(window);
    }

    /// Das oberste Fenster, für die Seite.
    pub(crate) fn top(&self) -> Rc<WindowState> {
        self.host.top()
    }

    /// *the end* ab Schritt 5: die `defer`-Skripte und Module ohne
    /// `async` in ihrer Reihenfolge, jedes mit eigener Quote, dann eine
    /// Task für `DOMContentLoaded`.
    fn run_deferred(&mut self, window: &WindowState) {
        let deferred = std::mem::take(&mut window.parser.borrow_mut().deferred);
        for script in deferred {
            if self.stopped {
                break;
            }
            self.start_budget();
            if self.stopped {
                break;
            }
            match script {
                Deferred::Classic {
                    element,
                    source,
                    url,
                } => self.execute_classic(element, source.as_deref(), Some(&url)),
                Deferred::Module {
                    element,
                    external,
                    script,
                } => self.run_module(window, element, external, script),
            }
        }
        if !self.stopped {
            self.host
                .state
                .borrow_mut()
                .queue(Task::ContentLoaded(window.id));
        }
    }

    /// *the end*: Ist in einem Fenster `DOMContentLoaded` vorbei, kein
    /// `async`-Skript mehr offen und lädt kein Frame darin mehr (*delay
    /// the load event*), kommt die Task für sein `load`.
    fn queue_load_when_ready(&mut self) {
        if self.stopped {
            return;
        }
        for window in self.host.active_windows() {
            if window.content_loaded.get()
                && !window.load_queued.get()
                && window.pending_async.get() == 0
                && !self.host.has_loading_frames(&window)
            {
                window.load_queued.set(true);
                self.host.state.borrow_mut().queue(Task::Load(window.id));
            }
        }
    }

    /// Ein Skript mit eigener Task im Fenster `window` ist gelaufen; war es
    /// das letzte, kann `load` nach dem Checkpoint seiner Task kommen.
    fn script_task_done(&mut self, window: usize) {
        if let Some(window) = self.host.window(window) {
            window
                .pending_async
                .set(window.pending_async.get().saturating_sub(1));
        }
    }

    /// Bereitet die `script` vor und legt die Frames an oder räumt sie ab,
    /// die das Dokument gemeldet hat, außerhalb von JavaScript: an den
    /// Pausen des Parsers, nach dessen eigenen Mikroaufgaben. Eine eigene
    /// Quote wie ein Skript des Parsers.
    pub(crate) fn run_post_connection(&mut self) {
        let waiting = {
            let document = self.host.document.borrow();
            document.has_post_connection()
                || document.has_removed_frames()
                || document.has_custom_element_events()
        };
        if self.stopped || !waiting {
            return;
        }
        // Was der Parser bis hier anlegte, zählt nicht gegen die Grenze der
        // Skripte.
        self.host.skip_parser_nodes();
        self.start_budget();
        self.apply_parsed_handlers();
        // Die Upgrades und Rückrufe der Elemente, die der Parser einfügte,
        // kommen in eine eigene *element queue* und laufen vor den Skripten.
        self.run_host_steps(custom_elements::run_post_connection);
    }

    /// Die Custom Elements, die der Parser an dieser Pause anlegen lassen
    /// will ([`DocumentParser::pending_custom_element`]), außerhalb von
    /// JavaScript und mit einer eigenen Quote wie
    /// [`Scripts::run_post_connection`]. Für jedes (*create an element for
    /// a token* mit *will execute script*): Der Zähler
    /// *throw-on-dynamic-markup-insertion* steigt, ein Microtask-Checkpoint
    /// läuft, weil kein Skript läuft, dann entsteht das Element mit
    /// Konstruktor und Attributen, der Zähler sinkt, und es kommt an seinen
    /// Platz. Was so nicht entsteht, weil die Quote oder der Speicher
    /// ausgeht, setzt der Parser ohne Konstruktor ein.
    pub(crate) fn create_parser_elements(&mut self, parser: &mut DocumentParser) {
        if parser.pending_custom_element().is_none() {
            return;
        }
        if !self.stopped {
            self.host.skip_parser_nodes();
            self.start_budget();
            self.apply_parsed_handlers();
        }
        while !self.stopped
            && let Some(pending) = parser.pending_custom_element().cloned()
        {
            custom_elements::count_dynamic_markup(&self.host, &pending, true);
            self.checkpoint();
            let mut created = None;
            self.run_host_steps(|agent, scope, host| {
                created = Some(custom_elements::create_parser_element(
                    agent, scope, host, &pending,
                )?);
                Ok(())
            });
            custom_elements::count_dynamic_markup(&self.host, &pending, false);
            let Some(element) = created else {
                break;
            };
            self.run_host_steps(|agent, scope, host| {
                custom_elements::insert_parser_element(agent, scope, host, |document| {
                    parser.place_custom_element(document, Some(element));
                })
            });
        }
        parser.place_custom_elements(&mut self.host.document.borrow_mut());
        // Der Parser der Seite hat seine eigene Grenze.
        parser.take_growth();
    }

    /// Die Zeit der Seite in Millisekunden seit dem Zeitursprung.
    pub(crate) fn now(&self) -> f64 {
        self.host.now()
    }

    /// Die Berichte bis jetzt, und wie viele darüber hinaus fehlen.
    pub(crate) fn reports(&self) -> (Vec<ScriptReport>, usize) {
        let state = self.host.state.borrow();
        (state.reports.clone(), state.dropped)
    }

    /// Beginnt eine neue Quote für eine Task oder ein Skript des Parsers,
    /// höchstens so groß wie der Rest der Quote der Seite. Was die vorige
    /// verbraucht hat, rechnet [`Scripts::charge_page`] vorher ab, dazu
    /// kostet jede neue Quote die Seite [`TASK_COST`]. Bleibt dann nichts
    /// übrig, hält die Seite an; wer hier anfängt, prüft danach
    /// `self.stopped`.
    fn start_budget(&mut self) -> Rc<Budget> {
        self.charge_page();
        self.page_left = self.page_left.saturating_sub(TASK_COST);
        if self.page_left == 0 {
            self.stop_page();
        }
        let steps = self.task_steps.min(self.page_left);
        self.budget = Rc::new(Budget::new(steps));
        self.budget_steps = steps;
        Rc::clone(&self.budget)
    }

    /// Zieht von der Quote der Seite ab, was die laufende Quote seit der
    /// letzten Abrechnung verbraucht hat.
    fn charge_page(&mut self) {
        let remaining = self.budget.remaining();
        let used = self.budget_steps.saturating_sub(remaining);
        self.budget_steps = remaining;
        self.page_left = self.page_left.saturating_sub(used);
    }

    /// Die Quote der Seite ist verbraucht: Sie hält an wie bei vollem Heap.
    fn stop_page(&mut self) {
        if self.stopped {
            return;
        }
        self.host.report(
            ReportKind::Exhausted,
            "Arbeitsschritte der Seite verbraucht".to_owned(),
        );
        self.stopped = true;
        self.release_all();
    }

    /// Führt Schritte des Hosts aus, die JavaScript erreichen können, etwa
    /// ein Ereignis, mit der Quote, die gerade gilt, und meldet einen
    /// abrupten Abschluss.
    fn run_host_steps(
        &mut self,
        steps: impl FnOnce(&mut Agent, &Scope, &Rc<WindowHost>) -> Completion<()>,
    ) {
        if self.stopped {
            return;
        }
        let host = Rc::clone(&self.host);
        let budget = Rc::clone(&self.budget);
        let result = self.agent.with_execution_budget(budget, |agent| {
            agent.scope(|agent, scope| steps(agent, scope, &host))
        });
        if let Err(abrupt) = result {
            self.abrupt(abrupt);
        }
    }

    /// Führt ein klassisches Skript in `realm` aus (*run a classic
    /// script*) und danach einen Microtask-Checkpoint (*clean up after
    /// running script*), mit der Quote, die gerade gilt. Ein früher Fehler
    /// und eine Ausnahme werden gemeldet.
    fn run_classic_script(&mut self, realm: RealmId, source: &[u16]) {
        if self.stopped {
            return;
        }
        let budget = Rc::clone(&self.budget);
        let result = self.agent.scope(|agent, scope| {
            agent
                .evaluate_script_within(scope, realm, source, budget)
                .map(|_| ())
        });
        self.script_result(result);
        self.checkpoint();
    }

    /// Meldet, wie ein Skript endete.
    fn script_result(&mut self, result: Result<(), ScriptError>) {
        match result {
            Ok(()) => {}
            Err(ScriptError::Syntax(error)) => {
                let realm = self.task_realm;
                self.run_host_steps(|agent, scope, host| {
                    inserted::report_syntax_error(agent, scope, host, realm, error)
                });
            }
            Err(ScriptError::Unsupported(position)) => self.abrupt(Abrupt::Unsupported(position)),
            Err(ScriptError::Abrupt(abrupt)) => self.abrupt(abrupt),
        }
    }

    /// Meldet einen abrupten Abschluss. Bei vollem Heap hält die Seite an:
    /// Sie verwirft ihre Tasks und Zeitgeber und führt nichts mehr aus.
    /// Eine verbrauchte Quote kostet auf der virtuellen Uhr
    /// [`EXHAUSTED_MS`], wie sie auf der Uhr des Systems Zeit kostet.
    fn abrupt(&mut self, abrupt: Abrupt) {
        match abrupt {
            Abrupt::Throw => {
                let host = Rc::clone(&self.host);
                let budget = Rc::clone(&self.budget);
                let realm = self.task_realm;
                let result = self.agent.with_execution_budget(budget, |agent| {
                    agent.scope(|agent, scope| report_exception(agent, scope, &host, realm))
                });
                if let Err(abrupt) = result {
                    // Wirft *report an exception* selbst, ist das nicht
                    // mehr zu melden.
                    if matches!(abrupt, Abrupt::Throw) {
                        self.agent
                            .scope(|agent, scope| agent.take_exception(scope).is_some());
                    } else {
                        self.abrupt(abrupt);
                    }
                }
            }
            Abrupt::Exhausted(_) => {
                // War es der Rest der Quote der Seite, hält sie an wie bei
                // vollem Heap.
                self.charge_page();
                if self.page_left == 0 {
                    self.stop_page();
                    return;
                }
                self.host.report(
                    ReportKind::Exhausted,
                    "Arbeitsschritte der Task verbraucht".to_owned(),
                );
                self.host.advance(self.host.now() + EXHAUSTED_MS);
            }
            Abrupt::Unsupported(position) => inserted::report_unsupported(&self.host, position),
            Abrupt::OutOfMemory => {
                self.host.report(
                    ReportKind::OutOfMemory,
                    "Speicher der Seite erschöpft".to_owned(),
                );
                self.stopped = true;
                self.release_all();
            }
        }
    }

    /// Slots, die ohne Skript gemeldet wurden, etwa beim Parsen in einen
    /// Host: Die Mikroaufgabe für `slotchange` kommt jetzt in die
    /// Warteschlange. Skripte reihen sie gleich nach ihrer Änderung ein
    /// und bezahlen die Zuordnung dabei; was jetzt noch gezählt ist, auch
    /// für formularzugeordnete Custom Elements, hat der Parser mit seiner
    /// Arbeitsgrenze bezahlt.
    fn queue_unscripted_slot_changes(&mut self) {
        let first = {
            let mut document = self.host.document.borrow_mut();
            document.take_slot_work();
            document.take_form_associated_work();
            document.queue_mutation_observer_microtask()
        };
        let Some(slot) = first else {
            return;
        };
        let realm = self.host.node_realm(slot);
        let queued = self.agent.scope(|agent, scope| {
            let undefined = agent.heap().local(scope, Value::UNDEFINED);
            agent.enqueue_host_job(scope, realm, undefined)
        });
        if let Err(abrupt) = queued {
            drop(self.host.document.borrow_mut().take_signal_slots());
            self.abrupt(abrupt);
        }
    }

    /// *perform a microtask checkpoint*: die Jobs des Agents, bis keine
    /// mehr warten, aus der Quote der Task. Eine Ausnahme aus einer
    /// Mikroaufgabe wird gemeldet, dann geht es weiter; ist die Quote
    /// verbraucht, warten die übrigen, bis [`Scripts::run_tasks`] ihnen eine
    /// eigene Task gibt. Zuletzt
    /// *notify about rejected promises*: Waren Promises ohne Handler
    /// abgelehnt, kommt eine Task, die sie meldet, wenn sie bis dahin
    /// keinen Handler haben.
    fn checkpoint(&mut self) {
        self.queue_unscripted_slot_changes();
        // Ist die Quote schon verbraucht, warten die Jobs auf die nächste
        // Task, und der Bericht steht schon da.
        while !self.stopped && self.budget.exhausted().is_none() {
            let budget = Rc::clone(&self.budget);
            match self.agent.with_execution_budget(budget, Agent::run_jobs) {
                Ok(()) => break,
                Err(abrupt @ (Abrupt::Throw | Abrupt::Unsupported(_))) => self.abrupt(abrupt),
                Err(abrupt) => {
                    self.abrupt(abrupt);
                    break;
                }
            }
        }
        if self.stopped {
            return;
        }
        // Die Mikroaufgaben des Dokuments (bisher für `selectedcontent`)
        // stehen in keiner Warteschlange des Agents; sie laufen danach.
        self.host
            .document
            .borrow_mut()
            .perform_microtask_checkpoint();
        // Sie können Knoten anlegen; die bezahlen die Skripte, deren
        // Änderungen sie auslösten.
        if let Err(abrupt) = self.host.charge_growth() {
            self.abrupt(abrupt);
            return;
        }
        // Kopien von `script`, die sie einfügen, laufen jetzt, ohne eigenen
        // Checkpoint; ihre Mikroaufgaben warten auf den nächsten. Ebenso die
        // Upgrades und Rückrufe, die noch anstehen, in einer eigenen *element
        // queue*.
        self.run_host_steps(custom_elements::run_post_connection);
        if self.stopped {
            return;
        }
        self.report_evaluations();
        if self.stopped {
            return;
        }
        // Das Journal des Dokuments wächst mit jeder Änderung, bis jemand
        // es herausnimmt; das tut die Basis-URL.
        self.host.document_base();
        let rejected = self.host.take_rejected();
        if !rejected.is_empty() {
            self.host
                .state
                .borrow_mut()
                .queue(Task::Rejections(rejected));
        }
    }

    /// Führt die Tasks aus, die jetzt anstehen: erst kommen die
    /// abgelaufenen Zeitgeber in die Warteschlange, dann laufen alle Tasks,
    /// die bis dahin warteten. Tasks, die dabei dazukommen, warten auf den
    /// nächsten Aufruf, damit eine Seite den Aufrufer nicht festhält. Gibt
    /// zurück, wann wieder etwas ansteht, in Millisekunden seit dem
    /// Zeitursprung, `None`, wenn nichts mehr wartet.
    pub(crate) fn run_tasks(&mut self) -> Option<f64> {
        if self.stopped {
            return None;
        }
        self.host.queue_due_timers(self.host.now());
        let end = self.host.state.borrow().sequence_mark();
        loop {
            let next = {
                let mut state = self.host.state.borrow_mut();
                match state.tasks.front() {
                    Some(&(sequence, _)) if sequence < end => state.tasks.pop_front(),
                    _ => None,
                }
            };
            let Some((_, task)) = next else {
                break;
            };
            self.run_task(task);
            if self.stopped {
                return None;
            }
        }
        // Mikroaufgaben, die nach einer verbrauchten Quote übrig blieben,
        // und abgelaufene Zeitgeber von `Atomics.waitAsync`, die der Agent
        // selbst in `run_jobs` erledigt, bekommen eine eigene Task.
        if self.agent.has_pending_jobs() {
            self.start_budget();
            self.checkpoint();
            if self.stopped {
                return None;
            }
        }
        self.next_wake()
    }

    /// Wann wieder etwas ansteht: jetzt, wenn Tasks oder Jobs warten, sonst
    /// der nächste Zeitgeber von `setTimeout` oder von `Atomics.waitAsync`.
    fn next_wake(&self) -> Option<f64> {
        if !self.host.state.borrow().tasks.is_empty() || self.agent.has_pending_jobs() {
            return Some(self.host.now());
        }
        let engine = self
            .agent
            .next_timer()
            .map(|deadline| self.host.time_of(deadline));
        match (self.host.next_due(), engine) {
            (Some(timer), Some(engine)) => Some(timer.min(engine)),
            (timer, engine) => timer.or(engine),
        }
    }

    /// Wie [`Scripts::run_tasks`], bis nichts mehr ansteht oder das
    /// Nächste nach `limit` Millisekunden seit dem Zeitursprung käme. Mit
    /// der virtuellen Uhr springt die Uhr zum nächsten Zeitgeber; mit der
    /// des Systems wartet der Faden, bis er abläuft.
    pub(crate) fn run_until_idle(&mut self, limit: f64) -> Option<f64> {
        loop {
            let next = self.run_tasks()?;
            if next > limit {
                return Some(next);
            }
            match self.host.clock() {
                Clock::Virtual => self.host.advance(next),
                Clock::System => {
                    let wait = next - self.host.now();
                    if wait > 0.0 {
                        let wait = std::time::Duration::try_from_secs_f64(wait / 1000.0)
                            .unwrap_or_default();
                        std::thread::sleep(wait);
                    }
                }
            }
        }
    }

    /// Führt eine Task aus, mit eigener Quote und dem Checkpoint danach.
    /// Die Verschachtelung eines Zeitgebers gilt bis zum Ende seiner Task,
    /// auch für die Mikroaufgaben, die er anstößt.
    fn run_task(&mut self, task: Task) {
        self.start_budget();
        if self.stopped {
            // Die Seite hält gerade an; die Task kommt nicht mehr dran.
            match task {
                Task::Rejections(promises) => {
                    for (promise, _) in promises {
                        self.agent.heap_mut().release(promise);
                    }
                }
                Task::Message { message, bytes, .. } => {
                    messaging::dequeued(&self.host, bytes);
                    message.release(&mut self.agent);
                }
                _ => {}
            }
            return;
        }
        self.task_realm = self.realm;
        // Eine Task eines Elements läuft nur, solange sein Dokument einen
        // Browsing-Kontext hat (*element task*, *fully active*).
        let element = match &task {
            Task::Script { element, .. }
            | Task::Module { element, .. }
            | Task::ElementError(element)
            | Task::Select(element) => Some(*element),
            _ => None,
        };
        if let Some(element) = element
            && !self.host.has_browsing_context(element)
        {
            if let Task::Script { window, .. } | Task::Module { window, .. } = task {
                self.script_task_done(window);
            }
            if let Task::Select(element) = task {
                self.host.take_select(element);
            }
            self.queue_load_when_ready();
            return;
        }
        match task {
            Task::Timer { id, nesting } => {
                self.host.nesting.set(Some(nesting));
                self.fire_timer(id);
            }
            Task::Rejections(promises) => self.notify_rejections(promises),
            Task::Script {
                window,
                element,
                source,
                url,
            } => {
                self.execute_classic(element, source.as_deref(), Some(&url));
                self.script_task_done(window);
            }
            Task::Module {
                window,
                element,
                external,
                script,
            } => {
                if let Some(state) = self.host.window(window) {
                    self.run_module(&state, element, external, script);
                }
                self.script_task_done(window);
            }
            Task::ElementError(element) => self.run_host_steps(|agent, scope, host| {
                fire_at_element(agent, scope, host, element, "error")
            }),
            Task::ContentLoaded(window) => {
                if let Some(window) = self.host.window(window).filter(|w| w.is_active()) {
                    let document = window.document();
                    self.run_host_steps(|agent, scope, host| {
                        fire_at_document(agent, scope, host, document, "DOMContentLoaded", true)
                    });
                    window.content_loaded.set(true);
                }
            }
            Task::Load(window) => {
                if let Some(window) = self.host.window(window).filter(|w| w.is_active()) {
                    self.load_window(&window);
                }
            }
            Task::Navigate {
                window,
                id,
                target,
                history,
            } => self.navigate_window(window, id, target, history),
            Task::JavascriptUrl {
                window,
                id,
                url,
                initial_insertion,
            } => self.run_javascript_url(window, id, url, initial_insertion),
            Task::PlannedNavigation { form, id } => self.run_planned_navigation(form, id),
            Task::Select(element) => {
                self.host.take_select(element);
                self.run_host_steps(|agent, scope, host| {
                    crate::bindings::forms::fire_select(agent, scope, host, element)
                });
            }
            Task::HashChange {
                window,
                old_url,
                new_url,
            } => {
                let window = self.host.window(window).filter(|window| window.is_active());
                if let Some(window) = window {
                    self.run_host_steps(|agent, scope, host| {
                        crate::bindings::location::fire_hash_change(
                            agent, scope, host, &window, &old_url, &new_url,
                        )
                    });
                }
            }
            Task::Message {
                window,
                message,
                origin,
                source,
                target,
                bytes,
            } => {
                messaging::dequeued(&self.host, bytes);
                let window = self
                    .host
                    .window(window)
                    .filter(|window| messaging::accepts(&self.host, window, target.as_ref()));
                match window {
                    Some(window) => self.run_host_steps(|agent, scope, host| {
                        messaging::deliver(agent, scope, host, &window, message, &origin, source)
                    }),
                    None => message.release(&mut self.agent),
                }
            }
            Task::Reopened(window) => {
                // Das Dokument lädt von Neuem: `DOMContentLoaded` und
                // `load` kommen noch einmal.
                if let Some(window) = self.host.window(window).filter(|w| w.is_active()) {
                    window.content_loaded.set(false);
                    window.load_queued.set(false);
                    self.run_deferred(&window);
                }
            }
        }
        self.checkpoint();
        self.host.nesting.set(None);
        // *the end* wartet, bis nichts mehr `load` aufhält, und prüft das
        // erst nach der ganzen Task: Auch ihre Mikroaufgaben können noch
        // Skripte einfügen, die es aufhalten.
        self.queue_load_when_ready();
    }

    /// Die Task eines Zeitgebers (HTML, *timer initialization steps*,
    /// Schritt 9): Gibt es ihn noch und hat sein Fenster noch einen
    /// Browsing-Kontext, ruft sie seine Funktion mit dem `WindowProxy` als
    /// `this` und seinen Argumenten oder führt seinen Quelltext als
    /// klassisches Skript im Realm des Fensters aus. Danach läuft er wieder
    /// an (`setInterval`) oder verschwindet aus der Liste der aktiven.
    fn fire_timer(&mut self, id: i32) {
        let window = {
            let state = self.host.state.borrow();
            state.timers.get(&id).map(|timer| timer.window)
        };
        let Some(window) = window.and_then(|window| self.host.window(window)) else {
            return;
        };
        // Ein Fenster ohne Browsing-Kontext führt keine Tasks mehr aus; ein
        // Zeitgeber, den ein Skript danach noch anlegte, verschwindet.
        if !window.is_active() {
            let removed = self.host.state.borrow_mut().timers.remove(&id);
            if let Some(timer) = removed {
                release_timer(&mut self.agent, timer);
            }
            return;
        }
        let realm = window.realm;
        self.task_realm = realm;
        let host = Rc::clone(&self.host);
        let budget = &self.budget;
        let result = self.agent.scope(|agent, scope| {
            let (handler, arguments) = {
                let state = host.state.borrow();
                let timer = state.timers.get(&id)?;
                let heap = agent.heap();
                let handler = heap.local(scope, heap.get_persistent(&timer.handler));
                let arguments: Vec<Local<'_>> = timer
                    .arguments
                    .iter()
                    .map(|argument| heap.local(scope, heap.get_persistent(argument)))
                    .collect();
                (handler, arguments)
            };
            let budget = Rc::clone(budget);
            if is_callable(agent.heap(), agent.heap().get(handler)) {
                let global = agent.global_this(scope, realm);
                Some(
                    agent
                        .with_execution_budget(budget, |agent| {
                            call(agent, scope, handler, global, &arguments)
                        })
                        .map(|_| ())
                        .map_err(ScriptError::Abrupt),
                )
            } else {
                let source = string_units(agent, handler);
                Some(
                    agent
                        .evaluate_script_within(scope, realm, &source, budget)
                        .map(|_| ()),
                )
            }
        });
        let Some(result) = result else {
            return;
        };
        self.script_result(result);
        // *clean up after running a callback*: Die Mikroaufgaben laufen vor
        // den Schritten 9.6 bis 9.9, also bevor ein Intervall wieder
        // anläuft.
        self.checkpoint();
        if self.stopped {
            return;
        }
        // Schritte 9.6 bis 9.9: Hat der Handler oder eine Mikroaufgabe ihn
        // gelöscht, bleibt es dabei.
        let repeat = match self.host.state.borrow().timers.get(&id) {
            Some(timer) => timer.repeat,
            None => return,
        };
        if repeat {
            self.host.restart_timer(id);
        } else {
            let removed = self.host.state.borrow_mut().timers.remove(&id);
            if let Some(timer) = removed {
                release_timer(&mut self.agent, timer);
            }
        }
    }

    /// Die Task aus *notify about rejected promises*: Für jedes Promise,
    /// das bis jetzt keinen Handler bekam, kommt `unhandledrejection` an das
    /// Fenster ([`notify_rejection`]).
    fn notify_rejections(&mut self, promises: Vec<(Persistent, RealmId)>) {
        let host = Rc::clone(&self.host);
        let mut promises = promises.into_iter();
        while let Some((promise, realm)) = promises.next() {
            let budget = Rc::clone(&self.budget);
            let result = self.agent.with_execution_budget(budget, |agent| {
                agent.scope(|agent, scope| {
                    let heap = agent.heap();
                    let local = heap.local(scope, heap.get_persistent(&promise));
                    agent.heap_mut().release(promise);
                    if agent.promise_is_handled(local) != Some(false) {
                        return Ok(());
                    }
                    let reason = agent
                        .promise_result(scope, local)
                        .unwrap_or_else(|| agent.heap().local(scope, Value::UNDEFINED));
                    notify_rejection(agent, scope, &host, realm, local, reason)
                })
            });
            if let Err(abrupt) = result {
                // Nach einer verbrauchten Quote oder vollem Heap kommt keins
                // mehr dran.
                let stop = !matches!(abrupt, Abrupt::Throw | Abrupt::Unsupported(_));
                self.abrupt(abrupt);
                if stop || self.stopped {
                    for (promise, _) in promises {
                        self.agent.heap_mut().release(promise);
                    }
                    return;
                }
            }
        }
    }

    /// Wertet `source` als Skript aus und gibt das Ergebnis als Text, für
    /// Tests und Läufer: Zeichenketten, Zahlen und Wahrheitswerte als Text,
    /// sonst die Art des Werts, bei einer Ausnahme ihre Meldung. Das
    /// Skript bekommt die Quote einer Task; Mikroaufgaben, die es anstößt,
    /// laufen erst mit der nächsten Task.
    pub(crate) fn evaluate(&mut self, source: &str) -> String {
        use super::host::describe_thrown;
        use mb_js::value::Kind;

        let units: Vec<u16> = source.encode_utf16().collect();
        let realm = self.realm;
        // Eine eigene Quote einer Task, die nicht zur Quote der Seite
        // zählt: Hier wertet der Aufrufer aus, nicht die Seite.
        let budget = Rc::new(Budget::new(self.task_steps));
        self.agent.scope(|agent, scope| {
            match agent.evaluate_script_within(scope, realm, &units, budget) {
                Ok(value) => match agent.heap().get(value).kind() {
                    Kind::Boolean(value) => value.to_string(),
                    Kind::Number(number) => number.to_string(),
                    Kind::String(_) => String::from_utf16_lossy(&string_units(agent, value)),
                    Kind::Undefined => "undefined".to_owned(),
                    Kind::Null => "null".to_owned(),
                    _ => "object".to_owned(),
                },
                Err(ScriptError::Abrupt(Abrupt::Throw)) => {
                    describe_thrown(agent).unwrap_or_else(|abrupt| format!("{abrupt:?}"))
                }
                Err(error) => format!("{error:?}"),
            }
        })
    }

    /// Gibt dem globalen Objekt `SharedArrayBuffer` zurück, den Seiten
    /// sonst nicht haben, für Tests der Zeitgeber von `Atomics.waitAsync`.
    #[cfg(test)]
    pub(crate) fn restore_shared_array_buffer(&mut self) {
        use mb_js::operations::create_non_enumerable_data_property_or_throw;
        use mb_js::realm::Intrinsic;

        let realm = self.realm;
        self.agent.scope(|agent, scope| {
            let constructor = agent.intrinsic(scope, realm, Intrinsic::SharedArrayBuffer);
            let global = agent.global_object(scope, realm);
            let units: Vec<u16> = "SharedArrayBuffer".encode_utf16().collect();
            let key = agent.key_from_units(scope, &units).expect("Schlüssel");
            create_non_enumerable_data_property_or_throw(agent, scope, global, key, constructor)
                .expect("SharedArrayBuffer");
        });
    }

    /// Führt eine volle Sammlung des Heaps aus, für Tests.
    #[cfg(test)]
    pub(crate) fn collect(&mut self) {
        self.agent.heap_mut().collect();
    }
}
