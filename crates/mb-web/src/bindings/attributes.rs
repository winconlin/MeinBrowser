//! Die Attribute an `Element` (DOM Standard, Abschnitt 4.9):
//!
//! ```webidl
//! partial interface Element {
//!   [CEReactions] attribute DOMString id;
//!   [CEReactions] attribute DOMString className;
//!   boolean hasAttributes();
//!   sequence<DOMString> getAttributeNames();
//!   DOMString? getAttribute(DOMString qualifiedName);
//!   DOMString? getAttributeNS(DOMString? namespace, DOMString localName);
//!   [CEReactions] undefined setAttribute(DOMString qualifiedName, DOMString value);
//!   [CEReactions] undefined setAttributeNS(DOMString? namespace, DOMString qualifiedName, DOMString value);
//!   [CEReactions] undefined removeAttribute(DOMString qualifiedName);
//!   [CEReactions] undefined removeAttributeNS(DOMString? namespace, DOMString localName);
//!   [CEReactions] boolean toggleAttribute(DOMString qualifiedName, optional boolean force);
//!   boolean hasAttribute(DOMString qualifiedName);
//!   boolean hasAttributeNS(DOMString? namespace, DOMString localName);
//! };
//! ```
//!
//! Die Algorithmen liegen in mb-dom (`attributes.rs`), die Prüfung von
//! Namen dort in `node_api.rs`. Ohne `Attr` und `NamedNodeMap` gibt es
//! `attributes`, `getAttributeNode` und Verwandte noch nicht; ohne Trusted
//! Types gilt jeder Wert, wie er kommt.
//!
//! Suchen kostet aus der Quote wie ein Durchlauf über so viele Knoten, wie
//! das Element Attribute hat; ein neues Attribut zählt gegen `DOM_BYTES`
//! mit [`mb_dom::ATTRIBUTE_UNITS`] und seinen Codeeinheiten, ein geänderter
//! Wert mit dem Unterschied, und ein entferntes gibt frei, was es belegte.

#![forbid(unsafe_code)]

use std::rc::Rc;

