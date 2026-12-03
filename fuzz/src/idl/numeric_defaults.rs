//! Erwartete Zieltypen/Werte direkt aus den erzeugten Deklarationen.
use mb_base::Budget;
use mb_webidl::{
    conversion::literals::floating as f,
    defaults::{self as d, numeric as n},
    index, members, types,
};
pub(super) fn model(data: &[u8]) {
    let tag = data.first().copied().unwrap_or(0) % 8;
    let b = data.get(1).copied().unwrap_or(0);
    let mut bytes = [0; 8];
    for (dst, src) in bytes.iter_mut().zip(data) {
        *dst = *src;
    }
    let word = u64::from_le_bytes(bytes);
    let (ty, raw) = match tag {
        0 => ("N".to_owned(), format!("{b}.5")),
        1 => ("double".to_owned(), format!("{b}.25")),
        2 => ("unrestricted float".to_owned(), "NaN".to_owned()),
        3 => ("unrestricted double".to_owned(), "-Infinity".to_owned()),
        4 => (
            "bigint".to_owned(),
            ((1_u128 << 96) | u128::from(word)).to_string(),
        ),
        5 => ("float?".to_owned(), "null".to_owned()),
        6 => (
            (if b & 1 == 0 {
                "(float or DOMString)"
            } else {
                "(DOMString or float)"
            })
            .to_owned(),
            (if b & 2 == 0 { "1.5" } else { "\"x\"" }).to_owned(),
        ),
        _ => ("B".to_owned(), "-0x10000000000000001".to_owned()),
    };
    let source = format!("dictionary V {{ {ty} value={raw}; }};");
    let budget = Budget::new(200_000);
    let i = index::build_within(
        &["typedef float N; typedef bigint B;", &source],
        index::Limits::default(),
        &budget,
    )
    .unwrap();
    let m = members::build_within(&i, members::Limits::default(), &budget).unwrap();
    let t = types::build_within(&i, &m, types::Limits::default(), &budget).unwrap();
    let input = d::Input::member(
        &t,
        m.members(i.find("V").unwrap()).unwrap().first().unwrap(),
    )
    .unwrap();
    assert_eq!(input.source, 1);
    let value = n::materialize_within(
        &i,
        &m,
        &t,
        input,
        n::Limits {
            scalar: d::Limits {
                literal_bytes: 128,
                visits: 128,
                pending: 64,
            },
            integer_words: 8,
        },
        &Budget::new(100_000),
    )
    .unwrap();
    assert_eq!(value.declared(), input.ty);
    match (tag, value) {
        (0, n::Value::Float { value, .. }) => {
            assert_eq!(value.target, f::Target::Float);
            assert_eq!(value.bits, f::Bits::Single((f32::from(b) + 0.5).to_bits()));
        }
        (1, n::Value::Float { value, .. }) => {
            assert_eq!(value.target, f::Target::Double);
            assert_eq!(value.bits, f::Bits::Double((f64::from(b) + 0.25).to_bits()));
        }
        (2, n::Value::Float { value, .. }) => assert_eq!(value.bits, f::Bits::Single(0x7fc0_0000)),
        (3, n::Value::Float { value, .. }) => {
            assert_eq!(value.bits, f::Bits::Double(f64::NEG_INFINITY.to_bits()))
        }
        (4, n::Value::BigInt { value, .. }) => {
            let lo = u32::from_le_bytes(bytes.get(..4).unwrap().try_into().unwrap());
            let hi = u32::from_le_bytes(bytes.get(4..).unwrap().try_into().unwrap());
            assert_eq!(value.limbs(), &[lo, hi, 0, 1]);
            assert!(!value.is_negative());
        }
        (
            5,
            n::Value::Scalar(d::Value {
                kind: d::Kind::Null,
                ..
            }),
        ) => {}
        (6, n::Value::Float { value, .. }) if b & 2 == 0 => {
            assert_eq!(value.bits, f::Bits::Single(1.5_f32.to_bits()))
        }
        (
            6,
            n::Value::Scalar(d::Value {
                kind: d::Kind::String(_, s),
                ..
            }),
        ) if b & 2 != 0 => assert_eq!(s.code_units().collect::<Vec<_>>(), vec![120]),
        (7, n::Value::BigInt { value, .. }) => {
            assert!(value.is_negative());
            assert_eq!(value.limbs(), &[1, 0, 1]);
        }
        _ => panic!("Deklaration und numerischer Default widersprechen sich"),
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn generated_defaults_cover_targets_aliases_unions_and_exact_bigints() {
        for tag in 0..8 {
            for b in 0..=255 {
                super::model(&[tag, b]);
            }
        }
    }
    #[test]
    fn short_and_wide_input_keeps_models_and_quotas_bounded() {
        for data in [vec![], vec![255; 8192], u64::MAX.to_le_bytes().to_vec()] {
            super::model(&data);
        }
    }
}
