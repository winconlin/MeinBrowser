//! Formulare (HTML, Abschnitte 4.10.3 bis 4.10.22, Schritt 19d): die
//! Attribute und Operationen mit eigenem Verhalten an `form`, `label`,
//! `input`, `button`, `select`, `option`, `textarea`, `output`,
//! `fieldset`, `legend`, `object`, `progress` und `meter`, dazu der
//! Konstruktor `Option`:
//!
//! ```webidl
//! interface HTMLFormElement : HTMLElement {
//!   [SameObject] readonly attribute HTMLFormControlsCollection elements;
//!   readonly attribute unsigned long length;
//!   getter Element (unsigned long index);
//!   getter (RadioNodeList or Element) (DOMString name);
//!   undefined submit();
//!   undefined requestSubmit(optional HTMLElement? submitter = null);
//!   [CEReactions] undefined reset();
//! };
//! interface HTMLLabelElement : HTMLElement {
//!   readonly attribute HTMLFormElement? form;
//!   readonly attribute HTMLElement? control;
//! };
//! interface HTMLInputElement : HTMLElement {
//!   readonly attribute HTMLFormElement? form;
//!   [CEReactions] attribute [LegacyNullToEmptyString] DOMString value;
//!   readonly attribute NodeList? labels;
//!   attribute object? valueAsDate;
//!   attribute unrestricted double valueAsNumber;
//!   undefined stepUp(optional long n = 1);
//!   undefined stepDown(optional long n = 1);
//!   undefined select();
//!   attribute unsigned long? selectionStart;
//!   attribute unsigned long? selectionEnd;
//!   attribute DOMString? selectionDirection;
//!   undefined setRangeText(DOMString replacement);
//!   undefined setRangeText(DOMString replacement, unsigned long start, unsigned long end, optional SelectionMode selectionMode = "preserve");
//!   undefined setSelectionRange(unsigned long start, unsigned long end, optional DOMString direction);
//! };
//! interface HTMLButtonElement : HTMLElement {
//!   readonly attribute HTMLFormElement? form;
//!   readonly attribute NodeList labels;
//! };
//! interface HTMLSelectElement : HTMLElement {
//!   readonly attribute HTMLFormElement? form;
//!   readonly attribute DOMString type;
//!   [SameObject] readonly attribute HTMLOptionsCollection options;
//!   [CEReactions] attribute unsigned long length;
//!   getter HTMLOptionElement? item(unsigned long index);
//!   HTMLOptionElement? namedItem(DOMString name);
//!   [CEReactions] undefined add((HTMLOptionElement or HTMLOptGroupElement) element, optional (HTMLElement or long)? before = null);
//!   [CEReactions] undefined remove(); // ChildNode overload
//!   [CEReactions] undefined remove(long index);
//!   [SameObject] readonly attribute HTMLCollection selectedOptions;
//!   attribute long selectedIndex;
//!   attribute DOMString value;
//!   readonly attribute NodeList labels;
//! };
//! [LegacyFactoryFunction=Option(optional DOMString text = "", optional DOMString value, optional boolean defaultSelected = false, optional boolean selected = false)]
//! interface HTMLOptionElement : HTMLElement {
//!   readonly attribute HTMLFormElement? form;
//!   [CEReactions] attribute DOMString label;
//!   [CEReactions] attribute boolean selected;
//!   [CEReactions] attribute DOMString value;
//!   [CEReactions] attribute DOMString text;
//!   readonly attribute long index;
//! };
//! interface HTMLTextAreaElement : HTMLElement {
//!   readonly attribute HTMLFormElement? form;
//!   readonly attribute DOMString type;
//!   [CEReactions] attribute DOMString defaultValue;
//!   attribute [LegacyNullToEmptyString] DOMString value;
//!   readonly attribute unsigned long textLength;
//!   readonly attribute NodeList labels;
//!   // select(), selectionStart … setSelectionRange() wie an input
//! };
//! interface HTMLOutputElement : HTMLElement {
//!   readonly attribute HTMLFormElement? form;
//!   readonly attribute DOMString type;
//!   [CEReactions] attribute DOMString defaultValue;
//!   [CEReactions] attribute DOMString value;
//!   readonly attribute NodeList labels;
//! };
//! interface HTMLFieldSetElement : HTMLElement {
//!   readonly attribute HTMLFormElement? form;
//!   readonly attribute DOMString type;
//!   [SameObject] readonly attribute HTMLCollection elements;
//! };
//! interface HTMLLegendElement : HTMLElement {
//!   readonly attribute HTMLFormElement? form;
//! };
//! interface HTMLProgressElement : HTMLElement {
//!   [CEReactions, ReflectSetter] attribute double value;
//!   [CEReactions, ReflectPositive, ReflectDefault=1.0] attribute double max;
//!   readonly attribute double position;
//!   readonly attribute NodeList labels;
//! };
//! interface HTMLMeterElement : HTMLElement {
//!   [CEReactions, ReflectSetter] attribute double value;
//!   [CEReactions, ReflectSetter] attribute double min;
//!   [CEReactions, ReflectSetter] attribute double max;
//!   [CEReactions, ReflectSetter] attribute double low;
//!   [CEReactions, ReflectSetter] attribute double high;
//!   [CEReactions, ReflectSetter] attribute double optimum;
//!   readonly attribute NodeList labels;
//! };
//! ```
//!
//! Den Formularbesitzer, die Werte und die Auswahl hält mb-dom
//! ([`mb_dom::Document::form_owner`], [`mb_dom::input`]). `submit()` und
//! `requestSubmit()` schicken nichts ab, denn Navigation gibt es noch
//! nicht: `requestSubmit()` und Schaltflächen zum Absenden feuern nur das
//! Ereignis `submit`. Die Prüfung (`validity`, `checkValidity()` und
//! Verwandte) steht in [`super::validation`]. Noch nicht da sind
//! `valueAsNumber`, `valueAsDate`, `stepUp()`, `files`, `list`, das
//! Ereignis `formdata` und der Setter für Indizes an `select` und
//! `HTMLOptionsCollection`.

#![forbid(unsafe_code)]

use std::rc::Rc;

use mb_base::DomString;
use mb_dom::input::{
    InputKind, RangeTextError, SelectMode, SelectionDirection, ValueMode, date_to_string,
    number_to_string, string_to_date, string_to_number,
};
use mb_dom::validity::Step;
use mb_dom::{
    Attribute as DomAttribute, Document, DomError, ElementFilter, FormNamed, Namespace, NodeId,
};
use mb_js::agent::{Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::heap::{Local, Scope};
use mb_js::platform::idl::{self, Integer};
use mb_js::platform::{
    Attribute, Indexed, Named, create_date, date_value, implements, require_new_target,
    throw_dom_exception, throw_type_error,
};

use super::attributes::{attribute_value, set_attribute_value};
use super::collections::{self, Members};
use super::custom_elements;
use super::element::HTML_ELEMENT;
use super::event;
use super::event_target::{dispatch, fire_event};
use super::form_data;
use super::html_element::{
    HTML_BUTTON_ELEMENT, HTML_FIELD_SET_ELEMENT, HTML_FORM_ELEMENT, HTML_INPUT_ELEMENT,
    HTML_LABEL_ELEMENT, HTML_LEGEND_ELEMENT, HTML_METER_ELEMENT, HTML_OBJECT_ELEMENT,
    HTML_OPTION_ELEMENT, HTML_OUTPUT_ELEMENT, HTML_PROGRESS_ELEMENT, HTML_SELECT_ELEMENT,
    HTML_TEXT_AREA_ELEMENT, replace_all,
};
use super::node::{
    charge_data_change, charge_mutation, finish_mutation, node_of, this_node, wrap, wrap_option,
};
use super::parent_node;
use super::ui_events;
use super::validation;
use super::{
    boolean, dom_string_value, entry, interface_object, measure, null, number, require_arguments,
    spend_units, str_value, throw_dom_error, to_dom_string, to_dom_string_null_empty,
};
use crate::script::host::{WindowHost, window_host};
use crate::script::submission;

/// Die Höchstzahl neuer Optionen, die der Setter von `length` anlegt
/// (HTML: „If the given value is greater than 100,000, then return“).
const MAX_NEW_OPTIONS: u32 = 100_000;

/// Bindet eine allgemeine Funktion an eine Schnittstelle: Die Funktion
/// bekommt die Schnittstelle für die Markenprüfung mit.
macro_rules! bound {
    ($($name:ident = $generic:ident($interface:ident);)*) => {$(
        fn $name<'s>(
            agent: &mut Agent,
            scope: &'s Scope,
            call: &BuiltinCall<'_, '_>,
        ) -> Completion<Local<'s>> {
            $generic(agent, scope, call, &$interface)
        }
    )*};
}

/// Eine Tabelle von Attributen: Getter und, wenn angegeben, Setter (mit
/// [CEReactions] als `ce_reactions!(setter)`).
macro_rules! attributes {
    ($table:ident: $($name:literal => $getter:ident $(/ $setter:expr)?),+ $(,)?) => {
        pub(crate) static $table: [Attribute; attributes!(@count $($name)+)] = [$(
            attributes!(@one $name, $getter $(, $setter)?)
        ),+];
    };
    (@one $name:literal, $getter:ident) => {{
        static GETTER: Builtin = entry(concat!("get ", $name), 0, $getter);
        Attribute::readonly($name, &GETTER)
    }};
    (@one $name:literal, $getter:ident, $setter:expr) => {{
        static GETTER: Builtin = entry(concat!("get ", $name), 0, $getter);
        static SETTER: Builtin = entry(concat!("set ", $name), 1, $setter);
        Attribute::writable($name, &GETTER, &SETTER)
    }};
    (@count $($name:literal)+) => { [$($name),+].len() };
}

// Gemeinsame Teile

/// Der Formularbesitzer von `element`, bezahlt.
fn form_owner(agent: &Agent, host: &WindowHost, element: NodeId) -> Completion<Option<NodeId>> {
    let document = host.document.borrow();
    measure(agent, |work| document.form_owner(element, work))
}

/// `form` eines *listed* Elements: sein Formularbesitzer.
fn get_form<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    interface: &'static mb_js::platform::Interface,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, interface)?;
    let owner = form_owner(agent, &host, node)?;
    wrap_option(agent, scope, &host, owner)
}

