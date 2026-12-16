//! Tests für den Läufer im Dokument. Die kleinen Seiten liegen hier im
//! Speicher; testharness.js kommt aus den Testdaten (`cargo run -p
//! testdata`).

use std::sync::Arc;

use super::Kind;
use super::{
    DOCUMENT_EXPECTATIONS, document_area, is_document_test, parse_reported, percent_decode,
    run_document, select_documents, serve, unescape, wrapper,
};
use crate::testharness::{Directory, FileResult, Files, HarnessStatus, parse_meta};

/// Seiten im Speicher vor den Testdaten der WPT.
struct Pages {
    files: Vec<(&'static str, &'static str)>,
    wpt: Directory,
}

impl Files for Pages {
    fn read(&self, path: &str) -> Option<String> {
        match self.files.iter().find(|(found, _)| *found == path) {
            Some((_, source)) => Some((*source).to_owned()),
            None => self.wpt.read(path),
        }
    }
}

fn pages(files: &[(&'static str, &'static str)]) -> Arc<dyn Files + Send + Sync> {
    Arc::new(Pages {
        files: files.to_vec(),
        wpt: Directory {
            root: testdata::root().join("wpt"),
        },
    })
}

/// Eine Seite als Bytes vor den Testdaten der WPT, auch eine, die kein
/// UTF-8 ist.
struct Bytes {
    path: &'static str,
    bytes: Vec<u8>,
    wpt: Directory,
}

impl Files for Bytes {
    fn read(&self, path: &str) -> Option<String> {
        if path == self.path {
            return String::from_utf8(self.bytes.clone()).ok();
        }
        self.wpt.read(path)
    }

    fn read_bytes(&self, path: &str) -> Option<Vec<u8>> {
        if path == self.path {
            return Some(self.bytes.clone());
        }
        self.wpt.read_bytes(path)
    }
}

/// Der Kopf jeder Seite: testharness.js und das Melde-Skript.
const HEAD: &str = "<!doctype html><title>Seite</title>\
                    <script src=/resources/testharness.js></script>\
                    <script src=/resources/testharnessreport.js></script>";

/// Führt `body` nach [`HEAD`] als `t/test.html` aus.
fn run(body: &'static str) -> FileResult {
    let page: &'static str = Box::leak(format!("{HEAD}{body}").into_boxed_str());
    run_document(&pages(&[("t/test.html", page)]), "t/test.html")
}

/// Die Untertests als `name:STATUS`.
fn statuses(result: &FileResult) -> Vec<String> {
    result
        .subtests
        .iter()
        .map(|subtest| format!("{}:{}", subtest.name, subtest.status.name()))
        .collect()
}

#[track_caller]
fn check(body: &'static str, harness: HarnessStatus, expected: &[&str]) -> FileResult {
    let result = run(body);
    assert_eq!(
        (result.harness, statuses(&result)),
        (
            harness,
            expected.iter().map(|item| (*item).to_owned()).collect()
        ),
        "{body}\n{result:?}"
    );
    result
}

#[test]
fn pages_that_are_not_utf_8_run() {
    // Die Datei ist kein UTF-8; der Lader dekodiert sie mit dem Zeichensatz
    // aus `meta`, und `timeout=long` gilt trotzdem.
    let mut bytes = b"<!doctype html><meta charset=windows-1252>\
                      <meta name=timeout content=long>"
        .to_vec();
    bytes.extend_from_slice(HEAD.trim_start_matches("<!doctype html>").as_bytes());
    bytes.extend_from_slice(
        b"<p id=p>\xe9</p><script>test(() => assert_equals(\
          document.getElementById('p').textContent, '\\u00e9'), 'windows-1252');\
          async_test((t) => { t.step_timeout(() => t.done(), 30000); }, 'lang');</script>",
    );
    let files: Arc<dyn Files + Send + Sync> = Arc::new(Bytes {
        path: "t/test.html",
        bytes,
        wpt: Directory {
            root: testdata::root().join("wpt"),
        },
    });
    let result = run_document(&files, "t/test.html");
    assert_eq!(
        (result.harness, statuses(&result)),
        (
            HarnessStatus::Ok,
            vec!["windows-1252:PASS".to_owned(), "lang:PASS".to_owned()]
        ),
        "{result:?}"
    );
}

