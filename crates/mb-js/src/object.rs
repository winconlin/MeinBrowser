//! Objekte und ihre internen Methoden (Abschnitte 6.1.7.2 und 10.1).
//!
//! Ein Objekt ist eine Zelle im Heap mit Gestalt, Prototyp, Elementen und
//! Plätzen für benannte Eigenschaften (siehe `heap`). Die Gestalt nennt die
//! benannten Eigenschaften, Array-Indizes liegen als Elemente daneben.
//!
//! Jede interne Methode ist eine Funktion, die nach der Art des Objekts
//! verzweigt. Es gibt gewöhnliche Objekte, Funktionsobjekte und
//! eingebaute Funktionen, die dieselben internen Methoden haben und dazu
//! [[Call]] (`function`, `builtin`), Arrays, die nur [[DefineOwnProperty]]
//! anders umsetzen (`array`), Fehlerobjekte, die sich nur durch
//! [[ErrorData]] unterscheiden, Wrapper-Objekte für primitive Werte
//! (`primitive`), Iteratoren für Arrays und Zeichenketten, die nur interne
//! Felder dazu haben, und arguments-Objekte (`arguments`). Deren verknüpfte Indizes lesen ihren
//! Wert aus der Bindung des Parameters, schon beim Suchen einer eigenen
//! Eigenschaft; so folgen [[GetOwnProperty]], [[Get]] und [[Set]] ihrer
//! Fassung, ohne die Prototypkette anders zu durchlaufen. Typisierte Arrays
//! (`typed_array`, Abschnitt 10.4.5) lesen und schreiben jeden Schlüssel,
//! der eine kanonische numerische Zeichenkette ist, als Element in ihrem
//! ArrayBuffer; ein solcher Schlüssel endet immer bei ihnen und erreicht nie
//! ihre Prototypkette. Alle Arten, die
//! [[GetOwnProperty]], [[GetPrototypeOf]], [[Get]], [[Set]] und
//! [[HasProperty]] so umsetzen, durchlaufen die Prototypkette in einer
//! Schleife statt rekursiv (RS-8). Nur Proxys (`proxy`) haben für alle
//! internen Methoden eigene Fassungen. Trifft die Schleife auf einen, geht
//! sie bei ihm weiter, und hat sein Handler keine Falle, bei seinem Ziel;
//! auch das ohne Rekursion.
//!
//! Private Elemente (Abschnitt 6.2.10) liegen wie Eigenschaften in der
//! Gestalt, mit dem privaten Namen als Schlüssel: ein Feld als beschreibbare
//! Dateneigenschaft, eine Methode als nicht beschreibbare, ein Accessor als
//! Paar aus Getter und Setter. [[OwnPropertyKeys]] überspringt sie; die
//! übrigen internen Methoden bekommen ihre Schlüssel nie, denn Code der
//! Sprache hat keinen privaten Namen als Wert. Gesucht werden sie nur am
//! Objekt selbst, nie in seiner Prototypkette.

#![forbid(unsafe_code)]

mod arguments;
mod array;
mod legacy_platform;
mod primitive;
mod proxy;
pub(crate) mod shape;
mod storage;
mod typed_array;

use crate::agent::{Abrupt, Agent, Completion, ErrorKind};
use crate::compare::same_value;
use crate::descriptor::PropertyDescriptor;
use crate::function::get_function_realm;
use crate::heap::{Heap, Local, ObjectClass, OutOfMemory, Scope};
use crate::key::{PropertyKey, is_private_name};
use crate::module::namespace;
use crate::operations::{call, create_data_property};
use crate::realm::{Intrinsic, RealmId};
use crate::value::{Kind, Ref, Value};
use storage::{ACCESSOR, CONFIGURABLE, ENUMERABLE, WRITABLE, object_of};

pub(crate) use arguments::{
    create_mapped_arguments_object, create_unmapped_arguments_object, define_arguments_iterator,
};
pub use array::array_create;
pub(crate) use array::{Room, array_create_with};
pub(crate) use primitive::{primitive_object_create, string_create};
pub(crate) use proxy::{
    Step, create_window_proxy, has_call, has_construct, is_proxy, proxy_call, proxy_construct,
    proxy_create, proxy_target, revoke, set_window_proxy_target, window_proxy_target,
};
pub(crate) use typed_array::{
    Record as TypedArrayRecord, get_element as typed_array_get_element,
    initialize as initialize_typed_array, is_valid_integer_index,
    record_of as typed_array_record_of, set_element as typed_array_set_element, typed_array_create,
    typed_array_ref, viewed_buffer, write_element as typed_array_write_element,
};

/// Eingebettete Plätze eines gewöhnlichen Objekts, eines Funktionsobjekts
/// und eines arguments-Objekts.
pub(crate) const INLINE: usize = 4;

/// Ein Schlüssel, wie er im Heap steht: Index oder Atom beziehungsweise
/// Symbol.
#[derive(Clone, Copy)]
enum Key<'h> {
    Index(u32),
    Named(Value<'h>),
}

fn key_in<'h>(heap: &'h Heap, key: PropertyKey<'_>) -> Key<'h> {
    match key {
        PropertyKey::Index(index) => Key::Index(index),
        PropertyKey::String(name) | PropertyKey::Symbol(name) => Key::Named(heap.get(name)),
    }
}

/// Eine eigene Eigenschaft, wie sie im Heap steht.
#[derive(Clone, Copy)]
enum Own<'h> {
    Data {
        value: Value<'h>,
        attributes: u32,
    },
    Accessor {
        getter: Value<'h>,
        setter: Value<'h>,
        attributes: u32,
    },
}

/// Die eigene Eigenschaft `key`. Ein verknüpfter Index eines
/// arguments-Objekts hat den Wert der Bindung seines Parameters.
fn find_own<'h>(heap: &'h Heap, object: Ref<'h>, key: Key<'_>) -> Option<Own<'h>> {
    let (stored, attributes) = match key {
        Key::Index(index) => {
            let (stored, attributes) = storage::element(heap, object, index)?;
            match arguments::mapped_value(heap, object, index) {
                Some(value) if attributes & ACCESSOR == 0 => (value, attributes),
                _ => (stored, attributes),
            }
        }
        Key::Named(name) => {
            let (position, attributes) = shape::find(heap, heap.object_shape(object)?, name)?;
            (storage::slot(heap, object, position)?, attributes)
        }
    };
    Some(if attributes & ACCESSOR != 0 {
        let (getter, setter) = storage::pair(heap, stored);
        Own::Accessor {
            getter,
            setter,
            attributes,
        }
    } else {
        Own::Data {
            value: stored,
            attributes,
        }
    })
}

/// Ob `object` ein Plattformobjekt mit eigenen internen Methoden ist
/// (`legacy_platform`).
fn is_legacy_platform(heap: &Heap, object: Local<'_>) -> bool {
    object_of(heap, object).is_some_and(|object| heap.object_is_legacy_platform(object))
}

/// Die Art des Objekts in `local`. Ein anderer Wert ist ein Fehler im
/// Aufrufer; nach Abschnitt 6.1.7.2 wirft eine fehlende interne Methode
/// einen TypeError.
fn class(agent: &mut Agent, local: Local<'_>) -> Completion<ObjectClass> {
    let heap = agent.heap();
    match object_of(heap, local).and_then(|object| heap.object_class(object)) {
        Some(class) => Ok(class),
        None => Err(agent.throw_error(ErrorKind::TypeError)),
    }
}

