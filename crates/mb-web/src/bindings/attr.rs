//! `Attr` und `NamedNodeMap` (DOM Standard, Abschnitte 4.9.1 und 4.9.2):
//!
//! ```webidl
//! [Exposed=Window, LegacyUnenumerableNamedProperties]
//! interface NamedNodeMap {
//!   readonly attribute unsigned long length;
//!   getter Attr? item(unsigned long index);
//!   getter Attr? getNamedItem(DOMString qualifiedName);
//!   Attr? getNamedItemNS(DOMString? namespace, DOMString localName);
//!   [CEReactions] Attr? setNamedItem(Attr attr);
//!   [CEReactions] Attr? setNamedItemNS(Attr attr);
//!   [CEReactions] Attr removeNamedItem(DOMString qualifiedName);
//!   [CEReactions] Attr removeNamedItemNS(DOMString? namespace, DOMString localName);
//! };
//!
//! [Exposed=Window]
//! interface Attr : Node {
//!   readonly attribute DOMString? namespaceURI;
//!   readonly attribute DOMString? prefix;
//!   readonly attribute DOMString localName;
//!   readonly attribute DOMString name;
//!   [CEReactions] attribute DOMString value;
//!   readonly attribute Element? ownerElement;
//!   readonly attribute boolean specified; // useless; always returns true
//! };
//! ```
//!
//! Ein `Attr` ist ein Knoten in mb-dom ([`mb_dom::Attr`]); an einem
//! Element liest er dessen Wert, und `value` ändert das Attribut dort wie
//! `setAttribute`. Die `NamedNodeMap` eines Elements gibt es einmal
//! ([`associated`]); sie rechnet bei jedem Zugriff mit der Liste der
//! Attribute, wie sie gerade ist.

#![forbid(unsafe_code)]

use std::rc::Rc;

use mb_base::DomString;
use mb_dom::{Document, DomError, Namespace, NodeId};
use mb_js::agent::{Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::heap::{Local, Scope};
use mb_js::platform::idl::{self, Integer};
use mb_js::platform::{Attribute, Indexed, Interface, Named, illegal_constructor};

use super::associated::{Associated, associated, owner_of, this_associated};
use super::attributes::{
    self, attr_argument, attr_node, find_named, find_namespaced, remove_attribute_node,
    set_attribute_node,
};
use super::element::ELEMENT;
use super::node::{NODE, this_node, wrap_option};
use super::{
    boolean, dom_string_value, entry, interface_object, null, nullable_string, number,
    require_arguments, spend_nodes, spend_units, throw_dom_error, to_dom_string,
    to_nullable_dom_string,
};
use crate::script::host::{WindowHost, window_host};

// Attr

static ATTR_OBJECT: Builtin = interface_object("Attr", 0, illegal_constructor);
static NAMESPACE_URI_GETTER: Builtin = entry("get namespaceURI", 0, get_namespace_uri);
static PREFIX_GETTER: Builtin = entry("get prefix", 0, get_prefix);
static LOCAL_NAME_GETTER: Builtin = entry("get localName", 0, get_local_name);
static NAME_GETTER: Builtin = entry("get name", 0, get_name);
static VALUE_GETTER: Builtin = entry("get value", 0, get_value);
static VALUE_SETTER: Builtin = entry("set value", 1, ce_reactions!(set_value));
static OWNER_ELEMENT_GETTER: Builtin = entry("get ownerElement", 0, get_owner_element);
static SPECIFIED_GETTER: Builtin = entry("get specified", 0, get_specified);

static ATTR_ATTRIBUTES: [Attribute; 7] = [
    Attribute::readonly("namespaceURI", &NAMESPACE_URI_GETTER),
    Attribute::readonly("prefix", &PREFIX_GETTER),
    Attribute::readonly("localName", &LOCAL_NAME_GETTER),
    Attribute::readonly("name", &NAME_GETTER),
    Attribute::writable("value", &VALUE_GETTER, &VALUE_SETTER),
    Attribute::readonly("ownerElement", &OWNER_ELEMENT_GETTER),
    Attribute::readonly("specified", &SPECIFIED_GETTER),
];

/// Die Schnittstelle `Attr`.
pub(crate) static ATTR: Interface = Interface {
    parent: Some(&NODE),
    attributes: &ATTR_ATTRIBUTES,
    ..Interface::new("Attr", &ATTR_OBJECT)
};

/// Der *qualified name* eines Attr: Präfix, „:“ und lokaler Name.
pub(crate) fn attr_name(document: &Document, node: NodeId) -> Option<DomString> {
    let attr = document.attr(node)?;
    let Some(prefix) = &attr.prefix else {
        return Some(attr.local_name.clone());
    };
    let mut name = prefix.clone();
    name.push_str(":");
    name.push_dom_string(&attr.local_name);
    Some(name)
}

/// Ein Getter, der aus dem Attr eine Zeichenkette liest.
fn read<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    part: fn(&Document, NodeId) -> Option<DomString>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ATTR)?;
    let value = part(&host.document.borrow(), node);
    nullable_string(agent, scope, value.as_ref())
}

