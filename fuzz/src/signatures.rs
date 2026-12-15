//! Öffentliche Testschlüssel und unabhängige Erwartungen, keine Produktivdaten.
use mb_crypto::{Builtin, HashAlgorithm, Provider, RsaKey, RsaPadding};

pub fn rsa(data: &[u8]) {
    let v15 = include_bytes!("../seeds/rsa/v15");
    let pss = include_bytes!("../seeds/rsa/pss");
    let width = v15.len() / 2;
    let key = RsaKey {
        modulus: &v15[..width],
        exponent: 65537,
    };
    let msg = if data.len() >= 2 * width {
        &data[2 * width..]
    } else {
        data
    };
    let msg = &msg[..msg.len().min(1024)];
    let msg = if msg.is_empty() {
        b"MeinBrowser".as_slice()
    } else {
        msg
    };
    for (sample, scheme) in [
        (v15, RsaPadding::Pkcs1v15),
        (pss, RsaPadding::Pss { salt_len: 32 }),
    ] {
        assert_eq!(
            Builtin.rsa_verify(key, scheme, HashAlgorithm::Sha256, msg, &sample[width..]),
            msg == b"MeinBrowser"
        );
        if data.len() >= 2 * width {
            let _ = Builtin.rsa_verify(
                RsaKey {
                    modulus: &data[..width],
                    ..key
                },
                scheme,
                HashAlgorithm::Sha256,
                msg,
                &data[width..2 * width],
            );
        }
    }
}

pub fn ed25519(data: &[u8]) {
    let sample = include_bytes!("../seeds/ed25519/rfc8032");
    let (key, sig) = sample.split_at(32);
    let msg = data.get(96..).unwrap_or(data);
    let msg = &msg[..msg.len().min(4096)];
    assert_eq!(
        Builtin.ed25519_verify(key.try_into().unwrap(), msg, sig.try_into().unwrap()),
        msg.is_empty()
    );
    if data.len() >= 96 {
        let _ = Builtin.ed25519_verify(
            data[..32].try_into().unwrap(),
            msg,
            data[32..96].try_into().unwrap(),
        );
    }
}

pub fn mlkem(data: &[u8]) {
    let mut seeds = [0; 96];
    let len = data.len().min(96);
    seeds[..len].copy_from_slice(&data[..len]);
    let [d, z, m] = seeds.as_chunks::<32>().0 else {
        unreachable!()
    };
    let mut ek = [0; 1184];
    let mut dk = [0; 2400];
    assert!(Builtin.mlkem768_keygen(d, z, &mut ek, &mut dk));
    let mut secret = [0; 32];
    let mut other = [0; 32];
    let ct = Builtin.mlkem768_encaps(&ek, m, &mut secret).unwrap();
    assert!(Builtin.mlkem768_decaps(&dk, &ct, &mut other));
    assert_eq!(other, secret);
    // FIPS 203 J(z || c) für z = c = 0, unabhängig mit
    // hashlib.shake_256(bytes(1120)).digest(32) berechnet.
    dk[2368..].fill(0);
    assert!(Builtin.mlkem768_decaps(&dk, &[0; 1088], &mut other));
    assert_eq!(
        other,
        [
            4, 25, 198, 250, 34, 104, 145, 246, 141, 121, 42, 229, 229, 162, 146, 159, 40, 118,
            236, 248, 109, 199, 187, 39, 238, 11, 53, 99, 50, 10, 219, 143
        ]
    );
    dk[2336] ^= 1;
    assert!(!Builtin.mlkem768_decaps(&dk, &ct, &mut other));
}

// Block 1 aus RFC 8439 §2.3.2. AAD und Klartext sind frei wählbar.
pub fn chacha(data: &[u8]) {
    const STREAM: [u8; 64] = [
        0x10, 0xf1, 0xe7, 0xe4, 0xd1, 0x3b, 0x59, 0x15, 0x50, 0x0f, 0xdd, 0x1f, 0xa3, 0x20, 0x71,
        0xc4, 0xc7, 0xd1, 0xf4, 0xc7, 0x33, 0xc0, 0x68, 0x03, 0x04, 0x22, 0xaa, 0x9a, 0xc3, 0xd4,
        0x6c, 0x4e, 0xd2, 0x82, 0x64, 0x46, 0x07, 0x9f, 0xaa, 0x09, 0x14, 0xc2, 0xd7, 0x05, 0xd9,
        0x8b, 0x02, 0xa2, 0xb5, 0x12, 0x9c, 0xd1, 0xde, 0x16, 0x4e, 0xb9, 0xcb, 0xd0, 0x83, 0xe8,
        0xa2, 0x50, 0x3c, 0x4e,
    ];
    let key = std::array::from_fn(|i| i as u8);
    let nonce = [0, 0, 0, 9, 0, 0, 0, 0x4a, 0, 0, 0, 0];
    let data = &data[..data.len().min(4096)];
    let (aad, msg) = data.split_at(usize::from(data.first().copied().unwrap_or(0)).min(data.len()));
    let mut buf = msg.to_vec();
    let tag = Builtin
        .chacha20_poly1305_seal(&key, &nonce, aad, &mut buf)
        .unwrap();
    for ((&x, &y), k) in buf.iter().zip(msg).zip(STREAM) {
        assert_eq!(x ^ y, k);
    }
    let before = buf.clone();
    let mut bad = tag;
    bad[data.len() % 16] ^= 1;
    assert!(
        Builtin
            .chacha20_poly1305_open(&key, &nonce, aad, &bad, &mut buf)
            .is_err()
    );
    assert_eq!(buf, before);
    Builtin
        .chacha20_poly1305_open(&key, &nonce, aad, &tag, &mut buf)
        .unwrap();
    assert_eq!(buf, msg);
}

#[test]
fn start_seeds() {
    rsa(include_bytes!("../seeds/rsa/pss"));
    rsa(include_bytes!("../seeds/rsa/v15"));
    ed25519(include_bytes!("../seeds/ed25519/rfc8032"));
    chacha(include_bytes!("../seeds/chacha/grenze"));
    mlkem(include_bytes!("../seeds/mlkem/runde"));
    for f in [rsa, ed25519, chacha, mlkem] {
        f(&[]);
        f(&[7; 128]);
    }
}
