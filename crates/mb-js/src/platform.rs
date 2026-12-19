//! Plattformobjekte nach WebIDL (Abschnitt 3, „JavaScript binding“): die
//! Laufzeit, auf der die Bindings des Browsers sitzen.
//!
//! Eine Schnittstelle ([`Interface`]) ist eine feste Tabelle wie die der
//! eingebauten Funktionen: Name, Elternschnittstelle, das
//! Schnittstellenobjekt als [`Builtin`], Konstanten, Attribute und
//! Operationen. Der Agent nummeriert die Schnittstellen, sobald er eine
//! braucht. Je Realm entstehen Schnittstellen- und Prototypobjekt beim
//! ersten Zugriff ([`interface_object`], [`interface_prototype_object`]),
//! die der Vorfahren mit. Dabei läuft kein JavaScript, also merkt kein
//! Skript, wann es geschieht (`docs/architektur.md`, Abschnitt 2.5).
//! Welche Schnittstellen ein Realm als globale Eigenschaft sieht, bestimmt
//! der Host ([`define_interface`]).
//!
//! Ein Plattformobjekt ist ein Objekt der Art [`ObjectClass::Platform`] mit
//! gewöhnlichen internen Methoden und vier internen Feldern: der Nummer
//! seiner Schnittstelle und [`SLOTS`] Plätzen für den Host, etwa für die
//! Nummer eines Knotens. Die Plätze sind Werte des Heaps, der Garbage
//! Collector verfolgt sie. Die Markenprüfung ([`implements`],
//! [`this_object`]) vergleicht die Schnittstelle des Objekts und ihre
//! Vorfahren mit der verlangten.
//!
//! Die Bindings einer Schnittstelle sind die Rust-Funktionen ihrer
//! Einträge. Sie prüfen `this` mit [`this_object`], wandeln ihre Argumente
//! mit den Funktionen aus [`idl`] um und werfen Fehler als TypeError oder
//! DOMException ([`throw_dom_exception`]). Ein Konstruktor prüft
//! new.target ([`require_new_target`]) und legt sein Objekt mit
//! [`create_platform_object_for`] an; eine Schnittstelle ohne Konstruktor
//! nimmt [`illegal_constructor`].
//!
//! Eine Schnittstelle mit `iterable<K, V>` nennt eine Funktion für ihre
//! Paare ([`Interface::pair_iterable`]); die Iteratoren dazu stehen in
//! `platform/pair_iterator.rs`. Eine mit `setlike<T>` nennt den Platz ihrer
//! Einträge ([`Interface::setlike`], `platform/setlike.rs`). Bindings, die Puffer annehmen oder liefern
//! oder Promises zurückgeben, finden die Bausteine in
//! `platform/buffer_source.rs`.
//!
//! Was es noch nicht gibt: [LegacyNoInterfaceObject], Operationen mit
//! [LegacyUnforgeable], Overloads (eine Operation wählt selbst nach ihren
//! Argumenten), *async iterable*, maplike, Setter indizierter Eigenschaften und
//! Callback-Schnittstellen. Plattformobjekte mit indizierten und benannten
//! Eigenschaften (*legacy platform objects*) stehen in
//! `object/legacy_platform.rs`, ebenso die internen Methoden des Objekts
//! der benannten Eigenschaften einer Schnittstelle mit [Global]
//! ([`create_named_properties_object`]).

#![forbid(unsafe_code)]

mod buffer_source;
mod dom_exception;
pub mod idl;
mod pair_iterator;
mod setlike;

#[cfg(test)]
mod tests;

pub use crate::builtins::structured_clone::{
    Serialized, structured_deserialize, structured_serialize,
};
pub use buffer_source::{
    array_buffer_bytes, buffer_source_bytes, bytes_fit, create_array_buffer, create_uint8_array,
    is_allow_shared_buffer_source, is_buffer_source, new_promise, promise_from_result,
    promise_rejected_with, promise_resolved_with, resolve_new_promise, uint8_array_length,
    write_uint8_array,
};
pub use dom_exception::{DOM_EXCEPTION, throw_dom_exception};
pub(crate) use dom_exception::{MESSAGE as DOM_EXCEPTION_MESSAGE, NAME as DOM_EXCEPTION_NAME};
pub use setlike::{SetChange, SetChanged, SetConvert, Setlike, create_set_entries};

use crate::agent::{Abrupt, Agent, Completion, ErrorKind};
use crate::builtin::{
    Builtin, BuiltinCall, builtin_function_with_prototype, create_builtin_function,
};
use crate::descriptor::PropertyDescriptor;
use crate::function::get_function_realm;
use crate::heap::{Local, ObjectClass, OutOfMemory, PLATFORM_FIELDS, Scope};
use crate::key::{PropertyKey, WellKnownSymbol};
use crate::object::{
    INLINE, get_own_property, make_prototype_immutable, ordinary_object_create, own_property_keys,
    window_proxy_target,
};
use crate::operations::{define_property_or_throw, get};
use crate::realm::{Intrinsic, PlatformObjects, RealmId};
use crate::value::{Kind, Ref, Value};

/// Wie viele Plätze ein Plattformobjekt für den Host hat.
pub const SLOTS: usize = PLATFORM_FIELDS - 1;

/// Das interne Feld mit der Nummer der Schnittstelle.
const INTERFACE: usize = 0;

/// Wie viele Schnittstellen der Agent höchstens nummeriert. Darunter hält
/// das interne Feld eines Plattformobjekts die Nummer seiner Schnittstelle,
/// eines Objekts der benannten Eigenschaften `-1 - number`
/// ([`named_properties_of`]) und eines Iterators `-1 - MARKER_SPAN -
/// number` (`platform/pair_iterator.rs`).
const MARKER_SPAN: i32 = 1 << 29;

/// Die Paare eines *pair iterator* (`iterable<K, V>`, Abschnitt 3.7.9,
/// *value pairs to iterate over*): das Paar an der Stelle `index` des
/// Objekts als Schlüssel und Wert, schon in JavaScript-Werte umgewandelt,
/// `None` hinter dem letzten. Die Iteratoren fragen bei jedem Schritt neu.
pub type PairGetter = for<'s> fn(
    &mut Agent,
    &'s Scope,
    Local<'_>,
    usize,
) -> Completion<Option<(Local<'s>, Local<'s>)>>;

/// Eine Konstante (WebIDL, Abschnitt 3.7.5). Konstanten der Plattform sind
/// Zahlen; ihr Wert steht als Number da.
pub struct Constant {
    pub name: &'static str,
    pub value: f64,
}

