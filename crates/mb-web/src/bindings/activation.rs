//! Aktivierung (DOM, Abschnitt 2.9, *activation behavior*) und `click()`
//! (HTML, Abschnitt 6.4.3), dazu `checked` und `indeterminate` an
//! `HTMLInputElement`:
//!
//! ```webidl
//! partial interface HTMLElement {
//!   undefined click();
//! };
//! partial interface HTMLInputElement {
//!   attribute boolean checked;
//!   attribute boolean indeterminate;
//! };
//! ```
//!
//! Ein `click` als `MouseEvent` aktiviert das Ziel oder, wenn es aufsteigt,
//! den ersten Vorfahren mit Aktivierungsverhalten. Vor den Listenern läuft
//! das *legacy-pre-activation behavior* (Checkbox umschalten, Radio
//! wählen), danach das Aktivierungsverhalten (`input` und `change` an
//! Checkbox und Radio, Links folgen) oder, wurde das Ereignis abgebrochen,
//! das *legacy-canceled-activation behavior*, das den alten Zustand
//! zurückholt. Ein Link navigiert das Fenster, das `target` nennt
//! ([`crate::script::navigate`]); ein neues Browserfenster (`_blank`) und
//! `download` gibt es noch nicht. Schaltflächen
//! zum Absenden feuern `submit` an ihrem Formular, ohne etwas abzuschicken,
//! die zum Zurücksetzen setzen es zurück ([`super::forms`]); `label` und
//! `summary` kommen noch. Die übrigen Schaltflächen haben ein
//! Aktivierungsverhalten, das nichts tut, damit ein Link um sie herum nicht
//! folgt.
//!
//! `click()` schickt ein `MouseEvent` statt eines `PointerEvent`, das es
//! noch nicht gibt.

#![forbid(unsafe_code)]

use std::rc::Rc;

use mb_dom::input::InputKind;
use mb_dom::{Document, Namespace, NodeId};
use mb_js::agent::{Agent, Completion};
use mb_js::builtin::BuiltinCall;
use mb_js::heap::{Local, Scope};
use mb_js::platform::idl;
use mb_url::Url;

use super::element::HTML_ELEMENT;
use super::event;
use super::event_target::{dispatch, fire_event};
use super::forms;
use super::html_element::HTML_INPUT_ELEMENT;
use super::node::{this_node, wrap_option};
use super::ui_events;
use super::{boolean, measure, require_arguments, spend_units};
use crate::script::frames::NavigationTarget;
use crate::script::host::WindowHost;
use crate::script::navigate::{self, Chosen, HistoryHandling};

/// Was ein Element bei der Aktivierung tut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Behavior {
    Checkbox,
    Radio,
    Link,
    /// Eine Schaltfläche zum Absenden (*submit button*).
    Submit,
    /// Eine Schaltfläche zum Zurücksetzen.
    Reset,
    /// Ein Verhalten, das es noch nicht gibt (Dateiauswahl, Farbwahl) oder
    /// das nichts tut (`button`); es hält die Suche nach einem Ziel
    /// trotzdem an.
    Nothing,
}

/// Das Aktivierungsverhalten von `node`, wenn es eins hat.
pub(crate) fn behavior(document: &Document, node: NodeId) -> Option<Behavior> {
    let element = document.element(node)?;
    match element.namespace {
        Some(Namespace::Html) => match element.local_name.as_ascii()? {
            "a" | "area" => Some(Behavior::Link),
            "button" => Some(match forms::button_type(document, node) {
                "submit" => Behavior::Submit,
                "reset" => Behavior::Reset,
                _ => Behavior::Nothing,
            }),
            "input" => match document.input_kind(node)? {
                InputKind::Checkbox => Some(Behavior::Checkbox),
                InputKind::Radio => Some(Behavior::Radio),
                InputKind::Submit | InputKind::Image => Some(Behavior::Submit),
                InputKind::Reset => Some(Behavior::Reset),
                InputKind::Button | InputKind::File | InputKind::Color => Some(Behavior::Nothing),
                _ => None,
            },
            _ => None,
        },
        Some(Namespace::Svg) if element.local_name == *"a" => Some(Behavior::Link),
        _ => None,
    }
}

/// Ein aktiviertes Element mit dem Zustand vor der Aktivierung.
pub(crate) struct Activation {
    node: NodeId,
    behavior: Behavior,
    checked: bool,
    indeterminate: bool,
    /// Beim Radio: das Element der Gruppe, das vorher gewählt war.
    previous: Option<NodeId>,
}

