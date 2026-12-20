//! Die Bindings der Schnittstellen, die eine Seite Skripten zeigt, auf der
//! Laufzeit `mb_js::platform` (`docs/m2-bindings-laufzeit.md`). Sie sind
//! von Hand geschrieben, bis der Generator aus `mb-webidl` sie erzeugt;
//! jede Datei nennt ihre IDL.
//!
//! Werte, die Skripte an Objekte hängen, bleiben im Heap von mb-js: die
//! Listener eines `EventTarget` und der Zustand eines `Event` liegen in
//! internen Zellen ([`mb_js::heap::Heap::alloc_slots`]) an den Plätzen des
//! Plattformobjekts. Der Garbage Collector sieht so Zyklen aus Listener,
//! Closure und Ziel, und Rust hält dafür keine Wurzeln. Nur die Wrapper der
//! Knoten und der Sammlungen hält der Host fest (`script/host.rs`,
//! [`collections`]), damit derselbe Knoten dasselbe Objekt bleibt.
//!
//! Was ein Binding außerhalb von JavaScript tut, bezahlt es: Durchläufe
//! durch den Baum und Kopien von Text aus der Arbeitsquote der Task
//! ([`spend_nodes`], [`spend_units`], [`measure`]), neue Knoten und Texte
//! im Dokument aus [`crate::DOM_BYTES`]. Der Speicher des Dokuments gibt
//! Knoten nie frei; darum zählt jeder neue Knoten, solange die Seite lebt.
//! Nach jedem Algorithmus, der Knoten anlegen kann, rechnet das Binding
//! ab, was dazukam ([`crate::script::host::WindowHost::charge_growth`]),
//! auch was der Algorithmus nebenbei anlegte, etwa Kopien für
//! `selectedcontent`.

#![forbid(unsafe_code)]

/// [CEReactions] (HTML, Abschnitt 4.13.6): `ce_reactions!(steps)` ist das
/// Verhalten eines Eintrags ([`entry`]), das `steps` in einer eigenen
/// *element queue* ausführt und danach ihre Reaktionen
/// ([`custom_elements::with_reactions`]).
macro_rules! ce_reactions {
    ($steps:expr) => {{
        fn reactions<'s>(
            agent: &mut ::mb_js::agent::Agent,
            scope: &'s ::mb_js::heap::Scope,
            call: &::mb_js::builtin::BuiltinCall<'_, '_>,
        ) -> ::mb_js::agent::Completion<::mb_js::heap::Local<'s>> {
            $crate::bindings::custom_elements::with_reactions(agent, scope, call, $steps)
        }
        reactions
    }};
}

/// [HTMLConstructor] (HTML, Abschnitt 3.2.3): das Verhalten des
/// Schnittstellenobjekts eines HTML-Elements mit der Schnittstelle
/// `$interface` ([`custom_elements::html_constructor`]).
macro_rules! html_constructor {
    ($interface:path) => {{
        fn construct<'s>(
            agent: &mut ::mb_js::agent::Agent,
            scope: &'s ::mb_js::heap::Scope,
            call: &::mb_js::builtin::BuiltinCall<'_, '_>,
        ) -> ::mb_js::agent::Completion<::mb_js::heap::Local<'s>> {
            $crate::bindings::custom_elements::html_constructor(agent, scope, call, &$interface)
        }
        construct
    }};
}

pub(crate) mod activation;
pub(crate) mod associated;
pub(crate) mod attr;
pub(crate) mod attributes;
pub(crate) mod character_data;
pub(crate) mod collections;
pub(crate) mod custom_elements;
pub(crate) mod dataset;
pub(crate) mod document;
pub(crate) mod document_fragment;
pub(crate) mod document_type;
pub(crate) mod dom_implementation;
pub(crate) mod dom_parsing;
pub(crate) mod element;
pub(crate) mod element_internals;
pub(crate) mod encoding;
pub(crate) mod event;
pub(crate) mod event_handlers;
pub(crate) mod event_target;
pub(crate) mod file_api;
pub(crate) mod focus;
pub(crate) mod form_data;
pub(crate) mod forms;
pub(crate) mod history;
pub(crate) mod html_element;
pub(crate) mod iframe;
pub(crate) mod location;
pub(crate) mod markup;
pub(crate) mod messaging;
pub(crate) mod node;
pub(crate) mod pair_list;
pub(crate) mod parent_node;
pub(crate) mod reflect;
pub(crate) mod selectors;
pub(crate) mod shadow_root;
pub(crate) mod slots;
pub(crate) mod token_list;
pub(crate) mod ui_events;
pub(crate) mod url;
pub(crate) mod validation;
pub(crate) mod window;

