//! Custom Elements (HTML Standard, Abschnitt 4.13): `CustomElementRegistry`
//! mit `customElements` am Fenster, [HTMLConstructor] der HTML-Elemente,
//! *create an element* für `createElement()` und `createElementNS()`, das
//! Upgrade und die Reaktionen mit [CEReactions]:
//!
//! ```webidl
//! [Exposed=Window]
//! interface CustomElementRegistry {
//!   [CEReactions] undefined define(DOMString name, CustomElementConstructor constructor,
//!                                  optional ElementDefinitionOptions options = {});
//!   (CustomElementConstructor or undefined) get(DOMString name);
//!   DOMString? getName(CustomElementConstructor constructor);
//!   Promise<CustomElementConstructor> whenDefined(DOMString name);
//!   [CEReactions] undefined upgrade(Node root);
//! };
//! callback CustomElementConstructor = HTMLElement ();
//! dictionary ElementDefinitionOptions {
//!   DOMString extends;
//! };
//! partial interface Window {
//!   readonly attribute CustomElementRegistry customElements;
//! };
//! ```
//!
//! Den Zustand eines Elements (*custom element state*, *is value*, die
//! Nummer seiner Definition) hält mb-dom (`custom.rs`), alles mit Werten
//! aus JavaScript der Host ([`CustomElements`]): die Registries, die
//! Definitionen, die Reaktionen je Element, den Stapel der *element
//! queues* (*custom element reactions stack*) und die *active custom
//! element constructor map*. Definitionen bleiben, solange die Seite lebt;
//! ihre Nummer in mb-dom gilt also immer.
//!
//! Registries: Jedes Fenster hat eine, am Knoten seines Dokuments
//! ([`Associated::CustomElementRegistry`]). Die *custom element registry*
//! eines Elements ist die seines *node document*; Dokumente ohne Fenster
//! haben keine. Eigene Registries (`new CustomElementRegistry()`,
//! `initialize()`, die Option `customElementRegistry`) kommen mit 22e;
//! bis dahin ist das dasselbe wie im Standard.
//!
//! Reaktionen: Ein Binding mit [CEReactions] läuft in
//! [`with_reactions`] (Makro `ce_reactions!`, für Setter und Deleter
//! benannter Eigenschaften [`with_reactions_around`]): Es legt eine neue
//! *element queue* auf den Stapel und arbeitet sie danach ab, auch wenn die
//! Schritte warfen. Ohne Queue auf dem Stapel kommt ein Element in die
//! *backup element queue*, die eine Mikroaufgabe abarbeitet
//! ([`process_backup_queue`]).
//!
//! *try to upgrade* und die Rückrufe `connectedCallback`,
//! `disconnectedCallback`, `adoptedCallback` und `attributeChangedCallback`
//! schreibt der Standard mitten in *insert*, *remove*, *adopt*, *clone* und
//! den Änderungen von Attributen vor. Dabei läuft kein JavaScript; mb-dom
//! merkt sich, was zu tun ist ([`mb_dom::CustomElementEvent`]), und mb-web
//! reiht es gleich danach ein ([`enqueue_tree_reactions`]), bevor
//! eingefügte Skripte laufen, und spätestens am Ende eines Bindings mit
//! [CEReactions]. Elemente des Parsers kommen so an seiner nächsten Pause
//! dran, in einer eigenen *element queue* ([`run_post_connection`]).
//!
//! Der HTML-Parser legt ein Custom Element mit Definition synchron an
//! (*create an element for a token*, *will execute script*): Er hält nach
//! dem Token an ([`mb_html::PendingElement`]), dann entsteht das Element
//! mit dem Konstruktor und den Attributen des Tokens
//! ([`create_parser_element`]) und kommt an seinen Platz
//! ([`insert_parser_element`]), jedes Mal mit einer eigenen *element
//! queue*. Solange das läuft, wirft `document.write()`
//! (*throw-on-dynamic-markup-insertion counter*, [`count_dynamic_markup`]).
//! Den Microtask-Checkpoint davor macht die Ereignisschleife. Wo der Parser
//! ein Element ohne Konstruktor anlegt (siehe `mb_html::tree_builder`),
//! kommt das Upgrade beim Einfügen ins Dokument.
//!
//! Formularzugeordnete Custom Elements (seit 22d-2a): `define()` liest
//! `formAssociated` und dann die Formular-Rückrufe. Jedes autonome Element
//! einer solchen Definition meldet mb-web an mb-dom
//! ([`mb_dom::Document::make_form_associated`]), beim Upgrade vor dem
//! Konstruktor, sonst gleich nach dem Anlegen; mb-dom meldet, wenn sich
//! Formularbesitzer oder Abschaltung ändern, daraus werden
//! `formAssociatedCallback` und `formDisabledCallback`. Nach dem Upgrade
//! reiht mb-web sie selbst ein, mit einem Besitzer und abgeschaltet.
//! `formResetCallback` reiht der *reset algorithm* ein
//! ([`enqueue_form_reset`]); `formStateRestoreCallback` ruft nichts, denn
//! Formulare werden nicht wiederhergestellt.
//! `disabledFeatures` setzt *disable shadow* und *disable internals*; die
//! Definitionen mit *disable shadow* kennt auch der Spiegel in mb-dom, damit
//! der Parser keinen deklarativen Shadow Root an ihre Elemente hängt.
//! `attachInternals()` steht in [`super::element_internals`] und fragt hier
//! nach der Definition ([`internals_refusal`]).
//!
//! Abweichung wie die WPT: `define()` liest `connectedMoveCallback` nicht.
//! Der Standard liest ihn immer, `CustomElementRegistry.html` erwartet ihn
//! aber nur, wenn es `Element.prototype.moveBefore` gibt, und das fehlt.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::rc::Rc;

use mb_base::DomString;
use mb_dom::{CustomElementEvent, CustomElementState, Document, DomError, Namespace, NodeId};
use mb_html::PendingElement;
use mb_js::agent::{Abrupt, Agent, Completion};
use mb_js::builtin::{Behaviour, Builtin, BuiltinCall};
use mb_js::compare::same_value;
use mb_js::heap::{Local, Persistent, Scope};
use mb_js::object::set_prototype_of;
use mb_js::operations::{call as call_function, construct, function_realm, get, is_constructor};
use mb_js::platform::{
    Interface, idl, illegal_constructor, implements, new_promise, new_target_prototype,
    promise_rejected_with, promise_resolved_with, resolve_new_promise, throw_dom_exception,
    throw_type_error,
};
use mb_js::realm::RealmId;

use super::associated::{Associated, associated, this_associated};
use super::element::HTML_ELEMENT;
use super::event_handlers;
use super::event_target::clean_up_after_callback;
use super::html_element::{HTML_UNKNOWN_ELEMENT, html_interface, is_valid_custom_element_name};
use super::node::{charge_data_change, node_argument, node_of, wrap, wrap_as, wrap_new};
use super::window::this_window;
use super::{
    boolean, dom_string_value, entry, interface_object, is_object, measure, null,
    require_arguments, spend_nodes, spend_units, to_dom_string,
};
use crate::script::host::{WindowHost, report_exception, window_host};
use crate::script::inserted;

/// Die Rückrufe einer Definition (*lifecycle callbacks*) in der
/// Reihenfolge, in der `define()` sie liest; `connectedMoveCallback` erst
/// mit `moveBefore()` (siehe oben).
const CALLBACK_NAMES: [&str; 4] = [
    "connectedCallback",
    "disconnectedCallback",
    "adoptedCallback",
    "attributeChangedCallback",
];

/// Die Rückrufe eines *form-associated custom element*, die `define()`
/// danach liest.
const FORM_CALLBACK_NAMES: [&str; 4] = [
    "formAssociatedCallback",
    "formResetCallback",
    "formDisabledCallback",
    "formStateRestoreCallback",
];

/// Die Nummer von `connectedCallback` in [`CALLBACK_NAMES`].
const CONNECTED: usize = 0;
/// Die Nummer von `disconnectedCallback` in [`CALLBACK_NAMES`].
const DISCONNECTED: usize = 1;
/// Die Nummer von `adoptedCallback` in [`CALLBACK_NAMES`].
const ADOPTED: usize = 2;
/// Die Nummer von `attributeChangedCallback` in [`CALLBACK_NAMES`].
const ATTRIBUTE_CHANGED: usize = 3;

