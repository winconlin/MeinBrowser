//! Erwartete Werte aus kleinen Konstruktionen, keine Typgraph-Auswertung als Orakel.
use mb_base::{Budget, DomString};
use mb_webidl::{conversion::model as c, index, members, metadata, types};

struct Host {
    number: f64,
    text: DomString,
    fail: bool,
    calls: Vec<u8>,
}
impl c::Host for Host {
    type Value = u8;
    type Error = u8;
    fn class(&self, v: u8) -> c::Class {
        match v {
            1 => c::Class::String,
            2 => c::Class::BigInt,
            3 => c::Class::Undefined,
            4 => c::Class::Null,
            _ => c::Class::Object,
        }
    }
    fn string(&self, v: u8) -> Option<&DomString> {
        (v == 1).then_some(&self.text)
    }
    fn implements(&self, _: u8, _: index::DefinitionId) -> bool {
        false
    }
    fn to_boolean(&self, _: u8) -> bool {
        true
    }
    fn to_number(&mut self, _: u8, b: &Budget) -> Result<f64, u8> {
        self.calls.push(0);
        assert!(b.spend(2));
        if self.fail { Err(9) } else { Ok(self.number) }
    }
    fn to_string(&mut self, _: u8, b: &Budget) -> Result<u8, u8> {
        self.calls.push(1);
        assert!(b.spend(2));
        if self.fail { Err(9) } else { Ok(1) }
    }
    fn to_bigint(&mut self, _: u8, b: &Budget) -> Result<u8, u8> {
        self.calls.push(2);
        assert!(b.spend(2));
        if self.fail { Err(9) } else { Ok(2) }
    }
}
pub fn model(data: &[u8]) {
    let tag = data.first().copied().unwrap_or(0) % 10;
    let b = data.get(1).copied().unwrap_or(0);
    let units: Vec<_> = data
        .iter()
        .skip(2)
        .take(16)
        .copied()
        .collect::<Vec<_>>()
        .chunks(2)
        .map(|p| {
            u16::from_le_bytes([
                p.first().copied().unwrap_or(0),
                p.get(1).copied().unwrap_or(0),
            ])
        })
        .collect();
    let (decl, target, input, number, expected_call) = match tag {
        0 => ("", "[Clamp] octet", 0, f64::from(b) + 0.5, Some(0)),
        1 => ("", "octet", 0, -f64::from(b) - 0.75, Some(0)),
        2 => ("typedef float N;", "N", 0, f64::from(b) + 0.5, Some(0)),
        3 => ("", "USVString", 0, 0.0, Some(1)),
        4 => ("", "ByteString", 0, 0.0, Some(1)),
        5 => ("enum E { \"x\", \"y\" };", "E", 0, 0.0, Some(1)),
        6 => ("", "bigint", 0, 0.0, Some(2)),
        7 => ("", "object", 0, 0.0, None),
        8 => ("", "float?", 3, 0.0, None),
        _ => ("", "[LegacyNullToEmptyString] DOMString", 4, 0.0, None),
    };
    let source = format!("{decl} dictionary V {{ {target} value; }};");
    let build = Budget::new(200_000);
    let i = index::build_within(&[&source], index::Limits::default(), &build).unwrap();
    let m = members::build_within(&i, members::Limits::default(), &build).unwrap();
    let t = types::build_within(&i, &m, types::Limits::default(), &build).unwrap();
    let a = metadata::collect_within(&i, metadata::Limits::default(), &build).unwrap();
    let field = m.members(i.find("V").unwrap()).unwrap().first().unwrap();
    let ty = t.at(0, field.types[0].unwrap()).unwrap();
    let text = if tag == 5 {
        DomString::from(if b & 2 != 0 {
            "bad"
        } else if b & 1 == 0 {
            "x"
        } else {
            "y"
        })
    } else {
        DomString::from_code_units(&units)
    };
    let mut h = Host {
        number,
        text,
        fail: b & 128 != 0,
        calls: Vec::new(),
    };
    let s = c::Schema {
        index: &i,
        members: &m,
        types: &t,
        metadata: &a,
    };
    let result = c::convert_within(
        s,
        ty,
        input,
        &mut h,
        c::Limits {
            visits: 128,
            string_units: 32,
        },
        &Budget::new(10_000),
    );
    assert_eq!(h.calls, expected_call.into_iter().collect::<Vec<_>>());
    if h.fail && expected_call.is_some() {
        assert_eq!(result.unwrap_err().kind, c::ErrorKind::Host(9));
        return;
    }
    if tag == 4
        && let Some(position) = units.iter().position(|u| *u > 255)
    {
        assert_eq!(result.unwrap_err().kind, c::ErrorKind::StringUnit(position));
        return;
    }
    if tag == 5 && b & 2 != 0 {
        assert_eq!(result.unwrap_err().kind, c::ErrorKind::TypeError);
        return;
    }
    let v = result.unwrap();
    assert_eq!(v.declared(), ty);
    match (tag, v.to_js()) {
        (0, c::Representation::Number(x)) => {
            let rounded = if b == 255 {
                255
            } else {
                u16::from(b) + u16::from(b & 1)
            };
            assert_eq!(x, f64::from(rounded));
        }
        (1, c::Representation::Number(x)) => assert_eq!(x, f64::from((256 - u16::from(b)) % 256)),
        (2, c::Representation::Number(x)) => {
            assert_eq!(x.to_bits(), (f64::from(b) + 0.5).to_bits())
        }
        (3, c::Representation::String(x)) => assert!(
            x.code_units()
                .eq(String::from_utf16_lossy(&units).encode_utf16())
        ),
        (4, c::Representation::String(x)) => assert!(x.code_units().eq(units.iter().copied())),
        (5, c::Representation::String(x)) => {
            assert!(x.code_units().eq(if b & 1 == 0 { [120] } else { [121] }))
        }
        (6, c::Representation::Reference(x)) => assert_eq!(x, 2),
        (7, c::Representation::Reference(x)) => assert_eq!(x, 0),
        (8, c::Representation::Null) => {}
        (9, c::Representation::String(x)) => assert!(x.is_empty()),
        _ => panic!("Wertfamilie"),
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn typed_values_and_effects_follow_generated_cases() {
        for tag in 0..10 {
            for b in 0..=255 {
                super::model(&[tag, b, 0, 0xd8, b, 0]);
            }
        }
    }
    #[test]
    fn short_and_wide_inputs_keep_the_same_bounded_shape() {
        for v in [vec![], vec![255; 8192], vec![3, 0, 0x3d, 0xd8, 0, 0xde]] {
            super::model(&v);
        }
    }
}
