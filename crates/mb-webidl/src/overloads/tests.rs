use super::*;
use crate::{index, members, types};
fn with(source: &str, inspect: impl FnOnce(&Index<'_>, &Types, &Catalog<'_>)) {
    let i = index::build(&[source]).unwrap();
    let m = members::build(&i).unwrap();
    let t = types::build(&i, &m).unwrap();
    let p = build(&i, &m, &t).unwrap();
    inspect(&i, &t, &p);
}
fn invalid(source: &str, kind: ErrorKind) {
    let i = index::build(&[source]).unwrap();
    let m = members::build(&i).unwrap();
    let t = types::build(&i, &m).unwrap();
    let e = build(&i, &m, &t).unwrap_err();
    assert_eq!(e.kind, kind);
    assert!(source.get(e.location.unwrap().span).is_some());
}
#[test]
fn ordinary_optional_arity_has_no_guessing() {
    let i =
        index::build(&["interface I { undefined run(long a,optional DOMString b); };"]).unwrap();
    let m = members::build(&i).unwrap();
    let t = types::build(&i, &m).unwrap();
    let p = build(&i, &m, &t).unwrap();
    let g = p.own(i.find("I").unwrap(), Key::Regular("run")).unwrap();
    assert_eq!(g.function_length(), 1);
    assert_eq!(
        g.effective_within(0, &Budget::unlimited())
            .unwrap()
            .map(|v| v.len())
            .collect::<Vec<_>>(),
        [2, 1]
    );
    assert_eq!(
        g.candidates_within(0, &Budget::unlimited())
            .unwrap()
            .decision(),
        ArityMatch::NoMatch
    );
    assert!(matches!(
        g.candidates_within(99, &Budget::unlimited())
            .unwrap()
            .decision(),
        ArityMatch::UniqueByArity(_)
    ));
}
#[test]
fn normative_four_declaration_example_keeps_callable_major_tuple_order() {
    with(
        "interface Node {}; interface Event {}; interface I { undefined f(DOMString a); undefined f(Node a,DOMString b,double... c); undefined f(); undefined f(Event a,DOMString b,optional DOMString c,double... d); };",
        |i, _, p| {
            let g = p.own(i.find("I").unwrap(), Key::Regular("f")).unwrap();
            let rows: Vec<_> = g
                .effective_within(4, &Budget::unlimited())
                .unwrap()
                .collect();
            assert_eq!(
                rows.iter().map(|r| r.len()).collect::<Vec<_>>(),
                [1, 3, 4, 2, 0, 4, 3, 2]
            );
            assert_eq!(
                rows.iter()
                    .map(|r| g
                        .callables()
                        .iter()
                        .position(|&id| id == r.callable())
                        .unwrap())
                    .collect::<Vec<_>>(),
                [0, 1, 1, 1, 2, 3, 3, 3]
            );
            assert_eq!(g.function_length(), 0);
            assert_eq!(
                rows[2].argument(2).unwrap().optionality,
                Optionality::Variadic
            );
            assert!(std::ptr::eq(
                rows[2].argument(2).unwrap(),
                rows[2].argument(3).unwrap()
            ));
            assert_eq!(
                rows[6].argument(2).unwrap().optionality,
                Optionality::Optional
            );
            assert_eq!(
                g.candidates_within(4, &Budget::unlimited())
                    .unwrap()
                    .tuples()
                    .len(),
                2
            );
        },
    );
}
#[test]
fn nonvariadic_extra_arguments_are_clamped_even_for_usize_max() {
    with("interface I { undefined run(long value); };", |i, _, p| {
        let g = p.own(i.find("I").unwrap(), Key::Regular("run")).unwrap();
        let c = g
            .candidates_within(usize::MAX, &Budget::unlimited())
            .unwrap();
        assert_eq!(c.argument_count(), 1);
        assert!(matches!(c.decision(), ArityMatch::UniqueByArity(_)));
        assert_eq!(
            g.effective_within(usize::MAX, &Budget::unlimited())
                .unwrap()
                .count(),
            1
        );
    });
}
#[test]
fn variadic_tails_repeat_the_same_original_type_and_default_location() {
    with(
        "interface I { undefined run(long head,DOMString... rest); };",
        |i, t, p| {
            let g = p.own(i.find("I").unwrap(), Key::Regular("run")).unwrap();
            let c = g.candidates_within(1000, &Budget::unlimited()).unwrap();
            let row = c.tuples()[0];
            assert_eq!(row.len(), 1000);
            let tail = row.argument(999).unwrap();
            assert_eq!(tail.optionality, Optionality::Variadic);
            assert_eq!(t.category(tail.ty), Some(Category::String));
            assert!(std::ptr::eq(tail, row.argument(1).unwrap()));
            assert!(row.argument(1000).is_none());
            assert!(row.argument(usize::MAX).is_none());
        },
    );
}
#[test]
fn optional_before_required_does_not_shorten_the_required_prefix() {
    with(
        "interface I { undefined run(optional long first,DOMString last); };",
        |i, _, p| {
            let g = p.own(i.find("I").unwrap(), Key::Regular("run")).unwrap();
            assert_eq!(g.function_length(), 2);
            assert_eq!(
                g.effective_within(0, &Budget::unlimited())
                    .unwrap()
                    .map(|r| r.len())
                    .collect::<Vec<_>>(),
                [2]
            );
            assert_eq!(
                g.candidates_within(1, &Budget::unlimited())
                    .unwrap()
                    .decision(),
                ArityMatch::NoMatch
            );
        },
    );
}
#[test]
fn optional_and_variadic_suffix_can_both_be_omitted() {
    with(
        "interface I { undefined run(optional long first,DOMString... rest); };",
        |i, _, p| {
            let g = p.own(i.find("I").unwrap(), Key::Regular("run")).unwrap();
            assert_eq!(g.function_length(), 0);
            assert_eq!(
                g.effective_within(3, &Budget::unlimited())
                    .unwrap()
                    .map(|r| r.len())
                    .collect::<Vec<_>>(),
                [2, 3, 1, 0]
            );
            let c = g.candidates_within(0, &Budget::unlimited()).unwrap();
            assert!(c.tuples()[0].is_empty());
            assert!(c.tuples()[0].argument(0).is_none());
        },
    );
}
#[test]
fn virtual_variadic_extent_uses_other_declarations_even_when_n_is_zero() {
    with(
        "interface I { undefined run(long... rest); undefined run(DOMString a,DOMString b,DOMString c); };",
        |i, _, p| {
            let g = p.own(i.find("I").unwrap(), Key::Regular("run")).unwrap();
            assert_eq!(
                g.effective_within(0, &Budget::unlimited())
                    .unwrap()
                    .map(|r| r.len())
                    .collect::<Vec<_>>(),
                [1, 2, 3, 0, 3]
            );
            assert_eq!(
                g.candidates_within(0, &Budget::unlimited())
                    .unwrap()
                    .tuples()
                    .len(),
                1
            );
        },
    );
}
#[test]
fn required_optional_and_variadic_markers_are_distinct() {
    with(
        "interface I { undefined run(long required,optional DOMString middle,long... rest); };",
        |i, _, p| {
            let g = p.own(i.find("I").unwrap(), Key::Regular("run")).unwrap();
            let row = g
                .candidates_within(3, &Budget::unlimited())
                .unwrap()
                .tuples()[0];
            assert_eq!(
                (0..3)
                    .map(|n| row.argument(n).unwrap().optionality)
                    .collect::<Vec<_>>(),
                [
                    Optionality::Required,
                    Optionality::Optional,
                    Optionality::Variadic
                ]
            );
        },
    );
}
#[test]
fn multiple_same_arity_types_are_not_guessed_or_silently_approved() {
    with(
        "interface I { undefined run(long value); undefined run(double value); };",
        |i, _, p| {
            let c = p
                .own(i.find("I").unwrap(), Key::Regular("run"))
                .unwrap()
                .candidates_within(1, &Budget::unlimited())
                .unwrap();
            assert_eq!(c.decision(), ArityMatch::NeedsTypeResolution);
            assert_eq!(c.tuples().len(), 2);
        },
    );
}
#[test]
fn visibility_filter_changes_clamping_and_ignores_hidden_variadics() {
    with(
        "interface I { undefined run(long value); undefined run(DOMString value,DOMString... tail); };",
        |i, _, p| {
            let g = p.own(i.find("I").unwrap(), Key::Regular("run")).unwrap();
            let first = g.callables()[0];
            let c = g
                .candidates_filtered_within(100, |id| id == first, &Budget::unlimited())
                .unwrap();
            assert_eq!(c.argument_count(), 1);
            assert_eq!(c.decision(), ArityMatch::UniqueByArity(first));
            assert_eq!(
                g.candidates_within(100, &Budget::unlimited())
                    .unwrap()
                    .argument_count(),
                100
            );
            assert_eq!(
                g.candidates_filtered_within(100, |_| false, &Budget::unlimited())
                    .unwrap()
                    .decision(),
                ArityMatch::NoMatch
            );
        },
    );
}
#[test]
fn filter_runs_once_per_callable_and_cancel_inside_it_is_observed() {
    with(
        "interface I { undefined run(long value); undefined run(DOMString value); };",
        |i, _, p| {
            let g = p.own(i.find("I").unwrap(), Key::Regular("run")).unwrap();
            let mut count = 0;
            g.candidates_filtered_within(
                1,
                |_| {
                    count += 1;
                    true
                },
                &Budget::unlimited(),
            )
            .unwrap();
            assert_eq!(count, 2);
            let cancel = Cancel::new();
            let budget = Budget::with_cancel(DEFAULT_STEPS, cancel.clone());
            assert_eq!(
                g.candidates_filtered_within(
                    1,
                    |_| {
                        cancel.cancel();
                        false
                    },
                    &budget
                )
                .unwrap_err()
                .kind,
                ErrorKind::Exhausted(Exhausted::Cancelled)
            );
        },
    );
}
#[test]
fn regular_static_constructor_factory_and_callback_are_separate_groups() {
    with(
        "[LegacyFactoryFunction=Create(long x),LegacyFactoryFunction=Create(DOMString x)] interface I { constructor(long x); constructor(DOMString x); undefined run(long x); static undefined run(long x); }; callback F=undefined (long x);",
        |i, _, p| {
            let owner = i.find("I").unwrap();
            for key in [
                Key::Regular("run"),
                Key::Static("run"),
                Key::Constructor,
                Key::Factory("Create"),
            ] {
                assert!(p.own(owner, key).is_some());
            }
            assert!(p.own(i.find("F").unwrap(), Key::Callback).is_some());
            assert_eq!(p.group_count(), 5);
            assert_eq!(p.callable_count(), 7);
            assert_eq!(p.argument_count(), 7);
        },
    );
}
#[test]
fn named_special_operations_are_regular_but_anonymous_getters_are_not() {
    with(
        "interface I { getter any item(DOMString key); }; interface J { getter any (DOMString key); };",
        |i, _, p| {
            assert!(p.own(i.find("I").unwrap(), Key::Regular("item")).is_some());
            assert_eq!(p.callable_count(), 1);
            assert!(p.own(i.find("J").unwrap(), Key::Regular("item")).is_none());
        },
    );
}
#[test]
fn namespace_and_callback_interface_overloads_keep_source_declaration_order() {
    with(
        "namespace N { undefined run(long x); }; partial namespace N { undefined run(DOMString x); }; callback interface C { undefined run(long x); undefined run(DOMString x); };",
        |i, _, p| {
            for name in ["N", "C"] {
                let g = p.own(i.find(name).unwrap(), Key::Regular("run")).unwrap();
                assert_eq!(g.callables().len(), 2);
                assert_eq!(
                    g.candidates_within(1, &Budget::unlimited())
                        .unwrap()
                        .decision(),
                    ArityMatch::NeedsTypeResolution
                );
            }
        },
    );
}
#[test]
fn mixin_lookup_uses_actual_host_without_copying_the_template() {
    with(
        "interface mixin M { undefined run(long x); }; interface A {}; interface B {}; A includes M; B includes M;",
        |i, _, p| {
            let m = i.find_mixin("M").unwrap();
            let own = p.own(m, Key::Regular("run")).unwrap();
            assert!(own.is_template());
            for name in ["A", "B"] {
                let host = i.find(name).unwrap();
                let g = p
                    .lookup_within(host, Key::Regular("run"), &Budget::unlimited())
                    .unwrap()
                    .unwrap();
                assert_eq!(g.target(), host);
                assert_eq!(g.declaring(), m);
                assert!(!g.is_template());
                assert_eq!(g.callables(), own.callables());
                assert!(p.own(host, Key::Regular("run")).is_none());
            }
            assert_eq!(p.callable_count(), 1);
        },
    );
}
#[test]
fn regular_mixin_and_static_host_names_are_independent() {
    with(
        "interface mixin M { undefined run(long x); }; interface I { static undefined run(long x); }; I includes M;",
        |i, _, p| {
            let id = i.find("I").unwrap();
            let regular = p
                .lookup_within(id, Key::Regular("run"), &Budget::unlimited())
                .unwrap()
                .unwrap();
            let stat = p
                .lookup_within(id, Key::Static("run"), &Budget::unlimited())
                .unwrap()
                .unwrap();
            assert_ne!(regular.callables(), stat.callables());
            assert_eq!(regular.kind(), Kind::Regular);
            assert_eq!(stat.kind(), Kind::Static);
        },
    );
}
#[test]
fn inherited_prototype_methods_are_not_merged_into_the_child_group() {
    with(
        "interface A { undefined run(long x); }; interface B : A { undefined run(DOMString x); }; interface C : A {};",
        |i, _, p| {
            assert_eq!(
                p.own(i.find("B").unwrap(), Key::Regular("run"))
                    .unwrap()
                    .callables()
                    .len(),
                1
            );
            assert!(
                p.lookup_within(
                    i.find("C").unwrap(),
                    Key::Regular("run"),
                    &Budget::unlimited()
                )
                .unwrap()
                .is_none()
            );
        },
    );
}
#[test]
fn promise_and_nonpromise_returns_cannot_mix_even_at_different_arities() {
    invalid(
        "interface I { Promise<long> run(long x); undefined run(long x,long y); };",
        ErrorKind::PromiseReturn,
    );
    invalid(
        "typedef Promise<long> P; interface I { P run(long x); long run(DOMString x); };",
        ErrorKind::PromiseReturn,
    );
    with(
        "interface I { Promise<long> run(long x); Promise<DOMString> run(DOMString x); static undefined run(long x); };",
        |_, _, _| {},
    );
}
#[test]
fn multiple_empty_effective_tuples_are_a_proven_ambiguity() {
    for source in [
        "interface I { undefined run(); undefined run(optional long x); };",
        "interface I { constructor(); constructor(optional long x); };",
        "[LegacyFactoryFunction=Create(),LegacyFactoryFunction=Create(long... x)] interface I {};",
    ] {
        invalid(source, ErrorKind::ZeroArityAmbiguity);
    }
}
#[test]
fn original_default_nodes_and_normalized_types_are_retained() {
    with(
        "typedef long N; [LegacyFactoryFunction=Create(optional N value=7)] interface I {};",
        |i, t, p| {
            let row = p
                .own(i.find("I").unwrap(), Key::Factory("Create"))
                .unwrap()
                .candidates_within(1, &Budget::unlimited())
                .unwrap()
                .tuples()[0];
            let a = row.argument(0).unwrap();
            assert_eq!(t.category(a.ty), Some(Category::Primitive));
            assert!(
                i.document(a.location.source)
                    .unwrap()
                    .node(a.default.unwrap())
                    .is_some()
            );
            assert_eq!(
                &i.document(a.location.source).unwrap().source()[a.location.span.clone()],
                "value"
            );
        },
    );
}
#[test]
fn errors_keep_cross_file_operation_locations() {
    let sources = [
        "namespace N { Promise<long> run(long x); };",
        "partial namespace N { undefined run(long x,long y); };",
    ];
    let i = index::build(&sources).unwrap();
    let m = members::build(&i).unwrap();
    let t = types::build(&i, &m).unwrap();
    let e = build(&i, &m, &t).unwrap_err();
    assert_eq!(e.kind, ErrorKind::PromiseReturn);
    let at = e.location.unwrap();
    assert_eq!(at.source, 1);
    assert!(sources[1][at.span].starts_with("undefined run"));
}
#[test]
fn five_build_storage_limits_have_distinct_errors() {
    let source = "interface mixin M { undefined run(long x); }; interface I {}; I includes M;";
    let i = index::build(&[source]).unwrap();
    let m = members::build(&i).unwrap();
    let t = types::build(&i, &m).unwrap();
    for limit in [
        Limit::Definitions,
        Limit::Groups,
        Limit::Callables,
        Limit::Arguments,
        Limit::Includes,
    ] {
        let mut l = Limits::default();
        match limit {
            Limit::Definitions => l.definitions = 0,
            Limit::Groups => l.groups = 0,
            Limit::Callables => l.callables = 0,
            Limit::Arguments => l.arguments = 0,
            Limit::Includes => l.includes = 0,
            _ => unreachable!(),
        };
        assert_eq!(
            build_within(&i, &m, &t, l, &Budget::unlimited())
                .unwrap_err()
                .kind,
            ErrorKind::Limit(limit)
        );
    }
}
#[test]
fn query_entry_and_arity_limits_are_host_conditions() {
    let i = index::build(&["interface I { undefined run(long... x); };"]).unwrap();
    let m = members::build(&i).unwrap();
    let t = types::build(&i, &m).unwrap();
    for (l, n, kind) in [
        (
            Limits {
                entries: 0,
                ..Limits::default()
            },
            1,
            Limit::Entries,
        ),
        (
            Limits {
                arity: 2,
                ..Limits::default()
            },
            3,
            Limit::Arity,
        ),
    ] {
        let p = build_within(&i, &m, &t, l, &Budget::unlimited()).unwrap();
        let g = p.own(i.find("I").unwrap(), Key::Regular("run")).unwrap();
        assert_eq!(
            g.effective_within(n, &Budget::unlimited())
                .unwrap_err()
                .kind,
            ErrorKind::Limit(kind)
        );
        assert_eq!(
            g.candidates_within(n, &Budget::unlimited())
                .unwrap_err()
                .kind,
            ErrorKind::Limit(kind)
        );
    }
}
#[test]
fn virtual_row_count_overflow_is_rejected_without_allocation() {
    let i = index::build(&["interface I { undefined run(long... x); };"]).unwrap();
    let m = members::build(&i).unwrap();
    let t = types::build(&i, &m).unwrap();
    let p = build_within(
        &i,
        &m,
        &t,
        Limits {
            entries: usize::MAX,
            arity: usize::MAX,
            ..Limits::default()
        },
        &Budget::unlimited(),
    )
    .unwrap();
    assert_eq!(
        p.own(i.find("I").unwrap(), Key::Regular("run"))
            .unwrap()
            .effective_within(usize::MAX, &Budget::unlimited())
            .unwrap_err()
            .kind,
        ErrorKind::Limit(Limit::Entries)
    );
}
#[test]
fn effective_iterator_has_exact_remaining_length_and_is_fused() {
    with(
        "interface I { undefined run(optional long a,DOMString... b); };",
        |i, _, p| {
            let g = p.own(i.find("I").unwrap(), Key::Regular("run")).unwrap();
            let mut rows = g.effective_within(5, &Budget::unlimited()).unwrap();
            let initial = rows.len();
            for n in 0..initial {
                assert_eq!(rows.size_hint(), (initial - n, Some(initial - n)));
                rows.next().unwrap();
            }
            assert!(rows.next().is_none());
            assert!(rows.next().is_none());
            assert_eq!(rows.len(), 0);
        },
    );
}
#[test]
fn exact_build_and_query_budgets_and_cancel_are_reproducible() {
    let i = index::build(&[
        "interface mixin M { undefined run(long... x); }; interface I {}; I includes M;",
    ])
    .unwrap();
    let m = members::build(&i).unwrap();
    let t = types::build(&i, &m).unwrap();
    let b = Budget::unlimited();
    let p = build_within(&i, &m, &t, Limits::default(), &b).unwrap();
    let cost = u64::MAX - b.remaining();
    let exact = Budget::new(cost);
    build_within(&i, &m, &t, Limits::default(), &exact).unwrap();
    assert_eq!(exact.remaining(), 0);
    assert_eq!(
        build_within(&i, &m, &t, Limits::default(), &Budget::new(cost - 1))
            .unwrap_err()
            .kind,
        ErrorKind::Exhausted(Exhausted::Steps)
    );
    let g = p
        .lookup_within(
            i.find("I").unwrap(),
            Key::Regular("run"),
            &Budget::unlimited(),
        )
        .unwrap()
        .unwrap();
    for effective in [true, false] {
        let b = Budget::unlimited();
        if effective {
            g.effective_within(5, &b).unwrap();
        } else {
            g.candidates_within(5, &b).unwrap();
        }
        let cost = u64::MAX - b.remaining();
        let exact = Budget::new(cost);
        if effective {
            g.effective_within(5, &exact).unwrap();
            assert!(g.effective_within(5, &Budget::new(cost - 1)).is_err());
        } else {
            g.candidates_within(5, &exact).unwrap();
            assert!(g.candidates_within(5, &Budget::new(cost - 1)).is_err());
        }
        assert_eq!(exact.remaining(), 0);
    }
    let c = Cancel::new();
    c.cancel();
    assert_eq!(
        g.candidates_within(1, &Budget::with_cancel(1000, c))
            .unwrap_err()
            .kind,
        ErrorKind::Exhausted(Exhausted::Cancelled)
    );
}
#[test]
fn empty_input_needs_no_storage_and_escaped_names_use_member_identity() {
    let i = index::build(&[]).unwrap();
    let m = members::build(&i).unwrap();
    let t = types::build(&i, &m).unwrap();
    let p = build_within(
        &i,
        &m,
        &t,
        Limits {
            definitions: 0,
            groups: 0,
            callables: 0,
            arguments: 0,
            includes: 0,
            entries: 0,
            arity: 0,
        },
        &Budget::unlimited(),
    )
    .unwrap();
    assert_eq!(p.group_count(), 0);
    with("interface I { undefined _run(long x); };", |i, _, p| {
        let id = i.find("I").unwrap();
        assert_eq!(p.own(id, Key::Regular("run")).unwrap().name(), Some("run"));
        assert!(p.own(id, Key::Regular("_run")).is_none());
    });
}
#[test]
fn two_thousand_hosts_share_one_thousand_original_groups_and_callables() {
    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(|| {
            let mut s = String::from("interface mixin M {");
            for n in 0..1000 {
                s.push_str(&format!("undefined run{n}(long x);"));
            }
            s.push_str("};");
            for n in 0..2000 {
                s.push_str(&format!("interface I{n} {{}}; I{n} includes M;"));
            }
            let i = index::build(&[&s]).unwrap();
            let m = members::build_within(
                &i,
                members::Limits {
                    records: 200_000,
                    visits: 3_000_000,
                },
                &Budget::new(20_000_000),
            )
            .unwrap();
            let t = types::build(&i, &m).unwrap();
            let p = build_within(&i, &m, &t, Limits::default(), &Budget::new(200_000)).unwrap();
            assert_eq!(p.callable_count(), 1000);
            assert_eq!(p.group_count(), 1000);
            assert_eq!(p.argument_count(), 1000);
            assert!(
                p.lookup_within(
                    i.find("I1999").unwrap(),
                    Key::Regular("run999"),
                    &Budget::new(1000)
                )
                .unwrap()
                .is_some()
            );
        })
        .unwrap()
        .join()
        .unwrap();
}
#[test]
fn large_variadic_query_has_constant_argument_storage_and_bounded_virtual_rows() {
    with("interface I { undefined run(long... x); };", |i, _, p| {
        let g = p.own(i.find("I").unwrap(), Key::Regular("run")).unwrap();
        let row = g
            .candidates_within(65_536, &Budget::new(100))
            .unwrap()
            .tuples()[0];
        assert_eq!(row.len(), 65_536);
        assert_eq!(p.argument_count(), 1);
        assert_eq!(
            g.effective_within(65_536, &Budget::new(100_000))
                .unwrap()
                .len(),
            65_537
        );
    });
}