/// So viele Rückrufe kann eine Definition haben: die aus
/// [`CALLBACK_NAMES`], dahinter die aus [`FORM_CALLBACK_NAMES`].
const CALLBACKS: usize = 8;
/// Die Nummer von `formAssociatedCallback` unter den Rückrufen.
const FORM_ASSOCIATED: usize = 4;
/// Die Nummer von `formResetCallback` unter den Rückrufen.
const FORM_RESET: usize = 5;
/// Die Nummer von `formDisabledCallback` unter den Rückrufen.
const FORM_DISABLED: usize = 6;

/// So viele Bytes zählt eine Definition ohne ihre Namen gegen
/// [`crate::DOM_BYTES`]: der Eintrag mit seinen Handles, großzügig
/// gerundet. Ebenso viel ein Promise aus `whenDefined()`. Festgelegt von
/// diesem Browser.
const DEFINITION_BYTES: u64 = 256;

/// Die Registry eines Fensters, am Knoten seines Dokuments.
#[derive(Default)]
struct Registry {
    /// Die Definitionen nach ihrem Namen, als Nummer in
    /// [`CustomElements::definitions`].
    names: BTreeMap<DomString, usize>,
    /// *element definition is running*
    running: bool,
    /// *when-defined promise map*
    when_defined: BTreeMap<DomString, Persistent>,
}

/// Eine *custom element definition*.
struct Definition {
    /// Das Dokument, dessen Registry sie hält.
    registry: NodeId,
    name: DomString,
    local_name: DomString,
    constructor: Persistent,
    observed_attributes: BTreeSet<DomString>,
    /// Die Rückrufe nach [`CALLBACK_NAMES`] und [`FORM_CALLBACK_NAMES`].
    callbacks: [Option<Persistent>; CALLBACKS],
    /// *construction stack*; `None` ist der *already constructed marker*.
    construction_stack: Vec<Option<NodeId>>,
    /// *form-associated*
    form_associated: bool,
    disable_internals: bool,
    disable_shadow: bool,
}

impl Definition {
    /// Ob ihre Elemente formularzugeordnet werden: nur *autonomous custom
    /// elements* (HTML 4.13.1), ein *customized built-in element* bleibt
    /// auch mit `formAssociated` das eingebaute Element.
    fn makes_form_associated(&self) -> bool {
        self.form_associated && self.name == self.local_name
    }
}

/// Ein Argument eines Rückrufs.
enum Argument {
    Text(DomString),
    Null,
    /// Ein Knoten, für `adoptedCallback` die Dokumente, für
    /// `formAssociatedCallback` das Formular.
    Node(NodeId),
    /// Für `formDisabledCallback`.
    Bool(bool),
}

impl Argument {
    /// Eine Zeichenkette oder *null*.
    fn text(value: Option<DomString>) -> Argument {
        value.map_or(Argument::Null, Argument::Text)
    }

    /// Die Codeeinheiten einer Zeichenkette, die der Aufruf kopiert.
    fn units(&self) -> usize {
        match self {
            Argument::Text(text) => text.len(),
            Argument::Null | Argument::Node(_) | Argument::Bool(_) => 0,
        }
    }
}

/// Eine Reaktion in der *custom element reaction queue* eines Elements.
enum Reaction {
    /// *upgrade reaction* mit der Nummer der Definition.
    Upgrade(usize),
    /// *callback reaction*: der Rückruf `callback` der Definition
    /// `definition` mit seinen Argumenten.
    Callback {
        definition: usize,
        callback: usize,
        arguments: Vec<Argument>,
    },
}

/// Was der Host über Custom Elements weiß (siehe oben).
#[derive(Default)]
pub(crate) struct CustomElements {
    /// Die Registries nach dem Dokument ihres Fensters.
    registries: BTreeMap<NodeId, Registry>,
    definitions: Vec<Definition>,
    /// Die *custom element reaction queue* je Element, das eine hat.
    reactions: BTreeMap<NodeId, VecDeque<Reaction>>,
    /// *custom element reactions stack*
    stack: Vec<Vec<NodeId>>,
    /// *backup element queue*
    backup: VecDeque<NodeId>,
    /// *processing the backup element queue flag*
    processing_backup: bool,
    /// *active custom element constructor map*: Konstruktor und das
    /// Dokument seiner Registry.
    active: Vec<(Persistent, NodeId)>,
    /// *throw-on-dynamic-markup-insertion counter* je Dokument, das einen
    /// über null hat.
    dynamic_markup: BTreeMap<NodeId, usize>,
}

impl CustomElements {
    /// Gibt alle Handles frei.
    pub(crate) fn release(self, agent: &mut Agent) {
        let heap = agent.heap_mut();
        for registry in self.registries.into_values() {
            for promise in registry.when_defined.into_values() {
                heap.release(promise);
            }
        }
        for definition in self.definitions {
            heap.release(definition.constructor);
            for callback in definition.callbacks.into_iter().flatten() {
                heap.release(callback);
            }
        }
        for (constructor, _) in self.active {
            heap.release(constructor);
        }
    }

    /// *look up a custom element definition* in der Registry des
    /// Dokuments `registry`.
    fn look_up(
        &self,
        registry: NodeId,
        namespace: Option<Namespace>,
        local_name: &DomString,
        is: Option<&DomString>,
    ) -> Option<usize> {
        if namespace != Some(Namespace::Html) {
            return None;
        }
        let names = &self.registries.get(&registry)?.names;
        let matches = |index: &&usize| {
            self.definitions
                .get(**index)
                .is_some_and(|definition| definition.local_name == *local_name)
        };
        if let Some(&index) = names.get(local_name).filter(matches) {
            return Some(index);
        }
        names.get(is?).filter(matches).copied()
    }

    /// Hängt `reaction` an die Warteschlange von `element`.
    fn add_reaction(&mut self, element: NodeId, reaction: Reaction) {
        self.reactions
            .entry(element)
            .or_default()
            .push_back(reaction);
    }
}

/// Ein Wert aus einem Handle.
fn local<'s>(agent: &Agent, scope: &'s Scope, handle: &Persistent) -> Local<'s> {
    let heap = agent.heap();
    heap.local(scope, heap.get_persistent(handle))
}

/// Get(`object`, `name`).
fn get_named<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    object: Local<'_>,
    name: &str,
) -> Completion<Local<'s>> {
    let units: Vec<u16> = name.encode_utf16().collect();
    let key = agent.key_from_units(scope, &units)?;
    get(agent, scope, object, key)
}

fn is_undefined(agent: &Agent, value: Local<'_>) -> bool {
    agent.heap().get(value).is_undefined()
}

fn not_supported(agent: &mut Agent, scope: &Scope, realm: RealmId, message: &str) -> Abrupt {
    throw_dom_exception(agent, scope, realm, DomError::NotSupported.name(), message)
}

/// Die Definition mit dem Konstruktor `constructor` in der Registry des
/// Dokuments `registry`. Die Suche kostet nach der Zahl der Definitionen.
fn definition_with_constructor(
    agent: &Agent,
    host: &WindowHost,
    registry: NodeId,
    constructor: Local<'_>,
) -> Completion<Option<usize>> {
    let custom = host.custom_elements.borrow();
    let Some(names) = custom.registries.get(&registry).map(|found| &found.names) else {
        return Ok(None);
    };
    spend_nodes(agent, names.len())?;
    let heap = agent.heap();
    let wanted = heap.get(constructor);
    Ok(names.values().copied().find(|&index| {
        custom.definitions.get(index).is_some_and(|definition| {
            same_value(heap, heap.get_persistent(&definition.constructor), wanted)
        })
    }))
}

/// Das Dokument des Fensters von `realm`, dessen Registry für den Realm
/// gilt.
fn document_of_realm(host: &WindowHost, realm: RealmId) -> Option<NodeId> {
    host.window_of_realm(realm).map(|window| window.document())
}

// Die *active custom element constructor map*

/// Setzt map[`constructor`] auf `registry` und gibt den Wert davor zurück.
fn set_active(
    agent: &mut Agent,
    host: &WindowHost,
    constructor: Local<'_>,
    registry: NodeId,
) -> Option<NodeId> {
    let mut custom = host.custom_elements.borrow_mut();
    let heap = agent.heap();
    let wanted = heap.get(constructor);
    let found = custom
        .active
        .iter_mut()
        .find(|(handle, _)| same_value(heap, heap.get_persistent(handle), wanted));
    if let Some((_, previous)) = found {
        return Some(std::mem::replace(previous, registry));
    }
    let handle = agent.heap_mut().persist(constructor);
    custom.active.push((handle, registry));
    None
}

