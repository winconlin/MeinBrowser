use super::*;

#[test]
fn byte_and_octet_match_a_mathematical_integer_model() {
    for n in -2048_i64..=2048 {
        let residue = n.rem_euclid(256);
        let byte = if residue >= 128 {
            residue - 256
        } else {
            residue
        };
        for fraction in [0.0, 0.25, 0.75] {
            let x = n as f64 + if n < 0 { -fraction } else { fraction };
            assert_eq!(
                integer_from_number(x, IntegerType::Byte, IntegerMode::Normal),
                Ok(Integer::Signed(byte))
            );
            assert_eq!(
                integer_from_number(x, IntegerType::Octet, IntegerMode::Normal),
                Ok(Integer::Unsigned(u64::try_from(residue).unwrap()))
            );
        }
    }
}

#[test]
fn all_integer_widths_agree_with_exact_u128_modulo() {
    for (target, bits, signed) in [
        (IntegerType::Byte, 8, true),
        (IntegerType::Octet, 8, false),
        (IntegerType::Short, 16, true),
        (IntegerType::UnsignedShort, 16, false),
        (IntegerType::Long, 32, true),
        (IntegerType::UnsignedLong, 32, false),
        (IntegerType::LongLong, 64, true),
        (IntegerType::UnsignedLongLong, 64, false),
    ] {
        for power in 0..120 {
            // Alle Zahlen haben höchstens 16 signifikante Bits; die f64-
            // Darstellung ist exakt. Das Modell rechnet mit Ganzzahlen.
            for significand in [1_u128, 3, 7, 255, 257, 65535] {
                let Some(magnitude) = significand.checked_mul(1_u128 << power) else {
                    continue;
                };
                let modulus = 1_u128 << bits;
                for negative in [false, true] {
                    let residue = if negative {
                        (modulus - magnitude % modulus) % modulus
                    } else {
                        magnitude % modulus
                    };
                    let expected = if signed {
                        let residue = i128::try_from(residue).unwrap();
                        let n = if residue >= 1_i128 << (bits - 1) {
                            residue - (1_i128 << bits)
                        } else {
                            residue
                        };
                        Integer::Signed(i64::try_from(n).unwrap())
                    } else {
                        Integer::Unsigned(u64::try_from(residue).unwrap())
                    };
                    let x = magnitude as f64 * if negative { -1.0 } else { 1.0 };
                    assert_eq!(
                        integer_from_number(x, target, IntegerMode::Normal),
                        Ok(expected),
                        "{target:?} {magnitude} {negative}"
                    );
                }
            }
        }
    }
}

#[test]
fn negative_u64_modulo_keeps_low_bits_near_two_to_64() {
    let x = -(2_f64.powi(64) - 2048.0);
    assert_eq!(
        integer_from_number(x, IntegerType::UnsignedLongLong, IntegerMode::Normal),
        Ok(Integer::Unsigned(2048))
    );
    assert_eq!(
        integer_from_number(-1.0, IntegerType::UnsignedLongLong, IntegerMode::Normal),
        Ok(Integer::Unsigned(u64::MAX))
    );
    assert_eq!(
        integer_from_number(f64::MAX, IntegerType::UnsignedLongLong, IntegerMode::Normal),
        Ok(Integer::Unsigned(0))
    );
    assert_eq!(
        integer_from_number(2_f64.powi(63), IntegerType::LongLong, IntegerMode::Normal),
        Ok(Integer::Signed(i64::MIN))
    );
}

#[test]
fn clamp_uses_ties_to_even_and_not_truncation() {
    for (x, n) in [
        (-3.5, -4),
        (-2.5, -2),
        (-1.5, -2),
        (-0.5, 0),
        (0.5, 0),
        (1.5, 2),
        (2.5, 2),
        (3.5, 4),
        (200.0, 127),
        (-200.0, -128),
    ] {
        assert_eq!(
            integer_from_number(x, IntegerType::Byte, IntegerMode::Clamp),
            Ok(Integer::Signed(n))
        );
    }
}

#[test]
fn enforce_range_truncates_before_checking_and_reports_type_error() {
    for x in [127.9, -128.9] {
        assert_eq!(
            integer_from_number(x, IntegerType::Byte, IntegerMode::EnforceRange),
            Ok(Integer::Signed(x.trunc() as i64))
        );
    }
    for x in [-129.0, 128.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(
            integer_from_number(x, IntegerType::Byte, IntegerMode::EnforceRange),
            Err(TypeError)
        );
    }
    assert_eq!(
        integer_from_number(-0.9, IntegerType::Octet, IntegerMode::EnforceRange),
        Ok(Integer::Unsigned(0))
    );
}