/// `labels` eines *labelable* Elements: ein lebendes `NodeList`, an einem
/// `input` im Zustand *Hidden* *null*.
fn get_labels<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    interface: &'static mb_js::platform::Interface,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, interface)?;
    if !host.document.borrow().is_labelable(node) {
        return Ok(null(agent, scope));
    }
    collections::collection(
        agent,
        scope,
        &host,
        node,
        Members::ElementNodes(ElementFilter::Labels),
    )
}

bound! {
    get_input_form = get_form(HTML_INPUT_ELEMENT);
    get_button_form = get_form(HTML_BUTTON_ELEMENT);
    get_select_form = get_form(HTML_SELECT_ELEMENT);
    get_textarea_form = get_form(HTML_TEXT_AREA_ELEMENT);
    get_output_form = get_form(HTML_OUTPUT_ELEMENT);
    get_fieldset_form = get_form(HTML_FIELD_SET_ELEMENT);
    get_object_form = get_form(HTML_OBJECT_ELEMENT);
    get_input_labels = get_labels(HTML_INPUT_ELEMENT);
    get_button_labels = get_labels(HTML_BUTTON_ELEMENT);
    get_select_labels = get_labels(HTML_SELECT_ELEMENT);
    get_textarea_labels = get_labels(HTML_TEXT_AREA_ELEMENT);
    get_output_labels = get_labels(HTML_OUTPUT_ELEMENT);
    get_meter_labels = get_labels(HTML_METER_ELEMENT);
    get_progress_labels = get_labels(HTML_PROGRESS_ELEMENT);
    get_input_selection_start = get_selection_start(HTML_INPUT_ELEMENT);
    set_input_selection_start = set_selection_start(HTML_INPUT_ELEMENT);
    get_input_selection_end = get_selection_end(HTML_INPUT_ELEMENT);
    set_input_selection_end = set_selection_end(HTML_INPUT_ELEMENT);
    get_input_selection_direction = get_selection_direction(HTML_INPUT_ELEMENT);
    set_input_selection_direction = set_selection_direction(HTML_INPUT_ELEMENT);
    input_select = select_text(HTML_INPUT_ELEMENT);
    input_set_range_text = set_range_text(HTML_INPUT_ELEMENT);
    input_set_selection_range = set_selection_range(HTML_INPUT_ELEMENT);
    get_textarea_selection_start = get_selection_start(HTML_TEXT_AREA_ELEMENT);
    set_textarea_selection_start = set_selection_start(HTML_TEXT_AREA_ELEMENT);
    get_textarea_selection_end = get_selection_end(HTML_TEXT_AREA_ELEMENT);
    set_textarea_selection_end = set_selection_end(HTML_TEXT_AREA_ELEMENT);
    get_textarea_selection_direction = get_selection_direction(HTML_TEXT_AREA_ELEMENT);
    set_textarea_selection_direction = set_selection_direction(HTML_TEXT_AREA_ELEMENT);
    textarea_select = select_text(HTML_TEXT_AREA_ELEMENT);
    textarea_set_range_text = set_range_text(HTML_TEXT_AREA_ELEMENT);
    textarea_set_selection_range = set_selection_range(HTML_TEXT_AREA_ELEMENT);
}

/// Ob ein Argument *undefined* ist (ein ausgelassenes optionales).
fn is_undefined(agent: &Agent, value: Local<'_>) -> bool {
    agent.heap().get(value).is_undefined()
}

/// Ein `DOMString` aus Rust-Text als Ergebnis.
fn text<'s>(agent: &mut Agent, scope: &'s Scope, value: &str) -> Completion<Local<'s>> {
    str_value(agent, scope, value)
}

fn throw_invalid_state(
    agent: &mut Agent,
    scope: &Scope,
    call: &BuiltinCall<'_, '_>,
) -> mb_js::agent::Abrupt {
    throw_dom_exception(
        agent,
        scope,
        call.realm,
        "InvalidStateError",
        "Das Element erlaubt das in seinem Zustand nicht.",
    )
}

// HTMLFormElement

attributes!(FORM_OWN:
    "elements" => get_form_elements,
    "length" => get_form_length,
);

/// Die Operationen von `HTMLFormElement`.
pub(crate) static FORM_OPERATIONS: [Builtin; 5] = [
    entry("submit", 0, form_submit),
    entry("requestSubmit", 0, form_request_submit),
    entry("reset", 0, ce_reactions!(form_reset)),
    entry("checkValidity", 0, validation::form_check_validity),
    entry("reportValidity", 0, validation::form_check_validity),
];

/// Die Indizes eines `form`: die von `elements`.
pub(crate) static FORM_INDEXED: Indexed = Indexed {
    length: form_indexed_length,
    getter: form_indexed_item,
};

/// Die Namen eines `form` ([LegacyOverrideBuiltIns,
/// LegacyUnenumerableNamedProperties]).
pub(crate) static FORM_NAMED: Named = Named {
    names: form_supported_names,
    getter: form_named_getter,
    setter: None,
    deleter: None,
    unenumerable: true,
    override_builtins: true,
};

fn get_form_elements<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, form) = this_node(agent, scope, call, &HTML_FORM_ELEMENT)?;
    collections::collection(agent, scope, &host, form, Members::FormControls)
}

/// Die Elemente eines `form` wie in `elements`.
fn form_elements(
    agent: &mut Agent,
    scope: &Scope,
    host: &WindowHost,
    form: NodeId,
) -> Completion<Rc<[NodeId]>> {
    collections::members_of(agent, scope, host, form, Members::FormControls)
}

fn get_form_length<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, form) = this_node(agent, scope, call, &HTML_FORM_ELEMENT)?;
    let length = form_elements(agent, scope, &host, form)?.len();
    let length = u32::try_from(length).unwrap_or(u32::MAX);
    Ok(number(agent, scope, f64::from(length)))
}

/// Der Knoten hinter einem Wrapper mit dem Host.
fn object_node(
    agent: &mut Agent,
    scope: &Scope,
    object: Local<'_>,
) -> Completion<(Rc<WindowHost>, NodeId)> {
    let node = node_of(agent, scope, object).ok_or_else(|| throw_type_error(agent))?;
    Ok((window_host(agent)?, node))
}

fn form_indexed_length(agent: &mut Agent, scope: &Scope, object: Local<'_>) -> Completion<u32> {
    let (host, form) = object_node(agent, scope, object)?;
    let length = form_elements(agent, scope, &host, form)?.len();
    Ok(u32::try_from(length).unwrap_or(u32::MAX))
}

fn form_indexed_item<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    object: Local<'_>,
    index: u32,
) -> Completion<Local<'s>> {
    let (host, form) = object_node(agent, scope, object)?;
    let elements = form_elements(agent, scope, &host, form)?;
    let node = usize::try_from(index)
        .ok()
        .and_then(|index| elements.get(index).copied());
    match node {
        Some(node) => wrap_option(agent, scope, &host, Some(node)),
        None => Ok(idl::undefined(agent, scope)),
    }
}

fn form_supported_names(
    agent: &mut Agent,
    scope: &Scope,
    object: Local<'_>,
) -> Completion<Vec<Vec<u16>>> {
    let (host, form) = object_node(agent, scope, object)?;
    let names = {
        let mut document = host.document.borrow_mut();
        measure(agent, |work| document.form_supported_names(form, work))?
    };
    let units = names
        .iter()
        .fold(0usize, |sum, name| sum.saturating_add(name.len()));
    spend_units(agent, units)?;
    Ok(names
        .iter()
        .map(|name| name.code_units().collect())
        .collect())
}

/// `form[name]`: ein Element, eine `RadioNodeList` oder nichts; ein
/// einzelnes Element merkt sich das Formular unter dem Namen (*past names
/// map*).
fn form_named_getter<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    object: Local<'_>,
    name: &[u16],
) -> Completion<Option<Local<'s>>> {
    let (host, form) = object_node(agent, scope, object)?;
    spend_units(agent, name.len())?;
    let name = DomString::from_code_units(name);
    let found = {
        let mut document = host.document.borrow_mut();
        measure(agent, |work| document.form_named_item(form, &name, work))?
    };
    let members = match found {
        FormNamed::None => return Ok(None),
        FormNamed::Element(node) => {
            return wrap(agent, scope, &host, node).map(Some);
        }
        FormNamed::List => Members::Radio(ElementFilter::FormNamed(name)),
        FormNamed::Images => Members::Radio(ElementFilter::FormNamedImages(name)),
    };
    collections::collection(agent, scope, &host, form, members).map(Some)
}

/// `submit()`: sendet das Formular ab, ohne `submit` zu feuern.
fn form_submit<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, form) = this_node(agent, scope, call, &HTML_FORM_ELEMENT)?;
    submit_form(agent, scope, &host, form, None, true)?;
    Ok(idl::undefined(agent, scope))
}

/// Ob `element` eine Schaltfläche zum Absenden ist (*submit button*,
/// [`Document::is_submit_button`]).
pub(crate) fn is_submit_button(document: &Document, element: NodeId) -> bool {
    document.is_submit_button(element)
}

/// Was ein `button` ist ([`Document::button_type`]).
pub(crate) fn button_type(document: &Document, button: NodeId) -> &'static str {
    document.button_type(button)
}

fn get_button_type<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, button) = this_node(agent, scope, call, &HTML_BUTTON_ELEMENT)?;
    let value = button_type(&host.document.borrow(), button);
    text(agent, scope, value)
}

/// [ReflectSetter]: setzt das Attribut `type`.
fn set_button_type<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, button) = this_node(agent, scope, call, &HTML_BUTTON_ELEMENT)?;
    require_arguments(agent, call, 1)?;
    let value = to_dom_string(agent, scope, call.arguments[0])?;
    set_attribute_value(agent, scope, &host, button, "type", value)?;
    Ok(idl::undefined(agent, scope))
}

/// `requestSubmit(submitter)`
fn form_request_submit<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, form) = this_node(agent, scope, call, &HTML_FORM_ELEMENT)?;
    let argument = call.argument(agent, scope, 0);
    let submitter = if idl::is_nullish(agent, argument) {
        None
    } else if implements(agent, argument, &HTML_ELEMENT) {
        node_of(agent, scope, argument)
    } else {
        return Err(throw_type_error(agent));
    };
    if let Some(submitter) = submitter {
        if !is_submit_button(&host.document.borrow(), submitter) {
            return Err(throw_type_error(agent));
        }
        if form_owner(agent, &host, submitter)? != Some(form) {
            return Err(throw_dom_error(
                agent,
                scope,
                call.realm,
                DomError::NotFound,
            ));
        }
    }
    submit_form(agent, scope, &host, form, submitter, false)?;
    Ok(idl::undefined(agent, scope))
}

