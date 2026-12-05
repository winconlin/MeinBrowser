//! X25519 gegen ein Modell mit binärer Feldmultiplikation und modularer
//! Reduktion nach jeder Addition. Verzweigungen nach Daten sind hier erlaubt.

use mb_crypto::{Builtin, Provider, X25519Error};

pub fn x25519(data: &[u8]) {
    let Some((private, rest)) = data.split_first_chunk::<32>() else {
        return;
    };
    let Ok(peer) = <&[u8; 32]>::try_from(rest) else {
        return;
    };
    let expected = model(private, peer);
    let mut output = [0xA7; 32];
    let result = Builtin.x25519(private, peer, &mut output);
    if expected == [0; 32] {
        assert_eq!(result, Err(X25519Error::AllZero));
        assert_eq!(output, [0xA7; 32]);
    } else {
        assert_eq!(result, Ok(()));
        assert_eq!(output, expected);
    }
}

#[derive(Clone, Copy)]
struct Integer([u64; 4]);

impl Integer {
    const ZERO: Self = Self([0; 4]);
    const ONE: Self = Self([1, 0, 0, 0]);
    // p = 2²⁵⁵ − 19 nach §4.1.
    const MODULUS: Self = Self([u64::MAX - 18, u64::MAX, u64::MAX, u64::MAX >> 1]);

    fn decode(bytes: &[u8; 32]) -> Self {
        let words = bytes.as_chunks::<8>().0;
        let mut raw = std::array::from_fn(|i| u64::from_le_bytes(words[i]));
        raw[3] &= u64::MAX >> 1;
        Self(raw).reduce()
    }

    fn encode(self) -> [u8; 32] {
        let mut bytes = [0; 32];
        for (destination, word) in bytes.as_chunks_mut::<8>().0.iter_mut().zip(self.0) {
            *destination = word.to_le_bytes();
        }
        bytes
    }

    fn sub_raw(self, other: Self) -> (Self, bool) {
        let mut borrow = false;
        let limbs = std::array::from_fn(|i| {
            let (difference, first) = self.0[i].overflowing_sub(other.0[i]);
            let (difference, second) = difference.overflowing_sub(u64::from(borrow));
            borrow = first || second;
            difference
        });
        (Self(limbs), borrow)
    }

    fn reduce(self) -> Self {
        let (reduced, underflow) = self.sub_raw(Self::MODULUS);
        if underflow { self } else { reduced }
    }

    fn add(self, other: Self) -> Self {
        let mut carry = false;
        let limbs = std::array::from_fn(|i| {
            let (sum, first) = self.0[i].overflowing_add(other.0[i]);
            let (sum, second) = sum.overflowing_add(u64::from(carry));
            carry = first || second;
            sum
        });
        // Beide Summanden sind kleiner als 2²⁵⁵.
        assert!(!carry);
        Self(limbs).reduce()
    }

    fn sub(self, other: Self) -> Self {
        let (difference, underflow) = self.sub_raw(other);
        if underflow {
            let (gap, _) = other.sub_raw(self);
            Self::MODULUS.sub_raw(gap).0
        } else {
            difference
        }
    }

    fn mul(self, other: Self) -> Self {
        let mut term = self;
        let mut result = Self::ZERO;
        for word in other.0 {
            for bit in 0..64 {
                if word >> bit & 1 != 0 {
                    result = result.add(term);
                }
                term = term.add(term);
            }
        }
        result
    }

    fn square(self) -> Self {
        self.mul(self)
    }

    fn reciprocal(self) -> Self {
        let (exponent, _) = Self::MODULUS.sub_raw(Self([2, 0, 0, 0]));
        let mut power = Self::ONE;
        for bit in (0..255).rev() {
            power = power.square();
            if exponent.0[bit / 64] >> (bit % 64) & 1 != 0 {
                power = power.mul(self);
            }
        }
        power
    }
}

fn model(private: &[u8; 32], peer: &[u8; 32]) -> [u8; 32] {
    let coordinate = Integer::decode(peer);
    let (mut x, mut z) = (Integer::ONE, Integer::ZERO);
    let (mut next_x, mut next_z) = (coordinate, Integer::ONE);
    for bit in (0..255).rev() {
        // Die Maske aus §5 entspricht dem gesetzten Bit 254 und
        // den gelöschten Bits 255 und 0 bis 2.
        let set = bit == 254 || (bit >= 3 && private[bit / 8] >> (bit % 8) & 1 != 0);
        if set {
            std::mem::swap(&mut x, &mut next_x);
            std::mem::swap(&mut z, &mut next_z);
        }
        let sum = x.add(z);
        let difference = x.sub(z);
        let product_1 = sum.mul(next_x.sub(next_z));
        let product_2 = difference.mul(next_x.add(next_z));
        let sum_squared = sum.square();
        let difference_squared = difference.square();
        let gap = sum_squared.sub(difference_squared);
        // A² + 121665E = B² + 121666E, da E = A² − B².
        (x, z) = (
            sum_squared.mul(difference_squared),
            gap.mul(difference_squared.add(gap.mul(Integer([121_666, 0, 0, 0])))),
        );
        (next_x, next_z) = (
            product_1.add(product_2).square(),
            coordinate.mul(product_1.sub(product_2).square()),
        );
        if set {
            std::mem::swap(&mut x, &mut next_x);
            std::mem::swap(&mut z, &mut next_z);
        }
    }
    x.mul(z.reciprocal()).encode()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startdateien_und_leere_eingabe() {
        x25519(&[]);
        x25519(include_bytes!("../seeds/x25519/basispunkt"));
        x25519(include_bytes!("../seeds/x25519/nichtkanonisch"));
        x25519(include_bytes!("../seeds/x25519/nullkoordinate"));
    }
}