/// Ein Attribut (Abschnitt 3.7.6). Die Einträge heißen wie ihre
/// Funktionen, also `get name` und `set name`. Ohne Setter ist das
/// Attribut nur lesbar.
pub struct Attribute {
    pub name: &'static str,
    pub getter: &'static Builtin,
    pub setter: Option<&'static Builtin>,
    /// [LegacyUnforgeable]: Das Attribut steht an jedem Objekt selbst und
    /// ist nicht konfigurierbar.
    pub unforgeable: bool,
}

impl Attribute {
    /// Ein Attribut ohne Setter.
    pub const fn readonly(name: &'static str, getter: &'static Builtin) -> Attribute {
        Attribute {
            name,
            getter,
            setter: None,
            unforgeable: false,
        }
    }

    /// Ein Attribut mit Getter und Setter.
    pub const fn writable(
        name: &'static str,
        getter: &'static Builtin,
        setter: &'static Builtin,
    ) -> Attribute {
        Attribute {
            name,
            getter,
            setter: Some(setter),
            unforgeable: false,
        }
    }
}

/// Indizierte Eigenschaften einer Schnittstelle (*supports indexed
/// properties*, Abschnitt 3.9) mit Getter und ohne Setter. Unterstützt
/// sind die Indizes 0 bis `length` − 1, wie bei allen Sammlungen der
/// Plattform. Die Funktionen bekommen das Plattformobjekt; sie dürfen kein
/// JavaScript ausführen.
pub struct Indexed {
    /// Wie viele Indizes es gibt.
    pub length: fn(&mut Agent, &Scope, Local<'_>) -> Completion<u32>,
    /// Der Wert am Index; nur für Indizes unter `length`.
    pub getter: for<'s> fn(&mut Agent, &'s Scope, Local<'_>, u32) -> Completion<Local<'s>>,
}

/// Die unterstützten Namen eines Plattformobjekts ([`Named::names`]).
pub type SupportedNames = fn(&mut Agent, &Scope, Local<'_>) -> Completion<Vec<Vec<u16>>>;

/// Der Getter benannter Eigenschaften ([`Named::getter`]).
pub type NamedGetter =
    for<'s> fn(&mut Agent, &'s Scope, Local<'_>, &[u16]) -> Completion<Option<Local<'s>>>;

/// Der Setter benannter Eigenschaften ([`Named::setter`]): Name und Wert,
/// wie JavaScript ihn übergab.
pub type NamedSetter = fn(&mut Agent, &Scope, Local<'_>, &[u16], Local<'_>) -> Completion<()>;

/// Der Deleter benannter Eigenschaften ([`Named::deleter`]).
pub type NamedDeleter = fn(&mut Agent, &Scope, Local<'_>, &[u16]) -> Completion<()>;

/// Benannte Eigenschaften einer Schnittstelle (*supports named
/// properties*) mit Getter, auf Wunsch mit Setter und Deleter. Die
/// Funktionen für Namen und Getter dürfen kein JavaScript ausführen; der
/// Setter wandelt seinen Wert selbst in den Typ der IDL um und darf dabei
/// JavaScript ausführen, ebenso beide beim Ändern des Dokuments.
pub struct Named {
    /// Die unterstützten Namen in ihrer Reihenfolge (*supported property
    /// names*), ohne doppelte.
    pub names: SupportedNames,
    /// Der Wert zu einem Namen, `None`, wenn er nicht unterstützt ist.
    pub getter: NamedGetter,
    /// Der Setter (*named property setter*, ohne Bezeichner: *set the
    /// value of a new named property* und *of an existing named
    /// property*); ohne ihn sind benannte Eigenschaften nicht beschreibbar.
    pub setter: Option<NamedSetter>,
    /// Der Deleter (*named property deleter*, ohne Bezeichner: *delete an
    /// existing named property*).
    pub deleter: Option<NamedDeleter>,
    /// [LegacyUnenumerableNamedProperties]
    pub unenumerable: bool,
    /// [LegacyOverrideBuiltIns]
    pub override_builtins: bool,
}

/// Eine Schnittstelle (*interface*) mit dem, was ihre Objekte in
/// JavaScript tragen.
pub struct Interface {
    /// Der Bezeichner der Schnittstelle, zugleich der Name ihres
    /// Schnittstellenobjekts und ihre *class string*.
    pub name: &'static str,
    /// Die Schnittstelle, von der sie erbt.
    pub parent: Option<&'static Interface>,
    /// Das Schnittstellenobjekt: ein Eintrag mit demselben Namen und
    /// [[Construct]]. `length` ist die kürzeste Liste von Argumenten des
    /// Konstruktors, 0 ohne Konstruktor.
    pub object: &'static Builtin,
    pub constants: &'static [Constant],
    /// Die regulären Attribute.
    pub attributes: &'static [Attribute],
    /// Die regulären Attribute aus Mixins (`includes`), je Mixin eine
    /// Liste; sie kommen nach den eigenen. So teilen sich Schnittstellen
    /// wie `Window`, `Document` und `HTMLElement` die Tabellen eines Mixins
    /// wie GlobalEventHandlers.
    pub mixin_attributes: &'static [&'static [Attribute]],
    /// Die regulären Operationen.
    pub operations: &'static [Builtin],
    pub static_attributes: &'static [Attribute],
    pub static_operations: &'static [Builtin],
    /// [Global]: Die regulären Attribute und Operationen stehen am
    /// globalen Objekt selbst ([`create_global_object`]), nicht am
    /// Prototyp.
    pub global: bool,
    /// Ob die Objekte Ausnahmen sind wie die von DOMException: Sie haben
    /// [[ErrorData]] (für `Error.isError`), und ohne Elternschnittstelle
    /// ist %Error.prototype% der Prototyp des Prototyps.
    pub exception: bool,
    /// Indizierte Eigenschaften; ihre Objekte sind dann *legacy platform
    /// objects* (Abschnitt 3.9).
    pub indexed: Option<&'static Indexed>,
    /// Benannte Eigenschaften, ebenso.
    pub named: Option<&'static Named>,
    /// Ein *value iterator* (Abschnitt 3.7.9, `iterable<V>` mit
    /// indizierten Eigenschaften): `entries`, `keys`, `values`, `forEach`
    /// und @@iterator sind die Funktionen von %Array.prototype%.
    pub value_iterable: bool,
    /// Ein *pair iterator* (`iterable<K, V>`): die Paare, über die
    /// `entries`, `keys`, `values`, `forEach` und @@iterator laufen.
    pub pair_iterable: Option<PairGetter>,
    /// Eine *setlike declaration* (`setlike<T>`, Abschnitt 3.7.12) mit dem
    /// Platz ihrer Einträge (`platform/setlike.rs`).
    pub setlike: Option<&'static Setlike>,
    /// Die Namen der Mitglieder mit [Unscopable], auch aus Mixins; sie
    /// stehen im Objekt @@unscopables des Prototyps (Abschnitt 3.7.3).
    pub unscopables: &'static [&'static str],
}

impl Interface {
    /// Eine Schnittstelle ohne Eltern und ohne Mitglieder; die übrigen
    /// Felder setzt eine Tabelle mit `..Interface::new(name, object)`.
    pub const fn new(name: &'static str, object: &'static Builtin) -> Interface {
        Interface {
            name,
            parent: None,
            object,
            constants: &[],
            attributes: &[],
            mixin_attributes: &[],
            operations: &[],
            static_attributes: &[],
            static_operations: &[],
            global: false,
            exception: false,
            indexed: None,
            named: None,
            value_iterable: false,
            pair_iterable: None,
            setlike: None,
            unscopables: &[],
        }
    }

