//! Tests der Laufzeit für Plattformobjekte mit einer kleinen
//! Testplattform: `Base` ohne Konstruktor, `Derived` mit Konstruktor, ein
//! globales `TestGlobal` über `TestTarget`, `TestList` mit indizierten und
//! benannten Eigenschaften und DOMException.

use std::rc::Rc;

use super::idl::{
    Integer, convert_to_int, scalar_values, to_float, to_long, to_unrestricted_float,
};
use super::*;
use crate::agent::Exception;
use crate::builtin::{Builtin, BuiltinCall};
use crate::heap::Options;
use crate::host::Host;
use crate::script::ScriptError;
use crate::value::{Kind, Value};

/// Die Plätze der Testobjekte.
const KIND: usize = 0;
const LABEL: usize = 1;
const ID: usize = 2;

const fn entry(name: &'static str, length: u32, behaviour: crate::builtin::Behaviour) -> Builtin {
    Builtin {
        name,
        length,
        constructor: false,
        behaviour,
    }
}

static BASE_OBJECT: Builtin = Builtin {
    name: "Base",
    length: 0,
    constructor: true,
    behaviour: illegal_constructor,
};
static KIND_GETTER: Builtin = entry("get kind", 0, kind);
static LABEL_GETTER: Builtin = entry("get label", 0, label);
static LABEL_SETTER: Builtin = entry("set label", 1, set_label);
static ID_GETTER: Builtin = entry("get id", 0, id);
static BASE_ATTRIBUTES: [Attribute; 3] = [
    Attribute::readonly("kind", &KIND_GETTER),
    Attribute::writable("label", &LABEL_GETTER, &LABEL_SETTER),
    Attribute {
        name: "id",
        getter: &ID_GETTER,
        setter: None,
        unforgeable: true,
    },
];
static BASE_OPERATIONS: [Builtin; 2] = [entry("twice", 1, twice), entry("fail", 0, fail)];
static BASE_STATIC: [Builtin; 4] = [
    entry("make", 0, make),
    entry("sum", 1, sum),
    entry("pick", 1, pick),
    entry("pairs", 1, pairs),
];
static COUNT_GETTER: Builtin = entry("get count", 0, count);
static BASE_STATIC_ATTRIBUTES: [Attribute; 1] = [Attribute::readonly("count", &COUNT_GETTER)];
static BASE_CONSTANTS: [Constant; 2] = [
    Constant {
        name: "ONE",
        value: 1.0,
    },
    Constant {
        name: "HALF",
        value: 0.5,
    },
];

static BASE: Interface = Interface {
    constants: &BASE_CONSTANTS,
    attributes: &BASE_ATTRIBUTES,
    operations: &BASE_OPERATIONS,
    static_operations: &BASE_STATIC,
    static_attributes: &BASE_STATIC_ATTRIBUTES,
    ..Interface::new("Base", &BASE_OBJECT)
};

static DERIVED_OBJECT: Builtin = Builtin {
    name: "Derived",
    length: 0,
    constructor: true,
    behaviour: construct_derived,
};
static DERIVED_OPERATIONS: [Builtin; 1] = [entry("describe", 0, describe)];
static TAG_GETTER: Builtin = entry("get tag", 0, describe);
static SIZE_GETTER: Builtin = entry("get size", 0, kind);
static DERIVED_MIXINS: [&[Attribute]; 2] = [
    &[Attribute::readonly("tag", &TAG_GETTER)],
    &[Attribute::readonly("size", &SIZE_GETTER)],
];

static DERIVED: Interface = Interface {
    parent: Some(&BASE),
    operations: &DERIVED_OPERATIONS,
    mixin_attributes: &DERIVED_MIXINS,
    ..Interface::new("Derived", &DERIVED_OBJECT)
};

static TARGET_OBJECT: Builtin = Builtin {
    name: "TestTarget",
    length: 0,
    constructor: true,
    behaviour: illegal_constructor,
};
static TARGET_OPERATIONS: [Builtin; 1] = [entry("ping", 0, ping)];

static TARGET: Interface = Interface {
    operations: &TARGET_OPERATIONS,
    ..Interface::new("TestTarget", &TARGET_OBJECT)
};

static GLOBAL_OBJECT: Builtin = Builtin {
    name: "TestGlobal",
    length: 0,
    constructor: true,
    behaviour: illegal_constructor,
};
static ANSWER_GETTER: Builtin = entry("get answer", 0, answer);
static GLOBAL_ATTRIBUTES: [Attribute; 1] = [Attribute::readonly("answer", &ANSWER_GETTER)];
static GLOBAL_OPERATIONS: [Builtin; 1] = [entry("hello", 0, hello)];
static GREETING_GETTER: Builtin = entry("get greeting", 0, hello);
static GLOBAL_MIXINS: [&[Attribute]; 1] = [&[Attribute::readonly("greeting", &GREETING_GETTER)]];

static GLOBAL: Interface = Interface {
    parent: Some(&TARGET),
    attributes: &GLOBAL_ATTRIBUTES,
    mixin_attributes: &GLOBAL_MIXINS,
    operations: &GLOBAL_OPERATIONS,
    global: true,
    ..Interface::new("TestGlobal", &GLOBAL_OBJECT)
};

fn kind<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &BASE)?;
    Ok(slot(agent, scope, this, KIND))
}

fn label<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &BASE)?;
    Ok(slot(agent, scope, this, LABEL))
}

fn set_label<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &BASE)?;
    let value = call.argument(agent, scope, 0);
    set_slot(agent, this, LABEL, value);
    Ok(idl::undefined(agent, scope))
}

fn id<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &BASE)?;
    Ok(slot(agent, scope, this, ID))
}

/// `long twice(long value)`: die Umwandlung ohne erweiterte Attribute.
fn twice<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    this_object(agent, scope, call, &BASE)?;
    let value = call.argument(agent, scope, 0);
    let value = to_long(agent, scope, value, Integer::Wrap)?;
    Ok(agent
        .heap()
        .local(scope, Value::number(f64::from(value) * 2.0)))
}

fn fail<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    this_object(agent, scope, call, &BASE)?;
    Err(throw_dom_exception(
        agent,
        scope,
        call.realm,
        "InvalidStateError",
        "nicht jetzt",
    ))
}

/// Die Summe einer Folge von `long`, als Zahl.
fn total<'s>(agent: &Agent, scope: &'s Scope, values: &[i32]) -> Local<'s> {
    let total: f64 = values.iter().map(|&value| f64::from(value)).sum();
    agent.heap().local(scope, Value::number(total))
}

/// `static long sum(sequence<long> values)`
fn sum<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let value = call.argument(agent, scope, 0);
    let values = idl::to_sequence(agent, scope, value, |agent, scope, item| {
        to_long(agent, scope, item, Integer::Wrap)
    })?;
    Ok(total(agent, scope, &values))
}

/// `static long pick((sequence<long> or object) value)`: wie die Auswahl
/// einer Union (WebIDL 3.2.24) holt sie @@iterator genau einmal und wandelt
/// mit dieser Methode um; ohne Methode gibt es -1.
fn pick<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let value = call.argument(agent, scope, 0);
    let value = idl::to_object_value(agent, scope, value)?;
    let key = crate::key::PropertyKey::Symbol(
        agent.well_known_symbol(scope, crate::key::WellKnownSymbol::Iterator),
    );
    let Some(method) = crate::operations::get_method(agent, scope, value, key)? else {
        return Ok(agent.heap().local(scope, Value::int32(-1)));
    };
    let values =
        idl::to_sequence_from_method(agent, scope, value, method, |agent, scope, item| {
            to_long(agent, scope, item, Integer::Wrap)
        })?;
    Ok(total(agent, scope, &values))
}

/// `static DOMString pairs(record<USVString, long> values)`: die Paare als
/// `k=v`, durch Kommas getrennt.
fn pairs<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let value = call.argument(agent, scope, 0);
    let record = idl::to_record(
        agent,
        scope,
        value,
        idl::to_usv_string,
        |agent, scope, item| to_long(agent, scope, item, Integer::Wrap),
    )?;
    let mut text = Vec::new();
    for (key, value) in record {
        if !text.is_empty() {
            text.push(u16::from(b','));
        }
        text.extend(idl::string_units(agent, key));
        text.push(u16::from(b'='));
        text.extend(value.to_string().encode_utf16());
    }
    Ok(agent.heap_mut().alloc_string(scope, &text)?)
}

/// `static Base make()`: ein Objekt, das der Host anlegt.
fn make<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let kind = agent.heap_mut().alloc_string(scope, &units("made"))?;
    let id = agent.heap().local(scope, Value::int32(7));
    let undefined = idl::undefined(agent, scope);
    create_platform_object(agent, scope, call.realm, &BASE, &[kind, undefined, id])
}

/// `static readonly attribute long count`: ohne Markenprüfung.
fn count<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    _: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    Ok(agent.heap().local(scope, Value::int32(3)))
}

/// `constructor(optional long kind = 0)`.
fn construct_derived<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    require_new_target(agent, call)?;
    let value = call.argument(agent, scope, 0);
    let kind = if agent.heap().get(value).is_undefined() {
        0
    } else {
        to_long(agent, scope, value, Integer::EnforceRange)?
    };
    let kind = agent.heap().local(scope, Value::int32(kind));
    let undefined = idl::undefined(agent, scope);
    let id = agent.heap().local(scope, Value::int32(9));
    create_platform_object_for(agent, scope, call, &DERIVED, &[kind, undefined, id])
}

fn describe<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    this_object(agent, scope, call, &DERIVED)?;
    Ok(agent.heap_mut().alloc_string(scope, &units("derived"))?)
}

fn ping<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    this_object(agent, scope, call, &TARGET)?;
    Ok(agent.heap_mut().alloc_string(scope, &units("pong"))?)
}

fn answer<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &GLOBAL)?;
    Ok(slot(agent, scope, this, 0))
}

fn hello<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    this_object(agent, scope, call, &GLOBAL)?;
    Ok(agent.heap_mut().alloc_string(scope, &units("hallo"))?)
}

static LIST_OBJECT: Builtin = Builtin {
    name: "TestList",
    length: 0,
    constructor: true,
    behaviour: illegal_constructor,
};
static LIST_LENGTH_GETTER: Builtin = entry("get length", 0, list_length_attribute);
static LIST_ATTRIBUTES: [Attribute; 1] = [Attribute::readonly("length", &LIST_LENGTH_GETTER)];
static LIST_OPERATIONS: [Builtin; 1] = [entry("item", 1, list_item)];
static LIST_STATIC: [Builtin; 1] = [entry("make", 1, make_list)];
static LIST_INDEXED: Indexed = Indexed {
    length: list_length,
    getter: list_value,
};
static LIST_NAMED: Named = Named {
    names: list_names,
    getter: list_named_value,
    setter: None,
    deleter: None,
    unenumerable: true,
    override_builtins: false,
};

