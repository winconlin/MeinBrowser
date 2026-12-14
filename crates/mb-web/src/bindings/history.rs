//! `History` (HTML, Abschnitt 7.2.5) und `history` am Fenster:
//!
//! ```webidl
//! enum ScrollRestoration { "auto", "manual" };
//!
//! [Exposed=Window]
//! interface History {
//!   readonly attribute unsigned long length;
//!   attribute ScrollRestoration scrollRestoration;
//!   readonly attribute any state;
//!   undefined go(optional long delta = 0);
//!   undefined back();
//!   undefined forward();
//!   undefined pushState(any data, DOMString unused, optional USVString? url = null);
//!   undefined replaceState(any data, DOMString unused, optional USVString? url = null);
//! };
//! partial interface Window {
//!   readonly attribute History history;
//! };
//! ```
//!
//! Jedes Dokument hat sein eigenes `History`-Objekt im Realm seines
//! Fensters; Platz 1 hält `state`. Der Verlauf selbst ist nur ein Zähler am
//! Host der Seite (`history.length`, [`crate::script::navigate`]): Ein
//! neues Dokument, das einen Eintrag hinzufügt, und `pushState` zählen
//! einen mehr. `pushState` und `replaceState` klonen `data` (*structured
//! clone*) und ändern die URL des Dokuments ohne `hashchange` (*URL and
//! history update steps*). `scrollRestoration` gehört zum aktuellen
//! Eintrag; ein neues Dokument beginnt mit `auto`. Zeigt das Dokument
//! nicht mehr in seinem Fenster, wirft jedes Mitglied einen SecurityError
//! (*fully active*).
//!
//! Abweichungen: Es gibt keine Einträge, zu denen `go`, `back` und
//! `forward` zurückkehren könnten (*traverse the history by a delta*). Weil
//! es nie zurückgeht, gibt es nie Einträge voraus, und `forward()` tut zu
//! Recht nichts; `back()` und `go()` mit negativem `delta` tun nur dann zu
//! Recht nichts, wenn es keinen früheren Eintrag gibt, sonst melden sie es.
//! `go(0)` lädt neu wie `location.reload()`. `popstate` gibt es daher
//! nicht, ebenso wenig die Navigation API.

#![forbid(unsafe_code)]

use std::rc::Rc;

use mb_dom::NodeId;
use mb_js::agent::{Abrupt, Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::heap::{Local, Scope};
use mb_js::platform::idl::{self, Integer};
use mb_js::platform::{
    Attribute, Interface, illegal_constructor, set_slot, slot, structured_deserialize,
    structured_serialize, throw_dom_exception,
};
use mb_url::Url;

use super::associated::{Associated, associated, this_associated};
use super::window::this_window;
use super::{entry, interface_object, null, number, require_arguments, str_value};
use crate::script::ReportKind;
use crate::script::host::WindowHost;
use crate::script::navigate::{self, HistoryHandling};
use crate::script::windows::WindowState;

/// Platz des Objekts für `state`, hinter dem Dokument.
const STATE: usize = 1;

static OBJECT: Builtin = interface_object("History", 0, illegal_constructor);
static LENGTH_GETTER: Builtin = entry("get length", 0, get_length);
static SCROLL_RESTORATION_GETTER: Builtin =
    entry("get scrollRestoration", 0, get_scroll_restoration);
static SCROLL_RESTORATION_SETTER: Builtin =
    entry("set scrollRestoration", 1, set_scroll_restoration);
static STATE_GETTER: Builtin = entry("get state", 0, get_state);

static ATTRIBUTES: [Attribute; 3] = [
    Attribute::readonly("length", &LENGTH_GETTER),
    Attribute::writable(
        "scrollRestoration",
        &SCROLL_RESTORATION_GETTER,
        &SCROLL_RESTORATION_SETTER,
    ),
    Attribute::readonly("state", &STATE_GETTER),
];

static OPERATIONS: [Builtin; 5] = [
    entry("go", 0, go),
    entry("back", 0, back),
    entry("forward", 0, forward),
    entry("pushState", 2, push_state),
    entry("replaceState", 2, replace_state),
];

/// Die Schnittstelle `History`.
pub(crate) static HISTORY: Interface = Interface {
    attributes: &ATTRIBUTES,
    operations: &OPERATIONS,
    ..Interface::new("History", &OBJECT)
};

/// `history` am Fenster.
pub(crate) static HISTORY_GETTER: Builtin = entry("get history", 0, get_history);

/// `history`: das `History`-Objekt des Dokuments im Fenster, beim ersten
/// Mal mit `state` *null*.
fn get_history<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, window) = this_window(agent, scope, call)?;
    let state = null(agent, scope);
    associated(
        agent,
        scope,
        &host,
        window.document(),
        Associated::History,
        &HISTORY,
        &[state],
    )
}

