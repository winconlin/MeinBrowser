//! Enges X.509-v3-Profil für Offline-Tests (RFC 5280, RFC 9525).
//! Keine Systemanker, Widerrufs- oder CT-Prüfung. Kein Freigabeentscheid
//! für öffentliche HTTPS-Verbindungen.
use crate::der::{self, Element, Error, Error::*};
use mb_base::Budget;
use mb_crypto::{EcdsaCurve, HashAlgorithm, Provider, RsaKey, RsaPadding};
use std::net::IpAddr;

type Result<T> = std::result::Result<T, Error>;
const MAX_CERT: usize = 65536;
const MAX_CHAIN: usize = 8;
const MAX_ANCHORS: usize = 512;

fn take<'a>(input: &mut &'a [u8], tag: u8) -> Result<Element<'a>> {
    let (e, rest) = der::split(input).map_err(|_| Invalid)?;
    if e.tag != tag {
        return Err(Invalid);
    }
    *input = rest;
    Ok(e)
}
fn end(rest: &[u8]) -> Result<()> {
    if rest.is_empty() {
        Ok(())
    } else {
        Err(Invalid)
    }
}
fn sequence(bytes: &[u8]) -> Result<&[u8]> {
    let mut rest = bytes;
    let content = take(&mut rest, 48)?.content;
    end(rest)?;
    Ok(content)
}
fn bits<'a>(input: &mut &'a [u8]) -> Result<&'a [u8]> {
    take(input, 3)?.content.strip_prefix(&[0]).ok_or(Invalid)
}
fn positive(v: &[u8]) -> Result<&[u8]> {
    if v.is_empty() || v[0] >= 128 || v == [0] {
        return Err(Invalid);
    }
    Ok(v.strip_prefix(&[0]).unwrap_or(v))
}

fn date(input: &mut &[u8]) -> Result<u64> {
    let tag = *input.first().ok_or(Invalid)?;
    if !matches!(tag, 23 | 24) {
        return Err(Invalid);
    }
    let time = take(input, tag)?.content;
    let mut value = time[..time.len() - 1]
        .iter()
        .fold(0u64, |n, &d| n * 10 + u64::from(d - b'0'));
    if tag == 23 {
        value += if value < 500000000000 {
            20000000000000
        } else {
            19000000000000
        };
    } else if value < 20500000000000 {
        return Err(Invalid);
    }
    let year = value / 10000000000;
    let month = value / 100000000 % 100;
    let day = value / 1000000 % 100;
    let days = match month {
        2 if year.is_multiple_of(400) || year.is_multiple_of(4) && !year.is_multiple_of(100) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => return Err(Invalid),
    };
    if !(1..=days).contains(&day)
        || value / 10000 % 100 > 23
        || value / 100 % 100 > 59
        || value % 100 > 59
    {
        return Err(Invalid);
    }
    Ok(value)
}

#[derive(Clone, Copy)]
enum Key<'a> {
    Ed(&'a [u8; 32]),
    Ec(EcdsaCurve, &'a [u8]),
    Rsa(RsaKey<'a>),
}
const ED: &[u8] = &[43, 101, 112];
const EC: &[u8] = &[42, 134, 72, 206, 61, 2, 1];
const RSA: &[u8] = &[42, 134, 72, 134, 247, 13, 1, 1, 1];

fn public_key<'a>(mut spki: &'a [u8], budget: &Budget) -> Result<Key<'a>> {
    let mut algorithm = take(&mut spki, 48)?.content;
    let oid = take(&mut algorithm, 6)?.content;
    let key = bits(&mut spki)?;
    end(spki)?;
    let result = match oid {
        ED => Key::Ed(key.try_into().map_err(|_| Invalid)?),
        EC => {
            let curve = match take(&mut algorithm, 6)?.content {
                [42, 134, 72, 206, 61, 3, 1, 7] if key.len() == 65 => EcdsaCurve::P256,
                [43, 129, 4, 0, 34] if key.len() == 97 => EcdsaCurve::P384,
                _ => return Err(Unsupported),
            };
            if key[0] != 4 {
                return Err(Invalid);
            }
            Key::Ec(curve, key)
        }
        RSA => {
            take(&mut algorithm, 5)?;
            der::parse(key, budget)?;
            let mut fields = sequence(key)?;
            let modulus = positive(take(&mut fields, 2)?.content)?;
            let e = positive(take(&mut fields, 2)?.content)?;
            end(fields)?;
            if e.len() > 4 || !(256..=1024).contains(&modulus.len()) {
                return Err(Unsupported);
            }
            let exponent = e.iter().fold(0u32, |n, &x| (n << 8) | u32::from(x));
            if exponent < 3
                || exponent & 1 == 0
                || modulus[modulus.len() - 1] & 1 == 0
                || (modulus.len() == 256 && modulus[0] < 128)
            {
                return Err(Invalid);
            }
            Key::Rsa(RsaKey { modulus, exponent })
        }
        _ => return Err(Unsupported),
    };
    end(algorithm)?;
    Ok(result)
}

