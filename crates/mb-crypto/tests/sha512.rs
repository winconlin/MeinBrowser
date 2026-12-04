//! SHA-384 und SHA-512 über die Anbieter-Schnittstelle, geprüft gegen
//! Testvektoren der beiden festgelegten NIST-Sammlungen.

use std::collections::BTreeMap;

use mb_crypto::{Builtin, Digest, HashAlgorithm, Provider};
use mb_json::Value;

const CAVP: &str = "vectors/cryptography_vectors/hashes/SHA2";
const ALGORITHMS: [(u16, HashAlgorithm); 2] =
    [(384, HashAlgorithm::Sha384), (512, HashAlgorithm::Sha512)];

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

fn compare(algorithm: HashAlgorithm, message: &[u8], expected: &[u8], every_split: bool) {
    let digest = Builtin.digest(algorithm, message);
    assert_eq!(digest.algorithm(), algorithm);
    assert_eq!(
        digest.as_bytes(),
        expected,
        "Nachricht mit {} Bytes",
        message.len()
    );
    assert_eq!(Digest::from_bytes(algorithm, expected), Some(digest));

    let mut context = Builtin.hash(algorithm);
    for piece in message.chunks(127) {
        context.update(piece);
        context.update(&[]);
    }
    assert_eq!(context.finish(), digest);

    if every_split {
        for split in 0..=message.len() {
            let (left, right) = message.split_at(split);
            let mut context = Builtin.hash(algorithm);
            context.update(left);
            context.update(right);
            assert_eq!(context.finish(), digest, "Trennung bei Byte {split}");
        }
    }
}

fn rsp_entries(text: &str) -> Vec<BTreeMap<&str, &str>> {
    let mut entries = Vec::new();
    let mut entry = BTreeMap::new();
    for line in text.lines().map(str::trim) {
        if line.is_empty() {
            if !entry.is_empty() {
                entries.push(std::mem::take(&mut entry));
            }
        } else if !line.starts_with(['#', '[']) {
            let (name, value) = line.split_once(" = ").expect("Name und Wert");
            assert!(entry.insert(name, value).is_none());
        }
    }
    if !entry.is_empty() {
        entries.push(entry);
    }
    entries
}

#[test]
fn cavp_messages() {
    for (bits, algorithm) in ALGORITHMS {
        for (kind, count) in [("ShortMsg", 129), ("LongMsg", 128)] {
            let path = format!("{CAVP}/SHA{bits}{kind}.rsp");
            let vectors = testdata::read("pyca-cryptography", &path);
            let entries = rsp_entries(&vectors);
            assert_eq!(entries.len(), count, "{path}");
            for entry in entries {
                let length: usize = entry["Len"].parse().expect("Länge in Bit");
                // CAVP schreibt für die leere Nachricht das Byte 00.
                let message = if length == 0 {
                    Vec::new()
                } else {
                    hex(entry["Msg"])
                };
                assert_eq!(length, message.len() * 8, "{path}");
                compare(algorithm, &message, &hex(entry["MD"]), kind == "ShortMsg");
            }
        }
    }
}

fn number(value: &Value) -> usize {
    match value {
        Value::Number(text) => text.parse().expect("ganze Zahl"),
        _ => panic!("keine Zahl: {value:?}"),
    }
}

fn monte_round(algorithm: HashAlgorithm, seed: &[u8], length: usize) -> Digest {
    // SHAVS §6.4 und ACVP SHA „Monte Carlo tests“. Die Standardfassung
    // hasht die letzten drei Hashwerte hintereinander. Bei „alternate“
    // wird die Nachricht auf die feste Länge gekürzt oder mit Nullen gefüllt.
    let mut digests: [Option<Digest>; 3] = [None; 3];
    let mut message = Vec::new();
    for _ in 0..1000 {
        message.clear();
        for digest in &digests {
            message.extend_from_slice(digest.as_ref().map_or(seed, Digest::as_bytes));
        }
        message.resize(length, 0);
        digests.rotate_left(1);
        digests[2] = Some(Builtin.digest(algorithm, &message));
    }
    digests[2].expect("letzter Hash")
}

