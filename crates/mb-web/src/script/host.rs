//! Der Host eines Realms mit `Window`: die Uhr, die Zeitgeber, die
//! Warteschlange der Tasks, die abgelehnten Promises ohne Handler und die
//! Berichte über Fehler. Die eingebauten Funktionen von `Window` erreichen
//! ihn über [`window_host`].
//!
//! Der Zustand liegt in einer `RefCell`. Ausgeliehen wird er nur, solange
//! kein JavaScript läuft (RS-10); Werte des Heaps hält er als
//! [`Persistent`], bis er sie wieder freigibt.

#![forbid(unsafe_code)]

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;
use std::time::{Duration, Instant};

use mb_base::Budget;
use mb_js::agent::{Abrupt, Agent, Completion, ErrorKind, Exception};
use mb_js::builtin::create_builtin_closure;
use mb_js::conversion::to_string;
use mb_js::heap::{Local, Persistent, Scope};
use mb_js::host::{Host, RejectionOperation, system_time};
use mb_js::key::PropertyKey;
use mb_js::module::{LoadPayload, ModuleId, ModuleRequest, Referrer};
use mb_js::operations::{call, delete_property_or_throw, is_callable};
use mb_js::platform::{self, DOM_EXCEPTION};
use mb_js::realm::RealmId;
use mb_js::value::{Kind, Value};

use super::modules::{self, IMPORT_META_RESOLVE, ModuleScript, Modules};
use super::{Clock, MAX_REPORTS, MAX_TIMERS, ReportKind, ScriptReport};
use crate::bindings::window::WINDOW;

/// So viele Arbeitsschritte darf die Meldung für einen geworfenen Wert
/// kosten (ToString, das ein Objekt mit eigener `toString` aufruft).
/// Festgelegt von diesem Browser.
const REPORT_STEPS: u64 = 100_000;

/// So viele Codeeinheiten hat die Meldung eines Berichts höchstens; der
/// Rest fällt weg. Festgelegt von diesem Browser.
const MESSAGE_UNITS: usize = 4096;

/// Ein Zeitgeber aus `setTimeout` oder `setInterval` in der *map of active
/// timers* (HTML, Abschnitt 8.6).
pub(super) struct Timer {
    /// Eine Funktion oder eine Zeichenkette mit Quelltext.
    pub(super) handler: Persistent,
    pub(super) arguments: Vec<Persistent>,
    /// Die Wartezeit in Millisekunden, schon angehoben (*timeout*).
    pub(super) timeout: i32,
    pub(super) repeat: bool,
    /// Wann er abläuft, in Millisekunden seit dem Zeitursprung.
    pub(super) due: f64,
    /// Die Reihenfolge des Anlegens; bei gleicher Zeit läuft der ältere
    /// zuerst.
    pub(super) sequence: u64,
    /// *timer nesting level* der Task, die er anstößt.
    pub(super) nesting: u32,
    /// Ob seine Task schon in der Warteschlange steht.
    pub(super) queued: bool,
}

/// Eine Task der Ereignisschleife.
pub(super) enum Task {
    /// Die Task eines abgelaufenen Zeitgebers (*timer task source*).
    Timer { id: i32, nesting: u32 },
    /// *notify about rejected promises*: die Promises, die beim letzten
    /// Checkpoint ohne Handler abgelehnt waren (*DOM manipulation task
    /// source*).
    Rejections(Vec<Persistent>),
    /// Ein `async`-Skript, das geladen ist oder nicht (*networking task
    /// source*), mit seiner URL für den Bericht.
    Script {
        source: Option<Vec<u16>>,
        url: String,
    },
    /// Ein Modulskript mit `async`, dessen Graph geladen ist (*networking
    /// task source*).
    Module(ModuleScript),
    /// *the end*: das Ereignis `DOMContentLoaded` (*DOM manipulation task
    /// source*).
    ContentLoaded,
    /// *the end*: `readyState` wird `complete`, und das Ereignis `load`
    /// kommt (*DOM manipulation task source*).
    Load,
}