/// *legacy-pre-activation behavior*: Eine Checkbox schaltet um und ist
/// nicht mehr `indeterminate`; ein Radio wird gewählt und merkt sich, wer
/// es vorher war.
pub(crate) fn pre_activation(
    agent: &Agent,
    host: &WindowHost,
    node: NodeId,
    behavior: Behavior,
) -> Completion<Activation> {
    let (checked, indeterminate) = {
        let document = host.document.borrow();
        (document.checkedness(node), document.indeterminate(node))
    };
    let mut previous = None;
    match behavior {
        Behavior::Checkbox => {
            let mut document = host.document.borrow_mut();
            document.set_checkedness(node, !checked);
            document.set_indeterminate(node, false);
        }
        // War das Radio selbst schon gewählt, ist es das vorher gewählte
        // Element seiner Gruppe.
        Behavior::Radio => {
            let other = check_radio(agent, host, node)?;
            previous = if checked { Some(node) } else { other };
        }
        Behavior::Link | Behavior::Submit | Behavior::Reset | Behavior::Nothing => {}
    }
    Ok(Activation {
        node,
        behavior,
        checked,
        indeterminate,
        previous,
    })
}

/// Nach dem Versand: Ohne Abbruch das Aktivierungsverhalten, sonst das
/// *legacy-canceled-activation behavior*.
pub(crate) fn finish(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    activation: &Activation,
    canceled: bool,
) -> Completion<()> {
    let node = activation.node;
    if canceled {
        match activation.behavior {
            Behavior::Checkbox => {
                let mut document = host.document.borrow_mut();
                document.set_checkedness(node, activation.checked);
                document.set_indeterminate(node, activation.indeterminate);
            }
            Behavior::Radio => {
                let group = radio_group(agent, host, node)?;
                match activation
                    .previous
                    .filter(|&previous| previous == node || group.contains(&previous))
                {
                    Some(previous) => {
                        check_radio(agent, host, previous)?;
                    }
                    None => host.document.borrow_mut().set_checkedness(node, false),
                }
            }
            Behavior::Link | Behavior::Submit | Behavior::Reset | Behavior::Nothing => {}
        }
        return Ok(());
    }
    match activation.behavior {
        // *input activation behavior* von Checkbox und Radio.
        Behavior::Checkbox | Behavior::Radio => {
            if !host.document.borrow().is_connected(node) {
                return Ok(());
            }
            let target = wrap_option(agent, scope, host, Some(node))?;
            let realm = host.node_realm(node);
            let (input, record) =
                event::create_event(agent, scope, realm, &event::EVENT, "input", true, false)?;
            event::update_flags(agent, record, event::COMPOSED, 0);
            event::set_trusted(agent, record);
            dispatch(agent, scope, host, input, target, false)?;
            fire_event(agent, scope, host, target, "change", true, false, false)?;
            Ok(())
        }
        Behavior::Link => follow_hyperlink(agent, scope, host, node),
        // Ein Listener kann `type` geändert haben; es gilt der Zustand
        // jetzt.
        Behavior::Submit | Behavior::Reset | Behavior::Nothing => {
            let now = behavior(&host.document.borrow(), node);
            match now {
                Some(behavior @ (Behavior::Submit | Behavior::Reset)) => {
                    form_button(agent, scope, host, node, behavior)
                }
                _ => Ok(()),
            }
        }
    }
}

/// Das Aktivierungsverhalten einer Schaltfläche zum Absenden oder
/// Zurücksetzen: nichts, wenn sie abgeschaltet ist oder kein Formular
/// hat, sonst *submit* oder *reset* ihres Formularbesitzers.
fn form_button(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    node: NodeId,
    behavior: Behavior,
) -> Completion<()> {
    let owner = {
        let document = host.document.borrow();
        measure(agent, |work| document.measure_ancestors(node, work))?;
        if document.is_actually_disabled(node) {
            return Ok(());
        }
        measure(agent, |work| document.form_owner(node, work))?
    };
    let Some(form) = owner else {
        return Ok(());
    };
    if behavior == Behavior::Reset {
        forms::reset_form(agent, scope, host, form)
    } else {
        forms::submit_form(agent, scope, host, form, Some(node), false)
    }
}

/// Die übrigen Radios der Gruppe von `radio`, bezahlt.
fn radio_group(agent: &Agent, host: &WindowHost, radio: NodeId) -> Completion<Vec<NodeId>> {
    let document = host.document.borrow();
    measure(agent, |work| document.radio_group(radio, work))
}

/// Wählt `radio`; die übrigen Radios seiner Gruppe sind dann nicht mehr
/// gewählt. Gibt zurück, welches von ihnen es vorher war.
pub(crate) fn check_radio(
    agent: &Agent,
    host: &WindowHost,
    radio: NodeId,
) -> Completion<Option<NodeId>> {
    let group = radio_group(agent, host, radio)?;
    let mut document = host.document.borrow_mut();
    let previous = group
        .iter()
        .copied()
        .find(|&other| document.checkedness(other));
    document.set_checkedness(radio, true);
    for other in group {
        document.clear_checkedness(other);
    }
    Ok(previous)
}

