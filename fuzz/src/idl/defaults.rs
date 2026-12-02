//! Erwartete Werte aus der erzeugten Deklaration, ohne Typgraph-Traversierung.
use mb_base::Budget;
use mb_webidl::{
    conversion::numeric::{Integer, IntegerType},
    defaults as d, index, members, types,
};
pub(super) fn model(data: &[u8]) {
    let tag = data.first().copied().unwrap_or(0) % 8;
    let b = data.get(1).copied().unwrap_or(0);
    let mut bytes = [0; 8];
    for (dst, src) in bytes.iter_mut().zip(data) {
        *dst = *src;
    }
    let n = u64::from_le_bytes(bytes);
    let (ty, raw) = match tag {
        0 => ("byte", (i16::from(b) - 128).to_string()),
        1 => ("N", n.to_string()),
        2 => ("DOMString", r#""\n""#.to_owned()),
        3 => ("E", if b & 1 == 0 { "\"a\"" } else { "\"é\"" }.to_owned()),
        4 => (
            "boolean",
            if b & 1 == 0 { "false" } else { "true" }.to_owned(),
        ),
        5 => ("sequence<DOMString>", "[]".to_owned()),
        6 => ("long?", "null".to_owned()),
        _ => (
            if b & 1 == 0 {
                "(long or DOMString)"
            } else {
                "(DOMString or long)"
            },
            if b & 2 == 0 { "7" } else { "\"7\"" }.to_owned(),
        ),
    };
    let body = format!("dictionary V {{ {ty} field={raw}; }};");
    let budget = Budget::new(200_000);
    let i = index::build_within(
        &[
            "typedef [Clamp] unsigned long long N; enum E {\"a\",\"é\"};",
            &body,
        ],
        index::Limits::default(),
        &budget,
    )
    .unwrap();
    let m = members::build_within(&i, members::Limits::default(), &budget).unwrap();
    let t = types::build_within(&i, &m, types::Limits::default(), &budget).unwrap();
    let member = m.members(i.find("V").unwrap()).unwrap().first().unwrap();
    let input = d::Input::member(&t, member).unwrap();
    assert_eq!(input.source, 1);
    let v = d::materialize_within(
        &i,
        &m,
        &t,
        input,
        d::Limits {
            literal_bytes: 256,
            visits: 128,
            pending: 64,
        },
        &Budget::new(10_000),
    )
    .unwrap();
    assert_eq!(v.declared, input.ty);
    match (tag, v.kind) {
        (0, d::Kind::Integer(IntegerType::Byte, Integer::Signed(value))) => {
            assert_eq!(value, i64::from(b) - 128)
        }
        (1, d::Kind::Integer(IntegerType::UnsignedLongLong, Integer::Unsigned(value))) => {
            assert_eq!(value, n)
        }
        (2, d::Kind::String(types::StringType::DOMString, value)) => {
            assert_eq!(value.code_units().collect::<Vec<_>>(), vec![92, 110])
        }
        (3, d::Kind::Enumeration { definition, value }) => {
            assert_eq!(definition, i.find("E").unwrap());
            assert_eq!(value, if b & 1 == 0 { "a" } else { "é" });
        }
        (4, d::Kind::Boolean(value)) => assert_eq!(value, b & 1 != 0),
        (5, d::Kind::EmptySequence { element }) => {
            assert_eq!(t.category(element), Some(types::Category::String))
        }
        (6, d::Kind::Null) => {}
        (7, d::Kind::Integer(IntegerType::Long, Integer::Signed(7))) if b & 2 == 0 => {}
        (7, d::Kind::String(types::StringType::DOMString, value)) if b & 2 != 0 => {
            assert_eq!(value.code_units().collect::<Vec<_>>(), vec![55])
        }
        _ => panic!("Deklaration und materialisierter Wert widersprechen sich"),
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn generated_declarations_cover_classes_aliases_and_union_orders() {
        for tag in 0..8 {
            for byte in 0..=255 {
                super::model(&[tag, byte]);
            }
        }
    }
    #[test]
    fn empty_and_wide_input_only_affects_bounded_model_choices() {
        for data in [vec![], vec![255; 8192], u64::MAX.to_le_bytes().to_vec()] {
            super::model(&data);
        }
    }
}
