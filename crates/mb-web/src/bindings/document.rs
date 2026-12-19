//! `Document` (DOM Standard, Abschnitt 4.5, mit den Teilen aus HTML,
//! Abschnitt 3.1.3), seit Schritt 17d, für jedes Dokument der Seite seit
//! 20a:
//!
//! ```webidl
//! [Exposed=Window]
//! interface Document : Node {
//!   constructor();
//!   [SameObject] readonly attribute DOMImplementation implementation; // siehe `dom_implementation.rs`
//!   readonly attribute USVString URL;
//!   readonly attribute USVString documentURI;
//!   readonly attribute DOMString compatMode;
//!   readonly attribute DOMString characterSet;
//!   readonly attribute DOMString charset; // legacy alias of .characterSet
//!   readonly attribute DOMString inputEncoding; // legacy alias of .characterSet
//!   readonly attribute DOMString contentType;
//!   readonly attribute DocumentType? doctype;
//!   readonly attribute Element? documentElement;
//!   HTMLCollection getElementsByTagName(DOMString qualifiedName);
//!   HTMLCollection getElementsByTagNameNS(DOMString? namespace, DOMString localName);
//!   HTMLCollection getElementsByClassName(DOMString classNames);
//!   [CEReactions, NewObject] Element createElement(DOMString localName, optional (DOMString or ElementCreationOptions) options = {});
//!   [CEReactions, NewObject] Element createElementNS(DOMString? namespace, DOMString qualifiedName, optional (DOMString or ElementCreationOptions) options = {});
//!   [NewObject] DocumentFragment createDocumentFragment();
//!   [NewObject] Text createTextNode(DOMString data);
//!   [NewObject] CDATASection createCDATASection(DOMString data);
//!   [NewObject] Comment createComment(DOMString data);
//!   [NewObject] ProcessingInstruction createProcessingInstruction(DOMString target, DOMString data);
//!   [NewObject] Attr createAttribute(DOMString localName);
//!   [NewObject] Attr createAttributeNS(DOMString? namespace, DOMString qualifiedName);
//!
//!   [NewObject] Event createEvent(DOMString interface); // legacy
//!   [CEReactions, NewObject] Node importNode(Node node, optional (boolean or ImportNodeOptions) options = false);
//!   [CEReactions] Node adoptNode(Node node);
//! };
//! dictionary ElementCreationOptions {
//!   CustomElementRegistry? customElementRegistry;
//!   DOMString is;
//! };
//! dictionary ImportNodeOptions {
//!   CustomElementRegistry customElementRegistry;
//!   boolean selfOnly = false;
//! };
//! Document includes NonElementParentNode; // getElementById
//! Document includes ParentNode; // siehe `parent_node.rs`
//!
//! enum DocumentReadyState { "loading", "interactive", "complete" };
//! partial interface Document {
//!   readonly attribute DocumentReadyState readyState;
//!   [CEReactions] attribute DOMString title;
//!   [CEReactions] attribute HTMLElement? body;
//!   readonly attribute HTMLHeadElement? head;
//!   readonly attribute HTMLOrSVGScriptElement? currentScript;
//!   readonly attribute WindowProxy? defaultView;
//!   [SameObject] readonly attribute HTMLCollection images;
//!   [SameObject] readonly attribute HTMLCollection embeds;
//!   [SameObject] readonly attribute HTMLCollection plugins;
//!   [SameObject] readonly attribute HTMLCollection links;
//!   [SameObject] readonly attribute HTMLCollection forms;
//!   [SameObject] readonly attribute HTMLCollection scripts;
//!   NodeList getElementsByName(DOMString elementName);
//!
//!   // dynamic markup insertion
//!   [CEReactions] Document open(optional DOMString unused1, optional DOMString unused2); // both arguments are ignored
//!   WindowProxy? open(USVString url, DOMString name, DOMString features);
//!   [CEReactions] undefined close();
//!   [CEReactions] undefined write((TrustedHTML or DOMString)... text);
//!   [CEReactions] undefined writeln((TrustedHTML or DOMString)... text);
//! };
//! partial interface Document { // siehe `html_element.rs`
//!   [CEReactions] attribute DOMString dir;
//!   [CEReactions] attribute [LegacyNullToEmptyString] DOMString fgColor;
//!   [CEReactions] attribute [LegacyNullToEmptyString] DOMString linkColor;
//!   [CEReactions] attribute [LegacyNullToEmptyString] DOMString vlinkColor;
//!   [CEReactions] attribute [LegacyNullToEmptyString] DOMString alinkColor;
//!   [CEReactions] attribute [LegacyNullToEmptyString] DOMString bgColor;
//!   [SameObject] readonly attribute HTMLCollection anchors;
//!   [SameObject] readonly attribute HTMLCollection applets;
//! };
//! partial interface Document { // SVG 2, Abschnitt 5.13
//!   readonly attribute SVGSVGElement? rootElement;
//! };
//! partial interface Document { // siehe `dom_parsing.rs`
//!   static Document parseHTMLUnsafe((TrustedHTML or DOMString) html, optional (ParseHTMLUnsafeOptions or TrustedHTMLParserOptions) options = {});
//! };
//! ```
//!
//! Die Sammlungen sind lebende `HTMLCollection` am Dokument
//! ([`collection`]); `plugins` ist dieselbe wie `embeds`.
//! `getElementsByName` gibt ein lebendes `NodeList`, für denselben Namen
//! dasselbe.
//!
//! Jedes Mitglied arbeitet auf dem Dokument, das `this` ist: Der
//! Konstruktor legt ein neues XML-Dokument (`application/xml`) an,
//! `importNode` kopiert in dieses Dokument und `adoptNode` gibt ihm den
//! Knoten samt Teilbaum (*adopt*, §4.2.4). Nur das Dokument des Fensters
//! hat einen Browsing-Kontext: Bei allen anderen ist `defaultView` *null*,
//! `readyState` „complete“, `characterSet` UTF-8, `hasFocus()` falsch und
//! `currentScript` *null*.
//!
//! `createElement` und `createElementNS` legen Elemente mit *create an
//! element* an ([`custom_elements::create_element`]): Ein definiertes
//! Custom Element entsteht gleich mit seinem Konstruktor.
//!
//! Abweichungen: Von `ElementCreationOptions` lesen `createElement` und
//! `createElementNS` nur `is`; `customElementRegistry` gibt es noch nicht
//! (22e). In
//! `ImportNodeOptions` wirft ein `customElementRegistry` darum einen
//! TypeError, wie für jeden Wert, der keine solche Registry ist. `head`
//! und `body` sind bisher `HTMLElement`, `currentScript` eins oder *null*.
//! `open`, `close`, `write` und `writeln` treiben den Parser des Dokuments
//! an ([`crate::script::parser`]), auch in Frames; an einem HTML-Dokument,
//! das nie ein Fenster hatte, werfen sie *NotSupportedError*. `open` mit
//! drei Argumenten wäre `window.open`, das es noch nicht gibt: Es meldet
//! das und gibt *null*. Ohne Trusted Types ist jedes Argument von `write`
//! ein DOMString.

