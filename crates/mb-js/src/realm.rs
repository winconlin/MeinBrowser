//! Realms (Abschnitt 9.3) und die globale Umgebung (Abschnitt 9.1.1.4).
//!
//! Von den Intrinsics gibt es bisher die aus [`Intrinsic`]: die Prototypen,
//! die Literale und Zugriffe auf primitive Werte brauchen, was die Harness
//! von Test262 braucht, die Iteratoren für `for`-`of` und die
//! Ausbreitung und die Promises (siehe `builtins`); die übrigen kommen mit
//! den eingebauten Objekten. Das globale Objekt hat die Werteigenschaften
//! aus Abschnitt 19.1, die Funktionen aus 19.2, die Konstruktoren aus
//! 19.3 und die Objekte aus 19.4, die es schon gibt, und die Eigenschaften
//! des Hosts. [[GlobalThisValue]] ist das globale Objekt, außer der Host
//! gibt ein anderes Objekt dafür, etwa ein Browser den `WindowProxy` seines
//! Fensters ([`Host::create_global_this_value`](crate::host::Host::create_global_this_value)).
//!
//! Die globale Umgebung besteht wie in der Spezifikation aus einem
//! Objekt-Record über dem globalen Objekt und einem deklarativen Record für
//! `let`, `const` und `class`. Dessen Bindungen hält der Realm nach ihrem
//! Namen; vor der Initialisierung ist ihr Wert die Lücke.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use crate::agent::{Agent, Completion, ErrorKind};
use crate::builtin::builtin_function_with_prototype;
use crate::builtins::{self, FUNCTION_PROTOTYPE};
use crate::descriptor::PropertyDescriptor;
use crate::function::add_restricted_function_properties;
use crate::heap::{Local, Persistent, Scope};
use crate::key::PropertyKey;
use crate::object::{
    self, array_create, make_prototype_immutable, ordinary_object_create, primitive_object_create,
    string_create,
};
use crate::operations::{define_property_or_throw, get, has_own_property, has_property, set};
use crate::value::Value;

/// Ein Realm des Agents. Die Ordnung ist die des Anlegens; so taugt die
/// Nummer als Schlüssel einer `BTreeMap` (RS-3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct RealmId(usize);

impl RealmId {
    /// Die Nummer des Realms im Agent, wie sie ein Funktionsobjekt hält.
    pub(crate) fn index(self) -> usize {
        self.0
    }

    pub(crate) fn from_index(index: usize) -> RealmId {
        RealmId(index)
    }
}

/// Eine Bindung des deklarativen Records.
struct Binding {
    /// Der Wert, die Lücke vor der Initialisierung.
    value: Persistent,
    /// Unveränderliche Bindungen stammen von `const` und sind immer
    /// strikt.
    mutable: bool,
}

