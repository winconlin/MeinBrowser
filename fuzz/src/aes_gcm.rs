//! GCM gegen ein Modell nach SP 800-38D. Es nutzt die separat geprüfte
//! Blockchiffre, aber stellt Zähler und GHASH in anderer Bit-Reihenfolge dar.

use mb_crypto::{AesError, Builtin, Provider};

pub fn aes_gcm(data: &[u8]) {
    if data.len() > crate::MAX_INPUT {
        return;
    }
    let Some((&[flags, variable_iv, split], data)) = data.split_first_chunk::<3>() else {
        return;
    };
    let key_len = if flags & 1 == 0 { 16 } else { 32 };
    let iv_len = if flags & 2 == 0 {
        12
    } else {
        1 + usize::from(variable_iv) % 33
    };
    let Some((key, data)) = data.split_at_checked(key_len) else {
        return;
    };
    let Some((iv, data)) = data.split_at_checked(iv_len) else {
        return;
    };
    let Some((aad, plaintext)) = data.split_at_checked(usize::from(split) % (data.len() + 1))
    else {
        return;
    };

    let (ciphertext, expected) = model(key, iv, aad, plaintext);
    let mut actual = plaintext.to_vec();
    let tag = Builtin
        .aes_gcm_seal(key, iv, aad, &mut actual)
        .expect("GCM");
    assert_eq!(actual, ciphertext);
    assert_eq!(tag, expected);

    let mut incorrect = tag;
    incorrect[usize::from(flags) % 16] ^= 0x80;
    assert_eq!(
        Builtin.aes_gcm_open(key, iv, aad, &incorrect, &mut actual),
        Err(AesError::Authentication)
    );
    assert_eq!(actual, ciphertext);
    Builtin
        .aes_gcm_open(key, iv, aad, &tag, &mut actual)
        .expect("GCM");
    assert_eq!(actual, plaintext);
}

fn block(key: &[u8], mut data: [u8; 16]) -> [u8; 16] {
    Builtin.aes_encrypt_block(key, &mut data).expect("AES");
    data
}

fn bits(data: &[u8]) -> u128 {
    u128::try_from(data.len()).expect("kleine Eingabe") * 8
}

fn model(key: &[u8], iv: &[u8], aad: &[u8], plaintext: &[u8]) -> (Vec<u8>, [u8; 16]) {
    let hash_key = block(key, [0; 16]);
    let initial: [u8; 16] = if iv.len() == 12 {
        [iv, &1_u32.to_be_bytes()]
            .concat()
            .try_into()
            .expect("16 Bytes")
    } else {
        hash(hash_key, &[iv], bits(iv))
    };
    let mut ciphertext = Vec::new();
    let start = u32::from_be_bytes(initial[12..].try_into().expect("Zähler"));
    for (index, piece) in plaintext.chunks(16).enumerate() {
        let mut counter = initial;
        let number = start.wrapping_add(u32::try_from(index + 1).expect("kleine Eingabe"));
        counter[12..].copy_from_slice(&number.to_be_bytes());
        ciphertext.extend(piece.iter().zip(block(key, counter)).map(|(&a, b)| a ^ b));
    }
    let counts = (bits(aad) << 64) | bits(plaintext);
    let digest = hash(hash_key, &[aad, &ciphertext], counts);
    let enc = block(key, initial);
    let tag = std::array::from_fn(|index| digest[index] ^ enc[index]);
    (ciphertext, tag)
}

fn hash(key: [u8; 16], sections: &[&[u8]], lengths: u128) -> [u8; 16] {
    let h = u128::from_be_bytes(key).reverse_bits();
    let mut state = 0;
    for section in sections {
        for piece in section.chunks(16) {
            let mut block = [0; 16];
            block[..piece.len()].copy_from_slice(piece);
            state = polynomial(h, state ^ u128::from_be_bytes(block).reverse_bits());
        }
    }
    polynomial(h, state ^ lengths.reverse_bits())
        .reverse_bits()
        .to_be_bytes()
}

/// Polynomprodukt mit x⁰ am niederwertigen Ende. Der niedrige Anteil
/// des Moduls x¹²⁸ + x⁷ + x² + x + 1 ist in dieser Darstellung 0x87.
fn polynomial(h: u128, input: u128) -> u128 {
    let mut product = 0;
    let mut term = h;
    for bit in 0..128 {
        if input & (1 << bit) != 0 {
            product ^= term;
        }
        let overflow = term >> 127 != 0;
        term <<= 1;
        if overflow {
            term ^= 0x87;
        }
    }
    product
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startdateien_und_leere_eingabe() {
        aes_gcm(&[]);
        aes_gcm(include_bytes!("../seeds/aes-gcm/leer"));
        aes_gcm(include_bytes!("../seeds/aes-gcm/zusatzdaten"));
        aes_gcm(include_bytes!("../seeds/aes-gcm/anderer-iv"));
    }
}
