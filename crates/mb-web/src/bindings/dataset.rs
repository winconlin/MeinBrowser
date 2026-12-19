//! `dataset` und `DOMStringMap` (HTML Standard, Abschnitt 3.2.6.6):
//!
//! ```webidl
//! [Exposed=Window, LegacyOverrideBuiltIns]
//! interface DOMStringMap {
//!   getter DOMString (DOMString name);
//!   [CEReactions] setter undefined (DOMString name, DOMString value);
//!   [CEReactions] deleter undefined (DOMString name);
//! };
//! interface mixin HTMLOrSVGElement {
//!   [SameObject] readonly attribute DOMStringMap dataset;
//! };
//! ```
//!
//! Die Namen sind die Attribute ohne Namensraum, die mit `data-` beginnen,
//! umgeschrieben in [`mb_dom::dataset`]. Ein `DOMStringMap` gehört zu
//! einem Element ([`associated`]) und hat keine eigenen Daten; jeder
//! Zugriff liest und schreibt die Attribute. `dataset` steht nur an
//! `HTMLElement`: SVG- und MathML-Elemente haben hier noch keine eigenen
//! Schnittstellen.

#![forbid(unsafe_code)]

use mb_dom::dataset;
use mb_js::agent::{Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::heap::{Local, Scope};
use mb_js::platform::{Interface, Named, illegal_constructor};

use super::associated::{Associated, associated, owner_of};
use super::attributes::{attribute_value_of, remove_attribute_value_of, set_attribute_value_of};
use super::custom_elements::with_reactions_around;
use super::element::HTML_ELEMENT;
use super::node::this_node;
use super::{
    dom_string_value, entry, interface_object, spend_nodes, spend_units, throw_dom_error,
    to_dom_string,
};
use crate::script::host::window_host;

static MAP_OBJECT: Builtin = interface_object("DOMStringMap", 0, illegal_constructor);

static NAMED: Named = Named {
    names: supported_names,
    getter: named_value,
    setter: Some(set_named),
    deleter: Some(delete_named),
    unenumerable: false,
    override_builtins: true,
};

/// Die Schnittstelle `DOMStringMap`.
pub(crate) static DOM_STRING_MAP: Interface = Interface {
    named: Some(&NAMED),
    ..Interface::new("DOMStringMap", &MAP_OBJECT)
};

/// Der Getter von `dataset` an `HTMLElement`.
pub(crate) static DATASET_GETTER: Builtin = entry("get dataset", 0, get_dataset);

fn get_dataset<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &HTML_ELEMENT)?;
    associated(
        agent,
        scope,
        &host,
        node,
        Associated::Dataset,
        &DOM_STRING_MAP,
        &[],
    )
}

/// Die Namen in der Reihenfolge der Attribute; bezahlt mit ihrer Zahl und
/// der Länge ihrer Namen.
fn supported_names(agent: &mut Agent, scope: &Scope, map: Local<'_>) -> Completion<Vec<Vec<u16>>> {
    let element = owner_of(agent, scope, map)?;
    let host = window_host(agent)?;
    let document = host.document.borrow();
    let attributes = document.attributes(element);
    spend_nodes(agent, attributes.len())?;
    let units = attributes.iter().fold(0usize, |sum, attribute| {
        sum.saturating_add(attribute.local_name.len())
    });
    spend_units(agent, units)?;
    Ok(attributes
        .iter()
        .filter(|attribute| attribute.namespace.is_none())
        .filter_map(|attribute| dataset::property_name(&attribute.local_name))
        .map(|name| name.code_units().collect())
        .collect())
}

/// Der Wert zu `name`, wenn das Attribut dazu da ist und `name` wirklich
/// sein Name in `dataset` ist.
fn named_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    map: Local<'_>,
    name: &[u16],
) -> Completion<Option<Local<'s>>> {
    let element = owner_of(agent, scope, map)?;
    let host = window_host(agent)?;
    spend_units(agent, name.len())?;
    if !dataset::round_trips(name) {
        return Ok(None);
    }
    let local_name = dataset::attribute_name(name);
    match attribute_value_of(agent, &host, element, &local_name)? {
        Some(value) => dom_string_value(agent, scope, &value).map(Some),
        None => Ok(None),
    }
}

/// Der Setter mit [CEReactions]: setzt `data-…` auf den Wert als
/// `DOMString`.
fn set_named(
    agent: &mut Agent,
    scope: &Scope,
    map: Local<'_>,
    name: &[u16],
    value: Local<'_>,
) -> Completion<()> {
    let element = owner_of(agent, scope, map)?;
    let host = window_host(agent)?;
    let realm = host.node_realm(element);
    with_reactions_around(agent, scope, realm, |agent| {
        let value = to_dom_string(agent, scope, value)?;
        spend_units(agent, name.len())?;
        let local_name = match dataset::checked_attribute_name(name) {
            Ok(local_name) => local_name,
            Err(error) => return Err(throw_dom_error(agent, scope, realm, error)),
        };
        set_attribute_value_of(agent, scope, &host, element, local_name, value)
    })
}

/// Der Deleter mit [CEReactions]: entfernt `data-…`.
fn delete_named(agent: &mut Agent, scope: &Scope, map: Local<'_>, name: &[u16]) -> Completion<()> {
    let element = owner_of(agent, scope, map)?;
    let host = window_host(agent)?;
    let realm = host.node_realm(element);
    with_reactions_around(agent, scope, realm, |agent| {
        spend_units(agent, name.len())?;
        let local_name = dataset::attribute_name(name);
        remove_attribute_value_of(agent, scope, &host, element, &local_name)
    })
}
