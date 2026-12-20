//! `attachInternals()`, `ElementInternals` und `CustomStateSet` (HTML
//! Standard, Abschnitte *Element internals* und *Custom state
//! pseudo-class*), dazu ARIAMixin an `ElementInternals` (WAI-ARIA):
//!
//! ```webidl
//! partial interface HTMLElement {
//!   ElementInternals attachInternals();
//! };
//!
//! [Exposed=Window]
//! interface ElementInternals {
//!   // Shadow root access
//!   readonly attribute ShadowRoot? shadowRoot;
//!   // Form-associated custom elements
//!   undefined setFormValue((File or USVString or FormData)? value,
//!                          optional (File or USVString or FormData)? state);
//!   readonly attribute HTMLFormElement? form;
//!   undefined setValidity(optional ValidityStateFlags flags = {},
//!                         optional DOMString message,
//!                         optional HTMLElement anchor);
//!   readonly attribute boolean willValidate;
//!   readonly attribute ValidityState validity;
//!   readonly attribute DOMString validationMessage;
//!   boolean checkValidity();
//!   boolean reportValidity();
//!   readonly attribute NodeList labels;
//!   // Custom state pseudo-class
//!   [SameObject] readonly attribute CustomStateSet states;
//! };
//! ElementInternals includes ARIAMixin;
//!
//! dictionary ValidityStateFlags {
//!   boolean valueMissing = false;
//!   boolean typeMismatch = false;
//!   boolean patternMismatch = false;
//!   boolean tooLong = false;
//!   boolean tooShort = false;
//!   boolean rangeUnderflow = false;
//!   boolean rangeOverflow = false;
//!   boolean stepMismatch = false;
//!   boolean badInput = false;
//!   boolean customError = false;
//! };
//!
//! [Exposed=Window]
//! interface CustomStateSet {
//!   setlike<DOMString>;
//! };
//!
//! interface mixin ARIAMixin {
//!   [CEReactions] attribute DOMString? role;
//!   [CEReactions] attribute Element? ariaActiveDescendantElement;
//!   [CEReactions] attribute DOMString? ariaAtomic;
//!   // … je ein DOMString? für die übrigen Zustände und Eigenschaften und
//!   // je ein FrozenArray<Element>? für ariaControlsElements,
//!   // ariaDescribedByElements, ariaDetailsElements,
//!   // ariaErrorMessageElements, ariaFlowToElements,
//!   // ariaLabelledByElements und ariaOwnsElements, siehe ARIA_ATTRIBUTES.
//! };
//! ```
//!
//! Das `ElementInternals` eines Elements (*attached internals*) gehört zu
//! ihm wie `dataset` ([`Associated::ElementInternals`]); ob es eins gibt,
//! sagt der Host. Platz 1 hält eine interne Zelle mit den eingefrorenen
//! Arrays, die die Getter der Listen zuletzt gaben (*cached
//! attr-associated elements object*). `states` ist ein `CustomStateSet`
//! mit `setlike<DOMString>` ([`mb_js::platform::Setlike`]); seine Einträge
//! liegen in Platz 1 als Set, und mb-dom spiegelt sie für `:state()`
//! ([`mb_dom::Document::add_custom_state`]).
//!
//! ARIA: Die Zeichenketten stehen in der *internal content attribute map*
//! des Elements, nicht in seinen Attributen; der Host hält sie
//! ([`Internals`]). Die Element-Referenzen (*explicitly set attr-element*
//! und *attr-elements*) hält er als Knoten. Schwach müssen sie nicht sein,
//! denn Knoten werden nie freigegeben, und ein Getter zeigt nur Elemente,
//! die Nachfahren eines *shadow-including ancestor* des Elements sind. Den
//! leeren Text, den die Setter dabei in die Map schreiben, liest nur der
//! Weg über IDs im Getter, wenn keine Referenz gesetzt ist; in dieser Map
//! steht er aber nur zusammen mit einer Referenz, also fehlt er hier.
//!
//! Abweichung wie die WPT: Ein Getter einer Liste, der noch nie ein Objekt
//! gab, gibt für eine leere Liste ein leeres Array statt *null*. Nach dem
//! Standard beginnt der Zwischenspeicher mit der leeren Liste und dem
//! Objekt *null*; `element-internals-aria-element-reflection.html` erwartet
//! `[]`. Die vorläufigen Attribute `ariaColIndexText`, `ariaDescription` und
//! `ariaRowIndexText` (nur in `ElementInternals-accessibility.tentative.html`)
//! fehlen, ebenso ARIAMixin an `Element`.
//!
//! Formulare (seit 22d-2a): `setFormValue()`, `form`, `labels` und die
//! Mitglieder der Gültigkeit (seit 22d-2b) werfen `NotSupportedError`, wenn
//! das Element kein formularzugeordnetes Custom Element ist
//! (`mb_dom::form_associated`). Den Wert für das Absenden hält
//! mb-dom: einen Text, eine Datei mit ihren Bytes oder die Einträge eines
//! `FormData`, die Bytes jeder Datei kopiert; eine Datei behält Name, Typ
//! und `lastModified`, aus ihr wird aber in der Eintragsliste ein neues
//! `File` statt desselben Objekts wie im Standard. Das zählt gegen
//! [`crate::DOM_BYTES`], ein ersetzter Wert gibt seinen Teil zurück. Den
//! Zustand (*state*) wandelt `setFormValue()` nur um, denn ohne
//! Wiederherstellung von Formularen liest ihn niemand. `labels` ist dieselbe
//! lebende Sammlung wie `labels` eines `input`, immer dasselbe Objekt.
//!
//! Die Gültigkeit (seit 22d-2b): `setValidity()` gibt mb-dom die Flaggen,
//! die Meldung mit normalisierten Zeilenumbrüchen und mit *customError*
//! dieselbe als eigene Meldung; beide zählen gegen [`crate::DOM_BYTES`].
//! Den Anker prüft es, hält ihn aber nicht, denn ohne Oberfläche zeigt
//! niemand eine Meldung an ihm. `willValidate`, `validity`,
//! `checkValidity()` und `reportValidity()` gehen über dieselben Schritte
//! wie an den eingebauten Elementen (`validation.rs`); `validity` ist
//! derselbe lebende `ValidityState`, `reportValidity()` zeigt nichts.
//!
//! Abweichung wie die WPT und die Browser: Die Formularmitglieder gehen
//! schon im Konstruktor eines Upgrades (Zustand
//! *precustomized*), wenn die Definition formularzugeordnet ist. Nach dem
//! Standard ist das Element dann noch kein *custom element*; der Konstruktor
//! von `form-disabled-callback.html` ruft aber `setFormValue()`, und der
//! Wert soll danach abgesendet werden. Zu den Kategorien der
//! Formularelemente gehört es erst als *custom*.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use mb_base::DomString;
use mb_dom::entry_list::FileEntry;
use mb_dom::input::normalize_newlines;
use mb_dom::validity::Validity;
use mb_dom::{CustomElementState, DomError, ElementFilter, FormValue, NodeId};
use mb_js::agent::{Abrupt, Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::heap::{Local, Scope};
use mb_js::platform::{
    Attribute, Interface, SetChange, Setlike, create_frozen_array, create_set_entries, idl,
    illegal_constructor, implements, slot, throw_dom_exception, throw_type_error,
};
use mb_js::realm::RealmId;

use super::associated::{Associated, associated, owner_of, this_associated};
use super::collections::{self, Members};
use super::custom_elements::internals_refusal;
use super::element::{ELEMENT, HTML_ELEMENT};
use super::file_api::{self, FILE};
use super::form_data::{FORM_DATA, form_data_entries};
use super::node::{charge_data_change, node_of, this_node, wrap, wrap_option};
use super::validation;
use super::{
    boolean, cell_get, cell_set, dom_string_value, entry, interface_object, measure, new_cell,
    null, nullable_string, require_arguments, spend_units, to_dom_string, to_nullable_dom_string,
};
use crate::script::host::{WindowHost, window_host};
use crate::script::submission::MAX_PLANNED_BYTES;

/// So viele Listen von Elementen hat ARIAMixin.
const LISTS: usize = 7;

/// So viele Codeeinheiten zählt eine Element-Referenz gegen
/// [`crate::DOM_BYTES`]: die acht Bytes eines Knotens. Festgelegt von
/// diesem Browser.
const REFERENCE_UNITS: usize = 4;

/// Was ein Element mit `ElementInternals` für ARIAMixin außerhalb von
/// JavaScript hat.
#[derive(Default)]
pub(crate) struct Internals {
    /// Die *internal content attribute map* nach der Nummer des Attributs
    /// unter den Zeichenketten in [`ARIA_ATTRIBUTES`]; jedes ihrer
    /// Inhaltsattribute gehört zu genau einem IDL-Attribut.
    strings: BTreeMap<usize, DomString>,
    /// *explicitly set attr-element* von `ariaActiveDescendantElement`.
    element: Option<NodeId>,
    /// *explicitly set attr-elements* der Listen.
    elements: [Option<Vec<NodeId>>; LISTS],
    /// *cached attr-associated elements* der Listen; `None`, solange der
    /// Getter noch kein Objekt gab (siehe oben).
    cached: [Option<Option<Vec<NodeId>>>; LISTS],
}

/// Die Codeeinheiten, die eine Liste von Referenzen zählt.
fn list_units(list: Option<&Vec<NodeId>>) -> usize {
    list.map_or(0, |list| list.len().saturating_mul(REFERENCE_UNITS))
}

/// Ändert die Daten von `element` mit `change`, das zurückgibt, wie viele
/// Codeeinheiten frei werden. Die `added` neuen zählen vorher gegen
/// [`crate::DOM_BYTES`]; reicht die Grenze nicht, ändert sich nichts.
fn change_internals(
    host: &WindowHost,
    element: NodeId,
    added: usize,
    change: impl FnOnce(&mut Internals) -> usize,
) -> Completion<()> {
    charge_data_change(host, 0, added)?;
    let freed = change(
        host.element_internals
            .borrow_mut()
            .entry(element)
            .or_default(),
    );
    charge_data_change(host, freed, 0)
}

// attachInternals()

/// `attachInternals()`
pub(crate) fn attach_internals<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, element) = this_node(agent, scope, call, &HTML_ELEMENT)?;
    let attached = host
        .associated
        .borrow()
        .contains_key(&(element, Associated::ElementInternals));
    let constructed = matches!(
        host.document.borrow().custom_element_state(element),
        Some(CustomElementState::Precustomized | CustomElementState::Custom)
    );
    let refusal = internals_refusal(&host, element)
        .or_else(|| attached.then_some("Das Element hat schon ElementInternals."))
        .or_else(|| (!constructed).then_some("Das Element ist noch nicht konstruiert."));
    if let Some(message) = refusal {
        return Err(throw_dom_exception(
            agent,
            scope,
            call.realm,
            DomError::NotSupported.name(),
            message,
        ));
    }
    let cache = new_cell(agent, scope, LISTS)?;
    associated(
        agent,
        scope,
        &host,
        element,
        Associated::ElementInternals,
        &ELEMENT_INTERNALS,
        &[cache],
    )
}