/// Stellt map[`constructor`] wieder her: `previous` oder kein Eintrag.
fn restore_active(
    agent: &mut Agent,
    host: &WindowHost,
    constructor: Local<'_>,
    previous: Option<NodeId>,
) {
    let mut custom = host.custom_elements.borrow_mut();
    let heap = agent.heap();
    let wanted = heap.get(constructor);
    let Some(position) = custom
        .active
        .iter()
        .position(|(handle, _)| same_value(heap, heap.get_persistent(handle), wanted))
    else {
        return;
    };
    match previous {
        Some(registry) => {
            if let Some(entry) = custom.active.get_mut(position) {
                entry.1 = registry;
            }
        }
        None => {
            let (handle, _) = custom.active.remove(position);
            agent.heap_mut().release(handle);
        }
    }
}

/// map[`constructor`], wenn es den Eintrag gibt.
fn active_registry(agent: &Agent, host: &WindowHost, constructor: Local<'_>) -> Option<NodeId> {
    let custom = host.custom_elements.borrow();
    let heap = agent.heap();
    let wanted = heap.get(constructor);
    custom
        .active
        .iter()
        .find(|(handle, _)| same_value(heap, heap.get_persistent(handle), wanted))
        .map(|&(_, registry)| registry)
}

// Reaktionen

/// *enqueue an element on the appropriate element queue*
fn enqueue_element(
    agent: &mut Agent,
    scope: &Scope,
    host: &WindowHost,
    element: NodeId,
) -> Completion<()> {
    let start = {
        let mut custom = host.custom_elements.borrow_mut();
        if let Some(queue) = custom.stack.last_mut() {
            queue.push(element);
            return Ok(());
        }
        custom.backup.push_back(element);
        !custom.processing_backup
    };
    if start {
        // Die Mikroaufgabe mit *null* arbeitet die *backup element queue*
        // ab (`WindowHost::run_job`).
        let realm = host.node_realm(element);
        let marker = null(agent, scope);
        agent.enqueue_host_job(scope, realm, marker)?;
        host.custom_elements.borrow_mut().processing_backup = true;
    }
    Ok(())
}

/// *enqueue a custom element upgrade reaction*
fn enqueue_upgrade(
    agent: &mut Agent,
    scope: &Scope,
    host: &WindowHost,
    element: NodeId,
    definition: usize,
) -> Completion<()> {
    host.custom_elements
        .borrow_mut()
        .add_reaction(element, Reaction::Upgrade(definition));
    enqueue_element(agent, scope, host, element)
}

/// *enqueue a custom element callback reaction* mit dem Rückruf
/// `callback` (nach [`CALLBACK_NAMES`]) der Definition des Elements. Ein
/// fehlender Rückruf und ein Attribut, das die Definition nicht beobachtet,
/// reihen nichts ein.
fn enqueue_callback(
    agent: &mut Agent,
    scope: &Scope,
    host: &WindowHost,
    element: NodeId,
    callback: usize,
    arguments: Vec<Argument>,
) -> Completion<()> {
    let Some(definition) = host
        .document
        .borrow()
        .custom_element_definition(element)
        .and_then(|index| usize::try_from(index).ok())
    else {
        return Ok(());
    };
    {
        let mut custom = host.custom_elements.borrow_mut();
        let Some(found) = custom.definitions.get(definition) else {
            return Ok(());
        };
        if found.callbacks.get(callback).is_none_or(Option::is_none) {
            return Ok(());
        }
        if callback == ATTRIBUTE_CHANGED {
            let observed = matches!(
                arguments.first(),
                Some(Argument::Text(name)) if found.observed_attributes.contains(name)
            );
            if !observed {
                return Ok(());
            }
        }
        custom.add_reaction(
            element,
            Reaction::Callback {
                definition,
                callback,
                arguments,
            },
        );
    }
    enqueue_element(agent, scope, host, element)
}

/// *invoke custom element reactions* für eine *element queue*. Bricht es
/// ab (Speicher, Quote), verlieren die übrigen Elemente ihre Reaktionen.
fn invoke_reactions(
    agent: &mut Agent,
    host: &Rc<WindowHost>,
    queue: Vec<NodeId>,
) -> Completion<()> {
    let mut elements = queue.into_iter();
    while let Some(element) = elements.next() {
        if let Err(abrupt) = invoke_element_reactions(agent, host, element) {
            discard(host, elements);
            return Err(abrupt);
        }
    }
    Ok(())
}

/// Leert die Reaktionen der Elemente einer Queue, die nicht mehr abgearbeitet
/// wird.
fn discard(host: &WindowHost, elements: impl IntoIterator<Item = NodeId>) {
    let mut custom = host.custom_elements.borrow_mut();
    for element in elements {
        custom.reactions.remove(&element);
    }
}

/// Die Reaktionen eines Elements, bis seine Warteschlange leer ist, auch
/// mit denen, die dabei dazukommen.
fn invoke_element_reactions(
    agent: &mut Agent,
    host: &Rc<WindowHost>,
    element: NodeId,
) -> Completion<()> {
    loop {
        let reaction = {
            let mut custom = host.custom_elements.borrow_mut();
            let Some(queue) = custom.reactions.get_mut(&element) else {
                return Ok(());
            };
            let reaction = queue.pop_front();
            if queue.is_empty() {
                custom.reactions.remove(&element);
            }
            reaction
        };
        let Some(reaction) = reaction else {
            return Ok(());
        };
        agent.scope(|agent, scope| run_reaction(agent, scope, host, element, reaction))?;
    }
}

/// Eine Reaktion: das Upgrade, dessen Ausnahme im Realm des Konstruktors
/// gemeldet wird, oder ein Rückruf mit dem Element als `this` (*invoke …
/// with "report"*).
fn run_reaction(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    element: NodeId,
    reaction: Reaction,
) -> Completion<()> {
    match reaction {
        Reaction::Upgrade(definition) => match upgrade(agent, scope, host, element, definition) {
            Err(Abrupt::Throw) => {
                let realm = constructor_realm(agent, scope, host, definition);
                report_exception(agent, scope, host, realm)
            }
            result => result,
        },
        Reaction::Callback {
            definition,
            callback,
            arguments,
        } => {
            let function = {
                let custom = host.custom_elements.borrow();
                custom
                    .definitions
                    .get(definition)
                    .and_then(|found| found.callbacks.get(callback))
                    .and_then(Option::as_ref)
                    .map(|handle| local(agent, scope, handle))
            };
            let Some(function) = function else {
                return Ok(());
            };
            let this = wrap(agent, scope, host, element)?;
            let mut values = Vec::with_capacity(arguments.len());
            for argument in &arguments {
                values.push(match argument {
                    Argument::Text(text) => dom_string_value(agent, scope, text)?,
                    Argument::Null => null(agent, scope),
                    Argument::Node(node) => wrap(agent, scope, host, *node)?,
                    Argument::Bool(value) => boolean(agent, scope, *value),
                });
            }
            let realm = function_realm(agent, function, host.node_realm(element));
            match call_function(agent, scope, function, this, &values) {
                Ok(_) => {}
                Err(Abrupt::Throw) => report_exception(agent, scope, host, realm)?,
                Err(abrupt) => return Err(abrupt),
            }
            clean_up_after_callback(agent, scope, host, realm)
        }
    }
}

/// Der Realm des Konstruktors einer Definition, für die Meldung seiner
/// Ausnahmen.
fn constructor_realm(
    agent: &Agent,
    scope: &Scope,
    host: &WindowHost,
    definition: usize,
) -> RealmId {
    let fallback = host.top().realm;
    let custom = host.custom_elements.borrow();
    match custom.definitions.get(definition) {
        Some(found) => {
            let constructor = local(agent, scope, &found.constructor);
            function_realm(agent, constructor, fallback)
        }
        None => fallback,
    }
}

/// [CEReactions] (HTML, Abschnitt 4.13.6) um die Schritte eines Eintrags
/// ([`with_reactions_around`]).
pub(crate) fn with_reactions<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    steps: Behaviour,
) -> Completion<Local<'s>> {
    with_reactions_around(agent, scope, call.realm, |agent| steps(agent, scope, call))
}

