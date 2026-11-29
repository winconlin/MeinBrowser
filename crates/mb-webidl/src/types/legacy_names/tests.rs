use super::*;
use crate::{index, members};
fn check(sources: &[&str]) -> Result<Types, Error> {
    let i = index::build(sources).expect("syntax/names");
    let m = members::build(&i).expect("members");
    super::super::build(&i, &m)
}
#[test]
fn typed_factory_and_window_alias_share_one_name_registry() {
    check(&["[LegacyFactoryFunction=Create(optional DOMString text=\"\"),LegacyWindowAlias=Other] interface I {};"]).unwrap();
}
fn invalid(source: &str, kind: ErrorKind) {
    let e = check(&[source]).unwrap_err();
    assert_eq!(e.kind, kind, "{source}");
    assert!(source.get(e.location.unwrap().span).is_some());
}
#[test]
fn generic_parser_stays_opaque_while_index_reads_the_factory_grammar() {
    for attr in [
        "LegacyFactoryFunction",
        "LegacyFactoryFunction=Make",
        "LegacyFactoryFunction=Make(optional long)",
        "LegacyFactoryFunction=Make(*)",
    ] {
        let source = format!("[{attr}] interface I {{}};");
        crate::parser::parse(&source).unwrap();
        let e = index::build(&[&source]).unwrap_err();
        assert!(
            matches!(
                e.kind,
                index::ErrorKind::Parser(crate::parser::ErrorKind::Syntax { .. })
            ),
            "{e:?}"
        );
        assert!(source.get(e.location.unwrap().span).is_some());
    }
}
#[test]
fn opaque_lookalikes_do_not_become_factory_signatures() {
    let source = "[Custom=(LegacyFactoryFunction=Make(Missing value)),Other=LegacyWindowAlias] interface I {};";
    let i = index::build(&[source]).unwrap();
    let m = members::build(&i).unwrap();
    assert_eq!(m.factory_count(), 0);
    assert!(i.references().is_empty());
    super::super::build(&i, &m).unwrap();
}
#[test]
fn factory_is_only_allowed_on_a_primary_ordinary_interface() {
    for source in [
        "[LegacyFactoryFunction=Make()] namespace N {};",
        "[LegacyFactoryFunction=Make()] interface mixin M {};",
        "[LegacyFactoryFunction=Make()] callback interface C {};",
        "[LegacyFactoryFunction=Make()] callback F=undefined ();",
        "[LegacyFactoryFunction=Make()] dictionary D {};",
        "[LegacyFactoryFunction=Make()] typedef long Value;",
        "interface I {}; [LegacyFactoryFunction=Make()] partial interface I {};",
        "interface I { [LegacyFactoryFunction=Make(Missing value)] undefined run(); };",
        "interface I { undefined run([LegacyFactoryFunction=Make()] long value); };",
        "typedef [LegacyFactoryFunction=Make()] long Value;",
        "interface I {}; interface mixin M {}; [LegacyFactoryFunction=Make(Missing value)] I includes M;",
    ] {
        let e = index::build(&[source]).unwrap_err();
        assert_eq!(e.kind, index::ErrorKind::FactoryPlacement, "{source}");
        assert!(source.get(e.location.unwrap().span).is_some());
    }
}
#[test]
fn nested_factory_annotation_in_a_factory_argument_is_rejected_before_lowering() {
    let s = "[LegacyFactoryFunction=Make([LegacyFactoryFunction=Other(Missing x)] long value)] interface I {};";
    assert_eq!(
        index::build(&[s]).unwrap_err().kind,
        index::ErrorKind::FactoryPlacement
    );
}
#[test]
fn factory_argument_references_resolve_forward_and_cross_file() {
    let sources = [
        "[LegacyFactoryFunction=Make(Value value)] interface I {};",
        "typedef long Value;",
    ];
    let i = index::build(&sources).unwrap();
    let m = members::build(&i).unwrap();
    let t = super::super::build(&i, &m).unwrap();
    assert_eq!(i.sources(), 2);
    assert_eq!(i.document(0).unwrap().source(), sources[0]);
    assert_eq!(i.references().len(), 1);
    let f = &m.factories(i.find("I").unwrap()).unwrap()[0];
    let arg = &m.arguments(&f.signature).unwrap()[0];
    assert_eq!(
        t.category(t.at(0, arg.ty).unwrap()),
        Some(Category::Primitive)
    );
    assert_eq!(f.identifier.name, "Make");
    assert!(f.signature.result.is_none());
    assert_eq!(&sources[0][arg.identifier.location.span.clone()], "value");
}
#[test]
fn factory_unknown_types_report_the_original_name_span() {
    let source = "[LegacyFactoryFunction=Make(Missing value)] interface I {};";
    let e = index::build(&[source]).unwrap_err();
    assert_eq!(e.kind, index::ErrorKind::UnknownType);
    assert_eq!(&source[e.location.unwrap().span], "Missing");
}
#[test]
fn factory_members_do_not_become_constructor_operations() {
    let i = index::build(&["[LegacyNoInterfaceObject,LegacyFactoryFunction=I()] interface I {};"])
        .unwrap();
    let m = members::build(&i).unwrap();
    assert!(m.members(i.find("I").unwrap()).unwrap().is_empty());
    assert_eq!(m.factory_count(), 1);
    super::super::build(&i, &m).unwrap();
}
#[test]
fn factory_argument_names_and_variadic_order_use_existing_member_errors() {
    for (source, kind) in [
        (
            "[LegacyFactoryFunction=Make(long value,long _value)] interface I {};",
            members::ErrorKind::DuplicateArgument,
        ),
        (
            "[LegacyFactoryFunction=Make(long... values,long tail)] interface I {};",
            members::ErrorKind::VariadicNotLast,
        ),
    ] {
        let i = index::build(&[source]).unwrap();
        assert_eq!(members::build(&i).unwrap_err().kind, kind);
    }
}
#[test]
fn factory_defaults_nullable_dictionaries_and_array_uses_are_checked() {
    for (source, kind) in [
        (
            "[LegacyFactoryFunction=Make(optional octet value=256)] interface I {};",
            ErrorKind::DefaultValue,
        ),
        (
            "dictionary D {}; [LegacyFactoryFunction=Make(D? value)] interface I {};",
            ErrorKind::NullableDictionary,
        ),
        (
            "dictionary D {}; [LegacyFactoryFunction=Make(D value)] interface I {};",
            ErrorKind::DictionaryArgumentDefault,
        ),
        (
            "[LegacyFactoryFunction=Make(undefined value)] interface I {};",
            ErrorKind::UndefinedType,
        ),
        (
            "[LegacyFactoryFunction=Make(FrozenArray<long> value)] interface I {};",
            ErrorKind::FrozenArrayUse,
        ),
        (
            "[LegacyFactoryFunction=Make(ObservableArray<long> value)] interface I {};",
            ErrorKind::ObservableArrayUse,
        ),
    ] {
        invalid(source, kind);
    }
    check(&[
        "dictionary D {}; [LegacyFactoryFunction=Make(optional D options={})] interface I {};",
    ])
    .unwrap();
}
#[test]
fn factory_argument_annotations_take_part_in_type_and_context_validation() {
    check(&["[LegacyFactoryFunction=Make([Clamp] long value)] interface I {};"]).unwrap();
    check(&["[LegacyFactoryFunction=Make(optional [Clamp] long value=0),LegacyFactoryFunction=Make([Clamp] long... rest)] interface I {};"]).unwrap();
    invalid(
        "[LegacyFactoryFunction=Make([Clamp] DOMString value)] interface I {};",
        ErrorKind::TypeAttributeTarget,
    );
    invalid(
        "[LegacyFactoryFunction=Make([SecureContext] long value)] interface I {};",
        ErrorKind::ContextAttributePlacement,
    );
}
#[test]
fn same_factory_name_is_allowed_on_one_interface_as_an_overload_declaration() {
    let i=index::build(&["[LegacyFactoryFunction=Make(long value),LegacyFactoryFunction=Make(DOMString value)] interface I {};"]).unwrap();
    let m = members::build(&i).unwrap();
    super::super::build(&i, &m).unwrap();
    assert_eq!(m.factory_count(), 2);
    assert_eq!(m.argument_count(), 2);
}
#[test]
fn factory_names_cannot_collide_with_another_interface_or_its_factory() {
    invalid(
        "[LegacyFactoryFunction=Make()] interface A {}; [LegacyFactoryFunction=Make()] interface B {};",
        ErrorKind::LegacyNameCollision,
    );
    invalid(
        "interface Make {}; [LegacyFactoryFunction=Make()] interface I {};",
        ErrorKind::LegacyNameCollision,
    );
    invalid(
        "[LegacyFactoryFunction=I()] interface I {};",
        ErrorKind::LegacyNameCollision,
    );
}
#[test]
fn factory_and_global_are_incompatible_for_any_explicit_global_name() {
    invalid(
        "[Global=(Window,Worker),LegacyFactoryFunction=Make()] interface Scope {};",
        ErrorKind::LegacyFactoryGlobal,
    );
}
#[test]
fn factory_and_alias_reserved_identifiers_remain_literal() {
    for name in ["toString", "_Make"] {
        invalid(
            &format!("[LegacyFactoryFunction={name}()] interface I {{}};"),
            ErrorKind::LegacyNameReserved,
        );
        invalid(
            &format!("[LegacyWindowAlias={name}] interface I {{}};"),
            ErrorKind::LegacyNameReserved,
        );
    }
}
#[test]
fn aliases_preserve_order_and_exact_original_rhs_locations() {
    let source = "[LegacyWindowAlias=(Second,First)] interface I {};";
    let i = index::build(&[source]).unwrap();
    let m = members::build(&i).unwrap();
    let t = super::super::build(&i, &m).unwrap();
    let aliases = t.legacy_window_aliases(i.find("I").unwrap()).unwrap();
    assert_eq!(
        aliases.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(),
        ["Second", "First"]
    );
    for a in aliases {
        assert_eq!(&source[a.location.span.clone()], a.name);
    }
}
#[test]
fn alias_forms_and_repeated_attributes_are_validated() {
    for form in [
        "LegacyWindowAlias",
        "LegacyWindowAlias=*",
        "LegacyWindowAlias=()",
        "LegacyWindowAlias=\"Other\"",
        "LegacyWindowAlias=Other()",
        "LegacyWindowAlias=(Other,)",
    ] {
        invalid(
            &format!("[{form}] interface I {{}};"),
            ErrorKind::LegacyAliasForm,
        );
    }
    invalid(
        "[LegacyWindowAlias=Other,LegacyWindowAlias=Other] interface I {};",
        ErrorKind::LegacyAliasDuplicate,
    );
    invalid(
        "[LegacyWindowAlias=Other,LegacyWindowAlias=Different] interface I {};",
        ErrorKind::LegacyAliasDuplicate,
    );
}
#[test]
fn alias_placement_is_restricted_to_the_primary_interface() {
    for source in [
        "[LegacyWindowAlias=Other] interface mixin M {};",
        "[LegacyWindowAlias=Other] callback interface C {};",
        "[LegacyWindowAlias=Other] namespace N {};",
        "interface I {}; [LegacyWindowAlias=Other] partial interface I {};",
        "interface I { [LegacyWindowAlias=Other] undefined run(); };",
        "interface I { undefined run([LegacyWindowAlias=Other] long value); };",
        "typedef [LegacyWindowAlias=Other] long Value;",
        "interface I {}; interface mixin M {}; [LegacyWindowAlias=Other] I includes M;",
    ] {
        invalid(source, ErrorKind::LegacyAliasPlacement);
    }
}
#[test]
fn aliases_cannot_repeat_across_lists_interfaces_or_factories() {
    for source in [
        "[LegacyWindowAlias=(Other,Other)] interface I {};",
        "[LegacyWindowAlias=Other] interface A {}; [LegacyWindowAlias=Other] interface B {};",
        "[LegacyFactoryFunction=Other(),LegacyWindowAlias=Other] interface I {};",
        "[LegacyFactoryFunction=Other()] interface A {}; [LegacyWindowAlias=Other] interface B {};",
    ] {
        invalid(source, ErrorKind::LegacyNameCollision);
    }
}
#[test]
fn only_interfaces_with_interface_objects_reserve_their_identifier() {
    invalid(
        "interface Other {}; [LegacyWindowAlias=Other] interface I {};",
        ErrorKind::LegacyNameCollision,
    );
    check(&[
        "[LegacyNoInterfaceObject] interface Other {}; [LegacyWindowAlias=Other] interface I {};",
    ])
    .unwrap();
}
#[test]
fn alias_no_object_namespace_and_factory_global_conflicts_keep_prior_diagnostics() {
    invalid(
        "[LegacyNoInterfaceObject,LegacyWindowAlias=Other] interface I {};",
        ErrorKind::LegacyConflict,
    );
    invalid(
        "namespace NS {}; [LegacyNamespace=NS,LegacyWindowAlias=Other] interface I {};",
        ErrorKind::LegacyConflict,
    );
}
#[test]
fn exposure_mode_checks_window_membership_without_changing_partial_type_mode() {
    let globals = "[Global=(Window,Worker),Exposed=*] interface Scope {};";
    for (set, allowed) in [
        ("Window", true),
        ("(Worker,Window)", true),
        ("*", true),
        ("Worker", false),
    ] {
        let s = format!("{globals}[Exposed={set},LegacyWindowAlias=Other] interface I {{}};");
        let i = index::build(&[&s]).unwrap();
        let m = members::build(&i).unwrap();
        let t = super::super::build(&i, &m).unwrap();
        let e = crate::exposure::build(&i, &m, &t);
        if allowed {
            e.unwrap();
        } else {
            assert_eq!(e.unwrap_err().kind, crate::exposure::ErrorKind::WindowAlias);
        }
    }
    check(&["[LegacyWindowAlias=Other] interface I {};"]).unwrap();
}
#[test]
fn wildcard_alias_still_needs_the_window_global_in_a_complete_input() {
    let i = index::build(&["[Exposed=*,LegacyWindowAlias=Other] interface I {};"]).unwrap();
    let m = members::build(&i).unwrap();
    let t = super::super::build(&i, &m).unwrap();
    assert_eq!(
        crate::exposure::build(&i, &m, &t).unwrap_err().kind,
        crate::exposure::ErrorKind::WindowAlias
    );
}
#[test]
fn factory_and_alias_diagnostics_keep_cross_source_positions() {
    let sources = [
        "interface Create {};",
        "[LegacyFactoryFunction=Create()] interface I {};",
    ];
    let e = check(&sources).unwrap_err();
    let at = e.location.unwrap();
    assert_eq!(e.kind, ErrorKind::LegacyNameCollision);
    assert_eq!(at.source, 1);
    assert_eq!(&sources[1][at.span], "Create");
}
#[test]
fn factories_and_arguments_consume_member_record_limits() {
    let i = index::build(&["[LegacyFactoryFunction=Make(long value)] interface I {};"]).unwrap();
    for n in 0..3 {
        assert_eq!(
            members::build_within(
                &i,
                members::Limits {
                    records: n,
                    visits: 100
                },
                &Budget::unlimited()
            )
            .unwrap_err()
            .kind,
            members::ErrorKind::Limit(members::Limit::Records)
        );
    }
    members::build_within(
        &i,
        members::Limits {
            records: 3,
            visits: 100,
        },
        &Budget::unlimited(),
    )
    .unwrap();
}
#[test]
fn exact_name_registry_budget_and_cancel_remain_host_conditions() {
    let i =
        index::build(&["[LegacyFactoryFunction=Make(),LegacyWindowAlias=Other] interface I {};"])
            .unwrap();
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
fn deep_factory_argument_types_fit_a_small_stack_without_extra_sources() {
    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(|| {
            let depth = 2000;
            let s = format!(
                "[LegacyFactoryFunction=Make({}long{} value)] interface I {{}};",
                "sequence<".repeat(depth),
                ">".repeat(depth)
            );
            let i = index::build(&[&s]).unwrap();
            let m = members::build(&i).unwrap();
            let t = super::super::build(&i, &m).unwrap();
            assert_eq!(i.sources(), 1);
            assert_eq!(m.argument_count(), 1);
            assert_eq!(t.len(), depth + 1);
        })
        .unwrap()
        .join()
        .unwrap();
}
#[test]
fn many_factories_and_aliases_share_one_declaration_pass_under_a_quota() {
    std::thread::Builder::new().stack_size(1<<20).spawn(||{let mut s=String::new();for n in 0..2000{s.push_str(&format!("[LegacyFactoryFunction=Create{n}(long value),LegacyWindowAlias=Other{n}] interface I{n} {{}};"));}let i=index::build(&[&s]).unwrap();let m=members::build(&i).unwrap();let t=super::super::build_within(&i,&m,Limits::default(),&Budget::new(1_500_000)).unwrap();assert_eq!(m.factory_count(),2000);assert_eq!(t.legacy_aliases.len(),2000);}).unwrap().join().unwrap();
}