// ElementInternals

static INTERNALS_OBJECT: Builtin = interface_object("ElementInternals", 0, illegal_constructor);

static SHADOW_ROOT_GETTER: Builtin = entry("get shadowRoot", 0, get_shadow_root);
static FORM_GETTER: Builtin = entry("get form", 0, get_form);
static WILL_VALIDATE_GETTER: Builtin = entry("get willValidate", 0, get_will_validate);
static VALIDITY_GETTER: Builtin = entry("get validity", 0, get_validity);
static VALIDATION_MESSAGE_GETTER: Builtin =
    entry("get validationMessage", 0, get_validation_message);
static LABELS_GETTER: Builtin = entry("get labels", 0, get_labels);
static STATES_GETTER: Builtin = entry("get states", 0, get_states);

static INTERNALS_ATTRIBUTES: [Attribute; 7] = [
    Attribute::readonly("shadowRoot", &SHADOW_ROOT_GETTER),
    Attribute::readonly("form", &FORM_GETTER),
    Attribute::readonly("willValidate", &WILL_VALIDATE_GETTER),
    Attribute::readonly("validity", &VALIDITY_GETTER),
    Attribute::readonly("validationMessage", &VALIDATION_MESSAGE_GETTER),
    Attribute::readonly("labels", &LABELS_GETTER),
    Attribute::readonly("states", &STATES_GETTER),
];