    /// Die indizierten Eigenschaften, auch geerbte.
    pub(crate) fn indexed(&'static self) -> Option<&'static Indexed> {
        let mut current = Some(self);
        while let Some(interface) = current {
            if interface.indexed.is_some() {
                return interface.indexed;
            }
            current = interface.parent;
        }
        None
    }

    /// Die benannten Eigenschaften, auch geerbte.
    pub(crate) fn named(&'static self) -> Option<&'static Named> {
        let mut current = Some(self);
        while let Some(interface) = current {
            if interface.named.is_some() {
                return interface.named;
            }
            current = interface.parent;
        }
        None
    }

    /// Ob `name` ein Attribut mit [LegacyUnforgeable] der Schnittstelle oder
    /// ihrer Vorfahren nennt (*unforgeable property name*).
    pub(crate) fn has_unforgeable(&'static self, name: &[u16]) -> bool {
        let mut current = Some(self);
        while let Some(interface) = current {
            let found = interface.all_attributes().any(|attribute| {
                attribute.unforgeable && attribute.name.encode_utf16().eq(name.iter().copied())
            });
            if found {
                return true;
            }
            current = interface.parent;
        }
        false
    }

    /// Die regulären Attribute, erst die eigenen, dann die aus Mixins.
    pub fn all_attributes(&'static self) -> impl Iterator<Item = &'static Attribute> {
        self.attributes
            .iter()
            .chain(self.mixin_attributes.iter().flat_map(|mixin| mixin.iter()))
    }

    /// Ob diese Schnittstelle `other` ist oder von ihr erbt.
    pub fn inherits(&'static self, other: &'static Interface) -> bool {
        let mut current = Some(self);
        while let Some(interface) = current {
            if std::ptr::eq(interface, other) {
                return true;
            }
            current = interface.parent;
        }
        false
    }

    /// Ob die Objekte [[ErrorData]] haben.
    fn has_error_data(&'static self) -> bool {
        let mut current = Some(self);
        while let Some(interface) = current {
            if interface.exception {
                return true;
            }
            current = interface.parent;
        }
        false
    }
}

impl Agent {
    /// Die Nummer der Schnittstelle, beim ersten Mal neu vergeben.
    fn interface_number(&mut self, interface: &'static Interface) -> Result<i32, OutOfMemory> {
        let address = std::ptr::from_ref(interface).addr();
        if let Some(&number) = self.interface_numbers.get(&address) {
            return Ok(number);
        }
        let number = i32::try_from(self.interfaces.len()).map_err(|_| OutOfMemory)?;
        if number >= MARKER_SPAN {
            return Err(OutOfMemory);
        }
        self.interfaces.push(interface);
        self.interface_numbers.insert(address, number);
        Ok(number)
    }

    /// Die Objekte der Schnittstelle mit der Nummer `number` im Realm.
    fn platform_objects(&self, realm: RealmId, number: i32) -> Option<&PlatformObjects> {
        self.realms.get(realm.index())?.platform.get(&number)
    }
}

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// Die Schnittstelle des Plattformobjekts `object`, `None` für andere
/// Zellen.
pub(crate) fn interface_of(agent: &Agent, object: Ref<'_>) -> Option<&'static Interface> {
    let heap = agent.heap();
    if heap.object_class(object) != Some(ObjectClass::Platform) {
        return None;
    }
    let number = heap.platform_field(object, INTERFACE)?.as_int32()?;
    agent.interfaces.get(usize::try_from(number).ok()?).copied()
}

/// Bei einem `WindowProxy` das `Window` dahinter, sonst `value`: WebIDL
/// behandelt einen `WindowProxy` überall wie sein `Window`, etwa als
/// `this` einer Operation.
fn unwrap_window_proxy<'h>(heap: &'h crate::heap::Heap, value: Value<'h>) -> Value<'h> {
    window_proxy_target(heap, value).unwrap_or(value)
}

/// Ein neuer `WindowProxy` (HTML, Abschnitt 7.2.3) für das globale Objekt
/// `window`, für den Hook
/// [`Host::create_global_this_value`](crate::host::Host::create_global_this_value):
/// ein exotisches Objekt, das an `window` weiterreicht. Array-Indizes
/// nennen die Fenster, die der Host dafür gibt
/// ([`Host::window_proxy_child`](crate::host::Host::window_proxy_child)).
/// Andere Ursprünge kennt er noch nicht.
pub fn create_window_proxy<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    window: Local<'_>,
) -> Completion<Local<'s>> {
    crate::object::create_window_proxy(agent, scope, window)
}

/// Gibt dem `WindowProxy` `proxy` das `Window` `window`, wenn sein
/// Browsing-Kontext ein neues bekommt; `false`, wenn `proxy` kein
/// `WindowProxy` oder `window` kein Objekt ist. Alles, was den
/// `WindowProxy` hält, sieht danach das neue `Window`.
pub fn set_window_proxy_window(agent: &Agent, proxy: Local<'_>, window: Local<'_>) -> bool {
    let heap = agent.heap();
    crate::object::set_window_proxy_target(heap, heap.get(proxy), heap.get(window))
}

/// Der aktuelle Realm (*current realm*), `None`, solange nichts läuft;
/// für Hooks wie HostPromiseRejectionTracker, deren Host das *current
/// settings object* braucht.
pub fn current_realm(agent: &Agent) -> Option<crate::realm::RealmId> {
    agent.current_realm()
}

/// Der Realm des äußersten Rahmens, der gerade läuft: des Skripts, des
/// Moduls oder des Callbacks, mit dem der Host JavaScript betrat. Er nähert
/// den *entry realm* von HTML, etwa für die URL nach `document.open()`;
/// anders als dort ändert ihn ein Callback nicht, den eine Plattformmethode
/// mitten in einem Skript aufruft. `None`, solange kein JavaScript läuft.
pub fn entry_realm(agent: &Agent) -> Option<crate::realm::RealmId> {
    agent.entry_realm()
}

/// Das `Window` hinter dem `WindowProxy` `value`, `None` für andere Werte.
pub fn window_proxy_window<'s>(
    agent: &Agent,
    scope: &'s Scope,
    value: Local<'_>,
) -> Option<Local<'s>> {
    let heap = agent.heap();
    window_proxy_target(heap, heap.get(value)).map(|window| heap.local(scope, window))
}

/// Die Schnittstelle von `value`, wenn es ein Plattformobjekt ist; für
/// einen `WindowProxy` die seines `Window`.
pub fn platform_interface(agent: &Agent, value: Local<'_>) -> Option<&'static Interface> {
    let heap = agent.heap();
    match unwrap_window_proxy(heap, heap.get(value)).kind() {
        Kind::Object(object) => interface_of(agent, object),
        _ => None,
    }
}

/// Ob `value` ein Plattformobjekt ist, das `interface` implementiert.
pub fn implements(agent: &Agent, value: Local<'_>, interface: &'static Interface) -> bool {
    platform_interface(agent, value).is_some_and(|own| own.inherits(interface))
}

/// Ob das Objekt [[ErrorData]] hat, weil es ein Plattformobjekt einer
/// Ausnahme ist ([`Interface::exception`]).
pub(crate) fn has_error_data(agent: &Agent, object: Ref<'_>) -> bool {
    interface_of(agent, object).is_some_and(Interface::has_error_data)
}

/// Der Platz `index` (kleiner als [`SLOTS`]) des Plattformobjekts
/// `object`, bei einem `WindowProxy` seines `Window`; *undefined* für
/// andere Werte.
pub fn slot<'s>(agent: &Agent, scope: &'s Scope, object: Local<'_>, index: usize) -> Local<'s> {
    let heap = agent.heap();
    let value = match unwrap_window_proxy(heap, heap.get(object)).kind() {
        Kind::Object(cell) if index < SLOTS => heap
            .platform_field(cell, index + 1)
            .unwrap_or(Value::UNDEFINED),
        _ => Value::UNDEFINED,
    };
    heap.local(scope, value)
}

/// Schreibt den Platz `index` des Plattformobjekts `object`, bei einem
/// `WindowProxy` seines `Window`. `false`, wenn es keins ist oder den Platz
/// nicht gibt.
pub fn set_slot(agent: &Agent, object: Local<'_>, index: usize, value: Local<'_>) -> bool {
    let heap = agent.heap();
    match unwrap_window_proxy(heap, heap.get(object)).kind() {
        Kind::Object(cell) if index < SLOTS => {
            heap.set_platform_field(cell, index + 1, heap.get(value))
        }
        _ => false,
    }
}

/// Das Schnittstellenobjekt von `interface` im Realm `realm` (Abschnitt
/// 3.7.1, *create an interface object*). Beim ersten Mal entsteht es mit
/// seinem Prototyp und denen der Vorfahren.
pub fn interface_object<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    realm: RealmId,
    interface: &'static Interface,
) -> Completion<Local<'s>> {
    let number = ensure_objects(agent, scope, realm, interface)?;
    let value = agent
        .platform_objects(realm, number)
        .map_or(Value::UNDEFINED, |objects| {
            agent.heap().get_persistent(&objects.interface)
        });
    Ok(agent.heap().local(scope, value))
}

