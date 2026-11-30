//! Unabhängige materialisierte Signaturmatrix und Annotationsfälle.
use super::*;
use mb_webidl::overloads::{self as plan, validation as checked};
use plan::Optionality::{self, Optional, Required, Variadic};
fn limits() -> checked::Limits {
    checked::Limits {
        types: 1024,
        interfaces: 1024,
        visits: 8192,
        pairs: 4096,
        arities: 8192,
    }
}
fn observed(e: checked::Error, sources: &[&str], b: &Budget) {
    if let Some(at) = e.location {
        assert!(
            sources
                .get(at.source)
                .and_then(|s| s.get(at.span))
                .is_some()
        );
    }
    if let checked::ErrorKind::Exhausted(reason) = e.kind {
        assert_eq!(b.exhausted(), Some(reason));
    }
}
pub(super) fn raw(
    i: &index::Index<'_>,
    t: &types::Types,
    c: &plan::Catalog<'_>,
    sources: &[&str],
    b: &Budget,
) {
    let v = match checked::build_within(i, t, c, limits(), b) {
        Ok(v) => v,
        Err(e) => {
            observed(e, sources, b);
            return;
        }
    };
    for g in c.groups() {
        match v.select_within(g, 3, b) {
            Ok(Some(s)) => match s.resolution() {
                checked::Resolution::NoMatch => assert!(s.candidates().tuples().is_empty()),
                checked::Resolution::UniqueByArity(id) => {
                    assert_eq!(s.candidates().tuples().len(), 1);
                    assert_eq!(s.candidates().tuples()[0].callable(), id);
                }
                checked::Resolution::DistinguishAt(d) => {
                    assert!(s.candidates().tuples().len() > 1);
                    assert!(d < s.candidates().argument_count());
                }
            },
            Ok(None) => panic!("same catalog must be checked"),
            Err(e) => {
                if let plan::ErrorKind::Exhausted(reason) = e.kind {
                    assert_eq!(b.exhausted(), Some(reason));
                }
                return;
            }
        }
    }
}
fn with(source: &str, f: impl FnOnce(&index::Index<'_>, &types::Types, &plan::Catalog<'_>)) {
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
    .expect("type-oracle names");
    let m = members::build_within(
        &i,
        members::Limits {
            records: 1024,
            visits: 4096,
        },
        &b,
    )
    .expect("type-oracle members");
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
    .expect("type-oracle types");
    let c = plan::build_within(
        &i,
        &m,
        &t,
        plan::Limits {
            definitions: 1024,
            groups: 1024,
            callables: 1024,
            arguments: 2048,
            includes: 1024,
            entries: 8192,
            arity: 64,
        },
        &b,
    )
    .expect("nonempty first required argument");
    f(&i, &t, &c);
}
const TYPES: [&str; 7] = [
    "long",
    "double",
    "DOMString",
    "USVString",
    "boolean",
    "bigint",
    "symbol",
];
const CLASSES: [usize; 7] = [0, 0, 1, 1, 2, 3, 4];
type Signature = Vec<(u8, Optionality)>;
type Row = (usize, Signature);
// Kleine vollständig kopierte Listen, ohne kompakte Breiten, Typgraphen oder Caches.
fn rows(signatures: &[Signature], active: &[usize], n: usize) -> Vec<Row> {
    let max = active
        .iter()
        .map(|&id| signatures[id].len())
        .max()
        .unwrap_or(0)
        .max(n);
    let mut result = Vec::new();
    for &id in active {
        let args = &signatures[id];
        result.push((id, args.clone()));
        if args.last().is_some_and(|a| a.1 == Variadic) {
            let mut extended = args.clone();
            while extended.len() < max {
                extended.push(*args.last().unwrap());
                result.push((id, extended.clone()));
            }
        }
        let mut shorter = args.clone();
        while shorter.last().is_some_and(|a| a.1 != Required) {
            shorter.pop();
            result.push((id, shorter.clone()));
        }
    }
    result
}
fn index(rows: &[Row]) -> Option<usize> {
    (0..rows[0].1.len()).find(|&at| {
        rows.iter().enumerate().all(|(n, a)| {
            rows[n + 1..]
                .iter()
                .all(|b| CLASSES[usize::from(a.1[at].0)] != CLASSES[usize::from(b.1[at].0)])
        })
    })
}
fn issue(rows: &[Row], d: usize) -> bool {
    let mut big = false;
    let mut num = false;
    for (_, args) in rows {
        let class = CLASSES[usize::from(args[d].0)];
        big |= class == 3;
        num |= class == 0;
        if args[..d] != rows[0].1[..d] {
            return true;
        }
    }
    big && num
}
fn signatures(data: &[u8]) {
    let byte = |n| data.get(n).copied().unwrap_or(0);
    let mut signatures = Vec::new();
    let mut source = String::from("interface I {");
    for id in 0..usize::from(byte(0) % 3 + 1) {
        let width = usize::from(byte(id * 4 + 1) % 3 + 1);
        let mask = byte(id * 4 + 2);
        let mut args = Vec::new();
        source.push_str("undefined run(");
        for at in 0..width {
            if at != 0 {
                source.push(',');
            }
            let o = if at == 0 {
                Required
            } else if at + 1 == width && mask & 128 != 0 {
                Variadic
            } else if mask & (1 << at) != 0 {
                Optional
            } else {
                Required
            };
            let ty = byte(id * 4 + 3 + at) % 7;
            if o == Optional {
                source.push_str("optional ");
            }
            source.push_str(TYPES[usize::from(ty)]);
            if o == Variadic {
                source.push_str("...");
            }
            source.push_str(&format!(" a{at}"));
            args.push((ty, o));
        }
        source.push_str(");");
        signatures.push(args);
    }
    source.push_str("};");
    let all: Vec<_> = (0..signatures.len()).collect();
    let max = signatures.iter().map(Vec::len).max().unwrap();
    let effective = rows(&signatures, &all, max);
    let invalid = (0..=max).any(|width| {
        let at: Vec<_> = effective
            .iter()
            .filter(|r| r.1.len() == width)
            .cloned()
            .collect();
        at.len() > 1 && index(&at).is_none_or(|d| issue(&at, d))
    });
    with(&source, |i, t, c| {
        let result = checked::build_within(i, t, c, limits(), &Budget::new(100_000));
        if invalid {
            let e = result.unwrap_err();
            let width = match e.kind {
                checked::ErrorKind::Indistinguishable { arity }
                | checked::ErrorKind::PrefixType { arity, .. }
                | checked::ErrorKind::PrefixOptionality { arity, .. }
                | checked::ErrorKind::BigIntNumeric { arity, .. } => arity,
                other => panic!("unexpected host failure: {other:?}"),
            };
            let at: Vec<_> = effective
                .iter()
                .filter(|r| r.1.len() == width)
                .cloned()
                .collect();
            assert!(at.len() > 1);
            assert!(index(&at).is_none_or(|d| issue(&at, d)));
            return;
        }
        let v = result.expect("independent signature constraints");
        let binding = c.groups().next().unwrap();
        let ids = binding.callables();
        let active: Vec<_> = all
            .iter()
            .copied()
            .filter(|id| byte(15) & (1 << id) != 0)
            .collect();
        let n = usize::from(byte(14) % 8);
        let effective = rows(&signatures, &active, n);
        let count = effective
            .iter()
            .map(|r| r.1.len())
            .max()
            .unwrap_or(0)
            .min(n);
        let expected: Vec<_> = effective
            .into_iter()
            .filter(|r| r.1.len() == count)
            .collect();
        let actual = v
            .select_filtered_within(
                binding,
                n,
                |id| active.iter().any(|&at| ids[at] == id),
                &Budget::new(1000),
            )
            .unwrap()
            .unwrap();
        assert_eq!(actual.candidates().argument_count(), count);
        assert_eq!(actual.candidates().tuples().len(), expected.len());
        assert_eq!(
            actual.resolution(),
            match expected.as_slice() {
                [] => checked::Resolution::NoMatch,
                [one] => checked::Resolution::UniqueByArity(ids[one.0]),
                _ => checked::Resolution::DistinguishAt(index(&expected).unwrap()),
            }
        );
    });
}
fn annotations(control: u8) {
    let alias = control & 1 != 0;
    let same = control & 2 != 0;
    let sequence = control & 4 != 0;
    let left = if sequence {
        "sequence<[Clamp] long>"
    } else {
        "[Clamp] long"
    };
    let right = if same {
        left
    } else if sequence {
        "sequence<long>"
    } else {
        "long"
    };
    let declaration = if alias {
        format!("typedef {left} Prefix;")
    } else {
        String::new()
    };
    let left = if alias { "Prefix" } else { left };
    let source = format!(
        "{declaration} interface I {{ undefined run({left} x,long y); undefined run({right} x,DOMString y); }};"
    );
    with(&source, |i, t, c| {
        let result = checked::build_within(i, t, c, limits(), &Budget::new(100_000));
        if same {
            let v = result.unwrap();
            assert_eq!(
                v.select_within(c.groups().next().unwrap(), 2, &Budget::new(100))
                    .unwrap()
                    .unwrap()
                    .resolution(),
                checked::Resolution::DistinguishAt(1)
            );
        } else {
            assert_eq!(
                result.unwrap_err().kind,
                checked::ErrorKind::PrefixType {
                    arity: 2,
                    argument: 0
                }
            );
        }
    });
}
pub(super) fn model(data: &[u8]) {
    signatures(data);
    annotations(data.first().copied().unwrap_or(0));
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn primitive_pair_matrix_includes_the_separate_bigint_numeric_rule() {
        for a in 0..7 {
            for b in 0..7 {
                let mut data = [0; 16];
                data[0] = 1;
                data[3] = a;
                data[7] = b;
                data[15] = 3;
                signatures(&data);
            }
        }
    }
    #[test]
    fn optional_variadic_widths_and_every_visibility_subset_follow_materialized_lists() {
        for mask in 0..16 {
            for n in 0..8 {
                let mut data = [0; 16];
                data[0] = 2;
                data[1] = 2;
                data[2] = mask << 1 | (mask & 1) << 7;
                data[3] = 0;
                data[5] = 1;
                data[6] = data[2] ^ 128;
                data[7] = 2;
                data[9] = 2;
                data[11] = 4;
                data[14] = n;
                data[15] = n;
                signatures(&data);
            }
        }
    }
    #[test]
    fn annotation_and_alias_oracle_checks_each_prefix_variant() {
        for row in 0..8 {
            annotations(row);
        }
    }
    #[test]
    fn mixed_bytes_cover_three_signatures_and_short_and_excess_arity() {
        for n in 0u8..64 {
            let data: Vec<_> = (0..16).map(|at| n.wrapping_add(at * 13)).collect();
            model(&data);
        }
    }
}
