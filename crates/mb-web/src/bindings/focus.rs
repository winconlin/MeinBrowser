//! Fokus (HTML, Abschnitt 6.6): `focus()` und `blur()` an `HTMLElement`
//! (aus HTMLOrSVGElement), `activeElement` und `hasFocus()` am Dokument:
//!
//! ```webidl
//! interface mixin HTMLOrSVGElement {
//!   undefined focus(optional FocusOptions options = {});
//!   undefined blur();
//! };
//! dictionary FocusOptions {
//!   boolean preventScroll = false;
//!   boolean focusVisible;
//! };
//! partial interface mixin DocumentOrShadowRoot {
//!   readonly attribute Element? activeElement;
//! };
//! partial interface Document {
//!   boolean hasFocus();
//! };
//! ```
//!
//! Fokussiert ist entweder ein Element oder der Viewport des Dokuments
//! ([`mb_dom::Document::focused`]). Was fokussierbar ist, entscheidet
//! [`mb_dom::Document::is_focusable_area`] ohne Layout; ein Shadow Host mit
//! `delegatesFocus` gibt den Fokus an ein Element in seinem Shadow Tree
//! weiter. `activeElement` an Dokument und `ShadowRoot` sieht das
//! fokussierte Element so, wie der eigene Baum es sieht (*retarget*): im
//! Dokument etwa den äußersten Host statt eines Elements darin. Der Fokuswechsel
//! (*focus update steps*) schickt `blur` und `focusout` an das alte
//! Element und `focus` und `focusin` an das neue, jeweils mit dem anderen
//! als `relatedTarget`; `focusout` und `focusin` steigen auf, wie Browser
//! sie nach UI Events schicken. Das Fenster hat immer den Systemfokus:
//! `hasFocus()` ist wahr, und beim ersten Fokus gibt es kein `blur` am
//! Fenster. Ohne Layout gibt es kein Scrollen, `preventScroll` und
//! `focusVisible` werden nur gelesen. SVG- und MathML-Elemente haben noch
//! keine eigene Schnittstelle und damit kein `focus()`.

#![forbid(unsafe_code)]

use std::rc::Rc;

use mb_dom::{NodeId, NodeKind};
use mb_js::agent::{Agent, Completion};
use mb_js::builtin::BuiltinCall;
use mb_js::heap::{Local, Scope};
use mb_js::platform::idl;

use super::document::DOCUMENT;
use super::element::HTML_ELEMENT;
use super::event;
use super::event_target::dispatch;
use super::node::{this_node, wrap_option};
use super::shadow_root::SHADOW_ROOT;
use super::ui_events;
use super::{boolean, measure, null};
use crate::script::host::WindowHost;

/// `focus(options)`: Ist das Element fokussierbar und nicht schon
/// fokussiert, wechselt der Fokus zu ihm. Während das läuft, tut ein
/// weiterer Aufruf am selben Element nichts (*locked for focus*).
pub(crate) fn focus<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &HTML_ELEMENT)?;
    let options = call.argument(agent, scope, 0);
    read_focus_options(agent, scope, options)?;
    if !host.focus_locked.borrow_mut().insert(node) {
        return Ok(idl::undefined(agent, scope));
    }
    let result = focusing_steps(agent, scope, &host, node);
    host.focus_locked.borrow_mut().remove(&node);
    result?;
    Ok(idl::undefined(agent, scope))
}

/// Liest das Wörterbuch `FocusOptions` in der Reihenfolge seiner Mitglieder;
/// die Werte wirken ohne Layout nicht.
fn read_focus_options(agent: &mut Agent, scope: &Scope, options: Local<'_>) -> Completion<()> {
    for name in ["focusVisible", "preventScroll"] {
        if let Some(value) = idl::dictionary_member(agent, scope, options, name)? {
            idl::to_boolean(agent, value);
        }
    }
    Ok(())
}

/// `blur()`: Ist das Element fokussiert, geht der Fokus an den Viewport
/// (*unfocusing steps*). Ein Shadow Host mit `delegatesFocus` gibt dabei
/// den Fokus ab, den ein Element in seinem Shadow Tree hat.
pub(crate) fn blur<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &HTML_ELEMENT)?;
    let Some(focused) = current_focus(agent, &host)? else {
        return Ok(idl::undefined(agent, scope));
    };
    // Die Vorfahren von `focused` hat `current_focus` schon gezählt.
    let old = {
        let document = host.document.borrow();
        match document.shadow_root(node) {
            Some(shadow)
                if document.delegates_focus(node)
                    && document.is_shadow_including_inclusive_ancestor(shadow, focused) =>
            {
                focused
            }
            _ => node,
        }
    };
    if old == focused {
        focus_update(agent, scope, &host, Some(focused), None)?;
    }
    Ok(idl::undefined(agent, scope))
}

/// `activeElement` am Dokument: das fokussierte Element, so wie es das
/// Dokument sieht, sonst `body` oder das Wurzelelement.
pub(crate) fn get_active_element<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, this) = this_node(agent, scope, call, &DOCUMENT)?;
    active_element(agent, scope, &host, this)
}

/// `activeElement` an einem `ShadowRoot`: das fokussierte Element, wenn
/// es in diesem Shadow Tree liegt oder darin Host eines liegt, das den
/// Fokus hat; sonst *null*.
pub(crate) fn get_shadow_active_element<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, this) = this_node(agent, scope, call, &SHADOW_ROOT)?;
    active_element(agent, scope, &host, this)
}

