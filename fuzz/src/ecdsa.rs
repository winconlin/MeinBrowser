//! Prüft zwei algebraisch abgeleitete Signaturen und eine gezielte
//! Abweichung. Das Modell rechnet mit Big-Endian-Bytes modulo n.

use mb_crypto::{Builtin, EcdsaCurve, EcdsaError, HashAlgorithm, Provider};

pub fn ecdsa(data: &[u8]) {
    if data.len() > crate::MAX_INPUT {
        return;
    }
    let Some((&flags, message)) = data.split_first() else {
        return;
    };
    let (curve, gx, gy, n) = if flags & 1 == 0 {
        (
            EcdsaCurve::P256,
            "6b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c296",
            "4fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5",
            "ffffffff00000000ffffffffffffffffbce6faada7179e84f3b9cac2fc632551",
        )
    } else {
        (
            EcdsaCurve::P384,
            "aa87ca22be8b05378eb1c71ef320ad746e1d3b628ba79b9859f741e082542a385502f25dbf55296c3a545e3872760ab7",
            "3617de4a96262c6f5d9e98bf9292dc29f8f41dbd289a147ce9da3113b5f0b8c00a60b1ce1d7e819d7a431d7c90ea0e5f",
            "ffffffffffffffffffffffffffffffffffffffffffffffffc7634d81f4372ddf581a0db248b0a77aecec196accc52973",
        )
    };
    let algorithm = match flags >> 1 & 3 {
        0 => HashAlgorithm::Sha256,
        1 => HashAlgorithm::Sha384,
        _ => HashAlgorithm::Sha512,
    };
    let digest = Builtin.digest(algorithm, message);
    let order = hex(n);
    if flags & 8 != 0 {
        let Some((&key_length, raw)) = message.split_first() else {
            return;
        };
        let Some((key, signature)) = raw.split_at_checked(usize::from(key_length)) else {
            return;
        };
        if Builtin.ecdsa_verify(curve, key, &digest, signature).is_ok() {
            assert_eq!(key.len(), 1 + 2 * order.len());
            assert_eq!(key.first(), Some(&4));
            assert_eq!(signature.len(), 2 * order.len());
            let (r, s) = signature.split_at(order.len());
            for value in [r, s] {
                assert!(value < order.as_slice());
                assert!(value.iter().any(|&byte| byte != 0));
            }
            let mut opposite = order;
            subtract(&mut opposite, s);
            assert_eq!(
                Builtin.ecdsa_verify(curve, key, &digest, &[r, &opposite].concat()),
                Ok(())
            );
        }
        return;
    }

    // Für den öffentlichen Schlüssel Q = G und r = x(G) ergibt
    // s = e + r mod n die Summe u₁G + u₂Q = G. Bei n − s ergibt
    // sie −G mit demselben x. Bei 2s ergibt sie [2⁻¹]G, dessen
    // x-Koordinate von x(G) verschieden ist, da n > 3.
    let r = hex(gx);
    let key = [&[4][..], &r, &hex(gy)].concat();
    let hash = digest.as_bytes();
    let mut e = hash.get(..order.len()).unwrap_or(hash).to_vec();
    if e.len() == order.len() && e.as_slice() >= order.as_slice() {
        subtract(&mut e, &order);
    }
    let s = add_mod(&r, &e, &order);
    if s.iter().all(|&byte| byte == 0) {
        return;
    }
    let mut opposite = order.clone();
    subtract(&mut opposite, &s);
    for scalar in [&s, &opposite] {
        assert_eq!(
            Builtin.ecdsa_verify(curve, &key, &digest, &[r.as_slice(), scalar].concat()),
            Ok(())
        );
    }
    let doubled = add_mod(&s, &s, &order);
    assert_eq!(
        Builtin.ecdsa_verify(curve, &key, &digest, &[r, doubled].concat()),
        Err(EcdsaError::InvalidSignature)
    );
}

fn hex(text: &str) -> Vec<u8> {
    text.as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).expect("ASCII"), 16).expect("Hex"))
        .collect()
}

fn add_mod(left: &[u8], right: &[u8], order: &[u8]) -> Vec<u8> {
    let mut result = left.to_vec();
    let mut carry = 0;
    for (byte, right) in result
        .iter_mut()
        .rev()
        .zip(right.iter().rev().copied().chain(std::iter::repeat(0)))
    {
        let sum = u16::from(*byte) + u16::from(right) + u16::from(carry);
        [carry, *byte] = sum.to_be_bytes();
    }
    if carry != 0 || result.as_slice() >= order {
        subtract(&mut result, order);
    }
    result
}

fn subtract(left: &mut [u8], right: &[u8]) {
    let mut borrow = false;
    for (left, &right) in left.iter_mut().zip(right).rev() {
        let (byte, first) = left.overflowing_sub(right);
        let (byte, second) = byte.overflowing_sub(u8::from(borrow));
        *left = byte;
        borrow = first || second;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startdateien_und_leere_eingabe() {
        ecdsa(&[]);
        ecdsa(include_bytes!("../seeds/ecdsa/p256"));
        ecdsa(include_bytes!("../seeds/ecdsa/p384"));
        ecdsa(include_bytes!("../seeds/ecdsa/rohdaten"));
    }
}