/// *navigate to a fragment*: Der neue Eintrag hat keinen Zustand, also
/// wird `state` des Dokuments `document` *null* (*restore the history
/// object state*). Gibt es sein `History`-Objekt noch nicht, beginnt es
/// ohnehin mit *null*.
pub(crate) fn clear_state(agent: &mut Agent, scope: &Scope, host: &WindowHost, document: NodeId) {
    let history = {
        let associated = host.associated.borrow();
        let Some(handle) = associated.get(&(document, Associated::History)) else {
            return;
        };
        let heap = agent.heap();
        heap.local(scope, heap.get_persistent(handle))
    };
    let state = null(agent, scope);
    set_slot(agent, history, STATE, state);
}

/// `this` als `History`, mit Host, Objekt und dem Fenster seines
/// Dokuments. Zeigt das Fenster das Dokument nicht mehr, wirft das einen
/// SecurityError (*fully active*).
fn this_history<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<(Rc<WindowHost>, Local<'s>, Rc<WindowState>)> {
    let (host, this, document) = this_associated(agent, scope, call, &HISTORY)?;
    let window = host
        .window_of_document(document)
        .filter(|window| window.is_active() && window.document() == document);
    match window {
        Some(window) => Ok((host, this, window)),
        None => Err(security_error(
            agent,
            scope,
            call,
            "Das Dokument ist nicht mehr aktiv.",
        )),
    }
}

fn security_error(
    agent: &mut Agent,
    scope: &Scope,
    call: &BuiltinCall<'_, '_>,
    message: &str,
) -> Abrupt {
    throw_dom_exception(agent, scope, call.realm, "SecurityError", message)
}

fn get_length<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, _, _) = this_history(agent, scope, call)?;
    Ok(number(agent, scope, f64::from(host.history_length.get())))
}

fn get_scroll_restoration<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (_, _, window) = this_history(agent, scope, call)?;
    let mode = if window.manual_scroll_restoration.get() {
        "manual"
    } else {
        "auto"
    };
    str_value(agent, scope, mode)
}

/// Ein Wert außerhalb der Aufzählung `ScrollRestoration` ändert nichts
/// (Web IDL, Attribute mit Aufzählungstyp).
fn set_scroll_restoration<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    require_arguments(agent, call, 1)?;
    let value = call.argument(agent, scope, 0);
    let value = idl::to_dom_string(agent, scope, value)?;
    let units = idl::string_units(agent, value);
    let manual = if units.iter().copied().eq("manual".encode_utf16()) {
        true
    } else if units.iter().copied().eq("auto".encode_utf16()) {
        false
    } else {
        return Ok(idl::undefined(agent, scope));
    };
    let (_, _, window) = this_history(agent, scope, call)?;
    window.manual_scroll_restoration.set(manual);
    Ok(idl::undefined(agent, scope))
}

fn get_state<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (_, this, _) = this_history(agent, scope, call)?;
    Ok(slot(agent, scope, this, STATE))
}

/// `go(delta)`: 0 lädt neu, sonst ginge es im Verlauf um `delta` Einträge
/// weiter.
fn go<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let delta = call.argument(agent, scope, 0);
    let delta = if agent.heap().get(delta).is_undefined() {
        0
    } else {
        idl::to_long(agent, scope, delta, Integer::Wrap)?
    };
    traverse(agent, scope, call, delta)
}

