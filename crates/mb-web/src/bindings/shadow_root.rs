//! `ShadowRoot` (DOM Standard, Abschnitt 4.8) und die Teile an `Element`,
//! die einen anlegen und lesen (Abschnitt 4.9):
//!
//! ```webidl
//! [Exposed=Window]
//! interface ShadowRoot : DocumentFragment {
//!   readonly attribute ShadowRootMode mode;
//!   readonly attribute boolean delegatesFocus;
//!   readonly attribute SlotAssignmentMode slotAssignment;
//!   readonly attribute boolean clonable;
//!   readonly attribute boolean serializable;
//!   readonly attribute Element host;
//!   attribute EventHandler onslotchange; // siehe `event_handlers.rs`
//! };
//! enum ShadowRootMode { "open", "closed" };
//! enum SlotAssignmentMode { "manual", "named" };
//! ShadowRoot includes DocumentOrShadowRoot; // activeElement, siehe `focus.rs`
//! partial interface ShadowRoot { // siehe `markup.rs`
//!   [CEReactions] undefined setHTMLUnsafe((TrustedHTML or DOMString) html, optional (SetHTMLUnsafeOptions or TrustedHTMLParserOptions) options = {});
//!   DOMString getHTML(optional GetHTMLOptions options = {});
//!   [CEReactions] attribute (TrustedHTML or [LegacyNullToEmptyString] DOMString) innerHTML;
//! };
//! partial interface Element {
//!   ShadowRoot attachShadow(ShadowRootInit init);
//!   readonly attribute ShadowRoot? shadowRoot;
//! };
//! dictionary ShadowRootInit {
//!   required ShadowRootMode mode;
//!   boolean delegatesFocus = false;
//!   SlotAssignmentMode slotAssignment = "named";
//!   boolean clonable = false;
//!   boolean serializable = false;
//!   CustomElementRegistry? customElementRegistry;
//! };
//! ```
//!
//! Den Baum hält `mb-dom` (`shadow.rs`). `innerHTML`, `getHTML()` und
//! `setHTMLUnsafe()` stehen in `markup.rs`, Slots in `slots.rs`;
//! deklarative Shadow Roots legt der HTML-Parser an (seit 22b). Verbietet
//! die Definition eines Custom Element Shadow Roots (*disable shadow*),
//! wirft `attachShadow()` *NotSupportedError* (seit 22c). Es fehlen eigene
//! Registries (22e): Ein Wert für `customElementRegistry` außer *null*
//! wirft einen TypeError.

#![forbid(unsafe_code)]

use mb_dom::{ShadowRoot, ShadowRootMode, SlotAssignment};
use mb_js::agent::{Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::heap::{Local, Scope};
use mb_js::platform::{Attribute, Interface, idl, illegal_constructor, throw_type_error};

use super::custom_elements;
use super::document_fragment::DOCUMENT_FRAGMENT;
use super::element::ELEMENT;
use super::event_handlers;
use super::focus;
use super::markup;
use super::node::{this_node, wrap_option};
use super::{boolean, entry, interface_object, require_arguments, str_value, throw_dom_error};

static OBJECT: Builtin = interface_object("ShadowRoot", 0, illegal_constructor);

static MODE_GETTER: Builtin = entry("get mode", 0, get_mode);
static DELEGATES_FOCUS_GETTER: Builtin = entry("get delegatesFocus", 0, get_delegates_focus);
static SLOT_ASSIGNMENT_GETTER: Builtin = entry("get slotAssignment", 0, get_slot_assignment);
static CLONABLE_GETTER: Builtin = entry("get clonable", 0, get_clonable);
static SERIALIZABLE_GETTER: Builtin = entry("get serializable", 0, get_serializable);
static HOST_GETTER: Builtin = entry("get host", 0, get_host);
static ACTIVE_ELEMENT_GETTER: Builtin =
    entry("get activeElement", 0, focus::get_shadow_active_element);

static ATTRIBUTES: [Attribute; 8] = [
    Attribute::readonly("mode", &MODE_GETTER),
    Attribute::readonly("delegatesFocus", &DELEGATES_FOCUS_GETTER),
    Attribute::readonly("slotAssignment", &SLOT_ASSIGNMENT_GETTER),
    Attribute::readonly("clonable", &CLONABLE_GETTER),
    Attribute::readonly("serializable", &SERIALIZABLE_GETTER),
    Attribute::readonly("host", &HOST_GETTER),
    Attribute::readonly("activeElement", &ACTIVE_ELEMENT_GETTER),
    Attribute::writable(
        "innerHTML",
        &markup::SHADOW_INNER_HTML_GETTER,
        &markup::SHADOW_INNER_HTML_SETTER,
    ),
];

static OPERATIONS: [Builtin; 2] = [
    entry(
        "setHTMLUnsafe",
        1,
        ce_reactions!(markup::set_shadow_html_unsafe),
    ),
    entry("getHTML", 0, markup::get_shadow_html),
];

/// Die Schnittstelle `ShadowRoot`.
pub(crate) static SHADOW_ROOT: Interface = Interface {
    parent: Some(&DOCUMENT_FRAGMENT),
    attributes: &ATTRIBUTES,
    mixin_attributes: &[&event_handlers::SHADOW_ROOT_OWN],
    operations: &OPERATIONS,
    ..Interface::new("ShadowRoot", &OBJECT)
};

/// Der Getter `shadowRoot` an `Element`.
pub(crate) static SHADOW_ROOT_GETTER: Builtin = entry("get shadowRoot", 0, get_shadow_root);

/// Die Daten des Shadow Root `this`.
fn data(agent: &mut Agent, scope: &Scope, call: &BuiltinCall<'_, '_>) -> Completion<ShadowRoot> {
    let (host, node) = this_node(agent, scope, call, &SHADOW_ROOT)?;
    let data = host.document.borrow().shadow_root_data(node).copied();
    data.ok_or_else(|| throw_type_error(agent))
}

fn get_mode<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let mode = match data(agent, scope, call)?.mode {
        ShadowRootMode::Open => "open",
        ShadowRootMode::Closed => "closed",
    };
    str_value(agent, scope, mode)
}

