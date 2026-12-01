//! Die Ereignisschleife einer Seite (HTML, Abschnitt 8.1.7): Tasks,
//! Microtask-Checkpoints und Zeitgeber, mit einer Quote je Task.

#![forbid(unsafe_code)]

use std::rc::Rc;

use mb_base::Budget;
use mb_js::agent::{Abrupt, Agent};
use mb_js::heap::{Local, Options, Persistent};
use mb_js::host::Host;
use mb_js::operations::{call, is_callable};
use mb_js::platform::idl::string_units;
use mb_js::realm::RealmId;
use mb_js::script::ScriptError;
use mb_js::value::Value;

use super::host::{Task, WindowHost, describe, error_name, release_timer};
use super::{Clock, ReportKind, ScriptReport, Scripting};

/// Die Skripte einer Seite: der Agent mit dem Realm des Dokuments und
/// seinem Host.
pub(crate) struct Scripts {
    agent: Agent,
    realm: RealmId,
    host: Rc<WindowHost>,
    task_steps: u64,
    /// Ob der Heap voll war; dann laufen keine Skripte mehr.
    stopped: bool,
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
        self.host.release_all(&mut self.agent);
    }
}

impl Scripts {
    /// Ein Agent mit einem Realm, dessen globales Objekt `Window` ist;
    /// `None`, wenn der Heap dafür nicht reicht.
    pub(crate) fn new(scripting: Scripting) -> Option<Scripts> {
        let mut agent = Agent::with_options(Options {
            limit: scripting.heap_bytes,
            ..Options::default()
        })
        .ok()?;
        let host = Rc::new(WindowHost::new(scripting.clock));
        agent.set_host(Rc::<WindowHost>::clone(&host));
        let realm = agent.create_realm().ok()?;
        Some(Scripts {
            agent,
            realm,
            host,
            task_steps: scripting.task_steps,
            stopped: false,
        })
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

    fn budget(&self) -> Rc<Budget> {
        Rc::new(Budget::new(self.task_steps))
    }

    /// Führt ein klassisches Skript aus (*run a classic script*) und danach
    /// einen Microtask-Checkpoint (*clean up after running script*), mit
    /// einer eigenen Quote. Ein früher Fehler und eine Ausnahme kommen in
    /// den Bericht.
    pub(crate) fn run_classic_script(&mut self, source: &[u16]) {
        if self.stopped {
            return;
        }
        let budget = self.budget();
        let realm = self.realm;
        let result = self.agent.scope(|agent, scope| {
            agent
                .evaluate_script_within(scope, realm, source, Rc::clone(&budget))
                .map(|_| ())
        });
        self.script_result(result);
        self.checkpoint(&budget);
    }

    /// Meldet, wie ein Skript endete.
    fn script_result(&mut self, result: Result<(), ScriptError>) {
        match result {
            Ok(()) => {}
            Err(ScriptError::Syntax(error)) => self.host.report(
                ReportKind::Exception,
                format!(
                    "{} bei Codeeinheit {}",
                    error_name(mb_js::agent::ErrorKind::SyntaxError),
                    error.position
                ),
            ),
            Err(ScriptError::Unsupported(position)) => self.abrupt(Abrupt::Unsupported(position)),
            Err(ScriptError::Abrupt(abrupt)) => self.abrupt(abrupt),
        }
    }

    /// Meldet einen abrupten Abschluss. Bei vollem Heap hält die Seite an:
    /// Sie verwirft ihre Tasks und Zeitgeber und führt nichts mehr aus.
    fn abrupt(&mut self, abrupt: Abrupt) {
        match abrupt {
            Abrupt::Throw => self.host.report_thrown(&mut self.agent),
            Abrupt::Exhausted(_) => self.host.report(
                ReportKind::Exhausted,
                "Arbeitsschritte der Task verbraucht".to_owned(),
            ),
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
                self.host.release_all(&mut self.agent);
            }
        }
    }