#[derive(Default)]
struct Extensions<'a> {
    ca: bool,
    limit: Option<usize>,
    usage: Option<u8>,
    names: Option<&'a [u8]>,
}

fn extensions<'a>(input: &'a [u8], budget: &Budget) -> Result<Extensions<'a>> {
    let mut rest = sequence(input)?;
    if rest.is_empty() {
        return Err(Invalid);
    }
    let mut out = Extensions::default();
    let mut seen = Vec::new();
    while !rest.is_empty() {
        if seen.len() >= 64 {
            return Err(Limit);
        }
        let mut ext = take(&mut rest, 48)?.content;
        let oid = take(&mut ext, 6)?.content;
        if seen.contains(&oid) {
            return Err(Invalid);
        }
        seen.push(oid);
        let critical = ext.first() == Some(&1);
        if critical && take(&mut ext, 1)?.content != [255] {
            return Err(Invalid);
        }
        let value = take(&mut ext, 4)?.content;
        end(ext)?;
        match oid {
            [85, 29, 19] => {
                der::parse(value, budget)?;
                let mut fields = sequence(value)?;
                if fields.first() == Some(&1) {
                    if take(&mut fields, 1)?.content != [255] {
                        return Err(Invalid);
                    }
                    out.ca = true;
                }
                if out.ca && !fields.is_empty() {
                    let [v @ 0..=127] = take(&mut fields, 2)?.content else {
                        return Err(Unsupported);
                    };
                    out.limit = Some(usize::from(*v));
                }
                end(fields)?;
            }
            [85, 29, 15] => {
                let v = der::parse(value, budget)?;
                if v.tag != 3 || !(2..=3).contains(&v.content.len()) {
                    return Err(Invalid);
                }
                let last = *v.content.last().unwrap();
                if last == 0
                    || last.trailing_zeros() != u32::from(v.content[0])
                    || v.content.len() == 3 && last != 128
                {
                    return Err(Invalid);
                }
                out.usage = Some(v.content[1]);
            }
            [85, 29, 17] => {
                der::parse(value, budget)?;
                let names = sequence(value)?;
                if names.is_empty() {
                    return Err(Invalid);
                }
                let mut list = names;
                while !list.is_empty() {
                    let (e, next) = der::split(list)?;
                    match e.tag {
                        0x82 if e.content.is_ascii() && !e.content.contains(&0) => {}
                        0x87 if matches!(e.content.len(), 4 | 16) => {}
                        _ => return Err(Unsupported),
                    }
                    list = next;
                }
                out.names = Some(names);
            }
            [85, 29, 37] => {
                der::parse(value, budget)?;
                let mut purposes = sequence(value)?;
                let mut server = false;
                while !purposes.is_empty() {
                    server |= take(&mut purposes, 6)?.content == [43, 6, 1, 5, 5, 7, 3, 1];
                }
                if !server {
                    return Err(Unsupported);
                }
            }
            [85, 29, 30] | [85, 29, 33] | [85, 29, 36] | [85, 29, 54] => return Err(Unsupported),
            _ if critical => return Err(Unsupported),
            _ => {}
        }
    }
    Ok(out)
}

pub struct Certificate<'a> {
    tbs: &'a [u8],
    issuer: &'a [u8],
    subject: &'a [u8],
    start: u64,
    until: u64,
    key: Key<'a>,
    ext: Extensions<'a>,
    algorithm: &'a [u8],
    signature: &'a [u8],
}