#[test]
fn documents_report_their_subtests() {
    // Die Harness wählt die Umgebung des Fensters, wartet auf `load` und
    // meldet jeden Untertest mit Status und Meldung.
    let result = check(
        "<p id=p>Text</p><script>\
         test(() => assert_equals(document.getElementById('p').textContent, 'Text'), 'DOM');\
         test(() => assert_true(false, 'nein'), 'Fehler');\
         test(() => assert_equals(window.parent, window), 'Fenster');\
         async_test(t => addEventListener('load', t.step_func_done()), 'load');\
         </script>",
        HarnessStatus::Ok,
        &["DOM:PASS", "Fehler:FAIL", "Fenster:PASS", "load:PASS"],
    );
    assert_eq!(
        result
            .subtests
            .get(1)
            .and_then(|subtest| subtest.message.as_deref()),
        Some("assert_true: nein expected true got false")
    );
    assert_eq!(result.message, None);
}

#[test]
fn documents_run_on_the_virtual_clock() {
    // Zeitgeber springen; Date.now folgt der Uhr.
    check(
        "<script>var start = Date.now();\
         async_test(t => { t.step_timeout(t.step_func_done(() => \
           assert_equals(Date.now() - start, 5000)), 5000); }, 'Uhr');\
         promise_test(() => new Promise(resolve => setTimeout(resolve, 9000)), 'Promise');\
         </script>",
        HarnessStatus::Ok,
        &["Uhr:PASS", "Promise:PASS"],
    );
}

#[test]
fn documents_that_never_finish_time_out() {
    // Nach 10 s der virtuellen Uhr ruft der Läufer `timeout()`.
    let result = check(
        "<script>async_test(t => { function again() { setTimeout(again, 1000); } again(); }, 'a');\
         test(() => {}, 'b');</script>",
        HarnessStatus::Timeout,
        &["a:TIMEOUT", "b:PASS"],
    );
    assert_eq!(
        result.message.as_deref(),
        Some("Zeitgrenze von 10 s erreicht")
    );
    // Wartet nichts mehr, endet der Lauf gleich.
    let result = check(
        "<script>async_test(t => {}, 'a');</script>",
        HarnessStatus::Timeout,
        &["a:TIMEOUT"],
    );
    assert_eq!(
        result.message.as_deref(),
        Some("Die Harness wurde nicht fertig, und nichts wartet mehr")
    );
    // Mit `<meta name=timeout content=long>` gilt 60 s.
    let result = check(
        "<meta name=timeout content=long><script>var start = Date.now();\
         async_test(t => { function again() { setTimeout(again, 1000); } again(); }, 'a');\
         </script>",
        HarnessStatus::Timeout,
        &["a:TIMEOUT"],
    );
    assert_eq!(
        result.message.as_deref(),
        Some("Zeitgrenze von 60 s erreicht")
    );
}

#[test]
fn uncaught_errors_and_missing_harnesses_are_errors() {
    // Eine Ausnahme außerhalb eines Tests setzt die Harness auf ERROR.
    check(
        "<script>test(() => {}, 'a'); throw new TypeError('kaputt');</script>",
        HarnessStatus::Error,
        &["a:PASS"],
    );
    // Ohne testharness.js meldet der Läufer die erste Ausnahme.
    let files = pages(&[(
        "t/ohne.html",
        "<script src=/resources/fehlt.js></script><script>throw 1</script>",
    )]);
    let result = run_document(&files, "t/ohne.html");
    assert_eq!(result.harness, HarnessStatus::Error);
    assert!(result.subtests.is_empty());
    let result = run_document(&files, "t/gibt-es-nicht.html");
    assert_eq!(
        (result.harness, result.message.as_deref()),
        (HarnessStatus::Error, Some("Datei fehlt"))
    );
}

