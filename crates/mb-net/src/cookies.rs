//! Flüchtige Cookie-Partitionen. Zeitangaben in Unix-Sekunden.
use crate::site::{Site, matches, registrable};
use mb_url::{Host, Url};

#[derive(Default)]
pub struct Jar(Vec<Cookie>);
struct Cookie {
    top: Site,
    name: String,
    value: String,
    domain: String,
    host_only: bool,
    path: String,
    secure: bool,
    http_only: bool,
    cross_site: bool,
    until: u64,
}
fn covers(path: &str, prefix: &str) -> bool {
    path == prefix
        || path
            .strip_prefix(prefix)
            .is_some_and(|s| prefix.ends_with('/') || s.starts_with('/'))
}
fn pair(s: &str) -> (&str, &str) {
    let (a, b) = s.split_once('=').unwrap_or((s, ""));
    (a.trim_ascii(), b.trim_ascii())
}

impl Jar {
    /// Ein Set-Cookie-Feld einer HTTP-Antwort. Nur Unterressourcen, keine Navigation.
    pub fn receive(&mut self, top: &Site, url: &Url, line: &str, now: u64) {
        self.store(top, url, line, now, true);
    }

    /// Schreibzugriff über document.cookie, auch beim Löschen ohne HttpOnly-Rechte.
    pub fn set_document(&mut self, top: &Site, url: &Url, line: &str, now: u64) {
        self.store(top, url, line, now, false);
    }

    fn store(&mut self, top: &Site, url: &Url, line: &str, now: u64, http: bool) {
        let Some(site) = Site::new(url) else { return };
        if line.len() > 16384 || line.bytes().any(|b| b.is_ascii_control() && b != 9) {
            return;
        }
        let mut parts = line.split(';');
        let first = parts.next().unwrap();
        let (name, value) = if first.contains('=') {
            pair(first)
        } else {
            ("", first.trim_ascii())
        };
        if name.len() + value.len() > 4096 || (name.is_empty() && value.is_empty()) {
            return;
        }
        let host = url.hostname();
        let mut domain = host.clone();
        let mut host_only = true;
        let mut path = "";
        let (mut secure, mut http_only, mut cross_site, mut partitioned) =
            (false, false, false, false);
        let mut age = None;
        let mut expires = None;
        for part in parts {
            let (key, v) = pair(part);
            if v.len() > 1024 {
                continue;
            }
            match key.to_ascii_lowercase().as_str() {
                "secure" => secure = true,
                "httponly" => http_only = true,
                "partitioned" => partitioned = true,
                "samesite" => cross_site = v.eq_ignore_ascii_case("none"),
                "path" => path = v,
                "domain" if !v.is_empty() => {
                    domain = v.strip_prefix('.').unwrap_or(v).to_ascii_lowercase();
                    host_only = false;
                }
                "max-age" => {
                    let digits = v.strip_prefix('-').unwrap_or(v);
                    if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
                        age = Some(if v.starts_with('-') {
                            0
                        } else {
                            v.parse().unwrap_or(u64::MAX)
                        });
                    }
                }
                "expires" => expires = timestamp(v).or(expires),
                _ => (),
            }
        }
        if !host_only
            && (!matches!(url.host(), Some(Host::Domain(_)))
                || !matches(&host, &domain)
                || domain.ends_with('.')
                || registrable(&domain).is_none())
        {
            return;
        }
        let prefix = if name.is_empty() { value } else { name }.to_ascii_lowercase();
        let locked = prefix.starts_with("__host-");
        if (secure && url.scheme() != "https")
            || ((cross_site || partitioned) && !secure)
            || (!cross_site && top != &site)
            || ((locked || prefix.starts_with("__secure-")) && (!secure || name.is_empty()))
            || (locked && (!host_only || path != "/"))
        {
            return;
        }
        let pathname = url.pathname();
        if !path.starts_with('/') {
            path = pathname
                .rsplit_once('/')
                .map(|(p, _)| p)
                .filter(|p| !p.is_empty())
                .unwrap_or("/");
        }
        self.0.retain(|c| c.until > now);
        if url.scheme() != "https"
            && self.0.iter().any(|c| {
                c.secure
                    && c.top == *top
                    && c.name == name
                    && (matches(&domain, &c.domain) || matches(&c.domain, &domain))
                    && covers(path, &c.path)
            })
        {
            return;
        }
        let until = age
            .map(|a| now.saturating_add(a))
            .or(expires)
            .unwrap_or(u64::MAX)
            .min(now.saturating_add(400 * 86400));
        let pos = self.0.iter().position(|c| {
            c.top == *top
                && c.name == name
                && c.domain == domain
                && c.path == path
                && c.host_only == host_only
        });
        if !http && (http_only || pos.is_some_and(|i| self.0[i].http_only)) {
            return;
        }
        if until <= now {
            if let Some(i) = pos {
                self.0.remove(i);
            }
            return;
        }
        let cookie = Cookie {
            top: top.clone(),
            name: name.into(),
            value: value.into(),
            domain,
            host_only,
            path: path.into(),
            secure,
            http_only,
            cross_site,
            until,
        };
        if let Some(i) = pos {
            self.0[i] = cookie
        } else if self.0.len() < 3000 && self.0.iter().filter(|c| c.top == *top).count() < 180 {
            self.0.push(cookie)
        }
    }
    /// Bei Skriptzugriff HttpOnly ausblenden.
    pub fn header(&self, top: &Site, url: &Url, now: u64, http: bool) -> String {
        let Some(site) = Site::new(url) else {
            return String::new();
        };
        let host = url.hostname();
        let path = url.pathname();
        let mut list: Vec<_> = self
            .0
            .iter()
            .filter(|c| {
                c.top == *top
                    && c.until > now
                    && (c.cross_site || site == *top)
                    && (http || !c.http_only)
                    && (!c.secure || url.scheme() == "https")
                    && (host == c.domain || (!c.host_only && matches(&host, &c.domain)))
                    && covers(&path, &c.path)
            })
            .collect();
        list.sort_by_key(|c| std::cmp::Reverse(c.path.len()));
        list.iter()
            .map(|c| {
                if c.name.is_empty() {
                    c.value.clone()
                } else {
                    format!("{}={}", c.name, c.value)
                }
            })
            .collect::<Vec<_>>()
            .join("; ")
    }
}