#[test]
fn cavp_monte_carlo() {
    for (bits, algorithm) in ALGORITHMS {
        let path = format!("{CAVP}/SHA{bits}Monte.rsp");
        let vectors = testdata::read("pyca-cryptography", &path);
        let entries = rsp_entries(&vectors);
        let (first, checkpoints) = entries.split_first().expect("Startwert");
        let mut seed = hex(first["Seed"]);
        assert_eq!(seed.len(), algorithm.output_len(), "{path}");
        assert_eq!(checkpoints.len(), 100, "{path}");
        for (round, entry) in checkpoints.iter().enumerate() {
            assert_eq!(entry["COUNT"], round.to_string());
            let digest = monte_round(algorithm, &seed, 3 * algorithm.output_len());
            assert_eq!(digest.to_hex(), entry["MD"], "{path}, Runde {round}");
            seed = digest.as_bytes().to_vec();
        }
    }
}

#[test]
fn acvp_messages_and_monte_carlo() {
    for ((bits, algorithm), byte_cases) in ALGORITHMS.into_iter().zip([132, 1024]) {
        let name = format!("SHA2-{bits}");
        let path = format!("gen-val/json-files/{name}-1.0/internalProjection.json");
        let vectors = testdata::read("acvp-server", &path);
        let root = mb_json::parse(&vectors).expect("JSON");
        let field = |key| root.get(key).and_then(Value::as_str);
        assert_eq!(field("algorithm"), Some(name.as_str()));
        let groups = root
            .get("testGroups")
            .and_then(Value::as_array)
            .expect("Gruppen");
        let mut tested = 0;
        let mut checkpoints = 0;
        for group in groups {
            let tests = group
                .get("tests")
                .and_then(Value::as_array)
                .expect("Testfälle");
            match group.get("testType").and_then(Value::as_str) {
                Some("AFT") => {
                    for case in tests {
                        let length = number(case.get("len").expect("Länge in Bit"));
                        if length.is_multiple_of(8) {
                            let message =
                                hex(case.get("msg").and_then(Value::as_str).expect("Nachricht"));
                            assert_eq!(length, message.len() * 8);
                            let expected =
                                hex(case.get("md").and_then(Value::as_str).expect("Hashwert"));
                            compare(algorithm, &message, &expected, false);
                            tested += 1;
                        }
                    }
                }
                Some("MCT") => {
                    for case in tests {
                        let mut seed =
                            hex(case.get("msg").and_then(Value::as_str).expect("Startwert"));
                        assert_eq!(
                            seed.len() * 8,
                            number(case.get("len").expect("Länge in Bit"))
                        );
                        let length = match group.get("mctVersion").and_then(Value::as_str) {
                            Some("standard") => 3 * algorithm.output_len(),
                            Some("alternate") => seed.len(),
                            other => panic!("unbekannte Monte-Carlo-Fassung: {other:?}"),
                        };
                        let results = case
                            .get("resultsArray")
                            .and_then(Value::as_array)
                            .expect("Ergebnisse");
                        for (round, result) in results.iter().enumerate() {
                            let expected =
                                hex(result.get("md").and_then(Value::as_str).expect("Hashwert"));
                            let digest = monte_round(algorithm, &seed, length);
                            assert_eq!(digest.as_bytes(), expected, "{name}, Runde {round}");
                            seed = digest.as_bytes().to_vec();
                            checkpoints += 1;
                        }
                    }
                }
                Some("LDT") => {} // Die GiB-Vektoren gehören nicht zum normalen Testlauf.
                other => panic!("unbekannte Testgruppe: {other:?}"),
            }
        }
        assert_eq!(tested, byte_cases, "{name}");
        assert_eq!(checkpoints, 100, "{name}");
    }
}

#[test]
fn digest_from_bytes_checks_the_variant_length() {
    assert_eq!(Digest::from_bytes(HashAlgorithm::Sha384, &[0; 64]), None);
    assert_eq!(Digest::from_bytes(HashAlgorithm::Sha512, &[0; 48]), None);
}
