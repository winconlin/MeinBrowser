//! Plattformobjekte mit eigenen internen Methoden (WebIDL, Abschnitt 3.9,
//! *legacy platform objects*): Objekte einer Schnittstelle mit indizierten
//! oder benannten Eigenschaften, etwa `NodeList` und `HTMLCollection`. Die
//! Werte liefert der Host über die Funktionen in [`Indexed`] und
//! [`Named`]; bisher gibt es nur Getter, keine Setter und Deleter.
//!
//! [[GetOwnProperty]], [[DefineOwnProperty]], [[Delete]],
//! [[PreventExtensions]] und [[OwnPropertyKeys]] stehen hier. [[Get]],
//! [[Set]] und [[HasProperty]] sind die gewöhnlichen mit diesem
//! [[GetOwnProperty]]; die Schleifen in `object.rs` halten dafür bei einem
//! solchen Objekt an ([`super::is_legacy_platform`]).

#![forbid(unsafe_code)]

use super::{
    get_own_property as any_get_own_property, get_prototype_of, ordinary_define_own_property,
    ordinary_get_own_property, remove_property,
};
use crate::agent::{Agent, Completion};
use crate::descriptor::PropertyDescriptor;
use crate::heap::{Local, Scope};
use crate::key::PropertyKey;
use crate::platform::{Indexed, Interface, Named, platform_interface};
use crate::value::Kind;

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
    // Ein Objekt der benannten Eigenschaften (das eines globalen Objekts)
    // gibt es noch nicht; also zählt jede Eigenschaft der Kette.
    let mut prototype = get_prototype_of(agent, scope, object)?;
    while let Some(current) = prototype {
        // Ein Proxy kann die Kette beliebig lang machen; jeder Schritt
        // kostet.
        agent.spend_host_steps(1)?;
        if any_get_own_property(agent, scope, current, key)?.is_some() {
            return Ok(false);
        }
        prototype = get_prototype_of(agent, scope, current)?;
    }
    Ok(true)
}

/// LegacyPlatformObjectGetOwnProperty (Abschnitt 3.9.7); [[GetOwnProperty]]
/// (Abschnitt 3.9.1) ist der Aufruf mit `ignore_named` *false*.
pub(super) fn get_own_property<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    object: Local<'_>,
    key: PropertyKey<'_>,
    ignore_named: bool,
) -> Completion<Option<PropertyDescriptor<'s>>> {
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
        return Ok(Some(PropertyDescriptor::data(
            value, false, enumerable, true,
        )));
    }
    Ok(ordinary_get_own_property(agent.heap(), scope, object, key))
}

/// [[DefineOwnProperty]] (Abschnitt 3.9.3) ohne Setter: Indizes lassen sich
/// nie definieren, unterstützte Namen nicht, solange sie nicht verdeckt
/// sind.
pub(super) fn define_own_property(
    agent: &mut Agent,
    scope: &Scope,
    object: Local<'_>,
    key: PropertyKey<'_>,
    descriptor: &PropertyDescriptor<'_>,
) -> Completion<bool> {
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
            if !creating && (named.override_builtins || !shadowed) {
                return Ok(false);
            }
        }
    }
    ordinary_define_own_property(agent, scope, object, key, descriptor)
}

/// [[Delete]] (Abschnitt 3.9.4) ohne Deleter.
pub(super) fn delete(
    agent: &mut Agent,
    scope: &Scope,
    object: Local<'_>,
    key: PropertyKey<'_>,
) -> Completion<bool> {
    if let Some(hooks) = hooks(agent, object) {
        if let (Some(indexed), PropertyKey::Index(index)) = (hooks.indexed, key) {
            return Ok(index >= (indexed.length)(agent, scope, object)?);
        }
        if let Some(named) = hooks.named
            && let Some(name) = name_of(agent, key)
            && (named.getter)(agent, scope, object, &name)?.is_some()
            && named_visible(agent, scope, object, key, named)?
        {
            return Ok(false);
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
