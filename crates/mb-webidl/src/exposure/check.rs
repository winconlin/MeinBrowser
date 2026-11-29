use super::*;
pub(super) fn check(
    index: &Index<'_>,
    members: &Members<'_>,
    types: &Types,
    plan: &mut Exposure,
    mut annotations: BTreeMap<Key, Entry>,
    work: &Work<'_>,
) -> Result<(), Error> {
    let mut fragments = BTreeMap::new();
    for (id, definition) in index.definitions() {
        work.spend(1, Some(&definition.location))?;
        for &fragment in &definition.fragments {
            let f = index.fragment(fragment).expect("Fragment");
            work.spend(1, Some(&f.location))?;
            if let Some(entry) = annotations.remove(&(f.location.source, f.attributes)) {
                if !matches!(
                    definition.kind,
                    DefinitionKind::Interface
                        | DefinitionKind::Mixin
                        | DefinitionKind::CallbackInterface
                        | DefinitionKind::Namespace
                ) {
                    return Err(error(ErrorKind::Placement, Some(&entry.location)));
                }
                if !f.partial {
                    plan.definitions.insert(id, entry.set);
                }
                fragments.insert(fragment, entry);
            }
        }
    }
    for (id, definition) in index.definitions() {
        work.spend(1, Some(&definition.location))?;
        let required = match definition.kind {
            DefinitionKind::Interface | DefinitionKind::Namespace => true,
            DefinitionKind::CallbackInterface => {
                let own = members.members(id).expect("Member");
                work.spend(own.len() as u64, Some(&definition.location))?;
                own.iter().any(|m| m.kind == MemberKind::Constant)
            }
            _ => false,
        };
        if required && !plan.definitions.contains_key(&id) {
            return Err(error(ErrorKind::Missing, Some(&definition.location)));
        }
    }
    for (id, _) in index.definitions() {
        work.spend(1, None)?;
        if let Some(aliases) = types.legacy_window_aliases(id)
            && !plan
                .view(plan.definitions[&id], None)
                .contains_global_name("Window")
        {
            return Err(error(
                ErrorKind::WindowAlias,
                aliases.first().map(|a| &a.location),
            ));
        }
    }
    for (id, definition) in index.definitions() {
        work.spend(1, Some(&definition.location))?;
        let base = plan.definitions.get(&id).copied();
        if definition.kind == DefinitionKind::Interface {
            if let Some(parent) = definition.parent {
                subset(
                    plan,
                    base.expect("Exposed-Pflicht"),
                    plan.definitions[&parent],
                    work,
                    &definition.location,
                    ErrorKind::Inheritance,
                )?;
            }
            for &mixin in &definition.mixins {
                plan.links = work.reserve(
                    plan.links,
                    1,
                    work.limits.includes,
                    Limit::Includes,
                    Some(&definition.location),
                )?;
                plan.includes.entry(id).or_default().insert(mixin);
            }
        }
        for fragment in &definition.fragments {
            let f = index.fragment(*fragment).expect("Fragment");
            work.spend(1, Some(&f.location))?;
            if f.partial
                && let (Some(entry), Some(base)) = (fragments.get(fragment), base)
            {
                subset(
                    plan,
                    entry.set,
                    base,
                    work,
                    &entry.location,
                    ErrorKind::Subset,
                )?;
            }
        }
        let mut overloads: BTreeMap<_, Option<SetId>> = BTreeMap::new();
        for member in members.members(id).expect("Member") {
            work.spend(1, Some(&member.location))?;
            let own = annotations.remove(&(member.location.source, member.attributes));
            let supported = matches!(
                definition.kind,
                DefinitionKind::Interface | DefinitionKind::Mixin | DefinitionKind::Namespace
            );
            if let Some(entry) = &own {
                if !supported {
                    return Err(error(ErrorKind::Placement, Some(&entry.location)));
                }
                if index.fragment(member.fragment).expect("Fragment").partial
                    && fragments.contains_key(&member.fragment)
                {
                    return Err(error(ErrorKind::Redundant, Some(&entry.location)));
                }
                if let Some(base) = base {
                    subset(
                        plan,
                        entry.set,
                        base,
                        work,
                        &entry.location,
                        ErrorKind::Subset,
                    )?;
                }
            }
            if !supported {
                continue;
            }
            let fragment = fragments.get(&member.fragment);
            // Ein markiertes Partial ist laut Standard eine Kurzform für alle
            // seine Member. Der Primärkopf ist dagegen keine eigene Annotation.
            let explicit = own.as_ref().map(|e| e.set).or_else(|| {
                index
                    .fragment(member.fragment)
                    .expect("Fragment")
                    .partial
                    .then(|| fragment.map(|e| e.set))
                    .flatten()
            });
            if matches!(member.kind, MemberKind::Operation(_))
                && let Some(name) = &member.identifier
            {
                work.spend(1 + name.name.len() as u64, Some(&name.location))?;
                if let Some(previous) = overloads.insert((member.is_static, name.name), explicit) {
                    let same = match (previous, explicit) {
                        (None, None) => true,
                        (Some(a), Some(b)) => equal(plan, a, b, work, &name.location)?,
                        _ => false,
                    };
                    if !same {
                        return Err(error(ErrorKind::Overload, Some(&name.location)));
                    }
                }
            }
            work.reserve(
                plan.members.len(),
                1,
                work.limits.members,
                Limit::Members,
                Some(&member.location),
            )?;
            let set = own
                .map(|e| e.set)
                .or_else(|| fragment.map(|e| e.set))
                .or(base);
            plan.members.insert(
                (
                    member.location.source,
                    member.location.node.expect("Memberknoten"),
                ),
                Selection {
                    owner: id,
                    mixin: definition.kind == DefinitionKind::Mixin,
                    set,
                },
            );
        }
    }
    if let Some((_, entry)) = annotations.first_key_value() {
        return Err(error(ErrorKind::Placement, Some(&entry.location)));
    }
    Ok(())
}
