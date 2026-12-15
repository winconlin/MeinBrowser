//! ML-KEM-768 nach FIPS 203. Zufallsbytes liefert der Aufrufer.
//! Nur das Sampling der öffentlichen Matrix hat variable Laufzeit.
//! Der Rest arbeitet mit festen Längen, öffentlichen Indizes und
//! Reduktionen durch die konstante Primzahl 3329.
mod keccak;
use crate::{tags_equal, wipe};
use keccak::{Sponge, g, h, shake};

pub type EncapsulationKey = [u8; 1184];
pub type DecapsulationKey = [u8; 2400];
pub type Ciphertext = [u8; 1088];

const Q: u32 = 3329;
struct Poly([u32; 256]);
impl Drop for Poly {
    fn drop(&mut self) {
        wipe(&mut self.0);
    }
}
type Vector = [Poly; 3];

const fn root(i: usize) -> u32 {
    let mut r = 1;
    let mut j = 0;
    while j < ((i as u8).reverse_bits() >> 1) {
        r = r * 17 % Q;
        j += 1;
    }
    r
}
const ROOTS: [u32; 128] = {
    let mut a = [0; 128];
    let mut i = 0;
    while i < 128 {
        a[i] = root(i);
        i += 1;
    }
    a
};

impl Poly {
    fn add(&mut self, b: &Self) {
        for (x, y) in self.0.iter_mut().zip(&b.0) {
            *x = (*x + y) % Q;
        }
    }

    // Algorithmen 9 und 10, sieben Stufen für 128 quadratische Faktoren.
    fn transform(&mut self, inverse: bool) {
        let mut k = if inverse { 127 } else { 1 };
        for stage in 0..7 {
            let len = if inverse { 2 << stage } else { 128 >> stage };
            for start in (0..256).step_by(2 * len) {
                let z = ROOTS[k];
                if inverse {
                    k -= 1;
                } else {
                    k += 1;
                }
                for j in start..start + len {
                    let a = self.0[j];
                    let b = self.0[j + len];
                    if inverse {
                        self.0[j] = (a + b) % Q;
                        self.0[j + len] = (b + Q - a) * z % Q;
                    } else {
                        let t = z * b % Q;
                        self.0[j] = (a + t) % Q;
                        self.0[j + len] = (a + Q - t) % Q;
                    }
                }
            }
        }
        if inverse {
            for v in &mut self.0 {
                *v = *v * 3303 % Q;
            }
        }
    }

    fn mac(&mut self, a: &Self, b: &Self) {
        for (i, &root) in ROOTS.iter().enumerate() {
            let j = 2 * i;
            let z = root * root * 17 % Q;
            let (x, y) = (a.0[j], a.0[j + 1]);
            let (u, v) = (b.0[j], b.0[j + 1]);
            self.0[j] = (self.0[j] + x * u + (y * v % Q) * z) % Q;
            self.0[j + 1] = (self.0[j + 1] + x * v + y * u) % Q;
        }
    }

    // d=12 ist die unkomprimierte Darstellung, sonst Compress/Decompress.
    fn encode(&self, d: usize, out: &mut [u8]) {
        let mut acc = 0u32;
        let mut bits = 0;
        let mut dst = out.iter_mut();
        for &x in &self.0 {
            let v = if d == 12 {
                x
            } else {
                (((x << d) + Q / 2) / Q) & ((1 << d) - 1)
            };
            acc |= v << bits;
            bits += d;
            while bits >= 8 {
                *dst.next().unwrap() = acc as u8;
                acc >>= 8;
                bits -= 8;
            }
        }
    }
    fn decode(d: usize, input: &[u8]) -> Self {
        let mut acc = 0u32;
        let mut bits = 0;
        let mut src = input.iter();
        Self(std::array::from_fn(|_| {
            while bits < d {
                acc |= u32::from(*src.next().unwrap()) << bits;
                bits += 8;
            }
            let v = acc & ((1 << d) - 1);
            acc >>= d;
            bits -= d;
            if d == 12 {
                v % Q
            } else {
                (v * Q + (1 << (d - 1))) >> d
            }
        }))
    }
}

fn uniform(rho: &[u8], i: usize, j: usize) -> Poly {
    let mut xof = Sponge::new(168, 31, &[rho, &[j as u8, i as u8]]);
    let mut a = Poly([0; 256]);
    let mut dst = a.0.iter_mut();
    loop {
        let [x, y, z] = xof.read();
        let pair = [
            u32::from(x) + 256 * u32::from(y & 15),
            u32::from(y >> 4) + 16 * u32::from(z),
        ];
        for v in pair {
            if v < Q {
                if let Some(slot) = dst.next() {
                    *slot = v;
                } else {
                    return a;
                }
            }
        }
    }
}

