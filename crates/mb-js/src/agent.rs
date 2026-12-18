//! Der Agent (Abschnitt 9.6): Heap mit dem Registerstapel, Atome, die
//! Wurzel aller Gestalten, die bekannten Symbole, die Realms, die
//! gemeinsamen Daten der Funktionen, die Einträge der eingebauten
//! Funktionen, der Host, die Ausnahme, die gerade geworfen wird, und die
//! Warteschlange der Jobs. Das Symbolregister kommt mit `Symbol.for`.
//!
//! Jobs (Abschnitt 9.5) gibt es für Promises und für das Aufräumen von
//! FinalizationRegistries. HostEnqueuePromiseJob (Abschnitt 9.5.5) hängt
//! einen Promise-Job hinten an die Warteschlange; der Host lässt sie mit
//! [`Agent::run_jobs`] laufen, wenn kein Script läuft, und sie laufen in
//! der Reihenfolge, in der sie kamen. Jeder Job ist eine interne Zelle in
//! einem dauerhaften Handle, also eine Wurzel, bis er läuft. Die
//! Aufräum-Jobs aus HostEnqueueFinalizationRegistryCleanupJob (Abschnitt
//! 9.9.4.1) stellt der Collector in eine eigene Liste im Heap, wenn er ein
//! Ziel einer Registry leert. Sie laufen erst, wenn keine Promise-Jobs mehr
//! warten, jeder mit den Promise-Jobs, die er anstößt, als eigene Folge von
//! Ausführungen; vorher und nach den Promise-Jobs leert ClearKeptObjects
//! (Abschnitt 9.10) die Liste [[KeptAlive]], denn dann ist eine solche
//! Folge zu Ende, wie in HTML nach den Microtasks. Danach kommen die
//! Aufgaben, die Warter von `Atomics.waitAsync` wecken (siehe
//! `crate::waiting`), eine nach der anderen, jede wieder mit ihren
//! Promise-Jobs.
//!
//! Atome sind die Zeichenketten, die als Eigenschaftsschlüssel dienen. Zu
//! jedem Inhalt gibt es höchstens eines, also vergleicht man Schlüssel über
//! ihren Abstand. Atome bleiben vorerst, solange der Agent lebt.
//!
//! Aufrufe zwischen JavaScript-Funktionen brauchen keinen Rust-Stapel. Ruft
//! aber Rust-Code eine Funktion auf, etwa einen Getter, beginnt ein neuer
//! Lauf des Interpreters, und solche Läufe schachteln sich auf dem
//! Rust-Stapel. Der Agent merkt sich, wo der Stapel beim äußersten Lauf
//! stand, und lässt verschachtelte Läufe nur [`STACK_BUDGET`] Bytes tiefer
//! beginnen; danach wirft ein weiterer einen RangeError (RS-8).

#![forbid(unsafe_code)]

use std::collections::hash_map::RandomState;
use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;
use std::sync::Arc;

pub use mb_base::{Budget, Cancel, Exhausted};

use crate::builtin::Builtin;
use crate::builtins::cleanup_finalization_registry;
use crate::function::SharedFunction;
use crate::heap::{Heap, Local, Options, OutOfMemory, Persistent, Scope};
use crate::host::Host;
use crate::key::WellKnownSymbol;
use crate::object::{error_create, shape};
use crate::promise::run_job;
use crate::realm::{Intrinsic, Realm, RealmId};
use crate::value::{Kind, Value};

/// So viele Bytes Rust-Stapel dürfen verschachtelte Läufe des Interpreters
/// unter dem äußersten belegen. Ein Faden mit 1 MiB Stapel behält dahinter
/// Platz für den letzten Lauf und das Übersetzen einer Funktion bei ihrem
/// ersten Aufruf, auch wenn dabei ein nur vorgeprüfter Rumpf nachgelesen
/// wird ([`crate::parser::PreCheck::DEFAULT`]); das prüfen die Tests im
/// Debug-Build. Gemessen am 28.11.2026 reichte der Platz dort bis zu einem
/// Budget von 512 KiB, bei 576 KiB lief der Stapel über; ein Lauf braucht
/// etwa 13 KiB. Der Rest bleibt für den Code, der das Script startet.
pub const STACK_BUDGET: usize = 384 * 1024;

/// Standardquote eines äußersten Script- oder Funktionsaufrufs. Ein Schritt
/// fällt vor jeder Script-Auswertung, bei jedem Interpreterlauf-Einstieg
/// und vor jedem Bytecodebefehl an. Parser, Compiler und die Arbeit eines
/// einzelnen Befehls sind damit nicht vollständig begrenzt.
pub const DEFAULT_EXECUTION_STEPS: u64 = 1_000_000;

