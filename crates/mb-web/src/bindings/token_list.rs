//! `DOMTokenList` (DOM Standard, Abschnitt 7.1) und die Attribute, die eine
//! liefern:
//!
//! ```webidl
//! [Exposed=Window]
//! interface DOMTokenList {
//!   readonly attribute unsigned long length;
//!   getter DOMString? item(unsigned long index);
//!   boolean contains(DOMString token);
//!   [CEReactions] undefined add(DOMString... tokens);
//!   [CEReactions] undefined remove(DOMString... tokens);
//!   [CEReactions] boolean toggle(DOMString token, optional boolean force);
//!   [CEReactions] boolean replace(DOMString token, DOMString newToken);
//!   boolean supports(DOMString token);
//!   [CEReactions] stringifier attribute DOMString value;
//!   iterable<DOMString>;
//! };
//! partial interface Element {
//!   [SameObject, PutForwards=value] readonly attribute DOMTokenList classList;
//! };
//! // HTML: relList an a, area, form und link; sizes und blocking an link;
//! // blocking an script und style; sandbox an iframe; htmlFor an output.
//! ```
//!
//! Eine Liste gehört zu einem Element und einem Attribut ohne Namensraum
//! ([`associated`], Platz 1 hält die Nummer ihrer Art in [`KINDS`]). Sie
//! hat keine eigene Kopie der Wörter: Jeder Zugriff liest den Wert des
//! Attributs und zerlegt ihn neu ([`token_list::token_set`]); das
//! bezahlen [`attribute_value`] mit der Länge des Werts und [`parse`] mit
//! der Zahl der Wörter. Änderungen schreiben den Wert wie `setAttribute`
//! ([`set_attribute_value`]).
//!
//! [PutForwards=value]: Der Setter von `classList` und den anderen liest
//! die Liste mit [[Get]] am Objekt und setzt dort `value` mit [[Set]], so
//! wie WebIDL es verlangt (Abschnitt 3.7.6); ein überschriebener Getter
//! oder Setter wirkt also.

#![forbid(unsafe_code)]

use std::rc::Rc;

use mb_base::DomString;
use mb_dom::{NodeId, token_list};
use mb_js::agent::{Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::heap::{Local, Scope};
use mb_js::operations::{get, set};
use mb_js::platform::idl::{self, Integer};
use mb_js::platform::{
    Attribute, Indexed, Interface, illegal_constructor, slot, this_object, throw_type_error,
};

use super::associated::{Associated, associated, owner_of, this_associated};
use super::attributes::{attribute_value, set_attribute_value};
use super::element::ELEMENT;
use super::html_element::{
    HTML_ANCHOR_ELEMENT, HTML_AREA_ELEMENT, HTML_FORM_ELEMENT, HTML_I_FRAME_ELEMENT,
    HTML_LINK_ELEMENT, HTML_OUTPUT_ELEMENT, HTML_SCRIPT_ELEMENT, HTML_STYLE_ELEMENT,
};
use super::node::node_of;
use super::{
    boolean, dom_string_value, entry, interface_object, is_object, null, number, require_arguments,
    spend_nodes, spend_units, throw_dom_error, to_dom_string,
};
use crate::script::host::{WindowHost, window_host};

/// Eine Art von Liste: wo sie steht, welches Attribut sie zeigt und welche
/// Wörter `supports()` kennt.
pub(crate) struct Kind {
    /// Die Schnittstelle mit dem Attribut; `this` muss sie haben.
    interface: &'static Interface,
    /// Der Name des IDL-Attributs, für [PutForwards].
    idl: &'static str,
    /// Der lokale Name des Inhaltsattributs.
    local_name: &'static str,
    /// Die *supported tokens*, klein geschrieben; ohne sie wirft
    /// `supports()` einen TypeError.
    supported: Option<&'static [&'static str]>,
}

