//! Global-Deklarationen und explizite Namen; keine Laufzeit-/Exposure-Freigabe.
use super::*;
use crate::index::FragmentId;
use crate::members::{Kind as MemberKind, Member, Special};
use std::collections::BTreeSet;
mod syntax;
type Key = (usize, NodeId);
struct Entry<'s> {
    names: BTreeSet<&'s str>,
    location: Location,
}
struct Global {
    location: Location,
    partials: BTreeMap<FragmentId, Location>,
}
struct Mixin<'s> {
    names: BTreeSet<&'s str>,
    duplicate: Option<Location>,
}
pub(super) fn check(
    index: &Index<'_>,
    members: &Members<'_>,
    types: &mut Types,
    lists: &[(usize, NodeId)],
    work: &Work<'_>,
) -> Result<(), Error> {
    let syntax::Annotations {
        globals: mut annotations,
        legacy,
    } = syntax::collect(index, lists, work)?;
    if annotations.is_empty() {
        return Ok(());
    }
    let mut globals = BTreeMap::new();
    let mut overrides = BTreeSet::new();
    let mut registry: BTreeMap<&str, BTreeSet<DefinitionId>> = BTreeMap::new();
    for (id, definition) in index.definitions() {
        work.spend(1, Some(&definition.location))?;
        for &fragment in &definition.fragments {
            let f = index.fragment(fragment).expect("Fragment");
            work.spend(1, Some(&f.location))?;
            let key = (f.location.source, f.attributes);
            if definition.kind == DefinitionKind::Interface && legacy.contains(&key) {
                overrides.insert(id);
            }
            if let Some(entry) = annotations.remove(&key) {
                if definition.kind != DefinitionKind::Interface {
                    return Err(error(ErrorKind::GlobalPlacement, Some(&entry.location)));
                }
                let global = globals.entry(id).or_insert_with(|| Global {
                    location: entry.location.clone(),
                    partials: BTreeMap::new(),
                });
                if f.partial {
                    global.partials.insert(fragment, entry.location.clone());
                }
                for name in entry.names {
                    work.spend(1 + name.len() as u64, Some(&entry.location))?;
                    registry.entry(name).or_default().insert(id);
                }
            }
        }
    }
    if let Some((_, entry)) = annotations.first_key_value() {
        return Err(error(ErrorKind::GlobalPlacement, Some(&entry.location)));
    }
    // Jeder direkte Elternschritt genügt: ein globales Interface darf kein Kind haben.
    for (_, definition) in index.definitions() {
        work.spend(1, Some(&definition.location))?;
        if definition.kind == DefinitionKind::Interface
            && definition.parent.is_some_and(|p| globals.contains_key(&p))
        {
            return Err(error(
                ErrorKind::GlobalInheritance,
                Some(&definition.location),
            ));
        }
    }
    legacy_ancestors(index, &globals, &overrides, work)?;
    // Mixin-Namen und eigene Überladungen einmal beschreiben, nicht je Host kopieren.
    let mut needed = BTreeSet::new();
    for &id in globals.keys() {
        for &mixin in &index.definition(id).expect("Interface").mixins {
            work.spend(1, None)?;
            needed.insert(mixin);
        }
    }
    let mut mixins = BTreeMap::new();
    for (id, definition) in index.definitions() {
        work.spend(1, Some(&definition.location))?;
        if !needed.contains(&id) {
            continue;
        }
        let mut summary = Mixin {
            names: BTreeSet::new(),
            duplicate: None,
        };
        for member in members.members(id).expect("Mixin-Member") {
            work.spend(1, Some(&member.location))?;
            if let Some(name) = &member.identifier {
                work.spend(name.name.len() as u64, Some(&name.location))?;
                if !summary.names.insert(name.name) && summary.duplicate.is_none() {
                    summary.duplicate = Some(name.location.clone());
                }
            }
        }
        mixins.insert(id, summary);
    }
    for (&id, global) in &globals {
        let definition = index.definition(id).expect("Interface");
        let mut names = BTreeSet::new();
        let mut statics = Vec::new();
        let mut getters = BTreeSet::new();
        for member in members.members(id).expect("Interface-Member") {
            work.spend(1, Some(&member.location))?;
            if member.kind == MemberKind::Constructor || forbidden(member, members, types) {
                return Err(error(ErrorKind::GlobalMember, Some(&member.location)));
            }
            if member.kind == MemberKind::Operation(Special::Getter) {
                getters.insert(member.fragment);
            }
            if let Some(name) = &member.identifier {
                work.spend(name.name.len() as u64, Some(&name.location))?;
                if !names.insert(name.name) {
                    return Err(error(
                        ErrorKind::GlobalDuplicateMember,
                        Some(&name.location),
                    ));
                }
                if member.is_static {
                    statics.push(name);
                }
            }
        }
        for (fragment, at) in &global.partials {
            work.spend(1, Some(at))?;
            if !getters.contains(fragment) {
                return Err(error(ErrorKind::GlobalPartialGetter, Some(at)));
            }
        }
        for mixin in &definition.mixins {
            work.spend(1, Some(&definition.location))?;
            let summary = &mixins[mixin];
            if let Some(at) = &summary.duplicate {
                return Err(error(ErrorKind::GlobalDuplicateMember, Some(at)));
            }
            // Die Memberstufe verbietet bereits reguläre/sonstige Kollisionen über
            // Fragmentgrenzen. Nur static am Host versus regulär im Mixin bleibt.
            for name in &statics {
                work.spend(1 + name.name.len() as u64, Some(&name.location))?;
                if summary.names.contains(name.name) {
                    return Err(error(
                        ErrorKind::GlobalDuplicateMember,
                        Some(&name.location),
                    ));
                }
            }
        }
    }
    for (name, ids) in registry {
        work.spend(1 + name.len() as u64 + ids.len() as u64, None)?;
        types
            .globals
            .insert(name.to_owned(), ids.into_iter().collect());
    }
    Ok(())
}
fn forbidden(member: &Member<'_>, members: &Members<'_>, types: &Types) -> bool {
    let MemberKind::Operation(special @ (Special::Getter | Special::Setter)) = member.kind else {
        return false;
    };
    if special == Special::Setter {
        return true;
    }
    let argument = &members
        .arguments(member.signature.as_ref().expect("Spezialsignatur"))
        .expect("Argumente")[0];
    let ty = types
        .at(argument.identifier.location.source, argument.ty)
        .expect("Schlüsseltyp");
    // Vorherige Spezialprüfung erlaubt nur DOMString (benannt) oder unsigned long
    // (indiziert), jeweils nach Alias-/Annotationsauflösung. Hier genügt die Kategorie.
    types.category(ty) == Some(Category::Primitive)
}
fn legacy_ancestors(
    index: &Index<'_>,
    globals: &BTreeMap<DefinitionId, Global>,
    overrides: &BTreeSet<DefinitionId>,
    work: &Work<'_>,
) -> Result<(), Error> {
    let mut known = BTreeMap::new();
    for (&root, global) in globals {
        let mut cursor = Some(root);
        let mut pending = Vec::new();
        let mut inherited = false;
        while let Some(id) = cursor {
            work.spend(1, Some(&global.location))?;
            if let Some(&value) = known.get(&id) {
                inherited = value;
                break;
            }
            pending.push(id);
            cursor = index.definition(id).expect("Interface").parent;
        }
        while let Some(id) = pending.pop() {
            work.spend(1, Some(&global.location))?;
            inherited |= overrides.contains(&id);
            known.insert(id, inherited);
        }
        if inherited {
            return Err(error(
                ErrorKind::GlobalLegacyOverride,
                Some(&global.location),
            ));
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests;
