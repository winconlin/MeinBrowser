use super::*;
use crate::{index, members, types};
fn with(source: &str, f: impl FnOnce(&Index<'_>, &Members<'_>, &Types, Input)) {
    let i = index::build(&[source]).unwrap();
    let m = members::build(&i).unwrap();
    let t = types::build(&i, &m).unwrap();
    let member = m.members(i.find("V").unwrap()).unwrap().first().unwrap();
    f(&i, &m, &t, Input::member(&t, member).unwrap());
}
fn value(source: &str, f: impl FnOnce(Value<'_>)) {
    with(source, |i, m, t, input| {
        f(materialize(i, m, t, input).unwrap())
    });
}
#[test]
fn all_integer_targets_preserve_the_declared_width_and_exact_value() {
    for (name, target, expected) in [
        ("byte", IntegerType::Byte, Integer::Signed(-1)),
        ("octet", IntegerType::Octet, Integer::Unsigned(1)),
        ("short", IntegerType::Short, Integer::Signed(-1)),
        (
            "unsigned short",
            IntegerType::UnsignedShort,
            Integer::Unsigned(1),
        ),
        ("long", IntegerType::Long, Integer::Signed(-1)),
        (
            "unsigned long",
            IntegerType::UnsignedLong,
            Integer::Unsigned(1),
        ),
        ("long long", IntegerType::LongLong, Integer::Signed(-1)),
        (
            "unsigned long long",
            IntegerType::UnsignedLongLong,
            Integer::Unsigned(1),
        ),
    ] {
        let literal = if matches!(expected, Integer::Signed(_)) {
            "-1"
        } else {
            "1"
        };
        value(
            &format!("dictionary V {{ {name} field={literal}; }};"),
            |v| assert_eq!(v.kind, Kind::Integer(target, expected)),
        );
    }
    value(
        "typedef [Clamp] unsigned long long Counter; dictionary V { Counter field=18446744073709551615; };",
        |v| {
            assert_ne!(v.declared, v.selected);
            assert_eq!(
                v.kind,
                Kind::Integer(IntegerType::UnsignedLongLong, Integer::Unsigned(u64::MAX))
            );
        },
    );
}
#[test]
fn nullable_values_do_not_need_non_null_platform_converters() {
    for source in [
        "dictionary V { boolean? field=null; };",
        "interface H {}; dictionary V { H? field=null; };",
        "dictionary V { (long or DOMString)? field=null; };",
    ] {
        value(source, |v| assert_eq!(v.kind, Kind::Null));
    }
    for (raw, expected) in [("true", true), ("false", false)] {
        value(&format!("dictionary V {{ boolean field={raw}; }};"), |v| {
            assert_eq!(v.kind, Kind::Boolean(expected))
        });
    }
}
#[test]
fn union_selection_follows_literal_kind_in_both_source_orders() {
    for ty in ["(long or DOMString)", "(DOMString or long)"] {
        value(&format!("dictionary V {{ {ty} field=7; }};"), |v| {
            assert_eq!(v.kind, Kind::Integer(IntegerType::Long, Integer::Signed(7)))
        });
        value(&format!("dictionary V {{ {ty} field=\"7\"; }};"), |v| {
            let Kind::String(StringType::DOMString, s) = v.kind else {
                panic!("Stringglied")
            };
            assert_eq!(s.code_units().collect::<Vec<_>>(), vec![55]);
        });
    }
}
#[test]
fn builtin_string_defaults_reuse_the_literal_rules() {
    for (name, target) in [
        ("DOMString", StringType::DOMString),
        ("USVString", StringType::USVString),
        ("ByteString", StringType::ByteString),
    ] {
        value(&format!(r#"dictionary V {{ {name} field="\n"; }};"#), |v| {
            let Kind::String(actual, s) = v.kind else {
                panic!("Stringwert")
            };
            assert_eq!(actual, target);
            assert_eq!(s.code_units().collect::<Vec<_>>(), vec![92, 110]);
        });
    }
}
#[test]
fn enum_values_are_checked_and_borrow_the_declared_value() {
    value(
        r#"enum E {"é","\n"}; dictionary V { E field="\n"; };"#,
        |v| {
            let Kind::Enumeration { value, .. } = v.kind else {
                panic!("Enumwert")
            };
            assert_eq!(value, r"\n");
        },
    );
    with(
        "enum A {\"a\"}; enum B {\"b\"}; dictionary V { A field=\"a\"; }; dictionary W { B field=\"b\"; };",
        |i, m, t, mut input| {
            let other = m.members(i.find("W").unwrap()).unwrap().first().unwrap();
            input.ty = t
                .at(other.location.source, other.types[0].unwrap())
                .unwrap();
            assert_eq!(
                materialize(i, m, t, input).unwrap_err().kind,
                ErrorKind::Incompatible
            );
        },
    );
}
#[test]
fn empty_sequence_keeps_its_parameter_without_converting_elements() {
    with(
        "interface H {}; dictionary V { sequence<H> field=[ /* leer */ ]; };",
        |i, m, t, input| {
            let v = materialize(i, m, t, input).unwrap();
            let Kind::EmptySequence { element } = v.kind else {
                panic!("Sequenz")
            };
            assert_eq!(
                t.get(element).unwrap().kind,
                TypeKind::Named(i.find("H").unwrap())
            );
        },
    );
}
#[test]
fn constants_and_arguments_keep_their_own_source() {
    let i=index::build(&["typedef unsigned long long N;","interface I { const N maximum=18446744073709551615; undefined run(optional DOMString text=\"x\"); };"]).unwrap();
    let m = members::build(&i).unwrap();
    let t = types::build(&i, &m).unwrap();
    let all = m.members(i.find("I").unwrap()).unwrap();
    let input = Input::member(&t, all.first().unwrap()).unwrap();
    assert_eq!(input.source, 1);
    assert_eq!(
        materialize(&i, &m, &t, input).unwrap().kind,
        Kind::Integer(IntegerType::UnsignedLongLong, Integer::Unsigned(u64::MAX))
    );
    let operation = all.iter().find(|x| x.signature.is_some()).unwrap();
    let arg = m
        .arguments(operation.signature.as_ref().unwrap())
        .unwrap()
        .first()
        .unwrap();
    let input = Input::argument(&t, arg).unwrap();
    assert_eq!(input.source, 1);
    assert!(matches!(
        materialize(&i, &m, &t, input).unwrap().kind,
        Kind::String(_, _)
    ));
}
#[test]
fn missing_defaults_do_not_become_undefined_or_null() {
    let i=index::build(&["dictionary V { long field; }; interface I { undefined run(long x, optional DOMString y); };"]).unwrap();
    let m = members::build(&i).unwrap();
    let t = types::build(&i, &m).unwrap();
    assert!(
        Input::member(
            &t,
            m.members(i.find("V").unwrap()).unwrap().first().unwrap()
        )
        .is_none()
    );
    let op = m.members(i.find("I").unwrap()).unwrap().first().unwrap();
    for arg in m.arguments(op.signature.as_ref().unwrap()).unwrap() {
        assert!(Input::argument(&t, arg).is_none());
    }
}
#[test]
fn trivia_is_not_passed_to_the_whole_token_decoders() {
    value(
        "dictionary V { long field= /* vorher */ 7 /* nachher */ ; };",
        |v| assert_eq!(v.kind, Kind::Integer(IntegerType::Long, Integer::Signed(7))),
    );
}
#[test]
fn unsupported_families_have_explicit_capability_errors() {
    for (source, reason) in [
        ("dictionary V { double field=1.5; };", Unsupported::Float),
        (
            "dictionary V { bigint field=184467440737095516160; };",
            Unsupported::BigInt,
        ),
        ("dictionary V { any field=undefined; };", Unsupported::Any),
    ] {
        with(source, |i, m, t, input| {
            assert_eq!(
                materialize(i, m, t, input).unwrap_err().kind,
                ErrorKind::Unsupported(reason)
            )
        });
    }
    with(
        "dictionary D {}; dictionary V { D field={}; };",
        |i, m, t, input| {
            assert_eq!(
                materialize(i, m, t, input).unwrap_err().kind,
                ErrorKind::Unsupported(Unsupported::Dictionary(i.find("D").unwrap()))
            )
        },
    );
}
#[test]
fn limits_and_source_errors_never_panic_or_return_partial_values() {
    with("dictionary V { long field=1234; };", |i, m, t, input| {
        for (limits, expected) in [
            (
                Limits {
                    literal_bytes: 3,
                    ..Limits::default()
                },
                Limit::LiteralBytes,
            ),
            (
                Limits {
                    visits: 0,
                    ..Limits::default()
                },
                Limit::Visits,
            ),
            (
                Limits {
                    pending: 0,
                    ..Limits::default()
                },
                Limit::Pending,
            ),
        ] {
            let e = materialize_within(i, m, t, input, limits, &Budget::unlimited()).unwrap_err();
            assert_eq!(e.kind, ErrorKind::Limit(expected));
            assert_eq!(e.location.source, 0);
            assert!(
                i.document(0)
                    .unwrap()
                    .source()
                    .get(e.location.span)
                    .unwrap()
                    .starts_with("1234")
            );
        }
        let bad = Input {
            node: i.document(0).unwrap().root(),
            ..input
        };
        assert_eq!(
            materialize(i, m, t, bad).unwrap_err().kind,
            ErrorKind::Schema
        );
        let bad = Input { source: 2, ..input };
        assert_eq!(
            materialize(i, m, t, bad).unwrap_err().kind,
            ErrorKind::Schema
        );
    });
}
#[test]
fn exact_work_and_cancellation_remain_visible() {
    with("dictionary V { long field=7; };", |i, m, t, input| {
        let budget = Budget::new(10000);
        materialize_within(i, m, t, input, Limits::default(), &budget).unwrap();
        let used = 10000 - budget.remaining();
        materialize_within(i, m, t, input, Limits::default(), &Budget::new(used)).unwrap();
        assert_eq!(
            materialize_within(i, m, t, input, Limits::default(), &Budget::new(used - 1))
                .unwrap_err()
                .kind,
            ErrorKind::Exhausted(Exhausted::Steps)
        );
        let cancel = mb_base::Cancel::new();
        cancel.cancel();
        assert_eq!(
            materialize_within(
                i,
                m,
                t,
                input,
                Limits::default(),
                &Budget::with_cancel(100, cancel)
            )
            .unwrap_err()
            .kind,
            ErrorKind::Exhausted(Exhausted::Cancelled)
        );
    });
}