fn get_namespace_uri<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    read(agent, scope, call, |document, node| {
        let namespace: Namespace = document.attr(node)?.namespace?;
        document.namespace_url(namespace).map(DomString::from)
    })
}

fn get_prefix<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    read(agent, scope, call, |document, node| {
        document.attr(node)?.prefix.clone()
    })
}

fn get_local_name<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    read(agent, scope, call, |document, node| {
        Some(document.attr(node)?.local_name.clone())
    })
}

fn get_name<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    read(agent, scope, call, attr_name)
}

fn get_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ATTR)?;
    let value = host.document.borrow().attr_value(node).cloned();
    dom_string_value(agent, scope, &value.unwrap_or_default())
}

/// *set an existing attribute value* (DOM §4.9.2): ohne Element der Wert
/// des Attr, sonst *change an attribute* am Element.
pub(crate) fn set_existing_value(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    node: NodeId,
    value: DomString,
) -> Completion<()> {
    let place = host.document.borrow().attr_index(node);
    match place {
        Some((element, index)) => attributes::change(agent, scope, host, element, index, value),
        None => {
            let old = host
                .document
                .borrow()
                .attr_value(node)
                .map_or(0, DomString::len);
            super::node::charge_data_change(host, old, value.len())?;
            host.document
                .borrow_mut()
                .set_detached_attr_value(node, value);
            Ok(())
        }
    }
}

fn set_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ATTR)?;
    require_arguments(agent, call, 1)?;
    let value = call.argument(agent, scope, 0);
    let value = to_dom_string(agent, scope, value)?;
    set_existing_value(agent, scope, &host, node, value)?;
    Ok(idl::undefined(agent, scope))
}

fn get_owner_element<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ATTR)?;
    let element = host
        .document
        .borrow()
        .attr(node)
        .and_then(|attr| attr.element());
    wrap_option(agent, scope, &host, element)
}

fn get_specified<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    this_node(agent, scope, call, &ATTR)?;
    Ok(boolean(agent, scope, true))
}

// NamedNodeMap

static MAP_OBJECT: Builtin = interface_object("NamedNodeMap", 0, illegal_constructor);
static LENGTH_GETTER: Builtin = entry("get length", 0, get_length);
static MAP_ATTRIBUTES: [Attribute; 1] = [Attribute::readonly("length", &LENGTH_GETTER)];
static MAP_OPERATIONS: [Builtin; 7] = [
    entry("item", 1, item),
    entry("getNamedItem", 1, get_named_item),
    entry("getNamedItemNS", 2, get_named_item_ns),
    entry("setNamedItem", 1, ce_reactions!(set_named_item)),
    entry("setNamedItemNS", 1, ce_reactions!(set_named_item)),
    entry("removeNamedItem", 1, ce_reactions!(remove_named_item)),
    entry("removeNamedItemNS", 2, ce_reactions!(remove_named_item_ns)),
];
static MAP_INDEXED: Indexed = Indexed {
    length: map_length,
    getter: map_item,
};
static MAP_NAMED: Named = Named {
    names: supported_names,
    getter: named_item,
    setter: None,
    deleter: None,
    unenumerable: true,
    override_builtins: false,
};

