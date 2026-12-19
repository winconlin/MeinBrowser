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
//! Dazu seit 19b die Methoden mit `Attr`:
//!
//! ```webidl
//! partial interface Element {
//!   [SameObject] readonly attribute NamedNodeMap attributes; // siehe `attr.rs`
//!   Attr? getAttributeNode(DOMString qualifiedName);
//!   Attr? getAttributeNodeNS(DOMString? namespace, DOMString localName);
//!   [CEReactions] Attr? setAttributeNode(Attr attr);
//!   [CEReactions] Attr? setAttributeNodeNS(Attr attr);
//!   [CEReactions] Attr removeAttributeNode(Attr attr);
//! };
//! ```
//!
//! Die Algorithmen liegen in mb-dom (`attributes.rs`), die Prüfung von
//! Namen dort in `node_api.rs`. Ohne Trusted Types gilt jeder Wert, wie er
//! kommt. Ein Attr-Knoten entsteht erst, wenn ein Skript nach ihm fragt,
//! und zählt dann wie jeder neue Knoten gegen `DOM_BYTES`.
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
use super::node::{charge_data_change, finish_mutation, node_argument, this_node, wrap_option};
use super::{
    boolean, dom_string_value, entry, measure, nullable_string, require_arguments, spend_nodes,
    spend_units, throw_dom_error, throw_type_error, to_dom_string, to_nullable_dom_string,
};
use crate::script::host::WindowHost;

pub(crate) static ID_GETTER: Builtin = entry("get id", 0, get_id);
pub(crate) static ID_SETTER: Builtin = entry("set id", 1, ce_reactions!(set_id));
pub(crate) static CLASS_NAME_GETTER: Builtin = entry("get className", 0, get_class_name);
pub(crate) static CLASS_NAME_SETTER: Builtin =
    entry("set className", 1, ce_reactions!(set_class_name));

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

/// *get an attribute by name* für `getNamedItem` und `removeNamedItem`.
pub(crate) fn find_named(
    agent: &Agent,
    host: &WindowHost,
    node: NodeId,
    qualified_name: &DomString,
) -> Completion<Option<usize>> {
    find_by_name(agent, host, node, qualified_name).map(|(_, index)| index)
}

/// *get an attribute by namespace and local name* für `getNamedItemNS`
/// und `removeNamedItemNS`.
pub(crate) fn find_namespaced(
    agent: &Agent,
    host: &WindowHost,
    node: NodeId,
    namespace: Option<&DomString>,
    local_name: &DomString,
) -> Completion<Option<usize>> {
    find_by_namespace(agent, host, node, namespace, local_name)
}

