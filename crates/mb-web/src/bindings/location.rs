//! `Location` (HTML, Abschnitt 7.2.4) und `location` an Fenster und
//! Dokument:
//!
//! ```webidl
//! [Exposed=Window]
//! interface Location {
//!   [LegacyUnforgeable] stringifier attribute USVString href;
//!   [LegacyUnforgeable] readonly attribute USVString origin;
//!   [LegacyUnforgeable] attribute USVString protocol;
//!   [LegacyUnforgeable] attribute USVString host;
//!   [LegacyUnforgeable] attribute USVString hostname;
//!   [LegacyUnforgeable] attribute USVString port;
//!   [LegacyUnforgeable] attribute USVString pathname;
//!   [LegacyUnforgeable] attribute USVString search;
//!   [LegacyUnforgeable] attribute USVString hash;
//!
//!   [LegacyUnforgeable] undefined assign(USVString url);
//!   [LegacyUnforgeable] undefined replace(USVString url);
//!   [LegacyUnforgeable] undefined reload();
//!
//!   [LegacyUnforgeable, SameObject] readonly attribute DOMStringList ancestorOrigins;
//! };
//! partial interface Window {
//!   [PutForwards=href, LegacyUnforgeable] readonly attribute Location location;
//! };
//! partial interface Document {
//!   [PutForwards=href, LegacyUnforgeable] readonly attribute Location? location;
//! };
//! ```
//!
//! Die Teile der URL liest jeder Getter aus der URL des Dokuments. Die
//! Setter, `assign()`, `replace()` und `reload()` navigieren das Fenster
//! (*Location-object navigate*, [`crate::script::navigate`]); die
//! Navigation geht vom Dokument des Skripts aus, das sie verlangt
//! (*incumbent*). Solange das Dokument nicht fertig geladen ist, ersetzt
//! sie den Eintrag im Verlauf. Beim Sprung zu einem Fragment desselben
//! Dokuments (*navigate to a fragment*) ändert sich die URL des Dokuments
//! sofort, und hat sich das Fragment geändert, kommt in einer Task
//! `hashchange`. Ohne Traversierung des Verlaufs gibt es kein `popstate`,
//! ohne Layout kein Scrollen zum Fragment.
//!
//! Jedes Fenster hat sein eigenes `Location`-Objekt in seinem Realm, für
//! die URL seines Dokuments.
//!
//! Abweichungen: Die Operationen und `toString` stehen am Prototyp statt
//! als [LegacyUnforgeable] am Objekt, denn die Plattform kennt das nur für
//! Attribute; `valueOf` und `@@toPrimitive` am Objekt fehlen ebenso wie
//! `ancestorOrigins` (es gibt noch kein `DOMStringList`). Frames anderer
//! Herkunft gibt es noch nicht, also auch keine Prüfungen über Ursprünge
//! hinweg.

#![forbid(unsafe_code)]

use std::rc::Rc;

use mb_dom::NodeId;
use mb_js::agent::{Abrupt, Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::heap::{Local, Scope};
use mb_js::platform::{
    Attribute, Interface, idl, illegal_constructor, this_object, throw_dom_exception,
    throw_type_error,
};
use mb_url::Url;

use super::associated::{Associated, associated, this_associated};
use super::event;
use super::event_target::dispatch;
use super::history;
use super::node::node_of;
use super::ui_events;
use super::window::WINDOW;
use super::{entry, interface_object, require_arguments, str_value};
use crate::script::frames::NavigationTarget;
use crate::script::host::WindowHost;
use crate::script::navigate::{self, HistoryHandling};
use crate::script::windows::{WindowState, window_id};

static OBJECT: Builtin = interface_object("Location", 0, illegal_constructor);

/// Ein Teil der URL.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Href,
    Origin,
    Protocol,
    Host,
    Hostname,
    Port,
    Pathname,
    Search,
    Hash,
}

macro_rules! part_accessors {
    ($($part:ident: $getter:ident, $setter:ident, $get:ident, $set:ident, $get_name:literal, $set_name:literal;)*) => {
        $(
            static $getter: Builtin = entry($get_name, 0, $get);
            static $setter: Builtin = entry($set_name, 1, $set);

            fn $get<'s>(
                agent: &mut Agent,
                scope: &'s Scope,
                call: &BuiltinCall<'_, '_>,
            ) -> Completion<Local<'s>> {
                get_part(agent, scope, call, Part::$part)
            }

            fn $set<'s>(
                agent: &mut Agent,
                scope: &'s Scope,
                call: &BuiltinCall<'_, '_>,
            ) -> Completion<Local<'s>> {
                set_part(agent, scope, call, Part::$part)
            }
        )*
    };
}