#![forbid(unsafe_code)]

use std::rc::Rc;

use mb_base::DomString;
use mb_dom::{
    ContentType, Document, DomError, ElementFilter, NameContext, Namespace, NodeId, NodeKind,
    is_valid_attribute_local_name, is_valid_element_local_name, validate_and_extract,
};
use mb_js::agent::{Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::heap::{Local, Scope};
use mb_js::platform::idl;
use mb_js::platform::{Attribute, Interface, throw_dom_exception, throw_type_error};

use super::collections::{Members, collection};
use super::custom_elements;
use super::dom_implementation::IMPLEMENTATION_GETTER;
use super::dom_parsing;
use super::event_handlers;
use super::focus;
use super::html_element;
use super::location;
use super::node::{
    NODE, charge_mutation, clone, finish_mutation, node_argument, nullable_node_argument,
    this_node, wrap_option,
};
use super::parent_node::{self, IN_DOCUMENT};
use super::ui_events;
use super::{
    entry, interface_object, measure, require_arguments, str_value, throw_dom_error, to_dom_string,
    to_nullable_dom_string,
};
use crate::DocumentReadiness;
use crate::script::host::WindowHost;
use crate::script::parser;
use crate::script::windows::WindowState;

static OBJECT: Builtin = interface_object("Document", 0, construct);

static URL_GETTER: Builtin = entry("get URL", 0, get_url);
static DOCUMENT_URI_GETTER: Builtin = entry("get documentURI", 0, get_url);
static COMPAT_MODE_GETTER: Builtin = entry("get compatMode", 0, get_compat_mode);
static CHARACTER_SET_GETTER: Builtin = entry("get characterSet", 0, get_character_set);
static CHARSET_GETTER: Builtin = entry("get charset", 0, get_character_set);
static INPUT_ENCODING_GETTER: Builtin = entry("get inputEncoding", 0, get_character_set);
static CONTENT_TYPE_GETTER: Builtin = entry("get contentType", 0, get_content_type);
static DOCTYPE_GETTER: Builtin = entry("get doctype", 0, get_doctype);
static DOCUMENT_ELEMENT_GETTER: Builtin = entry("get documentElement", 0, get_document_element);
static ROOT_ELEMENT_GETTER: Builtin = entry("get rootElement", 0, get_root_element);
static READY_STATE_GETTER: Builtin = entry("get readyState", 0, get_ready_state);
static TITLE_GETTER: Builtin = entry("get title", 0, get_title);
static TITLE_SETTER: Builtin = entry("set title", 1, ce_reactions!(set_title));
static BODY_GETTER: Builtin = entry("get body", 0, get_body);
static BODY_SETTER: Builtin = entry("set body", 1, ce_reactions!(set_body));
static HEAD_GETTER: Builtin = entry("get head", 0, get_head);
static CURRENT_SCRIPT_GETTER: Builtin = entry("get currentScript", 0, get_current_script);
static DEFAULT_VIEW_GETTER: Builtin = entry("get defaultView", 0, get_default_view);

static ATTRIBUTES: [Attribute; 31] = [
    Attribute::readonly("implementation", &IMPLEMENTATION_GETTER),
    Attribute::readonly("URL", &URL_GETTER),
    Attribute::readonly("documentURI", &DOCUMENT_URI_GETTER),
    Attribute::readonly("compatMode", &COMPAT_MODE_GETTER),
    Attribute::readonly("characterSet", &CHARACTER_SET_GETTER),
    Attribute::readonly("charset", &CHARSET_GETTER),
    Attribute::readonly("inputEncoding", &INPUT_ENCODING_GETTER),
    Attribute::readonly("contentType", &CONTENT_TYPE_GETTER),
    Attribute::readonly("doctype", &DOCTYPE_GETTER),
    Attribute::readonly("documentElement", &DOCUMENT_ELEMENT_GETTER),
    Attribute::readonly("readyState", &READY_STATE_GETTER),
    Attribute::writable("title", &TITLE_GETTER, &TITLE_SETTER),
    Attribute::writable("body", &BODY_GETTER, &BODY_SETTER),
    Attribute::readonly("head", &HEAD_GETTER),
    Attribute::readonly("currentScript", &CURRENT_SCRIPT_GETTER),
    Attribute::readonly("defaultView", &DEFAULT_VIEW_GETTER),
    Attribute::readonly("images", &IMAGES_GETTER),
    Attribute::readonly("embeds", &EMBEDS_GETTER),
    Attribute::readonly("plugins", &PLUGINS_GETTER),
    Attribute::readonly("links", &LINKS_GETTER),
    Attribute::readonly("forms", &FORMS_GETTER),
    Attribute::readonly("scripts", &SCRIPTS_GETTER),
    Attribute::readonly("anchors", &ANCHORS_GETTER),
    Attribute::readonly("applets", &APPLETS_GETTER),
    Attribute::readonly("children", &parent_node::DOCUMENT_CHILDREN),
    Attribute::readonly(
        "firstElementChild",
        &parent_node::DOCUMENT_FIRST_ELEMENT_CHILD,
    ),
    Attribute::readonly(
        "lastElementChild",
        &parent_node::DOCUMENT_LAST_ELEMENT_CHILD,
    ),
    Attribute::readonly(
        "childElementCount",
        &parent_node::DOCUMENT_CHILD_ELEMENT_COUNT,
    ),
    Attribute {
        name: "location",
        getter: &location::LOCATION_GETTER,
        setter: Some(&location::LOCATION_SETTER),
        unforgeable: true,
    },
    Attribute::readonly("activeElement", &ACTIVE_ELEMENT_GETTER),
    Attribute::readonly("rootElement", &ROOT_ELEMENT_GETTER),
];

static ACTIVE_ELEMENT_GETTER: Builtin = entry("get activeElement", 0, focus::get_active_element);

static OPERATIONS: [Builtin; 27] = [
    entry(
        "getElementById",
        1,
        parent_node::get_element_by_id::<IN_DOCUMENT>,
    ),
    entry(
        "prepend",
        0,
        ce_reactions!(parent_node::prepend::<IN_DOCUMENT>),
    ),
    entry(
        "append",
        0,
        ce_reactions!(parent_node::append::<IN_DOCUMENT>),
    ),
    entry(
        "replaceChildren",
        0,
        ce_reactions!(parent_node::replace_children::<IN_DOCUMENT>),
    ),
    entry(
        "querySelector",
        1,
        parent_node::query_selector::<IN_DOCUMENT>,
    ),
    entry(
        "querySelectorAll",
        1,
        parent_node::query_selector_all::<IN_DOCUMENT>,
    ),
    entry(
        "getElementsByTagName",
        1,
        parent_node::get_elements_by_tag_name::<IN_DOCUMENT>,
    ),
    entry(
        "getElementsByTagNameNS",
        2,
        parent_node::get_elements_by_tag_name_ns::<IN_DOCUMENT>,
    ),
    entry(
        "getElementsByClassName",
        1,
        parent_node::get_elements_by_class_name::<IN_DOCUMENT>,
    ),
    entry("createElement", 1, ce_reactions!(create_element)),
    entry("createElementNS", 2, ce_reactions!(create_element_ns)),
    entry("createDocumentFragment", 0, create_document_fragment),
    entry("createTextNode", 1, create_text_node),
    entry("createCDATASection", 1, create_cdata_section),
    entry("createComment", 1, create_comment),
    entry(
        "createProcessingInstruction",
        2,
        create_processing_instruction,
    ),
    entry("getElementsByName", 1, get_elements_by_name),
    entry("createAttribute", 1, create_attribute),
    entry("createAttributeNS", 2, create_attribute_ns),
    entry("createEvent", 1, create_event),
    entry("importNode", 1, ce_reactions!(import_node)),
    entry("adoptNode", 1, ce_reactions!(adopt_node)),
    entry("open", 0, ce_reactions!(open)),
    entry("close", 0, ce_reactions!(close)),
    entry("write", 0, ce_reactions!(write)),
    entry("writeln", 0, ce_reactions!(writeln)),
    entry("hasFocus", 0, focus::has_focus),
];

/// `Document.parseHTMLUnsafe()` ([`dom_parsing::parse_html_unsafe`]).
static STATIC_OPERATIONS: [Builtin; 1] =
    [entry("parseHTMLUnsafe", 1, dom_parsing::parse_html_unsafe)];

/// Die Schnittstelle `Document`.
/// `dir` und die veralteten Farben ([`html_element::DOCUMENT_ATTRIBUTES`]),
/// dann die Ereignishandler des Dokuments und aus GlobalEventHandlers.
static MIXINS: [&[Attribute]; 3] = [
    &html_element::DOCUMENT_ATTRIBUTES,
    &event_handlers::DOCUMENT_OWN,
    &event_handlers::DOCUMENT_GLOBAL,
];

pub(crate) static DOCUMENT: Interface = Interface {
    parent: Some(&NODE),
    attributes: &ATTRIBUTES,
    mixin_attributes: &MIXINS,
    operations: &OPERATIONS,
    static_operations: &STATIC_OPERATIONS,
    unscopables: &parent_node::PARENT_NODE_UNSCOPABLES,
    ..Interface::new("Document", &OBJECT)
};

/// `new Document()`: ein neues, leeres Dokument im Speicher der Seite,
/// *type* „xml“ mit dem *content type* `application/xml`, ohne
/// Browsing-Kontext.
fn construct<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    mb_js::platform::require_new_target(agent, call)?;
    let host = crate::script::host::window_host(agent)?;
    let node =
        host.document
            .borrow_mut()
            .create_document(false, ContentType::ApplicationXml, false);
    host.set_document_realm(node, call.realm);
    host.charge_growth()?;
    super::node::wrap_new(agent, scope, call, &host, &DOCUMENT, node)
}