/// Eine abrupte Beendigung, die Rust-Code mit `?` nach oben reicht.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Abrupt {
    /// Eine Ausnahme (Abschnitt 6.2.4, Art *throw*). Den geworfenen Wert
    /// hält der Agent, siehe [`Agent::take_exception`].
    Throw,
    /// Das Speicherbudget ist verbraucht. Kein Skript kann das abfangen.
    OutOfMemory,
    /// Der Übersetzer kann eine Funktion noch nicht übersetzen, die eben
    /// das erste Mal aufgerufen wird; die Zahl ist die Lage in ihrem
    /// Quelltext (in Codeeinheiten). Funktionen werden erst bei ihrem
    /// ersten Aufruf übersetzt, darum zeigt sich das zur Laufzeit. Kein
    /// Skript kann das abfangen.
    Unsupported(usize),
    /// Die Arbeitsquote ist verbraucht oder der Host hat abgebrochen.
    /// Das ist keine JavaScript-Ausnahme und kein Skript kann es abfangen.
    Exhausted(Exhausted),
}

impl From<OutOfMemory> for Abrupt {
    fn from(_: OutOfMemory) -> Abrupt {
        Abrupt::OutOfMemory
    }
}

/// Das Ergebnis einer Operation, die abrupt enden kann.
pub type Completion<T> = Result<T, Abrupt>;

/// Die Fehlerarten aus Abschnitt 20.5.5, die die Engine selbst wirft.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    RangeError,
    ReferenceError,
    SyntaxError,
    TypeError,
    URIError,
}

impl ErrorKind {
    const ALL: [ErrorKind; 5] = [
        ErrorKind::RangeError,
        ErrorKind::ReferenceError,
        ErrorKind::SyntaxError,
        ErrorKind::TypeError,
        ErrorKind::URIError,
    ];

    /// Die Nummer der Art in einer Zelle für [`Agent::rethrow`].
    fn code(self) -> i32 {
        match self {
            ErrorKind::RangeError => 0,
            ErrorKind::ReferenceError => 1,
            ErrorKind::SyntaxError => 2,
            ErrorKind::TypeError => 3,
            ErrorKind::URIError => 4,
        }
    }

    fn from_code(code: i32) -> Option<ErrorKind> {
        ErrorKind::ALL.into_iter().find(|kind| kind.code() == code)
    }
}

/// Die geworfene Ausnahme.
#[derive(Clone, Copy, Debug)]
pub enum Exception<'s> {
    /// Ein Fehler der Engine, den kein `catch` gefangen hat. Erst ein
    /// Handler für `catch` macht daraus ein Fehlerobjekt.
    Error(ErrorKind),
    Value(Local<'s>),
}

enum Pending {
    /// Ein Fehler der Engine; sobald der Interpreter ihn sieht, mit dem
    /// Realm des Rahmens, dessen Befehl ihn warf. Dort entsteht sein
    /// Fehlerobjekt.
    Error(ErrorKind, Option<RealmId>),
    Value(Persistent),
}

/// Ein Job in der Warteschlange: seine Zelle und sein Realm, *null* als
/// `None` (Abschnitt 9.5).
struct Job {
    cell: Persistent,
    realm: Option<RealmId>,
}

