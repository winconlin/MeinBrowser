//! Begrenztes Fetch-Profil für lokale Testseiten. GET mit String-URL.
//! Die Antwort liegt vor der Rückgabe vor, Promise-Reaktionen laufen als Jobs.
use super::{
    boolean, entry, interface_object, number, str_value, to_dom_string, window::this_window,
};
use mb_js::{
    agent::{Agent, Completion},
    builtin::{Builtin, BuiltinCall},
    heap::{Local, Scope},
    platform::{
        Attribute, Interface, create_platform_object, idl, illegal_constructor, set_slot, slot,
        this_object, throw_type_error,
    },
};

static OBJECT: Builtin = interface_object("Response", 0, illegal_constructor);
static STATUS: Builtin = entry("get status", 0, status);
static OK: Builtin = entry("get ok", 0, ok);
static URL: Builtin = entry("get url", 0, url);
static USED: Builtin = entry("get bodyUsed", 0, used);
static REDIRECTED: Builtin = entry("get redirected", 0, redirected);
static ATTRIBUTES: [Attribute; 5] = [
    Attribute::readonly("status", &STATUS),
    Attribute::readonly("ok", &OK),
    Attribute::readonly("url", &URL),
    Attribute::readonly("bodyUsed", &USED),
    Attribute::readonly("redirected", &REDIRECTED),
];
static METHODS: [Builtin; 2] = [entry("text", 0, text), entry("json", 0, json)];
pub(crate) static RESPONSE: Interface = Interface {
    attributes: &ATTRIBUTES,
    operations: &METHODS,
    ..Interface::new("Response", &OBJECT)
};

pub(super) fn fetch<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let result = request(agent, scope, call);
    agent.host_promise(scope, call.realm, result)
}
fn request<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, window) = this_window(agent, scope, call)?;
    if call.arguments.is_empty()
        || call
            .arguments
            .get(1)
            .is_some_and(|v| !agent.heap().get(*v).is_undefined())
    {
        return Err(throw_type_error(agent));
    }
    let source = to_dom_string(agent, scope, call.arguments[0])?.to_string_lossy();
    if !window.is_active() || source.len() > 8192 {
        return Err(throw_type_error(agent));
    }
    let target = mb_url::Url::parse(&source, Some(&host.window_base(&window)))
        .map_err(|_| throw_type_error(agent))?;
    if target.origin() != window.url().origin() || target.includes_credentials() {
        return Err(throw_type_error(agent));
    }
    agent.spend_host_steps(1000)?;
    let (final_url, status, body) = host
        .request
        .borrow_mut()
        .as_mut()
        .and_then(|get| get(&target))
        .ok_or_else(|| throw_type_error(agent))?;
    agent.spend_host_steps(body.len() as u64)?;
    let body = body.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&body);
    let data = str_value(agent, scope, &String::from_utf8_lossy(body))?;
    let address = final_url.serialize(true);
    // Drei interne Plätze. Das Vorzeichen des HTTP-Status merkt sich die Weiterleitung.
    let code = f64::from(status);
    let fields = [
        number(
            agent,
            scope,
            if address != target.serialize(true) {
                -code
            } else {
                code
            },
        ),
        str_value(agent, scope, &address)?,
        data,
    ];
    create_platform_object(agent, scope, call.realm, &RESPONSE, &fields)
}
fn code(agent: &mut Agent, scope: &Scope, call: &BuiltinCall<'_, '_>) -> Completion<f64> {
    let object = this_object(agent, scope, call, &RESPONSE)?;
    Ok(agent
        .heap()
        .get(slot(agent, scope, object, 0))
        .as_number()
        .expect("HTTP-Status"))
}
fn status<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let status = code(agent, scope, call)?.abs();
    Ok(number(agent, scope, status))
}
fn ok<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let status = code(agent, scope, call)?.abs();
    Ok(boolean(agent, scope, (200.0..300.0).contains(&status)))
}
fn redirected<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let status = code(agent, scope, call)?;
    Ok(boolean(agent, scope, status < 0.0))
}
fn url<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let object = this_object(agent, scope, call, &RESPONSE)?;
    Ok(slot(agent, scope, object, 1))
}
const BODY: usize = 2;
fn used<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let object = this_object(agent, scope, call, &RESPONSE)?;
    Ok(boolean(
        agent,
        scope,
        agent
            .heap()
            .get(slot(agent, scope, object, BODY))
            .is_undefined(),
    ))
}
fn consume<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let object = this_object(agent, scope, call, &RESPONSE)?;
    let data = slot(agent, scope, object, BODY);
    if agent.heap().get(data).is_undefined() {
        return Err(throw_type_error(agent));
    }
    set_slot(agent, object, BODY, idl::undefined(agent, scope));
    Ok(data)
}
fn text<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let result = consume(agent, scope, call);
    agent.host_promise(scope, call.realm, result)
}
fn json<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let result = consume(agent, scope, call).and_then(|data| {
        let units = idl::string_units_charged(agent, data)?;
        agent.parse_host_json(scope, call.realm, &units)
    });
    agent.host_promise(scope, call.realm, result)
}