/// Was der Host zwischen den Läufen hält.
pub(super) struct State {
    /// Die aktiven Zeitgeber nach Nummer.
    pub(super) timers: BTreeMap<i32, Timer>,
    next_id: i32,
    /// Die Tasks mit ihrer Nummer in der Reihenfolge, in der sie kamen.
    /// Es gibt eine Warteschlange für alle Taskquellen; HTML überlässt die
    /// Wahl zwischen ihnen dem Browser.
    pub(super) tasks: VecDeque<(u64, Task)>,
    next_sequence: u64,
    /// *about-to-be-notified rejected promises list*
    pub(super) rejected: Vec<Persistent>,
    pub(super) reports: Vec<ScriptReport>,
    /// Wie viele Berichte über [`MAX_REPORTS`] hinaus fehlen.
    pub(super) dropped: usize,
}

impl State {
    fn next_sequence(&mut self) -> u64 {
        let sequence = self.next_sequence;
        self.next_sequence = sequence.saturating_add(1);
        sequence
    }

    /// Stellt eine Task an das Ende der Warteschlange.
    pub(super) fn queue(&mut self, task: Task) {
        let sequence = self.next_sequence();
        self.tasks.push_back((sequence, task));
    }

    /// Die Nummer, die die nächste Task bekommt.
    pub(super) fn sequence_mark(&self) -> u64 {
        self.next_sequence
    }

    /// Eine freie Nummer für einen Zeitgeber, größer als 0.
    fn free_id(&mut self) -> i32 {
        loop {
            let id = self.next_id;
            self.next_id = if id == i32::MAX { 1 } else { id + 1 };
            if !self.timers.contains_key(&id) {
                return id;
            }
        }
    }
}

/// Der Host eines Realms mit `Window`.
pub(crate) struct WindowHost {
    clock: Clock,
    /// Der Zeitursprung auf der monotonen Uhr des Systems.
    start: Instant,
    /// Die Zeit des Systems zum Zeitursprung, in Millisekunden seit 1970.
    base: f64,
    /// Die virtuelle Uhr in Millisekunden seit dem Zeitursprung.
    now: Cell<f64>,
    /// *timer nesting level* der Task, die gerade läuft, wenn sie von
    /// einem Zeitgeber kommt.
    pub(super) nesting: Cell<Option<u32>>,
    pub(super) state: RefCell<State>,
    /// Modulkarte, Importmap und was sonst zu Modulen gehört.
    pub(super) modules: RefCell<Modules>,
}

impl WindowHost {
    pub(super) fn new(clock: Clock, modules: Modules) -> WindowHost {
        WindowHost {
            clock,
            start: Instant::now(),
            base: system_time(),
            now: Cell::new(0.0),
            nesting: Cell::new(None),
            state: RefCell::new(State {
                timers: BTreeMap::new(),
                next_id: 1,
                tasks: VecDeque::new(),
                next_sequence: 0,
                rejected: Vec::new(),
                reports: Vec::new(),
                dropped: 0,
            }),
            modules: RefCell::new(modules),
        }
    }

    pub(super) fn clock(&self) -> Clock {
        self.clock
    }

    /// Die Zeit der Seite in Millisekunden seit dem Zeitursprung.
    pub(super) fn now(&self) -> f64 {
        match self.clock {
            Clock::System => self.start.elapsed().as_secs_f64() * 1000.0,
            Clock::Virtual => self.now.get(),
        }
    }

    /// Stellt die virtuelle Uhr vor, nie zurück.
    pub(super) fn advance(&self, to: f64) {
        if self.clock == Clock::Virtual && to > self.now.get() {
            self.now.set(to);
        }
    }

