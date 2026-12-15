//! RSAVP1 und EMSA nach RFC 8017 §§5, 8 und 9. Alle Operanden sind
//! öffentlich. Die variable Laufzeit ist für private Operationen ungeeignet.
use crate::{Builtin, HashAlgorithm, Provider};

#[derive(Clone, Copy, Debug)]
pub struct RsaKey<'a> {
    /// Vorzeichenlos, Big Endian, 2048 bis 8192 Bits ohne führende Null.
    pub modulus: &'a [u8],
    /// Ungerade und mindestens 3.
    pub exponent: u32,
}

#[derive(Clone, Copy, Debug)]
pub enum RsaPadding {
    Pkcs1v15,
    /// MGF1 mit dem gewählten Nachrichtenhash. Für TLS 1.3 gilt
    /// salt_len = Hashlänge. Die Länge wird nie automatisch erkannt.
    Pss {
        salt_len: usize,
    },
}

fn words(bytes: &[u8]) -> Vec<u64> {
    bytes
        .rchunks(8)
        .map(|part| part.iter().fold(0u64, |x, &v| x << 8 | u64::from(v)))
        .collect()
}

// Einmalige Reduktion für (high · R + x) < 2n mit R = 2^(64 · Wortzahl).
fn reduce(x: &mut [u64], high: bool, n: &[u64]) {
    if high || x.iter().rev().cmp(n.iter().rev()).is_ge() {
        let mut borrow = false;
        for (a, &b) in x.iter_mut().zip(n) {
            (*a, borrow) = a.borrowing_sub(b, borrow);
        }
        debug_assert_eq!(borrow, high);
    }
}

fn accumulate(t: &mut [u64], a: u64, b: &[u64]) {
    let mut carry = 0u128;
    for (out, &v) in t.iter_mut().zip(b) {
        let sum = u128::from(*out) + u128::from(a) * u128::from(v) + carry;
        *out = sum as u64;
        carry = sum >> 64;
    }
    for out in &mut t[b.len()..] {
        if carry == 0 {
            break;
        }
        let sum = u128::from(*out) + carry;
        *out = sum as u64;
        carry = sum >> 64;
    }
    debug_assert_eq!(carry, 0);
}

fn public_power(sig: &[u8], key: RsaKey<'_>) -> Vec<u8> {
    let n = words(key.modulus);
    let len = n.len();
    let mut base = words(sig);
    // Eintritt in die Montgomery-Darstellung durch Multiplikation mit R.
    for _ in 0..64 * len {
        let mut carry = false;
        for v in &mut base {
            (*v, carry) = v.carrying_add(*v, carry);
        }
        reduce(&mut base, carry, &n);
    }
    let mut inv = 1u64;
    for _ in 0..6 {
        inv = inv.wrapping_mul(2u64.wrapping_sub(n[0].wrapping_mul(inv)));
    }
    let mut t = vec![0; 2 * len + 1];
    let mut mul = |a: &[u64], b: &[u64]| {
        t.fill(0);
        for (i, &word) in a.iter().enumerate() {
            accumulate(&mut t[i..], word, b);
            let q = t[i].wrapping_mul(inv.wrapping_neg());
            accumulate(&mut t[i..], q, &n);
            debug_assert_eq!(t[i], 0);
        }
        let mut out = t[len..2 * len].to_vec();
        reduce(&mut out, t[2 * len] != 0, &n);
        out
    };
    let mut result = base.clone();
    for bit in (0..key.exponent.ilog2()).rev() {
        result = mul(&result, &result);
        if key.exponent & (1 << bit) != 0 {
            result = mul(&result, &base);
        }
    }
    let mut bytes: Vec<_> = mul(&result, &[1])
        .into_iter()
        .flat_map(u64::to_le_bytes)
        .collect();
    bytes.truncate(sig.len());
    bytes.reverse();
    bytes
}

pub(super) fn verify(
    key: RsaKey<'_>,
    padding: RsaPadding,
    alg: HashAlgorithm,
    msg: &[u8],
    sig: &[u8],
) -> bool {
    let n = key.modulus;
    if !(256..=1024).contains(&n.len())
        || n[0] == 0
        || n[n.len() - 1] & 1 == 0
        || key.exponent < 3
        || key.exponent & 1 == 0
        || sig.len() != n.len()
        || sig >= n
    {
        return false;
    }
    let bits = n.len() * 8 - n[0].leading_zeros() as usize;
    if bits < 2048 {
        return false;
    }
    let mut em = public_power(sig, key);
    let digest = Builtin.digest(alg, msg);
    match padding {
        RsaPadding::Pkcs1v15 => v15(&em, alg, digest.as_bytes()),
        RsaPadding::Pss { salt_len } => pss(&mut em, bits - 1, alg, digest.as_bytes(), salt_len),
    }
}

fn v15(em: &[u8], alg: HashAlgorithm, digest: &[u8]) -> bool {
    // Exakter DER-DigestInfo einschließlich NULL, keine Restbytes.
    let oid = match alg {
        HashAlgorithm::Sha256 => 1,
        HashAlgorithm::Sha384 => 2,
        HashAlgorithm::Sha512 => 3,
    };
    let h = digest.len() as u8;
    let prefix = [
        0x30,
        h + 17,
        0x30,
        13,
        6,
        9,
        0x60,
        0x86,
        0x48,
        1,
        0x65,
        3,
        4,
        2,
        oid,
        5,
        0,
        4,
        h,
    ];
    let sep = em.len() - digest.len() - prefix.len() - 1;
    em.starts_with(&[0, 1])
        && sep >= 10
        && em[2..sep].iter().all(|&x| x == 255)
        && em[sep] == 0
        && em[sep + 1..].starts_with(&prefix)
        && em.ends_with(digest)
}

fn pss(em: &mut [u8], bits: usize, alg: HashAlgorithm, digest: &[u8], salt: usize) -> bool {
    let len = bits.div_ceil(8);
    let h = digest.len();
    let (leading, em) = em.split_at_mut(em.len() - len);
    if leading.iter().any(|&v| v != 0) || salt > len - h - 2 || em[len - 1] != 0xbc {
        return false;
    }
    let (db, tail) = em.split_at_mut(len - h - 1);
    let expected = &tail[..h];
    let mask = 0xffu8 >> (8 * len - bits);
    if db[0] & !mask != 0 {
        return false;
    }
    for (i, chunk) in db.chunks_mut(h).enumerate() {
        let mut ctx = Builtin.hash(alg);
        ctx.update(expected);
        ctx.update(&(i as u32).to_be_bytes());
        for (v, &m) in chunk.iter_mut().zip(ctx.finish().as_bytes()) {
            *v ^= m;
        }
    }
    db[0] &= mask;
    let sep = db.len() - salt - 1;
    if db[sep] != 1 || db[..sep].iter().any(|&x| x != 0) {
        return false;
    }
    let mut ctx = Builtin.hash(alg);
    ctx.update(&[0; 8]);
    ctx.update(digest);
    ctx.update(&db[sep + 1..]);
    ctx.finish().as_bytes() == expected
}