/// *follow the hyperlink* von `a`, `area` oder SVG-`a`: wählt das Fenster
/// nach `target` (oder dem `target` eines `base`) und navigiert es
/// ([`navigate`]). Ein Link in einem Dokument ohne Browsing-Kontext und
/// ein `area` oder SVG-`a` außerhalb des Dokuments *cannot navigate*; ein
/// neues Fenster gibt es noch nicht.
fn follow_hyperlink(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    node: NodeId,
) -> Completion<()> {
    let Some(window) = host.browsing_window(node) else {
        return Ok(());
    };
    let href = {
        let document = host.document.borrow();
        let Some(element) = document.element(node) else {
            return Ok(());
        };
        // *cannot navigate*: außer `a` nur im Dokument.
        if !element.is_html("a") && !document.is_connected(node) {
            return Ok(());
        }
        element.attribute("href").cloned().or_else(|| {
            (element.namespace == Some(Namespace::Svg))
                .then(|| {
                    element
                        .attributes
                        .iter()
                        .find(|attribute| {
                            attribute.namespace == Some(Namespace::XLink)
                                && attribute.local_name == *"href"
                        })
                        .map(|attribute| attribute.value.clone())
                })
                .flatten()
        })
    };
    let Some(href) = href else {
        return Ok(());
    };
    let target = navigate::element_target(agent, host, node)?;
    spend_units(agent, href.len())?;
    // Der Link löst gegen sein eigenes Dokument auf.
    let base = host.window_base(&window);
    let Ok(url) = Url::parse_with_encoding(&href.to_string_lossy(), Some(&base), window.encoding())
    else {
        return Ok(());
    };
    match navigate::choose_navigable(host, &window, &target) {
        Chosen::Existing(chosen) => navigate::navigate(
            agent,
            scope,
            host,
            &chosen,
            NavigationTarget::Url(url),
            &window,
            HistoryHandling::Auto,
        ),
        Chosen::New => {
            navigate::report_new_window(host, &url);
            Ok(())
        }
    }
}

/// `click()`: An einem deaktivierten Formularsteuerelement oder während
/// eines laufenden `click()` am selben Element geschieht nichts; sonst ein
/// synthetisches `click` (*fire a synthetic pointer event*), das nicht vom
/// Browser stammt.
pub(crate) fn click<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &HTML_ELEMENT)?;
    let disabled = {
        let document = host.document.borrow();
        let control = document.element(node).is_some_and(|element| {
            ["button", "input", "select", "textarea", "fieldset"]
                .iter()
                .any(|name| element.is_html(name))
        });
        if control {
            measure(agent, |work| document.measure_ancestors(node, work))?;
        }
        control && document.is_actually_disabled(node)
    };
    if disabled || !host.clicking.borrow_mut().insert(node) {
        return Ok(idl::undefined(agent, scope));
    }
    let result = fire_synthetic_click(agent, scope, &host, node);
    host.clicking.borrow_mut().remove(&node);
    result?;
    Ok(idl::undefined(agent, scope))
}

fn fire_synthetic_click(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    node: NodeId,
) -> Completion<()> {
    // Das Ereignis entsteht im Realm des Elements; `view` ist das Fenster
    // seines Dokuments, ohne Browsing-Kontext *null*.
    let realm = host.node_realm(node);
    let view = match host.browsing_window(node) {
        Some(window) => agent.global_this(scope, window.realm),
        None => agent.heap().local(scope, mb_js::value::Value::NULL),
    };
    let (click, record) = ui_events::create_mouse_event(agent, scope, realm, "click", view)?;
    event::update_flags(agent, record, event::COMPOSED, 0);
    let target = wrap_option(agent, scope, host, Some(node))?;
    dispatch(agent, scope, host, click, target, false)?;
    Ok(())
}

// checked und indeterminate

/// `checked`: die *checkedness*.
pub(crate) fn get_checked<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &HTML_INPUT_ELEMENT)?;
    let checked = host.document.borrow().checkedness(node);
    Ok(boolean(agent, scope, checked))
}

/// `checked = value`: setzt die *checkedness* und das *dirty checkedness
/// flag*; ein gewähltes Radio nimmt den übrigen seiner Gruppe die Wahl.
pub(crate) fn set_checked<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &HTML_INPUT_ELEMENT)?;
    require_arguments(agent, call, 1)?;
    let value = call.argument(agent, scope, 0);
    let value = idl::to_boolean(agent, value);
    let radio = host.document.borrow().is_input_of_type(node, "radio");
    if value && radio {
        check_radio(agent, &host, node)?;
    } else {
        host.document.borrow_mut().set_checkedness(node, value);
    }
    Ok(idl::undefined(agent, scope))
}

pub(crate) fn get_indeterminate<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &HTML_INPUT_ELEMENT)?;
    let indeterminate = host.document.borrow().indeterminate(node);
    Ok(boolean(agent, scope, indeterminate))
}

pub(crate) fn set_indeterminate<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &HTML_INPUT_ELEMENT)?;
    require_arguments(agent, call, 1)?;
    let value = call.argument(agent, scope, 0);
    let value = idl::to_boolean(agent, value);
    host.document.borrow_mut().set_indeterminate(node, value);
    Ok(idl::undefined(agent, scope))
}