/// `TestList`: so viele Indizes wie der Platz 0 sagt, Wert zehnmal der
/// Index; die Namen `alpha`, `beta`, `item` (verdeckt vom Prototyp) und
/// `7` (ein Index, also nie benannt).
static LIST: Interface = Interface {
    attributes: &LIST_ATTRIBUTES,
    operations: &LIST_OPERATIONS,
    static_operations: &LIST_STATIC,
    indexed: Some(&LIST_INDEXED),
    named: Some(&LIST_NAMED),
    value_iterable: true,
    ..Interface::new("TestList", &LIST_OBJECT)
};

fn list_length(agent: &mut Agent, scope: &Scope, object: Local<'_>) -> Completion<u32> {
    let length = slot(agent, scope, object, 0);
    Ok(agent
        .heap()
        .get(length)
        .as_int32()
        .and_then(|length| u32::try_from(length).ok())
        .unwrap_or(0))
}

fn list_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    _: Local<'_>,
    index: u32,
) -> Completion<Local<'s>> {
    Ok(agent
        .heap()
        .local(scope, Value::number(f64::from(index) * 10.0)))
}

fn list_names(agent: &mut Agent, _: &Scope, _: Local<'_>) -> Completion<Vec<Vec<u16>>> {
    let _ = agent;
    Ok(["alpha", "beta", "item", "7"]
        .iter()
        .map(|name| units(name))
        .collect())
}

fn list_named_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    _: Local<'_>,
    name: &[u16],
) -> Completion<Option<Local<'s>>> {
    let value = match String::from_utf16_lossy(name).as_str() {
        "alpha" => "A",
        "beta" => "B",
        "item" => "I",
        "7" => "S",
        _ => return Ok(None),
    };
    Ok(Some(agent.heap_mut().alloc_string(scope, &units(value))?))
}

fn list_length_attribute<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &LIST)?;
    let length = list_length(agent, scope, this)?;
    Ok(agent.heap().local(scope, Value::number(f64::from(length))))
}

fn list_item<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &LIST)?;
    let index = call.argument(agent, scope, 0);
    let index = idl::to_unsigned_long(agent, scope, index, Integer::Wrap)?;
    if index < list_length(agent, scope, this)? {
        return list_value(agent, scope, this, index);
    }
    Ok(agent.heap().local(scope, Value::NULL))
}

/// `static TestList make(long length)`.
fn make_list<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let length = call.argument(agent, scope, 0);
    let length = to_long(agent, scope, length, Integer::Wrap)?;
    let length = agent.heap().local(scope, Value::int32(length));
    create_platform_object(agent, scope, call.realm, &LIST, &[length])
}

static MAP_OBJECT: Builtin = Builtin {
    name: "TestMap",
    length: 0,
    constructor: true,
    behaviour: illegal_constructor,
};
static MAP_STATIC: [Builtin; 1] = [entry("make", 0, make_map)];
static MAP_NAMED: Named = Named {
    names: map_names,
    getter: map_value,
    setter: Some(map_set),
    deleter: Some(map_delete),
    unenumerable: false,
    override_builtins: true,
};

/// `TestMap`: benannte Eigenschaften mit Setter und Deleter wie
/// `DOMStringMap`, aus einem gewöhnlichen Objekt im Platz 0. Der Setter
/// wandelt mit ToString um und weist den Namen `bad` mit TypeError ab.
static MAP: Interface = Interface {
    static_operations: &MAP_STATIC,
    named: Some(&MAP_NAMED),
    ..Interface::new("TestMap", &MAP_OBJECT)
};

/// `static TestMap make()`.
fn make_map<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let store = ordinary_object_create(agent, scope, None)?;
    create_platform_object(agent, scope, call.realm, &MAP, &[store])
}

fn map_names(agent: &mut Agent, scope: &Scope, map: Local<'_>) -> Completion<Vec<Vec<u16>>> {
    let store = slot(agent, scope, map, 0);
    let keys = own_property_keys(agent, scope, store)?;
    let mut names = Vec::new();
    for key in keys {
        if matches!(key, crate::key::PropertyKey::Symbol(_)) {
            continue;
        }
        let key = agent.key_as_value(scope, key)?;
        let name = crate::conversion::to_string(agent, scope, key)?;
        let heap = agent.heap();
        if let Kind::String(string) = heap.get(name).kind() {
            names.push(heap.string_units(string));
        }
    }
    Ok(names)
}

fn map_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    map: Local<'_>,
    name: &[u16],
) -> Completion<Option<Local<'s>>> {
    let store = slot(agent, scope, map, 0);
    let key = agent.key_from_units(scope, name)?;
    Ok(get_own_property(agent, scope, store, key)?.and_then(|own| own.value))
}

fn map_set(
    agent: &mut Agent,
    scope: &Scope,
    map: Local<'_>,
    name: &[u16],
    value: Local<'_>,
) -> Completion<()> {
    if name == units("bad").as_slice() {
        return Err(throw_type_error(agent));
    }
    let value = idl::to_dom_string(agent, scope, value)?;
    let store = slot(agent, scope, map, 0);
    let key = agent.key_from_units(scope, name)?;
    crate::operations::create_data_property_or_throw(agent, scope, store, key, value)
}

fn map_delete(agent: &mut Agent, scope: &Scope, map: Local<'_>, name: &[u16]) -> Completion<()> {
    let store = slot(agent, scope, map, 0);
    let key = agent.key_from_units(scope, name)?;
    crate::operations::delete_property_or_throw(agent, scope, store, key)
}

static NAMED_GLOBAL_OBJECT: Builtin = Builtin {
    name: "TestNamedGlobal",
    length: 0,
    constructor: true,
    behaviour: illegal_constructor,
};
static NAMED_GLOBAL_OPERATIONS: [Builtin; 2] =
    [entry("nameIt", 2, name_it), entry("unname", 1, unname)];
static NAMED_GLOBAL_NAMED: Named = Named {
    names: map_names,
    getter: map_value,
    setter: None,
    deleter: None,
    unenumerable: true,
    override_builtins: false,
};

/// `TestNamedGlobal`: ein globales Objekt mit benannten Eigenschaften wie
/// `Window`, aus einem gewöhnlichen Objekt im Platz 0, das `nameIt(name,
/// value)` und `unname(name)` ändern.
static NAMED_GLOBAL: Interface = Interface {
    parent: Some(&TARGET),
    operations: &NAMED_GLOBAL_OPERATIONS,
    global: true,
    named: Some(&NAMED_GLOBAL_NAMED),
    ..Interface::new("TestNamedGlobal", &NAMED_GLOBAL_OBJECT)
};

fn name_it<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &NAMED_GLOBAL)?;
    let store = slot(agent, scope, this, 0);
    let name = call.argument(agent, scope, 0);
    let key = crate::conversion::to_property_key(agent, scope, name)?;
    let value = call.argument(agent, scope, 1);
    crate::operations::create_data_property_or_throw(agent, scope, store, key, value)?;
    Ok(idl::undefined(agent, scope))
}

fn unname<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &NAMED_GLOBAL)?;
    let store = slot(agent, scope, this, 0);
    let name = call.argument(agent, scope, 0);
    let key = crate::conversion::to_property_key(agent, scope, name)?;
    crate::operations::delete_property_or_throw(agent, scope, store, key)?;
    Ok(idl::undefined(agent, scope))
}

/// Der Host der Testplattform: ein globales `TestGlobal` und alle
/// Schnittstellen als globale Eigenschaften.
struct Platform;

impl Host for Platform {
    fn create_global_object<'s>(
        &self,
        agent: &mut Agent,
        scope: &'s Scope,
        realm: RealmId,
    ) -> Completion<Option<Local<'s>>> {
        let answer = agent.heap().local(scope, Value::int32(42));
        create_global_object(agent, scope, realm, &GLOBAL, &[answer]).map(Some)
    }

    fn define_global_properties(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        realm: RealmId,
    ) -> Completion<()> {
        for interface in [
            &BASE,
            &DERIVED,
            &TARGET,
            &GLOBAL,
            &LIST,
            &MAP,
            &DOM_EXCEPTION,
        ] {
            define_interface(agent, scope, realm, interface)?;
        }
        Ok(())
    }
}

/// Ein Host mit dem globalen `TestNamedGlobal`.
struct NamedPlatform;

impl Host for NamedPlatform {
    fn create_global_object<'s>(
        &self,
        agent: &mut Agent,
        scope: &'s Scope,
        realm: RealmId,
    ) -> Completion<Option<Local<'s>>> {
        let store = ordinary_object_create(agent, scope, None)?;
        create_global_object(agent, scope, realm, &NAMED_GLOBAL, &[store]).map(Some)
    }

    fn define_global_properties(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        realm: RealmId,
    ) -> Completion<()> {
        for interface in [&TARGET, &NAMED_GLOBAL] {
            define_interface(agent, scope, realm, interface)?;
        }
        Ok(())
    }
}

/// Ein Host wie [`NamedPlatform`], dessen [[GlobalThisValue]] ein
/// `WindowProxy` ist; unter den Indizes bis `frames` zeigt er wieder sich
/// selbst.
struct ProxyPlatform {
    frames: std::cell::Cell<u32>,
}

impl Host for ProxyPlatform {
    fn create_global_object<'s>(
        &self,
        agent: &mut Agent,
        scope: &'s Scope,
        realm: RealmId,
    ) -> Completion<Option<Local<'s>>> {
        NamedPlatform.create_global_object(agent, scope, realm)
    }

    fn create_global_this_value<'s>(
        &self,
        agent: &mut Agent,
        scope: &'s Scope,
        _realm: RealmId,
        global: Local<'_>,
    ) -> Completion<Option<Local<'s>>> {
        create_window_proxy(agent, scope, global).map(Some)
    }

    fn window_proxy_length(&self, _agent: &mut Agent, _window: Local<'_>) -> Completion<u32> {
        Ok(self.frames.get())
    }

    fn window_proxy_child<'s>(
        &self,
        agent: &mut Agent,
        scope: &'s Scope,
        _window: Local<'_>,
        index: u32,
    ) -> Completion<Option<Local<'s>>> {
        Ok((index < self.frames.get()).then(|| agent.global_this(scope, RealmId::from_index(0))))
    }

    fn define_global_properties(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        realm: RealmId,
    ) -> Completion<()> {
        NamedPlatform.define_global_properties(agent, scope, realm)
    }
}

/// Ein Host, der nur DOMException zeigt, mit gewöhnlichem globalem Objekt.
struct Shell;

impl Host for Shell {
    fn define_global_properties(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        realm: RealmId,
    ) -> Completion<()> {
        define_interface(agent, scope, realm, &DOM_EXCEPTION)
    }
}

fn agent_with(host: Rc<dyn Host>, stress: bool) -> (Agent, RealmId) {
    let mut agent = Agent::with_options(Options {
        verify: true,
        stress,
        ..Options::default()
    })
    .expect("Speicher");
    agent.set_host(host);
    let realm = agent.create_realm().expect("Realm");
    (agent, realm)
}