/// `this` als Dokument, mit dem Host.
fn this_document(
    agent: &mut Agent,
    scope: &Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<(std::rc::Rc<WindowHost>, NodeId)> {
    this_node(agent, scope, call, &DOCUMENT)
}

/// Bezahlt die Kinder des Dokuments `this` und, wenn es eins gibt, die
/// des `html`-Elements, durch die `head`, `body` und das Dokumentelement
/// gesucht werden.
pub(crate) fn charge_top_level(agent: &Agent, document: &Document, this: NodeId) -> Completion<()> {
    let root = document.document_of(this);
    measure(agent, |work| document.measure_children(root, work))?;
    if let Some(html) = document.html_element(root) {
        measure(agent, |work| document.measure_children(html, work))?;
    }
    Ok(())
}

/// Ein Getter, der einen Knoten der obersten Ebene findet.
fn top_level<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    find: fn(&Document, NodeId) -> Option<NodeId>,
) -> Completion<Local<'s>> {
    let (host, this) = this_document(agent, scope, call)?;
    let found = {
        let document = host.document.borrow();
        charge_top_level(agent, &document, this)?;
        find(&document, this)
    };
    wrap_option(agent, scope, &host, found)
}

fn get_url<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, this) = this_document(agent, scope, call)?;
    let url = host.document_url(this).serialize(false);
    str_value(agent, scope, &url)
}