static INTERNALS_OPERATIONS: [Builtin; 4] = [
    entry("setFormValue", 1, set_form_value),
    entry("setValidity", 0, set_validity),
    // Ohne Oberfläche sind beide gleich.
    entry("checkValidity", 0, check_validity),
    entry("reportValidity", 0, check_validity),
];

/// Die Mitglieder von `ValidityStateFlags` in lexikographischer
/// Reihenfolge, wie WebIDL sie liest, je mit ihrem Zustand.
const VALIDITY_FLAGS: [(&str, Validity); 10] = [
    ("badInput", Validity::BAD_INPUT),
    ("customError", Validity::CUSTOM_ERROR),
    ("patternMismatch", Validity::PATTERN_MISMATCH),
    ("rangeOverflow", Validity::RANGE_OVERFLOW),
    ("rangeUnderflow", Validity::RANGE_UNDERFLOW),
    ("stepMismatch", Validity::STEP_MISMATCH),
    ("tooLong", Validity::TOO_LONG),
    ("tooShort", Validity::TOO_SHORT),
    ("typeMismatch", Validity::TYPE_MISMATCH),
    ("valueMissing", Validity::VALUE_MISSING),
];

static INTERNALS_MIXINS: [&[Attribute]; 1] = [&ARIA_ATTRIBUTES];