fn timestamp(s: &str) -> Option<u64> {
    let mut numbers = Vec::new();
    let mut time = None;
    let mut month = None;
    for token in s.split(|c: char| !c.is_ascii_alphanumeric() && c != ':') {
        if token.contains(':') {
            let mut it = token.split(':');
            let mut next = || it.next().filter(|t| t.len() <= 2)?.parse::<u64>().ok();
            time = Some((next()?, next()?, next()?));
        } else if let Ok(n) = token.parse::<u64>() {
            numbers.push(n)
        } else if let Some(m) = [
            "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
        ]
        .iter()
        .position(|m| token.get(..3).is_some_and(|t| t.eq_ignore_ascii_case(m)))
        {
            month = Some(m)
        }
    }
    let (h, m, s) = time?;
    let day = *numbers.first()?;
    let year = match *numbers.get(1)? {
        y @ 0..=69 => 2000 + y,
        y @ 70..=99 => 1900 + y,
        y => y,
    };
    if !(1601..=9999).contains(&year) || day == 0 || h > 23 || m > 59 || s > 59 {
        return None;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let months = [
        31,
        28 + u64::from(leap),
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let month = month?;
    if day > months[month] {
        return None;
    }
    if year < 1970 {
        return Some(0);
    }
    let days = |y: u64| 365 * y + y / 4 - y / 100 + y / 400;
    Some(
        (days(year - 1) - days(1969) + months[..month].iter().sum::<u64>() + day - 1) * 86400
            + h * 3600
            + m * 60
            + s,
    )
}

#[test]
fn boundaries() {
    let url = |s| Url::parse(s, None).unwrap();
    let a = Site::new(&url("https://a.github.io")).unwrap();
    let b = Site::new(&url("https://b.github.io")).unwrap();
    let target = url("https://x.example.org/a/b");
    let mut jar = Jar::default();
    for line in [
        "__Host-id=7; Path=/; Secure; SameSite=None; HttpOnly; Partitioned; Max-Age=10",
        "x=1; SameSite=None",
        "y=2; Secure",
        "z=3; Secure; SameSite=None; Domain=org",
        "__Host-id=9; Secure; SameSite=None",
    ] {
        jar.receive(&a, &target, line, 0);
    }
    assert_eq!(jar.header(&a, &target, 9, true), "__Host-id=7");
    assert_eq!(jar.header(&a, &target, 9, false), "");
    assert_eq!(jar.header(&b, &target, 9, true), "");
    assert_eq!(jar.header(&a, &target, 10, true), "");
    assert_eq!(timestamp("Wed, 01 Jan 2025 00:00:00 GMT"), Some(1735689600));
}