fn back<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    traverse(agent, scope, call, -1)
}

fn forward<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    traverse(agent, scope, call, 1)
}

/// *traverse the history by a delta*: Voraus gibt es nie einen Eintrag,
/// zurück nur, wenn der Verlauf mehr als einen hat; dorthin zu gehen
/// fehlt noch.
fn traverse<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    delta: i32,
) -> Completion<Local<'s>> {
    let (host, _, window) = this_history(agent, scope, call)?;
    if delta == 0 {
        navigate::reload(agent, scope, &host, &window)?;
    } else if delta < 0 && host.history_length.get() > 1 {
        host.report(
            ReportKind::Unsupported,
            format!("Rückkehr im Verlauf um {delta} Einträge"),
        );
    }
    Ok(idl::undefined(agent, scope))
}

fn push_state<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    update_state(agent, scope, call, HistoryHandling::Push)
}

fn replace_state<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    update_state(agent, scope, call, HistoryHandling::Replace)
}

/// *shared history push/replace state steps* und *URL and history update
/// steps*: klont `data`, bestimmt die neue URL, die nur abweichen darf,
/// wo das Dokument seine URL ändern darf, zählt bei *push* einen Eintrag
/// mehr und setzt `state` und die URL des Dokuments.
fn update_state<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    history: HistoryHandling,
) -> Completion<Local<'s>> {
    require_arguments(agent, call, 2)?;
    let data = call.argument(agent, scope, 0);
    let unused = call.argument(agent, scope, 1);
    idl::to_dom_string(agent, scope, unused)?;
    let url = call.argument(agent, scope, 2);
    let url = if idl::is_nullish(agent, url) {
        None
    } else {
        let value = idl::to_usv_string(agent, scope, url)?;
        Some(String::from_utf16_lossy(&idl::string_units_charged(
            agent, value,
        )?))
    };
    let (host, this, window) = this_history(agent, scope, call)?;
    let serialized = structured_serialize(agent, scope, call.realm, data, &[])?;
    let mut new_url = window.url();
    if let Some(url) = url.filter(|url| !url.is_empty()) {
        let base = host.window_base(&window);
        let parsed = Url::parse_with_encoding(&url, Some(&base), window.encoding())
            .ok()
            .filter(|parsed| can_rewrite_url(&new_url, parsed));
        let Some(parsed) = parsed else {
            serialized.release(agent);
            return Err(security_error(
                agent,
                scope,
                call,
                "Das Dokument darf seine URL nicht so ändern.",
            ));
        };
        new_url = parsed;
    }
    let history = if window.is_initial_blank() {
        HistoryHandling::Replace
    } else {
        history
    };
    if history == HistoryHandling::Push {
        host.history_length
            .set(host.history_length.get().saturating_add(1));
    }
    // *restore the history object state*: Wirft das Deserialisieren, ist
    // `state` *null*.
    let state = match structured_deserialize(agent, scope, serialized, window.realm) {
        Ok(state) => state,
        Err(Abrupt::Throw) => {
            agent.take_exception(scope);
            null(agent, scope)
        }
        Err(abrupt) => return Err(abrupt),
    };
    set_slot(agent, this, STATE, state);
    window.update_url(new_url);
    Ok(idl::undefined(agent, scope))
}

/// *can have its URL rewritten*: Schema, Benutzer, Passwort, Host und Port
/// bleiben; bei HTTP(S) dürfen sich Pfad, Anfrage und Fragment ändern, bei
/// `file:` Anfrage und Fragment, sonst nur das Fragment.
fn can_rewrite_url(document: &Url, target: &Url) -> bool {
    if document.scheme() != target.scheme()
        || document.username() != target.username()
        || document.password() != target.password()
        || document.host() != target.host()
        || document.port() != target.port()
    {
        return false;
    }
    if matches!(target.scheme(), "http" | "https") {
        return true;
    }
    if document.path() != target.path() {
        return false;
    }
    target.scheme() == "file" || document.query() == target.query()
}
