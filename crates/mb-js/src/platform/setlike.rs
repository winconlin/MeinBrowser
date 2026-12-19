//! *Setlike declarations* (WebIDL, Abschnitt 3.7.12, `setlike<T>`): `size`,
//! `entries`, `keys`, `values`, `forEach`, `has` und @@iterator am Prototyp
//! einer Schnittstelle mit [`Interface::setlike`], mit einer *read–write
//! setlike declaration* auch `add`, `delete` und `clear`, soweit die
//! Schnittstelle sie nicht selbst hat.
//!
//! Die *set entries* eines Objekts sind ein Set von ECMAScript in einem
//! seiner Plätze ([`Setlike::slot`]), das der Host beim Anlegen mit
//! [`create_set_entries`] hineinlegt. Skripte sehen es nie. Die Iteratoren
//! sind also Iteratoren eines Sets mit %SetIteratorPrototype%, wie sie
//! *create a set iterator* verlangt, und sehen, was sich während des Laufs
//! ändert; `forEach` ebenso.
//!
//! Die Funktionen sind Closures, die die Nummer der Schnittstelle einfangen
//! (wie in `pair_iterator.rs`), und prüfen damit die Marke von `this`. Was
//! `add`, `delete` und `clear` ändern, erfährt der Host danach
//! ([`Setlike::changed`]), etwa um einen Spiegel außerhalb von JavaScript
//! nachzuführen. Scheitert das nach `add`, nimmt die Laufzeit den Wert
//! wieder heraus, und der Fehler gilt.

use super::pair_iterator::captured_interface;
use super::{Interface, slot, this_object, units};
use crate::agent::{Agent, Completion, ErrorKind};
use crate::builtin::{Behaviour, Builtin, BuiltinCall, create_builtin_closure};
use crate::builtins::{
    set_entries_add, set_entries_clear, set_entries_create, set_entries_delete,
    set_entries_for_each, set_entries_has, set_entries_iterator, set_entries_size,
};
use crate::descriptor::PropertyDescriptor;
use crate::heap::{Local, Scope};
use crate::key::{PropertyKey, WellKnownSymbol};
use crate::operations::{define_property_or_throw, is_callable};
use crate::realm::RealmId;
use crate::value::Value;

/// Wandelt ein Argument in den Werttyp der Deklaration um (*converted to
/// an IDL value*) und gibt das Ergebnis als Wert von JavaScript zurück,
/// etwa [`super::idl::to_dom_string`] für `setlike<DOMString>`.
pub type SetConvert = for<'s> fn(&mut Agent, &'s Scope, Local<'_>) -> Completion<Local<'s>>;

/// Was `add`, `delete` oder `clear` an den Einträgen geändert hat.
#[derive(Clone, Copy, Debug)]
pub enum SetChange<'v> {
    /// `add` hat den umgewandelten Wert angehängt; er fehlte vorher.
    Added(Local<'v>),
    /// `delete` hat den umgewandelten Wert entfernt.
    Deleted(Local<'v>),
    /// `clear` hat alle Einträge entfernt.
    Cleared,
}

/// Meldet dem Host eine Änderung an den Einträgen des Objekts.
pub type SetChanged = for<'s> fn(&mut Agent, &'s Scope, Local<'_>, SetChange<'_>) -> Completion<()>;

/// Eine *setlike declaration* einer Schnittstelle.
pub struct Setlike {
    /// Der Platz des Objekts mit seinen *set entries*
    /// ([`create_set_entries`]).
    pub slot: usize,
    /// Ob die Deklaration *read–write* ist, also `add`, `delete` und `clear`
    /// bekommt.
    pub writable: bool,
    pub convert: SetConvert,
    /// Wird nach jeder Änderung durch `add`, `delete` und `clear` gerufen.
    pub changed: Option<SetChanged>,
}

/// Leere *set entries* für ein neues Objekt mit `setlike<T>` im Realm
/// `realm`; der Host legt sie in den Platz [`Setlike::slot`].
pub fn create_set_entries<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    realm: RealmId,
) -> Completion<Local<'s>> {
    set_entries_create(agent, scope, realm)
}

static SIZE: Builtin = method("get size", 0, size);
static ENTRIES: Builtin = method("entries", 0, entries);
static VALUES: Builtin = method("values", 0, values);
static FOR_EACH: Builtin = method("forEach", 1, for_each);
static HAS: Builtin = method("has", 1, has);
static ADD: Builtin = method("add", 1, add);
static DELETE: Builtin = method("delete", 1, delete);
static CLEAR: Builtin = method("clear", 0, clear);

const fn method(name: &'static str, length: u32, behaviour: Behaviour) -> Builtin {
    Builtin {
        name,
        length,
        constructor: false,
        behaviour,
    }
}