/// *DocumentOrShadowRoot*, `activeElement`: Der Anker des fokussierten
/// Bereichs, *retarget* gegen `this`; liegt er dann nicht in dem Baum, dessen
/// Wurzel `this` ist, *null*. Ist er das Dokument (der Viewport hat den
/// Fokus), sein `body` oder Wurzelelement.
fn active_element<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    host: &Rc<WindowHost>,
    this: NodeId,
) -> Completion<Local<'s>> {
    // Nur das Dokument des Fensters hat einen Fokus; in den anderen ist
    // das Dokument selbst der Kandidat.
    let main = host.document.borrow().document_of(this) == host.document.borrow().root();
    let focused = if main {
        current_focus(agent, host)?
    } else {
        None
    };
    let active = {
        let document = host.document.borrow();
        let candidate = match focused {
            Some(element) => {
                measure(agent, |work| document.measure_ancestors(this, work))?;
                document.retarget(element, Some(this))
            }
            None => document.document_of(this),
        };
        if document.root_of(candidate) != this {
            None
        } else if document.kind(candidate) == Some(NodeKind::Document) {
            document
                .body(candidate)
                .or_else(|| document.document_element(candidate))
        } else {
            Some(candidate)
        }
    };
    wrap_option(agent, scope, host, active)
}

/// `hasFocus()`: Das Dokument des Fensters ist immer sein aktives, und
/// das Fenster hat den Systemfokus. Andere Dokumente haben keinen
/// Browsing-Kontext und nie den Fokus.
pub(crate) fn has_focus<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, this) = this_node(agent, scope, call, &DOCUMENT)?;
    let main = host.document.borrow().root() == this;
    Ok(boolean(agent, scope, main))
}

/// Das fokussierte Element. Ist es nicht mehr fokussierbar, etwa weil es
/// `disabled` oder `hidden` wurde, gilt die *focus fixup rule*: Der
/// Viewport ist fokussiert, ohne Ereignisse.
fn current_focus(agent: &Agent, host: &WindowHost) -> Completion<Option<NodeId>> {
    let Some(element) = host.document.borrow().focused() else {
        return Ok(None);
    };
    {
        let document = host.document.borrow();
        measure(agent, |work| document.measure_ancestors(element, work))?;
    }
    if host.document.borrow().is_focusable_area(element) {
        return Ok(Some(element));
    }
    host.document.borrow_mut().set_focused(None);
    Ok(None)
}

/// *focusing steps* für ein Element: Fokussiert wird das Element selbst
/// oder, für einen Shadow Host mit `delegatesFocus`, sein *focus delegate*
/// ([`mb_dom::Document::focus_target`]). Gibt es keinen oder hat der schon
/// den Fokus, geschieht nichts.
fn focusing_steps(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    target: NodeId,
) -> Completion<()> {
    {
        let document = host.document.borrow();
        measure(agent, |work| document.measure_ancestors(target, work))?;
    }
    let old = current_focus(agent, host)?;
    let new = {
        let document = host.document.borrow();
        measure(agent, |work| document.focus_target(target, old, work))?
    };
    let Some(new) = new else {
        return Ok(());
    };
    if old == Some(new) {
        return Ok(());
    }
    focus_update(agent, scope, host, old, Some(new))
}

/// *focus update steps* ohne Frames: Beide Ketten enden am Dokument, das
/// also wegfällt. Erst verliert das alte Element den Fokus und bekommt
/// `blur` und `focusout`, dann wird das neue fokussiert und bekommt `focus`
/// und `focusin`. Wie in den Browsern ist während `blur` und `focusout`
/// schon der Viewport fokussiert; ein `blur()` dort tut also nichts.
fn focus_update(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    old: Option<NodeId>,
    new: Option<NodeId>,
) -> Completion<()> {
    if let Some(old) = old {
        host.document.borrow_mut().set_focused(None);
        fire_focus_event(agent, scope, host, old, "blur", false, new)?;
        fire_focus_event(agent, scope, host, old, "focusout", true, new)?;
    }
    host.document.borrow_mut().set_focused(new);
    if let Some(new) = new {
        fire_focus_event(agent, scope, host, new, "focus", false, old)?;
        fire_focus_event(agent, scope, host, new, "focusin", true, old)?;
    }
    Ok(())
}

/// *fire a focus event*: ein `FocusEvent` des Browsers mit `related` als
/// `relatedTarget` und dem Fenster als `view`, *composed*.
fn fire_focus_event(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    target: NodeId,
    event_type: &str,
    bubbles: bool,
    related: Option<NodeId>,
) -> Completion<()> {
    // Das Ereignis entsteht im Realm des Ziels, `view` ist sein Fenster.
    let realm = host.node_realm(target);
    let view = match host.browsing_window(target) {
        Some(window) => agent.global_this(scope, window.realm),
        None => null(agent, scope),
    };
    let related = match related {
        Some(related) => wrap_option(agent, scope, host, Some(related))?,
        None => null(agent, scope),
    };
    let (focus_event, record) =
        ui_events::create_focus_event(agent, scope, realm, event_type, bubbles, view, related)?;
    event::update_flags(agent, record, event::COMPOSED, 0);
    event::set_trusted(agent, record);
    let target = wrap_option(agent, scope, host, Some(target))?;
    dispatch(agent, scope, host, focus_event, target, false)?;
    Ok(())
}