/// *submit* `form` von `submitter` (`None`: vom Formular selbst). Ohne
/// `submit()` (`from_method`) prüft es erst das Formular, außer
/// `novalidate` oder `formnovalidate` verbietet das (*interactively
/// validate the constraints*), feuert dann `submit` und bricht ab, wenn
/// die Prüfung scheitert oder ein Listener absagt. Dann plant es die
/// Navigation ([`submission::submit_entries`]).
pub(crate) fn submit_form(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    form: NodeId,
    submitter: Option<NodeId>,
    from_method: bool,
) -> Completion<()> {
    if cannot_navigate(host, form) || form_data::constructing_entry_list(host, form) {
        return Ok(());
    }
    if !from_method {
        if !host.submitting.borrow_mut().insert(form) {
            return Ok(());
        }
        let result = validate_and_fire_submit(agent, scope, host, form, submitter);
        host.submitting.borrow_mut().remove(&form);
        if !result? || cannot_navigate(host, form) {
            return Ok(());
        }
    }
    submission::submit_entries(agent, scope, host, form, submitter.unwrap_or(form))
}

/// *cannot navigate*: nicht verbunden oder in einem Dokument ohne
/// Browsing-Kontext.
pub(crate) fn cannot_navigate(host: &WindowHost, form: NodeId) -> bool {
    !host.document.borrow().is_connected(form) || !host.has_browsing_context(form)
}

/// Die Schritte 9 bis 11 von *submit*: die Prüfung, wenn der Absender
/// sie nicht abschaltet (*no-validate state*), dann `submit`. `false`,
/// wenn die Prüfung scheitert oder ein Listener absagt.
fn validate_and_fire_submit(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    form: NodeId,
    submitter: Option<NodeId>,
) -> Completion<bool> {
    let no_validate = {
        let document = host.document.borrow();
        let has = |element: NodeId, name: &str| {
            document
                .element(element)
                .is_some_and(|data| data.attribute(name).is_some())
        };
        submitter.is_some_and(|submitter| has(submitter, "formnovalidate"))
            || has(form, "novalidate")
    };
    if !no_validate && validation::statically_validate(agent, scope, host, form)?.is_some() {
        return Ok(false);
    }
    fire_submit(agent, scope, host, form, submitter)
}

fn fire_submit(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    form: NodeId,
    submitter: Option<NodeId>,
) -> Completion<bool> {
    let realm = host.node_realm(form);
    let submitter = wrap_option(agent, scope, host, submitter)?;
    let (event, record) = ui_events::create_submit_event(agent, scope, realm, submitter)?;
    event::set_trusted(agent, record);
    let target = wrap(agent, scope, host, form)?;
    dispatch(agent, scope, host, event, target, false)
}

/// `reset()`
fn form_reset<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, form) = this_node(agent, scope, call, &HTML_FORM_ELEMENT)?;
    reset_form(agent, scope, &host, form)?;
    Ok(idl::undefined(agent, scope))
}

/// *reset* eines `form`, außer während es schon zurückgesetzt wird
/// (*locked for reset*): erst das Ereignis `reset`, dann, ohne Abbruch,
/// der *reset algorithm* jedes Elements, das es zurücksetzt.
pub(crate) fn reset_form(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    form: NodeId,
) -> Completion<()> {
    if !host.resetting.borrow_mut().insert(form) {
        return Ok(());
    }
    let result = reset_steps(agent, scope, host, form);
    host.resetting.borrow_mut().remove(&form);
    result
}

fn reset_steps(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    form: NodeId,
) -> Completion<()> {
    let target = wrap_option(agent, scope, host, Some(form))?;
    if !fire_event(agent, scope, host, target, "reset", true, true, false)? {
        return Ok(());
    }
    let elements = {
        let document = host.document.borrow();
        measure(agent, |work| document.resettable_elements(form, work))?
    };
    for element in elements {
        reset_element(agent, scope, host, element)?;
    }
    Ok(())
}

/// Der *reset algorithm* eines Elements; ein `output` ersetzt seinen
/// Inhalt durch den Vorgabewert (*string replace all*), ein
/// formularzugeordnetes Custom Element reiht `formResetCallback` ein.
fn reset_element(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    element: NodeId,
) -> Completion<()> {
    if host
        .document
        .borrow()
        .is_form_associated_custom_element(element)
    {
        return custom_elements::enqueue_form_reset(agent, scope, host, element);
    }
    let name = host
        .document
        .borrow()
        .element(element)
        .map(|data| data.local_name.clone());
    if name.as_ref().is_some_and(|name| *name == *"output") {
        let default = output_default_value(agent, host, element)?;
        replace_all(agent, scope, host, element, default)?;
        host.document
            .borrow_mut()
            .set_output_default_override(element, None);
        return Ok(());
    }
    {
        let document = host.document.borrow();
        measure(agent, |work| document.measure_tree(element, work))?;
        // Ein gewähltes Radio geht durch seinen Baum.
        if document
            .element(element)
            .is_some_and(|data| data.attribute("checked").is_some())
        {
            charge_radio_group(agent, &document, element)?;
        }
    }
    host.document.borrow_mut().reset_control(element);
    // Ein `select` kopiert Optionen in seine `selectedcontent`.
    host.charge_growth()
}

/// Bezahlt den Weg der Regel der Radiogruppe an `element` vorher: die
/// Vorfahren und den ganzen Baum ([`mb_dom::Document::radio_group`]).
/// Ebenso viel kostet es höchstens, den Formularbesitzer neu zu finden.
pub(crate) fn charge_radio_group(
    agent: &Agent,
    document: &Document,
    element: NodeId,
) -> Completion<()> {
    measure(agent, |work| document.measure_ancestors(element, work))?;
    let root = document.root_of(element);
    measure(agent, |work| document.measure_tree(root, work))?;
    Ok(())
}

// HTMLLabelElement

attributes!(LABEL_OWN:
    "form" => get_label_form,
    "control" => get_label_control,
);

/// Das Element, das ein `label` beschriftet, bezahlt.
fn labeled_control(agent: &Agent, host: &WindowHost, label: NodeId) -> Completion<Option<NodeId>> {
    let document = host.document.borrow();
    measure(agent, |work| document.labeled_control(label, work))
}

fn get_label_control<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, label) = this_node(agent, scope, call, &HTML_LABEL_ELEMENT)?;
    let control = labeled_control(agent, &host, label)?;
    wrap_option(agent, scope, &host, control)
}

/// `form` an `label`: der Formularbesitzer des beschrifteten Elements.
fn get_label_form<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, label) = this_node(agent, scope, call, &HTML_LABEL_ELEMENT)?;
    let owner = match labeled_control(agent, &host, label)? {
        Some(control) => form_owner(agent, &host, control)?,
        None => None,
    };
    wrap_option(agent, scope, &host, owner)
}

// HTMLInputElement

attributes!(INPUT_OWN:
    "form" => get_input_form,
    "value" => get_input_value / ce_reactions!(set_input_value),
    "valueAsDate" => get_input_value_as_date / set_input_value_as_date,
    "valueAsNumber" => get_input_value_as_number / set_input_value_as_number,
    "labels" => get_input_labels,
    "selectionStart" => get_input_selection_start / set_input_selection_start,
    "selectionEnd" => get_input_selection_end / set_input_selection_end,
    "selectionDirection" => get_input_selection_direction / set_input_selection_direction,
);

/// Die Operationen von `HTMLInputElement`.
pub(crate) static INPUT_OPERATIONS: [Builtin; 8] = [
    entry("stepUp", 0, input_step_up),
    entry("stepDown", 0, input_step_down),
    entry("checkValidity", 0, validation::input_check),
    entry("reportValidity", 0, validation::input_check),
    entry("setCustomValidity", 1, validation::input_custom),
    entry("select", 0, input_select),
    entry("setRangeText", 1, input_set_range_text),
    entry("setSelectionRange", 2, input_set_selection_range),
];

/// Der Wertmodus eines `input`.
fn value_mode(host: &WindowHost, input: NodeId) -> ValueMode {
    host.document
        .borrow()
        .input_kind(input)
        .unwrap_or(InputKind::Text)
        .value_mode()
}

/// `value` nach dem Wertmodus: der Wert, das Attribut `value` (mit `on`
/// als Vorgabe im Modus *default/on*) oder der Name der ersten Datei,
/// die es noch nicht gibt.
fn get_input_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, input) = this_node(agent, scope, call, &HTML_INPUT_ELEMENT)?;
    let value = match value_mode(&host, input) {
        ValueMode::Value => host
            .document
            .borrow()
            .input_value(input)
            .cloned()
            .unwrap_or_default(),
        ValueMode::Default => attribute_value(agent, &host, input, "value")?.unwrap_or_default(),
        ValueMode::DefaultOn => {
            attribute_value(agent, &host, input, "value")?.unwrap_or_else(|| DomString::from("on"))
        }
        ValueMode::Filename => DomString::default(),
    };
    dom_string_value(agent, scope, &value)
}

fn set_input_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, input) = this_node(agent, scope, call, &HTML_INPUT_ELEMENT)?;
    require_arguments(agent, call, 1)?;
    let value = to_dom_string_null_empty(agent, scope, call.arguments[0])?;
    match value_mode(&host, input) {
        ValueMode::Value => store_input_value(agent, &host, input, value)?,
        ValueMode::Default | ValueMode::DefaultOn => {
            set_attribute_value(agent, scope, &host, input, "value", value)?;
        }
        // Eine Liste gewählter Dateien gibt es noch nicht; leeren geht
        // immer.
        ValueMode::Filename => {
            if !value.is_empty() {
                return Err(throw_invalid_state(agent, scope, call));
            }
        }
    }
    Ok(idl::undefined(agent, scope))
}

fn input_value_len(host: &WindowHost, input: NodeId) -> usize {
    host.document
        .borrow()
        .input_value(input)
        .map_or(0, DomString::len)
}

