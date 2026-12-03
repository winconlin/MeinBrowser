use super::super::{self as d, numeric};
use super::*;
use crate::{index, members, types};
fn with(source: &str, f: impl FnOnce(&Index<'_>, &Members<'_>, &Types, Input)) {
    let i = index::build(&[source]).unwrap();
    let m = members::build(&i).unwrap();
    let t = types::build(&i, &m).unwrap();
    let member = m.members(i.find("V").unwrap()).unwrap().first().unwrap();
    f(&i, &m, &t, Input::member(&t, member).unwrap());
}
fn names<'a>(tree: &'a Tree<'_>, id: Id) -> Vec<&'a str> {
    tree.fields(id).unwrap().iter().map(|f| f.name).collect()
}
#[test]
fn numeric_fields_preserve_inheritance_order_and_declared_types() {
    with(
        "typedef float F; dictionary B { bigint z=18446744073709551616; }; dictionary D : B { F a=1.5; double absent; }; dictionary V { D value={}; };",
        |i, m, t, input| {
            let tree = materialize_numeric(i, m, t, input).unwrap();
            assert_eq!(names(&tree, tree.root()), vec!["z", "a"]);
            let fields = tree.fields(tree.root()).unwrap();
            assert_eq!(tree.len(), 3);
            let Kind::BigInt { selected, value } = &tree.node(fields[0].value).unwrap().kind else {
                panic!("bigint")
            };
            assert_eq!(value.limbs(), &[0, 0, 1]);
            assert!(matches!(
                t.get(*selected).unwrap().kind,
                types::Kind::Atom(types::Atom::Primitive(types::Primitive::BigInt))
            ));
            let node = tree.node(fields[1].value).unwrap();
            let Kind::Float { selected, value } = &node.kind else {
                panic!("Float")
            };
            assert_ne!(node.declared, *selected);
            assert_eq!(value.bits, floating::Bits::Single(1.5_f32.to_bits()));
        },
    );
}
#[test]
fn nested_values_are_separate_and_nullable_sequence_values_stay_scalar() {
    with(
        "dictionary L { bigint n=18446744073709551616; unrestricted float nan=NaN; }; dictionary D { L a={}; L b={}; float? nullable=null; sequence<L> empty=[]; }; dictionary V { D value={}; };",
        |i, m, t, input| {
            let tree = materialize_numeric(i, m, t, input).unwrap();
            assert_eq!(
                names(&tree, tree.root()),
                vec!["a", "b", "empty", "nullable"]
            );
            let fields = tree.fields(tree.root()).unwrap();
            assert_ne!(fields[0].value, fields[1].value);
            for field in &fields[..2] {
                let children = tree.fields(field.value).unwrap();
                assert_eq!(names(&tree, field.value), vec!["n", "nan"]);
                assert!(matches!(
                    tree.node(children[0].value).unwrap().kind,
                    Kind::BigInt { .. }
                ));
                assert!(matches!(
                    tree.node(children[1].value).unwrap().kind,
                    Kind::Float {
                        value: floating::Value {
                            bits: floating::Bits::Single(0x7fc0_0000),
                            ..
                        },
                        ..
                    }
                ));
            }
            assert!(matches!(
                tree.node(fields[2].value).unwrap().kind,
                Kind::Scalar(d::Value {
                    kind: d::Kind::EmptySequence { .. },
                    ..
                })
            ));
            assert!(matches!(
                tree.node(fields[3].value).unwrap().kind,
                Kind::Scalar(d::Value {
                    kind: d::Kind::Null,
                    ..
                })
            ));
        },
    );
}
#[test]
fn ordinary_arenas_remain_identical_and_numeric_mode_is_explicit() {
    with(
        "dictionary D { boolean b=true; long n=7; DOMString s=\"x\"; }; dictionary V { D value={}; };",
        |i, m, t, input| {
            assert_eq!(
                materialize_numeric(i, m, t, input).unwrap(),
                materialize(i, m, t, input).unwrap()
            )
        },
    );
    with(
        "dictionary D { float x=1.5; }; dictionary V { D value={}; };",
        |i, m, t, input| {
            assert_eq!(
                materialize(i, m, t, input).unwrap_err().kind,
                ErrorKind::Core(d::ErrorKind::Unsupported(Unsupported::Float))
            );
            materialize_numeric(i, m, t, input).unwrap();
        },
    );
}
#[test]
fn typed_numeric_scalar_roots_and_unions_share_the_same_arena() {
    for (ty, raw) in [
        ("(float or DOMString)", "1.5"),
        ("bigint", "18446744073709551616"),
    ] {
        with(
            &format!("dictionary V {{ {ty} value={raw}; }};"),
            |i, m, t, input| {
                let value = numeric::materialize(i, m, t, input).unwrap();
                let tree = materialize_numeric(i, m, t, input).unwrap();
                let node = tree.node(tree.root()).unwrap();
                assert_eq!(tree.len(), 1);
                assert_eq!(node.declared, value.declared());
                match (&node.kind, value) {
                    (
                        Kind::Float { selected, value: a },
                        numeric::Value::Float {
                            selected: b,
                            value: c,
                            ..
                        },
                    ) => {
                        assert_eq!(*selected, b);
                        assert_eq!(*a, c);
                    }
                    (
                        Kind::BigInt { selected, value: a },
                        numeric::Value::BigInt {
                            selected: b,
                            value: c,
                            ..
                        },
                    ) => {
                        assert_eq!(*selected, b);
                        assert_eq!(*a, c);
                    }
                    _ => panic!("Skalarer Wurzelwert"),
                }
            },
        );
    }
}
#[test]
fn ordered_failures_follow_supported_defaults_and_missing_required_members() {
    with(
        "dictionary D { required long z; float a=1.5; }; dictionary V { D value={}; };",
        |i, m, t, input| {
            assert_eq!(
                materialize_numeric(i, m, t, input).unwrap_err().kind,
                ErrorKind::RequiredMember
            )
        },
    );
    with(
        "dictionary D { required long z; float a=1; }; dictionary V { D value={}; };",
        |i, m, t, input| {
            assert_eq!(
                materialize_numeric(i, m, t, input).unwrap_err().kind,
                ErrorKind::Core(d::ErrorKind::Unsupported(Unsupported::FloatInteger))
            )
        },
    );
    with(
        "dictionary D { float z=1; required long a; }; dictionary V { D value={}; };",
        |i, m, t, input| {
            assert_eq!(
                materialize_numeric(i, m, t, input).unwrap_err().kind,
                ErrorKind::RequiredMember
            )
        },
    );
}
#[test]
fn per_value_word_limits_and_total_arena_limits_both_apply() {
    with(
        "dictionary D { bigint n=18446744073709551616; }; dictionary V { D value={}; };",
        |i, m, t, input| {
            let limits = NumericLimits {
                integer_words: 1,
                ..NumericLimits::default()
            };
            let e = materialize_numeric_within(i, m, t, input, limits, &Budget::unlimited())
                .unwrap_err();
            assert_eq!(
                e.kind,
                ErrorKind::Core(d::ErrorKind::Literal(
                    crate::conversion::literals::Error::Limit
                ))
            );
            assert!(
                i.document(0)
                    .unwrap()
                    .source()
                    .get(e.location.span)
                    .unwrap()
                    .starts_with("184467")
            );
            for (tree, expected) in [
                (
                    Limits {
                        values: 1,
                        ..Limits::default()
                    },
                    Limit::Values,
                ),
                (
                    Limits {
                        fields: 0,
                        ..Limits::default()
                    },
                    Limit::Fields,
                ),
                (
                    Limits {
                        members: 0,
                        ..Limits::default()
                    },
                    Limit::Members,
                ),
                (
                    Limits {
                        pending: 0,
                        ..Limits::default()
                    },
                    Limit::Pending,
                ),
            ] {
                assert_eq!(
                    materialize_numeric_within(
                        i,
                        m,
                        t,
                        input,
                        NumericLimits {
                            tree,
                            ..NumericLimits::default()
                        },
                        &Budget::unlimited()
                    )
                    .unwrap_err()
                    .kind,
                    ErrorKind::Limit(expected)
                );
            }
        },
    );
}
#[test]
fn deep_numeric_defaults_build_and_drop_without_input_depth_recursion() {
    std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(|| {
            let mut source = "dictionary D0 { bigint n=18446744073709551616; };".to_owned();
            for n in 1..2000 {
                source.push_str(&format!("dictionary D{n} {{ D{} child={{}}; }};", n - 1));
            }
            source.push_str("dictionary V { D1999 value={}; };");
            with(&source, |i, m, t, input| {
                let tree = materialize_numeric(i, m, t, input).unwrap();
                assert_eq!(tree.len(), 2001);
                let mut id = tree.root();
                for _ in 0..2000 {
                    id = tree.fields(id).unwrap().first().unwrap().value;
                }
                let Kind::BigInt { value, .. } = &tree.node(id).unwrap().kind else {
                    panic!("bigint")
                };
                assert_eq!(value.limbs(), &[0, 0, 1]);
                drop(tree);
            });
        })
        .unwrap()
        .join()
        .unwrap();
}
#[test]
fn exact_shared_work_and_cancellation_remain_visible() {
    with(
        "dictionary D { float x=1.5; bigint y=18446744073709551616; }; dictionary V { D value={}; };",
        |i, m, t, input| {
            let b = Budget::new(100_000);
            materialize_numeric_within(i, m, t, input, NumericLimits::default(), &b).unwrap();
            let used = 100_000 - b.remaining();
            materialize_numeric_within(
                i,
                m,
                t,
                input,
                NumericLimits::default(),
                &Budget::new(used),
            )
            .unwrap();
            assert_eq!(
                materialize_numeric_within(
                    i,
                    m,
                    t,
                    input,
                    NumericLimits::default(),
                    &Budget::new(used - 1)
                )
                .unwrap_err()
                .kind,
                ErrorKind::Exhausted(Exhausted::Steps)
            );
            let c = mb_base::Cancel::new();
            c.cancel();
            assert_eq!(
                materialize_numeric_within(
                    i,
                    m,
                    t,
                    input,
                    NumericLimits::default(),
                    &Budget::with_cancel(100_000, c)
                )
                .unwrap_err()
                .kind,
                ErrorKind::Exhausted(Exhausted::Cancelled)
            );
        },
    );
}
