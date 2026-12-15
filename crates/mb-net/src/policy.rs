//! Ausgewählte Fetch-Headerregeln sowie flüchtige HSTS-Einträge.
use crate::site::{Site, matches};
use mb_url::{Host, Url};

pub fn nosniff(headers: &[(String, Vec<u8>)]) -> bool {
    headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("x-content-type-options"))
        .and_then(|(_, v)| v.split(|b| *b == b',').next())
        .is_some_and(|v| {
            std::str::from_utf8(v)
                .is_ok_and(|s| s.trim_matches([' ', '\t']).eq_ignore_ascii_case("nosniff"))
        })
}

/// Einzelnes CORS-Anfragefeld, ohne das Gesamtlimit aller Felder.
pub fn safelisted(name: &str, value: &[u8]) -> bool {
    if value.len() > 128 {
        return false;
    }
    let unsafe_byte = |b: u8| (b < 32 && b != 9) || b == 127 || b"\"():<>?@[\\]{}".contains(&b);
    match name.to_ascii_lowercase().as_str() {
        "accept" => !value.iter().copied().any(unsafe_byte),
        "accept-language" | "content-language" => value
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || b" *,-.;=".contains(b)),
        "content-type" => {
            !value.iter().copied().any(unsafe_byte)
                && value.split(|b| *b == b';').next().is_some_and(|s| {
                    [
                        "text/plain",
                        "application/x-www-form-urlencoded",
                        "multipart/form-data",
                    ]
                    .iter()
                    .any(|t| s.trim_ascii().eq_ignore_ascii_case(t.as_bytes()))
                })
        }
        "range" => std::str::from_utf8(value)
            .ok()
            .and_then(|s| s.strip_prefix("bytes="))
            .and_then(|s| s.split_once('-'))
            .is_some_and(|(a, b)| {
                let number = |s: &str| {
                    s.bytes()
                        .all(|c| c.is_ascii_digit())
                        .then(|| s.parse::<u64>().ok())
                        .flatten()
                };
                number(a)
                    .is_some_and(|start| b.is_empty() || number(b).is_some_and(|end| start <= end))
            }),
        _ => false,
    }
}

#[derive(Default)]
pub struct Hsts(Vec<(Site, String, bool, u64)>);
impl Hsts {
    /// Nur nach erfolgreicher TLS- und Zertifikatsprüfung aufrufen.
    pub fn verified(&mut self, top: &Site, url: &Url, header: &str, now: u64) {
        if url.scheme() != "https"
            || !matches!(url.host(), Some(Host::Domain(_)))
            || Site::new(url).is_none()
        {
            return;
        }
        let mut age = None;
        let mut sub = false;
        for part in header
            .split(';')
            .map(str::trim_ascii)
            .filter(|s| !s.is_empty())
        {
            let (key, value) = part.split_once('=').map_or((part, None), |(k, v)| {
                (k.trim_ascii(), Some(v.trim_ascii()))
            });
            if key.eq_ignore_ascii_case("max-age") {
                let Some(v) = value else { return };
                let v = v
                    .strip_prefix('"')
                    .and_then(|s| s.strip_suffix('"'))
                    .unwrap_or(v);
                if age.is_some() || v.is_empty() || !v.bytes().all(|b| b.is_ascii_digit()) {
                    return;
                }
                age = Some(v.parse::<u64>().unwrap_or(u64::MAX));
            } else if key.eq_ignore_ascii_case("includesubdomains") {
                if sub || value.is_some() {
                    return;
                }
                sub = true;
            }
        }
        let Some(age) = age else { return };
        let host = url.hostname();
        self.0
            .retain(|(t, h, _, end)| *end > now && !(t == top && h == &host));
        if age > 0 && self.0.len() < 4096 {
            self.0
                .push((top.clone(), host, sub, now.saturating_add(age)))
        }
    }
    pub fn upgrade(&self, top: &Site, url: &mut Url, now: u64) {
        if url.scheme() != "http" || !matches!(url.host(), Some(Host::Domain(_))) {
            return;
        }
        let host = url.hostname();
        if self.0.iter().any(|(t, h, sub, end)| {
            t == top && *end > now && (h == &host || (*sub && matches(&host, h)))
        }) {
            url.set_protocol("https");
        }
    }
}

#[test]
fn upgrades() {
    let url = |s| Url::parse(s, None).unwrap();
    let root = url("https://example.org");
    let top = Site::new(&root).unwrap();
    let mut h = Hsts::default();
    h.verified(&top, &root, "max-age=20; includeSubDomains", 0);
    h.verified(&top, &root, "max-age=0; max-age=1", 1);
    let mut child = url("http://x.example.org:80/a");
    h.upgrade(
        &Site::new(&url("https://other.test")).unwrap(),
        &mut child,
        2,
    );
    assert_eq!(child.scheme(), "http");
    h.upgrade(&top, &mut child, 2);
    assert_eq!(child.serialize(true), "https://x.example.org/a");
    let mut other = url("http://example.org:8080/");
    h.upgrade(&top, &mut other, 20);
    assert_eq!(other.scheme(), "http");
    h.upgrade(&top, &mut other, 19);
    assert_eq!(other.serialize(true), "https://example.org:8080/");
    assert!(safelisted("range", b"bytes=0-"));
    assert!(safelisted("content-type", b"text/plain;charset=utf-8"));
}