/// Die Schnittstelle `ElementInternals`.
pub(crate) static ELEMENT_INTERNALS: Interface = Interface {
    attributes: &INTERNALS_ATTRIBUTES,
    operations: &INTERNALS_OPERATIONS,
    mixin_attributes: &INTERNALS_MIXINS,
    ..Interface::new("ElementInternals", &INTERNALS_OBJECT)
};

/// `shadowRoot`: der Shadow Root des Elements, auch ein geschlossener, wenn
/// er *available to element internals* ist, sonst *null*.
fn get_shadow_root<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, _, element) = this_associated(agent, scope, call, &ELEMENT_INTERNALS)?;
    let shadow = {
        let document = host.document.borrow();
        document.shadow_root(element).filter(|&shadow| {
            document
                .shadow_root_data(shadow)
                .is_some_and(|data| data.available_to_element_internals)
        })
    };
    wrap_option(agent, scope, &host, shadow)
}

// Formulare

/// Wirft `NotSupportedError`, wenn `element` kein formularzugeordnetes
/// Custom Element ist, auch nicht im Konstruktor eines Upgrades (siehe
/// oben).
fn require_form_associated(
    agent: &mut Agent,
    scope: &Scope,
    realm: RealmId,
    host: &WindowHost,
    element: NodeId,
) -> Completion<()> {
    let allowed = {
        let document = host.document.borrow();
        document.has_form_associated_definition(element)
            && matches!(
                document.custom_element_state(element),
                Some(CustomElementState::Precustomized | CustomElementState::Custom)
            )
    };
    if allowed {
        return Ok(());
    }
    Err(throw_dom_exception(
        agent,
        scope,
        realm,
        DomError::NotSupported.name(),
        "Das Element ist kein formularzugeordnetes Custom Element.",
    ))
}

/// `form`: der Formularbesitzer des Elements oder *null*.
fn get_form<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, _, element) = this_associated(agent, scope, call, &ELEMENT_INTERNALS)?;
    require_form_associated(agent, scope, call.realm, &host, element)?;
    let owner = {
        let document = host.document.borrow();
        measure(agent, |work| document.form_owner(element, work))?
    };
    wrap_option(agent, scope, &host, owner)
}

/// `labels`: die `label` des Elements als lebendes `NodeList`.
fn get_labels<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, _, element) = this_associated(agent, scope, call, &ELEMENT_INTERNALS)?;
    require_form_associated(agent, scope, call.realm, &host, element)?;
    collections::collection(
        agent,
        scope,
        &host,
        element,
        Members::ElementNodes(ElementFilter::Labels),
    )
}

/// `setValidity(flags, message, anchor)`: erst die Argumente nach WebIDL,
/// dann die Schritte des Standards; die Flaggen gelten schon, bevor ein
/// falscher Anker `NotFoundError` wirft.
fn set_validity<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, _, element) = this_associated(agent, scope, call, &ELEMENT_INTERNALS)?;
    let dictionary = call.argument(agent, scope, 0);
    let mut flags = Validity::default();
    for (name, flag) in VALIDITY_FLAGS {
        if let Some(member) = idl::dictionary_member(agent, scope, dictionary, name)?
            && idl::to_boolean(agent, member)
        {
            flags = flags.union(flag);
        }
    }
    let message = call.argument(agent, scope, 1);
    let message = if agent.heap().get(message).is_undefined() {
        DomString::new()
    } else {
        to_dom_string(agent, scope, message)?
    };
    let anchor = call.argument(agent, scope, 2);
    let anchor = if agent.heap().get(anchor).is_undefined() {
        None
    } else {
        if !implements(agent, anchor, &HTML_ELEMENT) {
            return Err(throw_type_error(agent));
        }
        Some(node_of(agent, scope, anchor).ok_or_else(|| throw_type_error(agent))?)
    };
    require_form_associated(agent, scope, call.realm, &host, element)?;
    if !flags.is_valid() && message.is_empty() {
        return Err(throw_type_error(agent));
    }
    let message = normalize_newlines(&message);
    spend_units(agent, message.len())?;
    let old = host
        .document
        .borrow_mut()
        .set_form_validity(element, flags, message);
    let new = host.document.borrow().form_validity_units(element);
    charge_data_change(&host, old.unwrap_or(0), new)?;
    if let Some(anchor) = anchor {
        let inside = {
            let document = host.document.borrow();
            measure(agent, |work| document.measure_ancestors(anchor, work))?;
            document.is_shadow_including_inclusive_ancestor(element, anchor)
        };
        if !inside {
            return Err(throw_dom_exception(
                agent,
                scope,
                call.realm,
                DomError::NotFound.name(),
                "Der Anker liegt nicht im Element.",
            ));
        }
    }
    Ok(idl::undefined(agent, scope))
}