/// Die Schnittstelle `NamedNodeMap`.
pub(crate) static NAMED_NODE_MAP: Interface = Interface {
    attributes: &MAP_ATTRIBUTES,
    operations: &MAP_OPERATIONS,
    indexed: Some(&MAP_INDEXED),
    named: Some(&MAP_NAMED),
    ..Interface::new("NamedNodeMap", &MAP_OBJECT)
};

/// Der Getter von `attributes` an `Element`.
pub(crate) static ATTRIBUTES_GETTER: Builtin = entry("get attributes", 0, get_attributes);

fn get_attributes<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ELEMENT)?;
    associated(
        agent,
        scope,
        &host,
        node,
        Associated::Attributes,
        &NAMED_NODE_MAP,
        &[],
    )
}

fn map_length(agent: &mut Agent, scope: &Scope, map: Local<'_>) -> Completion<u32> {
    let element = owner_of(agent, scope, map)?;
    let host = window_host(agent)?;
    let length = host.document.borrow().attributes(element).len();
    Ok(u32::try_from(length).unwrap_or(u32::MAX))
}

fn map_item<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    map: Local<'_>,
    index: u32,
) -> Completion<Local<'s>> {
    let element = owner_of(agent, scope, map)?;
    let host = window_host(agent)?;
    let attr = attr_node(&host, element, usize::try_from(index).ok())?;
    wrap_option(agent, scope, &host, attr)
}

/// Die unterstützten Namen: die *qualified names* der Attribute ohne
/// doppelte; an einem HTML-Element in einem HTML-Dokument ohne die mit
/// großen ASCII-Buchstaben, die `getNamedItem` nie fände.
fn supported_names(agent: &mut Agent, scope: &Scope, map: Local<'_>) -> Completion<Vec<Vec<u16>>> {
    let element = owner_of(agent, scope, map)?;
    let host = window_host(agent)?;
    let document = host.document.borrow();
    let attributes = document.attributes(element);
    spend_nodes(agent, attributes.len())?;
    let lowered = hides_uppercase(&document, element);
    let mut names: Vec<Vec<u16>> = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for attribute in attributes {
        let mut name: Vec<u16> = Vec::new();
        if let Some(prefix) = &attribute.prefix {
            name.extend(prefix.code_units());
            name.push(u16::from(b':'));
        }
        name.extend(attribute.local_name.code_units());
        spend_units(agent, name.len())?;
        if lowered && has_ascii_upper(&name) {
            continue;
        }
        if seen.insert(name.clone()) {
            names.push(name);
        }
    }
    Ok(names)
}

/// Ob die Namen von `element` keine großen ASCII-Buchstaben haben dürfen:
/// an einem HTML-Element in einem HTML-Dokument.
fn hides_uppercase(document: &Document, element: NodeId) -> bool {
    document.is_html_document(element)
        && document
            .element(element)
            .is_some_and(|data| data.namespace == Some(Namespace::Html))
}

fn has_ascii_upper(name: &[u16]) -> bool {
    name.iter().any(|unit| (0x41..=0x5A).contains(unit))
}