fn platform() -> (Agent, RealmId) {
    agent_with(Rc::new(Platform), false)
}

fn run(agent: &mut Agent, realm: RealmId, source: &str) -> String {
    let units: Vec<u16> = source.encode_utf16().collect();
    agent.scope(
        |agent, scope| match agent.evaluate_script(scope, realm, &units) {
            Ok(value) => match agent.heap().get(value).kind() {
                Kind::Boolean(value) => value.to_string(),
                Kind::Number(number) => number.to_string(),
                Kind::String(string) => {
                    String::from_utf16(&agent.heap().string_units(string)).expect("UTF-16")
                }
                kind => format!("{kind:?}"),
            },
            Err(ScriptError::Abrupt(crate::agent::Abrupt::Throw)) => {
                match agent.take_exception(scope) {
                    Some(Exception::Error(kind)) => format!("{kind:?}"),
                    _ => "throw".to_owned(),
                }
            }
            Err(error) => format!("{error:?}"),
        },
    )
}

/// Prüft, dass jedes Script `true` ergibt.
fn check(agent: &mut Agent, realm: RealmId, sources: &[&str]) {
    for source in sources {
        assert_eq!(run(agent, realm, source), "true", "{source}");
    }
}

#[test]
fn interface_objects_have_the_properties_from_webidl() {
    let (mut agent, realm) = platform();
    check(
        &mut agent,
        realm,
        &[
            "typeof Base === 'function' && Base.name === 'Base' && Base.length === 0",
            "Reflect.ownKeys(Base).slice(0, 3).join() === 'length,name,prototype'",
            "Object.getPrototypeOf(Base) === Function.prototype",
            "Object.getPrototypeOf(Derived) === Base",
            "Object.getPrototypeOf(Base.prototype) === Object.prototype",
            "Object.getPrototypeOf(Derived.prototype) === Base.prototype",
            "Base.prototype.constructor === Base && Derived.prototype.constructor === Derived",
            "var d = Object.getOwnPropertyDescriptor(globalThis, 'Base'); \
             d.writable && !d.enumerable && d.configurable",
            "var d = Object.getOwnPropertyDescriptor(Base, 'prototype'); \
             !d.writable && !d.enumerable && !d.configurable",
            "var d = Object.getOwnPropertyDescriptor(Base.prototype, 'constructor'); \
             d.writable && !d.enumerable && d.configurable",
            "var d = Object.getOwnPropertyDescriptor(Base.prototype, Symbol.toStringTag); \
             d.value === 'Base' && !d.writable && !d.enumerable && d.configurable",
            "Object.prototype.toString.call(Base.prototype) === '[object Base]'",
            "Object.prototype.toString.call(Base.make()) === '[object Base]'",
            "!Object.prototype.hasOwnProperty.call(Base.make(), Symbol.toStringTag)",
            "Object.prototype.toString.call(Object.setPrototypeOf(Base.make(), null)) \
             === '[object Object]'",
        ],
    );
}

#[test]
fn members_have_the_descriptors_from_webidl() {
    let (mut agent, realm) = platform();
    check(
        &mut agent,
        realm,
        &[
            "var d = Object.getOwnPropertyDescriptor(Base.prototype, 'kind'); \
             typeof d.get === 'function' && d.set === undefined && d.enumerable && d.configurable",
            "var g = Object.getOwnPropertyDescriptor(Base.prototype, 'kind').get; \
             g.name === 'get kind' && g.length === 0 && Reflect.ownKeys(g).join() === 'length,name'",
            "var s = Object.getOwnPropertyDescriptor(Base.prototype, 'label').set; \
             s.name === 'set label' && s.length === 1",
            "var d = Object.getOwnPropertyDescriptor(Base.prototype, 'twice'); \
             d.writable && d.enumerable && d.configurable && d.value.name === 'twice' \
             && d.value.length === 1",
            "var d = Object.getOwnPropertyDescriptor(Base, 'count'); \
             typeof d.get === 'function' && d.set === undefined && d.enumerable && d.configurable \
             && Base.count === 3 && d.get.call(1) === 3 && Derived.count === 3",
            "!Object.prototype.hasOwnProperty.call(Derived, 'count') \
             && !('count' in Base.prototype)",
            "var d = Object.getOwnPropertyDescriptor(Base, 'make'); \
             d.writable && d.enumerable && d.configurable",
            "Base.ONE === 1 && Base.prototype.ONE === 1 && Derived.HALF === 0.5",
            "var d = Object.getOwnPropertyDescriptor(Base.prototype, 'ONE'); \
             !d.writable && d.enumerable && !d.configurable",
            "!Object.prototype.hasOwnProperty.call(Derived, 'ONE')",
            "!Object.prototype.hasOwnProperty.call(Base.prototype, 'id')",
            "typeof Base.prototype.describe === 'undefined' \
             && typeof Derived.prototype.describe === 'function'",
            // Attribute aus Mixins stehen nach den eigenen am Prototyp.
            "var d = Object.getOwnPropertyDescriptor(Derived.prototype, 'tag'); \
             d.get.name === 'get tag' && d.set === undefined && d.enumerable && d.configurable",
            "var keys = Reflect.ownKeys(Derived.prototype); \
             keys.indexOf('tag') + 1 === keys.indexOf('size') && keys.indexOf('size') < keys.indexOf('describe')",
            "var x = new Derived(5); x.tag === 'derived' && x.size === 5 && !('tag' in Base.prototype)",
        ],
    );
}

#[test]
fn constructors_need_new_and_follow_new_target() {
    let (mut agent, realm) = platform();
    assert_eq!(run(&mut agent, realm, "Base()"), "TypeError");
    assert_eq!(run(&mut agent, realm, "new Base()"), "TypeError");
    assert_eq!(run(&mut agent, realm, "Derived()"), "TypeError");
    assert_eq!(run(&mut agent, realm, "new Derived(2 ** 31)"), "TypeError");
    check(
        &mut agent,
        realm,
        &[
            "var d = new Derived(5); d.kind === 5 && d.describe() === 'derived' \
             && d.twice(4) === 8 && d instanceof Base",
            "new Derived().kind === 0",
            "class Sub extends Derived { extra() { return this.kind + 1; } } \
             var s = new Sub(3); s instanceof Sub && Object.getPrototypeOf(s) === Sub.prototype \
             && s.extra() === 4 && s.describe() === 'derived'",
            "var f = function () {}; f.prototype = 1; \
             Object.getPrototypeOf(Reflect.construct(Derived, [], f)) === Derived.prototype",
            "var order = []; var t = new Proxy(function () {}, { get(target, key) { \
             order.push('get ' + String(key)); return target[key]; } }); \
             Reflect.construct(Derived, [{ valueOf() { order.push('kind'); return 1; } }], t); \
             order.join() === 'kind,get prototype'",
        ],
    );
}

#[test]
fn brand_checks_reject_other_objects() {
    let (mut agent, realm) = platform();
    for source in [
        "Object.getOwnPropertyDescriptor(Base.prototype, 'kind').get.call({})",
        "Base.prototype.twice.call(Object.create(Base.prototype), 1)",
        "Derived.prototype.describe.call(Base.make())",
        "Base.prototype.kind",
        "Object.getOwnPropertyDescriptor(Base.prototype, 'kind').get.call(undefined)",
        "TestTarget.prototype.ping.call(new Derived())",
    ] {
        assert_eq!(run(&mut agent, realm, source), "TypeError", "{source}");
    }
    check(
        &mut agent,
        realm,
        &[
            "Base.prototype.twice.call(new Derived(), 3) === 6",
            "Base.make().kind === 'made'",
        ],
    );
}

#[test]
fn unforgeable_attributes_stand_on_each_object() {
    let (mut agent, realm) = platform();
    check(
        &mut agent,
        realm,
        &[
            "var a = Base.make(); var d = Object.getOwnPropertyDescriptor(a, 'id'); \
             d.enumerable && !d.configurable && d.set === undefined && a.id === 7",
            "var a = Base.make(), b = new Derived(); \
             Object.getOwnPropertyDescriptor(a, 'id').get \
             === Object.getOwnPropertyDescriptor(b, 'id').get && b.id === 9",
            "var a = Base.make(); delete a.id; a.id === 7",
        ],
    );
}

#[test]
fn the_global_object_is_a_platform_object() {
    let (mut agent, realm) = platform();
    check(
        &mut agent,
        realm,
        &[
            "Object.getPrototypeOf(globalThis) === TestGlobal.prototype",
            "Object.getPrototypeOf(TestGlobal.prototype) === TestTarget.prototype",
            "answer === 42 && hello() === 'hallo' && ping() === 'pong' && greeting === 'hallo'",
            "Object.prototype.hasOwnProperty.call(globalThis, 'greeting') \
             && !Object.prototype.hasOwnProperty.call(TestGlobal.prototype, 'greeting')",
            "Object.prototype.hasOwnProperty.call(globalThis, 'hello') \
             && !Object.prototype.hasOwnProperty.call(TestGlobal.prototype, 'hello') \
             && !Object.prototype.hasOwnProperty.call(TestGlobal.prototype, 'answer')",
            "Object.getOwnPropertyDescriptor(globalThis, 'answer').get.call(null) === 42",
            "var f = hello; f() === 'hallo'",
            "Object.prototype.toString.call(globalThis) === '[object TestGlobal]'",
            "typeof Array === 'function' && globalThis.globalThis === globalThis",
        ],
    );
    for source in [
        "Object.create(globalThis).answer",
        "hello.call({})",
        "new Proxy(globalThis, {}).hello()",
        "Object.setPrototypeOf(globalThis, {})",
        "Object.setPrototypeOf(TestGlobal.prototype, {})",
        "Object.setPrototypeOf(TestTarget.prototype, {})",
        "new TestGlobal()",
    ] {
        assert_eq!(run(&mut agent, realm, source), "TypeError", "{source}");
    }
    check(
        &mut agent,
        realm,
        &[
            "Object.setPrototypeOf(globalThis, TestGlobal.prototype) === globalThis",
            "Object.setPrototypeOf(Base.prototype, null) === Base.prototype",
        ],
    );
}