    /// Die Zeit der Seite für einen Zeitpunkt der monotonen Uhr, auf
    /// ganze Millisekunden aufgerundet, damit er dann sicher erreicht ist.
    pub(super) fn time_of(&self, instant: Instant) -> f64 {
        let nanos = instant.saturating_duration_since(self.start).as_nanos();
        let millis = u64::try_from(nanos.div_ceil(1_000_000)).unwrap_or(u64::MAX);
        // Bis 2⁵³ Millisekunden genau, weit mehr als ein Lauf dauert.
        #[allow(clippy::cast_precision_loss)]
        let millis = millis as f64;
        millis
    }

    /// Wann der nächste Zeitgeber abläuft, dessen Task noch nicht wartet.
    pub(super) fn next_due(&self) -> Option<f64> {
        self.state
            .borrow()
            .timers
            .values()
            .filter(|timer| !timer.queued)
            .map(|timer| timer.due)
            .min_by(f64::total_cmp)
    }

    /// Stellt die Tasks der Zeitgeber, die bis `now` ablaufen, in die
    /// Warteschlange, nach Ablaufzeit und bei gleicher Zeit in der
    /// Reihenfolge des Anlegens (HTML, *run steps after a timeout* mit
    /// derselben *orderingIdentifier*).
    pub(super) fn queue_due_timers(&self, now: f64) {
        let mut state = self.state.borrow_mut();
        let mut due: Vec<(f64, u64, i32, u32)> = state
            .timers
            .iter()
            .filter(|(_, timer)| !timer.queued && timer.due <= now)
            .map(|(&id, timer)| (timer.due, timer.sequence, id, timer.nesting))
            .collect();
        due.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        for (_, _, id, nesting) in due {
            if let Some(timer) = state.timers.get_mut(&id) {
                timer.queued = true;
            }
            state.queue(Task::Timer { id, nesting });
        }
    }