/// Das Prototypobjekt von `interface` im Realm `realm` (Abschnitt 3.7.3,
/// *create an interface prototype object*), wie [`interface_object`].
pub fn interface_prototype_object<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    realm: RealmId,
    interface: &'static Interface,
) -> Completion<Local<'s>> {
    let number = ensure_objects(agent, scope, realm, interface)?;
    let value = agent
        .platform_objects(realm, number)
        .map_or(Value::UNDEFINED, |objects| {
            agent.heap().get_persistent(&objects.prototype)
        });
    Ok(agent.heap().local(scope, value))
}

/// Macht `interface` im Realm sichtbar: das Schnittstellenobjekt als
/// Eigenschaft des globalen Objekts, beschreibbar und konfigurierbar,
/// nicht aufzählbar (Abschnitt 3.7, *define the global property
/// references*). Für den Hook
/// [`Host::define_global_properties`](crate::host::Host::define_global_properties).
pub fn define_interface(
    agent: &mut Agent,
    scope: &Scope,
    realm: RealmId,
    interface: &'static Interface,
) -> Completion<()> {
    let object = interface_object(agent, scope, realm, interface)?;
    let global = agent.global_object(scope, realm);
    let key = agent.key_from_units(scope, &units(interface.name))?;
    let descriptor = PropertyDescriptor::data(object, true, false, true);
    define_property_or_throw(agent, scope, global, key, &descriptor)
}

/// Macht das Schnittstellenobjekt von `interface` zusätzlich unter dem
/// Namen `alias` sichtbar, beschreibbar und konfigurierbar, nicht
/// aufzählbar, wie das erweiterte Attribut [LegacyWindowAlias] es verlangt;
/// HTML gibt so `HTMLDocument` das Objekt von `Document`.
pub fn define_legacy_window_alias(
    agent: &mut Agent,
    scope: &Scope,
    realm: RealmId,
    alias: &'static str,
    interface: &'static Interface,
) -> Completion<()> {
    let object = interface_object(agent, scope, realm, interface)?;
    let global = agent.global_object(scope, realm);
    let key = agent.key_from_units(scope, &units(alias))?;
    let descriptor = PropertyDescriptor::data(object, true, false, true);
    define_property_or_throw(agent, scope, global, key, &descriptor)
}