fn get_delegates_focus<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let value = data(agent, scope, call)?.delegates_focus;
    Ok(boolean(agent, scope, value))
}

fn get_slot_assignment<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let value = match data(agent, scope, call)?.slot_assignment {
        SlotAssignment::Named => "named",
        SlotAssignment::Manual => "manual",
    };
    str_value(agent, scope, value)
}

fn get_clonable<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let value = data(agent, scope, call)?.clonable;
    Ok(boolean(agent, scope, value))
}

fn get_serializable<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let value = data(agent, scope, call)?.serializable;
    Ok(boolean(agent, scope, value))
}

fn get_host<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &SHADOW_ROOT)?;
    let element = host.document.borrow().shadow_host(node);
    wrap_option(agent, scope, &host, element)
}

/// `shadowRoot`: der Shadow Root des Elements, wenn er offen ist.
fn get_shadow_root<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ELEMENT)?;
    let shadow = {
        let document = host.document.borrow();
        document.shadow_root(node).filter(|&shadow| {
            document
                .shadow_root_data(shadow)
                .is_some_and(|data| data.mode == ShadowRootMode::Open)
        })
    };
    wrap_option(agent, scope, &host, shadow)
}

/// Ein Wert eines Enums aus WebIDL: der Index des passenden Namens, sonst
/// ein TypeError.
fn enumeration(
    agent: &mut Agent,
    scope: &Scope,
    value: Local<'_>,
    names: &[&str],
) -> Completion<usize> {
    let string = idl::to_dom_string(agent, scope, value)?;
    let units = idl::string_units(agent, string);
    names
        .iter()
        .position(|name| name.encode_utf16().eq(units.iter().copied()))
        .ok_or_else(|| throw_type_error(agent))
}

/// Liest `ShadowRootInit` in lexikographischer Reihenfolge seiner
/// Mitglieder.
fn shadow_root_init(agent: &mut Agent, scope: &Scope, init: Local<'_>) -> Completion<ShadowRoot> {
    let flag = |agent: &mut Agent, name: &str| -> Completion<bool> {
        Ok(match idl::dictionary_member(agent, scope, init, name)? {
            Some(value) => idl::to_boolean(agent, value),
            None => false,
        })
    };
    let clonable = flag(agent, "clonable")?;
    if let Some(registry) = idl::dictionary_member(agent, scope, init, "customElementRegistry")?
        && !agent.heap().get(registry).is_null()
    {
        return Err(throw_type_error(agent));
    }
    let delegates_focus = flag(agent, "delegatesFocus")?;
    let mode = match idl::dictionary_member(agent, scope, init, "mode")? {
        Some(value) => match enumeration(agent, scope, value, &["open", "closed"])? {
            0 => ShadowRootMode::Open,
            _ => ShadowRootMode::Closed,
        },
        None => return Err(throw_type_error(agent)),
    };
    let serializable = flag(agent, "serializable")?;
    let slot_assignment = match idl::dictionary_member(agent, scope, init, "slotAssignment")? {
        Some(value) => match enumeration(agent, scope, value, &["manual", "named"])? {
            0 => SlotAssignment::Manual,
            _ => SlotAssignment::Named,
        },
        None => SlotAssignment::Named,
    };
    Ok(ShadowRoot {
        mode,
        delegates_focus,
        slot_assignment,
        clonable,
        serializable,
        ..ShadowRoot::new(mode)
    })
}

/// `attachShadow(init)`: hängt einen Shadow Root an das Element und gibt
/// ihn zurück, auch einen geschlossenen.
pub(crate) fn attach_shadow<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ELEMENT)?;
    require_arguments(agent, call, 1)?;
    let init = call.argument(agent, scope, 0);
    let init = shadow_root_init(agent, scope, init)?;
    // *attach a shadow root*, Schritt 3: Die Definition des Elements kann
    // Shadow Roots verbieten (*disable shadow*); den Rest prüft mb-dom.
    if custom_elements::shadow_disabled(&host, node) {
        return Err(throw_dom_error(
            agent,
            scope,
            call.realm,
            mb_dom::DomError::NotSupported,
        ));
    }
    let result = host.document.borrow_mut().attach_shadow(node, init);
    host.charge_growth()?;
    match result {
        Ok(shadow) => wrap_option(agent, scope, &host, Some(shadow)),
        Err(error) => Err(throw_dom_error(agent, scope, call.realm, error)),
    }
}
