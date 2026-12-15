//! X25519 nach RFC 7748 (Januar 2016), §§4.1, 5 und 6.1.

use std::{fmt, hint::black_box};

use crate::{tags_equal, wipe};

/// Die kodierte u-Koordinate des Basispunkts nach RFC 7748 §6.1.
pub const X25519_BASEPOINT: [u8; 32] = {
    let mut point = [0; 32];
    point[0] = 9;
    point
};

/// Fehler bei der X25519-Schlüsselvereinbarung.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum X25519Error {
    /// Der Anbieter unterstützt X25519 nicht.
    Unsupported,
    /// Die Multiplikation ergibt eine u-Koordinate aus lauter Nullbytes.
    AllZero,
}

impl fmt::Display for X25519Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Unsupported => "Der Anbieter unterstützt X25519 nicht.",
            Self::AllZero => "Das X25519-Ergebnis besteht aus lauter Nullbytes.",
        })
    }
}

impl std::error::Error for X25519Error {}

const RADIX_BITS: u32 = 51;
const MASK: u64 = (1 << RADIX_BITS) - 1;
const WIDE_MASK: u128 = (1 << RADIX_BITS) - 1;
const A24: u128 = 121_665;

/// Fünf Glieder zur Basis 2⁵¹. Jedes Glied hat höchstens 51 Bits.
/// Repräsentanten ab p werden erst beim Kodieren kanonisch reduziert.
#[derive(Clone, Copy)]
pub(super) struct Field([u64; 5]);

impl Field {
    pub(super) const ZERO: Self = Self([0; 5]);
    pub(super) const ONE: Self = Self([1, 0, 0, 0, 0]);

    pub(super) fn decode(bytes: &[u8; 32]) -> Self {
        let [a, b, c, d] = std::array::from_fn(|i| u64::from_le_bytes(bytes.as_chunks::<8>().0[i]));
        // Die Maske am obersten Glied verwirft auch Bit 255 der Eingabe.
        Self([
            a & MASK,
            ((a >> 51) | (b << 13)) & MASK,
            ((b >> 38) | (c << 26)) & MASK,
            ((c >> 25) | (d << 39)) & MASK,
            (d >> 12) & MASK,
        ])
    }

    pub(super) fn encode(&mut self) -> [u8; 32] {
        let limbs = &mut self.0;
        // Ein Übertrag über Bit 254 bei der Addition von 19 zeigt x ≥ p.
        // In diesem Fall ist die Addition modulo 2²⁵⁵ gleich x − p.
        let mut carry = 19;
        for &limb in limbs.iter() {
            carry = (limb + carry) >> RADIX_BITS;
        }
        limbs[0] += 19 * carry;
        for i in 0..4 {
            limbs[i + 1] += limbs[i] >> RADIX_BITS;
            limbs[i] &= MASK;
        }
        let [a, b, c, d, e] = *limbs;
        let words = [
            a | (b << 51),
            (b >> 13) | (c << 38),
            (c >> 26) | (d << 25),
            (d >> 39) | ((e & MASK) << 12),
        ];
        let mut bytes = [0; 32];
        for (destination, word) in bytes.as_chunks_mut::<8>().0.iter_mut().zip(words) {
            *destination = word.to_le_bytes();
        }
        bytes
    }

    fn reduce(mut limbs: [u128; 5]) -> Self {
        // 2²⁵⁵ ≡ 19 modulo p. Jedes Eingabeglied ist kleiner als
        // 2¹⁰⁹. Nach dem ersten Umlauf kann nur das unterste Glied
        // zu groß sein. Der zweite Umlauf kann höchstens noch 19
        // dazuzählen. Dann ist das nächste Glied durch den Umlauf null.
        for _ in 0..2 {
            for i in 0..4 {
                limbs[i + 1] += limbs[i] >> RADIX_BITS;
                limbs[i] &= WIDE_MASK;
            }
            limbs[0] += 19 * (limbs[4] >> RADIX_BITS);
            limbs[4] &= WIDE_MASK;
        }
        limbs[1] += limbs[0] >> RADIX_BITS;
        Self(limbs.map(|limb| u64::try_from(limb & WIDE_MASK).expect("51 Bits")))
    }

    pub(super) fn add(self, right: Self) -> Self {
        Self::reduce(std::array::from_fn(|i| u128::from(self.0[i] + right.0[i])))
    }

    pub(super) fn sub(self, right: Self) -> Self {
        // 2p gliedweise addieren, damit bei der Subtraktion kein
        // Übertrag mit negativem Vorzeichen auftreten kann.
        let twice_modulus = [2 * (MASK - 18), 2 * MASK, 2 * MASK, 2 * MASK, 2 * MASK];
        Self::reduce(std::array::from_fn(|i| {
            u128::from(self.0[i] + twice_modulus[i] - right.0[i])
        }))
    }