/// OrdinaryObjectCreate (Abschnitt 10.1.12) mit MakeBasicObject (Abschnitt
/// 7.3.1): ein erweiterbares gewöhnliches Objekt ohne Eigenschaften.
pub fn ordinary_object_create<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    prototype: Option<Local<'_>>,
) -> Result<Local<'s>, OutOfMemory> {
    let shape = agent.empty_shape(scope);
    agent
        .heap_mut()
        .alloc_object(scope, ObjectClass::Ordinary, INLINE, shape, prototype)
}

/// OrdinaryCreateFromConstructor (Abschnitt 10.1.13): ein gewöhnliches
/// Objekt mit dem Prototyp aus [`get_prototype_from_constructor`].
pub(crate) fn ordinary_create_from_constructor<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    constructor: Local<'_>,
    fallback: Intrinsic,
    current: RealmId,
) -> Completion<Local<'s>> {
    let prototype = get_prototype_from_constructor(agent, scope, constructor, fallback, current)?;
    Ok(ordinary_object_create(agent, scope, Some(prototype))?)
}

/// GetPrototypeFromConstructor (Abschnitt 10.1.14): der Wert von
/// `prototype` des Konstruktors, wenn das ein Objekt ist, sonst das
/// Intrinsic `fallback` aus dessen Realm. `current` ist der aktuelle Realm
/// für GetFunctionRealm.
pub(crate) fn get_prototype_from_constructor<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    constructor: Local<'_>,
    fallback: Intrinsic,
    current: RealmId,
) -> Completion<Local<'s>> {
    let units: Vec<u16> = "prototype".encode_utf16().collect();
    let key = agent.key_from_units(scope, &units)?;
    let found = get(agent, scope, constructor, key, constructor)?;
    if matches!(agent.heap().get(found).kind(), Kind::Object(_)) {
        return Ok(found);
    }
    let heap = agent.heap();
    let Some(realm) = get_function_realm(heap, heap.get(constructor), current) else {
        // Ein widerrufener Proxy (GetFunctionRealm, Schritt 3.a).
        return Err(agent.throw_error(ErrorKind::TypeError));
    };
    Ok(agent.intrinsic(scope, realm, fallback))
}

/// Ein neues Fehlerobjekt (Abschnitt 20.5.1.1, Schritt 2): erweiterbar,
/// ohne Eigenschaften und mit [[ErrorData]]. Eine Nachricht hat es nicht,
/// es liest die des Prototyps.
pub(crate) fn error_create<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    prototype: Local<'_>,
) -> Result<Local<'s>, OutOfMemory> {
    let shape = agent.empty_shape(scope);
    agent
        .heap_mut()
        .alloc_object(scope, ObjectClass::Error, INLINE, shape, Some(prototype))
}

/// [[GetPrototypeOf]] (Abschnitt 10.1.1): *null* ist `None`.
pub fn get_prototype_of<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    object: Local<'_>,
) -> Completion<Option<Local<'s>>> {
    let heap = agent.heap();
    let cursor = heap.local(scope, heap.get(object));
    loop {
        match class(agent, cursor)? {
            ObjectClass::Ordinary
            | ObjectClass::Array
            | ObjectClass::Function
            | ObjectClass::Arguments
            | ObjectClass::Error
            | ObjectClass::Builtin
            | ObjectClass::Primitive
            | ObjectClass::Iterator
            | ObjectClass::Generator
            | ObjectClass::Promise
            | ObjectClass::AsyncFromSyncIterator
            | ObjectClass::AsyncGenerator
            | ObjectClass::BoundFunction
            | ObjectClass::Collection
            | ObjectClass::RegExp
            | ObjectClass::Date
            | ObjectClass::DisposableStack
            | ObjectClass::Temporal
            | ObjectClass::Platform
            | ObjectClass::WeakRef
            | ObjectClass::FinalizationRegistry
            | ObjectClass::ArrayBuffer
            | ObjectClass::SharedArrayBuffer
            | ObjectClass::DataView
            | ObjectClass::TypedArray
            | ObjectClass::Namespace => {
                let heap = agent.heap();
                let prototype =
                    object_of(heap, cursor).and_then(|object| heap.object_prototype(object));
                return Ok(prototype.map(|prototype| heap.local(scope, Value::object(prototype))));
            }
            ObjectClass::Proxy => {
                if let Step::Done(prototype) = proxy::get_prototype_of(agent, scope, cursor)? {
                    return Ok(prototype);
                }
            }
        }
    }
}

/// [[SetPrototypeOf]] (Abschnitt 10.1.2, OrdinarySetPrototypeOf 10.1.2.1).
pub fn set_prototype_of(
    agent: &mut Agent,
    object: Local<'_>,
    prototype: Option<Local<'_>>,
) -> Completion<bool> {
    match class(agent, object)? {
        ObjectClass::Ordinary
        | ObjectClass::Array
        | ObjectClass::Function
        | ObjectClass::Arguments
        | ObjectClass::Error
        | ObjectClass::Builtin
        | ObjectClass::Primitive
        | ObjectClass::Iterator
        | ObjectClass::Generator
        | ObjectClass::Promise
        | ObjectClass::AsyncFromSyncIterator
        | ObjectClass::AsyncGenerator
        | ObjectClass::BoundFunction
        | ObjectClass::Collection
        | ObjectClass::RegExp
        | ObjectClass::Date
        | ObjectClass::DisposableStack
        | ObjectClass::Temporal
        | ObjectClass::Platform
        | ObjectClass::WeakRef
        | ObjectClass::FinalizationRegistry
        | ObjectClass::ArrayBuffer
        | ObjectClass::SharedArrayBuffer
        | ObjectClass::DataView
        | ObjectClass::TypedArray
        | ObjectClass::Namespace => ordinary_set_prototype_of(agent, object, prototype),
        ObjectClass::Proxy => agent.scope(|agent, scope| {
            let heap = agent.heap();
            let cursor = heap.local(scope, heap.get(object));
            loop {
                if let Step::Done(result) = proxy::set_prototype_of(agent, cursor, prototype)? {
                    return Ok(result);
                }
                if class(agent, cursor)? != ObjectClass::Proxy {
                    return ordinary_set_prototype_of(agent, cursor, prototype);
                }
            }
        }),
    }
}

/// OrdinarySetPrototypeOf (Abschnitt 10.1.2.1).
fn ordinary_set_prototype_of(
    agent: &mut Agent,
    object: Local<'_>,
    prototype: Option<Local<'_>>,
) -> Completion<bool> {
    if let Some(prototype) = prototype {
        // Der Prototyp muss ein Objekt sein.
        class(agent, prototype)?;
    }
    let heap = agent.heap();
    let (Some(object), prototype) = (
        object_of(heap, object),
        prototype.and_then(|prototype| object_of(heap, prototype)),
    ) else {
        return Ok(false);
    };
    if heap.object_prototype(object) == prototype {
        return Ok(true);
    }
    // SetImmutablePrototype (Abschnitt 10.4.7.1): nur derselbe Prototyp
    // geht, und der ist oben schon erledigt.
    if heap.object_prototype_immutable(object) {
        return Ok(false);
    }
    if !heap.object_extensible(object) {
        return Ok(false);
    }
    let mut cursor = prototype;
    while let Some(current) = cursor {
        if current == object {
            return Ok(false);
        }
        // Nur ein Proxy hat ein anderes [[GetPrototypeOf]]; dort endet die
        // Suche (Schritt 7.b.i).
        if heap.object_class(current) == Some(ObjectClass::Proxy) {
            break;
        }
        cursor = heap.object_prototype(current);
    }
    heap.set_object_prototype(object, prototype);
    Ok(true)
}

