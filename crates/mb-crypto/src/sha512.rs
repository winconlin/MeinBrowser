//! SHA-384 und SHA-512 nach FIPS 180-4 (August 2015), Abschnitte 6.5
//! und 6.4. Beide Verfahren verwenden dieselbe Kompression. SHA-384
//! hat einen eigenen Anfangswert und gibt sechs der acht Wörter aus.
//! Wie bei SHA-256 besteht die Nachricht aus ganzen Bytes.

use crate::{Digest, HashAlgorithm, HashContext, wipe};

#[cfg(test)]
mod tests;

pub(crate) const BLOCK: usize = 128;
const LENGTH_BYTES: usize = 16;
const MAX_BYTES: u128 = u128::MAX >> 3;

/// Die 80 Rundkonstanten aus FIPS 180-4, Abschnitt 4.2.3.
#[rustfmt::skip]
const K: [u64; 80] = [
    0x428a2f98d728ae22, 0x7137449123ef65cd, 0xb5c0fbcfec4d3b2f, 0xe9b5dba58189dbbc,
    0x3956c25bf348b538, 0x59f111f1b605d019, 0x923f82a4af194f9b, 0xab1c5ed5da6d8118,
    0xd807aa98a3030242, 0x12835b0145706fbe, 0x243185be4ee4b28c, 0x550c7dc3d5ffb4e2,
    0x72be5d74f27b896f, 0x80deb1fe3b1696b1, 0x9bdc06a725c71235, 0xc19bf174cf692694,
    0xe49b69c19ef14ad2, 0xefbe4786384f25e3, 0x0fc19dc68b8cd5b5, 0x240ca1cc77ac9c65,
    0x2de92c6f592b0275, 0x4a7484aa6ea6e483, 0x5cb0a9dcbd41fbd4, 0x76f988da831153b5,
    0x983e5152ee66dfab, 0xa831c66d2db43210, 0xb00327c898fb213f, 0xbf597fc7beef0ee4,
    0xc6e00bf33da88fc2, 0xd5a79147930aa725, 0x06ca6351e003826f, 0x142929670a0e6e70,
    0x27b70a8546d22ffc, 0x2e1b21385c26c926, 0x4d2c6dfc5ac42aed, 0x53380d139d95b3df,
    0x650a73548baf63de, 0x766a0abb3c77b2a8, 0x81c2c92e47edaee6, 0x92722c851482353b,
    0xa2bfe8a14cf10364, 0xa81a664bbc423001, 0xc24b8b70d0f89791, 0xc76c51a30654be30,
    0xd192e819d6ef5218, 0xd69906245565a910, 0xf40e35855771202a, 0x106aa07032bbd1b8,
    0x19a4c116b8d2d0c8, 0x1e376c085141ab53, 0x2748774cdf8eeb99, 0x34b0bcb5e19b48a8,
    0x391c0cb3c5c95a63, 0x4ed8aa4ae3418acb, 0x5b9cca4f7763e373, 0x682e6ff3d6b2b8a3,
    0x748f82ee5defb2fc, 0x78a5636f43172f60, 0x84c87814a1f0ab72, 0x8cc702081a6439ec,
    0x90befffa23631e28, 0xa4506cebde82bde9, 0xbef9a3f7b2c67915, 0xc67178f2e372532b,
    0xca273eceea26619c, 0xd186b8c721c0c207, 0xeada7dd6cde0eb1e, 0xf57d4f7fee6ed178,
    0x06f067aa72176fba, 0x0a637dc5a2c898a6, 0x113f9804bef90dae, 0x1b710b35131c471b,
    0x28db77f523047d84, 0x32caab7b40c72493, 0x3c9ebe0a15c9bebc, 0x431d67c49c100d4c,
    0x4cc5d4becb3e42b6, 0x597f299cfc657e2a, 0x5fcb6fab3ad6faec, 0x6c44198c4a475817,
];

/// Anfangswert von SHA-384 aus Abschnitt 5.3.4.
const H384: [u64; 8] = [
    0xcbbb9d5dc1059ed8,
    0x629a292a367cd507,
    0x9159015a3070dd17,
    0x152fecd8f70e5939,
    0x67332667ffc00b31,
    0x8eb44a8768581511,
    0xdb0c2e0d64f98fa7,
    0x47b5481dbefa4fa4,
];

/// Anfangswert von SHA-512 aus Abschnitt 5.3.5.
const H512: [u64; 8] = [
    0x6a09e667f3bcc908,
    0xbb67ae8584caa73b,
    0x3c6ef372fe94f82b,
    0xa54ff53a5f1d36f1,
    0x510e527fade682d1,
    0x9b05688c2b3e6c1f,
    0x1f83d9abfb41bd6b,
    0x5be0cd19137e2179,
];

/// Laufender Hash für SHA-384 oder SHA-512.
pub(crate) struct Sha512 {
    algorithm: HashAlgorithm,
    state: [u64; 8],
    buffer: [u8; BLOCK],
    /// Zahl belegter Bytes im letzten, unvollständigen Block.
    filled: usize,
    /// Länge in Bytes. In Bit muss sie in das 128-Bit-Längenfeld passen.
    length: u128,
}

impl Sha512 {
    pub(crate) fn new_384() -> Self {
        Self::new(HashAlgorithm::Sha384, H384)
    }

    pub(crate) fn new_512() -> Self {
        Self::new(HashAlgorithm::Sha512, H512)
    }

