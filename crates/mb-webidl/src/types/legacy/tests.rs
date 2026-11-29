use super::*;
use crate::{index, members};
fn check(sources: &[&str]) -> Result<Types, Error> {
    let i = index::build(sources).expect("syntax/names");
    let m = members::build(&i).expect("members");
    super::super::build(&i, &m)
}
fn invalid(source: &str, kind: ErrorKind) {
    let e = check(&[source]).unwrap_err();
    assert_eq!(e.kind, kind, "{source}");
    assert!(source.get(e.location.unwrap().span).is_some());
}
#[test]
fn argumentless_flags_are_validated_even_without_union_types() {
    check(&["[LegacyTreatNonObjectAsNull] callback F=undefined (); interface I { [LegacyLenientThis] attribute long value; [LegacyUnforgeable] undefined run(); };"]).unwrap();
    invalid(
        "[LegacyTreatNonObjectAsNull=Value] callback F=undefined ();",
        ErrorKind::LegacyForm,
    );
}

#[test]
fn six_marker_forms_and_nested_lookalikes_are_distinct() {
    for flag in [
        "LegacyLenientThis",
        "LegacyNoInterfaceObject",
        "LegacyOverrideBuiltIns",
        "LegacyTreatNonObjectAsNull",
        "LegacyUnenumerableNamedProperties",
        "LegacyUnforgeable",
    ] {
        for suffix in ["=Window", "()", "(Thing)"] {
            invalid(
                &format!("[{flag}{suffix}] interface I {{}};"),
                ErrorKind::LegacyForm,
            );
        }
    }
    let t=check(&["[Custom=(LegacyNoInterfaceObject,LegacyOverrideBuiltIns)] interface I { [Other=LegacyUnforgeable] undefined run(); };"]).unwrap();
    assert!(t.legacy_definitions.is_empty());
    assert!(t.legacy_members.is_empty());
}
#[test]
fn definition_markers_have_exact_primary_and_partial_placements() {
    for source in [
        "[LegacyNoInterfaceObject] interface mixin M {};",
        "[LegacyNoInterfaceObject] callback interface C {};",
        "[LegacyTreatNonObjectAsNull] interface I {};",
        "[LegacyNoInterfaceObject] namespace N {};",
        "interface I {}; [LegacyNoInterfaceObject] partial interface I {};",
        "interface I {}; [LegacyUnenumerableNamedProperties] partial interface I { getter any (DOMString key); };",
        "[LegacyOverrideBuiltIns] dictionary D {};",
        "[LegacyUnforgeable] interface I {};",
        "typedef [LegacyTreatNonObjectAsNull] long Value;",
        "interface I { undefined run([LegacyLenientThis] long value); };",
        "interface I {}; interface mixin M {}; [LegacyNoInterfaceObject] I includes M;",
    ] {
        invalid(source, ErrorKind::LegacyPlacement);
    }
}
#[test]
fn lenient_this_only_allows_regular_non_namespace_attributes() {
    check(&["interface I { [LegacyLenientThis] attribute long value; [LegacyLenientThis] readonly attribute Promise<long> ready; }; interface mixin M { [LegacyLenientThis] readonly attribute long other; }; I includes M;"]).unwrap();
    for source in [
        "interface I { [LegacyLenientThis] static attribute long value; };",
        "namespace N { [LegacyLenientThis] readonly attribute long value; };",
        "interface I { [LegacyLenientThis] undefined run(); };",
    ] {
        invalid(source, ErrorKind::LegacyPlacement);
    }
}
#[test]
fn no_interface_object_disallows_constructors_and_static_operations() {
    invalid(
        "[LegacyNoInterfaceObject] interface I { constructor(); };",
        ErrorKind::LegacyConstructor,
    );
    invalid(
        "[LegacyNoInterfaceObject] interface I {}; partial interface I { static undefined run(); };",
        ErrorKind::LegacyConstructor,
    );
    check(&["[LegacyNoInterfaceObject] interface I { static attribute long value; }; interface Parent { constructor(); static undefined run(); }; [LegacyNoInterfaceObject] interface Child : Parent {};"]).unwrap();
}
#[test]
fn no_interface_object_requires_an_annotated_child() {
    invalid(
        "[LegacyNoInterfaceObject] interface A {}; interface B : A {};",
        ErrorKind::LegacyInheritance,
    );
    check(&[
        "[LegacyNoInterfaceObject] interface A {}; [LegacyNoInterfaceObject] interface B : A {};",
    ])
    .unwrap();
}
#[test]
fn override_builtins_requires_an_own_named_getter_after_alias_resolution() {
    check(&[
        "typedef DOMString Key; [LegacyOverrideBuiltIns] interface I { getter any (Key key); };",
    ])
    .unwrap();
    invalid(
        "[LegacyOverrideBuiltIns] interface I {};",
        ErrorKind::LegacyGetter,
    );
    invalid(
        "interface A { getter any (DOMString key); }; [LegacyOverrideBuiltIns] interface B : A {};",
        ErrorKind::LegacyGetter,
    );
    invalid(
        "[LegacyOverrideBuiltIns] interface I { readonly attribute unsigned long length; getter long (unsigned long key); };",
        ErrorKind::LegacyGetter,
    );
}
#[test]
fn every_override_partial_must_itself_define_the_getter() {
    check(&["[LegacyOverrideBuiltIns] partial interface I { getter any (DOMString key); }; interface I {};"]).unwrap();
    invalid(
        "interface I { getter any (DOMString key); }; [LegacyOverrideBuiltIns] partial interface I {};",
        ErrorKind::LegacyGetter,
    );
    invalid(
        "interface I {}; partial interface I { getter any (DOMString key); }; [LegacyOverrideBuiltIns] partial interface I {};",
        ErrorKind::LegacyGetter,
    );
}
#[test]
fn unenumerable_requires_own_getter_and_propagates_without_redeclaration() {
    let source = "[LegacyUnenumerableNamedProperties] interface A { getter any (DOMString key); }; interface B : A {}; interface C : B {};";
    let i = index::build(&[source]).unwrap();
    let m = members::build(&i).unwrap();
    let t = super::super::build(&i, &m).unwrap();
    for n in ["A", "B", "C"] {
        assert!(t.legacy_unenumerable_named_properties(i.find(n).unwrap()));
    }
    assert!(
        t.legacy_definition(i.find("A").unwrap())
            .unwrap()
            .contains(LegacyFlags::UNENUMERABLE_NAMED_PROPERTIES)
    );
    assert!(t.legacy_definition(i.find("B").unwrap()).is_none());
    invalid(
        "[LegacyUnenumerableNamedProperties] interface I {};",
        ErrorKind::LegacyGetter,
    );
}
#[test]
fn unenumerable_cannot_be_repeated_on_a_deep_descendant() {
    invalid(
        "[LegacyUnenumerableNamedProperties] interface A { getter any (DOMString key); }; interface B : A {}; [LegacyUnenumerableNamedProperties] interface C : B { getter any (DOMString key); };",
        ErrorKind::LegacyInheritance,
    );
}
#[test]
fn namespace_resolves_forward_definitions_across_files() {
    let sources = ["[LegacyNamespace=NS] interface I {};", "namespace NS {};"];
    let i = index::build(&sources).unwrap();
    let m = members::build(&i).unwrap();
    let t = super::super::build(&i, &m).unwrap();
    assert_eq!(t.legacy_namespace(i.find("I").unwrap()), i.find("NS"));
    invalid(
        "[LegacyNamespace=Missing] interface I {};",
        ErrorKind::LegacyNamespaceTarget,
    );
    invalid(
        "interface NS {}; [LegacyNamespace=NS] interface I {};",
        ErrorKind::LegacyNamespaceTarget,
    );
}
#[test]
fn namespace_forms_placement_repetitions_and_literal_names_are_checked() {
    for form in [
        "LegacyNamespace",
        "LegacyNamespace=*",
        "LegacyNamespace=(NS)",
        "LegacyNamespace=\"NS\"",
        "LegacyNamespace=NS()",
    ] {
        invalid(
            &format!("namespace NS {{}}; [{form}] interface I {{}};"),
            ErrorKind::LegacyForm,
        );
    }
    check(&["namespace _NS {}; [LegacyNamespace=NS,LegacyNamespace=NS] interface I {};"]).unwrap();
    invalid(
        "namespace _NS {}; [LegacyNamespace=_NS] interface I {};",
        ErrorKind::LegacyNamespaceTarget,
    );
    invalid(
        "namespace A {}; namespace B {}; [LegacyNamespace=A,LegacyNamespace=B] interface I {};",
        ErrorKind::LegacyNamespaceDuplicate,
    );
    invalid(
        "namespace NS {}; interface I {}; [LegacyNamespace=NS] partial interface I {};",
        ErrorKind::LegacyPlacement,
    );
}
#[test]
fn namespace_and_no_object_conflicts_include_window_alias_presence() {
    for source in [
        "namespace NS {}; [LegacyNoInterfaceObject,LegacyNamespace=NS] interface I {};",
        "[LegacyNoInterfaceObject,LegacyWindowAlias=Other] interface I {};",
        "namespace NS {}; [LegacyNamespace=NS,LegacyWindowAlias=Other] interface I {};",
    ] {
        invalid(source, ErrorKind::LegacyConflict);
    }
    // Das spätere WindowAlias-Paket prüft Argumentform, Namenskollisionen und Exposure.
    check(&["[LegacyWindowAlias=Other] interface I {};"]).unwrap();
}
#[test]
fn unforgeable_allows_nonstatic_operations_including_anonymous_specials() {
    check(&["interface I { [LegacyUnforgeable] attribute long value; [LegacyUnforgeable] getter any (DOMString key); }; interface mixin M { [LegacyUnforgeable] undefined run(); }; I includes M; namespace N { [LegacyUnforgeable] undefined run(); }; callback interface C { [LegacyUnforgeable] undefined run(); };"]).unwrap();
    for source in [
        "interface I { [LegacyUnforgeable] static undefined run(); };",
        "interface I { [LegacyUnforgeable] static attribute long value; };",
        "namespace N { [LegacyUnforgeable] readonly attribute long value; };",
        "interface I { [LegacyUnforgeable] const long value=1; };",
    ] {
        invalid(source, ErrorKind::LegacyPlacement);
    }
}
#[test]
fn unforgeable_must_mark_every_operation_with_the_identifier() {
    check(&["interface I { [LegacyUnforgeable] undefined run(); [LegacyUnforgeable] undefined _run(long value); };"]).unwrap();
    invalid(
        "interface I { [LegacyUnforgeable] undefined run(); undefined run(long value); };",
        ErrorKind::LegacyOverload,
    );
    invalid(
        "interface I { [LegacyUnforgeable] undefined run(); static undefined run(); };",
        ErrorKind::LegacyOverload,
    );
    invalid(
        "[LegacyUnforgeable] interface mixin M {};",
        ErrorKind::LegacyPlacement,
    );
}
#[test]
fn unforgeable_mixin_operation_conflicts_with_a_static_host_overload() {
    invalid(
        "interface mixin M { [LegacyUnforgeable] undefined run(); }; interface I { static undefined run(); }; I includes M;",
        ErrorKind::LegacyOverload,
    );
    check(&["interface mixin M { undefined run(); }; interface I { static undefined run(); }; I includes M;"]).unwrap();
}
#[test]
fn unforgeable_base_names_cannot_be_shadowed_by_descendant_regular_members() {
    for body in ["undefined value();", "attribute long value;"] {
        invalid(
            &format!(
                "interface A {{ [LegacyUnforgeable] attribute long value; }}; interface B : A {{}}; interface C : B {{ {body} }};"
            ),
            ErrorKind::LegacyShadow,
        );
    }
    check(&["interface A { [LegacyUnforgeable] undefined run(); }; interface B : A { static undefined run(); }; interface C : A { const long run=1; };"]).unwrap();
}
#[test]
fn all_four_interface_mixin_ancestry_owner_pairs_are_checked() {
    for source in [
        "interface A { [LegacyUnforgeable] attribute long value; }; interface B : A {}; interface mixin N { undefined value(); }; B includes N;",
        "interface mixin M { [LegacyUnforgeable] attribute long value; }; interface A {}; A includes M; interface B : A { undefined value(); };",
        "interface mixin M { [LegacyUnforgeable] attribute long value; }; interface mixin N { undefined value(); }; interface A {}; A includes M; interface B : A {}; B includes N;",
    ] {
        invalid(source, ErrorKind::LegacyShadow);
    }
}
#[test]
fn same_mixin_on_an_ancestor_and_descendant_is_a_real_shadow() {
    invalid(
        "interface mixin M { [LegacyUnforgeable] attribute long value; }; interface A {}; interface B : A {}; A includes M; B includes M;",
        ErrorKind::LegacyShadow,
    );
}
#[test]
fn sibling_and_disjoint_mixin_hosts_are_not_ancestors() {
    check(&["interface mixin M { [LegacyUnforgeable] attribute long value; }; interface mixin N { undefined value(); }; interface Root {}; interface A : Root {}; interface B : Root {}; A includes M; B includes N;"]).unwrap();
    check(&["interface A { [LegacyUnforgeable] attribute long value; }; interface B {}; interface mixin M { undefined value(); }; B includes M;"]).unwrap();
}
#[test]
fn unused_mixins_do_not_create_inheritance_relationships() {
    check(&["interface mixin M { [LegacyUnforgeable] attribute long value; }; interface mixin N { undefined value(); }; interface I {};"]).unwrap();
}
#[test]
fn metadata_keeps_original_member_flags_and_callback_definition_flags() {
    let source = "[LegacyTreatNonObjectAsNull] callback F=undefined (); interface mixin M { [LegacyLenientThis,LegacyUnforgeable] attribute long value; }; interface I {}; I includes M;";
    let i = index::build(&[source]).unwrap();
    let m = members::build(&i).unwrap();
    let t = super::super::build(&i, &m).unwrap();
    assert!(
        t.legacy_definition(i.find("F").unwrap())
            .unwrap()
            .contains(LegacyFlags::TREAT_NON_OBJECT_AS_NULL)
    );
    let at = &m.members(i.find_mixin("M").unwrap()).unwrap()[0].location;
    let flags = t.legacy_member(at).unwrap();
    assert!(flags.contains(LegacyFlags::LENIENT_THIS));
    assert!(flags.contains(LegacyFlags::UNFORGEABLE));
    assert_eq!(t.legacy_members.len(), 1);
}
#[test]
fn diagnostics_keep_namespace_and_shadowing_mixin_source_positions() {
    let api = "[LegacyNamespace=Missing] interface I {};";
    let e = check(&["namespace NS {};", api]).unwrap_err();
    let at = e.location.unwrap();
    assert_eq!(e.kind, ErrorKind::LegacyNamespaceTarget);
    assert_eq!(at.source, 1);
    assert_eq!(&api[at.span], "LegacyNamespace=Missing");
    let api = "interface mixin M { undefined value(); };";
    let e=check(&["interface A { [LegacyUnforgeable] attribute long value; }; interface B : A {}; B includes M;",api]).unwrap_err();
    let at = e.location.unwrap();
    assert_eq!(e.kind, ErrorKind::LegacyShadow);
    assert_eq!(at.source, 1);
    assert_eq!(&api[at.span], "value");
}
#[test]
fn previous_global_callback_and_special_diagnostics_keep_priority() {
    invalid(
        "[Global=Window,LegacyOverrideBuiltIns] interface I {};",
        ErrorKind::GlobalLegacyOverride,
    );
    invalid(
        "[LegacyTreatNonObjectAsNull=Value] callback F=undefined (); typedef (F or long) U;",
        ErrorKind::InvalidCallbackAttribute,
    );
    invalid(
        "[LegacyOverrideBuiltIns] interface I { getter long (long key); };",
        ErrorKind::SpecialOperationKey,
    );
}
#[test]
fn exact_legacy_budget_one_below_and_external_cancel_are_host_conditions() {
    let i = index::build(&[
        "interface A { [LegacyUnforgeable] attribute long value; }; interface B {};",
    ])
    .unwrap();
    let m = members::build(&i).unwrap();
    let b = Budget::new(u64::MAX);
    super::super::build_within(&i, &m, Limits::default(), &b).unwrap();
    let cost = u64::MAX - b.remaining();
    let exact = Budget::new(cost);
    super::super::build_within(&i, &m, Limits::default(), &exact).unwrap();
    assert_eq!(exact.remaining(), 0);
    assert_eq!(
        super::super::build_within(&i, &m, Limits::default(), &Budget::new(cost - 1))
            .unwrap_err()
            .kind,
        ErrorKind::Exhausted(Exhausted::Steps)
    );
    let c = Cancel::new();
    c.cancel();
    assert_eq!(
        super::super::build_within(
            &i,
            &m,
            Limits::default(),
            &Budget::with_cancel(DEFAULT_STEPS, c)
        )
        .unwrap_err()
        .kind,
        ErrorKind::Exhausted(Exhausted::Cancelled)
    );
}
#[test]
fn legacy_pair_limit_bounds_distinct_owner_relationships() {
    let s = "interface mixin M { [LegacyUnforgeable] attribute long a; [LegacyUnforgeable] attribute long b; }; interface I {}; I includes M;";
    let i = index::build(&[s]).unwrap();
    let m = members::build(&i).unwrap();
    super::super::build_within(
        &i,
        &m,
        Limits {
            legacy_pairs: 1,
            ..Limits::default()
        },
        &Budget::new(DEFAULT_STEPS),
    )
    .unwrap();
    assert_eq!(
        super::super::build_within(
            &i,
            &m,
            Limits {
                legacy_pairs: 0,
                ..Limits::default()
            },
            &Budget::new(DEFAULT_STEPS)
        )
        .unwrap_err()
        .kind,
        ErrorKind::Limit(Limit::LegacyPairs)
    );
}
#[test]
fn shared_unforgeable_mixin_uses_one_relation_pair_for_two_thousand_hosts() {
    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(|| {
            let mut s = String::from("interface mixin M {");
            for n in 0..1000 {
                s.push_str(&format!("[LegacyUnforgeable] attribute long v{n};"));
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
            let t = super::super::build_within(
                &i,
                &m,
                Limits {
                    legacy_pairs: 1,
                    ..Limits::default()
                },
                &Budget::new(1_500_000),
            )
            .unwrap();
            assert_eq!(t.legacy_members.len(), 1000);
        })
        .unwrap()
        .join()
        .unwrap();
}
#[test]
fn deep_unenumerable_inheritance_propagates_once_on_a_small_stack() {
    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(|| {
            let mut s = String::from(
                "[LegacyUnenumerableNamedProperties] interface I0 { getter any (DOMString key); };",
            );
            for n in 1..5000 {
                s.push_str(&format!("interface I{n} : I{} {{}};", n - 1));
            }
            let i = index::build(&[&s]).unwrap();
            let m = members::build(&i).unwrap();
            let t = super::super::build_within(&i, &m, Limits::default(), &Budget::new(1_500_000))
                .unwrap();
            assert!(t.legacy_unenumerable_named_properties(i.find("I4999").unwrap()));
            assert_eq!(t.legacy_unenumerable.len(), 5000);
        })
        .unwrap()
        .join()
        .unwrap();
}
