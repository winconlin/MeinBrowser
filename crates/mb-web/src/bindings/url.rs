//! `URL` und `URLSearchParams` aus dem URL Standard (Abschnitte 6.1 und
//! 6.2), auf dem Parser aus mb-url.
//!
//! ```webidl
//! [Exposed=*, LegacyWindowAlias=webkitURL]
//! interface URL {
//!   constructor(USVString url, optional USVString base);
//!
//!   static URL? parse(USVString url, optional USVString base);
//!   static boolean canParse(USVString url, optional USVString base);
//!
//!   stringifier attribute USVString href;
//!   readonly attribute USVString origin;
//!            attribute USVString protocol;
//!            attribute USVString username;
//!            attribute USVString password;
//!            attribute USVString host;
//!            attribute USVString hostname;
//!            attribute USVString port;
//!            attribute USVString pathname;
//!            attribute USVString search;
//!   [SameObject] readonly attribute URLSearchParams searchParams;
//!            attribute USVString hash;
//!
//!   USVString toJSON();
//! };
//!
//! [Exposed=*]
//! interface URLSearchParams {
//!   constructor(optional (sequence<sequence<USVString>> or record<USVString, USVString> or USVString) init = "");
//!
//!   readonly attribute unsigned long size;
//!
//!   undefined append(USVString name, USVString value);
//!   undefined delete(USVString name, optional USVString value);
//!   USVString? get(USVString name);
//!   sequence<USVString> getAll(USVString name);
//!   boolean has(USVString name, optional USVString value);
//!   undefined set(USVString name, USVString value);
//!
//!   undefined sort();
//!
//!   iterable<USVString, USVString>;
//!   stringifier;
//! };
//! ```
//!
//! Ein `URL` hält seine URL als Serialisierung am Platz [`HREF`] und sein
//! `URLSearchParams` (*query object*) am Platz [`QUERY_OBJECT`]. Jeder
//! Getter und Setter außer `href` parst die Serialisierung neu. Das ergibt
//! wieder dieselbe URL, denn Parser, Serialisierer und API sind zusammen
//! idempotent (URL Standard, Ziele; mb-url prüft das mit allen URL-Testdaten
//! der WPT). So bleibt die URL im Heap, und kein Verzeichnis des Hosts muss
//! wissen, wann der Collector ein `URL` freigibt.
//!
//! Ein `URLSearchParams` hält seine Liste als Liste von Paaren
//! ([`pair_list`]) am Platz [`LIST`] und sein `URL` (*URL object*) am Platz
//! [`URL_OBJECT`], ohne `URL` *null*. Ändert eine Methode die Liste, schreibt
//! sie die Query des `URL` neu (*update*).
//!
//! `createObjectURL` und `revokeObjectURL` aus der File API fehlen, bis es
//! einen Speicher für Blob-URLs gibt.

