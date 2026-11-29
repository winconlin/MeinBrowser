//! Small explicit ancestor walks, declaration tables and original-metadata checks.
use super::*;
use types::LegacyFlags as Flags;
pub(super) fn metadata(i: &index::Index<'_>, m: &members::Members<'_>, t: &types::Types) {
    for (id, d) in i.definitions() {
        if let Some(f) = t.legacy_definition(id) {
            assert_ne!(f, Flags::default());
            if f.contains(Flags::TREAT_NON_OBJECT_AS_NULL) {
                assert_eq!(d.kind, index::DefinitionKind::Callback);
            }
            if f.contains(Flags::NO_INTERFACE_OBJECT)
                || f.contains(Flags::OVERRIDE_BUILT_INS)
                || f.contains(Flags::UNENUMERABLE_NAMED_PROPERTIES)
            {
                assert_eq!(d.kind, index::DefinitionKind::Interface);
            }
            assert!(!f.contains(Flags::LENIENT_THIS));
            assert!(!f.contains(Flags::UNFORGEABLE));
        }
        if let Some(target) = t.legacy_namespace(id) {
            assert_eq!(d.kind, index::DefinitionKind::Interface);
            assert_eq!(
                i.definition(target).unwrap().kind,
                index::DefinitionKind::Namespace
            );
        }
        if t.legacy_unenumerable_named_properties(id) {
            assert_eq!(d.kind, index::DefinitionKind::Interface);
        }
        for member in m.members(id).unwrap() {
            if let Some(f) = t.legacy_member(&member.location) {
                assert_ne!(f, Flags::default());
                if f.contains(Flags::LENIENT_THIS) {
                    assert_eq!(member.kind, members::Kind::Attribute);
                    assert!(!member.is_static);
                    assert_ne!(d.kind, index::DefinitionKind::Namespace);
                }
                if f.contains(Flags::UNFORGEABLE) {
                    assert!(!member.is_static);
                    assert!(matches!(
                        member.kind,
                        members::Kind::Attribute | members::Kind::Operation(_)
                    ));
                    assert!(
                        !(member.kind == members::Kind::Attribute
                            && d.kind == index::DefinitionKind::Namespace)
                    );
                }
            }
        }
    }
}
fn check(
    source: &str,
    expected: Option<types::ErrorKind>,
    inspect: impl FnOnce(&index::Index<'_>, &members::Members<'_>, &types::Types),
) {
    let b = Budget::new(140_000);
    let i = index::build_within(
        &[source],
        index::Limits {
            sources: 2,
            source_bytes: 8192,
            nodes: 8192,
            records: 1024,
            parser: Limits {
                source_bytes: 8192,
                nodes: 8192,
                pending: 8192,
            },
        },
        &b,
    )
    .expect("legacy model names");
    let m = members::build_within(
        &i,
        members::Limits {
            records: 1024,
            visits: 4096,
        },
        &b,
    )
    .expect("legacy model members");
    let t = types::build_within(
        &i,
        &m,
        types::Limits {
            source_nodes: 8192,
            types: 1024,
            edges: 2048,
            dictionary_nodes: 16,
            dictionary_edges: 512,
            union_visits: 8192,
            union_interfaces: 32,
            collection_pairs: 4096,
            forward_lookups: 4096,
            legacy_pairs: 4096,
        },
        &b,
    );
    if let Some(kind) = expected {
        let error = t.expect_err("independent invalid legacy declaration");
        assert_eq!(error.kind, kind, "{source}");
        assert!(source.get(error.location.unwrap().span).is_some());
    } else {
        let t = t.expect("independent valid legacy declaration");
        check_types(&i, &m, &t);
        inspect(&i, &m, &t);
    }
}
pub(super) fn model(data: &[u8]) {
    let b = |n| data.get(n).copied().unwrap_or(0);
    hierarchy(b(0), b(1), b(2));
    no_object(b(3), b(4));
    unenumerable(b(5), b(6), b(7), b(8));
    placement(b(9));
}
fn hierarchy(shape: u8, marked: u8, mixins: u8) {
    let parents: [Option<usize>; 4] = match shape % 4 {
        0 => [None, Some(0), Some(1), Some(2)],
        1 => [None, Some(0), Some(0), Some(0)],
        2 => [None, None, Some(0), Some(1)],
        _ => [None, None, None, None],
    };
    let mut expected = false;
    for n in 0..4 {
        let mut p = parents[n];
        while let Some(a) = p {
            expected |= marked & (1 << a) != 0;
            p = parents[a];
        }
    }
    let mut source = String::new();
    for (n, parent) in parents.iter().enumerate() {
        let attr = if marked & (1 << n) != 0 {
            "[LegacyUnforgeable]"
        } else {
            ""
        };
        let base = parent.map_or(String::new(), |p| format!(":I{p}"));
        if mixins & (1 << n) != 0 {
            source.push_str(&format!("interface mixin M{n} {{ {attr} attribute long value; }}; interface I{n} {base} {{}}; I{n} includes M{n};"));
        } else {
            source.push_str(&format!(
                "interface I{n} {base} {{ {attr} attribute long value; }};"
            ));
        }
    }
    check(
        &source,
        expected.then_some(types::ErrorKind::LegacyShadow),
        |_, _, _| {},
    );
}
fn no_object(parent: u8, child: u8) {
    let p = parent & 1 != 0;
    let c = child & 1 != 0;
    let flag = |v| if v { "[LegacyNoInterfaceObject]" } else { "" };
    let source = format!(
        "{} interface A {{}}; {} interface B : A {{}};",
        flag(p),
        flag(c)
    );
    check(
        &source,
        (p && !c).then_some(types::ErrorKind::LegacyInheritance),
        |i, _, t| {
            assert_eq!(
                t.legacy_definition(i.find("B").unwrap())
                    .is_some_and(|f| f.contains(Flags::NO_INTERFACE_OBJECT)),
                c
            );
        },
    );
}
fn unenumerable(parent: u8, child: u8, parent_getter: u8, child_getter: u8) {
    let p = parent & 1 != 0;
    let c = child & 1 != 0;
    let pg = parent_getter & 1 != 0;
    let cg = child_getter & 1 != 0;
    let flag = |v| {
        if v {
            "[LegacyUnenumerableNamedProperties]"
        } else {
            ""
        }
    };
    let getter = |v| if v { "getter any (DOMString key);" } else { "" };
    let source = format!(
        "{} interface A {{ {} }}; {} interface B : A {{ {} }};",
        flag(p),
        getter(pg),
        flag(c),
        getter(cg)
    );
    let expected = if (p && !pg) || (c && !cg) {
        Some(types::ErrorKind::LegacyGetter)
    } else if p && c {
        Some(types::ErrorKind::LegacyInheritance)
    } else {
        None
    };
    check(&source, expected, |i, _, t| {
        assert_eq!(
            t.legacy_unenumerable_named_properties(i.find("B").unwrap()),
            p || c
        )
    });
}
fn placement(row: u8) {
    let (s, kind) = match row % 16 {
        0 => (
            "[LegacyTreatNonObjectAsNull] callback F=undefined ();",
            None,
        ),
        1 => (
            "[LegacyTreatNonObjectAsNull=Value] callback F=undefined ();",
            Some(types::ErrorKind::LegacyForm),
        ),
        2 => (
            "[LegacyNoInterfaceObject] interface I { constructor(); };",
            Some(types::ErrorKind::LegacyConstructor),
        ),
        3 => (
            "[LegacyNoInterfaceObject] interface I { static attribute long value; };",
            None,
        ),
        4 => (
            "[LegacyOverrideBuiltIns] interface I {};",
            Some(types::ErrorKind::LegacyGetter),
        ),
        5 => (
            "[LegacyOverrideBuiltIns] partial interface I { getter any (DOMString key); }; interface I {};",
            None,
        ),
        6 => (
            "interface I { getter any (DOMString key); }; [LegacyOverrideBuiltIns] partial interface I {};",
            Some(types::ErrorKind::LegacyGetter),
        ),
        7 => (
            "namespace NS {}; [LegacyNamespace=NS] interface I {};",
            None,
        ),
        8 => (
            "namespace NS {}; [LegacyNamespace=Missing] interface I {};",
            Some(types::ErrorKind::LegacyNamespaceTarget),
        ),
        9 => (
            "namespace NS {}; [LegacyNoInterfaceObject,LegacyNamespace=NS] interface I {};",
            Some(types::ErrorKind::LegacyConflict),
        ),
        10 => (
            "interface I { [LegacyLenientThis] static attribute long value; };",
            Some(types::ErrorKind::LegacyPlacement),
        ),
        11 => (
            "namespace N { [LegacyUnforgeable] undefined run(); };",
            None,
        ),
        12 => (
            "interface I { [LegacyUnforgeable] undefined run(); static undefined run(); };",
            Some(types::ErrorKind::LegacyOverload),
        ),
        13 => (
            "interface mixin M { [LegacyUnforgeable] undefined run(); }; interface I { static undefined run(); }; I includes M;",
            Some(types::ErrorKind::LegacyOverload),
        ),
        14 => (
            "interface mixin M { [LegacyUnforgeable] attribute long value; }; interface A {}; interface B : A {}; A includes M; B includes M;",
            Some(types::ErrorKind::LegacyShadow),
        ),
        _ => (
            "[Custom=(LegacyNoInterfaceObject)] interface I { [Other=LegacyUnforgeable] undefined run(); };",
            None,
        ),
    };
    check(s, kind, |_, _, _| {});
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn four_forests_and_all_16_flag_and_16_owner_kind_masks() {
        for shape in 0..4 {
            for flags in 0..16 {
                for mixins in 0..16 {
                    hierarchy(shape, flags, mixins);
                }
            }
        }
    }
    #[test]
    fn no_object_and_unenumerable_matrices_cover_all_flag_and_getter_cases() {
        for p in 0..2 {
            for c in 0..2 {
                no_object(p, c);
                for pg in 0..2 {
                    for cg in 0..2 {
                        unenumerable(p, c, pg, cg);
                    }
                }
            }
        }
    }
    #[test]
    fn sixteen_literal_placement_and_namespace_cases() {
        for row in 0..16 {
            placement(row);
        }
    }
    #[test]
    fn sixty_four_mixed_entry_sequences() {
        for n in 0u8..64 {
            let data: Vec<_> = (0..10).map(|at| n.wrapping_add(at * 11)).collect();
            model(&data);
        }
    }
}
