//! `CharacterData` (DOM Standard, Abschnitt 4.10) mit `Text`,
//! `CDATASection`, `ProcessingInstruction` und `Comment` (Abschnitte 4.11
//! bis 4.14):
//!
//! ```webidl
//! [Exposed=Window]
//! interface CharacterData : Node {
//!   attribute [LegacyNullToEmptyString] DOMString data;
//!   readonly attribute unsigned long length;
//!   DOMString substringData(unsigned long offset, unsigned long count);
//!   undefined appendData(DOMString data);
//!   undefined insertData(unsigned long offset, DOMString data);
//!   undefined deleteData(unsigned long offset, unsigned long count);
//!   undefined replaceData(unsigned long offset, unsigned long count, DOMString data);
//! };
//! CharacterData includes NonDocumentTypeChildNode; // siehe `parent_node.rs`
//! CharacterData includes ChildNode;
//!
//! [Exposed=Window]
//! interface Text : CharacterData {
//!   constructor(optional DOMString data = "");
//!   [NewObject] Text splitText(unsigned long offset);
//!   readonly attribute DOMString wholeText;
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
//! Es fehlen der Konstruktor von `ProcessingInstruction` und ihre
//! Pseudo-Attribute (`getAttribute` und die übrigen), die der DOM Standard
//! erst seit Kurzem hat.

#![forbid(unsafe_code)]

use mb_base::DomString;
use mb_dom::{Document, NodeId};
use mb_js::agent::{Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::heap::{Local, Scope};
use mb_js::platform::{Attribute, Interface, illegal_constructor, require_new_target};

use super::node::{
    NODE, charge_data_change, finish_mutation, replace_data, replace_data_at, this_node, wrap_new,
    wrap_option,
};
use super::parent_node::{self, IN_CHARACTER_DATA};
use super::{
    dom_string_value, entry, interface_object, measure, number, require_arguments, spend_units,
    throw_dom_error, to_dom_string, to_dom_string_null_empty,
};
use crate::script::host::window_host;
use mb_js::platform::idl::{self, Integer};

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

static OPERATIONS: [Builtin; 9] = [
    entry("substringData", 2, substring_data),
    entry("appendData", 1, append_data),
    entry("insertData", 2, insert_data),
    entry("deleteData", 2, delete_data),
    entry("replaceData", 3, replace_data_operation),
    entry(
        "before",
        0,
        ce_reactions!(parent_node::before::<IN_CHARACTER_DATA>),
    ),
    entry(
        "after",
        0,
        ce_reactions!(parent_node::after::<IN_CHARACTER_DATA>),
    ),
    entry(
        "replaceWith",
        0,
        ce_reactions!(parent_node::replace_with::<IN_CHARACTER_DATA>),
    ),
    entry(
        "remove",
        0,
        ce_reactions!(parent_node::remove::<IN_CHARACTER_DATA>),
    ),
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

static WHOLE_TEXT_GETTER: Builtin = entry("get wholeText", 0, get_whole_text);

static TEXT_ATTRIBUTES: [Attribute; 1] = [Attribute::readonly("wholeText", &WHOLE_TEXT_GETTER)];

static TEXT_OPERATIONS: [Builtin; 1] = [entry("splitText", 1, split_text)];

/// Die Schnittstelle `Text`.
pub(crate) static TEXT: Interface = Interface {
    parent: Some(&CHARACTER_DATA),
    attributes: &TEXT_ATTRIBUTES,
    mixin_attributes: &[&super::slots::TEXT_SLOTTABLE],
    operations: &TEXT_OPERATIONS,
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
    replace_data(agent, scope, &host, node, value)?;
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

// Teile der Daten

/// Ein Argument als `unsigned long`.
fn unsigned_long(
    agent: &mut Agent,
    scope: &Scope,
    call: &BuiltinCall<'_, '_>,
    index: usize,
) -> Completion<u32> {
    let value = call.argument(agent, scope, index);
    idl::to_unsigned_long(agent, scope, value, Integer::Wrap)
}

/// `substringData(offset, count)`: kostet nach der Länge der Kopie.
fn substring_data<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &CHARACTER_DATA)?;
    require_arguments(agent, call, 2)?;
    let offset = unsigned_long(agent, scope, call, 0)?;
    let count = unsigned_long(agent, scope, call, 1)?;
    let length = host.document.borrow().data(node).map_or(0, DomString::len);
    spend_units(agent, length)?;
    let result = host.document.borrow().substring_data(
        node,
        usize::try_from(offset).unwrap_or(usize::MAX),
        usize::try_from(count).unwrap_or(usize::MAX),
    );
    match result {
        Some(Ok(data)) => dom_string_value(agent, scope, &data),
        Some(Err(error)) => Err(throw_dom_error(agent, scope, call.realm, error)),
        None => Ok(idl::undefined(agent, scope)),
    }
}

/// `appendData(data)`
fn append_data<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &CHARACTER_DATA)?;
    require_arguments(agent, call, 1)?;
    let data = call.argument(agent, scope, 0);
    let data = to_dom_string(agent, scope, data)?;
    let length = host.document.borrow().data(node).map_or(0, DomString::len);
    let length = u32::try_from(length).unwrap_or(u32::MAX);
    replace_data_at(agent, scope, call, &host, node, (length, 0), &data)?;
    Ok(idl::undefined(agent, scope))
}

