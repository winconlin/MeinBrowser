//! WebIDL §js-integer-types und §js-float bis §js-unrestricted-double.

/// Ein Konvertierungsfehler wird vom späteren JS-Host als TypeError erzeugt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TypeError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntegerType {
    Byte,
    Octet,
    Short,
    UnsignedShort,
    Long,
    UnsignedLong,
    LongLong,
    UnsignedLongLong,
}

impl IntegerType {
    pub(super) fn shape(self) -> (u32, bool) {
        match self {
            Self::Byte => (8, true),
            Self::Octet => (8, false),
            Self::Short => (16, true),
            Self::UnsignedShort => (16, false),
            Self::Long => (32, true),
            Self::UnsignedLong => (32, false),
            Self::LongLong => (64, true),
            Self::UnsignedLongLong => (64, false),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntegerMode {
    Normal,
    Clamp,
    EnforceRange,
}

/// Exakter IDL-Ganzzahlwert. Der Ganzzahltyp steht weiterhin im Schema.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Integer {
    Signed(i64),
    Unsigned(u64),
}

impl Integer {
    /// WebIDL-Ganzzahlen werden zurück nach JS als Number gerundet.
    pub fn to_number(self) -> f64 {
        match self {
            Self::Signed(n) => n as f64,
            Self::Unsigned(n) => n as f64,
        }
    }
}

/// `ConvertToInt` nach erfolgtem `ToNumber`, ohne verlustbehafteten f64-Modulo.
pub fn integer_from_number(
    x: f64,
    target: IntegerType,
    mode: IntegerMode,
) -> Result<Integer, TypeError> {
    let (bits, signed) = target.shape();
    if mode != IntegerMode::Normal {
        // Bei 64 Bit verlangt die Norm ausdrücklich sichere Number-Ganzzahlen.
        let magnitude = if bits == 64 {
            53
        } else {
            bits - u32::from(signed)
        };
        let upper = ((1_u64 << magnitude) - 1) as f64;
        let lower = if signed {
            if bits == 64 {
                -upper
            } else {
                -((1_u64 << magnitude) as f64)
            }
        } else {
            0.0
        };
        let n = match mode {
            IntegerMode::EnforceRange => {
                if !x.is_finite() {
                    return Err(TypeError);
                }
                let n = x.trunc();
                if n < lower || n > upper {
                    return Err(TypeError);
                }
                n
            }
            IntegerMode::Clamp if !x.is_nan() => x.clamp(lower, upper).round_ties_even(),
            IntegerMode::Clamp => 0.0,
            IntegerMode::Normal => unreachable!("normaler Modus separat"),
        };
        // Der obige Bereich ist endlich und vollständig im Zieltyp enthalten.
        return Ok(if signed {
            Integer::Signed(n as i64)
        } else {
            Integer::Unsigned(n as u64)
        });
    }
    let remainder = integer_modulo(x, bits);
    Ok(if signed {
        let sign = 1_u64 << (bits - 1);
        let value = if remainder & sign != 0 {
            i128::from(remainder) - (1_i128 << bits)
        } else {
            i128::from(remainder)
        };
        Integer::Signed(i64::try_from(value).expect("Rest im signierten Zielbereich"))
    } else {
        Integer::Unsigned(remainder)
    })
}

fn integer_modulo(x: f64, width: u32) -> u64 {
    if !x.is_finite() || x == 0.0 {
        return 0;
    }
    let raw = x.to_bits();
    let exponent = i32::try_from((raw >> 52) & 0x7ff).expect("elf Bit") - 1023;
    if exponent < 0 {
        return 0;
    }
    let significand = (raw & ((1_u64 << 52) - 1)) | (1_u64 << 52);
    let magnitude = if exponent <= 52 {
        significand >> u32::try_from(52 - exponent).expect("höchstens 52")
    } else {
        // Eine Verschiebung um mindestens die Restbreite ist ein Vielfaches
        // des Moduls; wrapping_shl allein würde die Verschiebung falsch kürzen.
        let shift = u32::try_from(exponent - 52).expect("positiver Exponent");
        if shift >= width {
            0
        } else {
            significand.wrapping_shl(shift)
        }
    };
    let residue = if x.is_sign_negative() {
        magnitude.wrapping_neg()
    } else {
        magnitude
    };
    if width == 64 {
        residue
    } else {
        residue & ((1_u64 << width) - 1)
    }
}

/// Restricted float lehnt auch endliche Eingaben ab, die auf unendlich runden.
pub fn float_from_number(x: f64) -> Result<f32, TypeError> {
    let y = x as f32;
    if y.is_finite() { Ok(y) } else { Err(TypeError) }
}

pub fn unrestricted_float_from_number(x: f64) -> f32 {
    if x.is_nan() {
        f32::from_bits(0x7fc0_0000)
    } else {
        x as f32
    }
}

pub fn double_from_number(x: f64) -> Result<f64, TypeError> {
    if x.is_finite() { Ok(x) } else { Err(TypeError) }
}

pub fn unrestricted_double_from_number(x: f64) -> f64 {
    if x.is_nan() {
        f64::from_bits(0x7ff8_0000_0000_0000)
    } else {
        x
    }
}

/// Beide IDL-float-Arten haben für NaN dieselbe JS-Repräsentation.
pub fn float_to_number(x: f32) -> f64 {
    unrestricted_double_from_number(f64::from(x))
}

#[cfg(test)]
mod tests;