pub struct Agent {
    heap: Heap,
    /// Die Atome nach ihren Codeeinheiten.
    atoms: BTreeMap<Vec<u16>, Persistent>,
    /// Die Gestalt ohne Eigenschaften, Wurzel aller Gestalten.
    empty_shape: Persistent,
    /// Die bekannten Symbole, die alle Realms teilen.
    symbols: BTreeMap<WellKnownSymbol, Persistent>,
    /// Die GlobalSymbolRegistry (Abschnitt 20.4.2.2), die alle Realms
    /// teilen, nach [[Key]]. Ihre Symbole leben so lange wie der Agent.
    registered_symbols: BTreeMap<Vec<u16>, Persistent>,
    pub(crate) realms: Vec<Realm>,
    /// Die gemeinsamen Daten der Funktionen, nach ihrer Nummer.
    pub(crate) functions: Vec<SharedFunction>,
    /// Die Einträge der eingebauten Funktionen, nach ihrer Nummer.
    pub(crate) builtins: Vec<&'static Builtin>,
    /// Die Nummern der Einträge nach ihrer Adresse.
    pub(crate) builtin_numbers: BTreeMap<usize, i32>,
    /// Die Schnittstellen der Plattformobjekte (WebIDL), nach ihrer Nummer
    /// ([`crate::platform`]).
    pub(crate) interfaces: Vec<&'static crate::platform::Interface>,
    /// Die Nummern der Schnittstellen nach ihrer Adresse.
    pub(crate) interface_numbers: BTreeMap<usize, i32>,
    /// Der Host, der neue Realms um seine globalen Eigenschaften ergänzt.
    host: Option<Rc<dyn Host>>,
    exception: Option<Pending>,
    /// Wie viele Läufe des Interpreters gerade ineinander laufen.
    runs: usize,
    /// Ob [`Agent::run_jobs`] gerade die Warteschlange der Jobs abarbeitet
    /// (HTML: *performing a microtask checkpoint*).
    running_jobs: bool,
    /// Die Lage des Rust-Stapels beim äußersten Lauf.
    stack_start: usize,
    /// Der Realm des laufenden Ausführungskontexts (Abschnitt 9.4, „the
    /// current Realm Record“): der des Rahmens, dessen Befehl gerade läuft,
    /// während einer eingebauten Funktion ihrer. *None*, solange nichts
    /// läuft. Die meisten Operationen bekommen den aktuellen Realm als
    /// Argument; nur die internen Methoden eines Proxys, die dem Handler
    /// neue Objekte geben, lesen ihn hier.
    current_realm: Option<RealmId>,
    /// Der Realm des Rahmens, dessen Befehl zuletzt lief: des innersten
    /// Ausführungskontexts mit ECMAScript-Code. Eingebaute Funktionen
    /// ändern ihn nicht, anders als den aktuellen Realm. Er nähert den
    /// *incumbent realm* von HTML (Abschnitt 8.1.4.3), in dem
    /// Ausführungskontexte ohne ScriptOrModule nicht zählen. *None*,
    /// solange kein Rahmen läuft.
    script_realm: Option<RealmId>,
    /// Der aktuelle Realm und der des Skripts vor jedem Lauf, der gerade
    /// läuft; das Ende des Laufs stellt beide wieder her.
    outer_realms: Vec<(Option<RealmId>, Option<RealmId>)>,
    /// Der Realm des äußersten Rahmens, der gerade läuft: des Skripts, des
    /// Moduls oder des Callbacks, mit dem der Host JavaScript betrat. Er
    /// nähert den *entry realm* von HTML (Abschnitt 8.1.4.2), den der Host
    /// etwa für `document.open()` braucht. *None*, solange nichts läuft.
    entry_realm: Option<RealmId>,
    /// Alle aktiven Hostquoten. Verschachtelte Aufrufe belasten sie
    /// gemeinsam; eine zusätzliche Quote ersetzt keine äußere.
    execution_budgets: Vec<Rc<Budget>>,
    /// Die Warteschlange der Jobs.
    jobs: VecDeque<Job>,
    /// Die Schlüssel für die Hashwerte in den Tabellen von Maps und Sets,
    /// je Agent zufällig. Die Reihenfolge der Einträge hängt nicht davon
    /// ab, nur wie sie sich auf die Ketten verteilen.
    collection_hasher: RandomState,
    /// Die übersetzten Programme der regulären Ausdrücke.
    pub(crate) regexps: crate::regexp::cache::Programs,
    /// [[CanBlock]] und die Warter von `Atomics.waitAsync`.
    pub(crate) waiting: crate::waiting::Waiting,
    /// Die Module Records nach ihrer Nummer (siehe `crate::module`).
    pub(crate) modules: Vec<crate::module::ModuleRecord>,
    /// Die GraphLoadingState Records, die gerade laden, nach ihrer Nummer.
    pub(crate) module_loads: BTreeMap<u64, crate::module::loading::LoadingState>,
    /// Die PromiseCapability Records der Aufrufe von `import()`, deren
    /// Modul der Host noch nicht geliefert hat, nach ihrer Nummer.
    pub(crate) dynamic_imports: BTreeMap<u64, crate::module::dynamic::DynamicImport>,
    /// Die Nummer des nächsten GraphLoadingState Record oder Aufrufs von
    /// `import()`; beide teilen sich die Nummern.
    pub(crate) next_module_load: u64,
    /// [[ModuleAsyncEvaluationCount]] (Abschnitt 9.6).
    pub(crate) module_async_evaluation_count: u64,
    /// Der Speicher für übersetzte Scripts, wenn es einen gibt (siehe
    /// [`crate::code_cache`]).
    pub(crate) code_store: Option<Arc<dyn crate::code_cache::CodeStore>>,
    /// Welche Funktionsrümpfe der Parser in Scripts, Modulen und `eval` nur
    /// vorprüft; `None` liest alles ganz.
    pub(crate) pre_check: Option<crate::parser::PreCheck>,
}

impl Agent {
    pub fn new() -> Result<Agent, OutOfMemory> {
        Agent::with_options(Options::default())
    }

    pub fn with_options(options: Options) -> Result<Agent, OutOfMemory> {
        let mut heap = Heap::with_options(options);
        let empty_shape = heap.scope(|heap, scope| {
            shape::alloc_empty(heap, scope).map(|shape| heap.persist(shape))
        })?;
        let mut agent = Agent {
            heap,
            atoms: BTreeMap::new(),
            empty_shape,
            symbols: BTreeMap::new(),
            registered_symbols: BTreeMap::new(),
            realms: Vec::new(),
            functions: Vec::new(),
            builtins: Vec::new(),
            builtin_numbers: BTreeMap::new(),
            interfaces: Vec::new(),
            interface_numbers: BTreeMap::new(),
            host: None,
            exception: None,
            runs: 0,
            running_jobs: false,
            stack_start: 0,
            current_realm: None,
            script_realm: None,
            outer_realms: Vec::new(),
            entry_realm: None,
            execution_budgets: Vec::new(),
            jobs: VecDeque::new(),
            collection_hasher: RandomState::new(),
            regexps: crate::regexp::cache::Programs::default(),
            waiting: crate::waiting::Waiting::default(),
            modules: Vec::new(),
            module_loads: BTreeMap::new(),
            dynamic_imports: BTreeMap::new(),
            next_module_load: 0,
            module_async_evaluation_count: 0,
            code_store: None,
            pre_check: Some(crate::parser::PreCheck::DEFAULT),
        };
        agent.scope(|agent, scope| -> Result<(), OutOfMemory> {
            for symbol in WellKnownSymbol::ALL {
                let units: Vec<u16> = symbol.description().encode_utf16().collect();
                let description = agent.heap.alloc_string(scope, &units)?;
                let value = agent.new_symbol(scope, Some(description))?;
                let handle = agent.heap.persist(value);
                agent.symbols.insert(symbol, handle);
            }
            Ok(())
        })?;
        Ok(agent)
    }