part_accessors! {
    Href: HREF_GETTER, HREF_SETTER, get_href, set_href_attribute, "get href", "set href";
    Protocol: PROTOCOL_GETTER, PROTOCOL_SETTER, get_protocol, set_protocol, "get protocol", "set protocol";
    Host: HOST_GETTER, HOST_SETTER, get_host, set_host, "get host", "set host";
    Hostname: HOSTNAME_GETTER, HOSTNAME_SETTER, get_hostname, set_hostname, "get hostname", "set hostname";
    Port: PORT_GETTER, PORT_SETTER, get_port, set_port, "get port", "set port";
    Pathname: PATHNAME_GETTER, PATHNAME_SETTER, get_pathname, set_pathname, "get pathname", "set pathname";
    Search: SEARCH_GETTER, SEARCH_SETTER, get_search, set_search, "get search", "set search";
    Hash: HASH_GETTER, HASH_SETTER, get_hash, set_hash, "get hash", "set hash";
}

static ORIGIN_GETTER: Builtin = entry("get origin", 0, get_origin);

fn get_origin<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    get_part(agent, scope, call, Part::Origin)
}

const fn unforgeable(
    name: &'static str,
    getter: &'static Builtin,
    setter: Option<&'static Builtin>,
) -> Attribute {
    Attribute {
        name,
        getter,
        setter,
        unforgeable: true,
    }
}

static ATTRIBUTES: [Attribute; 9] = [
    unforgeable("href", &HREF_GETTER, Some(&HREF_SETTER)),
    unforgeable("origin", &ORIGIN_GETTER, None),
    unforgeable("protocol", &PROTOCOL_GETTER, Some(&PROTOCOL_SETTER)),
    unforgeable("host", &HOST_GETTER, Some(&HOST_SETTER)),
    unforgeable("hostname", &HOSTNAME_GETTER, Some(&HOSTNAME_SETTER)),
    unforgeable("port", &PORT_GETTER, Some(&PORT_SETTER)),
    unforgeable("pathname", &PATHNAME_GETTER, Some(&PATHNAME_SETTER)),
    unforgeable("search", &SEARCH_GETTER, Some(&SEARCH_SETTER)),
    unforgeable("hash", &HASH_GETTER, Some(&HASH_SETTER)),
];

static OPERATIONS: [Builtin; 4] = [
    entry("assign", 1, assign),
    entry("replace", 1, replace),
    entry("reload", 0, reload),
    entry("toString", 0, get_href),
];

/// Die Schnittstelle `Location`.
pub(crate) static LOCATION: Interface = Interface {
    attributes: &ATTRIBUTES,
    operations: &OPERATIONS,
    ..Interface::new("Location", &OBJECT)
};

/// `location` an Fenster und Dokument, mit [PutForwards=href].
pub(crate) static LOCATION_GETTER: Builtin = entry("get location", 0, get_location);
pub(crate) static LOCATION_SETTER: Builtin = entry("set location", 1, set_location);

/// Das `Location`-Objekt des Fensters mit dem Dokument `document`; es
/// gibt nur eins, am Dokument wie am Fenster.
fn location_object<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    host: &WindowHost,
    document: NodeId,
) -> Completion<Local<'s>> {
    associated(
        agent,
        scope,
        host,
        document,
        Associated::Location,
        &LOCATION,
        &[],
    )
}

fn get_location<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let host = crate::script::host::window_host(agent)?;
    match location_document(agent, scope, call, &host)? {
        Some(document) => location_object(agent, scope, &host, document),
        None => Ok(agent.heap().local(scope, mb_js::value::Value::NULL)),
    }
}

/// Das Dokument, dessen `Location` `this` meint: bei einem Fenster sein
/// Dokument, bei einem Dokument es selbst, wenn es einen Browsing-Kontext
/// hat; sonst `None` (HTML: nur ein *fully active* Dokument hat eins).
fn location_document(
    agent: &mut Agent,
    scope: &Scope,
    call: &BuiltinCall<'_, '_>,
    host: &WindowHost,
) -> Completion<Option<NodeId>> {
    if let Some(node) = node_of(agent, scope, call.this) {
        return Ok(host.has_browsing_context(node).then_some(node));
    }
    let window = this_object(agent, scope, call, &WINDOW)?;
    Ok(window_id(agent, scope, window)
        .and_then(|id| host.window(id))
        .map(|window| window.document()))
}

