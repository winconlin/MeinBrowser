//! Schema und registrierbare Domain inklusive privater PSL-Regeln.
use mb_url::{Host, Url};
use std::{collections::HashSet, sync::OnceLock};

#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct Site(bool, String);

fn rules() -> &'static HashSet<String> {
    static RULES: OnceLock<HashSet<String>> = OnceLock::new();
    RULES.get_or_init(|| {
        include_str!("../../../data/public-suffix/public_suffix_list.dat")
            .lines()
            .filter(|s| !s.is_empty() && !s.starts_with("//"))
            .map(|s| {
                if s.is_ascii() {
                    return s.to_owned();
                }
                let name = s.trim_start_matches(['!', '*', '.']);
                let Ok(Host::Domain(domain)) = Host::parse(name, false) else {
                    panic!("Ungültige PSL-Regel {s}")
                };
                format!("{}{domain}", &s[..s.len() - name.len()])
            })
            .collect()
    })
}
pub(crate) fn registrable(host: &str) -> Option<&str> {
    let mut suffix = host;
    let mut previous = None;
    loop {
        if rules().contains(&format!("!{suffix}")) {
            return Some(suffix);
        }
        let Some((_, parent)) = suffix.split_once('.') else {
            return previous;
        };
        if rules().contains(suffix) || rules().contains(&format!("*.{parent}")) {
            return previous;
        }
        previous = Some(suffix);
        suffix = parent;
    }
}
pub(crate) fn matches(host: &str, domain: &str) -> bool {
    host == domain || host.strip_suffix(domain).is_some_and(|s| s.ends_with('.'))
}
impl Site {
    pub fn new(url: &Url) -> Option<Self> {
        if !matches!(url.scheme(), "http" | "https") {
            return None;
        }
        let mut host = url.hostname();
        if host.is_empty() || host.len() > 253 {
            return None;
        }
        if matches!(url.host(), Some(Host::Domain(_))) {
            let name = host.strip_suffix('.').unwrap_or(&host);
            if name.split('.').any(str::is_empty) {
                return None;
            }
            if let Some(domain) = registrable(name) {
                host = host[name.len() - domain.len()..].to_owned()
            }
        }
        Some(Self(url.scheme() == "https", host))
    }
}
#[test]
fn suffixes() {
    for (host, expected) in [
        ("a.b.co.uk", "b.co.uk"),
        ("a.github.io", "a.github.io"),
        ("a.b.c.ck", "b.c.ck"),
        ("x.www.ck", "www.ck"),
    ] {
        assert_eq!(registrable(host), Some(expected));
    }
    assert_eq!(registrable("github.io"), None);
}
