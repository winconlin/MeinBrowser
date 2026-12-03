//! `DocumentType` (DOM Standard, Abschnitt 4.6), ohne die Methoden aus
//! `ChildNode` (zweiter Teil von Schritt 17d):
//!
//! ```webidl
//! [Exposed=Window]
//! interface DocumentType : Node {
//!   readonly attribute DOMString name;
//!   readonly attribute DOMString publicId;
//!   readonly attribute DOMString systemId;
//! };
//! ```

#![forbid(unsafe_code)]

use mb_base::DomString;
use mb_dom::Doctype;
use mb_js::agent::{Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::heap::{Local, Scope};
use mb_js::platform::{Attribute, Interface, illegal_constructor};

use super::node::{NODE, this_node};
use super::{dom_string_value, entry, interface_object};

static OBJECT: Builtin = interface_object("DocumentType", 0, illegal_constructor);

static NAME_GETTER: Builtin = entry("get name", 0, get_name);
static PUBLIC_ID_GETTER: Builtin = entry("get publicId", 0, get_public_id);
static SYSTEM_ID_GETTER: Builtin = entry("get systemId", 0, get_system_id);

static ATTRIBUTES: [Attribute; 3] = [
    Attribute::readonly("name", &NAME_GETTER),
    Attribute::readonly("publicId", &PUBLIC_ID_GETTER),
    Attribute::readonly("systemId", &SYSTEM_ID_GETTER),
];

/// Die Schnittstelle `DocumentType`.
pub(crate) static DOCUMENT_TYPE: Interface = Interface {
    parent: Some(&NODE),
    attributes: &ATTRIBUTES,
    ..Interface::new("DocumentType", &OBJECT)
};

/// Ein Getter für ein Feld des Doctypes.
fn field<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    read: fn(&Doctype) -> &DomString,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &DOCUMENT_TYPE)?;
    let value = host
        .document
        .borrow()
        .doctype(node)
        .map(|doctype| read(doctype).clone())
        .unwrap_or_default();
    dom_string_value(agent, scope, &value)
}

fn get_name<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    field(agent, scope, call, |doctype| &doctype.name)
}

fn get_public_id<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    field(agent, scope, call, |doctype| &doctype.public_id)
}

fn get_system_id<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    field(agent, scope, call, |doctype| &doctype.system_id)
}