use mb_encoding::Encoding;
use mb_js::agent::{Abrupt, Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::heap::{Local, Scope};
use mb_js::key::{PropertyKey, WellKnownSymbol};
use mb_js::operations::{create_array_from_list, get_method};
use mb_js::platform::idl;
use mb_js::platform::{
    Attribute, Interface, create_platform_object, create_platform_object_for, require_new_target,
    set_slot, slot, this_object, throw_type_error,
};
use mb_js::realm::RealmId;
use mb_url::{Url, form_urlencoded};

use super::pair_list::{self, same_string};
use super::{
    boolean, entry, interface_object, is_object, null, number, require_arguments, spend_nodes,
    spend_units, str_value,
};

/// Der Platz eines `URL` mit der Serialisierung seiner URL.
const HREF: usize = 0;
/// Der Platz eines `URL` mit seinem `URLSearchParams`.
const QUERY_OBJECT: usize = 1;
/// Der Platz eines `URLSearchParams` mit seiner Liste.
const LIST: usize = 0;
/// Der Platz eines `URLSearchParams` mit seinem `URL` oder *null*.
const URL_OBJECT: usize = 1;

// Die Teile einer URL für die Getter und Setter.
const PART_HREF: u8 = 0;
const PART_ORIGIN: u8 = 1;
const PART_PROTOCOL: u8 = 2;
const PART_USERNAME: u8 = 3;
const PART_PASSWORD: u8 = 4;
const PART_HOST: u8 = 5;
const PART_HOSTNAME: u8 = 6;
const PART_PORT: u8 = 7;
const PART_PATHNAME: u8 = 8;
const PART_SEARCH: u8 = 9;
const PART_HASH: u8 = 10;

static URL_INTERFACE_OBJECT: Builtin = interface_object("URL", 1, construct_url);
static URL_STATIC_OPERATIONS: [Builtin; 2] = [
    entry("parse", 1, url_parse),
    entry("canParse", 1, url_can_parse),
];

static URL_GETTERS: [Builtin; 12] = [
    entry("get href", 0, get_href),
    entry("get origin", 0, get_part::<PART_ORIGIN>),
    entry("get protocol", 0, get_part::<PART_PROTOCOL>),
    entry("get username", 0, get_part::<PART_USERNAME>),
    entry("get password", 0, get_part::<PART_PASSWORD>),
    entry("get host", 0, get_part::<PART_HOST>),
    entry("get hostname", 0, get_part::<PART_HOSTNAME>),
    entry("get port", 0, get_part::<PART_PORT>),
    entry("get pathname", 0, get_part::<PART_PATHNAME>),
    entry("get search", 0, get_part::<PART_SEARCH>),
    entry("get searchParams", 0, get_search_params),
    entry("get hash", 0, get_part::<PART_HASH>),
];

static URL_SETTERS: [Builtin; 10] = [
    entry("set href", 1, set_part::<PART_HREF>),
    entry("set protocol", 1, set_part::<PART_PROTOCOL>),
    entry("set username", 1, set_part::<PART_USERNAME>),
    entry("set password", 1, set_part::<PART_PASSWORD>),
    entry("set host", 1, set_part::<PART_HOST>),
    entry("set hostname", 1, set_part::<PART_HOSTNAME>),
    entry("set port", 1, set_part::<PART_PORT>),
    entry("set pathname", 1, set_part::<PART_PATHNAME>),
    entry("set search", 1, set_part::<PART_SEARCH>),
    entry("set hash", 1, set_part::<PART_HASH>),
];

static URL_ATTRIBUTES: [Attribute; 12] = [
    Attribute::writable("href", &URL_GETTERS[0], &URL_SETTERS[0]),
    Attribute::readonly("origin", &URL_GETTERS[1]),
    Attribute::writable("protocol", &URL_GETTERS[2], &URL_SETTERS[1]),
    Attribute::writable("username", &URL_GETTERS[3], &URL_SETTERS[2]),
    Attribute::writable("password", &URL_GETTERS[4], &URL_SETTERS[3]),
    Attribute::writable("host", &URL_GETTERS[5], &URL_SETTERS[4]),
    Attribute::writable("hostname", &URL_GETTERS[6], &URL_SETTERS[5]),
    Attribute::writable("port", &URL_GETTERS[7], &URL_SETTERS[6]),
    Attribute::writable("pathname", &URL_GETTERS[8], &URL_SETTERS[7]),
    Attribute::writable("search", &URL_GETTERS[9], &URL_SETTERS[8]),
    Attribute::readonly("searchParams", &URL_GETTERS[10]),
    Attribute::writable("hash", &URL_GETTERS[11], &URL_SETTERS[9]),
];

/// `toJSON()` und `toString()`, der *stringifier*: beide wie der Getter
/// von `href`.
static URL_OPERATIONS: [Builtin; 2] =
    [entry("toJSON", 0, get_href), entry("toString", 0, get_href)];

/// Die Schnittstelle `URL`.
pub(crate) static URL: Interface = Interface {
    attributes: &URL_ATTRIBUTES,
    operations: &URL_OPERATIONS,
    static_operations: &URL_STATIC_OPERATIONS,
    ..Interface::new("URL", &URL_INTERFACE_OBJECT)
};

static URL_SEARCH_PARAMS_OBJECT: Builtin =
    interface_object("URLSearchParams", 0, construct_url_search_params);
static SIZE_GETTER: Builtin = entry("get size", 0, get_size);
static URL_SEARCH_PARAMS_ATTRIBUTES: [Attribute; 1] = [Attribute::readonly("size", &SIZE_GETTER)];
static URL_SEARCH_PARAMS_OPERATIONS: [Builtin; 8] = [
    entry("append", 2, params_append),
    entry("delete", 1, params_delete),
    entry("get", 1, params_get),
    entry("getAll", 1, params_get_all),
    entry("has", 1, params_has),
    entry("set", 2, params_set),
    entry("sort", 0, params_sort),
    entry("toString", 0, params_to_string),
];

/// Die Schnittstelle `URLSearchParams`.
pub(crate) static URL_SEARCH_PARAMS: Interface = Interface {
    attributes: &URL_SEARCH_PARAMS_ATTRIBUTES,
    operations: &URL_SEARCH_PARAMS_OPERATIONS,
    pair_iterable: Some(params_pair),
    ..Interface::new("URLSearchParams", &URL_SEARCH_PARAMS_OBJECT)
};

// Zeichenketten zwischen Heap und Rust

/// Eine Zeichenkette des Heaps ohne einzelne Surrogate (`USVString`) als
/// Rust-String, bezahlt nach ihrer Länge.
fn rust_string(agent: &Agent, value: Local<'_>) -> Completion<String> {
    let units = idl::string_units_charged(agent, value)?;
    Ok(String::from_utf16_lossy(&units))
}

/// Das Argument `index` als `USVString` in Rust.
fn usv_argument(
    agent: &mut Agent,
    scope: &Scope,
    call: &BuiltinCall<'_, '_>,
    index: usize,
) -> Completion<String> {
    let value = call.argument(agent, scope, index);
    let value = idl::to_usv_string(agent, scope, value)?;
    rust_string(agent, value)
}

/// Das optionale Argument `index` als `USVString` in Rust, `None` für
/// *undefined* (WebIDL: „missing“).
fn optional_usv_argument(
    agent: &mut Agent,
    scope: &Scope,
    call: &BuiltinCall<'_, '_>,
    index: usize,
) -> Completion<Option<String>> {
    let value = call.argument(agent, scope, index);
    if agent.heap().get(value).is_undefined() {
        return Ok(None);
    }
    usv_argument(agent, scope, call, index).map(Some)
}

// URL

/// Die URL eines `URL`, neu geparst aus ihrer Serialisierung.
fn url_record(agent: &mut Agent, scope: &Scope, object: Local<'_>) -> Completion<Url> {
    let href = slot(agent, scope, object, HREF);
    let href = rust_string(agent, href)?;
    // Die Serialisierung einer URL lässt sich immer parsen (siehe oben);
    // nur ein `URL`, dessen Konstruktor scheiterte, hat keine.
    Url::parse(&href, None).map_err(|_| throw_type_error(agent))
}

/// Schreibt `url` als Serialisierung in das `URL` `object`.
fn store_url(agent: &mut Agent, scope: &Scope, object: Local<'_>, url: &Url) -> Completion<()> {
    let href = str_value(agent, scope, &url.href())?;
    set_slot(agent, object, HREF, href);
    Ok(())
}

/// Die Paare, die der Parser für `application/x-www-form-urlencoded` aus
/// `input` liest, als Zeichenketten des Heaps.
fn parsed_pairs<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    input: &str,
) -> Completion<Vec<(Local<'s>, Local<'s>)>> {
    spend_units(agent, input.len())?;
    let mut pairs = Vec::new();
    for (name, value) in form_urlencoded::parse_str(input) {
        let name = str_value(agent, scope, &name)?;
        let value = str_value(agent, scope, &value)?;
        pairs.push((name, value));
    }
    Ok(pairs)
}

