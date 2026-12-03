//! Typisierte deklarative Defaults/Konstanten, ohne JavaScript-Aufrufe.
//! Index, Members, Types und lokale IDs müssen aus demselben Aufbau stammen.
use crate::conversion::{
    literals,
    numeric::{Integer, IntegerType},
};
use crate::{
    index::{DefinitionId, DefinitionKind, Index, Location},
    lexer,
    members::{self, Members},
    parser::{Kind as NodeKind, NodeId},
    types::{Atom, Generic, Kind as TypeKind, Primitive, StringType, TypeId, Types},
};
use mb_base::{Budget, DomString, Exhausted};

pub mod numeric;
pub mod tree;

pub const DEFAULT_STEPS: u64 = 2_000_000;
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub literal_bytes: usize,
    pub visits: usize,
    pub pending: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            literal_bytes: 4096,
            visits: 200_000,
            pending: 4096,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limit {
    LiteralBytes,
    Visits,
    Pending,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unsupported {
    Any,
    BigInt,
    Float,
    Dictionary(DefinitionId),
    FloatInteger,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    Schema,
    Incompatible,
    Ambiguous,
    Limit(Limit),
    Exhausted(Exhausted),
    Literal(literals::Error),
    Unsupported(Unsupported),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub kind: ErrorKind,
    pub location: Location,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Input {
    pub source: usize,
    pub node: NodeId,
    pub ty: TypeId,
}
impl Input {
    pub fn argument(types: &Types, arg: &members::Argument<'_>) -> Option<Self> {
        Some(Self {
            source: arg.identifier.location.source,
            node: arg.default?,
            ty: types.at(arg.identifier.location.source, arg.ty)?,
        })
    }
    pub fn member(types: &Types, member: &members::Member<'_>) -> Option<Self> {
        Some(Self {
            source: member.location.source,
            node: member.default.or(member.constant)?,
            ty: types.at(member.location.source, member.types[0]?)?,
        })
    }
}
#[derive(Debug, PartialEq, Eq)]
pub enum Kind<'s> {
    Boolean(bool),
    Null,
    Undefined,
    Integer(IntegerType, Integer),
    String(StringType, DomString),
    Enumeration {
        definition: DefinitionId,
        value: &'s str,
    },
    EmptySequence {
        element: TypeId,
    },
}
#[derive(Debug, PartialEq, Eq)]
pub struct Value<'s> {
    pub declared: TypeId,
    pub selected: TypeId,
    pub kind: Kind<'s>,
}
struct Work<'a> {
    limits: Limits,
    budget: &'a Budget,
    visits: usize,
    at: Location,
}
impl Work<'_> {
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
        if self.visits >= self.limits.visits {
            return Err(self.error(ErrorKind::Limit(Limit::Visits)));
        }
        self.visits = self
            .visits
            .checked_add(1)
            .ok_or_else(|| self.error(ErrorKind::Limit(Limit::Visits)))?;
        Ok(())
    }
    fn push<T>(&self, pending: &mut Vec<T>, value: T) -> Result<(), Error> {
        self.spend(1)?;
        if pending.len() >= self.limits.pending {
            return Err(self.error(ErrorKind::Limit(Limit::Pending)));
        }
        pending.push(value);
        Ok(())
    }
    fn kernel(&self, e: literals::Error) -> Error {
        self.error(match e {
            literals::Error::Exhausted(e) => ErrorKind::Exhausted(e),
            other => ErrorKind::Literal(other),
        })
    }
}
#[derive(Clone, Copy)]
enum Literal<'s> {
    Boolean(bool),
    Null,
    Undefined,
    Integer(&'s str),
    Decimal(&'s str),
    Special(&'s str),
    String(&'s str),
    Sequence,
    Dictionary,
}
fn literal<'s>(index: &Index<'s>, input: Input, w: &mut Work<'_>) -> Result<Literal<'s>, Error> {
    let doc = index
        .document(input.source)
        .ok_or_else(|| w.error(ErrorKind::Schema))?;
    if !matches!(
        doc.node(input.node).map(|n| n.kind),
        Some(NodeKind::Production("DefaultValue" | "ConstValue"))
    ) {
        return Err(w.error(ErrorKind::Schema));
    }
    let mut pending = Vec::new();
    w.push(&mut pending, input.node)?;
    let mut tokens = Vec::new();
    while let Some(node) = pending.pop() {
        w.visit()?;
        let n = doc.node(node).ok_or_else(|| w.error(ErrorKind::Schema))?;
        if let NodeKind::Token(kind) = n.kind {
            if tokens.len() >= 2 {
                return Err(w.error(ErrorKind::Schema));
            }
            let raw = doc.text(node).ok_or_else(|| w.error(ErrorKind::Schema))?;
            if raw.len() > w.limits.literal_bytes {
                return Err(w.error(ErrorKind::Limit(Limit::LiteralBytes)));
            }
            w.spend(
                u64::try_from(raw.len())
                    .map_err(|_| w.error(ErrorKind::Limit(Limit::LiteralBytes)))?,
            )?;
            tokens.push((kind, raw));
        } else {
            for child in doc.children(node).rev() {
                w.push(&mut pending, child)?;
            }
        }
    }
    match tokens.as_slice() {
        [(lexer::Kind::Integer, raw)] => Ok(Literal::Integer(raw)),
        [(lexer::Kind::Decimal, raw)] => Ok(Literal::Decimal(raw)),
        [(lexer::Kind::String, raw)] => Ok(Literal::String(raw)),
        [(_, "true")] => Ok(Literal::Boolean(true)),
        [(_, "false")] => Ok(Literal::Boolean(false)),
        [(_, "null")] => Ok(Literal::Null),
        [(_, "undefined")] => Ok(Literal::Undefined),
        [(_, raw @ ("Infinity" | "-Infinity" | "NaN"))] => Ok(Literal::Special(raw)),
        [(_, "["), (_, "]")] => Ok(Literal::Sequence),
        [(_, "{"), (_, "}")] => Ok(Literal::Dictionary),
        _ => Err(w.error(ErrorKind::Schema)),
    }
}
#[derive(Clone, Copy)]
enum Selected {
    Boolean,
    Null,
    Undefined,
    Integer(IntegerType),
    String(StringType),
    Enum(DefinitionId),
    Sequence,
    Unsupported(Unsupported),
}
fn primitive(p: Primitive, value: Literal<'_>) -> Option<Selected> {
    let target = match p {
        Primitive::Byte => IntegerType::Byte,
        Primitive::Octet => IntegerType::Octet,
        Primitive::Short => IntegerType::Short,
        Primitive::UnsignedShort => IntegerType::UnsignedShort,
        Primitive::Long => IntegerType::Long,
        Primitive::UnsignedLong => IntegerType::UnsignedLong,
        Primitive::LongLong => IntegerType::LongLong,
        Primitive::UnsignedLongLong => IntegerType::UnsignedLongLong,
        Primitive::Boolean => {
            return matches!(value, Literal::Boolean(_)).then_some(Selected::Boolean);
        }
        Primitive::BigInt => {
            return matches!(value, Literal::Integer(_))
                .then_some(Selected::Unsupported(Unsupported::BigInt));
        }
        _ => {
            return matches!(
                value,
                Literal::Integer(_) | Literal::Decimal(_) | Literal::Special(_)
            )
            .then_some(Selected::Unsupported(Unsupported::Float));
        }
    };
    matches!(value, Literal::Integer(_)).then_some(Selected::Integer(target))
}
fn select(
    index: &Index<'_>,
    types: &Types,
    root: TypeId,
    value: Literal<'_>,
    w: &mut Work<'_>,
) -> Result<(TypeId, Selected), Error> {
    let mut pending = Vec::new();
    w.push(&mut pending, root)?;
    let mut chosen = None;
    while let Some(id) = pending.pop() {
        w.visit()?;
        let ty = types.get(id).ok_or_else(|| w.error(ErrorKind::Schema))?;
        let selected = match ty.kind {
            TypeKind::Atom(Atom::Any) => Some(Selected::Unsupported(Unsupported::Any)),
            TypeKind::Atom(Atom::Primitive(p)) => primitive(p, value),
            TypeKind::Atom(Atom::String(s)) => {
                matches!(value, Literal::String(_)).then_some(Selected::String(s))
            }
            TypeKind::Atom(Atom::Undefined) => {
                matches!(value, Literal::Undefined).then_some(Selected::Undefined)
            }
            TypeKind::Nullable if matches!(value, Literal::Null) => Some(Selected::Null),
            TypeKind::Nullable | TypeKind::Annotated { .. } | TypeKind::Union => {
                for child in types
                    .children(id)
                    .ok_or_else(|| w.error(ErrorKind::Schema))?
                {
                    w.push(&mut pending, *child)?;
                }
                None
            }
            TypeKind::Named(def) => {
                if let Some(alias) = types.typedef(def) {
                    w.push(&mut pending, alias)?;
                    None
                } else {
                    match index
                        .definition(def)
                        .ok_or_else(|| w.error(ErrorKind::Schema))?
                        .kind
                    {
                        DefinitionKind::Enum => {
                            matches!(value, Literal::String(_)).then_some(Selected::Enum(def))
                        }
                        DefinitionKind::Dictionary => matches!(value, Literal::Dictionary)
                            .then_some(Selected::Unsupported(Unsupported::Dictionary(def))),
                        _ => None,
                    }
                }
            }
            TypeKind::Generic(Generic::Sequence) => {
                matches!(value, Literal::Sequence).then_some(Selected::Sequence)
            }
            _ => None,
        };
        if let Some(selected) = selected {
            if chosen.is_some() {
                return Err(w.error(ErrorKind::Ambiguous));
            }
            chosen = Some((id, selected));
        }
    }
    chosen.ok_or_else(|| w.error(ErrorKind::Incompatible))
}
pub fn materialize<'s>(
    index: &Index<'s>,
    members: &Members<'s>,
    types: &Types,
    input: Input,
) -> Result<Value<'s>, Error> {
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
) -> Result<Value<'s>, Error> {
    let at = Location {
        source: input.source,
        node: Some(input.node),
        span: index
            .document(input.source)
            .and_then(|d| d.node(input.node))
            .map_or(0..0, |n| n.span.clone()),
    };
    let mut w = Work {
        limits,
        budget,
        visits: 0,
        at,
    };
    w.spend(1)?;
    let value = literal(index, input, &mut w)?;
    let (selected, target) = select(index, types, input.ty, value, &mut w)?;
    let kind = match (target, value) {
        (Selected::Boolean, Literal::Boolean(b)) => Kind::Boolean(b),
        (Selected::Null, Literal::Null) => Kind::Null,
        (Selected::Undefined, Literal::Undefined) => Kind::Undefined,
        (Selected::Integer(target), Literal::Integer(raw)) => Kind::Integer(
            target,
            literals::integer_within(raw, target, limits.literal_bytes, budget)
                .map_err(|e| w.kernel(e))?,
        ),
        (Selected::String(target), Literal::String(raw)) => Kind::String(
            target,
            literals::string_within(raw, target, limits.literal_bytes, budget)
                .map_err(|e| w.kernel(e))?,
        ),
        (Selected::Enum(definition), Literal::String(raw)) => {
            let inner = raw
                .get(1..raw.len().saturating_sub(1))
                .ok_or_else(|| w.error(ErrorKind::Schema))?;
            let mut found = None;
            for entry in members
                .values(definition)
                .ok_or_else(|| w.error(ErrorKind::Schema))?
            {
                w.visit()?;
                w.spend(
                    u64::try_from(inner.len().saturating_add(entry.value.len()))
                        .map_err(|_| w.error(ErrorKind::Limit(Limit::LiteralBytes)))?,
                )?;
                if entry.value == inner {
                    found = Some(entry.value);
                    break;
                }
            }
            Kind::Enumeration {
                definition,
                value: found.ok_or_else(|| w.error(ErrorKind::Incompatible))?,
            }
        }
        (Selected::Sequence, Literal::Sequence) => Kind::EmptySequence {
            element: *types
                .children(selected)
                .and_then(|c| c.first())
                .ok_or_else(|| w.error(ErrorKind::Schema))?,
        },
        (Selected::Unsupported(reason), _) => return Err(w.error(ErrorKind::Unsupported(reason))),
        _ => return Err(w.error(ErrorKind::Incompatible)),
    };
    w.spend(0)?;
    Ok(Value {
        declared: input.ty,
        selected,
        kind,
    })
}
#[cfg(test)]
mod tests;
