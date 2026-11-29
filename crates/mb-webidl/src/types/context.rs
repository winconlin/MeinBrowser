//! Deklarationsregeln für SecureContext, CrossOriginIsolated und Unscopable.
//! Keine Realm-/Origin-Prüfung oder Freigabe zur Binding-Codegenerierung.
use super::*;
use crate::index::FragmentId;
use crate::members::Kind as MemberKind;
mod syntax;
const SECURE: u8 = 1;
const ISOLATED: u8 = 2;
const UNSCOPABLE: u8 = 4;
const CONDITIONS: u8 = SECURE | ISOLATED;
struct Entry {
    mask: u8,
    location: Location,
}

pub(super) fn check(
    index: &Index<'_>,
    members: &Members<'_>,
    lists: &[(usize, NodeId)],
    work: &Work<'_>,
) -> Result<(), Error> {
    let mut annotations = syntax::collect(index, lists, work)?;
    if annotations.is_empty() {
        return Ok(());
    }
    let mut fragments: BTreeMap<FragmentId, Entry> = BTreeMap::new();
    let mut bases = BTreeMap::new();
    for (id, definition) in index.definitions() {
        work.spend(1, Some(&definition.location))?;
        let mut base = 0;
        for &fragment in &definition.fragments {
            let f = index.fragment(fragment).expect("Fragment");
            work.spend(1, Some(&f.location))?;
            if let Some(entry) = annotations.remove(&(f.location.source, f.attributes)) {
                if entry.mask & UNSCOPABLE != 0
                    || !matches!(
                        definition.kind,
                        DefinitionKind::Interface
                            | DefinitionKind::Mixin
                            | DefinitionKind::CallbackInterface
                            | DefinitionKind::Namespace
                    )
                {
                    return Err(error(
                        ErrorKind::ContextAttributePlacement,
                        Some(&entry.location),
                    ));
                }
                if !f.partial {
                    base = entry.mask;
                }
                fragments.insert(fragment, entry);
            }
        }
        bases.insert(id, base);
    }
    for (id, definition) in index.definitions() {
        work.spend(1, Some(&definition.location))?;
        let base = bases[&id];
        for fragment in &definition.fragments {
            work.spend(1, None)?;
            if let Some(entry) = fragments.get(fragment) {
                conflict(entry.mask, base | entry.mask, &entry.location)?;
            }
        }
        if let Some(parent) = definition.parent
            && definition.kind == DefinitionKind::Interface
            && bases[&parent] & !base & CONDITIONS != 0
        {
            return Err(error(
                ErrorKind::ContextAttributeInheritance,
                Some(&definition.location),
            ));
        }
    }
    let mut mixin_secure = BTreeMap::new();
    for (id, definition) in index.definitions() {
        work.spend(1, Some(&definition.location))?;
        let mut overloads = BTreeMap::new();
        for member in members.members(id).expect("Member") {
            work.spend(1, Some(&member.location))?;
            let entry = annotations.remove(&(member.location.source, member.attributes));
            let mask = entry.as_ref().map_or(0, |e| e.mask);
            let containing = bases[&id] | fragments.get(&member.fragment).map_or(0, |e| e.mask);
            if let Some(entry) = &entry {
                let member_owner = matches!(
                    definition.kind,
                    DefinitionKind::Interface | DefinitionKind::Mixin | DefinitionKind::Namespace
                );
                let regular = !member.is_static
                    && (member.kind == MemberKind::Attribute
                        || (matches!(member.kind, MemberKind::Operation(_))
                            && member.identifier.is_some()));
                if (mask & CONDITIONS != 0 && !member_owner)
                    || (mask & UNSCOPABLE != 0
                        && (!regular
                            || (definition.kind == DefinitionKind::Namespace
                                && member.kind == MemberKind::Attribute)))
                {
                    return Err(error(
                        ErrorKind::ContextAttributePlacement,
                        Some(&entry.location),
                    ));
                }
                conflict(mask, mask | containing, &entry.location)?;
                if mask & containing & CONDITIONS != 0 {
                    return Err(error(
                        ErrorKind::ContextAttributeRedundant,
                        Some(&entry.location),
                    ));
                }
                if definition.kind == DefinitionKind::Mixin && mask & SECURE != 0 {
                    mixin_secure.entry(id).or_insert(entry.location.clone());
                }
            }
            if matches!(member.kind, MemberKind::Operation(_))
                && let Some(identifier) = &member.identifier
            {
                work.spend(identifier.name.len() as u64, Some(&identifier.location))?;
                let flags = mask & CONDITIONS;
                if let Some(previous) = overloads.insert((member.is_static, identifier.name), flags)
                    && previous != flags
                {
                    return Err(error(
                        ErrorKind::ContextAttributeOverload,
                        Some(&identifier.location),
                    ));
                }
            }
        }
    }
    for (id, definition) in index.definitions() {
        work.spend(1, Some(&definition.location))?;
        if definition.kind != DefinitionKind::Interface || bases[&id] & ISOLATED == 0 {
            continue;
        }
        for mixin in &definition.mixins {
            work.spend(1, Some(&definition.location))?;
            if let Some(at) = mixin_secure.get(mixin) {
                return Err(error(ErrorKind::ContextAttributeConflict, Some(at)));
            }
        }
    }
    if let Some((_, entry)) = annotations.first_key_value() {
        work.spend(1, Some(&entry.location))?;
        return Err(error(
            ErrorKind::ContextAttributePlacement,
            Some(&entry.location),
        ));
    }
    Ok(())
}
fn conflict(own: u8, effective: u8, at: &Location) -> Result<(), Error> {
    if own & SECURE != 0 && effective & ISOLATED != 0 {
        return Err(error(ErrorKind::ContextAttributeConflict, Some(at)));
    }
    Ok(())
}
#[cfg(test)]
mod tests;