    /// Die *timer initialization steps* (HTML, Abschnitt 8.6) für einen
    /// neuen Zeitgeber; `this` ist beim Aufruf immer das globale Objekt.
    /// Gibt seine Nummer zurück.
    pub(crate) fn initialize_timer(
        &self,
        agent: &mut Agent,
        handler: Local<'_>,
        timeout: i32,
        arguments: &[Local<'_>],
        repeat: bool,
    ) -> Completion<i32> {
        // Schritte 3 bis 5.
        let level = self.nesting.get().unwrap_or(0);
        let mut timeout = timeout.max(0);
        if level > 5 && timeout < 4 {
            timeout = 4;
        }
        let due = self.now() + f64::from(timeout);
        let mut state = self.state.borrow_mut();
        if state.timers.len() >= MAX_TIMERS {
            drop(state);
            return Err(agent.throw_error(ErrorKind::RangeError));
        }
        let id = state.free_id();
        let sequence = state.next_sequence();
        let nesting = level.saturating_add(1);
        let heap = agent.heap_mut();
        let timer = Timer {
            handler: heap.persist(handler),
            arguments: arguments
                .iter()
                .map(|&argument| heap.persist(argument))
                .collect(),
            timeout,
            repeat,
            due,
            sequence,
            nesting,
            queued: false,
        };
        state.timers.insert(id, timer);
        Ok(id)
    }

    /// Lässt den Zeitgeber `id` von `setInterval` nach seiner Task wieder
    /// anlaufen (Schritt 9.6: die *timer initialization steps* mit
    /// derselben Nummer), aus der Task heraus, die gerade läuft.
    pub(super) fn restart_timer(&self, id: i32) {
        let level = self.nesting.get().unwrap_or(0);
        let now = self.now();
        let mut state = self.state.borrow_mut();
        let sequence = state.next_sequence();
        if let Some(timer) = state.timers.get_mut(&id) {
            if level > 5 && timer.timeout < 4 {
                timer.timeout = 4;
            }
            timer.due = now + f64::from(timer.timeout);
            timer.sequence = sequence;
            timer.nesting = level.saturating_add(1);
            timer.queued = false;
        }
    }

    /// Nimmt den Zeitgeber `id` aus der *map of active timers*
    /// (`clearTimeout`, `clearInterval`), falls es ihn gibt.
    pub(crate) fn clear_timer(&self, agent: &mut Agent, id: i32) {
        let removed = self.state.borrow_mut().timers.remove(&id);
        if let Some(timer) = removed {
            release_timer(agent, timer);
        }
    }

    /// Ob schon [`MAX_REPORTS`] Berichte da sind. Dann zählt der Host nur
    /// noch und ruft für die Meldung keinen Code der Seite mehr auf.
    pub(super) fn reports_full(&self) -> bool {
        self.state.borrow().reports.len() >= MAX_REPORTS
    }

    /// Zählt einen Bericht, der nicht mehr in die Liste passt.
    pub(super) fn drop_report(&self) {
        let mut state = self.state.borrow_mut();
        state.dropped = state.dropped.saturating_add(1);
    }

    /// Meldet einen Fehler. Mehr als [`MAX_REPORTS`] Berichte behält der
    /// Host nicht, er zählt sie nur.
    pub(super) fn report(&self, kind: ReportKind, message: String) {
        let mut state = self.state.borrow_mut();
        if state.reports.len() < MAX_REPORTS {
            state.reports.push(ScriptReport { kind, message });
        } else {
            state.dropped = state.dropped.saturating_add(1);
        }
    }

    /// *report an exception* (HTML, Abschnitt 8.1.4.7) für die Ausnahme,
    /// die der Agent nach [`mb_js::agent::Abrupt::Throw`] hält. Das
    /// Ereignis `error` am globalen Objekt kommt mit `EventTarget`; bis
    /// dahin geht der Fehler gleich in den Bericht.
    /// Ist der Heap dabei voll, kommt das zurück.
    pub(super) fn report_thrown(&self, agent: &mut Agent) -> Completion<()> {
        if self.reports_full() {
            agent.scope(|agent, scope| agent.take_exception(scope).is_some());
            self.drop_report();
            return Ok(());
        }
        let message = describe_thrown(agent)?;
        self.report(ReportKind::Exception, message);
        Ok(())
    }

    /// *report an exception* für den Wert `value`, etwa aus `reportError`.
    /// Ist der Heap dabei voll, kommt das zurück.
    pub(crate) fn report_value(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        value: Local<'_>,
    ) -> Completion<()> {
        if self.reports_full() {
            self.drop_report();
            return Ok(());
        }
        let message = describe(agent, scope, value)?;
        self.report(ReportKind::Exception, message);
        Ok(())
    }

    /// Nimmt die Liste der abgelehnten Promises ohne Handler.
    pub(super) fn take_rejected(&self) -> Vec<Persistent> {
        std::mem::take(&mut self.state.borrow_mut().rejected)
    }

    /// Gibt alle Handles frei, die der Host hält.
    pub(super) fn release_all(&self, agent: &mut Agent) {
        let (timers, tasks, rejected) = {
            let mut state = self.state.borrow_mut();
            (
                std::mem::take(&mut state.timers),
                std::mem::take(&mut state.tasks),
                std::mem::take(&mut state.rejected),
            )
        };
        for timer in timers.into_values() {
            release_timer(agent, timer);
        }
        for (_, task) in tasks {
            if let Task::Rejections(promises) = task {
                for promise in promises {
                    agent.heap_mut().release(promise);
                }
            }
        }
        for promise in rejected {
            agent.heap_mut().release(promise);
        }
    }
}

/// Gibt die Handles eines Zeitgebers frei.
pub(super) fn release_timer(agent: &mut Agent, timer: Timer) {
    let heap = agent.heap_mut();
    heap.release(timer.handler);
    for argument in timer.arguments {
        heap.release(argument);
    }
}

/// Der Name der Fehlerart, wie ihn ein Fehlerobjekt hätte.
pub(super) fn error_name(kind: ErrorKind) -> &'static str {
    match kind {
        ErrorKind::RangeError => "RangeError",
        ErrorKind::ReferenceError => "ReferenceError",
        ErrorKind::SyntaxError => "SyntaxError",
        ErrorKind::TypeError => "TypeError",
    }
}