/// Die Intrinsics (Abschnitt 6.1.7.4), die es schon gibt.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Intrinsic {
    /// %Object.prototype% (Abschnitt 20.1.3) mit allen Eigenschaften, auch
    /// denen aus Anhang B.2.2.
    ObjectPrototype,
    /// %Function.prototype% (Abschnitt 20.2.3), selbst eine eingebaute
    /// Funktion, mit allen Eigenschaften, auch `caller` und `arguments` aus
    /// AddRestrictedFunctionProperties (Abschnitt 10.2.4).
    FunctionPrototype,
    /// %ThrowTypeError% (Abschnitt 10.2.4.1): wirft einen TypeError, ist
    /// nicht erweiterbar, `length` und `name` sind nicht konfigurierbar.
    ThrowTypeError,
    /// %Array.prototype% (Abschnitt 23.1.3): ein Array mit der Länge 0.
    ArrayPrototype,
    /// %Boolean.prototype% (Abschnitt 20.3.3), ein Boolean-Objekt mit
    /// *false*.
    BooleanPrototype,
    /// %Number.prototype% (Abschnitt 21.1.3), ein Number-Objekt mit +0.
    NumberPrototype,
    /// %String.prototype% (Abschnitt 22.1.3), ein String-Objekt mit der
    /// leeren Zeichenkette.
    StringPrototype,
    /// %Symbol.prototype% (Abschnitt 20.4.3).
    SymbolPrototype,
    /// %BigInt.prototype% (Abschnitt 21.2.3), ein gewöhnliches Objekt.
    BigIntPrototype,
    /// %Date.prototype% (Abschnitt 21.4.4), ein gewöhnliches Objekt.
    DatePrototype,
    /// %Iterator.prototype% (Abschnitt 27.1.3.3).
    IteratorPrototype,
    /// %IteratorHelperPrototype% (Abschnitt 27.1.2.1).
    IteratorHelperPrototype,
    /// %WrapForValidIteratorPrototype% (Abschnitt 27.1.3.2.2.1).
    WrapForValidIteratorPrototype,
    /// %ArrayIteratorPrototype% (Abschnitt 23.1.5.2).
    ArrayIteratorPrototype,
    /// %StringIteratorPrototype% (Abschnitt 22.1.5.1).
    StringIteratorPrototype,
    /// %AsyncIteratorPrototype% (Abschnitt 27.1.4) mit @@asyncIterator und
    /// @@asyncDispose.
    AsyncIteratorPrototype,
    /// %AsyncFromSyncIteratorPrototype% (Abschnitt 27.1.5.2) mit `next`,
    /// `return` und `throw`.
    AsyncFromSyncIteratorPrototype,
    /// %GeneratorFunction.prototype% (Abschnitt 27.6.3), der Prototyp der
    /// Generatorfunktionen.
    GeneratorFunctionPrototype,
    /// %GeneratorPrototype% (Abschnitt 27.8.1) mit `next`, `return` und
    /// `throw`.
    GeneratorPrototype,
    /// %AsyncGeneratorFunction.prototype% (Abschnitt 27.7.3), der Prototyp
    /// der async-Generatorfunktionen.
    AsyncGeneratorFunctionPrototype,
    /// %AsyncGeneratorPrototype% (Abschnitt 27.9.1) mit `next`, `return` und
    /// `throw`.
    AsyncGeneratorPrototype,
    /// %AsyncFunction.prototype% (Abschnitt 27.10.3), der Prototyp der
    /// async-Funktionen.
    AsyncFunctionPrototype,
    /// %Promise.prototype% (Abschnitt 27.5.5) mit `catch`, `finally` und
    /// `then`.
    PromisePrototype,
    /// %Map.prototype% (Abschnitt 24.1.3).
    MapPrototype,
    /// %MapIteratorPrototype% (Abschnitt 24.1.5.2).
    MapIteratorPrototype,
    /// %Set.prototype% (Abschnitt 24.2.4).
    SetPrototype,
    /// %SetIteratorPrototype% (Abschnitt 24.2.6.2).
    SetIteratorPrototype,
    /// %WeakMap.prototype% (Abschnitt 24.3.3).
    WeakMapPrototype,
    /// %WeakSet.prototype% (Abschnitt 24.4.3).
    WeakSetPrototype,
    /// %WeakRef.prototype% (Abschnitt 26.1.3).
    WeakRefPrototype,
    /// %FinalizationRegistry.prototype% (Abschnitt 26.2.3).
    FinalizationRegistryPrototype,
    /// %DisposableStack.prototype% und %AsyncDisposableStack.prototype%
    /// (Anker sec-properties-of-the-disposablestack-prototype-object und
    /// sec-properties-of-the-asyncdisposablestack-prototype-object).
    DisposableStackPrototype,
    AsyncDisposableStackPrototype,
    /// %Temporal.Duration.prototype% (Anker
    /// sec-properties-of-the-temporal-duration-prototype-object).
    TemporalDurationPrototype,
    /// %Temporal.Instant.prototype% (Anker
    /// sec-properties-of-the-temporal-instant-prototype-object).
    TemporalInstantPrototype,
    /// %Temporal.PlainDate.prototype% (Anker
    /// sec-properties-of-the-temporal-plaindate-prototype-object).
    TemporalPlainDatePrototype,
    /// %Temporal.PlainDateTime.prototype% (Anker
    /// sec-properties-of-the-temporal-plaindatetime-prototype-object).
    TemporalPlainDateTimePrototype,
    /// %Temporal.PlainMonthDay.prototype% (Anker
    /// sec-properties-of-the-temporal-plainmonthday-prototype-object).
    TemporalPlainMonthDayPrototype,
    /// %Temporal.PlainTime.prototype% (Anker
    /// sec-properties-of-the-temporal-plaintime-prototype-object).
    TemporalPlainTimePrototype,
    /// %Temporal.PlainYearMonth.prototype% (Anker
    /// sec-properties-of-the-temporal-plainyearmonth-prototype-object).
    TemporalPlainYearMonthPrototype,
    /// %Temporal.ZonedDateTime.prototype% (Anker
    /// sec-properties-of-the-temporal-zoneddatetime-prototype-object).
    TemporalZonedDateTimePrototype,
    /// %ArrayBuffer.prototype% (Abschnitt 25.1.6), ein gewöhnliches
    /// Objekt.
    ArrayBufferPrototype,
    /// %SharedArrayBuffer.prototype% (Abschnitt 25.2.5), ein gewöhnliches
    /// Objekt.
    SharedArrayBufferPrototype,
    /// %DataView.prototype% (Abschnitt 25.3.4), ein gewöhnliches Objekt.
    DataViewPrototype,
    /// %TypedArray.prototype% (Abschnitt 23.2.3), ein gewöhnliches Objekt.
    TypedArrayPrototype,
    /// Die Prototypen der zwölf Konstruktoren für TypedArrays (Abschnitt
    /// 23.2.7), gewöhnliche Objekte mit %TypedArray.prototype% als
    /// Prototyp, in der Reihenfolge der Tabelle der Konstruktoren.
    Int8ArrayPrototype,
    Uint8ArrayPrototype,
    Uint8ClampedArrayPrototype,
    Int16ArrayPrototype,
    Uint16ArrayPrototype,
    Int32ArrayPrototype,
    Uint32ArrayPrototype,
    BigInt64ArrayPrototype,
    BigUint64ArrayPrototype,
    Float16ArrayPrototype,
    Float32ArrayPrototype,
    Float64ArrayPrototype,
    /// %Array.prototype.values% (Abschnitt 23.1.3.38), auch @@iterator von
    /// Arrays und arguments-Objekten.
    ArrayPrototypeValues,
    /// %Array.prototype.entries% (Abschnitt 23.1.3.7), für Plattformobjekte
    /// mit *value iterator* (WebIDL, Abschnitt 3.7.9).
    ArrayPrototypeEntries,
    /// %Array.prototype.keys% (Abschnitt 23.1.3.19), ebenso.
    ArrayPrototypeKeys,
    /// %Array.prototype.forEach% (Abschnitt 23.1.3.15), ebenso.
    ArrayPrototypeForEach,
    /// %Error.prototype% (Abschnitt 20.5.3) mit `name`, `message` und
    /// `toString`.
    ErrorPrototype,
    /// %EvalError.prototype% (Abschnitt 20.5.6.3), wie die fünf folgenden
    /// mit `name` und `message` und %Error.prototype% als Prototyp.
    EvalErrorPrototype,
    /// %RangeError.prototype%
    RangeErrorPrototype,
    /// %ReferenceError.prototype%
    ReferenceErrorPrototype,
    /// %SyntaxError.prototype%
    SyntaxErrorPrototype,
    /// %TypeError.prototype%
    TypeErrorPrototype,
    /// %URIError.prototype%
    URIErrorPrototype,
    /// %AggregateError.prototype% (Abschnitt 20.5.7.3), auch mit `name`
    /// und `message` und %Error.prototype% als Prototyp.
    AggregateErrorPrototype,
    /// %SuppressedError.prototype% (Abschnitt 20.5.8.3), ebenso.
    SuppressedErrorPrototype,
    /// %Object% (Abschnitt 20.1.1).
    Object,
    /// %Array% (Abschnitt 23.1.1).
    Array,
    /// %Function% (Abschnitt 20.2.1), bisher ohne CreateDynamicFunction:
    /// Aufruf und `new` enden als nicht unterstützt, bis `eval` kommt.
    Function,
    /// %String% (Abschnitt 22.1.1).
    String,
    /// %Symbol% (Abschnitt 20.4.1) mit den bekannten Symbolen und
    /// `prototype`.
    Symbol,
    /// %Error% (Abschnitt 20.5.1).
    Error,
    /// %EvalError% (Abschnitt 20.5.6.1), wie die fünf folgenden mit %Error%
    /// als Prototyp.
    EvalError,
    /// %RangeError%
    RangeError,
    /// %ReferenceError%
    ReferenceError,
    /// %SyntaxError%
    SyntaxError,
    /// %TypeError%
    TypeError,
    /// %URIError%
    URIError,
    /// %AggregateError% (Abschnitt 20.5.7.1), auch mit %Error% als
    /// Prototyp.
    AggregateError,
    /// %SuppressedError% (Abschnitt 20.5.8.1), ebenso.
    SuppressedError,
    /// %Promise% (Abschnitt 27.5.3).
    Promise,
    /// %Boolean% (Abschnitt 20.3.1).
    Boolean,
    /// %Number% (Abschnitt 21.1.1).
    Number,
    /// %BigInt% (Abschnitt 21.2.1).
    BigInt,
    /// %Date% (Abschnitt 21.4.2).
    Date,
    /// %Math% (Abschnitt 21.3).
    Math,
    /// %isFinite% (Abschnitt 19.2.2).
    IsFinite,
    /// %isNaN% (Abschnitt 19.2.3).
    IsNaN,
    /// %parseFloat% (Abschnitt 19.2.4), zugleich `Number.parseFloat`.
    ParseFloat,
    /// %parseInt% (Abschnitt 19.2.5), zugleich `Number.parseInt`.
    ParseInt,
    /// %decodeURI% (Abschnitt 19.2.6.1).
    DecodeUri,
    /// %decodeURIComponent% (Abschnitt 19.2.6.2).
    DecodeUriComponent,
    /// %encodeURI% (Abschnitt 19.2.6.3).
    EncodeUri,
    /// %encodeURIComponent% (Abschnitt 19.2.6.4).
    EncodeUriComponent,
    /// %eval% (Abschnitt 19.2.1); ein Aufruf über den Namen `eval`, der
    /// sie findet, ist ein direktes `eval`.
    Eval,
    /// %GeneratorFunction% (Abschnitt 27.6.1), ohne globalen Namen.
    GeneratorFunction,
    /// %AsyncGeneratorFunction% (Abschnitt 27.7.1), ohne globalen Namen.
    AsyncGeneratorFunction,
    /// %AsyncFunction% (Abschnitt 27.10.1), ohne globalen Namen.
    AsyncFunction,
    /// %Iterator% (Abschnitt 27.1.3.1).
    Iterator,
    /// %JSON% (Abschnitt 25.5).
    Json,
    /// %Map% (Abschnitt 24.1.1).
    Map,
    /// %Set% (Abschnitt 24.2.2).
    Set,
    /// %WeakMap% (Abschnitt 24.3.1).
    WeakMap,
    /// %WeakSet% (Abschnitt 24.4.1).
    WeakSet,
    /// %WeakRef% (Abschnitt 26.1.1).
    WeakRef,
    /// %FinalizationRegistry% (Abschnitt 26.2.1).
    FinalizationRegistry,
    /// %DisposableStack% und %AsyncDisposableStack% (Anker
    /// sec-disposablestack-constructor und
    /// sec-asyncdisposablestack-constructor).
    DisposableStack,
    AsyncDisposableStack,
    /// %Temporal% (Anker sec-temporal-objects), ein gewöhnliches Objekt
    /// mit den Konstruktoren von Temporal.
    Temporal,
    /// %Temporal.Duration% (Anker sec-temporal-duration-constructor).
    TemporalDuration,
    /// %Temporal.Instant% (Anker sec-temporal-instant-constructor).
    TemporalInstant,
    /// %Temporal.PlainDate% (Anker sec-temporal-plaindate-constructor).
    TemporalPlainDate,
    /// %Temporal.PlainDateTime% (Anker
    /// sec-temporal-plaindatetime-constructor).
    TemporalPlainDateTime,
    /// %Temporal.PlainMonthDay% (Anker
    /// sec-temporal-plainmonthday-constructor).
    TemporalPlainMonthDay,
    /// %Temporal.PlainTime% (Anker sec-temporal-plaintime-constructor).
    TemporalPlainTime,
    /// %Temporal.PlainYearMonth% (Anker
    /// sec-temporal-plainyearmonth-constructor).
    TemporalPlainYearMonth,
    /// %Temporal.ZonedDateTime% (Anker
    /// sec-temporal-zoneddatetime-constructor).
    TemporalZonedDateTime,
    /// %ArrayBuffer% (Abschnitt 25.1.4).
    ArrayBuffer,
    /// %SharedArrayBuffer% (Abschnitt 25.2.3).
    SharedArrayBuffer,
    /// %Atomics% (Abschnitt 25.4).
    Atomics,
    /// %DataView% (Abschnitt 25.3.2).
    DataView,
    /// %TypedArray% (Abschnitt 23.2.1), ohne globalen Namen.
    TypedArray,
    /// Die zwölf Konstruktoren für TypedArrays (Abschnitt 23.2.5) mit
    /// %TypedArray% als Prototyp.
    Int8Array,
    Uint8Array,
    Uint8ClampedArray,
    Int16Array,
    Uint16Array,
    Int32Array,
    Uint32Array,
    BigInt64Array,
    BigUint64Array,
    Float16Array,
    Float32Array,
    Float64Array,
    /// %Reflect% (Abschnitt 28.1).
    Reflect,
    /// %Proxy% (Abschnitt 28.2.1).
    Proxy,
    /// %RegExp% (Abschnitt 22.2.4).
    RegExp,
    /// %RegExp.prototype% (Abschnitt 22.2.6).
    RegExpPrototype,
    /// %RegExpStringIteratorPrototype% (Abschnitt 22.2.9.2).
    RegExpStringIteratorPrototype,
}