/// Setzt den Wert eines `input` im Modus *value* wie der Setter von
/// `value`: mit Bereinigung, *dirty value flag* und Auswahl am Ende.
fn store_input_value(
    agent: &mut Agent,
    host: &WindowHost,
    input: NodeId,
    value: DomString,
) -> Completion<()> {
    spend_units(agent, value.len())?;
    let old = input_value_len(host, input);
    host.document.borrow_mut().set_input_value(input, value);
    charge_data_change(host, old, input_value_len(host, input))
}

/// Der Zustand eines `input` und, nach Bezahlen des Lesens, sein Wert
/// umgewandelt mit `convert`, wenn `applies` für den Zustand gilt.
fn converted_value(
    agent: &mut Agent,
    host: &WindowHost,
    input: NodeId,
    applies: fn(InputKind) -> bool,
    convert: fn(InputKind, &DomString) -> Option<f64>,
) -> Completion<(InputKind, Option<f64>)> {
    let kind = host
        .document
        .borrow()
        .input_kind(input)
        .unwrap_or(InputKind::Text);
    if !applies(kind) {
        return Ok((kind, None));
    }
    spend_units(agent, input_value_len(host, input))?;
    let converted = host
        .document
        .borrow()
        .input_value(input)
        .and_then(|value| convert(kind, value));
    Ok((kind, converted))
}

/// `valueAsDate`: ein neues Date-Objekt aus dem Wert, wenn es für den
/// Zustand gilt und sich der Wert umwandeln lässt, sonst *null*.
fn get_input_value_as_date<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, input) = this_node(agent, scope, call, &HTML_INPUT_ELEMENT)?;
    match converted_value(
        agent,
        &host,
        input,
        InputKind::has_date_value,
        string_to_date,
    )? {
        (_, Some(time)) => create_date(agent, scope, call.realm, time),
        (_, None) => Ok(null(agent, scope)),
    }
}

/// Setter von `valueAsDate` (`object?`): ein InvalidStateError, wenn es
/// nicht gilt, ein TypeError für ein Objekt, das kein Date ist; *null*
/// und eine ungültige Zeit leeren den Wert.
fn set_input_value_as_date<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, input) = this_node(agent, scope, call, &HTML_INPUT_ELEMENT)?;
    require_arguments(agent, call, 1)?;
    let date = if idl::is_nullish(agent, call.arguments[0]) {
        None
    } else {
        Some(idl::to_object_value(agent, scope, call.arguments[0])?)
    };
    let kind = host
        .document
        .borrow()
        .input_kind(input)
        .unwrap_or(InputKind::Text);
    if !kind.has_date_value() {
        return Err(throw_invalid_state(agent, scope, call));
    }
    let value = match date {
        None => DomString::default(),
        Some(date) => match date_value(agent, date) {
            Some(time) => date_to_string(kind, time).unwrap_or_default(),
            None => return Err(throw_type_error(agent)),
        },
    };
    store_input_value(agent, &host, input, value)?;
    Ok(idl::undefined(agent, scope))
}

/// `valueAsNumber`: der Wert als Zahl, NaN, wenn es nicht gilt oder sich
/// der Wert nicht umwandeln lässt.
fn get_input_value_as_number<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, input) = this_node(agent, scope, call, &HTML_INPUT_ELEMENT)?;
    let (_, converted) = converted_value(
        agent,
        &host,
        input,
        InputKind::has_number_value,
        string_to_number,
    )?;
    Ok(number(agent, scope, converted.unwrap_or(f64::NAN)))
}

/// Setter von `valueAsNumber`: erst ein TypeError für ±∞, dann ein
/// InvalidStateError, wenn es nicht gilt; NaN leert den Wert, eine Zahl
/// ohne gültigen Text auch.
fn set_input_value_as_number<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, input) = this_node(agent, scope, call, &HTML_INPUT_ELEMENT)?;
    require_arguments(agent, call, 1)?;
    let new = idl::to_unrestricted_double(agent, scope, call.arguments[0])?;
    if new.is_infinite() {
        return Err(throw_type_error(agent));
    }
    let kind = host
        .document
        .borrow()
        .input_kind(input)
        .unwrap_or(InputKind::Text);
    if !kind.has_number_value() {
        return Err(throw_invalid_state(agent, scope, call));
    }
    let value = number_to_string(kind, new).unwrap_or_default();
    store_input_value(agent, &host, input, value)?;
    Ok(idl::undefined(agent, scope))
}

/// `stepUp(n)` und `stepDown(n)`: `n` ist ein `long` mit der Vorgabe 1.
fn input_step<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    down: bool,
) -> Completion<Local<'s>> {
    let (host, input) = this_node(agent, scope, call, &HTML_INPUT_ELEMENT)?;
    let count = match call.arguments.first() {
        Some(&count) if !is_undefined(agent, count) => {
            idl::to_long(agent, scope, count, Integer::Wrap)?
        }
        _ => 1,
    };
    spend_units(agent, input_value_len(&host, input))?;
    let step = host.document.borrow().step_value(input, count, down);
    match step {
        Step::Invalid => return Err(throw_invalid_state(agent, scope, call)),
        Step::Unchanged => {}
        Step::Value(value) => store_input_value(agent, &host, input, value)?,
    }
    Ok(idl::undefined(agent, scope))
}

fn input_step_up<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    input_step(agent, scope, call, false)
}

fn input_step_down<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    input_step(agent, scope, call, true)
}

// Die Auswahl im Text an `input` und `textarea`

/// Die Auswahl, wenn die API an `element` gilt; bezahlt den Wert eines
/// `textarea`.
fn selection_of(
    agent: &Agent,
    host: &WindowHost,
    element: NodeId,
) -> Completion<Option<mb_dom::input::Selection>> {
    charge_value(agent, host, element)?;
    Ok(host.document.borrow().selection(element))
}

/// Bezahlt das Ausrechnen des Werts: die Kinder eines `textarea` ohne
/// eigenen Wert.
fn charge_value(agent: &Agent, host: &WindowHost, element: NodeId) -> Completion<()> {
    let document = host.document.borrow();
    if document
        .element(element)
        .is_some_and(|data| data.is_html("textarea"))
    {
        measure(agent, |work| document.measure_children(element, work))?;
        let length = document
            .textarea_raw_value(element)
            .map_or(0, |raw| raw.len());
        spend_units(agent, length)?;
    }
    Ok(())
}

/// Stellt `select` an `element` in die Warteschlange, wenn sich die
/// Auswahl geändert hat.
fn selection_changed(host: &WindowHost, element: NodeId, changed: bool) {
    if changed {
        host.queue_select(element);
    }
}

/// Feuert `select` an `element` (aus der Task in der Warteschlange).
pub(crate) fn fire_select(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    element: NodeId,
) -> Completion<()> {
    let target = wrap_option(agent, scope, host, Some(element))?;
    fire_event(agent, scope, host, target, "select", true, false, false)?;
    Ok(())
}

/// *set the selection range*; `None` als Ende heißt unendlich.
fn set_range(
    agent: &Agent,
    host: &WindowHost,
    element: NodeId,
    start: u32,
    end: Option<u32>,
    direction: SelectionDirection,
) -> Completion<()> {
    charge_value(agent, host, element)?;
    let start = usize::try_from(start).unwrap_or(usize::MAX);
    let end = end.map(|end| usize::try_from(end).unwrap_or(usize::MAX));
    let changed = host
        .document
        .borrow_mut()
        .set_selection_range(element, start, end, direction);
    selection_changed(host, element, changed);
    Ok(())
}

fn get_selection_start<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    interface: &'static mb_js::platform::Interface,
) -> Completion<Local<'s>> {
    let (host, element) = this_node(agent, scope, call, interface)?;
    Ok(match selection_of(agent, &host, element)? {
        Some(selection) => offset(agent, scope, selection.start),
        None => null(agent, scope),
    })
}

fn get_selection_end<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    interface: &'static mb_js::platform::Interface,
) -> Completion<Local<'s>> {
    let (host, element) = this_node(agent, scope, call, interface)?;
    Ok(match selection_of(agent, &host, element)? {
        Some(selection) => offset(agent, scope, selection.end),
        None => null(agent, scope),
    })
}

fn get_selection_direction<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    interface: &'static mb_js::platform::Interface,
) -> Completion<Local<'s>> {
    let (host, element) = this_node(agent, scope, call, interface)?;
    match selection_of(agent, &host, element)? {
        Some(selection) => text(agent, scope, selection.direction.keyword()),
        None => Ok(null(agent, scope)),
    }
}

/// Eine Stelle im Wert als `unsigned long`.
fn offset<'s>(agent: &Agent, scope: &'s Scope, offset: usize) -> Local<'s> {
    let offset = u32::try_from(offset).unwrap_or(u32::MAX);
    number(agent, scope, f64::from(offset))
}

/// Ein Argument vom Typ `unsigned long?`; *null* wird 0.
fn nullable_offset(agent: &mut Agent, scope: &Scope, value: Local<'_>) -> Completion<u32> {
    if idl::is_nullish(agent, value) {
        return Ok(0);
    }
    idl::to_unsigned_long(agent, scope, value, Integer::Wrap)
}

/// Die Auswahl für einen Setter: ohne sie wirft er einen
/// InvalidStateError.
fn current_selection(
    agent: &mut Agent,
    scope: &Scope,
    call: &BuiltinCall<'_, '_>,
    host: &WindowHost,
    element: NodeId,
) -> Completion<mb_dom::input::Selection> {
    match selection_of(agent, host, element)? {
        Some(selection) => Ok(selection),
        None => Err(throw_invalid_state(agent, scope, call)),
    }
}

fn set_selection_start<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    interface: &'static mb_js::platform::Interface,
) -> Completion<Local<'s>> {
    let (host, element) = this_node(agent, scope, call, interface)?;
    require_arguments(agent, call, 1)?;
    let start = nullable_offset(agent, scope, call.arguments[0])?;
    let current = current_selection(agent, scope, call, &host, element)?;
    let end = u32::try_from(current.end).unwrap_or(u32::MAX).max(start);
    set_range(agent, &host, element, start, Some(end), current.direction)?;
    Ok(idl::undefined(agent, scope))
}

