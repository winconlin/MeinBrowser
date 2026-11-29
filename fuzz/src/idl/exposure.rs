//! Independent finite-set algebra, requirement tables and host intersections.
use super::*;
use mb_webidl::exposure as api;
const GLOBALS: &str =
    "[Global=Window,Exposed=*] interface Win {}; [Global=Worker,Exposed=*] interface Work {};";
const SETS: [&str; 4] = ["Window", "Worker", "(Window,Worker)", "*"];
const MASKS: [u8; 4] = [1, 2, 3, 255];
fn limits() -> api::Limits {
    api::Limits {
        source_nodes: 8192,
        names: 1024,
        sets: 1024,
        references: 4096,
        members: 1024,
        includes: 1024,
    }
}
pub(super) fn raw(
    i: &index::Index<'_>,
    m: &members::Members<'_>,
    t: &types::Types,
    sources: &[&str],
    budget: &Budget,
) {
    match api::build_within(i, m, t, limits(), budget) {
        Ok(plan) => verify(i, m, t, &plan),
        Err(error) => {
            if let Some(at) = error.location {
                assert!(
                    sources
                        .get(at.source)
                        .and_then(|s| s.get(at.span))
                        .is_some()
                );
            }
            if let api::ErrorKind::Exhausted(reason) = error.kind {
                assert_eq!(budget.exhausted(), Some(reason));
            }
        }
    }
}
fn view(t: &types::Types, v: api::View<'_>) {
    if let Some(names) = v.names() {
        let mut previous = None;
        for name in names {
            assert!(t.global_interfaces(name).is_some());
            assert!(v.contains_global_name(name));
            assert!(previous.is_none_or(|p: &str| p < name));
            previous = Some(name);
        }
    } else {
        assert!(v.is_all());
    }
}
fn verify(i: &index::Index<'_>, m: &members::Members<'_>, t: &types::Types, plan: &api::Exposure) {
    for (id, d) in i.definitions() {
        if matches!(
            d.kind,
            index::DefinitionKind::Interface | index::DefinitionKind::Namespace
        ) {
            assert!(plan.own_definition(id).is_some());
        }
        if let Some(v) = plan.own_definition(id) {
            view(t, v);
        }
        for member in m.members(id).unwrap() {
            if matches!(
                d.kind,
                index::DefinitionKind::Interface | index::DefinitionKind::Namespace
            ) {
                view(
                    t,
                    plan.member(&member.location, None)
                        .expect("ordinary selection"),
                );
            }
        }
    }
}
fn check(
    source: &str,
    expected: Option<api::ErrorKind>,
    inspect: impl FnOnce(&index::Index<'_>, &members::Members<'_>, &api::Exposure),
) {
    let full = format!("{GLOBALS}{source}");
    let b = Budget::new(150_000);
    let i = index::build_within(
        &[&full],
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
    .expect("exposure model names");
    let m = members::build_within(
        &i,
        members::Limits {
            records: 1024,
            visits: 4096,
        },
        &b,
    )
    .expect("exposure model members");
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
    )
    .expect("exposure model types");
    let e = api::build_within(&i, &m, &t, limits(), &b);
    if let Some(kind) = expected {
        let error = e.expect_err("independently invalid exposure");
        assert_eq!(error.kind, kind, "{source}");
        assert!(full.get(error.location.unwrap().span).is_some());
    } else {
        let e = e.expect("independently permitted exposure");
        verify(&i, &m, &t, &e);
        inspect(&i, &m, &e);
    }
}
pub(super) fn model(data: &[u8]) {
    let b = |n| data.get(n).copied().unwrap_or(0);
    inheritance(b(0), b(1));
    partial(b(2), b(3));
    mixin(b(4), b(5));
    rules(b(6));
}
fn permitted(parent: usize, child: usize) -> bool {
    MASKS[parent] == 255 || (MASKS[child] != 255 && MASKS[child] & !MASKS[parent] == 0)
}
fn inheritance(a: u8, b: u8) {
    let a = usize::from(a % 4);
    let b = usize::from(b % 4);
    let source = format!(
        "[Exposed={}] interface A {{}}; [Exposed={}] interface B : A {{}};",
        SETS[a], SETS[b]
    );
    check(
        &source,
        (!permitted(a, b)).then_some(api::ErrorKind::Inheritance),
        |_, _, _| {},
    );
}
fn partial(a: u8, b: u8) {
    let a = usize::from(a % 4);
    let b = usize::from(b % 4);
    let source = format!(
        "[Exposed={}] partial interface I {{ undefined run(); }}; [Exposed={}] interface I {{}};",
        SETS[b], SETS[a]
    );
    check(
        &source,
        (!permitted(a, b)).then_some(api::ErrorKind::Subset),
        |i, m, e| {
            let member = &m.members(i.find("I").unwrap()).unwrap()[0];
            let v = e.member(&member.location, None).unwrap();
            assert_eq!(v.is_all(), b == 3);
            assert_eq!(v.contains_global_name("Window"), MASKS[b] & 1 != 0);
            assert_eq!(v.contains_global_name("Worker"), MASKS[b] & 2 != 0);
        },
    );
}
fn mixin(a: u8, b: u8) {
    let a = usize::from(a % 4);
    let b = usize::from(b % 4);
    let source = format!(
        "[Exposed={}] interface mixin M {{ undefined run(); }}; [Exposed={}] interface I {{}}; I includes M;",
        SETS[a], SETS[b]
    );
    let intersection = MASKS[a] & MASKS[b];
    check(&source, None, |i, m, e| {
        let member = &m.members(i.find_mixin("M").unwrap()).unwrap()[0];
        let v = e
            .member(&member.location, Some(i.find("I").unwrap()))
            .unwrap();
        assert_eq!(v.is_all(), intersection == 255);
        assert_eq!(v.contains_global_name("Window"), intersection & 1 != 0);
        assert_eq!(v.contains_global_name("Worker"), intersection & 2 != 0);
        if intersection == 0 {
            assert_eq!(v.names().unwrap().count(), 0);
        }
        assert!(e.member(&member.location, None).is_none());
        assert!(
            e.member(&member.location, Some(i.find("Win").unwrap()))
                .is_none()
        );
    });
}
fn rules(row: u8) {
    let (s, kind) = match row % 16 {
        0 => ("interface I {};", Some(api::ErrorKind::Missing)),
        1 => ("namespace N {};", Some(api::ErrorKind::Missing)),
        2 => ("callback interface C { undefined run(); };", None),
        3 => (
            "callback interface C { const long value=1; };",
            Some(api::ErrorKind::Missing),
        ),
        4 => (
            "[Exposed=Missing] interface I {};",
            Some(api::ErrorKind::UnknownGlobal),
        ),
        5 => (
            "[Exposed=(Window,Window)] interface I {};",
            Some(api::ErrorKind::DuplicateName),
        ),
        6 => ("[Exposed=()] interface I {};", Some(api::ErrorKind::Form)),
        7 => (
            "[Exposed=Window] dictionary D {};",
            Some(api::ErrorKind::Placement),
        ),
        8 => ("[Exposed=*,Custom=(Exposed)] interface I {};", None),
        9 => (
            "[Exposed=*] interface I {}; [Exposed=Window] partial interface I { [Exposed=Window] undefined run(); };",
            Some(api::ErrorKind::Redundant),
        ),
        10 => (
            "[Exposed=*] interface I { [Exposed=Window] undefined run(); undefined run(long value); };",
            Some(api::ErrorKind::Overload),
        ),
        11 => (
            "[Exposed=*] interface I { [Exposed=Window] undefined run(); [Exposed=Worker] static undefined run(); };",
            None,
        ),
        12 => (
            "[Exposed=*] namespace N { [Exposed=Window] undefined run(long value); }; [Exposed=Window] partial namespace N { undefined run(DOMString value); };",
            None,
        ),
        13 => (
            "[Exposed=*] namespace N { undefined run(long value); }; [Exposed=Window] partial namespace N { undefined run(DOMString value); };",
            Some(api::ErrorKind::Overload),
        ),
        14 => (
            "[Exposed=Window,Exposed=Worker] interface I {};",
            Some(api::ErrorKind::ConflictingAttributes),
        ),
        _ => (
            "[Exposed=Window] callback interface C { [Exposed=Window] undefined run(); };",
            Some(api::ErrorKind::Placement),
        ),
    };
    check(s, kind, |_, _, _| {});
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sixteen_interface_subset_pairs_match_independent_bitsets() {
        for a in 0..4 {
            for b in 0..4 {
                inheritance(a, b);
            }
        }
    }
    #[test]
    fn sixteen_partial_subset_pairs_match_independent_bitsets() {
        for a in 0..4 {
            for b in 0..4 {
                partial(a, b);
            }
        }
    }
    #[test]
    fn sixteen_mixin_host_intersections_include_empty_and_wildcard() {
        for a in 0..4 {
            for b in 0..4 {
                mixin(a, b);
            }
        }
    }
    #[test]
    fn sixteen_rule_rows_and_64_mixed_entry_sequences() {
        for row in 0..16 {
            rules(row);
        }
        for n in 0u8..64 {
            let data: Vec<_> = (0..7).map(|at| n.wrapping_add(at * 13)).collect();
            model(&data);
        }
    }
}