/// *initialize* ein `URL` `object` mit `url`: die Serialisierung und ein
/// neues `URLSearchParams` aus der Query im Realm `realm`.
fn initialize_url(
    agent: &mut Agent,
    scope: &Scope,
    realm: RealmId,
    object: Local<'_>,
    url: &Url,
) -> Completion<()> {
    store_url(agent, scope, object, url)?;
    let pairs = parsed_pairs(agent, scope, url.query().unwrap_or_default())?;
    let list = pair_list::new_list(agent, scope, pairs.len())?;
    let params = create_platform_object(agent, scope, realm, &URL_SEARCH_PARAMS, &[list, object])?;
    pair_list::replace_pairs(agent, scope, params, LIST, &pairs)?;
    set_slot(agent, object, QUERY_OBJECT, params);
    Ok(())
}

/// Der *API URL parser* für die Argumente `url` und `base` an den Stellen
/// 0 und 1: `None`, wenn eines davon sich nicht parsen lässt.
fn api_parse_arguments(
    agent: &mut Agent,
    scope: &Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Option<Url>> {
    require_arguments(agent, call, 1)?;
    let url = usv_argument(agent, scope, call, 0)?;
    let base = optional_usv_argument(agent, scope, call, 1)?;
    Ok(Url::api_parse(&url, base.as_deref()).ok())
}

/// `new URL(url, base)`
fn construct_url<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    require_new_target(agent, call)?;
    let Some(url) = api_parse_arguments(agent, scope, call)? else {
        return Err(throw_type_error(agent));
    };
    let undefined = idl::undefined(agent, scope);
    let object = create_platform_object_for(agent, scope, call, &URL, &[undefined, undefined])?;
    initialize_url(agent, scope, call.realm, object, &url)?;
    Ok(object)
}