use mb_base::DomString;
use mb_dom::{
    ATTRIBUTE_UNITS, Attribute, DomError, NameContext, Namespace, NodeId, attribute_units,
    is_valid_attribute_local_name, validate_and_extract,
};
use mb_js::agent::{Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::heap::{Local, Scope};
use mb_js::operations::create_array_from_list;
use mb_js::platform::idl;

use super::document::intern_namespace;
use super::element::ELEMENT;
use super::event_handlers;
use super::node::{charge_data_change, finish_mutation, this_node};
use super::{
    boolean, dom_string_value, entry, measure, nullable_string, require_arguments, spend_nodes,
    spend_units, throw_dom_error, to_dom_string, to_nullable_dom_string,
};
use crate::script::host::WindowHost;

pub(crate) static ID_GETTER: Builtin = entry("get id", 0, get_id);
pub(crate) static ID_SETTER: Builtin = entry("set id", 1, set_id);
pub(crate) static CLASS_NAME_GETTER: Builtin = entry("get className", 0, get_class_name);
pub(crate) static CLASS_NAME_SETTER: Builtin = entry("set className", 1, set_class_name);

/// Die Bytes, die ein Attribut mit `units` Codeeinheiten belegt.
fn attribute_bytes(units: usize) -> u64 {
    u64::try_from(units.saturating_add(ATTRIBUTE_UNITS))
        .unwrap_or(u64::MAX)
        .saturating_mul(2)
}

/// *get an attribute by name*: die Stelle des Attributs, nach dem Namen,
/// den [`mb_dom::Document::attribute_lookup_name`] daraus macht. Die Suche
/// bezahlt sich aus der Quote.
fn find_by_name(
    agent: &Agent,
    host: &WindowHost,
    node: NodeId,
    qualified_name: &DomString,
) -> Completion<(DomString, Option<usize>)> {
    let document = host.document.borrow();
    let name = document.attribute_lookup_name(node, qualified_name);
    let index = measure(agent, |work| {
        document.find_attribute_by_name(node, &name, work)
    })?;
    Ok((name, index))
}

/// *get an attribute by namespace and local name*, aus der Quote bezahlt.
fn find_by_namespace(
    agent: &Agent,
    host: &WindowHost,
    node: NodeId,
    namespace: Option<&DomString>,
    local_name: &DomString,
) -> Completion<Option<usize>> {
    let document = host.document.borrow();
    measure(agent, |work| {
        document.find_attribute_by_namespace(node, namespace, local_name, work)
    })
}

/// Der Wert des Attributs an der Stelle `index`.
fn value_at(host: &WindowHost, node: NodeId, index: Option<usize>) -> Option<DomString> {
    let document = host.document.borrow();
    index.and_then(|index| {
        document
            .attributes(node)
            .get(index)
            .map(|attribute| attribute.value.clone())
    })
}

/// *change an attribute*: zählt den Unterschied der Werte und ändert dann.
/// Danach die Schritte für Handler aus Attributen
/// ([`event_handlers::attribute_changed`]), wie auch beim Anhängen und
/// Entfernen.
fn change(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    node: NodeId,
    index: usize,
    value: DomString,
) -> Completion<()> {
    let old = value_at(host, node, Some(index)).map_or(0, |old| old.len());
    charge_data_change(host, old, value.len())?;
    let name = {
        let mut document = host.document.borrow_mut();
        document.change_attribute(node, index, value.clone());
        document
            .attributes(node)
            .get(index)
            .map(|attribute| (attribute.namespace, attribute.local_name.clone()))
    };
    if let Some((namespace, local_name)) = name {
        event_handlers::attribute_changed(
            agent,
            scope,
            host,
            node,
            namespace,
            &local_name,
            Some(&value),
        )?;
    }
    finish_mutation(agent, scope, host)
}

/// *append an attribute*: bezahlt das neue Attribut und hängt es an.
fn append(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    node: NodeId,
    attribute: Attribute,
) -> Completion<()> {
    host.charge_dom_bytes(attribute_bytes(attribute_units(&attribute)))?;
    let (namespace, local_name, value) = (
        attribute.namespace,
        attribute.local_name.clone(),
        attribute.value.clone(),
    );
    host.document.borrow_mut().append_attribute(node, attribute);
    event_handlers::attribute_changed(
        agent,
        scope,
        host,
        node,
        namespace,
        &local_name,
        Some(&value),
    )?;
    finish_mutation(agent, scope, host)
}

/// *remove an attribute*: entfernt und gibt frei, was es belegte. Die
/// Attribute dahinter rücken auf, damit die Reihenfolge bleibt; das kostet
/// wie ein Durchlauf über sie, sonst wäre Entfernen von vorn bei vielen
/// Attributen quadratisch und fast umsonst.
fn remove(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    node: NodeId,
    index: usize,
) -> Completion<()> {
    let behind = host
        .document
        .borrow()
        .attributes(node)
        .len()
        .saturating_sub(index.saturating_add(1));
    spend_nodes(agent, behind)?;
    let removed = host.document.borrow_mut().remove_attribute_at(node, index);
    if let Some(attribute) = removed {
        host.credit_dom_bytes(attribute_bytes(attribute_units(&attribute)));
        event_handlers::attribute_changed(
            agent,
            scope,
            host,
            node,
            attribute.namespace,
            &attribute.local_name,
            None,
        )?;
    }
    finish_mutation(agent, scope, host)
}

/// *get an attribute value* (DOM §4.9.2) ohne Namensraum, aus der Quote
/// bezahlt; `None` ohne ein solches Attribut. Für die Getter der
/// spiegelnden Attribute ([`super::reflect`]). Bezahlt sind die Suche und
/// die Kopie des Werts, vor dem Kopieren; das deckt auch einen Durchgang
/// über den Wert danach (Zahl lesen, Schlüsselwort vergleichen, URL
/// parsen), so dass ein langer Wert nicht bei jedem Lesen umsonst Arbeit
/// macht.
pub(crate) fn attribute_value(
    agent: &Agent,
    host: &WindowHost,
    node: NodeId,
    local_name: &str,
) -> Completion<Option<DomString>> {
    let index = find_by_namespace(agent, host, node, None, &DomString::from(local_name))?;
    let units = {
        let document = host.document.borrow();
        index
            .and_then(|index| document.attributes(node).get(index))
            .map_or(0, |attribute| attribute.value.len())
    };
    spend_units(agent, units)?;
    Ok(value_at(host, node, index))
}

/// *remove an attribute by namespace and local name* (DOM §4.9.2) ohne
/// Namensraum, für die Setter der spiegelnden Attribute.
pub(crate) fn remove_attribute_value(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    node: NodeId,
    local_name: &str,
) -> Completion<()> {
    let index = find_by_namespace(agent, host, node, None, &DomString::from(local_name))?;
    match index {
        Some(index) => remove(agent, scope, host, node, index),
        None => Ok(()),
    }
}

/// *set an attribute value* (DOM §4.9.2) mit Namensraum *null* und ohne
/// Präfix, für die Setter von `id`, `className` und der übrigen
/// spiegelnden Attribute.
pub(crate) fn set_attribute_value(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    node: NodeId,
    local_name: &str,
    value: DomString,
) -> Completion<()> {
    let local_name = DomString::from(local_name);
    match find_by_namespace(agent, host, node, None, &local_name)? {
        Some(index) => change(agent, scope, host, node, index, value),
        None => append(agent, scope, host, node, Attribute::new(local_name, value)),
    }
}

/// *get an attribute value* (DOM §4.9.2) ohne Namensraum: der leere String
/// ohne ein solches Attribut. Der Getter eines Attributs, das ein Attribut
/// des Inhalts spiegelt (HTML, *reflect*).
fn reflected<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    local_name: &str,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ELEMENT)?;
    let index = find_by_namespace(agent, &host, node, None, &DomString::from(local_name))?;
    let value = value_at(&host, node, index).unwrap_or_default();
    dom_string_value(agent, scope, &value)
}