#[test]
fn named_properties_object_follows_webidl() {
    let (mut agent, realm) = agent_with(Rc::new(NamedPlatform), false);
    check(
        &mut agent,
        realm,
        &[
            "var npo = Object.getPrototypeOf(TestNamedGlobal.prototype); \
             npo !== TestTarget.prototype \
             && Object.getPrototypeOf(npo) === TestTarget.prototype",
            "Object.prototype.toString.call(npo) === '[object TestNamedGlobalProperties]'",
            "var d = Object.getOwnPropertyDescriptor(npo, Symbol.toStringTag); \
             d.value === 'TestNamedGlobalProperties' && !d.writable && !d.enumerable \
             && d.configurable",
            "Reflect.ownKeys(npo).length === 1 && Reflect.ownKeys(npo)[0] === Symbol.toStringTag",
            "nameIt('x', 5); x === 5 && 'x' in globalThis && !globalThis.hasOwnProperty('x')",
            "typeof y === 'undefined' && !('y' in globalThis)",
            "var d = Object.getOwnPropertyDescriptor(npo, 'x'); \
             d.value === 5 && d.writable && !d.enumerable && d.configurable",
            "Object.getOwnPropertyNames(npo).length === 0",
            "var keys = []; for (var k in globalThis) keys.push(k); keys.indexOf('x') < 0",
            "unname('x'); typeof x === 'undefined' && !('x' in npo)",
            // Weiter oben in der Kette verdeckt eine Eigenschaft den Namen.
            "nameIt('ping', 1); nameIt('toString', 2); typeof ping === 'function' \
             && Object.getOwnPropertyDescriptor(npo, 'ping') === undefined \
             && npo.toString === Object.prototype.toString",
            // Eigene Eigenschaften des globalen Objekts und solche von
            // `TestNamedGlobal.prototype` verdecken ihn nur davor.
            "var z = 1; nameIt('z', 2); z === 1 && npo.z === 2",
            "TestNamedGlobal.prototype.w = 'proto'; nameIt('w', 3); \
             w === 'proto' && npo.w === 3",
            "nameIt(0, 'null'); globalThis[0] === 'null' && npo[0] === 'null'",
            // Zuweisen legt eine eigene Eigenschaft am globalen Objekt an.
            "nameIt('v', 4); v = 7; globalThis.hasOwnProperty('v') && v === 7 && npo.v === 4",
            "nameIt('u', 4); var r = Object.create(npo); r.u = 10; \
             r.hasOwnProperty('u') && r.u === 10 && npo.u === 4",
            "nameIt('t', 4); npo.t = 5; npo.t === 4 && !Reflect.set(npo, 't', 5) \
             && !Reflect.set(npo, 'nichts', 5) && !npo.hasOwnProperty('nichts')",
            "!Reflect.defineProperty(npo, 't', { value: 1 }) \
             && !Reflect.defineProperty(npo, 'nichts', { value: 1 })",
            "!Reflect.deleteProperty(npo, 't') && !Reflect.deleteProperty(npo, 'nichts') \
             && !Reflect.deleteProperty(npo, Symbol.toStringTag) && npo.t === 4",
            "!Reflect.preventExtensions(npo) && Object.isExtensible(npo)",
            "Object.setPrototypeOf(npo, TestTarget.prototype) === npo \
             && !Reflect.setPrototypeOf(npo, Object.prototype)",
        ],
    );
    for source in [
        "'use strict'; npo.t = 1",
        "'use strict'; delete npo.t",
        "Object.defineProperty(npo, 'q', { value: 1 })",
        "Object.preventExtensions(npo)",
        "Object.setPrototypeOf(npo, {})",
        "Object.getOwnPropertyDescriptor(globalThis, 'nameIt').value.call(npo, 'a', 1)",
        "new TestNamedGlobal()",
    ] {
        assert_eq!(run(&mut agent, realm, source), "TypeError", "{source}");
    }
    // Das globale Objekt selbst hat gewöhnliche interne Methoden.
    check(
        &mut agent,
        realm,
        &[
            "Reflect.defineProperty(globalThis, 'neu', { value: 1, configurable: true }) \
             && delete globalThis.neu",
            "nameIt('s', 1); Object.getOwnPropertyDescriptor(globalThis, 's') === undefined",
        ],
    );
}

#[test]
fn window_proxy_forwards_to_window() {
    let host = Rc::new(ProxyPlatform {
        frames: std::cell::Cell::new(0),
    });
    let (mut agent, realm) = agent_with(Rc::<ProxyPlatform>::clone(&host), true);
    check(
        &mut agent,
        realm,
        &[
            "this === globalThis && typeof globalThis === 'object' \
             && !Array.isArray(globalThis)",
            "(function () { return this; })() === globalThis \
             && (0, eval)('this') === globalThis",
            "(function () { 'use strict'; return this; })() === undefined",
            "Object.getPrototypeOf(globalThis) === TestNamedGlobal.prototype",
            "var a = 1; globalThis.a === 1 && 'a' in globalThis \
             && Object.getOwnPropertyDescriptor(globalThis, 'a').value === 1",
            "globalThis.b = 2; b === 2",
            "Reflect.defineProperty(globalThis, 'c', { value: 3, configurable: true }) \
             && c === 3 && delete globalThis.c && typeof c === 'undefined'",
            "!Reflect.preventExtensions(globalThis) && Object.isExtensible(globalThis)",
            "Object.setPrototypeOf(globalThis, TestNamedGlobal.prototype) === globalThis \
             && !Reflect.setPrototypeOf(globalThis, {})",
            // Operationen nehmen den WindowProxy als sein `Window`.
            "nameIt.call(globalThis, 'x', 5); globalThis.x === 5 && x === 5",
            "Object.prototype.toString.call(globalThis) === '[object TestNamedGlobal]'",
            "globalThis[0] === undefined && !(0 in globalThis) \
             && Reflect.ownKeys(globalThis).indexOf('0') < 0",
            "!Reflect.set(globalThis, 0, 1) && !Reflect.defineProperty(globalThis, '0', { value: 1 }) \
             && Reflect.deleteProperty(globalThis, 0) && globalThis[0] === undefined",
        ],
    );
    assert_eq!(
        run(&mut agent, realm, "'use strict'; globalThis[0] = 1"),
        "TypeError"
    );
    // HostEnsureCanAddPrivateElement: kein privates Feld am WindowProxy,
    // auch nicht über einen Konstruktor, der ihn als `this` bekommt.
    check(
        &mut agent,
        realm,
        &[
            "class Base { constructor(o) { return o; } }\
             class Stamp extends Base { #p = 1; static has(o) { return #p in o; } }\
             var thrown; try { new Stamp(globalThis); } catch (e) { thrown = e; }\
             thrown instanceof TypeError && !Stamp.has(globalThis)",
            "var plain = {}; new Stamp(plain); Stamp.has(plain)",
        ],
    );
    host.frames.set(2);
    check(
        &mut agent,
        realm,
        &[
            "globalThis[1] === globalThis && 0 in globalThis && !(2 in globalThis)",
            "var d = Object.getOwnPropertyDescriptor(globalThis, 0); \
             d.value === globalThis && !d.writable && d.enumerable && d.configurable",
            "var k = Reflect.ownKeys(globalThis); k[0] === '0' && k[1] === '1' && k[2] !== '2'",
            "Object.keys(globalThis).slice(0, 2).join() === '0,1'",
            "!Reflect.deleteProperty(globalThis, 0) && globalThis[0] === globalThis",
            "var o = Object.create(globalThis); o[1] === globalThis && o.a === 1 && 1 in o",
            "!Reflect.set(globalThis, 1, 2) && globalThis[1] === globalThis",
        ],
    );
}

#[test]
fn dom_exception_follows_webidl() {
    let (mut agent, realm) = agent_with(Rc::new(Shell), false);
    check(
        &mut agent,
        realm,
        &[
            "var e = new DOMException(); e.name === 'Error' && e.message === '' && e.code === 0",
            "var e = new DOMException(null); e.message === 'null' && e.name === 'Error'",
            "var e = new DOMException(undefined, undefined); e.message === '' && e.name === 'Error'",
            "var e = new DOMException('m', 'SyntaxError'); e.code === 12 \
             && e.code === DOMException.SYNTAX_ERR && String(e) === 'SyntaxError: m'",
            "new DOMException('m', 'QuotaExceededError').code === 22 \
             && new DOMException('m', 'ValidationError').code === 0 \
             && new DOMException('m', 'NotAllowedError').code === 0",
            "DOMException.DATA_CLONE_ERR === 25 && DOMException.prototype.INDEX_SIZE_ERR === 1",
            "Object.getPrototypeOf(DOMException.prototype) === Error.prototype \
             && Object.getPrototypeOf(DOMException) === Function.prototype",
            "Error.isError(new DOMException()) && !Error.isError(Object.create(DOMException.prototype))",
            "var e = new DOMException('m', 'n'); !e.hasOwnProperty('name') \
             && !e.hasOwnProperty('message') && !e.hasOwnProperty('code')",
            "Object.prototype.toString.call(new DOMException()) === '[object DOMException]'",
            "var e = new DOMException(); Object.setPrototypeOf(e, null); \
             Object.prototype.toString.call(e) === '[object Error]'",
            "class E extends DOMException {} var e = new E('x', 'AbortError'); \
             e instanceof E && e.code === 20 && Error.isError(e)",
            "var d = Object.getOwnPropertyDescriptor(DOMException.prototype, 'message'); \
             typeof d.get === 'function' && d.set === undefined && d.enumerable && d.configurable",
            "DOMException.length === 0 && DOMException.name === 'DOMException'",
        ],
    );
    assert_eq!(run(&mut agent, realm, "DOMException()"), "TypeError");
    assert_eq!(
        run(
            &mut agent,
            realm,
            "Object.getOwnPropertyDescriptor(DOMException.prototype, 'name').get.apply({})"
        ),
        "TypeError"
    );
    assert_eq!(
        run(&mut agent, realm, "new DOMException(Symbol())"),
        "TypeError"
    );
}

#[test]
fn bindings_throw_dom_exceptions_from_their_realm() {
    let (mut agent, realm) = platform();
    check(
        &mut agent,
        realm,
        &[
            "try { Base.make().fail(); false } catch (e) { e instanceof DOMException \
           && e.name === 'InvalidStateError' && e.code === 11 && e.message === 'nicht jetzt' }",
        ],
    );
}

#[test]
fn slots_survive_collections() {
    for stress in [false, true] {
        let (mut agent, realm) = agent_with(Rc::new(Platform), stress);
        check(
            &mut agent,
            realm,
            &[
                "var kept = new Derived(3); kept.label = { value: 'bleibt' }; \
               for (var i = 0; i < 200; i++) new Derived(i).label = [i]; true",
            ],
        );
        agent.heap_mut().collect();
        agent.heap().verify().expect("gültiger Heap");
        check(
            &mut agent,
            realm,
            &["kept.label.value === 'bleibt' && kept.kind === 3 && kept.id === 9"],
        );
    }
}

#[test]
fn every_realm_has_its_own_objects() {
    let (mut agent, first) = platform();
    let second = agent.create_realm().expect("Realm");
    check(&mut agent, first, &["globalThis.mark = Base; true"]);
    check(&mut agent, second, &["typeof mark === 'undefined'"]);
    let same = agent.scope(|agent, scope| {
        let one = interface_object(agent, scope, first, &BASE).expect("Base");
        let two = interface_object(agent, scope, second, &BASE).expect("Base");
        let again = interface_object(agent, scope, first, &BASE).expect("Base");
        let heap = agent.heap();
        (
            heap.get(one).bits() == heap.get(two).bits(),
            heap.get(one).bits() == heap.get(again).bits(),
        )
    });
    assert_eq!(same, (false, true));
}