/// [PutForwards=href]: setzt `href` am `Location`-Objekt.
fn set_location<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    require_arguments(agent, call, 1)?;
    let host = crate::script::host::window_host(agent)?;
    // [PutForwards]: Ist `location` kein Objekt, wirft das einen TypeError.
    let window = location_document(agent, scope, call, &host)?
        .and_then(|document| host.window_of_document(document));
    let Some(window) = window else {
        return Err(throw_type_error(agent));
    };
    let value = call.argument(agent, scope, 0);
    let value = usv_argument(agent, scope, value)?;
    set_href(
        agent,
        scope,
        call,
        &host,
        &window,
        &value,
        HistoryHandling::Auto,
    )?;
    Ok(idl::undefined(agent, scope))
}

/// Ein Argument als `USVString`.
fn usv_argument(agent: &mut Agent, scope: &Scope, value: Local<'_>) -> Completion<String> {
    let value = idl::to_usv_string(agent, scope, value)?;
    let units = idl::string_units_charged(agent, value)?;
    Ok(String::from_utf16_lossy(&units))
}

/// `this` als `Location`, mit dem Host und dem Fenster, zu dem es gehört.
fn this_location(
    agent: &mut Agent,
    scope: &Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<(Rc<WindowHost>, Rc<WindowState>)> {
    let (host, _, document) = this_associated(agent, scope, call, &LOCATION)?;
    match host.window_of_document(document) {
        Some(window) => Ok((host, window)),
        None => Err(throw_type_error(agent)),
    }
}

fn get_part<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    part: Part,
) -> Completion<Local<'s>> {
    let (_, window) = this_location(agent, scope, call)?;
    let text = {
        let url = window.url();
        match part {
            Part::Href => url.href(),
            Part::Origin => url.origin().to_string(),
            Part::Protocol => url.protocol(),
            Part::Host => url.host_string(),
            Part::Hostname => url.hostname(),
            Part::Port => url.port_string(),
            Part::Pathname => url.pathname(),
            Part::Search => url.search(),
            Part::Hash => url.hash(),
        }
    };
    str_value(agent, scope, &text)
}

/// Die Setter: Sie ändern eine Kopie der URL und navigieren zu ihr
/// (*Location-object navigate*). `hash` navigiert nicht, wenn das Fragment
/// gleich bleibt; `protocol` nur zu HTTP(S).
fn set_part<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    part: Part,
) -> Completion<Local<'s>> {
    let (host, window) = this_location(agent, scope, call)?;
    require_arguments(agent, call, 1)?;
    let value = call.argument(agent, scope, 0);
    let value = usv_argument(agent, scope, value)?;
    if part == Part::Href {
        set_href(
            agent,
            scope,
            call,
            &host,
            &window,
            &value,
            HistoryHandling::Auto,
        )?;
        return Ok(idl::undefined(agent, scope));
    }
    let current = window.url();
    let mut copy = current.clone();
    match part {
        Part::Protocol => {
            // Was vor dem ersten „:“ steht, muss ein Schema sein, sonst
            // scheitert das Parsen mit *state override*.
            let scheme = value.split(':').next().unwrap_or_default();
            let valid = scheme
                .chars()
                .next()
                .is_some_and(|first| first.is_ascii_alphabetic())
                && scheme
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
            if !valid {
                return Err(syntax_error(agent, scope, call));
            }
            copy.set_protocol(&value);
            if !matches!(copy.scheme(), "http" | "https") {
                return Ok(idl::undefined(agent, scope));
            }
        }
        Part::Host | Part::Hostname | Part::Pathname if copy.has_opaque_path() => {
            return Ok(idl::undefined(agent, scope));
        }
        Part::Host => copy.set_host(&value),
        Part::Hostname => copy.set_hostname(&value),
        Part::Port if copy.cannot_have_username_password_port() => {
            return Ok(idl::undefined(agent, scope));
        }
        Part::Port => copy.set_port(&value),
        Part::Pathname => copy.set_pathname(&value),
        Part::Search => copy.set_search(&value),
        Part::Hash => {
            // Anders als am URL-Objekt bleibt bei "" ein leeres Fragment.
            let input = value.strip_prefix('#').unwrap_or(&value);
            copy.set_hash(&format!("#{input}"));
            if copy.fragment() == current.fragment() {
                return Ok(idl::undefined(agent, scope));
            }
        }
        Part::Href | Part::Origin => {}
    }
    navigate(
        agent,
        scope,
        call,
        &host,
        &window,
        copy,
        HistoryHandling::Auto,
    )?;
    Ok(idl::undefined(agent, scope))
}