/// `willValidate`: ob das Element geprüft wird.
fn get_will_validate<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, _, element) = this_associated(agent, scope, call, &ELEMENT_INTERNALS)?;
    require_form_associated(agent, scope, call.realm, &host, element)?;
    let candidate = validation::will_validate(agent, &host, element)?;
    Ok(boolean(agent, scope, candidate))
}

/// `validity`: der lebende `ValidityState` des Elements.
fn get_validity<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, _, element) = this_associated(agent, scope, call, &ELEMENT_INTERNALS)?;
    require_form_associated(agent, scope, call.realm, &host, element)?;
    validation::validity_state(agent, scope, &host, element)
}

/// `validationMessage`: die *validation message* aus `setValidity()`,
/// auch wenn das Element nicht geprüft wird.
fn get_validation_message<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, _, element) = this_associated(agent, scope, call, &ELEMENT_INTERNALS)?;
    require_form_associated(agent, scope, call.realm, &host, element)?;
    let message = host
        .document
        .borrow()
        .form_validation_message(element)
        .cloned()
        .unwrap_or_default();
    dom_string_value(agent, scope, &message)
}

/// `checkValidity()` und `reportValidity()`: *check validity* des
/// Elements.
fn check_validity<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, _, element) = this_associated(agent, scope, call, &ELEMENT_INTERNALS)?;
    require_form_associated(agent, scope, call.realm, &host, element)?;
    let valid = validation::check_element(agent, scope, &host, element)?;
    Ok(boolean(agent, scope, valid))
}

/// Ein Wert vom Typ `(File or USVString or FormData)?` nach WebIDL.
enum Submitted<'s> {
    Null,
    File(Local<'s>),
    FormData(Local<'s>),
    Text(Local<'s>),
}

fn submitted_argument<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    value: Local<'s>,
) -> Completion<Submitted<'s>> {
    let heap = agent.heap();
    if heap.get(value).is_undefined() || heap.get(value).is_null() {
        return Ok(Submitted::Null);
    }
    if implements(agent, value, &FILE) {
        return Ok(Submitted::File(value));
    }
    if implements(agent, value, &FORM_DATA) {
        return Ok(Submitted::FormData(value));
    }
    Ok(Submitted::Text(idl::to_usv_string(agent, scope, value)?))
}

/// `setFormValue(value, state)`
fn set_form_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, _, element) = this_associated(agent, scope, call, &ELEMENT_INTERNALS)?;
    require_arguments(agent, call, 1)?;
    let value = call.argument(agent, scope, 0);
    let value = submitted_argument(agent, scope, value)?;
    // Ein fehlender Zustand und *undefined* sind dasselbe; umgewandelt wird
    // er nur, weil die Umwandlung Skripte aufrufen kann.
    let state = call.argument(agent, scope, 1);
    if !agent.heap().get(state).is_undefined() {
        submitted_argument(agent, scope, state)?;
    }
    require_form_associated(agent, scope, call.realm, &host, element)?;
    let value = match value {
        Submitted::Null => None,
        Submitted::Text(text) => {
            let units = idl::string_units_charged(agent, text)?;
            Some(FormValue::Text(DomString::from_code_units(&units)))
        }
        Submitted::File(file) => Some(FormValue::File(file_entry(agent, scope, file)?)),
        Submitted::FormData(form_data) => Some(FormValue::Entries(form_data_entries(
            agent, scope, form_data, true,
        )?)),
    };
    charge_data_change(&host, 0, value.as_ref().map_or(0, FormValue::units))?;
    let old = host.document.borrow_mut().set_form_value(element, value);
    charge_data_change(&host, old.unwrap_or(0), 0)?;
    Ok(idl::undefined(agent, scope))
}

