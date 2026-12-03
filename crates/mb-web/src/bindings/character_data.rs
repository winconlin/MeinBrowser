//! `CharacterData` (DOM Standard, Abschnitt 4.10) mit `Text`,
//! `CDATASection`, `ProcessingInstruction` und `Comment` (Abschnitte 4.11
//! bis 4.14), soweit es der erste Teil von Schritt 17d braucht:
//!
//! ```webidl
//! [Exposed=Window]
//! interface CharacterData : Node {
//!   attribute [LegacyNullToEmptyString] DOMString data;
//!   readonly attribute unsigned long length;
//! };
//! CharacterData includes NonDocumentTypeChildNode; // siehe `parent_node.rs`
//! CharacterData includes ChildNode;
//!
//! [Exposed=Window]
//! interface Text : CharacterData {
//!   constructor(optional DOMString data = "");
//! };
//!
//! [Exposed=Window]
//! interface CDATASection : Text {
//! };
//!
//! [Exposed=Window]
//! interface ProcessingInstruction : CharacterData {
//!   readonly attribute DOMString target;
//! };
//!
//! [Exposed=Window]
//! interface Comment : CharacterData {
//!   constructor(optional DOMString data = "");
//! };
//! ```
//!
//! Die Operationen auf Teilen der Daten (`substringData` und die übrigen),
//! `splitText` und `wholeText` kommen mit dem zweiten Teil.

#![forbid(unsafe_code)]

use mb_base::DomString;
use mb_dom::{Document, NodeId};
use mb_js::agent::{Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::heap::{Local, Scope};
use mb_js::platform::{Attribute, Interface, illegal_constructor, require_new_target};

use super::node::{NODE, replace_data, this_node, wrap_new};
use super::parent_node::{self, IN_CHARACTER_DATA};
use super::{
    dom_string_value, entry, interface_object, number, require_arguments, to_dom_string,
    to_dom_string_null_empty,
};
use crate::script::host::window_host;

static OBJECT: Builtin = interface_object("CharacterData", 0, illegal_constructor);

static DATA_GETTER: Builtin = entry("get data", 0, get_data);
static DATA_SETTER: Builtin = entry("set data", 1, set_data);
static LENGTH_GETTER: Builtin = entry("get length", 0, get_length);

static ATTRIBUTES: [Attribute; 4] = [
    Attribute::writable("data", &DATA_GETTER, &DATA_SETTER),
    Attribute::readonly("length", &LENGTH_GETTER),
    Attribute::readonly(
        "previousElementSibling",
        &parent_node::CHARACTER_DATA_PREVIOUS_ELEMENT_SIBLING,
    ),
    Attribute::readonly(
        "nextElementSibling",
        &parent_node::CHARACTER_DATA_NEXT_ELEMENT_SIBLING,
    ),
];

static OPERATIONS: [Builtin; 4] = [
    entry("before", 0, parent_node::before::<IN_CHARACTER_DATA>),
    entry("after", 0, parent_node::after::<IN_CHARACTER_DATA>),
    entry(
        "replaceWith",
        0,
        parent_node::replace_with::<IN_CHARACTER_DATA>,
    ),
    entry("remove", 0, parent_node::remove::<IN_CHARACTER_DATA>),
];

/// Die Schnittstelle `CharacterData`.
pub(crate) static CHARACTER_DATA: Interface = Interface {
    parent: Some(&NODE),
    attributes: &ATTRIBUTES,
    operations: &OPERATIONS,
    unscopables: &parent_node::CHILD_NODE_UNSCOPABLES,
    ..Interface::new("CharacterData", &OBJECT)
};

static TEXT_OBJECT: Builtin = interface_object("Text", 0, construct_text);

/// Die Schnittstelle `Text`.
pub(crate) static TEXT: Interface = Interface {
    parent: Some(&CHARACTER_DATA),
    ..Interface::new("Text", &TEXT_OBJECT)
};

static CDATA_SECTION_OBJECT: Builtin = interface_object("CDATASection", 0, illegal_constructor);

/// Die Schnittstelle `CDATASection`.
pub(crate) static CDATA_SECTION: Interface = Interface {
    parent: Some(&TEXT),
    ..Interface::new("CDATASection", &CDATA_SECTION_OBJECT)
};

static PROCESSING_INSTRUCTION_OBJECT: Builtin =
    interface_object("ProcessingInstruction", 0, illegal_constructor);

static TARGET_GETTER: Builtin = entry("get target", 0, get_target);

static PROCESSING_INSTRUCTION_ATTRIBUTES: [Attribute; 1] =
    [Attribute::readonly("target", &TARGET_GETTER)];

/// Die Schnittstelle `ProcessingInstruction`.
pub(crate) static PROCESSING_INSTRUCTION: Interface = Interface {
    parent: Some(&CHARACTER_DATA),
    attributes: &PROCESSING_INSTRUCTION_ATTRIBUTES,
    ..Interface::new("ProcessingInstruction", &PROCESSING_INSTRUCTION_OBJECT)
};

static COMMENT_OBJECT: Builtin = interface_object("Comment", 0, construct_comment);

/// Die Schnittstelle `Comment`.
pub(crate) static COMMENT: Interface = Interface {
    parent: Some(&CHARACTER_DATA),
    ..Interface::new("Comment", &COMMENT_OBJECT)
};

fn get_data<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &CHARACTER_DATA)?;
    let data = host
        .document
        .borrow()
        .data(node)
        .cloned()
        .unwrap_or_default();
    dom_string_value(agent, scope, &data)
}

fn set_data<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &CHARACTER_DATA)?;
    require_arguments(agent, call, 1)?;
    let value = call.argument(agent, scope, 0);
    let value = to_dom_string_null_empty(agent, scope, value)?;
    replace_data(&host, node, value)?;
    Ok(mb_js::platform::idl::undefined(agent, scope))
}

/// `length`: die Zahl der Codeeinheiten.
fn get_length<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &CHARACTER_DATA)?;
    let length = host.document.borrow().data(node).map_or(0, DomString::len);
    // Daten im Speicher des Dokuments sind kürzer als 2⁵³.
    #[allow(clippy::cast_precision_loss)]
    let length = length as f64;
    Ok(number(agent, scope, length))
}

fn get_target<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &PROCESSING_INSTRUCTION)?;
    let target = host
        .document
        .borrow()
        .target(node)
        .cloned()
        .unwrap_or_default();
    dom_string_value(agent, scope, &target)
}

/// Die Konstruktoren von `Text` und `Comment`: ein neuer Knoten im
/// Dokument des Fensters mit `data`.
fn construct<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    interface: &'static Interface,
    create: fn(&mut Document, DomString) -> NodeId,
) -> Completion<Local<'s>> {
    require_new_target(agent, call)?;
    let data = match call.arguments.first() {
        Some(&data) if !agent.heap().get(data).is_undefined() => to_dom_string(agent, scope, data)?,
        _ => DomString::default(),
    };
    let host = window_host(agent)?;
    let node = create(&mut host.document.borrow_mut(), data);
    host.charge_growth()?;
    wrap_new(agent, scope, call, &host, interface, node)
}

fn construct_text<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    construct(agent, scope, call, &TEXT, Document::create_text)
}

fn construct_comment<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    construct(agent, scope, call, &COMMENT, Document::create_comment)
}
