use super::*;
use mb_base::Cancel;

#[test]
fn dom_strings_preserve_all_units_including_lone_surrogates() {
    let input = DomString::from_code_units(&[0, 0xff, 0x100, 0xd800, 0x41, 0xdc00, 0xd83d, 0xde00]);
    let result = from_dom_string(&input, StringType::DOMString).unwrap();
    assert_eq!(result, input);
    assert_eq!(result.len(), input.len());
}

#[test]
fn byte_strings_accept_all_bytes_and_reject_the_first_larger_unit() {
    let input = DomString::from_code_units(&(0_u16..=255).collect::<Vec<_>>());
    assert_eq!(from_dom_string(&input, StringType::ByteString), Ok(input));
    for invalid in [256, 0xd800, 0xdc00, 0xffff] {
        let input = DomString::from_code_units(&[0, 255, invalid, 0x100]);
        assert_eq!(
            from_dom_string(&input, StringType::ByteString),
            Err(Error::TypeError { unit: 2 })
        );
    }
}

#[test]
fn usv_strings_replace_lone_surrogates_without_normalizing_text() {
    let input = DomString::from_code_units(&[
        0xd800, 0xd800, 0xdc00, 0xdc00, 0x65, 0x301, 0, 0xdfff, 0xdbff,
    ]);
    let expected = DomString::from_code_units(&[
        0xfffd, 0xd800, 0xdc00, 0xfffd, 0x65, 0x301, 0, 0xfffd, 0xfffd,
    ]);
    let result = from_dom_string(&input, StringType::USVString).unwrap();
    assert_eq!(result, expected);
    assert_eq!(result.len(), input.len());
    assert_eq!(from_dom_string(&result, StringType::USVString), Ok(result));
}

#[test]
fn each_surrogate_boundary_agrees_with_rusts_scalar_decoder() {
    for high in [
        0, 0xff, 0x100, 0xd7ff, 0xd800, 0xdbff, 0xdc00, 0xdfff, 0xe000, 0xffff,
    ] {
        for low in [0, 0xd7ff, 0xd800, 0xdbff, 0xdc00, 0xdfff, 0xe000, 0xffff] {
            let units = [high, low];
            let expected: String = char::decode_utf16(units)
                .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
                .collect();
            assert_eq!(
                from_dom_string(&DomString::from_code_units(&units), StringType::USVString),
                Ok(DomString::from(expected.as_str()))
            );
        }
    }
}

#[test]
fn every_string_kind_obeys_exact_limits_and_step_boundaries() {
    let input = DomString::from("aé");
    for kind in [
        StringType::DOMString,
        StringType::ByteString,
        StringType::USVString,
    ] {
        let budget = Budget::new(5);
        assert_eq!(
            from_dom_string_within(&input, kind, 2, &budget),
            Ok(input.clone())
        );
        assert_eq!(budget.remaining(), 0);
        assert_eq!(
            from_dom_string_within(&input, kind, 1, &Budget::new(5)),
            Err(Error::Limit)
        );
        assert_eq!(
            from_dom_string_within(&input, kind, 2, &Budget::new(4)),
            Err(Error::Exhausted(Exhausted::Steps))
        );
    }
}

#[test]
fn surrogate_pairs_pay_for_both_units() {
    let input = DomString::from("😀");
    assert_eq!(
        from_dom_string_within(&input, StringType::USVString, 2, &Budget::new(5)),
        Ok(input.clone())
    );
    assert_eq!(
        from_dom_string_within(&input, StringType::USVString, 2, &Budget::new(4)),
        Err(Error::Exhausted(Exhausted::Steps))
    );
}

#[test]
fn empty_strings_still_observe_cancellation_and_entry_cost() {
    let input = DomString::new();
    for kind in [
        StringType::DOMString,
        StringType::ByteString,
        StringType::USVString,
    ] {
        assert_eq!(
            from_dom_string_within(&input, kind, 0, &Budget::new(1)),
            Ok(input.clone())
        );
        assert_eq!(
            from_dom_string_within(&input, kind, 0, &Budget::new(0)),
            Err(Error::Exhausted(Exhausted::Steps))
        );
        let cancel = Cancel::new();
        cancel.cancel();
        assert_eq!(
            from_dom_string_within(&input, kind, 0, &Budget::with_cancel(1, cancel)),
            Err(Error::Exhausted(Exhausted::Cancelled))
        );
    }
}
