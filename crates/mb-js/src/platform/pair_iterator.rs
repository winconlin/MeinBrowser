//! *Pair iterators* (WebIDL, Abschnitte 3.7.9 und 3.7.10, `iterable<K,
//! V>`): `entries`, `keys`, `values`, `forEach` und @@iterator am
//! Prototyp einer Schnittstelle mit [`Interface::pair_iterable`], das
//! Prototypobjekt ihrer Iteratoren mit `next` und die Iteratoren selbst
//! (*default iterator objects*).
//!
//! Die Funktionen sind Closures ([`create_builtin_closure`]), die die
//! Nummer der Schnittstelle einfangen; so prüft jede, ob `this` zu ihrer
//! Schnittstelle gehört. Ein Iterator ist ein Plattformobjekt ohne
//! Schnittstelle: Sein internes Feld hält statt der Nummer der
//! Schnittstelle `ITERATOR_BASE - number` ([`iterator_marker`]), seine
//! Plätze Ziel, Art und Index. Die Paare liest jeder Schritt neu
//! ([`PairGetter`]), also sieht ein Iterator, was sich am Ziel ändert, wie
//! es *value pairs to iterate over* verlangt.

use super::{INTERFACE, Interface, MARKER_SPAN, ensure_objects, units};
use crate::agent::{Agent, Completion, ErrorKind};
use crate::builtin::{Behaviour, Builtin, BuiltinCall, create_builtin_closure};
use crate::descriptor::PropertyDescriptor;
use crate::heap::{Local, ObjectClass, OutOfMemory, Scope};
use crate::iterator::create_iterator_result_object;
use crate::key::{PropertyKey, WellKnownSymbol};
use crate::object::{INLINE, ordinary_object_create};
use crate::operations::{self, create_array_from_list, define_property_or_throw, is_callable};
use crate::realm::{Intrinsic, RealmId};
use crate::value::{Kind, Value};

/// Die Plätze eines Iterators: [[target]], [[kind]] und [[index]].
const TARGET: usize = INTERFACE + 1;
const KIND: usize = INTERFACE + 2;
const INDEX: usize = INTERFACE + 3;

/// Die Arten eines Iterators (*kind*).
const KEY: i32 = 0;
const VALUE: i32 = 1;
const KEY_AND_VALUE: i32 = 2;

/// Wo die Marken der Iteratoren beginnen: unter denen der Objekte der
/// benannten Eigenschaften (`-1 - number`, siehe
/// [`super::named_properties_of`]).
const ITERATOR_BASE: i32 = -1 - MARKER_SPAN;

static ENTRIES: Builtin = method("entries", 0, entries);
static KEYS: Builtin = method("keys", 0, keys);
static VALUES: Builtin = method("values", 0, values);
static FOR_EACH: Builtin = method("forEach", 1, for_each);
static NEXT: Builtin = method("next", 0, next);

const fn method(name: &'static str, length: u32, behaviour: Behaviour) -> Builtin {
    Builtin {
        name,
        length,
        constructor: false,
        behaviour,
    }
}

/// Die Marke im internen Feld eines Iterators für die Schnittstelle mit
/// der Nummer `number`.
fn iterator_marker(number: i32) -> Option<i32> {
    ITERATOR_BASE.checked_sub(number)
}

