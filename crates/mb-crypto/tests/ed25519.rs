use mb_crypto::{Builtin, Provider};

fn hex(text: &str) -> Vec<u8> {
    let (pairs, rest) = text.as_bytes().as_chunks::<2>();
    assert!(rest.is_empty(), "ungerade Zahl von Hexziffern");
    pairs
        .iter()
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).expect("ASCII"), 16).expect("Hex"))
        .collect()
}

#[test]
fn sign_input() {
    let text = testdata::read(
        "pyca-cryptography",
        "vectors/cryptography_vectors/asymmetric/Ed25519/sign.input",
    );
    let mut count = 0;
    for line in text.lines() {
        let fields: Vec<_> = line.split(':').collect();
        let key = hex(fields[1]).try_into().unwrap();
        let msg = hex(fields[2]);
        let mut sig: [u8; 64] = hex(&fields[3][..128]).try_into().unwrap();
        assert!(Builtin.ed25519_verify(&key, &msg, &sig), "Fall {count}");
        if count < 10 {
            sig[0] ^= 1;
            assert!(!Builtin.ed25519_verify(&key, &msg, &sig));
            sig[0] ^= 1;
            sig[63] |= 128;
            assert!(!Builtin.ed25519_verify(&key, &msg, &sig));
        }
        count += 1;
    }
    assert_eq!(count, 1024);
}

#[test]
fn reject_torsion_and_noncanonical_keys() {
    let mut id = [0; 32];
    id[0] = 1;
    let mut forged = [0; 64];
    forged[0] = 1;
    let mut negative_zero = id;
    negative_zero[31] = 128;
    let mut noncanonical = [255; 32];
    noncanonical[31] = 127;
    noncanonical[0] = 238;
    for key in [id, [0; 32], negative_zero, noncanonical] {
        assert!(!Builtin.ed25519_verify(&key, b"", &forged));
    }
}