fn set_selection_end<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    interface: &'static mb_js::platform::Interface,
) -> Completion<Local<'s>> {
    let (host, element) = this_node(agent, scope, call, interface)?;
    require_arguments(agent, call, 1)?;
    let end = nullable_offset(agent, scope, call.arguments[0])?;
    let current = current_selection(agent, scope, call, &host, element)?;
    let start = u32::try_from(current.start).unwrap_or(u32::MAX);
    set_range(agent, &host, element, start, Some(end), current.direction)?;
    Ok(idl::undefined(agent, scope))
}

fn set_selection_direction<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    interface: &'static mb_js::platform::Interface,
) -> Completion<Local<'s>> {
    let (host, element) = this_node(agent, scope, call, interface)?;
    require_arguments(agent, call, 1)?;
    let value = call.arguments[0];
    let direction = if idl::is_nullish(agent, value) {
        None
    } else {
        Some(to_dom_string(agent, scope, value)?)
    };
    let current = current_selection(agent, scope, call, &host, element)?;
    let start = u32::try_from(current.start).unwrap_or(u32::MAX);
    let end = u32::try_from(current.end).unwrap_or(u32::MAX);
    let direction = SelectionDirection::parse(direction.as_ref());
    set_range(agent, &host, element, start, Some(end), direction)?;
    Ok(idl::undefined(agent, scope))
}

/// `setSelectionRange(start, end, direction)`
fn set_selection_range<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    interface: &'static mb_js::platform::Interface,
) -> Completion<Local<'s>> {
    let (host, element) = this_node(agent, scope, call, interface)?;
    require_arguments(agent, call, 2)?;
    let start = idl::to_unsigned_long(agent, scope, call.arguments[0], Integer::Wrap)?;
    let end = idl::to_unsigned_long(agent, scope, call.arguments[1], Integer::Wrap)?;
    let direction = match call.arguments.get(2) {
        Some(&value) if !is_undefined(agent, value) => Some(to_dom_string(agent, scope, value)?),
        _ => None,
    };
    current_selection(agent, scope, call, &host, element)?;
    let direction = SelectionDirection::parse(direction.as_ref());
    set_range(agent, &host, element, start, Some(end), direction)?;
    Ok(idl::undefined(agent, scope))
}

/// `select()`: wählt den ganzen Text, wenn das Element welchen hat.
fn select_text<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    interface: &'static mb_js::platform::Interface,
) -> Completion<Local<'s>> {
    let (host, element) = this_node(agent, scope, call, interface)?;
    if host.document.borrow().has_selectable_text(element) {
        set_range(agent, &host, element, 0, None, SelectionDirection::None)?;
    }
    Ok(idl::undefined(agent, scope))
}

/// `setRangeText(replacement[, start, end[, selectionMode]])`
fn set_range_text<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    interface: &'static mb_js::platform::Interface,
) -> Completion<Local<'s>> {
    let (host, element) = this_node(agent, scope, call, interface)?;
    require_arguments(agent, call, 1)?;
    // Die zweite Form braucht mindestens drei Argumente; mit zweien passt
    // keine (*overload resolution algorithm*).
    if call.arguments.len() == 2 {
        return Err(throw_type_error(agent));
    }
    let replacement = to_dom_string(agent, scope, call.arguments[0])?;
    let mut range = None;
    let mut mode = SelectMode::Preserve;
    if call.arguments.len() >= 3 {
        let start = idl::to_unsigned_long(agent, scope, call.arguments[1], Integer::Wrap)?;
        let end = idl::to_unsigned_long(agent, scope, call.arguments[2], Integer::Wrap)?;
        range = Some((
            usize::try_from(start).unwrap_or(usize::MAX),
            usize::try_from(end).unwrap_or(usize::MAX),
        ));
        if let Some(&value) = call.arguments.get(3)
            && !is_undefined(agent, value)
        {
            mode = select_mode(agent, scope, value)?;
        }
    }
    charge_value(agent, &host, element)?;
    let old = value_len(&host, element);
    spend_units(agent, old.saturating_add(replacement.len()))?;
    let result = host
        .document
        .borrow_mut()
        .set_range_text(element, &replacement, range, mode);
    match result {
        Ok(changed) => {
            charge_data_change(&host, old, value_len(&host, element))?;
            selection_changed(&host, element, changed);
            Ok(idl::undefined(agent, scope))
        }
        Err(RangeTextError::InvalidState) => Err(throw_invalid_state(agent, scope, call)),
        Err(RangeTextError::IndexSize) => Err(throw_dom_error(
            agent,
            scope,
            call.realm,
            DomError::IndexSize,
        )),
    }
}

/// Ein Wert der Aufzählung `SelectionMode`; jeder andere wirft einen
/// TypeError.
fn select_mode(agent: &mut Agent, scope: &Scope, value: Local<'_>) -> Completion<SelectMode> {
    let value = to_dom_string(agent, scope, value)?;
    let mode = if value == *"select" {
        SelectMode::Select
    } else if value == *"start" {
        SelectMode::Start
    } else if value == *"end" {
        SelectMode::End
    } else if value == *"preserve" {
        SelectMode::Preserve
    } else {
        return Err(throw_type_error(agent));
    };
    Ok(mode)
}

/// Die Länge des eigenen Werts eines `input` oder `textarea`.
fn value_len(host: &WindowHost, element: NodeId) -> usize {
    let document = host.document.borrow();
    match document.input_value(element) {
        Some(value) => value.len(),
        None => document
            .textarea_raw_value(element)
            .map_or(0, |raw| raw.len()),
    }
}

// HTMLButtonElement

attributes!(BUTTON_OWN:
    "form" => get_button_form,
    "type" => get_button_type / ce_reactions!(set_button_type),
    "labels" => get_button_labels,
);

/// Die Operationen von `HTMLButtonElement`.
pub(crate) static BUTTON_OPERATIONS: [Builtin; 3] = [
    entry("checkValidity", 0, validation::button_check),
    entry("reportValidity", 0, validation::button_check),
    entry("setCustomValidity", 1, validation::button_custom),
];

// HTMLSelectElement

attributes!(SELECT_OWN:
    "form" => get_select_form,
    "type" => get_select_type,
    "options" => get_select_options,
    "length" => get_select_length / ce_reactions!(set_select_length),
    "selectedOptions" => get_selected_options,
    "selectedIndex" => get_select_selected_index / ce_reactions!(set_select_selected_index),
    "value" => get_select_value / ce_reactions!(set_select_value),
    "labels" => get_select_labels,
);

/// Die Operationen von `HTMLSelectElement`.
pub(crate) static SELECT_OPERATIONS: [Builtin; 7] = [
    entry("item", 1, select_item),
    entry("namedItem", 1, select_named_item),
    entry("add", 1, ce_reactions!(select_add)),
    entry("remove", 0, ce_reactions!(select_remove)),
    entry("checkValidity", 0, validation::select_check),
    entry("reportValidity", 0, validation::select_check),
    entry("setCustomValidity", 1, validation::select_custom),
];

/// Die Indizes eines `select`: die seiner Optionen.
pub(crate) static SELECT_INDEXED: Indexed = Indexed {
    length: select_indexed_length,
    getter: select_indexed_item,
};

/// Die Optionen eines `select` wie in `options`.
fn options_of(
    agent: &mut Agent,
    scope: &Scope,
    host: &WindowHost,
    select: NodeId,
) -> Completion<Rc<[NodeId]>> {
    collections::members_of(agent, scope, host, select, Members::Options)
}

/// Bezahlt einen Gang durch die Optionen von `select`.
fn charge_select(agent: &Agent, host: &WindowHost, select: NodeId) -> Completion<()> {
    let document = host.document.borrow();
    measure(agent, |work| document.measure_tree(select, work))?;
    Ok(())
}

fn get_select_type<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, select) = this_node(agent, scope, call, &HTML_SELECT_ELEMENT)?;
    let multiple = host
        .document
        .borrow()
        .element(select)
        .is_some_and(|data| data.attribute("multiple").is_some());
    text(
        agent,
        scope,
        if multiple {
            "select-multiple"
        } else {
            "select-one"
        },
    )
}

fn get_select_options<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, select) = this_node(agent, scope, call, &HTML_SELECT_ELEMENT)?;
    collections::collection(agent, scope, &host, select, Members::Options)
}

fn get_selected_options<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, select) = this_node(agent, scope, call, &HTML_SELECT_ELEMENT)?;
    collections::collection(
        agent,
        scope,
        &host,
        select,
        Members::Elements(ElementFilter::SelectedOptions),
    )
}

fn get_select_length<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, select) = this_node(agent, scope, call, &HTML_SELECT_ELEMENT)?;
    let length = options_of(agent, scope, &host, select)?.len();
    let length = u32::try_from(length).unwrap_or(u32::MAX);
    Ok(number(agent, scope, f64::from(length)))
}

fn set_select_length<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, select) = this_node(agent, scope, call, &HTML_SELECT_ELEMENT)?;
    require_arguments(agent, call, 1)?;
    let length = idl::to_unsigned_long(agent, scope, call.arguments[0], Integer::Wrap)?;
    set_options_length(agent, scope, &host, select, length)?;
    Ok(idl::undefined(agent, scope))
}

/// Der Setter von `length` an `HTMLOptionsCollection` und `select`: hängt
/// neue Optionen an oder nimmt die letzten heraus.
pub(crate) fn set_options_length(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    select: NodeId,
    length: u32,
) -> Completion<()> {
    let options = options_of(agent, scope, host, select)?;
    let current = u32::try_from(options.len()).unwrap_or(u32::MAX);
    if length > current {
        if length > MAX_NEW_OPTIONS {
            return Ok(());
        }
        let count = length.saturating_sub(current);
        append_new_options(agent, scope, host, select, count)?;
    } else if length < current {
        let keep = usize::try_from(length).unwrap_or(usize::MAX);
        for &option in options.get(keep..).unwrap_or(&[]) {
            let parent = host.document.borrow().parent(option);
            if parent.is_some() {
                charge_mutation(agent, &host.document.borrow(), option, parent)?;
                host.document.borrow_mut().remove(option);
                finish_mutation(agent, scope, host)?;
            }
        }
    }
    Ok(())
}