fn get_compat_mode<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, this) = this_document(agent, scope, call)?;
    let quirks = host.document.borrow().quirks_mode(this) == mb_dom::QuirksMode::Quirks;
    str_value(
        agent,
        scope,
        if quirks { "BackCompat" } else { "CSS1Compat" },
    )
}

fn get_character_set<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, this) = this_document(agent, scope, call)?;
    // Nur das Dokument der Seite kam aus Bytes; die anderen sind UTF-8.
    let encoding = host.encoding_of(this);
    str_value(agent, scope, encoding.name())
}

/// `contentType`
fn get_content_type<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, this) = this_document(agent, scope, call)?;
    let content_type = host.document.borrow().content_type(this);
    str_value(agent, scope, content_type.as_str())
}

fn get_doctype<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    top_level(agent, scope, call, |document, this| {
        document
            .children(this)
            .find(|&child| document.kind(child) == Some(NodeKind::DocumentType))
    })
}

fn get_document_element<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    top_level(agent, scope, call, Document::document_element)
}

/// `rootElement`: das Dokumentelement, wenn es ein `svg` aus SVG ist.
fn get_root_element<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    top_level(agent, scope, call, |document, this| {
        document.document_element(this).filter(|&root| {
            document.element(root).is_some_and(|element| {
                element.namespace == Some(Namespace::Svg) && element.local_name == *"svg"
            })
        })
    })
}

fn get_head<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    top_level(agent, scope, call, Document::head)
}

fn get_body<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    top_level(agent, scope, call, Document::body)
}

/// `body = value` (HTML, Abschnitt 3.1.3): Ein neues `body` oder
/// `frameset` ersetzt das alte oder kommt ans Ende des Dokumentelements.
fn set_body<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, this) = this_document(agent, scope, call)?;
    require_arguments(agent, call, 1)?;
    let value = call.argument(agent, scope, 0);
    // `HTMLElement?`: Ein anderer Wert als ein HTML-Element wirft einen
    // TypeError, *null* gilt als kein Element.
    let node = nullable_node_argument(agent, scope, value)?;
    let (is_body, current, document_element) = {
        let document = host.document.borrow();
        charge_top_level(agent, &document, this)?;
        let element = node.and_then(|node| document.element(node));
        if node.is_some()
            && element.is_none_or(|element| element.namespace != Some(Namespace::Html))
        {
            drop(document);
            return Err(mb_js::platform::throw_type_error(agent));
        }
        (
            element.is_some_and(|element| element.is_html("body") || element.is_html("frameset")),
            document.body(this),
            document.document_element(this),
        )
    };
    let Some(node) = node.filter(|_| is_body) else {
        return Err(throw_dom_error(
            agent,
            scope,
            call.realm,
            DomError::HierarchyRequest,
        ));
    };
    if current == Some(node) {
        return Ok(idl::undefined(agent, scope));
    }
    let result = match (current, document_element) {
        (Some(current), _) => {
            let parent = host.document.borrow().parent(current);
            match parent {
                Some(parent) => {
                    {
                        let document = host.document.borrow();
                        charge_mutation(agent, &document, node, Some(parent))?;
                        charge_mutation(agent, &document, current, None)?;
                    }
                    host.document
                        .borrow_mut()
                        .replace_child(current, node, parent)
                }
                None => Err(DomError::HierarchyRequest),
            }
        }
        (None, Some(element)) => {
            charge_mutation(agent, &host.document.borrow(), node, Some(element))?;
            host.document.borrow_mut().pre_insert(node, element, None)
        }
        (None, None) => Err(DomError::HierarchyRequest),
    };
    finish_mutation(agent, scope, &host)?;
    match result {
        Ok(_) => Ok(idl::undefined(agent, scope)),
        Err(error) => Err(throw_dom_error(agent, scope, call.realm, error)),
    }
}

