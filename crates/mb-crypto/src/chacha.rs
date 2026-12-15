//! ChaCha20-Poly1305 (RFC 8439 §2.8). Schleifen und Speicherzugriffe
//! hängen nur von öffentlichen Längen ab. Keine Tabellen mit geheimem Index.
use crate::{tags_equal, wipe};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChaChaError {
    Unsupported,
    TooLong,
    Authentication,
}

fn word(bytes: &[u8]) -> u32 {
    u32::from_le_bytes(bytes[..4].try_into().unwrap())
}

fn block(key: &[u8; 32], nonce: &[u8; 12], counter: u32) -> [u8; 64] {
    let mut init = [0u32; 16];
    init[..4].copy_from_slice(&[0x61707865, 0x3320646e, 0x79622d32, 0x6b206574]);
    for (out, k) in init[4..12].iter_mut().zip(key.as_chunks::<4>().0) {
        *out = word(k);
    }
    init[12] = counter;
    for (out, v) in init[13..].iter_mut().zip(nonce.as_chunks::<4>().0) {
        *out = word(v);
    }
    let mut x = init;
    for _ in 0..10 {
        for (a, b, c, d) in [
            (0, 4, 8, 12),
            (1, 5, 9, 13),
            (2, 6, 10, 14),
            (3, 7, 11, 15),
            (0, 5, 10, 15),
            (1, 6, 11, 12),
            (2, 7, 8, 13),
            (3, 4, 9, 14),
        ] {
            for (p, q) in [(16, 12), (8, 7)] {
                x[a] = x[a].wrapping_add(x[b]);
                x[d] = (x[d] ^ x[a]).rotate_left(p);
                x[c] = x[c].wrapping_add(x[d]);
                x[b] = (x[b] ^ x[c]).rotate_left(q);
            }
        }
    }
    let mut out = [0; 64];
    for (i, dest) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        dest.copy_from_slice(&x[i].wrapping_add(init[i]).to_le_bytes());
    }
    wipe(&mut init);
    wipe(&mut x);
    out
}

fn crypt(key: &[u8; 32], nonce: &[u8; 12], data: &mut [u8]) {
    for (i, chunk) in data.chunks_mut(64).enumerate() {
        let mut stream = block(key, nonce, i as u32 + 1);
        for (v, k) in chunk.iter_mut().zip(&stream) {
            *v ^= *k;
        }
        wipe(&mut stream);
    }
}

const MASK: u64 = (1 << 26) - 1;
fn limbs(x: u128) -> [u64; 5] {
    std::array::from_fn(|i| ((x >> (26 * i)) as u64) & MASK)
}

// Fünf Wörter zur Basis 2^26. Wegen 2^130 ≡ 5 (mod 2^130−5)
// fließen hohe Produkte mit Faktor 5 in die unteren Wörter ein.
struct Poly {
    r: [u64; 5],
    h: [u64; 5],
}
impl Drop for Poly {
    fn drop(&mut self) {
        wipe(&mut self.r);
        wipe(&mut self.h);
    }
}
impl Poly {
    fn absorb(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(16) {
            // AEAD füllt jede Teilnachricht separat mit Nullen auf.
            let mut buf = [0; 16];
            buf[..chunk.len()].copy_from_slice(chunk);
            let mut m = limbs(u128::from_le_bytes(buf));
            m[4] |= 1 << 24;
            for (a, v) in self.h.iter_mut().zip(m) {
                *a += v;
            }
            let mut product = [0u64; 5];
            for (i, &a) in self.h.iter().enumerate() {
                for (j, &b) in self.r.iter().enumerate() {
                    product[(i + j) % 5] += a * b * if i + j >= 5 { 5 } else { 1 };
                }
            }
            // Jedes Produktwort bleibt unter 2^59. Zwei Durchgänge
            // lassen nur einen kleinen Übertrag in h[0] stehen.
            for _ in 0..2 {
                for i in 0..5 {
                    let carry = product[i] >> 26;
                    product[i] &= MASK;
                    product[(i + 1) % 5] += carry * if i == 4 { 5 } else { 1 };
                }
            }
            self.h = product;
            wipe(&mut product);
        }
    }

    fn finish(&mut self, s: u128) -> [u8; 16] {
        // h+5 läuft genau für h >= p über Bit 129 hinaus.
        let mut carry = 5;
        let mut low = 0u128;
        for (i, word) in self.h.iter().enumerate() {
            let v = word + carry;
            carry = v >> 26;
            low |= u128::from(v & MASK) << (26 * i);
        }
        let correction = 5 & u128::from(carry).wrapping_sub(1);
        low.wrapping_sub(correction).wrapping_add(s).to_le_bytes()
    }
}

fn tag(key: &[u8; 32], nonce: &[u8; 12], aad: &[u8], data: &[u8]) -> [u8; 16] {
    let mut first = block(key, nonce, 0);
    let r =
        u128::from_le_bytes(first[..16].try_into().unwrap()) & 0x0ffffffc0ffffffc0ffffffc0fffffff;
    let s = u128::from_le_bytes(first[16..32].try_into().unwrap());
    wipe(&mut first);
    let mut poly = Poly {
        r: limbs(r),
        h: [0; 5],
    };
    poly.absorb(aad);
    poly.absorb(data);
    let mut lengths = [0; 16];
    lengths[..8].copy_from_slice(&(aad.len() as u64).to_le_bytes());
    lengths[8..].copy_from_slice(&(data.len() as u64).to_le_bytes());
    poly.absorb(&lengths);
    poly.finish(s)
}

fn check(len: usize) -> Result<(), ChaChaError> {
    if len.div_ceil(64) > u32::MAX as usize {
        Err(ChaChaError::TooLong)
    } else {
        Ok(())
    }
}

pub(super) fn seal(
    key: &[u8; 32],
    nonce: &[u8; 12],
    aad: &[u8],
    data: &mut [u8],
) -> Result<[u8; 16], ChaChaError> {
    check(data.len())?;
    crypt(key, nonce, data);
    Ok(tag(key, nonce, aad, data))
}
pub(super) fn open(
    key: &[u8; 32],
    nonce: &[u8; 12],
    aad: &[u8],
    expected: &[u8; 16],
    data: &mut [u8],
) -> Result<(), ChaChaError> {
    check(data.len())?;
    let mut actual = tag(key, nonce, aad, data);
    let ok = tags_equal(&actual, expected);
    wipe(&mut actual);
    if !ok {
        return Err(ChaChaError::Authentication);
    }
    crypt(key, nonce, data);
    Ok(())
}