/// `rel` an `a`, `area` und `form`: Alle drei möglichen Wörter. Dieser
/// Browser öffnet keine weiteren Fenster, also gibt es nie einen
/// *opener*, den `noopener` trennen müsste.
const HYPERLINK_REL: &[&str] = &["noopener", "noreferrer", "opener"];

/// `rel` an `link`: nur, was die Seite verarbeitet
/// ([`crate::page`] lädt Stylesheets und lässt alternative aus).
/// Festgelegt von diesem Browser.
const LINK_REL: &[&str] = &["alternate", "stylesheet"];

/// `blocking`: das einzige Wort des Standards.
const BLOCKING: &[&str] = &["render"];

/// `sandbox` an `iframe`: die Schlüsselwörter des Standards.
const SANDBOX: &[&str] = &[
    "allow-downloads",
    "allow-forms",
    "allow-modals",
    "allow-orientation-lock",
    "allow-pointer-lock",
    "allow-popups",
    "allow-popups-to-escape-sandbox",
    "allow-presentation",
    "allow-same-origin",
    "allow-scripts",
    "allow-top-navigation",
    "allow-top-navigation-by-user-activation",
    "allow-top-navigation-to-custom-protocols",
];

const CLASS_LIST: u8 = 0;
const ANCHOR_REL: u8 = 1;
const AREA_REL: u8 = 2;
const FORM_REL: u8 = 3;
const LINK_REL_LIST: u8 = 4;
const LINK_SIZES: u8 = 5;
const LINK_BLOCKING: u8 = 6;
const SCRIPT_BLOCKING: u8 = 7;
const STYLE_BLOCKING: u8 = 8;
const IFRAME_SANDBOX: u8 = 9;
const OUTPUT_FOR: u8 = 10;

/// Die Arten, nach Nummer.
static KINDS: [Kind; 11] = [
    Kind {
        interface: &ELEMENT,
        idl: "classList",
        local_name: "class",
        supported: None,
    },
    Kind {
        interface: &HTML_ANCHOR_ELEMENT,
        idl: "relList",
        local_name: "rel",
        supported: Some(HYPERLINK_REL),
    },
    Kind {
        interface: &HTML_AREA_ELEMENT,
        idl: "relList",
        local_name: "rel",
        supported: Some(HYPERLINK_REL),
    },
    Kind {
        interface: &HTML_FORM_ELEMENT,
        idl: "relList",
        local_name: "rel",
        supported: Some(HYPERLINK_REL),
    },
    Kind {
        interface: &HTML_LINK_ELEMENT,
        idl: "relList",
        local_name: "rel",
        supported: Some(LINK_REL),
    },
    Kind {
        interface: &HTML_LINK_ELEMENT,
        idl: "sizes",
        local_name: "sizes",
        supported: None,
    },
    Kind {
        interface: &HTML_LINK_ELEMENT,
        idl: "blocking",
        local_name: "blocking",
        supported: Some(BLOCKING),
    },
    Kind {
        interface: &HTML_SCRIPT_ELEMENT,
        idl: "blocking",
        local_name: "blocking",
        supported: Some(BLOCKING),
    },
    Kind {
        interface: &HTML_STYLE_ELEMENT,
        idl: "blocking",
        local_name: "blocking",
        supported: Some(BLOCKING),
    },
    Kind {
        interface: &HTML_I_FRAME_ELEMENT,
        idl: "sandbox",
        local_name: "sandbox",
        supported: Some(SANDBOX),
    },
    Kind {
        interface: &HTML_OUTPUT_ELEMENT,
        idl: "htmlFor",
        local_name: "for",
        supported: None,
    },
];

// Die Attribute an den Elementen

/// Getter und Setter des Attributs der Art `$kind`.
macro_rules! token_list_attribute {
    ($name:literal, $kind:expr) => {
        Attribute::writable(
            $name,
            {
                static GETTER: Builtin = entry(concat!("get ", $name), 0, get_list::<{ $kind }>);
                &GETTER
            },
            {
                static SETTER: Builtin = entry(
                    concat!("set ", $name),
                    1,
                    ce_reactions!(set_list::<{ $kind }>),
                );
                &SETTER
            },
        )
    };
}