/// [[IsExtensible]] (Abschnitt 10.1.3).
pub fn is_extensible(agent: &mut Agent, object: Local<'_>) -> Completion<bool> {
    match class(agent, object)? {
        ObjectClass::Ordinary
        | ObjectClass::Array
        | ObjectClass::Function
        | ObjectClass::Arguments
        | ObjectClass::Error
        | ObjectClass::Builtin
        | ObjectClass::Primitive
        | ObjectClass::Iterator
        | ObjectClass::Generator
        | ObjectClass::Promise
        | ObjectClass::AsyncFromSyncIterator
        | ObjectClass::AsyncGenerator
        | ObjectClass::BoundFunction
        | ObjectClass::Collection
        | ObjectClass::RegExp
        | ObjectClass::Date
        | ObjectClass::DisposableStack
        | ObjectClass::Temporal
        | ObjectClass::Platform
        | ObjectClass::WeakRef
        | ObjectClass::FinalizationRegistry
        | ObjectClass::ArrayBuffer
        | ObjectClass::SharedArrayBuffer
        | ObjectClass::DataView
        | ObjectClass::TypedArray
        | ObjectClass::Namespace => Ok(ordinary_is_extensible(agent.heap(), object)),
        ObjectClass::Proxy => agent.scope(|agent, scope| {
            let heap = agent.heap();
            let cursor = heap.local(scope, heap.get(object));
            loop {
                if let Step::Done(result) = proxy::is_extensible(agent, cursor)? {
                    return Ok(result);
                }
                if class(agent, cursor)? != ObjectClass::Proxy {
                    return Ok(ordinary_is_extensible(agent.heap(), cursor));
                }
            }
        }),
    }
}

/// OrdinaryIsExtensible (Abschnitt 10.1.3.1).
fn ordinary_is_extensible(heap: &Heap, object: Local<'_>) -> bool {
    object_of(heap, object).is_some_and(|object| heap.object_extensible(object))
}

/// [[PreventExtensions]] (Abschnitt 10.1.4).
pub fn prevent_extensions(agent: &mut Agent, object: Local<'_>) -> Completion<bool> {
    match class(agent, object)? {
        // [[PreventExtensions]] eines Plattformobjekts mit eigenen internen
        // Methoden (WebIDL, Abschnitt 3.9.5).
        ObjectClass::Platform if is_legacy_platform(agent.heap(), object) => Ok(false),
        ObjectClass::Ordinary
        | ObjectClass::Array
        | ObjectClass::Function
        | ObjectClass::Arguments
        | ObjectClass::Error
        | ObjectClass::Builtin
        | ObjectClass::Primitive
        | ObjectClass::Iterator
        | ObjectClass::Generator
        | ObjectClass::Promise
        | ObjectClass::AsyncFromSyncIterator
        | ObjectClass::AsyncGenerator
        | ObjectClass::BoundFunction
        | ObjectClass::Collection
        | ObjectClass::RegExp
        | ObjectClass::Date
        | ObjectClass::DisposableStack
        | ObjectClass::Temporal
        | ObjectClass::Platform
        | ObjectClass::WeakRef
        | ObjectClass::FinalizationRegistry
        | ObjectClass::ArrayBuffer
        | ObjectClass::SharedArrayBuffer
        | ObjectClass::DataView
        | ObjectClass::Namespace => Ok(ordinary_prevent_extensions(agent.heap(), object)),
        ObjectClass::TypedArray => Ok(typed_array::prevent_extensions(agent.heap(), object)),
        ObjectClass::Proxy => agent.scope(|agent, scope| {
            let heap = agent.heap();
            let cursor = heap.local(scope, heap.get(object));
            loop {
                if let Step::Done(result) = proxy::prevent_extensions(agent, cursor)? {
                    return Ok(result);
                }
                if class(agent, cursor)? != ObjectClass::Proxy {
                    return prevent_extensions(agent, cursor);
                }
            }
        }),
    }
}

/// OrdinaryPreventExtensions (Abschnitt 10.1.4.1).
fn ordinary_prevent_extensions(heap: &Heap, object: Local<'_>) -> bool {
    if let Some(object) = object_of(heap, object) {
        heap.prevent_object_extensions(object);
    }
    true
}

/// Macht `object` zu einem Objekt mit unveränderlichem Prototyp (Abschnitt
/// 10.4.7): [[SetPrototypeOf]] nimmt dann nur noch den Prototyp an, den es
/// schon hat. So ist %Object.prototype% (Abschnitt 20.1.3).
pub(crate) fn make_prototype_immutable(agent: &Agent, object: Local<'_>) {
    let heap = agent.heap();
    if let Some(object) = object_of(heap, object) {
        heap.make_object_prototype_immutable(object);
    }
}

/// [[GetOwnProperty]] (Abschnitt 10.1.5, OrdinaryGetOwnProperty 10.1.5.1).
pub fn get_own_property<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    object: Local<'_>,
    key: PropertyKey<'_>,
) -> Completion<Option<PropertyDescriptor<'s>>> {
    match class(agent, object)? {
        ObjectClass::Platform if is_legacy_platform(agent.heap(), object) => {
            legacy_platform::get_own_property(agent, scope, object, key, false)
        }
        ObjectClass::Ordinary
        | ObjectClass::Array
        | ObjectClass::Function
        | ObjectClass::Arguments
        | ObjectClass::Error
        | ObjectClass::Builtin
        | ObjectClass::Primitive
        | ObjectClass::Iterator
        | ObjectClass::Generator
        | ObjectClass::Promise
        | ObjectClass::AsyncFromSyncIterator
        | ObjectClass::AsyncGenerator
        | ObjectClass::BoundFunction
        | ObjectClass::Collection
        | ObjectClass::RegExp
        | ObjectClass::Date
        | ObjectClass::DisposableStack
        | ObjectClass::Temporal
        | ObjectClass::Platform
        | ObjectClass::WeakRef
        | ObjectClass::FinalizationRegistry
        | ObjectClass::ArrayBuffer
        | ObjectClass::SharedArrayBuffer
        | ObjectClass::DataView => Ok(ordinary_get_own_property(agent.heap(), scope, object, key)),
        ObjectClass::TypedArray => typed_array::get_own_property(agent, scope, object, key),
        // [[GetOwnProperty]] eines Namensraums (Abschnitt 10.4.6.5).
        ObjectClass::Namespace => {
            if matches!(key, PropertyKey::Symbol(_)) {
                return Ok(ordinary_get_own_property(agent.heap(), scope, object, key));
            }
            if !namespace::has_export(agent, object, key) {
                return Ok(None);
            }
            let value = namespace::get(agent, scope, object, key)?;
            Ok(Some(PropertyDescriptor::data(value, true, true, false)))
        }
        ObjectClass::Proxy => {
            let heap = agent.heap();
            let cursor = heap.local(scope, heap.get(object));
            loop {
                if let Step::Done(result) = proxy::get_own_property(agent, scope, cursor, key)? {
                    return Ok(result);
                }
                if class(agent, cursor)? != ObjectClass::Proxy {
                    return get_own_property(agent, scope, cursor, key);
                }
            }
        }
    }
}