/// *define the iteration methods* (Abschnitt 3.7.9) für einen *pair
/// iterator*: `entries` (zugleich @@iterator, nicht aufzählbar), `keys`,
/// `values` und `forEach`, beschreibbar, aufzählbar und konfigurierbar
/// wie die Operationen.
pub(super) fn define_iteration_methods(
    agent: &mut Agent,
    scope: &Scope,
    realm: RealmId,
    target: Local<'_>,
    number: i32,
) -> Completion<()> {
    let captured = agent.heap().local(scope, Value::int32(number));
    let mut entries = None;
    for builtin in [&ENTRIES, &KEYS, &VALUES, &FOR_EACH] {
        let function = create_builtin_closure(agent, scope, realm, builtin, captured)?;
        let key = agent.key_from_units(scope, &units(builtin.name))?;
        let descriptor = PropertyDescriptor::data(function, true, true, true);
        define_property_or_throw(agent, scope, target, key, &descriptor)?;
        entries.get_or_insert(function);
    }
    if let Some(entries) = entries {
        let key = PropertyKey::Symbol(agent.well_known_symbol(scope, WellKnownSymbol::Iterator));
        let descriptor = PropertyDescriptor::data(entries, true, false, true);
        define_property_or_throw(agent, scope, target, key, &descriptor)?;
    }
    Ok(())
}

/// Das *iterator prototype object* (Abschnitt 3.7.10.2) für `interface`
/// im Realm `realm`: %Iterator.prototype% als Prototyp, `next` und die
/// *class string* „`Name` Iterator“ als @@toStringTag.
pub(super) fn create_iterator_prototype<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    realm: RealmId,
    interface: &'static Interface,
    number: i32,
) -> Completion<Local<'s>> {
    let parent = agent.intrinsic(scope, realm, Intrinsic::IteratorPrototype);
    let prototype = ordinary_object_create(agent, scope, Some(parent))?;
    let captured = agent.heap().local(scope, Value::int32(number));
    let next = create_builtin_closure(agent, scope, realm, &NEXT, captured)?;
    let key = agent.key_from_units(scope, &units("next"))?;
    let descriptor = PropertyDescriptor::data(next, true, true, true);
    define_property_or_throw(agent, scope, prototype, key, &descriptor)?;
    let mut tag = units(interface.name);
    tag.extend(units(" Iterator"));
    let tag = agent.heap_mut().alloc_string(scope, &tag)?;
    let key = PropertyKey::Symbol(agent.well_known_symbol(scope, WellKnownSymbol::ToStringTag));
    let descriptor = PropertyDescriptor::data(tag, false, false, true);
    define_property_or_throw(agent, scope, prototype, key, &descriptor)?;
    Ok(prototype)
}

/// Die Schnittstelle, deren Nummer die Funktion einfängt.
pub(super) fn captured_interface(
    agent: &mut Agent,
    scope: &Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<(&'static Interface, i32)> {
    let captured = call.captures(agent, scope);
    let found = agent.heap().get(captured).as_int32().and_then(|number| {
        let interface = agent
            .interfaces
            .get(usize::try_from(number).ok()?)
            .copied()?;
        Some((interface, number))
    });
    found.ok_or_else(|| agent.throw_error(ErrorKind::TypeError))
}

fn entries<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    create_default_iterator(agent, scope, call, KEY_AND_VALUE)
}

fn keys<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    create_default_iterator(agent, scope, call, KEY)
}

fn values<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    create_default_iterator(agent, scope, call, VALUE)
}

/// `entries`, `keys` und `values`: ein neuer *default iterator object*
/// mit `this` als Ziel, der Art `kind` und dem Index 0. Sein Prototyp ist
/// das Prototypobjekt der Iteratoren im Realm der Funktion.
fn create_default_iterator<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    kind: i32,
) -> Completion<Local<'s>> {
    let (interface, number) = captured_interface(agent, scope, call)?;
    let target = super::this_object(agent, scope, call, interface)?;
    let marker = iterator_marker(number).ok_or(OutOfMemory)?;
    ensure_objects(agent, scope, call.realm, interface)?;
    let prototype = agent
        .platform_objects(call.realm, number)
        .and_then(|objects| objects.iterator_prototype.as_ref())
        .map(|handle| agent.heap().get_persistent(handle));
    let Some(prototype) = prototype else {
        return Err(agent.throw_error(ErrorKind::TypeError));
    };
    let prototype = agent.heap().local(scope, prototype);
    let shape = agent.empty_shape(scope);
    let iterator = agent.heap_mut().alloc_object(
        scope,
        ObjectClass::Platform,
        INLINE,
        shape,
        Some(prototype),
    )?;
    let heap = agent.heap();
    if let Kind::Object(cell) = heap.get(iterator).kind() {
        heap.set_platform_field(cell, INTERFACE, Value::int32(marker));
        heap.set_platform_field(cell, TARGET, heap.get(target));
        heap.set_platform_field(cell, KIND, Value::int32(kind));
        heap.set_platform_field(cell, INDEX, Value::int32(0));
    }
    Ok(iterator)
}

