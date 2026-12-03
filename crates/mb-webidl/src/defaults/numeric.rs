//! Additiver Default-Einstieg mit Float-/bigint-Werten und gemeinsamen Quoten.
//! Der bisherige skalare Einstieg behält seinen Fähigkeitsumfang.
use super::{Error, ErrorKind, Input, Literal, Selected, Unsupported, Work};
use crate::{
    conversion::literals::{bigint, floating},
    index::{Index, Location},
    members::Members,
    types::{Atom, Kind, Primitive, TypeId, Types},
};
use mb_base::Budget;

pub const DEFAULT_STEPS: u64 = 20_000_000;
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub scalar: super::Limits,
    pub integer_words: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            scalar: super::Limits::default(),
            integer_words: 1024,
        }
    }
}
#[derive(Debug, PartialEq, Eq)]
pub enum Value<'s> {
    Scalar(super::Value<'s>),
    Float {
        declared: TypeId,
        selected: TypeId,
        value: floating::Value,
    },
    BigInt {
        declared: TypeId,
        selected: TypeId,
        value: bigint::Value,
    },
}
impl Value<'_> {
    pub fn declared(&self) -> TypeId {
        match self {
            Self::Scalar(v) => v.declared,
            Self::Float { declared, .. } | Self::BigInt { declared, .. } => *declared,
        }
    }
    pub fn selected(&self) -> TypeId {
        match self {
            Self::Scalar(v) => v.selected,
            Self::Float { selected, .. } | Self::BigInt { selected, .. } => *selected,
        }
    }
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
    match super::materialize_within(index, members, types, input, limits.scalar, budget) {
        Ok(value) => return Ok(Value::Scalar(value)),
        Err(Error {
            kind: ErrorKind::Unsupported(Unsupported::Float | Unsupported::BigInt),
            ..
        }) => {}
        Err(e) => return Err(e),
    }
    // Zwei einzeln begrenzte Modellpässe, aber dieselbe Gesamtquote.
    let at = Location {
        source: input.source,
        node: Some(input.node),
        span: index
            .document(input.source)
            .and_then(|d| d.node(input.node))
            .map_or(0..0, |n| n.span.clone()),
    };
    let mut work = Work {
        limits: limits.scalar,
        budget,
        visits: 0,
        at,
    };
    work.spend(1)?;
    let literal = super::literal(index, input, &mut work)?;
    let (selected, which) = super::select(index, types, input.ty, literal, &mut work)?;
    let declared = input.ty;
    let result = match (which, literal) {
        (Selected::Unsupported(Unsupported::BigInt), Literal::Integer(raw)) => Value::BigInt {
            declared,
            selected,
            value: bigint::parse_within(
                raw,
                bigint::Limits {
                    bytes: limits.scalar.literal_bytes,
                    limbs: limits.integer_words,
                },
                budget,
            )
            .map_err(|e| work.kernel(e))?,
        },
        (
            Selected::Unsupported(Unsupported::Float),
            Literal::Decimal(raw) | Literal::Special(raw),
        ) => {
            let Some(Kind::Atom(Atom::Primitive(primitive))) = types.get(selected).map(|t| t.kind)
            else {
                return Err(work.error(ErrorKind::Schema));
            };
            let target = match primitive {
                Primitive::Float => floating::Target::Float,
                Primitive::UnrestrictedFloat => floating::Target::UnrestrictedFloat,
                Primitive::Double => floating::Target::Double,
                Primitive::UnrestrictedDouble => floating::Target::UnrestrictedDouble,
                _ => return Err(work.error(ErrorKind::Schema)),
            };
            Value::Float {
                declared,
                selected,
                value: floating::parse_within(raw, target, limits.scalar.literal_bytes, budget)
                    .map_err(|e| work.kernel(e))?,
            }
        }
        (Selected::Unsupported(Unsupported::Float), Literal::Integer(_)) => {
            return Err(work.error(ErrorKind::Unsupported(Unsupported::FloatInteger)));
        }
        _ => return Err(work.error(ErrorKind::Schema)),
    };
    work.spend(0)?;
    Ok(result)
}
#[cfg(test)]
mod tests;
