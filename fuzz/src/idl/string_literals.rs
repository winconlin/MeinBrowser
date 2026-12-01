//! Token-Grenzen aus dem bestehenden Lexer, Werte aus dem Standardencoder.
use mb_base::Budget;
use mb_webidl::{
    conversion::literals as l,
    lexer::{Kind, Lexer},
    types::StringType,
};
fn oracle(raw: &str, target: StringType) -> Result<Vec<u16>, l::Error> {
    let mut lexer = Lexer::new(raw);
    let token = lexer.next_token();
    if token.kind != Kind::String || token.text != raw || lexer.next_token().kind != Kind::End {
        return Err(l::Error::Syntax);
    }
    let inner = raw
        .get(1..raw.len().saturating_sub(1))
        .ok_or(l::Error::Syntax)?;
    if target == StringType::ByteString && inner.chars().any(|c| c > '\u{ff}') {
        return Err(l::Error::Range);
    }
    Ok(inner.encode_utf16().collect())
}
fn check(raw: &str) {
    for target in [
        StringType::DOMString,
        StringType::ByteString,
        StringType::USVString,
    ] {
        let actual = l::string_within(raw, target, 256, &Budget::new(1025))
            .map(|s| s.code_units().collect::<Vec<_>>());
        assert_eq!(actual, oracle(raw, target), "{raw:?} {target:?}");
    }
}
pub(super) fn model(data: &[u8]) {
    let raw = String::from_utf8_lossy(data.get(..data.len().min(64)).expect("begrenztes Präfix"));
    check(&raw);
    check(&format!("\"{raw}\""));
}
#[cfg(test)]
mod tests {
    #[test]
    fn individual_bytes_and_quoted_unicode_match_the_literal_oracle() {
        for byte in 0..=255 {
            super::model(&[byte]);
        }
        for text in [
            "é",
            "Ā",
            "😀",
            "\u{10ffff}",
            "e\u{301}",
            "\"a\"",
            r#""\u0041""#,
            r#""a\"b""#,
        ] {
            super::model(text.as_bytes());
        }
    }
    #[test]
    fn empty_controls_and_long_input_stay_within_the_model_bounds() {
        for data in [
            vec![],
            vec![0, 10, 13, 9, 34],
            vec![255; 8192],
            vec![b'a'; 8192],
        ] {
            super::model(&data);
        }
    }
}