fn get_ready_state<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, this) = this_document(agent, scope, call)?;
    // Dokumente ohne Fenster lädt kein Parser; sie sind gleich `complete`.
    let readiness = host
        .window_of_document(this)
        .map_or(DocumentReadiness::Complete, |window| window.readiness());
    let state = match readiness {
        DocumentReadiness::Loading => "loading",
        DocumentReadiness::Interactive => "interactive",
        DocumentReadiness::Complete => "complete",
    };
    str_value(agent, scope, state)
}

fn get_title<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, this) = this_document(agent, scope, call)?;
    let title = {
        let document = host.document.borrow();
        measure(agent, |work| document.measure_tree(this, work))?;
        document.title(this)
    };
    super::dom_string_value(agent, scope, &title)
}

fn set_title<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, this) = this_document(agent, scope, call)?;
    require_arguments(agent, call, 1)?;
    let value = call.argument(agent, scope, 0);
    let value = to_dom_string(agent, scope, value)?;
    {
        let document = host.document.borrow();
        measure(agent, |work| document.measure_tree(this, work))?;
        if let Some(target) = document.title_target(this) {
            charge_mutation(agent, &document, target, Some(target))?;
        }
    }
    host.document.borrow_mut().set_title(this, value);
    finish_mutation(agent, scope, &host)?;
    Ok(idl::undefined(agent, scope))
}

fn get_current_script<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, this) = this_document(agent, scope, call)?;
    // Skripte laufen nur in Dokumenten mit Fenster.
    let script = host
        .window_of_document(this)
        .filter(|window| window.is_active())
        .and_then(|window| window.current_script.get());
    wrap_option(agent, scope, &host, script)
}

fn get_default_view<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, this) = this_document(agent, scope, call)?;
    // Der `WindowProxy` des Fensters, solange das Dokument einen
    // Browsing-Kontext hat.
    match host
        .window_of_document(this)
        .filter(|window| window.is_active())
    {
        Some(window) => Ok(agent.global_this(scope, window.realm)),
        None => wrap_option(agent, scope, &host, None),
    }
}

/// `createElement(localName, options)` (DOM, Abschnitt 4.5).
fn create_element<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, this) = this_document(agent, scope, call)?;
    require_arguments(agent, call, 1)?;
    let local_name = call.argument(agent, scope, 0);
    let local_name = to_dom_string(agent, scope, local_name)?;
    let options = call.argument(agent, scope, 1);
    let is = element_creation_options(agent, scope, options)?;
    let units: Vec<u16> = local_name.code_units().collect();
    if !is_valid_element_local_name(&units) {
        return Err(throw_dom_exception(
            agent,
            scope,
            call.realm,
            DomError::InvalidCharacter.name(),
            "Der Name enthält ein ungültiges Zeichen.",
        ));
    }
    let (html, xhtml) = {
        let document = host.document.borrow();
        (
            document.is_html_document(this),
            document.content_type(this) == ContentType::ApplicationXhtmlXml,
        )
    };
    let local_name = if html {
        local_name.to_ascii_lowercase()
    } else {
        local_name
    };
    // Im Namensraum von HTML liegt es in einem HTML-Dokument und in einem
    // mit dem *content type* `application/xhtml+xml`, sonst in keinem.
    let namespace = (html || xhtml).then_some(Namespace::Html);
    custom_elements::create_element(
        agent, scope, call, &host, this, namespace, None, local_name, is,
    )
}

/// Das Argument `(DOMString or ElementCreationOptions) options` und daraus
/// `is` (*flatten element creation options*): *undefined*, *null* und
/// Objekte sind das Dictionary, alles andere wird ein String, der nichts
/// bewirkt.
fn element_creation_options(
    agent: &mut Agent,
    scope: &Scope,
    options: Local<'_>,
) -> Completion<Option<DomString>> {
    if idl::is_nullish(agent, options) || super::is_object(agent, options) {
        match idl::dictionary_member(agent, scope, options, "is")? {
            Some(is) => Ok(Some(to_dom_string(agent, scope, is)?)),
            None => Ok(None),
        }
    } else {
        to_dom_string(agent, scope, options)?;
        Ok(None)
    }
}

/// So viele Bytes zählt ein neuer Namensraum ohne seine URL gegen
/// [`crate::DOM_BYTES`]: zwei Einträge in den Tabellen des Dokuments,
/// großzügig gerundet. Festgelegt von diesem Browser.
const NAMESPACE_BYTES: u64 = 64;

/// Die Nummer des Namensraums mit der URL `url`. Ein neuer zählt gegen
/// [`crate::DOM_BYTES`], denn das Dokument vergisst ihn nicht. Die Tabelle
/// hält URLs als UTF-8; einzelne Surrogate werden dabei U+FFFD.
pub(crate) fn intern_namespace(host: &WindowHost, url: &DomString) -> Completion<Namespace> {
    let url = url.to_string_lossy();
    let (namespace, new) = {
        let mut document = host.document.borrow_mut();
        let before = document.interned_namespaces();
        let namespace = document.intern_namespace(&url);
        (namespace, document.interned_namespaces() > before)
    };
    if new {
        let bytes = u64::try_from(url.len())
            .unwrap_or(u64::MAX)
            .saturating_mul(2)
            .saturating_add(NAMESPACE_BYTES);
        host.charge_dom_bytes(bytes)?;
    }
    Ok(namespace)
}

