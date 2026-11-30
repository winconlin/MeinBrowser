//! Deklarierte Extended Attributes mit Originalpositionen und geliehenen Namen.
//! Formen sind keine Anbringungs-, Exposure- oder Binding-Freigabe. Unbekannte
//! Attribute bleiben opaque und scheitern am ausdrücklichen require_known.
use crate::index::{Index, Location};
use crate::lexer::Kind as TokenKind;
use crate::parser::{Document, Kind, NodeId};
pub use mb_base::{Budget, Cancel, Exhausted};
use std::collections::BTreeMap;
mod read;
pub const DEFAULT_STEPS: u64 = 5_000_000;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub source_nodes: usize,
    pub lists: usize,
    pub attributes: usize,
    /// Gespeicherte RHS-Namen; Quellbytes werden nicht kopiert.
    pub names: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            source_nodes: 1_000_000,
            lists: 200_000,
            attributes: 400_000,
            names: 400_000,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limit {
    SourceNodes,
    Lists,
    Attributes,
    Names,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    Limit(Limit),
    Exhausted(Exhausted),
    Form,
    UnknownAttribute,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub kind: ErrorKind,
    pub location: Option<Location>,
}
/// Die 25 Extended Attributes im gelesenen WebIDL-Standard, keine fremden
/// Erweiterungen wie CEReactions, Reflect oder HTMLConstructor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Known {
    AllowResizable,
    AllowShared,
    Clamp,
    CrossOriginIsolated,
    Default,
    EnforceRange,
    Exposed,
    Global,
    NewObject,
    PutForwards,
    Replaceable,
    SameObject,
    SecureContext,
    Unscopable,
    LegacyFactoryFunction,
    LegacyLenientSetter,
    LegacyLenientThis,
    LegacyNamespace,
    LegacyNoInterfaceObject,
    LegacyNullToEmptyString,
    LegacyOverrideBuiltIns,
    LegacyTreatNonObjectAsNull,
    LegacyUnenumerableNamedProperties,
    LegacyUnforgeable,
    LegacyWindowAlias,
}
impl Known {
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "AllowResizable" => Self::AllowResizable,
            "AllowShared" => Self::AllowShared,
            "Clamp" => Self::Clamp,
            "CrossOriginIsolated" => Self::CrossOriginIsolated,
            "Default" => Self::Default,
            "EnforceRange" => Self::EnforceRange,
            "Exposed" => Self::Exposed,
            "Global" => Self::Global,
            "NewObject" => Self::NewObject,
            "PutForwards" => Self::PutForwards,
            "Replaceable" => Self::Replaceable,
            "SameObject" => Self::SameObject,
            "SecureContext" => Self::SecureContext,
            "Unscopable" => Self::Unscopable,
            "LegacyFactoryFunction" => Self::LegacyFactoryFunction,
            "LegacyLenientSetter" => Self::LegacyLenientSetter,
            "LegacyLenientThis" => Self::LegacyLenientThis,
            "LegacyNamespace" => Self::LegacyNamespace,
            "LegacyNoInterfaceObject" => Self::LegacyNoInterfaceObject,
            "LegacyNullToEmptyString" => Self::LegacyNullToEmptyString,
            "LegacyOverrideBuiltIns" => Self::LegacyOverrideBuiltIns,
            "LegacyTreatNonObjectAsNull" => Self::LegacyTreatNonObjectAsNull,
            "LegacyUnenumerableNamedProperties" => Self::LegacyUnenumerableNamedProperties,
            "LegacyUnforgeable" => Self::LegacyUnforgeable,
            "LegacyWindowAlias" => Self::LegacyWindowAlias,
            _ => return None,
        })
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value<'s> {
    Marker,
    Identifier(&'s str),
    Identifiers(Vec<&'s str>),
    Wildcard,
    /// Argumente stehen bereits typisiert in Members::factories. Die Location
    /// des Attributes verknüpft beide Modelle ohne weitere Argumentkopien.
    Factory(&'s str),
    Opaque,
}
#[derive(Clone, Debug)]
pub struct Attribute<'s> {
    pub name: &'s str,
    pub known: Option<Known>,
    pub value: Value<'s>,
    pub location: Location,
}
#[derive(Debug)]
pub struct List<'s> {
    pub location: Location,
    pub attributes: Vec<Attribute<'s>>,
}
#[derive(Debug)]
pub struct Metadata<'s> {
    lists: BTreeMap<(usize, NodeId), List<'s>>,
    attributes: usize,
    unknown: usize,
    first_unknown: Option<Location>,
}
impl<'s> Metadata<'s> {
    pub fn lists(&self) -> impl ExactSizeIterator<Item = &List<'s>> {
        self.lists.values()
    }
    pub fn at(&self, source: usize, list: NodeId) -> Option<&List<'s>> {
        self.lists.get(&(source, list))
    }
    pub fn attribute_count(&self) -> usize {
        self.attributes
    }
    pub fn unknown_count(&self) -> usize {
        self.unknown
    }
    /// Prüft ausschließlich den unterstützten Namensumfang. Auch bei Erfolg
    /// sind Types, Exposure, Overloads und spätere Binding-Regeln erforderlich.
    pub fn require_known(&self) -> Result<(), Error> {
        if let Some(location) = &self.first_unknown {
            return Err(error(ErrorKind::UnknownAttribute, Some(location)));
        }
        Ok(())
    }
    pub fn unknown(&self) -> impl Iterator<Item = &Attribute<'s>> {
        self.lists()
            .flat_map(|l| &l.attributes)
            .filter(|a| a.known.is_none())
    }
}
pub fn collect<'s>(index: &Index<'s>) -> Result<Metadata<'s>, Error> {
    collect_within(index, Limits::default(), &Budget::new(DEFAULT_STEPS))
}
pub fn collect_within<'s>(
    index: &Index<'s>,
    limits: Limits,
    budget: &Budget,
) -> Result<Metadata<'s>, Error> {
    read::collect(index, limits, budget)
}
fn error(kind: ErrorKind, at: Option<&Location>) -> Error {
    Error {
        kind,
        location: at.cloned(),
    }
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
#[cfg(test)]
mod tests;
