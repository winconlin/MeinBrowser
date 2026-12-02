use super::*;
use mb_base::{Cancel, Exhausted};
fn magnitude(value: &Value) -> u128 {
    value.limbs().iter().rev().fold(0_u128, |n, limb| {
        n.checked_mul(1_u128 << 32)
            .unwrap()
            .checked_add(u128::from(*limb))
            .unwrap()
    })
}
#[test]
fn small_values_and_radices_match_standard_integer_values() {
    for n in 0..=1024_u128 {
        for raw in [
            n.to_string(),
            format!("0x{n:x}"),
            format!("0X{n:X}"),
            format!("0{n:o}"),
        ] {
            for negative in [false, true] {
                let raw = if negative {
                    format!("-{raw}")
                } else {
                    raw.clone()
                };
                let value = parse(&raw).unwrap();
                assert_eq!(magnitude(&value), n);
                assert_eq!(value.is_negative(), negative && n != 0);
            }
        }
    }
}
#[test]
fn full_u128_and_neighbors_of_word_boundaries_remain_exact() {
    for n in [
        u128::MAX,
        (1_u128 << 32) - 1,
        1_u128 << 32,
        (1_u128 << 64) - 1,
        1_u128 << 64,
        (1_u128 << 127) + 1,
    ] {
        for raw in [n.to_string(), format!("0x{n:x}"), format!("0{n:o}")] {
            assert_eq!(magnitude(&parse(&raw).unwrap()), n);
        }
    }
}
#[test]
fn arbitrary_width_radices_describe_the_same_mathematical_power() {
    // 2^4800 liegt exakt auf Wort-, Hex- und Oktalgrenzen.
    let hex = format!("0x1{}", "0".repeat(1200));
    let octal = format!("01{}", "0".repeat(1600));
    let h = parse(&hex).unwrap();
    let o = parse(&octal).unwrap();
    assert_eq!(h, o);
    assert_eq!(h.limbs().len(), 151);
    assert_eq!(h.limbs().last(), Some(&1));
    assert!(h.limbs().iter().take(150).all(|n| *n == 0));
    let neg = parse(&format!("-{hex}")).unwrap();
    assert!(neg.is_negative());
    assert_eq!(neg.limbs(), h.limbs());
}
#[test]
fn long_decimal_power_has_independently_computed_low_words_and_width() {
    // 10^1000 = 2^1000 * 5^1000: die ersten 31 Wörter sind daher null.
    let value = parse(&format!("1{}", "0".repeat(1000))).unwrap();
    assert_eq!(value.limbs().len(), 104);
    assert!(value.limbs().iter().take(31).all(|n| *n == 0));
    // Rest modulo 2^32 über wrapping_pow statt Produktions-Ziffernakkumulation.
    let odd = 5_u32.wrapping_pow(1000);
    assert_eq!(value.limbs().get(31).copied().unwrap(), odd.wrapping_shl(8));
}
#[test]
fn zeros_are_normalized_without_allocating_words() {
    for raw in ["0", "-0", "000", "-000", "0x0", "-0X000"] {
        let value = parse_within(
            raw,
            Limits {
                limbs: 0,
                ..Limits::default()
            },
            &Budget::unlimited(),
        )
        .unwrap();
        assert!(!value.is_negative());
        assert!(value.limbs().is_empty());
    }
}
#[test]
fn malformed_full_tokens_never_become_truncated_integers() {
    for raw in [
        "", "-", "+1", "08", "0x", "0xg", "0o7", "0b1", "1n", "1_0", "1.0", "1e2", " 1", "1 ",
        "1/*x*/", "１２",
    ] {
        assert_eq!(parse(raw), Err(Error::Syntax), "{raw:?}");
    }
    let invalid = format!("{}x", "9".repeat(100));
    assert_eq!(
        parse_within(
            &invalid,
            Limits {
                limbs: 0,
                ..Limits::default()
            },
            &Budget::unlimited()
        ),
        Err(Error::Syntax)
    );
}
#[test]
fn bytes_words_exact_work_and_cancellation_stop_before_growth() {
    assert_eq!(
        parse_within(
            "1234",
            Limits {
                bytes: 3,
                ..Limits::default()
            },
            &Budget::unlimited()
        ),
        Err(Error::Limit)
    );
    let one = Limits {
        limbs: 1,
        ..Limits::default()
    };
    assert_eq!(
        parse_within("0x100000000", one, &Budget::unlimited()),
        Err(Error::Limit)
    );
    parse_within("0xffffffff", one, &Budget::unlimited()).unwrap();
    let b = Budget::new(10000);
    parse_within("18446744073709551616", Limits::default(), &b).unwrap();
    let used = 10000 - b.remaining();
    parse_within(
        "18446744073709551616",
        Limits::default(),
        &Budget::new(used),
    )
    .unwrap();
    assert_eq!(
        parse_within(
            "18446744073709551616",
            Limits::default(),
            &Budget::new(used - 1)
        ),
        Err(Error::Exhausted(Exhausted::Steps))
    );
    let cancel = Cancel::new();
    cancel.cancel();
    for raw in ["", "0", "1"] {
        assert_eq!(
            parse_within(
                raw,
                Limits::default(),
                &Budget::with_cancel(100, cancel.clone())
            ),
            Err(Error::Exhausted(Exhausted::Cancelled))
        );
    }
    let raw = format!("0x{}", "f".repeat(4094));
    assert_eq!(raw.len(), 4096);
    parse(&raw).unwrap();
}
