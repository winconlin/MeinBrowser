//! ECDSA über den Anbieter gegen die festgelegten NIST-Signaturprüfungen.

use std::collections::BTreeMap;

use mb_crypto::{Builtin, Digest, EcdsaCurve, EcdsaError, HashAlgorithm, Provider};
use mb_json::Value;

fn hex(text: &str) -> Vec<u8> {
    let (pairs, rest) = text.as_bytes().as_chunks::<2>();
    assert!(rest.is_empty(), "ungerade Zahl von Hexziffern");
    pairs
        .iter()
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).expect("ASCII"), 16).expect("Hex"))
        .collect()
}

fn curve(name: &str) -> Option<EcdsaCurve> {
    match name {
        "P-256" => Some(EcdsaCurve::P256),
        "P-384" => Some(EcdsaCurve::P384),
        _ => None,
    }
}

fn hash(name: &str) -> Option<HashAlgorithm> {
    match name {
        "SHA-256" | "SHA2-256" => Some(HashAlgorithm::Sha256),
        "SHA-384" | "SHA2-384" => Some(HashAlgorithm::Sha384),
        "SHA-512" | "SHA2-512" => Some(HashAlgorithm::Sha512),
        _ => None,
    }
}

fn encoded_key(x: &str, y: &str) -> Vec<u8> {
    let mut key = vec![4];
    key.extend(hex(x));
    key.extend(hex(y));
    key
}

fn nist_case(
    curve: EcdsaCurve,
    hash: HashAlgorithm,
    [message, x, y, r, s]: [&str; 5],
    expected: bool,
) {
    let provider: &dyn Provider = &Builtin;
    let key = encoded_key(x, y);
    let mut signature = hex(r);
    signature.extend(hex(s));
    let digest = provider.digest(hash, &hex(message));
    let result = provider.ecdsa_verify(curve, &key, &digest, &signature);
    assert_eq!(result.is_ok(), expected, "{curve:?} {hash:?} r={r} s={s}");
}

fn field<'a>(value: &'a Value, name: &str) -> &'a str {
    value.get(name).and_then(Value::as_str).expect("Textfeld")
}

fn array<'a>(value: &'a Value, name: &str) -> &'a [Value] {
    value.get(name).and_then(Value::as_array).expect("Liste")
}

#[test]
fn acvp_fips186_5_signature_verification() {
    let text = testdata::read(
        "acvp-server",
        "gen-val/json-files/ECDSA-SigVer-FIPS186-5/internalProjection.json",
    );
    let root = mb_json::parse(&text).expect("ACVP-JSON");
    assert_eq!(field(&root, "algorithm"), "ECDSA");
    assert_eq!(field(&root, "mode"), "sigVer");
    assert_eq!(field(&root, "revision"), "FIPS186-5");
    let (mut accepted, mut rejected) = (0, 0);
    for group in array(&root, "testGroups") {
        let (Some(curve), Some(hash)) =
            (curve(field(group, "curve")), hash(field(group, "hashAlg")))
        else {
            continue;
        };
        assert_eq!(field(group, "testType"), "AFT");
        for case in array(group, "tests") {
            let Some(Value::Bool(expected)) = case.get("testPassed") else {
                panic!("Erwartung fehlt");
            };
            nist_case(
                curve,
                hash,
                ["message", "qx", "qy", "r", "s"].map(|name| field(case, name)),
                *expected,
            );
            if *expected {
                accepted += 1;
            } else {
                rejected += 1;
            }
        }
    }
    assert_eq!((accepted, rejected), (4, 24));
}

#[test]
fn cavp_signature_verification() {
    let text = testdata::read(
        "pyca-cryptography",
        "vectors/cryptography_vectors/asymmetric/ECDSA/FIPS_186-3/SigVer.rsp",
    );
    let mut algorithms = None;
    let mut fields = BTreeMap::new();
    let (mut accepted, mut rejected) = (0, 0);
    for line in text.lines().map(str::trim) {
        if let Some(header) = line
            .strip_prefix('[')
            .and_then(|line| line.strip_suffix(']'))
        {
            let (c, h) = header.split_once(',').expect("Gruppe");
            algorithms = curve(c).zip(hash(h));
        } else if let Some((curve, hash)) = algorithms
            && let Some((name, value)) = line.split_once(" = ")
        {
            if name == "Result" {
                let expected = match value.as_bytes().first() {
                    Some(b'P') => true,
                    Some(b'F') => false,
                    _ => panic!("CAVP-Ergebnis fehlt"),
                };
                nist_case(
                    curve,
                    hash,
                    ["Msg", "Qx", "Qy", "R", "S"].map(|name| fields[name]),
                    expected,
                );
                fields.clear();
                if expected {
                    accepted += 1;
                } else {
                    rejected += 1;
                }
            } else {
                fields.insert(name, value);
            }
        }
    }
    assert_eq!((accepted, rejected), (18, 72));
}