    pub fn heap(&self) -> &Heap {
        &self.heap
    }

    pub fn heap_mut(&mut self) -> &mut Heap {
        &mut self.heap
    }

    /// Setzt den Host. Er gilt für die Realms, die danach entstehen.
    pub fn set_host(&mut self, host: Rc<dyn Host>) {
        self.host = Some(host);
    }

    /// Setzt den Speicher für übersetzte Scripts oder nimmt ihn mit `None`
    /// weg. Mit einem Speicher lädt [`Agent::evaluate_script`] ein Script,
    /// das er schon kennt, statt es zu parsen und zu übersetzen, und legt
    /// jedes andere dort ab (siehe [`crate::code_cache`]).
    pub fn set_code_store(&mut self, store: Option<Arc<dyn crate::code_cache::CodeStore>>) {
        self.code_store = store;
    }

    /// Legt fest, welche Funktionsrümpfe der Parser in Scripts, Modulen und
    /// `eval` nur vorprüft (Vorgabe: [`crate::parser::PreCheck::DEFAULT`]);
    /// mit `None` liest er jeden Rumpf ganz. Ein nur vorgeprüfter Rumpf
    /// wird beim ersten Aufruf der Funktion nachgelesen. Was das Programm
    /// tut, ändert sich dadurch nicht.
    pub fn set_pre_check(&mut self, pre_check: Option<crate::parser::PreCheck>) {
        self.pre_check = pre_check;
    }

    /// Der Host, wenn es einen gibt.
    pub fn host(&self) -> Option<Rc<dyn Host>> {
        self.host.clone()
    }

    /// Die Realms und zugleich der Heap, in dem die Werte ihrer Bindungen
    /// liegen.
    pub(crate) fn realms_and_heap(&mut self) -> (&[Realm], &mut Heap) {
        (&self.realms, &mut self.heap)
    }

    /// Führt `f` in einem neuen Bereich für Handles aus, wie
    /// [`Heap::scope`].
    pub fn scope<R, F: FnOnce(&mut Agent, &Scope) -> R>(&mut self, f: F) -> R {
        let scope = self.heap.enter_scope();
        let result = f(self, &scope);
        self.heap.leave_scope(&scope);
        result
    }

    /// Führt `f` unter einer zusätzlichen Arbeitsquote aus. Jeder Schritt
    /// belastet alle aktiven Quoten; dasselbe `Rc` zählt dabei nur einmal.
    /// Nach normaler oder abrupter Rückkehr gilt wieder der vorherige
    /// Quotenstapel. Der Verbrauch im übergebenen Budget bleibt erhalten,
    /// sodass ein Host dieselbe Quote über mehrere Scripts teilen kann.
    ///
    /// Dies begrenzt die Script- und Interpreter-Einstiege sowie
    /// Bytecodebefehle, nicht die Laufzeit jeder einzelnen Hostoperation.
    pub fn with_execution_budget<R>(
        &mut self,
        budget: Rc<Budget>,
        f: impl FnOnce(&mut Agent) -> R,
    ) -> R {
        let previous = self.execution_budgets.len();
        if !self
            .execution_budgets
            .iter()
            .any(|active| Rc::ptr_eq(active, &budget))
        {
            self.execution_budgets.push(budget);
        }
        let result = f(self);
        self.execution_budgets.truncate(previous);
        result
    }

    /// Ein äußerster Aufruf erhält eine endliche Standardquote. Direkte
    /// JS-Aufrufe und native Wiedereintritte behalten bestehende Quoten.
    pub(crate) fn with_default_execution_budget<R>(
        &mut self,
        f: impl FnOnce(&mut Agent) -> R,
    ) -> R {
        if self.execution_budgets.is_empty() {
            self.with_execution_budget(Rc::new(Budget::new(DEFAULT_EXECUTION_STEPS)), f)
        } else {
            f(self)
        }
    }

    /// Die Schlüssel für die Hashwerte der Tabellen von Maps und Sets.
    pub(crate) fn collection_hasher(&self) -> &RandomState {
        &self.collection_hasher
    }

    /// Ob eine Ausführung mit Arbeitsquote läuft.
    pub(crate) fn has_execution_budget(&self) -> bool {
        !self.execution_budgets.is_empty()
    }

    /// Bezahlt `steps` Arbeitsschritte für Arbeit des Hosts, etwa wenn ein
    /// Binding einen großen Dokumentbaum durchläuft. Ohne Arbeitsquote
    /// kostet es nichts; sonst wie [`Agent::spend_execution_steps`].
    pub fn spend_host_steps(&self, steps: u64) -> Completion<()> {
        if self.execution_budgets.is_empty() {
            return Ok(());
        }
        self.spend_execution_steps(steps)
    }