/// Die Meldung für die Ausnahme, die der Agent hält, und nimmt sie heraus.
/// Ist der Heap dabei voll, kommt das zurück.
pub(super) fn describe_thrown(agent: &mut Agent) -> Completion<String> {
    agent.scope(|agent, scope| match agent.take_exception(scope) {
        Some(Exception::Value(value)) => describe(agent, scope, value),
        Some(Exception::Error(kind)) => Ok(error_name(kind).to_owned()),
        None => Ok("Ausnahme".to_owned()),
    })
}

/// Eine Meldung für einen geworfenen Wert: ToString, mit höchstens
/// [`REPORT_STEPS`] Arbeitsschritten und höchstens [`MESSAGE_UNITS`]
/// Codeeinheiten. Wirft das selbst oder dauert es zu lange, steht da nur,
/// dass es eine Ausnahme war; ist der Heap voll, kommt das zurück, damit die
/// Seite anhält. HTML überlässt die Meldung dem Browser.
pub(super) fn describe(agent: &mut Agent, scope: &Scope, value: Local<'_>) -> Completion<String> {
    if let Kind::Symbol(_) = agent.heap().get(value).kind() {
        return Ok("Symbol".to_owned());
    }
    let budget = Rc::new(Budget::new(REPORT_STEPS));
    let text = agent.with_execution_budget(budget, |agent| to_string(agent, scope, value));
    match text {
        Ok(text) => {
            let mut units = platform::idl::string_units(agent, text);
            let long = units.len() > MESSAGE_UNITS;
            units.truncate(MESSAGE_UNITS);
            let mut message = String::from_utf16_lossy(&units);
            if long {
                message.push('…');
            }
            Ok(message)
        }
        Err(Abrupt::OutOfMemory) => Err(Abrupt::OutOfMemory),
        Err(_) => {
            let _ = agent.take_exception(scope);
            Ok("Ausnahme ohne Text".to_owned())
        }
    }
}

/// Der Host des Agents als [`WindowHost`]; sonst wirft es einen TypeError.
pub(crate) fn window_host(agent: &mut Agent) -> Completion<Rc<WindowHost>> {
    let host = agent.host().and_then(|host| -> Option<Rc<WindowHost>> {
        let host: Rc<dyn Any> = host;
        host.downcast::<WindowHost>().ok()
    });
    host.ok_or_else(|| agent.throw_error(ErrorKind::TypeError))
}

