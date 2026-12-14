//! Nachrichten zwischen Fenstern (HTML, Abschnitt 9.3, *cross-document
//! messaging*): die Herkunft eines Fensters, das Ziel aus `targetOrigin`
//! und die Task, die eine Nachricht von `postMessage` zustellt
//! ([`crate::bindings::messaging`]).
//!
//! Die Herkunft eines Fensters folgt aus der URL seines Dokuments
//! ([`window_origin`]): `about:blank` und `about:srcdoc` erben die des
//! Elternfensters, ganz oben sind sie opak. Alle lokalen Dateien haben
//! dieselbe Herkunft, wie beim Laden von Frames
//! ([`super::frames`]); sie serialisiert wie jede opake als `null`, wie in
//! Firefox.
//!
//! Eine Nachricht wartet serialisiert in der Warteschlange
//! ([`super::host::Task::Message`]) und hält dort Handles des Heaps. Kommt
//! sie nicht an, weil das Fenster keinen Browsing-Kontext mehr hat oder
//! seine Herkunft nicht zum Ziel passt, gibt die Task sie frei.

#![forbid(unsafe_code)]

use std::rc::Rc;

use mb_js::agent::{Abrupt, Agent, Completion};
use mb_js::heap::Scope;
use mb_js::platform::{Serialized, structured_deserialize, throw_dom_exception};
use mb_js::realm::RealmId;
use mb_url::{Origin, Url};

use super::MAX_MESSAGE_BYTES;
use super::host::{Task, WindowHost};
use super::windows::WindowState;
use crate::bindings::event;
use crate::bindings::event_target::dispatch;
use crate::bindings::messaging::create_message_event;
use crate::bindings::null;

/// Die Herkunft eines Fensters oder das Ziel einer Nachricht.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum WindowOrigin {
    /// Ein Tupel aus Schema, Host und Port.
    Tuple(Origin),
    /// Die gemeinsame Herkunft aller lokalen Dateien.
    File,
    /// Die opake Herkunft des Fensters mit dieser Nummer, etwa eines
    /// `about:blank` ganz oben.
    Opaque(usize),
    /// Eine neue opake Herkunft aus `targetOrigin`; sie passt zu keinem
    /// Fenster.
    Unique,
}

impl WindowOrigin {
    /// *serialization of an origin*: `null` für die opaken.
    pub(crate) fn serialize(&self) -> String {
        match self {
            WindowOrigin::Tuple(origin) => origin.to_string(),
            WindowOrigin::File | WindowOrigin::Opaque(_) | WindowOrigin::Unique => {
                "null".to_owned()
            }
        }
    }

    /// *same origin*
    pub(crate) fn same(&self, other: &WindowOrigin) -> bool {
        !matches!(self, WindowOrigin::Unique) && self == other
    }
}

/// Die Herkunft des Dokuments von `window`. `about:blank` und
/// `about:srcdoc` erben sie vom Elternfenster, ganz oben sind sie opak.
pub(crate) fn window_origin(host: &WindowHost, window: &WindowState) -> WindowOrigin {
    let mut url = window.url();
    let mut id = window.id;
    let mut parent = window.parent;
    while url.scheme() == "about" {
        let Some(next) = parent.and_then(|parent| host.window(parent)) else {
            return WindowOrigin::Opaque(id);
        };
        url = next.url();
        id = next.id;
        parent = next.parent;
    }
    match url_origin(&url) {
        WindowOrigin::Unique => WindowOrigin::Opaque(id),
        origin => origin,
    }
}

/// Die Herkunft einer URL; opake sind [`WindowOrigin::Unique`].
fn url_origin(url: &Url) -> WindowOrigin {
    if url.scheme() == "file" {
        return WindowOrigin::File;
    }
    match url.origin() {
        origin @ Origin::Tuple { .. } => WindowOrigin::Tuple(origin),
        Origin::Opaque(_) => WindowOrigin::Unique,
    }
}

