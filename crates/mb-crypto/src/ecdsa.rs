//! ECDSA-Verifikation nach FIPS 186-5 §6.4.2, Parameter aus SP 800-186.
//! Variable Laufzeit: Reduktion, Punktsonderfälle und Skalare verzweigen
//! nach öffentlichen Daten. Nie zum Signieren oder für ECDH verwenden.

/// Unterstützte Primkörperkurven mit a = −3 und Kofaktor 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EcdsaCurve {
    P256,
    P384,
}

// Little-Endian-Wörter, auch für P-256 auf 384 Bit aufgefüllt.
type Num = [u64; 6];
const ZERO: Num = [0; 6];
const ONE: Num = [1, 0, 0, 0, 0, 0];

struct Parameters {
    width: usize,
    p: Num,
    n: Num,
    b: Num,
    gx: Num,
    gy: Num,
}

const P256: Parameters = Parameters {
    width: 32,
    p: [
        0xffffffffffffffff,
        0xffffffff,
        0x0,
        0xffffffff00000001,
        0x0,
        0x0,
    ],
    n: [
        0xf3b9cac2fc632551,
        0xbce6faada7179e84,
        0xffffffffffffffff,
        0xffffffff00000000,
        0x0,
        0x0,
    ],
    b: [
        0x3bce3c3e27d2604b,
        0x651d06b0cc53b0f6,
        0xb3ebbd55769886bc,
        0x5ac635d8aa3a93e7,
        0x0,
        0x0,
    ],
    gx: [
        0xf4a13945d898c296,
        0x77037d812deb33a0,
        0xf8bce6e563a440f2,
        0x6b17d1f2e12c4247,
        0x0,
        0x0,
    ],
    gy: [
        0xcbb6406837bf51f5,
        0x2bce33576b315ece,
        0x8ee7eb4a7c0f9e16,
        0x4fe342e2fe1a7f9b,
        0x0,
        0x0,
    ],
};
const P384: Parameters = Parameters {
    width: 48,
    p: [
        0xffffffff,
        0xffffffff00000000,
        0xfffffffffffffffe,
        0xffffffffffffffff,
        0xffffffffffffffff,
        0xffffffffffffffff,
    ],
    n: [
        0xecec196accc52973,
        0x581a0db248b0a77a,
        0xc7634d81f4372ddf,
        0xffffffffffffffff,
        0xffffffffffffffff,
        0xffffffffffffffff,
    ],
    b: [
        0x2a85c8edd3ec2aef,
        0xc656398d8a2ed19d,
        0x314088f5013875a,
        0x181d9c6efe814112,
        0x988e056be3f82d19,
        0xb3312fa7e23ee7e4,
    ],
    gx: [
        0x3a545e3872760ab7,
        0x5502f25dbf55296c,
        0x59f741e082542a38,
        0x6e1d3b628ba79b98,
        0x8eb1c71ef320ad74,
        0xaa87ca22be8b0537,
    ],
    gy: [
        0x7a431d7c90ea0e5f,
        0xa60b1ce1d7e819d,
        0xe9da3113b5f0b8c0,
        0xf8f41dbd289a147c,
        0x5d9e98bf9292dc29,
        0x3617de4a96262c6f,
    ],
};
fn read(bytes: &[u8]) -> Num {
    let mut x = ZERO;
    for (i, word) in bytes.rchunks_exact(8).enumerate() {
        x[i] = u64::from_be_bytes(word.try_into().unwrap());
    }
    x
}

fn sub(mut a: Num, b: Num) -> (Num, bool) {
    let mut borrow = false;
    for (x, y) in a.iter_mut().zip(b) {
        (*x, borrow) = x.borrowing_sub(y, borrow);
    }
    (a, borrow)
}

fn add(mut a: Num, b: Num) -> (Num, bool) {
    let mut carry = false;
    for (x, y) in a.iter_mut().zip(b) {
        (*x, carry) = x.carrying_add(y, carry);
    }
    (a, carry)
}

// Alle Feldoperationen halten die Werte in [0,m). Montgomery-Darstellung
// xR mod m mit R = 2^384, auch für die Rechnung modulo Gruppenordnung.
struct Field {
    m: Num,
    factor: u64,
    rr: Num,
}