#[test]
fn integers_convert_like_webidl() {
    use Integer::{Clamp, EnforceRange, Wrap};
    let two = |exponent: i32| 2f64.powi(exponent);
    let cases: &[(f64, u32, bool, Integer, Option<i128>)] = &[
        (128.0, 8, true, Wrap, Some(-128)),
        (255.0, 8, true, Wrap, Some(-1)),
        (256.0, 8, false, Wrap, Some(0)),
        (-129.0, 8, true, Wrap, Some(127)),
        (1.9, 32, true, Wrap, Some(1)),
        (-1.9, 32, true, Wrap, Some(-1)),
        (f64::NAN, 32, true, Wrap, Some(0)),
        (f64::INFINITY, 16, false, Wrap, Some(0)),
        (-1.0, 32, false, Wrap, Some(4_294_967_295)),
        (two(31), 32, true, Wrap, Some(-2_147_483_648)),
        (two(31), 32, true, EnforceRange, None),
        (-two(31), 32, true, EnforceRange, Some(-2_147_483_648)),
        (f64::NAN, 32, true, EnforceRange, None),
        (-0.9, 16, false, EnforceRange, Some(0)),
        (65_535.5, 16, false, EnforceRange, Some(65_535)),
        (2.5, 8, false, Clamp, Some(2)),
        (3.5, 8, false, Clamp, Some(4)),
        (-0.5, 8, true, Clamp, Some(0)),
        (300.0, 8, false, Clamp, Some(255)),
        (-300.0, 8, true, Clamp, Some(-128)),
        (f64::NAN, 8, false, Clamp, Some(0)),
        (f64::NEG_INFINITY, 32, true, Clamp, Some(-2_147_483_648)),
        (-1.0, 64, false, Wrap, Some(18_446_744_073_709_551_615)),
        (two(64), 64, false, Wrap, Some(0)),
        (two(63), 64, true, Wrap, Some(-9_223_372_036_854_775_808)),
        (two(64) + two(12), 64, false, Wrap, Some(4096)),
        (1e300, 64, true, Wrap, Some(0)),
        (two(53), 64, true, EnforceRange, None),
        (
            two(53) - 1.0,
            64,
            true,
            EnforceRange,
            Some(9_007_199_254_740_991),
        ),
        (-two(53), 64, true, Clamp, Some(-9_007_199_254_740_991)),
        (-1.0, 64, false, Clamp, Some(0)),
    ];
    for &(x, bits, signed, mode, expected) in cases {
        assert_eq!(
            convert_to_int(x, bits, signed, mode),
            expected,
            "{x} mit {bits} Bits, Vorzeichen {signed}, {mode:?}"
        );
    }
    // −0 wird mit [Clamp] +0.
    let clamped = convert_to_int(-0.4, 8, true, Clamp).expect("Zahl");
    assert_eq!(clamped, 0);
}

#[test]
fn floats_round_like_webidl() {
    let mut agent = Agent::new().expect("Speicher");
    let results = agent.scope(|agent, scope| {
        let mut results = Vec::new();
        for x in [1.0e40, f64::NAN, 0.1, -0.0, 3.402_823_466_385_288_6e38] {
            let value = agent.heap().local(scope, Value::number(x));
            results.push((to_float(agent, scope, value).ok(), {
                let value = agent.heap().local(scope, Value::number(x));
                to_unrestricted_float(agent, scope, value).ok()
            }));
        }
        results
    });
    assert_eq!(results[0], (None, Some(f32::INFINITY)));
    assert!(results[1].0.is_none() && results[1].1.is_some_and(f32::is_nan));
    #[allow(clippy::cast_possible_truncation)]
    let tenth = 0.1f64 as f32;
    assert_eq!(results[2], (Some(tenth), Some(tenth)));
    assert!(
        results[3]
            .0
            .is_some_and(|y| y == 0.0 && y.is_sign_negative())
    );
    assert_eq!(results[4], (Some(f32::MAX), Some(f32::MAX)));
}

#[test]
fn lone_surrogates_become_replacement_characters() {
    assert_eq!(
        scalar_values(&[0x61, 0xD800, 0x62, 0xDC00, 0xD83D, 0xDE00, 0xD83D]),
        [0x61, 0xFFFD, 0x62, 0xFFFD, 0xD83D, 0xDE00, 0xFFFD]
    );
}

#[test]
fn indexed_and_named_properties_follow_webidl() {
    let (mut agent, realm) = platform();
    check(
        &mut agent,
        realm,
        &[
            // [[GetOwnProperty]] und [[Get]]
            "var l = TestList.make(3); l[0] === 0 && l[2] === 20 && l[3] === undefined",
            "var d = Object.getOwnPropertyDescriptor(TestList.make(3), 1); \
             d.value === 10 && !d.writable && d.enumerable && d.configurable",
            "var l = TestList.make(2); l.alpha === 'A' && l['beta'] === 'B' && l.gamma === undefined",
            "var d = Object.getOwnPropertyDescriptor(TestList.make(0), 'alpha'); \
             d.value === 'A' && !d.writable && !d.enumerable && d.configurable",
            // Der Prototyp verdeckt `item`; ein Index ist nie ein Name.
            "var l = TestList.make(2); typeof l.item === 'function' \
             && Object.getOwnPropertyDescriptor(l, 'item') === undefined",
            "var l = TestList.make(2); l[7] === undefined && !(7 in l) \
             && TestList.make(9)[7] === 70",
            // [[HasProperty]], auch über die Prototypkette
            "var l = TestList.make(2); 0 in l && 1 in l && !(2 in l) && 'alpha' in l \
             && 'length' in l",
            "var o = Object.create(TestList.make(2)); o[1] === 10 && 1 in o && o.beta === 'B'",
            // [[OwnPropertyKeys]]: Indizes, sichtbare Namen, eigene
            "var l = TestList.make(3); l.own = 1; l[Symbol.for('s')] = 2; \
             Reflect.ownKeys(l).map(String).join() === '0,1,2,alpha,beta,7,own,Symbol(s)'",
            // Ein Name wie ein Index zählt nur einmal, und hinter den
            // Indizes als Name, auch wenn [[GetOwnProperty]] ihn dort nicht
            // findet (Abschnitt 3.9.6).
            "Reflect.ownKeys(TestList.make(9)).join() === '0,1,2,3,4,5,6,7,8,alpha,beta' \
             && Object.getOwnPropertyDescriptor(TestList.make(3), 7) === undefined",
            "Object.keys(TestList.make(2)).join() === '0,1'",
            "var k = []; for (var key in TestList.make(2)) k.push(key); \
             k.slice(0, 2).join() === '0,1' && k.indexOf('alpha') < 0 && k.indexOf('length') > 0",
            // [[DefineOwnProperty]] und [[Set]] ohne Setter
            "var l = TestList.make(2); l[0] = 5; l[5] = 5; l[0] === 0 && l[5] === undefined",
            "(function () { 'use strict'; try { TestList.make(2)[0] = 1; return false; } \
             catch (e) { return e instanceof TypeError; } })()",
            "(function () { 'use strict'; try { TestList.make(2)[9] = 1; return false; } \
             catch (e) { return e instanceof TypeError; } })()",
            "!Reflect.defineProperty(TestList.make(2), 0, { value: 1 }) \
             && !Reflect.defineProperty(TestList.make(2), 9, { value: 1 }) \
             && !Reflect.defineProperty(TestList.make(2), 'alpha', { value: 1 })",
            "var l = TestList.make(2); l.alpha = 1; l.alpha === 'A'",
            "var l = TestList.make(2); Reflect.defineProperty(l, 'gamma', { value: 3 }) && l.gamma === 3",
            // Auch ein unterstützter Name, den der Prototyp verdeckt, lässt
            // sich ohne Setter nicht anlegen (Abschnitt 3.9.3, Schritt 2.b).
            "var l = TestList.make(2); !Reflect.defineProperty(l, 'item', { value: 4 }) \
             && typeof l.item === 'function'",
            // [[Delete]]
            "var l = TestList.make(2); !delete l[0] && delete l[5] && !delete l.alpha \
             && delete l.gamma",
            "(function () { 'use strict'; try { delete TestList.make(2)[0]; return false; } \
             catch (e) { return e instanceof TypeError; } })()",
            "var l = TestList.make(2); l.own = 1; delete l.own && !('own' in l)",
            // [[PreventExtensions]]
            "!Reflect.preventExtensions(TestList.make(1)) && Object.isExtensible(TestList.make(1))",
            "try { Object.freeze(TestList.make(1)); false } catch (e) { e instanceof TypeError }",
            // Wert-Iterator: die Funktionen von Array.prototype
            "TestList.prototype[Symbol.iterator] === Array.prototype.values \
             && TestList.prototype.entries === Array.prototype.entries \
             && TestList.prototype.keys === Array.prototype.keys \
             && TestList.prototype.values === Array.prototype.values \
             && TestList.prototype.forEach === Array.prototype.forEach",
            "var d = Object.getOwnPropertyDescriptor(TestList.prototype, Symbol.iterator); \
             d.writable && !d.enumerable && d.configurable",
            "var d = Object.getOwnPropertyDescriptor(TestList.prototype, 'forEach'); \
             d.writable && d.enumerable && d.configurable",
            "[...TestList.make(3)].join() === '0,10,20'",
            "var s = 0; TestList.make(4).forEach(function (v, i) { s += v + i; }); s === 66",
            "JSON.stringify([...TestList.make(2).entries()]) === '[[0,0],[1,10]]'",
            // Ein anderes Objekt ist nicht betroffen.
            "var o = {}; o[0] = 1; Reflect.preventExtensions(o) && o[0] === 1",
        ],
    );
}

#[test]
fn named_setters_and_deleters_follow_webidl() {
    let (mut agent, realm) = platform();
    check(
        &mut agent,
        realm,
        &[
            // [[Set]] geht an den Setter, der umwandelt; der Wert ist
            // danach eine beschreibbare, aufzählbare Eigenschaft.
            "var m = TestMap.make(); m.a = 1; m['b-c'] = { toString() { return 'x' } }; \
             m.a === '1' && m['b-c'] === 'x' && Object.keys(m).join() === 'a,b-c'",
            "var d = Object.getOwnPropertyDescriptor(m, 'a'); \
             d.value === '1' && d.writable && d.enumerable && d.configurable",
            // [LegacyOverrideBuiltIns]: auch Namen aus dem Prototyp, auch
            // Indizes als Namen; Symbole nicht.
            "m.toString = 'z'; m[0] = 5; m.toString === 'z' && m[0] === '5' && '0' in m",
            "var s = Symbol(); m[s] = 1; m[s] === 1 && Object.getOwnPropertySymbols(m).length === 1",
            // [[DefineOwnProperty]]: Daten an den Setter, Accessoren nicht.
            "Reflect.defineProperty(m, 'e', { value: 2 }) && m.e === '2' \
             && !Reflect.defineProperty(m, 'f', { get() { return 1 } }) && !('f' in m)",
            "Object.defineProperty(m, 'g', { value: 3, writable: false }); m.g === '3' \
             && Object.getOwnPropertyDescriptor(m, 'g').writable",
            // Fehler aus dem Setter und aus der Umwandlung kommen an.
            "try { m.bad = 1; false } catch (e) { e instanceof TypeError && !('bad' in m) }",
            "try { m.h = { toString() { throw new RangeError() } }; false } \
             catch (e) { e instanceof RangeError && !('h' in m) }",
            // Ein anderer Empfänger bekommt eine eigene Eigenschaft.
            "var o = Object.create(TestMap.make()); o.i = 1; o.i === 1 \
             && Object.getPrototypeOf(o).i === undefined",
            "var r = {}; Reflect.set(m, 'j', 4, r) && r.j === 4 && !('j' in m)",
            // [[Delete]] geht an den Deleter; ein unbekannter Name ist
            // einfach weg.
            "delete m.a && !('a' in m) && delete m.nie && Object.keys(m).indexOf('a') < 0",
            "(function () { 'use strict'; delete m['b-c']; return !('b-c' in m); })()",
        ],
    );
}

