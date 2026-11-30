//! Unabhängige Tabelle erwarteter Namen/Werte; keine fremden Webinhalte.
use super::*;
use mb_webidl::metadata as meta;
use meta::{Known, Value};
#[derive(Clone, Copy)]
enum Expected {
    Marker,
    Ident(&'static str),
    Names(&'static [&'static str]),
    All,
    Factory(&'static str),
    Opaque,
}
const CASES: [(&str, Option<Known>, Expected); 27] = [
    (
        "AllowResizable",
        Some(Known::AllowResizable),
        Expected::Marker,
    ),
    ("AllowShared", Some(Known::AllowShared), Expected::Marker),
    ("Clamp", Some(Known::Clamp), Expected::Marker),
    (
        "CrossOriginIsolated",
        Some(Known::CrossOriginIsolated),
        Expected::Marker,
    ),
    ("Default", Some(Known::Default), Expected::Marker),
    ("EnforceRange", Some(Known::EnforceRange), Expected::Marker),
    ("Exposed=*", Some(Known::Exposed), Expected::All),
    (
        "Global=(Worker,Window)",
        Some(Known::Global),
        Expected::Names(&["Worker", "Window"]),
    ),
    ("NewObject", Some(Known::NewObject), Expected::Marker),
    (
        "PutForwards=value",
        Some(Known::PutForwards),
        Expected::Ident("value"),
    ),
    ("Replaceable", Some(Known::Replaceable), Expected::Marker),
    ("SameObject", Some(Known::SameObject), Expected::Marker),
    (
        "SecureContext",
        Some(Known::SecureContext),
        Expected::Marker,
    ),
    ("Unscopable", Some(Known::Unscopable), Expected::Marker),
    (
        "LegacyFactoryFunction=Make(optional long n=0)",
        Some(Known::LegacyFactoryFunction),
        Expected::Factory("Make"),
    ),
    (
        "LegacyLenientSetter",
        Some(Known::LegacyLenientSetter),
        Expected::Marker,
    ),
    (
        "LegacyLenientThis",
        Some(Known::LegacyLenientThis),
        Expected::Marker,
    ),
    (
        "LegacyNamespace=NS",
        Some(Known::LegacyNamespace),
        Expected::Ident("NS"),
    ),
    (
        "LegacyNoInterfaceObject",
        Some(Known::LegacyNoInterfaceObject),
        Expected::Marker,
    ),
    (
        "LegacyNullToEmptyString",
        Some(Known::LegacyNullToEmptyString),
        Expected::Marker,
    ),
    (
        "LegacyOverrideBuiltIns",
        Some(Known::LegacyOverrideBuiltIns),
        Expected::Marker,
    ),
    (
        "LegacyTreatNonObjectAsNull",
        Some(Known::LegacyTreatNonObjectAsNull),
        Expected::Marker,
    ),
    (
        "LegacyUnenumerableNamedProperties",
        Some(Known::LegacyUnenumerableNamedProperties),
        Expected::Marker,
    ),
    (
        "LegacyUnforgeable",
        Some(Known::LegacyUnforgeable),
        Expected::Marker,
    ),
    (
        "LegacyWindowAlias=(Other,Third)",
        Some(Known::LegacyWindowAlias),
        Expected::Names(&["Other", "Third"]),
    ),
    (
        "Custom=(Clamp,Exposed=*,Nested=(SameObject))",
        None,
        Expected::Opaque,
    ),
    ("_SecureContext=\"🦀\"", None, Expected::Opaque),
];
fn limits() -> meta::Limits {
    meta::Limits {
        source_nodes: 8192,
        lists: 1024,
        attributes: 2048,
        names: 2048,
    }
}
pub(super) fn raw(i: &index::Index<'_>, sources: &[&str], b: &Budget) {
    match meta::collect_within(i, limits(), b) {
        Ok(m) => {
            assert_eq!(m.unknown().count(), m.unknown_count());
            assert_eq!(m.require_known().is_ok(), m.unknown_count() == 0);
            for l in m.lists() {
                for a in &l.attributes {
                    assert!(
                        sources[a.location.source]
                            .get(a.location.span.clone())
                            .is_some()
                    );
                }
            }
        }
        Err(e) => {
            if let Some(at) = e.location {
                assert!(
                    sources
                        .get(at.source)
                        .and_then(|s| s.get(at.span))
                        .is_some()
                );
            }
            if let meta::ErrorKind::Exhausted(reason) = e.kind {
                assert_eq!(b.exhausted(), Some(reason));
            }
        }
    }
}
fn index<'s>(source: &'s str, b: &Budget) -> index::Index<'s> {
    index::build_within(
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
        b,
    )
    .expect("Metadaten-Orakel: Syntax und Namen")
}
pub(super) fn model(data: &[u8]) {
    let byte = |n| data.get(n).copied().unwrap_or(0);
    let count = usize::from(byte(0) % 8 + 1);
    let mut source = String::from("[");
    let mut selected = Vec::new();
    for n in 0..count {
        if n != 0 {
            source.push(',');
        }
        let at = usize::from(byte(n + 1)) % CASES.len();
        source.push_str(CASES[at].0);
        selected.push(at);
    }
    source.push_str("] interface I {};");
    let b = Budget::new(100_000);
    let i = index(&source, &b);
    let m = meta::collect_within(&i, limits(), &b).expect("Metadaten-Orakel: Formen");
    let list = m.lists().next().unwrap();
    assert_eq!(m.lists().len(), 1);
    assert_eq!(m.attribute_count(), count);
    let unknown = selected.iter().filter(|&&n| CASES[n].1.is_none()).count();
    assert_eq!(m.unknown_count(), unknown);
    assert_eq!(m.require_known().is_ok(), unknown == 0);
    for (a, n) in list.attributes.iter().zip(selected) {
        let (text, known, expected) = CASES[n];
        assert_eq!(a.known, known);
        assert_eq!(source.get(a.location.span.clone()), Some(text));
        match expected {
            Expected::Marker => assert_eq!(a.value, Value::Marker),
            Expected::Ident(s) => assert_eq!(a.value, Value::Identifier(s)),
            Expected::Names(names) => assert_eq!(a.value, Value::Identifiers(names.to_vec())),
            Expected::All => assert_eq!(a.value, Value::Wildcard),
            Expected::Factory(name) => assert_eq!(a.value, Value::Factory(name)),
            Expected::Opaque => assert_eq!(a.value, Value::Opaque),
        }
    }
    malformed(byte(10));
    view_union(byte(11), byte(12), byte(13));
}
// Unabhängiges Orakel: Shared verlangt zwei Views, Resizable zwei Buffer
// Sources. Eine Union behält ihre Kategorie; jeder assoziierte Typ muss passen.
fn view_union(a: u8, b: u8, flag: u8) {
    let names = [
        "DataView",
        "Int8Array",
        "ArrayBuffer",
        "DOMString",
        "sequence<Int8Array>",
    ];
    let a = usize::from(a) % names.len();
    let mut b = usize::from(b) % names.len();
    if a == b {
        b = (b + 1) % names.len();
    }
    let shared = flag & 1 == 0;
    let limit = if shared { 2 } else { 3 };
    let valid = a < limit && b < limit;
    let attr = if shared {
        "AllowShared"
    } else {
        "AllowResizable"
    };
    let source = format!("typedef [{attr}] ({} or {}) Views;", names[a], names[b]);
    let budget = Budget::new(100_000);
    let i = index(&source, &budget);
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
            union_interfaces: 16,
            collection_pairs: 4096,
            forward_lookups: 4096,
            legacy_pairs: 4096,
        },
        &budget,
    );
    if valid {
        t.expect("beide Unionglieder sind erlaubte Buffer-Ziele");
    } else {
        assert_eq!(t.unwrap_err().kind, types::ErrorKind::TypeAttributeTarget);
    }
}
fn malformed(control: u8) {
    let forms = [
        "Clamp=Value",
        "SameObject()",
        "Global=*",
        "Exposed",
        "Exposed=()",
        "PutForwards=(x,y)",
        "LegacyNamespace=\"NS\"",
        "LegacyWindowAlias=()",
    ];
    let text = forms[usize::from(control) % forms.len()];
    let source = format!("[{text}] interface I {{}};");
    let b = Budget::new(100_000);
    let i = index(&source, &b);
    let e = meta::collect_within(&i, limits(), &b).unwrap_err();
    assert_eq!(e.kind, meta::ErrorKind::Form);
    assert_eq!(&source[e.location.unwrap().span], text);
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_standard_name_and_both_opaque_rows_match_the_independent_table() {
        for n in 0..27 {
            model(&[0, n]);
        }
    }
    #[test]
    fn repeated_and_mixed_lists_preserve_order_and_unknown_counts() {
        for n in 0u8..64 {
            let mut data: Vec<_> = (0..12).map(|at| n.wrapping_add(at * 13)).collect();
            data[0] = n % 8;
            model(&data);
        }
    }
    #[test]
    fn known_malformed_forms_never_become_opaque_unknowns() {
        for n in 0..8 {
            malformed(n);
        }
    }
    #[test]
    fn opaque_contents_and_escaped_names_do_not_activate_nested_standard_attributes() {
        for count in 0..8 {
            let mut data = [25; 12];
            data[0] = count;
            data[1] = 26;
            model(&data);
        }
    }
    #[test]
    fn buffer_union_matrix_checks_all_associated_members() {
        for a in 0..5 {
            for b in 0..5 {
                for flag in 0..2 {
                    view_union(a, b, flag);
                }
            }
        }
    }
    #[test]
    fn typed_buffer_union_seed_reaches_the_complete_webidl_harness() {
        webidl(include_bytes!("../../seeds/webidl/metadata-buffer"));
    }
}