/// Der Setter eines spiegelnden Attributs.
fn reflect<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    local_name: &str,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ELEMENT)?;
    require_arguments(agent, call, 1)?;
    let value = call.argument(agent, scope, 0);
    let value = to_dom_string(agent, scope, value)?;
    set_attribute_value(agent, scope, &host, node, local_name, value)?;
    Ok(idl::undefined(agent, scope))
}

/// `id`: spiegelt das Attribut `id`.
fn get_id<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    reflected(agent, scope, call, "id")
}

fn set_id<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    reflect(agent, scope, call, "id")
}

/// `className`: spiegelt das Attribut `class`.
fn get_class_name<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    reflected(agent, scope, call, "class")
}

fn set_class_name<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    reflect(agent, scope, call, "class")
}

/// `hasAttributes()`
pub(crate) fn has_attributes<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ELEMENT)?;
    let any = !host.document.borrow().attributes(node).is_empty();
    Ok(boolean(agent, scope, any))
}

/// `getAttributeNames()`: die *qualified names* in ihrer Reihenfolge, auch
/// doppelte.
pub(crate) fn get_attribute_names<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ELEMENT)?;
    let names: Vec<DomString> = {
        let document = host.document.borrow();
        let attributes = document.attributes(node);
        spend_nodes(agent, attributes.len())?;
        attributes
            .iter()
            .map(|attribute| match &attribute.prefix {
                Some(prefix) => {
                    let mut name = prefix.clone();
                    name.push_str(":");
                    name.push_dom_string(&attribute.local_name);
                    name
                }
                None => attribute.local_name.clone(),
            })
            .collect()
    };
    let mut values = Vec::with_capacity(names.len());
    for name in &names {
        values.push(dom_string_value(agent, scope, name)?);
    }
    create_array_from_list(agent, scope, call.realm, &values)
}

/// `getAttribute(qualifiedName)`
pub(crate) fn get_attribute<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ELEMENT)?;
    require_arguments(agent, call, 1)?;
    let qualified_name = to_dom_string(agent, scope, call.arguments[0])?;
    let (_, index) = find_by_name(agent, &host, node, &qualified_name)?;
    let value = value_at(&host, node, index);
    nullable_string(agent, scope, value.as_ref())
}

/// `getAttributeNS(namespace, localName)`
pub(crate) fn get_attribute_ns<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ELEMENT)?;
    require_arguments(agent, call, 2)?;
    let namespace = to_nullable_dom_string(agent, scope, call.arguments[0])?;
    let local_name = to_dom_string(agent, scope, call.arguments[1])?;
    let index = find_by_namespace(agent, &host, node, namespace.as_ref(), &local_name)?;
    let value = value_at(&host, node, index);
    nullable_string(agent, scope, value.as_ref())
}

/// `setAttribute(qualifiedName, value)`: Ein neues Attribut bekommt den
/// Namen als lokalen Namen, ohne Präfix und Namensraum.
pub(crate) fn set_attribute<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ELEMENT)?;
    require_arguments(agent, call, 2)?;
    let qualified_name = to_dom_string(agent, scope, call.arguments[0])?;
    let value = to_dom_string(agent, scope, call.arguments[1])?;
    check_local_name(agent, scope, call, &qualified_name)?;
    match find_by_name(agent, &host, node, &qualified_name)? {
        (_, Some(index)) => change(agent, scope, &host, node, index, value)?,
        (name, None) => append(agent, scope, &host, node, Attribute::new(name, value))?,
    }
    Ok(idl::undefined(agent, scope))
}