/// `href = value`, `assign(value)` und `replace(value)`: löst `value`
/// gegen die Basis-URL des Dokuments von `window` auf und navigiert; eine
/// ungültige URL wirft *SyntaxError*.
fn set_href(
    agent: &mut Agent,
    scope: &Scope,
    call: &BuiltinCall<'_, '_>,
    host: &Rc<WindowHost>,
    window: &WindowState,
    value: &str,
    history: HistoryHandling,
) -> Completion<()> {
    let base = host.window_base(window);
    let url = Url::parse_with_encoding(value, Some(&base), window.encoding())
        .map_err(|_| syntax_error(agent, scope, call))?;
    navigate(agent, scope, call, host, window, url, history)
}

/// `assign(url)`
fn assign<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    navigate_to_argument(agent, scope, call, HistoryHandling::Auto)
}

/// `replace(url)`: ersetzt den Eintrag im Verlauf.
fn replace<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    navigate_to_argument(agent, scope, call, HistoryHandling::Replace)
}

fn navigate_to_argument<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    history: HistoryHandling,
) -> Completion<Local<'s>> {
    let (host, window) = this_location(agent, scope, call)?;
    require_arguments(agent, call, 1)?;
    let value = call.argument(agent, scope, 0);
    let value = usv_argument(agent, scope, value)?;
    set_href(agent, scope, call, &host, &window, &value, history)?;
    Ok(idl::undefined(agent, scope))
}

/// `reload()`: lädt das Dokument neu ([`navigate::reload`]).
fn reload<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, window) = this_location(agent, scope, call)?;
    navigate::reload(agent, scope, &host, &window)?;
    Ok(idl::undefined(agent, scope))
}

/// *Location-object navigate* im Fenster `window` zu `url`: Die
/// Navigation geht vom Dokument des Skripts aus, das sie verlangt
/// (*incumbent*); solange das Dokument von `window` nicht fertig geladen
/// ist, ersetzt sie den Eintrag im Verlauf.
fn navigate(
    agent: &mut Agent,
    scope: &Scope,
    call: &BuiltinCall<'_, '_>,
    host: &Rc<WindowHost>,
    window: &WindowState,
    url: Url,
    history: HistoryHandling,
) -> Completion<()> {
    let source = host.window_or_top(call.caller_realm.unwrap_or(call.realm));
    let history = if window.completely_loaded.get() {
        history
    } else {
        HistoryHandling::Replace
    };
    navigate::navigate(
        agent,
        scope,
        host,
        window,
        NavigationTarget::Url(url),
        &source,
        history,
    )
}

/// *navigate to a fragment* in `window`: Die URL des Dokuments wird `url`,
/// mit *push* kommt ein Eintrag in den Verlauf; der neue Eintrag hat keinen
/// Zustand, `history.state` wird *null*. Hat sich das Fragment geändert,
/// kommt `hashchange` in einer Task.
pub(crate) fn navigate_to_fragment(
    agent: &mut Agent,
    scope: &Scope,
    host: &WindowHost,
    window: &WindowState,
    url: Url,
    history: HistoryHandling,
) {
    let old = window.url();
    let changed = old.fragment() != url.fragment();
    let new_url = url.serialize(false);
    window.update_url(url);
    history::clear_state(agent, scope, host, window.document());
    if history == HistoryHandling::Push {
        host.history_length
            .set(host.history_length.get().saturating_add(1));
    }
    if changed {
        host.queue_hash_change(window.id, old.serialize(false), new_url);
    }
}

/// Die Task für `hashchange`: ein `HashChangeEvent` des Browsers am
/// Fenster `window`.
pub(crate) fn fire_hash_change(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    window: &WindowState,
    old_url: &str,
    new_url: &str,
) -> Completion<()> {
    let realm = window.realm;
    let (hash_change, record) =
        ui_events::create_hash_change(agent, scope, realm, old_url, new_url)?;
    event::set_trusted(agent, record);
    let target = agent.global_this(scope, realm);
    dispatch(agent, scope, host, hash_change, target, false)?;
    Ok(())
}

fn syntax_error(agent: &mut Agent, scope: &Scope, call: &BuiltinCall<'_, '_>) -> Abrupt {
    throw_dom_exception(
        agent,
        scope,
        call.realm,
        "SyntaxError",
        "Das ist keine gültige URL.",
    )
}
