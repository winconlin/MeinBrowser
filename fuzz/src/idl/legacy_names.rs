//! Independent declaration-role matrix, signature cases and Window exposure sets.
use super::*;
use mb_webidl::exposure as exposed;
#[derive(Clone, Copy)]
enum Expected {
    Ok,
    Syntax,
    Index(index::ErrorKind),
    Member(members::ErrorKind),
    Type(types::ErrorKind),
    Exposure(exposed::ErrorKind),
}
pub(super) fn metadata(i: &index::Index<'_>, m: &members::Members<'_>, t: &types::Types) {
    let mut names = std::collections::BTreeSet::new();
    for (id, d) in i.definitions() {
        if let Some(aliases) = t.legacy_window_aliases(id) {
            assert_eq!(d.kind, index::DefinitionKind::Interface);
            assert!(!aliases.is_empty());
            for a in aliases {
                assert!(names.insert(a.name.as_str()));
                assert!(!a.name.starts_with('_'));
                assert!(!matches!(a.name.as_str(), "constructor" | "toString"));
                let source = i.document(a.location.source).unwrap().source();
                assert_eq!(source.get(a.location.span.clone()), Some(a.name.as_str()));
            }
        }
        for f in m.factories(id).unwrap() {
            assert_eq!(d.kind, index::DefinitionKind::Interface);
            assert!(!f.identifier.name.starts_with('_'));
            assert!(f.signature.result.is_none());
            for a in m.arguments(&f.signature).unwrap() {
                assert!(t.at(a.identifier.location.source, a.ty).is_some());
            }
        }
    }
}
fn check(
    source: &str,
    expected: Expected,
    profile: bool,
    inspect: impl FnOnce(&index::Index<'_>, &members::Members<'_>, &types::Types),
) {
    let b = Budget::new(200_000);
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
    );
    if let Expected::Syntax = expected {
        assert!(matches!(
            i.unwrap_err().kind,
            index::ErrorKind::Parser(parser::ErrorKind::Syntax { .. })
        ));
        return;
    }
    if let Expected::Index(kind) = expected {
        assert_eq!(i.unwrap_err().kind, kind);
        return;
    }
    let i = i.expect("factory model names");
    check_index(&i);
    let m = members::build_within(
        &i,
        members::Limits {
            records: 1024,
            visits: 4096,
        },
        &b,
    );
    if let Expected::Member(kind) = expected {
        assert_eq!(m.unwrap_err().kind, kind);
        return;
    }
    let m = m.expect("factory model members");
    check_members(&i, &m);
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
    if let Expected::Type(kind) = expected {
        let e = t.unwrap_err();
        assert_eq!(e.kind, kind, "{source}");
        assert!(source.get(e.location.unwrap().span).is_some());
        return;
    }
    let t = t.expect("factory model types");
    check_types(&i, &m, &t);
    if profile {
        let e = exposed::build_within(
            &i,
            &m,
            &t,
            exposed::Limits {
                source_nodes: 8192,
                names: 1024,
                sets: 1024,
                references: 4096,
                members: 1024,
                includes: 1024,
            },
            &b,
        );
        if let Expected::Exposure(kind) = expected {
            assert_eq!(e.unwrap_err().kind, kind);
            return;
        }
        e.expect("valid alias exposure");
    }
    assert!(matches!(expected, Expected::Ok));
    inspect(&i, &m, &t);
}
pub(super) fn model(data: &[u8]) {
    let b = |n| data.get(n).copied().unwrap_or(0);
    roles(b(0));
    signature(b(1));
    nested(b(2));
    window(b(3), b(4));
}
fn roles(row: u8) {
    let a_factory = row & 1 != 0;
    let b_factory = row & 2 != 0;
    let separate = row & 4 != 0;
    let same = row & 8 != 0;
    let attr = |factory, name: &str| {
        if factory {
            format!("LegacyFactoryFunction={name}()")
        } else {
            format!("LegacyWindowAlias={name}")
        }
    };
    let a = attr(a_factory, "Export");
    let second = if same { "Export" } else { "Other" };
    let b = attr(b_factory, second);
    let source = if separate {
        format!("[{a}] interface A {{}}; [{b}] interface B {{}};")
    } else {
        format!("[{a},{b}] interface A {{}};")
    };
    let expected = if !separate && !a_factory && !b_factory {
        Expected::Type(types::ErrorKind::LegacyAliasDuplicate)
    } else if same && !(a_factory && b_factory && !separate) {
        Expected::Type(types::ErrorKind::LegacyNameCollision)
    } else {
        Expected::Ok
    };
    check(&source, expected, false, |i, m, t| {
        assert_eq!(
            m.factory_count(),
            usize::from(a_factory) + usize::from(b_factory)
        );
        let aliases: usize = i
            .definitions()
            .map(|(id, _)| {
                t.legacy_window_aliases(id)
                    .map_or(0, <[types::WindowAlias]>::len)
            })
            .sum();
        assert_eq!(aliases, usize::from(!a_factory) + usize::from(!b_factory));
    });
}
fn signature(row: u8) {
    let (source, expected) = match row % 8 {
        0 => (
            "typedef long N; [LegacyFactoryFunction=Make(N value)] interface I {};",
            Expected::Ok,
        ),
        1 => (
            "[LegacyFactoryFunction=Make(optional octet value=256)] interface I {};",
            Expected::Type(types::ErrorKind::DefaultValue),
        ),
        2 => (
            "[LegacyFactoryFunction=Make(long value,long _value)] interface I {};",
            Expected::Member(members::ErrorKind::DuplicateArgument),
        ),
        3 => (
            "[LegacyFactoryFunction=Make(long... values,long tail)] interface I {};",
            Expected::Member(members::ErrorKind::VariadicNotLast),
        ),
        4 => (
            "[LegacyFactoryFunction=Make(Missing value)] interface I {};",
            Expected::Index(index::ErrorKind::UnknownType),
        ),
        5 => (
            "[LegacyFactoryFunction=Make([Clamp] DOMString value)] interface I {};",
            Expected::Type(types::ErrorKind::TypeAttributeTarget),
        ),
        6 => (
            "[LegacyFactoryFunction=Make(FrozenArray<long> value)] interface I {};",
            Expected::Type(types::ErrorKind::FrozenArrayUse),
        ),
        _ => (
            "[LegacyFactoryFunction=Make] interface I {};",
            Expected::Syntax,
        ),
    };
    check(source, expected, false, |_, m, _| {
        assert_eq!(m.factory_count(), 1);
        assert_eq!(m.argument_count(), 1);
    });
}
fn nested(depth: u8) {
    let depth = usize::from(depth % 8);
    let source = format!(
        "typedef long N; [LegacyFactoryFunction=Make({}N{} value)] interface I {{}};",
        "sequence<".repeat(depth),
        ">".repeat(depth)
    );
    check(&source, Expected::Ok, false, |i, m, t| {
        let f = &m.factories(i.find("I").unwrap()).unwrap()[0];
        let arg = &m.arguments(&f.signature).unwrap()[0];
        let category = if depth == 0 {
            types::Category::Primitive
        } else {
            types::Category::Sequence
        };
        assert_eq!(t.category(t.at(0, arg.ty).unwrap()), Some(category));
        assert_eq!(i.sources(), 1);
    });
}
fn window(set: u8, has_window: u8) {
    let row = usize::from(set % 4);
    let present = has_window & 1 != 0;
    let sets = ["Window", "Worker", "(Window,Worker)", "*"];
    let globals = if present {
        "[Global=(Window,Worker),Exposed=*] interface Scope {};"
    } else {
        "[Global=Worker,Exposed=*] interface Scope {};"
    };
    let source = format!(
        "{globals}[Exposed={},LegacyWindowAlias=Other] interface I {{}};",
        sets[row]
    );
    let expected = if !present && (row == 0 || row == 2) {
        Expected::Exposure(exposed::ErrorKind::UnknownGlobal)
    } else if !present || row == 1 {
        Expected::Exposure(exposed::ErrorKind::WindowAlias)
    } else {
        Expected::Ok
    };
    check(&source, expected, true, |_, _, _| {});
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sixteen_role_scope_and_name_pairs_have_independent_collision_expectations() {
        for row in 0..16 {
            roles(row);
        }
    }
    #[test]
    fn eight_signature_failure_rows_and_eight_nested_alias_shapes() {
        for row in 0..8 {
            signature(row);
            nested(row);
        }
    }
    #[test]
    fn eight_window_global_and_exposure_set_combinations() {
        for set in 0..4 {
            for present in 0..2 {
                window(set, present);
            }
        }
    }
    #[test]
    fn sixty_four_mixed_factory_alias_entry_sequences() {
        for n in 0u8..64 {
            model(&[
                n,
                n.wrapping_add(7),
                n.wrapping_add(11),
                n.wrapping_add(19),
                n.wrapping_add(23),
            ]);
        }
    }
}
