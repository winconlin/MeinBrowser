//! Festbreitenarithmetik für die Primfelder und Gruppenordnungen von ECDSA.

/// Ganze Zahl mit dem niederwertigsten 64-Bit-Wort zuerst.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Uint<const N: usize>(pub(super) [u64; N]);

impl<const N: usize> Uint<N> {
    pub(super) const ZERO: Self = Self([0; N]);
    const ONE: Self = Self::small(1);

    const fn small(value: u64) -> Self {
        let mut words = [0; N];
        words[0] = value;
        Self(words)
    }

    /// Liest die Parameterkonstanten zur Übersetzungszeit.
    pub(super) const fn hex(text: &str) -> Self {
        let bytes = text.as_bytes();
        assert!(bytes.len() == N * 16);
        let mut words = [0; N];
        let mut i = 0;
        while i < bytes.len() {
            let digit = match bytes[i] {
                b'0'..=b'9' => bytes[i] - b'0',
                b'A'..=b'F' => bytes[i] - b'A' + 10,
                _ => panic!("Hexziffer"),
            };
            let word = &mut words[N - 1 - i / 16];
            *word = (*word << 4) | digit as u64;
            i += 1;
        }
        Self(words)
    }

    /// Liest höchstens N × 8 Bytes in Big-Endian-Reihenfolge.
    pub(super) fn from_bytes(bytes: &[u8]) -> Self {
        debug_assert!(bytes.len() <= N * 8);
        let mut output = Self::ZERO;
        for (destination, chunk) in output.0.iter_mut().zip(bytes.rchunks(8)) {
            let mut word = [0; 8];
            word.get_mut(8 - chunk.len()..)
                .expect("Wortgröße")
                .copy_from_slice(chunk);
            *destination = u64::from_be_bytes(word);
        }
        output
    }

    pub(super) const fn add(self, right: Self) -> (Self, bool) {
        let mut output = Self::ZERO;
        let mut carry = false;
        let mut i = 0;
        while i < N {
            let (word, first) = self.0[i].overflowing_add(right.0[i]);
            let (word, second) = word.overflowing_add(carry as u64);
            output.0[i] = word;
            carry = first || second;
            i += 1;
        }
        (output, carry)
    }

    const fn sub(self, right: Self) -> (Self, bool) {
        let mut output = Self::ZERO;
        let mut borrow = false;
        let mut i = 0;
        while i < N {
            let (word, first) = self.0[i].overflowing_sub(right.0[i]);
            let (word, second) = word.overflowing_sub(borrow as u64);
            output.0[i] = word;
            borrow = first || second;
            i += 1;
        }
        (output, borrow)
    }

    const fn after_carry(self, modulus: Self, carry: bool) -> Self {
        let (reduced, borrow) = self.sub(modulus);
        if carry || !borrow { reduced } else { self }
    }

    pub(super) fn below(self, limit: Self) -> bool {
        self.0.iter().rev().cmp(limit.0.iter().rev()).is_lt()
    }
}

/// Kanonischer Rest in Montgomery-Darstellung, x · R mod m.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Residue<const N: usize>(Uint<N>);

impl<const N: usize> Residue<N> {
    pub(super) const ZERO: Self = Self(Uint::ZERO);
}

pub(super) struct Modulus<const N: usize> {
    pub(super) value: Uint<N>,
    pub(super) one: Residue<N>,
    r_squared: Uint<N>,
    inverse_low_word: u64,
}

impl<const N: usize> Modulus<N> {
    pub(super) const fn new(value: Uint<N>) -> Self {
        // R = 2^(64N). Durch Verdoppeln entstehen R und R² modulo m.
        let mut power = Uint::ONE;
        let mut bit = 0;
        let mut one = Residue::ZERO;
        while bit < 128 * N {
            let (double, carry) = power.add(power);
            power = double.after_carry(value, carry);
            bit += 1;
            if bit == 64 * N {
                one = Residue(power);
            }
        }

        // Für das ungerade m liefert Newton aus einer korrekten Stelle
        // nach sechs Schritten die Inverse modulo 2⁶⁴.
        let low = value.0[0];
        let mut inverse = 1_u64;
        let mut step = 0;
        while step < 6 {
            inverse = inverse.wrapping_mul(2_u64.wrapping_sub(low.wrapping_mul(inverse)));
            step += 1;
        }
        Self {
            value,
            one,
            r_squared: power,
            inverse_low_word: inverse.wrapping_neg(),
        }
    }