    pub(super) fn mul(self, right: Self) -> Self {
        let [a, b, c, d, e] = self.0.map(u128::from);
        let [f, g, h, i, j] = right.0.map(u128::from);
        // Die Produkte ab Glied fünf tragen bei der Reduktion den Faktor 19.
        Self::reduce([
            a * f + 19 * (b * j + c * i + d * h + e * g),
            a * g + b * f + 19 * (c * j + d * i + e * h),
            a * h + b * g + c * f + 19 * (d * j + e * i),
            a * i + b * h + c * g + d * f + 19 * e * j,
            a * j + b * i + c * h + d * g + e * f,
        ])
    }

    fn mul_a24(self) -> Self {
        Self::reduce(self.0.map(|limb| u128::from(limb) * A24))
    }

    pub(super) fn square(self) -> Self {
        self.mul(self)
    }

    fn square_n(mut self, count: u32) -> Self {
        for _ in 0..count {
            self = self.square();
        }
        self
    }

    pub(super) fn invert(self) -> Self {
        // Die feste Kette berechnet x^(p−2) = x^(2²⁵⁵−21).
        // Ab x31 ergänzt Quadrieren mit anschließender Multiplikation
        // zusammenhängende Folgen von Einsen im Exponenten.
        let x2 = self.square();
        let x9 = x2.square_n(2).mul(self);
        let x11 = x9.mul(x2);
        let x31 = x11.square().mul(x9);
        let ones10 = x31.square_n(5).mul(x31);
        let ones20 = ones10.square_n(10).mul(ones10);
        let ones40 = ones20.square_n(20).mul(ones20);
        let ones50 = ones40.square_n(10).mul(ones10);
        let ones100 = ones50.square_n(50).mul(ones50);
        let ones200 = ones100.square_n(100).mul(ones100);
        let ones250 = ones200.square_n(50).mul(ones50);
        ones250.square_n(5).mul(x11)
    }

    fn conditional_swap(left: &mut Self, right: &mut Self, mask: u64) {
        for (left, right) in left.0.iter_mut().zip(&mut right.0) {
            let difference = (*left ^ *right) & mask;
            *left ^= difference;
            *right ^= difference;
        }
    }
}

struct Ladder {
    x2: Field,
    z2: Field,
    x3: Field,
    z3: Field,
}

impl Ladder {
    fn swap(&mut self, bit: u8) {
        let mask = black_box(0_u64.wrapping_sub(u64::from(bit)));
        Field::conditional_swap(&mut self.x2, &mut self.x3, mask);
        Field::conditional_swap(&mut self.z2, &mut self.z3, mask);
    }

    fn step(&mut self, u: Field) {
        // Die Bezeichnungen folgen der Montgomery-Leiter aus RFC 7748 §5.
        let a = self.x2.add(self.z2);
        let aa = a.square();
        let b = self.x2.sub(self.z2);
        let bb = b.square();
        let e = aa.sub(bb);
        let c = self.x3.add(self.z3);
        let d = self.x3.sub(self.z3);
        let da = d.mul(a);
        let cb = c.mul(b);
        self.x3 = da.add(cb).square();
        self.z3 = u.mul(da.sub(cb).square());
        self.x2 = aa.mul(bb);
        self.z2 = e.mul(aa.add(e.mul_a24()));
    }
}

impl Drop for Ladder {
    fn drop(&mut self) {
        for coordinate in [&mut self.x2, &mut self.z2, &mut self.x3, &mut self.z3] {
            wipe(&mut coordinate.0);
        }
    }
}

fn multiply(private: &[u8; 32], peer: &[u8; 32]) -> [u8; 32] {
    let mut scalar = *private;
    scalar[0] &= 248;
    scalar[31] = (scalar[31] & 127) | 64;
    let u = Field::decode(peer);
    let mut ladder = Ladder {
        x2: Field::ONE,
        z2: Field::ZERO,
        x3: u,
        z3: Field::ONE,
    };
    let mut previous = 0;
    for index in (0..255).rev() {
        let bit = (scalar[index / 8] >> (index % 8)) & 1;
        ladder.swap(previous ^ bit);
        previous = bit;
        ladder.step(u);
    }
    ladder.swap(previous);
    wipe(&mut scalar);

    let mut inverse = ladder.z2.invert();
    let mut affine = ladder.x2.mul(inverse);
    let bytes = affine.encode();
    wipe(&mut inverse.0);
    wipe(&mut affine.0);
    bytes
}

pub(crate) fn exchange(
    private: &[u8; 32],
    peer: &[u8; 32],
    output: &mut [u8; 32],
) -> Result<(), X25519Error> {
    let mut shared = multiply(private, peer);
    let result = if tags_equal(&shared, &[0; 32]) {
        Err(X25519Error::AllZero)
    } else {
        output.copy_from_slice(&shared);
        Ok(())
    };
    wipe(&mut shared);
    result
}