/// Macht eine *legacy factory function* (Abschnitt 3.7.2,
/// [LegacyFactoryFunction]) im Realm sichtbar: die Funktion `factory` mit
/// [[Construct]] als Eigenschaft des globalen Objekts unter ihrem Namen,
/// beschreibbar und konfigurierbar, nicht aufzählbar. Ihr `prototype` ist
/// das Prototypobjekt von `interface`, unveränderlich. Ein Aufruf ohne
/// `new` wirft wie bei einem Schnittstellenobjekt einen TypeError
/// ([`require_new_target`] im Verhalten von `factory`).
pub fn define_legacy_factory_function(
    agent: &mut Agent,
    scope: &Scope,
    realm: RealmId,
    factory: &'static Builtin,
    interface: &'static Interface,
) -> Completion<()> {
    debug_assert!(factory.constructor);
    let function_prototype = agent.intrinsic(scope, realm, Intrinsic::FunctionPrototype);
    let function =
        builtin_function_with_prototype(agent, scope, realm, factory, function_prototype)?;
    let prototype = interface_prototype_object(agent, scope, realm, interface)?;
    let key = agent.key_from_units(scope, &units("prototype"))?;
    let descriptor = PropertyDescriptor::data(prototype, false, false, false);
    define_property_or_throw(agent, scope, function, key, &descriptor)?;
    let global = agent.global_object(scope, realm);
    let key = agent.key_from_units(scope, &units(factory.name))?;
    let descriptor = PropertyDescriptor::data(function, true, false, true);
    define_property_or_throw(agent, scope, global, key, &descriptor)
}

/// Legt die Objekte von `interface` im Realm an, wenn es sie noch nicht
/// gibt, und gibt die Nummer der Schnittstelle zurück.
fn ensure_objects(
    agent: &mut Agent,
    scope: &Scope,
    realm: RealmId,
    interface: &'static Interface,
) -> Completion<i32> {
    let number = agent.interface_number(interface)?;
    if agent.realms.get(realm.index()).is_none() {
        return Err(agent.throw_error(ErrorKind::TypeError));
    }
    if agent.platform_objects(realm, number).is_none() {
        create_objects(agent, scope, realm, interface, number)?;
    }
    Ok(number)
}

/// *create an interface object* (Abschnitt 3.7.1) mit *create an
/// interface prototype object* (Abschnitt 3.7.3).
fn create_objects(
    agent: &mut Agent,
    scope: &Scope,
    realm: RealmId,
    interface: &'static Interface,
    number: i32,
) -> Completion<()> {
    debug_assert!(interface.object.constructor && interface.object.name == interface.name);
    let (constructor_prototype, prototype_parent) = match interface.parent {
        Some(parent) => (
            interface_object(agent, scope, realm, parent)?,
            interface_prototype_object(agent, scope, realm, parent)?,
        ),
        None => {
            let parent = if interface.exception {
                Intrinsic::ErrorPrototype
            } else {
                Intrinsic::ObjectPrototype
            };
            (
                agent.intrinsic(scope, realm, Intrinsic::FunctionPrototype),
                agent.intrinsic(scope, realm, parent),
            )
        }
    };
    // Die Schritte 4 bis 11: das Funktionsobjekt mit `length` und `name`.
    let function = builtin_function_with_prototype(
        agent,
        scope,
        realm,
        interface.object,
        constructor_prototype,
    )?;
    // Schritte 5 bis 8: [[Unforgeables]].
    let unforgeables = if !interface.global && interface.all_attributes().any(|a| a.unforgeable) {
        let object = ordinary_object_create(agent, scope, None)?;
        for attribute in interface.all_attributes().filter(|a| a.unforgeable) {
            define_attribute(agent, scope, realm, object, attribute)?;
        }
        Some(object)
    } else {
        None
    };
    // Schritt 12, *create an interface prototype object*: Eine
    // Schnittstelle mit [Global] und benannten Eigenschaften hat dazwischen
    // ihr Objekt der benannten Eigenschaften.
    let prototype_parent = if interface.global && interface.named().is_some() {
        create_named_properties_object(agent, scope, realm, interface, number, prototype_parent)?
    } else {
        prototype_parent
    };
    let prototype = ordinary_object_create(agent, scope, Some(prototype_parent))?;
    if !interface.unscopables.is_empty() {
        let unscopables = ordinary_object_create(agent, scope, None)?;
        let truth = agent.heap().local(scope, Value::boolean(true));
        for name in interface.unscopables {
            let key = agent.key_from_units(scope, &units(name))?;
            let descriptor = PropertyDescriptor::data(truth, true, true, true);
            define_property_or_throw(agent, scope, unscopables, key, &descriptor)?;
        }
        let key = PropertyKey::Symbol(agent.well_known_symbol(scope, WellKnownSymbol::Unscopables));
        let descriptor = PropertyDescriptor::data(unscopables, false, false, true);
        define_property_or_throw(agent, scope, prototype, key, &descriptor)?;
    }
    if !interface.global {
        for attribute in interface.all_attributes().filter(|a| !a.unforgeable) {
            define_attribute(agent, scope, realm, prototype, attribute)?;
        }
        define_operations(agent, scope, realm, prototype, interface.operations)?;
        if interface.value_iterable {
            define_iteration_methods(agent, scope, realm, prototype)?;
        } else if interface.pair_iterable.is_some() {
            pair_iterator::define_iteration_methods(agent, scope, realm, prototype, number)?;
        } else if interface.setlike.is_some() {
            setlike::define_setlike_members(agent, scope, realm, prototype, interface, number)?;
        } else if interface.indexed.is_some()
            && interface
                .all_attributes()
                .any(|attribute| attribute.name == "length")
        {
            // Mit indiziertem Getter und `length` ist die Schnittstelle
            // wie ein Array und bekommt nur @@iterator (Abschnitt 3.7.10.1).
            define_array_iterator(agent, scope, realm, prototype)?;
        }
    }
    define_constants(agent, scope, prototype, interface.constants)?;
    let key = agent.key_from_units(scope, &units("constructor"))?;
    let descriptor = PropertyDescriptor::data(function, true, false, true);
    define_property_or_throw(agent, scope, prototype, key, &descriptor)?;
    let tag = agent
        .heap_mut()
        .alloc_string(scope, &units(interface.name))?;
    let key = PropertyKey::Symbol(agent.well_known_symbol(scope, WellKnownSymbol::ToStringTag));
    let descriptor = PropertyDescriptor::data(tag, false, false, true);
    define_property_or_throw(agent, scope, prototype, key, &descriptor)?;
    // Schritte 13 bis 16.
    let key = agent.key_from_units(scope, &units("prototype"))?;
    let descriptor = PropertyDescriptor::data(prototype, false, false, false);
    define_property_or_throw(agent, scope, function, key, &descriptor)?;
    define_constants(agent, scope, function, interface.constants)?;
    for attribute in interface.static_attributes {
        define_attribute(agent, scope, realm, function, attribute)?;
    }
    define_operations(agent, scope, realm, function, interface.static_operations)?;
    let iterator_prototype = match interface.pair_iterable {
        Some(_) if !interface.global => Some(pair_iterator::create_iterator_prototype(
            agent, scope, realm, interface, number,
        )?),
        _ => None,
    };
    let heap = agent.heap_mut();
    let objects = PlatformObjects {
        interface: heap.persist(function),
        prototype: heap.persist(prototype),
        unforgeables: unforgeables.map(|object| heap.persist(object)),
        iterator_prototype: iterator_prototype.map(|object| heap.persist(object)),
    };
    let old = agent
        .realms
        .get_mut(realm.index())
        .and_then(|entry| entry.platform.insert(number, objects));
    if let Some(old) = old {
        let heap = agent.heap_mut();
        heap.release(old.interface);
        heap.release(old.prototype);
        if let Some(unforgeables) = old.unforgeables {
            heap.release(unforgeables);
        }
        if let Some(iterator_prototype) = old.iterator_prototype {
            heap.release(iterator_prototype);
        }
    }
    Ok(())
}

