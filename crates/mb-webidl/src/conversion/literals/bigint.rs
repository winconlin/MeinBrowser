//! Mathematische Integer-Tokens für WebIDL-bigint, ohne JS-Arithmetik.
//! Vorzeichen/Betrag bleiben exakt; Null hat kein negatives Vorzeichen.
use super::{Error, spend};
use mb_base::Budget;

pub const DEFAULT_STEPS: u64 = 1 + 4096 * (3 + 2 * 1024);
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub bytes: usize,
    pub limbs: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            bytes: 4096,
            limbs: 1024,
        }
    }
}
#[derive(Debug, PartialEq, Eq)]
pub struct Value {
    negative: bool,
    limbs: Vec<u32>,
}
impl Value {
    pub fn is_negative(&self) -> bool {
        self.negative
    }
    /// Betrag in Basis 2^32, niederwertige Wörter zuerst; Null ist leer.
    pub fn limbs(&self) -> &[u32] {
        &self.limbs
    }
}
fn digit(byte: u8, radix: u64) -> Option<u64> {
    let value = match byte {
        b'0'..=b'9' => u64::from(byte - b'0'),
        b'a'..=b'f' => u64::from(byte - b'a') + 10,
        b'A'..=b'F' => u64::from(byte - b'A') + 10,
        _ => return None,
    };
    (value < radix).then_some(value)
}
pub fn parse(raw: &str) -> Result<Value, Error> {
    parse_within(raw, Limits::default(), &Budget::new(DEFAULT_STEPS))
}
pub fn parse_within(raw: &str, limits: Limits, budget: &Budget) -> Result<Value, Error> {
    spend(budget, 1)?;
    if raw.len() > limits.bytes {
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
    // Vollständige Syntaxprüfung vor Ausgabe, auch bei späterem Größenabbruch.
    if digits.is_empty() || !digits.bytes().all(|b| digit(b, radix).is_some()) {
        return Err(Error::Syntax);
    }
    let mut limbs = Vec::new();
    for byte in digits.bytes() {
        spend(budget, 1)?;
        let mut carry = digit(byte, radix).ok_or(Error::Syntax)?;
        for limb in &mut limbs {
            spend(budget, 2)?;
            let wide = u64::from(*limb)
                .checked_mul(radix)
                .and_then(|n| n.checked_add(carry))
                .ok_or(Error::Limit)?;
            *limb = u32::try_from(wide & u64::from(u32::MAX)).map_err(|_| Error::Limit)?;
            carry = wide >> 32;
        }
        if carry != 0 {
            spend(budget, 1)?;
            if limbs.len() >= limits.limbs {
                return Err(Error::Limit);
            }
            limbs.push(u32::try_from(carry).map_err(|_| Error::Limit)?);
        }
    }
    spend(budget, 0)?;
    Ok(Value {
        negative: negative && !limbs.is_empty(),
        limbs,
    })
}
#[cfg(test)]
mod tests;