#[test]
fn any_and_window_files_get_their_pages() {
    let files = pages(&[
        (
            "t/a.any.js",
            "// META: title=Titel & <mehr>\n\
             // META: script=hilfe.js\n\
             test(() => { assert_true(GLOBAL.isWindow()); assert_equals(hilfe, 1); }, 'GLOBAL');\n\
             test(() => assert_equals(document.title, 'Titel & <mehr>'), 'Titel');",
        ),
        ("t/hilfe.js", "var hilfe = 1;"),
        (
            "t/b.window.js",
            "test(() => assert_equals(typeof GLOBAL, 'undefined'), 'ohne GLOBAL');",
        ),
        ("t/c.any.js", "// META: global=worker\ntest(() => {});"),
    ]);
    let result = run_document(&files, "t/a.any.js");
    assert_eq!(
        (result.harness, statuses(&result)),
        (
            HarnessStatus::Ok,
            vec!["GLOBAL:PASS".to_owned(), "Titel:PASS".to_owned()]
        ),
        "{result:?}"
    );
    let result = run_document(&files, "t/b.window.js");
    assert_eq!(
        (result.harness, statuses(&result)),
        (HarnessStatus::Ok, vec!["ohne GLOBAL:PASS".to_owned()])
    );
    // Ohne `window` in `global=` gibt es keine Seite.
    let result = run_document(&files, "t/c.any.js");
    assert_eq!(result.harness, HarnessStatus::Error);
}

#[test]
fn wrappers_follow_the_server_of_the_wpt() {
    let meta =
        parse_meta("// META: title=a&b<c\n// META: script=/x.js?a&\"b\n// META: timeout=long\n");
    assert_eq!(
        wrapper("d/e.any.js", &meta, Kind::Any),
        "<!doctype html>\n<meta charset=utf-8>\n<title>a&amp;b&lt;c</title>\n\
         <meta name=\"timeout\" content=\"long\">\n<script>\nself.GLOBAL = {\n  \
         isWindow: function() { return true; },\n  isWorker: function() { return false; },\n  \
         isShadowRealm: function() { return false; },\n};\n</script>\n\
         <script src=\"/resources/testharness.js\"></script>\n\
         <script src=\"/resources/testharnessreport.js\"></script>\n\
         <script src=\"/x.js?a&amp;&quot;b\"></script>\n<div id=log></div>\n\
         <script src=\"/d/e.any.js\"></script>\n"
    );
    let plain = parse_meta("");
    assert_eq!(
        wrapper("w.window.js", &plain, Kind::Window),
        "<!doctype html>\n<meta charset=utf-8>\n\n\
         <script src=\"/resources/testharness.js\"></script>\n\
         <script src=\"/resources/testharnessreport.js\"></script>\n\n\
         <div id=log></div>\n<script src=\"/w.window.js\"></script>\n"
    );
}

#[test]
fn the_page_reads_only_files_of_the_wpt() {
    let files = pages(&[("t/a b.js", "var x;"), ("t/s.py", "print()")]);
    let get = |url: &str| {
        let url = mb_url::Url::parse(url, None).expect("URL");
        serve(files.as_ref(), &url).map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
    };
    assert_eq!(
        get("http://web-platform.test:8000/t/a%20b.js?x#y").as_deref(),
        Some("var x;")
    );
    assert_eq!(
        get("http://web-platform.test:8000/t/../t/./a%20b.js").as_deref(),
        Some("var x;")
    );
    assert!(
        get("http://web-platform.test:8000/resources/testharnessreport.js")
            .is_some_and(|text| text.contains("mbWptResult"))
    );
    // Python führt nur der Server der WPT aus; andere Ursprünge und Wege
    // über die Wurzel hinaus gibt es nicht.
    assert_eq!(get("http://web-platform.test:8000/t/s.py"), None);
    assert_eq!(get("http://example.test:8000/t/a%20b.js"), None);
    assert_eq!(get("https://web-platform.test:8000/t/a%20b.js"), None);
    assert_eq!(get("http://web-platform.test:8000/%2e%2e/x"), None);
    assert_eq!(percent_decode("a%2Fb%zz%"), Some("a/b%zz%".to_owned()));
    assert_eq!(percent_decode("%ff"), None);
}