fn ordinary_get_own_property<'s>(
    heap: &Heap,
    scope: &'s Scope,
    object: Local<'_>,
    key: PropertyKey<'_>,
) -> Option<PropertyDescriptor<'s>> {
    let own = find_own(heap, object_of(heap, object)?, key_in(heap, key))?;
    let flag = |attributes: u32, flag: u32| Some(attributes & flag != 0);
    Some(match own {
        Own::Data { value, attributes } => PropertyDescriptor {
            value: Some(heap.local(scope, value)),
            writable: flag(attributes, WRITABLE),
            enumerable: flag(attributes, ENUMERABLE),
            configurable: flag(attributes, CONFIGURABLE),
            ..PropertyDescriptor::default()
        },
        Own::Accessor {
            getter,
            setter,
            attributes,
        } => PropertyDescriptor {
            get: Some(heap.local(scope, getter)),
            set: Some(heap.local(scope, setter)),
            enumerable: flag(attributes, ENUMERABLE),
            configurable: flag(attributes, CONFIGURABLE),
            ..PropertyDescriptor::default()
        },
    })
}

/// [[DefineOwnProperty]] (Abschnitt 10.1.6).
pub fn define_own_property(
    agent: &mut Agent,
    scope: &Scope,
    object: Local<'_>,
    key: PropertyKey<'_>,
    descriptor: &PropertyDescriptor<'_>,
) -> Completion<bool> {
    match class(agent, object)? {
        ObjectClass::Platform if is_legacy_platform(agent.heap(), object) => {
            legacy_platform::define_own_property(agent, scope, object, key, descriptor)
        }
        ObjectClass::Ordinary
        | ObjectClass::Function
        | ObjectClass::Error
        | ObjectClass::Builtin
        | ObjectClass::Primitive
        | ObjectClass::Iterator
        | ObjectClass::Generator
        | ObjectClass::Promise
        | ObjectClass::AsyncFromSyncIterator
        | ObjectClass::AsyncGenerator
        | ObjectClass::BoundFunction
        | ObjectClass::Collection
        | ObjectClass::RegExp
        | ObjectClass::Date
        | ObjectClass::DisposableStack
        | ObjectClass::Temporal
        | ObjectClass::Platform
        | ObjectClass::WeakRef
        | ObjectClass::FinalizationRegistry
        | ObjectClass::ArrayBuffer
        | ObjectClass::SharedArrayBuffer
        | ObjectClass::DataView => {
            ordinary_define_own_property(agent, scope, object, key, descriptor)
        }
        ObjectClass::Array => array::define_own_property(agent, scope, object, key, descriptor),
        ObjectClass::TypedArray => {
            typed_array::define_own_property(agent, scope, object, key, descriptor)
        }
        ObjectClass::Arguments => {
            arguments::define_own_property(agent, scope, object, key, descriptor)
        }
        ObjectClass::Namespace => {
            namespace_define_own_property(agent, scope, object, key, descriptor)
        }
        ObjectClass::Proxy => {
            let heap = agent.heap();
            let cursor = heap.local(scope, heap.get(object));
            loop {
                if let Step::Done(result) =
                    proxy::define_own_property(agent, cursor, key, descriptor)?
                {
                    return Ok(result);
                }
                if class(agent, cursor)? != ObjectClass::Proxy {
                    return define_own_property(agent, scope, cursor, key, descriptor);
                }
            }
        }
    }
}

/// [[DefineOwnProperty]] eines Namensraums (Abschnitt 10.4.6.6): Nur was
/// schon gilt, ist erlaubt.
fn namespace_define_own_property(
    agent: &mut Agent,
    scope: &Scope,
    object: Local<'_>,
    key: PropertyKey<'_>,
    descriptor: &PropertyDescriptor<'_>,
) -> Completion<bool> {
    if matches!(key, PropertyKey::Symbol(_)) {
        return ordinary_define_own_property(agent, scope, object, key, descriptor);
    }
    let Some(current) = get_own_property(agent, scope, object, key)? else {
        return Ok(false);
    };
    if descriptor.configurable == Some(true)
        || descriptor.enumerable == Some(false)
        || descriptor.is_accessor()
        || descriptor.writable == Some(false)
    {
        return Ok(false);
    }
    Ok(match (descriptor.value, current.value) {
        (Some(value), Some(current)) => {
            let heap = agent.heap();
            same_value(heap, heap.get(value), heap.get(current))
        }
        _ => true,
    })
}

/// OrdinaryDefineOwnProperty (Abschnitt 10.1.6.1).
fn ordinary_define_own_property(
    agent: &mut Agent,
    scope: &Scope,
    object: Local<'_>,
    key: PropertyKey<'_>,
    descriptor: &PropertyDescriptor<'_>,
) -> Completion<bool> {
    let current = get_own_property(agent, scope, object, key)?;
    let extensible = is_extensible(agent, object)?;
    validate_and_apply_property_descriptor(
        agent,
        scope,
        Some(object),
        key,
        extensible,
        descriptor,
        current.as_ref(),
    )
    .map_err(Abrupt::from)
}

/// IsCompatiblePropertyDescriptor (Abschnitt 10.1.6.2).
pub fn is_compatible_property_descriptor(
    agent: &mut Agent,
    scope: &Scope,
    extensible: bool,
    descriptor: &PropertyDescriptor<'_>,
    current: Option<&PropertyDescriptor<'_>>,
) -> Result<bool, OutOfMemory> {
    // Ohne Objekt ist der Schlüssel gleichgültig.
    validate_and_apply_property_descriptor(
        agent,
        scope,
        None,
        PropertyKey::Index(0),
        extensible,
        descriptor,
        current,
    )
}

/// Eine vollständige Eigenschaft, wie sie geschrieben wird.
enum Property<'s> {
    Data {
        value: Local<'s>,
        writable: bool,
        enumerable: bool,
        configurable: bool,
    },
    Accessor {
        getter: Local<'s>,
        setter: Local<'s>,
        enumerable: bool,
        configurable: bool,
    },
}