/// [CEReactions] um `steps`: eine neue *element queue* auf den Stapel, die
/// Schritte, die Queue wieder herunter und ihre Reaktionen, dann das
/// Ergebnis der Schritte. Was mb-dom vorher gemeldet hat, kommt noch in die
/// Queue darunter, was die Schritte auslösten, in die neue. Eine Ausnahme
/// der Schritte hält es währenddessen fest; ein Fehler der Engine wird
/// dabei ein Objekt in `realm`. Bricht es anders ab (Speicher, Quote),
/// verfallen die Reaktionen. Ohne Reaktionen bleibt das Ergebnis unberührt,
/// auch ein Fehler der Engine, der erst beim Fangen ein Objekt wird; so
/// bleibt etwa ein RangeError am Ende des Stapels einer, den die Meldung
/// ohne JavaScript benennt.
pub(crate) fn with_reactions_around<T>(
    agent: &mut Agent,
    scope: &Scope,
    realm: RealmId,
    steps: impl FnOnce(&mut Agent) -> Completion<T>,
) -> Completion<T> {
    let host = window_host(agent)?;
    enqueue_tree_reactions(agent, scope, &host)?;
    host.custom_elements.borrow_mut().stack.push(Vec::new());
    let result =
        steps(agent).and_then(|value| enqueue_tree_reactions(agent, scope, &host).map(|()| value));
    let queue = pop_queue(&host);
    if queue.is_empty() {
        return result;
    }
    match result {
        Ok(value) => {
            invoke_reactions(agent, &host, queue)?;
            Ok(value)
        }
        Err(Abrupt::Throw) => {
            let exception = agent.take_exception_value(scope, realm)?;
            invoke_reactions(agent, &host, queue)?;
            Err(match exception {
                Some(value) => agent.throw_value(value),
                None => Abrupt::Throw,
            })
        }
        Err(abrupt) => {
            discard(&host, queue);
            Err(abrupt)
        }
    }
}

/// Nimmt die oberste *element queue* vom Stapel.
fn pop_queue(host: &WindowHost) -> Vec<NodeId> {
    host.custom_elements
        .borrow_mut()
        .stack
        .pop()
        .unwrap_or_default()
}

/// Die Mikroaufgabe der *backup element queue*: abarbeiten, auch was dabei
/// dazukommt, dann das Flag löschen.
pub(crate) fn process_backup_queue(agent: &mut Agent) -> Completion<()> {
    let host = window_host(agent)?;
    let result = loop {
        let next = host.custom_elements.borrow_mut().backup.pop_front();
        let Some(element) = next else {
            break Ok(());
        };
        if let Err(abrupt) = invoke_element_reactions(agent, &host, element) {
            break Err(abrupt);
        }
    };
    host.custom_elements.borrow_mut().processing_backup = false;
    result
}

/// Setzt um, was mb-dom beim Einfügen, Entfernen, Übernehmen, Kopieren
/// und Ändern von Attributen gemeldet hat: *try to upgrade* und die
/// Rückrufe kommen in die aktuelle *element queue* oder die *backup
/// element queue*. Bezahlt wird jede Meldung und jede kopierte Zeichenkette;
/// reicht die Quote nicht, fallen die übrigen weg.
pub(crate) fn enqueue_tree_reactions(
    agent: &mut Agent,
    scope: &Scope,
    host: &WindowHost,
) -> Completion<()> {
    let events = {
        let mut document = host.document.borrow_mut();
        if !document.has_custom_element_events() {
            return Ok(());
        }
        document.take_custom_element_events()
    };
    spend_nodes(agent, events.len())?;
    for event in events {
        match event {
            CustomElementEvent::TryUpgrade(element) => try_upgrade(agent, scope, host, element)?,
            CustomElementEvent::Connected(element) => {
                enqueue_callback(agent, scope, host, element, CONNECTED, Vec::new())?;
            }
            CustomElementEvent::Disconnected(element) => {
                enqueue_callback(agent, scope, host, element, DISCONNECTED, Vec::new())?;
            }
            CustomElementEvent::Adopted {
                element,
                old_document,
                new_document,
            } => {
                let arguments = vec![Argument::Node(old_document), Argument::Node(new_document)];
                enqueue_callback(agent, scope, host, element, ADOPTED, arguments)?;
            }
            CustomElementEvent::AttributeChanged {
                element,
                local_name,
                old_value,
                new_value,
                namespace,
            } => {
                let namespace = namespace.and_then(|namespace| {
                    host.document
                        .borrow()
                        .namespace_url(namespace)
                        .map(DomString::from)
                });
                let arguments = vec![
                    Argument::Text(local_name),
                    Argument::text(old_value),
                    Argument::text(new_value),
                    Argument::text(namespace),
                ];
                let units = arguments
                    .iter()
                    .map(Argument::units)
                    .fold(0, usize::saturating_add);
                spend_units(agent, units)?;
                enqueue_callback(agent, scope, host, element, ATTRIBUTE_CHANGED, arguments)?;
            }
            CustomElementEvent::FormAssociated { element, form } => {
                let argument = form.map_or(Argument::Null, Argument::Node);
                enqueue_callback(agent, scope, host, element, FORM_ASSOCIATED, vec![argument])?;
            }
            CustomElementEvent::FormDisabled { element, disabled } => {
                let argument = Argument::Bool(disabled);
                enqueue_callback(agent, scope, host, element, FORM_DISABLED, vec![argument])?;
            }
        }
    }
    Ok(())
}

/// Der *reset algorithm* eines formularzugeordneten Custom Element:
/// `formResetCallback` ohne Argumente.
pub(crate) fn enqueue_form_reset(
    agent: &mut Agent,
    scope: &Scope,
    host: &WindowHost,
    element: NodeId,
) -> Completion<()> {
    enqueue_callback(agent, scope, host, element, FORM_RESET, Vec::new())
}

/// *try to upgrade an element*
fn try_upgrade(
    agent: &mut Agent,
    scope: &Scope,
    host: &WindowHost,
    element: NodeId,
) -> Completion<()> {
    let definition = {
        let document = host.document.borrow();
        let Some(data) = document.element(element) else {
            return Ok(());
        };
        let Some(registry) = document.node_document(element) else {
            return Ok(());
        };
        host.custom_elements.borrow().look_up(
            registry,
            data.namespace,
            &data.local_name,
            document.is_value(element),
        )
    };
    match definition {
        Some(definition) => enqueue_upgrade(agent, scope, host, element, definition),
        None => Ok(()),
    }
}

/// An einer Pause des Parsers und nach den Mikroaufgaben einer Task, außerhalb
/// von JavaScript: die Upgrades und Rückrufe aus den Meldungen von mb-dom in
/// einer eigenen *element queue*, wie beim Einfügen durch den Parser, und
/// gleich ihre Reaktionen; danach die eingefügten Skripte und Frames
/// ([`inserted::run_post_connection`]).
///
/// Während die Reaktionen laufen, liegt eine weitere *element queue* auf dem
/// Stapel. Sonst kämen die Rückrufe, die ein Upgrade einreiht, in die
/// *backup element queue*, und die Mikroaufgaben nach dem Konstruktor
/// riefen sie auf, bevor das Upgrade fertig ist, auch wenn es scheitert.
/// Was in dieser Queue landet, kommt danach dran.
pub(crate) fn run_post_connection(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
) -> Completion<()> {
    if host.document.borrow().has_custom_element_events() {
        host.custom_elements.borrow_mut().stack.push(Vec::new());
        let result = enqueue_tree_reactions(agent, scope, host);
        let queue = pop_queue(host);
        if let Err(abrupt) = result {
            discard(host, queue);
            return Err(abrupt);
        }
        invoke_queue(agent, host, queue)?;
    }
    inserted::run_post_connection(agent, scope, host)
}

/// Arbeitet eine *element queue* außerhalb eines Bindings ab. Während ihre
/// Reaktionen laufen, liegt eine weitere auf dem Stapel, damit Rückrufe,
/// die ein Upgrade einreiht, nicht in die *backup element queue* kommen
/// ([`run_post_connection`]); was dort landet, kommt danach dran.
fn invoke_queue(
    agent: &mut Agent,
    host: &Rc<WindowHost>,
    mut queue: Vec<NodeId>,
) -> Completion<()> {
    while !queue.is_empty() {
        host.custom_elements.borrow_mut().stack.push(Vec::new());
        let result = invoke_reactions(agent, host, queue);
        queue = pop_queue(host);
        if let Err(abrupt) = result {
            discard(host, queue);
            return Err(abrupt);
        }
    }
    Ok(())
}

// Der HTML-Parser