use mb_base::DomString;
use mb_dom::{DomError, TreeSize};
use mb_js::agent::{Abrupt, Agent, Completion};
use mb_js::builtin::{Behaviour, Builtin, BuiltinCall};
use mb_js::heap::{Local, Scope};
use mb_js::platform::{idl, throw_dom_exception, throw_type_error};
use mb_js::realm::RealmId;
use mb_js::value::{Kind, Value};

/// So viele Knoten kostet ein Arbeitsschritt, wenn ein Binding durch den
/// Baum geht. Festgelegt von diesem Browser.
pub(crate) const NODES_PER_STEP: usize = 16;

/// So viele Codeeinheiten kostet ein Arbeitsschritt, wenn ein Binding Text
/// kopiert oder prüft; dieselbe Zahl, mit der mb-js Kopien aus dem Heap
/// berechnet.
const UNITS_PER_STEP: usize = idl::UNITS_PER_HOST_STEP;

/// Ein Eintrag für eine Tabelle: Getter, Setter oder Operation.
pub(crate) const fn entry(name: &'static str, length: u32, behaviour: Behaviour) -> Builtin {
    Builtin {
        name,
        length,
        constructor: false,
        behaviour,
    }
}

/// Das Schnittstellenobjekt einer Schnittstelle (`constructor` ist immer
/// `true`, siehe `docs/m2-bindings-laufzeit.md`).
pub(crate) const fn interface_object(
    name: &'static str,
    length: u32,
    behaviour: Behaviour,
) -> Builtin {
    Builtin {
        name,
        length,
        constructor: true,
        behaviour,
    }
}

/// Wirft einen TypeError, wenn weniger als `count` Argumente kamen
/// (WebIDL, *overload resolution algorithm*, Schritt 5).
pub(crate) fn require_arguments(
    agent: &mut Agent,
    call: &BuiltinCall<'_, '_>,
    count: usize,
) -> Completion<()> {
    if call.arguments.len() < count {
        return Err(throw_type_error(agent));
    }
    Ok(())
}

/// Bezahlt einen Durchlauf über `nodes` Knoten aus der Arbeitsquote.
pub(crate) fn spend_nodes(agent: &Agent, nodes: usize) -> Completion<()> {
    let steps = nodes.div_ceil(NODES_PER_STEP);
    agent.spend_host_steps(u64::try_from(steps).unwrap_or(u64::MAX))
}

/// Bezahlt eine Kopie oder Prüfung von `units` Codeeinheiten.
pub(crate) fn spend_units(agent: &Agent, units: usize) -> Completion<()> {
    let steps = units.div_ceil(UNITS_PER_STEP);
    agent.spend_host_steps(u64::try_from(steps).unwrap_or(u64::MAX))
}

/// Führt eine Zählung von mb-dom aus (`Document::measure_*`) und bezahlt
/// die Knoten, während sie zählt. Reicht die Quote nicht, endet sie, und
/// es kommt [`Abrupt::Exhausted`].
pub(crate) fn measure<T>(
    agent: &Agent,
    count: impl FnOnce(&mut dyn FnMut(usize) -> bool) -> Option<T>,
) -> Completion<T> {
    let mut failed = None;
    let result = {
        let mut work = |nodes: usize| match spend_nodes(agent, nodes) {
            Ok(()) => true,
            Err(abrupt) => {
                failed = Some(abrupt);
                false
            }
        };
        count(&mut work)
    };
    match (result, failed) {
        (Some(value), _) => Ok(value),
        (None, Some(abrupt)) => Err(abrupt),
        // Ohne Absage endet eine Zählung nur vorzeitig, wenn eine Grenze für
        // den Speicher nicht reicht, etwa die der Eintragsliste eines
        // Formulars.
        (None, None) => Err(Abrupt::OutOfMemory),
    }
}

