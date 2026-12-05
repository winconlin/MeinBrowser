//! AES und GCM über den Anbieter gegen die festgelegten NIST-Vektoren.

use std::collections::BTreeMap;

use mb_crypto::{AesError, Builtin, Provider};
use mb_json::Value;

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

fn rsp(text: &str, mut case: impl FnMut(&BTreeMap<&str, &str>, &BTreeMap<&str, &str>, bool)) {
    let normalized = text.replace("\r\n", "\n");
    let mut group = BTreeMap::new();
    for paragraph in normalized.split("\n\n") {
        let mut fields = BTreeMap::new();
        let mut rejected = false;
        for line in paragraph.lines().map(str::trim) {
            if let Some(header) = line
                .strip_prefix('[')
                .and_then(|line| line.strip_suffix(']'))
            {
                if let Some((name, value)) = header.split_once('=') {
                    group.insert(name.trim(), value.trim());
                }
            } else if line == "FAIL" {
                rejected = true;
            } else if !line.starts_with('#')
                && let Some((name, value)) = line.split_once('=')
            {
                fields.insert(name.trim(), value.trim());
            }
        }
        if !fields.is_empty() {
            case(&group, &fields, rejected);
        }
    }
}

fn check_block(key: &[u8], plaintext: &[u8], ciphertext: &[u8]) {
    let (plaintext, plaintext_tail) = plaintext.as_chunks::<16>();
    let (ciphertext, ciphertext_tail) = ciphertext.as_chunks::<16>();
    assert!(plaintext_tail.is_empty() && ciphertext_tail.is_empty());
    assert_eq!(plaintext.len(), ciphertext.len());
    let provider: &dyn Provider = &Builtin;
    for (pt, ct) in plaintext.iter().zip(ciphertext) {
        let mut block = *pt;
        provider.aes_encrypt_block(key, &mut block).expect("AES");
        assert_eq!(&block, ct);
        provider.aes_decrypt_block(key, &mut block).expect("AES");
        assert_eq!(&block, pt);
    }
}

#[test]
fn cavp_blocks() {
    for (file, expected) in [("ECBGFSbox128.rsp", 14), ("ECBKeySbox256.rsp", 32)] {
        let path = format!("vectors/cryptography_vectors/ciphers/AES/ECB/{file}");
        let mut count = 0;
        rsp(&testdata::read("pyca-cryptography", &path), |_, case, _| {
            check_block(
                &hex(case["KEY"]),
                &hex(case["PLAINTEXT"]),
                &hex(case["CIPHERTEXT"]),
            );
            count += 1;
        });
        assert_eq!(count, expected, "{file}");
    }
}

fn check_gcm(
    key: &[u8],
    iv: &[u8],
    aad: &[u8],
    ciphertext: &[u8],
    tag: &[u8; 16],
    plaintext: Option<&[u8]>,
) {
    let provider: &dyn Provider = &Builtin;
    let mut data = ciphertext.to_vec();
    let result = provider.aes_gcm_open(key, iv, aad, tag, &mut data);
    if let Some(plaintext) = plaintext {
        assert_eq!(result, Ok(()));
        assert_eq!(data, plaintext);
        assert_eq!(provider.aes_gcm_seal(key, iv, aad, &mut data), Ok(*tag));
        assert_eq!(data, ciphertext);
    } else {
        assert_eq!(result, Err(AesError::Authentication));
        assert_eq!(data, ciphertext);
    }
}

