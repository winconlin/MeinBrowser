//! Optionaler Exposed-Prüfschritt für vollständig angegebene IDL-Definitionen.
//! Modelle müssen zum selben Index gehören. Keine Realm-/Binding-Freigabe.
use crate::index::{DefinitionId, DefinitionKind, Index, Location};
use crate::members::{Kind as MemberKind, Members};
use crate::parser::{Document, Kind as NodeKind, NodeId};
use crate::{lexer, types::Types};
pub use mb_base::{Budget, Cancel, Exhausted};
use std::collections::{BTreeMap, BTreeSet};
mod check;
mod syntax;
pub const DEFAULT_STEPS: u64 = 10_000_000;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub source_nodes: usize,
    pub names: usize,
    /// Enthält den einen Wildcard-Eintrag.
    pub sets: usize,
    pub references: usize,
    pub members: usize,
    pub includes: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            source_nodes: 1_000_000,
            names: 200_000,
            sets: 200_000,
            references: 400_000,
            members: 200_000,
            includes: 200_000,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limit {
    SourceNodes,
    Names,
    Sets,
    References,
    Members,
    Includes,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    Limit(Limit),
    Exhausted(Exhausted),
    Form,
    Placement,
    UnknownGlobal,
    DuplicateName,
    ConflictingAttributes,
    Missing,
    Redundant,
    Subset,
    Inheritance,
    Overload,
    WindowAlias,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub kind: ErrorKind,
    pub location: Option<Location>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SetId(usize);
type Key = (usize, NodeId);
#[derive(Debug)]
struct Selection {
    owner: DefinitionId,
    mixin: bool,
    set: Option<SetId>,
}
/// Eigene Mengen und kompakte Member-Vorlagen. Mixins werden nicht je Host expandiert.
#[derive(Debug)]
pub struct Exposure {
    names: Vec<String>,
    sets: Vec<Option<Vec<u32>>>,
    definitions: BTreeMap<DefinitionId, SetId>,
    members: BTreeMap<Key, Selection>,
    includes: BTreeMap<DefinitionId, BTreeSet<DefinitionId>>,
    references: usize,
    links: usize,
}
impl Exposure {
    /// Eigene primäre Annotation, bei Mixins nur eine Vorlage, kein Realm-Ergebnis.
    pub fn own_definition(&self, id: DefinitionId) -> Option<View<'_>> {
        Some(self.view(*self.definitions.get(&id)?, None))
    }
    /// Effektive Deklarationsmenge. Mixin-Member benötigen ihren tatsächlichen
    /// Include-Host; sonst ist host None. Unpassende Zuordnungen ergeben None.
    pub fn member(&self, at: &Location, host: Option<DefinitionId>) -> Option<View<'_>> {
        let selection = self.members.get(&(at.source, at.node?))?;
        if selection.mixin {
            let host = host?;
            if !self.includes.get(&host)?.contains(&selection.owner) {
                return None;
            }
            let host_set = *self.definitions.get(&host)?;
            Some(self.view(selection.set.unwrap_or(host_set), Some(host_set)))
        } else if host.is_none() {
            Some(self.view(selection.set?, None))
        } else {
            None
        }
    }
    fn view(&self, first: SetId, second: Option<SetId>) -> View<'_> {
        View {
            names: &self.names,
            first: self.sets[first.0].as_deref(),
            second: second.and_then(|s| self.sets[s.0].as_deref()),
        }
    }
}
/// Geliehene, gegebenenfalls leere Schnittmenge ohne neue Namen-/Memberkopien.
#[derive(Clone, Copy, Debug)]
pub struct View<'a> {
    names: &'a [String],
    first: Option<&'a [u32]>,
    second: Option<&'a [u32]>,
}
impl<'a> View<'a> {
    pub fn is_all(self) -> bool {
        self.first.is_none() && self.second.is_none()
    }
    /// None steht für *, Some für die endliche Menge, die auch leer sein kann.
    pub fn names(self) -> Option<impl Iterator<Item = &'a str>> {
        let (left, right) = match (self.first, self.second) {
            (Some(a), Some(b)) if b.len() < a.len() => (b, Some(a)),
            (Some(a), b) => (a, b),
            (None, Some(b)) => (b, None),
            (None, None) => return None,
        };
        Some(
            left.iter()
                .filter(move |id| right.is_none_or(|r| r.binary_search(id).is_ok()))
                .map(move |&id| self.names[id as usize].as_str()),
        )
    }
    /// Prüft einen bekannten globalen Namen, keine tatsächliche Realm-Sichtbarkeit.
    pub fn contains_global_name(self, name: &str) -> bool {
        let Ok(id) = self.names.binary_search_by(|n| n.as_str().cmp(name)) else {
            return false;
        };
        let id = id as u32;
        self.first.is_none_or(|s| s.binary_search(&id).is_ok())
            && self.second.is_none_or(|s| s.binary_search(&id).is_ok())
    }
}
pub fn build(index: &Index<'_>, members: &Members<'_>, types: &Types) -> Result<Exposure, Error> {
    build_within(
        index,
        members,
        types,
        Limits::default(),
        &Budget::new(DEFAULT_STEPS),
    )
}
pub fn build_within(
    index: &Index<'_>,
    members: &Members<'_>,
    types: &Types,
    limits: Limits,
    budget: &Budget,
) -> Result<Exposure, Error> {
    let work = Work { limits, budget };
    work.spend(0, None)?;
    let mut count = 0usize;
    for source in 0..index.sources() {
        count = work.reserve(
            count,
            index.document(source).expect("Quelle").len(),
            limits.source_nodes,
            Limit::SourceNodes,
            None,
        )?;
    }
    work.reserve(
        0,
        types.globals().len(),
        limits.names.min(u32::MAX as usize),
        Limit::Names,
        None,
    )?;
    work.reserve(0, 1, limits.sets, Limit::Sets, None)?;
    let mut result = Exposure {
        names: Vec::new(),
        sets: vec![None],
        definitions: BTreeMap::new(),
        members: BTreeMap::new(),
        includes: BTreeMap::new(),
        references: 0,
        links: 0,
    };
    for (name, _) in types.globals() {
        work.spend(1 + name.len() as u64, None)?;
        result.names.push(name.to_owned());
    }
    let annotations = syntax::collect(index, types, &mut result, &work)?;
    check::check(index, members, types, &mut result, annotations, &work)?;
    Ok(result)
}
struct Entry {
    set: SetId,
    location: Location,
}
struct Work<'b> {
    limits: Limits,
    budget: &'b Budget,
}
impl Work<'_> {
    fn spend(&self, steps: u64, at: Option<&Location>) -> Result<(), Error> {
        if self.budget.spend(steps) {
            Ok(())
        } else {
            Err(error(
                ErrorKind::Exhausted(self.budget.exhausted().expect("Quote")),
                at,
            ))
        }
    }
    fn reserve(
        &self,
        current: usize,
        additional: usize,
        cap: usize,
        limit: Limit,
        at: Option<&Location>,
    ) -> Result<usize, Error> {
        self.spend(1, at)?;
        current
            .checked_add(additional)
            .filter(|&n| n <= cap)
            .ok_or_else(|| error(ErrorKind::Limit(limit), at))
    }
}
fn error(kind: ErrorKind, at: Option<&Location>) -> Error {
    Error {
        kind,
        location: at.cloned(),
    }
}
fn production(document: &Document<'_>, id: NodeId) -> Option<&'static str> {
    if let NodeKind::Production(name) = document.node(id).expect("Knoten").kind {
        Some(name)
    } else {
        None
    }
}
fn child(document: &Document<'_>, id: NodeId, name: &str) -> Option<NodeId> {
    document
        .children(id)
        .find(|&id| production(document, id) == Some(name))
}
fn location(document: &Document<'_>, source: usize, id: NodeId) -> Location {
    Location {
        source,
        node: Some(id),
        span: document.node(id).expect("Knoten").span.clone(),
    }
}
fn equal(
    plan: &Exposure,
    a: SetId,
    b: SetId,
    work: &Work<'_>,
    at: &Location,
) -> Result<bool, Error> {
    work.spend(1, Some(at))?;
    if a == b {
        return Ok(true);
    }
    let (Some(a), Some(b)) = (&plan.sets[a.0], &plan.sets[b.0]) else {
        return Ok(false);
    };
    work.spend((a.len() + b.len()) as u64, Some(at))?;
    Ok(a == b)
}
fn subset(
    plan: &Exposure,
    a: SetId,
    b: SetId,
    work: &Work<'_>,
    at: &Location,
    kind: ErrorKind,
) -> Result<(), Error> {
    work.spend(1, Some(at))?;
    let Some(b) = &plan.sets[b.0] else {
        return Ok(());
    };
    let Some(a) = &plan.sets[a.0] else {
        return Err(error(kind, Some(at)));
    };
    for id in a {
        work.spend(1, Some(at))?;
        if b.binary_search(id).is_err() {
            return Err(error(kind, Some(at)));
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests;