/// `%Name Iterator Prototype%.next` (Abschnitt 3.7.10.2): das nächste Paar
/// des Ziels nach der Art des Iterators, *done*, wenn keines mehr kommt.
fn next<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (interface, number) = captured_interface(agent, scope, call)?;
    let marker = iterator_marker(number);
    let heap = agent.heap();
    let fields = match heap.get(call.this).kind() {
        Kind::Object(cell)
            if heap.object_class(cell) == Some(ObjectClass::Platform)
                && heap
                    .platform_field(cell, INTERFACE)
                    .and_then(Value::as_int32)
                    == marker =>
        {
            Some((
                heap.local(
                    scope,
                    heap.platform_field(cell, TARGET)
                        .unwrap_or(Value::UNDEFINED),
                ),
                heap.platform_field(cell, KIND).and_then(Value::as_int32),
                heap.platform_field(cell, INDEX).and_then(Value::as_int32),
            ))
        }
        _ => None,
    };
    let Some((target, Some(kind), Some(index))) = fields else {
        return Err(agent.throw_error(ErrorKind::TypeError));
    };
    let pair = match (interface.pair_iterable, usize::try_from(index)) {
        (Some(pair), Ok(index)) => pair(agent, scope, target, index)?,
        _ => None,
    };
    let Some((key, value)) = pair else {
        let undefined = agent.heap().local(scope, Value::UNDEFINED);
        return create_iterator_result_object(agent, scope, call.realm, undefined, true);
    };
    let next_index = index.checked_add(1).ok_or(OutOfMemory)?;
    let heap = agent.heap();
    if let Kind::Object(cell) = heap.get(call.this).kind() {
        heap.set_platform_field(cell, INDEX, Value::int32(next_index));
    }
    let result = match kind {
        KEY => key,
        VALUE => value,
        _ => create_array_from_list(agent, scope, call.realm, &[key, value])?,
    };
    create_iterator_result_object(agent, scope, call.realm, result, false)
}

/// `forEach` (Abschnitt 3.7.9): ruft den Callback mit Wert, Schlüssel und
/// Ziel für jedes Paar auf und liest die Paare danach neu, denn der
/// Callback darf sie ändern.
fn for_each<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (interface, _) = captured_interface(agent, scope, call)?;
    let target = super::this_object(agent, scope, call, interface)?;
    let callback = call.argument(agent, scope, 0);
    if !is_callable(agent.heap(), agent.heap().get(callback)) {
        return Err(agent.throw_error(ErrorKind::TypeError));
    }
    let this_arg = call.argument(agent, scope, 1);
    let Some(pair) = interface.pair_iterable else {
        return Ok(agent.heap().local(scope, Value::UNDEFINED));
    };
    let mut index = 0usize;
    loop {
        agent.spend_host_steps(1)?;
        let more = agent.scope(|agent, inner| -> Completion<bool> {
            let Some((key, value)) = pair(agent, inner, target, index)? else {
                return Ok(false);
            };
            operations::call(agent, inner, callback, this_arg, &[value, key, target])?;
            Ok(true)
        })?;
        if !more {
            break;
        }
        index = index.checked_add(1).ok_or(OutOfMemory)?;
    }
    Ok(agent.heap().local(scope, Value::UNDEFINED))
}
