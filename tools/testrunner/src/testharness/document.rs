//! Tests mit testharness.js im Dokument (Schritt 17e, siehe
//! `docs/m2-wpt-testharness.md`, Abschnitt „Im Dokument“).
//!
//! Eine Seite aus mb-web lädt die Testdatei mit Skripten und der
//! virtuellen Uhr von [`ORIGIN`]. Abrufe dort kommen aus den Dateien der
//! WPT, mit den Umschreibungen des Servers der WPT; an Stelle von
//! `/resources/testharnessreport.js` kommt `report-document.js`, und für
//! Dateien `*.any.js` und `*.window.js` schreibt der Läufer die Seite
//! `*.any.html` oder `*.window.html` wie `AnyHtmlHandler` und
//! `WindowHandler` in `tools/serve/serve.py`.
//!
//! Danach führt der Läufer die Tasks der Seite aus, Zeitpunkt für
//! Zeitpunkt der virtuellen Uhr, und fragt nach jedem mit
//! [`Page::evaluate`], ob die Harness fertig ist. Wird sie das nicht bis
//! zur Zeitgrenze oder hat die Seite nichts mehr zu tun, ruft er wie in der
//! Shell `timeout()` aus testharness.js, hier aus einem Zeitgeber, damit
//! die Mikroaufgaben danach laufen.

use std::path::Path;
use std::sync::Arc;

use mb_url::Url;
use mb_web::{Clock, DOM_BYTES, PAGE_BYTES, PARSER_BYTES, Page, ReportKind, Scripting};

#[cfg(test)]
mod tests;

use super::collection::{render_report_by, render_summary};
use super::{
    End, FileResult, Files, HEAP_BYTES, HarnessStatus, Include, LONG_TIME_LIMIT, Meta, STEPS,
    Status, Subtest, TIME_LIMIT, parse_meta, resolve_script,
};

/// Woher die Seite kommt, wie bei `wpt serve`.
pub const ORIGIN: &str = "http://web-platform.test:8000";
/// Host und Port von [`ORIGIN`].
const HOST: &str = "web-platform.test:8000";

/// Das Melde-Skript für `/resources/testharnessreport.js`.
const REPORT: &str = include_str!("report-document.js");

/// Wie viele Zeitpunkte der virtuellen Uhr ein Lauf höchstens durchgeht,
/// damit eine Seite, die sich immer wieder Zeitgeber stellt, ein Ende
/// findet.
const MAX_ROUNDS: usize = 100_000;

/// Die Bereiche, deren Tests im Dokument laufen, relativ zur Wurzel der
/// WPT: ein Verzeichnis mit `/` am Ende samt allen Unterverzeichnissen,
/// sonst die Dateien eines Verzeichnisses, deren Namen so beginnen (die
/// Tests für spiegelnde Attribute, `html/dom/reflection-*.html`).
pub const DOCUMENT_AREAS: [&str; 20] = [
    "FileAPI/blob/",
    "FileAPI/file/",
    "custom-elements/",
    "dom/events/",
    "dom/nodes/",
    "domparsing/",
    "encoding/",
    "html/browsers/",
    "html/dom/reflection-",
    "html/semantics/embedded-content/the-iframe-element/",
    "html/semantics/forms/",
    "html/semantics/scripting-1/",
    "html/semantics/selectors/pseudo-classes/",
    "html/webappapis/dynamic-markup-insertion/",
    "html/webappapis/scripting/",
    "html/webappapis/timers/",
    "shadow-dom/",
    "url/",
    "webidl/ecmascript-binding/",
    "xhr/formdata/",
];

/// Der Bereich einer Datei: der Eintrag aus [`DOCUMENT_AREAS`], unter dem
/// sie liegt, ohne `/` oder `-` am Ende, sonst das oberste Verzeichnis.
pub fn document_area(path: &str) -> &str {
    DOCUMENT_AREAS
        .iter()
        .find(|area| path.starts_with(**area))
        .map_or_else(
            || path.split_once('/').map_or(path, |(area, _)| area),
            |area| area.trim_end_matches(['/', '-']),
        )
}

/// Der Kopf der Datei der erwarteten Ergebnisse im Dokument.
const HEADER: &str = "\
# Erwartete Ergebnisse der Tests mit testharness.js im Dokument (Seiten aus
# mb-web mit Skripten und virtueller Uhr; tools/testrunner,
# testharness/document.rs). Erst je Bereich Dateien, Harness OK,
# bestandene Untertests und alle Untertests, dann je Datei der Status der
# Harness, bestandene und alle Untertests; Tabulatoren trennen die Felder.
# Bei einer Abweichung schreibt `testrunner --testharness --dokument
# --pruefen` die neue Fassung nach
# target/testrunner/testharness-dokument-erwartet.txt.
";