/// *append new option elements*: `count` neue `option` in einem Fragment,
/// das an `select` angehängt wird.
fn append_new_options(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    select: NodeId,
    count: u32,
) -> Completion<()> {
    let count = usize::try_from(count).unwrap_or(usize::MAX);
    // Vorher prüfen, ob so viele Knoten in die Grenze passen.
    let bytes = u64::try_from(count)
        .unwrap_or(u64::MAX)
        .saturating_mul(mb_dom::NODE_BYTES);
    host.check_dom_bytes(bytes)?;
    super::spend_nodes(agent, count)?;
    let fragment = {
        let mut document = host.document.borrow_mut();
        let fragment = document.create_fragment();
        for _ in 0..count {
            let option = document.create_element(
                Some(Namespace::Html),
                DomString::from("option"),
                Vec::new(),
            );
            document.append(fragment, option).ok();
        }
        fragment
    };
    host.charge_growth()?;
    charge_mutation(agent, &host.document.borrow(), fragment, Some(select))?;
    let result = host
        .document
        .borrow_mut()
        .pre_insert(fragment, select, None);
    finish_mutation(agent, scope, host)?;
    result.map(|_| ()).map_err(|_| throw_type_error(agent))
}

fn get_select_selected_index<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, select) = this_node(agent, scope, call, &HTML_SELECT_ELEMENT)?;
    selected_index(agent, scope, &host, select)
}

fn set_select_selected_index<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, select) = this_node(agent, scope, call, &HTML_SELECT_ELEMENT)?;
    require_arguments(agent, call, 1)?;
    let index = idl::to_long(agent, scope, call.arguments[0], Integer::Wrap)?;
    set_selected_index(agent, scope, &host, select, index)?;
    Ok(idl::undefined(agent, scope))
}

/// *selected index* eines `select`.
pub(crate) fn selected_index<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    host: &WindowHost,
    select: NodeId,
) -> Completion<Local<'s>> {
    charge_select(agent, host, select)?;
    let index = host.document.borrow().selected_index(select);
    // Die Liste hat weniger als 2^31 Optionen.
    #[allow(clippy::cast_precision_loss)]
    Ok(number(agent, scope, index as f64))
}

/// *set the selected index*
pub(crate) fn set_selected_index(
    agent: &mut Agent,
    _scope: &Scope,
    host: &WindowHost,
    select: NodeId,
    index: i32,
) -> Completion<()> {
    charge_select(agent, host, select)?;
    host.document
        .borrow_mut()
        .set_selected_index(select, i64::from(index));
    host.charge_growth()
}

fn get_select_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, select) = this_node(agent, scope, call, &HTML_SELECT_ELEMENT)?;
    charge_select(agent, &host, select)?;
    let value = host.document.borrow().select_value(select);
    dom_string_value(agent, scope, &value)
}

fn set_select_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, select) = this_node(agent, scope, call, &HTML_SELECT_ELEMENT)?;
    require_arguments(agent, call, 1)?;
    let value = to_dom_string(agent, scope, call.arguments[0])?;
    charge_select(agent, &host, select)?;
    let options = options_of(agent, scope, &host, select)?;
    spend_units(agent, options.len().saturating_mul(value.len()))?;
    host.document.borrow_mut().set_select_value(select, &value);
    host.charge_growth()?;
    Ok(idl::undefined(agent, scope))
}

fn select_indexed_length(agent: &mut Agent, scope: &Scope, object: Local<'_>) -> Completion<u32> {
    let (host, select) = object_node(agent, scope, object)?;
    let length = options_of(agent, scope, &host, select)?.len();
    Ok(u32::try_from(length).unwrap_or(u32::MAX))
}

fn select_indexed_item<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    object: Local<'_>,
    index: u32,
) -> Completion<Local<'s>> {
    let (host, select) = object_node(agent, scope, object)?;
    let option = option_at(agent, scope, &host, select, index)?;
    match option {
        Some(option) => wrap_option(agent, scope, &host, Some(option)),
        None => Ok(idl::undefined(agent, scope)),
    }
}

fn option_at(
    agent: &mut Agent,
    scope: &Scope,
    host: &WindowHost,
    select: NodeId,
    index: u32,
) -> Completion<Option<NodeId>> {
    let options = options_of(agent, scope, host, select)?;
    Ok(usize::try_from(index)
        .ok()
        .and_then(|index| options.get(index).copied()))
}

/// `item(index)`
fn select_item<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, select) = this_node(agent, scope, call, &HTML_SELECT_ELEMENT)?;
    require_arguments(agent, call, 1)?;
    let index = idl::to_unsigned_long(agent, scope, call.arguments[0], Integer::Wrap)?;
    let option = option_at(agent, scope, &host, select, index)?;
    wrap_option(agent, scope, &host, option)
}

/// `namedItem(name)`: die erste Option mit der ID oder dem Namen.
fn select_named_item<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, select) = this_node(agent, scope, call, &HTML_SELECT_ELEMENT)?;
    require_arguments(agent, call, 1)?;
    let name = to_dom_string(agent, scope, call.arguments[0])?;
    let options = options_of(agent, scope, &host, select)?;
    let found = collections::first_named(agent, &host, &options, &name)?;
    wrap_option(agent, scope, &host, found)
}

fn select_add<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, select) = this_node(agent, scope, call, &HTML_SELECT_ELEMENT)?;
    add_option(agent, scope, call, &host, select)
}

/// `add(element, before)` an `select` und `HTMLOptionsCollection`.
pub(crate) fn add_option<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    host: &Rc<WindowHost>,
    select: NodeId,
) -> Completion<Local<'s>> {
    require_arguments(agent, call, 1)?;
    // (HTMLOptionElement or HTMLOptGroupElement)
    let element = call.arguments[0];
    let element = node_of(agent, scope, element).filter(|&node| {
        host.document
            .borrow()
            .element(node)
            .is_some_and(|data| data.is_html("option") || data.is_html("optgroup"))
    });
    let Some(element) = element else {
        return Err(throw_type_error(agent));
    };
    // optional (HTMLElement or long)? before = null
    let before = call.argument(agent, scope, 1);
    enum Before {
        None,
        Element(NodeId),
        Index(i32),
    }
    let before = if idl::is_nullish(agent, before) {
        Before::None
    } else if implements(agent, before, &HTML_ELEMENT) {
        node_of(agent, scope, before).map_or(Before::None, Before::Element)
    } else {
        Before::Index(idl::to_long(agent, scope, before, Integer::Wrap)?)
    };
    {
        let document = host.document.borrow();
        measure(agent, |work| document.measure_ancestors(select, work))?;
        if document.is_inclusive_ancestor(element, select) {
            drop(document);
            return Err(throw_dom_error(
                agent,
                scope,
                call.realm,
                DomError::HierarchyRequest,
            ));
        }
    }
    let reference = match before {
        Before::None => None,
        Before::Element(node) => {
            let inside = {
                let document = host.document.borrow();
                measure(agent, |work| document.measure_ancestors(node, work))?;
                node != select && document.is_inclusive_ancestor(select, node)
            };
            if !inside {
                return Err(throw_dom_error(
                    agent,
                    scope,
                    call.realm,
                    DomError::NotFound,
                ));
            }
            Some(node)
        }
        Before::Index(index) => match u32::try_from(index) {
            Ok(index) => option_at(agent, scope, host, select, index)?,
            Err(_) => None,
        },
    };
    if reference == Some(element) {
        return Ok(idl::undefined(agent, scope));
    }
    let parent = match reference {
        Some(reference) => host.document.borrow().parent(reference).unwrap_or(select),
        None => select,
    };
    charge_mutation(agent, &host.document.borrow(), element, Some(parent))?;
    let result = host
        .document
        .borrow_mut()
        .pre_insert(element, parent, reference);
    finish_mutation(agent, scope, host)?;
    match result {
        Ok(_) => Ok(idl::undefined(agent, scope)),
        Err(error) => Err(throw_dom_error(agent, scope, call.realm, error)),
    }
}

/// `remove()` ohne Argument wie an `ChildNode`, sonst `remove(index)`.
fn select_remove<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    if call.arguments.is_empty() {
        return parent_node::remove::<{ parent_node::IN_ELEMENT }>(agent, scope, call);
    }
    let (host, select) = this_node(agent, scope, call, &HTML_SELECT_ELEMENT)?;
    let index = idl::to_long(agent, scope, call.arguments[0], Integer::Wrap)?;
    remove_option(agent, scope, &host, select, index)?;
    Ok(idl::undefined(agent, scope))
}

/// *remove an option*: die Option an der Stelle `index`, wenn es sie
/// gibt.
pub(crate) fn remove_option(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    select: NodeId,
    index: i32,
) -> Completion<()> {
    let Ok(index) = u32::try_from(index) else {
        return Ok(());
    };
    let Some(option) = option_at(agent, scope, host, select, index)? else {
        return Ok(());
    };
    let parent = host.document.borrow().parent(option);
    if parent.is_some() {
        charge_mutation(agent, &host.document.borrow(), option, parent)?;
        host.document.borrow_mut().remove(option);
        finish_mutation(agent, scope, host)?;
    }
    Ok(())
}

// HTMLOptionElement

attributes!(OPTION_OWN:
    "form" => get_option_form,
    "label" => get_option_label / ce_reactions!(set_option_label),
    "selected" => get_option_selected / ce_reactions!(set_option_selected),
    "value" => get_option_value / ce_reactions!(set_option_value),
    "text" => get_option_text / ce_reactions!(set_option_text),
    "index" => get_option_index,
);

/// Der `select` einer `option` (*nearest ancestor select*), bezahlt.
fn option_select(agent: &Agent, host: &WindowHost, option: NodeId) -> Completion<Option<NodeId>> {
    let document = host.document.borrow();
    measure(agent, |work| document.measure_ancestors(option, work))?;
    Ok(document.option_select(option))
}

/// Bezahlt den Text einer `option`.
fn charge_option(agent: &Agent, host: &WindowHost, option: NodeId) -> Completion<()> {
    let document = host.document.borrow();
    let size = measure(agent, |work| document.measure_tree(option, work))?;
    spend_units(agent, size.units)
}

/// `form` an `option`: der Formularbesitzer ihres `select`.
fn get_option_form<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, option) = this_node(agent, scope, call, &HTML_OPTION_ELEMENT)?;
    let owner = match option_select(agent, &host, option)? {
        Some(select) => form_owner(agent, &host, select)?,
        None => None,
    };
    wrap_option(agent, scope, &host, owner)
}

