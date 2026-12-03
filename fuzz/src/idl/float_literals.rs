//! Unabhängige Grammatikzerlegung und Binärwert/Dezimalformat-Rundweg.
use mb_base::Budget;
use mb_webidl::conversion::literals::{Error, floating as f};
const TARGETS: [f::Target; 4] = [
    f::Target::Float,
    f::Target::UnrestrictedFloat,
    f::Target::Double,
    f::Target::UnrestrictedDouble,
];
fn digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}
fn decimal(raw: &str) -> bool {
    let raw = raw.strip_prefix('-').unwrap_or(raw);
    let (mantissa, exponent) = raw
        .split_once(['e', 'E'])
        .map_or((raw, None), |(a, b)| (a, Some(b)));
    if let Some(e) = exponent {
        let e = e.strip_prefix(['+', '-']).unwrap_or(e);
        if !digits(e) {
            return false;
        }
    }
    if let Some((a, b)) = mantissa.split_once('.') {
        (!a.is_empty() || !b.is_empty()) && a.bytes().chain(b.bytes()).all(|b| b.is_ascii_digit())
    } else {
        exponent.is_some() && digits(mantissa)
    }
}
pub(super) fn model(data: &[u8]) {
    let mut word = [0; 8];
    for (dst, src) in word.iter_mut().zip(data) {
        *dst = *src;
    }
    let n = u64::from_le_bytes(word);
    let small = u32::from_le_bytes([word[0], word[1], word[2], word[3]]);
    let single = f32::from_bits(small);
    let double = f64::from_bits(n);
    for (number, expected, targets) in [
        (
            format!("{single:e}"),
            f::Bits::Single(small),
            [f::Target::Float, f::Target::UnrestrictedFloat],
        ),
        (
            format!("{double:e}"),
            f::Bits::Double(n),
            [f::Target::Double, f::Target::UnrestrictedDouble],
        ),
    ] {
        let finite = match expected {
            f::Bits::Single(b) => f32::from_bits(b).is_finite(),
            f::Bits::Double(b) => f64::from_bits(b).is_finite(),
        };
        if finite {
            for target in targets {
                let value = f::parse_within(&number, target, 256, &Budget::new(300_000)).unwrap();
                assert_eq!(value.target, target);
                assert_eq!(value.bits, expected);
            }
        }
    }
    let raw = String::from_utf8_lossy(data.get(..data.len().min(64)).unwrap());
    for target in TARGETS {
        let unrestricted = matches!(
            target,
            f::Target::UnrestrictedFloat | f::Target::UnrestrictedDouble
        );
        let special = matches!(&*raw, "NaN" | "Infinity" | "-Infinity");
        let result = f::parse_within(&raw, target, 256, &Budget::new(300_000));
        if special && !unrestricted {
            assert_eq!(result, Err(Error::Range));
        } else if !special && !decimal(&raw) {
            assert_eq!(result, Err(Error::Syntax));
        } else {
            match result {
                Ok(value) => {
                    assert_eq!(value.target, target);
                    let finite = match value.bits {
                        f::Bits::Single(b) => f32::from_bits(b).is_finite(),
                        f::Bits::Double(b) => f64::from_bits(b).is_finite(),
                    };
                    assert!(unrestricted || finite);
                    if raw == "NaN" {
                        assert!(matches!(
                            value.bits,
                            f::Bits::Single(0x7fc0_0000) | f::Bits::Double(0x7ff8_0000_0000_0000)
                        ));
                    }
                }
                Err(Error::Range) => assert!(!unrestricted),
                other => panic!("Grammatik und Float-Parser widersprechen sich: {other:?}"),
            }
        }
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn binary_round_trips_and_all_single_bytes() {
        for n in 0..=255 {
            super::model(&[n]);
        }
        for n in [
            0_u64,
            1,
            2,
            u64::MAX,
            1_u64 << 63,
            f64::MAX.to_bits(),
            f64::MIN_POSITIVE.to_bits(),
        ] {
            super::model(&n.to_le_bytes());
        }
    }
    #[test]
    fn syntax_specials_and_long_inputs_reach_the_model() {
        for raw in [
            "1.0", "-0e0", ".5", "08.5", "NaN", "Infinity", "1e10000", "1e-10000", "1.0x", "+1.0",
            "1e", "1",
        ] {
            super::model(raw.as_bytes());
        }
        super::model(&[255; 8192]);
        super::model(&[]);
    }
}
