//! Typisierte Konvertierung nach WebIDL §js-type-mapping, Stand 296213a1.
//! Der Host hält gerootete Werte und führt ECMAScript-Operationen mit derselben
//! Quote aus. Dieses Modell bindet weder eine Engine noch DOM-Objekte an.
use super::{literals::floating::Bits, numeric as n, strings};
use crate::{
    index::{DefinitionId, DefinitionKind, Index, Location},
    members::Members,
    metadata::{Known, Metadata},
    types::{Atom, Kind as TypeKind, Primitive, StringType, TypeId, Types},
};
use mb_base::{Budget, DomString, Exhausted};

pub const DEFAULT_STEPS: u64 = 10_000_000;
#[derive(Clone, Copy)]
pub struct Schema<'a, 's> {
    pub index: &'a Index<'s>,
    pub members: &'a Members<'s>,
    pub types: &'a Types,
    pub metadata: &'a Metadata<'s>,
}
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub visits: usize,
    pub string_units: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            visits: 200_000,
            string_units: strings::DEFAULT_UNITS,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Undefined,
    Null,
    Boolean(bool),
    Number(u64),
    String,
    BigInt,
    Symbol,
    Object,
}
/// Value bleibt bis zum Verbrauch des Ergebnisses eine vom Host gerootete Kennung.
/// class/string/implements/to_boolean laufen ohne JavaScript oder Getter.
/// Veränderliche Aufrufe dürfen keine DOM-/Heap-Borrows halten und müssen auch
/// ihre eigene Arbeit/Allokation am übergebenen Budget begrenzen.
pub trait Host {
    type Value: Copy;
    type Error;
    fn class(&self, value: Self::Value) -> Class;
    fn string(&self, value: Self::Value) -> Option<&DomString>;
    fn implements(&self, value: Self::Value, interface: DefinitionId) -> bool;
    fn to_boolean(&self, value: Self::Value) -> bool;
    fn to_number(&mut self, value: Self::Value, budget: &Budget) -> Result<f64, Self::Error>;
    fn to_string(
        &mut self,
        value: Self::Value,
        budget: &Budget,
    ) -> Result<Self::Value, Self::Error>;
    fn to_bigint(
        &mut self,
        value: Self::Value,
        budget: &Budget,
    ) -> Result<Self::Value, Self::Error>;
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feature {
    Attribute,
    UnknownAttribute,
    Dictionary(DefinitionId),
    Union,
    Callback,
    Other,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limit {
    Visits,
    StringUnits,
}
#[derive(Debug, PartialEq, Eq)]
pub enum ErrorKind<E> {
    Host(E),
    TypeError,
    StringUnit(usize),
    Schema,
    Unsupported(Feature),
    Limit(Limit),
    Exhausted(Exhausted),
}
#[derive(Debug, PartialEq, Eq)]
pub struct Error<E> {
    pub kind: ErrorKind<E>,
    pub location: Option<Location>,
}
#[derive(Debug, PartialEq, Eq)]
pub enum Kind<V> {
    Undefined,
    Null,
    Boolean(bool),
    Integer(n::IntegerType, n::Integer),
    Float(Primitive, Bits),
    String(StringType, DomString),
    Enumeration {
        definition: DefinitionId,
        value: DomString,
    },
    BigInt(V),
    Symbol(V),
    Object(V),
    Interface {
        definition: DefinitionId,
        object: V,
    },
}
#[derive(Debug, PartialEq, Eq)]
pub struct Value<V> {
    declared: TypeId,
    selected: TypeId,
    kind: Kind<V>,
}
#[derive(Debug, PartialEq)]
pub enum Representation<'a, V> {
    Undefined,
    Null,
    Boolean(bool),
    Number(f64),
    String(&'a DomString),
    Reference(V),
}
impl<V: Copy> Value<V> {
    pub fn declared(&self) -> TypeId {
        self.declared
    }
    pub fn selected(&self) -> TypeId {
        self.selected
    }
    pub fn kind(&self) -> &Kind<V> {
        &self.kind
    }
    /// Reine JS-Repräsentation; Heap-Allokation und Realm bleiben beim Host.
    pub fn to_js(&self) -> Representation<'_, V> {
        match &self.kind {
            Kind::Undefined => Representation::Undefined,
            Kind::Null => Representation::Null,
            Kind::Boolean(v) => Representation::Boolean(*v),
            Kind::Integer(_, v) => Representation::Number(v.to_number()),
            Kind::Float(_, Bits::Single(v)) => {
                Representation::Number(n::float_to_number(f32::from_bits(*v)))
            }
            Kind::Float(_, Bits::Double(v)) => Representation::Number(f64::from_bits(*v)),
            Kind::String(_, v) | Kind::Enumeration { value: v, .. } => Representation::String(v),
            Kind::BigInt(v)
            | Kind::Symbol(v)
            | Kind::Object(v)
            | Kind::Interface { object: v, .. } => Representation::Reference(*v),
        }
    }
}
struct Work<'b> {
    limits: Limits,
    budget: &'b Budget,
    visits: usize,
    at: Option<Location>,
}
impl Work<'_> {
    fn error<E>(&self, kind: ErrorKind<E>) -> Error<E> {
        Error {
            kind,
            location: self.at.clone(),
        }
    }
    fn spend<E>(&self, n: u64) -> Result<(), Error<E>> {
        if self.budget.spend(n) {
            Ok(())
        } else {
            Err(self.error(ErrorKind::Exhausted(
                self.budget.exhausted().expect("Quote"),
            )))
        }
    }
    fn visit<E>(&mut self) -> Result<(), Error<E>> {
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
    fn text<E>(&self, v: &DomString, target: StringType) -> Result<DomString, Error<E>> {
        strings::from_dom_string_within(v, target, self.limits.string_units, self.budget).map_err(
            |e| {
                self.error(match e {
                    strings::Error::Limit => ErrorKind::Limit(Limit::StringUnits),
                    strings::Error::Exhausted(e) => ErrorKind::Exhausted(e),
                    strings::Error::TypeError { unit } => ErrorKind::StringUnit(unit),
                })
            },
        )
    }
}
struct Resolved {
    selected: TypeId,
    nullable: Option<TypeId>,
    kind: TypeKind,
    mode: n::IntegerMode,
    empty: bool,
}
fn resolve<E>(s: Schema<'_, '_>, root: TypeId, w: &mut Work<'_>) -> Result<Resolved, Error<E>> {
    let mut id = root;
    let mut nullable = None;
    let mut mode = n::IntegerMode::Normal;
    let mut empty = false;
    loop {
        w.visit()?;
        let ty = s.types.get(id).ok_or_else(|| w.error(ErrorKind::Schema))?;
        let flags = s
            .types
            .conversion_attributes(id)
            .ok_or_else(|| w.error(ErrorKind::Schema))?;
        if flags.allow_shared || flags.allow_resizable {
            return Err(w.error(ErrorKind::Unsupported(Feature::Attribute)));
        }
        if flags.clamp {
            mode = n::IntegerMode::Clamp;
        }
        if flags.enforce_range {
            if mode == n::IntegerMode::Clamp {
                return Err(w.error(ErrorKind::Schema));
            }
            mode = n::IntegerMode::EnforceRange;
        }
        empty |= flags.null_to_empty;
        match ty.kind {
            TypeKind::Named(def) if s.types.typedef(def).is_some() => {
                id = s
                    .types
                    .typedef(def)
                    .ok_or_else(|| w.error(ErrorKind::Schema))?;
            }
            TypeKind::Annotated { attributes } => {
                let list = s
                    .metadata
                    .at(ty.location.source, attributes)
                    .ok_or_else(|| w.error(ErrorKind::Schema))?;
                for a in &list.attributes {
                    w.visit()?;
                    let next = match a.known {
                        Some(Known::Clamp) => Some(n::IntegerMode::Clamp),
                        Some(Known::EnforceRange) => Some(n::IntegerMode::EnforceRange),
                        Some(Known::LegacyNullToEmptyString) => {
                            empty = true;
                            None
                        }
                        other => {
                            return Err(Error {
                                kind: ErrorKind::Unsupported(if other.is_none() {
                                    Feature::UnknownAttribute
                                } else {
                                    Feature::Attribute
                                }),
                                location: Some(a.location.clone()),
                            });
                        }
                    };
                    if let Some(next) = next {
                        if mode != n::IntegerMode::Normal && mode != next {
                            return Err(w.error(ErrorKind::Schema));
                        }
                        mode = next;
                    }
                }
                id = one(s.types, id, w)?;
            }
            TypeKind::Nullable => {
                nullable = Some(id);
                id = one(s.types, id, w)?;
            }
            kind => {
                return Ok(Resolved {
                    selected: id,
                    nullable,
                    kind,
                    mode,
                    empty,
                });
            }
        }
    }
}
fn one<E>(t: &Types, id: TypeId, w: &Work<'_>) -> Result<TypeId, Error<E>> {
    match t.children(id) {
        Some([id]) => Ok(*id),
        _ => Err(w.error(ErrorKind::Schema)),
    }
}
pub fn convert<H: Host>(
    s: Schema<'_, '_>,
    ty: TypeId,
    input: H::Value,
    host: &mut H,
) -> Result<Value<H::Value>, Error<H::Error>> {
    convert_within(
        s,
        ty,
        input,
        host,
        Limits::default(),
        &Budget::new(DEFAULT_STEPS),
    )
}
pub fn convert_within<H: Host>(
    s: Schema<'_, '_>,
    ty: TypeId,
    input: H::Value,
    host: &mut H,
    limits: Limits,
    budget: &Budget,
) -> Result<Value<H::Value>, Error<H::Error>> {
    let mut w = Work {
        limits,
        budget,
        visits: 0,
        at: s.types.get(ty).map(|t| t.location.clone()),
    };
    w.spend(1)?;
    if let Err(e) = s.metadata.require_known() {
        return Err(Error {
            kind: ErrorKind::Unsupported(Feature::UnknownAttribute),
            location: e.location,
        });
    }
    let r = resolve(s, ty, &mut w)?;
    // Fehlende zusammengesetzte Fähigkeiten werden auch für null nicht freigegeben.
    match r.kind {
        TypeKind::Union => return Err(w.error(ErrorKind::Unsupported(Feature::Union))),
        TypeKind::Generic(_) | TypeKind::Record(_) | TypeKind::Atom(Atom::Buffer(_)) => {
            return Err(w.error(ErrorKind::Unsupported(Feature::Other)));
        }
        TypeKind::Named(d) => match s.index.definition(d).map(|d| d.kind) {
            Some(DefinitionKind::Dictionary) => {
                return Err(w.error(ErrorKind::Unsupported(Feature::Dictionary(d))));
            }
            Some(DefinitionKind::Enum | DefinitionKind::Interface) => {}
            _ => return Err(w.error(ErrorKind::Unsupported(Feature::Callback))),
        },
        _ => {}
    }
    let class = host.class(input);
    let (selected, kind) = if let Some(nullable) = r
        .nullable
        .filter(|_| matches!(class, Class::Null | Class::Undefined))
    {
        if class == Class::Undefined && r.kind == TypeKind::Atom(Atom::Undefined) {
            (r.selected, Kind::Undefined)
        } else {
            (nullable, Kind::Null)
        }
    } else {
        let kind = match r.kind {
            TypeKind::Atom(Atom::Any) => match class {
                Class::Undefined => Kind::Undefined,
                Class::Null => Kind::Null,
                Class::Boolean(v) => Kind::Boolean(v),
                Class::Number(bits) => Kind::Float(
                    Primitive::UnrestrictedDouble,
                    Bits::Double(
                        n::unrestricted_double_from_number(f64::from_bits(bits)).to_bits(),
                    ),
                ),
                Class::String => Kind::String(
                    StringType::DOMString,
                    w.text(
                        host.string(input)
                            .ok_or_else(|| w.error(ErrorKind::Schema))?,
                        StringType::DOMString,
                    )?,
                ),
                Class::BigInt => Kind::BigInt(input),
                Class::Symbol => Kind::Symbol(input),
                Class::Object => Kind::Object(input),
            },
            TypeKind::Atom(Atom::Undefined) => Kind::Undefined,
            TypeKind::Atom(Atom::Object) if class == Class::Object => Kind::Object(input),
            TypeKind::Atom(Atom::Symbol) if class == Class::Symbol => Kind::Symbol(input),
            TypeKind::Atom(Atom::Primitive(Primitive::Boolean)) => {
                Kind::Boolean(host.to_boolean(input))
            }
            TypeKind::Atom(Atom::Primitive(Primitive::BigInt)) => {
                let value = if class == Class::BigInt {
                    input
                } else {
                    w.spend(1)?;
                    let value = host
                        .to_bigint(input, budget)
                        .map_err(|e| w.error(ErrorKind::Host(e)))?;
                    w.spend(0)?;
                    value
                };
                if host.class(value) != Class::BigInt {
                    return Err(w.error(ErrorKind::Schema));
                }
                Kind::BigInt(value)
            }
            TypeKind::Atom(Atom::Primitive(p)) => {
                let x = if let Class::Number(bits) = class {
                    f64::from_bits(bits)
                } else {
                    w.spend(1)?;
                    let x = host
                        .to_number(input, budget)
                        .map_err(|e| w.error(ErrorKind::Host(e)))?;
                    w.spend(0)?;
                    x
                };
                match p {
                    Primitive::Float => Kind::Float(
                        p,
                        Bits::Single(
                            n::float_from_number(x)
                                .map_err(|_| w.error(ErrorKind::TypeError))?
                                .to_bits(),
                        ),
                    ),
                    Primitive::UnrestrictedFloat => Kind::Float(
                        p,
                        Bits::Single(n::unrestricted_float_from_number(x).to_bits()),
                    ),
                    Primitive::Double => Kind::Float(
                        p,
                        Bits::Double(
                            n::double_from_number(x)
                                .map_err(|_| w.error(ErrorKind::TypeError))?
                                .to_bits(),
                        ),
                    ),
                    Primitive::UnrestrictedDouble => Kind::Float(
                        p,
                        Bits::Double(n::unrestricted_double_from_number(x).to_bits()),
                    ),
                    p => {
                        let target = match p {
                            Primitive::Byte => n::IntegerType::Byte,
                            Primitive::Octet => n::IntegerType::Octet,
                            Primitive::Short => n::IntegerType::Short,
                            Primitive::UnsignedShort => n::IntegerType::UnsignedShort,
                            Primitive::Long => n::IntegerType::Long,
                            Primitive::UnsignedLong => n::IntegerType::UnsignedLong,
                            Primitive::LongLong => n::IntegerType::LongLong,
                            Primitive::UnsignedLongLong => n::IntegerType::UnsignedLongLong,
                            _ => return Err(w.error(ErrorKind::Schema)),
                        };
                        Kind::Integer(
                            target,
                            n::integer_from_number(x, target, r.mode)
                                .map_err(|_| w.error(ErrorKind::TypeError))?,
                        )
                    }
                }
            }
            TypeKind::Atom(Atom::String(target)) => {
                let text = if class == Class::Null && r.empty {
                    DomString::new()
                } else {
                    let value = text_value(host, input, class, &w)?;
                    w.text(
                        host.string(value)
                            .ok_or_else(|| w.error(ErrorKind::Schema))?,
                        target,
                    )?
                };
                Kind::String(target, text)
            }
            TypeKind::Named(def)
                if s.index
                    .definition(def)
                    .is_some_and(|d| d.kind == DefinitionKind::Enum) =>
            {
                let value = text_value(host, input, class, &w)?;
                let text = host
                    .string(value)
                    .ok_or_else(|| w.error(ErrorKind::Schema))?;
                if text.len() > limits.string_units {
                    return Err(w.error(ErrorKind::Limit(Limit::StringUnits)));
                }
                let mut found = false;
                for entry in s
                    .members
                    .values(def)
                    .ok_or_else(|| w.error(ErrorKind::Schema))?
                {
                    w.visit()?;
                    w.spend(
                        u64::try_from(text.len().saturating_add(entry.value.len()))
                            .map_err(|_| w.error(ErrorKind::Limit(Limit::StringUnits)))?,
                    )?;
                    if text.code_units().eq(entry.value.encode_utf16()) {
                        found = true;
                        break;
                    }
                }
                if !found {
                    return Err(w.error(ErrorKind::TypeError));
                }
                Kind::Enumeration {
                    definition: def,
                    value: w.text(text, StringType::DOMString)?,
                }
            }
            TypeKind::Named(def) if class == Class::Object && host.implements(input, def) => {
                Kind::Interface {
                    definition: def,
                    object: input,
                }
            }
            _ => return Err(w.error(ErrorKind::TypeError)),
        };
        (r.selected, kind)
    };
    w.spend(0)?;
    Ok(Value {
        declared: ty,
        selected,
        kind,
    })
}
fn text_value<H: Host>(
    host: &mut H,
    input: H::Value,
    class: Class,
    w: &Work<'_>,
) -> Result<H::Value, Error<H::Error>> {
    if class == Class::String {
        return Ok(input);
    }
    w.spend(1)?;
    let result = host
        .to_string(input, w.budget)
        .map_err(|e| w.error(ErrorKind::Host(e)))?;
    w.spend(0)?;
    if host.class(result) != Class::String {
        return Err(w.error(ErrorKind::Schema));
    }
    Ok(result)
}
#[cfg(test)]
mod tests;
