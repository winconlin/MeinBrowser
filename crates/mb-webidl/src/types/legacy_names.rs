//! Deklarierte Factory-/Window-Aliasnamen; keine Konstruktor-Runtime.
use super::*;
mod syntax;
struct Alias<'s> {
    name: &'s str,
    location: Location,
}
struct Entry<'s> {
    aliases: Vec<Alias<'s>>,
    location: Location,
}
#[derive(Clone, Copy)]
enum Binding {
    Interface,
    Factory(DefinitionId),
    Alias,
}
pub(super) fn check(
    index: &Index<'_>,
    members: &Members<'_>,
    types: &mut Types,
    lists: &[(usize, NodeId)],
    work: &Work<'_>,
) -> Result<(), Error> {
    let mut annotations = syntax::collect(index, lists, work)?;
    if annotations.is_empty() && members.factory_count() == 0 {
        return Ok(());
    }
    let mut aliases = BTreeMap::new();
    for (id, definition) in index.definitions() {
        work.spend(1, Some(&definition.location))?;
        for &fragment in &definition.fragments {
            let f = index.fragment(fragment).expect("Fragment");
            work.spend(1, Some(&f.location))?;
            if let Some(entry) = annotations.remove(&(f.location.source, f.attributes)) {
                if definition.kind != DefinitionKind::Interface || f.partial {
                    return Err(error(
                        ErrorKind::LegacyAliasPlacement,
                        Some(&entry.location),
                    ));
                }
                aliases.insert(id, entry.aliases);
            }
        }
    }
    if let Some((_, entry)) = annotations.first_key_value() {
        return Err(error(
            ErrorKind::LegacyAliasPlacement,
            Some(&entry.location),
        ));
    }
    let mut bindings = BTreeMap::new();
    for (id, definition) in index.definitions() {
        work.spend(1 + definition.name.len() as u64, Some(&definition.location))?;
        if definition.kind == DefinitionKind::Interface
            && !types
                .legacy_definition(id)
                .is_some_and(|f| f.contains(LegacyFlags::NO_INTERFACE_OBJECT))
        {
            bindings.insert(definition.name, Binding::Interface);
        }
    }
    let mut globals = std::collections::BTreeSet::new();
    for (_, ids) in types.globals() {
        work.spend(1 + ids.len() as u64, None)?;
        globals.extend(ids.iter().copied());
    }
    for (id, definition) in index.definitions() {
        work.spend(1, Some(&definition.location))?;
        for factory in members.factories(id).expect("Factories") {
            work.spend(1, Some(&factory.location))?;
            if globals.contains(&id) {
                return Err(error(
                    ErrorKind::LegacyFactoryGlobal,
                    Some(&factory.location),
                ));
            }
            insert(
                &mut bindings,
                factory.identifier.name,
                Binding::Factory(id),
                &factory.identifier.location,
                work,
            )?;
        }
    }
    for (&id, entries) in &aliases {
        for alias in entries {
            insert(
                &mut bindings,
                alias.name,
                Binding::Alias,
                &alias.location,
                work,
            )?;
        }
        work.spend(1 + entries.len() as u64, None)?;
        types.legacy_aliases.insert(
            id,
            entries
                .iter()
                .map(|a| WindowAlias {
                    name: a.name.to_owned(),
                    location: a.location.clone(),
                })
                .collect(),
        );
    }
    Ok(())
}
fn insert<'s>(
    bindings: &mut BTreeMap<&'s str, Binding>,
    name: &'s str,
    binding: Binding,
    at: &Location,
    work: &Work<'_>,
) -> Result<(), Error> {
    work.spend(1 + name.len() as u64, Some(at))?;
    if name.starts_with('_') || matches!(name, "constructor" | "toString") {
        return Err(error(ErrorKind::LegacyNameReserved, Some(at)));
    }
    if let Some(previous) = bindings.insert(name, binding)
        && !matches!((previous,binding),(Binding::Factory(a),Binding::Factory(b))if a==b)
    {
        return Err(error(ErrorKind::LegacyNameCollision, Some(at)));
    }
    Ok(())
}
#[cfg(test)]
mod tests;
