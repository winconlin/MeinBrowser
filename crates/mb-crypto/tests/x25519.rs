//! X25519 über den Anbieter gegen RFC 7748 und NIST ACVP.

use mb_crypto::{Builtin, Provider, X25519_BASEPOINT, X25519Error};
use mb_json::Value;

fn hex(text: &str) -> Vec<u8> {
    let (pairs, rest) = text.as_bytes().as_chunks::<2>();
    assert!(rest.is_empty(), "ungerade Zahl von Hexziffern");
    pairs
        .iter()
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).expect("ASCII"), 16).expect("Hex"))
        .collect()
}

fn key(text: &str) -> [u8; 32] {
    hex(text).try_into().expect("32 Bytes")
}

fn exchange(private: &[u8; 32], peer: &[u8; 32]) -> [u8; 32] {
    let provider: &dyn Provider = &Builtin;
    let mut output = [0; 32];
    provider.x25519(private, peer, &mut output).expect("X25519");
    output
}

#[test]
fn rfc7748_vectors() {
    let text = testdata::read(
        "pyca-cryptography",
        "vectors/cryptography_vectors/asymmetric/X25519/rfc7748.txt",
    );
    let mut count = 0;
    for group in text.split("\nCOUNT = ").skip(1) {
        let mut lines = group.lines().skip(1);
        let mut value = |label| {
            let (name, value) = lines
                .next()
                .expect("Vektorzeile")
                .split_once(" = ")
                .expect("Wert");
            assert_eq!(name, label);
            key(value)
        };
        let scalar = value("INPUT_SCALAR");
        let coordinate = value("INPUT_U");
        let expected = value("OUTPUT_U");
        assert_eq!(exchange(&scalar, &coordinate), expected);
        count += 1;
    }
    assert_eq!(count, 3);

    // Wiederholung aus §5.2. Jeweils der alte Skalar wird zur Koordinate.
    let mut scalar = X25519_BASEPOINT;
    let mut coordinate = X25519_BASEPOINT;
    for _ in 0..1000 {
        let next = exchange(&scalar, &coordinate);
        coordinate = scalar;
        scalar = next;
    }
    assert_eq!(
        scalar,
        key("684cf59ba83309552800ef566f2f4d3c1c3887c49360e3875f2eb94d99532c51")
    );
}

#[test]
fn rfc7748_agreement() {
    // Die beiden Schlüsselpaare und das gemeinsame Geheimnis aus §6.1.
    let alice = key("77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a");
    let bob = key("5dab087e624a8a4b79e17f8b83800ee66f3bb1292618b6fd1c2f8b27ff88e0eb");
    let alice_public = key("8520f0098930a754748b7ddcb43ef75a0dbf3a0d26381af4eba4a98eaa9b4e6a");
    let bob_public = key("de9edb7d7b7dc1b4d35b61c2ece435373f8343c85b78674dadfc7e146f882b4f");
    let expected = key("4a5d9d5ba4ce2de1728e3bf480350f25e07e21c947d19e3376f09b3c1e161742");
    assert_eq!(exchange(&alice, &X25519_BASEPOINT), alice_public);
    assert_eq!(exchange(&bob, &X25519_BASEPOINT), bob_public);
    assert_eq!(exchange(&alice, &bob_public), expected);
    assert_eq!(exchange(&bob, &alice_public), expected);
}

fn field<'a>(value: &'a Value, name: &str) -> &'a str {
    value.get(name).and_then(Value::as_str).expect("Textfeld")
}

fn array<'a>(value: &'a Value, name: &str) -> &'a [Value] {
    value.get(name).and_then(Value::as_array).expect("Liste")
}

fn acvp(mode: &str, check: impl Fn(&Value)) -> usize {
    let path = format!("gen-val/json-files/XECDH-{mode}-RFC7748/internalProjection.json");
    let root = mb_json::parse(&testdata::read("acvp-server", &path)).expect("ACVP-JSON");
    assert_eq!(field(&root, "algorithm"), "XECDH");
    assert_eq!(field(&root, "mode"), mode);
    assert_eq!(field(&root, "revision"), "RFC7748");
    let mut count = 0;
    for group in array(&root, "testGroups") {
        if field(group, "curve") == "Curve25519" && field(group, "testType") == "AFT" {
            for case in array(group, "tests") {
                check(case);
                count += 1;
            }
        }
    }
    count
}

#[test]
fn nist_public_keys_and_secrets() {
    assert_eq!(
        acvp("keyGen", |case| {
            let private = key(field(case, "privateKey"));
            assert_eq!(
                exchange(&private, &X25519_BASEPOINT),
                key(field(case, "publicKey"))
            );
        }),
        10
    );
    assert_eq!(
        acvp("SSC", |case| {
            let private_iut = key(field(case, "privateIut"));
            let private_server = key(field(case, "privateServer"));
            let public_iut = key(field(case, "publicIut"));
            let public_server = key(field(case, "publicServer"));
            let expected = key(field(case, "z"));
            assert_eq!(case.get("testPassed"), Some(&Value::Bool(true)));
            assert_eq!(exchange(&private_iut, &X25519_BASEPOINT), public_iut);
            assert_eq!(exchange(&private_server, &X25519_BASEPOINT), public_server);
            assert_eq!(exchange(&private_iut, &public_server), expected);
            assert_eq!(exchange(&private_server, &public_iut), expected);
        }),
        25
    );
}

#[test]
fn nist_fixed_size_and_ignored_bit() {
    assert_eq!(
        acvp("keyVer", |case| {
            let private = key(field(case, "privateKey"));
            let peer = hex(field(case, "publicKey"));
            let valid = case.get("testPassed") == Some(&Value::Bool(true));
            let Ok(peer) = <[u8; 32]>::try_from(peer) else {
                assert!(!valid, "die API erwartet genau 32 Bytes");
                return;
            };
            assert!(valid);
            let mut masked = peer;
            masked[31] &= 127;
            assert_eq!(masked, exchange(&private, &X25519_BASEPOINT));
            assert_eq!(exchange(&private, &peer), exchange(&private, &masked));
        }),
        16
    );
}

#[test]
fn noncanonical_coordinates_and_zero_results() {
    let private = [0x93; 32];
    let mut equivalent = private;
    equivalent[0] ^= 7;
    equivalent[31] ^= 192;
    assert_eq!(
        exchange(&private, &X25519_BASEPOINT),
        exchange(&equivalent, &X25519_BASEPOINT)
    );

    for i in 0..19 {
        let mut reduced = [0; 32];
        reduced[0] = i;
        let mut unreduced = [255; 32];
        unreduced[0] = 237 + i;
        let mut left = [0xA7; 32];
        let mut right = left;
        let expected = Builtin.x25519(&private, &reduced, &mut left);
        for high_byte in [127, 255] {
            unreduced[31] = high_byte;
            assert_eq!(Builtin.x25519(&private, &unreduced, &mut right), expected);
            assert_eq!(left, right);
        }
        if i < 2 {
            assert_eq!(expected, Err(X25519Error::AllZero));
            assert_eq!(left, [0xA7; 32]);
        } else {
            assert_eq!(expected, Ok(()));
            assert_eq!(left[31] & 128, 0);
        }
    }

    let mut p_minus_one = [255; 32];
    p_minus_one[0] = 236;
    p_minus_one[31] = 127;
    let mut output = [0xA7; 32];
    assert_eq!(
        Builtin.x25519(&private, &p_minus_one, &mut output),
        Err(X25519Error::AllZero)
    );
    assert_eq!(output, [0xA7; 32]);
}
