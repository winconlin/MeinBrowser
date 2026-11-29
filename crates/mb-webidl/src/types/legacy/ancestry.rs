use super::*;
use std::ops::Range;
struct Group<'a> {
    marked: BTreeSet<DefinitionId>,
    members: BTreeMap<DefinitionId, &'a Location>,
}
pub(super) fn check(
    index: &Index<'_>,
    members: &Members<'_>,
    types: &mut Types,
    headers: &BTreeMap<DefinitionId, u8>,
    positions: &BTreeMap<DefinitionId, Location>,
    work: &Work<'_>,
) -> Result<(), Error> {
    let mut groups: BTreeMap<&str, Group<'_>> = BTreeMap::new();
    if types
        .legacy_members
        .values()
        .any(|flags| flags.contains(LegacyFlags::UNFORGEABLE))
    {
        for (id, definition) in index.definitions() {
            work.spend(1, Some(&definition.location))?;
            if !matches!(
                definition.kind,
                DefinitionKind::Interface | DefinitionKind::Mixin
            ) {
                continue;
            }
            for member in members.members(id).expect("Member") {
                work.spend(1, Some(&member.location))?;
                if regular(member)
                    && types
                        .legacy_member(&member.location)
                        .is_some_and(|f| f.contains(LegacyFlags::UNFORGEABLE))
                {
                    let name = member.identifier.as_ref().expect("Name");
                    work.spend(name.name.len() as u64, Some(&name.location))?;
                    groups
                        .entry(name.name)
                        .or_insert_with(|| Group {
                            marked: BTreeSet::new(),
                            members: BTreeMap::new(),
                        })
                        .marked
                        .insert(id);
                }
            }
        }
    }
    if groups.is_empty() && !headers.values().any(|m| m & UNENUM != 0) {
        return Ok(());
    }
    let mut children: BTreeMap<DefinitionId, Vec<DefinitionId>> = BTreeMap::new();
    let mut roots = Vec::new();
    for (id, definition) in index.definitions() {
        work.spend(1, Some(&definition.location))?;
        if definition.kind != DefinitionKind::Interface {
            continue;
        }
        if let Some(parent) = definition.parent {
            children.entry(parent).or_default().push(id);
        } else {
            roots.push(id);
        }
    }
    let mut pending: Vec<_> = roots
        .into_iter()
        .rev()
        .map(|id| (id, false, false))
        .collect();
    let mut intervals: BTreeMap<DefinitionId, Range<usize>> = BTreeMap::new();
    let mut ends = Vec::new();
    while let Some((id, leaving, inherited)) = pending.pop() {
        let at = &index.definition(id).expect("Interface").location;
        work.spend(1, Some(at))?;
        if leaving {
            let range = intervals.get_mut(&id).expect("Eintritt");
            range.end = ends.len();
            ends[range.start] = range.end;
            continue;
        }
        let own = headers.get(&id).is_some_and(|m| m & UNENUM != 0);
        if own && inherited {
            return Err(error(ErrorKind::LegacyInheritance, positions.get(&id)));
        }
        if own || inherited {
            types.legacy_unenumerable.insert(id);
        }
        intervals.insert(id, ends.len()..usize::MAX);
        ends.push(usize::MAX);
        pending.push((id, true, false));
        if let Some(children) = children.get(&id) {
            for &child in children.iter().rev() {
                work.spend(1, Some(at))?;
                pending.push((child, false, own || inherited));
            }
        }
    }
    if groups.is_empty() {
        return Ok(());
    }
    for (id, definition) in index.definitions() {
        work.spend(1, Some(&definition.location))?;
        if !matches!(
            definition.kind,
            DefinitionKind::Interface | DefinitionKind::Mixin
        ) {
            continue;
        }
        for member in members.members(id).expect("Member") {
            work.spend(1, Some(&member.location))?;
            if regular(member) {
                let name = member.identifier.as_ref().expect("Name");
                work.spend(name.name.len() as u64, Some(&name.location))?;
                if let Some(group) = groups.get_mut(name.name) {
                    group.members.entry(id).or_insert(&name.location);
                }
            }
        }
    }
    let mut hosts: BTreeMap<DefinitionId, Vec<usize>> = BTreeMap::new();
    for (id, definition) in index.definitions() {
        work.spend(1, Some(&definition.location))?;
        for mixin in &definition.mixins {
            work.spend(1, Some(&definition.location))?;
            hosts.entry(*mixin).or_default().push(intervals[&id].start);
        }
    }
    for starts in hosts.values_mut() {
        work.spend(starts.len() as u64, None)?;
        starts.sort_unstable();
    }
    let mut covers: BTreeMap<DefinitionId, Vec<Range<usize>>> = BTreeMap::new();
    let mut pairs = BTreeMap::new();
    for group in groups.values() {
        for &ancestor in &group.marked {
            for (&descendant, &at) in &group.members {
                work.spend(1, Some(at))?;
                if ancestor == descendant
                    && index.definition(ancestor).expect("Besitzer").kind
                        == DefinitionKind::Interface
                {
                    continue;
                }
                let key = (ancestor, descendant);
                let related = if let Some(&known) = pairs.get(&key) {
                    known
                } else {
                    if pairs.len() >= work.limits.legacy_pairs {
                        return Err(error(ErrorKind::Limit(Limit::LegacyPairs), Some(at)));
                    }
                    if let std::collections::btree_map::Entry::Vacant(entry) =
                        covers.entry(ancestor)
                    {
                        let mut ranges: Vec<Range<usize>> = Vec::new();
                        let starts = if let Some(range) = intervals.get(&ancestor) {
                            std::slice::from_ref(&range.start)
                        } else {
                            hosts.get(&ancestor).map_or(&[][..], Vec::as_slice)
                        };
                        for &start in starts {
                            work.spend(1, Some(at))?;
                            let next = start + 1..ends[start];
                            if next.is_empty() {
                                continue;
                            }
                            if let Some(previous) = ranges.last_mut()
                                && next.start <= previous.end
                            {
                                previous.end = previous.end.max(next.end);
                            } else {
                                ranges.push(next);
                            }
                        }
                        entry.insert(ranges);
                    }
                    let ranges = &covers[&ancestor];
                    let related = if let Some(range) = intervals.get(&descendant) {
                        work.spend(1, Some(at))?;
                        let n = ranges.partition_point(|r| r.start <= range.start);
                        n > 0 && range.start < ranges[n - 1].end
                    } else {
                        let starts = hosts.get(&descendant).map_or(&[][..], Vec::as_slice);
                        let mut found = false;
                        for range in ranges {
                            work.spend(1, Some(at))?;
                            let n = starts.partition_point(|&p| p < range.start);
                            if starts.get(n).is_some_and(|&p| p < range.end) {
                                found = true;
                                break;
                            }
                        }
                        found
                    };
                    pairs.insert(key, related);
                    related
                };
                if related {
                    return Err(error(ErrorKind::LegacyShadow, Some(at)));
                }
            }
        }
    }
    Ok(())
}