impl Intrinsic {
    /// Der Prototyp der Fehlerobjekte der Art `kind`.
    pub(crate) fn error_prototype(kind: ErrorKind) -> Intrinsic {
        match kind {
            ErrorKind::RangeError => Intrinsic::RangeErrorPrototype,
            ErrorKind::ReferenceError => Intrinsic::ReferenceErrorPrototype,
            ErrorKind::SyntaxError => Intrinsic::SyntaxErrorPrototype,
            ErrorKind::TypeError => Intrinsic::TypeErrorPrototype,
            ErrorKind::URIError => Intrinsic::URIErrorPrototype,
        }
    }
}

pub(crate) struct Realm {
    intrinsics: BTreeMap<Intrinsic, Persistent>,
    /// [[GlobalObject]].
    global_object: Persistent,
    /// [[GlobalThisValue]] der globalen Umgebung: das globale Objekt oder,
    /// wenn der Host es so will, ein anderes Objekt.
    global_this: Persistent,
    /// [[DeclarativeRecord]] der globalen Umgebung.
    declarative: BTreeMap<Vec<u16>, Binding>,
    /// Der Zustand von `Math.random`: Jeder Realm hat seine eigene Folge
    /// (Abschnitt 21.3.2.27).
    random: [u64; 2],
    /// Die Objekte der Schnittstellen von Plattformobjekten (WebIDL), nach
    /// der Nummer der Schnittstelle im Agent ([`crate::platform`]).
    pub(crate) platform: BTreeMap<i32, PlatformObjects>,
}