/// *change an attribute*: zählt den Unterschied der Werte und ändert dann.
/// Danach die Schritte für Handler aus Attributen
/// ([`event_handlers::attribute_changed`]), wie auch beim Anhängen und
/// Entfernen.
pub(crate) fn change(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    node: NodeId,
    index: usize,
    value: DomString,
) -> Completion<()> {
    charge_attribute_steps_at(agent, host, node, index)?;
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

/// Bezahlt vorher, was die *attribute change steps* von HTML nach einer
/// Änderung des Attributs `local_name` an `node` durch den Baum gehen
/// können: die Regel der Radiogruppe
/// ([`mb_dom::Document::may_settle_radio_group`]) und der neue
/// Formularbesitzer eines Elements in einer *past names map*
/// ([`mb_dom::Document::may_forget_past_names`]). `no_namespace` sagt, ob
/// das Attribut keinen Namensraum hat.
fn charge_attribute_steps(
    agent: &Agent,
    host: &WindowHost,
    node: NodeId,
    no_namespace: bool,
    local_name: &DomString,
) -> Completion<()> {
    let document = host.document.borrow();
    if no_namespace
        && (document.may_settle_radio_group(node, local_name)
            || document.may_forget_past_names(node, local_name))
    {
        super::forms::charge_radio_group(agent, &document, node)?;
    }
    Ok(())
}

/// [`charge_attribute_steps`] für das Attribut an der Stelle `index`.
fn charge_attribute_steps_at(
    agent: &Agent,
    host: &WindowHost,
    node: NodeId,
    index: usize,
) -> Completion<()> {
    let name = host
        .document
        .borrow()
        .attributes(node)
        .get(index)
        .map(|attribute| (attribute.namespace.is_none(), attribute.local_name.clone()));
    match name {
        Some((no_namespace, local_name)) => {
            charge_attribute_steps(agent, host, node, no_namespace, &local_name)
        }
        None => Ok(()),
    }
}

/// *append an attribute*: bezahlt das neue Attribut und hängt es an.
fn append(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    node: NodeId,
    attribute: Attribute,
) -> Completion<()> {
    charge_attribute_steps(
        agent,
        host,
        node,
        attribute.namespace.is_none(),
        &attribute.local_name,
    )?;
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
pub(crate) fn remove(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    node: NodeId,
    index: usize,
) -> Completion<()> {
    charge_attribute_steps_at(agent, host, node, index)?;
    let behind = host
        .document
        .borrow()
        .attributes(node)
        .len()
        .saturating_sub(index.saturating_add(1));
    spend_nodes(agent, behind)?;
    let kept = host.document.borrow().attribute_has_node(node, index);
    let removed = host.document.borrow_mut().remove_attribute_at(node, index);
    if let Some(attribute) = removed {
        // Hat das Attribut einen Attr-Knoten, behält der den Wert; der
        // bleibt bezahlt.
        let units = attribute_units(&attribute);
        let freed = if kept {
            units.saturating_sub(attribute.value.len())
        } else {
            units
        };
        host.credit_dom_bytes(attribute_bytes(freed));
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
    attribute_value_of(agent, host, node, &DomString::from(local_name))
}

/// Wie [`attribute_value`], mit einem lokalen Namen aus einem Skript
/// (`dataset`).
pub(crate) fn attribute_value_of(
    agent: &Agent,
    host: &WindowHost,
    node: NodeId,
    local_name: &DomString,
) -> Completion<Option<DomString>> {
    let index = find_by_namespace(agent, host, node, None, local_name)?;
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
    remove_attribute_value_of(agent, scope, host, node, &DomString::from(local_name))
}

/// Wie [`remove_attribute_value`], mit einem lokalen Namen aus einem
/// Skript (`dataset`).
pub(crate) fn remove_attribute_value_of(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    node: NodeId,
    local_name: &DomString,
) -> Completion<()> {
    let index = find_by_namespace(agent, host, node, None, local_name)?;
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
    set_attribute_value_of(agent, scope, host, node, DomString::from(local_name), value)
}

/// Wie [`set_attribute_value`], mit einem lokalen Namen aus einem Skript
/// (`dataset`).
pub(crate) fn set_attribute_value_of(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    node: NodeId,
    local_name: DomString,
    value: DomString,
) -> Completion<()> {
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

// Attr-Knoten

/// Der Attr-Knoten des Attributs an der Stelle `index`; ein neuer zählt
/// gegen `DOM_BYTES`.
pub(crate) fn attr_node(
    host: &WindowHost,
    node: NodeId,
    index: Option<usize>,
) -> Completion<Option<NodeId>> {
    let Some(index) = index else {
        return Ok(None);
    };
    let attr = host.document.borrow_mut().attribute_node(node, index);
    host.charge_growth()?;
    Ok(attr)
}

/// Ein Argument vom Typ `Attr`.
pub(crate) fn attr_argument(
    agent: &mut Agent,
    scope: &Scope,
    host: &WindowHost,
    value: Local<'_>,
) -> Completion<NodeId> {
    let node = node_argument(agent, scope, value)?;
    if host.document.borrow().attr(node).is_none() {
        return Err(throw_type_error(agent));
    }
    Ok(node)
}

/// *set an attribute* (DOM §4.9.2) für `setAttributeNode(NS)` und
/// `setNamedItem(NS)`: Ein Attr an einem anderen Element wirft
/// `InUseAttributeError`; einer an diesem Element bleibt; sonst ersetzt er
/// das Attribut mit Namensraum und lokalem Namen oder kommt dazu. Das
/// Ergebnis ist der Attr des ersetzten Attributs oder *null*.
pub(crate) fn set_attribute_node<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    host: &Rc<WindowHost>,
    element: NodeId,
    attr: NodeId,
) -> Completion<Local<'s>> {
    let (owner, namespace, local_name, units, value_units) = {
        let document = host.document.borrow();
        let Some(data) = document.attr(attr) else {
            return Err(throw_type_error(agent));
        };
        let namespace = data
            .namespace
            .and_then(|namespace| document.namespace_url(namespace))
            .map(DomString::from);
        let value_units = document.attr_value(attr).map_or(0, DomString::len);
        let units = data
            .prefix
            .as_ref()
            .map_or(0, DomString::len)
            .saturating_add(data.local_name.len())
            .saturating_add(value_units);
        (
            data.element(),
            namespace,
            data.local_name.clone(),
            units,
            value_units,
        )
    };
    if owner.is_some_and(|owner| owner != element) {
        return Err(throw_dom_error(
            agent,
            scope,
            call.realm,
            DomError::InUseAttribute,
        ));
    }
    let index = find_by_namespace(agent, host, element, namespace.as_ref(), &local_name)?;
    let old = attr_node(host, element, index)?;
    if old == Some(attr) {
        return wrap_option(agent, scope, host, Some(attr));
    }
    charge_attribute_steps(agent, host, element, namespace.is_none(), &local_name)?;
    // Der Wert des neuen Attr ist schon bezahlt (er hängt an keinem
    // Element) und geht ans Element; der Attr selbst behält keine Kopie.
    match index {
        Some(index) => {
            // Der alte Attr behält den alten Wert, der bleibt bezahlt.
            let (old_units, old_value_units) = host
                .document
                .borrow()
                .attributes(element)
                .get(index)
                .map_or((0, 0), |old| (attribute_units(old), old.value.len()));
            charge_data_change(
                host,
                old_units.saturating_add(value_units),
                units.saturating_add(old_value_units),
            )?;
            host.document
                .borrow_mut()
                .replace_attribute_at(element, index, attr);
        }
        None => {
            host.charge_dom_bytes(attribute_bytes(units.saturating_sub(value_units)))?;
            host.document.borrow_mut().append_attr(element, attr);
        }
    }
    let (namespace, value) = {
        let document = host.document.borrow();
        let namespace = document.attr(attr).and_then(|data| data.namespace);
        (namespace, document.attr_value(attr).cloned())
    };
    event_handlers::attribute_changed(
        agent,
        scope,
        host,
        element,
        namespace,
        &local_name,
        value.as_ref(),
    )?;
    finish_mutation(agent, scope, host)?;
    wrap_option(agent, scope, host, old)
}

/// *remove an attribute* mit einem Attr und gibt ihn zurück; einer, der
/// nicht an `element` hängt, wirft `NotFoundError`
/// (`removeAttributeNode`).
pub(crate) fn remove_attribute_node<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    host: &Rc<WindowHost>,
    element: NodeId,
    attr: NodeId,
) -> Completion<Local<'s>> {
    let index = host
        .document
        .borrow()
        .attr_index(attr)
        .filter(|&(owner, _)| owner == element)
        .map(|(_, index)| index);
    let Some(index) = index else {
        return Err(throw_dom_error(
            agent,
            scope,
            call.realm,
            DomError::NotFound,
        ));
    };
    remove(agent, scope, host, element, index)?;
    wrap_option(agent, scope, host, Some(attr))
}