#[test]
fn reports_are_parsed_with_escapes() {
    assert_eq!(
        unescape("a\\tb\\\\c\\nd\\re"),
        Some("a\tb\\c\nd\re".to_owned())
    );
    assert_eq!(unescape("\\-"), None);
    let reported =
        parse_reported("mbwpt\tcomplete\nH\t1\tkaputt\nT\t0\tx\\ty\t\\-").expect("Bericht");
    assert_eq!(
        reported.harness,
        Some((HarnessStatus::Error, Some("kaputt".to_owned())))
    );
    assert_eq!(reported.subtests.len(), 1);
    assert_eq!(
        reported
            .subtests
            .first()
            .map(|subtest| subtest.name.as_str()),
        Some("x\ty")
    );
    // Unvollständige oder fremde Texte zählen nicht als fertig.
    assert!(
        parse_reported("mbwpt\tpartial\nT\t1\ta\t\\-")
            .is_some_and(|reported| reported.harness.is_none())
    );
    assert_eq!(parse_reported("mbwpt\tcomplete\nT\t0\ta\t\\-"), None);
    assert_eq!(parse_reported("mbwpt\tcomplete\nH\t9\t\\-"), None);
    assert_eq!(parse_reported(""), None);
}

#[test]
fn document_tests_are_chosen_like_the_manifest() {
    let harness = "<script src=/resources/testharness.js></script>";
    assert!(is_document_test("dom/nodes/a.html", harness));
    assert!(is_document_test("dom/nodes/a.htm", harness));
    assert!(!is_document_test("dom/nodes/ref.html", "<p>Referenz</p>"));
    assert!(!is_document_test("dom/nodes/resources/a.html", harness));
    assert!(!is_document_test("dom/support/a.html", harness));
    assert!(!is_document_test("dom/nodes/a-manual.html", harness));
    assert!(!is_document_test("dom/nodes/a.sub.html", harness));
    // Seit 21d laufen Seiten aus XHTML mit, aus SVG noch nicht.
    assert!(is_document_test("dom/nodes/a.xhtml", harness));
    assert!(is_document_test("dom/nodes/a.xht", harness));
    assert!(!is_document_test("dom/nodes/a.svg", harness));
    assert!(is_document_test("dom/a.any.js", "test(() => {});"));
    assert!(is_document_test(
        "dom/a.any.js",
        "// META: global=window,worker\n"
    ));
    assert!(!is_document_test(
        "dom/a.any.js",
        "// META: global=worker\n"
    ));
    assert!(is_document_test(
        "dom/a.window.js",
        "// META: global=worker\n"
    ));
    assert_eq!(document_area("dom/nodes/x/y.html"), "dom/nodes");
    assert_eq!(
        document_area("html/webappapis/timers/a.html"),
        "html/webappapis/timers"
    );
    assert_eq!(
        document_area("html/dom/reflection-forms.html"),
        "html/dom/reflection"
    );
    assert_eq!(document_area("html/dom/documents/a.html"), "html");
    assert_eq!(document_area("css/a.html"), "css");
}

/// Die Erwartungsdatei nennt genau die ausgewählten Dateien. Die Läufe
/// selbst prüft `testrunner --testharness --dokument --pruefen` in CI mit
/// dem Release-Build; im Debug-Build dauerten sie zu lange.
#[test]
fn document_expectations_list_the_selected_files() {
    let root = testdata::root().join("wpt");
    let selected = select_documents(&root);
    assert!(
        selected.len() >= 1000,
        "nur {} Dateien gefunden; fehlen die Testdaten (cargo run -p testdata)?",
        selected.len()
    );
    let listed: Vec<&str> = DOCUMENT_EXPECTATIONS
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| line.split('\t').next())
        .collect();
    assert_eq!(listed, selected);
}
