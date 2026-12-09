//! Plattformobjekte mit eigenen internen Methoden (WebIDL, Abschnitt 3.9,
//! *legacy platform objects*): Objekte einer Schnittstelle mit indizierten
//! oder benannten Eigenschaften, etwa `NodeList`, `HTMLCollection` und
//! `DOMStringMap`. Die Werte liefert der Host über die Funktionen in
//! [`Indexed`] und [`Named`]: Getter, für benannte Eigenschaften auch
//! Setter und Deleter, für indizierte noch keine.
//!
//! [[GetOwnProperty]], [[DefineOwnProperty]], [[Delete]],
//! [[PreventExtensions]], [[OwnPropertyKeys]] und der Teil von [[Set]] mit
//! dem Setter ([`set_named`]) stehen hier. [[Get]], der Rest von [[Set]]
//! und [[HasProperty]] sind die gewöhnlichen mit diesem [[GetOwnProperty]];
//! die Schleifen in `object.rs` halten dafür bei einem solchen Objekt an
//! ([`super::is_legacy_platform`]).
//!
//! Denselben Weg nimmt das Objekt der benannten Eigenschaften eines
//! globalen Objekts (Abschnitt 3.7.4, `WindowProperties` zwischen
//! `Window.prototype` und `EventTarget.prototype`): Es zeigt die benannten
//! Eigenschaften des globalen Objekts seines Realms
//! ([`named_properties_get_own_property`]), nimmt keine Eigenschaft an und
//! gibt keine her; [[OwnPropertyKeys]] und [[Set]] sind die gewöhnlichen
//! mit diesem [[GetOwnProperty]].

#![forbid(unsafe_code)]

use super::{
    get_own_property as any_get_own_property, get_prototype_of, ordinary_define_own_property,
    ordinary_get_own_property, remove_property,
};
use crate::agent::{Agent, Completion};
use crate::compare::same_value;
use crate::descriptor::PropertyDescriptor;
use crate::heap::{Local, Scope};
use crate::key::PropertyKey;
use crate::platform::{Indexed, Interface, Named, named_properties_of, platform_interface};
use crate::realm::RealmId;
use crate::value::{Kind, Value};

/// Die Schnittstelle des Objekts mit ihren indizierten und benannten
/// Eigenschaften.
struct Hooks {
    interface: &'static Interface,
    indexed: Option<&'static Indexed>,
    named: Option<&'static Named>,
}

fn hooks(agent: &Agent, object: Local<'_>) -> Option<Hooks> {
    let interface = platform_interface(agent, object)?;
    Some(Hooks {
        interface,
        indexed: interface.indexed(),
        named: interface.named().filter(|_| !interface.global),
    })
}

/// Der Schlüssel als Name einer benannten Eigenschaft: eine Zeichenkette,
/// auch ein Array-Index als Dezimalzahl; `None` für Symbole.
fn name_of(agent: &Agent, key: PropertyKey<'_>) -> Option<Vec<u16>> {
    match key {
        PropertyKey::Index(index) => Some(index.to_string().encode_utf16().collect()),
        PropertyKey::String(name) => {
            let heap = agent.heap();
            match heap.get(name).kind() {
                Kind::String(string) => Some(heap.string_units(string)),
                _ => None,
            }
        }
        PropertyKey::Symbol(_) => None,
    }
}

/// *named property visibility algorithm* (Abschnitt 3.9) ab Schritt 2,
/// für einen unterstützten Namen: Eine eigene Eigenschaft und, ohne
/// [LegacyOverrideBuiltIns], eine Eigenschaft in der Prototypkette
/// verdecken ihn.
fn named_visible(
    agent: &mut Agent,
    scope: &Scope,
    object: Local<'_>,
    key: PropertyKey<'_>,
    named: &Named,
) -> Completion<bool> {
    if ordinary_get_own_property(agent.heap(), scope, object, key).is_some() {
        return Ok(false);
    }
    if named.override_builtins {
        return Ok(true);
    }
    // Jede Eigenschaft der Kette zählt, außer an einem Objekt der
    // benannten Eigenschaften.
    let mut prototype = get_prototype_of(agent, scope, object)?;
    while let Some(current) = prototype {
        // Ein Proxy kann die Kette beliebig lang machen; jeder Schritt
        // kostet.
        agent.spend_host_steps(1)?;
        if named_properties(agent, current).is_none()
            && any_get_own_property(agent, scope, current, key)?.is_some()
        {
            return Ok(false);
        }
        prototype = get_prototype_of(agent, scope, current)?;
    }
    Ok(true)
}

/// Die Schnittstelle und der Realm, wenn `object` ein Objekt der benannten
/// Eigenschaften ist.
fn named_properties(agent: &Agent, object: Local<'_>) -> Option<(&'static Interface, RealmId)> {
    match agent.heap().get(object).kind() {
        Kind::Object(cell) => named_properties_of(agent, cell),
        _ => None,
    }
}