    /// Wie viele Arbeitsschritte der Host noch bezahlen kann: das Kleinste,
    /// was die aktiven Quoten erlauben, `None` ohne Arbeitsquote. Damit
    /// kann ein Binding einer Bibliothek mit eigenem Budget (etwa dem
    /// Abgleich von Selektoren) genau so viel geben und danach bezahlen,
    /// was sie verbraucht hat.
    pub fn host_steps_remaining(&self) -> Option<u64> {
        self.execution_budgets
            .iter()
            .map(|budget| budget.remaining())
            .min()
    }

    /// Auch null Schritte fragen ein Abbruchsignal ab. Bei mehreren
    /// Quoten kann eine frühere Quote den Versuch bereits bezahlt haben,
    /// wenn eine spätere ihn ablehnt. Kein Befehl läuft danach weiter.
    pub(crate) fn spend_execution_steps(&self, steps: u64) -> Completion<()> {
        assert!(
            !self.execution_budgets.is_empty(),
            "Ausführung braucht eine Arbeitsquote"
        );
        for budget in &self.execution_budgets {
            if !budget.spend(steps) {
                return Err(Abrupt::Exhausted(
                    budget.exhausted().expect("abgelehnte Arbeitsquote"),
                ));
            }
        }
        Ok(())
    }

