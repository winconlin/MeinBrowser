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
fn global_names_are_explicit_and_shared_across_distinct_interfaces() {
    let sources = [
        "[Global=(Dedicated,Worker)] interface DedicatedScope {};",
        "[Global=(Shared,Worker)] interface SharedScope {}; interface Other {};",
    ];
    let i = index::build(&sources).unwrap();
    let m = members::build(&i).unwrap();
    let t = super::super::build(&i, &m).unwrap();
    let worker = t.global_interfaces("Worker").unwrap();
    assert_eq!(worker.len(), 2);
    assert_eq!(
        t.globals().map(|(n, _)| n).collect::<Vec<_>>(),
        ["Dedicated", "Shared", "Worker"]
    );
    assert_eq!(t.global_interfaces("Dedicated"), Some(&worker[..1]));
    assert_eq!(t.global_interfaces("Shared"), Some(&worker[1..]));
    assert!(
        worker
            .iter()
            .all(|&id| i.definition(id).unwrap().kind == DefinitionKind::Interface)
    );
    assert!(t.global_interfaces("DedicatedScope").is_none());
    assert!(t.global_interfaces("Other").is_none());
    assert!(t.global_interfaces("Window").is_none());
}
#[test]
fn repeated_names_and_annotations_contribute_idempotently() {
    let t = check(&["[Global=(Worker,Worker),Global=Shared] interface Scope {}; [Global=Worker] partial interface Scope { getter any (DOMString key); };"]).unwrap();
    assert_eq!(t.globals().len(), 2);
    assert_eq!(t.global_interfaces("Worker").unwrap().len(), 1);
    assert_eq!(t.global_interfaces("Worker"), t.global_interfaces("Shared"));
}
#[test]
fn global_name_tokens_remain_literal_and_case_sensitive() {
    let t = check(&["[Global=Worker] interface A {}; [Global=_Worker] interface B {}; [Global=worker] interface C {};"]).unwrap();
    assert_eq!(t.globals().len(), 3);
    assert_ne!(
        t.global_interfaces("Worker"),
        t.global_interfaces("_Worker")
    );
    assert_ne!(t.global_interfaces("Worker"), t.global_interfaces("worker"));
}
#[test]
fn identifier_lists_allow_comments_and_singletons() {
    check(&["[Global /* a */ = /* b */ (Worker /* c */)] interface Scope {};"]).unwrap();
}
#[test]
fn unsupported_global_forms_are_rejected() {
    for form in [
        "Global",
        "Global=*",
        "Global=()",
        "Global=\"Window\"",
        "Global()",
        "Global(Window)",
        "Global=Window()",
        "Global=(Window,)",
        "Global=(Window Window)",
        "Global=((Window))",
        "Global=(Window,*)",
        "Global=Window=Worker",
        "Global=long",
    ] {
        invalid(
            &format!("[{form}] interface Scope {{}};"),
            ErrorKind::GlobalForm,
        );
    }
}
#[test]
fn global_is_only_allowed_on_ordinary_interface_headers() {
    for source in [
        "[Global=Window] interface mixin M {};",
        "[Global=Window] callback interface C {};",
        "[Global=Window] namespace N {};",
        "[Global=Window] dictionary D {};",
        "[Global=Window] enum E {\"x\"};",
        "[Global=Window] typedef long Value;",
        "[Global=Window] callback F=undefined ();",
        "interface I { [Global=Window] attribute long value; };",
        "interface I { undefined run([Global=Window] long value); };",
        "typedef [Global=Window] long Value;",
        "interface I {}; interface mixin M {}; [Global=Window] I includes M;",
    ] {
        invalid(source, ErrorKind::GlobalPlacement);
    }
}
#[test]
fn unknown_attributes_do_not_create_globals_or_legacy_flags() {
    let t = check(&["[Custom=(Global,LegacyOverrideBuiltIns)] interface Parent {}; [Other=Global] partial interface Parent {}; [Global=Worker] interface Child : Parent {};"]).unwrap();
    assert_eq!(t.globals().len(), 1);
}
#[test]
fn partial_before_primary_can_define_the_named_getter_through_an_alias() {
    let t = check(&["[Global=Window] partial interface Scope { getter any (Key key); }; interface Scope { attribute long value; }; typedef [Custom] DOMString Key;"]).unwrap();
    assert_eq!(t.global_interfaces("Window").unwrap().len(), 1);
}
#[test]
fn every_annotated_partial_requires_its_own_named_getter() {
    for source in [
        "[Global=Window] partial interface I {}; interface I { getter any (DOMString key); };",
        "interface I {}; partial interface I { getter any (DOMString key); }; [Global=Window] partial interface I { attribute long value; };",
        "[Global=Window] interface I { getter any (DOMString key); }; [Global=Window] partial interface I {};",
    ] {
        invalid(source, ErrorKind::GlobalPartialGetter);
    }
}
#[test]
fn unannotated_partials_need_no_getter_and_primary_can_be_empty() {
    check(&["[Global=Worker] interface I {}; partial interface I { undefined run(); };"]).unwrap();
}
#[test]
fn constructors_are_forbidden_even_if_only_the_partial_declares_global() {
    for source in [
        "[Global=Window] interface I { constructor(); };",
        "interface I { constructor(); }; [Global=Window] partial interface I { getter any (DOMString key); };",
    ] {
        invalid(source, ErrorKind::GlobalMember);
    }
}
#[test]
fn named_and_indexed_setters_and_indexed_getters_are_forbidden() {
    for body in [
        "getter long (DOMString key); setter undefined (DOMString key, long value);",
        "readonly attribute unsigned long length; getter long (unsigned long key);",
        "readonly attribute unsigned long length; getter long (Key key); setter undefined (Key key, long value);",
    ] {
        invalid(
            &format!("typedef unsigned long Key; [Global=Window] interface I {{ {body} }};"),
            ErrorKind::GlobalMember,
        );
    }
}
#[test]
fn named_getters_and_deleters_are_allowed() {
    check(&["[Global=Window] interface I { getter any item(DOMString key); deleter boolean remove(DOMString key); };"]).unwrap();
}
#[test]
fn no_other_interface_can_inherit_a_primary_or_partial_global() {
    for source in [
        "[Global=Window] interface Parent {}; interface Child : Parent {};",
        "interface Parent {}; [Global=Window] partial interface Parent { getter any (DOMString key); }; interface Child : Parent {};",
    ] {
        invalid(source, ErrorKind::GlobalInheritance);
    }
}
#[test]
fn legacy_override_builtins_on_self_or_any_ancestor_is_forbidden() {
    for source in [
        "[Global=Window,LegacyOverrideBuiltIns] interface I {};",
        "[LegacyOverrideBuiltIns] interface A {}; interface B : A {}; [Global=Window] interface I : B {};",
        "interface A {}; [LegacyOverrideBuiltIns] partial interface A {}; [Global=Window] interface I : A {};",
    ] {
        invalid(source, ErrorKind::GlobalLegacyOverride);
    }
}
#[test]
fn inherited_members_are_not_members_of_the_global_interface() {
    check(&["interface Parent { constructor(); undefined run(); undefined run(long value); readonly attribute unsigned long length; getter long (unsigned long key); stringifier; }; [Global=Window] interface Child : Parent { undefined run(); stringifier; };"]).unwrap();
}
#[test]
fn own_overloads_and_regular_static_same_names_are_forbidden() {
    for body in [
        "undefined run(); undefined run(long value);",
        "undefined run(); static undefined run();",
        "static undefined run(); static undefined run(long value);",
        "undefined run(); undefined _run(long value);",
    ] {
        invalid(
            &format!("[Global=Window] interface I {{ {body} }};"),
            ErrorKind::GlobalDuplicateMember,
        );
    }
}
#[test]
fn mixin_overloads_are_only_rejected_for_a_global_host() {
    check(&["interface mixin M { undefined run(); undefined run(long value); }; interface I {}; I includes M;"]).unwrap();
    invalid(
        "interface mixin M { undefined run(); undefined run(long value); }; [Global=Window] interface I {}; I includes M;",
        ErrorKind::GlobalDuplicateMember,
    );
}
#[test]
fn static_host_operation_cannot_collide_with_regular_mixin_operation() {
    invalid(
        "interface mixin M { undefined run(); }; [Global=Window] interface I { static undefined run(); }; I includes M;",
        ErrorKind::GlobalDuplicateMember,
    );
    check(&["interface mixin M { undefined run(); }; interface I { static undefined run(); }; I includes M;"]).unwrap();
}
#[test]
fn existing_stringifier_collection_and_cross_fragment_checks_keep_priority() {
    for (body, kind) in [
        ("stringifier; stringifier;", ErrorKind::DuplicateStringifier),
        (
            "iterable<long>; setlike<long>;",
            ErrorKind::CollectionConflict,
        ),
    ] {
        invalid(&format!("[Global=Window] interface I {{ {body} }};"), kind);
    }
    let i = index::build(&["[Global=Window] interface I { undefined run(); }; partial interface I { undefined run(long value); };"]).unwrap();
    assert_eq!(
        members::build(&i).unwrap_err().kind,
        members::ErrorKind::CrossFragmentOverload
    );
}
#[test]
fn diagnostics_keep_the_offending_source_and_annotation_or_name() {
    let source = "[Global=Window] partial interface I {};";
    let e = check(&["interface I {};", source]).unwrap_err();
    let at = e.location.unwrap();
    assert_eq!(e.kind, ErrorKind::GlobalPartialGetter);
    assert_eq!(at.source, 1);
    assert_eq!(&source[at.span], "Global=Window");
    let source = "interface mixin M { undefined run(); undefined run(long value); };";
    let e = check(&[source, "[Global=Window] interface I {}; I includes M;"]).unwrap_err();
    let at = e.location.unwrap();
    assert_eq!(e.kind, ErrorKind::GlobalDuplicateMember);
    assert_eq!(at.source, 0);
    assert_eq!(&source[at.span], "run");
}
#[test]
fn exact_budget_and_external_cancel_are_host_conditions() {
    let i = index::build(&["interface mixin M { undefined run(); }; [Global=(Window,Worker)] interface I {}; I includes M;"]).unwrap();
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
    let cancel = Cancel::new();
    cancel.cancel();
    assert_eq!(
        super::super::build_within(
            &i,
            &m,
            Limits::default(),
            &Budget::with_cancel(100_000, cancel)
        )
        .unwrap_err()
        .kind,
        ErrorKind::Exhausted(Exhausted::Cancelled)
    );
}
#[test]
fn shared_mixin_members_are_not_expanded_for_each_global_host() {
    std::thread::Builder::new().stack_size(1 << 20).spawn(|| {
        let mut s = String::from("interface mixin M {");
        for n in 0..1000 { s.push_str(&format!("undefined run{n}();")); }
        s.push_str("};");
        for n in 0..2000 { s.push_str(&format!("[Global=Worker] interface I{n} {{ static undefined own{n}(); }}; I{n} includes M;")); }
        let i = index::build(&[&s]).unwrap();
        let m = members::build_within(&i, members::Limits { records: 200_000, visits: 3_000_000 }, &Budget::new(20_000_000)).unwrap();
        let t = super::super::build_within(&i, &m, Limits::default(), &Budget::new(1_500_000)).unwrap();
        assert_eq!(t.global_interfaces("Worker").unwrap().len(), 2000);
    }).unwrap().join().unwrap();
}
#[test]
fn deep_shared_non_global_ancestors_fit_a_small_stack_and_quota() {
    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(|| {
            let mut s = String::from("interface I0 {};");
            for n in 1..5000 {
                s.push_str(&format!("interface I{n} : I{} {{}};", n - 1));
            }
            for n in 0..1000 {
                s.push_str(&format!("[Global=Worker] interface G{n} : I4999 {{}};"));
            }
            let i = index::build(&[&s]).unwrap();
            let m = members::build(&i).unwrap();
            let t = super::super::build_within(&i, &m, Limits::default(), &Budget::new(1_500_000))
                .unwrap();
            assert_eq!(t.global_interfaces("Worker").unwrap().len(), 1000);
        })
        .unwrap()
        .join()
        .unwrap();
}
