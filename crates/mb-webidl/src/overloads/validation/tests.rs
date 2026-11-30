use super::*;
use crate::{index, members};
fn with(source: &str, f: impl FnOnce(&Index<'_>, &Types, &Catalog<'_>)) {
    let i = index::build(&[source]).unwrap();
    let m = members::build(&i).unwrap();
    let t = crate::types::build(&i, &m).unwrap();
    let c = super::super::build(&i, &m, &t).unwrap();
    f(&i, &t, &c);
}
fn valid(source: &str) {
    with(source, |i, t, c| {
        build(i, t, c).unwrap();
    });
}
fn invalid(source: &str, kind: ErrorKind) {
    with(source, |i, t, c| {
        assert_eq!(build(i, t, c).unwrap_err().kind, kind)
    });
}
fn decision(source: &str, count: usize) -> Resolution {
    let mut result = None;
    with(source, |i, t, c| {
        let v = build(i, t, c).unwrap();
        let b = c.own(i.find("I").unwrap(), Key::Regular("run")).unwrap();
        result = Some(
            v.select_within(b, count, &Budget::unlimited())
                .unwrap()
                .unwrap()
                .resolution(),
        );
    });
    result.unwrap()
}
#[test]
fn different_primitive_classes_have_a_distinguishing_argument() {
    assert_eq!(
        decision(
            "interface I { undefined run(long x); undefined run(DOMString x); };",
            1
        ),
        Resolution::DistinguishAt(0)
    );
}
#[test]
fn same_classes_never_get_a_guessed_index() {
    for (a, b) in [
        ("long", "double"),
        ("DOMString", "USVString"),
        ("any", "long"),
        ("Promise<long>", "DOMString"),
    ] {
        invalid(
            &format!("interface I {{ undefined run({a} x); undefined run({b} x); }};"),
            ErrorKind::Indistinguishable { arity: 1 },
        );
    }
}
#[test]
fn pairwise_different_positions_do_not_prove_one_common_index() {
    invalid(
        "interface I { undefined run(long x,long y); undefined run(DOMString x,long y); undefined run(long x,DOMString y); };",
        ErrorKind::Indistinguishable { arity: 2 },
    );
}
#[test]
fn the_lowest_common_index_is_used_with_equal_prefixes() {
    assert_eq!(
        decision(
            "interface I { undefined run(long x,long y,boolean z); undefined run(long x,DOMString y,symbol z); };",
            3
        ),
        Resolution::DistinguishAt(1)
    );
}
#[test]
fn numeric_prefixes_require_the_exact_type_instead_of_the_class() {
    invalid(
        "interface I { undefined run(long x,long y); undefined run(double x,DOMString y); };",
        ErrorKind::PrefixType {
            arity: 2,
            argument: 0,
        },
    );
}
#[test]
fn prefix_optionality_must_match_even_when_types_match() {
    invalid(
        "interface I { undefined run(long x,long y); undefined run(optional long x,DOMString y); };",
        ErrorKind::PrefixOptionality {
            arity: 2,
            argument: 0,
        },
    );
}
#[test]
fn typedefs_and_nested_generic_parameters_have_structural_identity() {
    valid(
        "typedef long Count; typedef sequence<sequence<Count>> Values; interface I { undefined run(Values x,long y); undefined run(sequence<sequence<long>> x,DOMString y); };",
    );
    invalid(
        "interface I { undefined run(sequence<long> x,long y); undefined run(sequence<double> x,DOMString y); };",
        ErrorKind::PrefixType {
            arity: 2,
            argument: 0,
        },
    );
}
#[test]
fn record_key_types_and_nominal_names_remain_significant() {
    invalid(
        "interface I { undefined run(record<DOMString,long> x,long y); undefined run(record<USVString,long> x,DOMString y); };",
        ErrorKind::PrefixType {
            arity: 2,
            argument: 0,
        },
    );
    invalid(
        "enum E {\"a\"}; enum F {\"a\"}; interface I { undefined run(E x,long y); undefined run(F x,DOMString y); };",
        ErrorKind::PrefixType {
            arity: 2,
            argument: 0,
        },
    );
    invalid(
        "interface A {}; interface B : A {}; interface I { undefined run(A x,long y); undefined run(B x,DOMString y); };",
        ErrorKind::PrefixType {
            arity: 2,
            argument: 0,
        },
    );
}
#[test]
fn known_annotations_are_retained_through_argument_and_typedef_associations() {
    valid(
        "typedef [Clamp] long Count; interface I { undefined run([Clamp] long x,long y); undefined run(Count x,DOMString y); };",
    );
    for b in ["long", "[EnforceRange] long"] {
        invalid(
            &format!(
                "interface I {{ undefined run([Clamp] long x,long y); undefined run({b} x,DOMString y); }};"
            ),
            ErrorKind::PrefixType {
                arity: 2,
                argument: 0,
            },
        );
    }
}
#[test]
fn annotation_order_and_nullable_association_do_not_change_identity() {
    valid(
        "typedef [Clamp] long Count; interface I { undefined run([Clamp] long? x,long y); undefined run(Count? x,DOMString y); };",
    );
    valid(
        "typedef [AllowShared,AllowResizable] Int8Array View; interface I { undefined run(View x,long y); undefined run([AllowResizable,AllowShared] Int8Array x,DOMString y); };",
    );
}
#[test]
fn annotation_context_does_not_mutate_shared_typedefs() {
    invalid(
        "typedef long Count; interface I { undefined run([Clamp] Count x,long y); undefined run(Count x,DOMString y); };",
        ErrorKind::PrefixType {
            arity: 2,
            argument: 0,
        },
    );
    valid(
        "typedef [Custom] long Count; interface I { undefined run(Count x,long y); undefined run(long x,DOMString y); };",
    );
}
#[test]
fn union_prefix_identity_flattens_nesting_order_and_nullable_members() {
    valid(
        "typedef (long or (DOMString or boolean)) U; interface I { undefined run(U x,long y); undefined run((boolean or DOMString or long) x,DOMString y); };",
    );
    valid(
        "typedef (long or DOMString)? U; interface I { undefined run(U x,long y); undefined run((DOMString or long?) x,DOMString y); };",
    );
    invalid(
        "interface I { undefined run((sequence<long> or boolean) x,long y); undefined run((boolean or sequence<double>) x,DOMString y); };",
        ErrorKind::PrefixType {
            arity: 2,
            argument: 0,
        },
    );
}
#[test]
fn union_annotation_identity_propagates_to_members_without_leaking_into_parameters() {
    valid(
        "typedef [AllowShared] (Int8Array or Int16Array) Views; interface I { undefined run(Views x,long y); undefined run(([AllowShared] Int16Array or [AllowShared] Int8Array) x,DOMString y); };",
    );
    invalid(
        "interface I { undefined run(sequence<[Clamp] long> x,long y); undefined run(sequence<long> x,DOMString y); };",
        ErrorKind::PrefixType {
            arity: 2,
            argument: 0,
        },
    );
}
const PRELUDE: &str = "interface A {}; interface B : A {}; interface C : A {}; interface Other {}; dictionary D {}; dictionary E {}; callback F = undefined (); callback G = undefined (); [LegacyTreatNonObjectAsNull] callback Legacy = undefined (); callback interface Handler { undefined handle(); }; enum State {\"on\"};";
#[test]
fn every_normative_category_pair_is_checked_in_both_directions() {
    let rows = [
        "011111111011",
        "101111111111",
        "110111111111",
        "111011111111",
        "111101111111",
        "111110100000",
        "111111011111",
        "111110111111",
        "111110110111",
        "011110111011",
        "111110111100",
        "111110111100",
    ];
    let left = [
        "undefined",
        "boolean",
        "long",
        "bigint",
        "DOMString",
        "object",
        "symbol",
        "B",
        "F",
        "D",
        "async_sequence<long>",
        "sequence<long>",
    ];
    let right = [
        "undefined",
        "boolean",
        "double",
        "bigint",
        "State",
        "object",
        "symbol",
        "C",
        "G",
        "E",
        "async_sequence<DOMString>",
        "sequence<DOMString>",
    ];
    for (a, ta) in left.iter().enumerate() {
        for (b, tb) in right.iter().enumerate() {
            for (ta, tb) in [(*ta, *tb), (*tb, *ta)] {
                let source = format!("{PRELUDE} typedef {ta} Left; typedef {tb} Right;");
                let i = index::build(&[&source]).unwrap();
                let m = members::build(&i).unwrap();
                let t = crate::types::build(&i, &m).unwrap();
                let w = Work {
                    limits: Limits::default(),
                    budget: &Budget::unlimited(),
                    visits: Cell::new(0),
                };
                let mut r = Relations::new(&i, &t, &w).unwrap();
                assert_eq!(
                    r.distinguishable(
                        t.typedef(i.find("Left").unwrap()).unwrap(),
                        t.typedef(i.find("Right").unwrap()).unwrap()
                    )
                    .unwrap(),
                    rows[a].as_bytes()[b] == b'1',
                    "{ta}/{tb}"
                );
            }
        }
    }
}
#[test]
fn nullable_and_actual_dictionary_preconditions_are_distinct_from_dictionary_like() {
    for (a, b) in [
        ("long?", "D"),
        ("(A or long?)", "(Other or DOMString?)"),
        ("(D or DOMString)", "long?"),
    ] {
        invalid(
            &format!(
                "{PRELUDE} interface I {{ undefined run({a} x,boolean tail); undefined run({b} x,boolean tail); }};"
            ),
            ErrorKind::Indistinguishable { arity: 2 },
        );
    }
    valid(&format!(
        "{PRELUDE} interface I {{ undefined run(long? x); undefined run(record<DOMString,long> x); }};"
    ));
    valid(&format!(
        "{PRELUDE} interface I {{ undefined run(long? x); undefined run(Handler x); }};"
    ));
}
#[test]
fn every_union_member_pair_must_be_distinguishable() {
    valid(&format!(
        "{PRELUDE} interface I {{ undefined run((B or DOMString) x); undefined run((C or boolean) x); }};"
    ));
    invalid(
        &format!(
            "{PRELUDE} interface I {{ undefined run((A or DOMString) x); undefined run((B or boolean) x); }};"
        ),
        ErrorKind::Indistinguishable { arity: 1 },
    );
}
#[test]
fn legacy_callback_and_dictionary_like_use_the_additional_table_requirement() {
    for d in ["D", "Handler", "record<DOMString,long>"] {
        valid(&format!(
            "{PRELUDE} interface I {{ undefined run(F x,boolean tail); undefined run({d} x,boolean tail); }};"
        ));
        invalid(
            &format!(
                "{PRELUDE} interface I {{ undefined run(Legacy x,boolean tail); undefined run({d} x,boolean tail); }};"
            ),
            ErrorKind::Indistinguishable { arity: 2 },
        );
    }
}
#[test]
fn interface_intervals_and_distinct_buffer_kinds_obey_nominal_rules() {
    for (a, b, ok) in [
        ("A", "B", false),
        ("B", "C", true),
        ("B", "Other", true),
        ("Int8Array", "Int8Array", false),
        ("Int8Array", "Uint8Array", true),
        ("ArrayBuffer", "SharedArrayBuffer", true),
        ("A", "Int8Array", true),
    ] {
        let s = format!("{PRELUDE} interface I {{ undefined run({a} x); undefined run({b} x); }};");
        if ok {
            valid(&s);
        } else {
            invalid(&s, ErrorKind::Indistinguishable { arity: 1 });
        }
    }
}
#[test]
fn bigint_numeric_restriction_is_at_the_distinguishing_index() {
    for number in [
        "byte",
        "octet",
        "short",
        "unsigned short",
        "long",
        "unsigned long",
        "long long",
        "unsigned long long",
        "float",
        "unrestricted float",
        "double",
        "unrestricted double",
    ] {
        invalid(
            &format!(
                "interface I {{ undefined run(long prefix,bigint x); undefined run(long prefix,{number} x); }};"
            ),
            ErrorKind::BigIntNumeric {
                arity: 2,
                argument: 1,
            },
        );
    }
    valid("interface I { undefined run(bigint x); undefined run(boolean x); };");
    valid("interface I { undefined run(bigint x); undefined run(long x,long y); };");
    valid("interface I { undefined run((bigint or DOMString) x); undefined run(long x); };");
}
#[test]
fn nullable_and_annotated_aliases_cannot_bypass_the_bigint_numeric_pair_rule() {
    invalid(
        "typedef bigint Big; typedef [Clamp] long Count; interface I { undefined run(Big? x); undefined run(Count x); };",
        ErrorKind::BigIntNumeric {
            arity: 1,
            argument: 0,
        },
    );
}
#[test]
fn all_optional_prefix_widths_are_checked_including_shorter_variadic_calls() {
    invalid(
        "interface I { undefined run(long first,long... rest); undefined run(long first,DOMString... rest); };",
        ErrorKind::Indistinguishable { arity: 1 },
    );
    invalid(
        "interface I { undefined run(long first,optional long tail); undefined run(long first,optional DOMString tail); };",
        ErrorKind::Indistinguishable { arity: 1 },
    );
}
#[test]
fn excess_arguments_and_variadic_tail_reuse_the_validated_index() {
    let s = "interface I { undefined run(long first,long... rest); undefined run(DOMString first,DOMString... rest); };";
    assert_eq!(decision(s, 65_536), Resolution::DistinguishAt(0));
    assert_eq!(
        decision(
            "interface I { undefined run(long x); undefined run(DOMString x); };",
            usize::MAX
        ),
        Resolution::DistinguishAt(0)
    );
}
#[test]
fn visibility_removal_preserves_the_index_or_yields_a_unique_callable() {
    with(
        "interface I { undefined run(long x); undefined run(DOMString x); undefined run(boolean x,boolean... rest); };",
        |i, t, c| {
            let v = build(i, t, c).unwrap();
            let b = c.groups().next().unwrap();
            let ids = b.callables();
            let selected = v
                .select_filtered_within(b, 3, |id| id != ids[2], &Budget::unlimited())
                .unwrap()
                .unwrap();
            assert_eq!(selected.candidates().argument_count(), 1);
            assert_eq!(selected.resolution(), Resolution::DistinguishAt(0));
            assert_eq!(
                v.select_filtered_within(b, 1, |id| id == ids[0], &Budget::unlimited())
                    .unwrap()
                    .unwrap()
                    .resolution(),
                Resolution::UniqueByArity(ids[0])
            );
            assert_eq!(
                v.select_filtered_within(b, 1, |_| false, &Budget::unlimited())
                    .unwrap()
                    .unwrap()
                    .resolution(),
                Resolution::NoMatch
            );
        },
    );
}
#[test]
fn a_catalog_from_another_build_is_not_marked_as_validated() {
    with(
        "interface I { undefined run(long x); undefined run(DOMString x); };",
        |i, t, c| {
            let v = build(i, t, c).unwrap();
            let m = members::build(i).unwrap();
            let other = super::super::build(i, &m, t).unwrap();
            assert!(
                v.select_within(other.groups().next().unwrap(), 1, &Budget::unlimited())
                    .unwrap()
                    .is_none()
            );
        },
    );
}
#[test]
fn constructors_factories_static_callbacks_and_mixin_templates_are_separate() {
    valid(
        "[LegacyFactoryFunction=Make(long x),LegacyFactoryFunction=Make(DOMString x)] interface I { constructor(long x); constructor(DOMString x); static undefined run(long x); static undefined run(DOMString x); }; interface mixin M { undefined run(boolean x); undefined run(symbol x); }; I includes M; callback F = undefined (long x);",
    );
}
#[test]
fn all_five_validation_limits_are_host_errors() {
    with(
        "interface A {}; interface B {}; interface I { undefined run(A x); undefined run(B x); };",
        |i, t, c| {
            for which in [
                Limit::Types,
                Limit::Interfaces,
                Limit::Visits,
                Limit::Pairs,
                Limit::Arities,
            ] {
                let mut l = Limits::default();
                match which {
                    Limit::Types => l.types = 0,
                    Limit::Interfaces => l.interfaces = 0,
                    Limit::Visits => l.visits = 0,
                    Limit::Pairs => l.pairs = 0,
                    Limit::Arities => l.arities = 0,
                }
                assert_eq!(
                    build_within(i, t, c, l, &Budget::unlimited())
                        .unwrap_err()
                        .kind,
                    ErrorKind::Limit(which)
                );
            }
        },
    );
}
#[test]
fn original_catalog_arity_limits_are_not_reclassified_as_schema_errors() {
    with(
        "interface I { undefined run(long x,long y,long z); undefined run(DOMString x,long y,long z); };",
        |i, t, _| {
            let m = members::build(i).unwrap();
            let c = super::super::build_within(
                i,
                &m,
                t,
                super::super::Limits {
                    arity: 2,
                    ..super::super::Limits::default()
                },
                &Budget::unlimited(),
            )
            .unwrap();
            assert_eq!(
                build(i, t, &c).unwrap_err().kind,
                ErrorKind::Arity(super::super::ErrorKind::Limit(super::super::Limit::Arity))
            );
        },
    );
}
#[test]
fn zero_limits_need_no_phantom_metadata_for_single_or_empty_groups() {
    for s in ["", "interface I { undefined run(long... x); };"] {
        with(s, |i, t, c| {
            build_within(
                i,
                t,
                c,
                Limits {
                    types: 0,
                    interfaces: 0,
                    visits: 0,
                    pairs: 0,
                    arities: 0,
                },
                &Budget::unlimited(),
            )
            .unwrap();
        });
    }
}
#[test]
fn exact_budget_one_below_and_cancellation_have_separate_results() {
    with(
        "interface I { undefined run(sequence<long> x,long y); undefined run(sequence<long> x,DOMString y); };",
        |i, t, c| {
            let b = Budget::unlimited();
            build_within(i, t, c, Limits::default(), &b).unwrap();
            let cost = u64::MAX - b.remaining();
            let b = Budget::new(cost);
            build_within(i, t, c, Limits::default(), &b).unwrap();
            assert_eq!(b.remaining(), 0);
            assert_eq!(
                build_within(i, t, c, Limits::default(), &Budget::new(cost - 1))
                    .unwrap_err()
                    .kind,
                ErrorKind::Exhausted(Exhausted::Steps)
            );
            let cancel = Cancel::new();
            cancel.cancel();
            assert_eq!(
                build_within(
                    i,
                    t,
                    c,
                    Limits::default(),
                    &Budget::with_cancel(cost, cancel)
                )
                .unwrap_err()
                .kind,
                ErrorKind::Exhausted(Exhausted::Cancelled)
            );
        },
    );
}
#[test]
fn cross_file_alias_prefix_error_points_to_the_original_argument() {
    let sources = [
        "typedef long Count;",
        "interface I { undefined run(Count x,long y); undefined run(double bad,DOMString y); };",
    ];
    let i = index::build(&sources).unwrap();
    let m = members::build(&i).unwrap();
    let t = crate::types::build(&i, &m).unwrap();
    let c = super::super::build(&i, &m, &t).unwrap();
    let e = build(&i, &t, &c).unwrap_err();
    assert_eq!(
        e.kind,
        ErrorKind::PrefixType {
            arity: 2,
            argument: 0
        }
    );
    let at = e.location.unwrap();
    assert_eq!(at.source, 1);
    assert_eq!(&sources[1][at.span], "bad");
}
#[test]
fn deep_identity_and_interface_ancestry_fit_a_small_native_stack() {
    std::thread::Builder::new().stack_size(1024*1024).spawn(||{
        let nested=format!("{}long{}","sequence<".repeat(2000),">".repeat(2000));
        valid(&format!("typedef {nested} Deep; interface I {{ undefined run(Deep x,long y); undefined run({nested} x,DOMString y); }};"));
        let mut s=String::from("interface A0 {};");for n in 1..2000 {s.push_str(&format!("interface A{n} : A{} {{}};",n-1));}
        s.push_str("interface Other {}; interface I { undefined run(A1999 x); undefined run(Other x); };");valid(&s);
    }).unwrap().join().unwrap();
}