/// `createElementNS(namespace, qualifiedName, options)` mit *validate and
/// extract* aus mb-dom.
fn create_element_ns<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, this) = this_document(agent, scope, call)?;
    require_arguments(agent, call, 2)?;
    let namespace = call.argument(agent, scope, 0);
    let namespace = to_nullable_dom_string(agent, scope, namespace)?;
    let qualified_name = call.argument(agent, scope, 1);
    let qualified_name = to_dom_string(agent, scope, qualified_name)?;
    let options = call.argument(agent, scope, 2);
    let is = element_creation_options(agent, scope, options)?;
    let name = match validate_and_extract(namespace.as_ref(), &qualified_name, NameContext::Element)
    {
        Ok(name) => name,
        Err(error) => return Err(throw_dom_error(agent, scope, call.realm, error)),
    };
    let namespace = match &name.namespace {
        Some(url) => Some(intern_namespace(&host, url)?),
        None => None,
    };
    custom_elements::create_element(
        agent,
        scope,
        call,
        &host,
        this,
        namespace,
        name.prefix,
        name.local_name,
        is,
    )
}

fn create_document_fragment<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, this) = this_document(agent, scope, call)?;
    let node = host
        .document
        .borrow_mut()
        .in_document(this, Document::create_fragment);
    host.charge_growth()?;
    wrap_option(agent, scope, &host, Some(node))
}

/// `createTextNode(data)` und `createComment(data)`.
fn create_character_data<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    create: fn(&mut Document, DomString) -> NodeId,
) -> Completion<Local<'s>> {
    let (host, this) = this_document(agent, scope, call)?;
    require_arguments(agent, call, 1)?;
    let data = call.argument(agent, scope, 0);
    let data = to_dom_string(agent, scope, data)?;
    let node = host
        .document
        .borrow_mut()
        .in_document(this, |document| create(document, data));
    host.charge_growth()?;
    wrap_option(agent, scope, &host, Some(node))
}

fn create_text_node<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    create_character_data(agent, scope, call, Document::create_text)
}

fn create_comment<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    create_character_data(agent, scope, call, Document::create_comment)
}

/// Die Sammlungen des Dokuments, nach Nummer für [`get_collection`].
static COLLECTIONS: [ElementFilter; 7] = [
    ElementFilter::IMAGES,
    ElementFilter::EMBEDS,
    ElementFilter::LINKS,
    ElementFilter::FORMS,
    ElementFilter::SCRIPTS,
    ElementFilter::ANCHORS,
    ElementFilter::APPLETS,
];

static IMAGES_GETTER: Builtin = entry("get images", 0, get_collection::<0>);
static EMBEDS_GETTER: Builtin = entry("get embeds", 0, get_collection::<1>);
static PLUGINS_GETTER: Builtin = entry("get plugins", 0, get_collection::<1>);
static LINKS_GETTER: Builtin = entry("get links", 0, get_collection::<2>);
static FORMS_GETTER: Builtin = entry("get forms", 0, get_collection::<3>);
static SCRIPTS_GETTER: Builtin = entry("get scripts", 0, get_collection::<4>);
static ANCHORS_GETTER: Builtin = entry("get anchors", 0, get_collection::<5>);
static APPLETS_GETTER: Builtin = entry("get applets", 0, get_collection::<6>);

/// Der Getter einer Sammlung des Dokuments: immer dieselbe ([SameObject]).
fn get_collection<'s, const WHICH: usize>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &DOCUMENT)?;
    let filter = COLLECTIONS[WHICH].clone();
    collection(agent, scope, &host, node, Members::Elements(filter))
}

/// `getElementsByName(elementName)`
fn get_elements_by_name<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &DOCUMENT)?;
    require_arguments(agent, call, 1)?;
    let name = to_dom_string(agent, scope, call.arguments[0])?;
    let members = Members::ElementNodes(ElementFilter::Name(name));
    collection(agent, scope, &host, node, members)
}

/// `createAttribute(localName)`: Ein Name, der kein *valid attribute local
/// name* ist, wirft `InvalidCharacterError`; in einem HTML-Dokument wird
/// er klein.
/// `createEvent(interface)` (DOM, Abschnitt 4.5): ein nicht
/// initialisiertes Ereignis der Schnittstelle aus der Tabelle in
/// [`ui_events`]; ein anderer Name wirft `NotSupportedError`.
fn create_event<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, this) = this_document(agent, scope, call)?;
    require_arguments(agent, call, 1)?;
    let name = call.argument(agent, scope, 0);
    let name = idl::to_dom_string(agent, scope, name)?;
    let name = idl::string_units_charged(agent, name)?;
    let Some(interface) = ui_events::create_event_interface(&name) else {
        return Err(throw_dom_error(
            agent,
            scope,
            call.realm,
            DomError::NotSupported,
        ));
    };
    // Das Ereignis entsteht im Realm des Dokuments (*relevant realm*).
    let realm = host.node_realm(this);
    ui_events::create_blank_event(agent, scope, realm, interface)
}