/// [[GetOwnProperty]] eines Objekts der benannten Eigenschaften (Abschnitt
/// 3.7.4.1) mit dem globalen Objekt seines Realms. Die Sichtbarkeit prüft
/// es wie Gecko und die WPT
/// (`html/browsers/the-window-object/named-access-on-the-window-object/prototype.html`)
/// nur an der Kette über ihm: Eine Eigenschaft von `EventTarget.prototype`
/// oder `Object.prototype` verdeckt einen Namen, eine eigene des globalen
/// Objekts oder von `Window.prototype` nicht. Die Spezifikation fragt im
/// *named property visibility algorithm* auch die beiden; über das globale
/// Objekt selbst findet die Suche sie ohnehin zuerst.
fn named_properties_get_own_property<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    object: Local<'_>,
    key: PropertyKey<'_>,
    interface: &'static Interface,
    realm: RealmId,
) -> Completion<Option<PropertyDescriptor<'s>>> {
    let (Some(named), Some(name)) = (interface.named(), name_of(agent, key)) else {
        return Ok(ordinary_get_own_property(agent.heap(), scope, object, key));
    };
    let mut prototype = get_prototype_of(agent, scope, object)?;
    while let Some(current) = prototype {
        agent.spend_host_steps(1)?;
        if any_get_own_property(agent, scope, current, key)?.is_some() {
            return Ok(ordinary_get_own_property(agent.heap(), scope, object, key));
        }
        prototype = get_prototype_of(agent, scope, current)?;
    }
    let global = agent.global_object(scope, realm);
    if matches!(agent.heap().get(global).kind(), Kind::Object(_))
        && let Some(value) = (named.getter)(agent, scope, global, &name)?
    {
        return Ok(Some(PropertyDescriptor::data(
            value,
            true,
            !named.unenumerable,
            true,
        )));
    }
    Ok(ordinary_get_own_property(agent.heap(), scope, object, key))
}

/// LegacyPlatformObjectGetOwnProperty (Abschnitt 3.9.7); [[GetOwnProperty]]
/// (Abschnitt 3.9.1) ist der Aufruf mit `ignore_named` *false*. Für ein
/// Objekt der benannten Eigenschaften gilt `ignore_named` nicht: Sein
/// [[Set]] ist OrdinarySet mit seinem [[GetOwnProperty]].
pub(super) fn get_own_property<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    object: Local<'_>,
    key: PropertyKey<'_>,
    ignore_named: bool,
) -> Completion<Option<PropertyDescriptor<'s>>> {
    if let Some((interface, realm)) = named_properties(agent, object) {
        return named_properties_get_own_property(agent, scope, object, key, interface, realm);
    }
    let Some(hooks) = hooks(agent, object) else {
        return Ok(ordinary_get_own_property(agent.heap(), scope, object, key));
    };
    let mut ignore_named = ignore_named;
    if let (Some(indexed), PropertyKey::Index(index)) = (hooks.indexed, key) {
        if index < (indexed.length)(agent, scope, object)? {
            let value = (indexed.getter)(agent, scope, object, index)?;
            // Ohne Setter nicht beschreibbar.
            return Ok(Some(PropertyDescriptor::data(value, false, true, true)));
        }
        ignore_named = true;
    }
    if !ignore_named
        && let Some(named) = hooks.named
        && let Some(name) = name_of(agent, key)
        && let Some(value) = (named.getter)(agent, scope, object, &name)?
        && named_visible(agent, scope, object, key, named)?
    {
        let enumerable = !named.unenumerable;
        let writable = named.setter.is_some();
        return Ok(Some(PropertyDescriptor::data(
            value, writable, enumerable, true,
        )));
    }
    Ok(ordinary_get_own_property(agent.heap(), scope, object, key))
}

/// [[DefineOwnProperty]] (Abschnitt 3.9.3), für Indizes ohne Setter: Indizes
/// lassen sich nie definieren. Einen unterstützten Namen, der nicht
/// verdeckt ist, definiert ohne Setter niemand; mit Setter geht jeder Name
/// als Dateneigenschaft an ihn, der nicht verdeckt ist.
pub(super) fn define_own_property(
    agent: &mut Agent,
    scope: &Scope,
    object: Local<'_>,
    key: PropertyKey<'_>,
    descriptor: &PropertyDescriptor<'_>,
) -> Completion<bool> {
    // Ein Objekt der benannten Eigenschaften nimmt nichts an (Abschnitt
    // 3.7.4.2).
    if named_properties(agent, object).is_some() {
        return Ok(false);
    }
    if let Some(hooks) = hooks(agent, object) {
        if hooks.indexed.is_some() && matches!(key, PropertyKey::Index(_)) {
            return Ok(false);
        }
        if let Some(named) = hooks.named
            && let Some(name) = name_of(agent, key)
            && !hooks.interface.has_unforgeable(&name)
        {
            let creating = (named.getter)(agent, scope, object, &name)?.is_none();
            let shadowed = ordinary_get_own_property(agent.heap(), scope, object, key).is_some();
            if named.override_builtins || !shadowed {
                match named.setter {
                    None if !creating => return Ok(false),
                    None => {}
                    Some(setter) => {
                        if !descriptor.is_data() {
                            return Ok(false);
                        }
                        let value = descriptor
                            .value
                            .unwrap_or_else(|| agent.heap().local(scope, Value::UNDEFINED));
                        setter(agent, scope, object, &name, value)?;
                        return Ok(true);
                    }
                }
            }
        }
    }
    ordinary_define_own_property(agent, scope, object, key, descriptor)
}

