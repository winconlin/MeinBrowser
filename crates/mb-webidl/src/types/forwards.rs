//! Deklarationen, benannte Ziele und Zyklen von PutForwards, ohne Setter-Runtime.
use super::*;
use crate::members::Kind as MemberKind;
mod resolve;
mod syntax;
type Key = (usize, NodeId);
struct Forward<'s> {
    name: &'s str,
    location: Location,
}
struct Record<'s> {
    target: DefinitionId,
    forward: Forward<'s>,
}

pub(super) fn check(
    index: &Index<'_>,
    members: &Members<'_>,
    types: &Types,
    lists: &[(usize, NodeId)],
    work: &Work<'_>,
) -> Result<(), Error> {
    let mut annotations = syntax::collect(index, lists, work)?;
    if annotations.is_empty() {
        return Ok(());
    }
    let cores = resolve::cores(types, work)?;
    let mut records = Vec::new();
    let mut ids = BTreeMap::new();
    for (owner, definition) in index.definitions() {
        work.spend(1, Some(&definition.location))?;
        for member in members.members(owner).expect("Member") {
            work.spend(1, Some(&member.location))?;
            let key = (member.location.source, member.attributes);
            let Some(forward) = annotations.remove(&key) else {
                continue;
            };
            if member.kind != MemberKind::Attribute
                || member.is_static
                || !matches!(
                    definition.kind,
                    DefinitionKind::Interface | DefinitionKind::Mixin
                )
            {
                return Err(error(ErrorKind::ForwardPlacement, Some(&forward.location)));
            }
            if !member.readonly {
                return Err(error(
                    ErrorKind::ForwardReadonly,
                    Some(&member.identifier.as_ref().expect("Attributname").location),
                ));
            }
            let id = types
                .at(
                    member.location.source,
                    member.types[0].expect("Attributtyp"),
                )
                .expect("Typ");
            let core = cores[id.index()];
            let Kind::Named(target) = types.get(core).expect("Grundtyp").kind else {
                return Err(error(
                    ErrorKind::ForwardType,
                    Some(&types.get(id).expect("Verwendung").location),
                ));
            };
            if index.definition(target).expect("Zieltyp").kind != DefinitionKind::Interface {
                return Err(error(
                    ErrorKind::ForwardType,
                    Some(&types.get(id).expect("Verwendung").location),
                ));
            }
            ids.insert(key, records.len());
            records.push(Record { target, forward });
        }
    }
    if let Some((_, forward)) = annotations.first_key_value() {
        return Err(error(ErrorKind::ForwardPlacement, Some(&forward.location)));
    }
    let mut resolver = resolve::Resolver::new(index, members, work)?;
    let mut edges = Vec::with_capacity(records.len());
    for record in &records {
        work.spend(1, Some(&record.forward.location))?;
        let member = resolver
            .find(record.target, record.forward.name, &record.forward.location)?
            .filter(|m| m.kind == MemberKind::Attribute)
            .ok_or_else(|| error(ErrorKind::ForwardTarget, Some(&record.forward.location)))?;
        edges.push(
            ids.get(&(member.location.source, member.attributes))
                .copied(),
        );
    }
    work.spend(records.len() as u64, None)?;
    let mut colors = vec![0u8; records.len()];
    for root in 0..records.len() {
        let mut current = Some(root);
        let mut pending = Vec::new();
        while let Some(id) = current {
            work.spend(1, Some(&records[id].forward.location))?;
            match colors[id] {
                1 => {
                    return Err(error(
                        ErrorKind::ForwardCycle,
                        Some(&records[id].forward.location),
                    ));
                }
                2 => break,
                _ => {
                    colors[id] = 1;
                    pending.push(id);
                    current = edges[id];
                }
            }
        }
        for id in pending {
            work.spend(1, None)?;
            colors[id] = 2;
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests;