/// Die erwarteten Ergebnisse der Tests im Dokument, im Format von
/// `testharness-dokument-erwartet.txt`.
pub fn render_documents(results: &[(String, FileResult)]) -> String {
    render_summary(HEADER, results, document_area)
}

/// Der Bericht je Bereich als Tabelle in Markdown.
pub fn render_document_report(results: &[(String, FileResult)]) -> String {
    render_report_by(results, document_area)
}

/// Die erwarteten Ergebnisse der Tests im Dokument im Repository.
pub const DOCUMENT_EXPECTATIONS: &str = include_str!("../../testharness-dokument-erwartet.txt");

/// Wie eine Datei im Dokument läuft.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// Eine Seite, die selbst testharness.js lädt: HTML oder XHTML
    /// (`*.xhtml`, `*.xht`), das der XML-Parser liest.
    Html,
    /// `*.any.js` in der Seite `*.any.html`.
    Any,
    /// `*.window.js` in der Seite `*.window.html`.
    Window,
}

/// Die Art einer Datei nach ihrem Namen.
fn kind(path: &str) -> Option<Kind> {
    if path.ends_with(".any.js") {
        Some(Kind::Any)
    } else if path.ends_with(".window.js") {
        Some(Kind::Window)
    } else if [".html", ".htm", ".xhtml", ".xht"]
        .iter()
        .any(|extension| path.ends_with(extension))
    {
        Some(Kind::Html)
    } else {
        None
    }
}

/// Die Seite, die für die Datei `path` geladen wird.
fn page_path(path: &str) -> Option<String> {
    match kind(path)? {
        Kind::Html => Some(path.to_owned()),
        Kind::Any => Some(format!("{}.html", path.strip_suffix(".js")?)),
        Kind::Window => Some(format!("{}.html", path.strip_suffix(".js")?)),
    }
}

/// Ob die Seite `source` testharness.js lädt.
fn loads_testharness(source: &str) -> bool {
    source.contains("/resources/testharness.js")
}

/// Ob eine Seite `<meta name="timeout" content="long">` hat. Die Suche ist
/// grob, aber testharness.js sucht dasselbe.
fn long_timeout_html(source: &str) -> bool {
    let lower = source.to_ascii_lowercase();
    lower.split("<meta").skip(1).any(|tag| {
        let tag = tag.split('>').next().unwrap_or("");
        tag.contains("timeout") && tag.contains("long")
    })
}

/// Schützt `&` und `<` für den Inhalt von `<title>` wie serve.py.
fn escape_text(value: &str) -> String {
    value.replace('&', "&amp;").replace('<', "&lt;")
}

/// Schützt `&` und `"` für einen Attributwert wie serve.py.
fn escape_attribute(value: &str) -> String {
    value.replace('&', "&amp;").replace('"', "&quot;")
}

/// Die Seite für `*.any.js` oder `*.window.js` an `path`, wie in
/// serve.py: `title=` und `timeout=long` im Kopf, `script=` nach
/// testharnessreport.js.
fn wrapper(path: &str, meta: &Meta, kind: Kind) -> String {
    let mut head = Vec::new();
    let mut scripts = Vec::new();
    for include in &meta.includes {
        match include {
            Include::Title(title) => head.push(format!("<title>{}</title>", escape_text(title))),
            Include::Script(src) => scripts.push(format!(
                "<script src=\"{}\"></script>",
                escape_attribute(src)
            )),
        }
    }
    if meta.long_timeout {
        head.push("<meta name=\"timeout\" content=\"long\">".to_owned());
    }
    let global = if kind == Kind::Any {
        "<script>\nself.GLOBAL = {\n  isWindow: function() { return true; },\n  \
         isWorker: function() { return false; },\n  \
         isShadowRealm: function() { return false; },\n};\n</script>\n"
    } else {
        ""
    };
    format!(
        "<!doctype html>\n<meta charset=utf-8>\n{}\n{global}\
         <script src=\"/resources/testharness.js\"></script>\n\
         <script src=\"/resources/testharnessreport.js\"></script>\n{}\n\
         <div id=log></div>\n<script src=\"/{}\"></script>\n",
        head.join("\n"),
        scripts.join("\n"),
        escape_attribute(path)
    )
}

