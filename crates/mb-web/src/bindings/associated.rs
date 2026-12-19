//! Objekte, die zu einem Element gehören und mit [SameObject] immer
//! dieselben sind: `attributes` (`NamedNodeMap`), die `DOMTokenList` von
//! `classList` und Verwandten, `dataset` (`DOMStringMap`) und `validity`
//! (`ValidityState`), das `ElementInternals` aus `attachInternals()` mit
//! seinem `CustomStateSet` (`states`), dazu
//! `location`, `history` und `implementation` eines Dokuments und
//! `customElements` des Fensters an seinem Dokument.
//!
//! Der Host hält zu jedem Paar aus Element und Art genau einen Wrapper,
//! so lange wie die Wrapper der Knoten. Platz 0 des Objekts ist der
//! Wrapper seines Elements; so findet ein Binding das Element, und der
//! Garbage Collector hält es. Jedes neue Objekt zählt gegen
//! [`crate::DOM_BYTES`].

#![forbid(unsafe_code)]

use mb_dom::NodeId;
use mb_js::agent::{Agent, Completion};
use mb_js::builtin::BuiltinCall;
use mb_js::heap::{Local, Scope};
use mb_js::platform::{Interface, create_platform_object, slot, this_object, throw_type_error};

use super::node::{node_of, wrap};
use crate::script::host::{WindowHost, window_host};

/// So viele Bytes zählt ein neues Objekt gegen [`crate::DOM_BYTES`]:
/// Wrapper, Eintrag und Schlüssel, großzügig gerundet. Festgelegt von
/// diesem Browser.
const ASSOCIATED_BYTES: u64 = 128;

/// Welches Objekt eines Elements.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Associated {
    /// `attributes`
    Attributes,
    /// Eine `DOMTokenList`, mit der Nummer ihrer Art in
    /// [`super::token_list`].
    TokenList(u8),
    /// `dataset`
    Dataset,
    /// Das `Location`-Objekt des Fensters, am Dokumentknoten.
    Location,
    /// `implementation` eines Dokuments.
    Implementation,
    /// Das `History`-Objekt eines Dokuments.
    History,
    /// `validity` (`ValidityState`) eines Formularelements.
    Validity,
    /// `customElements` eines Fensters, am Knoten seines Dokuments
    /// ([`super::custom_elements`]).
    CustomElementRegistry,
    /// Das `ElementInternals` eines Custom Element (*attached internals*,
    /// [`super::element_internals`]).
    ElementInternals,
    /// `states` (`CustomStateSet`) seines `ElementInternals`.
    CustomStateSet,
}

/// Das Objekt `kind` von `element` mit der Schnittstelle `interface`:
/// beim ersten Mal neu, mit dem Wrapper des Elements in Platz 0 und
/// `extra` dahinter, danach immer dasselbe.
pub(crate) fn associated<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    host: &WindowHost,
    element: NodeId,
    kind: Associated,
    interface: &'static Interface,
    extra: &[Local<'_>],
) -> Completion<Local<'s>> {
    if let Some(handle) = host.associated.borrow().get(&(element, kind)) {
        let heap = agent.heap();
        return Ok(heap.local(scope, heap.get_persistent(handle)));
    }
    host.charge_dom_bytes(ASSOCIATED_BYTES)?;
    let realm = host.node_realm(element);
    let owner = wrap(agent, scope, host, element)?;
    let mut slots = Vec::with_capacity(extra.len().saturating_add(1));
    slots.push(owner);
    slots.extend_from_slice(extra);
    let object = create_platform_object(agent, scope, realm, interface, &slots)?;
    let handle = agent.heap_mut().persist(object);
    host.associated.borrow_mut().insert((element, kind), handle);
    Ok(object)
}

/// Das Element eines solchen Objekts.
pub(crate) fn owner_of(agent: &mut Agent, scope: &Scope, object: Local<'_>) -> Completion<NodeId> {
    let owner = slot(agent, scope, object, 0);
    node_of(agent, scope, owner).ok_or_else(|| throw_type_error(agent))
}

/// `this` als Objekt von `interface`, mit Host, Objekt und Element.
pub(crate) fn this_associated<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    interface: &'static Interface,
) -> Completion<(std::rc::Rc<WindowHost>, Local<'s>, NodeId)> {
    let this = this_object(agent, scope, call, interface)?;
    let element = owner_of(agent, scope, this)?;
    Ok((window_host(agent)?, this, element))
}
