//! Begrenztes DER-Profil für X.509 und Signaturen (X.690).
//! Nur einoktettige Tags. Der Aufrufer prüft das ASN.1-Schema.
use mb_base::Budget;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Incomplete,
    Invalid,
    Unsupported,
    Limit,
    Budget,
}
use Error::*;

pub const MAX_BYTES: usize = 1024 * 1024;
pub const MAX_DEPTH: usize = 24;
pub const MAX_ELEMENTS: usize = 16384;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Element<'a> {
    pub tag: u8,
    pub content: &'a [u8],
    pub encoded: &'a [u8],
}

pub(super) fn split(input: &[u8]) -> Result<(Element<'_>, &[u8]), Error> {
    let &[tag, first, ..] = input else {
        return Err(Incomplete);
    };
    if tag & 31 == 31 {
        return Err(Unsupported);
    }
    let mut offset = 2;
    let length = if first < 128 {
        usize::from(first)
    } else {
        let width = usize::from(first & 127);
        if width == 0 || first == 255 {
            return Err(Invalid);
        }
        if width > 3 {
            return Err(Limit);
        }
        offset += width;
        let bytes = input.get(2..offset).ok_or(Incomplete)?;
        if bytes[0] == 0 {
            return Err(Invalid);
        }
        let len = bytes.iter().fold(0usize, |x, &v| x * 256 + usize::from(v));
        if len < 128 {
            return Err(Invalid);
        }
        len
    };
    let end = offset.checked_add(length).ok_or(Limit)?;
    if end > MAX_BYTES {
        return Err(Limit);
    }
    let encoded = input.get(..end).ok_or(Incomplete)?;
    Ok((
        Element {
            tag,
            content: &encoded[offset..],
            encoded,
        },
        &input[end..],
    ))
}

fn primitive(tag: u8, b: &[u8]) -> Result<(), Error> {
    let valid = match tag {
        1 => matches!(b, [0] | [255]),
        2 | 10 => !matches!(b, [] | [0, 0..=127, ..] | [255, 128..=255, ..]),
        3 => match b {
            [0, ..] => true,
            [n @ 1..=7, .., last] => last & ((1u8 << n) - 1) == 0,
            _ => false,
        },
        4 => true,
        5 => b.is_empty(),
        6 => {
            let mut start = true;
            for &v in b {
                if start && v == 128 {
                    return Err(Invalid);
                }
                start = v & 128 == 0;
            }
            !b.is_empty() && start
        }
        12 => std::str::from_utf8(b).is_ok(),
        19 => b
            .iter()
            .all(|v| v.is_ascii_alphanumeric() || b" '()+,-./:=?".contains(v)),
        22 => b.is_ascii(),
        23 | 24 => {
            b.last() == Some(&b'Z')
                && b.len() == if tag == 23 { 13 } else { 15 }
                && b[..b.len() - 1].iter().all(u8::is_ascii_digit)
        }
        0 | 16 | 17 => false,
        _ => return Err(Unsupported),
    };
    if valid { Ok(()) } else { Err(Invalid) }
}

fn validate(e: Element<'_>, depth: usize, left: &mut usize, budget: &Budget) -> Result<(), Error> {
    if depth > MAX_DEPTH || *left == 0 {
        return Err(Limit);
    }
    *left -= 1;
    if !budget.spend(1) {
        return Err(Budget);
    }
    let context = e.tag & 0xc0 == 0x80;
    if e.tag & 0x20 == 0 {
        return if context {
            Ok(())
        } else {
            primitive(e.tag, e.content)
        };
    }
    if !context && !matches!(e.tag, 0x30 | 0x31) {
        return Err(Invalid);
    }
    let mut rest = e.content;
    let mut previous: &[u8] = &[];
    while !rest.is_empty() {
        let (child, next) =
            split(rest).map_err(|err| if err == Incomplete { Invalid } else { err })?;
        // RDN ist SET OF, sortiert nach vollständiger DER-Kodierung.
        if e.tag == 0x31 && previous > child.encoded {
            return Err(Invalid);
        }
        previous = child.encoded;
        validate(child, depth + 1, left, budget)?;
        rest = next;
    }
    Ok(())
}