/// Die Eigenschaften einer *setlike declaration* am Prototyp `target` der
/// Schnittstelle `interface` mit der Nummer `number`, in der Reihenfolge
/// der Abschnitte: `size` als Getter, `entries`, `keys` und `values`
/// (dieselbe Funktion), `forEach`, `has`, dann `add`, `delete` und `clear`,
/// zuletzt @@iterator als `values`. Alle sind aufzählbar und
/// konfigurierbar, die Daten beschreibbar; nur @@iterator ist nicht
/// aufzählbar.
pub(super) fn define_setlike_members(
    agent: &mut Agent,
    scope: &Scope,
    realm: RealmId,
    target: Local<'_>,
    interface: &'static Interface,
    number: i32,
) -> Completion<()> {
    let Some(setlike) = interface.setlike else {
        return Ok(());
    };
    let captured = agent.heap().local(scope, Value::int32(number));
    let getter = create_builtin_closure(agent, scope, realm, &SIZE, captured)?;
    let undefined = agent.heap().local(scope, Value::UNDEFINED);
    let key = agent.key_from_units(scope, &units("size"))?;
    let descriptor = PropertyDescriptor::accessor(getter, undefined, true, true);
    define_property_or_throw(agent, scope, target, key, &descriptor)?;
    let values = create_builtin_closure(agent, scope, realm, &VALUES, captured)?;
    let define = |agent: &mut Agent, name: &str, function: Local<'_>| -> Completion<()> {
        let key = agent.key_from_units(scope, &units(name))?;
        let descriptor = PropertyDescriptor::data(function, true, true, true);
        define_property_or_throw(agent, scope, target, key, &descriptor)
    };
    let function = create_builtin_closure(agent, scope, realm, &ENTRIES, captured)?;
    define(agent, "entries", function)?;
    define(agent, "keys", values)?;
    define(agent, "values", values)?;
    for builtin in [&FOR_EACH, &HAS] {
        let function = create_builtin_closure(agent, scope, realm, builtin, captured)?;
        define(agent, builtin.name, function)?;
    }
    if setlike.writable {
        for builtin in [&ADD, &DELETE, &CLEAR] {
            // Eine eigene Operation mit dem Namen geht vor.
            if interface
                .operations
                .iter()
                .any(|operation| operation.name == builtin.name)
            {
                continue;
            }
            let function = create_builtin_closure(agent, scope, realm, builtin, captured)?;
            define(agent, builtin.name, function)?;
        }
    }
    let key = PropertyKey::Symbol(agent.well_known_symbol(scope, WellKnownSymbol::Iterator));
    let descriptor = PropertyDescriptor::data(values, true, false, true);
    define_property_or_throw(agent, scope, target, key, &descriptor)
}

/// `this`, geprüft gegen die eingefangene Schnittstelle, mit seiner
/// Deklaration und seinen *set entries*.
fn this_entries<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<(Local<'s>, &'static Setlike, Local<'s>)> {
    let (interface, _) = captured_interface(agent, scope, call)?;
    let this = this_object(agent, scope, call, interface)?;
    let Some(setlike) = interface.setlike else {
        return Err(agent.throw_error(ErrorKind::TypeError));
    };
    let entries = slot(agent, scope, this, setlike.slot);
    Ok((this, setlike, entries))
}

/// Das erste Argument, umgewandelt in den Werttyp.
fn converted<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    setlike: &Setlike,
) -> Completion<Local<'s>> {
    let value = call.argument(agent, scope, 0);
    (setlike.convert)(agent, scope, value)
}

/// Der Getter von `size` (*set size getter*).
fn size<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (_, _, entries) = this_entries(agent, scope, call)?;
    let count = set_entries_size(agent, scope, entries)?;
    // Mehr Einträge als 2³¹ fasst der Heap nicht.
    let count = i32::try_from(count).unwrap_or(i32::MAX);
    Ok(agent.heap().local(scope, Value::int32(count)))
}

/// `entries()`: ein Iterator mit *key+value*.
fn entries<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (_, _, entries) = this_entries(agent, scope, call)?;
    set_entries_iterator(agent, scope, call.realm, entries, true)
}

/// `values()`, zugleich `keys()` und @@iterator.
fn values<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (_, _, entries) = this_entries(agent, scope, call)?;
    set_entries_iterator(agent, scope, call.realm, entries, false)
}

/// `forEach(callbackFn, thisArg)`: erst die Marke, dann der Callback.
fn for_each<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (this, _, entries) = this_entries(agent, scope, call)?;
    let callback = call.argument(agent, scope, 0);
    if !is_callable(agent.heap(), agent.heap().get(callback)) {
        return Err(agent.throw_error(ErrorKind::TypeError));
    }
    let this_argument = call.argument(agent, scope, 1);
    set_entries_for_each(
        agent,
        scope,
        call.realm,
        entries,
        (callback, this_argument),
        this,
    )?;
    Ok(agent.heap().local(scope, Value::UNDEFINED))
}

/// `has(value)`
fn has<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (_, setlike, entries) = this_entries(agent, scope, call)?;
    let value = converted(agent, scope, call, setlike)?;
    let found = set_entries_has(agent, scope, entries, value)?;
    Ok(agent.heap().local(scope, Value::boolean(found)))
}

/// `add(value)`: hängt den Wert an und gibt `this` zurück.
fn add<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (this, setlike, entries) = this_entries(agent, scope, call)?;
    let value = converted(agent, scope, call, setlike)?;
    if set_entries_add(agent, scope, entries, value)?
        && let Some(changed) = setlike.changed
        && let Err(abrupt) = changed(agent, scope, this, SetChange::Added(value))
    {
        set_entries_delete(agent, scope, entries, value)?;
        return Err(abrupt);
    }
    Ok(this)
}

/// `delete(value)`: ob der Wert enthalten war.
fn delete<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (this, setlike, entries) = this_entries(agent, scope, call)?;
    let value = converted(agent, scope, call, setlike)?;
    let deleted = set_entries_delete(agent, scope, entries, value)?;
    if deleted && let Some(changed) = setlike.changed {
        changed(agent, scope, this, SetChange::Deleted(value))?;
    }
    Ok(agent.heap().local(scope, Value::boolean(deleted)))
}

/// `clear()`: leert die Einträge, ohne sie zu ersetzen.
fn clear<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (this, setlike, entries) = this_entries(agent, scope, call)?;
    set_entries_clear(agent, scope, entries)?;
    if let Some(changed) = setlike.changed {
        changed(agent, scope, this, SetChange::Cleared)?;
    }
    Ok(agent.heap().local(scope, Value::UNDEFINED))
}