/// Ob eine Datei `*.any.js` in einem Fenster läuft (`global=`).
fn for_window(meta: &Meta) -> bool {
    meta.globals.iter().any(|global| global == "window")
}

/// Dekodiert `%XX` in einem Pfad; `None`, wenn das kein UTF-8 ergibt.
fn percent_decode(path: &str) -> Option<String> {
    let bytes = path.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while let Some(&byte) = bytes.get(index) {
        let hex = bytes
            .get(index + 1..index + 3)
            .and_then(|digits| std::str::from_utf8(digits).ok())
            .and_then(|digits| u8::from_str_radix(digits, 16).ok());
        match (byte, hex) {
            (b'%', Some(value)) => {
                decoded.push(value);
                index += 3;
            }
            _ => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(decoded).ok()
}

/// Was die Seite unter `url` bekommt: `None` für alles außerhalb von
/// [`ORIGIN`] und für fehlende Dateien.
fn serve(files: &dyn Files, url: &Url) -> Option<Vec<u8>> {
    if url.scheme() != "http" || url.host_string() != HOST {
        return None;
    }
    // Wie eine Zeile `script=` mit `/` am Anfang, mit den Umschreibungen
    // des Servers: Punkte fallen weg, und nichts führt über die Wurzel
    // hinaus.
    let path = resolve_script("", &percent_decode(&url.pathname())?)?;
    if path == "resources/testharnessreport.js" {
        return Some(REPORT.as_bytes().to_vec());
    }
    // Für Dateien `*.py` führt der Server der WPT Python aus; das gibt es
    // hier nicht, also scheitert der Abruf, statt den Quelltext zu liefern.
    if path.ends_with(".py") {
        return None;
    }
    for (page, script, kind) in [
        (".any.html", ".any.js", Kind::Any),
        (".window.html", ".window.js", Kind::Window),
    ] {
        if let Some(stem) = path.strip_suffix(page) {
            let script = format!("{stem}{script}");
            let source = files.read(&script)?;
            let meta = parse_meta(&source);
            if kind == Kind::Any && !for_window(&meta) {
                return None;
            }
            return Some(wrapper(&script, &meta, kind).into_bytes());
        }
    }
    files.read_bytes(&path)
}

/// Was `mbWptResult()` meldet.
#[derive(Debug, PartialEq, Eq)]
struct Reported {
    /// Status und Meldung der Harness, wenn sie fertig ist.
    harness: Option<(HarnessStatus, Option<String>)>,
    subtests: Vec<Subtest>,
}

/// Ein Feld aus `report-document.js`: `\-` ist *null*.
fn unescape(field: &str) -> Option<String> {
    if field == "\\-" {
        return None;
    }
    let mut text = String::with_capacity(field.len());
    let mut characters = field.chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            text.push(character);
            continue;
        }
        match characters.next() {
            Some('t') => text.push('\t'),
            Some('n') => text.push('\n'),
            Some('r') => text.push('\r'),
            Some(other) => text.push(other),
            None => text.push('\\'),
        }
    }
    Some(text)
}

/// Liest den Text aus `mbWptResult()`; `None`, wenn er nicht so aussieht.
fn parse_reported(text: &str) -> Option<Reported> {
    let mut lines = text.split('\n');
    let complete = match lines.next()? {
        "mbwpt\tcomplete" => true,
        "mbwpt\tpartial" => false,
        _ => return None,
    };
    let mut reported = Reported {
        harness: None,
        subtests: Vec::new(),
    };
    for line in lines {
        let fields: Vec<&str> = line.split('\t').collect();
        match fields.as_slice() {
            ["H", status, message] => {
                let status = HarnessStatus::from_number(status.parse().ok()?)?;
                reported.harness = Some((status, unescape(message)));
            }
            ["T", status, name, message] => reported.subtests.push(Subtest {
                name: unescape(name).unwrap_or_default(),
                status: Status::from_number(status.parse().ok()?)?,
                message: unescape(message),
            }),
            _ => return None,
        }
    }
    (complete == reported.harness.is_some()).then_some(reported)
}

/// Ein Lauf im Dokument.
struct DocumentRun {
    page: Page,
    rounds: usize,
}

impl DocumentRun {
    /// Was die Harness bisher meldet.
    fn reported(&mut self) -> Option<Reported> {
        let text = self
            .page
            .evaluate("typeof mbWptResult === 'function' ? mbWptResult() : ''")?;
        parse_reported(&text)
    }

