//! Sieben Legacy-Deklarationen und kompakte Originalmetadaten, keine Runtime.
use super::*;
use crate::members::{Kind as MemberKind, Member, Special};
use std::collections::BTreeSet;
mod ancestry;
mod syntax;
const LENIENT: u8 = 1;
const NO_OBJECT: u8 = 2;
const OVERRIDE: u8 = 4;
const TREAT: u8 = 8;
const UNENUM: u8 = 16;
const UNFORGE: u8 = 32;
const ALIAS: u8 = 64;
const NAMESPACE: u8 = 128;
const FLAGS: u8 = LENIENT | NO_OBJECT | OVERRIDE | TREAT | UNENUM | UNFORGE;
type Key = (usize, NodeId);
struct Entry<'s> {
    mask: u8,
    namespace: Option<&'s str>,
    location: Location,
}
pub(super) fn check(
    index: &Index<'_>,
    members: &Members<'_>,
    types: &mut Types,
    lists: &[(usize, NodeId)],
    work: &Work<'_>,
) -> Result<(), Error> {
    let mut annotations = syntax::collect(index, lists, work)?;
    if !annotations.values().any(|e| e.mask & !ALIAS != 0) {
        return Ok(());
    }
    let mut headers: BTreeMap<DefinitionId, u8> = BTreeMap::new();
    let mut positions = BTreeMap::new();
    let mut partial_getters = BTreeMap::new();
    for (id, definition) in index.definitions() {
        work.spend(1, Some(&definition.location))?;
        for &fragment in &definition.fragments {
            let f = index.fragment(fragment).expect("Fragment");
            work.spend(1, Some(&f.location))?;
            if let Some(entry) = annotations.remove(&(f.location.source, f.attributes)) {
                let checked = entry.mask & !ALIAS;
                let allowed = if definition.kind == DefinitionKind::Interface {
                    if f.partial {
                        OVERRIDE
                    } else {
                        NO_OBJECT | OVERRIDE | UNENUM | NAMESPACE
                    }
                } else if definition.kind == DefinitionKind::Callback {
                    TREAT
                } else {
                    0
                };
                if checked & !allowed != 0 {
                    return Err(error(ErrorKind::LegacyPlacement, Some(&entry.location)));
                }
                *headers.entry(id).or_default() |= entry.mask;
                if checked != 0 {
                    positions.entry(id).or_insert(entry.location.clone());
                }
                if f.partial && entry.mask & OVERRIDE != 0 {
                    partial_getters.insert(fragment, entry.location.clone());
                }
                if let Some(name) = entry.namespace {
                    let target = index
                        .find(name)
                        .filter(|&id| {
                            index.definition(id).expect("Ziel").kind == DefinitionKind::Namespace
                        })
                        .ok_or_else(|| {
                            error(ErrorKind::LegacyNamespaceTarget, Some(&entry.location))
                        })?;
                    types.legacy_namespaces.insert(id, target);
                }
            }
        }
    }
    for (&id, &mask) in &headers {
        work.spend(1, Some(&index.definition(id).expect("Definition").location))?;
        if (mask & NO_OBJECT != 0 && mask & (NAMESPACE | ALIAS) != 0)
            || (mask & NAMESPACE != 0 && mask & ALIAS != 0)
        {
            return Err(error(ErrorKind::LegacyConflict, positions.get(&id)));
        }
        if mask & FLAGS != 0 {
            types
                .legacy_definitions
                .insert(id, LegacyFlags(mask & FLAGS));
        }
    }
    let mut operations: BTreeMap<DefinitionId, BTreeMap<&str, (bool, Location)>> = BTreeMap::new();
    let mut statics = BTreeMap::new();
    for (id, definition) in index.definitions() {
        work.spend(1, Some(&definition.location))?;
        let mask = headers.get(&id).copied().unwrap_or(0);
        let mut getters = BTreeSet::new();
        let mut groups = BTreeMap::new();
        let mut own_statics = Vec::new();
        for member in members.members(id).expect("Member") {
            work.spend(1, Some(&member.location))?;
            if mask & NO_OBJECT != 0
                && (member.kind == MemberKind::Constructor
                    || (member.is_static && matches!(member.kind, MemberKind::Operation(_))))
            {
                return Err(error(ErrorKind::LegacyConstructor, Some(&member.location)));
            }
            if member.kind == MemberKind::Operation(Special::Getter)
                && named_getter(member, members, types)
            {
                getters.insert(member.fragment);
            }
            let own = annotations.remove(&(member.location.source, member.attributes));
            let flags = own.as_ref().map_or(0, |e| e.mask & !ALIAS);
            if let Some(entry) = &own {
                if flags & !(LENIENT | UNFORGE) != 0
                    || (flags & LENIENT != 0
                        && (member.kind != MemberKind::Attribute
                            || member.is_static
                            || definition.kind == DefinitionKind::Namespace))
                    || (flags & UNFORGE != 0
                        && (member.is_static
                            || !matches!(
                                member.kind,
                                MemberKind::Attribute | MemberKind::Operation(_)
                            )
                            || (member.kind == MemberKind::Attribute
                                && definition.kind == DefinitionKind::Namespace)))
                {
                    return Err(error(ErrorKind::LegacyPlacement, Some(&entry.location)));
                }
                if flags != 0 {
                    types.legacy_members.insert(
                        (
                            member.location.source,
                            member.location.node.expect("Memberknoten"),
                        ),
                        LegacyFlags(flags),
                    );
                }
            }
            if matches!(member.kind, MemberKind::Operation(_))
                && let Some(name) = &member.identifier
            {
                work.spend(name.name.len() as u64, Some(&name.location))?;
                let marked = flags & UNFORGE != 0;
                if let Some((previous, _)) =
                    groups.insert(name.name, (marked, name.location.clone()))
                    && previous != marked
                {
                    return Err(error(ErrorKind::LegacyOverload, Some(&name.location)));
                }
                if member.is_static {
                    own_statics.push(name);
                }
            }
        }
        if mask & (OVERRIDE | UNENUM) != 0 && getters.is_empty() {
            return Err(error(ErrorKind::LegacyGetter, positions.get(&id)));
        }
        for &fragment in &definition.fragments {
            work.spend(1, None)?;
            if let Some(at) = partial_getters.get(&fragment)
                && !getters.contains(&fragment)
            {
                return Err(error(ErrorKind::LegacyGetter, Some(at)));
            }
        }
        operations.insert(id, groups);
        statics.insert(id, own_statics);
    }
    for (id, definition) in index.definitions() {
        work.spend(1, Some(&definition.location))?;
        if definition.kind != DefinitionKind::Interface {
            continue;
        }
        if let Some(parent) = definition.parent
            && headers.get(&parent).is_some_and(|m| m & NO_OBJECT != 0)
            && !headers.get(&id).is_some_and(|m| m & NO_OBJECT != 0)
        {
            return Err(error(
                ErrorKind::LegacyInheritance,
                Some(&definition.location),
            ));
        }
        for mixin in &definition.mixins {
            work.spend(1, Some(&definition.location))?;
            for name in &statics[&id] {
                work.spend(1 + name.name.len() as u64, Some(&name.location))?;
                if operations[mixin]
                    .get(name.name)
                    .is_some_and(|(marked, _)| *marked)
                {
                    return Err(error(ErrorKind::LegacyOverload, Some(&name.location)));
                }
            }
        }
    }
    if let Some((_, entry)) = annotations.iter().find(|(_, e)| e.mask & !ALIAS != 0) {
        return Err(error(ErrorKind::LegacyPlacement, Some(&entry.location)));
    }
    ancestry::check(index, members, types, &headers, &positions, work)
}
fn named_getter(member: &Member<'_>, members: &Members<'_>, types: &Types) -> bool {
    let arg = &members
        .arguments(member.signature.as_ref().expect("Getter"))
        .expect("Argumente")[0];
    let ty = types
        .at(arg.identifier.location.source, arg.ty)
        .expect("Schlüsseltyp");
    types.category(ty) == Some(Category::String)
}
fn regular(member: &Member<'_>) -> bool {
    !member.is_static
        && matches!(
            member.kind,
            MemberKind::Attribute | MemberKind::Operation(_)
        )
        && member.identifier.is_some()
}
#[cfg(test)]
mod tests;