/// Liest ein einzelnes v3-Zertifikat. Erst die Pfadprüfung prüft Signatur
/// und Vertrauensanker.
pub fn parse<'a>(input: &'a [u8], budget: &Budget) -> Result<Certificate<'a>> {
    if input.len() > MAX_CERT {
        return Err(Limit);
    }
    der::parse(input, budget)?;
    let mut cert = sequence(input)?;
    let tbs = take(&mut cert, 48)?;
    let algorithm = take(&mut cert, 48)?.content;
    let signature = bits(&mut cert)?;
    end(cert)?;
    let mut fields = tbs.content;
    if take(&mut fields, 0xa0)?.content != [2, 1, 2] {
        return Err(Unsupported);
    }
    let serial = take(&mut fields, 2)?.content;
    positive(serial)?;
    if serial.len() > 20 || take(&mut fields, 48)?.content != algorithm {
        return Err(Invalid);
    }
    let issuer = take(&mut fields, 48)?.content;
    let mut validity = take(&mut fields, 48)?.content;
    let start = date(&mut validity)?;
    let until = date(&mut validity)?;
    end(validity)?;
    let subject = take(&mut fields, 48)?.content;
    if issuer.is_empty() || subject.is_empty() || start > until {
        return Err(Invalid);
    }
    let key = public_key(take(&mut fields, 48)?.content, budget)?;
    let ext = extensions(take(&mut fields, 0xa3)?.content, budget)?;
    end(fields)?;
    Ok(Certificate {
        tbs: tbs.encoded,
        issuer,
        subject,
        start,
        until,
        key,
        ext,
        algorithm,
        signature,
    })
}

pub(super) fn valid_dns(name: &str) -> bool {
    name.len() <= 253
        && name.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

fn dns_matches(pattern: &str, name: &str) -> bool {
    if !valid_dns(name) {
        return false;
    }
    if let Some(suffix) = pattern.strip_prefix("*.") {
        return valid_dns(suffix)
            && suffix.contains('.')
            && name
                .split_once('.')
                .is_some_and(|(_, tail)| suffix.eq_ignore_ascii_case(tail));
    }
    pattern.eq_ignore_ascii_case(name)
}

impl Certificate<'_> {
    /// ASCII-A-Label oder IP-Adresse ohne Klammern. Kein CN-Rückfall.
    pub fn matches_name(&self, name: &str) -> bool {
        if name.len() > 254 || name.contains('%') {
            return false;
        }
        let ip = name.parse::<IpAddr>().ok();
        let mut rest = self.ext.names.unwrap_or_default();
        while let Ok((e, next)) = der::split(rest) {
            let found = match (e.tag, ip) {
                (0x82, None) => std::str::from_utf8(e.content)
                    .is_ok_and(|pat| dns_matches(pat, name.strip_suffix('.').unwrap_or(name))),
                (0x87, Some(IpAddr::V4(v))) => e.content == v.octets(),
                (0x87, Some(IpAddr::V6(v))) => e.content == v.octets(),
                _ => false,
            };
            if found {
                return true;
            }
            rest = next;
        }
        false
    }

    fn signed_by(&self, issuer: &Self, provider: &dyn Provider, budget: &Budget) -> Result<bool> {
        if self.issuer != issuer.subject {
            return Ok(false);
        }
        if !budget.spend(100000) {
            return Err(Budget);
        }
        let mut algo = self.algorithm;
        let oid = take(&mut algo, 6)?.content;
        let sig = self.signature;
        use HashAlgorithm::*;
        Ok(match (issuer.key, oid) {
            (Key::Ed(key), ED) => {
                end(algo)?;
                provider.ed25519_verify(key, self.tbs, sig.try_into().map_err(|_| Invalid)?)
            }
            (Key::Ec(curve, key), [42, 134, 72, 206, 61, 4, 3, n]) => {
                end(algo)?;
                let hash = match n {
                    2 => Sha256,
                    3 => Sha384,
                    4 => Sha512,
                    _ => return Err(Unsupported),
                };
                let width = match curve {
                    EcdsaCurve::P256 => 32,
                    EcdsaCurve::P384 => 48,
                };
                let raw = der::ecdsa_signature(sig, width, budget)?;
                provider.ecdsa_verify(curve, hash, key, self.tbs, &raw)
            }
            (Key::Rsa(key), [42, 134, 72, 134, 247, 13, 1, 1, 10]) => {
                let (hash, padding) = pss_parameters(algo)?;
                provider.rsa_verify(key, padding, hash, self.tbs, sig)
            }
            (Key::Rsa(key), [42, 134, 72, 134, 247, 13, 1, 1, n]) => {
                take(&mut algo, 5)?;
                end(algo)?;
                let hash = match n {
                    11 => Sha256,
                    12 => Sha384,
                    13 => Sha512,
                    _ => return Err(Unsupported),
                };
                provider.rsa_verify(key, RsaPadding::Pkcs1v15, hash, self.tbs, sig)
            }
            _ => false,
        })
    }

    fn eligible(&self, now: u64, depth: usize) -> bool {
        self.start <= now
            && now <= self.until
            && self.ext.ca == (depth > 0)
            && self.ext.limit.is_none_or(|n| depth <= n + 1)
            && self.ext.usage.is_none_or(|v| {
                if depth == 0 {
                    v & 128 != 0 && v & 4 == 0
                } else {
                    v & 4 != 0
                }
            })
    }
}

