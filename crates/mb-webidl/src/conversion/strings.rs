//! WebIDL §js-DOMString, §js-ByteString und §js-USVString nach erfolgtem ToString.
//!
//! LegacyNullToEmptyString muss der Host vor ToString behandeln. Die Rückgabe
//! enthält die UTF-16-Codeeinheiten der IDL-Zeichenkette und ihrer JS-Darstellung.

use crate::types::StringType;
use mb_base::{Budget, DomString, Exhausted};

pub const DEFAULT_UNITS: usize = 1_048_576;
pub const DEFAULT_STEPS: u64 = 2_097_153;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Limit,
    Exhausted(Exhausted),
    /// Erste nicht als Byte darstellbare UTF-16-Codeeinheit.
    TypeError {
        unit: usize,
    },
}

fn spend(budget: &Budget, steps: u64) -> Result<(), Error> {
    if budget.spend(steps) {
        Ok(())
    } else {
        Err(Error::Exhausted(budget.exhausted().expect("Quote")))
    }
}

pub fn from_dom_string(input: &DomString, target: StringType) -> Result<DomString, Error> {
    from_dom_string_within(input, target, DEFAULT_UNITS, &Budget::new(DEFAULT_STEPS))
}

/// Ein Eingangsschritt und zwei Schritte je konsumierter Codeeinheit decken
/// lineares Lesen/Kopieren einschließlich einer Latin-1/UTF-16-Erweiterung ab.
/// Die logische Ausgabe wird nie länger als die zuvor begrenzte Eingabe.
pub fn from_dom_string_within(
    input: &DomString,
    target: StringType,
    maximum_units: usize,
    budget: &Budget,
) -> Result<DomString, Error> {
    spend(budget, 1)?;
    if input.len() > maximum_units {
        return Err(Error::Limit);
    }
    let mut output = DomString::new();
    let mut units = input.code_units().enumerate().peekable();
    while let Some((position, unit)) = units.next() {
        spend(budget, 2)?;
        match target {
            StringType::DOMString => output.push_code_unit(unit),
            StringType::ByteString => {
                if u8::try_from(unit).is_err() {
                    return Err(Error::TypeError { unit: position });
                }
                output.push_code_unit(unit);
            }
            StringType::USVString => {
                if (0xd800..=0xdbff).contains(&unit)
                    && units
                        .peek()
                        .is_some_and(|(_, next)| (0xdc00..=0xdfff).contains(next))
                {
                    let (_, low) = units.next().expect("geprüftes Surrogatpaar");
                    spend(budget, 2)?;
                    output.push_code_unit(unit);
                    output.push_code_unit(low);
                } else if (0xd800..=0xdfff).contains(&unit) {
                    output.push_code_unit(0xfffd);
                } else {
                    output.push_code_unit(unit);
                }
            }
        }
    }
    Ok(output)
}

#[cfg(test)]
mod tests;
