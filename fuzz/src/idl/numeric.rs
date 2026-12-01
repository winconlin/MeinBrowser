//! Zahlenoracle mit mathematischem Rest statt der Bitzerlegung des Prüflings.
use mb_webidl::conversion::numeric::{self as n, Integer, IntegerMode, IntegerType, TypeError};

const TARGETS: [(IntegerType, u32, bool); 8] = [
    (IntegerType::Byte, 8, true),
    (IntegerType::Octet, 8, false),
    (IntegerType::Short, 16, true),
    (IntegerType::UnsignedShort, 16, false),
    (IntegerType::Long, 32, true),
    (IntegerType::UnsignedLong, 32, false),
    (IntegerType::LongLong, 64, true),
    (IntegerType::UnsignedLongLong, 64, false),
];

pub(super) fn model(data: &[u8]) {
    let mut bytes = [0; 8];
    for (dst, src) in bytes.iter_mut().zip(data) {
        *dst = *src;
    }
    let x = f64::from_bits(u64::from_le_bytes(bytes));
    for (target, bits, signed) in TARGETS {
        for mode in [
            IntegerMode::Normal,
            IntegerMode::Clamp,
            IntegerMode::EnforceRange,
        ] {
            assert_eq!(
                n::integer_from_number(x, target, mode),
                oracle(x, bits, signed, mode),
                "{x:?} {target:?} {mode:?}"
            );
        }
    }
}

fn oracle(x: f64, bits: u32, signed: bool, mode: IntegerMode) -> Result<Integer, TypeError> {
    let pack = |x: f64| {
        if signed {
            Integer::Signed(x as i64)
        } else {
            Integer::Unsigned(x as u64)
        }
    };
    if mode == IntegerMode::Normal {
        if !x.is_finite() {
            return Ok(pack(0.0));
        }
        let modulus = 2_f64.powi(i32::try_from(bits).expect("Zielbreite"));
        // abs(trunc(x)) % 2^bits ist nichtnegativ und als Number exakt. Erst
        // die Ganzzahlarithmetik bildet den negativen Rest, ohne Rundung an 2^64.
        let mut residue = (x.trunc().abs() % modulus) as u64;
        if x.is_sign_negative() {
            residue = residue.wrapping_neg();
        }
        if bits < 64 {
            residue %= 1_u64 << bits;
        }
        return Ok(if signed {
            let value = if residue >= (1_u64 << (bits - 1)) {
                i128::from(residue) - (1_i128 << bits)
            } else {
                i128::from(residue)
            };
            Integer::Signed(i64::try_from(value).expect("Modellrest"))
        } else {
            Integer::Unsigned(residue)
        });
    }
    let power = i32::try_from(if bits == 64 {
        53
    } else {
        bits - u32::from(signed)
    })
    .expect("Grenzexponent");
    let upper = 2_f64.powi(power) - 1.0;
    let lower = if !signed {
        0.0
    } else if bits == 64 {
        -upper
    } else {
        -2_f64.powi(power)
    };
    if mode == IntegerMode::EnforceRange {
        let integer = x.trunc();
        return if x.is_finite() && integer >= lower && integer <= upper {
            Ok(pack(integer))
        } else {
            Err(TypeError)
        };
    }
    if x.is_nan() {
        return Ok(pack(0.0));
    }
    let bounded = x.max(lower).min(upper);
    let floor = bounded.floor();
    let distance = bounded - floor;
    let rounded = if distance < 0.5 || distance == 0.5 && floor % 2.0 == 0.0 {
        floor
    } else {
        floor + 1.0
    };
    Ok(pack(rounded))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_number_exponent_reaches_the_integer_oracle() {
        for exponent in 0_u64..2048 {
            for fraction in [0, 1, (1_u64 << 52) - 1] {
                for sign in [0, 1_u64 << 63] {
                    model(&(sign | (exponent << 52) | fraction).to_le_bytes());
                }
            }
        }
    }

    #[test]
    fn missing_and_short_inputs_stay_bounded() {
        for count in 0..=8 {
            model(&[0xff; 8][..count]);
        }
    }

    #[test]
    fn fractional_halfway_and_range_boundaries_match_the_model() {
        for center in [
            -256.0,
            -128.0,
            -1.0,
            0.0,
            127.0,
            255.0,
            65535.0,
            2_f64.powi(53),
        ] {
            for delta in [-1.0, -0.5, -0.25, 0.0, 0.25, 0.5, 1.0] {
                model(&(center + delta).to_le_bytes());
            }
        }
    }
}
