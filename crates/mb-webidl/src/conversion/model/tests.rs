use super::*;
use crate::{index, members, metadata, types};
use mb_base::Cancel;

#[derive(Default)]
struct Fake {
    trace: Vec<&'static str>,
    text: DomString,
    number: f64,
    fail: bool,
    cancel: Option<Cancel>,
    malformed: bool,
}
impl Host for Fake {
    type Value = u8;
    type Error = &'static str;
    fn class(&self, v: u8) -> Class {
        match v {
            0 => Class::Undefined,
            1 => Class::Null,
            2 => Class::Boolean(true),
            3 => Class::Number(self.number.to_bits()),
            4 => Class::String,
            5 => Class::BigInt,
            6 => Class::Symbol,
            _ => Class::Object,
        }
    }
    fn string(&self, v: u8) -> Option<&DomString> {
        (v == 4).then_some(&self.text)
    }
    fn implements(&self, v: u8, _: DefinitionId) -> bool {
        v == 7
    }
    fn to_boolean(&self, v: u8) -> bool {
        !matches!(v, 0 | 1 | 8)
    }
    fn to_number(&mut self, _: u8, _: &Budget) -> Result<f64, Self::Error> {
        self.trace.push("number");
        if let Some(c) = &self.cancel {
            c.cancel();
        }
        if self.fail {
            Err("number throws")
        } else {
            Ok(self.number)
        }
    }
    fn to_string(&mut self, _: u8, _: &Budget) -> Result<u8, Self::Error> {
        self.trace.push("string");
        if self.fail {
            Err("string throws")
        } else {
            Ok(if self.malformed { 7 } else { 4 })
        }
    }
    fn to_bigint(&mut self, _: u8, _: &Budget) -> Result<u8, Self::Error> {
        self.trace.push("bigint");
        if self.fail {
            Err("bigint throws")
        } else {
            Ok(if self.malformed { 7 } else { 5 })
        }
    }
}
fn with(source: &str, f: impl FnOnce(Schema<'_, '_>, TypeId)) {
    let i = index::build(&[source]).unwrap();
    let m = members::build(&i).unwrap();
    let t = types::build(&i, &m).unwrap();
    let a = metadata::collect(&i).unwrap();
    let member = m.members(i.find("V").unwrap()).unwrap().first().unwrap();
    let ty = t
        .at(
            member.location.source,
            member.types[0]
                .or_else(|| member.signature.as_ref().and_then(|v| v.result))
                .unwrap(),
        )
        .unwrap();
    f(
        Schema {
            index: &i,
            members: &m,
            types: &t,
            metadata: &a,
        },
        ty,
    );
}
#[test]
fn numeric_targets_and_annotation_modes_use_exact_values_and_one_coercion() {
    for (name, x, expected) in [
        ("byte", 255.0, n::Integer::Signed(-1)),
        ("octet", -1.0, n::Integer::Unsigned(255)),
        ("short", 65535.0, n::Integer::Signed(-1)),
        ("unsigned short", -1.0, n::Integer::Unsigned(65535)),
        ("long", 4294967295.0, n::Integer::Signed(-1)),
        ("unsigned long", -1.0, n::Integer::Unsigned(4294967295)),
        ("long long", -1.0, n::Integer::Signed(-1)),
        ("unsigned long long", -1.0, n::Integer::Unsigned(u64::MAX)),
        ("[Clamp] octet", 2.5, n::Integer::Unsigned(2)),
        ("[EnforceRange] byte", 127.9, n::Integer::Signed(127)),
    ] {
        with(&format!("dictionary V {{ {name} value; }};"), |s, ty| {
            let mut h = Fake {
                number: x,
                ..Fake::default()
            };
            let v = convert(s, ty, 7, &mut h).unwrap();
            assert!(matches!(v.kind(), Kind::Integer(_, n) if *n == expected));
            assert_eq!(h.trace, ["number"]);
            let Representation::Number(out) = v.to_js() else {
                panic!("Number")
            };
            let expected = match expected {
                n::Integer::Signed(v) => v as f64,
                n::Integer::Unsigned(v) => v as f64,
            };
            assert_eq!(out.to_bits(), expected.to_bits());
        });
    }
}
#[test]
fn aliases_keep_declared_type_and_primitive_numbers_do_not_call_the_host() {
    with(
        "typedef [Clamp] octet N; dictionary V { N value; };",
        |s, ty| {
            let mut h = Fake {
                number: 3.5,
                fail: true,
                ..Fake::default()
            };
            let v = convert(s, ty, 3, &mut h).unwrap();
            assert_eq!(v.declared(), ty);
            assert_ne!(v.selected(), ty);
            assert!(matches!(
                v.kind(),
                Kind::Integer(_, n::Integer::Unsigned(4))
            ));
            assert!(h.trace.is_empty());
        },
    );
}
#[test]
fn floating_targets_keep_nan_negative_zero_and_range_errors() {
    for name in [
        "float",
        "double",
        "unrestricted float",
        "unrestricted double",
    ] {
        with(&format!("dictionary V {{ {name} value; }};"), |s, ty| {
            let mut h = Fake {
                number: -0.0,
                ..Fake::default()
            };
            let v = convert(s, ty, 7, &mut h).unwrap();
            assert!(
                matches!(v.to_js(), Representation::Number(x) if x.to_bits() == (-0.0_f64).to_bits())
            );
            h.number = f64::from_bits(0xfff0_0000_0000_0001);
            let result = convert(s, ty, 3, &mut h);
            if name.starts_with("unrestricted") {
                assert!(
                    matches!(result.unwrap().to_js(), Representation::Number(x) if x.to_bits() == 0x7ff8_0000_0000_0000)
                );
            } else {
                assert_eq!(result.unwrap_err().kind, ErrorKind::TypeError);
            }
        });
    }
    with("dictionary V { float value; };", |s, ty| {
        let mut h = Fake {
            number: f64::MAX,
            ..Fake::default()
        };
        assert_eq!(
            convert(s, ty, 3, &mut h).unwrap_err().kind,
            ErrorKind::TypeError
        );
    });
}
#[test]
fn member_associations_do_not_leak_into_a_shared_alias() {
    with(
        "typedef octet N; dictionary V { [Clamp] N value; N other; };",
        |s, ty| {
            assert!(s.types.conversion_attributes(ty).unwrap().clamp);
            let other = s
                .members
                .members(s.index.find("V").unwrap())
                .unwrap()
                .get(1)
                .unwrap();
            let other = s
                .types
                .at(other.location.source, other.types[0].unwrap())
                .unwrap();
            assert!(!s.types.conversion_attributes(other).unwrap().clamp);
            let mut h = Fake {
                number: 300.0,
                ..Fake::default()
            };
            assert!(matches!(
                convert(s, ty, 3, &mut h).unwrap().kind(),
                Kind::Integer(_, n::Integer::Unsigned(255))
            ));
            assert!(matches!(
                convert(s, other, 3, &mut h).unwrap().kind(),
                Kind::Integer(_, n::Integer::Unsigned(44))
            ));
        },
    );
    with("dictionary V { [EnforceRange] byte value; };", |s, ty| {
        let mut h = Fake {
            number: 128.0,
            ..Fake::default()
        };
        assert_eq!(
            convert(s, ty, 3, &mut h).unwrap_err().kind,
            ErrorKind::TypeError
        );
    });
}
#[test]
fn deep_types_and_multiple_sources_keep_locations_without_a_query_stack() {
    let task = std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(|| {
            let source = format!(
                "typedef long T; typedef {}long{} Deep;",
                "sequence<".repeat(2000),
                ">".repeat(2000)
            );
            let i = index::build(&[&source, "dictionary V { T value; Deep deep; };"]).unwrap();
            let m = members::build(&i).unwrap();
            let t = types::build(&i, &m).unwrap();
            let a = metadata::collect(&i).unwrap();
            let field = m.members(i.find("V").unwrap()).unwrap().first().unwrap();
            let ty = t.at(1, field.types[0].unwrap()).unwrap();
            let s = Schema {
                index: &i,
                members: &m,
                types: &t,
                metadata: &a,
            };
            let mut h = Fake {
                number: 17.0,
                ..Fake::default()
            };
            assert!(matches!(
                convert(s, ty, 7, &mut h).unwrap().kind(),
                Kind::Integer(_, n::Integer::Signed(17))
            ));
            h.fail = true;
            let e = convert(s, ty, 7, &mut h).unwrap_err();
            assert_eq!(e.kind, ErrorKind::Host("number throws"));
            assert_eq!(e.location.unwrap().source, 1);
            let field = s
                .members
                .members(s.index.find("V").unwrap())
                .unwrap()
                .get(1)
                .unwrap();
            let deep = s.types.at(1, field.types[0].unwrap()).unwrap();
            h.trace.clear();
            assert_eq!(
                convert(s, deep, 7, &mut h).unwrap_err().kind,
                ErrorKind::Unsupported(Feature::Other)
            );
            assert!(h.trace.is_empty());
        })
        .unwrap();
    task.join().unwrap();
}
#[test]
fn string_targets_preserve_utf16_and_report_the_first_invalid_byte() {
    for (name, expected) in [
        ("DOMString", vec![0xd800, 0, 0x100]),
        ("USVString", vec![0xfffd, 0, 0x100]),
    ] {
        with(&format!("dictionary V {{ {name} value; }};"), |s, ty| {
            let mut h = Fake {
                text: DomString::from_code_units(&[0xd800, 0, 0x100]),
                ..Fake::default()
            };
            let v = convert(s, ty, 7, &mut h).unwrap();
            assert_eq!(h.trace, ["string"]);
            let Representation::String(out) = v.to_js() else {
                panic!("Text")
            };
            assert_eq!(out.code_units().collect::<Vec<_>>(), expected);
        });
    }
    with("dictionary V { ByteString value; };", |s, ty| {
        let mut h = Fake {
            text: DomString::from_code_units(&[1, 0x100, 0x101]),
            ..Fake::default()
        };
        assert_eq!(
            convert(s, ty, 4, &mut h).unwrap_err().kind,
            ErrorKind::StringUnit(1)
        );
        assert!(h.trace.is_empty());
    });
}
#[test]
fn null_empty_and_nullable_are_separate_and_do_not_coerce() {
    for (name, null, undef) in [
        ("[LegacyNullToEmptyString] DOMString", false, false),
        ("DOMString?", true, true),
    ] {
        with(&format!("dictionary V {{ {name} value; }};"), |s, ty| {
            let mut h = Fake::default();
            let v = convert(s, ty, 1, &mut h).unwrap();
            assert_eq!(matches!(v.to_js(), Representation::Null), null);
            assert!(h.trace.is_empty());
            let v = convert(s, ty, 0, &mut h).unwrap();
            assert_eq!(matches!(v.to_js(), Representation::Null), undef);
            assert_eq!(h.trace, if undef { vec![] } else { vec!["string"] });
        });
    }
}
#[test]
fn enums_match_exact_utf16_and_keep_coercion_errors() {
    with(
        "enum E { \"x\", \"😀\" }; dictionary V { E value; };",
        |s, ty| {
            let mut h = Fake {
                text: DomString::from("😀"),
                ..Fake::default()
            };
            let v = convert(s, ty, 7, &mut h).unwrap();
            assert!(matches!(v.kind(), Kind::Enumeration { .. }));
            assert_eq!(h.trace, ["string"]);
            h.text = DomString::from_code_units(&[0xd800]);
            assert_eq!(
                convert(s, ty, 4, &mut h).unwrap_err().kind,
                ErrorKind::TypeError
            );
            h.fail = true;
            assert_eq!(
                convert(s, ty, 7, &mut h).unwrap_err().kind,
                ErrorKind::Host("string throws")
            );
        },
    );
}
#[test]
fn opaque_references_keep_identity_and_interfaces_require_the_brand() {
    for (name, input) in [("bigint", 5), ("symbol", 6), ("object", 7), ("I", 7)] {
        with(
            &format!("interface I {{}}; dictionary V {{ {name} value; }};"),
            |s, ty| {
                let mut h = Fake::default();
                assert_eq!(
                    convert(s, ty, input, &mut h).unwrap().to_js(),
                    Representation::Reference(input)
                );
                assert!(h.trace.is_empty());
                if name != "bigint" {
                    assert_eq!(
                        convert(s, ty, 2, &mut h).unwrap_err().kind,
                        ErrorKind::TypeError
                    );
                }
                if name == "I" {
                    assert_eq!(
                        convert(s, ty, 8, &mut h).unwrap_err().kind,
                        ErrorKind::TypeError
                    );
                }
            },
        );
    }
    with("dictionary V { bigint value; };", |s, ty| {
        let mut h = Fake::default();
        assert_eq!(
            convert(s, ty, 7, &mut h).unwrap().to_js(),
            Representation::Reference(5)
        );
        assert_eq!(h.trace, ["bigint"]);
        h.fail = true;
        assert_eq!(
            convert(s, ty, 7, &mut h).unwrap_err().kind,
            ErrorKind::Host("bigint throws")
        );
    });
}
#[test]
fn any_preserves_the_specific_type_and_undefined_ignores_objects() {
    with("dictionary V { any value; };", |s, ty| {
        let mut h = Fake {
            number: f64::from_bits(0xfff0_0000_0000_0001),
            text: DomString::from_code_units(&[0xdfff]),
            ..Fake::default()
        };
        for input in 0..8 {
            let v = convert(s, ty, input, &mut h).unwrap();
            match input {
                0 => assert_eq!(v.to_js(), Representation::Undefined),
                1 => assert_eq!(v.to_js(), Representation::Null),
                2 => assert_eq!(v.to_js(), Representation::Boolean(true)),
                3 => assert!(
                    matches!(v.to_js(), Representation::Number(x) if x.to_bits()==0x7ff8_0000_0000_0000)
                ),
                4 => assert!(
                    matches!(v.to_js(), Representation::String(x) if x.code_units().eq([0xdfff]))
                ),
                _ => assert_eq!(v.to_js(), Representation::Reference(input)),
            }
        }
        assert!(h.trace.is_empty());
    });
    with("interface V { undefined value(); };", |s, ty| {
        let mut h = Fake {
            fail: true,
            ..Fake::default()
        };
        assert_eq!(
            convert(s, ty, 7, &mut h).unwrap().to_js(),
            Representation::Undefined
        );
        assert!(h.trace.is_empty());
    });
    with("dictionary V { boolean value; };", |s, ty| {
        let mut h = Fake::default();
        assert_eq!(
            convert(s, ty, 8, &mut h).unwrap().to_js(),
            Representation::Boolean(false)
        );
    });
}
#[test]
fn capabilities_fail_before_coercion_and_unknown_annotations_keep_their_source() {
    for name in ["sequence<long>", "(long or DOMString)", "D"] {
        with(
            &format!("dictionary D {{}}; dictionary V {{ {name} value; }};"),
            |s, ty| {
                let mut h = Fake::default();
                assert!(matches!(
                    convert(s, ty, 7, &mut h).unwrap_err().kind,
                    ErrorKind::Unsupported(_)
                ));
                assert!(h.trace.is_empty());
            },
        );
    }
    with(
        "typedef [Future] DOMString T; dictionary V { T? value; };",
        |s, ty| {
            let mut h = Fake::default();
            let e = convert(s, ty, 1, &mut h).unwrap_err();
            assert_eq!(e.kind, ErrorKind::Unsupported(Feature::UnknownAttribute));
            let at = e.location.unwrap();
            assert_eq!(
                s.index.document(at.source).unwrap().source().get(at.span),
                Some("Future")
            );
        },
    );
}
#[test]
fn limits_shared_work_cancellation_and_malformed_host_results_are_closed() {
    with("dictionary V { DOMString value; };", |s, ty| {
        let mut h = Fake {
            text: DomString::from("ab"),
            ..Fake::default()
        };
        assert_eq!(
            convert_within(
                s,
                ty,
                4,
                &mut h,
                Limits {
                    string_units: 1,
                    ..Limits::default()
                },
                &Budget::new(100)
            )
            .unwrap_err()
            .kind,
            ErrorKind::Limit(Limit::StringUnits)
        );
        assert_eq!(
            convert_within(
                s,
                ty,
                4,
                &mut h,
                Limits {
                    visits: 0,
                    ..Limits::default()
                },
                &Budget::new(100)
            )
            .unwrap_err()
            .kind,
            ErrorKind::Limit(Limit::Visits)
        );
        let b = Budget::new(100);
        convert_within(s, ty, 7, &mut h, Limits::default(), &b).unwrap();
        let used = 100 - b.remaining();
        convert_within(s, ty, 7, &mut h, Limits::default(), &Budget::new(used)).unwrap();
        assert!(matches!(
            convert_within(s, ty, 7, &mut h, Limits::default(), &Budget::new(used - 1))
                .unwrap_err()
                .kind,
            ErrorKind::Exhausted(_)
        ));
        h.malformed = true;
        assert_eq!(
            convert(s, ty, 7, &mut h).unwrap_err().kind,
            ErrorKind::Schema
        );
    });
    with("dictionary V { long value; };", |s, ty| {
        let c = Cancel::new();
        let b = Budget::with_cancel(100, c.clone());
        let mut h = Fake {
            cancel: Some(c),
            ..Fake::default()
        };
        assert!(matches!(
            convert_within(s, ty, 7, &mut h, Limits::default(), &b)
                .unwrap_err()
                .kind,
            ErrorKind::Exhausted(Exhausted::Cancelled)
        ));
    });
}