#[test]
fn projective_x_reduces_modulo_the_group_order() {
    // Q ist ein Punkt mit x = n + r. y wurde unabhängig als Quadratwurzel
    // von x³ − 3x + b modulo p bestimmt. Mit e = 0 und s = r ist u₂ = 1,
    // also prüft FIPS unmittelbar x(Q) mod n gegen r.
    let digest = Digest::from_bytes(HashAlgorithm::Sha256, &[0; 32]).expect("Hashlänge");
    for (curve, size, r, x, y) in [
        (
            EcdsaCurve::P256,
            32,
            3,
            "ffffffff00000000ffffffffffffffffbce6faada7179e84f3b9cac2fc632554",
            "484f0c0fda434ef0a808458914f328715d7a545e198ac7eee31dffe861b5d23f",
        ),
        (
            EcdsaCurve::P384,
            48,
            2,
            "ffffffffffffffffffffffffffffffffffffffffffffffffc7634d81f4372ddf581a0db248b0a77aecec196accc52975",
            "674db71d55d1948b3c7d4c562474ad137465f9605bc7c67cb9fab6bf9f3ca2ef87d56a8d920568aa26f7eaf13ee70a45",
        ),
    ] {
        let key = encoded_key(x, y);
        let mut signature = vec![0; 2 * size];
        signature[size - 1] = r;
        signature[2 * size - 1] = r;
        assert_eq!(
            Builtin.ecdsa_verify(curve, &key, &digest, &signature),
            Ok(())
        );
    }
}

#[test]
fn malformed_points_and_scalars_are_rejected() {
    let curve = EcdsaCurve::P256;
    let digest = Builtin.digest(HashAlgorithm::Sha256, b"Nachricht");
    let key = encoded_key(
        "6b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c296",
        "4fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5",
    );
    let mut signature = [0; 64];
    for (offset, other) in [(0, 63), (32, 31)] {
        signature.fill(0);
        signature[other] = 1;
        assert_eq!(
            Builtin.ecdsa_verify(curve, &key, &digest, &signature),
            Err(EcdsaError::InvalidSignature)
        );
        let n = hex("ffffffff00000000ffffffffffffffffbce6faada7179e84f3b9cac2fc632551");
        signature[offset..offset + 32].copy_from_slice(&n);
        assert_eq!(
            Builtin.ecdsa_verify(curve, &key, &digest, &signature),
            Err(EcdsaError::InvalidSignature)
        );
    }
    signature.fill(1);
    assert_eq!(
        Builtin.ecdsa_verify(curve, &key, &digest, &signature[..63]),
        Err(EcdsaError::InvalidSignature)
    );
    let mut wrong_prefix = key.clone();
    wrong_prefix[0] = 2;
    let mut too_large = key.clone();
    too_large[1..33].fill(255);
    let mut off_curve = [0; 65];
    off_curve[0] = 4;
    for invalid in [&[][..], &key[..64], &wrong_prefix, &too_large, &off_curve] {
        assert_eq!(
            Builtin.ecdsa_verify(curve, invalid, &digest, &signature),
            Err(EcdsaError::PublicKey)
        );
    }
}

#[test]
fn point_at_infinity_fails_verification() {
    let key = encoded_key(
        "6b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c296",
        "4fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5",
    );
    // Q = G, r = s = 1 und e = n − 1 ergeben u₁G + u₂Q = nG = ∞.
    let e = hex("ffffffff00000000ffffffffffffffffbce6faada7179e84f3b9cac2fc632550");
    let digest = Digest::from_bytes(HashAlgorithm::Sha256, &e).expect("Hashlänge");
    let mut signature = [0; 64];
    signature[31] = 1;
    signature[63] = 1;
    assert_eq!(
        Builtin.ecdsa_verify(EcdsaCurve::P256, &key, &digest, &signature),
        Err(EcdsaError::InvalidSignature)
    );
}
