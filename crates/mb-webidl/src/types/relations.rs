//! Begrenzte binäre Typbeziehungen für Overloads. Union-Gültigkeit allein
//! beweist weder einen gemeinsamen Unterscheidungsindex noch gleiche Präfixe.
use super::*;
use crate::overloads::validation::{Error, Limit, Work};
use std::collections::BTreeSet;
type Pair = (TypeId, TypeId);
type State = (TypeId, u8);
type IdentityPair = (State, State);
#[derive(Clone, Copy)]
struct Head {
    id: TypeId,
    mask: u8,
    flat: TypeId,
}
#[derive(Clone, Copy)]
struct Interval {
    start: usize,
    end: usize,
}
pub(crate) struct Relations<'a, 's, 'b> {
    index: &'a Index<'s>,
    types: &'a Types,
    work: &'a Work<'b>,
    heads: Vec<Option<Head>>,
    distinct: BTreeMap<Pair, bool>,
    identity: BTreeMap<IdentityPair, bool>,
    intervals: Option<BTreeMap<DefinitionId, Interval>>,
}
impl<'a, 's, 'b> Relations<'a, 's, 'b> {
    pub fn new(index: &'a Index<'s>, types: &'a Types, work: &'a Work<'b>) -> Result<Self, Error> {
        work.reserve(0, types.len(), work.limits.types, Limit::Types, None)?;
        work.spend(types.len() as u64, None)?;
        let mut heads: Vec<Option<Head>> = vec![None; types.len()];
        for (root, _) in types.iter() {
            if heads[root.index()].is_some() {
                continue;
            }
            let mut pending = vec![root];
            while let Some(&id) = pending.last() {
                let ty = types.get(id).expect("Typ");
                work.visit(Some(&ty.location))?;
                let child = match ty.kind {
                    Kind::Named(target) => types.typedef(target),
                    Kind::Annotated { .. } | Kind::Nullable => {
                        Some(types.children(id).expect("Hülle")[0])
                    }
                    _ => None,
                };
                if let Some(child) = child
                    && heads[child.index()].is_none()
                {
                    pending.push(child);
                    continue;
                }
                let mask = types.annotations.get(id.index()).copied().unwrap_or(0);
                let head = if let Some(child) = child {
                    let inner = heads[child.index()].expect("Kindkopf");
                    if ty.kind == Kind::Nullable {
                        Head {
                            id,
                            mask,
                            flat: inner.flat,
                        }
                    } else {
                        Head {
                            mask: mask | inner.mask,
                            ..inner
                        }
                    }
                } else {
                    Head { id, mask, flat: id }
                };
                heads[id.index()] = Some(head);
                pending.pop();
            }
        }
        Ok(Self {
            index,
            types,
            work,
            heads,
            distinct: BTreeMap::new(),
            identity: BTreeMap::new(),
            intervals: None,
        })
    }
    fn head(&self, id: TypeId) -> Head {
        self.heads[id.index()].expect("Typkopf")
    }
    fn normalized(&self, (id, mask): State) -> State {
        let h = self.head(id);
        (h.id, mask | h.mask)
    }
    fn kind(&self, id: TypeId) -> Kind {
        self.types.get(id).expect("Typ").kind
    }
    fn at(&self, id: TypeId) -> &Location {
        &self.types.get(id).expect("Typ").location
    }
    fn pair_room(&self, pending: usize, at: &Location) -> Result<(), Error> {
        self.work.reserve(
            self.distinct.len() + self.identity.len(),
            pending,
            self.work.limits.pairs,
            Limit::Pairs,
            Some(at),
        )?;
        Ok(())
    }
    pub fn bigint_numeric(&self, id: TypeId) -> (bool, bool) {
        match self.kind(self.head(id).flat) {
            Kind::Atom(Atom::Primitive(Primitive::BigInt)) => (true, false),
            Kind::Atom(Atom::Primitive(Primitive::Boolean)) => (false, false),
            Kind::Atom(Atom::Primitive(_)) => (false, true),
            _ => (false, false),
        }
    }
    fn distinct_push(
        &self,
        a: TypeId,
        b: TypeId,
        seen: &mut BTreeSet<Pair>,
        pending: &mut Vec<Pair>,
    ) -> Result<bool, Error> {
        self.work.visit(Some(self.at(b)))?;
        if a == b {
            return Ok(false);
        }
        let pair = if a < b { (a, b) } else { (b, a) };
        if let Some(&known) = self.distinct.get(&pair) {
            return Ok(known);
        }
        if seen.contains(&pair) {
            return Ok(true);
        }
        self.pair_room(seen.len() + 1, self.at(b))?;
        seen.insert(pair);
        pending.push(pair);
        Ok(true)
    }
    pub fn distinguishable(&mut self, a: TypeId, b: TypeId) -> Result<bool, Error> {
        let root = if a < b { (a, b) } else { (b, a) };
        let mut seen = BTreeSet::new();
        let mut pending = Vec::new();
        if !self.distinct_push(a, b, &mut seen, &mut pending)? {
            return Ok(false);
        }
        while let Some((a, b)) = pending.pop() {
            self.work.visit(Some(self.at(b)))?;
            let fa = self.types.facts[a.index()];
            let fb = self.types.facts[b.index()];
            let ca = self.head(a).flat;
            let cb = self.head(b).flat;
            let valid = if (fa.nullable != 0 && (fb.nullable != 0 || fb.dictionary))
                || (fb.nullable != 0 && fa.dictionary)
            {
                false
            } else if self.kind(ca) == Kind::Union {
                let mut valid = true;
                for &child in self.types.children(ca).expect("Unionglieder") {
                    if !self.distinct_push(child, b, &mut seen, &mut pending)? {
                        valid = false;
                        break;
                    }
                }
                valid
            } else if self.kind(cb) == Kind::Union {
                let mut valid = true;
                for &child in self.types.children(cb).expect("Unionglieder") {
                    if !self.distinct_push(a, child, &mut seen, &mut pending)? {
                        valid = false;
                        break;
                    }
                }
                valid
            } else {
                self.leaves(ca, cb)?
            };
            if !valid {
                self.distinct.insert(root, false);
                return Ok(false);
            }
        }
        self.distinct.extend(seen.into_iter().map(|p| (p, true)));
        Ok(true)
    }
    fn class(&self, id: TypeId) -> Option<Class> {
        Some(match self.kind(id) {
            Kind::Atom(Atom::Undefined) => Class::Undefined,
            Kind::Atom(Atom::Primitive(Primitive::Boolean)) => Class::Boolean,
            Kind::Atom(Atom::Primitive(Primitive::BigInt)) => Class::BigInt,
            Kind::Atom(Atom::Primitive(_)) => Class::Numeric,
            Kind::Atom(Atom::String(_)) => Class::String,
            Kind::Atom(Atom::Object) => Class::Object,
            Kind::Atom(Atom::Symbol) => Class::Symbol,
            Kind::Atom(Atom::Buffer(_)) => Class::Interface,
            Kind::Named(target) => match self.index.definition(target).expect("Definition").kind {
                DefinitionKind::Interface => Class::Interface,
                DefinitionKind::Enum => Class::String,
                DefinitionKind::Dictionary | DefinitionKind::CallbackInterface => Class::Dictionary,
                DefinitionKind::Callback => Class::Callback,
                _ => unreachable!("verwendbarer Nichtalias"),
            },
            Kind::Record(_) => Class::Dictionary,
            Kind::Generic(Generic::Sequence | Generic::FrozenArray) => Class::Sequence,
            Kind::Generic(Generic::AsyncSequence) => Class::AsyncSequence,
            _ => return None,
        })
    }
    fn leaves(&mut self, a: TypeId, b: TypeId) -> Result<bool, Error> {
        let (Some(ca), Some(cb)) = (self.class(a), self.class(b)) else {
            return Ok(false);
        };
        if !table(ca, cb) {
            return Ok(false);
        }
        if ca == Class::Callback && cb == Class::Dictionary && self.legacy_callback(a)
            || cb == Class::Callback && ca == Class::Dictionary && self.legacy_callback(b)
        {
            return Ok(false);
        }
        if ca == Class::Interface && cb == Class::Interface {
            match (self.kind(a), self.kind(b)) {
                (Kind::Atom(Atom::Buffer(a)), Kind::Atom(Atom::Buffer(b))) => return Ok(a != b),
                (Kind::Named(a), Kind::Named(b)) => {
                    self.ensure_intervals()?;
                    let map = self.intervals.as_ref().expect("Intervalle");
                    let a = map[&a];
                    let b = map[&b];
                    return Ok(a.end <= b.start || b.end <= a.start);
                }
                _ => {}
            }
        }
        Ok(true)
    }
    fn legacy_callback(&self, id: TypeId) -> bool {
        let Kind::Named(target) = self.kind(id) else {
            unreachable!("Callback")
        };
        self.types
            .legacy_definition(target)
            .is_some_and(|f| f.contains(LegacyFlags::TREAT_NON_OBJECT_AS_NULL))
    }
    fn ensure_intervals(&mut self) -> Result<(), Error> {
        if self.intervals.is_some() {
            return Ok(());
        }
        let mut children: BTreeMap<DefinitionId, Vec<DefinitionId>> = BTreeMap::new();
        let mut roots = Vec::new();
        let mut count = 0;
        for (id, d) in self.index.definitions() {
            self.work.visit(Some(&d.location))?;
            if d.kind != DefinitionKind::Interface {
                continue;
            }
            count = self.work.reserve(
                count,
                1,
                self.work.limits.interfaces,
                Limit::Interfaces,
                Some(&d.location),
            )?;
            if let Some(parent) = d.parent {
                children.entry(parent).or_default().push(id);
            } else {
                roots.push(id);
            }
        }
        let mut pending: Vec<_> = roots.into_iter().map(|id| (id, false)).collect();
        let mut map: BTreeMap<DefinitionId, Interval> = BTreeMap::new();
        let mut clock = 0;
        while let Some((id, leaving)) = pending.pop() {
            self.work.visit(None)?;
            if leaving {
                map.get_mut(&id).expect("Eintritt").end = clock;
            } else {
                map.insert(
                    id,
                    Interval {
                        start: clock,
                        end: clock + 1,
                    },
                );
                clock += 1;
                pending.push((id, true));
                if let Some(list) = children.get(&id) {
                    pending.extend(list.iter().map(|&id| (id, false)));
                }
            }
        }
        self.intervals = Some(map);
        Ok(())
    }
    fn identity_push(
        &self,
        a: State,
        b: State,
        seen: &mut BTreeSet<IdentityPair>,
        pending: &mut Vec<IdentityPair>,
    ) -> Result<bool, Error> {
        self.work.visit(Some(self.at(b.0)))?;
        let a = self.normalized(a);
        let b = self.normalized(b);
        if a == b {
            return Ok(true);
        }
        let pair = if a < b { (a, b) } else { (b, a) };
        if let Some(&known) = self.identity.get(&pair) {
            return Ok(known);
        }
        if seen.contains(&pair) {
            return Ok(true);
        }
        self.pair_room(seen.len() + 1, self.at(b.0))?;
        seen.insert(pair);
        pending.push(pair);
        Ok(true)
    }
    fn union(&self, id: TypeId) -> bool {
        self.kind(self.head(id).flat) == Kind::Union
    }
    pub fn same(&mut self, a: TypeId, b: TypeId) -> Result<bool, Error> {
        let a = self.normalized((a, 0));
        let b = self.normalized((b, 0));
        let root = if a < b { (a, b) } else { (b, a) };
        let mut seen = BTreeSet::new();
        let mut pending = Vec::new();
        if !self.identity_push(a, b, &mut seen, &mut pending)? {
            return Ok(false);
        }
        while let Some(((a, am), (b, bm))) = pending.pop() {
            self.work.visit(Some(self.at(b)))?;
            let ka = self.kind(a);
            let kb = self.kind(b);
            let matched = if self.union(a) || self.union(b) {
                let (an, al) = self.flatten((a, am))?;
                let (bn, bl) = self.flatten((b, bm))?;
                let mut same = an == bn && al.len() == bl.len();
                if same {
                    for ((ak, av), (bk, bv)) in al.into_iter().zip(bl) {
                        if ak != bk || !self.identity_push(av, bv, &mut seen, &mut pending)? {
                            same = false;
                            break;
                        }
                    }
                }
                same
            } else if ka != kb {
                false
            } else if ka == Kind::Nullable {
                self.identity_push(
                    (self.types.children(a).expect("Nullable")[0], am),
                    (self.types.children(b).expect("Nullable")[0], bm),
                    &mut seen,
                    &mut pending,
                )?
            } else if am != bm {
                false
            } else {
                match ka {
                    Kind::Atom(_) | Kind::Named(_) => true,
                    Kind::Generic(_) | Kind::Record(_) => self.identity_push(
                        (self.types.children(a).expect("Parameter")[0], 0),
                        (self.types.children(b).expect("Parameter")[0], 0),
                        &mut seen,
                        &mut pending,
                    )?,
                    _ => unreachable!("normalisierter Typ"),
                }
            };
            if !matched {
                self.identity.insert(root, false);
                return Ok(false);
            }
        }
        self.identity.extend(seen.into_iter().map(|p| (p, true)));
        Ok(true)
    }
    fn flatten(&self, root: State) -> Result<(bool, BTreeMap<Tag, State>), Error> {
        let mut nullable = false;
        let mut leaves = BTreeMap::new();
        let mut pending = vec![root];
        while let Some(state) = pending.pop() {
            let (id, mask) = self.normalized(state);
            self.work.visit(Some(self.at(id)))?;
            match self.kind(id) {
                Kind::Union => {
                    for &child in self.types.children(id).expect("Unionglieder") {
                        self.work.visit(Some(self.at(child)))?;
                        pending.push((child, mask));
                    }
                }
                Kind::Nullable => {
                    nullable = true;
                    pending.push((self.types.children(id).expect("Nullable")[0], mask));
                }
                kind => {
                    assert!(
                        leaves.insert(tag(kind), (id, mask)).is_none(),
                        "geprüfte Unionglieder"
                    );
                }
            }
        }
        Ok((nullable, leaves))
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Undefined,
    Boolean,
    Numeric,
    BigInt,
    String,
    Object,
    Symbol,
    Interface,
    Callback,
    Dictionary,
    AsyncSequence,
    Sequence,
}
fn table(a: Class, b: Class) -> bool {
    if a == b {
        return a == Class::Interface;
    }
    if matches!(
        (a, b),
        (Class::Undefined, Class::Dictionary)
            | (Class::Dictionary, Class::Undefined)
            | (Class::AsyncSequence, Class::Sequence)
            | (Class::Sequence, Class::AsyncSequence)
    ) {
        return false;
    }
    if a == Class::Object || b == Class::Object {
        let other = if a == Class::Object { b } else { a };
        return !matches!(
            other,
            Class::Interface
                | Class::Callback
                | Class::Dictionary
                | Class::AsyncSequence
                | Class::Sequence
        );
    }
    true
}
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Tag {
    Any,
    Undefined,
    Object,
    Symbol,
    Primitive(u8),
    String(u8),
    Buffer(u8),
    Named(DefinitionId),
    Generic(u8),
    Record(u8),
}
fn tag(kind: Kind) -> Tag {
    match kind {
        Kind::Atom(Atom::Any) => Tag::Any,
        Kind::Atom(Atom::Undefined) => Tag::Undefined,
        Kind::Atom(Atom::Object) => Tag::Object,
        Kind::Atom(Atom::Symbol) => Tag::Symbol,
        Kind::Atom(Atom::Primitive(p)) => Tag::Primitive(p as u8),
        Kind::Atom(Atom::String(s)) => Tag::String(s as u8),
        Kind::Atom(Atom::Buffer(b)) => Tag::Buffer(b as u8),
        Kind::Named(d) => Tag::Named(d),
        Kind::Generic(g) => Tag::Generic(g as u8),
        Kind::Record(s) => Tag::Record(s as u8),
        _ => unreachable!("abgeflachtes Blatt"),
    }
}
