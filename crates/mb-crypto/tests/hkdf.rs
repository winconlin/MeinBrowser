//! HKDF über die Anbieter-Schnittstelle gegen RFC 5869 und NIST ACVP.

use std::{
    collections::BTreeMap,
    sync::atomic::{AtomicUsize, Ordering},
};

use mb_crypto::{Builtin, HashAlgorithm, HashContext, HkdfError, HmacContext, Provider};
use mb_json::Value;

const ALGORITHMS: [HashAlgorithm; 3] = [
    HashAlgorithm::Sha256,
    HashAlgorithm::Sha384,
    HashAlgorithm::Sha512,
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

#[test]
fn rfc_5869_and_long_pyca_vector() {
    let provider: &dyn Provider = &Builtin;
    let algorithm = HashAlgorithm::Sha256;
    for (name, count) in [("rfc-5869-HKDF-SHA256.txt", 3), ("hkdf-generated.txt", 1)] {
        let path = format!("vectors/cryptography_vectors/KDF/{name}");
        let vectors = testdata::read("pyca-cryptography", &path);
        let mut tested = 0;
        for case in vectors.split("COUNT = ").skip(1) {
            let fields: BTreeMap<_, _> = case
                .lines()
                .map(str::trim)
                .filter(|line| !line.starts_with('#'))
                .filter_map(|line| line.split_once('='))
                .map(|(key, value)| (key.trim(), value.trim()))
                .collect();
            assert_eq!(fields["Hash"], "SHA-256");
            let salt = hex(fields["salt"]);
            let ikm = hex(fields["IKM"]);
            let info = hex(fields["info"]);
            let expected = hex(fields["OKM"]);
            assert_eq!(expected.len(), fields["L"].parse::<usize>().expect("Länge"));
            let prk = provider
                .hkdf_extract(algorithm, Some(&salt), &ikm)
                .expect("Extract");
            assert_eq!(prk.algorithm(), algorithm);
            if let Some(expected_prk) = fields.get("PRK") {
                assert_eq!(prk.as_bytes(), hex(expected_prk));
            }
            if salt.is_empty() {
                let default = provider
                    .hkdf_extract(algorithm, None, &ikm)
                    .expect("Extract");
                assert_eq!(prk.as_bytes(), default.as_bytes());
            }
            let mut output = vec![0; expected.len()];
            provider
                .hkdf_expand(algorithm, prk.as_bytes(), &info, &mut output)
                .expect("Expand");
            assert_eq!(output, expected, "{name}, Fall {tested}");
            tested += 1;
        }
        assert_eq!(tested, count, "{name}");
    }
}

fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value.get(name).and_then(Value::as_str).expect("Textfeld")
}

fn integer(value: &Value, name: &str) -> u32 {
    match value.get(name) {
        Some(Value::Number(text)) => text.parse().expect("ganze Zahl"),
        _ => panic!("Zahl {name} fehlt"),
    }
}