/// *create an element for a token* (HTML, Abschnitt 13.2.6.1) für ein
/// Element mit *will execute script*, ohne den Zähler und den
/// Microtask-Checkpoint davor: in einer eigenen *element queue* das
/// Element in `pending.document` mit dem Konstruktor (*create an element*
/// mit *synchronous custom elements flag*), dann die Attribute des Tokens,
/// dann die Reaktionen der Queue, etwa `attributeChangedCallback`. Ein
/// Konstruktor, der wirft, ergibt wie bei `createElement()` ein
/// `HTMLUnknownElement` (oder ein Element ohne Upgrade); abbrechen kann es
/// nur an Speicher oder Quote.
pub(crate) fn create_parser_element(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    pending: &PendingElement,
) -> Completion<NodeId> {
    // Was mb-dom vorher meldete, gehört nicht in die neue Queue.
    enqueue_tree_reactions(agent, scope, host)?;
    host.custom_elements.borrow_mut().stack.push(Vec::new());
    let result = create_with_attributes(agent, scope, host, pending);
    let queue = pop_queue(host);
    match result {
        Ok(element) => {
            invoke_queue(agent, host, queue)?;
            Ok(element)
        }
        Err(abrupt) => {
            discard(host, queue);
            Err(abrupt)
        }
    }
}

/// Das Element von [`create_parser_element`] mit seinen Attributen; ihre
/// Reaktionen kommen in die oberste Queue. Den Wrapper legte schon der
/// Konstruktor an, also gelten die Handler aus den Attributen nicht erst
/// mit ihm ([`event_handlers::activate_on_wrap`]), sondern über die
/// *event handler content attribute change steps*. Ein NotSupportedError,
/// weil der Konstruktor kein passendes Element gab, entsteht im Realm des
/// Dokuments.
fn create_with_attributes(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    pending: &PendingElement,
) -> Completion<NodeId> {
    let realm = host.realm_of_document(pending.document);
    let element = create_element_node(
        agent,
        scope,
        host,
        realm,
        pending.document,
        Some(Namespace::Html),
        None,
        pending.local_name.clone(),
        pending.is.clone(),
    )?;
    let units = pending
        .attributes
        .iter()
        .map(|attribute| mb_dom::attribute_units(attribute).saturating_add(mb_dom::ATTRIBUTE_UNITS))
        .fold(0, usize::saturating_add);
    host.charge_dom_bytes(u64::try_from(units).unwrap_or(u64::MAX).saturating_mul(2))?;
    {
        let mut document = host.document.borrow_mut();
        for attribute in &pending.attributes {
            document.append_attribute(element, attribute.clone());
        }
    }
    for attribute in &pending.attributes {
        event_handlers::attribute_changed(
            agent,
            scope,
            host,
            element,
            attribute.namespace,
            &attribute.local_name,
            Some(&attribute.value),
        )?;
    }
    enqueue_tree_reactions(agent, scope, host)?;
    Ok(element)
}

/// *insert an element at the adjusted insertion location* für ein Element
/// aus [`create_parser_element`]: `place` setzt es im Parser ein
/// ([`mb_html::DocumentParser::place_custom_element`]); die Reaktionen,
/// die das Einfügen auslöst (`connectedCallback`), laufen in einer eigenen
/// *element queue* gleich danach, bevor das Markup danach im Dokument
/// steht.
pub(crate) fn insert_parser_element(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    place: impl FnOnce(&mut Document),
) -> Completion<()> {
    host.custom_elements.borrow_mut().stack.push(Vec::new());
    place(&mut host.document.borrow_mut());
    let result = enqueue_tree_reactions(agent, scope, host);
    let queue = pop_queue(host);
    if let Err(abrupt) = result {
        discard(host, queue);
        return Err(abrupt);
    }
    invoke_queue(agent, host, queue)
}

/// Zählt den *throw-on-dynamic-markup-insertion counter* des Dokuments
/// von `pending` und, wenn es ein anderes ist, den des Dokuments des
/// Parsers hoch (`up`) oder wieder herunter (*create an element for a
/// token* mit *will execute script*).
pub(crate) fn count_dynamic_markup(host: &WindowHost, pending: &PendingElement, up: bool) {
    let parser_document =
        (pending.parser_document != pending.document).then_some(pending.parser_document);
    let mut custom = host.custom_elements.borrow_mut();
    for document in std::iter::once(pending.document).chain(parser_document) {
        let count = custom.dynamic_markup.entry(document).or_default();
        *count = if up {
            count.saturating_add(1)
        } else {
            count.saturating_sub(1)
        };
        if *count == 0 {
            custom.dynamic_markup.remove(&document);
        }
    }
}

/// Ob der *throw-on-dynamic-markup-insertion counter* von `document` über
/// null steht; dann werfen `open()`, `close()` und `write()`.
pub(crate) fn throws_on_dynamic_markup(host: &WindowHost, document: NodeId) -> bool {
    host.custom_elements
        .borrow()
        .dynamic_markup
        .contains_key(&document)
}

// Upgrade und Konstruktion

/// *upgrade an element*
fn upgrade(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    element: NodeId,
    definition: usize,
) -> Completion<()> {
    let (attributes, connected) = {
        let mut document = host.document.borrow_mut();
        let state = document.custom_element_state(element);
        if !matches!(
            state,
            Some(CustomElementState::Undefined | CustomElementState::Uncustomized)
        ) {
            return Ok(());
        }
        document.set_custom_element_definition(element, u32::try_from(definition).ok());
        document.set_custom_element_state(element, CustomElementState::Failed);
        let custom = host.custom_elements.borrow();
        // Schon im Konstruktor darf `setFormValue()` einen Wert setzen
        // (siehe `element_internals.rs`).
        if custom
            .definitions
            .get(definition)
            .is_some_and(Definition::makes_form_associated)
        {
            document.make_form_associated(element);
        }
        let observed = custom
            .definitions
            .get(definition)
            .filter(|found| {
                found
                    .callbacks
                    .get(ATTRIBUTE_CHANGED)
                    .is_some_and(Option::is_some)
            })
            .map(|found| &found.observed_attributes);
        // Nur beobachtete Attribute kommen in die Warteschlange; die übrigen
        // verwirft *enqueue a custom element callback reaction* ohnehin.
        let attributes: Vec<_> = match observed {
            Some(observed) => document
                .attributes(element)
                .iter()
                .filter(|attribute| observed.contains(&attribute.local_name))
                .map(|attribute| {
                    let namespace = attribute
                        .namespace
                        .and_then(|namespace| document.namespace_url(namespace))
                        .map(DomString::from);
                    vec![
                        Argument::Text(attribute.local_name.clone()),
                        Argument::Null,
                        Argument::Text(attribute.value.clone()),
                        Argument::text(namespace),
                    ]
                })
                .collect(),
            None => Vec::new(),
        };
        (attributes, document.is_connected(element))
    };
    let units = attributes
        .iter()
        .flatten()
        .map(Argument::units)
        .fold(0, usize::saturating_add);
    spend_units(agent, units)?;
    for arguments in attributes {
        enqueue_callback(agent, scope, host, element, ATTRIBUTE_CHANGED, arguments)?;
    }
    if connected {
        enqueue_callback(agent, scope, host, element, CONNECTED, Vec::new())?;
    }
    let (constructor, disable_shadow, registry) = {
        let mut custom = host.custom_elements.borrow_mut();
        let Some(found) = custom.definitions.get_mut(definition) else {
            return Ok(());
        };
        found.construction_stack.push(Some(element));
        (
            local(agent, scope, &found.constructor),
            found.disable_shadow,
            found.registry,
        )
    };
    // Die Registry des Elements ist die seines Dokuments; sonst hätte es
    // keine Definition gefunden.
    let previous = set_active(agent, host, constructor, registry);
    let result = construct_for_upgrade(agent, scope, host, element, constructor, disable_shadow);
    restore_active(agent, host, constructor, previous);
    if let Some(found) = host
        .custom_elements
        .borrow_mut()
        .definitions
        .get_mut(definition)
    {
        found.construction_stack.pop();
    }
    if let Err(abrupt) = result {
        let freed = {
            let mut document = host.document.borrow_mut();
            document.set_custom_element_definition(element, None);
            document.forget_form_associated(element)
        };
        charge_data_change(host, freed, 0)?;
        host.custom_elements.borrow_mut().reactions.remove(&element);
        return Err(abrupt);
    }
    // Schritte 10 und 11; der Besitzer folgt erst aus dem Zustand *custom*.
    let (owner, disabled, work) = {
        let mut document = host.document.borrow_mut();
        document.set_custom_element_state(element, CustomElementState::Custom);
        let (owner, disabled) = document.settle_form_associated(element);
        (owner, disabled, document.take_form_associated_work())
    };
    spend_nodes(agent, usize::try_from(work).unwrap_or(usize::MAX))?;
    if let Some(form) = owner {
        let arguments = vec![Argument::Node(form)];
        enqueue_callback(agent, scope, host, element, FORM_ASSOCIATED, arguments)?;
    }
    if disabled {
        let arguments = vec![Argument::Bool(true)];
        enqueue_callback(agent, scope, host, element, FORM_DISABLED, arguments)?;
    }
    Ok(())
}