    /// *perform a microtask checkpoint*: die Jobs des Agents, bis keine
    /// mehr warten, aus der Quote der Task. Eine Ausnahme aus einer
    /// Mikroaufgabe wird gemeldet, dann geht es weiter; ist die Quote
    /// verbraucht, warten die übrigen bis zum nächsten Checkpoint. Zuletzt
    /// *notify about rejected promises*: Waren Promises ohne Handler
    /// abgelehnt, kommt eine Task, die sie meldet, wenn sie bis dahin
    /// keinen Handler haben.
    fn checkpoint(&mut self, budget: &Rc<Budget>) {
        while !self.stopped {
            let budget = Rc::clone(budget);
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
        // Abgelaufene Zeitgeber von `Atomics.waitAsync` erledigt der Agent
        // selbst in `run_jobs`; sie bekommen eine eigene Task.
        if self
            .agent
            .next_timer()
            .is_some_and(|deadline| deadline <= self.host.monotonic_now())
        {
            let budget = self.budget();
            self.checkpoint(&budget);
            if self.stopped {
                return None;
            }
        }
        self.next_wake()
    }

    /// Wann wieder etwas ansteht: jetzt, wenn Tasks warten, sonst der
    /// nächste Zeitgeber von `setTimeout` oder von `Atomics.waitAsync`.
    fn next_wake(&self) -> Option<f64> {
        if !self.host.state.borrow().tasks.is_empty() {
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
    fn run_task(&mut self, task: Task) {
        let budget = self.budget();
        match task {
            Task::Timer { id, nesting } => {
                self.host.nesting.set(Some(nesting));
                self.fire_timer(id, &budget);
                self.host.nesting.set(None);
            }
            Task::Rejections(promises) => self.notify_rejections(promises),
        }
        self.checkpoint(&budget);
    }

    /// Die Task eines Zeitgebers (HTML, *timer initialization steps*,
    /// Schritt 9): Gibt es ihn noch, ruft sie seine Funktion mit dem
    /// globalen Objekt als `this` und seinen Argumenten oder führt seinen
    /// Quelltext als klassisches Skript aus. Danach läuft er wieder an
    /// (`setInterval`) oder verschwindet aus der Liste der aktiven.
    fn fire_timer(&mut self, id: i32, budget: &Rc<Budget>) {
        let realm = self.realm;
        let host = Rc::clone(&self.host);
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
        if self.stopped {
            return;
        }
        // Schritte 9.5 bis 9.7: Hat der Handler ihn gelöscht, bleibt es
        // dabei.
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

    /// Die Task aus *notify about rejected promises*: Jedes Promise, das
    /// bis jetzt keinen Handler bekam, kommt in den Bericht, mit seinem
    /// Grund.
    fn notify_rejections(&mut self, promises: Vec<Persistent>) {
        let host = Rc::clone(&self.host);
        for promise in promises {
            let message = self.agent.scope(|agent, scope| {
                let heap = agent.heap();
                let local = heap.local(scope, heap.get_persistent(&promise));
                agent.heap_mut().release(promise);
                if agent.promise_is_handled(local) != Some(false) {
                    return None;
                }
                if host.reports_full() {
                    host.drop_report();
                    return None;
                }
                let reason = agent
                    .promise_result(scope, local)
                    .unwrap_or_else(|| agent.heap().local(scope, Value::UNDEFINED));
                Some(describe(agent, scope, reason))
            });
            if let Some(message) = message {
                self.host.report(ReportKind::UnhandledRejection, message);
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
        let budget = self.budget();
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
                Err(ScriptError::Abrupt(Abrupt::Throw)) => describe_thrown(agent),
                Err(error) => format!("{error:?}"),
            }
        })
    }

    /// Führt eine volle Sammlung des Heaps aus, für Tests.
    #[cfg(test)]
    pub(crate) fn collect(&mut self) {
        self.agent.heap_mut().collect();
    }
}