/// `URL.parse(url, base)`: ein neues `URL` oder *null*.
fn url_parse<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let Some(url) = api_parse_arguments(agent, scope, call)? else {
        return Ok(null(agent, scope));
    };
    let undefined = idl::undefined(agent, scope);
    let object = create_platform_object(agent, scope, call.realm, &URL, &[undefined, undefined])?;
    initialize_url(agent, scope, call.realm, object, &url)?;
    Ok(object)
}

/// `URL.canParse(url, base)`
fn url_can_parse<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let parsed = api_parse_arguments(agent, scope, call)?.is_some();
    Ok(boolean(agent, scope, parsed))
}

/// Der Getter von `href`, `toJSON()` und `toString()`: die gespeicherte
/// Serialisierung.
fn get_href<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &URL)?;
    Ok(slot(agent, scope, this, HREF))
}

/// Die Getter der übrigen Teile.
fn get_part<'s, const PART: u8>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &URL)?;
    let url = url_record(agent, scope, this)?;
    let text = match PART {
        PART_ORIGIN => url.origin().to_string(),
        PART_PROTOCOL => url.protocol(),
        PART_USERNAME => url.username().to_owned(),
        PART_PASSWORD => url.password().to_owned(),
        PART_HOST => url.host_string(),
        PART_HOSTNAME => url.hostname(),
        PART_PORT => url.port_string(),
        PART_PATHNAME => url.pathname(),
        PART_SEARCH => url.search(),
        _ => url.hash(),
    };
    str_value(agent, scope, &text)
}

/// `searchParams`: immer dasselbe `URLSearchParams` ([SameObject]).
fn get_search_params<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &URL)?;
    Ok(slot(agent, scope, this, QUERY_OBJECT))
}

