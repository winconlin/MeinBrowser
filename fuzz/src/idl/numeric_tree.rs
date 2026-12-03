//! Erwartete Arenaform und Werte aus begrenzten Dictionary-Konstruktionen.
use mb_base::Budget;
use mb_webidl::{
    conversion::literals::floating as f,
    defaults::{self as d, tree as t},
    index, members, types,
};
pub(super) fn model(data: &[u8]) {
    let depth = data.first().copied().unwrap_or(0) % 8;
    let b = data.get(1).copied().unwrap_or(0);
    let mode = b % 4;
    let mut bytes = [0; 8];
    for (dst, src) in bytes.iter_mut().zip(data) {
        *dst = *src;
    }
    let word = u64::from_le_bytes(bytes);
    let special = if mode == 1 {
        "required long need;"
    } else {
        "any absent;"
    };
    let raw = if mode == 2 {
        "1".to_owned()
    } else {
        format!("{b}.5")
    };
    let mut source = format!(
        "dictionary Base {{ bigint z={}; {special} }}; dictionary D0 : Base {{ float f={raw}; }};",
        (1_u128 << 96) | u128::from(word)
    );
    for level in 1..=depth {
        source.push_str(&format!(
            "dictionary D{level} {{ double rank={}.25; D{} child={{}}; }};",
            u16::from(b) + u16::from(level),
            level - 1
        ));
    }
    source.push_str(&format!("dictionary V {{ D{depth} value={{}}; }};"));
    let budget = Budget::new(1_000_000);
    let i = index::build_within(&[&source], index::Limits::default(), &budget).unwrap();
    let m = members::build_within(&i, members::Limits::default(), &budget).unwrap();
    let ty = types::build_within(&i, &m, types::Limits::default(), &budget).unwrap();
    let input = d::Input::member(
        &ty,
        m.members(i.find("V").unwrap()).unwrap().first().unwrap(),
    )
    .unwrap();
    let result = t::materialize_numeric_within(
        &i,
        &m,
        &ty,
        input,
        t::NumericLimits {
            tree: t::Limits {
                scalar: d::Limits {
                    literal_bytes: 128,
                    visits: 128,
                    pending: 64,
                },
                values: 48,
                fields: 48,
                members: 128,
                pending: 48,
            },
            integer_words: 8,
        },
        &Budget::new(200_000),
    );
    if mode == 1 {
        assert_eq!(result.unwrap_err().kind, t::ErrorKind::RequiredMember);
        return;
    }
    if mode == 2 {
        assert_eq!(
            result.unwrap_err().kind,
            t::ErrorKind::Core(d::ErrorKind::Unsupported(d::Unsupported::FloatInteger))
        );
        return;
    }
    let tree = result.unwrap();
    assert_eq!(tree.len(), usize::from(depth) * 2 + 3);
    let mut id = tree.root();
    for level in (1..=depth).rev() {
        let fields = tree.fields(id).unwrap();
        assert_eq!(
            fields.iter().map(|x| x.name).collect::<Vec<_>>(),
            vec!["child", "rank"]
        );
        let t::Kind::Float { value, .. } = tree.node(fields[1].value).unwrap().kind else {
            panic!("Float-Rang")
        };
        assert_eq!(value.target, f::Target::Double);
        assert_eq!(
            value.bits,
            f::Bits::Double((f64::from(b) + f64::from(level) + 0.25).to_bits())
        );
        id = fields[0].value;
    }
    let fields = tree.fields(id).unwrap();
    assert_eq!(
        fields.iter().map(|x| x.name).collect::<Vec<_>>(),
        vec!["z", "f"]
    );
    let t::Kind::BigInt { value, .. } = &tree.node(fields[0].value).unwrap().kind else {
        panic!("bigint")
    };
    let lo = u32::from_le_bytes(bytes.get(..4).unwrap().try_into().unwrap());
    let hi = u32::from_le_bytes(bytes.get(4..).unwrap().try_into().unwrap());
    assert_eq!(value.limbs(), &[lo, hi, 0, 1]);
    assert!(!value.is_negative());
    let t::Kind::Float { value, .. } = tree.node(fields[1].value).unwrap().kind else {
        panic!("Floatfeld")
    };
    assert_eq!(value.target, f::Target::Float);
    assert_eq!(value.bits, f::Bits::Single((f32::from(b) + 0.5).to_bits()));
}
#[cfg(test)]
mod tests {
    #[test]
    fn numeric_fields_and_failures_follow_generated_dictionary_structure() {
        for depth in 0..8 {
            for b in 0..=255 {
                super::model(&[depth, b]);
            }
        }
    }
    #[test]
    fn short_and_long_input_stays_in_bounded_dictionary_families() {
        for data in [vec![], vec![255; 8192], vec![7, 1], vec![7, 2]] {
            super::model(&data);
        }
    }
}