/// Der Getter benannter Eigenschaften: `getNamedItem`, aber nur für
/// unterstützte Namen. `getNamedItem` schreibt an HTML-Elementen klein und
/// fände zu `ID` das Attribut `id`; `ID` ist dort aber kein unterstützter
/// Name, also auch keine Eigenschaft.
fn named_item<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    map: Local<'_>,
    name: &[u16],
) -> Completion<Option<Local<'s>>> {
    let element = owner_of(agent, scope, map)?;
    let host = window_host(agent)?;
    if has_ascii_upper(name) && hides_uppercase(&host.document.borrow(), element) {
        return Ok(None);
    }
    let index = find_named(agent, &host, element, &DomString::from_code_units(name))?;
    if index.is_none() {
        return Ok(None);
    }
    let attr = attr_node(&host, element, index)?;
    wrap_option(agent, scope, &host, attr).map(Some)
}

fn get_length<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (_, map, _) = this_associated(agent, scope, call, &NAMED_NODE_MAP)?;
    let length = map_length(agent, scope, map)?;
    Ok(number(agent, scope, f64::from(length)))
}

fn item<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (_, map, _) = this_associated(agent, scope, call, &NAMED_NODE_MAP)?;
    require_arguments(agent, call, 1)?;
    let index = call.argument(agent, scope, 0);
    let index = idl::to_unsigned_long(agent, scope, index, Integer::Wrap)?;
    if index < map_length(agent, scope, map)? {
        return map_item(agent, scope, map, index);
    }
    Ok(null(agent, scope))
}

fn get_named_item<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, _, element) = this_associated(agent, scope, call, &NAMED_NODE_MAP)?;
    require_arguments(agent, call, 1)?;
    let name = to_dom_string(agent, scope, call.arguments[0])?;
    let index = find_named(agent, &host, element, &name)?;
    let attr = attr_node(&host, element, index)?;
    wrap_option(agent, scope, &host, attr)
}

fn get_named_item_ns<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, _, element) = this_associated(agent, scope, call, &NAMED_NODE_MAP)?;
    require_arguments(agent, call, 2)?;
    let namespace = to_nullable_dom_string(agent, scope, call.arguments[0])?;
    let local_name = to_dom_string(agent, scope, call.arguments[1])?;
    let index = find_namespaced(agent, &host, element, namespace.as_ref(), &local_name)?;
    let attr = attr_node(&host, element, index)?;
    wrap_option(agent, scope, &host, attr)
}

/// `setNamedItem(attr)` und `setNamedItemNS(attr)`: *set an attribute*.
fn set_named_item<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, _, element) = this_associated(agent, scope, call, &NAMED_NODE_MAP)?;
    require_arguments(agent, call, 1)?;
    let attr = attr_argument(agent, scope, &host, call.arguments[0])?;
    set_attribute_node(agent, scope, call, &host, element, attr)
}

/// Entfernt das Attribut an `index` und gibt seinen Attr zurück; ohne
/// Attribut wirft es `NotFoundError`.
fn remove_found<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    host: &Rc<WindowHost>,
    element: NodeId,
    index: Option<usize>,
) -> Completion<Local<'s>> {
    let Some(attr) = attr_node(host, element, index)? else {
        return Err(throw_dom_error(
            agent,
            scope,
            call.realm,
            DomError::NotFound,
        ));
    };
    remove_attribute_node(agent, scope, call, host, element, attr)
}

fn remove_named_item<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, _, element) = this_associated(agent, scope, call, &NAMED_NODE_MAP)?;
    require_arguments(agent, call, 1)?;
    let name = to_dom_string(agent, scope, call.arguments[0])?;
    let index = find_named(agent, &host, element, &name)?;
    remove_found(agent, scope, call, &host, element, index)
}

fn remove_named_item_ns<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, _, element) = this_associated(agent, scope, call, &NAMED_NODE_MAP)?;
    require_arguments(agent, call, 2)?;
    let namespace = to_nullable_dom_string(agent, scope, call.arguments[0])?;
    let local_name = to_dom_string(agent, scope, call.arguments[1])?;
    let index = find_namespaced(agent, &host, element, namespace.as_ref(), &local_name)?;
    remove_found(agent, scope, call, &host, element, index)
}