fn create_attribute<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, this) = this_document(agent, scope, call)?;
    require_arguments(agent, call, 1)?;
    let local_name = call.argument(agent, scope, 0);
    let local_name = to_dom_string(agent, scope, local_name)?;
    let units: Vec<u16> = local_name.code_units().collect();
    if !is_valid_attribute_local_name(&units) {
        return Err(throw_dom_error(
            agent,
            scope,
            call.realm,
            DomError::InvalidCharacter,
        ));
    }
    let node = {
        let mut document = host.document.borrow_mut();
        let local_name = if document.is_html_document(this) {
            local_name.to_ascii_lowercase()
        } else {
            local_name
        };
        document.in_document(this, |document| {
            document.create_attr(None, None, local_name, DomString::new())
        })
    };
    host.charge_growth()?;
    wrap_option(agent, scope, &host, Some(node))
}

/// `createAttributeNS(namespace, qualifiedName)` mit *validate and
/// extract*.
fn create_attribute_ns<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, this) = this_document(agent, scope, call)?;
    require_arguments(agent, call, 2)?;
    let namespace = call.argument(agent, scope, 0);
    let namespace = to_nullable_dom_string(agent, scope, namespace)?;
    let qualified_name = call.argument(agent, scope, 1);
    let qualified_name = to_dom_string(agent, scope, qualified_name)?;
    let name =
        match validate_and_extract(namespace.as_ref(), &qualified_name, NameContext::Attribute) {
            Ok(name) => name,
            Err(error) => return Err(throw_dom_error(agent, scope, call.realm, error)),
        };
    let namespace = match &name.namespace {
        Some(url) => Some(intern_namespace(&host, url)?),
        None => None,
    };
    let node = host.document.borrow_mut().in_document(this, |document| {
        document.create_attr(namespace, name.prefix, name.local_name, DomString::new())
    });
    host.charge_growth()?;
    wrap_option(agent, scope, &host, Some(node))
}

/// Ob `data` die Folge `needle` enthält.
fn contains_units(data: &DomString, needle: &str) -> bool {
    let data: Vec<u16> = data.code_units().collect();
    let needle: Vec<u16> = needle.encode_utf16().collect();
    data.windows(needle.len())
        .any(|window| window == needle.as_slice())
}

/// `createCDATASection(data)`: In einem HTML-Dokument gibt es keine
/// CDATA-Abschnitte (`NotSupportedError`), und „]]>“ würde einen beenden
/// (`InvalidCharacterError`).
fn create_cdata_section<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, this) = this_document(agent, scope, call)?;
    require_arguments(agent, call, 1)?;
    let data = call.argument(agent, scope, 0);
    let data = to_dom_string(agent, scope, data)?;
    let error = if host.document.borrow().is_html_document(this) {
        Some(DomError::NotSupported)
    } else if contains_units(&data, "]]>") {
        Some(DomError::InvalidCharacter)
    } else {
        None
    };
    if let Some(error) = error {
        return Err(throw_dom_error(agent, scope, call.realm, error));
    }
    let node = host
        .document
        .borrow_mut()
        .in_document(this, |document| document.create_cdata_section(data));
    host.charge_growth()?;
    wrap_option(agent, scope, &host, Some(node))
}

/// `createProcessingInstruction(target, data)`: Das Ziel muss ein `Name`
/// aus XML sein, und „?>“ würde die Anweisung beenden; sonst
/// `InvalidCharacterError`.
fn create_processing_instruction<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, this) = this_document(agent, scope, call)?;
    require_arguments(agent, call, 2)?;
    let target = call.argument(agent, scope, 0);
    let target = to_dom_string(agent, scope, target)?;
    let data = call.argument(agent, scope, 1);
    let data = to_dom_string(agent, scope, data)?;
    let units: Vec<u16> = target.code_units().collect();
    if !mb_xml::is_name(&units) || contains_units(&data, "?>") {
        return Err(throw_dom_error(
            agent,
            scope,
            call.realm,
            DomError::InvalidCharacter,
        ));
    }
    let node = host.document.borrow_mut().in_document(this, |document| {
        document.create_processing_instruction(target, data)
    });
    host.charge_growth()?;
    wrap_option(agent, scope, &host, Some(node))
}

/// Das Argument `optional (boolean or ImportNodeOptions) options = false`
/// als *subtree*: Fehlt es oder ist es *undefined*, gilt *false*; *null*
/// und Objekte sind das Dictionary (dann *subtree*, wenn nicht
/// `selfOnly`), alles andere wird ein boolean.
fn import_subtree(
    agent: &mut Agent,
    scope: &Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<bool> {
    let Some(&options) = call.arguments.get(1) else {
        return Ok(false);
    };
    if agent.heap().get(options).is_undefined() {
        return Ok(false);
    }
    if !idl::is_nullish(agent, options) && !super::is_object(agent, options) {
        return Ok(idl::to_boolean(agent, options));
    }
    // Die Mitglieder in lexikographischer Reihenfolge. Eine Registry für
    // Custom Elements gibt es noch nicht, also passt kein Wert.
    if idl::dictionary_member(agent, scope, options, "customElementRegistry")?.is_some() {
        return Err(throw_type_error(agent));
    }
    let self_only = match idl::dictionary_member(agent, scope, options, "selfOnly")? {
        Some(value) => idl::to_boolean(agent, value),
        None => false,
    };
    Ok(!self_only)
}

/// `importNode(node, options)`: eine Kopie wie `cloneNode`, die zu
/// diesem Dokument gehört. Ein Dokument wirft `NotSupportedError`.
fn import_node<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, this) = this_document(agent, scope, call)?;
    require_arguments(agent, call, 1)?;
    let node = call.argument(agent, scope, 0);
    let node = node_argument(agent, scope, node)?;
    let subtree = import_subtree(agent, scope, call)?;
    if host.document.borrow().kind(node) == Some(NodeKind::Document) {
        return Err(throw_dom_error(
            agent,
            scope,
            call.realm,
            DomError::NotSupported,
        ));
    }
    clone(agent, scope, call, &host, node, subtree, Some(this))
}

