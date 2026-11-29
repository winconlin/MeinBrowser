use super::*;
use crate::members::Member;

pub(super) fn cores(types: &Types, work: &Work<'_>) -> Result<Vec<TypeId>, Error> {
    work.spend(types.len() as u64, None)?;
    let mut result: Vec<_> = types.iter().map(|(id, _)| id).collect();
    let mut done = vec![false; types.len()];
    for (root, _) in types.iter() {
        if done[root.index()] {
            continue;
        }
        let mut pending = vec![root];
        while let Some(&id) = pending.last() {
            let ty = types.get(id).expect("Typ");
            work.spend(1, Some(&ty.location))?;
            let dependency = match ty.kind {
                Kind::Named(target) => types.typedef(target),
                Kind::Annotated { .. } => Some(types.children(id).expect("Annotation")[0]),
                _ => None,
            };
            if let Some(child) = dependency {
                if !done[child.index()] {
                    pending.push(child);
                    continue;
                }
                result[id.index()] = result[child.index()];
            }
            done[id.index()] = true;
            pending.pop();
        }
    }
    Ok(result)
}
type Names<'m, 's> = BTreeMap<DefinitionId, BTreeMap<&'s str, &'m Member<'s>>>;
pub(super) struct Resolver<'m, 's, 'w, 'b> {
    index: &'m Index<'s>,
    work: &'w Work<'b>,
    local: Names<'m, 's>,
    cache: BTreeMap<(DefinitionId, &'s str), Option<&'m Member<'s>>>,
}
impl<'m, 's, 'w, 'b> Resolver<'m, 's, 'w, 'b> {
    pub fn new(
        index: &'m Index<'s>,
        members: &'m Members<'s>,
        work: &'w Work<'b>,
    ) -> Result<Self, Error> {
        let mut local = BTreeMap::new();
        for (id, definition) in index.definitions() {
            work.spend(1, Some(&definition.location))?;
            if !matches!(
                definition.kind,
                DefinitionKind::Interface | DefinitionKind::Mixin
            ) {
                continue;
            }
            let mut names = BTreeMap::new();
            for member in members.members(id).expect("Member") {
                work.spend(1, Some(&member.location))?;
                if let Some(identifier) = &member.identifier {
                    work.spend(identifier.name.len() as u64, Some(&identifier.location))?;
                    names.insert(identifier.name, member);
                }
            }
            local.insert(id, names);
        }
        Ok(Self {
            index,
            work,
            local,
            cache: BTreeMap::new(),
        })
    }
    pub fn find(
        &mut self,
        root: DefinitionId,
        name: &'s str,
        at: &Location,
    ) -> Result<Option<&'m Member<'s>>, Error> {
        let mut cursor = Some(root);
        let mut pending = Vec::new();
        let mut result = None;
        while let Some(id) = cursor {
            self.work.spend(name.len() as u64 + 1, Some(at))?;
            if let Some(&known) = self.cache.get(&(id, name)) {
                result = known;
                break;
            }
            if self.cache.len() + pending.len() >= self.work.limits.forward_lookups {
                return Err(error(ErrorKind::Limit(Limit::ForwardLookups), Some(at)));
            }
            pending.push(id);
            let definition = self.index.definition(id).expect("Interface");
            result = self.local[&id].get(name).copied();
            if result.is_none() {
                for mixin in &definition.mixins {
                    self.work.spend(1, Some(at))?;
                    if let Some(&member) = self.local[mixin].get(name) {
                        result = Some(member);
                        break;
                    }
                }
            }
            if result.is_some() {
                break;
            }
            cursor = definition.parent;
        }
        for id in pending {
            self.work.spend(1, Some(at))?;
            self.cache.insert((id, name), result);
        }
        Ok(result)
    }
}