// η1 = η2 = 2 für ML-KEM-768.
fn noise(seed: &[u8], nonce: u8, ntt: bool) -> Poly {
    let mut bytes = shake::<128>(seed, &[nonce]);
    let mut a = Poly(std::array::from_fn(|i| {
        let v = bytes[i / 2] >> (4 * (i % 2));
        (Q + (v & 3).count_ones() - ((v >> 2) & 3).count_ones()) % Q
    }));
    wipe(&mut bytes);
    if ntt {
        a.transform(false);
    }
    a
}

pub(super) fn keygen(
    d: &[u8; 32],
    z: &[u8; 32],
    ek: &mut EncapsulationKey,
    dk: &mut DecapsulationKey,
) {
    let mut seed = g(d, &[3]);
    let (rho, sigma) = seed.split_at(32);
    let s: Vector = std::array::from_fn(|i| noise(sigma, i as u8, true));
    for i in 0..3 {
        let mut t = noise(sigma, 3 + i as u8, true);
        for (j, p) in s.iter().enumerate() {
            t.mac(&uniform(rho, i, j), p);
        }
        t.encode(12, &mut ek[i * 384..]);
        s[i].encode(12, &mut dk[i * 384..]);
    }
    ek[1152..].copy_from_slice(rho);
    dk[1152..2336].copy_from_slice(ek);
    dk[2336..2368].copy_from_slice(&h(ek));
    dk[2368..].copy_from_slice(z);
    wipe(&mut seed);
}

fn encrypt(ek: &[u8], msg: &[u8; 32], coins: &[u8]) -> Ciphertext {
    let y: Vector = std::array::from_fn(|i| noise(coins, i as u8, true));
    let mut ct = [0; 1088];
    let mut v = Poly([0; 256]);
    for i in 0..3 {
        let mut u = Poly([0; 256]);
        for (j, p) in y.iter().enumerate() {
            u.mac(&uniform(&ek[1152..], j, i), p);
        }
        u.transform(true);
        u.add(&noise(coins, 3 + i as u8, false));
        u.encode(10, &mut ct[320 * i..]);
        v.mac(&Poly::decode(12, &ek[384 * i..]), &y[i]);
    }
    v.transform(true);
    v.add(&noise(coins, 6, false));
    v.add(&Poly::decode(1, msg));
    v.encode(4, &mut ct[960..]);
    ct
}

fn decrypt(dk: &DecapsulationKey, ct: &Ciphertext) -> [u8; 32] {
    let mut w = Poly([0; 256]);
    for i in 0..3 {
        let mut u = Poly::decode(10, &ct[i * 320..]);
        u.transform(false);
        w.mac(&Poly::decode(12, &dk[i * 384..]), &u);
    }
    w.transform(true);
    let v = Poly::decode(4, &ct[960..]);
    for (x, y) in w.0.iter_mut().zip(&v.0) {
        *x = (Q + y - *x) % Q;
    }
    let mut msg = [0; 32];
    w.encode(1, &mut msg);
    msg
}

pub(super) fn encaps(
    ek: &EncapsulationKey,
    m: &[u8; 32],
    secret: &mut [u8; 32],
) -> Option<Ciphertext> {
    // FIPS 203 §7.2, Modulusprüfung vor der Reduktion.
    for &[a, b, c] in ek[..1152].as_chunks::<3>().0 {
        if u32::from(a) + 256 * u32::from(b & 15) >= Q || u32::from(b >> 4) + 16 * u32::from(c) >= Q
        {
            return None;
        }
    }
    let mut kr = g(m, &h(ek));
    let ct = encrypt(ek, m, &kr[32..]);
    secret.copy_from_slice(&kr[..32]);
    wipe(&mut kr);
    Some(ct)
}

pub(super) fn decaps(dk: &DecapsulationKey, ct: &Ciphertext, secret: &mut [u8; 32]) -> bool {
    let ek = &dk[1152..2336];
    let hash = &dk[2336..2368];
    if !tags_equal(&h(ek), hash) {
        return false;
    }
    let mut msg = decrypt(dk, ct);
    let mut kr = g(&msg, hash);
    let mut expected = encrypt(ek, &msg, &kr[32..]);
    let mut fallback = shake::<32>(&dk[2368..], ct);
    // Implizite Zurückweisung: kein Fehlerkanal für manipulierte Chiffretexte.
    let mask = std::hint::black_box(0u8.wrapping_sub(tags_equal(ct, &expected) as u8));
    for i in 0..32 {
        secret[i] = (kr[i] & mask) | (fallback[i] & !mask);
    }
    wipe(&mut msg);
    wipe(&mut kr);
    wipe(&mut expected);
    wipe(&mut fallback);
    true
}