/// Die Setter. `href` wirft einen TypeError, wenn sich der Wert nicht
/// parsen lässt. Nach `href` und `search` kommt die Liste des
/// `URLSearchParams` aus der neuen Query; für `search` verlangen die WPT
/// (`url-setters-stripping.any.js`) ausdrücklich die Query, aus der der
/// Parser Tab und Zeilenumbrüche schon entfernt hat, nicht den rohen Wert.
/// Die übrigen Setter ändern die Query nicht.
fn set_part<'s, const PART: u8>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &URL)?;
    require_arguments(agent, call, 1)?;
    let value = usv_argument(agent, scope, call, 0)?;
    let mut url = if PART == PART_HREF {
        let Ok(url) = Url::parse(&value, None) else {
            return Err(throw_type_error(agent));
        };
        url
    } else {
        url_record(agent, scope, this)?
    };
    match PART {
        PART_HREF => {}
        PART_PROTOCOL => url.set_protocol(&value),
        PART_USERNAME => url.set_username(&value),
        PART_PASSWORD => url.set_password(&value),
        PART_HOST => url.set_host(&value),
        PART_HOSTNAME => url.set_hostname(&value),
        PART_PORT => url.set_port(&value),
        PART_PATHNAME => url.set_pathname(&value),
        PART_SEARCH => url.set_search(&value),
        _ => url.set_hash(&value),
    }
    store_url(agent, scope, this, &url)?;
    if PART == PART_HREF || PART == PART_SEARCH {
        let pairs = parsed_pairs(agent, scope, url.query().unwrap_or_default())?;
        let params = slot(agent, scope, this, QUERY_OBJECT);
        pair_list::replace_pairs(agent, scope, params, LIST, &pairs)?;
    }
    Ok(idl::undefined(agent, scope))
}

// URLSearchParams

/// *value pairs to iterate over*: das Paar `index`, `None` dahinter.
fn params_pair<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    params: Local<'_>,
    index: usize,
) -> Completion<Option<(Local<'s>, Local<'s>)>> {
    Ok(pair_list::pair(agent, scope, params, LIST, index))
}

/// Die Paare aus dem Argument `init` des Konstruktors nach der Umwandlung
/// der Union (WebIDL, Abschnitt 3.2.24): ein Objekt mit @@iterator als
/// Folge von Folgen, die je genau zwei Elemente haben müssen, ein anderes
/// Objekt als `record`, alles andere als Zeichenkette ohne `?` am Anfang,
/// geparst. *undefined* ist die Vorgabe, die leere Zeichenkette.
fn init_pairs<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    init: Local<'s>,
) -> Completion<Vec<(Local<'s>, Local<'s>)>> {
    if agent.heap().get(init).is_undefined() {
        return Ok(Vec::new());
    }
    if !is_object(agent, init) {
        let init = idl::to_usv_string(agent, scope, init)?;
        let init = rust_string(agent, init)?;
        return parsed_pairs(agent, scope, init.strip_prefix('?').unwrap_or(&init));
    }
    let key = PropertyKey::Symbol(agent.well_known_symbol(scope, WellKnownSymbol::Iterator));
    let Some(method) = get_method(agent, scope, init, key)? else {
        return idl::to_record(agent, scope, init, idl::to_usv_string, idl::to_usv_string);
    };
    let sequences =
        idl::to_sequence_from_method(agent, scope, init, method, |agent, scope, item| {
            idl::to_sequence(agent, scope, item, idl::to_usv_string)
        })?;
    let mut pairs = Vec::with_capacity(sequences.len());
    for sequence in sequences {
        let [name, value] = sequence.as_slice() else {
            return Err(throw_type_error(agent));
        };
        pairs.push((*name, *value));
    }
    Ok(pairs)
}

/// `new URLSearchParams(init)`
fn construct_url_search_params<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    require_new_target(agent, call)?;
    let init = call.argument(agent, scope, 0);
    let pairs = init_pairs(agent, scope, init)?;
    let list = pair_list::new_list(agent, scope, pairs.len())?;
    let no_url = null(agent, scope);
    let object =
        create_platform_object_for(agent, scope, call, &URL_SEARCH_PARAMS, &[list, no_url])?;
    pair_list::replace_pairs(agent, scope, object, LIST, &pairs)?;
    Ok(object)
}

/// Die Paare eines `URLSearchParams`, bezahlt wie ein Durchlauf.
fn all_pairs<'s>(
    agent: &Agent,
    scope: &'s Scope,
    params: Local<'_>,
) -> Completion<Vec<(Local<'s>, Local<'s>)>> {
    let pairs = pair_list::all_pairs(agent, scope, params, LIST);
    spend_nodes(agent, pairs.len())?;
    Ok(pairs)
}

