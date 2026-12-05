//! HMAC gegen die direkte Gleichung aus FIPS 198-1, Abschnitt 4.
//! Das Modell baut die beiden Nachrichten vollständig auf und verwendet
//! dafür nur die einzeln geprüften SHA-2-Hashfunktionen.

use mb_crypto::{Builtin, HashAlgorithm, Provider};

pub fn hmac(data: &[u8]) {
    if data.len() > crate::MAX_INPUT {
        return;
    }
    let Some((&[choice, key_high, key_low, piece], payload)) = data.split_first_chunk::<4>() else {
        return;
    };
    let algorithm = match choice % 3 {
        0 => HashAlgorithm::Sha256,
        1 => HashAlgorithm::Sha384,
        _ => HashAlgorithm::Sha512,
    };
    let key_len = usize::from(u16::from_be_bytes([key_high, key_low])) % (payload.len() + 1);
    let (key, message) = payload.split_at(key_len);
    let expected = model(algorithm, key, message);
    let tag = Builtin.hmac(algorithm, key, message).expect("HMAC");
    assert_eq!(tag.algorithm(), algorithm);
    assert_eq!(tag.as_bytes(), expected);
    assert!(tag.verify(&expected));
    assert!(!tag.verify(&expected[..expected.len() - 1]));

    let mut changed = expected.clone();
    changed[usize::from(piece) % expected.len()] ^= 1;
    assert!(!tag.verify(&changed));

    let mut context = Builtin.hmac_begin(algorithm, key).expect("HMAC");
    context.update(&[]);
    for bytes in message.chunks(usize::from(piece) + 1) {
        context.update(bytes);
        context.update(&[]);
    }
    assert!(context.finish().verify(&expected));
}

fn model(algorithm: HashAlgorithm, key: &[u8], message: &[u8]) -> Vec<u8> {
    let block = if algorithm == HashAlgorithm::Sha256 {
        64
    } else {
        128
    };
    let hashed;
    let key = if key.len() > block {
        hashed = Builtin.digest(algorithm, key);
        hashed.as_bytes()
    } else {
        key
    };
    let normalized = key.iter().copied().chain(std::iter::repeat(0)).take(block);
    let inner: Vec<_> = normalized
        .clone()
        .map(|byte| 0x36 ^ byte)
        .chain(message.iter().copied())
        .collect();
    let inner = Builtin.digest(algorithm, &inner);
    let outer: Vec<_> = normalized
        .map(|byte| 0x5c ^ byte)
        .chain(inner.as_bytes().iter().copied())
        .collect();
    Builtin.digest(algorithm, &outer).as_bytes().to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startdateien_und_leere_eingabe() {
        hmac(&[]);
        let seeds: [&[u8]; 6] = [
            include_bytes!("../seeds/hmac/leer"),
            include_bytes!("../seeds/hmac/sha256-block"),
            include_bytes!("../seeds/hmac/sha256-langer-schluessel"),
            include_bytes!("../seeds/hmac/sha384-block"),
            include_bytes!("../seeds/hmac/sha384-langer-schluessel"),
            include_bytes!("../seeds/hmac/sha512-langer-schluessel"),
        ];
        for seed in seeds {
            hmac(seed);
        }
    }
}
