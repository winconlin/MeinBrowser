//! Der Interpreter: eine Schleife, die die Befehle des obersten Rahmens
//! liest und mit `match` verzweigt.
//!
//! Die Register eines Rahmens liegen im Registerstapel des Heaps, davor zwei
//! Kopfregister: die Konstanten als Werte in einer internen Zelle und der
//! aktuelle Kontext, für ein Script zu Beginn *undefined*, für eine
//! Funktion ihr [[Environment]]. Der Akkumulator ist ein Handle des Laufs,
//! das sich alle seine Rahmen teilen; darin kommt auch der Rückgabewert
//! eines Aufrufs an. Jeder Befehl läuft in einem eigenen Bereich für
//! Handles, damit Zwischenwerte nicht über die ganze Ausführung anwachsen.
//!
//! Ruft JavaScript eine Funktion auf, legt der Lauf einen Rahmen auf seinen
//! eigenen Stapel, ohne Rekursion in Rust. Eine eingebaute Funktion läuft
//! dagegen ohne Rahmen im Befehl des Aufrufs. Ruft die Engine eine Funktion
//! auf, etwa einen Getter, beginnt ein neuer Lauf ([`call_function`],
//! für [[Construct]] [`construct_function`]). Wie
//! viel vom Stapel der Maschine solche verschachtelten Läufe brauchen
//! dürfen, begrenzt [`crate::agent::STACK_BUDGET`] (RS-8); wie viele Rahmen
//! es gibt, begrenzt der Registerstapel.
//!
//! `new` legt das neue Objekt vor dem Rahmen an und gibt es der Funktion
//! als `this` in Register 0, das der Code nie überschreibt. Gibt der Rahmen
//! von [[Construct]] kein Objekt zurück, gilt dieses. Nur der Konstruktor
//! einer abgeleiteten Klasse bekommt stattdessen die Lücke, bis `super()`
//! das Ergebnis des Konstruktors der Oberklasse bindet; kehrt er ohne
//! Objekt zurück, prüft der Lauf nach dem Abbau seines Rahmens, ob `this`
//! gebunden ist (Abschnitt 10.2.2, Schritte 11 bis 15), und wirft sonst im
//! Aufrufer. `super()` läuft wie `new` ohne Rekursion in Rust, auch durch
//! den Standardkonstruktor einer Klasse. Ein Klassenkonstruktor ohne `new`
//! wirft den TypeError im Realm der Funktion. Ein Aufruf in
//! Endposition ([`Op::TailCall`]) nimmt die Argumente in Handles, baut den
//! Rahmen ab und legt den neuen an dieselbe Stelle; der Stapel wächst also
//! nicht. Nur im Rahmen von [[Construct]] bleibt er ein gewöhnlicher Aufruf,
//! denn danach ist das Ergebnis noch zu prüfen. Auch eine eingebaute
//! Funktion in Endposition läuft im Befehl, bevor der Rahmen geht. Mit
//! Ausbreitung ([`Op::CallSpread`]) kommen die Argumente aus einem Array in
//! Handles, wie die eines Endaufrufs.
//!
//! Ausnahmen: Wirft ein Befehl, sucht der Lauf in der Ausnahmetabelle des
//! obersten Rahmens nach einem Handler, dann in denen der Aufrufer, und
//! baut die Rahmen dazwischen ab. Hat keiner seines Stapels einen, endet
//! der Lauf mit [`Abrupt::Throw`], und ein äußerer Lauf sucht weiter. Ein
//! Fehler der Engine bekommt dabei den Realm des Rahmens, dessen Befehl ihn
//! warf; ein Handler für `catch` bekommt dort sein Fehlerobjekt. Die
//! übrigen abrupten Beendigungen fängt kein Handler.
//!
//! Generatoren: Der Rahmen einer Generatorfunktion kehrt nach
//! FunctionDeclarationInstantiation mit dem Generator zurück, der eine
//! Kopie seines Kopfs und seiner Register hält. `next` setzt ihn in einem
//! neuen Lauf fort ([`resume_frame`]), dessen unterster Rahmen er ist; bei
//! `yield` kommt der Rahmen zurück in den Generator, und der Lauf endet
//! ([`Ending::Suspended`]). Andere Rahmen halten nie so an: Ein Generator
//! hält nur in seinem eigenen Rumpf an, und der läuft nur so.
//!
//! async-Funktionen: Ihr Rumpf beginnt im Rahmen des Aufrufs. Bei `await`
//! kommt der Rahmen in den Zustand der Funktion und endet wie mit `return`,
//! mit ihrem Promise im Akkumulator, an jeder Stelle des Stapels; der
//! Aufrufer geht weiter. Eine der beiden Funktionen, die Await an das
//! Promise hängt, setzt ihn in einem neuen Lauf fort ([`resume_async`]),
//! dessen unterster Rahmen er ist.
//!
//! async-Generatoren: Ihr Rumpf läuft wie der eines Generators nur in
//! einem Lauf, dessen unterster Rahmen er ist
//! ([`resume_async_generator`]). Er hält bei `await` und bei `yield` an:
//! Der Rahmen kommt in den Generator, und der Lauf endet
//! ([`Ending::Suspended`]). Was danach mit der Warteschlange geschieht,
//! entscheidet `crate::async_generator`.

#![forbid(unsafe_code)]

use std::rc::Rc;

use crate::agent::{Abrupt, Agent, Completion, ErrorKind};
use crate::async_function::{
    async_start, await_value, frame_cell, promise, settle, start_running, suspend, take_throw,
};
use crate::async_generator::{async_generator_create, async_generator_yield, suspend_frame};
use crate::bound_function::{is_bound_function, unwrap_call, unwrap_construct};
use crate::builtin::{builtin_parts, call_builtin};
use crate::builtins::{create_disposable_resource, create_regexp, suppressed_error_create};
use crate::bytecode::{
    BindingKind, Code, Constant, DynamicName, Extension, Fallback, HandlerKind, Instruction, Op,
    THROW_COMPLETION,
};
use crate::compare::{is_less_than, is_loosely_equal, is_strictly_equal, same_value};
use crate::compiler::{CompileError, compile_default_constructor};
use crate::conversion::{to_boolean, to_number, to_object, to_property_key, to_string};
use crate::descriptor::PropertyDescriptor;
use crate::enumerate::{for_in_next, for_in_prepare};
use crate::eval::{DirectEval, perform_eval};
use crate::function::{
    Compiled, Construction, Origin, add_field, construction, create_private_methods, field_entry,
    function_environment, function_parts, home_object, instantiate_class_constructor,
    instantiate_closure, is_constructor, make_method, private_methods, shared_construction,
};
use crate::generator::{
    Resumption, generator_create, generator_yield, save_frame, set_resumption, start_executing,
    suspended_parts, take_resumption,
};
use crate::heap::{Heap, Local, Scope};
use crate::iterator::{
    create_iterator_result_object, get_async_iterator, get_iterator, iterator_close,
    iterator_close_on_throw, iterator_complete, iterator_step, iterator_step_value, iterator_value,
};
use crate::key::{PropertyKey, WellKnownSymbol, array_index, is_private_name};
use crate::module::{ModuleId, Referrer, binding_value, evaluate_import_call};
use crate::object::{
    PrivateElement, Step, array_create, create_mapped_arguments_object,
    create_unmapped_arguments_object, define_arguments_iterator, get_prototype_of, is_proxy,
    ordinary_create_from_constructor, ordinary_object_create, private_element_find,
    private_element_write, private_elements, proxy_call, proxy_construct, set_prototype_of,
};
use crate::operations::{
    call, create_data_property_or_throw, define_property_or_throw, get, get_method,
    has_own_property, has_property, is_callable, private_field_add, private_get,
    private_method_or_accessor_add, private_set, set,
};
use crate::operators::{
    BinaryOp, UnaryOp, apply_string_or_numeric_binary_operator, apply_unary_operator, type_of,
};
use crate::realm::{GlobalReference, Intrinsic, RealmId};
use crate::reference::{
    copy_data_properties, delete_property, get_value, instanceof_operator, put_value,
    to_object_base,
};
use crate::template::create_template_object;
use crate::unit::Unit;
use crate::value::{Kind, Ref, Value};

/// Die Register vor dem ersten eines Rahmens: die Konstanten und der
/// aktuelle Kontext.
const HEADER: usize = 2;
/// Wie weit das Register mit den Konstanten vor dem ersten des Rahmens
/// liegt.
const POOL: usize = 2;
/// Wie weit das Register mit dem aktuellen Kontext davor liegt.
const CONTEXT: usize = 1;

/// Was nach einem Befehl geschieht.
enum Flow {
    Next,
    Jump(usize),
    Return,
    /// Der Rahmen eines Generators hält an; der Generator hält ihn schon.
    Yield,
    /// Ruft die Funktion im Platz `callee` des Registerstapels auf, `this`
    /// liegt dahinter und dann `count` Argumente, mit `spread` stattdessen
    /// ein Array mit den Argumenten. Mit `new_target` ist es [[Construct]]
    /// mit dem Wert in diesem Platz als new.target.
    Call {
        callee: usize,
        count: usize,
        new_target: Option<usize>,
        spread: bool,
    },
    /// Derselbe Aufruf ohne `construct` an der Stelle des Rahmens.
    TailCall {
        callee: usize,
        count: usize,
        spread: bool,
    },
}

/// Wie ein Lauf endet, wenn nicht abrupt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ending {
    /// Sein unterster Rahmen kehrte zurück.
    Returned,
    /// Sein unterster Rahmen, der eines Generators, hielt bei `yield` an,
    /// der eines async-Generators auch bei `await`.
    Suspended,
}

/// Der Bytecode eines Rahmens: geliehen für ein Script, geteilt für
/// Funktionen.
enum Source<'c> {
    Borrowed(&'c Code),
    Shared(Rc<Code>),
}

impl Source<'_> {
    fn code(&self) -> &Code {
        match self {
            Source::Borrowed(code) => code,
            Source::Shared(code) => code,
        }
    }
}

/// Ein Rahmen auf dem Stapel eines Laufs.
struct Activation<'c> {
    source: Source<'c>,
    realm: RealmId,
    /// Das erste Register des Rahmens im Registerstapel, hinter dem Kopf.
    base: usize,
    /// Der nächste Befehl.
    offset: usize,
    /// Ob der Rahmen zu [[Construct]] gehört.
    construct: bool,
}

/// Wo die Argumente eines Aufrufs liegen.
enum Arguments<'a, 'l> {
    /// In Plätzen des Registerstapels.
    Registers {
        first: usize,
        count: usize,
    },
    Locals(&'a [Local<'l>]),
}

/// Was ResolveDynamic für jede Erweiterung auf dem Weg eines Namens
/// zahlt, die ein Objekt hält: HasProperty auf dem Objekt, bei `with` und
/// Erfolg auch @@unscopables. Gemessen am 22.11.2026 (Release, ein Kern
/// eines Xeon mit 2,1 GHz): Mit einem Schritt dauerte bei 100 bis 250
/// verschachtelten `with ({})` ein bezahlter Schritt 155 bis 183 ns, ohne
/// Zahlung je Erweiterung waren es bei 100 schon 9,4 µs. Ein Schritt des
/// Interpreters mit einer Addition dauert dort 60 bis 108 ns.
const EXTENSION_STEPS: u64 = 2;

/// Der oberste Rahmen, während er einen Befehl ausführt.
struct Frame<'c, 's> {
    code: &'c Code,
    realm: RealmId,
    /// Das erste Register des Rahmens im Registerstapel.
    base: usize,
    accumulator: Local<'s>,
}

/// Der Platz `offset` hinter `base` im Registerstapel; einer, den es nicht
/// gibt, liest *undefined* und schreibt nichts.
fn place(base: usize, offset: usize) -> usize {
    base.saturating_add(offset)
}

/// Führt `code` als Rahmen mit `this` aus und gibt den Akkumulator bei
/// [`Op::Return`] zurück. Reicht der Registerstapel nicht, wirft das einen
/// RangeError. Funktionen in den Konstanten braucht [`execute_script`];
/// ohne sie führen die Tests von Hand gebauten Code aus.
#[cfg(test)]
pub(crate) fn execute<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    realm: RealmId,
    code: &Code,
    this: Local<'_>,
) -> Completion<Local<'s>> {
    start(agent, scope, realm, code, None, this, &[])
}

/// Dasselbe für den Code eines Scripts aus `unit`. Die Register in `flags`
/// beginnen mit *true*.
pub(crate) fn execute_script<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    realm: RealmId,
    code: &Code,
    unit: &Unit,
    this: Local<'_>,
    flags: &[u32],
) -> Completion<Local<'s>> {
    start(agent, scope, realm, code, Some(unit), this, flags)
}

fn start<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    realm: RealmId,
    code: &Code,
    unit: Option<&Unit>,
    this: Local<'_>,
    flags: &[u32],
) -> Completion<Local<'s>> {
    agent.with_default_execution_budget(|agent| {
        agent.enter_interpreter()?;
        let start = Start {
            unit,
            context: None,
            flags,
            async_state: None,
        };
        let result = start_frame(agent, scope, realm, code, this, start);
        agent.leave_interpreter();
        result
    })
}

/// Führt den Code eines Moduls aus dem Syntaxbaum `unit` als neuen Lauf
/// aus, mit der Umgebung des Moduls als Kontext und `this` *undefined*
/// (ExecuteModule, Abschnitt 16.2.1.7.3.2). Ein Modul mit `await` auf
/// oberster Ebene bekommt seinen Zustand `state` (AsyncBlockStart,
/// Abschnitt 27.10.5.2): Hält es bei `await` an, endet der Lauf, und das
/// Ergebnis ist das Promise aus dem Zustand.
pub(crate) fn execute_module<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    realm: RealmId,
    code: &Code,
    unit: &Unit,
    environment: Local<'_>,
    state: Option<Local<'_>>,
) -> Completion<Local<'s>> {
    let this = agent.heap().local(scope, Value::UNDEFINED);
    agent.with_default_execution_budget(|agent| {
        agent.enter_interpreter()?;
        let start = Start {
            unit: Some(unit),
            context: Some(environment),
            flags: &[],
            async_state: state,
        };
        let result = start_frame(agent, scope, realm, code, this, start);
        agent.leave_interpreter();
        result
    })
}

/// Führt den Code eines `eval` aus dem Syntaxbaum `unit` als Rahmen aus,
/// mit `this` und dem Kontext `context` als äußerem. Der Aufrufer hat den
/// Lauf schon betreten ([`Agent::enter_interpreter`]).
pub(crate) fn execute_eval<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    realm: RealmId,
    code: &Code,
    unit: &Unit,
    this: Local<'_>,
    context: Local<'_>,
) -> Completion<Local<'s>> {
    let start = Start {
        unit: Some(unit),
        context: Some(context),
        flags: &[],
        async_state: None,
    };
    start_frame(agent, scope, realm, code, this, start)
}

/// Was ein Rahmen, der nicht zu einer Funktion gehört, außer Code und
/// `this` braucht: den Syntaxbaum für die Konstanten, den Kontext, die
/// Register, die mit *true* beginnen, und im Code eines Moduls mit `await`
/// auf oberster Ebene den Zustand.
struct Start<'a, 'u, 'l> {
    unit: Option<&'u Unit>,
    context: Option<Local<'l>>,
    flags: &'a [u32],
    async_state: Option<Local<'l>>,
}

fn start_frame<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    realm: RealmId,
    code: &Code,
    this: Local<'_>,
    start: Start<'_, '_, '_>,
) -> Completion<Local<'s>> {
    let pool = constant_pool(agent, scope, code, start.unit)?;
    let count = HEADER.checked_add(code.register_count());
    let Some(header) = count.and_then(|count| agent.heap_mut().push_registers(count)) else {
        return Err(agent.throw_error(ErrorKind::RangeError));
    };
    let base = place(header, HEADER);
    let heap = agent.heap();
    heap.set_register(header, heap.get(pool));
    if let Some(context) = start.context {
        heap.set_register(place(header, POOL - CONTEXT), heap.get(context));
    }
    heap.set_register(base, heap.get(this));
    for &flag in start.flags {
        if let Ok(flag) = usize::try_from(flag) {
            heap.set_register(place(base, flag), Value::TRUE);
        }
    }
    if let (Some(state), Some(register)) = (start.async_state, code.async_state_register()) {
        heap.set_register(place(base, register), heap.get(state));
    }
    let accumulator = heap.local(scope, Value::UNDEFINED);
    let activation = Activation {
        source: Source::Borrowed(code),
        realm,
        base,
        offset: 0,
        construct: false,
    };
    let result = run(agent, activation, accumulator);
    agent.heap_mut().truncate_registers(header);
    returned(agent, result, accumulator)
}

/// Das Ergebnis eines Laufs, dessen unterster Rahmen ein Script oder eine
/// gerade aufgerufene Funktion ist: der Akkumulator, wenn er zurückkehrte.
fn returned<'s>(
    agent: &mut Agent,
    result: Completion<Ending>,
    accumulator: Local<'s>,
) -> Completion<Local<'s>> {
    match result? {
        Ending::Returned => Ok(accumulator),
        // Kann nicht vorkommen: Ein solcher Rahmen beginnt am Anfang seines
        // Codes, und eine Generatorfunktion kehrt dort mit dem Generator
        // zurück, bevor ihr Rumpf läuft.
        Ending::Suspended => Err(agent.throw_error(ErrorKind::RangeError)),
    }
}

