use mb_crypto::{Builtin, EcdsaCurve, HashAlgorithm, Provider};

fn hex(text: &str) -> Vec<u8> {
    let (pairs, rest) = text.as_bytes().as_chunks::<2>();
    assert!(rest.is_empty(), "ungerade Zahl von Hexziffern");
    pairs
        .iter()
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).expect("ASCII"), 16).expect("Hex"))
        .collect()
}

#[test]
fn cavp_sigver() {
    let text = testdata::read(
        "pyca-cryptography",
        "vectors/cryptography_vectors/asymmetric/ECDSA/FIPS_186-3/SigVer.rsp",
    );
    let provider: &dyn Provider = &Builtin;
    for (name, curve) in [("P-256", EcdsaCurve::P256), ("P-384", EcdsaCurve::P384)] {
        for (sha, hash) in [
            ("SHA-256", HashAlgorithm::Sha256),
            ("SHA-384", HashAlgorithm::Sha384),
            ("SHA-512", HashAlgorithm::Sha512),
        ] {
            let section = format!("[{name},{sha}]");
            let cases = text
                .split_once(&section)
                .unwrap()
                .1
                .split('[')
                .next()
                .unwrap();
            let mut passed = 0;
            let mut total = 0;
            for case in cases.split("Msg = ").skip(1) {
                let mut lines = case.lines();
                let msg = hex(lines.next().unwrap());
                let mut field =
                    |prefix: &str| hex(lines.next().unwrap().strip_prefix(prefix).unwrap());
                let key = [vec![4], field("Qx = "), field("Qy = ")].concat();
                let sig = [field("R = "), field("S = ")].concat();
                let result = lines.next().unwrap().strip_prefix("Result = ").unwrap();
                assert!(result.starts_with(['P', 'F']));
                let ok = result.starts_with('P');
                assert_eq!(
                    provider.ecdsa_verify(curve, hash, &key, &msg, &sig),
                    ok,
                    "{section} Fall {total}"
                );
                if ok {
                    passed += 1;
                    assert!(!provider.ecdsa_verify(curve, hash, &key, b"", &sig));
                    assert!(!provider.ecdsa_verify(curve, hash, &key[1..], &msg, &sig));
                    assert!(!provider.ecdsa_verify(curve, hash, &key, &msg, &sig[1..]));
                    let mut bad = key.clone();
                    bad[0] = 2;
                    assert!(!provider.ecdsa_verify(curve, hash, &bad, &msg, &sig));
                    for i in [0, sig.len() / 2] {
                        for byte in [0, 255] {
                            let mut bad = sig.clone();
                            bad[i..i + sig.len() / 2].fill(byte);
                            assert!(!provider.ecdsa_verify(curve, hash, &key, &msg, &bad));
                        }
                    }
                }
                total += 1;
            }
            assert_eq!((total, passed), (15, 3), "{section}");
        }
    }
}