#[test]
fn indexed_properties_survive_a_proxy_and_collections() {
    let (mut agent, realm) = agent_with(Rc::new(Platform), true);
    check(
        &mut agent,
        realm,
        &[
            "var l = TestList.make(3); var p = new Proxy(l, {}); p[1] === 10 && 2 in p \
             && Reflect.ownKeys(p).length === 6",
            "var o = Object.create(new Proxy(TestList.make(2), {})); o[1] === 10",
            "var l = TestList.make(2); Object.setPrototypeOf(TestList.prototype, \
             new Proxy({}, { has() { return true; } })); l.alpha === 'A'",
        ],
    );
}

#[test]
fn sequences_use_the_iterator_method_once() {
    let (mut agent, realm) = platform();
    check(
        &mut agent,
        realm,
        &[
            "Base.sum([1, 2, '3']) === 6",
            "Base.sum(new Set([4, 5])) === 9",
            "var gets = 0; var counted = { get [Symbol.iterator]() { gets++; \
             return function* () { yield 7; yield 8; }; } };\
             Base.pick(counted) === 15 && gets === 1",
            "Base.pick({}) === -1",
            "gets = 0; Base.sum(counted) === 15 && gets === 1",
            "try { Base.sum(5); false } catch (e) { e instanceof TypeError }",
            "try { Base.pick({ [Symbol.iterator]: 1 }); false } \
             catch (e) { e instanceof TypeError }",
            "try { Base.sum([1, { valueOf() { throw new RangeError() } }]); false } \
             catch (e) { e instanceof RangeError }",
        ],
    );
}

#[test]
fn records_take_enumerable_own_properties_in_order() {
    let (mut agent, realm) = platform();
    check(
        &mut agent,
        realm,
        &[
            "Base.pairs({ b: 1, a: '2', 3: 3 }) === '3=3,b=1,a=2'",
            "Base.pairs([5, 6]) === '0=5,1=6'",
            "var hidden = Object.defineProperty({ x: 1 }, 'y', { value: 2 }); \
             Base.pairs(hidden) === 'x=1'",
            "Base.pairs(Object.create({ inherited: 1 })) === ''",
            "Base.pairs(Object.defineProperty({ a: 1 }, Symbol(), { value: 1 })) === 'a=1'",
            "try { Base.pairs({ [Symbol()]: 1 }); false } catch (e) { e instanceof TypeError }",
            "Base.pairs({ '\\uD835x': 1, xx: 2, '\\uD83Dx': 3 }) === '\\uFFFDx=3,xx=2'",
            "var order = []; var traced = new Proxy({ a: 1, b: 2 }, { \
             ownKeys(t) { order.push('keys'); return Reflect.ownKeys(t); }, \
             getOwnPropertyDescriptor(t, k) { order.push('desc ' + k); \
             return Reflect.getOwnPropertyDescriptor(t, k); }, \
             get(t, k) { order.push('get ' + String(k)); return Reflect.get(t, k); } }); \
             Base.pairs(traced) === 'a=1,b=2' && \
             order.join() === 'keys,desc a,get a,desc b,get b'",
            "try { Base.pairs(5); false } catch (e) { e instanceof TypeError }",
            "try { Base.pairs({ get a() { throw new RangeError() } }); false } \
             catch (e) { e instanceof RangeError }",
        ],
    );
}

#[test]
fn charged_strings_pay_before_copying() {
    let mut agent = Agent::new().expect("Speicher");
    let long = vec![0x61; 1000];
    let copied = agent.scope(|agent, scope| {
        let string = agent
            .heap_mut()
            .alloc_string(scope, &long)
            .expect("Speicher");
        let number = agent.heap().local(scope, Value::int32(1));
        // Ohne Quote kostet es nichts; andere Werte sind leer.
        let free = idl::string_units_charged(agent, string).expect("ohne Quote");
        let none = idl::string_units_charged(agent, number).expect("kein String");
        // 1000 Codeeinheiten kosten vier Schritte: Drei reichen nicht.
        let small = Rc::new(mb_base::Budget::new(3));
        let refused = agent.with_execution_budget(small.clone(), |agent| {
            idl::string_units_charged(agent, string).is_err()
        });
        let enough = Rc::new(mb_base::Budget::new(4));
        let paid = agent.with_execution_budget(enough.clone(), |agent| {
            idl::string_units_charged(agent, string).map(|units| units.len())
        });
        (
            free.len(),
            none.len(),
            refused,
            paid.ok(),
            enough.remaining(),
        )
    });
    assert_eq!(copied, (1000, 0, true, Some(1000), 0));
}

/// Übersetzt `body` als Handler `name` mit den globalen Objekten aus
/// `objects` (von außen nach innen) als Bereich und legt die Funktion als
/// globales `handler` ab. Gibt den Namen des Fehlers zurück, wenn es
/// wirft.
fn compile_handler(
    agent: &mut Agent,
    realm: RealmId,
    name: &str,
    parameters: &[&str],
    body: &str,
    objects: &[&str],
) -> Option<String> {
    agent.scope(|agent, scope| {
        let global = agent.global_object(scope, realm);
        let mut values = Vec::new();
        for object in objects {
            let units: Vec<u16> = object.encode_utf16().collect();
            let key = agent.key_from_units(scope, &units).expect("Schlüssel");
            values.push(get(agent, scope, global, key).expect("Objekt"));
        }
        let body: Vec<u16> = body.encode_utf16().collect();
        let compiled = compile_event_handler(agent, scope, realm, name, parameters, &body, &values);
        match compiled {
            Ok(function) => {
                let units: Vec<u16> = "handler".encode_utf16().collect();
                let key = agent.key_from_units(scope, &units).expect("Schlüssel");
                crate::operations::set(agent, scope, global, key, function, true).expect("handler");
                None
            }
            Err(Abrupt::Throw) => Some(match agent.take_exception(scope) {
                Some(Exception::Error(kind)) => format!("{kind:?}"),
                _ => "throw".to_owned(),
            }),
            Err(abrupt) => Some(format!("{abrupt:?}")),
        }
    })
}

#[test]
fn event_handlers_compile_with_a_chain_of_objects() {
    let (mut agent, realm) = platform();
    run(
        &mut agent,
        realm,
        "var a = 'global', b = 'global', c = 'global', seen = [];
         var outer = { a: 'outer', b: 'outer', c: 'outer' };
         var inner = { a: 'inner', b: 'verdeckt', [Symbol.unscopables]: { b: true } };
         delete outer.c;
         var receiver = { name: 'receiver' };",
    );
    let body = "seen.push(a, b, c, typeof event, this.name);
                a = 'neu'; d = 'global neu';
                return function () { return a + ',' + b; };";
    assert_eq!(
        compile_handler(
            &mut agent,
            realm,
            "onclick",
            &["event"],
            body,
            &["outer", "inner"]
        ),
        None
    );
    check(
        &mut agent,
        realm,
        &[
            "handler.toString() === 'function onclick(event) {\\n' + \
             \"seen.push(a, b, c, typeof event, this.name);\\n                a = 'neu'; \
             d = 'global neu';\\n                return function () { return a + ',' + b; };\\n}\"",
            "handler.name === 'onclick' && handler.length === 1",
            "Object.getPrototypeOf(handler) === Function.prototype",
            "var inside = handler.call(receiver, {}); \
             seen.join() === 'inner,outer,global,object,receiver' && \
             inner.a === 'neu' && outer.a === 'outer' && a === 'global' && d === 'global neu' && \
             inside() === 'neu,outer'",
        ],
    );
    // Ohne `"use strict"` ist `this` beim Aufruf ohne Empfänger das globale
    // Objekt, mit ist es *undefined*, und strikt wirft eine Zuweisung an
    // einen unbekannten Namen.
    assert_eq!(
        compile_handler(&mut agent, realm, "onload", &["event"], "return this", &[]),
        None
    );
    check(&mut agent, realm, &["handler() === globalThis"]);
    let strict = "'use strict'; unbekannt = 1;";
    assert_eq!(
        compile_handler(&mut agent, realm, "onload", &["event"], strict, &["outer"]),
        None
    );
    check(
        &mut agent,
        realm,
        &["try { handler(); false } catch (e) { e instanceof ReferenceError }"],
    );
    // `onerror` am Fenster bekommt fünf Parameter.
    let parameters = ["event", "source", "lineno", "colno", "error"];
    assert_eq!(
        compile_handler(
            &mut agent,
            realm,
            "onerror",
            &parameters,
            "return lineno",
            &[]
        ),
        None
    );
    check(
        &mut agent,
        realm,
        &[
            "handler.length === 5 && handler('m', 'f', 7) === 7",
            "handler.toString() === \
             'function onerror(event, source, lineno, colno, error) {\\nreturn lineno\\n}'",
        ],
    );
}

#[test]
fn event_handler_bodies_stay_inside_their_function() {
    let (mut agent, realm) = platform();
    for body in [
        "}",
        "{",
        "}); (function () {",
        "return 1 } function f() {",
        "let event;",
        "'use strict'; with (a) {}",
        "await 1",
        "yield 1",
        "super.x",
        "new.target; }",
    ] {
        assert_eq!(
            compile_handler(&mut agent, realm, "onclick", &["event"], body, &[]),
            Some("SyntaxError".to_owned()),
            "{body}"
        );
    }
    // Eine Funktion ohne `function` davor gibt es nicht: `await` und `yield`
    // sind im nicht strikten Rumpf gewöhnliche Namen.
    assert_eq!(
        compile_handler(
            &mut agent,
            realm,
            "onclick",
            &["event"],
            "var yield, await; new.target",
            &[]
        ),
        None
    );
}

// Paar-Iteratoren und Puffer

