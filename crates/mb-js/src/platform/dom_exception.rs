//! DOMException (WebIDL, Abschnitte 2.8.1 und 3.14.1): eine Schnittstelle
//! wie jede andere, deren Prototyp aber auf %Error.prototype% zeigt und
//! deren Objekte [[ErrorData]] haben ([`Interface::exception`]). Die Plätze
//! halten Name und Nachricht; `code` kommt aus der Tabelle der Namen.

#![forbid(unsafe_code)]

use super::idl::to_dom_string;
use super::{
    Attribute, Constant, Interface, create_platform_object, create_platform_object_for,
    require_new_target, slot, this_object, units,
};
use crate::agent::{Abrupt, Agent, Completion};
use crate::builtin::{Builtin, BuiltinCall};
use crate::heap::{Local, Scope};
use crate::realm::RealmId;
use crate::value::{Kind, Value};

/// Der Platz mit dem Namen (*name*).
pub(crate) const NAME: usize = 0;
/// Der Platz mit der Nachricht (*message*).
pub(crate) const MESSAGE: usize = 1;

static OBJECT: Builtin = Builtin {
    name: "DOMException",
    length: 0,
    constructor: true,
    behaviour: construct,
};

static NAME_GETTER: Builtin = getter("get name", name);
static MESSAGE_GETTER: Builtin = getter("get message", message);
static CODE_GETTER: Builtin = getter("get code", code);

static ATTRIBUTES: [Attribute; 3] = [
    Attribute::readonly("name", &NAME_GETTER),
    Attribute::readonly("message", &MESSAGE_GETTER),
    Attribute::readonly("code", &CODE_GETTER),
];

static CONSTANTS: [Constant; 25] = [
    constant("INDEX_SIZE_ERR", 1),
    constant("DOMSTRING_SIZE_ERR", 2),
    constant("HIERARCHY_REQUEST_ERR", 3),
    constant("WRONG_DOCUMENT_ERR", 4),
    constant("INVALID_CHARACTER_ERR", 5),
    constant("NO_DATA_ALLOWED_ERR", 6),
    constant("NO_MODIFICATION_ALLOWED_ERR", 7),
    constant("NOT_FOUND_ERR", 8),
    constant("NOT_SUPPORTED_ERR", 9),
    constant("INUSE_ATTRIBUTE_ERR", 10),
    constant("INVALID_STATE_ERR", 11),
    constant("SYNTAX_ERR", 12),
    constant("INVALID_MODIFICATION_ERR", 13),
    constant("NAMESPACE_ERR", 14),
    constant("INVALID_ACCESS_ERR", 15),
    constant("VALIDATION_ERR", 16),
    constant("TYPE_MISMATCH_ERR", 17),
    constant("SECURITY_ERR", 18),
    constant("NETWORK_ERR", 19),
    constant("ABORT_ERR", 20),
    constant("URL_MISMATCH_ERR", 21),
    constant("QUOTA_EXCEEDED_ERR", 22),
    constant("TIMEOUT_ERR", 23),
    constant("INVALID_NODE_TYPE_ERR", 24),
    constant("DATA_CLONE_ERR", 25),
];

/// Die Namen mit einem Code aus der Tabelle der Namen (*error names
/// table*, Abschnitt 2.8.1). Alle anderen Namen haben den Code 0, auch die
/// gestrichenen DOMStringSizeError, NoDataAllowedError und
/// ValidationError.
static CODES: [(&str, u16); 22] = [
    ("IndexSizeError", 1),
    ("HierarchyRequestError", 3),
    ("WrongDocumentError", 4),
    ("InvalidCharacterError", 5),
    ("NoModificationAllowedError", 7),
    ("NotFoundError", 8),
    ("NotSupportedError", 9),
    ("InUseAttributeError", 10),
    ("InvalidStateError", 11),
    ("SyntaxError", 12),
    ("InvalidModificationError", 13),
    ("NamespaceError", 14),
    ("InvalidAccessError", 15),
    ("TypeMismatchError", 17),
    ("SecurityError", 18),
    ("NetworkError", 19),
    ("AbortError", 20),
    ("URLMismatchError", 21),
    ("QuotaExceededError", 22),
    ("TimeoutError", 23),
    ("InvalidNodeTypeError", 24),
    ("DataCloneError", 25),
];

