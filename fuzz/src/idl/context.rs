//! Independent header/member condition matrices and overload/placement tables.
use super::*;
const FLAGS: [&str; 4] = [
    "",
    "[SecureContext]",
    "[CrossOriginIsolated]",
    "[SecureContext,CrossOriginIsolated]",
];
pub(super) fn model(data: &[u8]) {
    let b = |n| data.get(n).copied().unwrap_or(0);
    inheritance(b(0), b(1));
    members(b(2), b(3), b(4));
    overloads(b(5), b(6), b(7));
    placement(b(8));
}
fn check(source: &str, expected: Option<types::ErrorKind>) {
    let b = Budget::new(120_000);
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
    .expect("context model names");
    let m = members::build_within(
        &i,
        members::Limits {
            records: 1024,
            visits: 4096,
        },
        &b,
    )
    .expect("context model members");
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
        let e = t.expect_err("independent invalid context");
        assert_eq!(e.kind, expected, "{source}");
        assert!(source.get(e.location.unwrap().span).is_some());
    } else {
        check_types(&i, &m, &t.expect("independently permitted context"));
    }
}
fn inheritance(parent: u8, child: u8) {
    let p = usize::from(parent % 4);
    let c = usize::from(child % 4);
    let source = format!(
        "{} interface Parent {{}}; {} interface Child : Parent {{}};",
        FLAGS[p], FLAGS[c]
    );
    // Explicit row-major acceptance matrix: flags are none, secure, isolated, both.
    const ALLOWED: [[bool; 4]; 4] = [
        [true, true, true, false],
        [false, true, false, false],
        [false, false, true, false],
        [false, false, false, false],
    ];
    let expected = if p == 3 || c == 3 {
        Some(types::ErrorKind::ContextAttributeConflict)
    } else if !ALLOWED[p][c] {
        Some(types::ErrorKind::ContextAttributeInheritance)
    } else {
        None
    };
    check(&source, expected);
}
fn members(base: u8, fragment: u8, member: u8) {
    let a = usize::from(base % 4);
    let p = usize::from(fragment % 4);
    let m = usize::from(member % 4);
    let source = format!(
        "{} interface I {{}}; {} partial interface I {{ {} undefined run(); }};",
        FLAGS[a], FLAGS[p], FLAGS[m]
    );
    let expected =
        if a == 3 || p == 3 || m == 3 || (p == 1 && a == 2) || (m == 1 && (a == 2 || p == 2)) {
            Some(types::ErrorKind::ContextAttributeConflict)
        } else if (m == 1 && (a == 1 || p == 1)) || (m == 2 && (a == 2 || p == 2)) {
            Some(types::ErrorKind::ContextAttributeRedundant)
        } else {
            None
        };
    check(&source, expected);
}
fn overloads(first: u8, second: u8, separate: u8) {
    let a = usize::from(first % 3);
    let b = usize::from(second % 3);
    let separate = separate & 1 != 0;
    let source = format!(
        "interface I {{ {} undefined run(long value); {} {} undefined run(DOMString value); }};",
        FLAGS[a],
        FLAGS[b],
        if separate { "static" } else { "" }
    );
    check(
        &source,
        (!separate && a != b).then_some(types::ErrorKind::ContextAttributeOverload),
    );
}
fn placement(row: u8) {
    let (source, expected) = match row % 16 {
        0 => (
            "[SecureContext] callback interface C { undefined run(); };",
            None,
        ),
        1 => (
            "callback interface C { [SecureContext] undefined run(); };",
            Some(types::ErrorKind::ContextAttributePlacement),
        ),
        2 => (
            "[SecureContext] dictionary D {};",
            Some(types::ErrorKind::ContextAttributePlacement),
        ),
        3 => (
            "interface I { undefined run([CrossOriginIsolated] long value); };",
            Some(types::ErrorKind::ContextAttributePlacement),
        ),
        4 => (
            "interface I { [SecureContext=Window] undefined run(); };",
            Some(types::ErrorKind::ContextAttributeForm),
        ),
        5 => (
            "interface I { [CrossOriginIsolated()] undefined run(); };",
            Some(types::ErrorKind::ContextAttributeForm),
        ),
        6 => ("interface I { [Unscopable] attribute long value; };", None),
        7 => (
            "interface I { [Unscopable] static attribute long value; };",
            Some(types::ErrorKind::ContextAttributePlacement),
        ),
        8 => (
            "namespace N { [Unscopable] readonly attribute long value; };",
            Some(types::ErrorKind::ContextAttributePlacement),
        ),
        9 => ("namespace N { [Unscopable] undefined run(); };", None),
        10 => (
            "interface I { [Unscopable] getter long (DOMString key); };",
            Some(types::ErrorKind::ContextAttributePlacement),
        ),
        11 => (
            "interface I { [Unscopable] getter long item(DOMString key); };",
            None,
        ),
        12 => (
            "interface mixin M { [SecureContext] undefined run(); }; [CrossOriginIsolated] interface I {}; I includes M;",
            Some(types::ErrorKind::ContextAttributeConflict),
        ),
        13 => (
            "[SecureContext] interface mixin M { undefined run(); }; [CrossOriginIsolated] interface I {}; I includes M;",
            None,
        ),
        14 => (
            "interface I { [Custom=(SecureContext,CrossOriginIsolated)] undefined run(); };",
            None,
        ),
        _ => (
            "interface I { [SecureContext,SecureContext,Unscopable] undefined run(); };",
            None,
        ),
    };
    check(source, expected);
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inheritance_matrix_covers_all_16_parent_child_pairs() {
        for p in 0..4 {
            for c in 0..4 {
                inheritance(p, c);
            }
        }
    }
    #[test]
    fn member_matrix_covers_all_64_base_partial_member_cases() {
        for a in 0..4 {
            for p in 0..4 {
                for m in 0..4 {
                    members(a, p, m);
                }
            }
        }
    }
    #[test]
    fn overload_matrix_covers_all_18_flag_and_static_pairs() {
        for a in 0..3 {
            for b in 0..3 {
                for s in 0..2 {
                    overloads(a, b, s);
                }
            }
        }
    }
    #[test]
    fn placements_and_mixed_inputs_cover_16_cases_and_64_entry_sequences() {
        for row in 0..16 {
            placement(row);
        }
        for n in 0u8..64 {
            let data: Vec<_> = (0..9).map(|at| n.wrapping_add(at * 9)).collect();
            model(&data);
        }
    }
}
