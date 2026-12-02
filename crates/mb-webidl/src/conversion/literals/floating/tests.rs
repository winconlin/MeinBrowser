use super::*;
use mb_base::{Cancel, Exhausted};
const TARGETS: [Target; 4] = [
    Target::Float,
    Target::UnrestrictedFloat,
    Target::Double,
    Target::UnrestrictedDouble,
];
#[test]
fn decimal_shapes_preserve_precision_and_signed_zero() {
    for (raw, expected) in [
        (".5", 0.5_f64),
        ("1.", 1.0),
        ("08.5", 8.5),
        ("1e+2", 100.0),
        ("-0.0", -0.0),
        ("-0e0", -0.0),
    ] {
        for target in TARGETS {
            let value = parse(raw, target).unwrap();
            assert_eq!(value.target, target);
            let bits = match target {
                Target::Float | Target::UnrestrictedFloat => {
                    Bits::Single((expected as f32).to_bits())
                }
                _ => Bits::Double(expected.to_bits()),
            };
            assert_eq!(value.bits, bits);
        }
    }
}
#[test]
fn rounding_ties_and_neighbors_use_the_declared_precision_directly() {
    // 2^-p = 5^p / 10^p; Dezimalstellen werden exakt aus Ganzzahlen gebildet.
    for (p, target, lower, upper) in [
        (
            24,
            Target::Float,
            Bits::Single(1.0_f32.to_bits()),
            Bits::Single((1.0_f32 + f32::EPSILON).to_bits()),
        ),
        (
            53,
            Target::Double,
            Bits::Double(1.0_f64.to_bits()),
            Bits::Double((1.0_f64 + f64::EPSILON).to_bits()),
        ),
    ] {
        let numerator = 5_u128.pow(p);
        let width = usize::try_from(p).unwrap();
        let tie = format!("1.{numerator:0width$}");
        let above = format!("1.{:0width$}", numerator * 10 + 1, width = width + 1);
        let below = format!("1.{:0width$}", numerator * 10 - 1, width = width + 1);
        assert_eq!(parse(&tie, target).unwrap().bits, lower);
        assert_eq!(parse(&above, target).unwrap().bits, upper);
        assert_eq!(parse(&below, target).unwrap().bits, lower);
    }
}
#[test]
fn canonical_special_values_require_an_unrestricted_target() {
    for raw in ["Infinity", "-Infinity", "NaN"] {
        for target in [Target::Float, Target::Double] {
            assert_eq!(parse(raw, target), Err(Error::Range));
        }
    }
    for (raw, single, double) in [
        ("NaN", 0x7fc0_0000, 0x7ff8_0000_0000_0000),
        ("Infinity", f32::INFINITY.to_bits(), f64::INFINITY.to_bits()),
        (
            "-Infinity",
            f32::NEG_INFINITY.to_bits(),
            f64::NEG_INFINITY.to_bits(),
        ),
    ] {
        assert_eq!(
            parse(raw, Target::UnrestrictedFloat).unwrap().bits,
            Bits::Single(single)
        );
        assert_eq!(
            parse(raw, Target::UnrestrictedDouble).unwrap().bits,
            Bits::Double(double)
        );
    }
}
#[test]
fn decimal_overflow_and_underflow_remain_distinct_from_syntax() {
    for target in TARGETS {
        for (raw, negative) in [("1e-10000", false), ("-1e-10000", true)] {
            let value = parse(raw, target).unwrap();
            assert_eq!(
                value.bits,
                match target {
                    Target::Float | Target::UnrestrictedFloat =>
                        Bits::Single(if negative { -0.0_f32 } else { 0.0 }.to_bits()),
                    _ => Bits::Double(if negative { -0.0_f64 } else { 0.0 }.to_bits()),
                }
            );
        }
        let result = parse("1e10000", target);
        match target {
            Target::Float | Target::Double => assert_eq!(result, Err(Error::Range)),
            Target::UnrestrictedFloat => {
                assert_eq!(result.unwrap().bits, Bits::Single(f32::INFINITY.to_bits()))
            }
            Target::UnrestrictedDouble => {
                assert_eq!(result.unwrap().bits, Bits::Double(f64::INFINITY.to_bits()))
            }
        }
    }
}
#[test]
fn finite_binary_values_round_trip_through_decimal_formatting() {
    for bits in [
        0,
        1,
        2,
        f32::MIN_POSITIVE.to_bits(),
        f32::MAX.to_bits(),
        1.0_f32.to_bits(),
        (-0.0_f32).to_bits(),
        (-1.0_f32).to_bits(),
    ] {
        let x = f32::from_bits(bits);
        let raw = format!("{x:e}");
        assert_eq!(parse(&raw, Target::Float).unwrap().bits, Bits::Single(bits));
    }
    for bits in [
        0,
        1,
        2,
        f64::MIN_POSITIVE.to_bits(),
        f64::MAX.to_bits(),
        1.0_f64.to_bits(),
        (-0.0_f64).to_bits(),
        (-1.0_f64).to_bits(),
    ] {
        let x = f64::from_bits(bits);
        let raw = format!("{x:e}");
        assert_eq!(
            parse(&raw, Target::Double).unwrap().bits,
            Bits::Double(bits)
        );
    }
}
#[test]
fn invalid_whole_tokens_and_integer_tokens_are_rejected() {
    for raw in [
        "",
        "1",
        "-0",
        "0x10",
        "077",
        "+1.0",
        " 1.0",
        "1.0 ",
        "1.0/*x*/",
        "1e",
        "1e+",
        "1.0x",
        "1.0 2.0",
        "nan",
        "inf",
        "+Infinity",
        "NaNx",
        ".",
        "--1.0",
        "１.０",
        "1_0.0",
        "1.0n",
    ] {
        for target in TARGETS {
            assert_eq!(parse(raw, target), Err(Error::Syntax), "{raw:?}");
        }
    }
}
#[test]
fn size_work_and_cancellation_are_checked_even_for_empty_input() {
    assert_eq!(
        parse_within("1.0", Target::Float, 2, &Budget::unlimited()),
        Err(Error::Limit)
    );
    let budget = Budget::new(1000);
    parse_within("1.0", Target::Float, 3, &budget).unwrap();
    let used = 1000 - budget.remaining();
    parse_within("1.0", Target::Float, 3, &Budget::new(used)).unwrap();
    assert_eq!(
        parse_within("1.0", Target::Float, 3, &Budget::new(used - 1)),
        Err(Error::Exhausted(Exhausted::Steps))
    );
    let cancel = Cancel::new();
    cancel.cancel();
    for raw in ["", "1.0", "NaN"] {
        assert_eq!(
            parse_within(
                raw,
                Target::Float,
                3,
                &Budget::with_cancel(100, cancel.clone())
            ),
            Err(Error::Exhausted(Exhausted::Cancelled))
        );
    }
    let raw = format!("1.{}", "0".repeat(DEFAULT_BYTES - 2));
    assert_eq!(raw.len(), DEFAULT_BYTES);
    parse(&raw, Target::Float).unwrap();
}
