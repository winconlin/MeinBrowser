//! Die eingebauten Objekte (Abschnitte 19 bis 28), soweit es sie gibt. Jede
//! Familie hat ein Modul mit ihrer Tabelle aus [`Builtin`]-Einträgen und
//! einer Funktion, die sie in einem neuen Realm anlegt.
//!
//! Vollständig sind %Object% mit %Object.prototype% (Welle 8a des Plans),
//! %Function.prototype% mit gebundenen Funktionen und %Array% mit
//! %Array.prototype% (Welle 8b), die Fehlerkonstruktoren mit
//! `Error.isError`, %Symbol% mit der Registry für `Symbol.for`, %Boolean%,
//! %Number%, %Math% und die globalen Funktionen `isFinite`, `isNaN`,
//! `parseFloat` und `parseInt` (Welle 8c), %Iterator% mit
//! %Iterator.prototype% und den Iterator-Helfern und %JSON% (Welle 8d)
//! sowie %Map% und %Set% mit ihren Prototypen und Iteratoren (Welle 8e),
//! %Reflect% und %Proxy% (Welle 8f), %String% mit %String.prototype% und
//! %RegExp% mit %RegExp.prototype% und %RegExpStringIteratorPrototype%
//! (Welle 8g), %BigInt% mit %BigInt.prototype% (Welle 8h), %Date% mit
//! %Date.prototype% (Welle 8i), %ArrayBuffer% und %DataView% mit ihren
//! Prototypen (Welle 8j, Teil 1) und die typisierten Arrays mit
//! %TypedArray%, %TypedArray.prototype%, den zwölf Konstruktoren und
//! Base64 und Hex an %Uint8Array% (Welle 8j, Teil 2) sowie %WeakMap%,
//! %WeakSet%, %WeakRef% und %FinalizationRegistry% mit ihren Prototypen
//! (Welle 8k) und %SharedArrayBuffer% mit seinem Prototyp und %Atomics%
//! (letzter Teil von Schritt 8); %Function% selbst wartet auf `eval`.
//! Dazu kommen, was `for`-`of` und die Ausbreitung brauchen: die
//! Iteratoren für Arrays, typisierte Arrays und Zeichenketten mit den
//! Methoden für @@iterator. Generatoren und async-Generatoren bringen ihre Prototypen
//! mit `next`, `return` und `throw` mit, async-Funktionen ihren Prototyp,
//! und `for await` braucht %AsyncIteratorPrototype% und
//! %AsyncFromSyncIteratorPrototype%. %Promise% ist vollständig, mit
//! %AggregateError% für `Promise.any`. Die übrigen eingebauten Objekte
//! kommen in Wellen (Schritt 8 des Plans).
//!
//! Wo nichts anderes steht, sind Eigenschaften eingebauter Objekte
//! beschreibbar und konfigurierbar, aber nicht aufzählbar (Abschnitt 18).

#![forbid(unsafe_code)]

mod array;
mod array_buffer;
mod async_function;
mod async_generator;
mod async_iterator;
mod atomics;
mod bigint;
mod boolean;
mod collection;
pub(crate) mod data_view;
mod date;
mod disposable;
mod disposable_stack;
mod error;
mod function;
mod generator;
mod global;
mod iterator;
pub(crate) mod json;
mod map;
mod math;
mod number;
mod object;
mod promise;
mod proxy;
mod reflect;
mod regexp;
mod set;
mod shared_array_buffer;
mod string;
pub(crate) mod structured_clone;
mod symbol;
mod temporal;
mod typed_array;
mod weak_collection;
mod weak_ref;

use crate::agent::{Agent, Completion};
use crate::builtin::{Builtin, BuiltinCall, create_builtin_function};
use crate::descriptor::PropertyDescriptor;
use crate::heap::{Local, Scope};
use crate::key::{PropertyKey, WellKnownSymbol};
use crate::operations::define_property_or_throw;
use crate::realm::{Intrinsic, RealmId};
use crate::value::Value;