/// Die Bytes, die neue Knoten mit `units` Codeeinheiten Text gegen
/// [`crate::DOM_BYTES`] zählen ([`TreeSize::bytes`], mit
/// [`mb_dom::NODE_BYTES`] je Knoten).
pub(crate) fn tree_bytes(size: TreeSize) -> u64 {
    size.bytes()
}

/// Ein String aus Codeeinheiten.
pub(crate) fn string_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    units: &[u16],
) -> Completion<Local<'s>> {
    Ok(agent.heap_mut().alloc_string(scope, units)?)
}

/// Ein String aus einem [`DomString`].
pub(crate) fn dom_string_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    text: &DomString,
) -> Completion<Local<'s>> {
    spend_units(agent, text.len())?;
    let units: Vec<u16> = text.code_units().collect();
    string_value(agent, scope, &units)
}

/// Ein String aus Rust-Text.
pub(crate) fn str_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    text: &str,
) -> Completion<Local<'s>> {
    let units: Vec<u16> = text.encode_utf16().collect();
    string_value(agent, scope, &units)
}

/// `DOMString?` als Ergebnis: *null* für `None`.
pub(crate) fn nullable_string<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    text: Option<&DomString>,
) -> Completion<Local<'s>> {
    match text {
        Some(text) => dom_string_value(agent, scope, text),
        None => Ok(null(agent, scope)),
    }
}

pub(crate) fn null<'s>(agent: &Agent, scope: &'s Scope) -> Local<'s> {
    agent.heap().local(scope, Value::NULL)
}

pub(crate) fn boolean<'s>(agent: &Agent, scope: &'s Scope, value: bool) -> Local<'s> {
    agent.heap().local(scope, Value::boolean(value))
}

pub(crate) fn number<'s>(agent: &Agent, scope: &'s Scope, value: f64) -> Local<'s> {
    agent.heap().local(scope, Value::number(value))
}

/// Ein Argument als `DOMString`.
pub(crate) fn to_dom_string(
    agent: &mut Agent,
    scope: &Scope,
    value: Local<'_>,
) -> Completion<DomString> {
    let string = idl::to_dom_string(agent, scope, value)?;
    let units = idl::string_units_charged(agent, string)?;
    Ok(DomString::from_code_units(&units))
}

/// Ein Argument als `[LegacyNullToEmptyString] DOMString`: *null* wird
/// die leere Zeichenkette.
pub(crate) fn to_dom_string_null_empty(
    agent: &mut Agent,
    scope: &Scope,
    value: Local<'_>,
) -> Completion<DomString> {
    let string = idl::to_dom_string_null_empty(agent, scope, value)?;
    let units = idl::string_units_charged(agent, string)?;
    Ok(DomString::from_code_units(&units))
}

/// Ein Argument als `DOMString?`: *null* und *undefined* werden `None`.
pub(crate) fn to_nullable_dom_string(
    agent: &mut Agent,
    scope: &Scope,
    value: Local<'_>,
) -> Completion<Option<DomString>> {
    if idl::is_nullish(agent, value) {
        return Ok(None);
    }
    to_dom_string(agent, scope, value).map(Some)
}

/// Ein optionales `boolean`-Argument mit dem Vorgabewert `false`.
pub(crate) fn optional_boolean(agent: &Agent, call: &BuiltinCall<'_, '_>, index: usize) -> bool {
    call.arguments
        .get(index)
        .is_some_and(|&value| idl::to_boolean(agent, value))
}