/// `label`: das Attribut `label`, wenn es da ist, sonst der Text.
fn get_option_label<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, option) = this_node(agent, scope, call, &HTML_OPTION_ELEMENT)?;
    let label = match attribute_value(agent, &host, option, "label")? {
        Some(label) => label,
        None => {
            charge_option(agent, &host, option)?;
            host.document.borrow().option_label(option)
        }
    };
    dom_string_value(agent, scope, &label)
}

fn set_option_label<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    set_reflected(agent, scope, call, "label")
}

/// Ein Setter, der das Attribut `name` setzt ([ReflectSetter]).
fn set_reflected<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    name: &str,
) -> Completion<Local<'s>> {
    let (host, option) = this_node(agent, scope, call, &HTML_OPTION_ELEMENT)?;
    require_arguments(agent, call, 1)?;
    let value = to_dom_string(agent, scope, call.arguments[0])?;
    set_attribute_value(agent, scope, &host, option, name, value)?;
    Ok(idl::undefined(agent, scope))
}

fn get_option_selected<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, option) = this_node(agent, scope, call, &HTML_OPTION_ELEMENT)?;
    let selected = host.document.borrow().selectedness(option);
    Ok(boolean(agent, scope, selected))
}

fn set_option_selected<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, option) = this_node(agent, scope, call, &HTML_OPTION_ELEMENT)?;
    require_arguments(agent, call, 1)?;
    let value = idl::to_boolean(agent, call.arguments[0]);
    if let Some(select) = option_select(agent, &host, option)? {
        charge_select(agent, &host, select)?;
    }
    host.document
        .borrow_mut()
        .set_option_selected(option, value);
    host.charge_growth()?;
    Ok(idl::undefined(agent, scope))
}

fn get_option_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, option) = this_node(agent, scope, call, &HTML_OPTION_ELEMENT)?;
    let value = match attribute_value(agent, &host, option, "value")? {
        Some(value) => value,
        None => {
            charge_option(agent, &host, option)?;
            host.document.borrow().html_aware_text(option)
        }
    };
    dom_string_value(agent, scope, &value)
}

fn set_option_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    set_reflected(agent, scope, call, "value")
}

fn get_option_text<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, option) = this_node(agent, scope, call, &HTML_OPTION_ELEMENT)?;
    charge_option(agent, &host, option)?;
    let text = host.document.borrow().html_aware_text(option);
    dom_string_value(agent, scope, &text)
}

fn set_option_text<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, option) = this_node(agent, scope, call, &HTML_OPTION_ELEMENT)?;
    require_arguments(agent, call, 1)?;
    let value = to_dom_string(agent, scope, call.arguments[0])?;
    replace_all(agent, scope, &host, option, value)?;
    Ok(idl::undefined(agent, scope))
}

fn get_option_index<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, option) = this_node(agent, scope, call, &HTML_OPTION_ELEMENT)?;
    if let Some(select) = option_select(agent, &host, option)? {
        charge_select(agent, &host, select)?;
    }
    let index = host.document.borrow().option_index(option);
    let index = u32::try_from(index).unwrap_or(u32::MAX);
    Ok(number(agent, scope, f64::from(index)))
}

/// Die *legacy factory function* `Option`.
pub(crate) static OPTION_FACTORY: Builtin = interface_object("Option", 0, construct_option);

/// `new Option(text, value, defaultSelected, selected)`
fn construct_option<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    require_new_target(agent, call)?;
    let host = window_host(agent)?;
    let argument = |agent: &mut Agent, index: usize| {
        call.arguments
            .get(index)
            .copied()
            .filter(|&value| !is_undefined(agent, value))
    };
    let text = match argument(agent, 0) {
        Some(value) => to_dom_string(agent, scope, value)?,
        None => DomString::default(),
    };
    let value = match argument(agent, 1) {
        Some(value) => Some(to_dom_string(agent, scope, value)?),
        None => None,
    };
    let default_selected = argument(agent, 2).is_some_and(|value| idl::to_boolean(agent, value));
    let selected = argument(agent, 3).is_some_and(|value| idl::to_boolean(agent, value));
    let mut attributes = Vec::new();
    if let Some(value) = value {
        attributes.push(DomAttribute::new(DomString::from("value"), value));
    }
    if default_selected {
        attributes.push(DomAttribute::new(
            DomString::from("selected"),
            DomString::default(),
        ));
    }
    let option = {
        let mut document = host.document.borrow_mut();
        let option =
            document.create_element(Some(Namespace::Html), DomString::from("option"), attributes);
        if !text.is_empty() {
            let text = document.create_text(text);
            document.append(option, text).ok();
        }
        document.set_option_selectedness(option, selected);
        option
    };
    host.charge_growth()?;
    wrap_option(agent, scope, &host, Some(option))
}

// HTMLTextAreaElement

attributes!(TEXT_AREA_OWN:
    "form" => get_textarea_form,
    "type" => get_textarea_type,
    "defaultValue" => get_textarea_default_value / ce_reactions!(set_textarea_default_value),
    "value" => get_textarea_value / set_textarea_value,
    "textLength" => get_text_length,
    "labels" => get_textarea_labels,
    "selectionStart" => get_textarea_selection_start / set_textarea_selection_start,
    "selectionEnd" => get_textarea_selection_end / set_textarea_selection_end,
    "selectionDirection" => get_textarea_selection_direction / set_textarea_selection_direction,
);

/// Die Operationen von `HTMLTextAreaElement`.
pub(crate) static TEXT_AREA_OPERATIONS: [Builtin; 6] = [
    entry("checkValidity", 0, validation::textarea_check),
    entry("reportValidity", 0, validation::textarea_check),
    entry("setCustomValidity", 1, validation::textarea_custom),
    entry("select", 0, textarea_select),
    entry("setRangeText", 1, textarea_set_range_text),
    entry("setSelectionRange", 2, textarea_set_selection_range),
];

fn get_textarea_type<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    this_node(agent, scope, call, &HTML_TEXT_AREA_ELEMENT)?;
    text(agent, scope, "textarea")
}

/// `defaultValue` an `textarea`: der *child text content*.
fn get_textarea_default_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, textarea) = this_node(agent, scope, call, &HTML_TEXT_AREA_ELEMENT)?;
    let value = {
        let document = host.document.borrow();
        measure(agent, |work| document.measure_children(textarea, work))?;
        document.child_text_content(textarea)
    };
    dom_string_value(agent, scope, &value)
}

fn set_textarea_default_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, textarea) = this_node(agent, scope, call, &HTML_TEXT_AREA_ELEMENT)?;
    require_arguments(agent, call, 1)?;
    let value = to_dom_string(agent, scope, call.arguments[0])?;
    replace_all(agent, scope, &host, textarea, value)?;
    Ok(idl::undefined(agent, scope))
}

/// Der *API value* eines `textarea`, bezahlt.
fn textarea_api_value(agent: &Agent, host: &WindowHost, textarea: NodeId) -> Completion<DomString> {
    charge_value(agent, host, textarea)?;
    Ok(host
        .document
        .borrow()
        .textarea_api_value(textarea)
        .unwrap_or_default())
}

fn get_textarea_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, textarea) = this_node(agent, scope, call, &HTML_TEXT_AREA_ELEMENT)?;
    let value = textarea_api_value(agent, &host, textarea)?;
    dom_string_value(agent, scope, &value)
}

fn set_textarea_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, textarea) = this_node(agent, scope, call, &HTML_TEXT_AREA_ELEMENT)?;
    require_arguments(agent, call, 1)?;
    let value = to_dom_string_null_empty(agent, scope, call.arguments[0])?;
    charge_value(agent, &host, textarea)?;
    let old = value_len(&host, textarea);
    spend_units(agent, old.saturating_add(value.len()))?;
    host.document
        .borrow_mut()
        .set_textarea_value(textarea, value);
    charge_data_change(&host, old, value_len(&host, textarea))?;
    Ok(idl::undefined(agent, scope))
}

fn get_text_length<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, textarea) = this_node(agent, scope, call, &HTML_TEXT_AREA_ELEMENT)?;
    let length = textarea_api_value(agent, &host, textarea)?.len();
    let length = u32::try_from(length).unwrap_or(u32::MAX);
    Ok(number(agent, scope, f64::from(length)))
}

// HTMLOutputElement

attributes!(OUTPUT_OWN:
    "form" => get_output_form,
    "type" => get_output_type,
    "defaultValue" => get_output_default_value / ce_reactions!(set_output_default_value),
    "value" => get_output_value / ce_reactions!(set_output_value),
    "labels" => get_output_labels,
);

/// Die Operationen von `HTMLOutputElement`.
pub(crate) static OUTPUT_OPERATIONS: [Builtin; 3] = [
    entry("checkValidity", 0, validation::output_check),
    entry("reportValidity", 0, validation::output_check),
    entry("setCustomValidity", 1, validation::output_custom),
];

fn get_output_type<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    this_node(agent, scope, call, &HTML_OUTPUT_ELEMENT)?;
    text(agent, scope, "output")
}

/// Der *descendant text content* eines `output`, bezahlt.
fn output_text(agent: &Agent, host: &WindowHost, output: NodeId) -> Completion<DomString> {
    let document = host.document.borrow();
    let size = measure(agent, |work| document.measure_tree(output, work))?;
    spend_units(agent, size.units)?;
    Ok(document.descendant_text_content(output))
}

/// Der *default value* eines `output`: der *default value override*,
/// sonst sein Text.
fn output_default_value(agent: &Agent, host: &WindowHost, output: NodeId) -> Completion<DomString> {
    let stored = host
        .document
        .borrow()
        .output_default_override(output)
        .cloned();
    match stored {
        Some(value) => Ok(value),
        None => output_text(agent, host, output),
    }
}

fn get_output_default_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, output) = this_node(agent, scope, call, &HTML_OUTPUT_ELEMENT)?;
    let value = output_default_value(agent, &host, output)?;
    dom_string_value(agent, scope, &value)
}

/// Ohne *default value override* ersetzt `defaultValue` den Inhalt, sonst
/// den *override*.
fn set_output_default_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, output) = this_node(agent, scope, call, &HTML_OUTPUT_ELEMENT)?;
    require_arguments(agent, call, 1)?;
    let value = to_dom_string(agent, scope, call.arguments[0])?;
    let old = host
        .document
        .borrow()
        .output_default_override(output)
        .map(DomString::len);
    match old {
        None => replace_all(agent, scope, &host, output, value)?,
        Some(old) => {
            charge_data_change(&host, old, value.len())?;
            host.document
                .borrow_mut()
                .set_output_default_override(output, Some(value));
        }
    }
    Ok(idl::undefined(agent, scope))
}