/// ValidateAndApplyPropertyDescriptor (Abschnitt 10.1.6.3). `current` ist
/// vollständig, wenn vorhanden.
fn validate_and_apply_property_descriptor<'a>(
    agent: &mut Agent,
    scope: &'a Scope,
    object: Option<Local<'_>>,
    key: PropertyKey<'_>,
    extensible: bool,
    descriptor: &PropertyDescriptor<'a>,
    current: Option<&PropertyDescriptor<'a>>,
) -> Result<bool, OutOfMemory> {
    let undefined = agent.heap().local(scope, Value::UNDEFINED);
    let Some(current) = current else {
        if !extensible {
            return Ok(false);
        }
        let Some(object) = object else {
            return Ok(true);
        };
        let enumerable = descriptor.enumerable.unwrap_or(false);
        let configurable = descriptor.configurable.unwrap_or(false);
        let property = if descriptor.is_accessor() {
            Property::Accessor {
                getter: descriptor.get.unwrap_or(undefined),
                setter: descriptor.set.unwrap_or(undefined),
                enumerable,
                configurable,
            }
        } else {
            Property::Data {
                value: descriptor.value.unwrap_or(undefined),
                writable: descriptor.writable.unwrap_or(false),
                enumerable,
                configurable,
            }
        };
        write_property(agent, scope, object, key, &property)?;
        return Ok(true);
    };
    if descriptor.is_empty() {
        return Ok(true);
    }
    let heap = agent.heap();
    let same = |a: Local<'_>, b: Option<Local<'_>>| {
        same_value(heap, heap.get(a), heap.get(b.unwrap_or(undefined)))
    };
    if current.configurable == Some(false) {
        if descriptor.configurable == Some(true) {
            return Ok(false);
        }
        if descriptor
            .enumerable
            .is_some_and(|enumerable| Some(enumerable) != current.enumerable)
        {
            return Ok(false);
        }
        if !descriptor.is_generic() && descriptor.is_accessor() != current.is_accessor() {
            return Ok(false);
        }
        if current.is_accessor() {
            if descriptor
                .get
                .is_some_and(|getter| !same(getter, current.get))
            {
                return Ok(false);
            }
            if descriptor
                .set
                .is_some_and(|setter| !same(setter, current.set))
            {
                return Ok(false);
            }
        } else if current.writable == Some(false) {
            if descriptor.writable == Some(true) {
                return Ok(false);
            }
            if let Some(value) = descriptor.value {
                return Ok(same(value, current.value));
            }
        }
    }
    let Some(object) = object else {
        return Ok(true);
    };
    let enumerable = descriptor
        .enumerable
        .or(current.enumerable)
        .unwrap_or(false);
    let configurable = descriptor
        .configurable
        .or(current.configurable)
        .unwrap_or(false);
    let property = if current.is_data() && descriptor.is_accessor() {
        Property::Accessor {
            getter: descriptor.get.unwrap_or(undefined),
            setter: descriptor.set.unwrap_or(undefined),
            enumerable,
            configurable,
        }
    } else if current.is_accessor() && descriptor.is_data() {
        Property::Data {
            value: descriptor.value.unwrap_or(undefined),
            writable: descriptor.writable.unwrap_or(false),
            enumerable,
            configurable,
        }
    } else if current.is_accessor() {
        Property::Accessor {
            getter: descriptor.get.or(current.get).unwrap_or(undefined),
            setter: descriptor.set.or(current.set).unwrap_or(undefined),
            enumerable,
            configurable,
        }
    } else {
        Property::Data {
            value: descriptor.value.or(current.value).unwrap_or(undefined),
            writable: descriptor.writable.or(current.writable).unwrap_or(false),
            enumerable,
            configurable,
        }
    };
    write_property(agent, scope, object, key, &property)?;
    Ok(true)
}

/// Schreibt eine Eigenschaft: legt sie an oder ersetzt sie mit allen
/// Attributen.
fn write_property(
    agent: &mut Agent,
    scope: &Scope,
    object: Local<'_>,
    key: PropertyKey<'_>,
    property: &Property<'_>,
) -> Result<(), OutOfMemory> {
    let flags = |enumerable: bool, configurable: bool| {
        (if enumerable { ENUMERABLE } else { 0 }) | (if configurable { CONFIGURABLE } else { 0 })
    };
    let heap = agent.heap_mut();
    let (stored, attributes) = match *property {
        Property::Data {
            value,
            writable,
            enumerable,
            configurable,
        } => (
            value,
            flags(enumerable, configurable) | if writable { WRITABLE } else { 0 },
        ),
        Property::Accessor {
            getter,
            setter,
            enumerable,
            configurable,
        } => (
            storage::alloc_pair(heap, scope, getter, setter)?,
            flags(enumerable, configurable) | ACCESSOR,
        ),
    };
    let name = match key {
        PropertyKey::Index(index) => {
            return storage::put_element(heap, scope, object, index, stored, attributes);
        }
        PropertyKey::String(name) | PropertyKey::Symbol(name) => name,
    };
    let (shape, found, count) = {
        let object_ref = object_of(heap, object).ok_or(OutOfMemory)?;
        let shape_ref = heap.object_shape(object_ref).ok_or(OutOfMemory)?;
        let found = shape::find(heap, shape_ref, heap.get(name));
        let count = shape::count(heap, shape_ref);
        (heap.local(scope, Value::internal(shape_ref)), found, count)
    };
    let (shape, position) = match found {
        Some((position, old)) if old == attributes => (None, position),
        Some((position, _)) => (
            Some(shape::rebuild(
                heap,
                scope,
                shape,
                position,
                Some(attributes),
            )?),
            position,
        ),
        None => {
            let next = shape::transition(heap, scope, shape, name, attributes)?;
            storage::reserve(
                heap,
                scope,
                object,
                count.checked_add(1).ok_or(OutOfMemory)?,
            )?;
            (Some(next), count)
        }
    };
    let object = object_of(heap, object).ok_or(OutOfMemory)?;
    storage::set_slot(heap, object, position, heap.get(stored));
    if let Some(shape) = shape.and_then(|shape| shape::internal(heap.get(shape))) {
        heap.set_object_shape(object, shape);
    }
    Ok(())
}

/// [[HasProperty]] (Abschnitt 10.1.7, OrdinaryHasProperty 10.1.7.1).
pub fn has_property(
    agent: &mut Agent,
    object: Local<'_>,
    key: PropertyKey<'_>,
) -> Completion<bool> {
    if class(agent, object)? != ObjectClass::Proxy {
        match ordinary_has_property(agent.heap(), object, key, None) {
            Found::Done(found) => return Ok(found),
            Found::Proxy => {}
        }
    }
    agent.scope(|agent, scope| {
        let heap = agent.heap();
        let cursor = heap.local(scope, heap.get(object));
        loop {
            match class(agent, cursor)? {
                ObjectClass::Proxy => {
                    if let Step::Done(found) = proxy::has_property(agent, cursor, key)? {
                        return Ok(found);
                    }
                    continue;
                }
                // [[HasProperty]] eines Namensraums (Abschnitt 10.4.6.7).
                ObjectClass::Namespace if !matches!(key, PropertyKey::Symbol(_)) => {
                    return Ok(namespace::has_export(agent, cursor, key));
                }
                // OrdinaryHasProperty mit dem [[GetOwnProperty]] eines
                // Plattformobjekts mit eigenen internen Methoden.
                ObjectClass::Platform if is_legacy_platform(agent.heap(), cursor) => {
                    if legacy_platform::get_own_property(agent, scope, cursor, key, false)?
                        .is_some()
                    {
                        return Ok(true);
                    }
                    let Some(parent) = get_prototype_of(agent, scope, cursor)? else {
                        return Ok(false);
                    };
                    let heap = agent.heap();
                    heap.set(cursor, heap.get(parent));
                    continue;
                }
                _ => {}
            }
            if let Found::Done(found) =
                ordinary_has_property(agent.heap(), cursor, key, Some(cursor))
            {
                return Ok(found);
            }
        }
    })
}

/// Was OrdinaryHasProperty auf der Prototypkette findet.
enum Found {
    Done(bool),
    /// Ein Proxy, ein Plattformobjekt mit eigenen internen Methoden oder für
    /// einen Schlüssel, der kein Symbol ist, ein Namensraum in der Kette; er
    /// steht in `cursor`, wenn es einen gibt.
    Proxy,
}