/// Ein `File` mit seinen Bytes und `lastModified`; größer als
/// [`MAX_PLANNED_BYTES`] darf es nicht sein, wie die Dateien eines
/// `FormData` beim Absenden.
fn file_entry(agent: &mut Agent, scope: &Scope, file: Local<'_>) -> Completion<FileEntry> {
    let limit = f64::from(u32::try_from(MAX_PLANNED_BYTES).unwrap_or(u32::MAX));
    if file_api::blob_size(agent, scope, file) > limit {
        return Err(Abrupt::OutOfMemory);
    }
    let (content_type, name) = file_api::blob_type_and_name(agent, scope, file)?;
    let bytes = file_api::blob_bytes(agent, scope, file)?;
    Ok(FileEntry {
        name,
        content_type,
        bytes,
        last_modified: file_api::file_last_modified(agent, scope, file),
    })
}

/// `states`: immer dasselbe `CustomStateSet` ([SameObject]), beim ersten
/// Mal mit leeren Einträgen im Realm des Elements.
fn get_states<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, _, element) = this_associated(agent, scope, call, &ELEMENT_INTERNALS)?;
    let exists = host
        .associated
        .borrow()
        .contains_key(&(element, Associated::CustomStateSet));
    let entries = if exists {
        null(agent, scope)
    } else {
        create_set_entries(agent, scope, host.node_realm(element))?
    };
    associated(
        agent,
        scope,
        &host,
        element,
        Associated::CustomStateSet,
        &CUSTOM_STATE_SET,
        &[entries],
    )
}

// ARIAMixin

/// Ein Argument vom Typ `Element`.
fn element_argument(agent: &mut Agent, scope: &Scope, value: Local<'_>) -> Completion<NodeId> {
    if !implements(agent, value, &ELEMENT) {
        return Err(throw_type_error(agent));
    }
    node_of(agent, scope, value).ok_or_else(|| throw_type_error(agent))
}

/// Die Elemente aus `explicit`, die der Getter zeigt: Nachfahren eines
/// *shadow-including ancestor* von `element`, in ihrer Reihenfolge. Die
/// Wege nach oben bezahlt es vorher.
fn associated_elements(
    agent: &Agent,
    host: &WindowHost,
    element: NodeId,
    explicit: &[NodeId],
) -> Completion<Vec<NodeId>> {
    let document = host.document.borrow();
    measure(agent, |work| document.measure_ancestors(element, work))?;
    let mut found = Vec::new();
    for &target in explicit {
        measure(agent, |work| document.measure_ancestors(target, work))?;
        if document.is_descendant_of_shadow_including_ancestor(target, element) {
            found.push(target);
        }
    }
    Ok(found)
}

/// Der Getter eines `DOMString?`: der Eintrag der Map oder *null*.
fn get_string<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    index: usize,
) -> Completion<Local<'s>> {
    let (host, _, element) = this_associated(agent, scope, call, &ELEMENT_INTERNALS)?;
    let value = host
        .element_internals
        .borrow()
        .get(&element)
        .and_then(|internals| internals.strings.get(&index))
        .cloned();
    nullable_string(agent, scope, value.as_ref())
}

/// Der Setter eines `DOMString?`: *null* entfernt den Eintrag der Map,
/// sonst gilt der neue Text.
fn set_string<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    index: usize,
) -> Completion<Local<'s>> {
    let (host, _, element) = this_associated(agent, scope, call, &ELEMENT_INTERNALS)?;
    let value = call.argument(agent, scope, 0);
    let value = to_nullable_dom_string(agent, scope, value)?;
    let added = value.as_ref().map_or(0, DomString::len);
    change_internals(&host, element, added, |internals| {
        let old = match value {
            Some(value) => internals.strings.insert(index, value),
            None => internals.strings.remove(&index),
        };
        old.map_or(0, |old| old.len())
    })?;
    Ok(idl::undefined(agent, scope))
}

/// Der Getter von `ariaActiveDescendantElement` (*get the attr-associated
/// element*).
fn get_element<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, _, element) = this_associated(agent, scope, call, &ELEMENT_INTERNALS)?;
    let explicit = host
        .element_internals
        .borrow()
        .get(&element)
        .and_then(|internals| internals.element);
    let shown = match explicit {
        Some(target) => associated_elements(agent, &host, element, &[target])?
            .first()
            .copied(),
        None => None,
    };
    wrap_option(agent, scope, &host, shown)
}