/// Wirft einen Fehler des DOM als `DOMException` aus dem Realm `realm`.
pub(crate) fn throw_dom_error(
    agent: &mut Agent,
    scope: &Scope,
    realm: RealmId,
    error: DomError,
) -> Abrupt {
    let message = match error {
        DomError::HierarchyRequest => "Der Knoten passt dort nicht in den Baum.",
        DomError::NotFound => "Der Bezugsknoten ist kein Kind dieses Knotens.",
        DomError::InvalidCharacter => "Der Name enthält ein ungültiges Zeichen.",
        DomError::NotSupported => "Das wird nicht unterstützt.",
        DomError::IndexSize => "Die Stelle liegt hinter dem Ende der Daten.",
        DomError::Namespace => "Präfix und Namensraum passen nicht zusammen.",
        DomError::InUseAttribute => "Das Attribut gehört schon zu einem anderen Element.",
        DomError::Syntax => "Das Wort ist leer oder hat die falsche Form.",
    };
    throw_dom_exception(agent, scope, realm, error.name(), message)
}

// Interne Zellen: feste Felder im Heap, die Skripte nie sehen.

/// Eine neue interne Zelle mit `len` Feldern, alle *undefined*.
pub(crate) fn new_cell<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    len: usize,
) -> Completion<Local<'s>> {
    Ok(agent.heap_mut().alloc_slots(scope, len)?)
}

/// Das Feld `index` einer internen Zelle, *undefined*, wenn es keine ist.
pub(crate) fn cell_get<'s>(
    agent: &Agent,
    scope: &'s Scope,
    cell: Local<'_>,
    index: usize,
) -> Local<'s> {
    let heap = agent.heap();
    let value = match heap.get(cell).kind() {
        Kind::Internal(reference) => heap.slot(reference, index).unwrap_or(Value::UNDEFINED),
        _ => Value::UNDEFINED,
    };
    heap.local(scope, value)
}

/// Schreibt das Feld `index` einer internen Zelle.
pub(crate) fn cell_set(agent: &Agent, cell: Local<'_>, index: usize, value: Local<'_>) {
    let heap = agent.heap();
    if let Kind::Internal(reference) = heap.get(cell).kind() {
        heap.set_slot(reference, index, heap.get(value));
    }
}

/// Schreibt eine kleine ganze Zahl in ein Feld.
pub(crate) fn cell_set_int(agent: &Agent, cell: Local<'_>, index: usize, value: i32) {
    let heap = agent.heap();
    if let Kind::Internal(reference) = heap.get(cell).kind() {
        heap.set_slot(reference, index, Value::int32(value));
    }
}

/// Liest eine kleine ganze Zahl aus einem Feld, 0, wenn dort keine steht.
pub(crate) fn cell_int(agent: &Agent, cell: Local<'_>, index: usize) -> i32 {
    let heap = agent.heap();
    match heap.get(cell).kind() {
        Kind::Internal(reference) => heap
            .slot(reference, index)
            .and_then(Value::as_int32)
            .unwrap_or(0),
        _ => 0,
    }
}

/// Schreibt eine Zahl in ein Feld.
pub(crate) fn cell_set_number(agent: &Agent, cell: Local<'_>, index: usize, value: f64) {
    let heap = agent.heap();
    if let Kind::Internal(reference) = heap.get(cell).kind() {
        heap.set_slot(reference, index, Value::number(value));
    }
}

/// Liest eine Zahl aus einem Feld, `None`, wenn dort keine steht.
pub(crate) fn cell_number(agent: &Agent, cell: Local<'_>, index: usize) -> Option<f64> {
    let heap = agent.heap();
    match heap.get(cell).kind() {
        Kind::Internal(reference) => heap.slot(reference, index).and_then(Value::as_number),
        _ => None,
    }
}

/// Ob der Wert eine interne Zelle ist.
pub(crate) fn is_cell(agent: &Agent, value: Local<'_>) -> bool {
    matches!(agent.heap().get(value).kind(), Kind::Internal(_))
}

/// Die Zahl der Felder einer internen Zelle, 0 für andere Werte.
pub(crate) fn cell_len(agent: &Agent, cell: Local<'_>) -> usize {
    let heap = agent.heap();
    match heap.get(cell).kind() {
        Kind::Internal(reference) => heap.slot_count(reference),
        _ => 0,
    }
}

/// Ob der Wert ein Objekt ist.
pub(crate) fn is_object(agent: &Agent, value: Local<'_>) -> bool {
    matches!(agent.heap().get(value).kind(), Kind::Object(_))
}
