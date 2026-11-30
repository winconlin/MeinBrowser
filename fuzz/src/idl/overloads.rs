//! Small materialized oracle versus compact effective tuples and arity queries.
use super::*;
use mb_webidl::overloads as plan;
use plan::Optionality::{self, Optional, Required, Variadic};

fn limits() -> plan::Limits {
    plan::Limits {
        definitions: 1024,
        groups: 1024,
        callables: 1024,
        arguments: 2048,
        includes: 1024,
        entries: 8192,
        arity: 64,
    }
}
fn observed(error: plan::Error, sources: &[&str], budget: &Budget) {
    if let Some(at) = error.location {
        assert!(
            sources
                .get(at.source)
                .and_then(|s| s.get(at.span))
                .is_some()
        );
    }
    if let plan::ErrorKind::Exhausted(reason) = error.kind {
        assert_eq!(budget.exhausted(), Some(reason));
    }
}
pub(super) fn raw(
    i: &index::Index<'_>,
    m: &members::Members<'_>,
    t: &types::Types,
    sources: &[&str],
    b: &Budget,
) {
    let c = match plan::build_within(i, m, t, limits(), b) {
        Ok(c) => c,
        Err(e) => {
            observed(e, sources, b);
            return;
        }
    };
    for g in c.groups() {
        for id in g.callables() {
            let callable = c.callable(*id).unwrap();
            assert_eq!(callable.owner, g.declaring());
            assert!(i.definition(callable.owner).is_some());
            for arg in c.arguments(*id).unwrap() {
                assert!(t.get(arg.ty).is_some());
                assert!(
                    sources[arg.location.source]
                        .get(arg.location.span.clone())
                        .is_some()
                );
            }
        }
        match g.candidates_within(3, b) {
            Ok(candidates) => {
                for tuple in candidates.tuples() {
                    assert!(g.callables().contains(&tuple.callable()));
                    assert_eq!(tuple.len(), candidates.argument_count());
                    assert!(tuple.argument(tuple.len()).is_none());
                }
            }
            Err(e) => {
                observed(e, sources, b);
                return;
            }
        }
    }
    super::overload_types::raw(i, t, &c, sources, b);
}
fn check(
    source: &str,
    expected: Option<plan::ErrorKind>,
    f: impl FnOnce(&index::Index<'_>, &types::Types, &plan::Catalog<'_>),
) {
    let b = Budget::new(200_000);
    let i = index::build_within(
        &[source],
        index::Limits {
            sources: 1,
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
    .expect("oracle names");
    let m = members::build_within(
        &i,
        members::Limits {
            records: 1024,
            visits: 4096,
        },
        &b,
    )
    .expect("oracle members");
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
    .expect("oracle types");
    let c = plan::build_within(&i, &m, &t, limits(), &b);
    if let Some(kind) = expected {
        let e = c.unwrap_err();
        assert_eq!(e.kind, kind, "{source}");
        assert!(source.get(e.location.unwrap().span).is_some());
    } else {
        f(&i, &t, &c.expect("oracle catalog"));
    }
}

type Signature = Vec<(u8, Optionality)>;
// Direct transcription of the standard into materialized small lists. The
// production implementation stores only original arguments and virtual widths.
fn oracle(signatures: &[Signature], active: &[usize], n: usize) -> Vec<(usize, Signature)> {
    let maxarg = active
        .iter()
        .map(|&id| signatures[id].len())
        .max()
        .unwrap_or(0);
    let maximum = maxarg.max(n);
    let mut rows = Vec::new();
    for &id in active {
        let args = &signatures[id];
        rows.push((id, args.clone()));
        if args.last().is_some_and(|a| a.1 == Variadic) {
            let mut extended = args.clone();
            while extended.len() < maximum {
                extended.push(*args.last().unwrap());
                rows.push((id, extended.clone()));
            }
        }
        let mut shorter = args.clone();
        while shorter.last().is_some_and(|a| a.1 != Required) {
            shorter.pop();
            rows.push((id, shorter.clone()));
        }
    }
    rows
}
fn compare(
    tuple: plan::Tuple<'_, '_>,
    expected: &(usize, Signature),
    ids: &[plan::CallableId],
    t: &types::Types,
) {
    assert_eq!(tuple.callable(), ids[expected.0]);
    assert_eq!(tuple.len(), expected.1.len());
    assert!(tuple.argument(tuple.len()).is_none());
    for (at, &(class, optionality)) in expected.1.iter().enumerate() {
        let arg = tuple.argument(at).unwrap();
        assert_eq!(arg.optionality, optionality);
        let expected = match class {
            0 => types::Kind::Atom(types::Atom::Primitive(types::Primitive::Long)),
            1 => types::Kind::Atom(types::Atom::String(types::StringType::DOMString)),
            _ => types::Kind::Atom(types::Atom::Primitive(types::Primitive::Boolean)),
        };
        assert_eq!(t.get(arg.ty).unwrap().kind, expected);
    }
}
fn signatures(data: &[u8]) {
    let byte = |at| data.get(at).copied().unwrap_or(0);
    let mut signatures = Vec::new();
    let mut source = String::from("interface I {");
    for id in 0..usize::from(byte(0) % 3 + 1) {
        let width = usize::from(byte(id * 3 + 1) % 4 + 1);
        let mask = byte(id * 3 + 2);
        let mut signature = Vec::new();
        source.push_str("undefined run(");
        for at in 0..width {
            if at != 0 {
                source.push(',');
            }
            // Keep the first required: generated overloads need not be type-
            // distinguishable, but never have two empty effective tuples.
            let o = if at == 0 {
                Required
            } else if at + 1 == width && mask & 128 != 0 {
                Variadic
            } else if mask & (1 << at) != 0 {
                Optional
            } else {
                Required
            };
            let class = byte(id * 3 + 3).wrapping_add(at as u8) % 3;
            if o == Optional {
                source.push_str("optional ");
            }
            source.push_str(["long", "DOMString", "boolean"][usize::from(class)]);
            if o == Variadic {
                source.push_str("...");
            }
            source.push_str(&format!(" a{at}"));
            signature.push((class, o));
        }
        source.push_str(");");
        signatures.push(signature);
    }
    source.push_str("};");
    let n = usize::from(byte(12) % 8);
    let mask = byte(13);
    check(&source, None, |i, t, c| {
        let g = c
            .own(i.find("I").unwrap(), plan::Key::Regular("run"))
            .unwrap();
        let ids = g.callables();
        let all: Vec<_> = (0..signatures.len()).collect();
        let expected = oracle(&signatures, &all, n);
        let actual: Vec<_> = g.effective_within(n, &Budget::new(1000)).unwrap().collect();
        assert_eq!(actual.len(), expected.len());
        for (a, e) in actual.iter().zip(&expected) {
            compare(*a, e, ids, t);
        }
        let min = oracle(&signatures, &all, 0)
            .iter()
            .map(|r| r.1.len())
            .min()
            .unwrap();
        assert_eq!(g.function_length(), min);
        let active: Vec<_> = all.into_iter().filter(|id| mask & (1 << id) != 0).collect();
        let expected = oracle(&signatures, &active, n);
        let count = expected.iter().map(|r| r.1.len()).max().unwrap_or(0).min(n);
        let expected: Vec<_> = expected
            .into_iter()
            .filter(|r| r.1.len() == count)
            .collect();
        let actual = g
            .candidates_filtered_within(
                n,
                |id| active.iter().any(|&at| ids[at] == id),
                &Budget::new(1000),
            )
            .unwrap();
        assert_eq!(actual.argument_count(), count);
        assert_eq!(actual.tuples().len(), expected.len());
        for (a, e) in actual.tuples().iter().zip(&expected) {
            compare(*a, e, ids, t);
        }
        assert_eq!(
            actual.decision(),
            match expected.as_slice() {
                [] => plan::ArityMatch::NoMatch,
                [one] => plan::ArityMatch::UniqueByArity(ids[one.0]),
                _ => plan::ArityMatch::NeedsTypeResolution,
            }
        );
    });
}
fn returns(row: u8) {
    let a = row & 1 != 0;
    let b = row & 2 != 0;
    let static_b = row & 4 != 0;
    let source = format!(
        "typedef Promise<long> P; interface I {{ {} run(long a); {}{} run(DOMString b); }};",
        if a { "P" } else { "long" },
        if static_b { "static " } else { "" },
        if b { "P" } else { "long" }
    );
    check(
        &source,
        (a != b && !static_b).then_some(plan::ErrorKind::PromiseReturn),
        |_, _, _| {},
    );
}
fn zero(row: u8) {
    let source = match row % 4 {
        0 => "interface I { undefined run(); undefined run(optional long x); };",
        1 => "interface I { constructor(); constructor(long... values); };",
        2 => {
            "[LegacyFactoryFunction=Make(),LegacyFactoryFunction=Make(optional long x)] interface I {};"
        }
        _ => "interface I { undefined run(long... values); undefined run(optional DOMString x); };",
    };
    check(
        source,
        Some(plan::ErrorKind::ZeroArityAmbiguity),
        |_, _, _| {},
    );
}
fn mixin(row: u8) {
    let source = "interface mixin M { undefined run(long x); undefined run(DOMString x); }; interface I { static undefined run(boolean x); }; I includes M;";
    check(source, None, |i, _, c| {
        assert_eq!(c.group_count(), 2);
        let g = c
            .lookup_within(
                i.find("I").unwrap(),
                plan::Key::Regular("run"),
                &Budget::new(100),
            )
            .unwrap()
            .unwrap();
        assert_eq!(g.declaring(), i.find_mixin("M").unwrap());
        assert_eq!(g.target(), i.find("I").unwrap());
        assert!(!g.is_template());
        assert_eq!(
            g.candidates_within(usize::from(row % 8), &Budget::new(100))
                .unwrap()
                .tuples()
                .len(),
            if row.is_multiple_of(8) { 0 } else { 2 }
        );
    });
}
pub(super) fn model(data: &[u8]) {
    signatures(data);
    returns(data.first().copied().unwrap_or(0));
    zero(data.get(1).copied().unwrap_or(0));
    mixin(data.get(2).copied().unwrap_or(0));
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn materialized_oracle_covers_widths_optional_masks_variadic_tails_and_arities() {
        for width in 0..4 {
            for mask in 0..16 {
                for n in 0..8 {
                    let mut data = [0; 14];
                    data[0] = 2;
                    data[1] = width;
                    data[2] = mask << 1 | (mask & 1) << 7;
                    data[4] = 3 - width;
                    data[5] = data[2] ^ 128;
                    data[7] = 2;
                    data[12] = n;
                    data[13] = 7;
                    signatures(&data);
                }
            }
        }
    }
    #[test]
    fn independent_return_table_and_three_zero_arity_callable_kinds() {
        for row in 0..8 {
            returns(row);
            zero(row);
        }
    }
    #[test]
    fn visibility_subsets_recompute_clamping_and_remove_variadic_expansion() {
        for mask in 0..8 {
            for n in 0..8 {
                signatures(&[2, 1, 128, 0, 3, 0, 1, 0, 0, 2, 0, 0, n, mask]);
            }
        }
    }
    #[test]
    fn mixed_bytes_and_shared_mixin_groups_reach_the_model() {
        for n in 0u8..64 {
            let data: Vec<_> = (0..14).map(|at| n.wrapping_add(at * 17)).collect();
            model(&data);
        }
    }
}