/// Getter und Setter von `classList` an `Element`.
pub(crate) static CLASS_LIST_GETTER: Builtin = entry("get classList", 0, get_list::<CLASS_LIST>);
pub(crate) static CLASS_LIST_SETTER: Builtin =
    entry("set classList", 1, ce_reactions!(set_list::<CLASS_LIST>));
/// `relList` an `a`.
pub(crate) static ANCHOR_TOKEN_LISTS: [Attribute; 1] =
    [token_list_attribute!("relList", ANCHOR_REL)];
/// `relList` an `area`.
pub(crate) static AREA_TOKEN_LISTS: [Attribute; 1] = [token_list_attribute!("relList", AREA_REL)];
/// `relList` an `form`.
pub(crate) static FORM_TOKEN_LISTS: [Attribute; 1] = [token_list_attribute!("relList", FORM_REL)];
/// `relList`, `sizes` und `blocking` an `link`.
pub(crate) static LINK_TOKEN_LISTS: [Attribute; 3] = [
    token_list_attribute!("relList", LINK_REL_LIST),
    token_list_attribute!("sizes", LINK_SIZES),
    token_list_attribute!("blocking", LINK_BLOCKING),
];
/// `blocking` an `script`.
pub(crate) static SCRIPT_TOKEN_LISTS: [Attribute; 1] =
    [token_list_attribute!("blocking", SCRIPT_BLOCKING)];
/// `blocking` an `style`.
pub(crate) static STYLE_TOKEN_LISTS: [Attribute; 1] =
    [token_list_attribute!("blocking", STYLE_BLOCKING)];
/// `sandbox` an `iframe`.
pub(crate) static IFRAME_TOKEN_LISTS: [Attribute; 1] =
    [token_list_attribute!("sandbox", IFRAME_SANDBOX)];
/// `htmlFor` an `output`.
pub(crate) static OUTPUT_TOKEN_LISTS: [Attribute; 1] =
    [token_list_attribute!("htmlFor", OUTPUT_FOR)];

/// `this` mit der Schnittstelle der Art `KIND`.
fn this_owner<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    kind: u8,
) -> Completion<Local<'s>> {
    let interface = kind_of(kind).interface;
    this_object(agent, scope, call, interface)
}

fn kind_of(kind: u8) -> &'static Kind {
    KINDS.get(usize::from(kind)).unwrap_or(&KINDS[0])
}

/// Der Getter: die Liste des Elements, immer dieselbe ([SameObject]).
fn get_list<'s, const KIND: u8>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_owner(agent, scope, call, KIND)?;
    let element = node_of(agent, scope, this).ok_or_else(|| throw_type_error(agent))?;
    let host = window_host(agent)?;
    let kind = number(agent, scope, f64::from(KIND));
    associated(
        agent,
        scope,
        &host,
        element,
        Associated::TokenList(KIND),
        &DOM_TOKEN_LIST,
        &[kind],
    )
}

/// Der Setter mit [PutForwards=value] (WebIDL, Abschnitt 3.7.6).
fn set_list<'s, const KIND: u8>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_owner(agent, scope, call, KIND)?;
    require_arguments(agent, call, 1)?;
    let value = call.argument(agent, scope, 0);
    let units: Vec<u16> = kind_of(KIND).idl.encode_utf16().collect();
    let key = agent.key_from_units(scope, &units)?;
    let list = get(agent, scope, this, key)?;
    if !is_object(agent, list) {
        return Err(throw_type_error(agent));
    }
    let units: Vec<u16> = "value".encode_utf16().collect();
    let key = agent.key_from_units(scope, &units)?;
    set(agent, scope, list, key, value, false)?;
    Ok(idl::undefined(agent, scope))
}

// DOMTokenList

