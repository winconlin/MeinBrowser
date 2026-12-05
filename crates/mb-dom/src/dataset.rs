//! Die Namen von `dataset` (HTML Standard, Abschnitt 3.2.6.6, *embedding
//! custom non-visible data with the data-* attributes*): Aus `data-foo-bar`
//! wird `fooBar` und zurück.

use mb_base::DomString;

use crate::{DomError, is_valid_attribute_local_name};

const HYPHEN: u16 = 0x2D;
const PREFIX: &str = "data-";

fn is_upper(unit: u16) -> bool {
    (0x41..=0x5A).contains(&unit)
}

fn is_lower(unit: u16) -> bool {
    (0x61..=0x7A).contains(&unit)
}

/// Der Name in `dataset` zu einem Attribut ohne Namensraum mit dem lokalen
/// Namen `local_name` (Schritte von *getting the DOMStringMap's name-value
/// pairs*): `None`, wenn er nicht mit `data-` beginnt oder große
/// ASCII-Buchstaben enthält. Ein `-` vor einem kleinen ASCII-Buchstaben
/// fällt weg, der Buchstabe wird groß.
pub fn property_name(local_name: &DomString) -> Option<DomString> {
    let units: Vec<u16> = local_name.code_units().collect();
    let rest = units.strip_prefix(PREFIX.encode_utf16().collect::<Vec<u16>>().as_slice())?;
    if units.iter().any(|&unit| is_upper(unit)) {
        return None;
    }
    let mut name = DomString::default();
    let mut index = 0;
    while let Some(&unit) = rest.get(index) {
        let next = rest.get(index.saturating_add(1)).copied();
        match next {
            Some(letter) if unit == HYPHEN && is_lower(letter) => {
                name.push_code_unit(letter.saturating_sub(0x20));
                index = index.saturating_add(2);
            }
            _ => {
                name.push_code_unit(unit);
                index = index.saturating_add(1);
            }
        }
    }
    Some(name)
}

/// Der lokale Name des Attributs zu `name`: vor jeden großen
/// ASCII-Buchstaben ein `-`, der Buchstabe klein, vorn `data-`. So suchen
/// der Getter und der Deleter.
pub fn attribute_name(name: &[u16]) -> DomString {
    let mut local_name = DomString::from(PREFIX);
    for &unit in name {
        if is_upper(unit) {
            local_name.push_code_unit(HYPHEN);
            local_name.push_code_unit(unit.saturating_add(0x20));
        } else {
            local_name.push_code_unit(unit);
        }
    }
    local_name
}

/// Der lokale Name für den Setter: Ein `-` vor einem kleinen
/// ASCII-Buchstaben ist ein `SyntaxError`, ein Ergebnis, das kein *valid
/// attribute local name* ist, ein `InvalidCharacterError`.
pub fn checked_attribute_name(name: &[u16]) -> Result<DomString, DomError> {
    if !round_trips(name) {
        return Err(DomError::Syntax);
    }
    let local_name = attribute_name(name);
    let units: Vec<u16> = local_name.code_units().collect();
    if !is_valid_attribute_local_name(&units) {
        return Err(DomError::InvalidCharacter);
    }
    Ok(local_name)
}

/// Ob `name` ein Name ist, den ein Attribut mit dem lokalen Namen
/// [`attribute_name`]`(name)` in `dataset` hätte; sonst gibt es ihn dort
/// nicht, auch wenn das Attribut da ist (etwa `foo-bar` zu `data-foo-bar`,
/// dessen Name `fooBar` ist). Das ist genau dann so, wenn kein `-` vor
/// einem kleinen ASCII-Buchstaben steht: Nur so ein Paar schreibt
/// [`property_name`] anders zurück.
pub fn round_trips(name: &[u16]) -> bool {
    !name
        .windows(2)
        .any(|pair| pair[0] == HYPHEN && is_lower(pair[1]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn units(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    fn property(local_name: &str) -> Option<String> {
        property_name(&DomString::from(local_name)).map(|name| name.to_string_lossy())
    }

    #[test]
    fn attribute_names_become_property_names() {
        assert_eq!(property("data-foo"), Some("foo".to_owned()));
        assert_eq!(property("data-foo-bar"), Some("fooBar".to_owned()));
        assert_eq!(property("data--foo"), Some("Foo".to_owned()));
        assert_eq!(property("data-foo--bar"), Some("foo-Bar".to_owned()));
        assert_eq!(property("data-foo-"), Some("foo-".to_owned()));
        assert_eq!(property("data-foo-1"), Some("foo-1".to_owned()));
        assert_eq!(property("data-"), Some(String::new()));
        assert_eq!(property("data-Foo"), None);
        assert_eq!(property("DATA-foo"), None);
        assert_eq!(property("datafoo"), None);
    }

    #[test]
    fn property_names_become_attribute_names() {
        assert_eq!(
            attribute_name(&units("fooBar")).to_string_lossy(),
            "data-foo-bar"
        );
        assert_eq!(attribute_name(&units("Foo")).to_string_lossy(), "data--foo");
        assert_eq!(
            checked_attribute_name(&units("foo-bar")),
            Err(DomError::Syntax)
        );
        assert_eq!(
            checked_attribute_name(&units("a b")),
            Err(DomError::InvalidCharacter)
        );
        assert_eq!(
            checked_attribute_name(&units("foo-1")).map(|name| name.to_string_lossy()),
            Ok("data-foo-1".to_owned())
        );
        assert!(round_trips(&units("fooBar")));
        assert!(round_trips(&units("Foo")));
        assert!(!round_trips(&units("foo-bar")));
        assert!(round_trips(&units("foo-")));
        // Die kurze Prüfung stimmt mit dem Weg hin und zurück überein.
        for name in [
            "a", "aB", "a-B", "a-b", "-", "--", "-a", "-A", "a--b", "a-1", "Ab-", "x-\u{e9}",
        ] {
            let name = units(name);
            let back = property_name(&attribute_name(&name));
            assert_eq!(
                round_trips(&name),
                back.is_some_and(|back| back.code_units().eq(name.iter().copied())),
                "{name:?}"
            );
        }
    }
}
