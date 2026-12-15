use mb_crypto::{Builtin, Provider};
use mb_json::Value;

fn hex(text: &str) -> Vec<u8> {
    let (pairs, rest) = text.as_bytes().as_chunks::<2>();
    assert!(rest.is_empty(), "ungerade Zahl von Hexziffern");
    pairs
        .iter()
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).expect("ASCII"), 16).expect("Hex"))
        .collect()
}

fn field<'a>(value: &'a Value, name: &str) -> &'a str {
    value.get(name).and_then(Value::as_str).expect("Textfeld")
}

fn array<'a>(value: &'a Value, name: &str) -> &'a [Value] {
    value.get(name).and_then(Value::as_array).expect("Liste")
}
fn bytes<const N: usize>(v: &Value, name: &str) -> [u8; N] {
    hex(field(v, name)).try_into().unwrap()
}
#[test]
fn acvp() {
    let mut counts = [0; 5];
    for mode in ["keyGen", "encapDecap"] {
        let path = format!("gen-val/json-files/ML-KEM-{mode}-FIPS203/internalProjection.json");
        let root = mb_json::parse(&testdata::read("acvp-server", &path)).unwrap();
        for group in array(&root, "testGroups") {
            if field(group, "parameterSet") != "ML-KEM-768" {
                continue;
            }
            for case in array(group, "tests") {
                let ek = bytes(case, "ek");
                let dk = bytes(case, "dk");
                let mut secret = [0; 32];
                let passed = || case.get("testPassed").and_then(Value::as_bool).unwrap();
                match group.get("function").and_then(Value::as_str) {
                    None => {
                        let mut public = [0; 1184];
                        let mut private = [0; 2400];
                        assert!(Builtin.mlkem768_keygen(
                            &bytes(case, "d"),
                            &bytes(case, "z"),
                            &mut public,
                            &mut private
                        ));
                        assert_eq!(public, ek);
                        assert_eq!(private, dk);
                        counts[0] += 1;
                    }
                    Some("encapsulation") => {
                        let ct = Builtin
                            .mlkem768_encaps(&ek, &bytes(case, "m"), &mut secret)
                            .unwrap();
                        assert_eq!(ct, bytes(case, "c"));
                        assert_eq!(secret, bytes(case, "k"));
                        counts[1] += 1;
                    }
                    Some("decapsulation") => {
                        assert!(Builtin.mlkem768_decaps(&dk, &bytes(case, "c"), &mut secret));
                        assert_eq!(secret, bytes(case, "k"));
                        counts[2] += 1;
                    }
                    Some("encapsulationKeyCheck") => {
                        assert_eq!(
                            Builtin
                                .mlkem768_encaps(&ek, &[0; 32], &mut secret)
                                .is_some(),
                            passed()
                        );
                        counts[3] += 1;
                    }
                    Some("decapsulationKeyCheck") => {
                        assert_eq!(
                            Builtin.mlkem768_decaps(&dk, &[0; 1088], &mut secret),
                            passed()
                        );
                        counts[4] += 1;
                    }
                    _ => panic!(),
                }
            }
        }
    }
    assert_eq!(counts, [25, 25, 10, 10, 10]);
}