/// *create a named properties object* (Abschnitt 3.7.4) für `interface`
/// mit [Global] und benannten Eigenschaften im Realm `realm`: ein
/// Plattformobjekt mit `proto` als unveränderlichem Prototyp, das keine
/// Schnittstelle implementiert. Sein internes Feld hält statt der Nummer
/// der Schnittstelle `-1 - number`, sein erster Platz die Nummer des Realms
/// ([`named_properties_of`]); seine internen Methoden stehen in
/// `object/legacy_platform.rs`. Die *class string* ist der Name der
/// Schnittstelle mit `Properties`, für `Window` also `WindowProperties`.
fn create_named_properties_object<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    realm: RealmId,
    interface: &'static Interface,
    number: i32,
    proto: Local<'_>,
) -> Completion<Local<'s>> {
    let marker = (-1i32).checked_sub(number).ok_or(OutOfMemory)?;
    let realm_number = i32::try_from(realm.index()).map_err(|_| OutOfMemory)?;
    let shape = agent.empty_shape(scope);
    let object =
        agent
            .heap_mut()
            .alloc_object(scope, ObjectClass::Platform, INLINE, shape, Some(proto))?;
    // Die *class string* (Abschnitt 3.7.4) als @@toStringTag (Abschnitt
    // 3.7), solange das Objekt noch gewöhnliche interne Methoden hat; sein
    // eigenes [[DefineOwnProperty]] nimmt später nichts mehr an.
    let mut class_string = units(interface.name);
    class_string.extend(units("Properties"));
    let tag = agent.heap_mut().alloc_string(scope, &class_string)?;
    let key = PropertyKey::Symbol(agent.well_known_symbol(scope, WellKnownSymbol::ToStringTag));
    let descriptor = PropertyDescriptor::data(tag, false, false, true);
    define_property_or_throw(agent, scope, object, key, &descriptor)?;
    let heap = agent.heap();
    if let Kind::Object(cell) = heap.get(object).kind() {
        heap.set_platform_field(cell, INTERFACE, Value::int32(marker));
        heap.set_platform_field(cell, INTERFACE + 1, Value::int32(realm_number));
        heap.mark_legacy_platform(cell);
    }
    // [[SetPrototypeOf]] (Abschnitt 3.7.4.4); einen Realm, dessen Kette
    // veränderlich ist, gibt es nicht.
    make_prototype_immutable(agent, object);
    Ok(object)
}

/// Die Schnittstelle und der Realm des Objekts der benannten
/// Eigenschaften `object` ([`create_named_properties_object`]), `None` für
/// jede andere Zelle.
pub(crate) fn named_properties_of(
    agent: &Agent,
    object: Ref<'_>,
) -> Option<(&'static Interface, RealmId)> {
    let heap = agent.heap();
    if heap.object_class(object) != Some(ObjectClass::Platform) {
        return None;
    }
    let marker = heap.platform_field(object, INTERFACE)?.as_int32()?;
    if marker >= 0 {
        return None;
    }
    let number = (-1i32).checked_sub(marker)?;
    if number >= MARKER_SPAN {
        return None;
    }
    let interface = agent
        .interfaces
        .get(usize::try_from(number).ok()?)
        .copied()?;
    let realm = heap.platform_field(object, INTERFACE + 1)?.as_int32()?;
    Some((interface, RealmId::from_index(usize::try_from(realm).ok()?)))
}

/// *define the constants* (Abschnitt 3.7.5): nicht beschreibbar, nicht
/// konfigurierbar, aufzählbar.
fn define_constants(
    agent: &mut Agent,
    scope: &Scope,
    target: Local<'_>,
    constants: &'static [Constant],
) -> Completion<()> {
    for constant in constants {
        let value = agent.heap().local(scope, Value::number(constant.value));
        let key = agent.key_from_units(scope, &units(constant.name))?;
        let descriptor = PropertyDescriptor::data(value, false, true, false);
        define_property_or_throw(agent, scope, target, key, &descriptor)?;
    }
    Ok(())
}

/// Ein Attribut als Accessor (Abschnitt 3.7.6): aufzählbar und, außer mit
/// [LegacyUnforgeable], konfigurierbar.
fn define_attribute(
    agent: &mut Agent,
    scope: &Scope,
    realm: RealmId,
    target: Local<'_>,
    attribute: &'static Attribute,
) -> Completion<()> {
    let getter = create_builtin_function(agent, scope, realm, attribute.getter)?;
    let setter = match attribute.setter {
        Some(setter) => create_builtin_function(agent, scope, realm, setter)?,
        None => agent.heap().local(scope, Value::UNDEFINED),
    };
    let key = agent.key_from_units(scope, &units(attribute.name))?;
    let descriptor = PropertyDescriptor::accessor(getter, setter, true, !attribute.unforgeable);
    define_property_or_throw(agent, scope, target, key, &descriptor)
}

/// Operationen (Abschnitt 3.7.7): beschreibbar, aufzählbar und
/// konfigurierbar.
fn define_operations(
    agent: &mut Agent,
    scope: &Scope,
    realm: RealmId,
    target: Local<'_>,
    operations: &'static [Builtin],
) -> Completion<()> {
    for operation in operations {
        let function = create_builtin_function(agent, scope, realm, operation)?;
        let key = agent.key_from_units(scope, &units(operation.name))?;
        let descriptor = PropertyDescriptor::data(function, true, true, true);
        define_property_or_throw(agent, scope, target, key, &descriptor)?;
    }
    Ok(())
}

