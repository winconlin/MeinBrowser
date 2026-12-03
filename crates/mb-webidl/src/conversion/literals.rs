//! IDL-Literalwerte: exakte Ganzzahlen und String-Defaults ohne JS-Aufrufe.
//! WHATWG WebIDL: §idl-const, §string-literal und die jeweiligen Tokenregeln.
use super::numeric::{Integer, IntegerType};
use mb_base::{Budget, Exhausted};
mod text;
pub use text::{DEFAULT_STRING_STEPS, string, string_within};
pub mod bigint;
pub mod floating;

pub const DEFAULT_BYTES: usize = 4096;
pub const DEFAULT_STEPS: u64 = 8193;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Syntax,
    Range,
    Limit,
    Exhausted(Exhausted),
}
fn spend(budget: &Budget, steps: u64) -> Result<(), Error> {
    if budget.spend(steps) {
        Ok(())
    } else {
        Err(Error::Exhausted(budget.exhausted().expect("Quote")))
    }
}
pub fn integer(raw: &str, target: IntegerType) -> Result<Integer, Error> {
    integer_within(raw, target, DEFAULT_BYTES, &Budget::new(DEFAULT_STEPS))
}
/// Genau ein vollständiges Integer-Token, ohne Leerraum oder Trimmen.
/// Ein Eingangsschritt, ein Schritt pro Eingabebyte und einer pro Ziffer.
/// Keine Allokation; Überlauf bleibt getrennt von lexikalisch ungültiger Syntax.
pub fn integer_within(
    raw: &str,
    target: IntegerType,
    maximum_bytes: usize,
    budget: &Budget,
) -> Result<Integer, Error> {
    spend(budget, 1)?;
    if raw.len() > maximum_bytes {
        return Err(Error::Limit);
    }
    spend(budget, u64::try_from(raw.len()).map_err(|_| Error::Limit)?)?;
    let negative = raw.starts_with('-');
    let unsigned = raw.strip_prefix('-').unwrap_or(raw);
    let (digits, radix) = if let Some(digits) = unsigned
        .strip_prefix("0x")
        .or_else(|| unsigned.strip_prefix("0X"))
    {
        (digits, 16)
    } else if unsigned.starts_with('0') {
        (unsigned, 8)
    } else {
        (unsigned, 10)
    };
    if digits.is_empty() {
        return Err(Error::Syntax);
    }
    let mut magnitude = Some(0_u64);
    for byte in digits.bytes() {
        spend(budget, 1)?;
        let digit = match byte {
            b'0'..=b'9' => u64::from(byte - b'0'),
            b'a'..=b'f' => u64::from(byte - b'a') + 10,
            b'A'..=b'F' => u64::from(byte - b'A') + 10,
            _ => return Err(Error::Syntax),
        };
        if digit >= radix {
            return Err(Error::Syntax);
        }
        magnitude = magnitude
            .and_then(|n| n.checked_mul(radix))
            .and_then(|n| n.checked_add(digit));
    }
    let magnitude = magnitude.ok_or(Error::Range)?;
    let (bits, signed) = target.shape();
    let maximum = if signed {
        (1_u64 << (bits - 1)) - u64::from(!negative)
    } else if bits == 64 {
        u64::MAX
    } else {
        (1_u64 << bits) - 1
    };
    if magnitude > maximum || negative && !signed && magnitude != 0 {
        return Err(Error::Range);
    }
    if signed {
        let n = if negative {
            -i128::from(magnitude)
        } else {
            i128::from(magnitude)
        };
        Ok(Integer::Signed(i64::try_from(n).map_err(|_| Error::Range)?))
    } else {
        Ok(Integer::Unsigned(magnitude))
    }
}
#[cfg(test)]
mod tests;