/// `adoptNode(node)` (DOM, Abschnitt 4.5): Ein Dokument wirft
/// `NotSupportedError`, ein Template-Inhalt bleibt, wo er ist; jeder
/// andere Knoten verlässt seinen Elternknoten und gehört mit seinem
/// Teilbaum danach zu diesem Dokument. Das kostet wie `removeChild`, auch
/// ohne Elternknoten, denn der Teilbaum wird durchlaufen.
fn adopt_node<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, this) = this_document(agent, scope, call)?;
    require_arguments(agent, call, 1)?;
    let node_value = call.argument(agent, scope, 0);
    let node = node_argument(agent, scope, node_value)?;
    {
        let document = host.document.borrow();
        if document.is_shadow_root(node) {
            drop(document);
            return Err(throw_dom_error(
                agent,
                scope,
                call.realm,
                DomError::HierarchyRequest,
            ));
        }
        if document.kind(node) == Some(NodeKind::DocumentFragment) && document.host(node).is_some()
        {
            drop(document);
            return wrap_option(agent, scope, &host, Some(node));
        }
        if document.kind(node) != Some(NodeKind::Document) {
            charge_mutation(agent, &document, node, None)?;
        }
    }
    let result = host.document.borrow_mut().adopt(node, this);
    finish_mutation(agent, scope, &host)?;
    match result {
        Ok(()) => wrap_option(agent, scope, &host, Some(node)),
        Err(error) => Err(throw_dom_error(agent, scope, call.realm, error)),
    }
}

/// Ein *InvalidStateError* für die Einfügemethoden an einem XML-Dokument
/// und solange der Parser ein Custom Element anlegt
/// (*throw-on-dynamic-markup-insertion counter*). Einen Parser gibt es nur
/// für Dokumente mit Fenster, auch einem, das seinen Browsing-Kontext
/// verlor; an den anderen werfen sie *NotSupportedError*. Sonst das
/// Fenster des Dokuments.
fn require_html(
    agent: &mut Agent,
    scope: &Scope,
    call: &BuiltinCall<'_, '_>,
    host: &WindowHost,
    this: NodeId,
) -> Completion<Rc<WindowState>> {
    if !host.document.borrow().is_html_document(this) {
        return Err(throw_dom_exception(
            agent,
            scope,
            call.realm,
            "InvalidStateError",
            "Ein XML-Dokument kann nicht geschrieben werden.",
        ));
    }
    if custom_elements::throws_on_dynamic_markup(host, this) {
        return Err(throw_dom_exception(
            agent,
            scope,
            call.realm,
            "InvalidStateError",
            "Der Parser legt gerade ein Custom Element an.",
        ));
    }
    let Some(window) = host.window_of_document(this) else {
        return Err(throw_dom_error(
            agent,
            scope,
            call.realm,
            DomError::NotSupported,
        ));
    };
    Ok(window)
}

/// `open()` (HTML, Abschnitt 8.4.2): Mit höchstens zwei Argumenten, die
/// nichts bewirken, die *document open steps*, mit drei `window.open`.
fn open<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, this) = this_document(agent, scope, call)?;
    if call.arguments.len() >= 3 {
        let url = call.argument(agent, scope, 0);
        idl::to_usv_string(agent, scope, url)?;
        for index in 1..3 {
            let value = call.argument(agent, scope, index);
            to_dom_string(agent, scope, value)?;
        }
        parser::open_window(&host);
        return wrap_option(agent, scope, &host, None);
    }
    for index in 0..call.arguments.len() {
        let value = call.argument(agent, scope, index);
        to_dom_string(agent, scope, value)?;
    }
    let window = require_html(agent, scope, call, &host, this)?;
    parser::open(agent, scope, &host, &window)?;
    wrap_option(agent, scope, &host, Some(this))
}

/// `close()` (HTML, Abschnitt 8.4.2, *document close steps*).
fn close<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, this) = this_document(agent, scope, call)?;
    let window = require_html(agent, scope, call, &host, this)?;
    parser::close(agent, scope, &host, &window)?;
    Ok(idl::undefined(agent, scope))
}

/// `write(...text)` (HTML, Abschnitt 8.4.3).
fn write<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    document_write(agent, scope, call, false)
}

/// `writeln(...text)`: wie `write` mit einem Zeilenumbruch dahinter.
fn writeln<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    document_write(agent, scope, call, true)
}

/// *document write steps*: Die Argumente werden zu einem String
/// zusammengesetzt, in einem XML-Dokument und solange der Parser ein Custom
/// Element anlegt wirft das einen *InvalidStateError* ([`require_html`]),
/// sonst schreibt der Parser ([`parser::write`]).
fn document_write<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    line_feed: bool,
) -> Completion<Local<'s>> {
    let (host, this) = this_document(agent, scope, call)?;
    let mut text = DomString::new();
    for index in 0..call.arguments.len() {
        let value = call.argument(agent, scope, index);
        let value = to_dom_string(agent, scope, value)?;
        super::spend_units(agent, value.len())?;
        text.push_dom_string(&value);
    }
    if line_feed {
        text.push('\n');
    }
    let window = require_html(agent, scope, call, &host, this)?;
    parser::write(agent, scope, &host, &window, &text)?;
    Ok(idl::undefined(agent, scope))
}
