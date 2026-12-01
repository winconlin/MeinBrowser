use super::*;
const TARGETS: [IntegerType; 8] = [
    IntegerType::Byte,
    IntegerType::Octet,
    IntegerType::Short,
    IntegerType::UnsignedShort,
    IntegerType::Long,
    IntegerType::UnsignedLong,
    IntegerType::LongLong,
    IntegerType::UnsignedLongLong,
];
fn oracle(value: i128, target: IntegerType) -> Result<Integer, Error> {
    let unsigned = |n: Result<u64, std::num::TryFromIntError>| {
        n.map(Integer::Unsigned).map_err(|_| Error::Range)
    };
    let signed = |n: Result<i64, std::num::TryFromIntError>| {
        n.map(Integer::Signed).map_err(|_| Error::Range)
    };
    match target {
        IntegerType::Byte => signed(i8::try_from(value).map(i64::from)),
        IntegerType::Octet => unsigned(u8::try_from(value).map(u64::from)),
        IntegerType::Short => signed(i16::try_from(value).map(i64::from)),
        IntegerType::UnsignedShort => unsigned(u16::try_from(value).map(u64::from)),
        IntegerType::Long => signed(i32::try_from(value).map(i64::from)),
        IntegerType::UnsignedLong => unsigned(u32::try_from(value).map(u64::from)),
        IntegerType::LongLong => signed(i64::try_from(value)),
        IntegerType::UnsignedLongLong => unsigned(u64::try_from(value)),
    }
}
fn check(n: i128) {
    let sign = if n < 0 { "-" } else { "" };
    let magnitude = n.unsigned_abs();
    for raw in [
        n.to_string(),
        format!("{sign}0x{magnitude:x}"),
        format!("{sign}0X{magnitude:X}"),
        format!("{sign}0{magnitude:o}"),
    ] {
        for target in TARGETS {
            assert_eq!(integer(&raw, target), oracle(n, target), "{raw} {target:?}");
        }
    }
}
#[test]
fn all_small_signed_values_match_checked_standard_integer_conversions() {
    for n in -260..=260 {
        check(n);
    }
}
#[test]
fn all_integer_boundaries_and_neighbours_are_exact_in_all_radices() {
    for n in [
        i128::from(i8::MIN),
        i128::from(i8::MAX),
        i128::from(u8::MAX),
        i128::from(i16::MIN),
        i128::from(i16::MAX),
        i128::from(u16::MAX),
        i128::from(i32::MIN),
        i128::from(i32::MAX),
        i128::from(u32::MAX),
        i128::from(i64::MIN),
        i128::from(i64::MAX),
        i128::from(u64::MAX),
    ] {
        for adjacent in [n - 1, n, n + 1] {
            check(adjacent);
        }
    }
}
#[test]
fn precision_beyond_number_and_unsigned_long_long_maximum_is_preserved() {
    for n in [
        (1_i128 << 53) - 1,
        1_i128 << 53,
        (1_i128 << 53) + 1,
        i128::from(u64::MAX),
    ] {
        check(n);
    }
    assert_eq!(
        integer("18446744073709551615", IntegerType::UnsignedLongLong),
        Ok(Integer::Unsigned(u64::MAX))
    );
}
#[test]
fn literal_range_does_not_wrap_or_clamp_like_javascript_conversion() {
    assert_eq!(integer("-1", IntegerType::Octet), Err(Error::Range));
    assert_eq!(integer("256", IntegerType::Octet), Err(Error::Range));
    assert_eq!(integer("128", IntegerType::Byte), Err(Error::Range));
    assert_eq!(integer("-129", IntegerType::Byte), Err(Error::Range));
}
#[test]
fn invalid_full_tokens_are_rejected_without_trimming_or_javascript_syntax() {
    for raw in [
        "", "-", "+1", "0x", "-0X", "08", "09", "-09", "0b1", "0o7", "1.0", "1e2", "1_000",
        "Infinity", "NaN", " 1", "1 ", "1\n", "1/*x*/", "1x", "--1", "-+1", "١", "０", "0xg",
        "123\0",
    ] {
        assert_eq!(
            integer(raw, IntegerType::UnsignedLongLong),
            Err(Error::Syntax),
            "{raw:?}"
        );
    }
}
#[test]
fn syntax_after_accumulator_overflow_remains_a_syntax_error() {
    assert_eq!(
        integer("184467440737095516160x", IntegerType::UnsignedLongLong),
        Err(Error::Syntax)
    );
    assert_eq!(
        integer("184467440737095516160", IntegerType::UnsignedLongLong),
        Err(Error::Range)
    );
}
#[test]
fn leading_and_negative_zero_and_default_byte_limit_are_bounded() {
    for raw in ["0", "-0", "00", "-00", "0x0", "-0X00"] {
        for target in TARGETS {
            assert_eq!(integer(raw, target), oracle(0, target));
        }
    }
    assert_eq!(
        integer(&"0".repeat(DEFAULT_BYTES), IntegerType::Byte),
        Ok(Integer::Signed(0))
    );
    assert_eq!(
        integer(&"0".repeat(DEFAULT_BYTES + 1), IntegerType::Byte),
        Err(Error::Limit)
    );
}
#[test]
fn byte_limits_exact_work_and_cancellation_remain_separate() {
    assert_eq!(
        integer_within("127", IntegerType::Byte, 2, &Budget::unlimited()),
        Err(Error::Limit)
    );
    assert_eq!(
        integer_within("127", IntegerType::Byte, 3, &Budget::new(7)),
        Ok(Integer::Signed(127))
    );
    assert_eq!(
        integer_within("127", IntegerType::Byte, 3, &Budget::new(6)),
        Err(Error::Exhausted(Exhausted::Steps))
    );
    let cancel = mb_base::Cancel::new();
    cancel.cancel();
    assert_eq!(
        integer_within("", IntegerType::Byte, 0, &Budget::with_cancel(100, cancel)),
        Err(Error::Exhausted(Exhausted::Cancelled))
    );
}