impl Host for WindowHost {
    /// Das globale Objekt ist ein Plattformobjekt `Window`.
    fn create_global_object<'s>(
        &self,
        agent: &mut Agent,
        scope: &'s Scope,
        realm: RealmId,
    ) -> Completion<Option<Local<'s>>> {
        platform::create_global_object(agent, scope, realm, &WINDOW, &[]).map(Some)
    }

    /// Die Schnittstellen des Fensters. `SharedArrayBuffer` verschwindet,
    /// weil keine Seite *cross-origin isolated* ist: Das verlangt
    /// COOP/COEP aus HTTP (M3), und ohne Prozesse je Herkunft wären
    /// geteilte Puffer ein genauer Zeitgeber für Spectre. So machen es auch
    /// die Browser (HTML, *cross-origin isolated capability*).
    fn define_global_properties(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        realm: RealmId,
    ) -> Completion<()> {
        platform::define_interface(agent, scope, realm, &WINDOW)?;
        platform::define_interface(agent, scope, realm, &DOM_EXCEPTION)?;
        let global = agent.global_object(scope, realm);
        let units: Vec<u16> = "SharedArrayBuffer".encode_utf16().collect();
        let key = agent.key_from_units(scope, &units)?;
        delete_property_or_throw(agent, scope, global, key)
    }

    /// Eine Mikroaufgabe aus `queueMicrotask`: die Funktion ohne
    /// Argumente und mit *undefined* als `this` aufrufen. Wirft sie, meldet
    /// die Ereignisschleife das (*invoke … with "report"*).
    fn run_job(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        _: RealmId,
        value: Local<'_>,
    ) -> Completion<()> {
        if !is_callable(agent.heap(), agent.heap().get(value)) {
            return Ok(());
        }
        let undefined = agent.heap().local(scope, Value::UNDEFINED);
        call(agent, scope, value, undefined, &[])?;
        Ok(())
    }

    /// HostPromiseRejectionTracker nach HTML (Abschnitt 8.1.6.7): ein
    /// abgelehntes Promise ohne Handler auf die Liste. Bekommt es danach
    /// einen Handler, bleibt es auf der Liste; die Task, die die Liste
    /// meldet, überspringt es, weil [[PromiseIsHandled]] dann gesetzt ist.
    /// So kostet ein später Handler keine Suche in der Liste. Das Ereignis
    /// `rejectionhandled` für Promises, die schon gemeldet wurden, kommt mit
    /// `EventTarget`.
    fn promise_rejection_tracker(
        &self,
        agent: &mut Agent,
        _: &Scope,
        promise: Local<'_>,
        operation: RejectionOperation,
    ) {
        if operation == RejectionOperation::Reject {
            let handle = agent.heap_mut().persist(promise);
            self.state.borrow_mut().rejected.push(handle);
        }
    }

    /// HostLoadImportedModule nach HTML ([`modules::load_imported_module`]).
    fn load_imported_module(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        referrer: Referrer,
        request: &ModuleRequest,
        payload: LoadPayload,
    ) -> Completion<()> {
        let result = modules::load_imported_module(&self.modules, agent, scope, referrer, request);
        agent.finish_loading_imported_module(scope, referrer, request, payload, result)
    }

    /// HTML kennt nur das Attribut `type` (HostGetSupportedImportAttributes).
    fn supports_import_attribute(&self, key: &[u16]) -> bool {
        key.iter().copied().eq("type".encode_utf16())
    }

    /// `import.meta.url` und `import.meta.resolve` (HostGetImportMetaProperties).
    fn import_meta_properties<'s>(
        &self,
        agent: &mut Agent,
        scope: &'s Scope,
        module: ModuleId,
    ) -> Completion<Vec<(PropertyKey<'s>, Local<'s>)>> {
        let base = self
            .modules
            .borrow()
            .base(module)
            .map(|url| url.serialize(false));
        let (Some(base), Some(realm)) = (base, agent.module_realm(module)) else {
            return Ok(Vec::new());
        };
        let units: Vec<u16> = base.encode_utf16().collect();
        let url = agent.heap_mut().alloc_string(scope, &units)?;
        let resolve = create_builtin_closure(agent, scope, realm, &IMPORT_META_RESOLVE, url)?;
        let url_key = agent.key_from_units(scope, &"url".encode_utf16().collect::<Vec<u16>>())?;
        let resolve_key =
            agent.key_from_units(scope, &"resolve".encode_utf16().collect::<Vec<u16>>())?;
        Ok(vec![(url_key, url), (resolve_key, resolve)])
    }

    fn current_time(&self) -> f64 {
        match self.clock {
            Clock::System => system_time(),
            Clock::Virtual => self.base + self.now.get(),
        }
    }

    fn monotonic_now(&self) -> Instant {
        match self.clock {
            Clock::System => Instant::now(),
            Clock::Virtual => {
                // Aufgerundet, damit ein Zeitpunkt, den `time_of` in ganze
                // Millisekunden umrechnet, danach sicher erreicht ist. `as`
                // sättigt und macht aus NaN eine 0.
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let nanos = (self.now.get() * 1_000_000.0).ceil() as u64;
                self.start
                    .checked_add(Duration::from_nanos(nanos))
                    .unwrap_or(self.start)
            }
        }
    }
}