/// Der Setter von `ariaActiveDescendantElement`.
fn set_element<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, _, element) = this_associated(agent, scope, call, &ELEMENT_INTERNALS)?;
    let value = call.argument(agent, scope, 0);
    let target = if idl::is_nullish(agent, value) {
        None
    } else {
        Some(element_argument(agent, scope, value)?)
    };
    let units = |target: Option<NodeId>| target.map_or(0, |_| REFERENCE_UNITS);
    change_internals(&host, element, units(target), |internals| {
        units(std::mem::replace(&mut internals.element, target))
    })?;
    Ok(idl::undefined(agent, scope))
}

/// Der Getter einer Liste: dasselbe eingefrorene Array, solange dieselben
/// Elemente darin wären, sonst ein neues im aktuellen Realm.
fn get_elements<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    list: usize,
) -> Completion<Local<'s>> {
    let (host, this, element) = this_associated(agent, scope, call, &ELEMENT_INTERNALS)?;
    let explicit = host
        .element_internals
        .borrow()
        .get(&element)
        .and_then(|internals| internals.elements.get(list).cloned().flatten());
    let elements = match explicit {
        Some(explicit) => Some(associated_elements(agent, &host, element, &explicit)?),
        None => None,
    };
    let cache = slot(agent, scope, this, 1);
    let same = host
        .element_internals
        .borrow()
        .get(&element)
        .and_then(|internals| internals.cached.get(list))
        .is_some_and(|cached| cached.as_ref() == Some(&elements));
    if same {
        return Ok(cell_get(agent, scope, cache, list));
    }
    let object = match &elements {
        Some(nodes) => {
            let mut wrappers = Vec::with_capacity(nodes.len());
            for &node in nodes {
                wrappers.push(wrap(agent, scope, &host, node)?);
            }
            create_frozen_array(agent, scope, call.realm, &wrappers)?
        }
        None => null(agent, scope),
    };
    let added = list_units(elements.as_ref());
    change_internals(&host, element, added, |internals| {
        internals
            .cached
            .get_mut(list)
            .and_then(|cached| cached.replace(elements))
            .map_or(0, |old| list_units(old.as_ref()))
    })?;
    cell_set(agent, cache, list, object);
    Ok(object)
}

/// Der Setter einer Liste: *null* löscht die Referenzen, sonst gelten die
/// Elemente des Arrays.
fn set_elements<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    list: usize,
) -> Completion<Local<'s>> {
    let (host, _, element) = this_associated(agent, scope, call, &ELEMENT_INTERNALS)?;
    let value = call.argument(agent, scope, 0);
    let targets = if idl::is_nullish(agent, value) {
        None
    } else {
        Some(idl::to_sequence(agent, scope, value, element_argument)?)
    };
    let added = list_units(targets.as_ref());
    change_internals(&host, element, added, |internals| {
        internals
            .elements
            .get_mut(list)
            .and_then(|elements| std::mem::replace(elements, targets))
            .map_or(0, |old| list_units(Some(&old)))
    })?;
    Ok(idl::undefined(agent, scope))
}

/// Die Attribute von ARIAMixin in der Reihenfolge der IDL: `string` für
/// `DOMString?` mit der Nummer seines Eintrags in der Map, `element` für
/// `Element?`, `elements` für `FrozenArray<Element>?` mit der Nummer der
/// Liste.
macro_rules! aria {
    ($($kind:ident $name:literal $index:literal;)*) => {
        static ARIA_ATTRIBUTES: [Attribute; [$($name),*].len()] = [$(aria!(@$kind $name $index)),*];
    };
    (@string $name:literal $index:literal) => {{
        fn getter<'s>(
            agent: &mut Agent,
            scope: &'s Scope,
            call: &BuiltinCall<'_, '_>,
        ) -> Completion<Local<'s>> {
            get_string(agent, scope, call, $index)
        }
        fn setter<'s>(
            agent: &mut Agent,
            scope: &'s Scope,
            call: &BuiltinCall<'_, '_>,
        ) -> Completion<Local<'s>> {
            set_string(agent, scope, call, $index)
        }
        static GETTER: Builtin = entry(concat!("get ", $name), 0, getter);
        static SETTER: Builtin = entry(concat!("set ", $name), 1, ce_reactions!(setter));
        Attribute::writable($name, &GETTER, &SETTER)
    }};
    (@element $name:literal $index:literal) => {{
        static GETTER: Builtin = entry(concat!("get ", $name), 0, get_element);
        static SETTER: Builtin = entry(concat!("set ", $name), 1, ce_reactions!(set_element));
        Attribute::writable($name, &GETTER, &SETTER)
    }};
    (@elements $name:literal $index:literal) => {{
        fn getter<'s>(
            agent: &mut Agent,
            scope: &'s Scope,
            call: &BuiltinCall<'_, '_>,
        ) -> Completion<Local<'s>> {
            get_elements(agent, scope, call, $index)
        }
        fn setter<'s>(
            agent: &mut Agent,
            scope: &'s Scope,
            call: &BuiltinCall<'_, '_>,
        ) -> Completion<Local<'s>> {
            set_elements(agent, scope, call, $index)
        }
        static GETTER: Builtin = entry(concat!("get ", $name), 0, getter);
        static SETTER: Builtin = entry(concat!("set ", $name), 1, ce_reactions!(setter));
        Attribute::writable($name, &GETTER, &SETTER)
    }};
}

