//! GET für lokale Testseiten. Die Freigabe gilt für genau einen Loopback-Ursprung.
use crate::{
    client::{self, Error, Request, Response},
    cookies::Jar,
    policy::Hsts,
    resolver::Resolver,
    site::Site,
};
use mb_base::Budget;
use mb_url::Url;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Default)]
struct Cache(Vec<(Site, String, u64, Response)>);

fn values<'a>(r: &'a Response, key: &'a str) -> impl Iterator<Item = &'a [u8]> {
    r.headers
        .iter()
        .filter(move |(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v.as_slice())
}

fn lifetime(r: &Response) -> Option<u64> {
    if r.status != 200
        || [
            "set-cookie",
            "set-cookie2",
            "vary",
            "content-range",
            "www-authenticate",
        ]
        .iter()
        .any(|k| values(r, k).next().is_some())
    {
        return None;
    }
    let mut max = None;
    for field in values(r, "cache-control") {
        for token in std::str::from_utf8(field).ok()?.split(',') {
            let lower = token.trim_ascii().to_ascii_lowercase();
            match lower.as_str() {
                "public" | "private" | "immutable" | "must-revalidate" => (),
                s if max.is_none() => max = Some(s.strip_prefix("max-age=")?.parse::<u64>().ok()?),
                _ => return None,
            }
        }
    }
    let mut ages = values(r, "age");
    let age = match ages.next() {
        Some(s) => std::str::from_utf8(s).ok()?.parse().ok()?,
        None => 0,
    };
    if ages.next().is_some() {
        return None;
    }
    max?.checked_sub(age)
}

impl Cache {
    fn get(&self, top: &Site, key: &str, now: u64) -> Option<&Response> {
        self.0
            .iter()
            .find(|(t, k, end, _)| t == top && k == key && *end > now)
            .map(|e| &e.3)
    }
    fn store(&mut self, top: &Site, key: String, now: u64, r: &Response) {
        self.0
            .retain(|(t, k, end, _)| *end > now && !(top == t && k == &key));
        let Some(age) = lifetime(r) else { return };
        if age == 0 || r.body.len() > 1024 * 1024 {
            return;
        }
        if self.0.len() >= 32 {
            self.0.remove(0);
        }
        self.0.push((
            top.clone(),
            key,
            now.saturating_add(age.min(86400)),
            r.clone(),
        ));
    }
}

pub struct Local {
    origin: mb_url::Origin,
    top: Site,
    cookies: Jar,
    cache: Cache,
    hsts: Hsts,
}

impl Local {
    pub fn new(page: &Url) -> Option<Self> {
        if page.scheme() != "http"
            || page.includes_credentials()
            || !matches!(page.hostname().as_str(), "127.0.0.1" | "[::1]")
        {
            return None;
        }
        Some(Self {
            origin: page.origin(),
            top: Site::new(page)?,
            cookies: Jar::default(),
            cache: Cache::default(),
            hsts: Hsts::default(),
        })
    }
    /// Zugriff für ein aktives Dokument desselben Ursprungs.
    pub fn document_cookie(&mut self, url: &Url, write: Option<&str>) -> Option<String> {
        if url.origin() != self.origin || url.includes_credentials() {
            return None;
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
        if let Some(line) = write {
            self.cookies.set_document(&self.top, url, line, now);
            return None;
        }
        Some(self.cookies.header(&self.top, url, now, false))
    }

    /// Gemeinsames Zeit- und Arbeitslimit für alle Weiterleitungen.
    pub fn get(
        &mut self,
        target: &Url,
        limit: usize,
        budget: &Budget,
    ) -> Result<(Url, Response), Error> {
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut url = target.clone();
        for step in 0..=20 {
            if !budget.spend(1) {
                return Err(Error::Budget);
            }
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(|_| Error::Protocol)?
                .as_secs();
            self.hsts.upgrade(&self.top, &mut url, now);
            if url.includes_credentials() || url.origin() != self.origin {
                return Err(Error::InvalidName);
            }
            let cookie = self.cookies.header(&self.top, &url, now, true);
            let key = url.serialize(true);
            if cookie.is_empty()
                && let Some(r) = self.cache.get(&self.top, &key, now)
            {
                if r.body.len() > limit {
                    return Err(Error::Limit);
                }
                return Ok((url, r.clone()));
            }
            let mut path = url.pathname();
            if let Some(q) = url.query() {
                path.push('?');
                path.push_str(q)
            }
            let host = url.hostname();
            let request = Request {
                host: host.trim_matches(['[', ']']),
                port: url.port().unwrap_or(80),
                path: &path,
                head: false,
                tls: None,
                max_body: limit,
                now: 0,
                deadline,
            };
            let mut r = client::with_cookie(
                &mb_crypto::Builtin,
                &Resolver::literals(),
                &request,
                budget,
                &cookie,
            )?;
            for v in values(&r, "set-cookie") {
                if let Ok(line) = std::str::from_utf8(v) {
                    self.cookies.receive(&self.top, &url, line, now)
                }
            }
            if matches!(r.status, 301 | 302 | 303 | 307 | 308) {
                let mut locations = values(&r, "location");
                if let Some(loc) = locations.next() {
                    if locations.next().is_some() || step == 20 {
                        return Err(Error::Protocol);
                    }
                    url = Url::parse(
                        std::str::from_utf8(loc).map_err(|_| Error::Protocol)?,
                        Some(&url),
                    )
                    .map_err(|_| Error::Protocol)?;
                    continue;
                }
            }
            if cookie.is_empty() {
                self.cache.store(&self.top, key, now, &r)
            }
            r.headers.retain(|(k, _)| {
                !k.eq_ignore_ascii_case("set-cookie") && !k.eq_ignore_ascii_case("set-cookie2")
            });
            return Ok((url, r));
        }
        Err(Error::Limit)
    }
}

#[test]
fn cache_partition() {
    let site = |s| Site::new(&Url::parse(s, None).unwrap()).unwrap();
    let a = site("https://a.test");
    let b = site("https://b.test");
    let mut cache = Cache::default();
    let mut r = Response {
        status: 200,
        body: vec![],
        headers: vec![
            ("cache-control".into(), b"max-age=20".to_vec()),
            ("age".into(), b"10".to_vec()),
        ],
    };
    cache.store(&a, "url".into(), 0, &r);
    assert!(cache.get(&a, "url", 9).is_some());
    assert!(cache.get(&a, "url", 10).is_none());
    assert!(cache.get(&b, "url", 9).is_none());
    r.headers
        .push(("cache-control".into(), b"no-store".to_vec()));
    cache.store(&a, "url".into(), 0, &r);
    assert!(cache.get(&a, "url", 1).is_none());
}

#[test]
fn redirects_and_cache() {
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
    };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let start = Url::parse(
        &format!("http://{}/start", listener.local_addr().unwrap()),
        None,
    )
    .unwrap();
    let mut local = Local::new(&start).unwrap();
    let server = std::thread::spawn(move || {
        for (path, status, extra) in [
            ("/start", "302 Found", "Location: /asset\r\n"),
            ("/asset", "200 OK", "Cache-Control: max-age=60\r\n"),
            ("/exit", "302 Found", "Location: http://example.test/\r\n"),
        ] {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let lines: Vec<_> = BufReader::new(&stream)
                .lines()
                .map(Result::unwrap)
                .take_while(|s| !s.is_empty())
                .collect();
            assert_eq!(lines[0], format!("GET {path} HTTP/1.1"));
            write!(
                stream,
                "HTTP/1.1 {status}\r\n{extra}Content-Length: 2\r\n\r\nok"
            )
            .unwrap();
        }
    });
    let budget = Budget::new(1_000_000);
    let (asset, r) = local.get(&start, 10, &budget).unwrap();
    assert_eq!(asset.pathname(), "/asset");
    assert_eq!(r.body, b"ok");
    assert!(matches!(local.get(&asset, 1, &budget), Err(Error::Limit)));
    assert_eq!(local.get(&asset, 10, &budget).unwrap().1.body, b"ok");
    let exit = Url::parse("/exit", Some(&start)).unwrap();
    assert!(matches!(
        local.get(&exit, 10, &budget),
        Err(Error::InvalidName)
    ));
    server.join().unwrap();
}