static PAIRS_OBJECT: Builtin = Builtin {
    name: "Pairs",
    length: 0,
    constructor: true,
    behaviour: construct_pairs,
};
static PAIRS_OPERATIONS: [Builtin; 1] = [entry("add", 2, pairs_add)];
static PAIRS_STATIC: [Builtin; 6] = [
    entry("copy", 1, pairs_copy),
    entry("copyShared", 1, pairs_copy_shared),
    entry("fill", 2, pairs_fill),
    entry("range", 3, pairs_range),
    entry("later", 1, pairs_later),
    entry("refuse", 0, pairs_refuse),
];

/// `Pairs` mit `iterable<any, any>`: Schlüssel und Werte stehen
/// abwechselnd in einem Array im ersten Platz.
static PAIRS: Interface = Interface {
    operations: &PAIRS_OPERATIONS,
    static_operations: &PAIRS_STATIC,
    pair_iterable: Some(pairs_pair),
    ..Interface::new("Pairs", &PAIRS_OBJECT)
};

static OTHER_PAIRS_OBJECT: Builtin = Builtin {
    name: "OtherPairs",
    length: 0,
    constructor: true,
    behaviour: construct_other_pairs,
};

/// Eine zweite Schnittstelle mit denselben Paaren, für die Markenprüfung.
static OTHER_PAIRS: Interface = Interface {
    pair_iterable: Some(pairs_pair),
    ..Interface::new("OtherPairs", &OTHER_PAIRS_OBJECT)
};

/// `constructor(any... items)`: die Argumente als Paare.
fn construct_pairs<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    require_new_target(agent, call)?;
    let array =
        crate::operations::create_array_from_list(agent, scope, call.realm, call.arguments)?;
    create_platform_object_for(agent, scope, call, &PAIRS, &[array])
}

fn construct_other_pairs<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    require_new_target(agent, call)?;
    let array =
        crate::operations::create_array_from_list(agent, scope, call.realm, call.arguments)?;
    create_platform_object_for(agent, scope, call, &OTHER_PAIRS, &[array])
}

/// Das Element `index` des Arrays `array`.
fn array_item<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    array: Local<'_>,
    index: usize,
) -> Completion<Local<'s>> {
    let key = agent.key_from_units(scope, &units(&index.to_string()))?;
    get(agent, scope, array, key)
}

fn array_length(agent: &mut Agent, scope: &Scope, array: Local<'_>) -> Completion<usize> {
    let key = agent.key_from_units(scope, &units("length"))?;
    let length = get(agent, scope, array, key)?;
    Ok(agent.heap().get(length).as_number().unwrap_or(0.0) as usize)
}

fn pairs_pair<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    object: Local<'_>,
    index: usize,
) -> Completion<Option<(Local<'s>, Local<'s>)>> {
    let array = slot(agent, scope, object, 0);
    if index * 2 + 1 >= array_length(agent, scope, array)? {
        return Ok(None);
    }
    let key = array_item(agent, scope, array, index * 2)?;
    let value = array_item(agent, scope, array, index * 2 + 1)?;
    Ok(Some((key, value)))
}

/// `add(key, value)`
fn pairs_add<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &PAIRS)?;
    let array = slot(agent, scope, this, 0);
    for index in 0..2 {
        let length = array_length(agent, scope, array)?;
        let key = agent.key_from_units(scope, &units(&length.to_string()))?;
        let value = call.argument(agent, scope, index);
        crate::operations::create_data_property_or_throw(agent, scope, array, key, value)?;
    }
    Ok(idl::undefined(agent, scope))
}

/// `static Uint8Array copy(BufferSource source)`
fn pairs_copy<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let source = call.argument(agent, scope, 0);
    if !is_buffer_source(agent, scope, source)? {
        return Err(throw_type_error(agent));
    }
    let bytes = buffer_source_bytes(agent, scope, source)?;
    create_uint8_array(agent, scope, call.realm, &bytes)
}

/// `static Uint8Array copyShared(AllowSharedBufferSource source)`
fn pairs_copy_shared<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let source = call.argument(agent, scope, 0);
    if !is_allow_shared_buffer_source(agent, scope, source)? {
        return Err(throw_type_error(agent));
    }
    let bytes = buffer_source_bytes(agent, scope, source)?;
    create_uint8_array(agent, scope, call.realm, &bytes)
}

/// `static unsigned long fill(octet value, [AllowShared] Uint8Array
/// destination)`: füllt die Sicht mit `value` und gibt ihre Länge.
fn pairs_fill<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let value = call.argument(agent, scope, 0);
    let value = to_long(agent, scope, value, Integer::Wrap)?;
    let destination = call.argument(agent, scope, 1);
    let Some(length) = uint8_array_length(agent, scope, destination)? else {
        return Err(throw_type_error(agent));
    };
    let byte = u8::try_from(value & 0xFF).unwrap_or(0);
    write_uint8_array(agent, scope, destination, &vec![byte; length])?;
    // Mehr, als hineinpasst, schreibt es nicht.
    write_uint8_array(
        agent,
        scope,
        destination,
        &vec![0; length.saturating_add(1)],
    )?;
    Ok(agent.heap().local(
        scope,
        Value::number(f64::from(u32::try_from(length).unwrap_or(0))),
    ))
}

/// `static ArrayBuffer range(ArrayBuffer buffer, long offset, long length)`
fn pairs_range<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let buffer = call.argument(agent, scope, 0);
    let offset = call.argument(agent, scope, 1);
    let offset = to_long(agent, scope, offset, Integer::Wrap)?;
    let length = call.argument(agent, scope, 2);
    let length = to_long(agent, scope, length, Integer::Wrap)?;
    let bytes = array_buffer_bytes(
        agent,
        buffer,
        usize::try_from(offset).unwrap_or(0),
        usize::try_from(length).unwrap_or(0),
    )?;
    create_array_buffer(agent, scope, call.realm, &bytes)
}

/// `static Promise<any> later(any value)`
fn pairs_later<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let value = call.argument(agent, scope, 0);
    promise_resolved_with(agent, scope, call.realm, value)
}

/// `static Promise<undefined> refuse()`: abgelehnt mit einem TypeError.
fn pairs_refuse<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let failed: Completion<Local<'_>> = Err(throw_type_error(agent));
    promise_from_result(agent, scope, call.realm, failed)
}

/// Ein Host mit `Pairs` und `OtherPairs`.
struct PairPlatform;

impl Host for PairPlatform {
    fn define_global_properties(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        realm: RealmId,
    ) -> Completion<()> {
        for interface in [&PAIRS, &OTHER_PAIRS] {
            define_interface(agent, scope, realm, interface)?;
        }
        Ok(())
    }
}

#[test]
fn pair_iterators_follow_webidl() {
    let (mut agent, realm) = agent_with(Rc::new(PairPlatform), false);
    check(
        &mut agent,
        realm,
        &[
            "Pairs.prototype[Symbol.iterator] === Pairs.prototype.entries",
            "['entries', 'keys', 'values', 'forEach'].every(name => { \
               var d = Object.getOwnPropertyDescriptor(Pairs.prototype, name); \
               return d.writable && d.enumerable && d.configurable \
                 && d.value.name === name && d.value.length === (name === 'forEach' ? 1 : 0); })",
            "var d = Object.getOwnPropertyDescriptor(Pairs.prototype, Symbol.iterator); \
             d.writable && !d.enumerable && d.configurable",
            "var proto = Object.getPrototypeOf(new Pairs().entries()); \
             Object.getPrototypeOf(proto) === Object.getPrototypeOf(Object.getPrototypeOf([].values()))",
            "proto[Symbol.toStringTag] === 'Pairs Iterator' \
             && String(new Pairs().keys()) === '[object Pairs Iterator]' \
             && Object.getOwnPropertyNames(proto).join() === 'next'",
            "var n = Object.getOwnPropertyDescriptor(proto, 'next'); \
             n.writable && n.enumerable && n.configurable && n.value.length === 0 \
             && n.value.name === 'next'",
            "proto === Object.getPrototypeOf(new Pairs().values()) \
             && proto !== Object.getPrototypeOf(new OtherPairs().values())",
            "JSON.stringify([...new Pairs('a', 1, 'b', 2)]) === '[[\"a\",1],[\"b\",2]]'",
            "var p = new Pairs('a', 1, 'b', 2); [...p.keys()].join() === 'a,b' \
             && [...p.values()].join() === '1,2'",
            // Ein Iterator sieht, was danach dazukommt.
            "var it = p.keys(); it.next().value === 'a' && (p.add('c', 3), true) \
             && it.next().value === 'b' && it.next().value === 'c' && it.next().done",
            "var seen = []; var q = new Pairs('a', 1); \
             q.forEach(function (v, k, o) { seen.push(k + v + (o === q) + this.x); \
               if (k === 'a') q.add('b', 2); }, { x: '!' }); \
             seen.join() === 'a1true!,b2true!'",
        ],
    );
    for source in [
        "Pairs.prototype.entries.call(new OtherPairs())",
        "Pairs.prototype.forEach.call({}, () => {})",
        "new Pairs().forEach(1)",
        "Object.getPrototypeOf(new OtherPairs().keys()).next.call(new Pairs().keys())",
        "proto.next.call({})",
        "proto.next.call(new Pairs())",
    ] {
        assert_eq!(run(&mut agent, realm, source), "TypeError", "{source}");
    }
    // Ziel und Index überleben eine Sammlung.
    check(
        &mut agent,
        realm,
        &["var kept = new Pairs('x', [1], 'y', [2]).values(); kept.next(); true"],
    );
    agent.heap_mut().collect();
    agent.heap().verify().expect("gültiger Heap");
    check(
        &mut agent,
        realm,
        &["kept.next().value[0] === 2 && kept.next().done"],
    );
}

