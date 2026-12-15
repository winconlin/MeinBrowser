//! Gepinnte WPT-Tabellen, ohne testharness.js und WPT-Server.
use super::{eval, load};
use mb_net::{cookies::Jar, site::Site};
use mb_url::Url;

#[test]
fn cookie_tables() {
    let mut page = load("<!doctype html><script>void 0</script>");
    let mut count = 0;
    let mut deviations = Vec::new();
    let set = Url::parse(
        "https://web-platform.test/cookies/resources/cookie.py",
        None,
    )
    .unwrap();
    let top = Site::new(&set).unwrap();
    let now = 1767225600;
    for file in [
        "attributes/max-age",
        "attributes/expires",
        "attributes/invalid",
        "attributes/path",
        "attributes/secure.https",
        "name/name",
        "value/value",
    ] {
        let path = format!("cookies/{file}.html");
        let html = testdata::read("wpt", &path);
        let array = html
            .split_once(" = [")
            .unwrap()
            .1
            .split_once("];")
            .unwrap()
            .0;
        let json = eval(&mut page, &format!("JSON.stringify([{array}])"));
        let cases = mb_json::parse(&json)
            .unwrap_or_else(|_| panic!("{file} {}", json.chars().take(100).collect::<String>()));
        let document = Url::parse(&format!("/{path}"), Some(&set)).unwrap();
        for case in cases.as_array().unwrap() {
            let mut jar = Jar::default();
            let input = case.get("cookie").unwrap();
            for field in input.as_array().unwrap_or(std::slice::from_ref(input)) {
                jar.receive(&top, &set, field.as_str().unwrap(), now);
            }
            let url = if case.get("defaultPath").and_then(|v| v.as_bool()) == Some(false) {
                &document
            } else {
                &set
            };
            let expected = case.get("expected").unwrap().as_str().unwrap();
            let actual = jar.header(&top, url, now, false);
            if actual != expected {
                // Der HTTP-Decoder verwirft nacktes LF.
                assert_eq!(input.as_str(), Some("test=13\nZYX"));
                assert!(actual.is_empty());
                deviations.push(file);
            }
            count += 1;
        }
    }
    assert_eq!(deviations, ["value/value"]);
    assert_eq!(count, 132);
}

#[test]
fn fetch_tables() {
    use mb_net::policy::{nosniff, safelisted};
    let read = |path| mb_json::parse(&testdata::read("wpt", path)).unwrap();
    let cases = read("fetch/nosniff/resources/x-content-type-options.json");
    let rows = cases.as_array().unwrap();
    assert_eq!(rows.len(), 15);
    for row in rows {
        let input = row.get("input").unwrap().as_str().unwrap();
        let fields: Vec<_> = input
            .split("\r\n")
            .filter_map(|line| line.split_once(':'))
            .map(|(k, v)| (k.into(), v.as_bytes().to_vec()))
            .collect();
        assert_eq!(
            nosniff(&fields),
            row.get("nosniff").unwrap().as_bool().unwrap(),
            "{input:?}"
        );
    }
    let cases = read("fetch/api/cors/resources/not-cors-safelisted.json");
    let rows = cases.as_array().unwrap();
    assert_eq!(rows.len(), 11);
    for row in rows {
        let pair = row.as_array().unwrap();
        assert!(!safelisted(
            pair[0].as_str().unwrap(),
            pair[1].as_str().unwrap().as_bytes()
        ));
    }
}
#[cfg(any(
    windows,
    all(
        any(target_os = "linux", target_os = "macos"),
        any(target_arch = "x86_64", target_arch = "aarch64")
    )
))]
#[test]
fn local_page() {
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
    };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = Url::parse(
        &format!("http://{}/index.html", listener.local_addr().unwrap()),
        None,
    )
    .unwrap();
    let fetch = crate::local_http(&url).unwrap();
    for other in [
        "http://example.test/",
        "http://127.0.0.1:1/",
        "http://localhost/",
    ] {
        let other = Url::parse(other, None).unwrap();
        assert!(fetch(&other, 4096).is_none());
    }
    let server = std::thread::spawn(move || {
        for (path, extra, body) in [
            (
                "/index.html",
                "Set-Cookie: id=7; HttpOnly\r\n",
                r#"<!doctype html><base href="/different/"><script>
                var before=document.cookie;
                document.cookie='id=9';
                document.cookie='id=; Max-Age=0';
                document.cookie='fake=3; HttpOnly';
                document.cookie='public=ok; Path=/';
                document.cookie='hidden=1; Path=/different';
                </script><script src='/test.js?q=1'></script>"#,
            ),
            ("/test.js?q=1", "", "var result=42;"),
        ] {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(std::time::Duration::from_secs(3)))
                .unwrap();
            let lines: Vec<_> = BufReader::new(&stream)
                .lines()
                .map(Result::unwrap)
                .take_while(|s| !s.is_empty())
                .collect();
            assert_eq!(lines[0], format!("GET {path} HTTP/1.1"));
            assert_eq!(
                lines.iter().any(|s| s == "Cookie: id=7; public=ok"),
                extra.is_empty()
            );
            write!(
                stream,
                "HTTP/1.1 200 OK\r\n{extra}Content-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
    });
    let mut page = crate::load_local_with_scripts(url, super::PAGE_BYTES, super::VIRTUAL).unwrap();
    assert_eq!(eval(&mut page, "result"), "42");
    server.join().unwrap();
    assert_eq!(eval(&mut page, "before"), "");
    assert_eq!(eval(&mut page, "document.cookie"), "public=ok");
    assert_eq!(
        eval(
            &mut page,
            "document.cookie='public=; Max-Age=0'; document.cookie"
        ),
        ""
    );
    assert_eq!(
        eval(
            &mut page,
            "document.cookie='a=1'; document.implementation.createHTMLDocument().cookie"
        ),
        ""
    );
}