/// Die Serialisierung der Liste (*application/x-www-form-urlencoded
/// serializer* mit UTF-8). Länger als jede Zeichenkette, die in den Heap
/// passt, darf sie nicht werden; sonst ist der Speicher erschöpft, bevor
/// Rust für sie mehr als den halben Heap belegt.
fn serialize(agent: &Agent, scope: &Scope, params: Local<'_>) -> Completion<String> {
    let limit = agent.heap().limit() / 2;
    let mut output = String::new();
    for (name, value) in all_pairs(agent, scope, params)? {
        let name = rust_string(agent, name)?;
        let value = rust_string(agent, value)?;
        let pair = form_urlencoded::serialize([(name.as_str(), value.as_str())], Encoding::Utf8);
        if !output.is_empty() {
            output.push('&');
        }
        output.push_str(&pair);
        if output.len() > limit {
            return Err(Abrupt::OutOfMemory);
        }
    }
    Ok(output)
}

/// *update*: Gehört die Liste zu einem `URL`, wird ihre Serialisierung
/// dessen Query, eine leere Serialisierung keine Query.
fn update(agent: &mut Agent, scope: &Scope, params: Local<'_>) -> Completion<()> {
    let url_object = slot(agent, scope, params, URL_OBJECT);
    if !is_object(agent, url_object) {
        return Ok(());
    }
    let query = serialize(agent, scope, params)?;
    let mut url = url_record(agent, scope, url_object)?;
    if query.is_empty() {
        url.set_search("");
    } else {
        url.set_query(query);
    }
    store_url(agent, scope, url_object, &url)
}

/// Der `URLSearchParams` von `this` und das erste Argument als `USVString`.
fn this_and_name<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<(Local<'s>, Local<'s>)> {
    let this = this_object(agent, scope, call, &URL_SEARCH_PARAMS)?;
    require_arguments(agent, call, 1)?;
    let name = call.argument(agent, scope, 0);
    let name = idl::to_usv_string(agent, scope, name)?;
    Ok((this, name))
}

/// Das zweite Argument als `USVString`, `None`, wenn es fehlt oder
/// *undefined* ist.
fn optional_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Option<Local<'s>>> {
    let value = call.argument(agent, scope, 1);
    if agent.heap().get(value).is_undefined() {
        return Ok(None);
    }
    idl::to_usv_string(agent, scope, value).map(Some)
}

/// Ob das Paar `(found_name, found_value)` zu `name` und, falls gegeben,
/// `value` passt.
fn matches_pair(
    agent: &Agent,
    (found_name, found_value): (Local<'_>, Local<'_>),
    name: Local<'_>,
    value: Option<Local<'_>>,
) -> bool {
    same_string(agent, found_name, name)
        && value.is_none_or(|value| same_string(agent, found_value, value))
}

/// `size`
fn get_size<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &URL_SEARCH_PARAMS)?;
    let size = pair_list::len(agent, scope, this, LIST);
    // Eine Liste hat höchstens `i32::MAX` Paare (`pair_list`).
    let size = u32::try_from(size).unwrap_or(u32::MAX);
    Ok(number(agent, scope, f64::from(size)))
}

/// `append(name, value)`
fn params_append<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &URL_SEARCH_PARAMS)?;
    require_arguments(agent, call, 2)?;
    let name = call.argument(agent, scope, 0);
    let name = idl::to_usv_string(agent, scope, name)?;
    let value = call.argument(agent, scope, 1);
    let value = idl::to_usv_string(agent, scope, value)?;
    pair_list::push_pair(agent, scope, this, LIST, name, value)?;
    update(agent, scope, this)?;
    Ok(idl::undefined(agent, scope))
}

/// `delete(name, value)`: entfernt alle Paare des Namens, mit Wert nur die
/// mit diesem Wert.
fn params_delete<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (this, name) = this_and_name(agent, scope, call)?;
    let value = optional_value(agent, scope, call)?;
    let pairs = all_pairs(agent, scope, this)?;
    let kept: Vec<_> = pairs
        .into_iter()
        .filter(|&pair| !matches_pair(agent, pair, name, value))
        .collect();
    pair_list::replace_pairs(agent, scope, this, LIST, &kept)?;
    update(agent, scope, this)?;
    Ok(idl::undefined(agent, scope))
}