    /// Das Argument passt in N Wörter. Bei diesen Modulen genügt eine
    /// Subtraktion, weil ihr höchstes Bit gesetzt ist.
    pub(super) fn reduce(&self, value: Uint<N>) -> Uint<N> {
        value.after_carry(self.value, false)
    }

    pub(super) fn encode(&self, value: Uint<N>) -> Residue<N> {
        Residue(self.product(value, self.r_squared))
    }

    pub(super) fn decode(&self, value: Residue<N>) -> Uint<N> {
        self.product(value.0, Uint::ONE)
    }

    pub(super) fn add(&self, left: Residue<N>, right: Residue<N>) -> Residue<N> {
        let (sum, carry) = left.0.add(right.0);
        Residue(sum.after_carry(self.value, carry))
    }

    pub(super) fn sub(&self, left: Residue<N>, right: Residue<N>) -> Residue<N> {
        let (difference, borrow) = left.0.sub(right.0);
        Residue(if borrow {
            difference.add(self.value).0
        } else {
            difference
        })
    }

    pub(super) fn mul(&self, left: Residue<N>, right: Residue<N>) -> Residue<N> {
        Residue(self.product(left.0, right.0))
    }

    pub(super) fn square(&self, value: Residue<N>) -> Residue<N> {
        self.mul(value, value)
    }

    pub(super) fn invert(&self, value: Residue<N>) -> Residue<N> {
        // m ist prim. a^(m−2) ist die Inverse für a ≠ 0.
        let exponent = self.value.sub(Uint::small(2)).0;
        let mut result = self.one;
        for word in exponent.0.into_iter().rev() {
            for bit in (0..64).rev() {
                result = self.square(result);
                if word >> bit & 1 != 0 {
                    result = self.mul(result, value);
                }
            }
        }
        result
    }

    fn product(&self, left: Uint<N>, right: Uint<N>) -> Uint<N> {
        // Zwei mal höchstens sechs Wörter und ein Wort für den Übertrag.
        let mut wide = [0; 13];
        for (i, factor) in left.0.into_iter().enumerate() {
            wide[i + N] = add_product(&mut wide[i..i + N], factor, &right.0);
        }

        // Montgomery-Reduktion. Die Vielfachen von m setzen in jedem
        // Schritt ein niederwertiges Wort auf null. Die oberen Wörter
        // enthalten danach ab · R⁻¹ und sind insgesamt kleiner als 2m.
        for i in 0..N {
            let factor = wide[i].wrapping_mul(self.inverse_low_word);
            let mut carry = add_product(&mut wide[i..i + N], factor, &self.value.0);
            for word in &mut wide[i + N..=2 * N] {
                let (sum, overflow) = word.overflowing_add(carry);
                *word = sum;
                if !overflow {
                    break;
                }
                carry = 1;
            }
        }
        let upper = Uint(std::array::from_fn(|i| wide[N + i]));
        upper.after_carry(self.value, wide[2 * N] != 0)
    }
}

fn add_product(words: &mut [u64], factor: u64, right: &[u64]) -> u64 {
    let mut carry = 0;
    for (word, limb) in words.iter_mut().zip(right) {
        // (2⁶⁴ − 1)² + 2(2⁶⁴ − 1) = 2¹²⁸ − 1.
        let total = u128::from(factor) * u128::from(*limb) + u128::from(*word) + u128::from(carry);
        *word = u64::try_from(total & u128::from(u64::MAX)).expect("unteres Wort");
        carry = u64::try_from(total >> 64).expect("oberes Wort");
    }
    carry
}
