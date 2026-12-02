//! Erwartete Form/Werte direkt aus einer begrenzten Dictionary-Deklaration.
use mb_base::Budget;
use mb_webidl::{
    conversion::numeric::Integer,
    defaults::{self, tree as d},
    index, members, types,
};
fn integer(tree: &d::Tree<'_>, id: d::Id, expected: i64) {
    assert!(matches!(
        &tree.node(id).unwrap().kind,
        d::Kind::Scalar(defaults::Value {
            kind: defaults::Kind::Integer(_, Integer::Signed(n)), ..
        }) if *n == expected
    ));
}
pub(super) fn model(data: &[u8]) {
    let depth = data.first().copied().unwrap_or(0) % 8;
    let byte = data.get(1).copied().unwrap_or(0);
    let mode = byte % 4;
    let special = match mode {
        1 => "required long need;",
        2 => "double problem=1.5;",
        _ => "DOMString absent;",
    };
    let mut source = format!(
        "dictionary Base {{ boolean z={}; {special} }}; dictionary D0 : Base {{ sequence<double> empty=[]; long a={byte}; }};",
        if byte & 4 == 0 { "false" } else { "true" }
    );
    for level in 1..=depth {
        source.push_str(&format!(
            "dictionary D{level} {{ long rank={}; D{} child={{}}; }};",
            u16::from(byte) + u16::from(level),
            level - 1
        ));
    }
    source.push_str(&format!("dictionary V {{ D{depth} value={{}}; }};"));
    let budget = Budget::new(1_000_000);
    let i = index::build_within(&[&source], index::Limits::default(), &budget).unwrap();
    let m = members::build_within(&i, members::Limits::default(), &budget).unwrap();
    let t = types::build_within(&i, &m, types::Limits::default(), &budget).unwrap();
    let input = defaults::Input::member(
        &t,
        m.members(i.find("V").unwrap()).unwrap().first().unwrap(),
    )
    .unwrap();
    let result = d::materialize_within(
        &i,
        &m,
        &t,
        input,
        d::Limits {
            scalar: defaults::Limits {
                literal_bytes: 64,
                visits: 64,
                pending: 32,
            },
            values: 32,
            fields: 32,
            members: 64,
            pending: 32,
        },
        &Budget::new(50_000),
    );
    if mode == 1 {
        assert_eq!(result.unwrap_err().kind, d::ErrorKind::RequiredMember);
        return;
    }
    if mode == 2 {
        assert_eq!(
            result.unwrap_err().kind,
            d::ErrorKind::Core(defaults::ErrorKind::Unsupported(
                defaults::Unsupported::Float
            ))
        );
        return;
    }
    let tree = result.unwrap();
    assert_eq!(tree.len(), usize::from(depth) * 2 + 4);
    let mut id = tree.root();
    for level in (1..=depth).rev() {
        let fields = tree.fields(id).unwrap();
        assert_eq!(
            fields.iter().map(|f| f.name).collect::<Vec<_>>(),
            vec!["child", "rank"]
        );
        integer(&tree, fields[1].value, i64::from(byte) + i64::from(level));
        id = fields[0].value;
    }
    let fields = tree.fields(id).unwrap();
    assert_eq!(
        fields.iter().map(|f| f.name).collect::<Vec<_>>(),
        vec!["z", "a", "empty"]
    );
    assert!(matches!(
        &tree.node(fields[0].value).unwrap().kind,
        d::Kind::Scalar(defaults::Value {kind:defaults::Kind::Boolean(b),..}) if *b == (byte&4 != 0)
    ));
    integer(&tree, fields[1].value, i64::from(byte));
    assert!(matches!(
        &tree.node(fields[2].value).unwrap().kind,
        d::Kind::Scalar(defaults::Value {
            kind: defaults::Kind::EmptySequence { .. },
            ..
        })
    ));
}
#[cfg(test)]
mod tests {
    #[test]
    fn bounded_declarations_predict_shapes_values_absence_and_errors() {
        for depth in 0..8 {
            for byte in 0..=255 {
                super::model(&[depth, byte]);
            }
        }
    }
    #[test]
    fn short_and_wide_input_stays_in_the_same_bounded_families() {
        for input in [vec![], vec![255; 8192], vec![0], vec![7, 2]] {
            super::model(&input);
        }
    }
}