/// Die Werte der Paare namens `name`.
fn values_named<'s>(
    agent: &Agent,
    scope: &'s Scope,
    this: Local<'_>,
    name: Local<'_>,
) -> Completion<Vec<Local<'s>>> {
    Ok(all_pairs(agent, scope, this)?
        .into_iter()
        .filter(|&(found, _)| same_string(agent, found, name))
        .map(|(_, value)| value)
        .collect())
}

/// `get(name)`: der Wert des ersten Paars des Namens, sonst *null*.
fn params_get<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (this, name) = this_and_name(agent, scope, call)?;
    let values = values_named(agent, scope, this, name)?;
    Ok(values
        .first()
        .copied()
        .unwrap_or_else(|| null(agent, scope)))
}

/// `getAll(name)`
fn params_get_all<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (this, name) = this_and_name(agent, scope, call)?;
    let values = values_named(agent, scope, this, name)?;
    create_array_from_list(agent, scope, call.realm, &values)
}

/// `has(name, value)`
fn params_has<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (this, name) = this_and_name(agent, scope, call)?;
    let value = optional_value(agent, scope, call)?;
    let found = all_pairs(agent, scope, this)?
        .into_iter()
        .any(|pair| matches_pair(agent, pair, name, value));
    Ok(boolean(agent, scope, found))
}

/// `set(name, value)`: ersetzt den Wert des ersten Paars des Namens und
/// entfernt die anderen, sonst hängt es ein Paar an.
fn params_set<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &URL_SEARCH_PARAMS)?;
    require_arguments(agent, call, 2)?;
    let name = call.argument(agent, scope, 0);
    let name = idl::to_usv_string(agent, scope, name)?;
    let value = call.argument(agent, scope, 1);
    let value = idl::to_usv_string(agent, scope, value)?;
    let pairs = all_pairs(agent, scope, this)?;
    if pairs
        .iter()
        .any(|&(found, _)| same_string(agent, found, name))
    {
        let mut replaced = false;
        let mut kept = Vec::with_capacity(pairs.len());
        for (found, old) in pairs {
            if !same_string(agent, found, name) {
                kept.push((found, old));
            } else if !replaced {
                kept.push((found, value));
                replaced = true;
            }
        }
        pair_list::replace_pairs(agent, scope, this, LIST, &kept)?;
    } else {
        pair_list::push_pair(agent, scope, this, LIST, name, value)?;
    }
    update(agent, scope, this)?;
    Ok(idl::undefined(agent, scope))
}

/// `sort()`: sortiert stabil nach den Code-Einheiten der Namen.
fn params_sort<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &URL_SEARCH_PARAMS)?;
    let pairs = all_pairs(agent, scope, this)?;
    let mut keyed = Vec::with_capacity(pairs.len());
    for pair in pairs {
        keyed.push((idl::string_units_charged(agent, pair.0)?, pair));
    }
    // Vergleiche kosten wie ein Durchlauf je Stufe des Sortierens.
    let levels = usize::try_from(keyed.len().max(1).ilog2()).unwrap_or(usize::MAX);
    spend_nodes(agent, keyed.len().saturating_mul(levels.saturating_add(1)))?;
    keyed.sort_by(|left, right| left.0.cmp(&right.0));
    let sorted: Vec<_> = keyed.into_iter().map(|(_, pair)| pair).collect();
    pair_list::replace_pairs(agent, scope, this, LIST, &sorted)?;
    update(agent, scope, this)?;
    Ok(idl::undefined(agent, scope))
}

/// `toString()`, der *stringifier*: die Serialisierung der Liste.
fn params_to_string<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &URL_SEARCH_PARAMS)?;
    let text = serialize(agent, scope, this)?;
    str_value(agent, scope, &text)
}