impl Field {
    fn new(m: Num) -> Self {
        let mut inv = 1u64;
        // Newton verdoppelt pro Schritt die Anzahl korrekter Bits.
        for _ in 0..6 {
            inv = inv.wrapping_mul(2u64.wrapping_sub(m[0].wrapping_mul(inv)));
        }
        let mut f = Self {
            m,
            factor: inv.wrapping_neg(),
            rr: ONE,
        };
        for _ in 0..768 {
            f.rr = f.add(f.rr, f.rr);
        }
        f
    }

    fn add(&self, a: Num, b: Num) -> Num {
        let (sum, carry) = add(a, b);
        let (r, borrow) = sub(sum, self.m);
        if carry || !borrow { r } else { sum }
    }

    fn sub(&self, a: Num, b: Num) -> Num {
        let (r, borrow) = sub(a, b);
        if borrow { add(r, self.m).0 } else { r }
    }

    fn mul(&self, a: Num, b: Num) -> Num {
        // Addiere ein Wort mal sechs Wörter mit vollständigem Übertrag.
        fn accumulate(t: &mut [u64], x: u64, y: Num) {
            let mut carry = 0u128;
            for (slot, v) in t.iter_mut().zip(y) {
                let z = u128::from(x) * u128::from(v) + u128::from(*slot) + carry;
                *slot = z as u64;
                carry = z >> 64;
            }
            for slot in &mut t[6..] {
                let z = u128::from(*slot) + carry;
                *slot = z as u64;
                carry = z >> 64;
            }
            debug_assert_eq!(carry, 0);
        }
        let mut t = [0; 13];
        for (i, x) in a.into_iter().enumerate() {
            accumulate(&mut t[i..], x, b);
        }
        // m so oft addieren, dass die unteren sechs Wörter verschwinden.
        for i in 0..6 {
            let q = t[i].wrapping_mul(self.factor);
            accumulate(&mut t[i..], q, self.m);
            debug_assert_eq!(t[i], 0);
        }
        let high = t[6..12].try_into().unwrap();
        let (r, borrow) = sub(high, self.m);
        if t[12] != 0 || !borrow { r } else { high }
    }

    fn encode(&self, x: Num) -> Num {
        self.mul(x, self.rr)
    }
    fn square(&self, x: Num) -> Num {
        self.mul(x, x)
    }
    fn twice(&self, x: Num) -> Num {
        self.add(x, x)
    }
    fn triple(&self, x: Num) -> Num {
        self.add(x, self.twice(x))
    }

    fn inverse(&self, x: Num) -> Num {
        // Kleiner Satz von Fermat für die beiden Primmoduln.
        let exponent = sub(self.m, add(ONE, ONE).0).0;
        let mut y = self.encode(ONE);
        for i in (0..384).rev() {
            y = self.square(y);
            if bit(exponent, i) {
                y = self.mul(y, x);
            }
        }
        y
    }
}

fn bit(x: Num, i: usize) -> bool {
    x[i / 64] & (1 << (i % 64)) != 0
}

// Jacobische Koordinaten (X/Z²,Y/Z³). Z = 0 bezeichnet den Fernpunkt.
#[derive(Clone, Copy)]
struct Point {
    x: Num,
    y: Num,
    z: Num,
}

impl Point {
    const INFINITY: Self = Self {
        x: ZERO,
        y: ZERO,
        z: ZERO,
    };

    fn double(self, f: &Field) -> Self {
        if self.z == ZERO || self.y == ZERO {
            return Self::INFINITY;
        }
        let zz = f.square(self.z);
        let yy = f.square(self.y);
        let m = f.triple(f.mul(f.sub(self.x, zz), f.add(self.x, zz)));
        let s = f.twice(f.twice(f.mul(self.x, yy)));
        let x = f.sub(f.square(m), f.twice(s));
        let y = f.sub(
            f.mul(m, f.sub(s, x)),
            f.twice(f.twice(f.twice(f.square(yy)))),
        );
        Self {
            x,
            y,
            z: f.twice(f.mul(self.y, self.z)),
        }
    }

