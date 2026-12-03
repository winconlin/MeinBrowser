//! Die Ereignisschleife einer Seite (HTML, Abschnitt 8.1.7): Tasks,
//! Microtask-Checkpoints und Zeitgeber, mit einer Quote je Task.

#![forbid(unsafe_code)]

use std::rc::Rc;

use mb_base::Budget;
use mb_dom::NodeId;
use mb_js::PromiseState;
use mb_js::agent::{Abrupt, Agent, Completion, ErrorKind};
use mb_js::heap::{Local, Options, Persistent, Scope};
use mb_js::operations::{call, is_callable};
use mb_js::platform::idl::string_units;
use mb_js::realm::RealmId;
use mb_js::script::ScriptError;
use mb_js::value::Value;

use mb_url::Url;

use super::host::{
    HostDocument, Task, WindowHost, error_name, fire_at_document, fire_at_element, fire_load,
    notify_rejection, release_timer, report_error, report_exception, report_value,
    update_readiness,
};
use super::modules::{self, LoadFile, ModuleScript, Modules};
use super::{Clock, DocumentReadiness, ReportKind, ScriptReport, Scripting};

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
    realm: RealmId,
    host: Rc<WindowHost>,
    task_steps: u64,
    /// Die Quote der Task oder des Skripts, das gerade läuft. Auch die
    /// Listener von `error` und `unhandledrejection` bezahlen aus ihr.
    budget: Rc<Budget>,
    /// Ob der Heap voll war; dann laufen keine Skripte mehr.
    stopped: bool,
    /// Wie viele `async`-Skripte noch nicht gelaufen sind (*set of scripts
    /// that will execute as soon as possible*).
    pending_async: usize,
    /// Ob die Task für `DOMContentLoaded` gelaufen ist.
    content_loaded: bool,
    /// Ob die Task für `load` schon in der Warteschlange steht.
    load_queued: bool,
    /// Die Promises aus Evaluate von Modulskripten, die noch offen sind
    /// (Top-Level-`await`); eine Ablehnung kommt in den Bericht.
    evaluations: Vec<Persistent>,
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
        let base = info.base.current().clone();
        let host = Rc::new(WindowHost::new(
            scripting.clock,
            Modules::new(load, base),
            info,
        ));
        agent.set_host(Rc::<WindowHost>::clone(&host));
        let realm = agent.create_realm().ok()?;
        host.set_realm(realm);
        Some(Scripts {
            agent,
            realm,
            host,
            task_steps: scripting.task_steps,
            budget: Rc::new(Budget::new(scripting.task_steps)),
            stopped: false,
            pending_async: 0,
            content_loaded: false,
            load_queued: false,
            evaluations: Vec::new(),
        })
    }

    /// Gibt alle Handles frei, die der Host und die Skripte halten.
    fn release_all(&mut self) {
        self.host.release_all(&mut self.agent);
        for promise in std::mem::take(&mut self.evaluations) {
            self.agent.heap_mut().release(promise);
        }
    }

    /// Die Basis-URL des Dokuments nach den Änderungen bis jetzt.
    pub(crate) fn document_base(&self) -> Url {
        self.host.document_base()
    }

    /// *register an import map* für eine eingebettete Importmap mit der
    /// Basis-URL `base`. Lässt sie sich nicht lesen, kommt das in den
    /// Bericht.
    pub(crate) fn register_import_map(&mut self, source: &[u16], base: &Url) {
        if self.stopped {
            return;
        }
        self.start_budget();
        let source = String::from_utf16_lossy(source);
        let result = self
            .host
            .modules
            .borrow_mut()
            .register_import_map(&source, base);
        if let Err(message) = result {
            self.host.report(ReportKind::Exception, message);
        }
    }

    /// Lädt den Graphen eines Modulskripts, eingebettet mit seinem
    /// Quelltext oder extern mit seiner URL. Lässt sich ein Modul nicht
    /// laden, kommt das in den Bericht (statt `error` am Element), und es
    /// gibt `None`.
    pub(crate) fn prepare_module(&mut self, source: Result<&[u16], &Url>) -> Option<ModuleScript> {
        if self.stopped {
            return None;
        }
        self.start_budget();
        let realm = self.realm;
        let modules = &self.host.modules;
        let result = match source {
            Ok(source) => modules::fetch_inline_graph(modules, &mut self.agent, realm, source),
            Err(url) => modules::fetch_external_graph(modules, &mut self.agent, realm, url),
        };
        match result {
            Ok(Some(script)) => Some(script),
            Ok(None) => {
                let name = match source {
                    Ok(_) => "eingebettetes Modul".to_owned(),
                    Err(url) => url.serialize(false),
                };
                self.host.report(
                    ReportKind::LoadFailed,
                    format!("Modulgraph nicht geladen: {name}"),
                );
                None
            }
            Err(abrupt) => {
                self.abrupt(abrupt);
                None
            }
        }
    }

    /// *execute the script element* für ein Modulskript mit der Quote, die
    /// gerade gilt: Ließ sich sein Graph nicht laden, kommt `error` an das
    /// Element. Sonst *run a module script*: den *error to rethrow* melden
    /// oder das Modul ausführen, mit einem Microtask-Checkpoint danach; lehnt
    /// Evaluate ab, jetzt oder nach einem Top-Level-`await`, wird der Grund
    /// gemeldet. Ein externes Modul bekommt danach `load`.
    fn run_module(&mut self, element: NodeId, external: bool, script: Option<ModuleScript>) {
        if self.stopped {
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
                self.run_host_steps(|agent, scope, host| {
                    let null = agent.heap().local(scope, Value::NULL);
                    report_error(agent, scope, host, failure.message, null)
                });
            }
            Err(failure) => self.host.report(failure.kind, failure.message),
            Ok(module) => {
                let budget = Rc::clone(&self.budget);
                let result = self.agent.with_execution_budget(budget, |agent| {
                    agent.scope(|agent, scope| {
                        let promise = agent.evaluate_module(scope, module)?;
                        agent.mark_promise_handled(scope, promise);
                        Ok(agent.heap_mut().persist(promise))
                    })
                });
                match result {
                    Ok(promise) => self.evaluations.push(promise),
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

    /// Ein `async`-Modulskript oder ein eingebettetes Modul mit `async`:
    /// Es läuft in einer eigenen Task und hält `load` auf, bis es gelaufen
    /// ist.
    pub(crate) fn queue_async_module(
        &mut self,
        element: NodeId,
        external: bool,
        script: Option<ModuleScript>,
    ) {
        self.pending_async = self.pending_async.saturating_add(1);
        self.host.state.borrow_mut().queue(Task::Module {
            element,
            external,
            script,
        });
    }

    /// Ein `script`, das sich nicht vorbereiten ließ: `error` kommt in
    /// einer eigenen Task an das Element, mit der Meldung im Bericht.
    pub(crate) fn queue_element_error(&mut self, element: NodeId, message: String) {
        self.host.report(ReportKind::LoadFailed, message);
        self.host
            .state
            .borrow_mut()
            .queue(Task::ElementError(element));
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
                    let Some(handle) = evaluations.get(index) else {
                        return Ok(None);
                    };
                    let promise = agent.heap().get_persistent(handle);
                    let promise = agent.heap().local(scope, promise);
                    match agent.promise_state(promise) {
                        Some(PromiseState::Pending) => Ok(None),
                        Some(PromiseState::Rejected) => {
                            let reason = agent.promise_result(scope, promise);
                            if let Some(reason) = reason {
                                report_value(agent, scope, &host, reason)?;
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
                    let handle = self.evaluations.swap_remove(index);
                    self.agent.heap_mut().release(handle);
                }
                Err(abrupt) => self.abrupt(abrupt),
            }
        }
    }

    /// Wie weit das Dokument geladen ist.
    pub(crate) fn readiness(&self) -> DocumentReadiness {
        self.host.readiness()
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
        self.execute_classic(element, source, url);
    }

    /// *execute the script element* für ein klassisches Skript mit der
    /// Quote, die gerade gilt: Ließ es sich nicht laden, kommt `error` an
    /// das Element (mit der URL im Bericht). Sonst läuft es mit dem Element
    /// als `document.currentScript`, und ein externes bekommt danach
    /// `load`.
    fn execute_classic(&mut self, element: NodeId, source: Option<&[u16]>, url: Option<&str>) {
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
        let old = self.host.current_script.replace(Some(element));
        self.run_classic_script(source);
        self.host.current_script.set(old);
        if url.is_some() {
            self.run_host_steps(|agent, scope, host| {
                fire_at_element(agent, scope, host, element, "load")
            });
        }
    }

    /// Ein `async`-Skript: Es läuft in einer eigenen Task, sobald die
    /// Ereignisschleife dazu kommt, und hält das Ereignis `load` auf, bis
    /// es gelaufen ist.
    pub(crate) fn queue_async_script(
        &mut self,
        element: NodeId,
        source: Option<Vec<u16>>,
        url: String,
    ) {
        self.pending_async = self.pending_async.saturating_add(1);
        self.host.state.borrow_mut().queue(Task::Script {
            element,
            source,
            url,
        });
    }

    /// *the end*, soweit es nach dem Dateiende sofort geschieht: Das
    /// Dokument wird `interactive` (mit `readystatechange`), die
    /// `defer`-Skripte und Module laufen in ihrer Reihenfolge, jedes mit
    /// eigener Quote, und eine Task für `DOMContentLoaded` kommt in die
    /// Warteschlange. Die Mikroaufgaben des Dokuments hat die Seite schon
    /// ausgeführt.
    pub(crate) fn finish_parsing(&mut self, deferred: Vec<Deferred>) {
        self.host.skip_parser_nodes();
        self.start_budget();
        self.run_host_steps(|agent, scope, host| {
            update_readiness(agent, scope, host, DocumentReadiness::Interactive)
        });
        for script in deferred {
            if self.stopped {
                break;
            }
            self.start_budget();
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
                } => self.run_module(element, external, script),
            }
        }
        if !self.stopped {
            self.host.state.borrow_mut().queue(Task::ContentLoaded);
        }
    }

    /// *the end*: Ist `DOMContentLoaded` vorbei und kein `async`-Skript
    /// mehr offen, kommt die Task für `load`.
    fn queue_load_when_ready(&mut self) {
        if self.content_loaded && self.pending_async == 0 && !self.load_queued && !self.stopped {
            self.load_queued = true;
            self.host.state.borrow_mut().queue(Task::Load);
        }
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

    /// Beginnt eine neue Quote für eine Task oder ein Skript des Parsers.
    fn start_budget(&mut self) -> Rc<Budget> {
        self.budget = Rc::new(Budget::new(self.task_steps));
        Rc::clone(&self.budget)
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

    /// Führt ein klassisches Skript aus (*run a classic script*) und danach
    /// einen Microtask-Checkpoint (*clean up after running script*), mit
    /// der Quote, die gerade gilt. Ein früher Fehler und eine Ausnahme
    /// werden gemeldet.
    fn run_classic_script(&mut self, source: &[u16]) {
        if self.stopped {
            return;
        }
        let budget = Rc::clone(&self.budget);
        let realm = self.realm;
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
                // *error to rethrow*: ein SyntaxError aus dem Realm des
                // Fensters, die Meldung mit der Stelle.
                let message = format!(
                    "{} bei Codeeinheit {}",
                    error_name(ErrorKind::SyntaxError),
                    error.position
                );
                let realm = self.realm;
                self.run_host_steps(|agent, scope, host| {
                    let _ = agent.throw_error(ErrorKind::SyntaxError);
                    let value = match agent.take_exception_value(scope, realm)? {
                        Some(value) => value,
                        None => agent.heap().local(scope, Value::NULL),
                    };
                    report_error(agent, scope, host, message, value)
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
                let result = self.agent.with_execution_budget(budget, |agent| {
                    agent.scope(|agent, scope| report_exception(agent, scope, &host))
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
                self.host.report(
                    ReportKind::Exhausted,
                    "Arbeitsschritte der Task verbraucht".to_owned(),
                );
                self.host.advance(self.host.now() + EXHAUSTED_MS);
            }
            Abrupt::Unsupported(position) => self.host.report(
                ReportKind::Unsupported,
                format!("nicht unterstützt an Codeeinheit {position}"),
            ),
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

    /// *perform a microtask checkpoint*: die Jobs des Agents, bis keine
    /// mehr warten, aus der Quote der Task. Eine Ausnahme aus einer
    /// Mikroaufgabe wird gemeldet, dann geht es weiter; ist die Quote
    /// verbraucht, warten die übrigen, bis [`Scripts::run_tasks`] ihnen eine
    /// eigene Task gibt. Zuletzt
    /// *notify about rejected promises*: Waren Promises ohne Handler
    /// abgelehnt, kommt eine Task, die sie meldet, wenn sie bis dahin
    /// keinen Handler haben.
    fn checkpoint(&mut self) {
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
        match task {
            Task::Timer { id, nesting } => {
                self.host.nesting.set(Some(nesting));
                self.fire_timer(id);
            }
            Task::Rejections(promises) => self.notify_rejections(promises),
            Task::Script {
                element,
                source,
                url,
            } => {
                self.execute_classic(element, source.as_deref(), Some(&url));
                self.pending_async = self.pending_async.saturating_sub(1);
                self.queue_load_when_ready();
            }
            Task::Module {
                element,
                external,
                script,
            } => {
                self.run_module(element, external, script);
                self.pending_async = self.pending_async.saturating_sub(1);
                self.queue_load_when_ready();
            }
            Task::ElementError(element) => self.run_host_steps(|agent, scope, host| {
                fire_at_element(agent, scope, host, element, "error")
            }),
            Task::ContentLoaded => {
                self.run_host_steps(|agent, scope, host| {
                    fire_at_document(agent, scope, host, "DOMContentLoaded", true)
                });
                self.content_loaded = true;
                self.queue_load_when_ready();
            }
            Task::Load => self.run_host_steps(|agent, scope, host| {
                update_readiness(agent, scope, host, DocumentReadiness::Complete)?;
                fire_load(agent, scope, host)
            }),
        }
        self.checkpoint();
        self.host.nesting.set(None);
    }

    /// Die Task eines Zeitgebers (HTML, *timer initialization steps*,
    /// Schritt 9): Gibt es ihn noch, ruft sie seine Funktion mit dem
    /// globalen Objekt als `this` und seinen Argumenten oder führt seinen
    /// Quelltext als klassisches Skript aus. Danach läuft er wieder an
    /// (`setInterval`) oder verschwindet aus der Liste der aktiven.
    fn fire_timer(&mut self, id: i32) {
        let realm = self.realm;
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
                let global = agent.global_object(scope, realm);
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
    fn notify_rejections(&mut self, promises: Vec<Persistent>) {
        let host = Rc::clone(&self.host);
        let mut promises = promises.into_iter();
        while let Some(promise) = promises.next() {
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
                    notify_rejection(agent, scope, &host, local, reason)
                })
            });
            if let Err(abrupt) = result {
                // Nach einer verbrauchten Quote oder vollem Heap kommt keins
                // mehr dran.
                let stop = !matches!(abrupt, Abrupt::Throw | Abrupt::Unsupported(_));
                self.abrupt(abrupt);
                if stop || self.stopped {
                    for promise in promises {
                        self.agent.heap_mut().release(promise);
                    }
                    return;
                }
            }
        }
    }

    /// Wertet `source` als Skript aus und gibt das Ergebnis als Text, für
    /// Tests: Zeichenketten, Zahlen und Wahrheitswerte als Text, sonst die
    /// Art des Werts, bei einer Ausnahme ihre Meldung.
    #[cfg(test)]
    pub(crate) fn evaluate(&mut self, source: &str) -> String {
        use super::host::describe_thrown;
        use mb_js::value::Kind;

        let units: Vec<u16> = source.encode_utf16().collect();
        let realm = self.realm;
        let budget = self.start_budget();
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