/// [[Call]] eines Funktionsobjekts (Abschnitt 10.2.1), wenn die Engine es
/// aufruft: ein neuer Lauf, der mit der Rückkehr der Funktion endet. Für
/// eine eingebaute Funktion (Abschnitt 10.3.1) zählt ihr Aufruf als Lauf.
/// Eine gebundene Funktion (Abschnitt 10.4.1.1) führt zu ihrer
/// Zielfunktion mit dem gebundenen `this` und den gebundenen Argumenten,
/// ein Proxy ohne Falle `apply` (Abschnitt 10.5.12) zu seinem Ziel; beides
/// in einer Schleife (RS-8).
pub(crate) fn call_function<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    function: Local<'_>,
    this: Local<'_>,
    arguments: &[Local<'_>],
) -> Completion<Local<'s>> {
    let heap = agent.heap();
    let value = heap.get(function);
    if !is_bound_function(heap, value) && !is_proxy(heap, value) {
        return call_unbound(agent, scope, function, this, arguments);
    }
    let callee = heap.local(scope, value);
    let mut this = heap.local(scope, heap.get(this));
    let mut arguments: Vec<Local<'s>> = arguments
        .iter()
        .map(|&argument| heap.local(scope, heap.get(argument)))
        .collect();
    loop {
        let heap = agent.heap();
        let value = heap.get(callee);
        if is_bound_function(heap, value) {
            let (target, bound_this, bound_arguments) =
                unwrap_call(agent, scope, callee, this, &arguments);
            let heap = agent.heap();
            heap.set(callee, heap.get(target));
            this = bound_this;
            arguments = bound_arguments;
        } else if is_proxy(heap, value) {
            if let Step::Done(result) = proxy_call(agent, scope, callee, this, &arguments)? {
                return Ok(result);
            }
        } else {
            return call_unbound(agent, scope, callee, this, &arguments);
        }
    }
}

/// [`call_function`] für eine Funktion, die weder gebunden noch ein Proxy
/// ist.
fn call_unbound<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    function: Local<'_>,
    this: Local<'_>,
    arguments: &[Local<'_>],
) -> Completion<Local<'s>> {
    agent.with_default_execution_budget(|agent| {
        agent.enter_interpreter()?;
        let result = if builtin_parts(agent.heap(), agent.heap().get(function)).is_some() {
            call_builtin(agent, scope, function, this, arguments, None)
        } else {
            call_frame(agent, scope, function, this, arguments)
        };
        agent.leave_interpreter();
        result
    })
}

fn call_frame<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    function: Local<'_>,
    this: Local<'_>,
    arguments: &[Local<'_>],
) -> Completion<Local<'s>> {
    let arguments = Arguments::Locals(arguments);
    let activation = enter_function(agent, scope, function, this, arguments, None)?;
    let header = activation.base.saturating_sub(HEADER);
    let accumulator = agent.heap().local(scope, Value::UNDEFINED);
    let result = run(agent, activation, accumulator);
    agent.heap_mut().truncate_registers(header);
    returned(agent, result, accumulator)
}

/// Construct (Abschnitt 7.3.14), wenn die Engine einen Konstruktor
/// aufruft: [[Construct]] (Abschnitte 10.2.2 und 10.3.2) mit `new_target`
/// als neuer Lauf wie bei [`call_function`]. Ob `constructor` einer ist,
/// prüfte der Aufrufer. Das neue Objekt entsteht wie bei `new` vor dem
/// Rahmen mit OrdinaryCreateFromConstructor, im aktuellen Realm `current`
/// (Abschnitt 10.2.2, Schritt 3). Kehrt der Rahmen ohne Objekt zurück,
/// prüft der Lauf das Ergebnis wie bei `new`. Eine gebundene Funktion
/// (Abschnitt 10.4.1.2) führt zu ihrer Zielfunktion, ein Proxy ohne Falle
/// `construct` (Abschnitt 10.5.13) zu seinem Ziel; beides in einer
/// Schleife.
pub(crate) fn construct_function<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    current: RealmId,
    constructor: Local<'_>,
    arguments: &[Local<'_>],
    new_target: Local<'_>,
) -> Completion<Local<'s>> {
    let heap = agent.heap();
    let value = heap.get(constructor);
    if !is_bound_function(heap, value) && !is_proxy(heap, value) {
        return construct_unbound(agent, scope, current, constructor, arguments, new_target);
    }
    let callee = heap.local(scope, value);
    let mut new_target = heap.local(scope, heap.get(new_target));
    let mut arguments: Vec<Local<'s>> = arguments
        .iter()
        .map(|&argument| heap.local(scope, heap.get(argument)))
        .collect();
    loop {
        let heap = agent.heap();
        let value = heap.get(callee);
        if is_bound_function(heap, value) {
            let (target, bound_arguments, bound_new_target) =
                unwrap_construct(agent, scope, callee, &arguments, new_target);
            let heap = agent.heap();
            heap.set(callee, heap.get(target));
            arguments = bound_arguments;
            new_target = bound_new_target;
        } else if is_proxy(heap, value) {
            if let Step::Done(result) =
                proxy_construct(agent, scope, current, callee, &arguments, new_target)?
            {
                return Ok(result);
            }
        } else {
            return construct_unbound(agent, scope, current, callee, &arguments, new_target);
        }
    }
}

/// [`construct_function`] für einen Konstruktor, der weder gebunden noch
/// ein Proxy ist.
fn construct_unbound<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    current: RealmId,
    constructor: Local<'_>,
    arguments: &[Local<'_>],
    new_target: Local<'_>,
) -> Completion<Local<'s>> {
    agent.with_default_execution_budget(|agent| {
        agent.enter_interpreter()?;
        let result = if builtin_parts(agent.heap(), agent.heap().get(constructor)).is_some() {
            // `this` bleibt uninitialisiert.
            let this = agent.heap().local(scope, Value::UNDEFINED);
            call_builtin(agent, scope, constructor, this, arguments, Some(new_target))
        } else {
            construct_frame(agent, scope, current, constructor, arguments, new_target)
        };
        agent.leave_interpreter();
        result
    })
}

/// Ob eine Funktion im Befehl ihres Aufrufs läuft statt in einem eigenen
/// Rahmen: eingebaute und gebundene Funktionen und Proxys.
fn runs_in_instruction(heap: &Heap, value: Value<'_>) -> bool {
    builtin_parts(heap, value).is_some() || is_bound_function(heap, value) || is_proxy(heap, value)
}

/// [[Call]] einer eingebauten oder gebundenen Funktion oder eines Proxys im
/// Befehl des Aufrufs. Eine gebundene Funktion und ein Proxy führen zu
/// einem neuen Lauf wie bei `Function.prototype.call`.
fn call_in_instruction<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    callee: Local<'_>,
    this: Local<'_>,
    arguments: &[Local<'_>],
) -> Completion<Local<'s>> {
    let heap = agent.heap();
    if is_bound_function(heap, heap.get(callee)) || is_proxy(heap, heap.get(callee)) {
        call_function(agent, scope, callee, this, arguments)
    } else {
        call_builtin(agent, scope, callee, this, arguments, None)
    }
}

fn construct_frame<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    current: RealmId,
    constructor: Local<'_>,
    arguments: &[Local<'_>],
    new_target: Local<'_>,
) -> Completion<Local<'s>> {
    let this = if construction(agent, agent.heap().get(constructor)) == Construction::Derived {
        agent.heap().local(scope, Value::HOLE)
    } else {
        ordinary_create_from_constructor(
            agent,
            scope,
            new_target,
            Intrinsic::ObjectPrototype,
            current,
        )?
    };
    let arguments = Arguments::Locals(arguments);
    let mut activation =
        enter_function(agent, scope, constructor, this, arguments, Some(new_target))?;
    activation.construct = true;
    let header = activation.base.saturating_sub(HEADER);
    let accumulator = agent.heap().local(scope, Value::UNDEFINED);
    let result = run(agent, activation, accumulator);
    agent.heap_mut().truncate_registers(header);
    returned(agent, result, accumulator)
}

/// Setzt den angehaltenen Rahmen des Generators `generator` fort
/// (GeneratorResume und GeneratorResumeAbrupt, Abschnitte 27.8.3.3 und
/// 27.8.3.4, ab dem Wechsel des Laufs): ein neuer Lauf mit dem Rahmen aus
/// seiner Zelle und `value` im Akkumulator; der Befehl danach liest
/// `resumption`. Erst wenn der Rahmen steht, wird der Generator
/// ~executing~. Das Ergebnis sagt, ob der Rahmen wieder anhielt oder
/// zurückkehrte, mit dem Akkumulator.
pub(crate) fn resume_frame<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    generator: Local<'_>,
    resumption: Resumption,
    value: Local<'_>,
) -> Completion<(Ending, Local<'s>)> {
    agent.with_default_execution_budget(|agent| {
        agent.enter_interpreter()?;
        let result = resume_suspended(agent, scope, generator, resumption, value);
        agent.leave_interpreter();
        result
    })
}

fn resume_suspended<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    generator: Local<'_>,
    resumption: Resumption,
    value: Local<'_>,
) -> Completion<(Ending, Local<'s>)> {
    // Der Aufrufer prüfte, dass der Generator angehalten ist; dann hat er
    // alle Teile.
    let Some((function, frame, offset)) = suspended_parts(agent, scope, generator) else {
        return Err(agent.throw_error(ErrorKind::TypeError));
    };
    let started = |heap: &Heap| start_executing(heap, heap.get(generator), resumption);
    resume_saved(agent, scope, function, frame, offset, value, started)
}

/// Setzt den bei `await` angehaltenen Rahmen der async-Funktion oder des
/// Moduls mit `await` auf oberster Ebene mit dem Zustand `state` fort (RunSuspendedContext in Await, Abschnitt
/// 27.10.5.3, Schritte 3.a und 5.a): ein neuer Lauf mit dem Rahmen aus dem
/// Zustand und `value` im Akkumulator; [`Op::ResumeAsync`] wirft ihn bei
/// [`Resumption::Throw`]. Der Lauf endet, wenn der Rahmen wieder anhält
/// oder fertig ist.
pub(crate) fn resume_async(
    agent: &mut Agent,
    scope: &Scope,
    state: Local<'_>,
    resumption: Resumption,
    value: Local<'_>,
) -> Completion<()> {
    agent.with_default_execution_budget(|agent| {
        agent.enter_interpreter()?;
        let result = resume_awaiting(agent, scope, state, resumption, value);
        agent.leave_interpreter();
        result
    })
}

fn resume_awaiting(
    agent: &mut Agent,
    scope: &Scope,
    state: Local<'_>,
    resumption: Resumption,
    value: Local<'_>,
) -> Completion<()> {
    // Kann nicht fehlen: Von den beiden Funktionen eines `await` läuft nur
    // eine und nur einmal, und dann hält der Rahmen dort an.
    let Some((function, frame, offset)) =
        crate::async_function::suspended_parts(agent, scope, state)
    else {
        return Err(agent.throw_error(ErrorKind::TypeError));
    };
    let started = |heap: &Heap| start_running(heap, heap.get(state), resumption);
    // Der Zustand eines Moduls mit `await` auf oberster Ebene nennt statt
    // einer Funktion die Nummer des Moduls.
    let index = agent.heap().get(function).as_int32();
    match index.and_then(|index| usize::try_from(index).ok()) {
        Some(index) => {
            let Some(parts) = agent.module_code(ModuleId::from_index(index)) else {
                return Err(agent.throw_error(ErrorKind::TypeError));
            };
            resume_code(agent, scope, parts, frame, offset, value, started)?;
        }
        None => {
            resume_saved(agent, scope, function, frame, offset, value, started)?;
        }
    }
    Ok(())
}

/// Setzt den angehaltenen Rahmen des async-Generators `generator` fort
/// (AsyncGeneratorResume, Abschnitt 27.9.3.6, ab RunSuspendedContext, und
/// die Funktionen eines Await): ein neuer Lauf mit dem Rahmen aus seiner
/// Zelle und `value` im Akkumulator; der Befehl danach liest `resumption`.
/// Erst wenn der Rahmen steht, ist der Generator ~executing~. Das Ergebnis
/// sagt, ob der Rahmen wieder anhielt oder zurückkehrte, mit dem
/// Akkumulator.
pub(crate) fn resume_async_generator<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    generator: Local<'_>,
    resumption: Resumption,
    value: Local<'_>,
) -> Completion<(Ending, Local<'s>)> {
    agent.with_default_execution_budget(|agent| {
        agent.enter_interpreter()?;
        let result = resume_generator_body(agent, scope, generator, resumption, value);
        agent.leave_interpreter();
        result
    })
}

fn resume_generator_body<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    generator: Local<'_>,
    resumption: Resumption,
    value: Local<'_>,
) -> Completion<(Ending, Local<'s>)> {
    // Kann nicht fehlen: Fortgesetzt wird nur ein angehaltener Rahmen.
    let Some((function, frame, offset)) =
        crate::async_generator::suspended_parts(agent, scope, generator)
    else {
        return Err(agent.throw_error(ErrorKind::TypeError));
    };
    let started = |heap: &Heap| {
        crate::async_generator::start_running(heap, heap.get(generator), resumption);
    };
    resume_saved(agent, scope, function, frame, offset, value, started)
}

/// Legt den Rahmen aus der Zelle `frame` für das Funktionsobjekt
/// `function` wieder auf den Registerstapel und führt ihn ab dem Befehl bei
/// `offset` aus, mit `value` im Akkumulator. `started` erfährt, wenn der
/// Rahmen steht.
fn resume_saved<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    function: Local<'_>,
    frame: Local<'_>,
    offset: usize,
    value: Local<'_>,
    started: impl FnOnce(&Heap),
) -> Completion<(Ending, Local<'s>)> {
    let Some((shared, realm)) = function_parts(agent.heap(), agent.heap().get(function)) else {
        return Err(agent.throw_error(ErrorKind::TypeError));
    };
    let (code, _) = compiled(agent, scope, shared)?;
    resume_code(agent, scope, (code, realm), frame, offset, value, started)
}

/// Dasselbe für den Code `code` mit seinem Realm.
fn resume_code<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    (code, realm): (Rc<Code>, RealmId),
    frame: Local<'_>,
    offset: usize,
    value: Local<'_>,
    started: impl FnOnce(&Heap),
) -> Completion<(Ending, Local<'s>)> {
    let length = match agent.heap().get(frame).kind() {
        Kind::Internal(cell) => agent.heap().slot_count(cell),
        _ => 0,
    };
    // Kann nicht abweichen: [`Op::CreateGenerator`] oder [`Op::Await`]
    // legte die Zelle für diesen Code an.
    if HEADER.checked_add(code.register_count()) != Some(length) {
        return Err(agent.throw_error(ErrorKind::RangeError));
    }
    let Some(header) = agent.heap_mut().push_registers(length) else {
        return Err(agent.throw_error(ErrorKind::RangeError));
    };
    let heap = agent.heap();
    if let Kind::Internal(cell) = heap.get(frame).kind() {
        for index in 0..length {
            let saved = heap.slot(cell, index).unwrap_or(Value::UNDEFINED);
            heap.set_register(place(header, index), saved);
        }
    }
    started(heap);
    let accumulator = heap.local(scope, heap.get(value));
    let activation = Activation {
        source: Source::Shared(code),
        realm,
        base: place(header, HEADER),
        offset,
        construct: false,
    };
    let result = run(agent, activation, accumulator);
    agent.heap_mut().truncate_registers(header);
    result.map(|ending| (ending, accumulator))
}

/// Führt Befehle aus, bis `activation` zurückkehrt oder als Rahmen eines
/// Generators anhält. Der Rückgabewert oder das Ergebnis von `yield` steht
/// dann im Akkumulator. Hält ein Rahmen bei `await` an, kehrt er dabei
/// zurück. Die Register der Rahmen räumt bei einer abrupten Rückkehr der
/// Aufrufer ab. Läuft sonst nichts, ist der Realm von `activation` so
/// lange der des äußersten Rahmens ([`Agent::entry_realm`]).
fn run(
    agent: &mut Agent,
    activation: Activation<'_>,
    accumulator: Local<'_>,
) -> Completion<Ending> {
    let outermost = agent.enter_entry_realm(activation.realm);
    let result = run_frames(agent, activation, accumulator);
    if outermost {
        agent.leave_entry_realm();
    }
    result
}