    fn new(algorithm: HashAlgorithm, state: [u64; 8]) -> Self {
        Self {
            algorithm,
            state,
            buffer: [0; BLOCK],
            filled: 0,
            length: 0,
        }
    }

    pub(crate) fn digest(mut self, data: &[u8]) -> Digest {
        self.update(data);
        self.finalize()
    }

    pub(crate) fn update(&mut self, data: &[u8]) {
        self.update_inner::<false>(data);
    }

    pub(crate) fn update_inner<const SECRET: bool>(&mut self, data: &[u8]) {
        self.length = u128::try_from(data.len())
            .ok()
            .and_then(|added| self.length.checked_add(added))
            .filter(|&length| length <= MAX_BYTES)
            .expect("Die Nachricht ist länger als 2^128 - 1 Bit (FIPS 180-4, 5.1.2).");

        let mut data = data;
        if self.filled != 0 {
            let take = (BLOCK - self.filled).min(data.len());
            let (head, rest) = data.split_at_checked(take).expect("höchstens Eingabelänge");
            let end = self.filled + take;
            self.buffer
                .get_mut(self.filled..end)
                .expect("Teil eines Blocks")
                .copy_from_slice(head);
            self.filled = end;
            if end < BLOCK {
                return;
            }
            compress_inner::<SECRET>(&mut self.state, &self.buffer);
            if SECRET {
                wipe(&mut self.buffer);
            }
            data = rest;
        }

        let (blocks, rest) = data.as_chunks::<BLOCK>();
        for block in blocks {
            compress_inner::<SECRET>(&mut self.state, block);
        }
        self.buffer
            .get_mut(..rest.len())
            .expect("Rest kürzer als ein Block")
            .copy_from_slice(rest);
        self.filled = rest.len();
    }

    fn finalize(mut self) -> Digest {
        let mut bytes = [0; Digest::MAX_OUTPUT_LEN];
        self.finalize_into::<false>(&mut bytes);
        Digest::new(self.algorithm, bytes)
    }

    pub(crate) fn finalize_into<const SECRET: bool>(&mut self, bytes: &mut [u8]) {
        // Abschnitt 5.1.2. Nach dem letzten Byte folgt ein gesetztes Bit.
        // Die Bitlänge steht in den letzten 16 Bytes des letzten Blocks.
        let mut tail = [0; 2 * BLOCK];
        tail[..self.filled]
            .copy_from_slice(self.buffer.get(..self.filled).expect("Teil eines Blocks"));
        tail[self.filled] = 0x80;
        let end = if self.filled < BLOCK - LENGTH_BYTES {
            BLOCK
        } else {
            2 * BLOCK
        };
        tail[end - LENGTH_BYTES..end].copy_from_slice(&(self.length << 3).to_be_bytes());
        let (blocks, _) = tail[..end].as_chunks::<BLOCK>();
        for block in blocks {
            compress_inner::<SECRET>(&mut self.state, block);
        }

        let (words, _) = bytes.as_chunks_mut::<8>();
        for (slot, word) in words
            .iter_mut()
            .zip(&self.state)
            .take(self.algorithm.output_len() / 8)
        {
            *slot = word.to_be_bytes();
        }
        if SECRET {
            wipe(&mut tail);
        }
    }

    pub(crate) fn wipe(&mut self) {
        wipe(&mut self.state);
        wipe(&mut self.buffer);
    }
}

impl HashContext for Sha512 {
    fn update(&mut self, data: &[u8]) {
        Sha512::update(self, data);
    }

    fn finish(self: Box<Self>) -> Digest {
        Sha512::finalize(*self)
    }
}

/// Verarbeitet einen 1024-Bit-Block nach Abschnitt 6.4.2.
#[cfg(test)]
fn compress(state: &mut [u64; 8], block: &[u8; BLOCK]) {
    compress_inner::<false>(state, block);
}

fn compress_inner<const SECRET: bool>(state: &mut [u64; 8], block: &[u8; BLOCK]) {
    let mut schedule = [0_u64; 80];
    let (words, _) = block.as_chunks::<8>();
    for (slot, word) in schedule.iter_mut().zip(words) {
        *slot = u64::from_be_bytes(*word);
    }
    for t in 16..schedule.len() {
        let x = schedule[t - 15];
        let y = schedule[t - 2];
        let sigma0 = x.rotate_right(1) ^ x.rotate_right(8) ^ (x >> 7);
        let sigma1 = y.rotate_right(19) ^ y.rotate_right(61) ^ (y >> 6);
        schedule[t] = sigma1
            .wrapping_add(schedule[t - 7])
            .wrapping_add(sigma0)
            .wrapping_add(schedule[t - 16]);
    }

    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
    for (&constant, &word) in K.iter().zip(&schedule) {
        let sigma1 = e.rotate_right(14) ^ e.rotate_right(18) ^ e.rotate_right(41);
        let choose = (e & f) ^ (!e & g);
        let t1 = h
            .wrapping_add(sigma1)
            .wrapping_add(choose)
            .wrapping_add(constant)
            .wrapping_add(word);
        let sigma0 = a.rotate_right(28) ^ a.rotate_right(34) ^ a.rotate_right(39);
        let majority = (a & b) ^ (a & c) ^ (b & c);
        let t2 = sigma0.wrapping_add(majority);
        [a, b, c, d, e, f, g, h] = [t1.wrapping_add(t2), a, b, c, d.wrapping_add(t1), e, f, g];
    }
    for (slot, value) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
        *slot = slot.wrapping_add(value);
    }
    if SECRET {
        wipe(&mut schedule);
    }
}