/// Was ein Realm zu einer Schnittstelle von Plattformobjekten hält.
pub(crate) struct PlatformObjects {
    /// Das Schnittstellenobjekt (WebIDL, *interface object*).
    pub(crate) interface: Persistent,
    /// Das Prototypobjekt (*interface prototype object*).
    pub(crate) prototype: Persistent,
    /// [[Unforgeables]] des Schnittstellenobjekts, wenn die Schnittstelle
    /// selbst Attribute mit [LegacyUnforgeable] hat.
    pub(crate) unforgeables: Option<Persistent>,
    /// Das Prototypobjekt der Iteratoren (*iterator prototype object*),
    /// wenn die Schnittstelle einen *pair iterator* hat.
    pub(crate) iterator_prototype: Option<Persistent>,
}

/// Was GetIdentifierReference (Abschnitt 9.1.2.1) in der globalen Umgebung
/// findet: eine nicht auflösbare Referenz oder eine mit der globalen
/// Umgebung als [[Base]]. Ob dann der deklarative Record oder der
/// Objekt-Record gilt, entscheiden GetBindingValue und SetMutableBinding
/// (Abschnitte 9.1.1.4.6 und 9.1.1.4.5) erst beim Zugriff.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GlobalReference {
    Unresolvable,
    Global,
}

impl GlobalReference {
    /// Die Zahl, die der Interpreter im Register ablegt.
    pub(crate) fn number(self) -> i32 {
        match self {
            GlobalReference::Unresolvable => 0,
            GlobalReference::Global => 1,
        }
    }

    pub(crate) fn from_number(number: f64) -> GlobalReference {
        if number == 1.0 {
            GlobalReference::Global
        } else {
            GlobalReference::Unresolvable
        }
    }
}

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

impl Agent {
    /// InitializeHostDefinedRealm (Abschnitt 9.3.1) ohne den
    /// Ausführungskontext: CreateIntrinsics (Abschnitt 9.3.2) für die
    /// Intrinsics aus [`Intrinsic`], das globale Objekt vom Host
    /// ([`Host::create_global_object`](crate::host::Host::create_global_object))
    /// oder als gewöhnliches Objekt mit %Object.prototype% als Prototyp,
    /// [[GlobalThisValue]] vom Host
    /// ([`Host::create_global_this_value`](crate::host::Host::create_global_this_value))
    /// oder das globale Objekt,
    /// SetDefaultGlobalBindings (Abschnitt 9.3.3) für die Eigenschaften, die es schon gibt, und
    /// zuletzt die Eigenschaften des Hosts
    /// ([`Host::define_global_properties`](crate::host::Host::define_global_properties)).
    /// Scheitert das, gibt es den Realm nicht. Im Belastungsmodus des Heaps
    /// entsteht der Realm ohne Sammlungen, eine Sammlung am Ende verschiebt
    /// ihn dann einmal ([`Heap::pause_stress`](crate::heap::Heap::pause_stress)).
    pub fn create_realm(&mut self) -> Completion<RealmId> {
        self.create_realm_with(true)
    }

    /// Wie [`Agent::create_realm`], aber mit Sammlungen vor jeder
    /// Anforderung, wenn der Heap im Belastungsmodus ist.
    #[cfg(test)]
    pub(crate) fn create_realm_under_stress(&mut self) -> Completion<RealmId> {
        self.create_realm_with(false)
    }