static TOKEN_LIST_OBJECT: Builtin = interface_object("DOMTokenList", 0, illegal_constructor);
static LENGTH_GETTER: Builtin = entry("get length", 0, get_length);
static VALUE_GETTER: Builtin = entry("get value", 0, get_value);
static VALUE_SETTER: Builtin = entry("set value", 1, ce_reactions!(set_value));

static ATTRIBUTES: [Attribute; 2] = [
    Attribute::readonly("length", &LENGTH_GETTER),
    Attribute::writable("value", &VALUE_GETTER, &VALUE_SETTER),
];

static OPERATIONS: [Builtin; 8] = [
    entry("item", 1, item),
    entry("contains", 1, contains),
    entry("add", 0, ce_reactions!(add)),
    entry("remove", 0, ce_reactions!(remove)),
    entry("toggle", 1, ce_reactions!(toggle)),
    entry("replace", 2, ce_reactions!(replace)),
    entry("supports", 1, supports),
    entry("toString", 0, get_value),
];

static INDEXED: Indexed = Indexed {
    length: indexed_length,
    getter: indexed_item,
};

/// Die Schnittstelle `DOMTokenList`.
pub(crate) static DOM_TOKEN_LIST: Interface = Interface {
    attributes: &ATTRIBUTES,
    operations: &OPERATIONS,
    indexed: Some(&INDEXED),
    value_iterable: true,
    ..Interface::new("DOMTokenList", &TOKEN_LIST_OBJECT)
};

/// Eine Liste mit Element und Art.
struct List {
    host: Rc<WindowHost>,
    element: NodeId,
    kind: &'static Kind,
}

/// Die Art einer Liste aus Platz 1.
fn list_kind(agent: &Agent, scope: &Scope, list: Local<'_>) -> &'static Kind {
    let number = agent.heap().get(slot(agent, scope, list, 1)).as_number();
    let index = number.filter(|&number| (0.0..=f64::from(u8::MAX)).contains(&number));
    // Die Nummer stammt aus `get_list` und ist ganz.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    kind_of(index.map_or(0, |number| number as u8))
}

fn this_list(agent: &mut Agent, scope: &Scope, call: &BuiltinCall<'_, '_>) -> Completion<List> {
    let (host, list, element) = this_associated(agent, scope, call, &DOM_TOKEN_LIST)?;
    Ok(List {
        host,
        element,
        kind: list_kind(agent, scope, list),
    })
}

fn list_of(agent: &mut Agent, scope: &Scope, list: Local<'_>) -> Completion<List> {
    let element = owner_of(agent, scope, list)?;
    Ok(List {
        host: window_host(agent)?,
        element,
        kind: list_kind(agent, scope, list),
    })
}

impl List {
    /// Der Wert des Attributs, `None` ohne Attribut; bezahlt mit seiner
    /// Länge.
    fn value(&self, agent: &Agent) -> Completion<Option<DomString>> {
        attribute_value(agent, &self.host, self.element, self.kind.local_name)
    }

    /// Die Codeeinheiten des Werts, `None` ohne Attribut.
    fn units(&self, agent: &Agent) -> Completion<Option<Vec<u16>>> {
        Ok(self.value(agent)?.map(|value| value.code_units().collect()))
    }

    /// Die Wörter (*token set*) als Kopien, für Änderungen.
    fn tokens(&self, agent: &Agent) -> Completion<(bool, Vec<DomString>)> {
        let Some(units) = self.units(agent)? else {
            return Ok((false, Vec::new()));
        };
        let tokens = parse(agent, &units)?
            .into_iter()
            .map(DomString::from_code_units)
            .collect();
        Ok((true, tokens))
    }

    /// *update steps*: Ohne Attribut und ohne Wörter bleibt alles, sonst
    /// wird die Liste zum Wert des Attributs.
    fn update(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        had_attribute: bool,
        tokens: &[DomString],
    ) -> Completion<()> {
        if !had_attribute && tokens.is_empty() {
            return Ok(());
        }
        let value = token_list::serialize(tokens);
        spend_units(agent, value.len())?;
        set_attribute_value(
            agent,
            scope,
            &self.host,
            self.element,
            self.kind.local_name,
            value,
        )
    }
}

/// Die Wörter von `units` ohne doppelte; bezahlt je Wort wie ein Knoten,
/// denn jedes geht durch die Menge der schon gesehenen.
fn parse<'u>(agent: &Agent, units: &'u [u16]) -> Completion<Vec<&'u [u16]>> {
    spend_nodes(agent, token_list::count_tokens(units))?;
    Ok(token_list::token_set(units))
}