/// Der Teil von *upgrade an element*, der Ausnahmen werfen kann: das
/// Shadow-Verbot, *precustomized* und *construct* mit `C`, dessen Ergebnis
/// das Element selbst sein muss.
fn construct_for_upgrade(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    element: NodeId,
    constructor: Local<'_>,
    disable_shadow: bool,
) -> Completion<()> {
    let realm = function_realm(agent, constructor, host.node_realm(element));
    {
        let mut document = host.document.borrow_mut();
        if disable_shadow && document.shadow_root(element).is_some() {
            drop(document);
            return Err(not_supported(
                agent,
                scope,
                realm,
                "Die Definition verbietet einen Shadow Root.",
            ));
        }
        document.set_custom_element_state(element, CustomElementState::Precustomized);
    }
    let result = construct_callback(agent, scope, host, realm, constructor)?;
    let same = {
        let wrappers = host.wrappers.borrow();
        let heap = agent.heap();
        wrappers
            .get(&element)
            .is_some_and(|handle| same_value(heap, heap.get_persistent(handle), heap.get(result)))
    };
    if same {
        Ok(())
    } else {
        Err(throw_type_error(agent))
    }
}

/// *construct* einer `CustomElementConstructor` ohne Argumente (WebIDL,
/// Abschnitt 3.12) mit *clean up after running a callback*: Das Ergebnis
/// muss ein `HTMLElement` sein.
fn construct_callback<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    host: &Rc<WindowHost>,
    realm: RealmId,
    constructor: Local<'_>,
) -> Completion<Local<'s>> {
    let result = construct(agent, scope, realm, constructor, &[], None);
    // Eine Ausnahme des Konstruktors geht vor einer aus den Mikroaufgaben.
    let exception = match result {
        Err(Abrupt::Throw) => agent.take_exception_value(scope, realm)?,
        _ => None,
    };
    clean_up_after_callback(agent, scope, host, realm)?;
    if let Some(value) = exception {
        return Err(agent.throw_value(value));
    }
    let result = result?;
    if !implements(agent, result, &HTML_ELEMENT) {
        return Err(throw_type_error(agent));
    }
    Ok(result)
}

/// [HTMLConstructor] (HTML, Abschnitt 3.2.3) für das Schnittstellenobjekt
/// von `interface`: ein neues Element für `new C()` oder beim Upgrade das
/// Element, für das der Konstruktor läuft.
pub(crate) fn html_constructor<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    interface: &'static Interface,
) -> Completion<Local<'s>> {
    let host = window_host(agent)?;
    // Schritt 1, auch für einen Aufruf ohne `new`.
    let Some(new_target) = call.new_target else {
        return Err(throw_type_error(agent));
    };
    {
        let heap = agent.heap();
        if same_value(heap, heap.get(new_target), heap.get(call.function)) {
            return Err(throw_type_error(agent));
        }
    }
    // Schritte 2 und 3.
    let Some(document) = document_of_realm(&host, call.realm) else {
        return Err(throw_type_error(agent));
    };
    let registry = active_registry(agent, &host, new_target).unwrap_or(document);
    let Some(definition) = definition_with_constructor(agent, &host, registry, new_target)? else {
        return Err(throw_type_error(agent));
    };
    // Schritte 4 und 5.
    let (name, local_name, empty, form_associated) = {
        let custom = host.custom_elements.borrow();
        let Some(found) = custom.definitions.get(definition) else {
            return Err(throw_type_error(agent));
        };
        (
            found.name.clone(),
            found.local_name.clone(),
            found.construction_stack.is_empty(),
            found.makes_form_associated(),
        )
    };
    let is = if name == local_name {
        if !std::ptr::eq(interface, &HTML_ELEMENT) {
            return Err(throw_type_error(agent));
        }
        None
    } else {
        if !std::ptr::eq(html_interface(&local_name), interface) {
            return Err(throw_type_error(agent));
        }
        Some(name)
    };
    // Schritt 6: `new C()` legt ein neues Element im Dokument des Fensters
    // an.
    if empty {
        let node = {
            let mut store = host.document.borrow_mut();
            let node = store.in_document(document, |store| {
                store.create_element(Some(Namespace::Html), local_name, Vec::new())
            });
            store.set_custom_element_state(node, CustomElementState::Custom);
            store.set_custom_element_definition(node, u32::try_from(definition).ok());
            store.set_is_value(node, is);
            // Neu, ohne Eltern und Attribute: ohne Besitzer, nicht
            // abgeschaltet.
            if form_associated {
                store.make_form_associated(node);
            }
            node
        };
        host.charge_growth()?;
        return wrap_new(agent, scope, call, &host, interface, node);
    }
    // Schritte 7 bis 13: beim Upgrade das Element zuoberst im
    // *construction stack*.
    let prototype = new_target_prototype(agent, scope, call, interface)?;
    let last = host
        .custom_elements
        .borrow()
        .definitions
        .get(definition)
        .and_then(|found| found.construction_stack.last().copied());
    let Some(Some(element)) = last else {
        return Err(throw_type_error(agent));
    };
    let wrapper = wrap(agent, scope, &host, element)?;
    set_prototype_of(agent, wrapper, Some(prototype))?;
    if let Some(top) = host
        .custom_elements
        .borrow_mut()
        .definitions
        .get_mut(definition)
        .and_then(|found| found.construction_stack.last_mut())
    {
        *top = None;
    }
    Ok(wrapper)
}

/// *create an element* (DOM, Abschnitt 4.9) mit *synchronous custom
/// elements flag* für `createElement()` und `createElementNS()`: in
/// `document`, mit der Registry des Dokuments. Gibt den Wrapper zurück.
#[allow(clippy::too_many_arguments)]
pub(crate) fn create_element<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    host: &Rc<WindowHost>,
    document: NodeId,
    namespace: Option<Namespace>,
    prefix: Option<DomString>,
    local_name: DomString,
    is: Option<DomString>,
) -> Completion<Local<'s>> {
    let node = create_element_node(
        agent, scope, host, call.realm, document, namespace, prefix, local_name, is,
    )?;
    wrap(agent, scope, host, node)
}

/// *create an element* mit *synchronous custom elements flag* für
/// [`create_element`] und den Parser ([`create_parser_element`]). Ein
/// NotSupportedError, weil der Konstruktor kein passendes Element gab,
/// entsteht in `realm`, dem Realm des Aufrufers. Scheitert der Konstruktor
/// eines autonomen Custom Element, bekommt das Ersatzelement gleich seinen
/// Wrapper als `HTMLUnknownElement`.
#[allow(clippy::too_many_arguments)]
fn create_element_node(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    realm: RealmId,
    document: NodeId,
    namespace: Option<Namespace>,
    prefix: Option<DomString>,
    local_name: DomString,
    is: Option<DomString>,
) -> Completion<NodeId> {
    let found =
        host.custom_elements
            .borrow()
            .look_up(document, namespace, &local_name, is.as_ref());
    let Some(definition) = found else {
        let node = host.document.borrow_mut().in_document(document, |store| {
            let node = store.create_element_ns(namespace, prefix, local_name, Vec::new());
            store.set_is_value(node, is);
            node
        });
        // Mit dem Fragment eines `template`.
        host.charge_growth()?;
        return Ok(node);
    };
    let (autonomous, constructor) = {
        let custom = host.custom_elements.borrow();
        let Some(found) = custom.definitions.get(definition) else {
            return Err(throw_type_error(agent));
        };
        (
            found.name == found.local_name,
            local(agent, scope, &found.constructor),
        )
    };
    let constructor_realm = function_realm(agent, constructor, realm);
    if !autonomous {
        // Ein *customized built-in element*: das Element mit seiner
        // Schnittstelle, dann gleich das Upgrade.
        let node = host.document.borrow_mut().in_document(document, |store| {
            let node = store.create_element_ns(namespace, prefix, local_name, Vec::new());
            store.set_is_value(node, is);
            node
        });
        host.charge_growth()?;
        match upgrade(agent, scope, host, node, definition) {
            Ok(()) => {}
            Err(Abrupt::Throw) => {
                report_exception(agent, scope, host, constructor_realm)?;
                host.document
                    .borrow_mut()
                    .set_custom_element_state(node, CustomElementState::Failed);
            }
            Err(abrupt) => return Err(abrupt),
        }
        return Ok(node);
    }
    let previous = set_active(agent, host, constructor, document);
    let result = construct_autonomous(
        agent,
        scope,
        host,
        constructor,
        (constructor_realm, realm),
        (document, &local_name, prefix.as_ref()),
    );
    restore_active(agent, host, constructor, previous);
    match result {
        Ok(element) => Ok(element),
        Err(Abrupt::Throw) => {
            report_exception(agent, scope, host, constructor_realm)?;
            let node = host.document.borrow_mut().in_document(document, |store| {
                let node = store.create_element_ns(namespace, prefix, local_name, Vec::new());
                store.set_custom_element_state(node, CustomElementState::Failed);
                node
            });
            host.charge_growth()?;
            wrap_as(agent, scope, host, node, &HTML_UNKNOWN_ELEMENT)?;
            Ok(node)
        }
        Err(abrupt) => Err(abrupt),
    }
}

