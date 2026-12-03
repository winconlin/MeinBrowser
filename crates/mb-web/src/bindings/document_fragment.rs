//! `DocumentFragment` (DOM Standard, Abschnitt 4.7), soweit es der erste
//! Teil von Schritt 17d braucht:
//!
//! ```webidl
//! [Exposed=Window]
//! interface DocumentFragment : Node {
//!   constructor();
//! };
//! ```
//!
//! `getElementById` und die Suche mit Selektoren kommen mit dem zweiten
//! Teil.

#![forbid(unsafe_code)]

use mb_js::agent::{Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::heap::{Local, Scope};
use mb_js::platform::{Interface, require_new_target};

use super::node::{NODE, wrap_new};
use super::{charge_new_node, interface_object};
use crate::script::host::window_host;

static OBJECT: Builtin = interface_object("DocumentFragment", 0, construct);

/// Die Schnittstelle `DocumentFragment`.
pub(crate) static DOCUMENT_FRAGMENT: Interface = Interface {
    parent: Some(&NODE),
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
    charge_new_node(&host, 0)?;
    let node = host.document.borrow_mut().create_fragment();
    wrap_new(agent, scope, call, &host, &DOCUMENT_FRAGMENT, node)
}
