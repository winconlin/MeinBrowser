//! Independent global-name sets and literal declaration-rule tables.
use super::*;
const NAMES: [&str; 3] = ["Window", "Worker", "Shared"];
const HEADERS: [&str; 8] = [
    "",
    "[Global=Window]",
    "[Global=Worker]",
    "[Global=(Window,Worker)]",
    "[Global=Shared]",
    "[Global=(Window,Shared)]",
    "[Global=(Worker,Shared)]",
    "[Global=(Window,Worker,Shared)]",
];
pub(super) fn model(data: &[u8]) {
    let b = |n| data.get(n).copied().unwrap_or(0);
    names(b(0), b(1));
    rules(b(2));
    partial(b(3));
    collisions(b(4));
}
fn check(sources: &[&str], expected: Option<types::ErrorKind>) {
    let b = Budget::new(120_000);
    let i = index::build_within(
        sources,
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
    .expect("global model names");
    let m = members::build_within(
        &i,
        members::Limits {
            records: 1024,
            visits: 4096,
        },
        &b,
    )
    .expect("global model members");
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
    if let Some(expected) = expected {
        let e = t.expect_err("independently invalid global declaration");
        assert_eq!(e.kind, expected, "{sources:?}");
        let at = e.location.expect("source position");
        assert!(sources[at.source].get(at.span).is_some());
    } else {
        let t = t.expect("independently valid global declaration");
        check_types(&i, &m, &t);
    }
}
fn names(a: u8, b: u8) {
    let a = usize::from(a % 8);
    let b = usize::from(b % 8);
    let first = format!("{} interface A {{}};", HEADERS[a]);
    let second = format!("{} interface B {{}};", HEADERS[b]);
    let sources = [first.as_str(), second.as_str()];
    let budget = Budget::new(120_000);
    let i = index::build_within(
        &sources,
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
        &budget,
    )
    .unwrap();
    let m = members::build_within(
        &i,
        members::Limits {
            records: 1024,
            visits: 4096,
        },
        &budget,
    )
    .unwrap();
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
        &budget,
    )
    .unwrap();
    check_types(&i, &m, &t);
    assert_eq!(t.globals().len(), (a | b).count_ones() as usize);
    for (n, name) in NAMES.into_iter().enumerate() {
        let expected: Vec<_> = [(a, "A"), (b, "B")]
            .into_iter()
            .filter(|(mask, _)| mask & (1 << n) != 0)
            .map(|(_, owner)| i.find(owner).unwrap())
            .collect();
        assert_eq!(t.global_interfaces(name).unwrap_or(&[]), expected);
    }
    assert!(t.global_interfaces("A").is_none());
    assert!(t.global_interfaces("B").is_none());
    assert!(t.global_interfaces("worker").is_none());
}
fn rules(row: u8) {
    let (source, expected) = match row % 16 {
        0 => ("[Global=Worker] interface I {};", None),
        1 => (
            "[Global] interface I {};",
            Some(types::ErrorKind::GlobalForm),
        ),
        2 => (
            "[Global=*] interface I {};",
            Some(types::ErrorKind::GlobalForm),
        ),
        3 => (
            "[Global=()] interface I {};",
            Some(types::ErrorKind::GlobalForm),
        ),
        4 => (
            "[Global=Worker] interface mixin M {};",
            Some(types::ErrorKind::GlobalPlacement),
        ),
        5 => (
            "[Global=Worker] namespace N {};",
            Some(types::ErrorKind::GlobalPlacement),
        ),
        6 => (
            "interface I { [Global=Worker] undefined run(); };",
            Some(types::ErrorKind::GlobalPlacement),
        ),
        7 => (
            "[Global=Worker] interface I { constructor(); };",
            Some(types::ErrorKind::GlobalMember),
        ),
        8 => (
            "[Global=Worker] interface I { readonly attribute unsigned long length; getter long (unsigned long key); };",
            Some(types::ErrorKind::GlobalMember),
        ),
        9 => (
            "[Global=Worker] interface I { getter long (DOMString key); setter undefined (DOMString key, long value); };",
            Some(types::ErrorKind::GlobalMember),
        ),
        10 => (
            "[Global=Worker] interface I { getter any (DOMString key); deleter boolean (DOMString key); };",
            None,
        ),
        11 => (
            "[Global=Worker,LegacyOverrideBuiltIns] interface I {};",
            Some(types::ErrorKind::GlobalLegacyOverride),
        ),
        12 => (
            "[LegacyOverrideBuiltIns] interface A {}; interface B : A {}; [Global=Worker] interface I : B {};",
            Some(types::ErrorKind::GlobalLegacyOverride),
        ),
        13 => (
            "[Custom=(Global,LegacyOverrideBuiltIns)] interface A {}; [Global=Worker] interface I : A {};",
            None,
        ),
        14 => (
            "[Global=(Worker,Worker),Global=Worker] interface I {};",
            None,
        ),
        _ => (
            "[Global=(Worker,*)] interface I {};",
            Some(types::ErrorKind::GlobalForm),
        ),
    };
    check(&[source], expected);
}
fn partial(row: u8) {
    let (source, expected) = match row % 8 {
        0 => (
            "[Global=Worker] interface I {}; partial interface I {};",
            None,
        ),
        1 => (
            "[Global=Worker] partial interface I { getter any (Key key); }; interface I {}; typedef DOMString Key;",
            None,
        ),
        2 => (
            "interface I { getter any (DOMString key); }; [Global=Worker] partial interface I {};",
            Some(types::ErrorKind::GlobalPartialGetter),
        ),
        3 => (
            "interface I {}; partial interface I { getter any (DOMString key); }; [Global=Worker] partial interface I {};",
            Some(types::ErrorKind::GlobalPartialGetter),
        ),
        4 => (
            "interface I { constructor(); }; [Global=Worker] partial interface I { getter any (DOMString key); };",
            Some(types::ErrorKind::GlobalMember),
        ),
        5 => (
            "[Global=Worker] interface I {}; partial interface I { getter long (DOMString key); setter undefined (DOMString key, long value); };",
            Some(types::ErrorKind::GlobalMember),
        ),
        6 => (
            "interface A { constructor(); undefined run(); undefined run(long value); }; [Global=Worker] interface I : A { undefined run(); };",
            None,
        ),
        _ => (
            "interface A {}; [Global=Worker] partial interface A { getter any (DOMString key); }; interface I : A {};",
            Some(types::ErrorKind::GlobalInheritance),
        ),
    };
    check(&[source], expected);
}
fn collisions(row: u8) {
    let (source, expected) = match row % 8 {
        0 => (
            "[Global=Worker] interface I { undefined run(); undefined run(long value); };",
            Some(types::ErrorKind::GlobalDuplicateMember),
        ),
        1 => (
            "interface I { undefined run(); undefined run(long value); };",
            None,
        ),
        2 => (
            "[Global=Worker] interface I { undefined run(); static undefined run(); };",
            Some(types::ErrorKind::GlobalDuplicateMember),
        ),
        3 => (
            "interface I { undefined run(); static undefined run(); };",
            None,
        ),
        4 => (
            "interface mixin M { undefined run(); undefined run(long value); }; [Global=Worker] interface I {}; I includes M;",
            Some(types::ErrorKind::GlobalDuplicateMember),
        ),
        5 => (
            "interface mixin M { undefined run(); undefined run(long value); }; interface I {}; I includes M;",
            None,
        ),
        6 => (
            "interface mixin M { undefined run(); }; [Global=Worker] interface I { static undefined run(); }; I includes M;",
            Some(types::ErrorKind::GlobalDuplicateMember),
        ),
        _ => (
            "interface mixin M { undefined run(); }; interface I { static undefined run(); }; I includes M;",
            None,
        ),
    };
    check(&[source], expected);
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn global_names_cover_all_64_two_interface_sets() {
        for a in 0..8 {
            for b in 0..8 {
                names(a, b);
            }
        }
    }
    #[test]
    fn literal_rule_table_covers_16_forms_placements_and_members() {
        for row in 0..16 {
            rules(row);
        }
    }
    #[test]
    fn eight_partial_and_eight_collision_cases_keep_member_boundaries() {
        for row in 0..8 {
            partial(row);
            collisions(row);
        }
    }
    #[test]
    fn mixed_entry_sequences_cover_64_inputs() {
        for n in 0u8..64 {
            model(&[
                n,
                n.wrapping_add(5),
                n.wrapping_add(11),
                n.wrapping_add(17),
                n.wrapping_add(23),
            ]);
        }
    }
}