/// OrdinaryHasProperty (Abschnitt 10.1.7.1) bis zum ersten Proxy oder
/// Namensraum in der Prototypkette.
fn ordinary_has_property(
    heap: &Heap,
    object: Local<'_>,
    key: PropertyKey<'_>,
    cursor: Option<Local<'_>>,
) -> Found {
    let property = key;
    let key = key_in(heap, key);
    let Some(mut current) = object_of(heap, object) else {
        return Found::Done(false);
    };
    loop {
        // [[HasProperty]] eines TypedArray (Abschnitt 10.4.5.3).
        if heap.object_class(current) == Some(ObjectClass::TypedArray)
            && let Some(index) = typed_array::numeric_key(heap, property)
        {
            return Found::Done(typed_array::is_valid_integer_index(heap, current, index));
        }
        if (heap.object_class(current) == Some(ObjectClass::Namespace)
            && !matches!(property, PropertyKey::Symbol(_)))
            || heap.object_is_legacy_platform(current)
        {
            if let Some(cursor) = cursor {
                heap.set(cursor, Value::object(current));
            }
            return Found::Proxy;
        }
        if find_own(heap, current, key).is_some() {
            return Found::Done(true);
        }
        match heap.object_prototype(current) {
            Some(parent) if heap.object_class(parent) == Some(ObjectClass::Proxy) => {
                if let Some(cursor) = cursor {
                    heap.set(cursor, Value::object(parent));
                }
                return Found::Proxy;
            }
            Some(parent) => current = parent,
            None => return Found::Done(false),
        }
    }
}

/// [[Get]] (Abschnitt 10.1.8, OrdinaryGet 10.1.8.1).
pub fn get<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    object: Local<'_>,
    key: PropertyKey<'_>,
    receiver: Local<'_>,
) -> Completion<Local<'s>> {
    let mut walk = match class(agent, object)? {
        ObjectClass::Proxy => {
            let heap = agent.heap();
            Walk::Proxy(heap.local(scope, heap.get(object)))
        }
        _ => ordinary_get_walk(agent.heap(), scope, object, key),
    };
    loop {
        match walk {
            Walk::Value(value) => return Ok(value),
            Walk::Getter(getter) => {
                if agent.heap().get(getter).is_undefined() {
                    return Ok(getter);
                }
                return call(agent, scope, getter, receiver, &[]);
            }
            Walk::Element(typed_array, index) => {
                return typed_array::get_element(agent, scope, typed_array, index);
            }
            Walk::Namespace(object) => return namespace::get(agent, scope, object, key),
            // OrdinaryGet mit dem [[GetOwnProperty]] eines Plattformobjekts
            // mit eigenen internen Methoden (WebIDL, Abschnitt 3.9).
            Walk::Legacy(object) => {
                match legacy_platform::get_own_property(agent, scope, object, key, false)? {
                    Some(own) if own.is_accessor() => {
                        let Some(getter) = own.get.filter(|g| !agent.heap().get(*g).is_undefined())
                        else {
                            return Ok(agent.heap().local(scope, Value::UNDEFINED));
                        };
                        return call(agent, scope, getter, receiver, &[]);
                    }
                    Some(own) => {
                        let undefined = agent.heap().local(scope, Value::UNDEFINED);
                        return Ok(own.value.unwrap_or(undefined));
                    }
                    None => match get_prototype_of(agent, scope, object)? {
                        None => return Ok(agent.heap().local(scope, Value::UNDEFINED)),
                        Some(parent) if class(agent, parent)? == ObjectClass::Proxy => {
                            walk = Walk::Proxy(parent);
                        }
                        Some(parent) => walk = ordinary_get_walk(agent.heap(), scope, parent, key),
                    },
                }
            }
            Walk::Proxy(proxy) => match proxy::get(agent, scope, proxy, key, receiver)? {
                Step::Done(value) => return Ok(value),
                Step::Forward if class(agent, proxy)? == ObjectClass::Proxy => {}
                Step::Forward => walk = ordinary_get_walk(agent.heap(), scope, proxy, key),
            },
        }
    }
}

