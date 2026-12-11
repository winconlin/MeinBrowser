//! Was `HTMLIFrameElement` (HTML, Abschnitt 4.8.5) über die gespiegelten
//! Attribute hinaus hat: den Zugang zu seinem Frame.
//!
//! ```webidl
//! partial interface HTMLIFrameElement {
//!   readonly attribute Document? contentDocument;
//!   readonly attribute WindowProxy? contentWindow;
//!   Document? getSVGDocument();
//! };
//! ```
//!
//! Ein `iframe` hat ein Fenster, solange es in einem Dokument mit
//! Browsing-Kontext steckt ([`crate::script::frames`]); sonst sind beide
//! Attribute *null*. Alle Frames haben bisher dieselbe Herkunft wie die
//! Seite, also entfällt die Prüfung, ob das Dokument dieselbe Herkunft hat.
//! SVG-Dokumente lädt kein Frame; `getSVGDocument()` gibt immer *null*.

#![forbid(unsafe_code)]

use std::rc::Rc;

use mb_js::agent::{Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::heap::{Local, Scope};
use mb_js::platform::Attribute;
use mb_js::value::Value;

use super::entry;
use super::html_element::HTML_I_FRAME_ELEMENT;
use super::node::{this_node, wrap};
use crate::script::windows::WindowState;

static CONTENT_DOCUMENT_GETTER: Builtin = entry("get contentDocument", 0, content_document);
static CONTENT_WINDOW_GETTER: Builtin = entry("get contentWindow", 0, content_window);

/// `contentDocument` und `contentWindow`.
pub(crate) static ATTRIBUTES: [Attribute; 2] = [
    Attribute::readonly("contentDocument", &CONTENT_DOCUMENT_GETTER),
    Attribute::readonly("contentWindow", &CONTENT_WINDOW_GETTER),
];

/// `getSVGDocument()`.
pub(crate) static OPERATIONS: [Builtin; 1] = [entry("getSVGDocument", 0, get_svg_document)];

/// Das Fenster des `iframe` `this` (*content navigable*), wenn es eins hat.
fn content_navigable(
    agent: &mut Agent,
    scope: &Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<(Rc<crate::script::host::WindowHost>, Option<Rc<WindowState>>)> {
    let (host, node) = this_node(agent, scope, call, &HTML_I_FRAME_ELEMENT)?;
    let id = host.frames.borrow().get(&node).copied();
    let window = id
        .and_then(|id| host.window(id))
        .filter(|window| window.is_active());
    Ok((host, window))
}

/// Der Getter von `contentDocument`: das Dokument des Frames (*content
/// document*).
fn content_document<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, window) = content_navigable(agent, scope, call)?;
    match window {
        Some(window) => wrap(agent, scope, &host, window.document()),
        None => Ok(agent.heap().local(scope, Value::NULL)),
    }
}

/// Der Getter von `contentWindow`: der `WindowProxy` des Frames.
fn content_window<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (_, window) = content_navigable(agent, scope, call)?;
    match window {
        Some(window) => Ok(agent.global_this(scope, window.realm)),
        None => Ok(agent.heap().local(scope, Value::NULL)),
    }
}

/// `getSVGDocument()`: *null*, weil kein Frame ein SVG-Dokument zeigt.
fn get_svg_document<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    this_node(agent, scope, call, &HTML_I_FRAME_ELEMENT)?;
    Ok(agent.heap().local(scope, Value::NULL))
}