/// Die Schleife von [`run`] über den Stapel der Rahmen.
fn run_frames(
    agent: &mut Agent,
    activation: Activation<'_>,
    accumulator: Local<'_>,
) -> Completion<Ending> {
    let mut stack = vec![activation];
    loop {
        let Some(top) = stack.last_mut() else {
            return Ok(Ending::Returned);
        };
        agent.spend_execution_steps(1)?;
        let code = top.source.code();
        let Some(instruction) = code.decode(top.offset) else {
            // Kann nicht vorkommen: Der Übersetzer schreibt nur gültige
            // Befehle und endet mit Return.
            return Err(agent.throw_error(ErrorKind::RangeError));
        };
        let frame = Frame {
            code,
            realm: top.realm,
            base: top.base,
            accumulator,
        };
        agent.replace_current_realm(Some(top.realm));
        let flow = match agent.scope(|agent, inner| frame.step(agent, inner, &instruction)) {
            Ok(flow) => flow,
            Err(Abrupt::Throw) => {
                catch(agent, &mut stack, accumulator, instruction.start)?;
                continue;
            }
            Err(abrupt) => return Err(abrupt),
        };
        // Nach einem Endaufruf aus dem Rahmen von [[Construct]] prüft dieses
        // noch das Ergebnis (Abschnitt 10.2.2, Schritte 10 bis 12); der Rahmen
        // bleibt darum.
        let flow = match flow {
            Flow::TailCall {
                callee,
                count,
                spread,
            } if top.construct => Flow::Call {
                callee,
                count,
                new_target: None,
                spread,
            },
            flow => flow,
        };
        match flow {
            Flow::Next => top.offset = instruction.end,
            Flow::Jump(target) => top.offset = target,
            Flow::Return => {
                let failure = if top.construct {
                    construct_result(agent.heap(), top, accumulator)
                } else {
                    None
                };
                let header = top.base.saturating_sub(HEADER);
                stack.pop();
                if stack.is_empty() {
                    return match failure {
                        Some(kind) => Err(agent.throw_error(kind)),
                        None => Ok(Ending::Returned),
                    };
                }
                agent.heap_mut().truncate_registers(header);
                // Der Fehler entsteht nach dem Abbau im Aufrufer, an dessen
                // Aufruf.
                if let Some(kind) = failure {
                    agent.throw_error(kind);
                    let offset = stack
                        .last()
                        .map_or(0, |caller| caller.offset.saturating_sub(1));
                    catch(agent, &mut stack, accumulator, offset)?;
                }
            }
            Flow::Yield => {
                // Kann nur im untersten Rahmen vorkommen: Der Rumpf eines
                // Generators läuft nur in einem Lauf aus [`resume_frame`]
                // oder [`resume_async_generator`].
                if stack.len() > 1 {
                    return Err(agent.throw_error(ErrorKind::RangeError));
                }
                return Ok(Ending::Suspended);
            }
            Flow::Call {
                callee,
                count,
                new_target,
                spread,
            } => {
                top.offset = instruction.end;
                let construct = new_target.is_some();
                let next = agent.scope(|agent, inner| {
                    let heap = agent.heap();
                    let function = heap.local(inner, heap.register(callee));
                    let this = heap.local(inner, heap.register(place(callee, 1)));
                    let first = place(callee, 2);
                    let new_target = new_target.map(|slot| heap.local(inner, heap.register(slot)));
                    if spread {
                        let array = heap.local(inner, heap.register(first));
                        let list = spread_list(agent, inner, array)?;
                        let arguments = Arguments::Locals(&list);
                        return enter_function(agent, inner, function, this, arguments, new_target);
                    }
                    let arguments = Arguments::Registers { first, count };
                    enter_function(agent, inner, function, this, arguments, new_target)
                });
                // Scheitert der Aufruf, etwa am Registerstapel, wirft der
                // Befehl des Aufrufers.
                match next {
                    Ok(mut next) => {
                        next.construct = construct;
                        stack.push(next);
                    }
                    Err(Abrupt::Throw) => catch(agent, &mut stack, accumulator, instruction.start)?,
                    Err(abrupt) => return Err(abrupt),
                }
            }
            Flow::TailCall {
                callee,
                count,
                spread,
            } => {
                // PrepareForTailCall (Abschnitt 15.10.3): Funktion, `this` und
                // Argumente kommen in Handles, dann geht der Rahmen, und der
                // neue entsteht an seiner Stelle.
                let header = top.base.saturating_sub(HEADER);
                let realm = top.realm;
                let next = agent.scope(|agent, inner| {
                    let heap = agent.heap();
                    let function = heap.local(inner, heap.register(callee));
                    let this = heap.local(inner, heap.register(place(callee, 1)));
                    let first = place(callee, 2);
                    let arguments: Completion<Vec<Local<'_>>> = if spread {
                        let array = heap.local(inner, heap.register(first));
                        spread_list(agent, inner, array)
                    } else {
                        Ok((0..count)
                            .map(|index| heap.local(inner, heap.register(place(first, index))))
                            .collect())
                    };
                    // Auch wenn das Lesen des Arrays scheitert, geht der Rahmen.
                    agent.heap_mut().truncate_registers(header);
                    let arguments = arguments?;
                    let arguments = Arguments::Locals(&arguments);
                    enter_function(agent, inner, function, this, arguments, None)
                });
                stack.pop();
                match next {
                    Ok(next) => stack.push(next),
                    // Scheitert der Aufruf, wirft ihn der Aufruf im Rahmen
                    // darunter; einen Handler hatte der abgebaute Rahmen an
                    // dieser Stelle nie. Der Fehler gehört trotzdem zum Realm
                    // des abgebauten Rahmens wie bei Call. Ohne Rahmen
                    // darunter geht die Ausnahme an den Aufrufer des Laufs.
                    Err(Abrupt::Throw) => {
                        agent.set_error_realm(realm);
                        let Some(caller) = stack.last() else {
                            return Err(Abrupt::Throw);
                        };
                        let offset = caller.offset.saturating_sub(1);
                        catch(agent, &mut stack, accumulator, offset)?;
                    }
                    Err(abrupt) => return Err(abrupt),
                }
            }
        }
    }
}

/// [[Construct]] (Abschnitt 10.2.2), Schritte 11 bis 15, nachdem der Rahmen
/// `top` mit dem Akkumulator zurückkehrte: Ein Objekt gilt. Sonst gilt bei
/// der Art ~base~ das neue Objekt aus Register 0. Bei ~derived~ ist ein
/// anderes Ergebnis als *undefined* ein TypeError, sonst gilt die Bindung
/// von `this` aus Register 0, solange sie fehlt, ein ReferenceError. Den
/// Fehler wirft der Aufrufer.
fn construct_result(
    heap: &Heap,
    top: &Activation<'_>,
    accumulator: Local<'_>,
) -> Option<ErrorKind> {
    let result = heap.get(accumulator);
    if matches!(result.kind(), Kind::Object(_)) {
        return None;
    }
    let derived = top.source.code().is_derived_constructor();
    if derived && !result.is_undefined() {
        return Some(ErrorKind::TypeError);
    }
    let this = heap.register(top.base);
    if derived && this.is_hole() {
        return Some(ErrorKind::ReferenceError);
    }
    heap.set(accumulator, this);
    None
}

/// Sucht für die Ausnahme, die der Befehl bei `offset` im obersten Rahmen
/// warf, den innersten Handler, erst in diesem Rahmen, dann in den
/// Aufrufern, und baut die Rahmen bis dahin ab. Der Handler bekommt die
/// Ausnahme im Akkumulator. Ohne Handler bleibt der unterste Rahmen
/// liegen und die Ausnahme geht an den Aufrufer des Laufs.
fn catch(
    agent: &mut Agent,
    stack: &mut Vec<Activation<'_>>,
    accumulator: Local<'_>,
    mut offset: usize,
) -> Completion<()> {
    if let Some(top) = stack.last() {
        agent.set_error_realm(top.realm);
    }
    loop {
        let Some(top) = stack.last_mut() else {
            return Err(Abrupt::Throw);
        };
        if let Some(handler) = top.source.code().handler(offset) {
            let realm = top.realm;
            agent.scope(|agent, scope| -> Completion<()> {
                let value = match handler.kind {
                    HandlerKind::Catch => agent.take_thrown_value(scope, realm)?,
                    HandlerKind::Finally => agent.take_thrown_for_rethrow(scope)?,
                };
                let heap = agent.heap();
                heap.set(accumulator, heap.get(value));
                Ok(())
            })?;
            top.offset = handler.target;
            return Ok(());
        }
        let header = top.base.saturating_sub(HEADER);
        if stack.len() <= 1 {
            return Err(Abrupt::Throw);
        }
        stack.pop();
        agent.heap_mut().truncate_registers(header);
        // Der Aufrufer steht schon hinter seinem Call; das Byte davor gehört
        // noch zum Aufruf.
        offset = stack
            .last()
            .map_or(0, |caller| caller.offset.saturating_sub(1));
    }
}

/// Die Argumente eines Aufrufs mit Ausbreitung aus dem Array, das der
/// Übersetzer für ihn anlegte. Es hat für jeden Index bis zur Länge eine
/// eigene Dateneigenschaft, und kein Code der Sprache sieht es; Get liest
/// also nur, was dort liegt.
fn spread_list<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    array: Local<'_>,
) -> Completion<Vec<Local<'s>>> {
    let length = length_key(agent, scope)?;
    let length = get(agent, scope, array, length)?;
    let length = agent.heap().get(length).as_number().unwrap_or(0.0);
    let mut list = Vec::new();
    let mut index: u32 = 0;
    while f64::from(index) < length {
        list.push(get(agent, scope, array, PropertyKey::Index(index))?);
        // Mehr Argumente als Indizes kann kein Array halten.
        index = index
            .checked_add(1)
            .ok_or_else(|| agent.throw_error(ErrorKind::RangeError))?;
    }
    Ok(list)
}

/// PrepareForOrdinaryCall, OrdinaryCallBindThis und die Argumente für
/// FunctionDeclarationInstantiation (Abschnitte 10.2.1.1, 10.2.1.2 und
/// 10.2.11): ein neuer Rahmen für das Funktionsobjekt `function` mit seinem
/// [[Environment]] als aktuellem Kontext. Die Argumente kommen in die
/// Register der Parameter, fehlende bleiben *undefined*, überzählige fallen
/// weg. Braucht der Code alle, etwa für `arguments`, bekommt er sie
/// außerdem als interne Zelle.
///
/// Liest der Code new.target, bekommt er `new_target` in dessen Register,
/// ohne bleibt es *undefined* wie für [[Call]]. Ohne `new_target` wirft ein
/// Klassenkonstruktor einen TypeError aus seinem Realm ([[Call]], Abschnitt
/// 10.2.1, Schritt 2), bevor er übersetzt wird.
fn enter_function(
    agent: &mut Agent,
    scope: &Scope,
    function: Local<'_>,
    this: Local<'_>,
    arguments: Arguments<'_, '_>,
    new_target: Option<Local<'_>>,
) -> Completion<Activation<'static>> {
    let Some((shared, realm)) = function_parts(agent.heap(), agent.heap().get(function)) else {
        return Err(agent.throw_error(ErrorKind::TypeError));
    };
    if new_target.is_none() && shared_construction(agent, shared).is_class() {
        let error = agent.throw_error(ErrorKind::TypeError);
        agent.set_error_realm(realm);
        return Err(error);
    }
    let (code, pool) = compiled(agent, scope, shared)?;
    // OrdinaryCallBindThis: Im nicht strikten Modus wird *undefined* und
    // *null* zu [[GlobalThisValue]] des Realms, ein primitiver Wert zu seinem Wrapper aus
    // dem Realm der Funktion. Pfeilfunktionen lesen das Register nie.
    let value = agent.heap().get(this);
    let this = if code.is_strict() {
        this
    } else if value.is_undefined() || value.is_null() {
        agent.global_this(scope, realm)
    } else {
        to_object(agent, scope, realm, this)?
    };
    let argument_count = match arguments {
        Arguments::Registers { count, .. } => count,
        Arguments::Locals(locals) => locals.len(),
    };
    // Die Zelle für alle Argumente entsteht vor dem Rahmen: Scheitert die
    // Anforderung, bleibt kein Rahmen liegen. Die Argumente liegen in
    // Registern oder Handles und überstehen sie.
    let cell = match code.arguments_register() {
        Some(_) => Some(agent.heap_mut().alloc_slots(scope, argument_count)?),
        None => None,
    };
    let count = HEADER.checked_add(code.register_count());
    let Some(header) = count.and_then(|count| agent.heap_mut().push_registers(count)) else {
        return Err(agent.throw_error(ErrorKind::RangeError));
    };
    let base = place(header, HEADER);
    let heap = agent.heap();
    heap.set_register(header, heap.get(pool));
    let environment = function_environment(heap, heap.get(function)).unwrap_or(Value::UNDEFINED);
    heap.set_register(place(header, HEADER - CONTEXT), environment);
    heap.set_register(base, heap.get(this));
    heap.set_register(place(base, 1), heap.get(function));
    let parameters = code.parameter_count();
    let first_parameter = place(base, 2);
    match arguments {
        Arguments::Registers { first, count } => {
            for index in 0..count.min(parameters) {
                let value = heap.register(place(first, index));
                heap.set_register(place(first_parameter, index), value);
            }
        }
        Arguments::Locals(locals) => {
            for (index, &local) in locals.iter().take(parameters).enumerate() {
                heap.set_register(place(first_parameter, index), heap.get(local));
            }
        }
    }
    if let (Some(register), Some(cell)) = (code.arguments_register(), cell)
        && let Kind::Internal(cell) = heap.get(cell).kind()
    {
        for index in 0..argument_count {
            let value = match arguments {
                Arguments::Registers { first, .. } => heap.register(place(first, index)),
                Arguments::Locals(locals) => locals
                    .get(index)
                    .map_or(Value::UNDEFINED, |&local| heap.get(local)),
            };
            heap.set_slot(cell, index, value);
        }
        heap.set_register(place(base, register), Value::internal(cell));
    }
    if let (Some(register), Some(new_target)) = (code.new_target_register(), new_target) {
        heap.set_register(place(base, register), heap.get(new_target));
    }
    Ok(Activation {
        source: Source::Shared(code),
        realm,
        base,
        offset: 0,
        construct: false,
    })
}

/// Bytecode und Konstanten der gemeinsamen Daten `shared`, beim ersten
/// Aufruf übersetzt. Was der Übersetzer nicht kann, endet mit
/// [`Abrupt::Unsupported`].
fn compiled<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    shared: usize,
) -> Completion<(Rc<Code>, Local<'s>)> {
    let Some(entry) = agent.functions.get(shared) else {
        return Err(agent.throw_error(ErrorKind::TypeError));
    };
    if let Some(compiled) = &entry.compiled {
        let heap = agent.heap();
        let pool = heap.local(scope, heap.get_persistent(&compiled.pool));
        return Ok((Rc::clone(&compiled.code), pool));
    }
    let unit = entry.unit.clone();
    let result = match &entry.origin {
        Origin::Function(template) => unit.compile(template),
        Origin::DefaultConstructor { derived, .. } => {
            compile_default_constructor(*derived).map(Rc::new)
        }
    };
    let code = match result {
        Ok(code) => code,
        // Code aus `eval` oder `Function` hat keine Lage im Script.
        Err(CompileError::Unsupported(_)) if unit.is_dynamic() => {
            return Err(Abrupt::Unsupported(0));
        }
        Err(CompileError::Unsupported(position)) => return Err(Abrupt::Unsupported(position)),
        Err(CompileError::TooLarge) => return Err(agent.throw_error(ErrorKind::RangeError)),
    };
    let pool = constant_pool(agent, scope, &code, Some(&unit))?;
    let handle = agent.heap_mut().persist(pool);
    if let Some(entry) = agent.functions.get_mut(shared) {
        entry.compiled = Some(Compiled {
            code: Rc::clone(&code),
            pool: handle,
        });
    }
    Ok((code, pool))
}

/// Legt die Konstanten im Heap an: Zahlen als Werte, BigInts und
/// Zeichenketten als neue Zellen, Namen als Atome und Funktionen und
/// Standardkonstruktoren als neue gemeinsame Daten mit ihrer Nummer als
/// Wert. Für sie braucht es den Syntaxbaum oder das übersetzte Script
/// `unit`, aus dem der Code stammt.
fn constant_pool<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    code: &Code,
    unit: Option<&Unit>,
) -> Completion<Local<'s>> {
    let pool = agent
        .heap_mut()
        .alloc_slots(scope, code.constants().len())?;
    for (index, constant) in code.constants().iter().enumerate() {
        agent.scope(|agent, inner| -> Completion<()> {
            let value = match constant {
                Constant::Number(number) => agent.heap().local(inner, Value::number(*number)),
                Constant::BigInt(value) => agent.heap_mut().alloc_bigint(inner, value)?,
                Constant::String(units) => agent.heap_mut().alloc_string(inner, units)?,
                Constant::Name(units) => agent.atom(inner, units)?,
                Constant::Function(template) => {
                    let Some(unit) = unit else {
                        return Err(agent.throw_error(ErrorKind::TypeError));
                    };
                    let shared = agent.add_shared_function(unit.clone(), template.clone())?;
                    agent.heap().local(inner, Value::int32(shared))
                }
                Constant::DefaultConstructor { derived, class } => {
                    let Some(unit) = unit else {
                        return Err(agent.throw_error(ErrorKind::TypeError));
                    };
                    let shared = agent.add_default_constructor(unit.clone(), *derived, *class)?;
                    agent.heap().local(inner, Value::int32(shared))
                }
                Constant::Dynamic(dynamic) => agent.atom(inner, &dynamic.name)?,
                Constant::EvalBinding(binding) => agent.atom(inner, &binding.name)?,
                // Die Befehle lesen sie aus dem Code. Den Platz eines
                // Templates füllt sein Objekt beim ersten Mal.
                Constant::EvalSite(_) | Constant::EvalInstantiation(_) | Constant::Template(_) => {
                    agent.heap().local(inner, Value::UNDEFINED)
                }
                // Code, der zu keinem Modul gehört, kann nur `import()`
                // enthalten, nicht `import.meta`.
                Constant::Module => {
                    let module = unit
                        .and_then(Unit::ast)
                        .and_then(|unit| agent.module_of_unit(unit));
                    let value = match module {
                        Some(module) => Value::int32(
                            i32::try_from(module.index()).map_err(|_| Abrupt::OutOfMemory)?,
                        ),
                        None => Value::UNDEFINED,
                    };
                    agent.heap().local(inner, value)
                }
            };
            let heap = agent.heap();
            if let Kind::Internal(cell) = heap.get(pool).kind() {
                heap.set_slot(cell, index, heap.get(value));
            }
            Ok(())
        })?;
    }
    Ok(pool)
}

fn binary_op(op: Op) -> Option<BinaryOp> {
    Some(match op {
        Op::Add => BinaryOp::Add,
        Op::Sub => BinaryOp::Subtract,
        Op::Mul => BinaryOp::Multiply,
        Op::Div => BinaryOp::Divide,
        Op::Mod => BinaryOp::Remainder,
        Op::Exp => BinaryOp::Exponentiate,
        Op::BitwiseAnd => BinaryOp::BitwiseAnd,
        Op::BitwiseOr => BinaryOp::BitwiseOr,
        Op::BitwiseXor => BinaryOp::BitwiseXor,
        Op::ShiftLeft => BinaryOp::LeftShift,
        Op::ShiftRight => BinaryOp::SignedRightShift,
        Op::ShiftRightLogical => BinaryOp::UnsignedRightShift,
        _ => return None,
    })
}

/// Die Zeichenkette `text` als Atom.
fn string<'s>(agent: &mut Agent, scope: &'s Scope, text: &str) -> Completion<Local<'s>> {
    let units: Vec<u16> = text.encode_utf16().collect();
    Ok(agent.atom(scope, &units)?)
}

/// Ein Schlüssel als Wert, wie ihn ToPropertyKey liefert. Array-Indizes
/// bleiben Zahlen; ToPropertyKey macht daraus wieder denselben Index.
fn key_value<'s>(agent: &Agent, scope: &'s Scope, key: PropertyKey<'_>) -> Local<'s> {
    let heap = agent.heap();
    match key {
        PropertyKey::Index(index) => heap.local(scope, Value::number(f64::from(index))),
        PropertyKey::String(local) | PropertyKey::Symbol(local) => {
            heap.local(scope, heap.get(local))
        }
    }
}