/// `getAttributeNode(qualifiedName)`
pub(crate) fn get_attribute_node<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ELEMENT)?;
    require_arguments(agent, call, 1)?;
    let qualified_name = to_dom_string(agent, scope, call.arguments[0])?;
    let (_, index) = find_by_name(agent, &host, node, &qualified_name)?;
    let attr = attr_node(&host, node, index)?;
    wrap_option(agent, scope, &host, attr)
}

/// `getAttributeNodeNS(namespace, localName)`
pub(crate) fn get_attribute_node_ns<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ELEMENT)?;
    require_arguments(agent, call, 2)?;
    let namespace = to_nullable_dom_string(agent, scope, call.arguments[0])?;
    let local_name = to_dom_string(agent, scope, call.arguments[1])?;
    let index = find_by_namespace(agent, &host, node, namespace.as_ref(), &local_name)?;
    let attr = attr_node(&host, node, index)?;
    wrap_option(agent, scope, &host, attr)
}

/// `setAttributeNode(attr)` und `setAttributeNodeNS(attr)`: dasselbe.
pub(crate) fn set_attribute_node_method<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ELEMENT)?;
    require_arguments(agent, call, 1)?;
    let attr = attr_argument(agent, scope, &host, call.arguments[0])?;
    set_attribute_node(agent, scope, call, &host, node, attr)
}

/// `removeAttributeNode(attr)`
pub(crate) fn remove_attribute_node_method<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ELEMENT)?;
    require_arguments(agent, call, 1)?;
    let attr = attr_argument(agent, scope, &host, call.arguments[0])?;
    remove_attribute_node(agent, scope, call, &host, node, attr)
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