pub(crate) use date::date_create;
pub(crate) use disposable::create_disposable_resource;
pub(crate) use error::suppressed_error_create;
pub(crate) use function::HAS_INSTANCE as FUNCTION_PROTOTYPE_HAS_INSTANCE;
pub(crate) use function::PROTOTYPE as FUNCTION_PROTOTYPE;
pub(crate) use math::random_seed;
pub(crate) use regexp::regexp_create as create_regexp;
pub(crate) use set::{
    set_entries_add, set_entries_clear, set_entries_create, set_entries_delete,
    set_entries_for_each, set_entries_has, set_entries_iterator, set_entries_size,
};
pub(crate) use weak_ref::cleanup_finalization_registry;

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// Legt die eingebauten Objekte an, die auf %Object.prototype%,
/// %Function.prototype% und den Prototypen der primitiven Werte aufbauen.
pub(crate) fn create_intrinsics(
    agent: &mut Agent,
    scope: &Scope,
    realm: RealmId,
) -> Completion<()> {
    function::create(agent, scope, realm)?;
    object::create(agent, scope, realm)?;
    iterator::create(agent, scope, realm)?;
    async_iterator::create(agent, scope, realm)?;
    async_generator::create(agent, scope, realm)?;
    generator::create(agent, scope, realm)?;
    async_function::create(agent, scope, realm)?;
    array::create(agent, scope, realm)?;
    string::create(agent, scope, realm)?;
    regexp::create(agent, scope, realm)?;
    symbol::create(agent, scope, realm)?;
    error::create(agent, scope, realm)?;
    boolean::create(agent, scope, realm)?;
    // %parseFloat% und %parseInt% vor %Number%, das sie übernimmt.
    global::create(agent, scope, realm)?;
    number::create(agent, scope, realm)?;
    bigint::create(agent, scope, realm)?;
    date::create(agent, scope, realm)?;
    math::create(agent, scope, realm)?;
    json::create(agent, scope, realm)?;
    map::create(agent, scope, realm)?;
    set::create(agent, scope, realm)?;
    weak_collection::create(agent, scope, realm)?;
    array_buffer::create(agent, scope, realm)?;
    shared_array_buffer::create(agent, scope, realm)?;
    atomics::create(agent, scope, realm)?;
    data_view::create(agent, scope, realm)?;
    typed_array::create(agent, scope, realm)?;
    reflect::create(agent, scope, realm)?;
    proxy::create(agent, scope, realm)?;
    weak_ref::create(agent, scope, realm)?;
    disposable_stack::create(agent, scope, realm)?;
    temporal::create(agent, scope, realm)?;
    promise::create(agent, scope, realm)
}

/// Verbindet einen Konstruktor mit seinem Prototyp: `prototype` am
/// Konstruktor ist weder beschreibbar noch aufzählbar noch konfigurierbar,
/// `constructor` am Prototyp hat die üblichen Attribute. So steht es bei
/// jedem Konstruktor, etwa in den Abschnitten 20.1.2.21 und 20.1.3.1.
fn link_constructor(
    agent: &mut Agent,
    scope: &Scope,
    constructor: Local<'_>,
    prototype: Local<'_>,
) -> Completion<()> {
    let key = agent.key_from_units(scope, &units("prototype"))?;
    let descriptor = PropertyDescriptor::data(prototype, false, false, false);
    define_property_or_throw(agent, scope, constructor, key, &descriptor)?;
    let key = agent.key_from_units(scope, &units("constructor"))?;
    let descriptor = PropertyDescriptor::data(constructor, true, false, true);
    define_property_or_throw(agent, scope, prototype, key, &descriptor)
}

/// Ein Konstruktor wie %GeneratorFunction%, dessen Aufruf
/// CreateDynamicFunction (Abschnitt 20.2.1.1.1) ist: Sein Prototyp ist
/// %Function%, und `prototype` und `constructor` zwischen ihm und
/// `prototype` sind nicht beschreibbar, nur `constructor` ist
/// konfigurierbar (etwa Abschnitte 27.6.2.2 und 27.6.3.1).
fn create_dynamic_constructor(
    agent: &mut Agent,
    scope: &Scope,
    realm: RealmId,
    builtin: &'static Builtin,
    prototype: Local<'_>,
    intrinsic: Intrinsic,
) -> Completion<()> {
    let constructor = create_builtin_function(agent, scope, realm, builtin)?;
    let function = agent.intrinsic(scope, realm, Intrinsic::Function);
    crate::object::set_prototype_of(agent, constructor, Some(function))?;
    let key = agent.key_from_units(scope, &units("prototype"))?;
    let descriptor = PropertyDescriptor::data(prototype, false, false, false);
    define_property_or_throw(agent, scope, constructor, key, &descriptor)?;
    let key = agent.key_from_units(scope, &units("constructor"))?;
    let descriptor = PropertyDescriptor::data(constructor, false, false, true);
    define_property_or_throw(agent, scope, prototype, key, &descriptor)?;
    agent.set_intrinsic(realm, intrinsic, constructor);
    Ok(())
}