/// Die WPT-Datei setzt 2027 als Zukunft voraus. Für diese Messung läuft
/// der Cookie-Speicher am 1. Januar 2026 unabhängig von der Systemuhr.
#[test]
fn document_expiry() {
    document_cases("expires.html", 12);
}

#[test]
fn document_controls() {
    document_cases("attributes-ctl.sub.html", 33 * 13);
}

fn document_cases(file: &str, count: usize) {
    use std::sync::{Arc, Mutex};
    let url = Url::parse(
        &format!("https://web-platform.test/cookies/attributes/{file}"),
        None,
    )
    .unwrap();
    let top = Site::new(&url).unwrap();
    let jar = Mutex::new(Jar::default());
    let cookies: crate::page::CookieAccess = Arc::new(move |url, write| {
        let mut jar = jar.lock().unwrap();
        let now = 1767225600;
        if let Some(line) = write {
            jar.set_document(&top, url, line, now);
            return None;
        }
        Some(jar.header(&top, url, now, false))
    });
    let html = testdata::read("wpt", &format!("cookies/attributes/{file}"))
        .replace("{{host}}", "web-platform.test");
    let script = html
        .split_once("<script>")
        .unwrap()
        .1
        .split_once("</script>")
        .unwrap()
        .0;
    let mut page = crate::Page::load_inner(
        url,
        Box::new(|_, _| Some(b"<!doctype html><script>void 0</script>".to_vec())),
        super::PAGE_BYTES,
        Some(super::VIRTUAL),
        Some(cookies),
        None,
    )
    .unwrap();
    let harness = r#"
 var passed=0;
 function httpCookieTest(){}
 function getCtlCharacters(){
   const list=[];
   for(let code=0;code<=127;code++){
     if(code<32||code===127) list.push({code,chr:String.fromCharCode(code)});
   }
   return list;
 }
 function domCookieTest(input,expected,name){
   for(const pair of document.cookie.split('; ')){
     if(!pair) continue;
     const remove=pair.split('=')[0]+'=; Max-Age=0';
     document.cookie=remove;
     document.cookie=remove+'; Domain=web-platform.test';
   }
   for (const line of Array.isArray(input)?input:[input]) document.cookie=line;
   if(document.cookie!==expected)throw new Error(name);
   passed++;
 }
 "#;
    assert_eq!(
        eval(&mut page, &format!("{harness}\n{script}\npassed")),
        count.to_string()
    );
}
#[cfg(any(
    windows,
    all(
        any(target_os = "linux", target_os = "macos"),
        any(target_arch = "x86_64", target_arch = "aarch64")
    )
))]
#[test]
fn script_fetch() {
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
    };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = Url::parse(
        &format!("http://{}/page", listener.local_addr().unwrap()),
        None,
    )
    .unwrap();
    let html = r#"<!doctype html><base href="/api/"><script>
 var log=[];
 async function run(){
    document.cookie="a=1; Path=/";
    const p=fetch("start");
    log.push(p instanceof Promise);
    const r=await p;
    log.push(r instanceof Response,r.status,r.ok,r.redirected,r.url.endsWith('/api/data'),r.bodyUsed);
    log.push((await r.json()).n,r.bodyUsed,document.cookie);
    try { await r.text() } catch(e){ log.push(e.name) }
    const error=await fetch('/missing');
    log.push(error.status,error.ok,await error.text());
    for(const input of ['http://example.test/','http://127.0.0.1:1/','file:///tmp/file']){
      try { await fetch(input) } catch(e){ log.push(e.name) }
    }
    try { await fetch('/ignored',{method:'POST'}) } catch(e){ log.push(e.name) }
 }
 run().catch(e=>log.push(String(e)));
 log.push('sync');
 </script>"#;
    let server = std::thread::spawn(move || {
        for (path, status, extra, body) in [
            ("/page", "200 OK", "", html),
            ("/api/start", "302 Found", "Location: data\r\n", ""),
            (
                "/api/data",
                "200 OK",
                "Set-Cookie: b=2; Path=/\r\n",
                "{\"n\":42}",
            ),
            ("/missing", "404 Not Found", "", "\u{feff}fehlt"),
        ] {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(std::time::Duration::from_secs(3)))
                .unwrap();
            let lines: Vec<_> = BufReader::new(&stream)
                .lines()
                .map(Result::unwrap)
                .take_while(|s| !s.is_empty())
                .collect();
            assert_eq!(lines[0], format!("GET {path} HTTP/1.1"));
            if path == "/missing" {
                assert!(lines.iter().any(|s| s == "Cookie: a=1; b=2"))
            }
            write!(
                stream,
                "HTTP/1.1 {status}\r\n{extra}Content-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
    });
    let mut page = crate::load_local_with_scripts(url, super::PAGE_BYTES, super::VIRTUAL).unwrap();
    page.run_until_idle(f64::INFINITY);
    assert_eq!(
        eval(&mut page, "log.join()"),
        "true,sync,true,200,true,true,true,false,42,true,a=1; b=2,TypeError,404,false,fehlt,TypeError,TypeError,TypeError,TypeError"
    );
    server.join().unwrap();
}
