//! `Element` (DOM Standard, Abschnitt 4.9) und `HTMLElement` (HTML,
//! Abschnitt 3.2.8), soweit es der erste Teil von Schritt 17d braucht:
//!
//! ```webidl
//! [Exposed=Window]
//! interface Element : Node {
//!   readonly attribute DOMString? namespaceURI;
//!   readonly attribute DOMString? prefix;
//!   readonly attribute DOMString localName;
//!   readonly attribute DOMString tagName;
//!   [CEReactions] attribute DOMString id;        // siehe `attributes.rs`
//!   [CEReactions] attribute DOMString className;
//!   [CEReactions] attribute DOMString slot;      // siehe `html_element.rs`
//!   // hasAttributes() bis hasAttributeNS(), siehe `attributes.rs`
//!   HTMLCollection getElementsByTagName(DOMString qualifiedName);
//!   HTMLCollection getElementsByTagNameNS(DOMString? namespace, DOMString localName);
//!   HTMLCollection getElementsByClassName(DOMString classNames);
//! };
//! partial interface Element {
//!   boolean matches(DOMString selectors);
//!   boolean webkitMatchesSelector(DOMString selectors); // legacy alias of .matches
//!   Element? closest(DOMString selectors);
//! };
//! // setHTMLUnsafe(), getHTML(), innerHTML, outerHTML und die
//! // insertAdjacent…()-Methoden siehe `markup.rs`
//! // attachShadow() und shadowRoot siehe `shadow_root.rs`
//! Element includes ParentNode; // siehe `parent_node.rs`
//! Element includes NonDocumentTypeChildNode;
//! Element includes ChildNode;
//!
//! [Exposed=Window]
//! interface HTMLElement : Element {
//!   [HTMLConstructor] constructor();
//!   // die Attribute siehe `html_element.rs`
//!   undefined click();                                  // siehe `activation.rs`
//!   ElementInternals attachInternals();     // siehe `element_internals.rs`
//!   undefined focus(optional FocusOptions options = {}); // siehe `focus.rs`
//!   undefined blur();
//! };
//!
//! [Exposed=Window]
//! interface HTMLTemplateElement : HTMLElement {
//!   [HTMLConstructor] constructor();
//!   readonly attribute DocumentFragment content;
//!   // die spiegelnden Attribute siehe `html_element.rs`
//! };
//! ```
//!
//! Die Konstruktoren von `HTMLElement` und den übrigen HTML-Elementen sind
//! [HTMLConstructor] ([`super::custom_elements`]): Sie legen ein Custom
//! Element an oder geben beim Upgrade das Element zurück, für das sein
//! Konstruktor läuft. Die Attribute der Elemente bindet `attributes.rs`, `Attr` und
//! `NamedNodeMap` `attr.rs`, die spiegelnden Attribute (`slot` und die von
//! `HTMLElement`) und die Schnittstellen der übrigen HTML-Elemente
//! `html_element.rs`.

#![forbid(unsafe_code)]

