use super::*;
use crate::{conversion::literals, defaults as d, index, members, types};
use mb_base::{Cancel, Exhausted};
fn with(source: &str, f: impl FnOnce(&Index<'_>, &Members<'_>, &Types, Input)) {
    let i = index::build(&[source]).unwrap();
    let m = members::build(&i).unwrap();
    let t = types::build(&i, &m).unwrap();
    let member = m.members(i.find("V").unwrap()).unwrap().first().unwrap();
    f(&i, &m, &t, Input::member(&t, member).unwrap());
}
#[test]
fn all_float_targets_keep_declared_alias_and_selected_primitive() {
    for (name, target, bits) in [
        (
            "float",
            floating::Target::Float,
            floating::Bits::Single(1.5_f32.to_bits()),
        ),
        (
            "unrestricted float",
            floating::Target::UnrestrictedFloat,
            floating::Bits::Single(1.5_f32.to_bits()),
        ),
        (
            "double",
            floating::Target::Double,
            floating::Bits::Double(1.5_f64.to_bits()),
        ),
        (
            "unrestricted double",
            floating::Target::UnrestrictedDouble,
            floating::Bits::Double(1.5_f64.to_bits()),
        ),
    ] {
        with(
            &format!("typedef {name} N; dictionary V {{ N value=1.5; }};"),
            |i, m, t, input| {
                let v = materialize(i, m, t, input).unwrap();
                assert_eq!(v.declared(), input.ty);
                assert_ne!(v.declared(), v.selected());
                assert!(matches!(
                    t.get(v.selected()).unwrap().kind,
                    Kind::Atom(Atom::Primitive(_))
                ));
                assert!(
                    matches!(v,Value::Float{value,..} if value.target==target && value.bits==bits)
                );
            },
        );
    }
}
#[test]
fn exact_halfway_neighbor_is_not_rounded_through_double() {
    let raw = format!("1.{:025}", 5_u128.pow(24) * 10 + 1);
    with(
        &format!("dictionary V {{ float value={raw}; }};"),
        |i, m, t, input| {
            let Value::Float { value, .. } = materialize(i, m, t, input).unwrap() else {
                panic!("Floatwert")
            };
            assert_eq!(
                value.bits,
                floating::Bits::Single((1.0_f32 + f32::EPSILON).to_bits())
            );
        },
    );
}
#[test]
fn bigint_defaults_remain_exact_beyond_fixed_integer_widths() {
    let raw = format!("-0x1{}", "0".repeat(1200));
    with(
        &format!("typedef bigint N; dictionary V {{ N value={raw}; }};"),
        |i, m, t, input| {
            let v = materialize(i, m, t, input).unwrap();
            assert_eq!(v.declared(), input.ty);
            assert_ne!(v.selected(), v.declared());
            let Value::BigInt { value, .. } = v else {
                panic!("bigint-Wert")
            };
            assert!(value.is_negative());
            assert_eq!(value.limbs().len(), 151);
            assert_eq!(value.limbs().last(), Some(&1));
            assert!(value.limbs().iter().take(150).all(|n| *n == 0));
        },
    );
}
#[test]
fn special_values_and_nullable_numbers_keep_their_specific_representation() {
    for (ty, raw, bits) in [
        (
            "unrestricted float",
            "NaN",
            floating::Bits::Single(0x7fc0_0000),
        ),
        (
            "unrestricted double",
            "-Infinity",
            floating::Bits::Double(f64::NEG_INFINITY.to_bits()),
        ),
        (
            "float",
            "-0.0",
            floating::Bits::Single((-0.0_f32).to_bits()),
        ),
    ] {
        with(
            &format!("dictionary V {{ {ty} value={raw}; }};"),
            |i, m, t, input| {
                assert!(
                    matches!(materialize(i,m,t,input).unwrap(),Value::Float{value,..}if value.bits==bits)
                )
            },
        );
    }
    for ty in ["float?", "bigint?", "(float or DOMString)?"] {
        with(
            &format!("dictionary V {{ {ty} value=null; }};"),
            |i, m, t, input| {
                assert!(matches!(
                    materialize(i, m, t, input).unwrap(),
                    Value::Scalar(d::Value {
                        kind: d::Kind::Null,
                        ..
                    })
                ))
            },
        );
    }
}
#[test]
fn unions_follow_literal_kind_in_both_source_orders() {
    for ty in ["(float or DOMString)", "(DOMString or float)"] {
        with(
            &format!("dictionary V {{ {ty} value=1.5; }};"),
            |i, m, t, input| {
                assert!(matches!(
                    materialize(i, m, t, input).unwrap(),
                    Value::Float { .. }
                ))
            },
        );
        with(
            &format!("dictionary V {{ {ty} value=\"x\"; }};"),
            |i, m, t, input| {
                assert!(matches!(
                    materialize(i, m, t, input).unwrap(),
                    Value::Scalar(d::Value {
                        kind: d::Kind::String(_, _),
                        ..
                    })
                ))
            },
        );
    }
    with(
        "dictionary V { (bigint or DOMString) value=18446744073709551616; };",
        |i, m, t, input| {
            let Value::BigInt { value, .. } = materialize(i, m, t, input).unwrap() else {
                panic!("bigint")
            };
            assert_eq!(value.limbs(), &[0, 0, 1]);
        },
    );
}
#[test]
fn constants_arguments_and_errors_keep_their_actual_source() {
    let i=index::build(&["typedef unrestricted double N;","interface I { const N value=NaN; undefined run(optional bigint x=18446744073709551616); }; dictionary V { float value=1.0; };"]).unwrap();
    let m = members::build(&i).unwrap();
    let t = types::build(&i, &m).unwrap();
    let all = m.members(i.find("I").unwrap()).unwrap();
    let input = Input::member(&t, all.first().unwrap()).unwrap();
    assert_eq!(input.source, 1);
    assert!(matches!(
        materialize(&i, &m, &t, input).unwrap(),
        Value::Float { .. }
    ));
    let op = all.iter().find(|x| x.signature.is_some()).unwrap();
    let arg = m
        .arguments(op.signature.as_ref().unwrap())
        .unwrap()
        .first()
        .unwrap();
    let input_arg = Input::argument(&t, arg).unwrap();
    assert_eq!(input_arg.source, 1);
    assert!(matches!(
        materialize(&i, &m, &t, input_arg).unwrap(),
        Value::BigInt { .. }
    ));
    let other = Input::member(
        &t,
        m.members(i.find("V").unwrap()).unwrap().first().unwrap(),
    )
    .unwrap();
    let error = materialize(
        &i,
        &m,
        &t,
        Input {
            ty: other.ty,
            ..input
        },
    )
    .unwrap_err();
    assert_eq!(error.kind, ErrorKind::Literal(literals::Error::Range));
    assert_eq!(error.location.source, 1);
    assert!(
        i.document(1)
            .unwrap()
            .source()
            .get(error.location.span)
            .unwrap()
            .starts_with("NaN")
    );
}
#[test]
fn scalar_compatibility_and_explicit_remaining_capabilities() {
    for (ty, raw) in [
        ("boolean", "true"),
        ("long", "7"),
        ("DOMString", "\"x\""),
        ("sequence<long>", "[]"),
    ] {
        with(
            &format!("dictionary V {{ {ty} value={raw}; }};"),
            |i, m, t, input| {
                assert_eq!(
                    materialize(i, m, t, input).unwrap(),
                    Value::Scalar(d::materialize(i, m, t, input).unwrap())
                )
            },
        );
    }
    for (source, reason) in [
        ("dictionary V { any value=undefined; };", Unsupported::Any),
        (
            "dictionary V { float value=1; };",
            Unsupported::FloatInteger,
        ),
    ] {
        with(source, |i, m, t, input| {
            assert_eq!(
                materialize(i, m, t, input).unwrap_err().kind,
                ErrorKind::Unsupported(reason)
            )
        });
    }
    for (ty, raw, reason) in [
        ("float", "1.5", Unsupported::Float),
        ("bigint", "1", Unsupported::BigInt),
    ] {
        with(
            &format!("dictionary V {{ {ty} value={raw}; }};"),
            |i, m, t, input| {
                assert_eq!(
                    d::materialize(i, m, t, input).unwrap_err().kind,
                    ErrorKind::Unsupported(reason)
                );
                materialize(i, m, t, input).unwrap();
            },
        );
    }
}
#[test]
fn bounds_and_schema_errors_do_not_return_partial_values() {
    with(
        "dictionary V { bigint value=18446744073709551616; };",
        |i, m, t, input| {
            let limits = Limits {
                integer_words: 1,
                ..Limits::default()
            };
            assert_eq!(
                materialize_within(i, m, t, input, limits, &Budget::unlimited())
                    .unwrap_err()
                    .kind,
                ErrorKind::Literal(literals::Error::Limit)
            );
            for scalar in [
                d::Limits {
                    literal_bytes: 0,
                    ..d::Limits::default()
                },
                d::Limits {
                    visits: 0,
                    ..d::Limits::default()
                },
                d::Limits {
                    pending: 0,
                    ..d::Limits::default()
                },
            ] {
                assert!(matches!(
                    materialize_within(
                        i,
                        m,
                        t,
                        input,
                        Limits {
                            scalar,
                            ..Limits::default()
                        },
                        &Budget::unlimited()
                    )
                    .unwrap_err()
                    .kind,
                    ErrorKind::Limit(_)
                ));
            }
            assert_eq!(
                materialize(
                    i,
                    m,
                    t,
                    Input {
                        source: usize::MAX,
                        ..input
                    }
                )
                .unwrap_err()
                .kind,
                ErrorKind::Schema
            );
        },
    );
}
#[test]
fn exact_total_work_and_cancellation_cover_both_model_passes() {
    for source in [
        "dictionary V { float value=1.5; };",
        "dictionary V { bigint value=18446744073709551616; };",
    ] {
        with(source, |i, m, t, input| {
            let b = Budget::new(10000);
            materialize_within(i, m, t, input, Limits::default(), &b).unwrap();
            let used = 10000 - b.remaining();
            materialize_within(i, m, t, input, Limits::default(), &Budget::new(used)).unwrap();
            assert_eq!(
                materialize_within(i, m, t, input, Limits::default(), &Budget::new(used - 1))
                    .unwrap_err()
                    .kind,
                ErrorKind::Exhausted(Exhausted::Steps)
            );
            let cancel = Cancel::new();
            cancel.cancel();
            assert_eq!(
                materialize_within(
                    i,
                    m,
                    t,
                    input,
                    Limits::default(),
                    &Budget::with_cancel(10000, cancel)
                )
                .unwrap_err()
                .kind,
                ErrorKind::Exhausted(Exhausted::Cancelled)
            );
        });
    }
}
