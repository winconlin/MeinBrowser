//! ECDSA-Signaturprüfung nach FIPS 186-5 (Februar 2023) §6.4.

mod field;

use std::fmt;

use self::field::{Modulus, Residue, Uint};
use crate::Digest;

/// Die Weierstraß-Kurve für eine ECDSA-Signatur.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum EcdsaCurve {
    /// NIST P-256 nach SP 800-186.
    P256,
    /// NIST P-384 nach SP 800-186.
    P384,
}

/// Fehler bei der ECDSA-Signaturprüfung.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum EcdsaError {
    /// Der Anbieter unterstützt die Operation nicht.
    Unsupported,
    /// Der öffentliche Schlüssel ist keine gültige unkomprimierte Koordinate der Kurve.
    PublicKey,
    /// Ungültige Signaturkodierung oder fehlgeschlagene Signaturprüfung.
    InvalidSignature,
}

impl fmt::Display for EcdsaError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Unsupported => "Der Anbieter unterstützt ECDSA nicht.",
            Self::PublicKey => "Der öffentliche ECDSA-Schlüssel ist ungültig.",
            Self::InvalidSignature => "Die ECDSA-Signatur ist ungültig.",
        })
    }
}

impl std::error::Error for EcdsaError {}

struct Curve<const N: usize> {
    field: Modulus<N>,
    order: Modulus<N>,
    b: Uint<N>,
    gx: Uint<N>,
    gy: Uint<N>,
}

// Die Primkurven aus NIST SP 800-186, jeweils mit a = −3 und Kofaktor 1.
const P256: Curve<4> = Curve {
    field: Modulus::new(Uint::hex(
        "FFFFFFFF00000001000000000000000000000000FFFFFFFFFFFFFFFFFFFFFFFF",
    )),
    order: Modulus::new(Uint::hex(
        "FFFFFFFF00000000FFFFFFFFFFFFFFFFBCE6FAADA7179E84F3B9CAC2FC632551",
    )),
    b: Uint::hex("5AC635D8AA3A93E7B3EBBD55769886BC651D06B0CC53B0F63BCE3C3E27D2604B"),
    gx: Uint::hex("6B17D1F2E12C4247F8BCE6E563A440F277037D812DEB33A0F4A13945D898C296"),
    gy: Uint::hex("4FE342E2FE1A7F9B8EE7EB4A7C0F9E162BCE33576B315ECECBB6406837BF51F5"),
};

const P384: Curve<6> = Curve {
    field: Modulus::new(Uint::hex(concat!(
        "FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF",
        "FFFFFFFFFFFFFFFEFFFFFFFF0000000000000000FFFFFFFF",
    ))),
    order: Modulus::new(Uint::hex(concat!(
        "FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF",
        "C7634D81F4372DDF581A0DB248B0A77AECEC196ACCC52973",
    ))),
    b: Uint::hex(concat!(
        "B3312FA7E23EE7E4988E056BE3F82D19181D9C6EFE814112",
        "0314088F5013875AC656398D8A2ED19D2A85C8EDD3EC2AEF",
    )),
    gx: Uint::hex(concat!(
        "AA87CA22BE8B05378EB1C71EF320AD746E1D3B628BA79B98",
        "59F741E082542A385502F25DBF55296C3A545E3872760AB7",
    )),
    gy: Uint::hex(concat!(
        "3617DE4A96262C6F5D9E98BF9292DC29F8F41DBD289A147C",
        "E9DA3113B5F0B8C00A60B1CE1D7E819D7A431D7C90EA0E5F",
    )),
};

#[derive(Clone, Copy)]
struct Affine<const N: usize> {
    x: Residue<N>,
    y: Residue<N>,
}

/// Die affinen Koordinaten lauten X/Z² und Y/Z³. Z = 0 bezeichnet ∞.
struct Jacobian<const N: usize> {
    x: Residue<N>,
    y: Residue<N>,
    z: Residue<N>,
}

impl<const N: usize> Jacobian<N> {
    const INFINITY: Self = Self {
        x: Residue::ZERO,
        y: Residue::ZERO,
        z: Residue::ZERO,
    };

    fn double(&self, field: &Modulus<N>) -> Self {
        // m = 3X² − 3Z⁴. Die Faktorisierung nutzt a = −3.
        let z_squared = field.square(self.z);
        let slope = field.mul(field.sub(self.x, z_squared), field.add(self.x, z_squared));
        let m = field.add(field.add(slope, slope), slope);
        let twice_y = field.add(self.y, self.y);
        let four_y_squared = field.square(twice_y);
        let s = field.mul(self.x, four_y_squared);
        let x = field.sub(field.square(m), field.add(s, s));
        let y4 = field.mul(four_y_squared, field.square(self.y));
        let y = field.sub(field.mul(m, field.sub(s, x)), field.add(y4, y4));
        let z = field.mul(twice_y, self.z);
        Self { x, y, z }
    }