use mb_base::DomString;
use mb_dom::{Document, Namespace, NodeId};
use mb_js::agent::{Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::heap::{Local, Scope};
use mb_js::platform::{Attribute, Interface, illegal_constructor};

use super::activation;
use super::attr;
use super::attributes;
use super::element_internals;
use super::focus;
use super::html_element;
use super::markup;
use super::node::{NODE, this_node, wrap_option};
use super::parent_node::{self, IN_ELEMENT};
use super::shadow_root;
use super::token_list;
use super::{
    boolean, dom_string_value, entry, interface_object, null, nullable_string, require_arguments,
    selectors, str_value, to_dom_string,
};

static OBJECT: Builtin = interface_object("Element", 0, illegal_constructor);

static NAMESPACE_URI_GETTER: Builtin = entry("get namespaceURI", 0, get_namespace_uri);
static PREFIX_GETTER: Builtin = entry("get prefix", 0, get_prefix);
static LOCAL_NAME_GETTER: Builtin = entry("get localName", 0, get_local_name);
static TAG_NAME_GETTER: Builtin = entry("get tagName", 0, get_tag_name);

static ATTRIBUTES: [Attribute; 17] = [
    Attribute::readonly("namespaceURI", &NAMESPACE_URI_GETTER),
    Attribute::readonly("prefix", &PREFIX_GETTER),
    Attribute::readonly("localName", &LOCAL_NAME_GETTER),
    Attribute::readonly("tagName", &TAG_NAME_GETTER),
    Attribute::writable("id", &attributes::ID_GETTER, &attributes::ID_SETTER),
    Attribute::writable(
        "className",
        &attributes::CLASS_NAME_GETTER,
        &attributes::CLASS_NAME_SETTER,
    ),
    Attribute::writable(
        "classList",
        &token_list::CLASS_LIST_GETTER,
        &token_list::CLASS_LIST_SETTER,
    ),
    Attribute::readonly("attributes", &attr::ATTRIBUTES_GETTER),
    Attribute::readonly("children", &parent_node::ELEMENT_CHILDREN),
    Attribute::readonly(
        "firstElementChild",
        &parent_node::ELEMENT_FIRST_ELEMENT_CHILD,
    ),
    Attribute::readonly("lastElementChild", &parent_node::ELEMENT_LAST_ELEMENT_CHILD),
    Attribute::readonly(
        "childElementCount",
        &parent_node::ELEMENT_CHILD_ELEMENT_COUNT,
    ),
    Attribute::readonly(
        "previousElementSibling",
        &parent_node::ELEMENT_PREVIOUS_ELEMENT_SIBLING,
    ),
    Attribute::readonly(
        "nextElementSibling",
        &parent_node::ELEMENT_NEXT_ELEMENT_SIBLING,
    ),
    Attribute::writable(
        "innerHTML",
        &markup::INNER_HTML_GETTER,
        &markup::INNER_HTML_SETTER,
    ),
    Attribute::writable(
        "outerHTML",
        &markup::OUTER_HTML_GETTER,
        &markup::OUTER_HTML_SETTER,
    ),
    Attribute::readonly("shadowRoot", &shadow_root::SHADOW_ROOT_GETTER),
];

static OPERATIONS: [Builtin; 37] = [
    entry("hasAttributes", 0, attributes::has_attributes),
    entry("getAttributeNames", 0, attributes::get_attribute_names),
    entry("getAttribute", 1, attributes::get_attribute),
    entry("getAttributeNS", 2, attributes::get_attribute_ns),
    entry("setAttribute", 2, ce_reactions!(attributes::set_attribute)),
    entry(
        "setAttributeNS",
        3,
        ce_reactions!(attributes::set_attribute_ns),
    ),
    entry(
        "removeAttribute",
        1,
        ce_reactions!(attributes::remove_attribute),
    ),
    entry(
        "removeAttributeNS",
        2,
        ce_reactions!(attributes::remove_attribute_ns),
    ),
    entry(
        "toggleAttribute",
        1,
        ce_reactions!(attributes::toggle_attribute),
    ),
    entry("hasAttribute", 1, attributes::has_attribute),
    entry("hasAttributeNS", 2, attributes::has_attribute_ns),
    entry("getAttributeNode", 1, attributes::get_attribute_node),
    entry("getAttributeNodeNS", 2, attributes::get_attribute_node_ns),
    entry(
        "setAttributeNode",
        1,
        ce_reactions!(attributes::set_attribute_node_method),
    ),
    entry(
        "setAttributeNodeNS",
        1,
        ce_reactions!(attributes::set_attribute_node_method),
    ),
    entry(
        "removeAttributeNode",
        1,
        ce_reactions!(attributes::remove_attribute_node_method),
    ),
    entry(
        "getElementsByTagName",
        1,
        parent_node::get_elements_by_tag_name::<IN_ELEMENT>,
    ),
    entry(
        "getElementsByTagNameNS",
        2,
        parent_node::get_elements_by_tag_name_ns::<IN_ELEMENT>,
    ),
    entry(
        "getElementsByClassName",
        1,
        parent_node::get_elements_by_class_name::<IN_ELEMENT>,
    ),
    entry(
        "prepend",
        0,
        ce_reactions!(parent_node::prepend::<IN_ELEMENT>),
    ),
    entry(
        "append",
        0,
        ce_reactions!(parent_node::append::<IN_ELEMENT>),
    ),
    entry(
        "replaceChildren",
        0,
        ce_reactions!(parent_node::replace_children::<IN_ELEMENT>),
    ),
    entry(
        "querySelector",
        1,
        parent_node::query_selector::<IN_ELEMENT>,
    ),
    entry(
        "querySelectorAll",
        1,
        parent_node::query_selector_all::<IN_ELEMENT>,
    ),
    entry(
        "before",
        0,
        ce_reactions!(parent_node::before::<IN_ELEMENT>),
    ),
    entry("after", 0, ce_reactions!(parent_node::after::<IN_ELEMENT>)),
    entry(
        "replaceWith",
        0,
        ce_reactions!(parent_node::replace_with::<IN_ELEMENT>),
    ),
    entry(
        "remove",
        0,
        ce_reactions!(parent_node::remove::<IN_ELEMENT>),
    ),
    entry("matches", 1, matches),
    entry("webkitMatchesSelector", 1, matches),
    entry("closest", 1, closest),
    entry(
        "insertAdjacentElement",
        2,
        ce_reactions!(markup::insert_adjacent_element),
    ),
    entry("insertAdjacentText", 2, markup::insert_adjacent_text),
    entry("setHTMLUnsafe", 1, ce_reactions!(markup::set_html_unsafe)),
    entry("getHTML", 0, markup::get_html),
    entry(
        "insertAdjacentHTML",
        2,
        ce_reactions!(markup::insert_adjacent_html),
    ),
    entry("attachShadow", 1, shadow_root::attach_shadow),
];

/// Die Schnittstelle `Element`.
pub(crate) static ELEMENT: Interface = Interface {
    parent: Some(&NODE),
    attributes: &ATTRIBUTES,
    mixin_attributes: &html_element::ELEMENT_MIXINS,
    operations: &OPERATIONS,
    unscopables: &[
        "prepend",
        "append",
        "replaceChildren",
        "before",
        "after",
        "replaceWith",
        "remove",
    ],
    ..Interface::new("Element", &OBJECT)
};

static HTML_OBJECT: Builtin = interface_object("HTMLElement", 0, html_constructor!(HTML_ELEMENT));

/// `click()` ([`activation`]), `attachInternals()`
/// ([`element_internals`]), `focus()` und `blur()` ([`focus`]).
static HTML_ELEMENT_OPERATIONS: [Builtin; 4] = [
    entry("click", 0, activation::click),
    entry("attachInternals", 0, element_internals::attach_internals),
    entry("focus", 0, focus::focus),
    entry("blur", 0, focus::blur),
];

/// Die Schnittstelle `HTMLElement` mit ihren Attributen
/// ([`html_element::HTML_ELEMENT_MIXINS`]) und den Ereignishandlern aus
/// GlobalEventHandlers.
pub(crate) static HTML_ELEMENT: Interface = Interface {
    parent: Some(&ELEMENT),
    mixin_attributes: &html_element::HTML_ELEMENT_MIXINS,
    operations: &HTML_ELEMENT_OPERATIONS,
    ..Interface::new("HTMLElement", &HTML_OBJECT)
};

static BODY_OBJECT: Builtin =
    interface_object("HTMLBodyElement", 0, html_constructor!(HTML_BODY_ELEMENT));

/// Die Schnittstelle `HTMLBodyElement` (HTML, Abschnitt 4.3.1) mit ihren
/// veralteten Attributen und den Handlern aus WindowEventHandlers; sie
/// gehören dem Fenster.
pub(crate) static HTML_BODY_ELEMENT: Interface = Interface {
    parent: Some(&HTML_ELEMENT),
    mixin_attributes: &html_element::BODY_MIXINS,
    ..Interface::new("HTMLBodyElement", &BODY_OBJECT)
};

static FRAME_SET_OBJECT: Builtin = interface_object(
    "HTMLFrameSetElement",
    0,
    html_constructor!(HTML_FRAME_SET_ELEMENT),
);

/// Die Schnittstelle `HTMLFrameSetElement` (HTML, Abschnitt 16.1.2) mit
/// `cols`, `rows` und den Handlern aus WindowEventHandlers.
pub(crate) static HTML_FRAME_SET_ELEMENT: Interface = Interface {
    parent: Some(&HTML_ELEMENT),
    mixin_attributes: &html_element::FRAME_SET_MIXINS,
    ..Interface::new("HTMLFrameSetElement", &FRAME_SET_OBJECT)
};

static TEMPLATE_OBJECT: Builtin = interface_object(
    "HTMLTemplateElement",
    0,
    html_constructor!(HTML_TEMPLATE_ELEMENT),
);

static CONTENT_GETTER: Builtin = entry("get content", 0, get_content);

static TEMPLATE_ATTRIBUTES: [Attribute; 1] = [Attribute::readonly("content", &CONTENT_GETTER)];

/// Die Schnittstelle `HTMLTemplateElement` (HTML, Abschnitt 4.12.3) mit
/// `content` und den spiegelnden Attributen für deklarative Shadow Roots,
/// die noch nichts bewirken.
pub(crate) static HTML_TEMPLATE_ELEMENT: Interface = Interface {
    parent: Some(&HTML_ELEMENT),
    attributes: &TEMPLATE_ATTRIBUTES,
    mixin_attributes: &html_element::TEMPLATE_MIXINS,
    ..Interface::new("HTMLTemplateElement", &TEMPLATE_OBJECT)
};

/// `content`: der Inhalt des `template` (*template contents*), ein
/// `DocumentFragment` außerhalb des Dokuments.
fn get_content<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &HTML_TEMPLATE_ELEMENT)?;
    let contents = host.document.borrow().template_contents(node);
    wrap_option(agent, scope, &host, contents)
}

