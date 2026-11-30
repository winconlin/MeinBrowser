//! Kompakte effektive Overload-Sets und Auswahl nach Argumentanzahl.
//! Keine Realm-Freigabe, Unterscheidbarkeitsprüfung oder JS-Typkonvertierung.
//! Index, Members, Types und ihre IDs müssen zusammengehören.
use crate::index::{DefinitionId, DefinitionKind, Index, Location};
use crate::members::{Kind as MemberKind, Members, Signature};
use crate::parser::NodeId;
use crate::types::{Category, TypeId, Types};
pub use mb_base::{Budget, Cancel, Exhausted};
use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::ops::Range;
mod build;
mod query;
pub mod validation;
pub use query::Effective;
pub const DEFAULT_STEPS: u64 = 10_000_000;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub definitions: usize,
    pub groups: usize,
    pub callables: usize,
    pub arguments: usize,
    pub includes: usize,
    /// Virtuelle Tupel bzw. Kandidaten je Abfrage, keine Namens×Host-Expansion.
    pub entries: usize,
    /// Größte benötigte Tupelbreite. Nutzlose Extraargumente zählen nicht dazu.
    pub arity: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            definitions: 200_000,
            groups: 200_000,
            callables: 200_000,
            arguments: 400_000,
            includes: 200_000,
            entries: 200_000,
            arity: 65_536,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limit {
    Definitions,
    Groups,
    Callables,
    Arguments,
    Includes,
    Entries,
    Arity,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    Limit(Limit),
    Exhausted(Exhausted),
    PromiseReturn,
    ZeroArityAmbiguity,
    GroupCollision,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub kind: ErrorKind,
    pub location: Option<Location>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Regular,
    Static,
    Constructor,
    Factory,
    Callback,
}
#[derive(Clone, Copy, Debug)]
pub enum Key<'a> {
    Regular(&'a str),
    Static(&'a str),
    Constructor,
    Factory(&'a str),
    Callback,
}
impl<'a> Key<'a> {
    fn parts(self) -> (Kind, &'a str) {
        match self {
            Self::Regular(n) => (Kind::Regular, n),
            Self::Static(n) => (Kind::Static, n),
            Self::Factory(n) => (Kind::Factory, n),
            Self::Constructor => (Kind::Constructor, ""),
            Self::Callback => (Kind::Callback, ""),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Optionality {
    Required,
    Optional,
    Variadic,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallableId(NonZeroU32);
impl CallableId {
    fn index(self) -> usize {
        self.0.get() as usize - 1
    }
}
#[derive(Debug)]
pub struct Argument {
    pub ty: TypeId,
    pub optionality: Optionality,
    pub default: Option<NodeId>,
    pub location: Location,
}
#[derive(Debug)]
pub struct Callable {
    pub owner: DefinitionId,
    pub location: Location,
    pub result: Option<TypeId>,
    arguments: Range<usize>,
    minimum: usize,
    variadic: bool,
}
#[derive(Debug)]
struct Group<'s> {
    owner: DefinitionId,
    kind: Kind,
    name: &'s str,
    callables: Vec<CallableId>,
    maximum: usize,
    minimum: usize,
    variadic: bool,
    promise: Option<bool>,
    zero: bool,
}
#[derive(Debug)]
struct Owner<'s> {
    kind: DefinitionKind,
    groups: BTreeMap<Kind, BTreeMap<&'s str, usize>>,
    mixins: Vec<DefinitionId>,
}
/// Namen bleiben aus den Originalquellen geliehen; Typ-/Default-IDs sind lokal.
#[derive(Debug)]
pub struct Catalog<'s> {
    owners: BTreeMap<DefinitionId, Owner<'s>>,
    groups: Vec<Group<'s>>,
    callables: Vec<Callable>,
    arguments: Vec<Argument>,
    limits: Limits,
}
impl<'s> Catalog<'s> {
    pub fn group_count(&self) -> usize {
        self.groups.len()
    }
    pub fn callable_count(&self) -> usize {
        self.callables.len()
    }
    pub fn argument_count(&self) -> usize {
        self.arguments.len()
    }
    pub fn groups(&self) -> impl ExactSizeIterator<Item = Binding<'_, 's>> {
        self.groups.iter().enumerate().map(|(group, g)| Binding {
            catalog: self,
            target: g.owner,
            group,
        })
    }
    pub fn callable(&self, id: CallableId) -> Option<&Callable> {
        self.callables.get(id.index())
    }
    pub fn arguments(&self, id: CallableId) -> Option<&[Argument]> {
        self.arguments.get(self.callable(id)?.arguments.clone())
    }
    /// Eigene Gruppen ohne Includes; für Mixins sind dies nur Vorlagen.
    pub fn own(&self, owner: DefinitionId, key: Key<'_>) -> Option<Binding<'_, 's>> {
        let (kind, name) = key.parts();
        let group = *self.owners.get(&owner)?.groups.get(&kind)?.get(name)?;
        Some(Binding {
            catalog: self,
            target: owner,
            group,
        })
    }
    /// Reguläre Mixin-Operationen werden erst für den konkreten Host gesucht.
    /// Geerbte Prototypmethoden gehören weiterhin zu ihrem deklarierenden Target.
    pub fn lookup_within(
        &self,
        owner: DefinitionId,
        key: Key<'_>,
        budget: &Budget,
    ) -> Result<Option<Binding<'_, 's>>, Error> {
        let (kind, name) = key.parts();
        spend(budget, 1 + name.len() as u64, None)?;
        if let Some(own) = self.own(owner, key) {
            return Ok(Some(own));
        }
        let Some(record) = self.owners.get(&owner) else {
            return Ok(None);
        };
        if kind != Kind::Regular || record.kind != DefinitionKind::Interface {
            return Ok(None);
        }
        let mut found = None;
        for &mixin in &record.mixins {
            spend(budget, 1 + name.len() as u64, None)?;
            if let Some(binding) = self.own(mixin, key) {
                if found.is_some_and(|previous| previous != binding.group) {
                    return Err(error(ErrorKind::GroupCollision, None));
                }
                found = Some(binding.group);
            }
        }
        Ok(found.map(|group| Binding {
            catalog: self,
            target: owner,
            group,
        }))
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Binding<'a, 's> {
    catalog: &'a Catalog<'s>,
    target: DefinitionId,
    group: usize,
}
impl<'a, 's> Binding<'a, 's> {
    pub fn target(self) -> DefinitionId {
        self.target
    }
    pub fn declaring(self) -> DefinitionId {
        self.catalog.groups[self.group].owner
    }
    pub fn kind(self) -> Kind {
        self.catalog.groups[self.group].kind
    }
    pub fn name(self) -> Option<&'s str> {
        let name = self.catalog.groups[self.group].name;
        (!name.is_empty()).then_some(name)
    }
    pub fn function_length(self) -> usize {
        self.catalog.groups[self.group].minimum
    }
    pub fn maximum_declared(self) -> usize {
        self.catalog.groups[self.group].maximum
    }
    pub fn has_variadic(self) -> bool {
        self.catalog.groups[self.group].variadic
    }
    pub fn callables(self) -> &'a [CallableId] {
        &self.catalog.groups[self.group].callables
    }
    pub fn is_template(self) -> bool {
        self.catalog.owners[&self.target].kind == DefinitionKind::Mixin
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Tuple<'a, 's> {
    catalog: &'a Catalog<'s>,
    callable: CallableId,
    width: usize,
}
impl<'a, 's> Tuple<'a, 's> {
    pub fn callable(self) -> CallableId {
        self.callable
    }
    pub fn len(self) -> usize {
        self.width
    }
    pub fn is_empty(self) -> bool {
        self.width == 0
    }
    /// Wiederholte variadische Positionen zeigen auf das letzte Originalargument.
    pub fn argument(self, position: usize) -> Option<&'a Argument> {
        if position >= self.width {
            return None;
        }
        let callable = self.catalog.callable(self.callable)?;
        let n = callable.arguments.len();
        let at = if position < n {
            position
        } else if callable.variadic {
            n.checked_sub(1)?
        } else {
            return None;
        };
        self.catalog.arguments.get(callable.arguments.start + at)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArityMatch {
    NoMatch,
    UniqueByArity(CallableId),
    NeedsTypeResolution,
}
#[derive(Debug)]
pub struct Candidates<'a, 's> {
    count: usize,
    entries: Vec<Tuple<'a, 's>>,
}
impl<'a, 's> Candidates<'a, 's> {
    pub fn argument_count(&self) -> usize {
        self.count
    }
    pub fn tuples(&self) -> &[Tuple<'a, 's>] {
        &self.entries
    }
    /// Schema-/Anzahlergebnis; keine Aufruferlaubnis oder JS-Wertkonvertierung.
    pub fn decision(&self) -> ArityMatch {
        match self.entries.as_slice() {
            [] => ArityMatch::NoMatch,
            [one] => ArityMatch::UniqueByArity(one.callable),
            _ => ArityMatch::NeedsTypeResolution,
        }
    }
}
pub fn build<'s>(
    index: &Index<'s>,
    members: &Members<'s>,
    types: &Types,
) -> Result<Catalog<'s>, Error> {
    build_within(
        index,
        members,
        types,
        Limits::default(),
        &Budget::new(DEFAULT_STEPS),
    )
}
pub fn build_within<'s>(
    index: &Index<'s>,
    members: &Members<'s>,
    types: &Types,
    limits: Limits,
    budget: &Budget,
) -> Result<Catalog<'s>, Error> {
    build::build(index, members, types, limits, budget)
}
fn error(kind: ErrorKind, at: Option<&Location>) -> Error {
    Error {
        kind,
        location: at.cloned(),
    }
}
fn spend(budget: &Budget, steps: u64, at: Option<&Location>) -> Result<(), Error> {
    if budget.spend(steps) {
        Ok(())
    } else {
        Err(error(
            ErrorKind::Exhausted(budget.exhausted().expect("Quote")),
            at,
        ))
    }
}
fn reserve(
    current: usize,
    additional: usize,
    cap: usize,
    limit: Limit,
    at: Option<&Location>,
    budget: &Budget,
) -> Result<usize, Error> {
    spend(budget, 1, at)?;
    current
        .checked_add(additional)
        .filter(|&n| n <= cap)
        .ok_or_else(|| error(ErrorKind::Limit(limit), at))
}
#[cfg(test)]
mod tests;
