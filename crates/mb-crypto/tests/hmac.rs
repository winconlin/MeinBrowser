//! HMAC über die Anbieter-Schnittstelle gegen RFC 4231 und NIST ACVP.

use std::collections::BTreeMap;

use mb_crypto::{Builtin, HashAlgorithm, HashContext, HmacTag, Provider};
use mb_json::Value;

const ALGORITHMS: [(u16, HashAlgorithm); 3] = [
    (256, HashAlgorithm::Sha256),
    (384, HashAlgorithm::Sha384),
    (512, HashAlgorithm::Sha512),
];

fn hex(text: &str) -> Vec<u8> {
    text.as_bytes()
        .chunks(2)
        .map(|pair| {
            assert_eq!(pair.len(), 2, "ungerade Zahl von Hexziffern");
            let pair = std::str::from_utf8(pair).expect("ASCII");
            u8::from_str_radix(pair, 16).expect("Hexziffern")
        })
        .collect()
}

fn tag(algorithm: HashAlgorithm, key: &[u8], message: &[u8]) -> HmacTag {
    let provider: &dyn Provider = &Builtin;
    provider.hmac(algorithm, key, message).expect("HMAC")
}

#[test]
fn rfc_4231_full_tags() {
    for (bits, algorithm) in ALGORITHMS {
        let path = format!("vectors/cryptography_vectors/HMAC/rfc-4231-sha{bits}.txt");
        let vectors = testdata::read("pyca-cryptography", &path).replace("\r\n", "\n");
        let mut cases = 0;
        for paragraph in vectors.split("\n\n") {
            let fields: BTreeMap<_, _> = paragraph
                .lines()
                .map(str::trim)
                .filter(|line| !line.starts_with('#'))
                .filter_map(|line| line.split_once(" = "))
                .collect();
            if fields.is_empty() {
                continue;
            }

            let key = hex(fields["Key"]);
            let message = hex(fields["Msg"]);
            let expected = hex(fields["MD"]);
            assert_eq!(
                message.len() * 8,
                fields["Len"].parse::<usize>().expect("Bit")
            );

            let actual = tag(algorithm, &key, &message);
            assert_eq!(actual.algorithm(), algorithm);
            assert!(actual.verify(&expected), "{path}, Fall {cases}");
            assert_eq!(actual.as_bytes(), expected);

            let provider: &dyn Provider = &Builtin;
            for split in 0..=message.len() {
                let (first, last) = message.split_at(split);
                let mut stream = provider.hmac_begin(algorithm, &key).expect("HMAC");
                stream.update(first);
                stream.update(&[]);
                stream.update(last);
                assert!(
                    stream.finish().verify(&expected),
                    "{path}, Trennung bei {split}"
                );
            }
            cases += 1;
        }
        // Die Sammlung enthält die sechs vollständigen Tags aus RFC 4231.
        assert_eq!(cases, 6, "{path}");
    }
}

fn number(value: &Value, name: &str) -> usize {
    match value.get(name) {
        Some(Value::Number(text)) => text.parse().expect("ganze Zahl"),
        _ => panic!("Zahl {name} fehlt"),
    }
}

fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value.get(name).and_then(Value::as_str).expect("Textfeld")
}

#[test]
fn acvp_truncated_reference_tags() {
    // ACVP liefert hier gekürzte Tags. Für die Funktionsprüfung zählen
    // diese Bytes als Präfix des vollständigen HMAC-Ergebnisses.
    for (bits, algorithm) in ALGORITHMS {
        let name = format!("HMAC-SHA2-{bits}");
        let path = format!("gen-val/json-files/{name}-1.0/internalProjection.json");
        let vectors = testdata::read("acvp-server", &path);
        let root = mb_json::parse(&vectors).expect("JSON");
        assert_eq!(text(&root, "algorithm"), name);
        let groups = root
            .get("testGroups")
            .and_then(Value::as_array)
            .expect("Gruppen");
        let mut count = 0;
        for group in groups {
            assert_eq!(text(group, "testType"), "AFT");
            let key_bits = number(group, "keyLen");
            let message_bits = number(group, "msgLen");
            let mac_bits = number(group, "macLen");
            let cases = group.get("tests").and_then(Value::as_array).expect("Fälle");
            for case in cases {
                let key = hex(text(case, "key"));
                let message = hex(text(case, "msg"));
                let expected = hex(text(case, "mac"));
                assert_eq!(key.len() * 8, key_bits);
                assert_eq!(message.len() * 8, message_bits);
                assert_eq!(expected.len() * 8, mac_bits);
                let actual = tag(algorithm, &key, &message);
                assert_eq!(
                    actual.as_bytes().get(..expected.len()),
                    Some(expected.as_slice()),
                    "{name}, tcId {}",
                    number(case, "tcId")
                );
                count += 1;
            }
        }
        assert_eq!(count, 975, "{name}");
    }
}

#[test]
fn verify_checks_all_bytes_and_the_length() {
    for (_, algorithm) in ALGORITHMS {
        let actual = tag(algorithm, b"Schluessel", b"Nachricht");
        let bytes = actual.as_bytes();
        assert!(
            HmacTag::from_bytes(algorithm, bytes)
                .expect("richtige Länge")
                .verify(bytes)
        );
        let short = bytes.get(..bytes.len() - 1).expect("Präfix");
        assert!(HmacTag::from_bytes(algorithm, short).is_none());
        assert!(!actual.verify(short));
        let mut long = bytes.to_vec();
        long.push(0);
        assert!(HmacTag::from_bytes(algorithm, &long).is_none());
        assert!(!actual.verify(&long));

        let mut wrong = bytes.to_vec();
        for index in 0..wrong.len() {
            wrong[index] ^= 0x80;
            assert!(!actual.verify(&wrong));
            wrong[index] ^= 0x80;
        }
    }
}

#[test]
fn existing_provider_can_supply_hashes_only() {
    struct HashOnly;

    impl Provider for HashOnly {
        fn hash(&self, algorithm: HashAlgorithm) -> Box<dyn HashContext> {
            Builtin.hash(algorithm)
        }
    }

    let provider: &dyn Provider = &HashOnly;
    assert!(provider.hmac_begin(HashAlgorithm::Sha256, &[]).is_none());
    assert!(provider.hmac(HashAlgorithm::Sha256, &[], &[]).is_none());
}