    fn completed(&mut self) -> bool {
        self.reported()
            .is_some_and(|reported| reported.harness.is_some())
    }

    /// Ob die Seite keine Skripte mehr ausführt, weil ihr Heap voll ist.
    fn out_of_memory(&self) -> bool {
        self.page
            .script_reports()
            .0
            .iter()
            .any(|report| report.kind == ReportKind::OutOfMemory)
    }

    /// Die Tasks der Seite, Zeitpunkt für Zeitpunkt, bis die Harness fertig
    /// ist, nichts mehr wartet oder der nächste Zeitpunkt hinter `limit`
    /// Millisekunden läge.
    fn event_loop(&mut self, limit: f64) -> End {
        let mut now = self.page.clock_time();
        loop {
            let next = self.page.run_until_idle(now);
            if self.completed() {
                return End::Completed;
            }
            if self.out_of_memory() {
                return End::OutOfMemory;
            }
            self.rounds += 1;
            if self.rounds > MAX_ROUNDS {
                return End::Exhausted;
            }
            match next {
                None => return End::Idle,
                Some(next) if next > limit => return End::TimeLimit(limit as u64),
                Some(next) => now = next,
            }
        }
    }

    /// Ruft `timeout()` aus testharness.js aus einem neuen Zeitgeber, wie
    /// der Läufer in der Shell, und gibt der Seite noch einmal die
    /// Zeitgrenze. Wird sie auch so nicht fertig, bleibt es bei
    /// `end`.
    fn time_out(&mut self, end: End, limit: f64) -> End {
        let queued = self.page.evaluate(
            "typeof timeout === 'function' && typeof setTimeout === 'function'\
             && (setTimeout(function () { timeout(); }, 0), true)",
        );
        if queued.as_deref() != Some("true") {
            return end;
        }
        self.rounds = 0;
        let limit = self.page.clock_time() + limit;
        match self.event_loop(limit) {
            End::Idle | End::TimeLimit(_) | End::Exhausted => end,
            other => other,
        }
    }

    /// Das Ergebnis nach dem Ende `end`; `timed_out` sagt, warum der Läufer
    /// `timeout()` rief.
    fn finish(mut self, end: End, timed_out: Option<String>) -> FileResult {
        let reported = self.reported();
        if let Some(Reported {
            harness: Some((status, message)),
            subtests,
        }) = reported
        {
            return FileResult {
                harness: status,
                message: message.or(timed_out),
                subtests,
            };
        }
        let finished = reported
            .map(|reported| reported.subtests)
            .unwrap_or_default();
        // Warf etwas, bevor die Harness stand, oder fehlte ein Skript, ist
        // das der Grund, wie in der Shell.
        let (reports, _) = self.page.script_reports();
        let uncaught = reports.into_iter().find(|report| {
            matches!(
                report.kind,
                ReportKind::Exception | ReportKind::UnhandledRejection | ReportKind::LoadFailed
            )
        });
        let reason = match (end, uncaught) {
            (End::Idle, Some(report)) => {
                return FileResult::failed(HarnessStatus::Error, report.message, finished);
            }
            (end @ (End::Idle | End::TimeLimit(_) | End::Exhausted), _) => {
                return FileResult::failed(HarnessStatus::Timeout, end.reason(), finished);
            }
            (End::Completed, _) => "Ende ohne Ergebnis".to_owned(),
            (end, _) => end.reason(),
        };
        FileResult::failed(HarnessStatus::Error, reason, finished)
    }
}

/// Führt die Datei `path` im Dokument aus.
pub fn run_document(files: &Arc<dyn Files + Send + Sync>, path: &str) -> FileResult {
    run_document_limited(files, path, STEPS)
}