/// Der *HTML-uppercased qualified name*: in einem HTML-Dokument für ein
/// Element aus HTML in ASCII-Großbuchstaben, sonst der *qualified name*.
/// Das ist `tagName` und `nodeName` eines Elements.
pub(crate) fn html_uppercased_qualified_name(document: &Document, node: NodeId) -> DomString {
    let name = document.qualified_name(node).unwrap_or_default();
    let html = document
        .element(node)
        .is_some_and(|element| element.namespace == Some(Namespace::Html));
    if !(html && document.is_html_document(node)) {
        return name;
    }
    let units: Vec<u16> = name
        .code_units()
        .map(|unit| match unit {
            0x61..=0x7A => unit - 0x20,
            _ => unit,
        })
        .collect();
    DomString::from_code_units(&units)
}

fn get_namespace_uri<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ELEMENT)?;
    let url = {
        let document = host.document.borrow();
        document
            .element(node)
            .and_then(|element| element.namespace)
            .and_then(|namespace| {
                namespace
                    .url()
                    .or_else(|| document.namespace_url(namespace))
                    .map(str::to_owned)
            })
    };
    match url {
        Some(url) => str_value(agent, scope, &url),
        None => Ok(null(agent, scope)),
    }
}

fn get_prefix<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ELEMENT)?;
    let prefix = host
        .document
        .borrow()
        .element(node)
        .and_then(|element| element.prefix.clone());
    nullable_string(agent, scope, prefix.as_ref())
}

fn get_local_name<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ELEMENT)?;
    let name = host
        .document
        .borrow()
        .element(node)
        .map(|element| element.local_name.clone())
        .unwrap_or_default();
    dom_string_value(agent, scope, &name)
}

fn get_tag_name<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ELEMENT)?;
    let name = html_uppercased_qualified_name(&host.document.borrow(), node);
    dom_string_value(agent, scope, &name)
}

/// `matches(selectors)` und `webkitMatchesSelector(selectors)`
fn matches<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ELEMENT)?;
    require_arguments(agent, call, 1)?;
    let text = to_dom_string(agent, scope, call.arguments[0])?;
    let list = selectors::parse(agent, scope, call.realm, &text)?;
    let matched = selectors::element_matches(agent, &host, &list, node)?;
    Ok(boolean(agent, scope, matched))
}

/// `closest(selectors)`
fn closest<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ELEMENT)?;
    require_arguments(agent, call, 1)?;
    let text = to_dom_string(agent, scope, call.arguments[0])?;
    let list = selectors::parse(agent, scope, call.realm, &text)?;
    let found = selectors::closest(agent, &host, &list, node)?;
    wrap_option(agent, scope, &host, found)
}