/// Eine eingebaute Funktion als Eigenschaft von `object` mit einem bekannten
/// Symbol als Schlüssel, mit den üblichen Attributen. Ihr Name aus dem
/// Eintrag lautet etwa `"[Symbol.iterator]"`.
fn define_symbol_function<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    realm: RealmId,
    object: Local<'_>,
    symbol: WellKnownSymbol,
    builtin: &'static Builtin,
) -> Completion<Local<'s>> {
    let function = create_builtin_function(agent, scope, realm, builtin)?;
    define_symbol_property(agent, scope, object, symbol, function)?;
    Ok(function)
}

/// `value` als Eigenschaft von `object` mit einem bekannten Symbol als
/// Schlüssel, beschreibbar und konfigurierbar, nicht aufzählbar.
fn define_symbol_property(
    agent: &mut Agent,
    scope: &Scope,
    object: Local<'_>,
    symbol: WellKnownSymbol,
    value: Local<'_>,
) -> Completion<()> {
    let key = PropertyKey::Symbol(agent.well_known_symbol(scope, symbol));
    let descriptor = PropertyDescriptor::data(value, true, false, true);
    define_property_or_throw(agent, scope, object, key, &descriptor)
}

/// @@toStringTag mit der Zeichenkette `tag`: nur konfigurierbar, wie bei
/// allen Prototypen, die eine haben (etwa Abschnitt 23.1.5.2.2).
fn define_to_string_tag(
    agent: &mut Agent,
    scope: &Scope,
    object: Local<'_>,
    tag: &str,
) -> Completion<()> {
    let value = agent.heap_mut().alloc_string(scope, &units(tag))?;
    let key = PropertyKey::Symbol(agent.well_known_symbol(scope, WellKnownSymbol::ToStringTag));
    let descriptor = PropertyDescriptor::data(value, false, false, true);
    define_property_or_throw(agent, scope, object, key, &descriptor)
}

/// Die Funktionen einer Tabelle als Eigenschaften von `object`.
fn define_functions(
    agent: &mut Agent,
    scope: &Scope,
    realm: RealmId,
    object: Local<'_>,
    table: &'static [Builtin],
) -> Completion<()> {
    for builtin in table {
        crate::builtin::define_builtin_function(agent, scope, realm, object, builtin)?;
    }
    Ok(())
}

/// Eine eingebaute Funktion als Methode von `object` unter ihrem Namen, mit
/// den üblichen Attributen. Das Funktionsobjekt, für Eigenschaften, die
/// dieselbe Funktion haben, etwa @@iterator.
fn define_method<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    realm: RealmId,
    object: Local<'_>,
    builtin: &'static Builtin,
) -> Completion<Local<'s>> {
    let function = create_builtin_function(agent, scope, realm, builtin)?;
    let key = agent.key_from_units(scope, &units(builtin.name))?;
    let descriptor = PropertyDescriptor::data(function, true, false, true);
    define_property_or_throw(agent, scope, object, key, &descriptor)?;
    Ok(function)
}

/// Ein Accessor `name` ohne Setter, konfigurierbar und nicht aufzählbar,
/// wie `size` von Maps und Sets. Der Name des Getters steht im Eintrag,
/// etwa `"get size"`.
fn define_getter(
    agent: &mut Agent,
    scope: &Scope,
    realm: RealmId,
    object: Local<'_>,
    name: &str,
    getter: &'static Builtin,
) -> Completion<()> {
    let getter = create_builtin_function(agent, scope, realm, getter)?;
    let undefined = agent.heap().local(scope, Value::UNDEFINED);
    let key = agent.key_from_units(scope, &units(name))?;
    let descriptor = PropertyDescriptor::accessor(getter, undefined, false, true);
    define_property_or_throw(agent, scope, object, key, &descriptor)
}

static SPECIES: Builtin = Builtin {
    name: "get [Symbol.species]",
    length: 0,
    constructor: false,
    behaviour: species,
};

/// get C [ %Symbol.species% ] am Konstruktor `constructor`, etwa
/// Abschnitt 24.1.2.3: ein Accessor ohne Setter, konfigurierbar und nicht
/// aufzählbar.
fn define_species(
    agent: &mut Agent,
    scope: &Scope,
    realm: RealmId,
    constructor: Local<'_>,
) -> Completion<()> {
    let getter = create_builtin_function(agent, scope, realm, &SPECIES)?;
    let undefined = agent.heap().local(scope, Value::UNDEFINED);
    let key = PropertyKey::Symbol(agent.well_known_symbol(scope, WellKnownSymbol::Species));
    let descriptor = PropertyDescriptor::accessor(getter, undefined, false, true);
    define_property_or_throw(agent, scope, constructor, key, &descriptor)
}

/// Der Getter von @@species: *this*.
fn species<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let heap = agent.heap();
    Ok(heap.local(scope, heap.get(arguments.this)))
}
