//! Dezimal-/Spezialwerte nach WebIDL §decimal-token-value/§idl-constants.
//! Integer-Tokens gehören ausdrücklich nicht zu diesem Einstiegsumfang.
use super::{DEFAULT_BYTES, Error, spend};
use crate::lexer::{Kind, Lexer};
use mb_base::Budget;

pub const DEFAULT_STEPS: u64 = 4096 * 4096 + 3 * 4096 + 1;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Float,
    UnrestrictedFloat,
    Double,
    UnrestrictedDouble,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bits {
    Single(u32),
    Double(u64),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Value {
    pub target: Target,
    /// Bits erhalten negative Null und die vorgeschriebenen NaN-Muster.
    pub bits: Bits,
}
pub fn parse(raw: &str, target: Target) -> Result<Value, Error> {
    parse_within(raw, target, DEFAULT_BYTES, &Budget::new(DEFAULT_STEPS))
}
/// Genau ein Decimal-Token oder Infinity/-Infinity/NaN, ohne Trimmen.
/// Eine quadratische Vorabquote deckt auch die Standard-Zahlenkonversion ab.
pub fn parse_within(
    raw: &str,
    target: Target,
    maximum_bytes: usize,
    budget: &Budget,
) -> Result<Value, Error> {
    spend(budget, 1)?;
    if raw.len() > maximum_bytes {
        return Err(Error::Limit);
    }
    let n = u64::try_from(raw.len()).map_err(|_| Error::Limit)?;
    spend(budget, n.checked_mul(2).ok_or(Error::Limit)?)?;
    let special = matches!(raw, "Infinity" | "-Infinity" | "NaN");
    if !special {
        let token = Lexer::new(raw).next_token();
        if token.kind != Kind::Decimal || token.span != (0..raw.len()) {
            return Err(Error::Syntax);
        }
    }
    let unrestricted = matches!(
        target,
        Target::UnrestrictedFloat | Target::UnrestrictedDouble
    );
    if special && !unrestricted {
        return Err(Error::Range);
    }
    spend(
        budget,
        n.checked_mul(n)
            .and_then(|v| v.checked_add(n))
            .ok_or(Error::Limit)?,
    )?;
    let bits = match target {
        Target::Float | Target::UnrestrictedFloat => {
            let value = match raw {
                "NaN" => f32::from_bits(0x7fc0_0000),
                "Infinity" => f32::INFINITY,
                "-Infinity" => f32::NEG_INFINITY,
                // Direkt Single: der Umweg über Double könnte zweimal runden.
                _ => raw.parse::<f32>().map_err(|_| Error::Syntax)?,
            };
            if !unrestricted && !value.is_finite() {
                return Err(Error::Range);
            }
            Bits::Single(value.to_bits())
        }
        Target::Double | Target::UnrestrictedDouble => {
            let value = match raw {
                "NaN" => f64::from_bits(0x7ff8_0000_0000_0000),
                "Infinity" => f64::INFINITY,
                "-Infinity" => f64::NEG_INFINITY,
                _ => raw.parse::<f64>().map_err(|_| Error::Syntax)?,
            };
            if !unrestricted && !value.is_finite() {
                return Err(Error::Range);
            }
            Bits::Double(value.to_bits())
        }
    };
    spend(budget, 0)?;
    Ok(Value { target, bits })
}
#[cfg(test)]
mod tests;
