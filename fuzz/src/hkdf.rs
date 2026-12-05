//! HKDF gegen die Gleichungen beider Schritte aus RFC 5869, Abschnitte
//! 2.2 und 2.3. Das Modell baut jede HMAC-Nachricht zuerst als Ganzes.

use mb_crypto::{Builtin, HashAlgorithm, Provider};

pub fn hkdf(data: &[u8]) {
    if data.len() > crate::MAX_INPUT {
        return;
    }
    let Some((&[flags, salt_byte, ikm_byte, len], payload)) = data.split_first_chunk::<4>() else {
        return;
    };
    let algorithm = match flags % 3 {
        0 => HashAlgorithm::Sha256,
        1 => HashAlgorithm::Sha384,
        _ => HashAlgorithm::Sha512,
    };
    let salt_len = usize::from(salt_byte) % (payload.len() + 1);
    let Some((salt, tail)) = payload.split_at_checked(salt_len) else {
        return;
    };
    let ikm_len = usize::from(ikm_byte) % (tail.len() + 1);
    let Some((ikm, info)) = tail.split_at_checked(ikm_len) else {
        return;
    };
    let salt = (flags & 4 == 0).then_some(salt);
    let prk = Builtin.hkdf_extract(algorithm, salt, ikm).expect("Extract");
    // Bei HMAC liefern ein leerer Schlüssel und HashLen Nullbytes nach
    // der Schlüsselauffüllung denselben Block.
    let expected_key = Builtin
        .hmac(algorithm, salt.unwrap_or(&[]), ikm)
        .expect("HMAC");
    assert_eq!(prk.algorithm(), algorithm);
    assert_eq!(prk.as_bytes(), expected_key.as_bytes());

    let length = usize::from(len);
    let mut output = vec![0; length];
    Builtin
        .hkdf_expand(algorithm, prk.as_bytes(), info, &mut output)
        .expect("Expand");
    assert_eq!(
        output,
        model(algorithm, expected_key.as_bytes(), info, length)
    );

    let mut short = vec![0xFF; length / 2];
    Builtin
        .hkdf_expand(algorithm, prk.as_bytes(), info, &mut short)
        .expect("kürzere Ausgabe");
    assert_eq!(Some(short.as_slice()), output.get(..short.len()));
}

fn model(algorithm: HashAlgorithm, key: &[u8], info: &[u8], length: usize) -> Vec<u8> {
    let mut previous = Vec::new();
    let mut output = Vec::new();
    for index in 1..=length.div_ceil(algorithm.output_len()) {
        let block = u8::try_from(index).expect("kleine Testausgabe");
        let message = [previous.as_slice(), info, &[block]].concat();
        previous = Builtin
            .hmac(algorithm, key, &message)
            .expect("HMAC")
            .as_bytes()
            .to_vec();
        output.extend_from_slice(&previous);
    }
    output.truncate(length);
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startdateien_und_leere_eingabe() {
        hkdf(&[]);
        let seeds: [&[u8]; 5] = [
            include_bytes!("../seeds/hkdf/leer"),
            include_bytes!("../seeds/hkdf/sha256-ohne-salz"),
            include_bytes!("../seeds/hkdf/sha256-mehrere-bloecke"),
            include_bytes!("../seeds/hkdf/sha384-teilblock"),
            include_bytes!("../seeds/hkdf/sha512-zwei-bloecke"),
        ];
        for seed in seeds {
            hkdf(seed);
        }
    }
}
