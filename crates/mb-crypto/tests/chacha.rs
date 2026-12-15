use mb_crypto::{Builtin, ChaChaError, Provider};

fn hex(text: &str) -> Vec<u8> {
    let (pairs, rest) = text.as_bytes().as_chunks::<2>();
    assert!(rest.is_empty(), "ungerade Zahl von Hexziffern");
    pairs
        .iter()
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).expect("ASCII"), 16).expect("Hex"))
        .collect()
}

#[test]
fn boringssl() {
    let text = testdata::read(
        "pyca-cryptography",
        "vectors/cryptography_vectors/ciphers/ChaCha20Poly1305/boringssl.txt",
    );
    let mut count = 0;
    for case in text.split("COUNT = ").skip(1) {
        let field = |name: &str| {
            let value = case
                .lines()
                .find_map(|line| line.strip_prefix(name))
                .unwrap()
                .trim();
            if value.starts_with('"') {
                value.trim_matches('"').as_bytes().to_vec()
            } else {
                hex(value)
            }
        };
        let key = field("KEY=").try_into().unwrap();
        let nonce = field("NONCE=").try_into().unwrap();
        let aad = field("AD=");
        let msg = field("IN=");
        let ct = field("CT=");
        let tag: [u8; 16] = field("TAG=").try_into().unwrap();
        let mut data = msg.clone();
        assert_eq!(
            Builtin.chacha20_poly1305_seal(&key, &nonce, &aad, &mut data),
            Ok(tag)
        );
        assert_eq!(data, ct);
        for i in 0..16 {
            let mut bad = tag;
            bad[i] ^= 1;
            assert_eq!(
                Builtin.chacha20_poly1305_open(&key, &nonce, &aad, &bad, &mut data),
                Err(ChaChaError::Authentication)
            );
            assert_eq!(data, ct);
        }
        Builtin
            .chacha20_poly1305_open(&key, &nonce, &aad, &tag, &mut data)
            .unwrap();
        assert_eq!(data, msg);
        count += 1;
    }
    assert_eq!(count, 66);
}
