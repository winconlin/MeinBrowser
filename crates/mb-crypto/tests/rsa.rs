use mb_crypto::{Builtin, HashAlgorithm, Provider, RsaKey, RsaPadding};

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
    for (name, padding) in [
        ("15", RsaPadding::Pkcs1v15),
        ("PSS", RsaPadding::Pss { salt_len: 10 }),
    ] {
        let text = testdata::read(
            "pyca-cryptography",
            &format!(
                "vectors/cryptography_vectors/asymmetric/RSA/FIPS_186-2/SigVer{name}_186-3.rsp"
            ),
        );
        let mut n = vec![];
        let mut hash = None;
        let mut exponent = 0;
        let mut msg = vec![];
        let mut sig = vec![];
        let mut counts = [0; 2];
        for line in text.lines() {
            let Some((field, value)) = line.split_once(" = ") else {
                continue;
            };
            match field {
                "n" => n = hex(value),
                "SHAAlg" => {
                    hash = match value {
                        "SHA256" => Some(HashAlgorithm::Sha256),
                        "SHA384" => Some(HashAlgorithm::Sha384),
                        "SHA512" => Some(HashAlgorithm::Sha512),
                        _ => None,
                    }
                }
                "e" => exponent = u32::from_str_radix(value, 16).unwrap(),
                "Msg" => msg = hex(value),
                "S" => sig = hex(value),
                "Result" if n.len() >= 256 && hash.is_some() => {
                    let hash = hash.unwrap();
                    let key = RsaKey {
                        modulus: &n,
                        exponent,
                    };
                    let ok = value.starts_with('P');
                    assert_eq!(
                        Builtin.rsa_verify(key, padding, hash, &msg, &sig),
                        ok,
                        "{name} {} {hash:?} {value}",
                        n.len()
                    );
                    counts[usize::from(ok)] += 1;
                    if ok {
                        assert!(!Builtin.rsa_verify(key, padding, hash, &msg, &n));
                        assert!(!Builtin.rsa_verify(key, padding, hash, &msg, &sig[1..]));
                        assert!(!Builtin.rsa_verify(
                            key,
                            RsaPadding::Pss {
                                salt_len: hash.output_len()
                            },
                            hash,
                            &msg,
                            &sig
                        ));
                    }
                }
                _ => {}
            }
        }
        assert_eq!(counts, [135, 27]);
    }
}

#[test]
fn non_byte_aligned_modulus_and_tls_salt() {
    for (sample, scheme) in [
        (
            include_bytes!("../../../fuzz/seeds/rsa/pss"),
            RsaPadding::Pss { salt_len: 32 },
        ),
        (
            include_bytes!("../../../fuzz/seeds/rsa/v15"),
            RsaPadding::Pkcs1v15,
        ),
    ] {
        let (modulus, sig) = sample.split_at(sample.len() / 2);
        let key = RsaKey {
            modulus,
            exponent: 65537,
        };
        assert!(Builtin.rsa_verify(key, scheme, HashAlgorithm::Sha256, b"MeinBrowser", sig));
        for salt_len in [0, 31, 33, usize::MAX] {
            assert!(!Builtin.rsa_verify(
                key,
                RsaPadding::Pss { salt_len },
                HashAlgorithm::Sha256,
                b"MeinBrowser",
                sig
            ));
        }
    }
}
