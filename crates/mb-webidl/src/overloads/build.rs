use super::*;
struct Inputs<'a, 's> {
    members: &'a Members<'s>,
    types: &'a Types,
    budget: &'a Budget,
}
pub(super) fn build<'s>(
    index: &Index<'s>,
    members: &Members<'s>,
    types: &Types,
    limits: Limits,
    budget: &Budget,
) -> Result<Catalog<'s>, Error> {
    spend(budget, 0, None)?;
    let inputs = Inputs {
        members,
        types,
        budget,
    };
    let mut result = Catalog {
        owners: BTreeMap::new(),
        groups: Vec::new(),
        callables: Vec::new(),
        arguments: Vec::new(),
        limits,
    };
    let mut links = 0;
    for (id, definition) in index.definitions() {
        reserve(
            result.owners.len(),
            1,
            limits.definitions,
            Limit::Definitions,
            Some(&definition.location),
            budget,
        )?;
        let mut mixins = Vec::new();
        for &mixin in &definition.mixins {
            links = reserve(
                links,
                1,
                limits.includes,
                Limit::Includes,
                Some(&definition.location),
                budget,
            )?;
            mixins.push(mixin);
        }
        result.owners.insert(
            id,
            Owner {
                kind: definition.kind,
                groups: BTreeMap::new(),
                mixins,
            },
        );
        for member in members.members(id).expect("Member") {
            spend(budget, 1, Some(&member.location))?;
            let key = match member.kind {
                MemberKind::Constructor => Some(Key::Constructor),
                MemberKind::Operation(_) => member.identifier.as_ref().map(|n| {
                    if member.is_static {
                        Key::Static(n.name)
                    } else {
                        Key::Regular(n.name)
                    }
                }),
                _ => None,
            };
            if let Some(key) = key {
                result.insert(
                    id,
                    key,
                    &member.location,
                    member.signature.as_ref().expect("Signatur"),
                    &inputs,
                )?;
            }
        }
        for factory in members.factories(id).expect("Factories") {
            result.insert(
                id,
                Key::Factory(factory.identifier.name),
                &factory.location,
                &factory.signature,
                &inputs,
            )?;
        }
        if let Some(signature) = members.callback(id) {
            result.insert(id, Key::Callback, &definition.location, signature, &inputs)?;
        }
    }
    Ok(result)
}
impl<'s> Catalog<'s> {
    fn insert(
        &mut self,
        owner: DefinitionId,
        key: Key<'s>,
        at: &Location,
        signature: &Signature,
        inputs: &Inputs<'_, 's>,
    ) -> Result<(), Error> {
        let Inputs {
            members,
            types,
            budget,
        } = *inputs;
        let (kind, name) = key.parts();
        spend(budget, 1 + name.len() as u64, Some(at))?;
        let existing = self.owners[&owner]
            .groups
            .get(&kind)
            .and_then(|m| m.get(name))
            .copied();
        let group = if let Some(group) = existing {
            group
        } else {
            reserve(
                self.groups.len(),
                1,
                self.limits.groups,
                Limit::Groups,
                Some(at),
                budget,
            )?;
            let id = self.groups.len();
            self.groups.push(Group {
                owner,
                kind,
                name,
                callables: Vec::new(),
                maximum: 0,
                minimum: usize::MAX,
                variadic: false,
                promise: None,
                zero: false,
            });
            self.owners
                .get_mut(&owner)
                .expect("Besitzer")
                .groups
                .entry(kind)
                .or_default()
                .insert(name, id);
            id
        };
        reserve(
            self.callables.len(),
            1,
            self.limits.callables.min(u32::MAX as usize),
            Limit::Callables,
            Some(at),
            budget,
        )?;
        let args = members.arguments(signature).expect("Argumente");
        reserve(
            self.arguments.len(),
            args.len(),
            self.limits.arguments,
            Limit::Arguments,
            Some(at),
            budget,
        )?;
        let first = self.arguments.len();
        for arg in args {
            spend(budget, 1, Some(&arg.identifier.location))?;
            self.arguments.push(Argument {
                ty: types
                    .at(arg.identifier.location.source, arg.ty)
                    .expect("Argumenttyp"),
                optionality: if arg.variadic {
                    Optionality::Variadic
                } else if arg.optional {
                    Optionality::Optional
                } else {
                    Optionality::Required
                },
                default: arg.default,
                location: arg.identifier.location.clone(),
            });
        }
        let end = self.arguments.len();
        let mut minimum = args.len();
        while minimum > 0
            && self.arguments[first + minimum - 1].optionality != Optionality::Required
        {
            spend(budget, 1, Some(at))?;
            minimum -= 1;
        }
        let variadic = args.last().is_some_and(|a| a.variadic);
        let result = signature
            .result
            .map(|node| types.at(at.source, node).expect("Rückgabetyp"));
        let g = &mut self.groups[group];
        if matches!(kind, Kind::Regular | Kind::Static) {
            let promise = result.is_some_and(|id| types.category(id) == Some(Category::Promise));
            if g.promise.is_some_and(|previous| previous != promise) {
                return Err(error(ErrorKind::PromiseReturn, Some(at)));
            }
            g.promise = Some(promise);
        }
        if minimum == 0 && g.zero {
            return Err(error(ErrorKind::ZeroArityAmbiguity, Some(at)));
        }
        g.zero |= minimum == 0;
        g.minimum = g.minimum.min(minimum);
        g.maximum = g.maximum.max(args.len());
        g.variadic |= variadic;
        let id = CallableId(NonZeroU32::new(self.callables.len() as u32 + 1).expect("Callable-ID"));
        self.callables.push(Callable {
            owner,
            location: at.clone(),
            result,
            arguments: first..end,
            minimum,
            variadic,
        });
        g.callables.push(id);
        Ok(())
    }
}
