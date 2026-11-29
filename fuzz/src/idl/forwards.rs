//! Independent matrix reachability, inheritance/name and declaration oracles.
use super::*;
pub(super) fn model(data: &[u8]) {
    graph(data);
    lookup(data);
    declaration(data.first().copied().unwrap_or(0));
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
    .expect("forward graph syntax/names");
    let m = members::build_within(
        &i,
        members::Limits {
            records: 1024,
            visits: 4096,
        },
        &b,
    )
    .expect("forward graph members");
    let result = types::build_within(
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
        let e = result.expect_err("independent forwarding oracle");
        assert_eq!(e.kind, kind, "{sources:?}");
        let at = e.location.expect("position");
        assert!(sources[at.source].get(at.span).is_some());
    } else {
        check_types(&i, &m, &result.expect("independent valid forwarding graph"));
    }
}
fn graph(data: &[u8]) {
    let byte = |at| data.get(at).copied().unwrap_or(0);
    let count = usize::from(byte(0) % 8) + 1;
    let mut reach = [[false; 8]; 8];
    let mut early = String::new();
    let mut late = String::new();
    for (n, row) in reach.iter_mut().enumerate().take(count) {
        let source = if n & 1 == 0 { &mut early } else { &mut late };
        if byte(n + 1) & 1 == 0 {
            let target = usize::from(byte(n + 9)) % count;
            row[target] = true;
            source.push_str(&format!(
                "interface I{n} {{ [PutForwards=value] readonly attribute I{target} value; }}; "
            ));
        } else {
            source.push_str(&format!("interface I{n} {{ attribute long value; }}; "));
        }
    }
    for via in 0..count {
        for from in 0..count {
            for to in 0..count {
                reach[from][to] |= reach[from][via] && reach[via][to];
            }
        }
    }
    let cycle = reach.iter().enumerate().take(count).any(|(n, row)| row[n]);
    check(
        &[&early, &late],
        cycle.then_some(types::ErrorKind::ForwardCycle),
    );
}
fn lookup(data: &[u8]) {
    let b = |at| data.get(at).copied().unwrap_or(0);
    let depth = b(0) % 8;
    let layer = b(1) % 8;
    let mixin = b(2) & 1 != 0;
    let correct = b(3) & 1 == 0;
    let mut late = String::from("interface mixin M { attribute long text; }; ");
    for n in 0..8 {
        late.push_str(&format!("interface I{n}"));
        if n > 0 {
            late.push_str(&format!(" : I{}", n - 1));
        }
        late.push_str(" { ");
        if n == layer && !mixin {
            late.push_str("attribute long text;");
        }
        late.push_str(" }; ");
        if n == layer && mixin {
            late.push_str(&format!("I{n} includes M; "));
        }
    }
    let early = format!(
        "interface Host {{ [PutForwards={}] readonly attribute I{depth} value; }};",
        if correct { "text" } else { "missing" }
    );
    check(
        &[&early, &late],
        (!(layer <= depth && correct)).then_some(types::ErrorKind::ForwardTarget),
    );
}
fn declaration(case: u8) {
    let late = "interface Value { attribute long text; attribute long other; };";
    let (early, error) = match case % 16 {
        0 => (
            "interface I { [PutForwards=text] readonly attribute Value value; };",
            None,
        ),
        1 => (
            "interface I { [PutForwards] readonly attribute Value value; };",
            Some(types::ErrorKind::ForwardForm),
        ),
        2 => (
            "interface I { [PutForwards=\"text\"] readonly attribute Value value; };",
            Some(types::ErrorKind::ForwardForm),
        ),
        3 => (
            "interface I { [PutForwards=(text)] readonly attribute Value value; };",
            Some(types::ErrorKind::ForwardForm),
        ),
        4 => (
            "interface I { [PutForwards=text] static readonly attribute Value value; };",
            Some(types::ErrorKind::ForwardPlacement),
        ),
        5 => (
            "namespace N { [PutForwards=text] readonly attribute Value value; };",
            Some(types::ErrorKind::ForwardPlacement),
        ),
        6 => (
            "interface I { [PutForwards=text] attribute Value value; };",
            Some(types::ErrorKind::ForwardReadonly),
        ),
        7 => (
            "interface I { [PutForwards=text] readonly attribute object value; };",
            Some(types::ErrorKind::ForwardType),
        ),
        8 => (
            "interface I { [PutForwards=text] readonly attribute Value? value; };",
            Some(types::ErrorKind::ForwardType),
        ),
        9 => (
            "interface I { [PutForwards=text] Value run(); };",
            Some(types::ErrorKind::ForwardPlacement),
        ),
        10 => (
            "typedef [PutForwards=text] object Bad;",
            Some(types::ErrorKind::ForwardPlacement),
        ),
        11 => (
            "interface I { [PutForwards=text,PutForwards=other] readonly attribute Value value; };",
            Some(types::ErrorKind::ForwardDuplicate),
        ),
        12 => (
            "interface I { [PutForwards=text,PutForwards=text] readonly attribute Value value; };",
            None,
        ),
        13 => (
            "interface mixin M { [PutForwards=text] readonly attribute Value value; }; interface I {}; I includes M;",
            None,
        ),
        14 => (
            "interface I { [SameObject,PutForwards=text] readonly attribute Value value; };",
            None,
        ),
        _ => (
            "interface I { [Opaque=(PutForwards=text)] readonly attribute object value; };",
            None,
        ),
    };
    check(&[early, late], error);
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matrix_oracle_covers_512_graph_parameter_sets() {
        for n in 0..8 {
            for pattern in 0u8..64 {
                let mut data = vec![pattern; 18];
                data[0] = n;
                for j in 0..8 {
                    data[j + 1] = (pattern >> (j % 6)) & 1;
                    data[j + 9] = pattern.wrapping_add(j as u8 * 3);
                }
                graph(&data);
            }
        }
    }
    #[test]
    fn lookup_oracle_covers_256_ancestor_mixin_and_name_combinations() {
        for depth in 0..8 {
            for layer in 0..8 {
                for mixin in 0..2 {
                    for wrong in 0..2 {
                        lookup(&[depth, layer, mixin, wrong]);
                    }
                }
            }
        }
    }
    #[test]
    fn declaration_oracle_covers_all_16_form_and_context_cases() {
        for n in 0..16 {
            declaration(n);
        }
    }
    #[test]
    fn mixed_inputs_reach_all_forwarding_oracles() {
        for n in 0u8..64 {
            let data: Vec<_> = (0..18).map(|at| n.wrapping_add(at * 11)).collect();
            model(&data);
        }
    }
}