/// *create an element*, Schritt 6.1: `C` im Realm `constructor_realm`
/// konstruieren und prüfen, ob das Ergebnis ein neues, leeres Element von
/// `document` mit dem Namen `local_name` ist; dann bekommt es das Präfix.
/// Ein NotSupportedError entsteht in `caller_realm`.
fn construct_autonomous(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    constructor: Local<'_>,
    (constructor_realm, caller_realm): (RealmId, RealmId),
    (document, local_name, prefix): (NodeId, &DomString, Option<&DomString>),
) -> Completion<NodeId> {
    let result = construct_callback(agent, scope, host, constructor_realm, constructor)?;
    let Some(element) = node_of(agent, scope, result) else {
        return Err(throw_type_error(agent));
    };
    let fits = {
        let store = host.document.borrow();
        store.attributes(element).is_empty()
            && store.first_child(element).is_none()
            && store.parent(element).is_none()
            && store.node_document(element) == Some(document)
            && store
                .element(element)
                .is_some_and(|data| data.local_name == *local_name)
    };
    if !fits {
        return Err(not_supported(
            agent,
            scope,
            caller_realm,
            "Der Konstruktor gab kein neues, leeres Element mit diesem Namen.",
        ));
    }
    let mut store = host.document.borrow_mut();
    store.set_element_prefix(element, prefix.cloned());
    store.set_is_value(element, None);
    Ok(element)
}

/// Ob die Definition eines Elements einen Shadow Root verbietet
/// (*disable shadow*): für `attachShadow()`, das nach der Definition für
/// Namen und *is value* des Elements sucht.
pub(crate) fn shadow_disabled(host: &WindowHost, element: NodeId) -> bool {
    let document = host.document.borrow();
    let Some(data) = document.element(element) else {
        return false;
    };
    let Some(registry) = document.node_document(element) else {
        return false;
    };
    let custom = host.custom_elements.borrow();
    custom
        .look_up(
            registry,
            data.namespace,
            &data.local_name,
            document.is_value(element),
        )
        .and_then(|index| custom.definitions.get(index))
        .is_some_and(|found| found.disable_shadow)
}

/// `attachInternals()`, Schritte 1 bis 4: Warum das Element kein
/// `ElementInternals` bekommt, wenn es einen *is value* hat, seine Registry
/// keine Definition für Namensraum und lokalen Namen ohne *is* hat oder
/// die Definition *disable internals* setzt; sonst `None`.
pub(crate) fn internals_refusal(host: &WindowHost, element: NodeId) -> Option<&'static str> {
    let document = host.document.borrow();
    if document.is_value(element).is_some() {
        return Some("Ein angepasstes eingebautes Element hat keine ElementInternals.");
    }
    let found = document.element(element).and_then(|data| {
        let registry = document.node_document(element)?;
        let custom = host.custom_elements.borrow();
        let index = custom.look_up(registry, data.namespace, &data.local_name, None)?;
        custom
            .definitions
            .get(index)
            .map(|definition| definition.disable_internals)
    });
    match found {
        None => Some("Für dieses Element gibt es keine Definition."),
        Some(true) => Some("Die Definition verbietet ElementInternals."),
        Some(false) => None,
    }
}

// CustomElementRegistry

static OBJECT: Builtin = interface_object("CustomElementRegistry", 0, illegal_constructor);

static OPERATIONS: [Builtin; 5] = [
    entry("define", 2, ce_reactions!(define)),
    entry("get", 1, get_constructor),
    entry("getName", 1, get_name),
    entry("whenDefined", 1, when_defined),
    entry("upgrade", 1, ce_reactions!(upgrade_root)),
];

/// Die Schnittstelle `CustomElementRegistry`; den Konstruktor für eigene
/// Registries gibt es mit 22e.
pub(crate) static CUSTOM_ELEMENT_REGISTRY: Interface = Interface {
    operations: &OPERATIONS,
    ..Interface::new("CustomElementRegistry", &OBJECT)
};

/// `customElements` am Fenster.
pub(crate) static CUSTOM_ELEMENTS_GETTER: Builtin =
    entry("get customElements", 0, get_custom_elements);

/// `customElements`: die Registry des Fensters, immer dieselbe.
fn get_custom_elements<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, window) = this_window(agent, scope, call)?;
    let document = window.document();
    let registry = associated(
        agent,
        scope,
        &host,
        document,
        Associated::CustomElementRegistry,
        &CUSTOM_ELEMENT_REGISTRY,
        &[],
    )?;
    host.custom_elements
        .borrow_mut()
        .registries
        .entry(document)
        .or_default();
    Ok(registry)
}

/// Was `define()` vom Konstruktor liest: die Rückrufe, die beobachteten
/// Attribute, *disable internals*, *disable shadow* und *form-associated*.
struct Read<'s> {
    callbacks: [Option<Local<'s>>; CALLBACKS],
    observed_attributes: Vec<DomString>,
    disable_internals: bool,
    disable_shadow: bool,
    form_associated: bool,
}

/// `define()`, Schritt 14.6 bis 14.10: liest Prototyp, Rückrufe,
/// `observedAttributes`, `disabledFeatures` und `formAssociated`, in
/// dieser Reihenfolge.
fn read_definition<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    constructor: Local<'_>,
) -> Completion<Read<'s>> {
    let prototype = get_named(agent, scope, constructor, "prototype")?;
    if !is_object(agent, prototype) {
        return Err(throw_type_error(agent));
    }
    let mut callbacks = [None; CALLBACKS];
    for (slot, name) in callbacks.iter_mut().zip(CALLBACK_NAMES) {
        let value = get_named(agent, scope, prototype, name)?;
        if !is_undefined(agent, value) {
            *slot = idl::to_callback_function(agent, scope, value, false)?;
        }
    }
    let mut observed_attributes = Vec::new();
    if callbacks
        .get(ATTRIBUTE_CHANGED)
        .is_some_and(Option::is_some)
    {
        let iterable = get_named(agent, scope, constructor, "observedAttributes")?;
        if !is_undefined(agent, iterable) {
            observed_attributes = idl::to_sequence(agent, scope, iterable, to_dom_string)?;
        }
    }
    let features = get_named(agent, scope, constructor, "disabledFeatures")?;
    let features = if is_undefined(agent, features) {
        Vec::new()
    } else {
        idl::to_sequence(agent, scope, features, to_dom_string)?
    };
    let disable_internals = features.iter().any(|feature| *feature == "internals");
    let disable_shadow = features.iter().any(|feature| *feature == "shadow");
    let form_associated = get_named(agent, scope, constructor, "formAssociated")?;
    let form_associated = idl::to_boolean(agent, form_associated);
    if form_associated {
        let form_slots = callbacks.iter_mut().skip(CALLBACK_NAMES.len());
        for (slot, name) in form_slots.zip(FORM_CALLBACK_NAMES) {
            let value = get_named(agent, scope, prototype, name)?;
            if !is_undefined(agent, value) {
                *slot = idl::to_callback_function(agent, scope, value, false)?;
            }
        }
    }
    Ok(Read {
        callbacks,
        observed_attributes,
        disable_internals,
        disable_shadow,
        form_associated,
    })
}