/// Was OrdinaryGet auf der Prototypkette findet.
enum Walk<'s> {
    Value(Local<'s>),
    Getter(Local<'s>),
    /// Ein TypedArray und der numerische Index, den der Schlüssel nennt
    /// (Abschnitt 10.4.5.5).
    Element(Local<'s>, f64),
    /// Ein Proxy, an den [[Get]] weitergeht.
    Proxy(Local<'s>),
    /// Ein Namensraum und ein Schlüssel, der kein Symbol ist (Abschnitt
    /// 10.4.6.8).
    Namespace(Local<'s>),
    /// Ein Plattformobjekt mit eigenen internen Methoden.
    Legacy(Local<'s>),
}

/// OrdinaryGet (Abschnitt 10.1.8.1) bis zum ersten Proxy in der
/// Prototypkette.
fn ordinary_get_walk<'s>(
    heap: &Heap,
    scope: &'s Scope,
    object: Local<'_>,
    key: PropertyKey<'_>,
) -> Walk<'s> {
    let property = key;
    let key = key_in(heap, key);
    let Some(mut current) = object_of(heap, object) else {
        return Walk::Value(heap.local(scope, Value::UNDEFINED));
    };
    loop {
        if heap.object_class(current) == Some(ObjectClass::TypedArray)
            && let Some(index) = typed_array::numeric_key(heap, property)
        {
            return Walk::Element(heap.local(scope, Value::object(current)), index);
        }
        if heap.object_class(current) == Some(ObjectClass::Namespace)
            && !matches!(property, PropertyKey::Symbol(_))
        {
            return Walk::Namespace(heap.local(scope, Value::object(current)));
        }
        if heap.object_is_legacy_platform(current) {
            return Walk::Legacy(heap.local(scope, Value::object(current)));
        }
        match find_own(heap, current, key) {
            Some(Own::Data { value, .. }) => return Walk::Value(heap.local(scope, value)),
            Some(Own::Accessor { getter, .. }) => return Walk::Getter(heap.local(scope, getter)),
            None => match heap.object_prototype(current) {
                Some(parent) if heap.object_class(parent) == Some(ObjectClass::Proxy) => {
                    return Walk::Proxy(heap.local(scope, Value::object(parent)));
                }
                Some(parent) => current = parent,
                None => return Walk::Value(heap.local(scope, Value::UNDEFINED)),
            },
        }
    }
}

/// Was OrdinarySet auf der Prototypkette findet.
enum Holder<'s> {
    /// Keine Eigenschaft oder eine beschreibbare Dateneigenschaft.
    Writable,
    ReadOnly,
    Setter(Local<'s>),
    /// Ein TypedArray und der numerische Index, den der Schlüssel nennt
    /// (Abschnitt 10.4.5.6).
    Element(Local<'s>, f64),
    /// Ein Proxy, an den [[Set]] weitergeht.
    Proxy(Local<'s>),
    /// Ein Plattformobjekt mit eigenen internen Methoden.
    Legacy(Local<'s>),
}

/// OrdinarySet bis zum ersten Proxy in der Prototypkette.
fn ordinary_set_walk<'s>(
    heap: &Heap,
    scope: &'s Scope,
    object: Local<'_>,
    key: PropertyKey<'_>,
) -> Holder<'s> {
    let property = key;
    let key = key_in(heap, key);
    let Some(mut current) = object_of(heap, object) else {
        return Holder::ReadOnly;
    };
    loop {
        if heap.object_class(current) == Some(ObjectClass::TypedArray)
            && let Some(index) = typed_array::numeric_key(heap, property)
        {
            return Holder::Element(heap.local(scope, Value::object(current)), index);
        }
        // [[Set]] eines Namensraums (Abschnitt 10.4.6.9) gelingt nie.
        if heap.object_class(current) == Some(ObjectClass::Namespace) {
            return Holder::ReadOnly;
        }
        if heap.object_is_legacy_platform(current) {
            return Holder::Legacy(heap.local(scope, Value::object(current)));
        }
        match find_own(heap, current, key) {
            Some(Own::Data { attributes, .. }) if attributes & WRITABLE == 0 => {
                return Holder::ReadOnly;
            }
            Some(Own::Data { .. }) => return Holder::Writable,
            Some(Own::Accessor { setter, .. }) => return Holder::Setter(heap.local(scope, setter)),
            None => match heap.object_prototype(current) {
                Some(parent) if heap.object_class(parent) == Some(ObjectClass::Proxy) => {
                    return Holder::Proxy(heap.local(scope, Value::object(parent)));
                }
                Some(parent) => current = parent,
                // Ohne Eigenschaft gilt eine beschreibbare Dateneigenschaft
                // als gefunden.
                None => return Holder::Writable,
            },
        }
    }
}

/// [[Set]] (Abschnitt 10.1.9, OrdinarySet 10.1.9.1 mit
/// OrdinarySetWithOwnDescriptor 10.1.9.2).
pub fn set(
    agent: &mut Agent,
    scope: &Scope,
    object: Local<'_>,
    key: PropertyKey<'_>,
    value: Local<'_>,
    receiver: Local<'_>,
) -> Completion<bool> {
    let mut holder = match class(agent, object)? {
        ObjectClass::Proxy => {
            let heap = agent.heap();
            Holder::Proxy(heap.local(scope, heap.get(object)))
        }
        _ => ordinary_set_walk(agent.heap(), scope, object, key),
    };
    loop {
        match holder {
            Holder::Proxy(proxy) => match proxy::set(agent, proxy, key, value, receiver)? {
                Step::Done(result) => return Ok(result),
                Step::Forward if class(agent, proxy)? == ObjectClass::Proxy => {}
                Step::Forward => holder = ordinary_set_walk(agent.heap(), scope, proxy, key),
            },
            // [[Set]] eines Plattformobjekts mit eigenen internen Methoden
            // (WebIDL, Abschnitt 3.9.2): erst der Setter benannter
            // Eigenschaften, wenn das Objekt selbst der Empfänger ist, sonst
            // OrdinarySetWithOwnDescriptor mit
            // LegacyPlatformObjectGetOwnProperty ohne benannte Eigenschaften.
            Holder::Legacy(object) => {
                if let Some(done) =
                    legacy_platform::set_named(agent, scope, object, key, value, receiver)?
                {
                    return Ok(done);
                }
                holder = match legacy_platform::get_own_property(agent, scope, object, key, true)? {
                    Some(own) if own.is_accessor() => {
                        let undefined = agent.heap().local(scope, Value::UNDEFINED);
                        Holder::Setter(own.set.unwrap_or(undefined))
                    }
                    Some(own) if own.writable == Some(true) => Holder::Writable,
                    Some(_) => Holder::ReadOnly,
                    None => match get_prototype_of(agent, scope, object)? {
                        None => Holder::Writable,
                        Some(parent) if class(agent, parent)? == ObjectClass::Proxy => {
                            Holder::Proxy(parent)
                        }
                        Some(parent) => ordinary_set_walk(agent.heap(), scope, parent, key),
                    },
                };
            }
            _ => break,
        }
    }
    match holder {
        // Die Schleife davor endet erst ohne Proxy.
        Holder::ReadOnly | Holder::Proxy(_) | Holder::Legacy(_) => Ok(false),
        Holder::Setter(setter) => {
            if agent.heap().get(setter).is_undefined() {
                return Ok(false);
            }
            call(agent, scope, setter, receiver, &[value])?;
            Ok(true)
        }
        Holder::Element(typed_array, index) => {
            let heap = agent.heap();
            if same_value(heap, heap.get(typed_array), heap.get(receiver)) {
                typed_array::set_element(agent, scope, typed_array, index, value)?;
                return Ok(true);
            }
            let valid = object_of(heap, typed_array)
                .is_some_and(|object| typed_array::is_valid_integer_index(heap, object, index));
            if !valid {
                return Ok(true);
            }
            // OrdinarySet findet eine beschreibbare Dateneigenschaft.
            set_on_receiver(agent, scope, key, value, receiver)
        }
        Holder::Writable => set_on_receiver(agent, scope, key, value, receiver),
    }
}

/// OrdinarySetWithOwnDescriptor (Abschnitt 10.1.9.2) ab Schritt 2.b für
/// eine beschreibbare Dateneigenschaft: Der Wert kommt an den Empfänger.
fn set_on_receiver(
    agent: &mut Agent,
    scope: &Scope,
    key: PropertyKey<'_>,
    value: Local<'_>,
    receiver: Local<'_>,
) -> Completion<bool> {
    if object_of(agent.heap(), receiver).is_none() {
        return Ok(false);
    }
    match get_own_property(agent, scope, receiver, key)? {
        None => create_data_property(agent, scope, receiver, key, value),
        Some(existing) if existing.is_accessor() => Ok(false),
        Some(existing) if existing.writable == Some(false) => Ok(false),
        Some(_) => {
            let descriptor = PropertyDescriptor {
                value: Some(value),
                ..PropertyDescriptor::default()
            };
            define_own_property(agent, scope, receiver, key, &descriptor)
        }
    }
}

/// [[Delete]] (Abschnitt 10.1.10, OrdinaryDelete 10.1.10.1). Bei einem
/// arguments-Objekt endet danach die Verknüpfung des Index (Abschnitt
/// 10.4.4.5).
pub fn delete(
    agent: &mut Agent,
    scope: &Scope,
    object: Local<'_>,
    key: PropertyKey<'_>,
) -> Completion<bool> {
    let object_class = class(agent, object)?;
    // [[Delete]] eines TypedArray (Abschnitt 10.4.5.7).
    if object_class == ObjectClass::TypedArray
        && let Some(result) = typed_array::delete(agent.heap(), object, key)
    {
        return Ok(result);
    }
    if object_class == ObjectClass::Platform && is_legacy_platform(agent.heap(), object) {
        return legacy_platform::delete(agent, scope, object, key);
    }
    // [[Delete]] eines Namensraums (Abschnitt 10.4.6.10).
    if object_class == ObjectClass::Namespace && !matches!(key, PropertyKey::Symbol(_)) {
        return Ok(!namespace::has_export(agent, object, key));
    }
    if object_class == ObjectClass::Proxy {
        let heap = agent.heap();
        let cursor = heap.local(scope, heap.get(object));
        loop {
            if let Step::Done(result) = proxy::delete(agent, cursor, key)? {
                return Ok(result);
            }
            if class(agent, cursor)? != ObjectClass::Proxy {
                return delete(agent, scope, cursor, key);
            }
        }
    }
    let Some(descriptor) = get_own_property(agent, scope, object, key)? else {
        return Ok(true);
    };
    if descriptor.configurable != Some(true) {
        return Ok(false);
    }
    remove_property(agent.heap_mut(), scope, object, key)?;
    if let PropertyKey::Index(index) = key {
        let heap = agent.heap();
        if let Some(object) = object_of(heap, object) {
            arguments::unmap(heap, object, index);
        }
    }
    Ok(true)
}

fn remove_property(
    heap: &mut Heap,
    scope: &Scope,
    object: Local<'_>,
    key: PropertyKey<'_>,
) -> Result<(), OutOfMemory> {
    let name = match key {
        PropertyKey::Index(index) => {
            if let Some(object) = object_of(heap, object) {
                storage::remove_element(heap, object, index);
            }
            return Ok(());
        }
        PropertyKey::String(name) | PropertyKey::Symbol(name) => name,
    };
    let (shape, position, count) = {
        let object_ref = object_of(heap, object).ok_or(OutOfMemory)?;
        let shape_ref = heap.object_shape(object_ref).ok_or(OutOfMemory)?;
        let Some((position, _)) = shape::find(heap, shape_ref, heap.get(name)) else {
            return Ok(());
        };
        let count = shape::count(heap, shape_ref);
        (
            heap.local(scope, Value::internal(shape_ref)),
            position,
            count,
        )
    };
    let shape = shape::rebuild(heap, scope, shape, position, None)?;
    let object = object_of(heap, object).ok_or(OutOfMemory)?;
    storage::remove_slot(heap, object, position, count);
    if let Some(shape) = shape::internal(heap.get(shape)) {
        heap.set_object_shape(object, shape);
    }
    Ok(())
}

/// [[OwnPropertyKeys]] (Abschnitt 10.1.11, OrdinaryOwnPropertyKeys
/// 10.1.11.1): Array-Indizes aufsteigend, dann Zeichenketten und danach
/// Symbole, jeweils in der Reihenfolge, in der sie entstanden sind. Ein
/// TypedArray nennt zuerst die Indizes seiner Elemente (Abschnitt
/// 10.4.5.8).
pub fn own_property_keys<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    object: Local<'_>,
) -> Completion<Vec<PropertyKey<'s>>> {
    let mut keys: Vec<PropertyKey<'s>> = Vec::new();
    match class(agent, object)? {
        // WebIDL, Abschnitt 3.9.6: Indizes und Namen, dann die eigenen.
        ObjectClass::Platform if is_legacy_platform(agent.heap(), object) => {
            legacy_platform::own_keys(agent, scope, object, &mut keys)?;
        }
        ObjectClass::Ordinary
        | ObjectClass::Array
        | ObjectClass::Function
        | ObjectClass::Arguments
        | ObjectClass::Error
        | ObjectClass::Builtin
        | ObjectClass::Primitive
        | ObjectClass::Iterator
        | ObjectClass::Generator
        | ObjectClass::Promise
        | ObjectClass::AsyncFromSyncIterator
        | ObjectClass::AsyncGenerator
        | ObjectClass::BoundFunction
        | ObjectClass::Collection
        | ObjectClass::RegExp
        | ObjectClass::Date
        | ObjectClass::DisposableStack
        | ObjectClass::Temporal
        | ObjectClass::Platform
        | ObjectClass::WeakRef
        | ObjectClass::FinalizationRegistry
        | ObjectClass::ArrayBuffer
        | ObjectClass::SharedArrayBuffer
        | ObjectClass::DataView => {}
        ObjectClass::TypedArray => typed_array::index_keys(agent, scope, object, &mut keys)?,
        // [[OwnPropertyKeys]] eines Namensraums (Abschnitt 10.4.6.11):
        // [[Exports]], dann die Symbole.
        ObjectClass::Namespace => namespace::export_keys(agent, scope, object, &mut keys)?,
        ObjectClass::Proxy => {
            let heap = agent.heap();
            let cursor = heap.local(scope, heap.get(object));
            loop {
                if let Step::Done(keys) = proxy::own_property_keys(agent, scope, cursor)? {
                    return Ok(keys);
                }
                if class(agent, cursor)? != ObjectClass::Proxy {
                    return own_property_keys(agent, scope, cursor);
                }
            }
        }
    }
    let heap = agent.heap();
    let Some(object) = object_of(heap, object) else {
        return Ok(keys);
    };
    keys.extend(
        storage::indices(heap, object)
            .into_iter()
            .map(PropertyKey::Index),
    );
    let entries = heap
        .object_shape(object)
        .map(|shape| shape::entries(heap, shape))
        .unwrap_or_default();
    for (key, _) in &entries {
        if let Kind::String(_) = key.kind() {
            keys.push(PropertyKey::String(heap.local(scope, *key)));
        }
    }
    for (key, _) in &entries {
        if let Kind::Symbol(_) = key.kind()
            && !is_private_name(heap, *key)
        {
            keys.push(PropertyKey::Symbol(heap.local(scope, *key)));
        }
    }
    Ok(keys)
}

/// Ein privates Element (Abschnitt 6.2.10) ohne seinen Namen.
#[derive(Clone, Copy)]
pub(crate) enum PrivateElement<'s> {
    Field(Local<'s>),
    Method(Local<'s>),
    /// Getter und Setter, jeder vielleicht *undefined*.
    Accessor {
        getter: Local<'s>,
        setter: Local<'s>,
    },
}

/// PrivateElementFind (Abschnitt 7.3.26) für den privaten Namen `name` am
/// Objekt `object`; `None` auch für einen anderen Wert als ein Objekt.
pub(crate) fn private_element_find<'s>(
    heap: &Heap,
    scope: &'s Scope,
    object: Local<'_>,
    name: Local<'_>,
) -> Option<PrivateElement<'s>> {
    let object = object_of(heap, object)?;
    Some(match find_own(heap, object, Key::Named(heap.get(name)))? {
        Own::Data { value, attributes } if attributes & WRITABLE != 0 => {
            PrivateElement::Field(heap.local(scope, value))
        }
        Own::Data { value, .. } => PrivateElement::Method(heap.local(scope, value)),
        Own::Accessor { getter, setter, .. } => PrivateElement::Accessor {
            getter: heap.local(scope, getter),
            setter: heap.local(scope, setter),
        },
    })
}

/// Legt das private Element `name` am Objekt `object` an oder ersetzt es.
/// [[Extensible]] gilt dafür nicht (PrivateFieldAdd und
/// PrivateMethodOrAccessorAdd, Abschnitte 7.3.27 und 7.3.28); ob es den
/// Namen schon gibt, prüft der Aufrufer.
pub(crate) fn private_element_write(
    agent: &mut Agent,
    scope: &Scope,
    object: Local<'_>,
    name: Local<'_>,
    element: PrivateElement<'_>,
) -> Result<(), OutOfMemory> {
    let property = match element {
        PrivateElement::Field(value) | PrivateElement::Method(value) => Property::Data {
            value,
            writable: matches!(element, PrivateElement::Field(_)),
            enumerable: false,
            configurable: false,
        },
        PrivateElement::Accessor { getter, setter } => Property::Accessor {
            getter,
            setter,
            enumerable: false,
            configurable: false,
        },
    };
    write_property(agent, scope, object, PropertyKey::Symbol(name), &property)
}

/// Die privaten Elemente des Objekts `object` mit ihren Namen, in der
/// Reihenfolge, in der sie entstanden sind.
pub(crate) fn private_elements<'s>(
    heap: &Heap,
    scope: &'s Scope,
    object: Local<'_>,
) -> Vec<(Local<'s>, PrivateElement<'s>)> {
    let entries = object_of(heap, object)
        .and_then(|object| heap.object_shape(object))
        .map(|shape| shape::entries(heap, shape))
        .unwrap_or_default();
    let mut elements = Vec::new();
    for (key, _) in entries {
        if !is_private_name(heap, key) {
            continue;
        }
        let name = heap.local(scope, key);
        if let Some(element) = private_element_find(heap, scope, object, name) {
            elements.push((name, element));
        }
    }
    elements
}

#[cfg(test)]
mod tests;
