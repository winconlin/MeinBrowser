//! Slots (DOM Standard, Abschnitte 4.2.2 und 4.3; HTML, Abschnitt
//! 4.12.4): die Operationen von `HTMLSlotElement`, `assignedSlot` aus dem
//! Mixin Slottable und das Ereignis `slotchange`.
//!
//! ```webidl
//! [Exposed=Window]
//! interface HTMLSlotElement : HTMLElement {
//!   [HTMLConstructor] constructor();
//!   [CEReactions] attribute DOMString name;
//!   sequence<Node> assignedNodes(optional AssignedNodesOptions options = {});
//!   sequence<Element> assignedElements(optional AssignedNodesOptions options = {});
//!   undefined assign((Element or Text)... nodes);
//! };
//! dictionary AssignedNodesOptions {
//!   boolean flatten = false;
//! };
//! interface mixin Slottable {
//!   readonly attribute HTMLSlotElement? assignedSlot;
//! };
//! Element includes Slottable;
//! Text includes Slottable;
//! ```
//!
//! Die Zuordnung hält `mb-dom` (`slots.rs`). Was sie dort besucht, zählt
//! das Dokument mit; bezahlt wird es nach jeder Änderung
//! ([`queue_slot_changes`]) und in den Gettern hier. Gemeldete Slots
//! sammelt das Dokument; die Mikroaufgabe der Mutation Observer
//! ([`notify_mutation_observers`]) feuert an jedem `slotchange`. Mutation
//! Observer selbst gibt es noch nicht, die Mikroaufgabe hat also nur
//! diese Arbeit. Ihr Wert in der Warteschlange ist *undefined*, den
//! `queueMicrotask` nie einreiht. Der Konstruktor fehlt mit den Custom
//! Elements (22c).

#![forbid(unsafe_code)]

use mb_js::agent::{Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::heap::{Local, Scope};
use mb_js::operations::create_array_from_list;
use mb_js::platform::{Attribute, Interface, idl, implements, throw_type_error};

use super::character_data::TEXT;
use super::element::ELEMENT;
use super::event_target::fire_event;
use super::html_element::HTML_SLOT_ELEMENT;
use super::node::{node_of, this_node, wrap, wrap_option};
use super::{entry, spend_nodes};
use crate::script::host::{WindowHost, window_host};

static ELEMENT_ASSIGNED_SLOT_GETTER: Builtin =
    entry("get assignedSlot", 0, get_assigned_slot::<true>);
static TEXT_ASSIGNED_SLOT_GETTER: Builtin =
    entry("get assignedSlot", 0, get_assigned_slot::<false>);

/// `assignedSlot` an `Element`.
pub(crate) static ELEMENT_SLOTTABLE: [Attribute; 1] = [Attribute::readonly(
    "assignedSlot",
    &ELEMENT_ASSIGNED_SLOT_GETTER,
)];

/// `assignedSlot` an `Text`.
pub(crate) static TEXT_SLOTTABLE: [Attribute; 1] = [Attribute::readonly(
    "assignedSlot",
    &TEXT_ASSIGNED_SLOT_GETTER,
)];

/// Die Operationen von `HTMLSlotElement`.
pub(crate) static SLOT_OPERATIONS: [Builtin; 3] = [
    entry("assignedNodes", 0, assigned_nodes::<false>),
    entry("assignedElements", 0, assigned_nodes::<true>),
    entry("assign", 0, assign),
];

/// Bezahlt, was die Slot-Zuordnung seit dem letzten Mal besucht hat.
fn spend_slot_work(agent: &Agent, host: &WindowHost) -> Completion<()> {
    let work = host.document.borrow().take_slot_work();
    spend_nodes(agent, usize::try_from(work).unwrap_or(usize::MAX))
}

/// Nach einer Änderung am Baum oder an Attributen: Hat sie Slots gemeldet
/// (*signal a slot change*) und steht die Mikroaufgabe noch nicht an,
/// kommt sie in die Warteschlange (*queue a mutation observer microtask*).
/// Danach bezahlt es die Zuordnung.
pub(crate) fn queue_slot_changes(
    agent: &mut Agent,
    scope: &Scope,
    host: &WindowHost,
) -> Completion<()> {
    let first = host
        .document
        .borrow_mut()
        .queue_mutation_observer_microtask();
    if let Some(slot) = first {
        let realm = host.node_realm(slot);
        let undefined = idl::undefined(agent, scope);
        if let Err(abrupt) = agent.enqueue_host_job(scope, realm, undefined) {
            // Ohne Mikroaufgabe feuert nichts; die Meldungen verfallen,
            // damit die nächste sie wieder einreiht.
            drop(host.document.borrow_mut().take_signal_slots());
            return Err(abrupt);
        }
    }
    spend_slot_work(agent, host)
}

/// *notify mutation observers*, soweit es sie gibt: `slotchange` an jedem
/// gemeldeten Slot, mit `bubbles`.
pub(crate) fn notify_mutation_observers(agent: &mut Agent, scope: &Scope) -> Completion<()> {
    let host = window_host(agent)?;
    let slots = host.document.borrow_mut().take_signal_slots();
    for slot in slots {
        let target = wrap(agent, scope, &host, slot)?;
        fire_event(
            agent,
            scope,
            &host,
            target,
            "slotchange",
            true,
            false,
            false,
        )?;
    }
    Ok(())
}

/// `assignedSlot`: *find a slot* mit *open*.
fn get_assigned_slot<'s, const ELEMENT_THIS: bool>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let interface: &'static Interface = if ELEMENT_THIS { &ELEMENT } else { &TEXT };
    let (host, node) = this_node(agent, scope, call, interface)?;
    let slot = host.document.borrow().find_a_slot(node, true);
    spend_slot_work(agent, &host)?;
    wrap_option(agent, scope, &host, slot)
}