/// Die Schnittstelle DOMException:
///
/// ```webidl
/// [Exposed=*, Serializable]
/// interface DOMException {
///   constructor(optional DOMString message = "", optional DOMString name = "Error");
///   readonly attribute DOMString name;
///   readonly attribute DOMString message;
///   readonly attribute unsigned short code;
///   const unsigned short INDEX_SIZE_ERR = 1;
///   // und so weiter bis DATA_CLONE_ERR = 25
/// };
/// ```
///
/// [Serializable] fehlt noch.
pub static DOM_EXCEPTION: Interface = Interface {
    constants: &CONSTANTS,
    attributes: &ATTRIBUTES,
    exception: true,
    ..Interface::new("DOMException", &OBJECT)
};

const fn getter(name: &'static str, behaviour: crate::builtin::Behaviour) -> Builtin {
    Builtin {
        name,
        length: 0,
        constructor: false,
        behaviour,
    }
}

const fn constant(name: &'static str, value: u16) -> Constant {
    Constant {
        name,
        value: value as f64,
    }
}

/// Der Code eines Namens aus der Tabelle der Namen, sonst 0.
pub(crate) fn legacy_code(name: &[u16]) -> u16 {
    CODES
        .iter()
        .find(|(entry, _)| entry.encode_utf16().eq(name.iter().copied()))
        .map_or(0, |&(_, code)| code)
}

/// Ein optionales Argument vom Typ DOMString mit dem Vorgabewert
/// `default`, der für *undefined* gilt (Abschnitt 3.7.1, Schritt 1.3 mit
/// *overload resolution*).
fn optional_string<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    index: usize,
    default: &str,
) -> Completion<Local<'s>> {
    let value = call.argument(agent, scope, index);
    if agent.heap().get(value).is_undefined() {
        return Ok(agent.heap_mut().alloc_string(scope, &units(default))?);
    }
    to_dom_string(agent, scope, value)
}

/// `new DOMException(message, name)`: erst die Argumente, dann das Objekt,
/// dann Name und Nachricht (*constructor steps*).
fn construct<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    require_new_target(agent, call)?;
    let message = optional_string(agent, scope, call, 0, "")?;
    let name = optional_string(agent, scope, call, 1, "Error")?;
    create_platform_object_for(agent, scope, call, &DOM_EXCEPTION, &[name, message])
}

fn name<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &DOM_EXCEPTION)?;
    Ok(slot(agent, scope, this, NAME))
}

fn message<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &DOM_EXCEPTION)?;
    Ok(slot(agent, scope, this, MESSAGE))
}

fn code<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &DOM_EXCEPTION)?;
    let name = slot(agent, scope, this, NAME);
    let heap = agent.heap();
    let code = match heap.get(name).kind() {
        Kind::String(string) => legacy_code(&heap.string_units(string)),
        _ => 0,
    };
    Ok(heap.local(scope, Value::int32(i32::from(code))))
}

/// Eine neue DOMException im Realm `realm` mit dem Namen `name` und der
/// Nachricht `message`.
pub(crate) fn create_dom_exception<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    realm: RealmId,
    name: &str,
    message: &str,
) -> Completion<Local<'s>> {
    let name = agent.heap_mut().alloc_string(scope, &units(name))?;
    let message = agent.heap_mut().alloc_string(scope, &units(message))?;
    create_platform_object(agent, scope, realm, &DOM_EXCEPTION, &[name, message])
}

/// Wirft eine neue DOMException aus dem Realm `realm` (*throw* mit einem
/// Namen aus der Tabelle, Abschnitt 3.14.3). Der Realm ist der aktuelle,
/// also der der eingebauten Funktion, die wirft (`call.realm`).
pub fn throw_dom_exception(
    agent: &mut Agent,
    scope: &Scope,
    realm: RealmId,
    name: &str,
    message: &str,
) -> Abrupt {
    match create_dom_exception(agent, scope, realm, name, message) {
        Ok(exception) => agent.throw_value(exception),
        Err(abrupt) => abrupt,
    }
}