#[test]
fn cavp_gcm() {
    for bits in [128, 256] {
        for (prefix, expected_rejections) in [
            ("gcmEncryptExtIV", 0),
            ("gcmDecrypt", if bits == 128 { 590 } else { 566 }),
        ] {
            let path = format!("vectors/cryptography_vectors/ciphers/AES/GCM/{prefix}{bits}.rsp");
            let mut count = 0;
            let mut rejections = 0;
            rsp(
                &testdata::read("pyca-cryptography", &path),
                |group, case, rejected| {
                    if group.get("Taglen") != Some(&"128") {
                        return;
                    }
                    let candidate = hex(case["Tag"]).try_into().expect("voller Tag");
                    let plaintext = if rejected {
                        None
                    } else {
                        Some(hex(case["PT"]))
                    };
                    check_gcm(
                        &hex(case["Key"]),
                        &hex(case["IV"]),
                        &hex(case["AAD"]),
                        &hex(case["CT"]),
                        &candidate,
                        plaintext.as_deref(),
                    );
                    count += 1;
                    rejections += usize::from(rejected);
                },
            );
            assert_eq!(count, 1125, "{path}");
            assert_eq!(rejections, expected_rejections, "{path}");
        }
    }
}

fn field<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).expect("Textfeld")
}

fn integer(value: &Value, key: &str) -> usize {
    match value.get(key) {
        Some(Value::Number(text)) => text.parse().expect("ganze Zahl"),
        _ => panic!("Zahl {key} fehlt"),
    }
}

#[test]
fn acvp_functional_cases() {
    for (mode, expected) in [("ECB", 1418), ("GCM", 30)] {
        let path = format!("gen-val/json-files/ACVP-AES-{mode}-1.0/internalProjection.json");
        let text = testdata::read("acvp-server", &path);
        let root = mb_json::parse(&text).expect("JSON");
        assert_eq!(field(&root, "algorithm"), format!("ACVP-AES-{mode}"));
        let groups = root
            .get("testGroups")
            .and_then(Value::as_array)
            .expect("Gruppen");
        let mut count = 0;
        for group in groups {
            if field(group, "testType") != "AFT"
                || !matches!(integer(group, "keyLen"), 128 | 256)
                || (mode == "GCM" && integer(group, "tagLen") != 128)
            {
                continue;
            }

            let cases = group.get("tests").and_then(Value::as_array).expect("Fälle");
            for case in cases {
                let key = hex(field(case, "key"));
                let pt = hex(field(case, "pt"));
                let ct = hex(field(case, "ct"));
                if mode == "ECB" {
                    check_block(&key, &pt, &ct);
                } else {
                    let tag = hex(field(case, "tag")).try_into().expect("voller Tag");
                    let valid = case.get("testPassed") == Some(&Value::Bool(true));
                    check_gcm(
                        &key,
                        &hex(field(case, "iv")),
                        &hex(field(case, "aad")),
                        &ct,
                        &tag,
                        valid.then_some(pt.as_slice()),
                    );
                }
                count += 1;
            }
        }
        assert_eq!(count, expected);
    }
}

#[test]
fn invalid_inputs_leave_buffers_intact() {
    let key = [0; 16];
    let iv = [0; 12];
    let mut block = [0xC5; 16];
    assert_eq!(
        Builtin.aes_encrypt_block(&[0; 24], &mut block),
        Err(AesError::KeyLength)
    );
    assert_eq!(
        Builtin.aes_decrypt_block(&[0; 15], &mut block),
        Err(AesError::KeyLength)
    );
    assert_eq!(
        Builtin.aes_gcm_seal(&key, &[], &[], &mut block),
        Err(AesError::EmptyIv)
    );
    assert_eq!(block, [0xC5; 16]);

    let tag = Builtin
        .aes_gcm_seal(&key, &iv, b"Zusatzdaten", &mut block)
        .expect("GCM");
    let encrypted = block;
    for index in 0..tag.len() {
        let mut changed = tag;
        changed[index] ^= 1;
        assert_eq!(
            Builtin.aes_gcm_open(&key, &iv, b"Zusatzdaten", &changed, &mut block),
            Err(AesError::Authentication)
        );
        assert_eq!(block, encrypted);
    }
    assert_eq!(
        Builtin.aes_gcm_open(&key, &iv, b"anderer Kontext", &tag, &mut block),
        Err(AesError::Authentication)
    );
    assert_eq!(block, encrypted);
}