/// @@iterator als %Array.prototype.values%, beschreibbar, nicht aufzählbar
/// und konfigurierbar (Abschnitt 3.7.10.1).
fn define_array_iterator(
    agent: &mut Agent,
    scope: &Scope,
    realm: RealmId,
    target: Local<'_>,
) -> Completion<()> {
    let values = agent.intrinsic(scope, realm, Intrinsic::ArrayPrototypeValues);
    let key = PropertyKey::Symbol(agent.well_known_symbol(scope, WellKnownSymbol::Iterator));
    let descriptor = PropertyDescriptor::data(values, true, false, true);
    define_property_or_throw(agent, scope, target, key, &descriptor)
}

/// *define the iteration methods* (Abschnitt 3.7.9) für einen *value
/// iterator*: @@iterator ist %Array.prototype.values%, nicht aufzählbar;
/// `entries`, `keys`, `values` und `forEach` sind die Funktionen von
/// %Array.prototype%, beschreibbar, aufzählbar und konfigurierbar.
fn define_iteration_methods(
    agent: &mut Agent,
    scope: &Scope,
    realm: RealmId,
    target: Local<'_>,
) -> Completion<()> {
    define_array_iterator(agent, scope, realm, target)?;
    for (name, intrinsic) in [
        ("entries", Intrinsic::ArrayPrototypeEntries),
        ("keys", Intrinsic::ArrayPrototypeKeys),
        ("values", Intrinsic::ArrayPrototypeValues),
        ("forEach", Intrinsic::ArrayPrototypeForEach),
    ] {
        let function = agent.intrinsic(scope, realm, intrinsic);
        let key = agent.key_from_units(scope, &units(name))?;
        let descriptor = PropertyDescriptor::data(function, true, true, true);
        define_property_or_throw(agent, scope, target, key, &descriptor)?;
    }
    Ok(())
}

/// Ein neues Plattformobjekt von `interface` mit dem Prototyp `prototype`
/// und den Plätzen `slots` (die übrigen *undefined*), dazu die Attribute
/// mit [LegacyUnforgeable] der Schnittstelle und ihrer Vorfahren aus
/// [[Unforgeables]] im Realm `realm`.
fn new_platform_object<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    realm: RealmId,
    interface: &'static Interface,
    prototype: Local<'_>,
    slots: &[Local<'_>],
) -> Completion<Local<'s>> {
    if slots.len() > SLOTS {
        return Err(agent.throw_error(ErrorKind::TypeError));
    }
    let number = agent.interface_number(interface)?;
    let shape = agent.empty_shape(scope);
    let object = agent.heap_mut().alloc_object(
        scope,
        ObjectClass::Platform,
        INLINE,
        shape,
        Some(prototype),
    )?;
    let heap = agent.heap();
    if let Kind::Object(cell) = heap.get(object).kind() {
        heap.set_platform_field(cell, INTERFACE, Value::int32(number));
        for (index, &value) in slots.iter().enumerate() {
            heap.set_platform_field(cell, index + 1, heap.get(value));
        }
        // Das globale Objekt hat gewöhnliche interne Methoden; seine
        // benannten Eigenschaften stehen am Objekt der benannten
        // Eigenschaften in seiner Prototypkette (Abschnitt 3.7.4).
        if !interface.global && (interface.indexed().is_some() || interface.named().is_some()) {
            heap.mark_legacy_platform(cell);
        }
    }
    copy_unforgeables(agent, scope, realm, interface, object)?;
    Ok(object)
}

/// Schritt 7 von *internally create a new object implementing the
/// interface* (Abschnitt 3.8): die Eigenschaften aus [[Unforgeables]] der
/// Schnittstelle und ihrer Vorfahren.
fn copy_unforgeables(
    agent: &mut Agent,
    scope: &Scope,
    realm: RealmId,
    interface: &'static Interface,
    object: Local<'_>,
) -> Completion<()> {
    let mut current = Some(interface);
    while let Some(entry) = current {
        current = entry.parent;
        if entry.global || !entry.all_attributes().any(|a| a.unforgeable) {
            continue;
        }
        let number = ensure_objects(agent, scope, realm, entry)?;
        let source = agent
            .platform_objects(realm, number)
            .and_then(|objects| objects.unforgeables.as_ref())
            .map(|handle| agent.heap().get_persistent(handle));
        let Some(source) = source else {
            continue;
        };
        let source = agent.heap().local(scope, source);
        for key in own_property_keys(agent, scope, source)? {
            if let Some(descriptor) = get_own_property(agent, scope, source, key)? {
                define_property_or_throw(agent, scope, object, key, &descriptor)?;
            }
        }
    }
    Ok(())
}

/// Ein neues Plattformobjekt von `interface` mit dem Prototyp aus dem Realm
/// `realm` (*internally create a new object implementing the interface*
/// ohne new.target, Abschnitt 3.8). Für Objekte, die der Host anlegt, etwa
/// den Wrapper eines Knotens.
pub fn create_platform_object<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    realm: RealmId,
    interface: &'static Interface,
    slots: &[Local<'_>],
) -> Completion<Local<'s>> {
    let prototype = interface_prototype_object(agent, scope, realm, interface)?;
    new_platform_object(agent, scope, realm, interface, prototype, slots)
}

/// Ein neues Plattformobjekt für den Konstruktor, den `call` aufruft
/// (*internally create a new object implementing the interface* mit
/// new.target, Abschnitt 3.8): Der Prototyp ist `prototype` von
/// new.target, sonst der von `interface` im Realm von new.target. Ohne
/// new.target wirft es einen TypeError.
pub fn create_platform_object_for<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    interface: &'static Interface,
    slots: &[Local<'_>],
) -> Completion<Local<'s>> {
    let prototype = new_target_prototype(agent, scope, call, interface)?;
    new_platform_object(agent, scope, call.realm, interface, prototype, slots)
}

