//! Default-initialisierte Dictionaries als flache, iterativ aufgebaute Arena.
//! Nur deklarative Werte: keine JavaScript-Objekte, Getter oder Callbacks.
use super::{Input, Unsupported};
use crate::conversion::literals::{bigint, floating};
use crate::{
    index::{DefinitionId, DefinitionKind, Index, Location},
    members::{self, Members},
    types::{TypeId, Types},
};
use mb_base::{Budget, Exhausted};
use std::ops::Range;

pub const DEFAULT_STEPS: u64 = 20_000_000;
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub scalar: super::Limits,
    pub values: usize,
    pub fields: usize,
    /// Kumulierte Besuche von Dictionary-Definitionen und ihren Mitgliedern.
    pub members: usize,
    /// Grenze je Vererbungskette und für alle ausstehenden Wert-/Fehleraufträge.
    pub pending: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            scalar: super::Limits::default(),
            values: 20_000,
            fields: 20_000,
            members: 200_000,
            pending: 20_000,
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct NumericLimits {
    pub tree: Limits,
    pub integer_words: usize,
}
impl Default for NumericLimits {
    fn default() -> Self {
        Self {
            tree: Limits::default(),
            integer_words: super::numeric::Limits::default().integer_words,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limit {
    Values,
    Fields,
    Members,
    Pending,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    Core(super::ErrorKind),
    Schema,
    RequiredMember,
    Limit(Limit),
    Exhausted(Exhausted),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub kind: ErrorKind,
    pub location: Location,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Id(u32);
#[derive(Debug, PartialEq, Eq)]
pub enum Kind<'s> {
    Scalar(super::Value<'s>),
    Float {
        selected: TypeId,
        value: floating::Value,
    },
    BigInt {
        selected: TypeId,
        value: bigint::Value,
    },
    Dictionary {
        definition: DefinitionId,
        fields: Range<usize>,
    },
}
#[derive(Debug, PartialEq, Eq)]
pub struct Node<'s> {
    pub declared: TypeId,
    pub kind: Kind<'s>,
}
#[derive(Debug, PartialEq, Eq)]
pub struct Field<'s> {
    pub name: &'s str,
    pub value: Id,
}
#[derive(Debug, PartialEq, Eq)]
pub struct Tree<'s> {
    nodes: Vec<Option<Node<'s>>>,
    fields: Vec<Field<'s>>,
    root: Id,
}
impl<'s> Tree<'s> {
    pub fn root(&self) -> Id {
        self.root
    }
    pub fn len(&self) -> usize {
        self.nodes.len()
    }
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
    pub fn node(&self, id: Id) -> Option<&Node<'s>> {
        self.nodes.get(usize::try_from(id.0).ok()?)?.as_ref()
    }
    pub fn fields(&self, id: Id) -> Option<&[Field<'s>]> {
        let Kind::Dictionary { fields, .. } = &self.node(id)?.kind else {
            return None;
        };
        self.fields.get(fields.clone())
    }
}
enum Job {
    Value(Id, Input),
    Required(Location),
}
struct Builder<'a, 's> {
    index: &'a Index<'s>,
    members: &'a Members<'s>,
    types: &'a Types,
    limits: Limits,
    budget: &'a Budget,
    at: Location,
    nodes: Vec<Option<Node<'s>>>,
    fields: Vec<Field<'s>>,
    pending: Vec<Job>,
    visits: usize,
}
impl<'a, 's> Builder<'a, 's> {
    fn error(&self, kind: ErrorKind) -> Error {
        Error {
            kind,
            location: self.at.clone(),
        }
    }
    fn spend(&self, steps: u64) -> Result<(), Error> {
        if self.budget.spend(steps) {
            Ok(())
        } else {
            Err(self.error(ErrorKind::Exhausted(
                self.budget.exhausted().expect("Quote"),
            )))
        }
    }
    fn visit(&mut self) -> Result<(), Error> {
        self.spend(1)?;
        if self.visits >= self.limits.members {
            return Err(self.error(ErrorKind::Limit(Limit::Members)));
        }
        self.visits = self
            .visits
            .checked_add(1)
            .ok_or_else(|| self.error(ErrorKind::Limit(Limit::Members)))?;
        Ok(())
    }
    fn allocate(&mut self) -> Result<Id, Error> {
        self.spend(1)?;
        if self.nodes.len() >= self.limits.values {
            return Err(self.error(ErrorKind::Limit(Limit::Values)));
        }
        let id = u32::try_from(self.nodes.len())
            .map_err(|_| self.error(ErrorKind::Limit(Limit::Values)))?;
        self.nodes.push(None);
        Ok(Id(id))
    }
    fn put(&mut self, id: Id, node: Node<'s>) -> Result<(), Error> {
        self.spend(1)?;
        let position = usize::try_from(id.0).map_err(|_| self.error(ErrorKind::Schema))?;
        let error = self.error(ErrorKind::Schema);
        let slot = self.nodes.get_mut(position).ok_or(error.clone())?;
        if slot.is_some() {
            return Err(error);
        }
        *slot = Some(node);
        Ok(())
    }
    fn queue(&self, local: &mut Vec<Job>, job: Job) -> Result<(), Error> {
        self.spend(1)?;
        if self.pending.len().saturating_add(local.len()) >= self.limits.pending {
            return Err(self.error(ErrorKind::Limit(Limit::Pending)));
        }
        local.push(job);
        Ok(())
    }
    fn ordered(&mut self, def: DefinitionId) -> Result<Vec<&'a members::Member<'s>>, Error> {
        let mut chain = Vec::new();
        let mut current = Some(def);
        while let Some(id) = current {
            self.visit()?;
            if chain.len() >= self.limits.pending {
                return Err(self.error(ErrorKind::Limit(Limit::Pending)));
            }
            let d = self
                .index
                .definition(id)
                .filter(|d| d.kind == DefinitionKind::Dictionary)
                .ok_or_else(|| self.error(ErrorKind::Schema))?;
            chain.push(id);
            current = d.parent;
        }
        let mut ordered = Vec::new();
        for id in chain.into_iter().rev() {
            let start = ordered.len();
            let mut max_name = 0;
            for member in self
                .members
                .members(id)
                .ok_or_else(|| self.error(ErrorKind::Schema))?
            {
                self.visit()?;
                if member.kind != members::Kind::DictionaryMember {
                    return Err(self.error(ErrorKind::Schema));
                }
                let name = member
                    .identifier
                    .as_ref()
                    .ok_or_else(|| self.error(ErrorKind::Schema))?
                    .name;
                max_name = max_name.max(name.len());
                ordered.push(member);
            }
            let own = ordered
                .get_mut(start..)
                .expect("Beginn vor dem Anfügen gespeichert");
            // Konservative Vorabquote für Vergleichssortierung und lange Namen.
            let rounds = usize::BITS - own.len().leading_zeros() + 1;
            let charge = own
                .len()
                .checked_mul(max_name.saturating_add(1))
                .and_then(|n| n.checked_mul(usize::try_from(rounds).ok()?))
                .and_then(|n| n.checked_mul(4))
                .and_then(|n| u64::try_from(n).ok())
                .ok_or_else(|| self.error(ErrorKind::Limit(Limit::Members)))?;
            self.spend(charge)?;
            own.sort_unstable_by_key(|member| member.identifier.as_ref().map(|n| n.name));
        }
        Ok(ordered)
    }
    fn dictionary(&mut self, id: Id, input: Input, def: DefinitionId) -> Result<(), Error> {
        let ordered = self.ordered(def)?;
        let start = self.fields.len();
        let mut jobs = Vec::new();
        for member in ordered {
            self.spend(1)?;
            let name = member
                .identifier
                .as_ref()
                .ok_or_else(|| self.error(ErrorKind::Schema))?;
            if let Some(input) = Input::member(self.types, member) {
                if self.fields.len() >= self.limits.fields {
                    return Err(self.error(ErrorKind::Limit(Limit::Fields)));
                }
                let child = self.allocate()?;
                self.queue(&mut jobs, Job::Value(child, input))?;
                self.fields.push(Field {
                    name: name.name,
                    value: child,
                });
            } else if member.default.is_some() {
                return Err(self.error(ErrorKind::Schema));
            } else if member.required {
                self.queue(&mut jobs, Job::Required(name.location.clone()))?;
            }
        }
        self.put(
            id,
            Node {
                declared: input.ty,
                kind: Kind::Dictionary {
                    definition: def,
                    fields: start..self.fields.len(),
                },
            },
        )?;
        // Eltern vor Nachfahren, je Ebene lexikografisch; Kinder vor Folgefeldern.
        self.pending.extend(jobs.into_iter().rev());
        Ok(())
    }
}
pub fn materialize<'s>(
    index: &Index<'s>,
    members: &Members<'s>,
    types: &Types,
    input: Input,
) -> Result<Tree<'s>, Error> {
    materialize_within(
        index,
        members,
        types,
        input,
        Limits::default(),
        &Budget::new(DEFAULT_STEPS),
    )
}
pub fn materialize_within<'s>(
    index: &Index<'s>,
    members: &Members<'s>,
    types: &Types,
    input: Input,
    limits: Limits,
    budget: &Budget,
) -> Result<Tree<'s>, Error> {
    build_within(index, members, types, input, limits, budget, |input| {
        super::materialize_within(index, members, types, input, limits.scalar, budget)
            .map(Kind::Scalar)
    })
}
pub fn materialize_numeric<'s>(
    index: &Index<'s>,
    members: &Members<'s>,
    types: &Types,
    input: Input,
) -> Result<Tree<'s>, Error> {
    materialize_numeric_within(
        index,
        members,
        types,
        input,
        NumericLimits::default(),
        &Budget::new(DEFAULT_STEPS),
    )
}
pub fn materialize_numeric_within<'s>(
    index: &Index<'s>,
    members: &Members<'s>,
    types: &Types,
    input: Input,
    limits: NumericLimits,
    budget: &Budget,
) -> Result<Tree<'s>, Error> {
    let scalar = super::numeric::Limits {
        scalar: limits.tree.scalar,
        integer_words: limits.integer_words,
    };
    build_within(index, members, types, input, limits.tree, budget, |input| {
        super::numeric::materialize_within(index, members, types, input, scalar, budget).map(|v| {
            match v {
                super::numeric::Value::Scalar(v) => Kind::Scalar(v),
                super::numeric::Value::Float {
                    selected, value, ..
                } => Kind::Float { selected, value },
                super::numeric::Value::BigInt {
                    selected, value, ..
                } => Kind::BigInt { selected, value },
            }
        })
    })
}
// Nur interne reine Kernel, keine vom Host bereitgestellten Callbacks.
fn build_within<'s>(
    index: &Index<'s>,
    members: &Members<'s>,
    types: &Types,
    input: Input,
    limits: Limits,
    budget: &Budget,
    mut evaluate: impl FnMut(Input) -> Result<Kind<'s>, super::Error>,
) -> Result<Tree<'s>, Error> {
    let location = |input: Input| Location {
        source: input.source,
        node: Some(input.node),
        span: index
            .document(input.source)
            .and_then(|d| d.node(input.node))
            .map_or(0..0, |n| n.span.clone()),
    };
    let mut b = Builder {
        index,
        members,
        types,
        limits,
        budget,
        at: location(input),
        nodes: Vec::new(),
        fields: Vec::new(),
        pending: Vec::new(),
        visits: 0,
    };
    let root = b.allocate()?;
    let mut first = Vec::new();
    b.queue(&mut first, Job::Value(root, input))?;
    b.pending = first;
    while let Some(job) = b.pending.pop() {
        b.spend(1)?;
        let Job::Value(id, input) = job else {
            let Job::Required(location) = job else {
                unreachable!("Zwei Auftragsarten")
            };
            return Err(Error {
                kind: ErrorKind::RequiredMember,
                location,
            });
        };
        b.at = location(input);
        match evaluate(input) {
            Ok(kind) => b.put(
                id,
                Node {
                    declared: input.ty,
                    kind,
                },
            )?,
            Err(super::Error {
                kind: super::ErrorKind::Unsupported(Unsupported::Dictionary(def)),
                ..
            }) => b.dictionary(id, input, def)?,
            Err(e) => {
                return Err(Error {
                    kind: ErrorKind::Core(e.kind),
                    location: e.location,
                });
            }
        }
    }
    for node in &b.nodes {
        b.spend(1)?;
        if node.is_none() {
            return Err(b.error(ErrorKind::Schema));
        }
    }
    b.spend(0)?;
    Ok(Tree {
        root,
        nodes: b.nodes,
        fields: b.fields,
    })
}
#[cfg(test)]
mod numeric_tests;
#[cfg(test)]
mod tests;
