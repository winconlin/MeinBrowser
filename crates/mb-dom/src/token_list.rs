//! Die Algorithmen von `DOMTokenList` (DOM Standard, Abschnitt 7.1) über
//! der Liste der Wörter eines Attributs.
//!
//! Die Liste (*token set*) entsteht mit [`token_set`] aus dem Wert des
//! Attributs (*ordered set parser*, DOM §2.3) als Ausschnitte des Werts,
//! ohne ein Wort zu kopieren; die Bindings rechnen sie bei jedem Zugriff
//! neu, so folgt sie dem Attribut ohne eigene Kopie. Nach einer Änderung
//! wird sie mit [`serialize`] wieder zum Wert.

use std::collections::BTreeSet;

use mb_base::DomString;

use crate::DomError;

/// Ob `unit` ASCII-Leerraum ist (Infra).
fn is_space(unit: u16) -> bool {
    matches!(unit, 0x09 | 0x0A | 0x0C | 0x0D | 0x20)
}

/// Die Wörter von `units`, getrennt durch ASCII-Leerraum, auch doppelte.
fn split(units: &[u16]) -> impl Iterator<Item = &[u16]> {
    units
        .split(|&unit| is_space(unit))
        .filter(|token| !token.is_empty())
}

/// Wie viele Wörter `units` hat, doppelte mitgezählt; so viel Arbeit
/// macht [`token_set`].
pub fn count_tokens(units: &[u16]) -> usize {
    split(units).count()
}

/// *ordered set parser*: die Wörter von `units` ohne doppelte, in ihrer
/// Reihenfolge.
pub fn token_set(units: &[u16]) -> Vec<&[u16]> {
    let mut seen = BTreeSet::new();
    split(units).filter(|token| seen.insert(*token)).collect()
}

/// Prüft ein Wort für `add`, `remove`, `toggle` und `replace`: leer ist ein
/// `SyntaxError`, ASCII-Leerraum ein `InvalidCharacterError`.
pub fn validate_token(token: &DomString) -> Result<(), DomError> {
    if token.is_empty() {
        return Err(DomError::Syntax);
    }
    if token.code_units().any(is_space) {
        return Err(DomError::InvalidCharacter);
    }
    Ok(())
}

/// Prüft beide Wörter für `replace`: erst ob eines leer ist
/// (`SyntaxError`), dann ob eines ASCII-Leerraum enthält
/// (`InvalidCharacterError`).
pub fn validate_replacement(token: &DomString, new_token: &DomString) -> Result<(), DomError> {
    if token.is_empty() || new_token.is_empty() {
        return Err(DomError::Syntax);
    }
    validate_token(token)?;
    validate_token(new_token)
}

/// *ordered set serializer* (DOM §2.3): die Wörter, mit Leerzeichen
/// verbunden.
pub fn serialize(tokens: &[DomString]) -> DomString {
    let mut value = DomString::default();
    for (index, token) in tokens.iter().enumerate() {
        if index > 0 {
            value.push_code_unit(0x20);
        }
        value.push_dom_string(token);
    }
    value
}

/// `add(tokens…)`: hängt jedes Wort an, das noch fehlt.
pub fn add(set: &mut Vec<DomString>, tokens: &[DomString]) {
    let mut present: BTreeSet<DomString> = set.iter().cloned().collect();
    for token in tokens {
        if present.insert(token.clone()) {
            set.push(token.clone());
        }
    }
}

/// `remove(tokens…)`: entfernt jedes der Wörter.
pub fn remove(set: &mut Vec<DomString>, tokens: &[DomString]) {
    let removed: BTreeSet<&DomString> = tokens.iter().collect();
    set.retain(|token| !removed.contains(token));
}

/// `replace(token, newToken)` mit *replace* für geordnete Mengen (Infra):
/// Ohne `token` bleibt die Liste und das Ergebnis ist `false`. Sonst tritt
/// `new_token` an die erste Stelle von `token` oder `new_token`, und
/// beide verschwinden von allen anderen Stellen.
pub fn replace(set: &mut Vec<DomString>, token: &DomString, new_token: &DomString) -> bool {
    if !set.contains(token) {
        return false;
    }
    let mut first = true;
    let mut result = Vec::with_capacity(set.len());
    for item in set.drain(..) {
        if item == *token || item == *new_token {
            if first {
                result.push(new_token.clone());
                first = false;
            }
        } else {
            result.push(item);
        }
    }
    *set = result;
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(text: &str) -> Vec<DomString> {
        let units: Vec<u16> = text.encode_utf16().collect();
        assert_eq!(count_tokens(&units), split(&units).count());
        token_set(&units)
            .into_iter()
            .map(DomString::from_code_units)
            .collect()
    }

    fn text(tokens: &[DomString]) -> String {
        serialize(tokens).to_string_lossy()
    }

    fn words(list: &[&str]) -> Vec<DomString> {
        list.iter().map(|word| DomString::from(*word)).collect()
    }

    #[test]
    fn tokens_are_validated() {
        assert_eq!(validate_token(&DomString::from("a")), Ok(()));
        assert_eq!(validate_token(&DomString::from("")), Err(DomError::Syntax));
        assert_eq!(
            validate_token(&DomString::from("a\u{c}b")),
            Err(DomError::InvalidCharacter)
        );
        // Nur ASCII-Leerraum zählt.
        assert_eq!(validate_token(&DomString::from("a\u{a0}b")), Ok(()));
        // Bei `replace` geht leer vor Leerraum.
        assert_eq!(
            validate_replacement(&DomString::from("a b"), &DomString::from("")),
            Err(DomError::Syntax)
        );
        assert_eq!(
            validate_replacement(&DomString::from("a"), &DomString::from("b c")),
            Err(DomError::InvalidCharacter)
        );
    }

    #[test]
    fn changes_keep_the_order_and_drop_duplicates() {
        let mut tokens = set("  a b\ta  c ");
        assert_eq!(text(&tokens), "a b c");
        add(&mut tokens, &words(&["d", "a", "d", "e"]));
        assert_eq!(text(&tokens), "a b c d e");
        remove(&mut tokens, &words(&["b", "x", "e"]));
        assert_eq!(text(&tokens), "a c d");
        assert!(!replace(
            &mut tokens,
            &DomString::from("x"),
            &DomString::from("a")
        ));
        assert!(replace(
            &mut tokens,
            &DomString::from("d"),
            &DomString::from("a")
        ));
        assert_eq!(text(&tokens), "a c");
        assert!(replace(
            &mut tokens,
            &DomString::from("c"),
            &DomString::from("z")
        ));
        assert_eq!(text(&tokens), "a z");
        assert!(replace(
            &mut tokens,
            &DomString::from("a"),
            &DomString::from("a")
        ));
        assert_eq!(text(&tokens), "a z");
        assert_eq!(text(&set("")), "");
        assert_eq!(text(&set(" \t\n\u{c}\r ")), "");
        assert_eq!(
            count_tokens(&"a a\u{a0}b".encode_utf16().collect::<Vec<_>>()),
            2
        );
    }
}