/// `insertData(offset, data)`
fn insert_data<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &CHARACTER_DATA)?;
    require_arguments(agent, call, 2)?;
    let offset = unsigned_long(agent, scope, call, 0)?;
    let data = call.argument(agent, scope, 1);
    let data = to_dom_string(agent, scope, data)?;
    replace_data_at(agent, scope, call, &host, node, (offset, 0), &data)?;
    Ok(idl::undefined(agent, scope))
}

/// `deleteData(offset, count)`
fn delete_data<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &CHARACTER_DATA)?;
    require_arguments(agent, call, 2)?;
    let offset = unsigned_long(agent, scope, call, 0)?;
    let count = unsigned_long(agent, scope, call, 1)?;
    replace_data_at(
        agent,
        scope,
        call,
        &host,
        node,
        (offset, count),
        &DomString::default(),
    )?;
    Ok(idl::undefined(agent, scope))
}

/// `replaceData(offset, count, data)`
fn replace_data_operation<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &CHARACTER_DATA)?;
    require_arguments(agent, call, 3)?;
    let offset = unsigned_long(agent, scope, call, 0)?;
    let count = unsigned_long(agent, scope, call, 1)?;
    let data = call.argument(agent, scope, 2);
    let data = to_dom_string(agent, scope, data)?;
    replace_data_at(agent, scope, call, &host, node, (offset, count), &data)?;
    Ok(idl::undefined(agent, scope))
}

// Text

/// `splitText(offset)`: Die Kopie kostet nach der Länge der Daten, das
/// Einfügen hinter dem Knoten wie `appendChild` nach den Vorfahren. Der
/// neue Knoten zählt mit seinen Daten gegen [`crate::DOM_BYTES`], was der
/// alte verliert, ist frei.
fn split_text<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &TEXT)?;
    require_arguments(agent, call, 1)?;
    let offset = unsigned_long(agent, scope, call, 0)?;
    let offset = usize::try_from(offset).unwrap_or(usize::MAX);
    let length = {
        let document = host.document.borrow();
        if let Some(parent) = document.parent(node) {
            measure(agent, |work| document.measure_ancestors(parent, work))?;
        }
        document.data(node).map_or(0, DomString::len)
    };
    spend_units(agent, length)?;
    let result = host.document.borrow_mut().split_text(node, offset);
    match result {
        Some(Ok(new_node)) => {
            // Erst gutschreiben, was der alte Knoten verliert, dann den neuen
            // bezahlen: Sonst zählte der abgetrennte Rest kurz doppelt.
            charge_data_change(&host, length, offset)?;
            finish_mutation(agent, scope, &host)?;
            wrap_option(agent, scope, &host, Some(new_node))
        }
        Some(Err(error)) => Err(throw_dom_error(agent, scope, call.realm, error)),
        None => Ok(idl::undefined(agent, scope)),
    }
}

/// `wholeText`: kostet nach den Textknoten daneben und ihren Daten.
fn get_whole_text<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &TEXT)?;
    let text = {
        let document = host.document.borrow();
        measure(agent, |work| document.whole_text(node, work))?
    };
    dom_string_value(agent, scope, &text)
}