/// Der Prototyp für ein neues Objekt von `interface` aus new.target
/// (Abschnitt 3.8, *internally create a new object implementing the
/// interface*, Schritte 3 bis 5): `prototype` von new.target, wenn das ein
/// Objekt ist, sonst der Prototyp von `interface` im Realm von new.target
/// (GetFunctionRealm). HTML braucht das auch für ein Element, das es schon
/// gibt (*HTML element constructors*, beim Upgrade). Ohne new.target und
/// für einen widerrufenen Proxy wirft es einen TypeError.
pub fn new_target_prototype<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    interface: &'static Interface,
) -> Completion<Local<'s>> {
    let new_target = require_new_target(agent, call)?;
    let key = agent.key_from_units(scope, &units("prototype"))?;
    let found = get(agent, scope, new_target, key)?;
    if matches!(agent.heap().get(found).kind(), Kind::Object(_)) {
        return Ok(found);
    }
    let heap = agent.heap();
    let Some(target_realm) = get_function_realm(heap, heap.get(new_target), call.realm) else {
        return Err(agent.throw_error(ErrorKind::TypeError));
    };
    interface_prototype_object(agent, scope, target_realm, interface)
}

/// new.target eines Konstruktors; ein Aufruf ohne `new` wirft einen
/// TypeError (Abschnitt 3.7.1, Schritt 1.1).
pub fn require_new_target<'l>(
    agent: &mut Agent,
    call: &BuiltinCall<'_, 'l>,
) -> Completion<Local<'l>> {
    call.new_target
        .ok_or_else(|| agent.throw_error(ErrorKind::TypeError))
}

/// *create a frozen array* (WebIDL, Abschnitt 3.2.37): ein Array aus
/// `elements` im Realm `realm`, eingefroren, für ein Attribut vom Typ
/// `FrozenArray<T>`.
pub fn create_frozen_array<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    realm: RealmId,
    elements: &[Local<'_>],
) -> Completion<Local<'s>> {
    let array = crate::operations::create_array_from_list(agent, scope, realm, elements)?;
    crate::operations::set_integrity_level(
        agent,
        scope,
        array,
        crate::operations::IntegrityLevel::Frozen,
    )?;
    Ok(array)
}

/// Das Verhalten des Schnittstellenobjekts einer Schnittstelle ohne
/// Konstruktor: Aufruf und `new` werfen einen TypeError (Abschnitt 3.7.1,
/// Schritte 1.1 und 1.2).
pub fn illegal_constructor<'s>(
    agent: &mut Agent,
    _scope: &'s Scope,
    _call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    Err(agent.throw_error(ErrorKind::TypeError))
}

/// `this` eines Attributs oder einer regulären Operation als
/// Plattformobjekt von `interface` (Abschnitte 3.7.6 und 3.7.7): Für
/// *undefined* und *null* gilt das globale Objekt des aktuellen Realms,
/// für einen `WindowProxy` sein `Window`. Implementiert der Wert die
/// Schnittstelle nicht, wirft es einen TypeError.
pub fn this_object<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    interface: &'static Interface,
) -> Completion<Local<'s>> {
    let value = agent.heap().get(call.this);
    let this = if value.is_undefined() || value.is_null() {
        agent.global_object(scope, call.realm)
    } else {
        let heap = agent.heap();
        heap.local(scope, unwrap_window_proxy(heap, value))
    };
    if implements(agent, this, interface) {
        Ok(this)
    } else {
        Err(agent.throw_error(ErrorKind::TypeError))
    }
}

/// Das globale Objekt eines Realms als Plattformobjekt der Schnittstelle
/// `interface` mit [Global], für den Hook
/// [`Host::create_global_object`](crate::host::Host::create_global_object).
/// Ihre regulären Attribute und Operationen stehen am Objekt selbst
/// (Abschnitt 3.7.7 und 3.8). Das Objekt und die Prototypen von
/// `interface` und ihren Vorfahren haben einen unveränderlichen Prototyp
/// (Abschnitte 3.7.3 und 3.8.1).
pub fn create_global_object<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    realm: RealmId,
    interface: &'static Interface,
    slots: &[Local<'_>],
) -> Completion<Local<'s>> {
    if !interface.global {
        return Err(agent.throw_error(ErrorKind::TypeError));
    }
    let object = create_platform_object(agent, scope, realm, interface, slots)?;
    make_prototype_immutable(agent, object);
    for attribute in interface.all_attributes() {
        define_attribute(agent, scope, realm, object, attribute)?;
    }
    define_operations(agent, scope, realm, object, interface.operations)?;
    let mut current = Some(interface);
    while let Some(entry) = current {
        let prototype = interface_prototype_object(agent, scope, realm, entry)?;
        make_prototype_immutable(agent, prototype);
        current = entry.parent;
    }
    Ok(object)
}

/// Wirft einen TypeError, zum Beispiel für ein Argument, das sich nicht
/// umwandeln lässt.
pub fn throw_type_error(agent: &mut Agent) -> Abrupt {
    agent.throw_error(ErrorKind::TypeError)
}

/// Ein neues Date-Objekt mit %Date.prototype% aus dem Realm `realm` und
/// der Zeit `time` in Millisekunden seit 1970 (UTC) nach TimeClip, für
/// Attribute wie `valueAsDate`.
pub fn create_date<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    realm: RealmId,
    time: f64,
) -> Completion<Local<'s>> {
    let prototype = agent.intrinsic(scope, realm, Intrinsic::DatePrototype);
    crate::builtins::date_create(agent, scope, prototype, crate::date::time_clip(time))
}

/// [[DateValue]] von `value`, wenn es ein Date-Objekt ist; NaN steht für
/// eine ungültige Zeit.
pub fn date_value(agent: &Agent, value: Local<'_>) -> Option<f64> {
    let heap = agent.heap();
    match heap.get(value).kind() {
        Kind::Object(object) => heap.date_value(object),
        _ => None,
    }
}

/// Übersetzt den Rumpf eines Ereignishandlers aus einem Inhaltsattribut
/// wie `onclick="…"` zu einer Funktion im Realm `realm` (HTML, *getting
/// the current value of the event handler*): `function NAME(PARAMETER) {`
/// mit dem Rumpf, nicht strikt ohne `"use strict"`. Ihr Bereich ist die
/// globale Umgebung und darum, von außen nach innen, je eine Umgebung wie
/// bei `with` für die Objekte aus `objects`, beim Element etwa Dokument,
/// Formular und Element. Ein Rumpf, der sich nicht lesen lässt, wirft
/// einen SyntaxError; den meldet der Host mit der Stelle des Attributs.
/// Das Lesen kostet Arbeitsschritte wie bei `Function`, ohne Quote des
/// Hosts aus der Standardquote.
pub fn compile_event_handler<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    realm: RealmId,
    name: &str,
    parameters: &[&str],
    body: &[u16],
    objects: &[Local<'_>],
) -> Completion<Local<'s>> {
    agent.with_default_execution_budget(|agent| {
        crate::eval::create_handler_function(agent, scope, realm, name, parameters, body, objects)
    })
}
