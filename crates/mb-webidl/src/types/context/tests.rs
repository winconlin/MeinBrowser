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
fn both_conditions_allow_supported_definition_kinds_and_partials() {
    for flag in ["SecureContext", "CrossOriginIsolated"] {
        check(&[&format!("[{flag}] interface I {{}}; [{flag}] partial interface I {{ attribute long value; }}; [{flag}] interface mixin M {{}}; [{flag}] partial interface mixin M {{ undefined run(); }}; [{flag}] namespace N {{}}; [{flag}] partial namespace N {{ undefined run(); }}; [{flag}] callback interface C {{ undefined call(); }};")]).unwrap();
    }
}
#[test]
fn markers_allow_interface_mixin_and_namespace_members_including_constructors() {
    for flag in ["SecureContext", "CrossOriginIsolated"] {
        check(&[&format!("interface I {{ [{flag}] constructor(); [{flag}] attribute long value; [{flag}] static undefined run(); [{flag}] const long answer=1; }}; interface mixin M {{ [{flag}] undefined other(); }}; I includes M; namespace N {{ [{flag}] undefined call(); }};")]).unwrap();
    }
}
#[test]
fn dictionary_enum_typedef_callback_and_argument_positions_are_invalid() {
    for flag in ["SecureContext", "CrossOriginIsolated"] {
        for source in [
            format!("[{flag}] dictionary D {{}};"),
            format!("[{flag}] enum E {{\"x\"}};"),
            format!("[{flag}] typedef long Value;"),
            format!("[{flag}] callback F=undefined ();"),
            format!("typedef [{flag}] long Value;"),
            format!("interface I {{ undefined run([{flag}] long value); }};"),
            format!("dictionary D {{ [{flag}] long value; }};"),
        ] {
            invalid(&source, ErrorKind::ContextAttributePlacement);
        }
    }
}
#[test]
fn callback_interface_header_is_allowed_but_callback_members_are_not() {
    for flag in ["SecureContext", "CrossOriginIsolated"] {
        invalid(
            &format!("callback interface C {{ [{flag}] undefined run(); }};"),
            ErrorKind::ContextAttributePlacement,
        );
    }
}
#[test]
fn all_three_names_require_bare_flags_and_equal_duplicates_are_idempotent() {
    for name in ["SecureContext", "CrossOriginIsolated", "Unscopable"] {
        for suffix in ["=Window", "()", "(long value)", "=(Window,Worker)", "=*"] {
            invalid(
                &format!("interface I {{ [{name}{suffix}] undefined run(); }};"),
                ErrorKind::ContextAttributeForm,
            );
        }
    }
    check(&["interface I { [SecureContext,SecureContext] undefined run(); [Unscopable,Unscopable] attribute long value; };"]).unwrap();
}
#[test]
fn duplicate_member_and_containing_definition_markers_are_rejected() {
    for flag in ["SecureContext", "CrossOriginIsolated"] {
        for source in [
            format!("[{flag}] interface I {{ [{flag}] undefined run(); }};"),
            format!("[{flag}] interface mixin M {{ [{flag}] attribute long value; }};"),
            format!("[{flag}] namespace N {{ [{flag}] undefined run(); }};"),
            format!(
                "interface I {{}}; [{flag}] partial interface I {{ [{flag}] undefined run(); }};"
            ),
            format!(
                "[{flag}] interface I {{}}; partial interface I {{ [{flag}] undefined run(); }};"
            ),
        ] {
            invalid(&source, ErrorKind::ContextAttributeRedundant);
        }
    }
}
#[test]
fn repeated_partial_header_markers_are_allowed_and_primary_may_follow_partial() {
    check(&["[SecureContext] partial interface I { undefined run(); }; [SecureContext] interface I {}; [CrossOriginIsolated] partial namespace N { undefined run(); }; [CrossOriginIsolated] namespace N {};"]).unwrap();
}
#[test]
fn children_must_explicitly_keep_each_parent_condition() {
    for flag in ["SecureContext", "CrossOriginIsolated"] {
        invalid(
            &format!("[{flag}] interface Parent {{}}; interface Child : Parent {{}};"),
            ErrorKind::ContextAttributeInheritance,
        );
        check(&[&format!(
            "[{flag}] interface Child : Parent {{}}; [{flag}] interface Parent {{}};"
        )])
        .unwrap();
    }
}
#[test]
fn partial_child_marker_does_not_replace_a_missing_primary_marker() {
    invalid(
        "[SecureContext] interface Parent {}; interface Child : Parent {}; [SecureContext] partial interface Child {};",
        ErrorKind::ContextAttributeInheritance,
    );
}
#[test]
fn secure_context_cannot_be_directly_specified_under_isolated_conditions() {
    for source in [
        "[SecureContext,CrossOriginIsolated] interface I {};",
        "[CrossOriginIsolated] interface I { [SecureContext] undefined run(); };",
        "interface I {}; [SecureContext,CrossOriginIsolated] partial interface I {};",
        "[CrossOriginIsolated] namespace N {}; [SecureContext] partial namespace N { undefined run(); };",
    ] {
        invalid(source, ErrorKind::ContextAttributeConflict);
    }
}
#[test]
fn isolated_member_can_further_restrict_secure_containing_definition() {
    check(&["[SecureContext] interface I { [CrossOriginIsolated] undefined run(); }; [SecureContext] namespace N {}; [CrossOriginIsolated] partial namespace N { undefined run(); };"]).unwrap();
}
#[test]
fn overload_conditions_must_be_explicitly_uniform_for_regular_and_static_groups() {
    for flag in ["SecureContext", "CrossOriginIsolated"] {
        invalid(
            &format!(
                "interface I {{ [{flag}] undefined run(long value); undefined run(DOMString value); }};"
            ),
            ErrorKind::ContextAttributeOverload,
        );
        check(&[&format!("interface I {{ [{flag}] undefined run(long value); [{flag}] undefined run(DOMString value); static undefined run(boolean value); }};")]).unwrap();
    }
}
#[test]
fn namespace_overloads_across_fragments_keep_marker_uniformity() {
    invalid(
        "namespace N { [SecureContext] undefined run(long value); }; partial namespace N { undefined run(DOMString value); };",
        ErrorKind::ContextAttributeOverload,
    );
    check(&["namespace N { [SecureContext] undefined run(long value); }; partial namespace N { [SecureContext] undefined run(DOMString value); };"]).unwrap();
}
#[test]
fn fragment_conditions_are_not_silently_converted_into_member_annotations() {
    check(&["namespace N { undefined run(long value); }; [SecureContext] partial namespace N { undefined run(DOMString value); };"]).unwrap();
}
#[test]
fn mixin_member_secure_marker_conflicts_with_an_isolated_host_without_mutating_siblings() {
    invalid(
        "interface mixin M { [SecureContext] undefined run(); }; interface Plain {}; [CrossOriginIsolated] interface Isolated {}; Plain includes M; Isolated includes M;",
        ErrorKind::ContextAttributeConflict,
    );
    check(&["interface mixin M { [SecureContext] undefined run(); }; interface Plain {}; [SecureContext] interface Secure {}; Plain includes M; Secure includes M;"]).unwrap();
}
#[test]
fn mixin_header_secure_condition_remains_a_template_for_different_hosts() {
    check(&["[SecureContext] interface mixin M { undefined run(); }; interface Plain {}; [CrossOriginIsolated] interface Isolated {}; Plain includes M; Isolated includes M;"]).unwrap();
}
#[test]
fn unscopable_allows_regular_attributes_named_operations_and_named_special_getters() {
    check(&["interface I { [Unscopable] attribute long value; [Unscopable] undefined run(); [Unscopable] getter long item(DOMString key); }; interface mixin M { [Unscopable] readonly attribute long other; }; I includes M; callback interface C { [Unscopable] undefined call(); }; namespace N { [Unscopable] undefined run(); };"]).unwrap();
}
#[test]
fn unscopable_rejects_static_namespace_attributes_anonymous_getters_and_other_positions() {
    for source in [
        "interface I { [Unscopable] static undefined run(); };",
        "interface I { [Unscopable] static attribute long value; };",
        "namespace N { [Unscopable] readonly attribute long value; };",
        "interface I { [Unscopable] getter long (DOMString key); };",
        "[Unscopable] interface I {};",
        "interface I { [Unscopable] constructor(); };",
        "interface I { [Unscopable] const long value=1; };",
    ] {
        invalid(source, ErrorKind::ContextAttributePlacement);
    }
}
#[test]
fn unscopable_does_not_require_overload_uniformity() {
    check(&[
        "interface I { [Unscopable] undefined run(long value); undefined run(DOMString value); };",
    ])
    .unwrap();
}
#[test]
fn opaque_contents_and_unrelated_definition_names_do_not_create_conditions() {
    check(&["[Custom=(SecureContext,CrossOriginIsolated)] interface I { [secureContext,_SecureContext,Other=Unscopable] undefined run(); }; interface SecureContext {};"]).unwrap();
}
#[test]
fn cross_file_diagnostics_preserve_real_header_and_member_locations() {
    let sources = [
        "[SecureContext] interface Parent {};",
        "interface Child : Parent {};",
    ];
    let e = check(&sources).unwrap_err();
    assert_eq!(e.kind, ErrorKind::ContextAttributeInheritance);
    assert_eq!(e.location.unwrap().source, 1);
    let sources = [
        "[CrossOriginIsolated] interface I {};",
        "partial interface I { [SecureContext] undefined run(); };",
    ];
    let e = check(&sources).unwrap_err();
    assert_eq!(e.kind, ErrorKind::ContextAttributeConflict);
    let at = e.location.unwrap();
    assert_eq!(at.source, 1);
    assert_eq!(sources[1][at.span].trim(), "SecureContext");
}
#[test]
fn exact_budget_and_cancel_remain_host_failures() {
    let s = "[SecureContext] interface Base {}; [SecureContext] interface Child : Base {}; interface mixin M { [Unscopable] undefined run(); }; Child includes M;";
    let i = index::build(&[s]).unwrap();
    let m = members::build(&i).unwrap();
    let b = Budget::unlimited();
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
        super::super::build_within(&i, &m, Limits::default(), &Budget::with_cancel(100_000, c))
            .unwrap_err()
            .kind,
        ErrorKind::Exhausted(Exhausted::Cancelled)
    );
}
#[test]
fn thousands_of_headers_and_hosts_do_not_expand_mixin_members() {
    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(|| {
            let mut s = String::from("interface mixin M { ");
            for n in 0..1000 {
                s.push_str(&format!("[SecureContext] undefined run{n}(); "));
            }
            s.push_str("};");
            for n in 0..2000 {
                s.push_str(&format!("interface I{n} {{}}; I{n} includes M; "));
            }
            let i = index::build(&[&s]).unwrap();
            let m = members::build_within(
                &i,
                crate::members::Limits {
                    records: 200_000,
                    visits: 3_000_000,
                },
                &Budget::new(20_000_000),
            )
            .unwrap();
            super::super::build_within(&i, &m, Limits::default(), &Budget::new(1_500_000)).unwrap();
        })
        .unwrap()
        .join()
        .unwrap();
}
#[test]
fn five_thousand_explicit_parent_conditions_fit_a_small_stack_and_shared_quota() {
    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(|| {
            let mut s = String::from("[SecureContext] interface I0 {}; ");
            for n in 1..5000 {
                s.push_str(&format!(
                    "[SecureContext] interface I{n} : I{} {{}}; ",
                    n - 1
                ));
            }
            let i = index::build(&[&s]).unwrap();
            let m = members::build(&i).unwrap();
            super::super::build_within(&i, &m, Limits::default(), &Budget::new(1_500_000)).unwrap();
        })
        .unwrap()
        .join()
        .unwrap();
}