aria! {
    string "role" 0;
    element "ariaActiveDescendantElement" 0;
    string "ariaAtomic" 1;
    string "ariaAutoComplete" 2;
    string "ariaBrailleLabel" 3;
    string "ariaBrailleRoleDescription" 4;
    string "ariaBusy" 5;
    string "ariaChecked" 6;
    string "ariaColCount" 7;
    string "ariaColIndex" 8;
    string "ariaColSpan" 9;
    elements "ariaControlsElements" 0;
    string "ariaCurrent" 10;
    elements "ariaDescribedByElements" 1;
    elements "ariaDetailsElements" 2;
    string "ariaDisabled" 11;
    elements "ariaErrorMessageElements" 3;
    string "ariaExpanded" 12;
    elements "ariaFlowToElements" 4;
    string "ariaHasPopup" 13;
    string "ariaHidden" 14;
    string "ariaInvalid" 15;
    string "ariaKeyShortcuts" 16;
    string "ariaLabel" 17;
    elements "ariaLabelledByElements" 5;
    string "ariaLevel" 18;
    string "ariaLive" 19;
    string "ariaModal" 20;
    string "ariaMultiLine" 21;
    string "ariaMultiSelectable" 22;
    string "ariaOrientation" 23;
    elements "ariaOwnsElements" 6;
    string "ariaPlaceholder" 24;
    string "ariaPosInSet" 25;
    string "ariaPressed" 26;
    string "ariaReadOnly" 27;
    string "ariaRelevant" 28;
    string "ariaRequired" 29;
    string "ariaRoleDescription" 30;
    string "ariaRowCount" 31;
    string "ariaRowIndex" 32;
    string "ariaRowSpan" 33;
    string "ariaSelected" 34;
    string "ariaSetSize" 35;
    string "ariaSort" 36;
    string "ariaValueMax" 37;
    string "ariaValueMin" 38;
    string "ariaValueNow" 39;
    string "ariaValueText" 40;
}

// CustomStateSet

static STATES_OBJECT: Builtin = interface_object("CustomStateSet", 0, illegal_constructor);

static STATES_SETLIKE: Setlike = Setlike {
    slot: 1,
    writable: true,
    convert: idl::to_dom_string,
    changed: Some(states_changed),
};

/// Die Schnittstelle `CustomStateSet`.
pub(crate) static CUSTOM_STATE_SET: Interface = Interface {
    setlike: Some(&STATES_SETLIKE),
    ..Interface::new("CustomStateSet", &STATES_OBJECT)
};

/// Führt den Spiegel in mb-dom nach, wenn `add`, `delete` oder `clear` die
/// Einträge geändert haben; die Texte darin zählen gegen
/// [`crate::DOM_BYTES`].
fn states_changed(
    agent: &mut Agent,
    scope: &Scope,
    object: Local<'_>,
    change: SetChange<'_>,
) -> Completion<()> {
    let element = owner_of(agent, scope, object)?;
    let host = window_host(agent)?;
    match change {
        SetChange::Added(value) => {
            let units = idl::string_units_charged(agent, value)?;
            charge_data_change(&host, 0, units.len())?;
            host.document
                .borrow_mut()
                .add_custom_state(element, DomString::from_code_units(&units));
        }
        SetChange::Deleted(value) => {
            let units = idl::string_units_charged(agent, value)?;
            let state = DomString::from_code_units(&units);
            if host
                .document
                .borrow_mut()
                .remove_custom_state(element, &state)
            {
                charge_data_change(&host, units.len(), 0)?;
            }
        }
        SetChange::Cleared => {
            let units = host.document.borrow_mut().clear_custom_states(element);
            charge_data_change(&host, units, 0)?;
        }
    }
    Ok(())
}