/// `assignedNodes()` und, mit `ELEMENTS`, `assignedElements()`: ohne
/// `flatten` die *assigned nodes*, sonst *find flattened slottables*.
fn assigned_nodes<'s, const ELEMENTS: bool>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, slot) = this_node(agent, scope, call, &HTML_SLOT_ELEMENT)?;
    let options = call.argument(agent, scope, 0);
    let flatten = match idl::dictionary_member(agent, scope, options, "flatten")? {
        Some(flatten) => idl::to_boolean(agent, flatten),
        None => false,
    };
    let nodes = {
        let document = host.document.borrow();
        let mut nodes = if flatten {
            document.find_flattened_slottables(slot)
        } else {
            document.assigned_nodes(slot)
        };
        if ELEMENTS {
            nodes.retain(|&node| document.element(node).is_some());
        }
        nodes
    };
    spend_slot_work(agent, &host)?;
    spend_nodes(agent, nodes.len())?;
    let mut values = Vec::with_capacity(nodes.len());
    for node in nodes {
        values.push(wrap(agent, scope, &host, node)?);
    }
    create_array_from_list(agent, scope, call.realm, &values)
}

/// `assign(...nodes)`: Jedes Argument muss ein `Element` oder `Text` sein,
/// sonst wirft es vor jeder Änderung einen TypeError.
fn assign<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, slot) = this_node(agent, scope, call, &HTML_SLOT_ELEMENT)?;
    spend_nodes(agent, call.arguments.len())?;
    let mut nodes = Vec::with_capacity(call.arguments.len());
    for &argument in call.arguments {
        let slottable = implements(agent, argument, &ELEMENT) || implements(agent, argument, &TEXT);
        match node_of(agent, scope, argument) {
            Some(node) if slottable => nodes.push(node),
            _ => return Err(throw_type_error(agent)),
        }
    }
    host.document
        .borrow_mut()
        .assign_slot_manually(slot, &nodes);
    queue_slot_changes(agent, scope, &host)?;
    Ok(idl::undefined(agent, scope))
}
