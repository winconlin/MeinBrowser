//! Benannte Zeichenreferenzen (HTML Standard, Abschnitt „Named character
//! references“). Die Tabelle erzeugt `cargo run -p datagen` aus `data/html`.

#[rustfmt::skip]
mod tables;

use mb_base::CodePoint;

use tables::{ENTITIES, LONGEST_NAME};

/// Der längste Name aus der Tabelle, mit dem `input` beginnt (ohne das
/// führende `&`): seine Länge in Zeichen und die Zeichen, für die er steht.
pub(crate) fn longest_match(input: &[CodePoint]) -> Option<(usize, &'static str)> {
    // Namen bestehen aus ASCII-Buchstaben und -Ziffern, manche enden mit `;`.
    // Ein Surrogat beendet den Namen wie jedes andere fremde Zeichen.
    let mut candidate = String::new();
    for code_point in input {
        let Some(c) = code_point.to_char() else {
            break;
        };
        if candidate.len() == LONGEST_NAME || !(c.is_ascii_alphanumeric() || c == ';') {
            break;
        }
        candidate.push(c);
        if c == ';' {
            break;
        }
    }
    (1..=candidate.len()).rev().find_map(|length| {
        let prefix = candidate.get(..length)?;
        let index = ENTITIES
            .binary_search_by(|&(name, _)| name.cmp(prefix))
            .ok()?;
        ENTITIES
            .get(index)
            .map(|&(_, characters)| (length, characters))
    })
}

/// So viele Zeichen braucht [`longest_match`] höchstens.
pub(crate) const LONGEST: usize = LONGEST_NAME;

/// Ob nach `input` weitere Zeichen den längsten Namen noch ändern können:
/// `input` besteht nur aus Buchstaben und Ziffern und ist der Anfang eines
/// längeren Namens aus der Tabelle. Für den Tokenizer, der an der
/// Einfügestelle wartet.
pub(crate) fn may_continue(input: &[CodePoint]) -> bool {
    let mut prefix = String::new();
    for code_point in input {
        match code_point.to_char() {
            Some(c) if c.is_ascii_alphanumeric() && prefix.len() < LONGEST_NAME => prefix.push(c),
            _ => return false,
        }
    }
    // Die Namen, die so beginnen, stehen in der Tabelle beieinander; der
    // erste kann `prefix` selbst sein, ein alter Name ohne `;`.
    let index = ENTITIES.partition_point(|&(name, _)| name < prefix.as_str());
    ENTITIES
        .get(index..)
        .unwrap_or_default()
        .iter()
        .take_while(|&&(name, _)| name.starts_with(&prefix))
        .any(|&(name, _)| name.len() > prefix.len())
}

/// Die Zeichen, für die der Name `name` (ohne das führende `&`) genau steht.
/// Der XML-Parser schlägt so die Entitäten nach, die der HTML Standard für
/// XHTML-Dokumente vorsieht; dort enden alle Namen mit `;`.
pub fn named_character_reference(name: &str) -> Option<&'static str> {
    let index = ENTITIES
        .binary_search_by(|&(entry, _)| entry.cmp(name))
        .ok()?;
    ENTITIES.get(index).map(|&(_, characters)| characters)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lookup(text: &str) -> Option<(usize, &'static str)> {
        let input: Vec<CodePoint> = text.chars().map(CodePoint::from).collect();
        longest_match(&input)
    }

    #[test]
    fn longest_prefix_wins() {
        assert_eq!(lookup("amp;"), Some((4, "&")));
        assert_eq!(lookup("amp"), Some((3, "&")));
        assert_eq!(lookup("notin;"), Some((6, "\u{2209}")));
        assert_eq!(lookup("notit;"), Some((3, "\u{AC}")));
        assert_eq!(lookup("NotEqualTilde;x"), Some((14, "\u{2242}\u{338}")));
        assert_eq!(
            lookup("CounterClockwiseContourIntegral;"),
            Some((32, "\u{2233}"))
        );
        assert_eq!(lookup("xyz;"), None);
        assert_eq!(lookup(""), None);
        assert_eq!(lookup("am"), None);
    }

    #[test]
    fn exact_names() {
        assert_eq!(named_character_reference("nbsp;"), Some("\u{A0}"));
        assert_eq!(named_character_reference("nbsp"), Some("\u{A0}"));
        assert_eq!(named_character_reference("nbs"), None);
        assert_eq!(named_character_reference("notin;"), Some("\u{2209}"));
    }

    #[test]
    fn surrogates_end_the_name() {
        let input: Vec<CodePoint> = [0x61, 0x6D, 0x70, 0xD800, 0x3B]
            .into_iter()
            .filter_map(CodePoint::from_u32)
            .collect();
        assert_eq!(longest_match(&input), Some((3, "&")));
        let input: Vec<CodePoint> = [0x61, 0x6D, 0xD800, 0x70, 0x3B]
            .into_iter()
            .filter_map(CodePoint::from_u32)
            .collect();
        assert_eq!(longest_match(&input), None);
    }

    #[test]
    fn table_is_sorted() {
        assert_eq!(ENTITIES.len(), 2231);
        assert!(ENTITIES.windows(2).all(|pair| pair[0].0 < pair[1].0));
        assert_eq!(
            ENTITIES.iter().map(|(name, _)| name.len()).max(),
            Some(LONGEST_NAME)
        );
    }
}