#[test]
fn acvp_derivation_and_validation() {
    let vectors = testdata::read(
        "acvp-server",
        "gen-val/json-files/KDA-HKDF-Sp800-56Cr1/internalProjection.json",
    );
    let root = mb_json::parse(&vectors).expect("JSON");
    assert_eq!(text(&root, "mode"), "HKDF");
    assert_eq!(text(&root, "revision"), "Sp800-56Cr1");
    let groups = root
        .get("testGroups")
        .and_then(Value::as_array)
        .expect("Gruppen");
    let mut counts = [[0; 2]; 3];
    for group in groups {
        let kind = text(group, "testType");
        let kind_index = match kind {
            "AFT" => 0,
            "VAL" => 1,
            _ => panic!("unbekannte Testart {kind}"),
        };
        let tests = group.get("tests").and_then(Value::as_array).expect("Fälle");
        for case in tests {
            let input = case.get("kdfParameter").expect("KDF-Parameter");
            let algorithm_index = match text(input, "hmacAlg") {
                "SHA2-256" => 0,
                "SHA2-384" => 1,
                "SHA2-512" => 2,
                _ => continue,
            };
            let algorithm = ALGORITHMS[algorithm_index];
            let length = integer(input, "l");
            assert!(length.is_multiple_of(8));
            // ACVP kodiert hier Party-ID und optionale ephemere Daten
            // für U und V hintereinander, dann l als 32-Bit-Bitzahl.
            assert_eq!(text(input, "fixedInfoPattern"), "uPartyInfo||vPartyInfo||l");
            assert_eq!(text(input, "fixedInputEncoding"), "concatenation");
            assert_eq!(
                input.get("requiresAdditionalNoncePair"),
                Some(&Value::Bool(false))
            );
            let mut info = Vec::new();
            for name in ["fixedInfoPartyU", "fixedInfoPartyV"] {
                let party = case.get(name).expect("Partei");
                info.extend(hex(text(party, "partyId")));
                if let Some(ephemeral) = party.get("ephemeralData").and_then(Value::as_str) {
                    info.extend(hex(ephemeral));
                }
            }
            info.extend(length.to_be_bytes());
            let expected = hex(text(case, "dkm"));
            assert_eq!(expected.len() * 8, usize::try_from(length).expect("klein"));
            let salt = hex(text(input, "salt"));
            let ikm = hex(text(input, "z"));
            let prk = Builtin
                .hkdf_extract(algorithm, Some(&salt), &ikm)
                .expect("Extract");
            let mut output = vec![0; expected.len()];
            Builtin
                .hkdf_expand(algorithm, prk.as_bytes(), &info, &mut output)
                .expect("Expand");
            let valid = match case.get("testPassed") {
                Some(Value::Bool(valid)) if kind == "VAL" => *valid,
                None if kind == "AFT" => true,
                _ => panic!("unerwartetes Prüfergebnis für {kind}"),
            };
            assert_eq!(output == expected, valid, "tcId {}", integer(case, "tcId"));
            counts[algorithm_index][kind_index] += 1;
        }
    }
    assert_eq!(counts, [[50, 50]; 3]);
}

#[test]
fn lengths_and_public_parameters() {
    for algorithm in ALGORITHMS {
        let block = algorithm.output_len();
        let prk = vec![0xA7; block + 1];
        let mut output = vec![0xC5; 255 * block + 1];
        assert_eq!(
            Builtin.hkdf_expand(algorithm, &prk, b"Kontext", &mut output),
            Err(HkdfError::OutputTooLong)
        );
        assert!(output.iter().all(|&byte| byte == 0xC5));

        let mut short_output = [0xD5];
        assert_eq!(
            Builtin.hkdf_expand(algorithm, &prk[..block - 1], b"Kontext", &mut short_output),
            Err(HkdfError::ShortPrk)
        );
        assert_eq!(short_output, [0xD5]);
        Builtin
            .hkdf_expand(algorithm, &prk, b"", &mut [])
            .expect("leere Ausgabe");

        output.pop();
        Builtin
            .hkdf_expand(algorithm, &prk, b"Kontext", &mut output)
            .expect("255 Blöcke");
        Builtin
            .hkdf_expand(algorithm, &prk, b"Kontext", &mut short_output)
            .expect("Teilblock");
        assert_eq!(output.first(), short_output.first());
    }
}

#[test]
fn provider_failure_clears_the_entire_output() {
    struct FailsAfterFirst(AtomicUsize);

    impl Provider for FailsAfterFirst {
        fn hash(&self, algorithm: HashAlgorithm) -> Box<dyn HashContext> {
            Builtin.hash(algorithm)
        }

        fn hmac_begin(&self, algorithm: HashAlgorithm, key: &[u8]) -> Option<Box<dyn HmacContext>> {
            if self.0.fetch_add(1, Ordering::Relaxed) == 0 {
                Builtin.hmac_begin(algorithm, key)
            } else {
                None
            }
        }
    }

    let provider = FailsAfterFirst(AtomicUsize::new(0));
    let algorithm = HashAlgorithm::Sha256;
    let mut output = [0xE2; 80];
    assert_eq!(
        provider.hkdf_expand(algorithm, &[0; 32], b"Kontext", &mut output),
        Err(HkdfError::HmacUnavailable)
    );
    assert_eq!(provider.0.load(Ordering::Relaxed), 2);
    assert_eq!(output, [0; 80]);
    assert!(matches!(
        provider.hkdf_extract(algorithm, None, b"Schluesselmaterial"),
        Err(HkdfError::HmacUnavailable)
    ));
}
