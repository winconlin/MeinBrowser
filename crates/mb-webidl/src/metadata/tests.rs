use super::*;
use crate::index;
fn read(source: &str) -> Metadata<'_> {
    let i = index::build(&[source]).unwrap();
    collect(&i).unwrap()
}
fn one(source: &str) -> Attribute<'_> {
    read(source).lists().next().unwrap().attributes[0].clone()
}
#[test]
fn twenty_five_standard_names_are_exact_and_legacy_alias_spellings_stay_unknown() {
    let names = [
        ("AllowResizable", Known::AllowResizable),
        ("AllowShared", Known::AllowShared),
        ("Clamp", Known::Clamp),
        ("CrossOriginIsolated", Known::CrossOriginIsolated),
        ("Default", Known::Default),
        ("EnforceRange", Known::EnforceRange),
        ("Exposed", Known::Exposed),
        ("Global", Known::Global),
        ("NewObject", Known::NewObject),
        ("PutForwards", Known::PutForwards),
        ("Replaceable", Known::Replaceable),
        ("SameObject", Known::SameObject),
        ("SecureContext", Known::SecureContext),
        ("Unscopable", Known::Unscopable),
        ("LegacyFactoryFunction", Known::LegacyFactoryFunction),
        ("LegacyLenientSetter", Known::LegacyLenientSetter),
        ("LegacyLenientThis", Known::LegacyLenientThis),
        ("LegacyNamespace", Known::LegacyNamespace),
        ("LegacyNoInterfaceObject", Known::LegacyNoInterfaceObject),
        ("LegacyNullToEmptyString", Known::LegacyNullToEmptyString),
        ("LegacyOverrideBuiltIns", Known::LegacyOverrideBuiltIns),
        (
            "LegacyTreatNonObjectAsNull",
            Known::LegacyTreatNonObjectAsNull,
        ),
        (
            "LegacyUnenumerableNamedProperties",
            Known::LegacyUnenumerableNamedProperties,
        ),
        ("LegacyUnforgeable", Known::LegacyUnforgeable),
        ("LegacyWindowAlias", Known::LegacyWindowAlias),
    ];
    for (text, expected) in names {
        assert_eq!(Known::from_name(text), Some(expected));
        assert_eq!(Known::from_name(&format!("_{text}")), None);
    }
    for text in [
        "clamp",
        "Constructor",
        "NamedConstructor",
        "NoInterfaceObject",
        "CEReactions",
        "Reflect",
        "HTMLConstructor",
    ] {
        assert_eq!(Known::from_name(text), None);
    }
}
#[test]
fn all_twenty_five_supported_forms_have_typed_payloads() {
    for name in [
        "AllowResizable",
        "AllowShared",
        "Clamp",
        "CrossOriginIsolated",
        "Default",
        "EnforceRange",
        "NewObject",
        "Replaceable",
        "SameObject",
        "SecureContext",
        "Unscopable",
        "LegacyLenientSetter",
        "LegacyLenientThis",
        "LegacyNoInterfaceObject",
        "LegacyNullToEmptyString",
        "LegacyOverrideBuiltIns",
        "LegacyTreatNonObjectAsNull",
        "LegacyUnenumerableNamedProperties",
        "LegacyUnforgeable",
    ] {
        let source = format!("[{name}] interface I {{}};");
        assert_eq!(one(&source).value, Value::Marker);
    }
    for (text, expected) in [
        ("Exposed=Window", Value::Identifier("Window")),
        (
            "Global=(Window,Worker)",
            Value::Identifiers(vec!["Window", "Worker"]),
        ),
        ("LegacyWindowAlias=Other", Value::Identifier("Other")),
        ("PutForwards=value", Value::Identifier("value")),
        ("LegacyNamespace=NS", Value::Identifier("NS")),
        ("LegacyFactoryFunction=Make(long n)", Value::Factory("Make")),
    ] {
        let source = format!("[{text}] interface I {{}};");
        assert_eq!(one(&source).value, expected);
    }
}
#[test]
fn wildcard_lists_order_and_repetitions_are_preserved() {
    assert_eq!(one("[Exposed=*] interface I {};").value, Value::Wildcard);
    assert_eq!(
        one("[Exposed=(Worker,Window,Worker)] interface I {};").value,
        Value::Identifiers(vec!["Worker", "Window", "Worker"])
    );
    let m = read("[SecureContext,SecureContext,Unscopable] interface I {};");
    assert_eq!(m.attribute_count(), 3);
    m.require_known().unwrap();
}
#[test]
fn unknown_payloads_stay_opaque_without_activating_embedded_markers() {
    let m = read(
        "[Custom=(SecureContext,Clamp,Exposed=*,Nested=(NewObject)),_SameObject] interface I {};",
    );
    assert_eq!(m.attribute_count(), 2);
    assert_eq!(m.unknown_count(), 2);
    assert!(m.unknown().all(|a| a.value == Value::Opaque));
    assert_eq!(
        m.require_known().unwrap_err().kind,
        ErrorKind::UnknownAttribute
    );
}
#[test]
fn known_names_with_malformed_forms_are_not_silently_downgraded_to_unknown() {
    for text in [
        "Clamp=Value",
        "SameObject()",
        "Global=*",
        "Exposed",
        "Exposed=()",
        "PutForwards=(x,y)",
        "LegacyNamespace=\"NS\"",
        "LegacyWindowAlias=()",
    ] {
        let source = format!("[{text}] interface I {{}};");
        let i = index::build(&[&source]).unwrap();
        let e = collect(&i).unwrap_err();
        assert_eq!(e.kind, ErrorKind::Form, "{text}");
        assert_eq!(&source[e.location.unwrap().span], text);
    }
}
#[test]
fn member_argument_and_type_lists_use_the_original_node_keys() {
    let source = "interface Result {}; interface I { [NewObject] Result make([Clamp] long n,optional [EnforceRange] long m); };";
    let i = index::build(&[source]).unwrap();
    let m = crate::members::build(&i).unwrap();
    let t = crate::types::build(&i, &m).unwrap();
    let a = collect(&i).unwrap();
    assert_eq!(a.attribute_count(), 3);
    let member = &m.members(i.find("I").unwrap()).unwrap()[0];
    assert_eq!(
        a.at(0, member.attributes).unwrap().attributes[0].known,
        Some(Known::NewObject)
    );
    let args = m.arguments(member.signature.as_ref().unwrap()).unwrap();
    assert_eq!(
        a.at(0, args[0].attributes).unwrap().attributes[0].known,
        Some(Known::Clamp)
    );
    let ty = t.at(0, args[1].ty).unwrap();
    let crate::types::Kind::Annotated { attributes } = t.get(ty).unwrap().kind else {
        panic!("Annotation");
    };
    assert_eq!(
        a.at(0, attributes).unwrap().attributes[0].known,
        Some(Known::EnforceRange)
    );
}
#[test]
fn factory_metadata_links_to_existing_typed_signatures_and_nested_type_lists() {
    let source = "[LegacyFactoryFunction=Make([Clamp] long n)] interface I {};";
    let i = index::build(&[source]).unwrap();
    let m = crate::members::build(&i).unwrap();
    let t = crate::types::build(&i, &m).unwrap();
    let a = collect(&i).unwrap();
    let f = &m.factories(i.find("I").unwrap()).unwrap()[0];
    let attribute = &a.lists().next().unwrap().attributes[0];
    assert_eq!(attribute.location, f.location);
    assert_eq!(attribute.value, Value::Factory(f.identifier.name));
    assert_eq!(a.attribute_count(), 2);
    assert!(!t.is_empty());
}
#[test]
fn source_identity_unicode_spans_and_literal_rhs_names_are_preserved() {
    let source = "/*🦀*/ [LegacyWindowAlias=_Other] interface I {};";
    let a = one(source);
    assert_eq!(a.value, Value::Identifier("_Other"));
    assert_eq!(&source[a.location.span.clone()], "LegacyWindowAlias=_Other");
    let Value::Identifier(name) = a.value else {
        panic!("Name")
    };
    assert_eq!(
        name.as_ptr(),
        source
            .get(source.find("_Other").unwrap()..)
            .unwrap()
            .as_ptr()
    );
}
#[test]
fn errors_and_unknowns_keep_their_cross_file_source_number() {
    let sources = [
        "[SecureContext] interface A {};",
        "/*é*/ [Custom=\"🦀\"] interface B {};",
    ];
    let i = index::build(&sources).unwrap();
    let a = collect(&i).unwrap();
    let e = a.require_known().unwrap_err();
    let at = e.location.unwrap();
    assert_eq!(at.source, 1);
    assert_eq!(&sources[1][at.span], "Custom=\"🦀\"");
}
#[test]
fn declaration_metadata_does_not_claim_placement_or_exposure_validation() {
    let i = index::build(&["[SameObject,Exposed=Unknown] interface I {};"]).unwrap();
    let a = collect(&i).unwrap();
    a.require_known().unwrap();
    let m = crate::members::build(&i).unwrap();
    assert!(crate::types::build(&i, &m).is_err());
}
#[test]
fn all_four_limits_are_checked_before_growth() {
    let i = index::build(&["[Exposed=(Window,Worker)] interface I {};"]).unwrap();
    for which in [
        Limit::SourceNodes,
        Limit::Lists,
        Limit::Attributes,
        Limit::Names,
    ] {
        let mut l = Limits::default();
        match which {
            Limit::SourceNodes => l.source_nodes = 0,
            Limit::Lists => l.lists = 0,
            Limit::Attributes => l.attributes = 0,
            Limit::Names => l.names = 0,
        };
        assert_eq!(
            collect_within(&i, l, &Budget::unlimited())
                .unwrap_err()
                .kind,
            ErrorKind::Limit(which)
        );
    }
}
#[test]
fn exact_record_and_source_limits_succeed_and_one_below_fails() {
    let i = index::build(&["[Exposed=(Window,Worker)] interface I {};"]).unwrap();
    let l = Limits {
        source_nodes: i.document(0).unwrap().len(),
        lists: 1,
        attributes: 1,
        names: 2,
    };
    collect_within(&i, l, &Budget::unlimited()).unwrap();
    assert_eq!(
        collect_within(
            &i,
            Limits {
                source_nodes: l.source_nodes - 1,
                ..l
            },
            &Budget::unlimited()
        )
        .unwrap_err()
        .kind,
        ErrorKind::Limit(Limit::SourceNodes)
    );
    assert_eq!(
        collect_within(&i, Limits { names: 1, ..l }, &Budget::unlimited())
            .unwrap_err()
            .kind,
        ErrorKind::Limit(Limit::Names)
    );
}
#[test]
fn exact_budget_one_below_and_cancel_are_distinct_from_form_errors() {
    let i = index::build(&["[Exposed=(Window,Worker)] interface I {};"]).unwrap();
    let b = Budget::unlimited();
    collect_within(&i, Limits::default(), &b).unwrap();
    let cost = u64::MAX - b.remaining();
    let b = Budget::new(cost);
    collect_within(&i, Limits::default(), &b).unwrap();
    assert_eq!(b.remaining(), 0);
    assert_eq!(
        collect_within(&i, Limits::default(), &Budget::new(cost - 1))
            .unwrap_err()
            .kind,
        ErrorKind::Exhausted(Exhausted::Steps)
    );
    let c = Cancel::new();
    c.cancel();
    assert_eq!(
        collect_within(&i, Limits::default(), &Budget::with_cancel(cost, c))
            .unwrap_err()
            .kind,
        ErrorKind::Exhausted(Exhausted::Cancelled)
    );
}
#[test]
fn empty_index_and_unannotated_sources_need_no_phantom_lists() {
    let i = index::build(&[]).unwrap();
    let a = collect_within(
        &i,
        Limits {
            source_nodes: 0,
            lists: 0,
            attributes: 0,
            names: 0,
        },
        &Budget::new(0),
    )
    .unwrap();
    assert!(a.lists().next().is_none());
    a.require_known().unwrap();
    let i = index::build(&["interface I {};"]).unwrap();
    assert_eq!(collect(&i).unwrap().attribute_count(), 0);
}
#[test]
fn two_thousand_mixin_hosts_do_not_duplicate_declared_metadata() {
    let mut source =
        String::from("[SecureContext] interface mixin M { [Unscopable] undefined run(); };");
    for n in 0..2000 {
        source.push_str(&format!("interface I{n} {{}}; I{n} includes M;"));
    }
    let i = index::build(&[&source]).unwrap();
    let m = collect_within(&i, Limits::default(), &Budget::new(500_000)).unwrap();
    assert_eq!(m.lists().len(), 2);
    assert_eq!(m.attribute_count(), 2);
}
#[test]
fn deep_factory_arguments_and_opaque_attribute_bodies_fit_a_small_stack() {
    std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(|| {
            let source = format!(
                "[LegacyFactoryFunction=Make({}long{} value),Custom={}Clamp{}] interface I {{}};",
                "sequence<".repeat(1500),
                ">".repeat(1500),
                "(".repeat(1500),
                ")".repeat(1500)
            );
            let i = index::build(&[&source]).unwrap();
            let m = collect(&i).unwrap();
            assert_eq!(m.attribute_count(), 2);
            assert_eq!(m.unknown_count(), 1);
        })
        .unwrap()
        .join()
        .unwrap();
}
