//! Standard-u128 und zwei Restklassen als unabhängige Integer-Orakel.
use mb_base::Budget;
use mb_webidl::{
    conversion::literals::{Error, bigint as b},
    lexer::{Kind, Lexer},
};
fn words(n: u128) -> Vec<u32> {
    let bytes = n.to_le_bytes();
    let mut result = Vec::new();
    for chunk in bytes.as_chunks::<4>().0 {
        result.push(u32::from_le_bytes(*chunk));
    }
    while result.last() == Some(&0) {
        result.pop();
    }
    result
}
fn check(raw: &str) {
    let token = Lexer::new(raw).next_token();
    let valid = token.kind == Kind::Integer && token.span == (0..raw.len());
    let result = b::parse_within(
        raw,
        b::Limits {
            bytes: 256,
            limbs: 64,
        },
        &Budget::new(500_000),
    );
    if !valid {
        assert_eq!(result, Err(Error::Syntax));
        return;
    }
    let value = result.unwrap();
    let text = raw.strip_prefix('-').unwrap_or(raw);
    let (digits, radix) =
        if let Some(d) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
            (d, 16)
        } else if text.starts_with('0') {
            (text, 8)
        } else {
            (text, 10)
        };
    assert_ne!(value.limbs().last(), Some(&0));
    assert_eq!(
        value.is_negative(),
        raw.starts_with('-') && digits.bytes().any(|b| b != b'0')
    );
    if let Ok(n) = u128::from_str_radix(digits, radix) {
        assert_eq!(value.limbs(), words(n));
    }
    for modulus in [97_u128, 65_521] {
        // Erwartung liest Ziffern mit der Standardbibliothek; Ergebnis liest
        // Wörter in Gegenrichtung und einer anderen Basis. Produkte < 2^49.
        let expected = digits.chars().fold(0_u128, |r, c| {
            (r * u128::from(radix) + u128::from(c.to_digit(radix).unwrap())) % modulus
        });
        let actual = value.limbs().iter().rev().fold(0_u128, |r, n| {
            (r * (1_u128 << 32) + u128::from(*n)) % modulus
        });
        assert_eq!(actual, expected);
    }
}
pub(super) fn model(data: &[u8]) {
    let mut buffer = [0; 16];
    for (dst, src) in buffer.iter_mut().zip(data) {
        *dst = *src;
    }
    let n = u128::from_le_bytes(buffer);
    for raw in [n.to_string(), format!("0x{n:x}"), format!("0{n:o}")] {
        for negative in [false, true] {
            let raw = if negative {
                format!("-{raw}")
            } else {
                raw.clone()
            };
            let value = b::parse_within(
                &raw,
                b::Limits {
                    bytes: 256,
                    limbs: 64,
                },
                &Budget::new(500_000),
            )
            .unwrap();
            assert_eq!(value.limbs(), words(n));
            assert_eq!(value.is_negative(), negative && n != 0);
        }
    }
    check(&String::from_utf8_lossy(
        data.get(..data.len().min(64)).unwrap(),
    ));
}
#[cfg(test)]
mod tests {
    #[test]
    fn primitive_boundaries_and_single_bytes_keep_the_exact_value() {
        for byte in 0..=255 {
            super::model(&[byte]);
        }
        for bit in 0..128 {
            for n in [
                (1_u128 << bit) - 1,
                1_u128 << bit,
                (1_u128 << bit).saturating_add(1),
            ] {
                super::model(&n.to_le_bytes());
            }
        }
        super::model(&u128::MAX.to_le_bytes());
    }
    #[test]
    fn arbitrary_width_and_malformed_texts_use_the_residue_oracle() {
        for raw in [
            "-0",
            "0x1000000000000000000000000000000000000000000000000000000000000",
            "9999999999999999999999999999999999999999999999999999999999999999",
            "0777777777777777777777777777777777777777777777777777777777777777",
            "1e2",
            "1n",
            "0xg",
            "08",
            "",
        ] {
            super::check(raw);
        }
        super::model(&[255; 8192]);
        super::model(&[]);
    }
}