    fn create_realm_with(&mut self, pause_stress: bool) -> Completion<RealmId> {
        let realm = RealmId(self.realms.len());
        let (global_object, global_this) = self.scope(|agent, scope| {
            let undefined = agent.heap().local(scope, Value::UNDEFINED);
            let heap = agent.heap_mut();
            (heap.persist(undefined), heap.persist(undefined))
        });
        self.realms.push(Realm {
            intrinsics: BTreeMap::new(),
            global_object,
            global_this,
            declarative: BTreeMap::new(),
            random: builtins::random_seed(),
            platform: BTreeMap::new(),
        });
        if pause_stress {
            self.heap_mut().pause_stress();
        }
        let result = self.scope(|agent, scope| initialize_realm(agent, scope, realm));
        if pause_stress {
            self.heap_mut().resume_stress();
        }
        if let Err(abrupt) = result {
            self.discard_realm(realm);
            return Err(abrupt);
        }
        if pause_stress && self.heap().stress() {
            self.heap_mut().collect();
        }
        Ok(realm)
    }

    /// Entfernt den Realm, dessen Aufbau scheiterte. Darin lief kein Code,
    /// also verweist nur er selbst auf seine Objekte.
    fn discard_realm(&mut self, realm: RealmId) {
        if realm.0.checked_add(1) != Some(self.realms.len()) {
            return;
        }
        let Some(old) = self.realms.pop() else {
            return;
        };
        let heap = self.heap_mut();
        for (_, handle) in old.intrinsics {
            heap.release(handle);
        }
        for (_, binding) in old.declarative {
            heap.release(binding.value);
        }
        heap.release(old.global_object);
        heap.release(old.global_this);
        for (_, objects) in old.platform {
            heap.release(objects.interface);
            heap.release(objects.prototype);
            if let Some(unforgeables) = objects.unforgeables {
                heap.release(unforgeables);
            }
            if let Some(iterator_prototype) = objects.iterator_prototype {
                heap.release(iterator_prototype);
            }
        }
    }

    /// Setzt ein Intrinsic des Realms, während er entsteht.
    pub(crate) fn set_intrinsic(&mut self, realm: RealmId, intrinsic: Intrinsic, value: Local<'_>) {
        let handle = self.heap_mut().persist(value);
        let old = match self.realms.get_mut(realm.0) {
            Some(entry) => entry.intrinsics.insert(intrinsic, handle),
            None => Some(handle),
        };
        if let Some(old) = old {
            self.heap_mut().release(old);
        }
    }

    /// Setzt [[GlobalObject]] und [[GlobalThisValue]] des Realms, während
    /// er entsteht (SetRealmGlobalObject, Abschnitt 9.3.3).
    fn set_global_object(&mut self, realm: RealmId, global: Local<'_>, this_value: Local<'_>) {
        let (realms, heap) = self.realms_and_heap();
        if let Some(entry) = realms.get(realm.0) {
            heap.set_persistent(&entry.global_object, global);
            heap.set_persistent(&entry.global_this, this_value);
        }
    }

    fn realm(&self, realm: RealmId) -> Option<&Realm> {
        self.realms.get(realm.0)
    }

    /// Ein Intrinsic des Realms.
    /// Der Zustand von `Math.random` im Realm `realm`.
    pub(crate) fn random_state(&mut self, realm: RealmId) -> Option<&mut [u64; 2]> {
        self.realms
            .get_mut(realm.index())
            .map(|realm| &mut realm.random)
    }

