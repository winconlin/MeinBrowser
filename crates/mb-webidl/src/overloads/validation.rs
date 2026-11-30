//! Vollständige strukturelle Overload-Typregeln, keine JS-Wertkonvertierung.
use super::*;
use crate::types::relations::Relations;
use std::cell::Cell;

pub const DEFAULT_STEPS: u64 = 10_000_000;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub types: usize,
    pub interfaces: usize,
    pub visits: usize,
    /// Zusammen gespeicherte/vorgemerkte Identitäts- und Unterscheidbarkeitspaare.
    pub pairs: usize,
    /// Gespeicherte Breiten über alle tatsächlich überladenen Gruppen.
    pub arities: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            types: 200_000,
            interfaces: 200_000,
            visits: 1_000_000,
            pairs: 200_000,
            arities: 200_000,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limit {
    Types,
    Interfaces,
    Visits,
    Pairs,
    Arities,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    Limit(Limit),
    Exhausted(Exhausted),
    Arity(super::ErrorKind),
    Indistinguishable { arity: usize },
    PrefixType { arity: usize, argument: usize },
    PrefixOptionality { arity: usize, argument: usize },
    BigIntNumeric { arity: usize, argument: usize },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub kind: ErrorKind,
    pub location: Option<Location>,
}
pub(crate) fn error(kind: ErrorKind, at: Option<&Location>) -> Error {
    Error {
        kind,
        location: at.cloned(),
    }
}
impl From<super::Error> for Error {
    fn from(e: super::Error) -> Self {
        let kind = match e.kind {
            super::ErrorKind::Exhausted(reason) => ErrorKind::Exhausted(reason),
            other => ErrorKind::Arity(other),
        };
        Self {
            kind,
            location: e.location,
        }
    }
}
pub(crate) struct Work<'a> {
    pub limits: Limits,
    pub budget: &'a Budget,
    visits: Cell<usize>,
}
impl Work<'_> {
    pub fn spend(&self, steps: u64, at: Option<&Location>) -> Result<(), Error> {
        if self.budget.spend(steps) {
            Ok(())
        } else {
            Err(error(
                ErrorKind::Exhausted(self.budget.exhausted().expect("Quote")),
                at,
            ))
        }
    }
    pub fn visit(&self, at: Option<&Location>) -> Result<(), Error> {
        self.spend(1, at)?;
        self.visits.set(self.reserve(
            self.visits.get(),
            1,
            self.limits.visits,
            Limit::Visits,
            at,
        )?);
        Ok(())
    }
    pub fn reserve(
        &self,
        current: usize,
        extra: usize,
        cap: usize,
        limit: Limit,
        at: Option<&Location>,
    ) -> Result<usize, Error> {
        self.spend(1, at)?;
        current
            .checked_add(extra)
            .filter(|n| *n <= cap)
            .ok_or_else(|| error(ErrorKind::Limit(limit), at))
    }
}
/// Nur die hier dokumentierten Schema-Typregeln sind geprüft. Unbekannte Attribute,
/// Kontextfreigaben, JS-Konvertierungen und Binding-Erzeugung sind separat.
#[derive(Debug)]
pub struct Validated<'a, 's> {
    catalog: &'a Catalog<'s>,
    indices: Vec<Vec<Option<usize>>>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolution {
    NoMatch,
    UniqueByArity(CallableId),
    DistinguishAt(usize),
}
#[derive(Debug)]
pub struct Selection<'a, 's> {
    candidates: Candidates<'a, 's>,
    resolution: Resolution,
}
impl<'a, 's> Selection<'a, 's> {
    pub fn candidates(&self) -> &Candidates<'a, 's> {
        &self.candidates
    }
    pub fn resolution(&self) -> Resolution {
        self.resolution
    }
}
impl<'a, 's> Validated<'a, 's> {
    /// Fremde Kataloge werden nicht als geprüft ausgegeben.
    pub fn select_within(
        &self,
        binding: Binding<'a, 's>,
        count: usize,
        budget: &Budget,
    ) -> Result<Option<Selection<'a, 's>>, super::Error> {
        self.select_filtered_within(binding, count, |_| true, budget)
    }
    pub fn select_filtered_within(
        &self,
        binding: Binding<'a, 's>,
        count: usize,
        eligible: impl FnMut(CallableId) -> bool,
        budget: &Budget,
    ) -> Result<Option<Selection<'a, 's>>, super::Error> {
        super::spend(budget, 0, None)?;
        if !std::ptr::eq(binding.catalog, self.catalog) {
            return Ok(None);
        }
        let candidates = binding.candidates_filtered_within(count, eligible, budget)?;
        let resolution = match candidates.decision() {
            ArityMatch::NoMatch => Resolution::NoMatch,
            ArityMatch::UniqueByArity(id) => Resolution::UniqueByArity(id),
            ArityMatch::NeedsTypeResolution => {
                let widths = &self.indices[binding.group];
                let width = candidates.argument_count().min(widths.len() - 1);
                Resolution::DistinguishAt(widths[width].expect("geprüfte mehrdeutige Breite"))
            }
        };
        Ok(Some(Selection {
            candidates,
            resolution,
        }))
    }
}
pub fn build<'a, 's>(
    index: &Index<'s>,
    types: &Types,
    catalog: &'a Catalog<'s>,
) -> Result<Validated<'a, 's>, Error> {
    build_within(
        index,
        types,
        catalog,
        Limits::default(),
        &Budget::new(DEFAULT_STEPS),
    )
}
pub fn build_within<'a, 's>(
    index: &Index<'s>,
    types: &Types,
    catalog: &'a Catalog<'s>,
    limits: Limits,
    budget: &Budget,
) -> Result<Validated<'a, 's>, Error> {
    let work = Work {
        limits,
        budget,
        visits: Cell::new(0),
    };
    work.spend(0, None)?;
    let mut relations = None;
    let mut result = Validated {
        catalog,
        indices: Vec::new(),
    };
    let mut records = 0;
    for binding in catalog.groups() {
        work.spend(1, None)?;
        if binding.callables().len() < 2 {
            result.indices.push(Vec::new());
            continue;
        }
        let r = if let Some(ref mut r) = relations {
            r
        } else {
            relations.insert(Relations::new(index, types, &work)?)
        };
        let widths = binding
            .maximum_declared()
            .checked_add(1)
            .ok_or_else(|| error(ErrorKind::Limit(Limit::Arities), None))?;
        records = work.reserve(records, widths, limits.arities, Limit::Arities, None)?;
        let mut indices = Vec::new();
        for width in 0..widths {
            work.spend(1, None)?;
            let candidates = binding.candidates_within(width, budget)?;
            indices.push(check(&candidates, r, &work)?);
        }
        result.indices.push(indices);
    }
    Ok(result)
}
fn check(
    candidates: &Candidates<'_, '_>,
    relations: &mut Relations<'_, '_, '_>,
    work: &Work<'_>,
) -> Result<Option<usize>, Error> {
    let tuples = candidates.tuples();
    if tuples.len() < 2 {
        return Ok(None);
    }
    let arity = candidates.argument_count();
    let at = &tuples[1]
        .catalog
        .callable(tuples[1].callable())
        .expect("Callable")
        .location;
    let mut distinguishing = None;
    'position: for argument in 0..arity {
        work.spend(1, Some(at))?;
        for (n, a) in tuples.iter().enumerate() {
            for b in &tuples[n + 1..] {
                let a = a.argument(argument).expect("Argument");
                let b = b.argument(argument).expect("Argument");
                work.spend(1, Some(&b.location))?;
                if !relations.distinguishable(a.ty, b.ty)? {
                    continue 'position;
                }
            }
        }
        distinguishing = Some(argument);
        break;
    }
    let Some(d) = distinguishing else {
        return Err(error(ErrorKind::Indistinguishable { arity }, Some(at)));
    };
    let mut bigint = false;
    let mut numeric = false;
    for tuple in tuples {
        let arg = tuple.argument(d).expect("Argument");
        work.spend(1, Some(&arg.location))?;
        let (b, n) = relations.bigint_numeric(arg.ty);
        bigint |= b;
        numeric |= n;
        if bigint && numeric {
            return Err(error(
                ErrorKind::BigIntNumeric { arity, argument: d },
                Some(&arg.location),
            ));
        }
        for argument in 0..d {
            let first = tuples[0].argument(argument).expect("Präfix");
            let next = tuple.argument(argument).expect("Präfix");
            work.spend(1, Some(&next.location))?;
            if first.optionality != next.optionality {
                return Err(error(
                    ErrorKind::PrefixOptionality { arity, argument },
                    Some(&next.location),
                ));
            }
            if !relations.same(first.ty, next.ty)? {
                return Err(error(
                    ErrorKind::PrefixType { arity, argument },
                    Some(&next.location),
                ));
            }
        }
    }
    Ok(Some(d))
}
#[cfg(test)]
mod tests;