/// Das Wort am Index `index`.
fn token_at(list: &List, agent: &Agent, index: u32) -> Completion<Option<DomString>> {
    let Some(units) = list.units(agent)? else {
        return Ok(None);
    };
    let tokens = parse(agent, &units)?;
    Ok(usize::try_from(index)
        .ok()
        .and_then(|index| tokens.get(index))
        .map(|token| DomString::from_code_units(token)))
}

/// Wie viele Wörter die Liste hat.
fn token_count(list: &List, agent: &Agent) -> Completion<u32> {
    let Some(units) = list.units(agent)? else {
        return Ok(0);
    };
    let length = parse(agent, &units)?.len();
    Ok(u32::try_from(length).unwrap_or(u32::MAX))
}

fn indexed_length(agent: &mut Agent, scope: &Scope, list: Local<'_>) -> Completion<u32> {
    let list = list_of(agent, scope, list)?;
    token_count(&list, agent)
}

fn indexed_item<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    list: Local<'_>,
    index: u32,
) -> Completion<Local<'s>> {
    let list = list_of(agent, scope, list)?;
    match token_at(&list, agent, index)? {
        Some(token) => dom_string_value(agent, scope, &token),
        None => Ok(idl::undefined(agent, scope)),
    }
}

fn get_length<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let list = this_list(agent, scope, call)?;
    let length = token_count(&list, agent)?;
    Ok(number(agent, scope, f64::from(length)))
}

/// `value` und `toString()`: der Wert des Attributs, ohne ihn leer.
fn get_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let list = this_list(agent, scope, call)?;
    let value = list.value(agent)?.unwrap_or_default();
    dom_string_value(agent, scope, &value)
}

fn set_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let list = this_list(agent, scope, call)?;
    require_arguments(agent, call, 1)?;
    let value = call.argument(agent, scope, 0);
    let value = to_dom_string(agent, scope, value)?;
    set_attribute_value(
        agent,
        scope,
        &list.host,
        list.element,
        list.kind.local_name,
        value,
    )?;
    Ok(idl::undefined(agent, scope))
}

fn item<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let list = this_list(agent, scope, call)?;
    require_arguments(agent, call, 1)?;
    let index = call.argument(agent, scope, 0);
    let index = idl::to_unsigned_long(agent, scope, index, Integer::Wrap)?;
    match token_at(&list, agent, index)? {
        Some(token) => dom_string_value(agent, scope, &token),
        None => Ok(null(agent, scope)),
    }
}

fn contains<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let list = this_list(agent, scope, call)?;
    require_arguments(agent, call, 1)?;
    let token = call.argument(agent, scope, 0);
    let token = to_dom_string(agent, scope, token)?;
    let token: Vec<u16> = token.code_units().collect();
    let found = match list.units(agent)? {
        Some(units) => parse(agent, &units)?.contains(&token.as_slice()),
        None => false,
    };
    Ok(boolean(agent, scope, found))
}