    pub fn intrinsic<'s>(
        &self,
        scope: &'s Scope,
        realm: RealmId,
        intrinsic: Intrinsic,
    ) -> Local<'s> {
        let value = self
            .realm(realm)
            .and_then(|realm| realm.intrinsics.get(&intrinsic))
            .map_or(Value::UNDEFINED, |handle| {
                self.heap().get_persistent(handle)
            });
        self.heap().local(scope, value)
    }

    /// Das globale Objekt des Realms.
    pub fn global_object<'s>(&self, scope: &'s Scope, realm: RealmId) -> Local<'s> {
        let value = self.realm(realm).map_or(Value::UNDEFINED, |realm| {
            self.heap().get_persistent(&realm.global_object)
        });
        self.heap().local(scope, value)
    }

    /// [[GlobalThisValue]] der globalen Umgebung des Realms: `this` auf
    /// oberster Ebene eines Skripts, in nicht strikten Funktionen ohne
    /// `this` und `globalThis`.
    pub fn global_this<'s>(&self, scope: &'s Scope, realm: RealmId) -> Local<'s> {
        let value = self.realm(realm).map_or(Value::UNDEFINED, |realm| {
            self.heap().get_persistent(&realm.global_this)
        });
        self.heap().local(scope, value)
    }

    /// Der Wert einer Bindung des deklarativen Records, `None` ohne
    /// Bindung.
    fn declarative_value<'s>(
        &self,
        scope: &'s Scope,
        realm: RealmId,
        name: &[u16],
    ) -> Option<(Local<'s>, bool)> {
        let binding = self.realm(realm)?.declarative.get(name)?;
        let value = self.heap().get_persistent(&binding.value);
        Some((self.heap().local(scope, value), binding.mutable))
    }

    // Die globale Umgebung

    /// HasLexicalDeclaration (Abschnitt 9.1.1.4.12).
    pub(crate) fn has_lexical_declaration(&self, realm: RealmId, name: &[u16]) -> bool {
        self.realm(realm)
            .is_some_and(|realm| realm.declarative.contains_key(name))
    }

    /// HasRestrictedGlobalProperty (Abschnitt 9.1.1.4.13).
    pub(crate) fn has_restricted_global_property(
        &mut self,
        scope: &Scope,
        realm: RealmId,
        key: PropertyKey<'_>,
    ) -> Completion<bool> {
        let global = self.global_object(scope, realm);
        let existing = object::get_own_property(self, scope, global, key)?;
        Ok(existing.is_some_and(|property| property.configurable == Some(false)))
    }

    /// CanDeclareGlobalVar (Abschnitt 9.1.1.4.14).
    pub(crate) fn can_declare_global_var(
        &mut self,
        scope: &Scope,
        realm: RealmId,
        key: PropertyKey<'_>,
    ) -> Completion<bool> {
        let global = self.global_object(scope, realm);
        if has_own_property(self, scope, global, key)? {
            return Ok(true);
        }
        object::is_extensible(self, global)
    }

    /// CanDeclareGlobalFunction (Abschnitt 9.1.1.4.15).
    pub(crate) fn can_declare_global_function(
        &mut self,
        scope: &Scope,
        realm: RealmId,
        key: PropertyKey<'_>,
    ) -> Completion<bool> {
        let global = self.global_object(scope, realm);
        let Some(existing) = object::get_own_property(self, scope, global, key)? else {
            return object::is_extensible(self, global);
        };
        if existing.configurable == Some(true) {
            return Ok(true);
        }
        Ok(existing.is_data()
            && existing.writable == Some(true)
            && existing.enumerable == Some(true))
    }

    /// CreateGlobalFunctionBinding (Abschnitt 9.1.1.4.17).
    pub(crate) fn create_global_function_binding(
        &mut self,
        scope: &Scope,
        realm: RealmId,
        key: PropertyKey<'_>,
        function: Local<'_>,
        deletable: bool,
    ) -> Completion<()> {
        let global = self.global_object(scope, realm);
        let existing = object::get_own_property(self, scope, global, key)?;
        let descriptor = if existing.is_none_or(|property| property.configurable == Some(true)) {
            PropertyDescriptor::data(function, true, true, deletable)
        } else {
            PropertyDescriptor {
                value: Some(function),
                ..PropertyDescriptor::default()
            }
        };
        define_property_or_throw(self, scope, global, key, &descriptor)?;
        set(self, scope, global, key, function, false)
    }

    /// CreateGlobalVarBinding (Abschnitt 9.1.1.4.16).
    pub(crate) fn create_global_var_binding(
        &mut self,
        scope: &Scope,
        realm: RealmId,
        key: PropertyKey<'_>,
        deletable: bool,
    ) -> Completion<()> {
        let global = self.global_object(scope, realm);
        let has_property = has_own_property(self, scope, global, key)?;
        let extensible = object::is_extensible(self, global)?;
        if !has_property && extensible {
            // CreateMutableBinding und InitializeBinding des Objekt-Records
            // (Abschnitte 9.1.1.2.2 und 9.1.1.2.4).
            let undefined = self.heap().local(scope, Value::UNDEFINED);
            let descriptor = PropertyDescriptor::data(undefined, true, true, deletable);
            define_property_or_throw(self, scope, global, key, &descriptor)?;
            self.object_set_mutable_binding(scope, global, key, undefined, false)?;
        }
        Ok(())
    }

    /// CreateMutableBinding oder CreateImmutableBinding der globalen
    /// Umgebung (Abschnitte 9.1.1.4.2 und 9.1.1.4.3) für `let` und `const`.
    pub(crate) fn create_lexical_binding(
        &mut self,
        scope: &Scope,
        realm: RealmId,
        name: &[u16],
        mutable: bool,
    ) -> Completion<()> {
        if self.has_lexical_declaration(realm, name) {
            return Err(self.throw_error(ErrorKind::TypeError));
        }
        let hole = self.heap().local(scope, Value::HOLE);
        let value = self.heap_mut().persist(hole);
        if let Some(realm) = self.realms.get_mut(realm.0) {
            realm
                .declarative
                .insert(name.to_vec(), Binding { value, mutable });
        }
        Ok(())
    }

    /// InitializeBinding der globalen Umgebung (Abschnitt 9.1.1.4.4) für
    /// eine Bindung des deklarativen Records.
    pub(crate) fn initialize_lexical_binding(
        &mut self,
        realm: RealmId,
        name: &[u16],
        value: Local<'_>,
    ) {
        let (realms, heap) = self.realms_and_heap();
        if let Some(binding) = realms
            .get(realm.0)
            .and_then(|realm| realm.declarative.get(name))
        {
            heap.set_persistent(&binding.value, value);
        }
    }

    /// GetIdentifierReference (Abschnitt 9.1.2.1) mit HasBinding der
    /// globalen Umgebung (Abschnitt 9.1.1.4.1).
    pub(crate) fn resolve_global(
        &mut self,
        scope: &Scope,
        realm: RealmId,
        name: &[u16],
        key: PropertyKey<'_>,
    ) -> Completion<GlobalReference> {
        if self.has_lexical_declaration(realm, name) {
            return Ok(GlobalReference::Global);
        }
        let global = self.global_object(scope, realm);
        Ok(if has_property(self, global, key)? {
            GlobalReference::Global
        } else {
            GlobalReference::Unresolvable
        })
    }

    /// GetValue (Abschnitt 6.2.5.5) für eine Referenz in die globale
    /// Umgebung, mit GetBindingValue (Abschnitte 9.1.1.4.6, 9.1.1.1.6 und
    /// 9.1.1.2.6).
    pub(crate) fn get_global<'s>(
        &mut self,
        scope: &'s Scope,
        realm: RealmId,
        reference: GlobalReference,
        name: &[u16],
        key: PropertyKey<'_>,
        strict: bool,
    ) -> Completion<Local<'s>> {
        if reference == GlobalReference::Unresolvable {
            return Err(self.throw_error(ErrorKind::ReferenceError));
        }
        if let Some((value, _)) = self.declarative_value(scope, realm, name) {
            if self.heap().get(value).is_hole() {
                return Err(self.throw_error(ErrorKind::ReferenceError));
            }
            return Ok(value);
        }
        let global = self.global_object(scope, realm);
        if !has_property(self, global, key)? {
            if !strict {
                return Ok(self.heap().local(scope, Value::UNDEFINED));
            }
            return Err(self.throw_error(ErrorKind::ReferenceError));
        }
        get(self, scope, global, key)
    }

    /// PutValue (Abschnitt 6.2.5.6) für eine Referenz in die globale
    /// Umgebung, mit SetMutableBinding (Abschnitte 9.1.1.4.5, 9.1.1.1.5
    /// und 9.1.1.2.5).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn put_global(
        &mut self,
        scope: &Scope,
        realm: RealmId,
        reference: GlobalReference,
        name: &[u16],
        key: PropertyKey<'_>,
        value: Local<'_>,
        strict: bool,
    ) -> Completion<()> {
        let global = self.global_object(scope, realm);
        if reference == GlobalReference::Unresolvable {
            if strict {
                return Err(self.throw_error(ErrorKind::ReferenceError));
            }
            return set(self, scope, global, key, value, false);
        }
        let Some((current, mutable)) = self.declarative_value(scope, realm, name) else {
            return self.object_set_mutable_binding(scope, global, key, value, strict);
        };
        if self.heap().get(current).is_hole() {
            return Err(self.throw_error(ErrorKind::ReferenceError));
        }
        if !mutable {
            // Unveränderliche Bindungen sind strikt.
            return Err(self.throw_error(ErrorKind::TypeError));
        }
        self.initialize_lexical_binding(realm, name, value);
        Ok(())
    }

    /// SetMutableBinding des Objekt-Records (Abschnitt 9.1.1.2.5).
    fn object_set_mutable_binding(
        &mut self,
        scope: &Scope,
        object: Local<'_>,
        key: PropertyKey<'_>,
        value: Local<'_>,
        strict: bool,
    ) -> Completion<()> {
        let still_exists = has_property(self, object, key)?;
        if !still_exists && strict {
            return Err(self.throw_error(ErrorKind::ReferenceError));
        }
        set(self, scope, object, key, value, strict)
    }

    /// DeleteBinding der globalen Umgebung (Abschnitt 9.1.1.4.7). Die
    /// Bindungen des deklarativen Records stammen alle aus Deklarationen
    /// und lassen sich nicht löschen.
    pub(crate) fn delete_global(
        &mut self,
        scope: &Scope,
        realm: RealmId,
        name: &[u16],
        key: PropertyKey<'_>,
    ) -> Completion<bool> {
        if self.has_lexical_declaration(realm, name) {
            return Ok(false);
        }
        let global = self.global_object(scope, realm);
        if has_own_property(self, scope, global, key)? {
            return object::delete(self, scope, global, key);
        }
        Ok(true)
    }
}

