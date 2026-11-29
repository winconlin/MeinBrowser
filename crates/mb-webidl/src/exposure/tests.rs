use super::*;
use crate::{index, members, types};
const GLOBALS: &str =
    "[Global=Window,Exposed=*] interface Win {}; [Global=Worker,Exposed=*] interface Work {};";
fn check(sources: &[&str]) -> Result<Exposure, Error> {
    let i = index::build(sources).expect("syntax/names");
    let m = members::build(&i).expect("members");
    let t = types::build(&i, &m).expect("types");
    build(&i, &m, &t)
}
fn with(source: &str, f: impl FnOnce(&Index<'_>, &Members<'_>, &Exposure)) {
    let s = format!("{GLOBALS}{source}");
    let i = index::build(&[&s]).unwrap();
    let m = members::build(&i).unwrap();
    let t = types::build(&i, &m).unwrap();
    let e = build(&i, &m, &t).unwrap();
    f(&i, &m, &e);
}
fn invalid(source: &str, kind: ErrorKind) {
    let s = format!("{GLOBALS}{source}");
    let e = check(&[&s]).unwrap_err();
    assert_eq!(e.kind, kind, "{source}");
    assert!(s.get(e.location.unwrap().span).is_some());
}
fn names(view: View<'_>) -> Vec<&str> {
    view.names().expect("finite").collect()
}
#[test]
fn ordinary_interfaces_and_namespaces_require_primary_exposed() {
    for source in [
        "interface I {};",
        "namespace N {};",
        "interface I {}; [Exposed=Window] partial interface I {};",
    ] {
        invalid(source, ErrorKind::Missing);
    }
}
#[test]
fn callback_interfaces_only_require_exposed_if_they_declare_constants() {
    check(&["callback interface C { undefined run(); }; callback F=undefined (); dictionary D {}; typedef long Value; enum E {\"x\"};"]).unwrap();
    invalid(
        "callback interface C { const long value=1; };",
        ErrorKind::Missing,
    );
    with(
        "[Exposed=Window] callback interface C { const long value=1; undefined run(); };",
        |i, _, e| {
            assert_eq!(
                names(e.own_definition(i.find("C").unwrap()).unwrap()),
                ["Window"]
            )
        },
    );
}
#[test]
fn wildcard_needs_no_implicit_global_definitions() {
    let e = check(&["[Exposed=*] interface I {}; [Exposed=*] namespace N {};"]).unwrap();
    assert!(e.definitions.values().all(|&id| e.view(id, None).is_all()));
    assert!(
        e.definitions
            .values()
            .all(|&id| !e.view(id, None).contains_global_name("Unknown"))
    );
}
#[test]
fn finite_sets_are_sorted_and_order_independent() {
    with(
        "[Exposed=(Worker,Window),Exposed=(Window,Worker)] interface I {};",
        |i, _, e| {
            let v = e.own_definition(i.find("I").unwrap()).unwrap();
            assert_eq!(names(v), ["Window", "Worker"]);
            assert!(v.contains_global_name("Window"));
            assert!(!v.contains_global_name("window"));
            assert!(!v.is_all());
        },
    );
}
#[test]
fn every_named_global_is_resolved_and_literal() {
    for source in [
        "[Exposed=Missing] interface I {};",
        "[Exposed=_Window] interface I {};",
        "[Exposed=window] interface I {};",
    ] {
        invalid(source, ErrorKind::UnknownGlobal);
    }
    check(&["[Global=_Window,Exposed=_Window] interface I {};"]).unwrap();
}
#[test]
fn shared_global_names_are_accepted_but_duplicate_list_items_are_not() {
    check(&["[Global=Worker,Exposed=*] interface A {}; [Global=Worker,Exposed=*] interface B {}; [Exposed=Worker] interface I {};"]).unwrap();
    invalid(
        "[Exposed=(Window,Window)] interface I {};",
        ErrorKind::DuplicateName,
    );
}
#[test]
fn unsupported_forms_and_conflicting_repeat_annotations_are_rejected() {
    for form in [
        "Exposed",
        "Exposed()",
        "Exposed=()",
        "Exposed=\"Window\"",
        "Exposed=(Window,*)",
        "Exposed=(Window,)",
        "Exposed=Window()",
        "Exposed=((Window))",
        "Exposed=long",
    ] {
        invalid(&format!("[{form}] interface I {{}};"), ErrorKind::Form);
    }
    invalid(
        "[Exposed=Window,Exposed=Worker] interface I {};",
        ErrorKind::ConflictingAttributes,
    );
    with("[Exposed=*,Exposed=*] interface I {};", |i, _, e| {
        assert!(e.own_definition(i.find("I").unwrap()).unwrap().is_all())
    });
}
#[test]
fn unsupported_definition_member_argument_type_and_include_positions_are_rejected() {
    for source in [
        "[Exposed=Window] dictionary D {};",
        "[Exposed=Window] typedef long Value;",
        "[Exposed=Window] callback F=undefined ();",
        "[Exposed=Window] enum E {\"x\"};",
        "typedef [Exposed=Window] long Value;",
        "[Exposed=*] interface I { undefined run([Exposed=Window] long value); };",
        "[Exposed=*] callback interface C { [Exposed=Window] undefined run(); };",
        "[Exposed=*] interface I {}; interface mixin M {}; [Exposed=Window] I includes M;",
    ] {
        invalid(source, ErrorKind::Placement);
    }
}
#[test]
fn opaque_attribute_arguments_do_not_create_exposed_annotations() {
    check(&["[Exposed=*,Custom=(Exposed)] interface I { [Other=Exposed] undefined run(); }; [Custom=(Exposed)] interface mixin M {};"]).unwrap();
}
#[test]
fn partials_before_primary_and_member_annotations_override_the_base() {
    with(
        "[Exposed=Window] partial interface I { undefined partialRun(); }; [Exposed=(Window,Worker)] interface I { [Exposed=Worker] undefined ownRun(); undefined inherited(); };",
        |i, m, e| {
            let own = m.members(i.find("I").unwrap()).unwrap();
            for member in own {
                let expected = match member.identifier.as_ref().unwrap().name {
                    "partialRun" => vec!["Window"],
                    "ownRun" => vec!["Worker"],
                    _ => vec!["Window", "Worker"],
                };
                assert_eq!(names(e.member(&member.location, None).unwrap()), expected);
            }
        },
    );
}
#[test]
fn primary_and_member_can_both_be_annotated_but_partial_and_member_cannot() {
    with(
        "[Exposed=Window] interface I { [Exposed=Window] undefined run(); };",
        |_, _, _| {},
    );
    invalid(
        "[Exposed=*] interface I {}; [Exposed=Window] partial interface I { [Exposed=Window] undefined run(); };",
        ErrorKind::Redundant,
    );
    invalid(
        "[Exposed=*] namespace N {}; [Exposed=Window] partial namespace N { [Exposed=Window] undefined run(); };",
        ErrorKind::Redundant,
    );
    invalid(
        "interface mixin M {}; [Exposed=Window] partial interface mixin M { [Exposed=Window] undefined run(); };",
        ErrorKind::Redundant,
    );
}
#[test]
fn partial_and_member_subsets_enforce_wildcard_direction() {
    for source in [
        "[Exposed=Window] interface I {}; [Exposed=*] partial interface I {};",
        "[Exposed=Window] interface I { [Exposed=Worker] undefined run(); };",
        "[Exposed=Window] namespace N {}; [Exposed=Worker] partial namespace N {};",
        "[Exposed=Window] namespace N { [Exposed=*] undefined run(); };",
    ] {
        invalid(source, ErrorKind::Subset);
    }
    with(
        "[Exposed=*] namespace N { [Exposed=(Window,Worker)] undefined run(); };",
        |_, _, _| {},
    );
}
#[test]
fn inheritance_compares_primary_sets_and_direct_parent_edges() {
    invalid(
        "[Exposed=Window] interface A {}; [Exposed=Worker] interface B : A {};",
        ErrorKind::Inheritance,
    );
    invalid(
        "[Exposed=Window] interface A {}; [Exposed=*] interface B : A {};",
        ErrorKind::Inheritance,
    );
    with(
        "[Exposed=*] interface A {}; [Exposed=(Window,Worker)] interface B : A {}; [Exposed=Window] interface C : B {};",
        |_, _, _| {},
    );
}
#[test]
fn global_aliases_do_not_rewrite_identifier_set_subsets() {
    let s = "[Global=(Worker,Dedicated),Exposed=*] interface Scope {}; [Exposed=Worker] interface A {}; [Exposed=Dedicated] interface B : A {};";
    assert_eq!(check(&[s]).unwrap_err().kind, ErrorKind::Inheritance);
}
#[test]
fn explicit_overload_annotations_must_match_as_sets_and_as_presence() {
    with(
        "[Exposed=*] interface I { [Exposed=(Worker,Window)] undefined run(long value); [Exposed=(Window,Worker)] undefined run(DOMString value); };",
        |_, _, _| {},
    );
    for body in [
        "[Exposed=Window] undefined run(); undefined run(long value);",
        "[Exposed=Window] undefined run(); [Exposed=Worker] undefined run(long value);",
    ] {
        invalid(
            &format!("[Exposed=*] interface I {{ {body} }};"),
            ErrorKind::Overload,
        );
    }
}
#[test]
fn static_and_regular_overloads_are_independent() {
    with(
        "[Exposed=*] interface I { [Exposed=Window] undefined run(); [Exposed=Worker] static undefined run(); };",
        |_, _, _| {},
    );
}
#[test]
fn partial_annotations_are_operation_shorthand_in_namespace_overloads() {
    with(
        "[Exposed=*] namespace N { [Exposed=Window] undefined run(long value); }; [Exposed=Window] partial namespace N { undefined run(DOMString value); };",
        |_, _, _| {},
    );
    invalid(
        "[Exposed=*] namespace N { undefined run(long value); }; [Exposed=Window] partial namespace N { undefined run(DOMString value); };",
        ErrorKind::Overload,
    );
}
#[test]
fn mixin_partial_and_member_sets_must_fit_an_explicit_primary_template() {
    invalid(
        "[Exposed=Window] interface mixin M {}; [Exposed=Worker] partial interface mixin M {};",
        ErrorKind::Subset,
    );
    invalid(
        "[Exposed=Window] interface mixin M { [Exposed=Worker] undefined run(); };",
        ErrorKind::Subset,
    );
    with(
        "interface mixin M {}; [Exposed=Window] partial interface mixin M { undefined run(); };",
        |_, _, _| {},
    );
}
#[test]
fn mixin_member_effective_sets_intersect_with_each_real_host() {
    with(
        "[Exposed=Worker] interface mixin M { undefined run(); }; [Exposed=Window] interface A {}; [Exposed=Worker] interface B {}; A includes M; B includes M;",
        |i, m, e| {
            let at = &m.members(i.find_mixin("M").unwrap()).unwrap()[0].location;
            let a = i.find("A").unwrap();
            let b = i.find("B").unwrap();
            assert!(names(e.member(at, Some(a)).unwrap()).is_empty());
            assert_eq!(names(e.member(at, Some(b)).unwrap()), ["Worker"]);
            assert!(e.member(at, None).is_none());
            assert!(e.member(at, Some(i.find("Win").unwrap())).is_none());
        },
    );
}
#[test]
fn unannotated_mixin_uses_host_and_partial_template_can_narrow_it() {
    with(
        "interface mixin M { undefined run(); }; [Exposed=Window] partial interface mixin M { undefined extra(); }; [Exposed=(Window,Worker)] interface I {}; I includes M;",
        |i, m, e| {
            let host = i.find("I").unwrap();
            for member in m.members(i.find_mixin("M").unwrap()).unwrap() {
                let expected = if member.identifier.as_ref().unwrap().name == "run" {
                    vec!["Window", "Worker"]
                } else {
                    vec!["Window"]
                };
                assert_eq!(
                    names(e.member(&member.location, Some(host)).unwrap()),
                    expected
                );
            }
        },
    );
}
#[test]
fn ordinary_members_reject_spurious_hosts_and_unknown_locations() {
    with(
        "[Exposed=Window] interface I { undefined run(); };",
        |i, m, e| {
            let id = i.find("I").unwrap();
            let at = &m.members(id).unwrap()[0].location;
            assert!(e.member(at, Some(id)).is_none());
            let mut bad = at.clone();
            bad.source = 99;
            assert!(e.member(&bad, None).is_none());
        },
    );
}
#[test]
fn errors_keep_cross_file_positions_for_names_and_partial_subsets() {
    let api = "[Exposed=Unknown] interface I {};";
    let e = check(&[GLOBALS, api]).unwrap_err();
    let at = e.location.unwrap();
    assert_eq!(e.kind, ErrorKind::UnknownGlobal);
    assert_eq!(at.source, 1);
    assert_eq!(&api[at.span], "Exposed=Unknown");
    let base = format!("{GLOBALS}[Exposed=Window] interface I {{}};");
    let api = "[Exposed=Worker] partial interface I {};";
    let e = check(&[&base, api]).unwrap_err();
    let at = e.location.unwrap();
    assert_eq!(e.kind, ErrorKind::Subset);
    assert_eq!(at.source, 1);
    assert_eq!(&api[at.span], "Exposed=Worker");
}
#[test]
fn all_six_storage_limits_have_distinct_host_errors() {
    let s = format!(
        "{GLOBALS}interface mixin M {{ undefined run(); }}; [Exposed=(Window,Worker)] interface I {{}}; I includes M;"
    );
    let i = index::build(&[&s]).unwrap();
    let m = members::build(&i).unwrap();
    let t = types::build(&i, &m).unwrap();
    for limit in [
        Limit::SourceNodes,
        Limit::Names,
        Limit::Sets,
        Limit::References,
        Limit::Members,
        Limit::Includes,
    ] {
        let mut l = Limits::default();
        match limit {
            Limit::SourceNodes => l.source_nodes = 0,
            Limit::Names => l.names = 0,
            Limit::Sets => l.sets = 0,
            Limit::References => l.references = 0,
            Limit::Members => l.members = 0,
            Limit::Includes => l.includes = 0,
        };
        assert_eq!(
            build_within(&i, &m, &t, l, &Budget::new(DEFAULT_STEPS))
                .unwrap_err()
                .kind,
            ErrorKind::Limit(limit)
        );
    }
}
#[test]
fn exact_budget_one_below_and_external_cancel_are_host_conditions() {
    let s = format!(
        "{GLOBALS}interface mixin M {{ undefined run(); }}; [Exposed=Window] interface I {{}}; I includes M;"
    );
    let i = index::build(&[&s]).unwrap();
    let m = members::build(&i).unwrap();
    let t = types::build(&i, &m).unwrap();
    let b = Budget::new(u64::MAX);
    build_within(&i, &m, &t, Limits::default(), &b).unwrap();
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
    let c = Cancel::new();
    c.cancel();
    assert_eq!(
        build_within(
            &i,
            &m,
            &t,
            Limits::default(),
            &Budget::with_cancel(DEFAULT_STEPS, c)
        )
        .unwrap_err()
        .kind,
        ErrorKind::Exhausted(Exhausted::Cancelled)
    );
}
#[test]
fn shared_mixin_templates_and_name_sets_are_not_materialized_per_host() {
    std::thread::Builder::new().stack_size(1<<20).spawn(||{
        let list=(0..500).map(|n|format!("N{n}")).collect::<Vec<_>>().join(",");let mut s=format!("[Global=({list}),Exposed=*] interface Scope {{}}; [Exposed=({list})] interface mixin M {{");for n in 0..1000{s.push_str(&format!("undefined run{n}();"));}s.push_str("};");for n in 0..2000{s.push_str(&format!("[Exposed=N0] interface I{n} {{}}; I{n} includes M;"));}
        let i=index::build(&[&s]).unwrap();let m=members::build_within(&i,members::Limits{records:200_000,visits:3_000_000},&Budget::new(20_000_000)).unwrap();let t=types::build(&i,&m).unwrap();let e=build_within(&i,&m,&t,Limits::default(),&Budget::new(1_500_000)).unwrap();assert_eq!(e.members.len(),1000);assert_eq!(e.links,2000);assert_eq!(e.references,2500);
        let at=&m.members(i.find_mixin("M").unwrap()).unwrap()[0].location;assert_eq!(names(e.member(at,Some(i.find("I1999").unwrap())).unwrap()),["N0"]);
    }).unwrap().join().unwrap();
}
#[test]
fn five_thousand_parent_steps_use_direct_set_checks_on_a_small_stack() {
    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(|| {
            let mut s = String::from("[Exposed=*] interface I0 {};");
            for n in 1..5000 {
                s.push_str(&format!("[Exposed=*] interface I{n} : I{} {{}};", n - 1));
            }
            let i = index::build(&[&s]).unwrap();
            let m = members::build(&i).unwrap();
            let t = types::build(&i, &m).unwrap();
            let e = build_within(&i, &m, &t, Limits::default(), &Budget::new(1_500_000)).unwrap();
            assert_eq!(e.definitions.len(), 5000);
        })
        .unwrap()
        .join()
        .unwrap();
}