/// Der Schlüssel für den Namen `text`.
fn named_key<'s>(agent: &mut Agent, scope: &'s Scope, text: &str) -> Completion<PropertyKey<'s>> {
    let units: Vec<u16> = text.encode_utf16().collect();
    Ok(agent.key_from_units(scope, &units)?)
}

fn length_key<'s>(agent: &mut Agent, scope: &'s Scope) -> Completion<PropertyKey<'s>> {
    let units: Vec<u16> = "length".encode_utf16().collect();
    Ok(agent.key_from_units(scope, &units)?)
}

impl<'c> Frame<'c, '_> {
    /// Der Platz eines Registers im Registerstapel. Register stammen vom
    /// Übersetzer oder aus geprüftem gespeichertem Code und liegen im
    /// Rahmen; eines außerhalb liest *undefined* und schreibt nichts, statt
    /// einen anderen Rahmen zu treffen.
    fn slot(&self, operand: i64) -> usize {
        usize::try_from(operand)
            .ok()
            .filter(|&register| register < self.code.register_count())
            .and_then(|register| self.base.checked_add(register))
            .unwrap_or(usize::MAX)
    }

    /// Ob die `length` Register ab `first` ganz im Rahmen liegen. Ein Aufruf
    /// liest die Funktion, `this` und die Argumente über ihre Plätze im
    /// Registerstapel, nicht über [`Frame::slot`]; ragten sie hinaus, lägen
    /// sie im Rahmen des Aufgerufenen.
    fn spans(&self, first: i64, length: usize) -> bool {
        usize::try_from(first)
            .ok()
            .and_then(|first| first.checked_add(length))
            .is_some_and(|end| end <= self.code.register_count())
    }

    fn register<'s>(&self, agent: &Agent, scope: &'s Scope, operand: i64) -> Local<'s> {
        let heap = agent.heap();
        heap.local(scope, heap.register(self.slot(operand)))
    }

    /// Ob [[Done]] im Iterator Record ab dem Register gilt.
    fn iterator_done(&self, agent: &Agent, record: i64) -> bool {
        let done = agent.heap().register(self.slot(record.saturating_add(2)));
        matches!(done.kind(), Kind::Boolean(true))
    }

    fn set_register(&self, agent: &Agent, operand: i64, value: Local<'_>) {
        let heap = agent.heap();
        heap.set_register(self.slot(operand), heap.get(value));
    }

    fn set_accumulator(&self, agent: &Agent, value: Local<'_>) {
        let heap = agent.heap();
        heap.set(self.accumulator, heap.get(value));
    }

    fn set_accumulator_value(&self, agent: &Agent, value: Value<'static>) {
        agent.heap().set(self.accumulator, value);
    }

    /// `this` und die `count` Argumente eines Aufrufs der Funktion im
    /// Register `callee`, als Handles.
    fn call_operands<'s>(
        &self,
        agent: &Agent,
        scope: &'s Scope,
        callee: i64,
        count: usize,
    ) -> (Local<'s>, Vec<Local<'s>>) {
        let slot = self.slot(callee);
        let heap = agent.heap();
        let this = heap.local(scope, heap.register(place(slot, 1)));
        let first = place(slot, 2);
        let arguments = (0..count)
            .map(|index| heap.local(scope, heap.register(place(first, index))))
            .collect();
        (this, arguments)
    }

    /// Die Konstante als Wert, aus dem Kopf des Rahmens.
    fn constant<'s>(&self, agent: &Agent, scope: &'s Scope, operand: i64) -> Local<'s> {
        let heap = agent.heap();
        let pool = heap.register(self.base.checked_sub(POOL).unwrap_or(usize::MAX));
        let value = match (pool.kind(), usize::try_from(operand)) {
            (Kind::Internal(cell), Ok(index)) => heap.slot(cell, index),
            _ => None,
        };
        heap.local(scope, value.unwrap_or(Value::UNDEFINED))
    }

    /// GetTemplateObject (Abschnitt 13.2.8.4) für die Konstante `operand`:
    /// das Objekt aus ihrem Platz im Pool, beim ersten Mal ein neues, das
    /// dann dort bleibt (siehe [`crate::template`]).
    fn template_object<'s>(
        &self,
        agent: &mut Agent,
        scope: &'s Scope,
        operand: i64,
    ) -> Completion<Local<'s>> {
        let cached = self.constant(agent, scope, operand);
        if matches!(agent.heap().get(cached).kind(), Kind::Object(_)) {
            return Ok(cached);
        }
        let Some(Constant::Template(strings)) = self.code.constant(operand) else {
            return Err(agent.throw_error(ErrorKind::TypeError));
        };
        let template = create_template_object(agent, scope, self.realm, strings)?;
        // Erst jetzt den Pool lesen: Das Anlegen kann ihn verschieben.
        let heap = agent.heap();
        let pool = heap.register(self.base.checked_sub(POOL).unwrap_or(usize::MAX));
        if let (Kind::Internal(cell), Ok(index)) = (pool.kind(), usize::try_from(operand)) {
            heap.set_slot(cell, index, heap.get(template));
        }
        Ok(template)
    }

    /// Der Name in der Konstante `operand` und der Schlüssel dazu. Die
    /// Konstante ist schon ein Atom; nur Namen aus Literalen wie `{0: x}`
    /// können ein Array-Index sein.
    fn name<'t>(
        &self,
        agent: &Agent,
        scope: &'t Scope,
        operand: i64,
    ) -> (&'c [u16], PropertyKey<'t>) {
        let units = match self.code.constant(operand) {
            Some(Constant::Name(units)) => units.as_slice(),
            _ => &[],
        };
        let key = match array_index(units) {
            Some(index) => PropertyKey::Index(index),
            None => PropertyKey::String(self.constant(agent, scope, operand)),
        };
        (units, key)
    }

    /// Eine Kopie des Akkumulators, die ihn überdauert, wenn ein Befehl ihn
    /// überschreibt.
    fn accumulator_copy<'t>(&self, agent: &Agent, scope: &'t Scope) -> Local<'t> {
        let heap = agent.heap();
        heap.local(scope, heap.get(self.accumulator))
    }

    /// Die Befehle für Objekte und Eigenschaften.
    fn property(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        instruction: &Instruction,
    ) -> Completion<()> {
        let first = instruction.operand(0);
        let second = instruction.operand(1);
        let strict = self.code.is_strict_at(instruction.start);
        match instruction.op {
            Op::CreateObject | Op::CreateArray => {
                let object = if instruction.op == Op::CreateObject {
                    let prototype = agent.intrinsic(scope, self.realm, Intrinsic::ObjectPrototype);
                    ordinary_object_create(agent, scope, Some(prototype))?
                } else {
                    let prototype = agent.intrinsic(scope, self.realm, Intrinsic::ArrayPrototype);
                    array_create(agent, scope, 0, Some(prototype))?
                };
                self.set_accumulator(agent, object);
            }
            Op::CreateRegExp => {
                let pattern = self.constant(agent, scope, first);
                let flags = self.constant(agent, scope, second);
                let regexp = create_regexp(agent, scope, self.realm, pattern, flags)?;
                self.set_accumulator(agent, regexp);
            }
            Op::GetTemplateObject => {
                let template = self.template_object(agent, scope, first)?;
                self.set_accumulator(agent, template);
            }
            Op::DefineNamed | Op::DefineKeyed => {
                let object = self.register(agent, scope, first);
                let key = if instruction.op == Op::DefineNamed {
                    self.name(agent, scope, second).1
                } else {
                    let key = self.register(agent, scope, second);
                    to_property_key(agent, scope, key)?
                };
                create_data_property_or_throw(agent, scope, object, key, self.accumulator)?;
            }
            Op::SetPrototypeLiteral => {
                let object = self.register(agent, scope, first);
                let prototype = match agent.heap().get(self.accumulator).kind() {
                    Kind::Object(_) => Some(self.accumulator),
                    Kind::Null => None,
                    _ => return Ok(()),
                };
                // Das Objekt ist neu, gewöhnlich und erweiterbar; das gelingt
                // immer.
                set_prototype_of(agent, object, prototype)?;
            }
            Op::CopyDataProperties => {
                let object = self.register(agent, scope, first);
                copy_data_properties(agent, scope, object, self.accumulator, &[])?;
            }
            Op::CreateRestObject => {
                // Die Schlüssel stammen aus ToPropertyKey oder sind Namen;
                // noch einmal umgewandelt bleiben sie, was sie sind.
                let source = self.register(agent, scope, first);
                let last = first.checked_add(second).unwrap_or(first);
                let mut excluded = Vec::new();
                for register in first.saturating_add(1)..=last {
                    let key = self.register(agent, scope, register);
                    excluded.push(to_property_key(agent, scope, key)?);
                }
                let prototype = agent.intrinsic(scope, self.realm, Intrinsic::ObjectPrototype);
                let object = ordinary_object_create(agent, scope, Some(prototype))?;
                copy_data_properties(agent, scope, object, source, &excluded)?;
                self.set_accumulator(agent, object);
            }
            Op::DefineGetter | Op::DefineSetter | Op::DefineClassGetter | Op::DefineClassSetter => {
                // MethodDefinitionEvaluation (Abschnitt 15.4.5): Die
                // Beschreibung hat nur [[Get]] oder [[Set]], ein vorhandener
                // Accessor behält das andere. In Klassen sind sie nicht
                // aufzählbar.
                let object = self.register(agent, scope, first);
                let key = self.register(agent, scope, second);
                let key = to_property_key(agent, scope, key)?;
                let enumerable = matches!(instruction.op, Op::DefineGetter | Op::DefineSetter);
                let mut descriptor = PropertyDescriptor {
                    enumerable: Some(enumerable),
                    configurable: Some(true),
                    ..PropertyDescriptor::default()
                };
                if matches!(instruction.op, Op::DefineGetter | Op::DefineClassGetter) {
                    descriptor.get = Some(self.accumulator);
                } else {
                    descriptor.set = Some(self.accumulator);
                }
                define_property_or_throw(agent, scope, object, key, &descriptor)?;
            }
            Op::DefineMethod => {
                // DefineMethodProperty (Abschnitt 10.2.8) mit *false* für
                // [[Enumerable]].
                let object = self.register(agent, scope, first);
                let key = self.register(agent, scope, second);
                let key = to_property_key(agent, scope, key)?;
                let descriptor = PropertyDescriptor::data(self.accumulator, true, false, true);
                define_property_or_throw(agent, scope, object, key, &descriptor)?;
            }
            Op::ArrayPush | Op::ArrayHole => {
                // Im Literal ist die Länge stets der nächste Index
                // (ArrayAccumulation, Abschnitt 13.2.4.1): Elemente
                // verlängern das Array, Lücken setzen die Länge. Eine Folge
                // von Lücken setzt sie hier einmal je Lücke statt einmal am
                // Ende; bei einem neuen Array ist das nicht zu unterscheiden.
                let array = self.register(agent, scope, first);
                let length = length_key(agent, scope)?;
                let current = get(agent, scope, array, length)?;
                if instruction.op == Op::ArrayPush {
                    let key = to_property_key(agent, scope, current)?;
                    create_data_property_or_throw(agent, scope, array, key, self.accumulator)?;
                } else {
                    let next = agent.heap().get(current).as_number().unwrap_or(0.0) + 1.0;
                    let next = agent.heap().local(scope, Value::number(next));
                    set(agent, scope, array, length, next, true)?;
                }
            }
            Op::ToPropertyKey => {
                let key = to_property_key(agent, scope, self.accumulator)?;
                let value = key_value(agent, scope, key);
                self.set_accumulator(agent, value);
            }
            Op::LdaNamed | Op::LdaKeyed | Op::LdaKeyedRef => {
                let this = if instruction.op == Op::LdaNamed {
                    self.accumulator_copy(agent, scope)
                } else {
                    self.register(agent, scope, first)
                };
                let base = to_object_base(agent, scope, self.realm, this)?;
                let key = match instruction.op {
                    Op::LdaNamed => self.name(agent, scope, first).1,
                    Op::LdaKeyed => to_property_key(agent, scope, self.accumulator)?,
                    _ => {
                        let key = self.register(agent, scope, second);
                        let key = to_property_key(agent, scope, key)?;
                        let stored = key_value(agent, scope, key);
                        self.set_register(agent, second, stored);
                        key
                    }
                };
                let value = get_value(agent, scope, base, this, key)?;
                self.set_accumulator(agent, value);
            }
            Op::StaNamed | Op::StaKeyed => {
                let this = self.register(agent, scope, first);
                let base = to_object_base(agent, scope, self.realm, this)?;
                let key = if instruction.op == Op::StaNamed {
                    self.name(agent, scope, second).1
                } else {
                    let key = self.register(agent, scope, second);
                    to_property_key(agent, scope, key)?
                };
                put_value(agent, scope, base, this, key, self.accumulator, strict)?;
            }
            Op::DeleteNamed | Op::DeleteKeyed => {
                let this = if instruction.op == Op::DeleteNamed {
                    self.accumulator_copy(agent, scope)
                } else {
                    self.register(agent, scope, first)
                };
                let base = to_object_base(agent, scope, self.realm, this)?;
                let key = if instruction.op == Op::DeleteNamed {
                    self.name(agent, scope, first).1
                } else {
                    to_property_key(agent, scope, self.accumulator)?
                };
                let deleted = delete_property(agent, scope, base, this, key, strict)?;
                self.set_accumulator_value(agent, Value::boolean(deleted));
            }
            Op::TestIn => {
                // Abschnitt 13.10.1: erst die Art des Objekts, dann
                // ToPropertyKey.
                let left = self.register(agent, scope, first);
                let right = self.accumulator_copy(agent, scope);
                if !matches!(agent.heap().get(right).kind(), Kind::Object(_)) {
                    return Err(agent.throw_error(ErrorKind::TypeError));
                }
                let key = to_property_key(agent, scope, left)?;
                let found = has_property(agent, right, key)?;
                self.set_accumulator_value(agent, Value::boolean(found));
            }
            Op::TestInstanceOf => {
                let left = self.register(agent, scope, first);
                let right = self.accumulator_copy(agent, scope);
                let found = instanceof_operator(agent, scope, left, right)?;
                self.set_accumulator_value(agent, Value::boolean(found));
            }
            // Die übrigen Befehle führt `step` aus.
            _ => return Err(agent.throw_error(ErrorKind::RangeError)),
        }
        Ok(())
    }

    /// Der Platz des aktuellen Kontexts im Registerstapel.
    fn context_slot(&self) -> usize {
        self.base.checked_sub(CONTEXT).unwrap_or(usize::MAX)
    }

    /// Der Kontext `depth` Stufen außerhalb des aktuellen. Der Übersetzer
    /// zählt nie über die Kette hinaus.
    fn context<'h>(&self, heap: &'h Heap, depth: i64) -> Option<Ref<'h>> {
        let mut value = heap.register(self.context_slot());
        for _ in 0..depth {
            let Kind::Internal(cell) = value.kind() else {
                return None;
            };
            value = heap.slot(cell, 0)?;
        }
        match value.kind() {
            Kind::Internal(cell) => Some(cell),
            _ => None,
        }
    }

    /// Die Befehle für Kontexte.
    fn context_operation(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        instruction: &Instruction,
    ) -> Completion<()> {
        let first = instruction.operand(0);
        let second = instruction.operand(1);
        let current = self.context_slot();
        match instruction.op {
            Op::PushContext => {
                let length = usize::try_from(first).unwrap_or(0).saturating_add(1);
                let context = agent.heap_mut().alloc_slots(scope, length)?;
                let heap = agent.heap();
                if let Kind::Internal(cell) = heap.get(context).kind() {
                    heap.set_slot(cell, 0, heap.register(current));
                }
                heap.set_register(current, heap.get(context));
            }
            Op::CloneContext => {
                let heap = agent.heap();
                let old = heap.local(scope, heap.register(current));
                let length = match heap.get(old).kind() {
                    Kind::Internal(cell) => heap.slot_count(cell),
                    _ => 0,
                };
                let context = agent.heap_mut().alloc_slots(scope, length)?;
                let heap = agent.heap();
                if let (Kind::Internal(old), Kind::Internal(new)) =
                    (heap.get(old).kind(), heap.get(context).kind())
                {
                    for index in 0..length {
                        if let Some(value) = heap.slot(old, index) {
                            heap.set_slot(new, index, value);
                        }
                    }
                }
                heap.set_register(current, heap.get(context));
            }
            Op::PopContext => {
                let heap = agent.heap();
                let outer = self
                    .context(heap, 0)
                    .and_then(|cell| heap.slot(cell, 0))
                    .unwrap_or(Value::UNDEFINED);
                heap.set_register(current, outer);
            }
            Op::LdaContext => {
                let heap = agent.heap();
                let value = usize::try_from(second)
                    .ok()
                    .and_then(|slot| heap.slot(self.context(heap, first)?, slot))
                    .unwrap_or(Value::UNDEFINED);
                heap.set(self.accumulator, value);
            }
            Op::StaContext => {
                let heap = agent.heap();
                if let (Some(cell), Ok(slot)) = (self.context(heap, first), usize::try_from(second))
                {
                    heap.set_slot(cell, slot, heap.get(self.accumulator));
                }
            }
            Op::SaveContext => {
                let heap = agent.heap();
                heap.set_register(self.slot(first), heap.register(current));
            }
            Op::RestoreContext => {
                let heap = agent.heap();
                heap.set_register(current, heap.register(self.slot(first)));
            }
            // Die übrigen Befehle führt `step` aus.
            _ => return Err(agent.throw_error(ErrorKind::RangeError)),
        }
        Ok(())
    }

    /// Die Befehle für `arguments` und Rest-Parameter. Das Register hält
    /// alle Argumente als interne Zelle.
    fn arguments_operation(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        instruction: &Instruction,
    ) -> Completion<()> {
        let arguments = self.register(agent, scope, instruction.operand(0));
        let result = match instruction.op {
            Op::CreateArguments => {
                let prototype = agent.intrinsic(scope, self.realm, Intrinsic::ObjectPrototype);
                let thrower = agent.intrinsic(scope, self.realm, Intrinsic::ThrowTypeError);
                let object =
                    create_unmapped_arguments_object(agent, scope, prototype, thrower, arguments)?;
                let values = agent.intrinsic(scope, self.realm, Intrinsic::ArrayPrototypeValues);
                define_arguments_iterator(agent, scope, object, values)?;
                object
            }
            Op::CreateMappedArguments => {
                let prototype = agent.intrinsic(scope, self.realm, Intrinsic::ObjectPrototype);
                // Register 1 hält das Funktionsobjekt.
                let function = self.register(agent, scope, 1);
                let context = {
                    let heap = agent.heap();
                    heap.local(scope, heap.register(self.context_slot()))
                };
                let map = self.code.parameter_map();
                let object = create_mapped_arguments_object(
                    agent, scope, prototype, function, arguments, context, map,
                )?;
                let values = agent.intrinsic(scope, self.realm, Intrinsic::ArrayPrototypeValues);
                define_arguments_iterator(agent, scope, object, values)?;
                object
            }
            Op::CreateRestParameter => {
                // CreateArrayFromList (Abschnitt 7.3.17) für die Argumente
                // ab dem Index.
                let prototype = agent.intrinsic(scope, self.realm, Intrinsic::ArrayPrototype);
                let array = array_create(agent, scope, 0, Some(prototype))?;
                let start = usize::try_from(instruction.operand(1)).unwrap_or(0);
                let count = match agent.heap().get(arguments).kind() {
                    Kind::Internal(cell) => agent.heap().slot_count(cell),
                    _ => 0,
                };
                for (position, index) in (start..count).enumerate() {
                    agent.scope(|agent, inner| -> Completion<()> {
                        let heap = agent.heap();
                        let value = match heap.get(arguments).kind() {
                            Kind::Internal(cell) => heap.slot(cell, index),
                            _ => None,
                        };
                        let value = heap.local(inner, value.unwrap_or(Value::UNDEFINED));
                        // Höchstens so viele wie Register, ein gültiger Index.
                        let key = u32::try_from(position)
                            .map(PropertyKey::Index)
                            .map_err(|_| agent.throw_error(ErrorKind::RangeError))?;
                        create_data_property_or_throw(agent, inner, array, key, value)
                    })?;
                }
                array
            }
            // Die übrigen Befehle führt `step` aus.
            _ => return Err(agent.throw_error(ErrorKind::RangeError)),
        };
        self.set_accumulator(agent, result);
        Ok(())
    }

    /// Der Zustand aus seinem Register, im Code einer async-Funktion.
    fn async_state<'s>(&self, agent: &mut Agent, scope: &'s Scope) -> Completion<Local<'s>> {
        // Kann nicht fehlen: Nur der Code einer async-Funktion hat die
        // Befehle dafür.
        let Some(register) = self.code.async_state_register() else {
            return Err(agent.throw_error(ErrorKind::RangeError));
        };
        let heap = agent.heap();
        Ok(heap.local(scope, heap.register(place(self.base, register))))
    }

    /// Die Befehle für async-Funktionen.
    fn async_operation(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        instruction: &Instruction,
    ) -> Completion<Flow> {
        if self.code.is_async_generator() {
            return self.async_generator_operation(agent, scope, instruction);
        }
        if instruction.op == Op::BeginAsync {
            // Register 1 hält das Funktionsobjekt.
            let function = self.register(agent, scope, 1);
            let Some(register) = self.code.async_state_register() else {
                return Err(agent.throw_error(ErrorKind::RangeError));
            };
            let state = async_start(agent, scope, self.realm, function)?;
            let heap = agent.heap();
            heap.set_register(place(self.base, register), heap.get(state));
            return Ok(Flow::Next);
        }
        let state = self.async_state(agent, scope)?;
        match instruction.op {
            Op::Await => return self.await_operation(agent, scope, instruction, state),
            Op::ResumeAsync => {
                let heap = agent.heap();
                if take_throw(heap, heap.get(state)) {
                    return Err(agent.throw_value(self.accumulator));
                }
            }
            Op::ResolveAsync | Op::RejectAsync => {
                let value = self.accumulator_copy(agent, scope);
                let reject = instruction.op == Op::RejectAsync;
                let result = settle(agent, scope, state, value, reject)?;
                self.set_accumulator(agent, result);
            }
            // Die übrigen Befehle führt `step` aus.
            _ => return Err(agent.throw_error(ErrorKind::RangeError)),
        }
        Ok(Flow::Next)
    }

    /// `await` (Abschnitt 27.10.5.3): Await mit dem Akkumulator, dann hält
    /// der Rahmen an und kehrt wie bei `return` mit dem Promise der Funktion
    /// zum Aufrufer zurück (RunCallerContext).
    fn await_operation(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        instruction: &Instruction,
        state: Local<'_>,
    ) -> Completion<Flow> {
        let value = self.accumulator_copy(agent, scope);
        let header = self.base.checked_sub(HEADER);
        let length = HEADER.checked_add(self.code.register_count());
        // Kann nicht fehlen: Jeder Rahmen hat seinen Kopf.
        let (Some(header), Some(length)) = (header, length) else {
            return Err(agent.throw_error(ErrorKind::RangeError));
        };
        // Die Zelle entsteht vor PerformPromiseThen; danach scheitert
        // nichts mehr, und die beiden Funktionen finden den Rahmen.
        let frame = frame_cell(agent, scope, state, length)?;
        await_value(agent, scope, self.realm, state, value)?;
        let suspended = {
            let heap = agent.heap();
            if let Kind::Internal(cell) = heap.get(frame).kind() {
                for index in 0..length {
                    heap.set_slot(cell, index, heap.register(header.saturating_add(index)));
                }
            }
            suspend(heap, heap.get(state), instruction.end)
        };
        // Kann nicht scheitern: Der Übersetzer schreibt höchstens `i32::MAX`
        // Bytes.
        if suspended.is_none() {
            return Err(agent.throw_error(ErrorKind::RangeError));
        }
        let heap = agent.heap();
        let result = heap.local(scope, promise(heap, heap.get(state)));
        self.set_accumulator(agent, result);
        Ok(Flow::Return)
    }

    /// Die Befehle für `await`, `yield` und `yield*` im Code eines
    /// async-Generators. `await` hält den Rahmen im Generator an, und der
    /// Lauf endet wie bei `yield`; der Generator bleibt ~executing~.
    fn async_generator_operation(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        instruction: &Instruction,
    ) -> Completion<Flow> {
        let generator = self.generator(agent, scope)?;
        // Kann nicht fehlen: Jeder Rahmen hat seinen Kopf.
        let Some(header) = self.base.checked_sub(HEADER) else {
            return Err(agent.throw_error(ErrorKind::RangeError));
        };
        match instruction.op {
            Op::Await => {
                let value = self.accumulator_copy(agent, scope);
                crate::async_generator::await_value(
                    agent, scope, self.realm, generator, value, false,
                )?;
                let heap = agent.heap();
                // Kann nicht scheitern: Der Generator hat seine Zelle, und
                // der Übersetzer schreibt höchstens `i32::MAX` Bytes.
                if suspend_frame(heap, heap.get(generator), header, instruction.end).is_none() {
                    return Err(agent.throw_error(ErrorKind::RangeError));
                }
                return Ok(Flow::Yield);
            }
            Op::ResumeAsync => {
                let heap = agent.heap();
                let resumption = crate::async_generator::take_resumption(heap, heap.get(generator));
                if resumption == Resumption::Throw {
                    return Err(agent.throw_value(self.accumulator));
                }
            }
            Op::AsyncYield => {
                let value = self.accumulator_copy(agent, scope);
                let next = async_generator_yield(
                    agent,
                    scope,
                    self.realm,
                    generator,
                    value,
                    header,
                    instruction.end,
                )?;
                let Some(next) = next else {
                    return Ok(Flow::Yield);
                };
                self.set_accumulator(agent, next);
            }
            Op::AsyncYieldStar => return self.async_delegate(agent, scope, instruction, generator),
            Op::AsyncYieldStarResult => {
                return self.async_delegate_result(agent, scope, instruction, generator);
            }
            // Die übrigen Befehle führt `step` aus.
            _ => return Err(agent.throw_error(ErrorKind::RangeError)),
        }
        Ok(Flow::Next)
    }

    /// Ein Durchlauf von `yield*` in einem async-Generator (Abschnitt
    /// 15.5.5, Schritt 8) bis zum Await, mit dem Iterator Record ab dem
    /// Operanden und dem übergebenen Wert im Akkumulator. Was es an den
    /// Iterator gab, kommt in das Register hinter dem Record.
    fn async_delegate(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        instruction: &Instruction,
        generator: Local<'_>,
    ) -> Completion<Flow> {
        let record = instruction.operand(0);
        let resumption = {
            let heap = agent.heap();
            crate::async_generator::take_resumption(heap, heap.get(generator))
        };
        let iterator = self.register(agent, scope, record);
        let received = self.accumulator_copy(agent, scope);
        let (delegation, result) = match resumption {
            Resumption::Next => {
                let next = self.register(agent, scope, record.saturating_add(1));
                let result = call(agent, scope, next, iterator, &[received])?;
                (Delegation::Step, result)
            }
            Resumption::Throw => {
                let key = named_key(agent, scope, "throw")?;
                if let Some(method) = get_method(agent, scope, iterator, key)? {
                    let result = call(agent, scope, method, iterator, &[received])?;
                    (Delegation::Step, result)
                } else {
                    // Schritt 8.b.iii: AsyncIteratorClose mit einem normalen
                    // Abschluss, dann ein TypeError. Ohne `return` kommt
                    // der TypeError gleich.
                    let key = named_key(agent, scope, "return")?;
                    let Some(method) = get_method(agent, scope, iterator, key)? else {
                        return Err(agent.throw_error(ErrorKind::TypeError));
                    };
                    let result = call(agent, scope, method, iterator, &[])?;
                    (Delegation::Close, result)
                }
            }
            Resumption::Return => {
                let key = named_key(agent, scope, "return")?;
                match get_method(agent, scope, iterator, key)? {
                    Some(method) => {
                        let result = call(agent, scope, method, iterator, &[received])?;
                        (Delegation::Return, result)
                    }
                    // Schritt 8.c.iii: Gewartet wird auf den übergebenen
                    // Wert.
                    None => (Delegation::Returned, received),
                }
            }
        };
        let code = agent.heap().local(scope, Value::int32(delegation.code()));
        self.set_register(agent, record.saturating_add(2), code);
        self.set_accumulator(agent, result);
        Ok(Flow::Next)
    }

    /// Nach dem Await eines Durchlaufs von `yield*`: das Ergebnis im
    /// Akkumulator prüfen, je nachdem, was der Durchlauf an den Iterator
    /// gab (Schritte 8.a.iii bis 8.a.vi, 8.b.ii, 8.b.iii und 8.c).
    fn async_delegate_result(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        instruction: &Instruction,
        generator: Local<'_>,
    ) -> Completion<Flow> {
        let record = instruction.operand(1);
        let code = self.register(agent, scope, record.saturating_add(2));
        let delegation = Delegation::from_code(agent.heap().get(code).as_int32());
        if delegation == Delegation::Returned {
            // Schritt 8.c.iii.3: `return` mit dem Wert, auf den gewartet
            // wurde.
            let heap = agent.heap();
            crate::async_generator::set_resumption(heap, heap.get(generator), Resumption::Return);
            return Ok(jump(instruction));
        }
        let result = self.accumulator_copy(agent, scope);
        // Nach dem Schließen ohne `throw` bleibt nur der TypeError
        // (AsyncIteratorClose, Schritt 7, dann Schritt 8.b.iii.6).
        if delegation == Delegation::Close
            || !matches!(agent.heap().get(result).kind(), Kind::Object(_))
        {
            return Err(agent.throw_error(ErrorKind::TypeError));
        }
        let done = iterator_complete(agent, scope, result)?;
        let value = iterator_value(agent, scope, result)?;
        self.set_accumulator(agent, value);
        if !done {
            return Ok(Flow::Next);
        }
        if delegation == Delegation::Return {
            let heap = agent.heap();
            crate::async_generator::set_resumption(heap, heap.get(generator), Resumption::Return);
        }
        Ok(jump(instruction))
    }

    /// Der Generator aus seinem Register, im Code einer Generatorfunktion.
    fn generator<'s>(&self, agent: &mut Agent, scope: &'s Scope) -> Completion<Local<'s>> {
        // Kann nicht fehlen: Nur der Code einer Generatorfunktion hat die
        // Befehle dafür.
        let Some(register) = self.code.generator_register() else {
            return Err(agent.throw_error(ErrorKind::RangeError));
        };
        let heap = agent.heap();
        Ok(heap.local(scope, heap.register(place(self.base, register))))
    }

    /// Ein Durchlauf der Schleife von `yield*` (Abschnitt 15.5.5, Schritt 8)
    /// mit dem Iterator Record ab dem zweiten Operanden und dem übergebenen
    /// Wert im Akkumulator. Eine Ausnahme des Iterators geht weiter, ohne
    /// ihn zu schließen.
    fn delegate(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        instruction: &Instruction,
    ) -> Completion<Flow> {
        let record = instruction.operand(1);
        let generator = self.generator(agent, scope)?;
        let resumption = {
            let heap = agent.heap();
            take_resumption(heap, heap.get(generator))
        };
        let iterator = self.register(agent, scope, record);
        let received = self.accumulator_copy(agent, scope);
        let method = match resumption {
            Resumption::Next => self.register(agent, scope, record.saturating_add(1)),
            Resumption::Throw | Resumption::Return => {
                let name = if resumption == Resumption::Throw {
                    "throw"
                } else {
                    "return"
                };
                let key = named_key(agent, scope, name)?;
                match get_method(agent, scope, iterator, key)? {
                    Some(method) => method,
                    None if resumption == Resumption::Return => {
                        // Schritt 8.c.iii: `return` mit dem übergebenen Wert.
                        let heap = agent.heap();
                        set_resumption(heap, heap.get(generator), Resumption::Return);
                        return Ok(jump(instruction));
                    }
                    None => {
                        // Schritt 8.b.iii: Ohne `throw` wird der Iterator
                        // geschlossen, dann folgt ein TypeError.
                        iterator_close(agent, scope, iterator)?;
                        return Err(agent.throw_error(ErrorKind::TypeError));
                    }
                }
            }
        };
        let result = call(agent, scope, method, iterator, &[received])?;
        if !matches!(agent.heap().get(result).kind(), Kind::Object(_)) {
            return Err(agent.throw_error(ErrorKind::TypeError));
        }
        // IteratorComplete und IteratorValue (Abschnitte 7.4.7 und 7.4.8).
        let key = named_key(agent, scope, "done")?;
        let done = get(agent, scope, result, key)?;
        if !to_boolean(agent.heap(), agent.heap().get(done)) {
            self.set_accumulator(agent, result);
            return Ok(Flow::Next);
        }
        let key = named_key(agent, scope, "value")?;
        let value = get(agent, scope, result, key)?;
        self.set_accumulator(agent, value);
        if resumption == Resumption::Return {
            let heap = agent.heap();
            set_resumption(heap, heap.get(generator), Resumption::Return);
        }
        Ok(jump(instruction))
    }

    /// Die Befehle für Klassen und [[HomeObject]].
    fn class_operation(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        instruction: &Instruction,
    ) -> Completion<()> {
        let first = instruction.operand(0);
        let second = instruction.operand(1);
        match instruction.op {
            Op::CreateClass => {
                // Die Konstante ist die Nummer der gemeinsamen Daten.
                let shared = self.constant(agent, scope, first);
                let shared = agent.heap().get(shared).as_int32().unwrap_or(-1);
                let superclass = self.register(agent, scope, second);
                let name = self.register(agent, scope, second.saturating_add(1));
                let name = to_property_key(agent, scope, name)?;
                let (prototype_parent, parent) =
                    class_parents(agent, scope, self.realm, superclass)?;
                let prototype = ordinary_object_create(agent, scope, prototype_parent)?;
                let environment = {
                    let heap = agent.heap();
                    heap.local(scope, heap.register(self.context_slot()))
                };
                let function = instantiate_class_constructor(
                    agent,
                    scope,
                    self.realm,
                    shared,
                    name,
                    environment,
                    parent,
                    prototype,
                )?;
                self.set_register(agent, second, prototype);
                self.set_accumulator(agent, function);
            }
            Op::SetHomeObject => {
                let home = self.register(agent, scope, first);
                let heap = agent.heap();
                make_method(heap, heap.get(self.accumulator), heap.get(home));
            }
            // Die übrigen Befehle führt `step` aus.
            _ => return Err(agent.throw_error(ErrorKind::RangeError)),
        }
        Ok(())
    }

    /// Die Befehle für private Namen, private Elemente und Felder
    /// (Abschnitte 7.3.26 bis 7.3.33 und 13.10.1). Ein Wert, der kein
    /// Objekt ist, hat keine privaten Elemente; ToObject in GetValue und
    /// PutValue fiele für ihn darum stets auf einen TypeError.
    fn private_operation(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        instruction: &Instruction,
    ) -> Completion<()> {
        let first = instruction.operand(0);
        let second = instruction.operand(1);
        match instruction.op {
            Op::CreatePrivateName => {
                let description = self.constant(agent, scope, first);
                let name = agent.new_private_name(scope, description)?;
                self.set_accumulator(agent, name);
            }
            Op::LdaPrivate => {
                let object = self.accumulator_copy(agent, scope);
                let name = self.register(agent, scope, first);
                let value = private_get(agent, scope, object, name)?;
                self.set_accumulator(agent, value);
            }
            Op::StaPrivate => {
                let object = self.register(agent, scope, first);
                let name = self.register(agent, scope, second);
                let value = self.accumulator_copy(agent, scope);
                private_set(agent, scope, object, name, value)?;
            }
            Op::TestPrivateIn => {
                let object = self.accumulator_copy(agent, scope);
                if !matches!(agent.heap().get(object).kind(), Kind::Object(_)) {
                    return Err(agent.throw_error(ErrorKind::TypeError));
                }
                let name = self.register(agent, scope, first);
                let found = private_element_find(agent.heap(), scope, object, name).is_some();
                self.set_accumulator_value(agent, Value::boolean(found));
            }
            Op::CreatePrivateMethods => {
                let function = self.register(agent, scope, first);
                let methods = create_private_methods(agent, scope, function)?;
                self.set_accumulator(agent, methods);
            }
            Op::DefinePrivateMethod => {
                let object = self.register(agent, scope, first);
                let name = self.register(agent, scope, second);
                let method = PrivateElement::Method(self.accumulator_copy(agent, scope));
                private_method_or_accessor_add(agent, scope, object, name, method)?;
            }
            Op::DefinePrivateGetter | Op::DefinePrivateSetter => {
                // Getter und Setter desselben Namens werden ein Accessor
                // (ClassDefinitionEvaluation, Schritt 31.e.ii); doppelte
                // Namen lässt der Parser sonst nicht zu.
                let object = self.register(agent, scope, first);
                let name = self.register(agent, scope, second);
                let function = self.accumulator_copy(agent, scope);
                let undefined = agent.heap().local(scope, Value::UNDEFINED);
                let (getter, setter) = match private_element_find(agent.heap(), scope, object, name)
                {
                    Some(PrivateElement::Accessor { getter, setter }) => (getter, setter),
                    _ => (undefined, undefined),
                };
                let element = if instruction.op == Op::DefinePrivateGetter {
                    PrivateElement::Accessor {
                        getter: function,
                        setter,
                    }
                } else {
                    PrivateElement::Accessor {
                        getter,
                        setter: function,
                    }
                };
                private_element_write(agent, scope, object, name, element)?;
            }
            Op::AddField => {
                let function = self.register(agent, scope, first);
                let name = self.register(agent, scope, second);
                let initializer = self.accumulator_copy(agent, scope);
                add_field(agent, scope, function, name, initializer)?;
            }
            Op::InitializePrivateMethods => {
                let function = self.register(agent, scope, first);
                let object = self.register(agent, scope, second);
                let methods = {
                    let heap = agent.heap();
                    private_methods(heap, heap.get(function))
                        .map(|methods| heap.local(scope, methods))
                };
                if let Some(methods) = methods {
                    for (name, element) in private_elements(agent.heap(), scope, methods) {
                        private_method_or_accessor_add(agent, scope, object, name, element)?;
                    }
                }
            }
            Op::DefineField => {
                let object = self.register(agent, scope, first);
                let name = self.register(agent, scope, second);
                let value = self.accumulator_copy(agent, scope);
                if is_private_name(agent.heap(), agent.heap().get(name)) {
                    private_field_add(agent, scope, object, name, value)?;
                } else {
                    let key = to_property_key(agent, scope, name)?;
                    create_data_property_or_throw(agent, scope, object, key, value)?;
                }
            }
            // Die übrigen Befehle führt `step` aus.
            _ => return Err(agent.throw_error(ErrorKind::RangeError)),
        }
        Ok(())
    }

    /// Die Befehle für `super`. Das Funktionsobjekt für GetSuperBase und
    /// GetSuperConstructor stammt aus Register 1 oder dem Kontext einer
    /// Funktion; [[HomeObject]] hat es, wenn sein Code `super.x` liest.
    fn super_operation(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        instruction: &Instruction,
    ) -> Completion<()> {
        let first = instruction.operand(0);
        let second = instruction.operand(1);
        match instruction.op {
            Op::GetSuperBase => {
                let home = {
                    let heap = agent.heap();
                    home_object(heap, heap.get(self.accumulator))
                        .map(|home| heap.local(scope, home))
                };
                let base = match home {
                    Some(home) => get_prototype_of(agent, scope, home)?,
                    None => {
                        self.set_accumulator_value(agent, Value::UNDEFINED);
                        return Ok(());
                    }
                };
                match base {
                    Some(base) => self.set_accumulator(agent, base),
                    None => self.set_accumulator_value(agent, Value::NULL),
                }
            }
            Op::GetSuperConstructor => {
                let function = self.accumulator_copy(agent, scope);
                match get_prototype_of(agent, scope, function)? {
                    Some(parent) => self.set_accumulator(agent, parent),
                    None => self.set_accumulator_value(agent, Value::NULL),
                }
            }
            Op::LdaSuperNamed | Op::LdaSuperKeyed | Op::StaSuperNamed | Op::StaSuperKeyed => {
                // GetValue und PutValue (Abschnitte 6.2.5.5 und 6.2.5.6) für
                // eine Referenz mit `super`: ToObject der Basis, dann
                // ToPropertyKey, dann [[Get]] oder [[Set]] mit `this` als
                // Empfänger.
                let base = self.register(agent, scope, first);
                let this = self.register(agent, scope, first.saturating_add(1));
                let base = to_object_base(agent, scope, self.realm, base)?;
                let key = match instruction.op {
                    Op::LdaSuperNamed | Op::StaSuperNamed => self.name(agent, scope, second).1,
                    _ => {
                        let register = first.saturating_add(2);
                        let key = self.register(agent, scope, register);
                        let key = to_property_key(agent, scope, key)?;
                        let stored = key_value(agent, scope, key);
                        self.set_register(agent, register, stored);
                        key
                    }
                };
                if matches!(instruction.op, Op::LdaSuperNamed | Op::LdaSuperKeyed) {
                    let value = get_value(agent, scope, base, this, key)?;
                    self.set_accumulator(agent, value);
                } else {
                    let strict = self.code.is_strict_at(instruction.start);
                    put_value(agent, scope, base, this, key, self.accumulator, strict)?;
                }
            }
            // Die übrigen Befehle führt `step` aus.
            _ => return Err(agent.throw_error(ErrorKind::RangeError)),
        }
        Ok(())
    }

    /// `new` und `super()` (EvaluateNew, Abschnitt 13.3.5.1.1, und
    /// SuperCall, Abschnitt 13.3.7.1): IsConstructor erst nach den
    /// Argumenten, dann [[Construct]] mit new.target, bei `new` der
    /// Konstruktor selbst, bei `super()` der Wert im Register davor. Eine
    /// eingebaute Funktion legt ihr Objekt selbst an. Für eine Funktion
    /// entsteht es vor dem Rahmen mit OrdinaryCreateFromConstructor aus
    /// new.target; der Konstruktor einer abgeleiteten Klasse bekommt die
    /// Lücke (Abschnitt 10.2.2, Schritte 3 bis 5).
    fn construct(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        instruction: &Instruction,
    ) -> Completion<Flow> {
        let first = instruction.operand(0);
        let spread = matches!(instruction.op, Op::ConstructSpread | Op::SuperCallSpread);
        let count = if spread {
            0
        } else {
            usize::try_from(instruction.operand(1)).unwrap_or(0)
        };
        // Wie bei [`Frame::call`]: Der Konstruktor, der Platz für `this`,
        // dann die Argumente oder das Array mit ihnen.
        let length = if spread { 3 } else { count.saturating_add(2) };
        if !self.spans(first, length) {
            return Err(agent.throw_error(ErrorKind::RangeError));
        }
        let constructor = self.register(agent, scope, first);
        if !is_constructor(agent, agent.heap().get(constructor)) {
            return Err(agent.throw_error(ErrorKind::TypeError));
        }
        let target = if matches!(instruction.op, Op::SuperCall | Op::SuperCallSpread) {
            // Kann nicht fehlen: Der Übersetzer legt new.target davor.
            let Some(target) = first.checked_sub(1) else {
                return Err(agent.throw_error(ErrorKind::RangeError));
            };
            target
        } else {
            first
        };
        let new_target = self.register(agent, scope, target);
        if runs_in_instruction(agent.heap(), agent.heap().get(constructor)) {
            // [[Construct]] einer eingebauten Funktion (Abschnitt 10.3.2):
            // `this` bleibt uninitialisiert. Eine gebundene Funktion
            // (Abschnitt 10.4.1.2) führt zu ihrer Zielfunktion, ein Proxy
            // (Abschnitt 10.5.13) zu seiner Falle oder seinem Ziel.
            let arguments = if spread {
                let array = self.register(agent, scope, first.saturating_add(2));
                spread_list(agent, scope, array)?
            } else {
                self.call_operands(agent, scope, first, count).1
            };
            let heap = agent.heap();
            let result = if is_bound_function(heap, heap.get(constructor))
                || is_proxy(heap, heap.get(constructor))
            {
                construct_function(
                    agent,
                    scope,
                    self.realm,
                    constructor,
                    &arguments,
                    new_target,
                )?
            } else {
                let this = agent.heap().local(scope, Value::UNDEFINED);
                call_builtin(
                    agent,
                    scope,
                    constructor,
                    this,
                    &arguments,
                    Some(new_target),
                )?
            };
            self.set_accumulator(agent, result);
            return Ok(Flow::Next);
        }
        let this = if construction(agent, agent.heap().get(constructor)) == Construction::Derived {
            agent.heap().local(scope, Value::HOLE)
        } else {
            ordinary_create_from_constructor(
                agent,
                scope,
                new_target,
                Intrinsic::ObjectPrototype,
                self.realm,
            )?
        };
        let callee = self.slot(first);
        let heap = agent.heap();
        heap.set_register(place(callee, 1), heap.get(this));
        Ok(Flow::Call {
            callee,
            count,
            new_target: Some(self.slot(target)),
            spread,
        })
    }

    /// EvaluateCall (Abschnitt 13.3.6.2) mit der Funktion im Register
    /// `first`, `this` dahinter und `count` Argumenten, mit `spread`
    /// stattdessen einem Array mit ihnen: IsCallable erst nach den
    /// Argumenten, PrepareForTailCall mit `tail` danach.
    fn call(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        first: i64,
        count: usize,
        spread: bool,
        tail: bool,
    ) -> Completion<Flow> {
        // Die Funktion, `this`, dann die Argumente oder das Array mit ihnen.
        let length = if spread { 3 } else { count.saturating_add(2) };
        if !self.spans(first, length) {
            return Err(agent.throw_error(ErrorKind::RangeError));
        }
        let callee = self.register(agent, scope, first);
        if !is_callable(agent.heap(), agent.heap().get(callee)) {
            return Err(agent.throw_error(ErrorKind::TypeError));
        }
        if runs_in_instruction(agent.heap(), agent.heap().get(callee)) {
            // Eine eingebaute oder gebundene Funktion läuft im Befehl, auch
            // in Endposition; den Rahmen baut erst das folgende Return ab.
            let (this, arguments) = if spread {
                let this = self.register(agent, scope, first.saturating_add(1));
                let array = self.register(agent, scope, first.saturating_add(2));
                (this, spread_list(agent, scope, array)?)
            } else {
                self.call_operands(agent, scope, first, count)
            };
            let result = call_in_instruction(agent, scope, callee, this, &arguments)?;
            self.set_accumulator(agent, result);
            return Ok(Flow::Next);
        }
        let callee = self.slot(first);
        Ok(if tail {
            Flow::TailCall {
                callee,
                count,
                spread,
            }
        } else {
            Flow::Call {
                callee,
                count,
                new_target: None,
                spread,
            }
        })
    }

    /// Ein Aufruf, der ein direktes `eval` sein kann (Abschnitt 13.3.6.1,
    /// Schritt 6): Ist die Funktion %eval% des aktuellen Realms, führt ihn
    /// PerformEval mit dem ersten Argument im Befehl aus, sonst ist er ein
    /// gewöhnlicher Aufruf, nie in Endposition.
    fn call_eval(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        instruction: &Instruction,
    ) -> Completion<Flow> {
        let first = instruction.operand(0);
        let Some(Constant::EvalSite(site)) = self.code.constant(instruction.operand(1)) else {
            return Err(agent.throw_error(ErrorKind::RangeError));
        };
        let count = usize::try_from(site.arguments).unwrap_or(0);
        let length = if site.spread {
            3
        } else {
            count.saturating_add(2)
        };
        if !self.spans(first, length) {
            return Err(agent.throw_error(ErrorKind::RangeError));
        }
        let callee = self.register(agent, scope, first);
        let eval = agent.intrinsic(scope, self.realm, Intrinsic::Eval);
        let heap = agent.heap();
        if !same_value(heap, heap.get(callee), heap.get(eval)) {
            return self.call(agent, scope, first, count, site.spread, site.tail);
        }
        let argument = if site.spread {
            let array = self.register(agent, scope, first.saturating_add(2));
            spread_list(agent, scope, array)?.first().copied()
        } else {
            (count > 0).then(|| self.register(agent, scope, first.saturating_add(2)))
        };
        let Some(argument) = argument else {
            self.set_accumulator_value(agent, Value::UNDEFINED);
            return Ok(Flow::Next);
        };
        let context = {
            let heap = agent.heap();
            heap.local(scope, heap.register(self.context_slot()))
        };
        let direct = DirectEval { site, context };
        let result = perform_eval(agent, scope, self.realm, argument, Some(direct))?;
        self.set_accumulator(agent, result);
        Ok(Flow::Next)
    }

    /// Der Wert im Platz `slot` des Kontexts `depth` Stufen außerhalb des
    /// aktuellen.
    fn context_value<'s>(
        &self,
        agent: &Agent,
        scope: &'s Scope,
        depth: u32,
        slot: u32,
    ) -> Local<'s> {
        let heap = agent.heap();
        let value = usize::try_from(slot)
            .ok()
            .and_then(|slot| heap.slot(self.context(heap, i64::from(depth))?, slot))
            .unwrap_or(Value::UNDEFINED);
        heap.local(scope, value)
    }

    fn set_context_value(&self, agent: &Agent, depth: u32, slot: u32, value: Local<'_>) {
        let heap = agent.heap();
        if let (Some(cell), Ok(slot)) =
            (self.context(heap, i64::from(depth)), usize::try_from(slot))
        {
            heap.set_slot(cell, slot, heap.get(value));
        }
    }

    /// Die Konstante `operand` als Name, den der Übersetzer nicht auflösen
    /// konnte, und der Schlüssel dazu, das Atom.
    fn dynamic_name<'t>(
        &self,
        agent: &mut Agent,
        scope: &'t Scope,
        operand: i64,
    ) -> Completion<(&'c DynamicName, PropertyKey<'t>)> {
        match self.code.constant(operand) {
            Some(Constant::Dynamic(dynamic)) => Ok((
                dynamic,
                PropertyKey::String(self.constant(agent, scope, operand)),
            )),
            _ => Err(agent.throw_error(ErrorKind::RangeError)),
        }
    }

    /// Der Wert im Platz der Erweiterung `extension`. `walk` hält den
    /// Kontext, bis zu dem die Kette schon entlanggegangen ist, und seine
    /// Tiefe; der Übersetzer ordnet die Erweiterungen von innen nach außen,
    /// so geht die Kette jede Stufe nur einmal entlang.
    fn extension_value<'s>(
        &self,
        agent: &Agent,
        scope: &'s Scope,
        walk: &mut Option<(Local<'s>, u32)>,
        extension: &Extension,
    ) -> Local<'s> {
        let heap = agent.heap();
        let (mut context, mut at) = match *walk {
            Some((context, at)) => (heap.get(context), at),
            None => (heap.register(self.context_slot()), 0),
        };
        while at < extension.depth {
            context = match context.kind() {
                Kind::Internal(cell) => heap.slot(cell, 0).unwrap_or(Value::UNDEFINED),
                _ => Value::UNDEFINED,
            };
            at = at.saturating_add(1);
        }
        let value = match (context.kind(), usize::try_from(extension.slot)) {
            (Kind::Internal(cell), Ok(slot)) => heap.slot(cell, slot),
            _ => None,
        };
        *walk = Some((heap.local(scope, context), at));
        heap.local(scope, value.unwrap_or(Value::UNDEFINED))
    }

    /// ResolveBinding (Abschnitt 9.4.2) für einen Namen, der Erweiterungen
    /// überquert: das Objekt der innersten, die ihn hat, sonst bei der
    /// globalen Umgebung als Rückfall die Nummer der Referenz dort, beim
    /// Platz in einem Kontext *undefined*. Jede Erweiterung, die ein Objekt
    /// hält, kostet [`EXTENSION_STEPS`] Arbeitsschritte: Verschachtelte
    /// `with`-Anweisungen und Funktionen mit `eval` machen den Weg sonst
    /// ohne Grenze teurer als einen Schritt.
    fn resolve_dynamic<'s>(
        &self,
        agent: &mut Agent,
        scope: &'s Scope,
        dynamic: &DynamicName,
        key: PropertyKey<'_>,
    ) -> Completion<Local<'s>> {
        let mut walk = None;
        for extension in &dynamic.extensions {
            let value = self.extension_value(agent, scope, &mut walk, extension);
            if !matches!(agent.heap().get(value).kind(), Kind::Object(_)) {
                continue;
            }
            agent.spend_execution_steps(EXTENSION_STEPS)?;
            if !has_property(agent, value, key)? {
                continue;
            }
            // HasBinding eines Object Environment Record (Abschnitt
            // 9.1.1.2.1), Schritte 3 bis 6: Bei `with` nimmt ein Objekt in
            // @@unscopables den Namen aus, wenn sein Wert dort wahr ist.
            if extension.with {
                let symbol = agent.well_known_symbol(scope, WellKnownSymbol::Unscopables);
                let unscopables = get(agent, scope, value, PropertyKey::Symbol(symbol))?;
                if matches!(agent.heap().get(unscopables).kind(), Kind::Object(_)) {
                    let blocked = get(agent, scope, unscopables, key)?;
                    if to_boolean(agent.heap(), agent.heap().get(blocked)) {
                        continue;
                    }
                }
            }
            return Ok(value);
        }
        let value = match dynamic.fallback {
            Fallback::Global => {
                let reference = agent.resolve_global(scope, self.realm, &dynamic.name, key)?;
                Value::int32(reference.number())
            }
            Fallback::Context { .. } => Value::UNDEFINED,
        };
        Ok(agent.heap().local(scope, value))
    }

    /// Die Befehle für Namen, die der Übersetzer nicht auflösen konnte.
    fn dynamic_operation(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        instruction: &Instruction,
        strict: bool,
    ) -> Completion<()> {
        let first = instruction.operand(0);
        let second = instruction.operand(1);
        let (dynamic, key) = self.dynamic_name(agent, scope, first)?;
        let resolved = match instruction.op {
            Op::ResolveDynamic | Op::TypeofDynamic | Op::DeleteDynamic => {
                self.resolve_dynamic(agent, scope, dynamic, key)?
            }
            _ => self.register(agent, scope, second),
        };
        let target = match (agent.heap().get(resolved).kind(), dynamic.fallback) {
            (Kind::Object(_), _) => Resolution::Object(resolved),
            (_, Fallback::Global) => {
                let number = agent.heap().get(resolved).as_number().unwrap_or(0.0);
                Resolution::Global(GlobalReference::from_number(number))
            }
            (
                _,
                Fallback::Context {
                    depth,
                    slot,
                    kind,
                    lexical,
                },
            ) => Resolution::Context {
                depth,
                slot,
                kind,
                lexical,
            },
        };
        match instruction.op {
            Op::ResolveDynamic => self.set_register(agent, second, resolved),
            // Ein Objekt, das ein Platz einer `with`-Anweisung hält; die
            // Erweiterungen für `eval` sieht Code der Sprache nie.
            // Das Objekt kommt aus der innersten Erweiterung, die es hält;
            // bis dorthin hat ResolveDynamic den Weg schon bezahlt.
            Op::WithBaseObject => {
                let mut with = false;
                if let Resolution::Object(object) = target {
                    let bits = agent.heap().get(object).bits();
                    let mut walk = None;
                    for extension in &dynamic.extensions {
                        let value = self.extension_value(agent, scope, &mut walk, extension);
                        if agent.heap().get(value).bits() == bits {
                            with = extension.with;
                            break;
                        }
                    }
                }
                match target {
                    Resolution::Object(object) if with => self.set_accumulator(agent, object),
                    _ => self.set_accumulator_value(agent, Value::UNDEFINED),
                }
            }
            Op::LdaDynamic => {
                let value = self.get_binding_value(agent, scope, dynamic, key, target, strict)?;
                self.set_accumulator(agent, value);
            }
            Op::TypeofDynamic => {
                let unresolvable =
                    matches!(target, Resolution::Global(GlobalReference::Unresolvable));
                let text = if unresolvable {
                    "undefined"
                } else {
                    let value =
                        self.get_binding_value(agent, scope, dynamic, key, target, false)?;
                    type_of(agent.heap(), agent.heap().get(value))
                };
                let result = string(agent, scope, text)?;
                self.set_accumulator(agent, result);
            }
            Op::StaDynamic => match target {
                // SetMutableBinding eines Object Environment Record
                // (Abschnitt 9.1.1.2.5).
                Resolution::Object(object) => {
                    if !has_property(agent, object, key)? && strict {
                        return Err(agent.throw_error(ErrorKind::ReferenceError));
                    }
                    set(agent, scope, object, key, self.accumulator, strict)?;
                }
                Resolution::Global(reference) => agent.put_global(
                    scope,
                    self.realm,
                    reference,
                    &dynamic.name,
                    key,
                    self.accumulator,
                    strict,
                )?,
                Resolution::Context {
                    depth,
                    slot,
                    kind,
                    lexical,
                } => {
                    if kind == BindingKind::FunctionName {
                        if strict {
                            return Err(agent.throw_error(ErrorKind::TypeError));
                        }
                        return Ok(());
                    }
                    if kind == BindingKind::Import {
                        return Err(agent.throw_error(ErrorKind::TypeError));
                    }
                    let value = self.context_value(agent, scope, depth, slot);
                    if lexical && agent.heap().get(value).is_hole() {
                        return Err(agent.throw_error(ErrorKind::ReferenceError));
                    }
                    if kind == BindingKind::Const {
                        return Err(agent.throw_error(ErrorKind::TypeError));
                    }
                    self.set_context_value(agent, depth, slot, self.accumulator);
                }
            },
            Op::DeleteDynamic => {
                let deleted = match target {
                    Resolution::Object(object) => {
                        let base = to_object_base(agent, scope, self.realm, object)?;
                        delete_property(agent, scope, base, object, key, false)?
                    }
                    Resolution::Global(GlobalReference::Unresolvable) => true,
                    Resolution::Global(_) => {
                        agent.delete_global(scope, self.realm, &dynamic.name, key)?
                    }
                    Resolution::Context { .. } => false,
                };
                self.set_accumulator_value(agent, Value::boolean(deleted));
            }
            // Die übrigen Befehle führt `step` aus.
            _ => return Err(agent.throw_error(ErrorKind::RangeError)),
        }
        Ok(())
    }

    /// GetBindingValue (Abschnitte 9.1.1.1.6, 9.1.1.2.6 und 9.1.1.4.6) für
    /// einen aufgelösten Namen.
    fn get_binding_value<'s>(
        &self,
        agent: &mut Agent,
        scope: &'s Scope,
        dynamic: &DynamicName,
        key: PropertyKey<'_>,
        target: Resolution<'_>,
        strict: bool,
    ) -> Completion<Local<'s>> {
        match target {
            Resolution::Object(object) => {
                if !has_property(agent, object, key)? {
                    if strict {
                        return Err(agent.throw_error(ErrorKind::ReferenceError));
                    }
                    return Ok(agent.heap().local(scope, Value::UNDEFINED));
                }
                get(agent, scope, object, key)
            }
            Resolution::Global(reference) => {
                agent.get_global(scope, self.realm, reference, &dynamic.name, key, strict)
            }
            Resolution::Context {
                depth,
                slot,
                kind,
                lexical,
            } => {
                let value = self.context_value(agent, scope, depth, slot);
                if kind == BindingKind::Import {
                    let heap = agent.heap();
                    return match binding_value(heap, heap.get(value)) {
                        Some(value) => Ok(heap.local(scope, value)),
                        None => Err(agent.throw_error(ErrorKind::ReferenceError)),
                    };
                }
                if lexical && agent.heap().get(value).is_hole() {
                    return Err(agent.throw_error(ErrorKind::ReferenceError));
                }
                Ok(value)
            }
        }
    }

    /// Die Befehle aus EvalDeclarationInstantiation (Abschnitt 19.2.1.3)
    /// für Bindungen aus `var` und Funktionen außerhalb des Codes eines
    /// `eval`.
    fn eval_declaration(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        instruction: &Instruction,
    ) -> Completion<()> {
        let first = instruction.operand(0);
        let realm = self.realm;
        match (instruction.op, self.code.constant(first)) {
            (Op::EvalInstantiate, Some(Constant::EvalInstantiation(names))) => {
                // Schritte 3.a, 8 und 10 und Anhang B.3.2.3 für die
                // globale Umgebung.
                for name in names.functions.iter().chain(&names.vars) {
                    if agent.has_lexical_declaration(realm, name) {
                        return Err(agent.throw_error(ErrorKind::SyntaxError));
                    }
                }
                for name in names.functions.iter().rev() {
                    let key = agent.key_from_units(scope, name)?;
                    if !agent.can_declare_global_function(scope, realm, key)? {
                        return Err(agent.throw_error(ErrorKind::TypeError));
                    }
                }
                for name in &names.vars {
                    let key = agent.key_from_units(scope, name)?;
                    if !agent.can_declare_global_var(scope, realm, key)? {
                        return Err(agent.throw_error(ErrorKind::TypeError));
                    }
                }
                let mut declared: Vec<&[u16]> = names
                    .functions
                    .iter()
                    .chain(&names.vars)
                    .map(Vec::as_slice)
                    .collect();
                for (name, flag) in &names.hoisted {
                    if agent.has_lexical_declaration(realm, name) {
                        continue;
                    }
                    let key = agent.key_from_units(scope, name)?;
                    if !agent.can_declare_global_var(scope, realm, key)? {
                        continue;
                    }
                    if !declared.contains(&name.as_slice()) {
                        agent.create_global_var_binding(scope, realm, key, true)?;
                        declared.push(name);
                    }
                    agent
                        .heap()
                        .set_register(self.slot(i64::from(*flag)), Value::TRUE);
                }
            }
            (op @ (Op::DeclareFunction | Op::DeclareVar), Some(Constant::EvalBinding(binding))) => {
                let key = PropertyKey::String(self.constant(agent, scope, first));
                let function = op == Op::DeclareFunction;
                let Some((depth, slot)) = binding.extension else {
                    if function {
                        agent.create_global_function_binding(
                            scope,
                            realm,
                            key,
                            self.accumulator,
                            true,
                        )?;
                    } else {
                        agent.create_global_var_binding(scope, realm, key, true)?;
                    }
                    return Ok(());
                };
                let mut extension = self.context_value(agent, scope, depth, slot);
                if !matches!(agent.heap().get(extension).kind(), Kind::Object(_)) {
                    extension = ordinary_object_create(agent, scope, None)?;
                    self.set_context_value(agent, depth, slot, extension);
                }
                if function {
                    create_data_property_or_throw(agent, scope, extension, key, self.accumulator)?;
                } else if !has_own_property(agent, scope, extension, key)? {
                    let undefined = agent.heap().local(scope, Value::UNDEFINED);
                    create_data_property_or_throw(agent, scope, extension, key, undefined)?;
                }
            }
            _ => return Err(agent.throw_error(ErrorKind::RangeError)),
        }
        Ok(())
    }

    fn global_reference(&self, agent: &Agent, operand: i64) -> GlobalReference {
        let value = agent.heap().register(self.slot(operand));
        GlobalReference::from_number(value.as_number().unwrap_or(0.0))
    }

    fn step(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        instruction: &Instruction,
    ) -> Completion<Flow> {
        let first = instruction.operand(0);
        let second = instruction.operand(1);
        let strict = self.code.is_strict_at(instruction.start);
        match instruction.op {
            Op::LdaUndefined => self.set_accumulator_value(agent, Value::UNDEFINED),
            Op::LdaNull => self.set_accumulator_value(agent, Value::NULL),
            Op::LdaTrue => self.set_accumulator_value(agent, Value::TRUE),
            Op::LdaFalse => self.set_accumulator_value(agent, Value::FALSE),
            Op::LdaHole => self.set_accumulator_value(agent, Value::HOLE),
            Op::LdaSmi => {
                let small = i32::try_from(first).unwrap_or(0);
                self.set_accumulator_value(agent, Value::int32(small));
            }
            Op::LdaConstant => {
                let value = self.constant(agent, scope, first);
                self.set_accumulator(agent, value);
            }
            Op::Ldar => {
                let value = self.register(agent, scope, first);
                self.set_accumulator(agent, value);
            }
            Op::Star => self.set_register(agent, first, self.accumulator),
            Op::Mov => {
                let value = self.register(agent, scope, first);
                self.set_register(agent, second, value);
            }
            Op::CheckHole => {
                if agent.heap().register(self.slot(first)).is_hole() {
                    return Err(agent.throw_error(ErrorKind::ReferenceError));
                }
            }
            Op::ThrowConstAssignment => return Err(agent.throw_error(ErrorKind::TypeError)),
            Op::ThrowIfHole => {
                if agent.heap().get(self.accumulator).is_hole() {
                    return Err(agent.throw_error(ErrorKind::ReferenceError));
                }
            }
            Op::ThrowIfNotHole => {
                if !agent.heap().get(self.accumulator).is_hole() {
                    return Err(agent.throw_error(ErrorKind::ReferenceError));
                }
            }
            Op::ThrowReferenceError => return Err(agent.throw_error(ErrorKind::ReferenceError)),
            Op::PushContext
            | Op::PopContext
            | Op::CloneContext
            | Op::LdaContext
            | Op::StaContext
            | Op::SaveContext
            | Op::RestoreContext => self.context_operation(agent, scope, instruction)?,
            Op::ResolveGlobal => {
                let (name, key) = self.name(agent, scope, first);
                let reference = agent.resolve_global(scope, self.realm, name, key)?;
                let number = agent.heap().local(scope, Value::int32(reference.number()));
                self.set_register(agent, second, number);
            }
            Op::LdaGlobal | Op::LdaGlobalRef => {
                let (name, key) = self.name(agent, scope, first);
                let reference = if instruction.op == Op::LdaGlobal {
                    agent.resolve_global(scope, self.realm, name, key)?
                } else {
                    self.global_reference(agent, second)
                };
                let value = agent.get_global(scope, self.realm, reference, name, key, strict)?;
                self.set_accumulator(agent, value);
            }
            Op::StaGlobal => {
                let (name, key) = self.name(agent, scope, first);
                let reference = self.global_reference(agent, second);
                agent.put_global(
                    scope,
                    self.realm,
                    reference,
                    name,
                    key,
                    self.accumulator,
                    strict,
                )?;
            }
            Op::InitGlobal => {
                let (name, _) = self.name(agent, scope, first);
                agent.initialize_lexical_binding(self.realm, name, self.accumulator);
            }
            Op::TypeofGlobal => {
                let (name, key) = self.name(agent, scope, first);
                let reference = agent.resolve_global(scope, self.realm, name, key)?;
                let text = if reference == GlobalReference::Unresolvable {
                    "undefined"
                } else {
                    let value =
                        agent.get_global(scope, self.realm, reference, name, key, strict)?;
                    type_of(agent.heap(), agent.heap().get(value))
                };
                let result = string(agent, scope, text)?;
                self.set_accumulator(agent, result);
            }
            Op::DeleteGlobal => {
                let (name, key) = self.name(agent, scope, first);
                let reference = agent.resolve_global(scope, self.realm, name, key)?;
                let deleted = reference == GlobalReference::Unresolvable
                    || agent.delete_global(scope, self.realm, name, key)?;
                self.set_accumulator_value(agent, Value::boolean(deleted));
            }
            Op::ResolveDynamic
            | Op::LdaDynamic
            | Op::StaDynamic
            | Op::TypeofDynamic
            | Op::DeleteDynamic
            | Op::WithBaseObject => self.dynamic_operation(agent, scope, instruction, strict)?,
            Op::ToObject => {
                let object = to_object(agent, scope, self.realm, self.accumulator)?;
                self.set_accumulator(agent, object);
            }
            Op::EvalInstantiate | Op::DeclareFunction | Op::DeclareVar => {
                self.eval_declaration(agent, scope, instruction)?;
            }
            Op::CallEval => return self.call_eval(agent, scope, instruction),
            Op::LdaImport => {
                let heap = agent.heap();
                let value = binding_value(heap, heap.get(self.accumulator)).map(Value::bits);
                let Some(bits) = value else {
                    return Err(agent.throw_error(ErrorKind::ReferenceError));
                };
                self.set_accumulator_value(agent, Value::from_bits(bits));
            }
            Op::ImportMeta => {
                let module = self.constant(agent, scope, first);
                let index = agent.heap().get(module).as_int32();
                let Some(module) = index.and_then(|index| usize::try_from(index).ok()) else {
                    return Err(agent.throw_error(ErrorKind::TypeError));
                };
                let meta = agent.import_meta(scope, ModuleId::from_index(module))?;
                self.set_accumulator(agent, meta);
            }
            Op::ImportCall => {
                let module = self.constant(agent, scope, first);
                let index = agent.heap().get(module).as_int32();
                // GetActiveScriptOrModule, Schritte 1 und 2 von
                // EvaluateImportCall: Ohne Modul gilt der aktuelle Realm.
                let referrer = match index.and_then(|index| usize::try_from(index).ok()) {
                    Some(module) => Referrer::Module(ModuleId::from_index(module)),
                    None => Referrer::Realm(self.realm),
                };
                let specifier = self.register(agent, scope, second);
                let options = self.accumulator_copy(agent, scope);
                let promise =
                    evaluate_import_call(agent, scope, self.realm, referrer, specifier, options)?;
                self.set_accumulator(agent, promise);
            }
            Op::Add
            | Op::Sub
            | Op::Mul
            | Op::Div
            | Op::Mod
            | Op::Exp
            | Op::BitwiseAnd
            | Op::BitwiseOr
            | Op::BitwiseXor
            | Op::ShiftLeft
            | Op::ShiftRight
            | Op::ShiftRightLogical => {
                let left = self.register(agent, scope, first);
                let op = binary_op(instruction.op).unwrap_or(BinaryOp::Add);
                let result = apply_string_or_numeric_binary_operator(
                    agent,
                    scope,
                    left,
                    op,
                    self.accumulator,
                )?;
                self.set_accumulator(agent, result);
            }
            Op::TestEqual => {
                let left = self.register(agent, scope, first);
                let equal = is_loosely_equal(agent, scope, left, self.accumulator)?;
                self.set_accumulator_value(agent, Value::boolean(equal));
            }
            Op::TestEqualStrict => {
                let left = self.register(agent, scope, first);
                let heap = agent.heap();
                let equal = is_strictly_equal(heap, heap.get(left), heap.get(self.accumulator));
                self.set_accumulator_value(agent, Value::boolean(equal));
            }
            Op::TestLessThan
            | Op::TestGreaterThan
            | Op::TestLessThanOrEqual
            | Op::TestGreaterThanOrEqual => {
                // Abschnitt 13.10.1: `>` und `<=` vergleichen umgekehrt und
                // werten dabei weiter von links nach rechts aus; `<=` und
                // `>=` sind falsch, wenn der Vergleich *true* oder
                // *undefined* ergibt.
                let left = self.register(agent, scope, first);
                let right = self.accumulator;
                let result = match instruction.op {
                    Op::TestLessThan => {
                        is_less_than(agent, scope, left, right, true)? == Some(true)
                    }
                    Op::TestGreaterThan => {
                        is_less_than(agent, scope, right, left, false)? == Some(true)
                    }
                    Op::TestLessThanOrEqual => {
                        is_less_than(agent, scope, right, left, false)? == Some(false)
                    }
                    _ => is_less_than(agent, scope, left, right, true)? == Some(false),
                };
                self.set_accumulator_value(agent, Value::boolean(result));
            }
            Op::LogicalNot => {
                let heap = agent.heap();
                let value = !to_boolean(heap, heap.get(self.accumulator));
                self.set_accumulator_value(agent, Value::boolean(value));
            }
            Op::TypeOf => {
                let heap = agent.heap();
                let text = type_of(heap, heap.get(self.accumulator));
                let result = string(agent, scope, text)?;
                self.set_accumulator(agent, result);
            }
            Op::Negate | Op::BitwiseNot | Op::ToNumeric | Op::Inc | Op::Dec => {
                let op = match instruction.op {
                    Op::Negate => UnaryOp::Negate,
                    Op::BitwiseNot => UnaryOp::BitwiseNot,
                    Op::Inc => UnaryOp::Increment,
                    Op::Dec => UnaryOp::Decrement,
                    _ => UnaryOp::ToNumeric,
                };
                let result = apply_unary_operator(agent, scope, op, self.accumulator)?;
                self.set_accumulator(agent, result);
            }
            Op::ToNumber => {
                let result = to_number(agent, scope, self.accumulator)?;
                self.set_accumulator_value(agent, Value::number(result));
            }
            Op::ToString => {
                let result = to_string(agent, scope, self.accumulator)?;
                self.set_accumulator(agent, result);
            }
            Op::Jump | Op::JumpLoop => return Ok(jump(instruction)),
            Op::JumpIfTrue | Op::JumpIfFalse => {
                let heap = agent.heap();
                let value = to_boolean(heap, heap.get(self.accumulator));
                if value == (instruction.op == Op::JumpIfTrue) {
                    return Ok(jump(instruction));
                }
            }
            Op::JumpIfNullish | Op::JumpIfNotNullish => {
                let value = agent.heap().get(self.accumulator);
                let nullish = value.is_undefined() || value.is_null();
                if nullish == (instruction.op == Op::JumpIfNullish) {
                    return Ok(jump(instruction));
                }
            }
            Op::JumpIfNotUndefined => {
                if !agent.heap().get(self.accumulator).is_undefined() {
                    return Ok(jump(instruction));
                }
            }
            Op::CreateObject
            | Op::CreateArray
            | Op::CreateRegExp
            | Op::GetTemplateObject
            | Op::DefineNamed
            | Op::DefineKeyed
            | Op::SetPrototypeLiteral
            | Op::CopyDataProperties
            | Op::CreateRestObject
            | Op::DefineGetter
            | Op::DefineSetter
            | Op::DefineClassGetter
            | Op::DefineClassSetter
            | Op::DefineMethod
            | Op::ArrayPush
            | Op::ArrayHole
            | Op::ToPropertyKey
            | Op::LdaNamed
            | Op::LdaKeyed
            | Op::LdaKeyedRef
            | Op::StaNamed
            | Op::StaKeyed
            | Op::DeleteNamed
            | Op::DeleteKeyed
            | Op::TestIn
            | Op::TestInstanceOf => self.property(agent, scope, instruction)?,
            Op::CreateClass | Op::SetHomeObject => {
                self.class_operation(agent, scope, instruction)?
            }
            Op::CreatePrivateName
            | Op::CreatePrivateMethods
            | Op::DefinePrivateMethod
            | Op::DefinePrivateGetter
            | Op::DefinePrivateSetter
            | Op::AddField
            | Op::InitializePrivateMethods
            | Op::DefineField
            | Op::LdaPrivate
            | Op::StaPrivate
            | Op::TestPrivateIn => self.private_operation(agent, scope, instruction)?,
            Op::NextField => {
                // Der Konstruktor im zweiten Operanden, dahinter der Index.
                let function = self.register(agent, scope, second);
                let place = |offset: i64| second.saturating_add(offset);
                let index = agent.heap().register(self.slot(place(1)));
                let index = index
                    .as_int32()
                    .and_then(|index| usize::try_from(index).ok());
                let entry = index.and_then(|index| {
                    let heap = agent.heap();
                    let (name, initializer) = field_entry(heap, heap.get(function), index)?;
                    Some((heap.local(scope, name), heap.local(scope, initializer)))
                });
                let next = index
                    .and_then(|index| index.checked_add(1))
                    .and_then(|next| i32::try_from(next).ok());
                let (Some((name, initializer)), Some(next)) = (entry, next) else {
                    return Ok(jump(instruction));
                };
                self.set_register(agent, place(2), initializer);
                self.set_register(agent, place(4), name);
                self.set_accumulator(agent, initializer);
                agent
                    .heap()
                    .set_register(self.slot(place(1)), Value::int32(next));
            }
            Op::GetSuperBase
            | Op::GetSuperConstructor
            | Op::LdaSuperNamed
            | Op::LdaSuperKeyed
            | Op::StaSuperNamed
            | Op::StaSuperKeyed => self.super_operation(agent, scope, instruction)?,
            Op::CreateClosure | Op::CreateClosureKeyed => {
                let shared = self.constant(agent, scope, first);
                // Die Konstante ist die Nummer der gemeinsamen Daten.
                let shared = agent.heap().get(shared).as_int32().unwrap_or(-1);
                let name = if instruction.op == Op::CreateClosure {
                    self.name(agent, scope, second).1
                } else {
                    let key = self.register(agent, scope, second);
                    to_property_key(agent, scope, key)?
                };
                let environment = {
                    let heap = agent.heap();
                    heap.local(scope, heap.register(self.context_slot()))
                };
                let function =
                    instantiate_closure(agent, scope, self.realm, shared, name, environment)?;
                self.set_accumulator(agent, function);
            }
            Op::Call | Op::TailCall => {
                let count = usize::try_from(second).unwrap_or(0);
                let tail = instruction.op == Op::TailCall;
                return self.call(agent, scope, first, count, false, tail);
            }
            Op::CallSpread | Op::TailCallSpread => {
                let tail = instruction.op == Op::TailCallSpread;
                return self.call(agent, scope, first, 0, true, tail);
            }
            Op::Construct | Op::ConstructSpread | Op::SuperCall | Op::SuperCallSpread => {
                return self.construct(agent, scope, instruction);
            }
            Op::GetIterator => {
                let value = self.accumulator_copy(agent, scope);
                let (iterator, next) = get_iterator(agent, scope, self.realm, value)?;
                self.set_register(agent, first, iterator);
                self.set_register(agent, first.saturating_add(1), next);
                let heap = agent.heap();
                heap.set_register(self.slot(first.saturating_add(2)), Value::FALSE);
            }
            Op::IteratorNext | Op::IteratorElement | Op::IteratorSkip => {
                // Bei IteratorNext steht der Iterator Record ab dem zweiten
                // Operanden, der erste ist der Sprung.
                let record = if instruction.op == Op::IteratorNext {
                    second
                } else {
                    first
                };
                let done = self.slot(record.saturating_add(2));
                let step = if self.iterator_done(agent, record) {
                    Ok(None)
                } else {
                    let iterator = self.register(agent, scope, record);
                    let next = self.register(agent, scope, record.saturating_add(1));
                    if instruction.op == Op::IteratorSkip {
                        iterator_step(agent, scope, iterator, next)
                    } else {
                        iterator_step_value(agent, scope, iterator, next)
                    }
                };
                match step {
                    Ok(Some(value)) => {
                        if instruction.op != Op::IteratorSkip {
                            self.set_accumulator(agent, value);
                        }
                    }
                    Ok(None) => {
                        agent.heap().set_register(done, Value::TRUE);
                        match instruction.op {
                            Op::IteratorNext => return Ok(jump(instruction)),
                            Op::IteratorElement => {
                                self.set_accumulator_value(agent, Value::UNDEFINED);
                            }
                            _ => {}
                        }
                    }
                    Err(abrupt) => {
                        agent.heap().set_register(done, Value::TRUE);
                        return Err(abrupt);
                    }
                }
            }
            Op::IteratorClose | Op::IteratorCloseOnThrow => {
                // Ein fertiger Iterator wird nicht geschlossen.
                if !self.iterator_done(agent, first) {
                    let iterator = self.register(agent, scope, first);
                    if instruction.op == Op::IteratorClose {
                        iterator_close(agent, scope, iterator)?;
                    } else {
                        iterator_close_on_throw(agent, scope, iterator)?;
                    }
                }
            }
            Op::ForInPrepare => {
                let value = self.accumulator_copy(agent, scope);
                let enumerator = for_in_prepare(agent, scope, self.realm, value)?;
                self.set_register(agent, first, enumerator);
            }
            Op::ForInNext => {
                let enumerator = self.register(agent, scope, second);
                match for_in_next(agent, scope, enumerator)? {
                    Some(key) => self.set_accumulator(agent, key),
                    None => return Ok(jump(instruction)),
                }
            }
            Op::GetAsyncIterator => {
                let value = self.accumulator_copy(agent, scope);
                let (iterator, next) = get_async_iterator(agent, scope, self.realm, value)?;
                self.set_register(agent, first, iterator);
                self.set_register(agent, first.saturating_add(1), next);
            }
            Op::AsyncIteratorNext => {
                let iterator = self.register(agent, scope, first);
                let next = self.register(agent, scope, first.saturating_add(1));
                let result = call(agent, scope, next, iterator, &[])?;
                self.set_accumulator(agent, result);
            }
            Op::IteratorResult => {
                let result = self.accumulator_copy(agent, scope);
                if !matches!(agent.heap().get(result).kind(), Kind::Object(_)) {
                    return Err(agent.throw_error(ErrorKind::TypeError));
                }
                if iterator_complete(agent, scope, result)? {
                    return Ok(jump(instruction));
                }
                let value = iterator_value(agent, scope, result)?;
                self.set_accumulator(agent, value);
            }
            Op::AsyncIteratorClose => {
                let iterator = self.register(agent, scope, second);
                let key = named_key(agent, scope, "return")?;
                let Some(method) = get_method(agent, scope, iterator, key)? else {
                    return Ok(jump(instruction));
                };
                let result = call(agent, scope, method, iterator, &[])?;
                self.set_accumulator(agent, result);
            }
            Op::AddDisposableResource => {
                let value = self.accumulator_copy(agent, scope);
                let asynchronous = second != 0;
                if let Some((method, value)) =
                    create_disposable_resource(agent, scope, self.realm, value, asynchronous)?
                {
                    self.set_register(agent, first, method);
                    self.set_register(agent, first.saturating_add(1), value);
                }
            }
            Op::DisposeError => {
                let error = self.accumulator_copy(agent, scope);
                let kind = self.slot(first);
                let value = first.saturating_add(1);
                let throw = Value::int32(THROW_COMPLETION);
                let thrown = agent.heap().register(kind).as_int32() == Some(THROW_COMPLETION);
                let completion = if thrown {
                    let suppressed = self.register(agent, scope, value);
                    let suppressed = agent.thrown_value(scope, suppressed, self.realm)?;
                    suppressed_error_create(agent, scope, self.realm, error, suppressed)?
                } else {
                    agent.heap().set_register(kind, throw);
                    error
                };
                self.set_register(agent, value, completion);
            }
            Op::ThrowIfNotObject => {
                if !matches!(agent.heap().get(self.accumulator).kind(), Kind::Object(_)) {
                    return Err(agent.throw_error(ErrorKind::TypeError));
                }
            }
            Op::CreateArguments | Op::CreateMappedArguments | Op::CreateRestParameter => {
                self.arguments_operation(agent, scope, instruction)?;
            }
            Op::RequireObjectCoercible => {
                let value = agent.heap().get(self.accumulator);
                if value.is_undefined() || value.is_null() {
                    return Err(agent.throw_error(ErrorKind::TypeError));
                }
            }
            Op::CreateGenerator => {
                // EvaluateGeneratorBody (Abschnitt 15.5.2), Schritte 2 bis 5;
                // Register 1 hält das Funktionsobjekt. Der Generator kommt in
                // sein Register, bevor der Rahmen in ihn kopiert wird.
                let function = self.register(agent, scope, 1);
                let header = self.base.checked_sub(HEADER);
                let length = HEADER.checked_add(self.code.register_count());
                // Kann nicht fehlen: Nur der Code einer Generatorfunktion hat
                // den Befehl, und jeder Rahmen hat seinen Kopf.
                let (Some(register), Some(header), Some(length)) =
                    (self.code.generator_register(), header, length)
                else {
                    return Err(agent.throw_error(ErrorKind::RangeError));
                };
                if self.code.is_async_generator() {
                    let generator =
                        async_generator_create(agent, scope, function, self.realm, length)?;
                    let heap = agent.heap();
                    heap.set_register(place(self.base, register), heap.get(generator));
                    if suspend_frame(heap, heap.get(generator), header, instruction.end).is_none() {
                        return Err(agent.throw_error(ErrorKind::RangeError));
                    }
                    self.set_accumulator(agent, generator);
                    return Ok(Flow::Return);
                }
                let generator =
                    generator_create(agent, scope, function, self.realm, length, instruction.end)?;
                let heap = agent.heap();
                heap.set_register(place(self.base, register), heap.get(generator));
                if save_frame(heap, heap.get(generator), header).is_none() {
                    return Err(agent.throw_error(ErrorKind::RangeError));
                }
                self.set_accumulator(agent, generator);
                return Ok(Flow::Return);
            }
            Op::Yield | Op::YieldResult => {
                if instruction.op == Op::Yield {
                    let result = create_iterator_result_object(
                        agent,
                        scope,
                        self.realm,
                        self.accumulator,
                        false,
                    )?;
                    self.set_accumulator(agent, result);
                }
                let generator = self.generator(agent, scope)?;
                let header = self.base.checked_sub(HEADER).unwrap_or(usize::MAX);
                let heap = agent.heap();
                if generator_yield(heap, heap.get(generator), header, instruction.end).is_none() {
                    return Err(agent.throw_error(ErrorKind::RangeError));
                }
                return Ok(Flow::Yield);
            }
            Op::ResumeGenerator => {
                let generator = self.generator(agent, scope)?;
                let heap = agent.heap();
                let resumption = if self.code.is_async_generator() {
                    crate::async_generator::take_resumption(heap, heap.get(generator))
                } else {
                    take_resumption(heap, heap.get(generator))
                };
                match resumption {
                    Resumption::Next => return Ok(jump(instruction)),
                    Resumption::Throw => return Err(agent.throw_value(self.accumulator)),
                    Resumption::Return => {}
                }
            }
            Op::YieldStar => return self.delegate(agent, scope, instruction),
            Op::BeginAsync | Op::Await | Op::ResumeAsync | Op::ResolveAsync | Op::RejectAsync => {
                return self.async_operation(agent, scope, instruction);
            }
            Op::AsyncYield | Op::AsyncYieldStar | Op::AsyncYieldStarResult => {
                return self.async_generator_operation(agent, scope, instruction);
            }
            Op::Throw => return Err(agent.throw_value(self.accumulator)),
            Op::Rethrow => return Err(agent.rethrow(self.accumulator)),
            Op::Return => return Ok(Flow::Return),
            // Präfixe liest `Code::decode` mit dem Befehl danach.
            Op::Wide | Op::ExtraWide => return Err(agent.throw_error(ErrorKind::RangeError)),
        }
        Ok(Flow::Next)
    }
}