/// Alle Argumente als `DOMString`, geprüft wie bei `add` und `remove`;
/// bezahlt mit ihrer Länge.
fn token_arguments(
    agent: &mut Agent,
    scope: &Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Vec<DomString>> {
    let mut tokens = Vec::with_capacity(call.arguments.len());
    for &argument in call.arguments {
        tokens.push(to_dom_string(agent, scope, argument)?);
    }
    let units = tokens
        .iter()
        .fold(0usize, |sum, token| sum.saturating_add(token.len()));
    spend_units(agent, units)?;
    for token in &tokens {
        if let Err(error) = token_list::validate_token(token) {
            return Err(throw_dom_error(agent, scope, call.realm, error));
        }
    }
    Ok(tokens)
}

fn add<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let list = this_list(agent, scope, call)?;
    let added = token_arguments(agent, scope, call)?;
    let (had_attribute, mut tokens) = list.tokens(agent)?;
    token_list::add(&mut tokens, &added);
    list.update(agent, scope, had_attribute, &tokens)?;
    Ok(idl::undefined(agent, scope))
}

fn remove<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let list = this_list(agent, scope, call)?;
    let removed = token_arguments(agent, scope, call)?;
    let (had_attribute, mut tokens) = list.tokens(agent)?;
    token_list::remove(&mut tokens, &removed);
    list.update(agent, scope, had_attribute, &tokens)?;
    Ok(idl::undefined(agent, scope))
}

/// `toggle(token, force)`: entfernt das Wort, wenn es da ist und `force`
/// nicht `true` ist, fügt es an, wenn es fehlt und `force` nicht `false`
/// ist; das Ergebnis sagt, ob es danach da ist.
fn toggle<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let list = this_list(agent, scope, call)?;
    require_arguments(agent, call, 1)?;
    let token = call.argument(agent, scope, 0);
    let token = to_dom_string(agent, scope, token)?;
    let force = call.argument(agent, scope, 1);
    let force = if agent.heap().get(force).is_undefined() {
        None
    } else {
        Some(idl::to_boolean(agent, force))
    };
    spend_units(agent, token.len())?;
    if let Err(error) = token_list::validate_token(&token) {
        return Err(throw_dom_error(agent, scope, call.realm, error));
    }
    let (had_attribute, mut tokens) = list.tokens(agent)?;
    let present = if tokens.contains(&token) {
        if force == Some(true) {
            true
        } else {
            token_list::remove(&mut tokens, std::slice::from_ref(&token));
            list.update(agent, scope, had_attribute, &tokens)?;
            false
        }
    } else if force == Some(false) {
        false
    } else {
        tokens.push(token);
        list.update(agent, scope, had_attribute, &tokens)?;
        true
    };
    Ok(boolean(agent, scope, present))
}

fn replace<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let list = this_list(agent, scope, call)?;
    require_arguments(agent, call, 2)?;
    let token = call.argument(agent, scope, 0);
    let token = to_dom_string(agent, scope, token)?;
    let new_token = call.argument(agent, scope, 1);
    let new_token = to_dom_string(agent, scope, new_token)?;
    spend_units(agent, token.len().saturating_add(new_token.len()))?;
    if let Err(error) = token_list::validate_replacement(&token, &new_token) {
        return Err(throw_dom_error(agent, scope, call.realm, error));
    }
    let (had_attribute, mut tokens) = list.tokens(agent)?;
    if !token_list::replace(&mut tokens, &token, &new_token) {
        return Ok(boolean(agent, scope, false));
    }
    list.update(agent, scope, had_attribute, &tokens)?;
    Ok(boolean(agent, scope, true))
}

/// `supports(token)`: Ohne *supported tokens* ein TypeError, sonst ob das
/// Wort, klein geschrieben, eines davon ist.
fn supports<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let list = this_list(agent, scope, call)?;
    require_arguments(agent, call, 1)?;
    let token = call.argument(agent, scope, 0);
    let token = to_dom_string(agent, scope, token)?;
    let Some(supported) = list.kind.supported else {
        return Err(throw_type_error(agent));
    };
    let lowered = token.to_ascii_lowercase();
    let found = supported
        .iter()
        .any(|word| lowered.code_units().eq(word.encode_utf16()));
    Ok(boolean(agent, scope, found))
}
