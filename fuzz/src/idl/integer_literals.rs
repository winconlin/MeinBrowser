//! Unabhängige Tokenprüfung mit vorhandenem Lexer und u128-Standardparser.
use mb_base::Budget;
use mb_webidl::conversion::{
    literals as l,
    numeric::{Integer, IntegerType},
};
use mb_webidl::lexer::{Kind, Lexer};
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
fn oracle(raw: &str, target: IntegerType) -> Result<Integer, l::Error> {
    let mut lexer = Lexer::new(raw);
    let token = lexer.next_token();
    if token.kind != Kind::Integer || token.text != raw || lexer.next_token().kind != Kind::End {
        return Err(l::Error::Syntax);
    }
    let negative = raw.starts_with('-');
    let unsigned = raw.strip_prefix('-').unwrap_or(raw);
    let (digits, radix) = if let Some(d) = unsigned
        .strip_prefix("0x")
        .or_else(|| unsigned.strip_prefix("0X"))
    {
        (d, 16)
    } else if unsigned.starts_with('0') {
        (unsigned, 8)
    } else {
        (unsigned, 10)
    };
    let n = u128::from_str_radix(digits, radix).map_err(|_| l::Error::Range)?;
    let magnitude = i128::try_from(n).map_err(|_| l::Error::Range)?;
    let value = if negative { -magnitude } else { magnitude };
    let signed = |n: Result<i64, std::num::TryFromIntError>| {
        n.map(Integer::Signed).map_err(|_| l::Error::Range)
    };
    let unsigned = |n: Result<u64, std::num::TryFromIntError>| {
        n.map(Integer::Unsigned).map_err(|_| l::Error::Range)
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
fn check(raw: &str) {
    for target in TARGETS {
        assert_eq!(
            l::integer_within(raw, target, 256, &Budget::new(513)),
            oracle(raw, target),
            "{raw:?} {target:?}"
        );
    }
}
pub(super) fn model(data: &[u8]) {
    let raw = String::from_utf8_lossy(data.get(..data.len().min(64)).expect("begrenztes Präfix"));
    check(&raw);
    let mut bytes = [0; 8];
    for (dst, src) in bytes.iter_mut().zip(data) {
        *dst = *src;
    }
    let n = u64::from_le_bytes(bytes);
    for value in [
        n.to_string(),
        format!("-{n}"),
        format!("0x{n:x}"),
        format!("-0X{n:X}"),
        format!("0{n:o}"),
    ] {
        check(&value);
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn all_single_bytes_and_integer_bits_reach_the_literal_oracle() {
        for byte in 0..=255 {
            super::model(&[byte]);
        }
        for bit in 0..64 {
            let n = 1_u64 << bit;
            for value in [n - 1, n, n.saturating_add(1)] {
                super::model(&value.to_le_bytes());
            }
        }
    }
    #[test]
    fn lexical_edges_and_long_zero_values_match_the_oracle() {
        for value in [
            "0",
            "-0",
            "0x0",
            "0XFF",
            "0777",
            "08",
            "0b1",
            "+1",
            "1.0",
            "18446744073709551615",
            "18446744073709551616",
            "-9223372036854775808",
            "999999999999999999999999999999999999999999999999999999999999999x",
        ] {
            super::model(value.as_bytes());
        }
        super::model(&[b'0'; 8192]);
    }
}