fn get_output_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, output) = this_node(agent, scope, call, &HTML_OUTPUT_ELEMENT)?;
    let value = output_text(agent, &host, output)?;
    dom_string_value(agent, scope, &value)
}

/// `value = text`: Der Vorgabewert bleibt als *default value override*,
/// dann ersetzt der Text den Inhalt.
fn set_output_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, output) = this_node(agent, scope, call, &HTML_OUTPUT_ELEMENT)?;
    require_arguments(agent, call, 1)?;
    let value = to_dom_string(agent, scope, call.arguments[0])?;
    let default = output_default_value(agent, &host, output)?;
    let old = host
        .document
        .borrow()
        .output_default_override(output)
        .map_or(0, DomString::len);
    charge_data_change(&host, old, default.len())?;
    host.document
        .borrow_mut()
        .set_output_default_override(output, Some(default));
    replace_all(agent, scope, &host, output, value)?;
    Ok(idl::undefined(agent, scope))
}

// HTMLFieldSetElement, HTMLLegendElement, HTMLObjectElement, HTMLMeterElement, HTMLProgressElement

attributes!(FIELD_SET_OWN:
    "form" => get_fieldset_form,
    "type" => get_fieldset_type,
    "elements" => get_fieldset_elements,
);

/// Die Operationen von `HTMLFieldSetElement`.
pub(crate) static FIELD_SET_OPERATIONS: [Builtin; 3] = [
    entry("checkValidity", 0, validation::fieldset_check),
    entry("reportValidity", 0, validation::fieldset_check),
    entry("setCustomValidity", 1, validation::fieldset_custom),
];

fn get_fieldset_type<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    this_node(agent, scope, call, &HTML_FIELD_SET_ELEMENT)?;
    text(agent, scope, "fieldset")
}

fn get_fieldset_elements<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, fieldset) = this_node(agent, scope, call, &HTML_FIELD_SET_ELEMENT)?;
    collections::collection(
        agent,
        scope,
        &host,
        fieldset,
        Members::Elements(ElementFilter::Listed),
    )
}

attributes!(LEGEND_OWN:
    "form" => get_legend_form,
);

/// `form` an `legend`: das von `fieldset`, wenn das der Elternknoten ist.
fn get_legend_form<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, legend) = this_node(agent, scope, call, &HTML_LEGEND_ELEMENT)?;
    let parent = {
        let document = host.document.borrow();
        document.parent(legend).filter(|&parent| {
            document
                .element(parent)
                .is_some_and(|data| data.is_html("fieldset"))
        })
    };
    let owner = match parent {
        Some(fieldset) => form_owner(agent, &host, fieldset)?,
        None => None,
    };
    wrap_option(agent, scope, &host, owner)
}

attributes!(OBJECT_OWN:
    "form" => get_object_form,
);

/// Die Operationen von `HTMLObjectElement`.
pub(crate) static OBJECT_OPERATIONS: [Builtin; 3] = [
    entry("checkValidity", 0, validation::object_check),
    entry("reportValidity", 0, validation::object_check),
    entry("setCustomValidity", 1, validation::object_custom),
];

// progress und meter

/// Ein Attribut als Zahl nach den *rules for parsing floating-point number
/// values*; `None` ohne das Attribut oder bei einem Fehler.
fn float_attribute(
    agent: &Agent,
    host: &WindowHost,
    node: NodeId,
    name: &str,
) -> Completion<Option<f64>> {
    Ok(attribute_value(agent, host, node, name)?
        .and_then(|value| mb_dom::input::parse_float(&value)))
}

/// Der Setter eines spiegelnden Attributs vom Typ `double`; `positive`
/// für *limited to only positive numbers*.
fn set_float_attribute<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    interface: &'static mb_js::platform::Interface,
    name: &str,
    positive: bool,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, interface)?;
    require_arguments(agent, call, 1)?;
    let value = idl::to_double(agent, scope, call.arguments[0])?;
    if !positive || value > 0.0 {
        let text = mb_dom::input::float_to_string(value);
        set_attribute_value(
            agent,
            scope,
            &host,
            node,
            name,
            DomString::from(text.as_str()),
        )?;
    }
    Ok(idl::undefined(agent, scope))
}

/// Setter für Attribute vom Typ `double`.
macro_rules! float_setters {
    ($($name:ident = ($interface:ident, $attribute:literal, $positive:literal);)*) => {$(
        fn $name<'s>(
            agent: &mut Agent,
            scope: &'s Scope,
            call: &BuiltinCall<'_, '_>,
        ) -> Completion<Local<'s>> {
            set_float_attribute(agent, scope, call, &$interface, $attribute, $positive)
        }
    )*};
}

float_setters! {
    set_progress_value = (HTML_PROGRESS_ELEMENT, "value", false);
    set_progress_max = (HTML_PROGRESS_ELEMENT, "max", true);
    set_meter_value = (HTML_METER_ELEMENT, "value", false);
    set_meter_min = (HTML_METER_ELEMENT, "min", false);
    set_meter_max = (HTML_METER_ELEMENT, "max", false);
    set_meter_low = (HTML_METER_ELEMENT, "low", false);
    set_meter_high = (HTML_METER_ELEMENT, "high", false);
    set_meter_optimum = (HTML_METER_ELEMENT, "optimum", false);
}

/// Der Fortschritt einer `progress`: *current value* und *maximum value*,
/// `None` für einen *indeterminate progress bar* (ohne `value`).
fn progress_state(
    agent: &Agent,
    host: &WindowHost,
    progress: NodeId,
) -> Completion<(Option<f64>, f64)> {
    let maximum = float_attribute(agent, host, progress, "max")?
        .filter(|max| *max > 0.0)
        .unwrap_or(1.0);
    let Some(value) = attribute_value(agent, host, progress, "value")? else {
        return Ok((None, maximum));
    };
    let value = mb_dom::input::parse_float(&value)
        .filter(|value| *value > 0.0)
        .unwrap_or(0.0);
    Ok((Some(value.min(maximum)), maximum))
}

/// `value` einer `progress`: 0 ohne Fortschritt, sonst *current value*.
fn get_progress_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, progress) = this_node(agent, scope, call, &HTML_PROGRESS_ELEMENT)?;
    let (current, _) = progress_state(agent, &host, progress)?;
    Ok(number(agent, scope, current.unwrap_or(0.0)))
}

/// `max` einer `progress`: das Attribut, wenn es eine Zahl über 0 ist,
/// sonst 1.
fn get_progress_max<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, progress) = this_node(agent, scope, call, &HTML_PROGRESS_ELEMENT)?;
    let max = float_attribute(agent, &host, progress, "max")?
        .filter(|max| *max > 0.0)
        .unwrap_or(1.0);
    Ok(number(agent, scope, max))
}

/// `position` einer `progress`: −1 ohne Fortschritt, sonst *current
/// value* durch *maximum value*.
fn get_progress_position<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, progress) = this_node(agent, scope, call, &HTML_PROGRESS_ELEMENT)?;
    let position = match progress_state(agent, &host, progress)? {
        (Some(current), maximum) => current / maximum,
        (None, _) => -1.0,
    };
    Ok(number(agent, scope, position))
}

/// Die Werte einer `meter`, alle so beschnitten, dass *minimum value* ≤
/// *low boundary* ≤ *high boundary* ≤ *maximum value* und Wert wie
/// *optimum point* dazwischen liegen.
struct Gauge {
    min: f64,
    max: f64,
    value: f64,
    low: f64,
    high: f64,
    optimum: f64,
}

/// [`Gauge`] einer `meter`.
fn meter_gauge(agent: &Agent, host: &WindowHost, meter: NodeId) -> Completion<Gauge> {
    let min = float_attribute(agent, host, meter, "min")?.unwrap_or(0.0);
    let max = float_attribute(agent, host, meter, "max")?
        .unwrap_or(1.0)
        .max(min);
    let clamp = |candidate: f64, low: f64| candidate.max(low).min(max);
    let value = clamp(
        float_attribute(agent, host, meter, "value")?.unwrap_or(0.0),
        min,
    );
    let low = clamp(
        float_attribute(agent, host, meter, "low")?.unwrap_or(min),
        min,
    );
    let high = clamp(
        float_attribute(agent, host, meter, "high")?.unwrap_or(max),
        low,
    );
    let optimum = clamp(
        float_attribute(agent, host, meter, "optimum")?.unwrap_or((min + max) / 2.0),
        min,
    );
    Ok(Gauge {
        min,
        max,
        value,
        low,
        high,
        optimum,
    })
}

/// Getter für die Werte einer `meter`.
macro_rules! meter_getters {
    ($($name:ident = $field:ident;)*) => {$(
        fn $name<'s>(
            agent: &mut Agent,
            scope: &'s Scope,
            call: &BuiltinCall<'_, '_>,
        ) -> Completion<Local<'s>> {
            let (host, meter) = this_node(agent, scope, call, &HTML_METER_ELEMENT)?;
            let gauge = meter_gauge(agent, &host, meter)?;
            Ok(number(agent, scope, gauge.$field))
        }
    )*};
}

meter_getters! {
    get_meter_value = value;
    get_meter_min = min;
    get_meter_max = max;
    get_meter_low = low;
    get_meter_high = high;
    get_meter_optimum = optimum;
}

attributes!(METER_OWN:
    "value" => get_meter_value / ce_reactions!(set_meter_value),
    "min" => get_meter_min / ce_reactions!(set_meter_min),
    "max" => get_meter_max / ce_reactions!(set_meter_max),
    "low" => get_meter_low / ce_reactions!(set_meter_low),
    "high" => get_meter_high / ce_reactions!(set_meter_high),
    "optimum" => get_meter_optimum / ce_reactions!(set_meter_optimum),
    "labels" => get_meter_labels,
);

attributes!(PROGRESS_OWN:
    "value" => get_progress_value / ce_reactions!(set_progress_value),
    "max" => get_progress_max / ce_reactions!(set_progress_max),
    "position" => get_progress_position,
    "labels" => get_progress_labels,
);