/// `setAttributeNS(namespace, qualifiedName, value)` mit *validate and
/// extract* und *set an attribute value*.
pub(crate) fn set_attribute_ns<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ELEMENT)?;
    require_arguments(agent, call, 3)?;
    let namespace = to_nullable_dom_string(agent, scope, call.arguments[0])?;
    let qualified_name = to_dom_string(agent, scope, call.arguments[1])?;
    let value = to_dom_string(agent, scope, call.arguments[2])?;
    let name = validate_and_extract(namespace.as_ref(), &qualified_name, NameContext::Attribute)
        .map_err(|error| throw_dom_error(agent, scope, call.realm, error))?;
    let index = find_by_namespace(
        agent,
        &host,
        node,
        name.namespace.as_ref(),
        &name.local_name,
    )?;
    if let Some(index) = index {
        change(agent, scope, &host, node, index, value)?;
        return Ok(idl::undefined(agent, scope));
    }
    let namespace: Option<Namespace> = match &name.namespace {
        Some(url) => Some(intern_namespace(&host, url)?),
        None => None,
    };
    let attribute = Attribute {
        namespace,
        prefix: name.prefix,
        local_name: name.local_name,
        value,
    };
    append(agent, scope, &host, node, attribute)?;
    Ok(idl::undefined(agent, scope))
}

/// `removeAttribute(qualifiedName)`
pub(crate) fn remove_attribute<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ELEMENT)?;
    require_arguments(agent, call, 1)?;
    let qualified_name = to_dom_string(agent, scope, call.arguments[0])?;
    if let (_, Some(index)) = find_by_name(agent, &host, node, &qualified_name)? {
        remove(agent, scope, &host, node, index)?;
    }
    Ok(idl::undefined(agent, scope))
}

/// `removeAttributeNS(namespace, localName)`
pub(crate) fn remove_attribute_ns<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ELEMENT)?;
    require_arguments(agent, call, 2)?;
    let namespace = to_nullable_dom_string(agent, scope, call.arguments[0])?;
    let local_name = to_dom_string(agent, scope, call.arguments[1])?;
    if let Some(index) = find_by_namespace(agent, &host, node, namespace.as_ref(), &local_name)? {
        remove(agent, scope, &host, node, index)?;
    }
    Ok(idl::undefined(agent, scope))
}

/// `toggleAttribute(qualifiedName, force)`: Ohne `force` (auch mit
/// *undefined*, WebIDL 3.2.1) kommt das Attribut, wenn es fehlt, und geht,
/// wenn es da ist.
pub(crate) fn toggle_attribute<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ELEMENT)?;
    require_arguments(agent, call, 1)?;
    let qualified_name = to_dom_string(agent, scope, call.arguments[0])?;
    let force = call
        .arguments
        .get(1)
        .filter(|&&value| !agent.heap().get(value).is_undefined())
        .map(|&value| idl::to_boolean(agent, value));
    check_local_name(agent, scope, call, &qualified_name)?;
    let present = match find_by_name(agent, &host, node, &qualified_name)? {
        (name, None) => {
            if force == Some(false) {
                false
            } else {
                let attribute = Attribute::new(name, DomString::new());
                append(agent, scope, &host, node, attribute)?;
                true
            }
        }
        (_, Some(index)) => {
            if force == Some(true) {
                true
            } else {
                remove(agent, scope, &host, node, index)?;
                false
            }
        }
    };
    Ok(boolean(agent, scope, present))
}

/// `hasAttribute(qualifiedName)`
pub(crate) fn has_attribute<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ELEMENT)?;
    require_arguments(agent, call, 1)?;
    let qualified_name = to_dom_string(agent, scope, call.arguments[0])?;
    let (_, index) = find_by_name(agent, &host, node, &qualified_name)?;
    Ok(boolean(agent, scope, index.is_some()))
}

/// `hasAttributeNS(namespace, localName)`
pub(crate) fn has_attribute_ns<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ELEMENT)?;
    require_arguments(agent, call, 2)?;
    let namespace = to_nullable_dom_string(agent, scope, call.arguments[0])?;
    let local_name = to_dom_string(agent, scope, call.arguments[1])?;
    let index = find_by_namespace(agent, &host, node, namespace.as_ref(), &local_name)?;
    Ok(boolean(agent, scope, index.is_some()))
}

/// Wirft `InvalidCharacterError`, wenn `name` kein *valid attribute local
/// name* ist (`setAttribute` und `toggleAttribute` prüfen den Namen wie
/// einen lokalen Namen).
fn check_local_name(
    agent: &mut Agent,
    scope: &Scope,
    call: &BuiltinCall<'_, '_>,
    name: &DomString,
) -> Completion<()> {
    let units: Vec<u16> = name.code_units().collect();
    if is_valid_attribute_local_name(&units) {
        return Ok(());
    }
    Err(throw_dom_error(
        agent,
        scope,
        call.realm,
        DomError::InvalidCharacter,
    ))
}