/// Wie [`run_document`] mit `steps` Arbeitsschritten je Task, für
/// `timeout=long` dem Sechsfachen.
pub fn run_document_limited(
    files: &Arc<dyn Files + Send + Sync>,
    path: &str,
    steps: u64,
) -> FileResult {
    let (Some(kind), Some(page)) = (kind(path), page_path(path)) else {
        return FileResult::failed(HarnessStatus::Error, "keine Testdatei", Vec::new());
    };
    let Some(bytes) = files.read_bytes(path) else {
        return FileResult::failed(HarnessStatus::Error, "Datei fehlt", Vec::new());
    };
    // Wie bei der Auswahl auch, wenn die Datei kein UTF-8 ist; die Seite
    // dekodiert der Lader.
    let source = String::from_utf8_lossy(&bytes);
    let long = match kind {
        Kind::Html => long_timeout_html(&source),
        Kind::Any | Kind::Window => parse_meta(&source).long_timeout,
    };
    let (steps, limit) = if long {
        (steps.saturating_mul(6), LONG_TIME_LIMIT)
    } else {
        (steps, TIME_LIMIT)
    };
    let Ok(url) = Url::parse(&format!("{ORIGIN}/{page}"), None) else {
        return FileResult::failed(HarnessStatus::Error, "URL", Vec::new());
    };
    let served = Arc::clone(files);
    let fetch = Box::new(move |url: &Url, limit: u64| {
        serve(served.as_ref(), url).filter(|bytes| bytes.len() as u64 <= limit)
    });
    let scripting = Scripting {
        clock: Clock::Virtual,
        task_steps: steps,
        page_steps: mb_web::PAGE_STEPS,
        heap_bytes: HEAP_BYTES,
        dom_bytes: DOM_BYTES,
        parser_bytes: PARSER_BYTES,
    };
    let Some(page) = Page::load_with_scripts(url, fetch, PAGE_BYTES, scripting) else {
        return FileResult::failed(HarnessStatus::Error, "Seite fehlt", Vec::new());
    };
    let mut run = DocumentRun { page, rounds: 0 };
    let limit = limit as f64;
    let end = run.event_loop(limit);
    let (end, timed_out) = match end {
        End::Idle | End::TimeLimit(_) | End::Exhausted => {
            let reason = end.reason();
            (run.time_out(end, limit), Some(reason))
        }
        end => (end, None),
    };
    run.finish(end, timed_out)
}

/// Ob die Datei `path` mit dem Quelltext `source` ein Test im Dokument
/// ist: eine Seite, die testharness.js lädt, `*.any.js` mit `window` in
/// `global=` oder `*.window.js`. Wie das Manifest der WPT zählen Dateien in
/// Verzeichnissen namens `resources`, `support` und `tools` nicht, ebenso
/// wenig Tests von Hand (`-manual`). Nicht dabei sind vorerst Dateien, die
/// der Server der WPT umschreibt (`.sub.`), und XML-Dokumente.
pub fn is_document_test(path: &str, source: &str) -> bool {
    let mut segments: Vec<&str> = path.split('/').collect();
    let name = segments.pop().unwrap_or("");
    if segments
        .iter()
        .any(|segment| matches!(*segment, "resources" | "support" | "tools"))
        || name.contains("-manual.")
        || name.contains(".sub.")
    {
        return false;
    }
    match kind(path) {
        Some(Kind::Html) => loads_testharness(source),
        Some(Kind::Any) => for_window(&parse_meta(source)),
        Some(Kind::Window) => true,
        None => false,
    }
}

/// Die Tests im Dokument aus [`DOCUMENT_AREAS`] unter `root`, sortiert.
pub fn select_documents(root: &Path) -> Vec<String> {
    let mut selected = Vec::new();
    for area in DOCUMENT_AREAS {
        // Ein Bereich ohne `/` am Ende ist der Anfang von Dateinamen in
        // einem Verzeichnis, ohne dessen Unterverzeichnisse.
        let (start, prefix) = match area.strip_suffix('/') {
            Some(directory) => (directory, None),
            None => area
                .rsplit_once('/')
                .map_or((area, None), |(directory, prefix)| {
                    (directory, Some(prefix))
                }),
        };
        let mut pending = vec![start.to_owned()];
        while let Some(directory) = pending.pop() {
            let Ok(entries) = std::fs::read_dir(root.join(&directory)) else {
                continue;
            };
            for entry in entries.filter_map(Result::ok) {
                let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                    continue;
                };
                if prefix.is_some_and(|prefix| !name.starts_with(prefix)) {
                    continue;
                }
                let path = format!("{directory}/{name}");
                match entry.file_type() {
                    Ok(file_type) if file_type.is_dir() => {
                        if prefix.is_none() {
                            pending.push(path);
                        }
                    }
                    Ok(file_type) if file_type.is_file() && kind(&path).is_some() => {
                        let source = std::fs::read(root.join(&path)).unwrap_or_default();
                        if is_document_test(&path, &String::from_utf8_lossy(&source)) {
                            selected.push(path);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    selected.sort();
    selected
}