/// Der Aufbau eines neuen Realms in [`Agent::create_realm`].
fn initialize_realm(agent: &mut Agent, scope: &Scope, realm: RealmId) -> Completion<()> {
    create_intrinsics(agent, scope, realm)?;
    let exotic = match agent.host() {
        Some(host) => host.create_global_object(agent, scope, realm)?,
        None => None,
    };
    let global = match exotic {
        Some(global) => global,
        None => {
            let prototype = agent.intrinsic(scope, realm, Intrinsic::ObjectPrototype);
            ordinary_object_create(agent, scope, Some(prototype))?
        }
    };
    let this_value = match agent.host() {
        Some(host) => host.create_global_this_value(agent, scope, realm, global)?,
        None => None,
    };
    agent.set_global_object(realm, global, this_value.unwrap_or(global));
    set_default_global_bindings(agent, scope, realm, global)?;
    if let Some(host) = agent.host() {
        host.define_global_properties(agent, scope, realm)?;
    }
    Ok(())
}

/// CreateIntrinsics (Abschnitt 9.3.2) für die Intrinsics, die es schon gibt:
/// erst %Object.prototype% und %Function.prototype%, auf denen alle anderen
/// aufbauen, dann die Prototypen der Arrays und der primitiven Werte, dann
/// die eingebauten Objekte aus `builtins`, zuletzt `caller` und `arguments`
/// an %Function.prototype% (Schritt 3).
fn create_intrinsics(agent: &mut Agent, scope: &Scope, realm: RealmId) -> Completion<()> {
    let object = ordinary_object_create(agent, scope, None)?;
    // %Object.prototype% ist ein Objekt mit unveränderlichem Prototyp
    // (Abschnitt 20.1.3).
    make_prototype_immutable(agent, object);
    agent.set_intrinsic(realm, Intrinsic::ObjectPrototype, object);
    let function =
        builtin_function_with_prototype(agent, scope, realm, &FUNCTION_PROTOTYPE, object)?;
    agent.set_intrinsic(realm, Intrinsic::FunctionPrototype, function);
    let array = array_create(agent, scope, 0, Some(object))?;
    agent.set_intrinsic(realm, Intrinsic::ArrayPrototype, array);
    let heap = agent.heap();
    let (no, zero) = (
        heap.local(scope, Value::FALSE),
        heap.local(scope, Value::int32(0)),
    );
    let boolean = primitive_object_create(agent, scope, no, object)?;
    agent.set_intrinsic(realm, Intrinsic::BooleanPrototype, boolean);
    let number = primitive_object_create(agent, scope, zero, object)?;
    agent.set_intrinsic(realm, Intrinsic::NumberPrototype, number);
    let empty = agent.heap_mut().alloc_string(scope, &[])?;
    let string = string_create(agent, scope, empty, object)?;
    agent.set_intrinsic(realm, Intrinsic::StringPrototype, string);
    let symbol = ordinary_object_create(agent, scope, Some(object))?;
    agent.set_intrinsic(realm, Intrinsic::SymbolPrototype, symbol);
    let bigint = ordinary_object_create(agent, scope, Some(object))?;
    agent.set_intrinsic(realm, Intrinsic::BigIntPrototype, bigint);
    let date = ordinary_object_create(agent, scope, Some(object))?;
    agent.set_intrinsic(realm, Intrinsic::DatePrototype, date);
    builtins::create_intrinsics(agent, scope, realm)?;
    add_restricted_function_properties(agent, scope, realm, function)
}

