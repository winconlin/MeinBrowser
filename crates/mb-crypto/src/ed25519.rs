//! Reines Ed25519, RFC 8032 §5.1.7. Verzweigungen nach öffentlichen
//! Eingaben sind gewollt. Keine Verwendung zum Signieren.
use crate::{Builtin, HashAlgorithm, Provider, x25519::Field as F};
const L: [u8; 32] = [
    237, 211, 245, 92, 26, 99, 18, 88, 214, 156, 247, 162, 222, 249, 222, 20, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 16,
];
const D: [u8; 32] = [
    163, 120, 89, 19, 202, 77, 235, 117, 171, 216, 65, 65, 77, 10, 112, 0, 152, 232, 121, 119, 121,
    64, 199, 140, 115, 254, 111, 43, 238, 108, 3, 82,
];
const I: [u8; 32] = [
    176, 160, 14, 74, 39, 27, 238, 196, 120, 228, 47, 173, 6, 24, 67, 47, 167, 215, 251, 61, 153,
    0, 77, 43, 11, 223, 193, 79, 128, 36, 131, 43,
];
const BASE: [u8; 32] = [
    88, 102, 102, 102, 102, 102, 102, 102, 102, 102, 102, 102, 102, 102, 102, 102, 102, 102, 102,
    102, 102, 102, 102, 102, 102, 102, 102, 102, 102, 102, 102, 102,
];
// Erweiterte Edwards-Koordinaten x=X/Z, y=Y/Z, T=XY/Z.
#[derive(Clone, Copy)]
struct Point {
    x: F,
    y: F,
    z: F,
    t: F,
}

impl Point {
    const ID: Self = Self {
        x: F::ZERO,
        y: F::ONE,
        z: F::ONE,
        t: F::ZERO,
    };

    fn decode(bytes: &[u8; 32]) -> Option<Self> {
        let mut canonical = *bytes;
        canonical[31] &= 127;
        let mut y = F::decode(bytes);
        if y.encode() != canonical {
            return None;
        }
        let yy = y.square();
        let mut xx = yy
            .sub(F::ONE)
            .mul(F::decode(&D).mul(yy).add(F::ONE).invert());
        // p ≡ 5 mod 8. Erste Wurzelprobe mit (p+3)/8 = 2^252−2.
        let mut x = xx;
        for _ in 0..250 {
            x = x.square().mul(xx);
        }
        x = x.square();
        if x.square().encode() != xx.encode() {
            x = x.mul(F::decode(&I));
            if x.square().encode() != xx.encode() {
                return None;
            }
        }
        let raw = x.encode();
        if raw[0] & 1 != bytes[31] >> 7 {
            if raw == [0; 32] {
                return None;
            }
            x = F::ZERO.sub(x);
        }
        Some(Self {
            x,
            y,
            z: F::ONE,
            t: x.mul(y),
        })
    }

    fn encode(self) -> [u8; 32] {
        let inv = self.z.invert();
        let mut y = self.y.mul(inv).encode();
        y[31] |= (self.x.mul(inv).encode()[0] & 1) << 7;
        y
    }

    fn add(self, q: Self) -> Self {
        let a = self.y.sub(self.x).mul(q.y.sub(q.x));
        let b = self.y.add(self.x).mul(q.y.add(q.x));
        let c = self.t.mul(q.t).mul(F::decode(&D));
        let d = self.z.mul(q.z);
        let e = b.sub(a);
        let f = d.sub(c).add(d.sub(c));
        let g = d.add(c).add(d.add(c));
        let h = b.add(a);
        Self {
            x: e.mul(f),
            y: g.mul(h),
            t: e.mul(h),
            z: f.mul(g),
        }
    }

    fn scale(self, scalar: &[u8]) -> Self {
        let mut r = Self::ID;
        for &byte in scalar.iter().rev() {
            for i in (0..8).rev() {
                r = r.add(r);
                if byte & (1 << i) != 0 {
                    r = r.add(self);
                }
            }
        }
        r
    }
}

pub(super) fn verify(key: &[u8; 32], msg: &[u8], sig: &[u8; 64]) -> bool {
    let (r, s) = sig.split_at(32);
    if s.iter().rev().cmp(L.iter().rev()).is_ge() {
        return false;
    }
    let Some(a) = Point::decode(key) else {
        return false;
    };
    let identity = Point::ID.encode();
    if *key == identity || a.scale(&L).encode() != identity {
        return false;
    }
    let mut hash = Builtin.hash(HashAlgorithm::Sha512);
    hash.update(r);
    hash.update(key);
    hash.update(msg);
    // A hat Ordnung L. Der volle 512-Bit-Hash ist daher äquivalent zu
    // seiner Reduktion. Der Bytevergleich erzwingt eine kanonische R-Kodierung.
    let neg = Point {
        x: F::ZERO.sub(a.x),
        t: F::ZERO.sub(a.t),
        ..a
    };
    Point::decode(&BASE)
        .unwrap()
        .scale(s)
        .add(neg.scale(hash.finish().as_bytes()))
        .encode()
        == r
}