#[test]
fn annotated_64_bit_types_use_safe_number_bounds() {
    let safe = (1_u64 << 53) - 1;
    for target in [IntegerType::LongLong, IntegerType::UnsignedLongLong] {
        assert_eq!(
            integer_from_number(2_f64.powi(53), target, IntegerMode::EnforceRange),
            Err(TypeError)
        );
        assert_eq!(
            integer_from_number(safe as f64, target, IntegerMode::EnforceRange)
                .unwrap()
                .to_number(),
            safe as f64
        );
        assert_eq!(
            integer_from_number(f64::INFINITY, target, IntegerMode::Clamp)
                .unwrap()
                .to_number(),
            safe as f64
        );
    }
    assert_eq!(
        integer_from_number(-2_f64.powi(53), IntegerType::LongLong, IntegerMode::Clamp),
        Ok(Integer::Signed(-i64::try_from(safe).unwrap()))
    );
    assert_eq!(
        integer_from_number(2_f64.powi(53), IntegerType::LongLong, IntegerMode::Normal),
        Ok(Integer::Signed(1_i64 << 53))
    );
}

#[test]
fn nonfinite_values_and_both_zeros_obey_each_mode() {
    for x in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 0.0, -0.0] {
        assert_eq!(
            integer_from_number(x, IntegerType::LongLong, IntegerMode::Normal),
            Ok(Integer::Signed(0))
        );
    }
    assert_eq!(
        integer_from_number(f64::NAN, IntegerType::LongLong, IntegerMode::Clamp),
        Ok(Integer::Signed(0))
    );
    assert_eq!(
        integer_from_number(f64::NEG_INFINITY, IntegerType::Octet, IntegerMode::Clamp),
        Ok(Integer::Unsigned(0))
    );
}

#[test]
fn float_overflow_is_checked_after_rounding() {
    let max = f64::from(f32::MAX);
    let half_gap = 2_f64.powi(103);
    assert_eq!(float_from_number(max + half_gap / 2.0), Ok(f32::MAX));
    assert_eq!(float_from_number(max + half_gap), Err(TypeError));
    assert_eq!(float_from_number(-max - half_gap), Err(TypeError));
    assert_eq!(
        unrestricted_float_from_number(max + half_gap),
        f32::INFINITY
    );
    for x in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(float_from_number(x), Err(TypeError));
        assert_eq!(double_from_number(x), Err(TypeError));
    }
}

#[test]
fn float_rounding_preserves_negative_zero_and_ties() {
    assert_eq!(
        float_from_number(-0.0).unwrap().to_bits(),
        (-0.0_f32).to_bits()
    );
    assert_eq!(
        float_from_number(-2_f64.powi(-151)).unwrap().to_bits(),
        (-0.0_f32).to_bits()
    );
    assert_eq!(float_from_number(1.0 + 2_f64.powi(-24)), Ok(1.0));
    assert_eq!(
        float_from_number(1.0 + 3.0 * 2_f64.powi(-24))
            .unwrap()
            .to_bits(),
        1.0_f32.to_bits() + 2
    );
    assert_eq!(
        double_from_number(-0.0).unwrap().to_bits(),
        (-0.0_f64).to_bits()
    );
}

#[test]
fn unrestricted_nan_payloads_are_canonical_in_both_directions() {
    for payload in [1, 0x8000_0000_0000, 0xf_ffff_ffff_ffff] {
        for sign in [0, 1_u64 << 63] {
            let nan = f64::from_bits(sign | 0x7ff0_0000_0000_0000 | payload);
            assert!(nan.is_nan());
            assert_eq!(unrestricted_float_from_number(nan).to_bits(), 0x7fc0_0000);
            assert_eq!(
                unrestricted_double_from_number(nan).to_bits(),
                0x7ff8_0000_0000_0000
            );
        }
    }
    assert_eq!(
        float_to_number(f32::from_bits(0xffc0_0001)).to_bits(),
        0x7ff8_0000_0000_0000
    );
    assert_eq!(float_to_number(-0.0).to_bits(), (-0.0_f64).to_bits());
    assert_eq!(Integer::Unsigned(u64::MAX).to_number(), 2_f64.powi(64));
}
