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
fn simple_forwarding_aliases_and_partials_are_valid() {
    check(&["partial interface Value { attribute DOMString text; }; typedef [Tag] Value Alias; interface I { [PutForwards=text] readonly attribute Alias value; }; interface Value {};"]).unwrap();
}
#[test]
fn targets_are_found_through_inheritance_and_included_mixins() {
    check(&["interface Base { attribute DOMString text; }; interface Value : Base {}; interface I { [PutForwards=text] readonly attribute Value value; }; interface mixin M { attribute long count; }; Value includes M; partial interface I { [PutForwards=count] readonly attribute Value other; };"]).unwrap();
}
#[test]
fn inherited_source_and_shared_mixins_have_declaration_based_successors() {
    check(&["interface Value { attribute long text; }; interface Base { [PutForwards=text] readonly attribute Value value; }; interface A : Base {}; interface B : Base {}; interface mixin M { [PutForwards=text] readonly attribute Value other; }; A includes M; B includes M;"]).unwrap();
}
#[test]
fn terminal_readonly_and_static_attributes_are_not_given_extra_writability_rules() {
    check(&["interface Value { readonly attribute long fixed; static attribute long shared; }; interface I { [PutForwards=fixed] readonly attribute Value first; [PutForwards=shared] readonly attribute Value second; };"]).unwrap();
}
#[test]
fn identifier_argument_is_required_and_has_exact_three_token_form() {
    for form in [
        "PutForwards",
        "PutForwards()",
        "PutForwards=\"text\"",
        "PutForwards=*",
        "PutForwards=(text)",
        "PutForwards=text()",
        "PutForwards=long",
    ] {
        invalid(
            &format!(
                "interface Value {{ attribute long text; }}; interface I {{ [{form}] readonly attribute Value value; }};"
            ),
            ErrorKind::ForwardForm,
        );
    }
}
#[test]
fn repeated_equal_arguments_are_idempotent_but_different_arguments_are_ambiguous() {
    check(&["interface Value { attribute long text; }; interface I { [PutForwards=text,PutForwards=text] readonly attribute Value value; };"]).unwrap();
    invalid(
        "interface Value { attribute long text; attribute long other; }; interface I { [PutForwards=text,PutForwards=other] readonly attribute Value value; };",
        ErrorKind::ForwardDuplicate,
    );
}
#[test]
fn only_regular_readonly_interface_or_mixin_attributes_are_sources() {
    for source in [
        "interface Value { attribute long text; }; interface I { [PutForwards=text] static readonly attribute Value value; };",
        "interface Value { attribute long text; }; namespace N { [PutForwards=text] readonly attribute Value value; };",
        "interface Value { attribute long text; }; interface I { [PutForwards=text] Value run(); };",
    ] {
        invalid(source, ErrorKind::ForwardPlacement);
    }
    invalid(
        "interface Value { attribute long text; }; interface I { [PutForwards=text] attribute Value value; };",
        ErrorKind::ForwardReadonly,
    );
}
#[test]
fn misplaced_type_argument_dictionary_definition_and_include_attributes_are_rejected() {
    for source in [
        "[PutForwards=text] interface I {};",
        "typedef [PutForwards=text] object Value;",
        "interface I { undefined run([PutForwards=text] object value); };",
        "dictionary D { [PutForwards=text] object value; };",
        "interface I {}; interface mixin M {}; [PutForwards=text] I includes M;",
    ] {
        invalid(source, ErrorKind::ForwardPlacement);
    }
}
#[test]
fn source_type_must_be_non_nullable_ordinary_interface() {
    for ty in [
        "Value?",
        "object",
        "long",
        "C",
        "F",
        "FrozenArray<long>",
        "(Value or DOMString)",
    ] {
        invalid(
            &format!(
                "interface Value {{ attribute long text; }}; callback interface C {{ undefined run(); }}; callback F=undefined (); interface I {{ [PutForwards=text] readonly attribute {ty} value; }};"
            ),
            ErrorKind::ForwardType,
        );
    }
}
#[test]
fn missing_targets_operations_and_constants_are_not_attributes() {
    for body in ["", "undefined text();", "const long text=1;"] {
        invalid(
            &format!(
                "interface Value {{ {body} }}; interface I {{ [PutForwards=text] readonly attribute Value value; }};"
            ),
            ErrorKind::ForwardTarget,
        );
    }
}
#[test]
fn nearest_declarations_shadow_inherited_targets() {
    invalid(
        "interface Base { attribute long text; }; interface Value : Base { undefined text(); }; interface I { [PutForwards=text] readonly attribute Value value; };",
        ErrorKind::ForwardTarget,
    );
    check(&["interface Base { undefined text(); }; interface Value : Base { attribute long text; }; interface I { [PutForwards=text] readonly attribute Value value; };"]).unwrap();
}
#[test]
fn declaration_identifiers_are_unescaped_for_target_name_lookup() {
    check(&["interface Value { attribute long _text; }; interface I { [PutForwards=text] readonly attribute Value value; };"]).unwrap();
}
#[test]
fn self_and_mutual_forwarding_cycles_are_rejected() {
    for source in [
        "interface I { [PutForwards=value] readonly attribute I value; };",
        "interface A { [PutForwards=value] readonly attribute B value; }; interface B { [PutForwards=value] readonly attribute A value; };",
    ] {
        invalid(source, ErrorKind::ForwardCycle);
    }
}
#[test]
fn cycles_through_mixin_hosts_and_inherited_declarations_are_rejected() {
    invalid(
        "interface mixin M { [PutForwards=value] readonly attribute B value; }; interface A {}; A includes M; interface B { [PutForwards=value] readonly attribute A value; };",
        ErrorKind::ForwardCycle,
    );
    invalid(
        "interface Base { [PutForwards=value] readonly attribute Child value; }; interface Child : Base {};",
        ErrorKind::ForwardCycle,
    );
}
#[test]
fn shared_acyclic_tails_do_not_look_like_cycles() {
    check(&["interface Leaf { attribute long text; }; interface Middle { [PutForwards=text] readonly attribute Leaf value; }; interface I { [PutForwards=value] readonly attribute Middle first; [PutForwards=value] readonly attribute Middle second; };"]).unwrap();
}
#[test]
fn prior_conflict_and_promise_diagnostics_keep_priority() {
    invalid(
        "interface I { [Replaceable,PutForwards=text] readonly attribute object value; };",
        ErrorKind::MemberAttributeConflict,
    );
    invalid(
        "interface I { [PutForwards=text] readonly attribute Promise<long> value; };",
        ErrorKind::MemberAttributePromise,
    );
}
#[test]
fn opaque_attributes_do_not_introduce_forwarding_edges() {
    check(&["interface I { [Custom=(PutForwards=value),putForwards=value] readonly attribute object value; };"]).unwrap();
}
#[test]
fn cross_file_failures_use_real_annotation_or_type_locations() {
    for (api, base, kind, token) in [
        (
            "interface I { [PutForwards=missing] readonly attribute Value value; };",
            "interface Value {};",
            ErrorKind::ForwardTarget,
            "PutForwards=missing",
        ),
        (
            "interface I { [PutForwards=text] readonly attribute Value value; };",
            "typedef object? Value;",
            ErrorKind::ForwardType,
            "Value",
        ),
    ] {
        let sources = [api, base];
        let e = check(&sources).unwrap_err();
        assert_eq!(e.kind, kind);
        let at = e.location.unwrap();
        assert_eq!(at.source, 0);
        assert!(sources[0][at.span].trim().starts_with(token));
    }
}
#[test]
fn lookup_quota_is_lazy_and_includes_pending_ancestor_entries() {
    let i = index::build(&["interface Empty {};"]).unwrap();
    let m = members::build(&i).unwrap();
    super::super::build_within(
        &i,
        &m,
        Limits {
            forward_lookups: 0,
            ..Limits::default()
        },
        &Budget::unlimited(),
    )
    .unwrap();
    let s = "interface Base { attribute long text; }; interface Value : Base {}; interface I { [PutForwards=text] readonly attribute Value value; };";
    let i = index::build(&[s]).unwrap();
    let m = members::build(&i).unwrap();
    for n in 0..2 {
        assert_eq!(
            super::super::build_within(
                &i,
                &m,
                Limits {
                    forward_lookups: n,
                    ..Limits::default()
                },
                &Budget::unlimited()
            )
            .unwrap_err()
            .kind,
            ErrorKind::Limit(Limit::ForwardLookups)
        );
    }
    super::super::build_within(
        &i,
        &m,
        Limits {
            forward_lookups: 2,
            ..Limits::default()
        },
        &Budget::unlimited(),
    )
    .unwrap();
}
#[test]
fn exact_budget_and_external_cancel_remain_host_failures() {
    let s = "interface Value { attribute long text; }; interface I { [PutForwards=text] readonly attribute Value value; };";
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
fn three_thousand_forwarding_links_fit_small_stack_without_recursive_drop() {
    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(|| {
            let mut s = String::new();
            for n in 0..3000 {
                s.push_str(&format!(
                    "interface I{n} {{ [PutForwards=value] readonly attribute I{} value; }}; ",
                    n + 1
                ));
            }
            s.push_str("interface I3000 { attribute long value; };");
            let i = index::build(&[&s]).unwrap();
            let m = members::build(&i).unwrap();
            super::super::build_within(&i, &m, Limits::default(), &Budget::new(2_000_000)).unwrap();
        })
        .unwrap()
        .join()
        .unwrap();
}
#[test]
fn shared_ancestor_lookups_are_memoized_once_per_name() {
    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(|| {
            let mut s = String::from("interface I0 { attribute long text; }; ");
            for n in 1..2000 {
                s.push_str(&format!("interface I{n} : I{} {{}}; ", n - 1));
            }
            s.push_str("interface Host { ");
            for n in 0..2000 {
                s.push_str(&format!(
                    "[PutForwards=text] readonly attribute I{n} value{n}; "
                ));
            }
            s.push_str("};");
            let i = index::build(&[&s]).unwrap();
            let m = members::build(&i).unwrap();
            super::super::build_within(
                &i,
                &m,
                Limits {
                    forward_lookups: 2000,
                    ..Limits::default()
                },
                &Budget::new(2_000_000),
            )
            .unwrap();
        })
        .unwrap()
        .join()
        .unwrap();
}
