//! Begrenzte UTF-16-Erwartung über den unabhängigen Skalarwert-Decoder aus std.
use mb_base::{Budget, DomString};
use mb_webidl::{conversion::strings as convert, types::StringType};

pub(super) fn model(data: &[u8]) {
    let units: Vec<_> = data
        .chunks(2)
        .take(64)
        .map(|part| {
            u16::from_le_bytes([
                part.first().copied().unwrap_or(0),
                part.get(1).copied().unwrap_or(0),
            ])
        })
        .collect();
    let input = DomString::from_code_units(&units);
    let expected: String = char::decode_utf16(units.iter().copied())
        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect();
    let converted =
        convert::from_dom_string_within(&input, StringType::USVString, 64, &Budget::new(129))
            .expect("begrenztes USV-Modell");
    assert_eq!(converted, DomString::from(expected.as_str()));
    assert_eq!(converted.len(), units.len());
    assert_eq!(
        convert::from_dom_string_within(&input, StringType::DOMString, 64, &Budget::new(129)),
        Ok(input.clone())
    );
    let expected = if let Some(unit) = units.iter().position(|&unit| unit > 255) {
        Err(convert::Error::TypeError { unit })
    } else {
        Ok(input)
    };
    let source = DomString::from_code_units(&units);
    assert_eq!(
        convert::from_dom_string_within(&source, StringType::ByteString, 64, &Budget::new(129)),
        expected
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_single_code_unit_agrees_with_the_scalar_oracle() {
        for unit in 0_u16..=u16::MAX {
            model(&unit.to_le_bytes());
        }
    }

    #[test]
    fn pairs_lone_surrogates_odd_and_oversized_inputs_are_bounded() {
        for input in [
            vec![],
            vec![255],
            vec![0; 129],
            vec![255; 1024],
            vec![0, 0xd8, 0, 0xdc, 0, 0xd8, 65, 0, 0, 0xdc],
        ] {
            model(&input);
        }
    }
}
