//! `DocumentFragment` (DOM Standard, Abschnitt 4.7), soweit es der erste
//! Teil von Schritt 17d braucht:
//!
//! ```webidl
//! [Exposed=Window]
//! interface DocumentFragment : Node {
//!   constructor();
//! };
//! DocumentFragment includes ParentNode; // Attribute, siehe `parent_node.rs`
//! ```
//!
//! `getElementById` und die Suche mit Selektoren kommen mit dem zweiten
//! Teil.

#![forbid(unsafe_code)]

use mb_js::agent::{Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::heap::{Local, Scope};
use mb_js::platform::{Attribute, Interface, require_new_target};

use super::interface_object;
use super::node::{NODE, wrap_new};
use super::parent_node;
use crate::script::host::window_host;

static OBJECT: Builtin = interface_object("DocumentFragment", 0, construct);

static ATTRIBUTES: [Attribute; 4] = [
    Attribute::readonly("children", &parent_node::FRAGMENT_CHILDREN),
    Attribute::readonly(
        "firstElementChild",
        &parent_node::FRAGMENT_FIRST_ELEMENT_CHILD,
    ),
    Attribute::readonly(
        "lastElementChild",
        &parent_node::FRAGMENT_LAST_ELEMENT_CHILD,
    ),
    Attribute::readonly(
        "childElementCount",
        &parent_node::FRAGMENT_CHILD_ELEMENT_COUNT,
    ),
];

/// Die Schnittstelle `DocumentFragment`.
pub(crate) static DOCUMENT_FRAGMENT: Interface = Interface {
    parent: Some(&NODE),
    attributes: &ATTRIBUTES,
    ..Interface::new("DocumentFragment", &OBJECT)
};

/// `new DocumentFragment()`: ein leeres Fragment im Dokument des Fensters.
fn construct<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    require_new_target(agent, call)?;
    let host = window_host(agent)?;
    let node = host.document.borrow_mut().create_fragment();
    host.charge_growth()?;
    wrap_new(agent, scope, call, &host, &DOCUMENT_FRAGMENT, node)
}