/// Geordnete Kette ab dem Server, ohne Anker. Nur der getrennte Ankersatz
/// ist vertrauenswürdig. UTC-Zeit im Format YYYYMMDDhhmmss.
pub fn verify_chain(
    chain: &[Certificate<'_>],
    anchors: &[Certificate<'_>],
    name: &str,
    now: u64,
    provider: &dyn Provider,
    budget: &Budget,
) -> Result<bool> {
    if chain.len() > MAX_CHAIN || anchors.len() > MAX_ANCHORS {
        return Err(Limit);
    }
    let Some(leaf) = chain.first() else {
        return Err(Invalid);
    };
    if !leaf.matches_name(name) {
        return Ok(false);
    }
    for (i, c) in chain.iter().enumerate() {
        if !c.eligible(now, i) {
            return Ok(false);
        }
        if i > 0 && !chain[i - 1].signed_by(c, provider, budget)? {
            return Ok(false);
        }
    }
    let top = chain.last().unwrap();
    for anchor in anchors {
        if !budget.spend(1) {
            return Err(Budget);
        }
        if anchor.eligible(now, chain.len()) && top.signed_by(anchor, provider, budget)? {
            return Ok(true);
        }
    }
    Ok(false)
}

impl Certificate<'_> {
    pub(super) fn verify_tls(
        &self,
        provider: &dyn Provider,
        scheme: u16,
        msg: &[u8],
        sig: &[u8],
        budget: &Budget,
    ) -> Result<bool> {
        if !budget.spend(100000) {
            return Err(Budget);
        }
        use HashAlgorithm::*;
        Ok(match (self.key, scheme) {
            (Key::Ed(key), 0x0807) => {
                provider.ed25519_verify(key, msg, sig.try_into().map_err(|_| Invalid)?)
            }
            (Key::Rsa(key), 0x0804..=0x0806) => {
                let alg = match scheme {
                    0x0804 => Sha256,
                    0x0805 => Sha384,
                    _ => Sha512,
                };
                provider.rsa_verify(
                    key,
                    RsaPadding::Pss {
                        salt_len: alg.output_len(),
                    },
                    alg,
                    msg,
                    sig,
                )
            }
            (Key::Ec(curve @ EcdsaCurve::P256, key), 0x0403)
            | (Key::Ec(curve @ EcdsaCurve::P384, key), 0x0503) => {
                let alg = if scheme == 0x0403 { Sha256 } else { Sha384 };
                provider.ecdsa_verify(
                    curve,
                    alg,
                    key,
                    msg,
                    &der::ecdsa_signature(sig, alg.output_len(), budget)?,
                )
            }
            _ => false,
        })
    }
}

/// Sucht vom ersten Zertifikat aus einen kurzen Pfad zu einem separat
/// übergebenen Anker. Weitere mitgelieferte Zertifikate sind nur Kandidaten.
/// Im unterstützten Profil ist ein kürzerer Pfad für pathLenConstraint
/// stets mindestens so gut wie ein längerer zum gleichen Zertifikat.
pub fn verify_path(
    presented: &[Certificate<'_>],
    anchors: &[Certificate<'_>],
    name: &str,
    now: u64,
    provider: &dyn Provider,
    budget: &Budget,
) -> Result<bool> {
    if presented.len() > 32 || anchors.len() > MAX_ANCHORS {
        return Err(Limit);
    }
    let Some(leaf) = presented.first() else {
        return Err(Invalid);
    };
    if !leaf.eligible(now, 0) || !leaf.matches_name(name) {
        return Ok(false);
    }
    let mut queue = std::collections::VecDeque::from([(0usize, 0usize)]);
    let mut seen = [false; 32];
    seen[0] = true;
    // Das gleiche Zertifikat darf kein zweites Mal eine teure
    // Signaturprüfung auslösen, auch bei mehrfacher Übertragung.
    for (i, candidate) in presented.iter().enumerate().skip(1) {
        for other in &presented[..i] {
            if candidate.tbs.len() != other.tbs.len()
                || candidate.signature.len() != other.signature.len()
            {
                continue;
            }
            if !budget.spend((candidate.tbs.len() + candidate.signature.len()) as u64) {
                return Err(Budget);
            }
            if candidate.tbs == other.tbs && candidate.signature == other.signature {
                seen[i] = true;
                break;
            }
        }
    }
    while let Some((index, depth)) = queue.pop_front() {
        let child = &presented[index];
        let accepts = |parent: &Certificate<'_>| -> Result<bool> {
            if !budget.spend(1 + child.issuer.len() as u64) {
                return Err(Budget);
            }
            if !parent.eligible(now, depth + 1) {
                return Ok(false);
            }
            match child.signed_by(parent, provider, budget) {
                Err(Unsupported | Invalid) => Ok(false),
                result => result,
            }
        };
        for anchor in anchors {
            if accepts(anchor)? {
                return Ok(true);
            }
        }
        if depth + 1 >= MAX_CHAIN {
            continue;
        }
        for (i, candidate) in presented.iter().enumerate().skip(1) {
            if !seen[i] && accepts(candidate)? {
                seen[i] = true;
                queue.push_back((i, depth + 1));
            }
        }
    }
    Ok(false)
}

// RFC 4055 §3.1. Die SHA-1-Vorgaben für Hash und MGF1 sind nicht
// zugelassen. Bei fehlender Salzlänge gilt die ASN.1-Vorgabe von 20.
fn hash_identifier(raw: &[u8]) -> Result<HashAlgorithm> {
    let mut fields = sequence(raw)?;
    let alg = match take(&mut fields, 6)?.content {
        [96, 134, 72, 1, 101, 3, 4, 2, 1] => HashAlgorithm::Sha256,
        [96, 134, 72, 1, 101, 3, 4, 2, 2] => HashAlgorithm::Sha384,
        [96, 134, 72, 1, 101, 3, 4, 2, 3] => HashAlgorithm::Sha512,
        _ => return Err(Unsupported),
    };
    if !fields.is_empty() {
        take(&mut fields, 5)?;
    }
    end(fields)?;
    Ok(alg)
}

fn pss_parameters(params: &[u8]) -> Result<(HashAlgorithm, RsaPadding)> {
    let mut fields = sequence(params)?;
    let hash = hash_identifier(take(&mut fields, 0xa0)?.content)?;
    let mut mgf = sequence(take(&mut fields, 0xa1)?.content)?;
    if take(&mut mgf, 6)?.content != [42, 134, 72, 134, 247, 13, 1, 1, 8]
        || hash_identifier(mgf)? != hash
    {
        return Err(Unsupported);
    }
    let salt_len = if fields.is_empty() {
        20
    } else {
        let mut salt = take(&mut fields, 0xa2)?.content;
        let [v @ 0..=127] = take(&mut salt, 2)?.content else {
            return Err(Unsupported);
        };
        if *v == 20 {
            return Err(Invalid);
        }
        end(salt)?;
        usize::from(*v)
    };
    end(fields)?;
    Ok((hash, RsaPadding::Pss { salt_len }))
}