    fn add_affine(&self, other: Affine<N>, field: &Modulus<N>) -> Self {
        if self.z == Residue::ZERO {
            return Self {
                x: other.x,
                y: other.y,
                z: field.one,
            };
        }

        // Die Differenzen der Koordinaten erhalten denselben Nenner.
        let z_squared = field.square(self.z);
        let h = field.sub(field.mul(other.x, z_squared), self.x);
        let r = field.sub(field.mul(other.y, field.mul(z_squared, self.z)), self.y);
        if h == Residue::ZERO {
            return if r == Residue::ZERO {
                self.double(field)
            } else {
                Self::INFINITY
            };
        }

        let h_squared = field.square(h);
        let h_cubed = field.mul(h, h_squared);
        let v = field.mul(self.x, h_squared);
        let x = field.sub(field.sub(field.square(r), h_cubed), field.add(v, v));
        let y = field.sub(field.mul(r, field.sub(v, x)), field.mul(self.y, h_cubed));
        let z = field.mul(self.z, h);
        Self { x, y, z }
    }

    fn matches_x(&self, r: Uint<N>, curve: &Curve<N>) -> bool {
        if self.z == Residue::ZERO {
            return false;
        }

        // FIPS vergleicht die affine x-Koordinate modulo n. Weil p < 2n,
        // kommen nur r und r+n infrage. Der Vergleich in Projektivkoordinaten
        // erfolgt nach Multiplikation mit Z² im Feld modulo p.
        let field = &curve.field;
        let z_squared = field.square(self.z);
        if self.x == field.mul(field.encode(r), z_squared) {
            return true;
        }
        let (candidate, carry) = r.add(curve.order.value);
        !carry
            && candidate.below(field.value)
            && self.x == field.mul(field.encode(candidate), z_squared)
    }
}

impl<const N: usize> Curve<N> {
    fn read_key(&self, key: &[u8]) -> Result<Affine<N>, EcdsaError> {
        let Some((&4, coordinates)) = key.split_first() else {
            return Err(EcdsaError::PublicKey);
        };
        if coordinates.len() != 16 * N {
            return Err(EcdsaError::PublicKey);
        }
        let (x, y) = coordinates.split_at(8 * N);
        let x = Uint::from_bytes(x);
        let y = Uint::from_bytes(y);
        let field = &self.field;
        if !x.below(field.value) || !y.below(field.value) {
            return Err(EcdsaError::PublicKey);
        }
        let x = field.encode(x);
        let y = field.encode(y);
        let three_x = field.add(field.add(x, x), x);
        let rhs = field.add(
            field.sub(field.mul(x, field.square(x)), three_x),
            field.encode(self.b),
        );
        if field.square(y) != rhs {
            return Err(EcdsaError::PublicKey);
        }
        // Ein endlicher Kurvenpunkt liegt wegen Kofaktor 1 in der von G
        // erzeugten Primordnungsgruppe.
        Ok(Affine { x, y })
    }

    fn verify(&self, key: &[u8], digest: &Digest, signature: &[u8]) -> Result<(), EcdsaError> {
        if signature.len() != 16 * N {
            return Err(EcdsaError::InvalidSignature);
        }
        let (r, s) = signature.split_at(8 * N);
        let r = Uint::from_bytes(r);
        let s = Uint::from_bytes(s);
        let order = &self.order;
        if r == Uint::ZERO || s == Uint::ZERO || !r.below(order.value) || !s.below(order.value) {
            return Err(EcdsaError::InvalidSignature);
        }
        let key = self.read_key(key)?;

        // Bei längeren Hashwerten zählen gemäß FIPS nur die linken n-Bits.
        // Beide Gruppenordnungen haben genau 64N Bits.
        let hash = digest.as_bytes();
        let hash = hash.get(..8 * N).unwrap_or(hash);
        let e = order.reduce(Uint::from_bytes(hash));
        let inverse = order.invert(order.encode(s));
        let u1 = order.decode(order.mul(order.encode(e), inverse));
        let u2 = order.decode(order.mul(order.encode(r), inverse));

        let field = &self.field;
        let generator = Affine {
            x: field.encode(self.gx),
            y: field.encode(self.gy),
        };
        let mut point = Jacobian::INFINITY;
        // u₁G + u₂Q mit gemeinsam genutzten Verdopplungen.
        for (a, b) in u1.0.into_iter().zip(u2.0).rev() {
            for bit in (0..64).rev() {
                point = point.double(field);
                if a >> bit & 1 != 0 {
                    point = point.add_affine(generator, field);
                }
                if b >> bit & 1 != 0 {
                    point = point.add_affine(key, field);
                }
            }
        }
        if point.matches_x(r, self) {
            Ok(())
        } else {
            Err(EcdsaError::InvalidSignature)
        }
    }
}

pub(crate) fn verify(
    curve: EcdsaCurve,
    key: &[u8],
    digest: &Digest,
    signature: &[u8],
) -> Result<(), EcdsaError> {
    match curve {
        EcdsaCurve::P256 => P256.verify(key, digest, signature),
        EcdsaCurve::P384 => P384.verify(key, digest, signature),
    }
}