/// Genau ein vollständiges DER-Objekt, ohne Restbytes.
pub fn parse<'a>(input: &'a [u8], budget: &Budget) -> Result<Element<'a>, Error> {
    if input.len() > MAX_BYTES {
        return Err(Limit);
    }
    if !budget.spend(input.len() as u64) {
        return Err(Budget);
    }
    let (root, rest) = split(input)?;
    if !rest.is_empty() {
        return Err(Invalid);
    }
    validate(root, 1, &mut { MAX_ELEMENTS }, budget)?;
    Ok(root)
}

/// Dekodiert die beiden positiven INTEGER in der festen Breite der Kurve.
/// Die Prüfung gegen die Gruppenordnung übernimmt der Anbieter.
pub fn ecdsa_signature(input: &[u8], width: usize, budget: &Budget) -> Result<Vec<u8>, Error> {
    if !matches!(width, 32 | 48) {
        return Err(Unsupported);
    }
    let seq = parse(input, budget)?;
    if seq.tag != 0x30 {
        return Err(Invalid);
    }
    let mut rest = seq.content;
    let mut raw = vec![0; 2 * width];
    for slot in raw.chunks_mut(width) {
        let (v, next) = split(rest).map_err(|_| Invalid)?;
        if v.tag != 2 || v.content[0] >= 128 || v.content == [0] {
            return Err(Invalid);
        }
        let value = v.content.strip_prefix(&[0]).unwrap_or(v.content);
        let start = width.checked_sub(value.len()).ok_or(Invalid)?;
        slot[start..].copy_from_slice(value);
        rest = next;
    }
    if !rest.is_empty() {
        return Err(Invalid);
    }
    Ok(raw)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn canonical() {
        let b = Budget::unlimited();
        for bad in [
            &[2, 0][..],
            &[2, 2, 0, 1],
            &[2, 2, 255, 255],
            &[1, 1, 1],
            &[3, 2, 3, 7],
            &[6, 1, 128],
            &[6, 2, 128, 0],
            &[4, 129, 1, 0],
            &[4, 128],
            &[5, 0, 0],
            &[48, 2, 4, 1],
            &[49, 6, 2, 1, 2, 2, 1, 1],
        ] {
            assert_eq!(parse(bad, &b), Err(Invalid), "{bad:?}");
        }
        let mut bytes = vec![4, 129, 128];
        bytes.extend([0; 128]);
        for i in 0..bytes.len() {
            assert_eq!(parse(&bytes[..i], &b), Err(Incomplete));
        }
        assert_eq!(parse(&bytes, &b).unwrap().content.len(), 128);
    }
    #[test]
    fn limits() {
        let mut v = vec![5, 0];
        for _ in 1..MAX_DEPTH {
            v.splice(0..0, [48, v.len() as u8]);
        }
        assert!(parse(&v, &Budget::unlimited()).is_ok());
        v.splice(0..0, [48, v.len() as u8]);
        assert_eq!(parse(&v, &Budget::unlimited()), Err(Limit));
        assert_eq!(parse(&[5, 0], &Budget::new(2)), Err(Budget));
        let mut many = vec![48, 130, 128, 0];
        many.extend([5, 0].repeat(MAX_ELEMENTS));
        assert_eq!(parse(&many, &Budget::unlimited()), Err(Limit));
        assert_eq!(parse(&[4, 131, 16, 0, 0], &Budget::unlimited()), Err(Limit));
    }
    #[test]
    fn integers() {
        let b = Budget::unlimited();
        let sig = ecdsa_signature(&[48, 7, 2, 2, 0, 128, 2, 1, 1], 32, &b).unwrap();
        assert_eq!((sig[31], sig[63]), (128, 1));
        for n in [0, 128, 255] {
            assert_eq!(
                ecdsa_signature(&[48, 6, 2, 1, n, 2, 1, 1], 32, &b),
                Err(Invalid)
            );
        }
    }
}