/// Die Prototypen von Prototyp und Konstruktor einer Klasse (protoParent
/// und ctorParent, ClassDefinitionEvaluation, Abschnitt 15.7.14, Schritte 7
/// und 8): ohne Oberklasse, als Lücke übergeben, %Object.prototype% und
/// %Function.prototype%, mit *null* `None` und %Function.prototype%, sonst
/// ihr `prototype` und sie selbst. Ist sie kein Konstruktor oder ihr
/// `prototype` weder ein Objekt noch *null*, ist das ein TypeError.
/// Wohin ein Name führt, den der Übersetzer nicht auflösen konnte.
#[derive(Clone, Copy, Debug)]
enum Resolution<'l> {
    /// Eine Erweiterung, die ihn als Eigenschaft hat.
    Object(Local<'l>),
    Global(GlobalReference),
    /// Der Platz aus [`Fallback::Context`].
    Context {
        depth: u32,
        slot: u32,
        kind: BindingKind,
        lexical: bool,
    },
}

fn class_parents<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    realm: RealmId,
    superclass: Local<'_>,
) -> Completion<(Option<Local<'s>>, Local<'s>)> {
    let value = agent.heap().get(superclass);
    if value.is_hole() {
        let object = agent.intrinsic(scope, realm, Intrinsic::ObjectPrototype);
        let function = agent.intrinsic(scope, realm, Intrinsic::FunctionPrototype);
        return Ok((Some(object), function));
    }
    if value.is_null() {
        let function = agent.intrinsic(scope, realm, Intrinsic::FunctionPrototype);
        return Ok((None, function));
    }
    if !is_constructor(agent, value) {
        return Err(agent.throw_error(ErrorKind::TypeError));
    }
    let key = named_key(agent, scope, "prototype")?;
    let prototype = get(agent, scope, superclass, key)?;
    let prototype = match agent.heap().get(prototype).kind() {
        Kind::Object(_) => Some(prototype),
        Kind::Null => None,
        _ => return Err(agent.throw_error(ErrorKind::TypeError)),
    };
    let heap = agent.heap();
    Ok((prototype, heap.local(scope, heap.get(superclass))))
}

/// Was ein Durchlauf von `yield*` in einem async-Generator an den inneren
/// Iterator gab, im Register hinter seinem Record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Delegation {
    /// `next` oder `throw`: Ist er fertig, ist sein Wert der von `yield*`.
    Step,
    /// `return`: Ist er fertig, gilt sein Wert für `return`.
    Return,
    /// `return` nach einem `throw`, für das er keine Methode hat.
    Close,
    /// Nichts, denn er hat kein `return`: Es gilt der übergebene Wert.
    Returned,
}

impl Delegation {
    fn code(self) -> i32 {
        match self {
            Delegation::Step => 0,
            Delegation::Return => 1,
            Delegation::Close => 2,
            Delegation::Returned => 3,
        }
    }

    fn from_code(code: Option<i32>) -> Delegation {
        match code {
            Some(1) => Delegation::Return,
            Some(2) => Delegation::Close,
            Some(3) => Delegation::Returned,
            _ => Delegation::Step,
        }
    }
}

fn jump(instruction: &Instruction) -> Flow {
    // Ein Sprung ohne gültiges Ziel endet beim nächsten Lesen.
    Flow::Jump(instruction.target().unwrap_or(usize::MAX))
}

#[cfg(test)]
mod tests;