    pub(crate) fn empty_shape<'s>(&self, scope: &'s Scope) -> Local<'s> {
        let shape = self.heap.get_persistent(&self.empty_shape);
        self.heap.local(scope, shape)
    }

    /// Das bekannte Symbol `symbol` (Abschnitt 6.1.5.1).
    pub fn well_known_symbol<'s>(&self, scope: &'s Scope, symbol: WellKnownSymbol) -> Local<'s> {
        // Der Agent legt alle beim Start an.
        let value = self
            .symbols
            .get(&symbol)
            .map_or(Value::UNDEFINED, |handle| self.heap.get_persistent(handle));
        self.heap.local(scope, value)
    }

    /// Das Symbol der GlobalSymbolRegistry mit dem [[Key]] `key`, beim
    /// ersten Mal neu mit `key` als Beschreibung (Schritte 2 bis 6 von
    /// Symbol.for, Abschnitt 20.4.2.2).
    pub(crate) fn registered_symbol<'s>(
        &mut self,
        scope: &'s Scope,
        key: &[u16],
    ) -> Result<Local<'s>, OutOfMemory> {
        if let Some(handle) = self.registered_symbols.get(key) {
            let symbol = self.heap.get_persistent(handle);
            return Ok(self.heap.local(scope, symbol));
        }
        let description = self.heap.alloc_string(scope, key)?;
        let symbol = self.new_symbol(scope, Some(description))?;
        if let Kind::Symbol(cell) = self.heap.get(symbol).kind() {
            self.heap.mark_registered_symbol(cell);
        }
        let handle = self.heap.persist(symbol);
        self.registered_symbols.insert(key.to_vec(), handle);
        Ok(symbol)
    }

    // Atome

    /// Das Atom mit den Codeeinheiten `units`.
    pub fn atom<'s>(&mut self, scope: &'s Scope, units: &[u16]) -> Result<Local<'s>, OutOfMemory> {
        if let Some(handle) = self.atoms.get(units) {
            let atom = self.heap.get_persistent(handle);
            return Ok(self.heap.local(scope, atom));
        }
        let string = self.heap.alloc_string(scope, units)?;
        if let Kind::String(reference) = self.heap.get(string).kind() {
            self.heap.mark_atom(reference);
        }
        let handle = self.heap.persist(string);
        self.atoms.insert(units.to_vec(), handle);
        Ok(string)
    }

    /// Das Atom mit dem Inhalt der Zeichenkette `string`. Gibt es noch
    /// keines, wird `string` selbst zum Atom. Ein Wert, der keine
    /// Zeichenkette ist, kommt unverändert zurück.
    pub fn atomize<'s>(&mut self, scope: &'s Scope, string: Local<'s>) -> Local<'s> {
        let Kind::String(reference) = self.heap.get(string).kind() else {
            return string;
        };
        if self.heap.is_atom(reference) {
            return string;
        }
        let units = self.heap.string_units(reference);
        if let Some(handle) = self.atoms.get(&units) {
            let atom = self.heap.get_persistent(handle);
            return self.heap.local(scope, atom);
        }
        self.heap.mark_atom(reference);
        let handle = self.heap.persist(string);
        self.atoms.insert(units, handle);
        string
    }

    // Jobs

    /// HostEnqueuePromiseJob (Abschnitt 9.5.5): Der Job in der internen
    /// Zelle `cell` kommt hinten in die Warteschlange.
    pub(crate) fn enqueue_promise_job(&mut self, cell: Local<'_>, realm: Option<RealmId>) {
        let cell = self.heap.persist(cell);
        self.jobs.push_back(Job { cell, realm });
    }

    /// Stellt einen Job des Hosts in die Warteschlange der Promise-Jobs,
    /// die in HTML die *microtask queue* ist (HostEnqueuePromiseJob,
    /// Abschnitt 9.5.5, stellt Promise-Jobs dort hinein). Läuft er, ruft
    /// der Agent
    /// [`Host::run_job`](crate::host::Host::run_job) mit `realm` und
    /// `value`; der Job hält `value` bis dahin am Leben. So bringt ein
    /// Browser `queueMicrotask` und die Mikroaufgaben des DOM in dieselbe
    /// Ordnung wie die Promise-Jobs.
    pub fn enqueue_host_job(
        &mut self,
        scope: &Scope,
        realm: RealmId,
        value: Local<'_>,
    ) -> Completion<()> {
        crate::promise::enqueue_host_job(self, scope, realm, value)
    }

    /// Ob Jobs warten, auch Aufräum-Jobs von FinalizationRegistries und
    /// Aufgaben für geweckte Warter von `Atomics.waitAsync`. Zeitgeber, die
    /// noch nicht abgelaufen sind, zählen nicht; siehe
    /// [`Agent::next_timer`].
    pub fn has_pending_jobs(&self) -> bool {
        !self.jobs.is_empty() || self.heap.has_pending_cleanup() || self.has_pending_tasks()
    }

    /// ClearKeptObjects (Abschnitt 9.10): Eine Folge von Ausführungen ist zu
    /// Ende, die Ziele von WeakRefs, die sie angelegt oder gelesen hat,
    /// darf der Collector wieder leeren. [`Agent::run_jobs`] tut das selbst,
    /// wenn keine Promise-Jobs mehr warten; ein Host ruft es, wenn er ohne
    /// Jobs weitermacht.
    pub fn clear_kept_objects(&mut self) {
        self.heap.clear_kept_objects();
    }

    /// Führt die wartenden Jobs aus, auch die, die dabei dazukommen, bis
    /// keine mehr warten: erst alle Promise-Jobs, dann ClearKeptObjects,
    /// dann einen Aufräum-Job, dann wieder die Promise-Jobs, die er
    /// angestoßen hat, und so fort; erst wenn kein Aufräum-Job mehr wartet,
    /// eine Aufgabe für einen geweckten oder abgelaufenen Warter von
    /// `Atomics.waitAsync`. Jeder Job kostet einen Arbeitsschritt;
    /// ohne Quote des Hosts teilen sich alle die Standardquote eines
    /// äußersten Aufrufs. Endet ein Job abrupt, kommt das zurück, und die
    /// übrigen warten weiter; bei [`Abrupt::Throw`] hält der Agent die
    /// Ausnahme wie nach einem Script. Bricht ein Aufräum-Job ab, bekommen
    /// die übrigen geleerten Records seiner Registry ihren Callback erst,
    /// wenn das Sammeln wieder ein Ziel der Registry leert; die
    /// Spezifikation erlaubt, Callbacks auszulassen (Abschnitt 9.9.3).
    ///
    /// Jobs laufen nur, wenn kein Script und kein anderer Job läuft
    /// (Abschnitt 9.5); ruft eine Funktion des Hosts dies aus JavaScript
    /// auf, geschieht nichts. Ebenso, wenn ein Job des Hosts ohne Script
    /// Listener aufruft und danach Jobs laufen lassen will: Die übrigen
    /// laufen in der Schleife, die ihn rief, wie in HTML ein
    /// Microtask-Checkpoint in einem anderen nichts tut.
    pub fn run_jobs(&mut self) -> Completion<()> {
        if self.runs > 0 || self.running_jobs {
            return Ok(());
        }
        self.with_default_execution_budget(|agent| {
            loop {
                agent.running_jobs = true;
                let drained = agent.drain_jobs();
                agent.running_jobs = false;
                drained?;
                agent.heap.clear_kept_objects();
                if !agent.heap.has_pending_cleanup() {
                    if agent.run_next_task()? {
                        continue;
                    }
                    return Ok(());
                }
                agent.spend_execution_steps(1)?;
                // ClearKeptObjects erst nach den Promise-Jobs, die der
                // Aufräum-Job anstößt, wie in HTML nach den Microtasks.
                agent.scope(|agent, scope| match agent.heap.pop_cleanup(scope) {
                    Some(registry) => cleanup_finalization_registry(agent, scope, registry),
                    None => Ok(()),
                })?;
            }
        })
    }

    /// Arbeitet die Warteschlange der Jobs ab, bis sie leer ist.
    fn drain_jobs(&mut self) -> Completion<()> {
        while !self.jobs.is_empty() {
            self.spend_execution_steps(1)?;
            let Some(job) = self.jobs.pop_front() else {
                break;
            };
            self.scope(|agent, scope| {
                let heap = agent.heap();
                let cell = heap.local(scope, heap.get_persistent(&job.cell));
                agent.heap_mut().release(job.cell);
                run_job(agent, scope, cell, job.realm)
            })?;
        }
        Ok(())
    }

    // Läufe des Interpreters

    /// Beginnt einen Lauf des Interpreters. Liegt er mehr als
    /// [`STACK_BUDGET`] Bytes unter dem äußersten, wirft das einen
    /// RangeError. Jeder Lauf, der beginnt, endet mit
    /// [`Agent::leave_interpreter`], auch abrupt; dann gilt wieder der
    /// aktuelle Realm von vorher. Ein Schritt eines Proxys zählt ebenso
    /// (siehe `object::proxy`): Er kann über seinen Handler den nächsten
    /// Proxy fragen, ohne dass JavaScript läuft.
    pub(crate) fn enter_interpreter(&mut self) -> Completion<()> {
        self.spend_execution_steps(1)?;
        let marker = 0u8;
        let here = std::hint::black_box(std::ptr::from_ref(&marker)).addr();
        if self.runs == 0 {
            self.stack_start = here;
        } else if here.abs_diff(self.stack_start) > STACK_BUDGET {
            return Err(self.throw_error(ErrorKind::RangeError));
        }
        self.runs = self.runs.saturating_add(1);
        self.outer_realms
            .push((self.current_realm, self.script_realm));
        Ok(())
    }

    pub(crate) fn leave_interpreter(&mut self) {
        self.runs = self.runs.saturating_sub(1);
        if let Some((current, script)) = self.outer_realms.pop() {
            self.current_realm = current;
            self.script_realm = script;
        }
    }

    /// Der aktuelle Realm, *None*, solange nichts läuft.
    pub(crate) fn current_realm(&self) -> Option<RealmId> {
        self.current_realm
    }

    /// Der Realm des Rahmens, dessen Befehl zuletzt lief, auch während
    /// eingebauter Funktionen, die er rief; *None*, solange kein Rahmen
    /// läuft.
    pub(crate) fn script_realm(&self) -> Option<RealmId> {
        self.script_realm
    }

    /// Ein Befehl eines Rahmens aus `realm` läuft: `realm` wird der
    /// aktuelle Realm und der des Skripts.
    pub(crate) fn enter_frame_realm(&mut self, realm: RealmId) {
        self.current_realm = Some(realm);
        self.script_realm = Some(realm);
    }

    /// Der Realm des äußersten Rahmens, der gerade läuft, *None*, solange
    /// nichts läuft.
    pub(crate) fn entry_realm(&self) -> Option<RealmId> {
        self.entry_realm
    }

    /// Ein Rahmen aus `realm` beginnt einen Lauf der Befehle. Läuft noch
    /// keiner, wird `realm` der Realm des äußersten Rahmens, und das
    /// Ergebnis ist `true`: Dann ruft das Ende des Laufs
    /// [`Agent::leave_entry_realm`].
    pub(crate) fn enter_entry_realm(&mut self, realm: RealmId) -> bool {
        if self.entry_realm.is_some() {
            return false;
        }
        self.entry_realm = Some(realm);
        true
    }

    /// Der äußerste Lauf der Befehle ist zu Ende.
    pub(crate) fn leave_entry_realm(&mut self) {
        self.entry_realm = None;
    }

    /// Macht `realm` zum aktuellen Realm und gibt den bisherigen zurück.
    pub(crate) fn replace_current_realm(&mut self, realm: Option<RealmId>) -> Option<RealmId> {
        std::mem::replace(&mut self.current_realm, realm)
    }

    // Ausnahmen

    /// Wirft einen Fehler der Art `kind` (ThrowCompletion, Abschnitt
    /// 6.2.4.2) und gibt [`Abrupt::Throw`] für `Err` zurück.
    pub fn throw_error(&mut self, kind: ErrorKind) -> Abrupt {
        self.set_exception(Pending::Error(kind, None));
        Abrupt::Throw
    }

    /// Wirft `value`.
    pub fn throw_value(&mut self, value: Local<'_>) -> Abrupt {
        let handle = self.heap.persist(value);
        self.set_exception(Pending::Value(handle));
        Abrupt::Throw
    }

    fn set_exception(&mut self, pending: Pending) {
        if let Some(Pending::Value(old)) = self.exception.replace(pending) {
            self.heap.release(old);
        }
    }

    /// Nimmt die geworfene Ausnahme heraus, nachdem eine Operation mit
    /// [`Abrupt::Throw`] endete.
    pub fn take_exception<'s>(&mut self, scope: &'s Scope) -> Option<Exception<'s>> {
        match self.exception.take()? {
            Pending::Error(kind, _) => Some(Exception::Error(kind)),
            Pending::Value(handle) => {
                let value = self.heap.get_persistent(&handle);
                let local = self.heap.local(scope, value);
                self.heap.release(handle);
                Some(Exception::Value(local))
            }
        }
    }

    /// Die Art des Fehlers der Engine, den der Agent gerade hält, ohne ihn
    /// herauszunehmen; `None` für einen geworfenen Wert und ohne Ausnahme.
    pub fn pending_error_kind(&self) -> Option<ErrorKind> {
        match self.exception {
            Some(Pending::Error(kind, _)) => Some(kind),
            _ => None,
        }
    }

    /// Nimmt die geworfene Ausnahme als Wert heraus, wie ein Handler von
    /// `catch` sie sähe: Ein Fehler der Engine wird ein neues Fehlerobjekt
    /// in dem Realm, in dem er entstand, sonst in `realm`. So bekommt etwa
    /// das Ereignis `error` des Hosts (HTML, *report an exception*) ein
    /// Objekt für `error`. `None` ohne Ausnahme.
    pub fn take_exception_value<'s>(
        &mut self,
        scope: &'s Scope,
        realm: RealmId,
    ) -> Result<Option<Local<'s>>, OutOfMemory> {
        if self.exception.is_none() {
            return Ok(None);
        }
        self.take_thrown_value(scope, realm).map(Some)
    }

    /// Gibt einem Fehler der Engine, der noch keinen Realm hat, den Realm
    /// `realm`: den des Rahmens, dessen Befehl ihn warf.
    pub(crate) fn set_error_realm(&mut self, realm: RealmId) {
        if let Some(Pending::Error(_, found @ None)) = &mut self.exception {
            *found = Some(realm);
        }
    }

    /// Nimmt die Ausnahme für einen Handler von `catch` heraus: den
    /// geworfenen Wert, für einen Fehler der Engine ein neues Fehlerobjekt
    /// in dessen Realm, ohne Realm in `realm`. Ohne Ausnahme ist es
    /// *undefined*.
    pub(crate) fn take_thrown_value<'s>(
        &mut self,
        scope: &'s Scope,
        realm: RealmId,
    ) -> Result<Local<'s>, OutOfMemory> {
        if let Some(Pending::Error(kind, found)) = self.exception {
            self.exception = None;
            let realm = found.unwrap_or(realm);
            let prototype = self.intrinsic(scope, realm, Intrinsic::error_prototype(kind));
            return error_create(self, scope, prototype);
        }
        Ok(self.take_thrown(scope))
    }

    /// Nimmt die Ausnahme für einen Handler von `finally` heraus, der sie
    /// danach mit [`Agent::rethrow`] weiterwirft. Ein Fehler der Engine
    /// bleibt dabei einer: Er kommt als interne Zelle aus seiner Art und
    /// seinem Realm, die nur der Übersetzer in einem Register hält.
    pub(crate) fn take_thrown_for_rethrow<'s>(
        &mut self,
        scope: &'s Scope,
    ) -> Result<Local<'s>, OutOfMemory> {
        let Some(Pending::Error(kind, realm)) = self.exception else {
            return Ok(self.take_thrown(scope));
        };
        let cell = self.heap.alloc_slots(scope, 2)?;
        self.exception = None;
        let realm = realm
            .and_then(|realm| i32::try_from(realm.index()).ok())
            .map_or(Value::UNDEFINED, Value::int32);
        if let Kind::Internal(reference) = self.heap.get(cell).kind() {
            self.heap.set_slot(reference, 0, Value::int32(kind.code()));
            self.heap.set_slot(reference, 1, realm);
        }
        Ok(cell)
    }

    /// Der geworfene Wert, *undefined* ohne Ausnahme. Fehler der Engine
    /// nehmen die Aufrufer vorher heraus.
    fn take_thrown<'s>(&mut self, scope: &'s Scope) -> Local<'s> {
        match self.exception.take() {
            Some(Pending::Value(handle)) => {
                let value = self.heap.get_persistent(&handle);
                let local = self.heap.local(scope, value);
                self.heap.release(handle);
                local
            }
            Some(Pending::Error(..)) | None => self.heap.local(scope, Value::UNDEFINED),
        }
    }

    /// Wirft wieder, was [`Agent::take_thrown_for_rethrow`] lieferte.
    pub(crate) fn rethrow(&mut self, value: Local<'_>) -> Abrupt {
        let Some((kind, realm)) = self.engine_error(value) else {
            return self.throw_value(value);
        };
        self.set_exception(Pending::Error(kind, realm));
        Abrupt::Throw
    }

    /// Der geworfene Wert, den [`Agent::take_thrown_for_rethrow`] lieferte,
    /// als Wert der Sprache: Für einen Fehler der Engine ist es ein neues
    /// Fehlerobjekt in dessen Realm, ohne Realm in `realm`, wie es ein
    /// Handler von `catch` bekäme.
    pub(crate) fn thrown_value<'s>(
        &mut self,
        scope: &'s Scope,
        value: Local<'_>,
        realm: RealmId,
    ) -> Result<Local<'s>, OutOfMemory> {
        let Some((kind, found)) = self.engine_error(value) else {
            return Ok(self.heap.local(scope, self.heap.get(value)));
        };
        let realm = found.unwrap_or(realm);
        let prototype = self.intrinsic(scope, realm, Intrinsic::error_prototype(kind));
        error_create(self, scope, prototype)
    }

    /// Art und Realm eines Fehlers der Engine in einer internen Zelle aus
    /// [`Agent::take_thrown_for_rethrow`], `None` für andere Werte.
    fn engine_error(&self, value: Local<'_>) -> Option<(ErrorKind, Option<RealmId>)> {
        let Kind::Internal(cell) = self.heap.get(value).kind() else {
            return None;
        };
        let kind = self.heap.slot(cell, 0).and_then(|code| code.as_int32());
        let realm = self
            .heap
            .slot(cell, 1)
            .and_then(|index| index.as_int32())
            .and_then(|index| usize::try_from(index).ok())
            .map(RealmId::from_index);
        // Eine andere Art kann nicht vorkommen: Die Zelle stammt immer aus
        // `take_thrown_for_rethrow`.
        let kind = kind
            .and_then(ErrorKind::from_code)
            .unwrap_or(ErrorKind::TypeError);
        Some((kind, realm))
    }
}

#[cfg(test)]
mod tests;
