use super::{DEFAULT_BYTES, Error, spend};
use crate::types::StringType;
use mb_base::{Budget, DomString};

pub const DEFAULT_STRING_STEPS: u64 = 16_385;

/// Deklarativer Default eines eingebauten Stringtyps nach §string-literal.
/// Backslashes bleiben wörtlich. Die Quelle besteht bereits aus Skalarwerten.
pub fn string(raw: &str, target: StringType) -> Result<DomString, Error> {
    string_within(
        raw,
        target,
        DEFAULT_BYTES,
        &Budget::new(DEFAULT_STRING_STEPS),
    )
}
/// Eingabelänge vor Wachstum; logische Ausgabe höchstens so lang wie die
/// begrenzte Eingabe. Zwei Schritte pro Byte für Syntax/UTF-8 und zwei je
/// Codeeinheit für Ausgabe einschließlich einer Latin-1/UTF-16-Erweiterung.
pub fn string_within(
    raw: &str,
    target: StringType,
    maximum_bytes: usize,
    budget: &Budget,
) -> Result<DomString, Error> {
    spend(budget, 1)?;
    if raw.len() > maximum_bytes {
        return Err(Error::Limit);
    }
    let bytes = u64::try_from(raw.len()).map_err(|_| Error::Limit)?;
    spend(budget, bytes.checked_mul(2).ok_or(Error::Limit)?)?;
    let inner = raw
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .ok_or(Error::Syntax)?;
    if inner.contains('"') {
        return Err(Error::Syntax);
    }
    let mut result = DomString::new();
    for unit in inner.encode_utf16() {
        spend(budget, 2)?;
        if target == StringType::ByteString && u8::try_from(unit).is_err() {
            return Err(Error::Range);
        }
        result.push_code_unit(unit);
    }
    Ok(result)
}
#[cfg(test)]
mod tests;