/// `define(name, constructor, options)`
fn define<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, _, registry) = this_associated(agent, scope, call, &CUSTOM_ELEMENT_REGISTRY)?;
    require_arguments(agent, call, 2)?;
    let name = call.argument(agent, scope, 0);
    let name = to_dom_string(agent, scope, name)?;
    let constructor = call.argument(agent, scope, 1);
    let Some(constructor) = idl::to_callback_function(agent, scope, constructor, false)? else {
        return Err(throw_type_error(agent));
    };
    let options = call.argument(agent, scope, 2);
    let extends = match idl::dictionary_member(agent, scope, options, "extends")? {
        Some(value) => Some(to_dom_string(agent, scope, value)?),
        None => None,
    };
    // Schritte 1 bis 4.
    if !is_constructor(agent, constructor) {
        return Err(throw_type_error(agent));
    }
    if !is_valid_custom_element_name(&name) {
        return Err(throw_dom_exception(
            agent,
            scope,
            call.realm,
            DomError::Syntax.name(),
            "Das ist kein gültiger Name für ein Custom Element.",
        ));
    }
    let (defined, running) = {
        let custom = host.custom_elements.borrow();
        custom
            .registries
            .get(&registry)
            .map_or((false, false), |found| {
                (found.names.contains_key(&name), found.running)
            })
    };
    if defined {
        return Err(not_supported(
            agent,
            scope,
            call.realm,
            "Diesen Namen gibt es schon.",
        ));
    }
    if definition_with_constructor(agent, &host, registry, constructor)?.is_some() {
        return Err(not_supported(
            agent,
            scope,
            call.realm,
            "Dieser Konstruktor ist schon definiert.",
        ));
    }
    // Schritte 5 bis 7.
    let local_name = match extends {
        Some(extends) => {
            if is_valid_custom_element_name(&extends)
                || std::ptr::eq(html_interface(&extends), &HTML_UNKNOWN_ELEMENT)
            {
                return Err(not_supported(
                    agent,
                    scope,
                    call.realm,
                    "Ein Custom Element kann nur ein Element aus HTML erweitern.",
                ));
            }
            extends
        }
        None => name.clone(),
    };
    if running {
        return Err(not_supported(
            agent,
            scope,
            call.realm,
            "Eine Definition läuft gerade.",
        ));
    }
    // Schritte 8 bis 14.
    host.custom_elements
        .borrow_mut()
        .registries
        .entry(registry)
        .or_default()
        .running = true;
    let read = read_definition(agent, scope, constructor);
    if let Some(found) = host
        .custom_elements
        .borrow_mut()
        .registries
        .get_mut(&registry)
    {
        found.running = false;
    }
    let read = read?;
    // Schritte 15 und 16: Die Definition bleibt, solange die Seite lebt,
    // ihre Namen zweimal: hier und im Spiegel für den Parser.
    let names = name.len().saturating_add(local_name.len());
    let bytes = read
        .observed_attributes
        .iter()
        .map(DomString::len)
        .fold(names.saturating_mul(2), usize::saturating_add);
    let bytes = u64::try_from(bytes)
        .unwrap_or(u64::MAX)
        .saturating_mul(2)
        .saturating_add(DEFINITION_BYTES);
    host.charge_dom_bytes(bytes)?;
    let definition = {
        let heap = agent.heap_mut();
        let callbacks = read
            .callbacks
            .map(|callback| callback.map(|value| heap.persist(value)));
        let constructor = heap.persist(constructor);
        let mut custom = host.custom_elements.borrow_mut();
        let index = custom.definitions.len();
        custom.definitions.push(Definition {
            registry,
            name: name.clone(),
            local_name: local_name.clone(),
            constructor,
            observed_attributes: read.observed_attributes.into_iter().collect(),
            callbacks,
            construction_stack: Vec::new(),
            form_associated: read.form_associated,
            disable_internals: read.disable_internals,
            disable_shadow: read.disable_shadow,
        });
        custom
            .registries
            .entry(registry)
            .or_default()
            .names
            .insert(name.clone(), index);
        index
    };
    {
        let mut document = host.document.borrow_mut();
        document.watch_custom_elements();
        document.add_custom_element_definition(registry, name.clone(), local_name.clone());
        if read.disable_shadow {
            document.disable_custom_element_shadow(registry, &name);
        }
    }
    // Schritt 17: *upgrade particular elements within a document*.
    let candidates = {
        let document = host.document.borrow();
        let is = (name != local_name).then_some(&name);
        measure(agent, |work| {
            document.upgrade_candidates(registry, &local_name, is, work)
        })?
    };
    for element in candidates {
        enqueue_upgrade(agent, scope, &host, element, definition)?;
    }
    // Schritt 18.
    let promise = host
        .custom_elements
        .borrow_mut()
        .registries
        .get_mut(&registry)
        .and_then(|found| found.when_defined.remove(&name));
    if let Some(promise) = promise {
        let value = local(agent, scope, &promise);
        agent.heap_mut().release(promise);
        resolve_new_promise(agent, scope, call.realm, value, constructor)?;
    }
    Ok(idl::undefined(agent, scope))
}

/// `get(name)`: der Konstruktor oder *undefined*.
fn get_constructor<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, _, registry) = this_associated(agent, scope, call, &CUSTOM_ELEMENT_REGISTRY)?;
    require_arguments(agent, call, 1)?;
    let name = call.argument(agent, scope, 0);
    let name = to_dom_string(agent, scope, name)?;
    let custom = host.custom_elements.borrow();
    let found = custom
        .registries
        .get(&registry)
        .and_then(|found| found.names.get(&name))
        .and_then(|&index| custom.definitions.get(index));
    Ok(match found {
        Some(found) => local(agent, scope, &found.constructor),
        None => idl::undefined(agent, scope),
    })
}

/// `getName(constructor)`: der Name oder *null*.
fn get_name<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, _, registry) = this_associated(agent, scope, call, &CUSTOM_ELEMENT_REGISTRY)?;
    require_arguments(agent, call, 1)?;
    let constructor = call.argument(agent, scope, 0);
    let Some(constructor) = idl::to_callback_function(agent, scope, constructor, false)? else {
        return Err(throw_type_error(agent));
    };
    let name =
        definition_with_constructor(agent, &host, registry, constructor)?.and_then(|index| {
            host.custom_elements
                .borrow()
                .definitions
                .get(index)
                .map(|found| found.name.clone())
        });
    match name {
        Some(name) => dom_string_value(agent, scope, &name),
        None => Ok(null(agent, scope)),
    }
}

/// `whenDefined(name)`: Jede Ausnahme wird ein abgelehntes Promise.
fn when_defined<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    match when_defined_steps(agent, scope, call) {
        Err(Abrupt::Throw) => {
            let reason = match agent.take_exception_value(scope, call.realm)? {
                Some(reason) => reason,
                None => idl::undefined(agent, scope),
            };
            promise_rejected_with(agent, scope, call.realm, reason)
        }
        result => result,
    }
}

fn when_defined_steps<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, _, registry) = this_associated(agent, scope, call, &CUSTOM_ELEMENT_REGISTRY)?;
    require_arguments(agent, call, 1)?;
    let name = call.argument(agent, scope, 0);
    let name = to_dom_string(agent, scope, name)?;
    if !is_valid_custom_element_name(&name) {
        return Err(throw_dom_exception(
            agent,
            scope,
            call.realm,
            DomError::Syntax.name(),
            "Das ist kein gültiger Name für ein Custom Element.",
        ));
    }
    let (constructor, waiting) = {
        let custom = host.custom_elements.borrow();
        let found = custom.registries.get(&registry);
        let constructor = found
            .and_then(|found| found.names.get(&name))
            .and_then(|&index| custom.definitions.get(index))
            .map(|definition| local(agent, scope, &definition.constructor));
        let waiting = found
            .and_then(|found| found.when_defined.get(&name))
            .map(|promise| local(agent, scope, promise));
        (constructor, waiting)
    };
    if let Some(constructor) = constructor {
        return promise_resolved_with(agent, scope, call.realm, constructor);
    }
    if let Some(promise) = waiting {
        return Ok(promise);
    }
    let bytes = u64::try_from(name.len())
        .unwrap_or(u64::MAX)
        .saturating_mul(2)
        .saturating_add(DEFINITION_BYTES);
    host.charge_dom_bytes(bytes)?;
    let promise = new_promise(agent, scope, host.node_realm(registry))?;
    let handle = agent.heap_mut().persist(promise);
    host.custom_elements
        .borrow_mut()
        .registries
        .entry(registry)
        .or_default()
        .when_defined
        .insert(name, handle);
    Ok(promise)
}

/// `upgrade(root)`: *try to upgrade* für jedes Element ab `root` mit
/// Shadow Trees, dessen Registry diese ist.
fn upgrade_root<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, _, registry) = this_associated(agent, scope, call, &CUSTOM_ELEMENT_REGISTRY)?;
    require_arguments(agent, call, 1)?;
    let root = call.argument(agent, scope, 0);
    let root = node_argument(agent, scope, root)?;
    let elements = {
        let document = host.document.borrow();
        measure(agent, |work| document.shadow_including_elements(root, work))?
    };
    for element in elements {
        let same = host.document.borrow().node_document(element) == Some(registry);
        if same {
            try_upgrade(agent, scope, &host, element)?;
        }
    }
    Ok(idl::undefined(agent, scope))
}