/// Der Schritt von [[Set]] (Abschnitt 3.9.2) mit dem Setter benannter
/// Eigenschaften: Ist `object` der Empfänger, hat es einen Setter und ist
/// der Schlüssel kein Symbol, geht der Wert an den Setter, und es kommt
/// `Some(true)`. Sonst `None`, und [[Set]] geht weiter wie ohne Setter.
pub(super) fn set_named(
    agent: &mut Agent,
    scope: &Scope,
    object: Local<'_>,
    key: PropertyKey<'_>,
    value: Local<'_>,
    receiver: Local<'_>,
) -> Completion<Option<bool>> {
    let Some(hooks) = hooks(agent, object) else {
        return Ok(None);
    };
    let heap = agent.heap();
    if !same_value(heap, heap.get(object), heap.get(receiver)) {
        return Ok(None);
    }
    // Ein Index ohne indizierten Setter: Ein Index, den die Schnittstelle
    // unterstützt, bleibt ihr Getter, und [[Set]] scheitert; einen Index
    // dahinter nimmt der benannte Setter wie jeden Namen.
    if let (Some(_), PropertyKey::Index(_)) = (hooks.indexed, key) {
        return Ok(None);
    }
    let Some(named) = hooks.named else {
        return Ok(None);
    };
    let (Some(setter), Some(name)) = (named.setter, name_of(agent, key)) else {
        return Ok(None);
    };
    setter(agent, scope, object, &name, value)?;
    Ok(Some(true))
}

/// [[Delete]] (Abschnitt 3.9.4), für Indizes ohne Deleter.
pub(super) fn delete(
    agent: &mut Agent,
    scope: &Scope,
    object: Local<'_>,
    key: PropertyKey<'_>,
) -> Completion<bool> {
    // Ein Objekt der benannten Eigenschaften gibt nichts her (Abschnitt
    // 3.7.4.3).
    if named_properties(agent, object).is_some() {
        return Ok(false);
    }
    if let Some(hooks) = hooks(agent, object) {
        if let (Some(indexed), PropertyKey::Index(index)) = (hooks.indexed, key) {
            return Ok(index >= (indexed.length)(agent, scope, object)?);
        }
        if let Some(named) = hooks.named
            && let Some(name) = name_of(agent, key)
            && (named.getter)(agent, scope, object, &name)?.is_some()
            && named_visible(agent, scope, object, key, named)?
        {
            let Some(deleter) = named.deleter else {
                return Ok(false);
            };
            deleter(agent, scope, object, &name)?;
            return Ok(true);
        }
    }
    match ordinary_get_own_property(agent.heap(), scope, object, key) {
        None => Ok(true),
        Some(own) if own.configurable != Some(true) => Ok(false),
        Some(_) => {
            remove_property(agent.heap_mut(), scope, object, key)?;
            Ok(true)
        }
    }
}

/// Die Schritte 2 und 3 von [[OwnPropertyKeys]] (Abschnitt 3.9.6): die
/// unterstützten Indizes aufsteigend, dann die sichtbaren unterstützten
/// Namen. Die eigenen Schlüssel hängt `object.rs` an.
pub(super) fn own_keys<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    object: Local<'_>,
    keys: &mut Vec<PropertyKey<'s>>,
) -> Completion<()> {
    let Some(hooks) = hooks(agent, object) else {
        return Ok(());
    };
    let mut length = 0;
    if let Some(indexed) = hooks.indexed {
        length = (indexed.length)(agent, scope, object)?;
        // Die Liste ist so lang wie die Sammlung; das kostet wie sie.
        agent.spend_host_steps(u64::from(length / 64))?;
        keys.extend((0..length).map(PropertyKey::Index));
    }
    if let Some(named) = hooks.named {
        let names = (named.names)(agent, scope, object)?;
        for name in names {
            let key = agent.key_from_units(scope, &name)?;
            // Ein Name, der ein unterstützter Index ist, steht schon da;
            // doppelt darf kein Schlüssel vorkommen. Ein Name, der ein
            // Index dahinter ist, zählt wie jeder andere.
            if let PropertyKey::Index(index) = key
                && hooks.indexed.is_some()
                && index < length
            {
                continue;
            }
            if named_visible(agent, scope, object, key, named)? {
                keys.push(key);
            }
        }
    }
    Ok(())
}