/// SetDefaultGlobalBindings (Abschnitt 9.3.3) für die Werteigenschaften aus
/// Abschnitt 19.1, die Funktionen aus Abschnitt 19.2, soweit es sie gibt,
/// die Konstruktoren aus Abschnitt 19.3, die es schon gibt, und %Math%.
fn set_default_global_bindings(
    agent: &mut Agent,
    scope: &Scope,
    realm: RealmId,
    global: Local<'_>,
) -> Completion<()> {
    let infinity = agent.heap().local(scope, Value::number(f64::INFINITY));
    let nan = agent.heap().local(scope, Value::number(f64::NAN));
    let undefined = agent.heap().local(scope, Value::UNDEFINED);
    // globalThis ist [[GlobalThisValue]], schreibbar und konfigurierbar,
    // die übrigen Werteigenschaften sind keines von beiden. Aufzählbar ist
    // keine.
    let this_value = agent.global_this(scope, realm);
    let properties = [
        ("globalThis", this_value, true),
        ("Infinity", infinity, false),
        ("NaN", nan, false),
        ("undefined", undefined, false),
    ];
    for (name, value, writable) in properties {
        let key = agent.key_from_units(scope, &units(name))?;
        let descriptor = PropertyDescriptor::data(value, writable, false, writable);
        define_property_or_throw(agent, scope, global, key, &descriptor)?;
    }
    let intrinsics = [
        ("AggregateError", Intrinsic::AggregateError),
        ("Array", Intrinsic::Array),
        ("ArrayBuffer", Intrinsic::ArrayBuffer),
        ("AsyncDisposableStack", Intrinsic::AsyncDisposableStack),
        ("BigInt", Intrinsic::BigInt),
        ("BigInt64Array", Intrinsic::BigInt64Array),
        ("BigUint64Array", Intrinsic::BigUint64Array),
        ("Boolean", Intrinsic::Boolean),
        ("DataView", Intrinsic::DataView),
        ("Date", Intrinsic::Date),
        ("DisposableStack", Intrinsic::DisposableStack),
        ("Error", Intrinsic::Error),
        ("EvalError", Intrinsic::EvalError),
        ("FinalizationRegistry", Intrinsic::FinalizationRegistry),
        ("Float16Array", Intrinsic::Float16Array),
        ("Float32Array", Intrinsic::Float32Array),
        ("Float64Array", Intrinsic::Float64Array),
        ("Function", Intrinsic::Function),
        ("Int8Array", Intrinsic::Int8Array),
        ("Int16Array", Intrinsic::Int16Array),
        ("Int32Array", Intrinsic::Int32Array),
        ("Iterator", Intrinsic::Iterator),
        ("Map", Intrinsic::Map),
        ("Number", Intrinsic::Number),
        ("Object", Intrinsic::Object),
        ("Promise", Intrinsic::Promise),
        ("Proxy", Intrinsic::Proxy),
        ("RangeError", Intrinsic::RangeError),
        ("ReferenceError", Intrinsic::ReferenceError),
        ("RegExp", Intrinsic::RegExp),
        ("Set", Intrinsic::Set),
        ("SharedArrayBuffer", Intrinsic::SharedArrayBuffer),
        ("String", Intrinsic::String),
        ("SuppressedError", Intrinsic::SuppressedError),
        ("Symbol", Intrinsic::Symbol),
        ("SyntaxError", Intrinsic::SyntaxError),
        ("TypeError", Intrinsic::TypeError),
        ("Uint8Array", Intrinsic::Uint8Array),
        ("Uint8ClampedArray", Intrinsic::Uint8ClampedArray),
        ("Uint16Array", Intrinsic::Uint16Array),
        ("Uint32Array", Intrinsic::Uint32Array),
        ("URIError", Intrinsic::URIError),
        ("WeakMap", Intrinsic::WeakMap),
        ("WeakRef", Intrinsic::WeakRef),
        ("WeakSet", Intrinsic::WeakSet),
        // Die Funktionen aus Abschnitt 19.2 und %Atomics%, %JSON%, %Math%
        // und %Reflect% aus Abschnitt 19.4 haben dieselben Attribute, ebenso
        // %Temporal%, das der Vorschlag dort ergänzt.
        ("eval", Intrinsic::Eval),
        ("isFinite", Intrinsic::IsFinite),
        ("isNaN", Intrinsic::IsNaN),
        ("parseFloat", Intrinsic::ParseFloat),
        ("parseInt", Intrinsic::ParseInt),
        ("decodeURI", Intrinsic::DecodeUri),
        ("decodeURIComponent", Intrinsic::DecodeUriComponent),
        ("encodeURI", Intrinsic::EncodeUri),
        ("encodeURIComponent", Intrinsic::EncodeUriComponent),
        ("Atomics", Intrinsic::Atomics),
        ("JSON", Intrinsic::Json),
        ("Math", Intrinsic::Math),
        ("Reflect", Intrinsic::Reflect),
        ("Temporal", Intrinsic::Temporal),
    ];
    for (name, intrinsic) in intrinsics {
        let value = agent.intrinsic(scope, realm, intrinsic);
        let key = agent.key_from_units(scope, &units(name))?;
        let descriptor = PropertyDescriptor::data(value, true, false, true);
        define_property_or_throw(agent, scope, global, key, &descriptor)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