/// Das Ziel aus `targetOrigin` (*window post message steps*, Schritte 4
/// und 5): `None` für `*`, die Herkunft von `incumbent` für `/`, sonst die
/// Herkunft der URL. Ist es keine URL, kommt `Err`.
pub(crate) fn target_origin(
    host: &WindowHost,
    incumbent: &WindowState,
    value: &str,
) -> Result<Option<WindowOrigin>, ()> {
    match value {
        "*" => Ok(None),
        "/" => Ok(Some(window_origin(host, incumbent))),
        _ => {
            let url = Url::parse(value, None).map_err(|_| ())?;
            Ok(Some(url_origin(&url)))
        }
    }
}

/// Eine Nachricht für das Fenster `window` (*window post message steps*,
/// Schritt 8): `origin` ist die serialisierte Herkunft des Absenders,
/// `source` sein Realm, `target` das Ziel. Ein Fenster ohne
/// Browsing-Kontext bekommt nichts. Belegen die wartenden Nachrichten mehr
/// als [`MAX_MESSAGE_BYTES`], wirft das einen DataCloneError aus `realm`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn queue_message(
    agent: &mut Agent,
    scope: &Scope,
    realm: RealmId,
    host: &WindowHost,
    window: &WindowState,
    message: Serialized,
    origin: String,
    source: RealmId,
    target: Option<WindowOrigin>,
) -> Completion<()> {
    if !window.is_active() {
        message.release(agent);
        return Ok(());
    }
    let bytes = message
        .size()
        .saturating_add(size_of::<Task>())
        .saturating_add(origin.len());
    let total = host.message_bytes.get().saturating_add(bytes);
    if total > MAX_MESSAGE_BYTES {
        message.release(agent);
        return Err(throw_dom_exception(
            agent,
            scope,
            realm,
            "DataCloneError",
            "Die wartenden Nachrichten belegen zu viel Speicher.",
        ));
    }
    host.message_bytes.set(total);
    host.state.borrow_mut().queue(Task::Message {
        window: window.id,
        message,
        origin,
        source,
        target,
        bytes,
    });
    Ok(())
}

/// Die Task einer Nachricht ist aus der Warteschlange: Ihre Bytes zählen
/// nicht mehr.
pub(super) fn dequeued(host: &WindowHost, bytes: usize) {
    host.message_bytes
        .set(host.message_bytes.get().saturating_sub(bytes));
}

/// Ob eine Nachricht mit dem Ziel `target` an `window` geht (Schritt 8.1):
/// Das Fenster hat einen Browsing-Kontext, und das Ziel ist `*` oder hat
/// dieselbe Herkunft wie sein Dokument.
pub(super) fn accepts(
    host: &WindowHost,
    window: &WindowState,
    target: Option<&WindowOrigin>,
) -> bool {
    window.is_active() && target.is_none_or(|target| target.same(&window_origin(host, window)))
}

/// Stellt eine Nachricht zu (Schritte 8.2 bis 8.7): deserialisiert sie im
/// Realm des Fensters und feuert `message` an ihm, mit `origin` und dem
/// `WindowProxy` des Absenders als `source`. Wirft das Deserialisieren,
/// kommt stattdessen `messageerror` ohne Daten.
pub(super) fn deliver(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    window: &WindowState,
    message: Serialized,
    origin: &str,
    source: RealmId,
) -> Completion<()> {
    let realm = window.realm;
    let source = agent.global_this(scope, source);
    let (event_type, data) = match structured_deserialize(agent, scope, message, realm) {
        Ok(data) => ("message", data),
        Err(Abrupt::Throw) => {
            agent.take_exception(scope);
            ("messageerror", null(agent, scope))
        }
        Err(abrupt) => return Err(abrupt),
    };
    let (message_event, record) =
        create_message_event(agent, scope, realm, event_type, data, origin, source)?;
    event::set_trusted(agent, record);
    let target = agent.global_this(scope, realm);
    dispatch(agent, scope, host, message_event, target, false)?;
    Ok(())
}
