use super::*;
fn units(raw: &str, target: StringType) -> Result<Vec<u16>, Error> {
    string(raw, target).map(|s| s.code_units().collect())
}
#[test]
fn backslashes_newlines_and_nuls_remain_literal_code_units() {
    for (raw, expected) in [
        (r#""\u0041\n""#, r"\u0041\n"),
        ("\"a\nb\0\t\"", "a\nb\0\t"),
        (r#""a\""#, r"a\"),
    ] {
        for target in [
            StringType::DOMString,
            StringType::ByteString,
            StringType::USVString,
        ] {
            assert_eq!(
                units(raw, target).unwrap(),
                expected.encode_utf16().collect::<Vec<_>>()
            );
        }
    }
}
#[test]
fn scalar_values_encode_to_utf16_without_normalization() {
    for text in ["😀", "e\u{301}", "é", "\u{2028}\u{2029}", "\u{10ffff}"] {
        let raw = format!("\"{text}\"");
        for target in [StringType::DOMString, StringType::USVString] {
            assert_eq!(
                units(&raw, target).unwrap(),
                text.encode_utf16().collect::<Vec<_>>()
            );
        }
    }
}
#[test]
fn bytestring_accepts_all_latin1_and_rejects_larger_scalars() {
    for byte in 0..=255_u8 {
        if byte == b'"' {
            continue;
        } // Der Delimiter ist kein Inhalt eines String-Tokens.
        let raw = format!("\"{}\"", char::from(byte));
        assert_eq!(
            units(&raw, StringType::ByteString),
            Ok(vec![u16::from(byte)])
        );
    }
    for text in ["Ā", "😀", "a\u{100}b"] {
        assert_eq!(
            string(&format!("\"{text}\""), StringType::ByteString),
            Err(Error::Range)
        );
    }
}
#[test]
fn only_one_complete_string_token_is_accepted() {
    for raw in [
        "",
        "a",
        "\"",
        "'a'",
        " \"a\"",
        "\"a\" ",
        "\"a\"b",
        "\"a\"\"b\"",
        r#""a\"b""#,
        "null",
    ] {
        assert_eq!(
            string(raw, StringType::DOMString),
            Err(Error::Syntax),
            "{raw:?}"
        );
    }
    assert_eq!(units("\"\"", StringType::DOMString), Ok(vec![]));
}
#[test]
fn size_work_and_cancellation_are_checked_even_for_empty_strings() {
    assert_eq!(
        string_within("\"A\"", StringType::DOMString, 2, &Budget::unlimited()),
        Err(Error::Limit)
    );
    assert_eq!(
        string_within("\"A\"", StringType::DOMString, 3, &Budget::new(9))
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        string_within("\"A\"", StringType::DOMString, 3, &Budget::new(8)),
        Err(Error::Exhausted(mb_base::Exhausted::Steps))
    );
    let raw = format!("\"{}\"", "a".repeat(DEFAULT_BYTES - 2));
    assert_eq!(
        string(&raw, StringType::DOMString).unwrap().len(),
        DEFAULT_BYTES - 2
    );
    let raw = format!("\"{}\"", "a".repeat(DEFAULT_BYTES - 1));
    assert_eq!(string(&raw, StringType::DOMString), Err(Error::Limit));
    let cancel = mb_base::Cancel::new();
    cancel.cancel();
    assert_eq!(
        string_within(
            "\"\"",
            StringType::DOMString,
            2,
            &Budget::with_cancel(100, cancel)
        ),
        Err(Error::Exhausted(mb_base::Exhausted::Cancelled))
    );
}