    fn add_affine(self, f: &Field, (qx, qy): (Num, Num)) -> Self {
        if self.z == ZERO {
            return Self {
                x: qx,
                y: qy,
                z: f.encode(ONE),
            };
        }
        let zz = f.square(self.z);
        let h = f.sub(f.mul(qx, zz), self.x);
        let r = f.sub(f.mul(qy, f.mul(zz, self.z)), self.y);
        if h == ZERO {
            return if r == ZERO {
                self.double(f)
            } else {
                Self::INFINITY
            };
        }
        let hh = f.square(h);
        let hhh = f.mul(h, hh);
        let v = f.mul(self.x, hh);
        let x = f.sub(f.sub(f.square(r), hhh), f.twice(v));
        let y = f.sub(f.mul(r, f.sub(v, x)), f.mul(self.y, hhh));
        Self {
            x,
            y,
            z: f.mul(self.z, h),
        }
    }
}

pub(super) fn verify(curve: EcdsaCurve, digest: &[u8], key: &[u8], sig: &[u8]) -> bool {
    let c = match curve {
        EcdsaCurve::P256 => &P256,
        EcdsaCurve::P384 => &P384,
    };
    let w = c.width;
    if key.len() != 1 + 2 * w || key[0] != 4 || sig.len() != 2 * w {
        return false;
    }
    let x = read(&key[1..=w]);
    let y = read(&key[1 + w..]);
    let r = read(&sig[..w]);
    let s = read(&sig[w..]);
    if [r, s].iter().any(|&a| a == ZERO || !sub(a, c.n).1) || !sub(x, c.p).1 || !sub(y, c.p).1 {
        return false;
    }
    let f = Field::new(c.p);
    let q = (f.encode(x), f.encode(y));
    // Kofaktor 1: jeder affine Kurvenpunkt hat Ordnung n.
    if f.square(q.1)
        != f.add(
            f.sub(f.mul(f.square(q.0), q.0), f.triple(q.0)),
            f.encode(c.b),
        )
    {
        return false;
    }
    let g = (f.encode(c.gx), f.encode(c.gy));
    let order = Field::new(c.n);
    let inv = order.inverse(order.encode(s));
    // Die linken min(Hashlänge, Bitlänge(n)) Bits sind kleiner als 2n.
    let z = read(&digest[..digest.len().min(w)]);
    let z = order.add(z, ZERO);
    // Ein Faktor ist in Montgomery-Darstellung, das Produkt daher normal.
    let u = order.mul(z, inv);
    let v = order.mul(r, inv);
    let mut p = Point::INFINITY;
    for i in (0..8 * w).rev() {
        p = p.double(&f);
        if bit(u, i) {
            p = p.add_affine(&f, g);
        }
        if bit(v, i) {
            p = p.add_affine(&f, q);
        }
    }
    if p.z == ZERO {
        return false;
    }
    let x = f.mul(f.mul(p.x, f.square(f.inverse(p.z))), ONE);
    order.add(x, ZERO) == r
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(x: Num, width: usize) -> Vec<u8> {
        x[..width / 8]
            .iter()
            .rev()
            .flat_map(|x| x.to_be_bytes())
            .collect()
    }

    #[test]
    fn exceptional_points_and_limits() {
        for (curve, c) in [(EcdsaCurve::P256, &P256), (EcdsaCurve::P384, &P384)] {
            let f = Field::new(c.p);
            let g = (f.encode(c.gx), f.encode(c.gy));
            let p = Point::INFINITY.add_affine(&f, g);
            let twice = p.double(&f);
            let same = p.add_affine(&f, g);
            assert_eq!((same.x, same.y, same.z), (twice.x, twice.y, twice.z));
            assert_eq!(p.add_affine(&f, (g.0, f.sub(ZERO, g.1))).z, ZERO);
            let b = |x| bytes(x, c.width);
            let key = [vec![4], b(c.gx), b(c.gy)].concat();
            // z = s = 1, Q = G und r = n−1 ergeben den Fernpunkt.
            for r in [sub(c.n, ONE).0, c.n, ZERO] {
                assert!(!verify(curve, &b(ONE), &key, &[b(r), b(ONE)].concat()));
            }
            // z = 0, s = r, Q = G ergibt G.
            let sig = [b(c.gx), b(c.gx)].concat();
            assert!(verify(curve, &b(ZERO), &key, &sig));
            for x in [c.p, sub(c.gx, ONE).0] {
                let bad = [vec![4], b(x), b(c.gy)].concat();
                assert!(!verify(curve, &b(ZERO), &bad, &sig));
            }
        }
    }
}
