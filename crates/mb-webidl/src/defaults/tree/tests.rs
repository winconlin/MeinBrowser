use super::*;
use crate::{conversion::numeric::Integer, index, members, types};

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
fn scalar<'a, 's>(tree: &'a Tree<'s>, id: Id) -> &'a super::super::Kind<'s> {
    let Kind::Scalar(value) = &tree.node(id).unwrap().kind else {
        panic!("Skalar erwartet")
    };
    &value.kind
}
#[test]
fn event_init_defaults_are_sorted_and_optional_fields_stay_absent() {
    with(
        "dictionary EventInit { boolean composed=false; double unused; boolean cancelable=false; boolean bubbles=false; }; dictionary V { EventInit value={}; };",
        |i, m, t, input| {
            let tree = materialize(i, m, t, input).unwrap();
            assert_eq!(
                names(&tree, tree.root()),
                vec!["bubbles", "cancelable", "composed"]
            );
            assert_eq!(tree.len(), 4);
            assert!(!tree.is_empty());
            assert_eq!(tree.node(tree.root()).unwrap().declared, input.ty);
            for f in tree.fields(tree.root()).unwrap() {
                assert_eq!(scalar(&tree, f.value), &super::super::Kind::Boolean(false));
                assert!(tree.fields(f.value).is_none());
            }
        },
    );
}
#[test]
fn ancestors_precede_descendants_and_partials_sort_with_their_own_level() {
    with(
        "dictionary Base { long z=1; }; partial dictionary Base { long m=2; }; dictionary D : Base { long b=3; long a=4; }; dictionary V { D value={}; };",
        |i, m, t, input| {
            let tree = materialize(i, m, t, input).unwrap();
            assert_eq!(names(&tree, tree.root()), vec!["m", "z", "a", "b"]);
        },
    );
}
#[test]
fn nested_defaults_and_empty_sequences_keep_distinct_values() {
    with(
        "dictionary Leaf { long number=7; }; dictionary D { Leaf second={}; sequence<Leaf> empty=[]; Leaf first={}; }; dictionary V { D value={}; };",
        |i, m, t, input| {
            let tree = materialize(i, m, t, input).unwrap();
            let fields = tree.fields(tree.root()).unwrap();
            assert_eq!(names(&tree, tree.root()), vec!["empty", "first", "second"]);
            assert!(matches!(
                scalar(&tree, fields[0].value),
                super::super::Kind::EmptySequence { .. }
            ));
            assert_ne!(fields[1].value, fields[2].value);
            for f in &fields[1..] {
                let child = tree.fields(f.value).unwrap().first().unwrap();
                assert_eq!(child.name, "number");
                assert!(matches!(
                    scalar(&tree, child.value),
                    super::super::Kind::Integer(_, Integer::Signed(7))
                ));
            }
            assert_eq!(tree.len(), 6);
        },
    );
}
#[test]
fn a_scalar_root_reuses_the_core_value_without_dictionary_work() {
    with("dictionary V { boolean value=true; };", |i, m, t, input| {
        let tree = materialize_within(
            i,
            m,
            t,
            input,
            Limits {
                members: 0,
                ..Limits::default()
            },
            &Budget::unlimited(),
        )
        .unwrap();
        assert_eq!(tree.len(), 1);
        let Kind::Scalar(value) = &tree.node(tree.root()).unwrap().kind else {
            panic!("Skalar")
        };
        assert_eq!(*value, super::super::materialize(i, m, t, input).unwrap());
    });
}
#[test]
fn aliases_and_unions_preserve_the_declared_dictionary_type() {
    // §dict-members verbietet Nullable-Dictionary-Member auch über Typedefs.
    for ty in ["Alias", "(DOMString or Alias)", "(Alias or DOMString)"] {
        with(
            &format!("dictionary D {{}}; typedef D Alias; dictionary V {{ {ty} value={{}}; }};"),
            |i, m, t, input| {
                let tree = materialize(i, m, t, input).unwrap();
                let node = tree.node(tree.root()).unwrap();
                assert_eq!(node.declared, input.ty);
                assert_eq!(
                    node.kind,
                    Kind::Dictionary {
                        definition: i.find("D").unwrap(),
                        fields: 0..0
                    }
                );
            },
        );
    }
}
#[test]
fn required_members_fail_at_their_declaration() {
    with(
        "dictionary D { required long need; }; dictionary V { D value={}; };",
        |i, m, t, input| {
            let e = materialize(i, m, t, input).unwrap_err();
            assert_eq!(e.kind, ErrorKind::RequiredMember);
            assert_eq!(e.location.source, 0);
            assert_eq!(
                i.document(0).unwrap().source().get(e.location.span),
                Some("need")
            );
        },
    );
}
#[test]
fn errors_follow_member_order_and_nested_values_are_completed_first() {
    for source in [
        "dictionary D { required long z; double a=1.5; }; dictionary V { D value={}; };",
        "dictionary Child { double z=1.5; }; dictionary D { required long b; Child a={}; }; dictionary V { D value={}; };",
    ] {
        with(source, |i, m, t, input| {
            assert_eq!(
                materialize(i, m, t, input).unwrap_err().kind,
                ErrorKind::Core(super::super::ErrorKind::Unsupported(Unsupported::Float))
            );
        });
    }
    with(
        "dictionary D { double z=1.5; required long a; }; dictionary V { D value={}; };",
        |i, m, t, input| {
            assert_eq!(
                materialize(i, m, t, input).unwrap_err().kind,
                ErrorKind::RequiredMember
            )
        },
    );
}
#[test]
fn inherited_members_keep_their_own_source() {
    let i = index::build(&[
        "dictionary Base { required long need; };",
        "dictionary D : Base {}; dictionary V { D value={}; };",
    ])
    .unwrap();
    let m = members::build(&i).unwrap();
    let t = types::build(&i, &m).unwrap();
    let input = Input::member(
        &t,
        m.members(i.find("V").unwrap()).unwrap().first().unwrap(),
    )
    .unwrap();
    assert_eq!(input.source, 1);
    let e = materialize(&i, &m, &t, input).unwrap_err();
    assert_eq!(e.kind, ErrorKind::RequiredMember);
    assert_eq!(e.location.source, 0);
}
#[test]
fn arena_and_worklist_limits_apply_before_growth() {
    with(
        "dictionary D { long x=7; }; dictionary V { D value={}; };",
        |i, m, t, input| {
            let exact = Limits {
                values: 2,
                fields: 1,
                members: 2,
                pending: 1,
                ..Limits::default()
            };
            materialize_within(i, m, t, input, exact, &Budget::unlimited()).unwrap();
            for (limits, kind) in [
                (Limits { values: 1, ..exact }, Limit::Values),
                (Limits { fields: 0, ..exact }, Limit::Fields),
                (
                    Limits {
                        members: 1,
                        ..exact
                    },
                    Limit::Members,
                ),
                (
                    Limits {
                        pending: 0,
                        ..exact
                    },
                    Limit::Pending,
                ),
            ] {
                assert_eq!(
                    materialize_within(i, m, t, input, limits, &Budget::unlimited())
                        .unwrap_err()
                        .kind,
                    ErrorKind::Limit(kind)
                );
            }
            let limits = Limits {
                scalar: super::super::Limits {
                    literal_bytes: 0,
                    ..super::super::Limits::default()
                },
                ..exact
            };
            assert_eq!(
                materialize_within(i, m, t, input, limits, &Budget::unlimited())
                    .unwrap_err()
                    .kind,
                ErrorKind::Core(super::super::ErrorKind::Limit(
                    super::super::Limit::LiteralBytes
                ))
            );
        },
    );
}
#[test]
fn expanding_a_small_type_dag_stops_at_the_value_limit() {
    let mut source = "dictionary D0 { long x=7; };".to_owned();
    for n in 1..20 {
        source.push_str(&format!(
            "dictionary D{n} {{ D{} a={{}}; D{} b={{}}; }};",
            n - 1,
            n - 1
        ));
    }
    source.push_str("dictionary V { D19 value={}; };");
    with(&source, |i, m, t, input| {
        let limits = Limits {
            values: 40,
            ..Limits::default()
        };
        assert_eq!(
            materialize_within(i, m, t, input, limits, &Budget::unlimited())
                .unwrap_err()
                .kind,
            ErrorKind::Limit(Limit::Values)
        );
    });
}
#[test]
fn deep_defaults_build_and_drop_on_a_small_stack() {
    std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(|| {
            let mut source = "dictionary D0 { long x=7; };".to_owned();
            for n in 1..2000 {
                source.push_str(&format!("dictionary D{n} {{ D{} next={{}}; }};", n - 1));
            }
            source.push_str("dictionary V { D1999 value={}; };");
            with(&source, |i, m, t, input| {
                let tree = materialize(i, m, t, input).unwrap();
                assert_eq!(tree.len(), 2001);
                let mut id = tree.root();
                for _ in 0..2000 {
                    id = tree.fields(id).unwrap().first().unwrap().value;
                }
                assert!(matches!(
                    scalar(&tree, id),
                    super::super::Kind::Integer(_, Integer::Signed(7))
                ));
                drop(tree);
            });
        })
        .unwrap()
        .join()
        .unwrap();
}
#[test]
fn exact_work_and_cancellation_remain_visible() {
    with(
        "dictionary D { long z=7; boolean a=true; }; dictionary V { D value={}; };",
        |i, m, t, input| {
            let budget = Budget::new(100_000);
            materialize_within(i, m, t, input, Limits::default(), &budget).unwrap();
            let used = 100_000 - budget.remaining();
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
                    &Budget::with_cancel(100_000, cancel)
                )
                .unwrap_err()
                .kind,
                ErrorKind::Exhausted(Exhausted::Cancelled)
            );
        },
    );
}