#[test]
fn buffer_sources_copy_and_create_buffers() {
    let (mut agent, realm) = agent_with(Rc::new(PairPlatform), false);
    check(
        &mut agent,
        realm,
        &[
            "Pairs.copy(new Uint8Array([1, 2, 3]).subarray(1)).join() === '2,3'",
            "Pairs.copy(new DataView(new Uint8Array([4, 5, 6]).buffer, 1, 1)).join() === '5'",
            "var c = Pairs.copy(new Uint8Array([7, 8]).buffer); \
             c.join() === '7,8' && c instanceof Uint8Array && c.buffer instanceof ArrayBuffer",
            "Pairs.copy(new Uint16Array([0x102])).length === 2",
            "var b = new ArrayBuffer(4); var v = new Uint8Array(b); b.transfer(); \
             Pairs.copy(v).length === 0 && Pairs.copy(b).length === 0",
            "new Uint8Array(Pairs.range(new Uint8Array([1, 2, 3, 4]).buffer, 1, 2)).join() === '2,3'",
            "Pairs.range(new Uint8Array([1]).buffer, 1, 2).byteLength === 0",
            "Pairs.range(new Uint8Array([1]), 0, 1).byteLength === 0",
            "Pairs.copyShared(new Uint8Array(new SharedArrayBuffer(2)).fill(9)).join() === '9,9'",
            "Pairs.copyShared(new SharedArrayBuffer(1)).join() === '0'",
            "Pairs.copyShared(new Uint8Array([3, 4]).subarray(1)).join() === '4'",
            "var s = new Uint8Array(new SharedArrayBuffer(4)); \
             Pairs.fill(7, s.subarray(1, 3)) === 2 && s.join() === '0,7,7,0'",
            "var a = new Uint8Array(new ArrayBuffer(4), 1); Pairs.fill(258, a) === 3 && \
             new Uint8Array(a.buffer).join() === '0,2,2,2'",
            "var d = new ArrayBuffer(4); var dv = new Uint8Array(d); d.transfer(); Pairs.fill(1, dv) === 0",
        ],
    );
    for source in [
        "Pairs.copyShared(new SharedArrayBuffer(2, { maxByteLength: 4 }))",
        "Pairs.copyShared(new Uint8Array(new ArrayBuffer(2, { maxByteLength: 4 })))",
        "Pairs.copyShared('x')",
        "Pairs.fill(1, new Uint8ClampedArray(2))",
        "Pairs.fill(1, new Uint16Array(2))",
        "Pairs.fill(1, new DataView(new ArrayBuffer(2)))",
        "Pairs.fill(1, new Uint8Array(new ArrayBuffer(2, { maxByteLength: 4 })))",
    ] {
        assert_eq!(run(&mut agent, realm, source), "TypeError", "{source}");
    }
    for source in [
        "Pairs.copy(new ArrayBuffer(2, { maxByteLength: 4 }))",
        "Pairs.copy(new Uint8Array(new ArrayBuffer(2, { maxByteLength: 4 })))",
        "Pairs.copy(new Uint8Array(new SharedArrayBuffer(2)))",
        "Pairs.copy(new SharedArrayBuffer(2))",
        "Pairs.copy('x')",
    ] {
        assert_eq!(run(&mut agent, realm, source), "TypeError", "{source}");
    }
    check(
        &mut agent,
        realm,
        &["var log = []; Pairs.later(5).then(v => log.push(v)); \
           Pairs.later(Pairs.later(6)).then(v => log.push(v)); \
           Pairs.refuse().catch(e => log.push(e instanceof TypeError)); log.length === 0"],
    );
    agent.run_jobs().expect("Jobs");
    check(&mut agent, realm, &["log.join() === '5,true,6'"]);
}

// Setlike-Deklarationen

static TAGS_OBJECT: Builtin = Builtin {
    name: "Tags",
    length: 0,
    constructor: true,
    behaviour: construct_tags,
};
static TAGS_STATIC: [Builtin; 1] = [entry("log", 1, tags_log)];
static TAGS_SETLIKE: Setlike = Setlike {
    slot: 1,
    writable: true,
    convert: idl::to_dom_string,
    changed: Some(tags_changed),
};

/// `Tags` mit `setlike<DOMString>`: Platz 0 hält ein Array, in das die
/// Meldungen der Änderungen kommen, Platz 1 die Einträge. Der Wert
/// „refuse“ lässt die Meldung scheitern.
static TAGS: Interface = Interface {
    static_operations: &TAGS_STATIC,
    setlike: Some(&TAGS_SETLIKE),
    ..Interface::new("Tags", &TAGS_OBJECT)
};

static FIXED_TAGS_OBJECT: Builtin = Builtin {
    name: "FixedTags",
    length: 0,
    constructor: true,
    behaviour: construct_fixed_tags,
};
static FIXED_TAGS_SETLIKE: Setlike = Setlike {
    slot: 1,
    writable: false,
    convert: idl::to_dom_string,
    changed: None,
};

/// `FixedTags` mit `readonly setlike<DOMString>`.
static FIXED_TAGS: Interface = Interface {
    setlike: Some(&FIXED_TAGS_SETLIKE),
    ..Interface::new("FixedTags", &FIXED_TAGS_OBJECT)
};

static OWN_ADD_OBJECT: Builtin = Builtin {
    name: "OwnAdd",
    length: 0,
    constructor: true,
    behaviour: construct_own_add,
};
static OWN_ADD_OPERATIONS: [Builtin; 1] = [entry("add", 1, own_add)];

/// `OwnAdd` mit eigener Operation `add` und `setlike<DOMString>`.
static OWN_ADD: Interface = Interface {
    operations: &OWN_ADD_OPERATIONS,
    setlike: Some(&FIXED_TAGS_SETLIKE_WRITABLE),
    ..Interface::new("OwnAdd", &OWN_ADD_OBJECT)
};
static FIXED_TAGS_SETLIKE_WRITABLE: Setlike = Setlike {
    slot: 1,
    writable: true,
    convert: idl::to_dom_string,
    changed: None,
};

/// Ein neues Objekt von `interface` mit einem leeren Log und leeren
/// Einträgen.
fn construct_with_entries<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    interface: &'static Interface,
) -> Completion<Local<'s>> {
    require_new_target(agent, call)?;
    let log = crate::operations::create_array_from_list(agent, scope, call.realm, &[])?;
    let entries = create_set_entries(agent, scope, call.realm)?;
    create_platform_object_for(agent, scope, call, interface, &[log, entries])
}

fn construct_tags<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    construct_with_entries(agent, scope, call, &TAGS)
}

fn construct_fixed_tags<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    construct_with_entries(agent, scope, call, &FIXED_TAGS)
}

fn construct_own_add<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    construct_with_entries(agent, scope, call, &OWN_ADD)
}

/// `add()` von `OwnAdd`: „own“.
fn own_add<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    _: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    Ok(agent.heap_mut().alloc_string(scope, &units("own"))?)
}

/// `static DOMString log(Tags tags)`: die Meldungen, mit Komma getrennt.
fn tags_log<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let tags = call.argument(agent, scope, 0);
    if !implements(agent, tags, &TAGS) {
        return Err(throw_type_error(agent));
    }
    let log = slot(agent, scope, tags, 0);
    let key = agent.key_from_units(scope, &units("join"))?;
    let join = get(agent, scope, log, key)?;
    crate::operations::call(agent, scope, join, log, &[])
}

/// Schreibt die Änderung als „+wert“, „-wert“ oder „clear“ ins Log.
fn tags_changed(
    agent: &mut Agent,
    scope: &Scope,
    object: Local<'_>,
    change: SetChange<'_>,
) -> Completion<()> {
    let (sign, value) = match change {
        SetChange::Added(value) => ("+", Some(value)),
        SetChange::Deleted(value) => ("-", Some(value)),
        SetChange::Cleared => ("clear", None),
    };
    let mut entry = units(sign);
    if let Some(value) = value {
        let text = idl::string_units(agent, value);
        if text == units("refuse") {
            return Err(throw_type_error(agent));
        }
        entry.extend(text);
    }
    let entry = agent.heap_mut().alloc_string(scope, &entry)?;
    let log = slot(agent, scope, object, 0);
    let length = array_length(agent, scope, log)?;
    let key = agent.key_from_units(scope, &units(&length.to_string()))?;
    crate::operations::create_data_property_or_throw(agent, scope, log, key, entry)?;
    Ok(())
}

/// Ein Host mit `Tags`, `FixedTags` und `OwnAdd`.
struct SetPlatform;

impl Host for SetPlatform {
    fn define_global_properties(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        realm: RealmId,
    ) -> Completion<()> {
        for interface in [&TAGS, &FIXED_TAGS, &OWN_ADD] {
            define_interface(agent, scope, realm, interface)?;
        }
        Ok(())
    }
}

#[test]
fn setlike_declarations_follow_webidl() {
    let (mut agent, realm) = agent_with(Rc::new(SetPlatform), false);
    check(
        &mut agent,
        realm,
        &[
            // Die Eigenschaften am Prototyp.
            "Tags.prototype[Symbol.iterator] === Tags.prototype.values && \
             Tags.prototype.keys === Tags.prototype.values",
            "var d = Object.getOwnPropertyDescriptor(Tags.prototype, 'size'); \
             d.enumerable && d.configurable && d.set === undefined && d.get.name === 'get size' \
             && d.get.length === 0",
            "[['entries', 0], ['values', 0], ['forEach', 1], ['has', 1], ['add', 1], \
              ['delete', 1], ['clear', 0]].every(([name, length]) => { \
               var d = Object.getOwnPropertyDescriptor(Tags.prototype, name); \
               return d.writable && d.enumerable && d.configurable \
                 && d.value.name === name && d.value.length === length; })",
            "var d = Object.getOwnPropertyDescriptor(Tags.prototype, Symbol.iterator); \
             d.writable && !d.enumerable && d.configurable",
            "!('add' in FixedTags.prototype) && !('delete' in FixedTags.prototype) && \
             !('clear' in FixedTags.prototype) && 'has' in FixedTags.prototype",
            "var o = new OwnAdd(); o.add('x') === 'own' && o.size === 0 && \
             typeof OwnAdd.prototype.delete === 'function'",
            // Werte werden Zeichenketten; `add` gibt das Objekt zurück.
            "var t = new Tags(); t.add(1) === t && t.has('1') && t.has(1) && t.size === 1 \
             && !t.has('2')",
            "t.add('b'); t.add('1'); [...t].join() === '1,b' && \
             [...t.entries()].map(e => e.join(':')).join() === '1:1,b:b'",
            "Object.getPrototypeOf(t.values()) === Object.getPrototypeOf(new Set().values())",
            // Ändern während des Laufs wie bei einem Set.
            "t.add('c'); var it = t.values(); it.next(); t.delete('b'); \
             var n = it.next(); n.value === 'c' && !n.done && it.next().done",
            "var seen = []; var self = {}; t.forEach(function (v, k, o) { \
             seen.push(v + k + (o === t) + (this === self)); if (v === '1') t.add('d'); }, self); \
             seen.join() === '11truetrue,cctruetrue,ddtruetrue'",
            "t.delete('zz') === false && t.delete('d') === true && t.size === 2",
            "t.clear(); t.size === 0 && [...t].length === 0",
            // Die Meldungen nur für echte Änderungen; eine gescheiterte
            // Meldung nimmt den Wert wieder heraus.
            "Tags.log(t) === '+1,+b,+c,-b,+d,-d,clear'",
            "try { t.add('refuse'); false } catch (e) { e instanceof TypeError && !t.has('refuse') \
             && t.size === 0 }",
            // Die Marke von `this`.
            "try { Tags.prototype.has.call(new Set(['a']), 'a'); false } \
             catch (e) { e instanceof TypeError }",
            "try { Tags.prototype.values.call(new FixedTags()); false } \
             catch (e) { e instanceof TypeError }",
            "try { Object.getOwnPropertyDescriptor(Tags.prototype, 'size').get.call({}); false } \
             catch (e) { e instanceof TypeError }",
            "try { t.forEach(5); false } catch (e) { e instanceof TypeError }",
            "try { t.add(Symbol()); false } catch (e) { e instanceof TypeError }",
        ],
    );
}
