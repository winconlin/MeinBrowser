//! Der nächtliche Lauf über die ganze Sammlung (Schritt 14b, siehe
//! `docs/m2-wpt-testharness.md`): alle Dateien `*.any.js` der WPT als
//! eigene Variante in der Shell, mit den Ergebnissen je Bereich.
//!
//! Die Testdaten für die Läufe in jedem Pull Request enthalten nur einen
//! kleinen Teil der WPT. Der nächtliche Lauf holt darum alle Dateien
//! `*.any.js` nach und dann die Skripte aus ihren Zeilen `script=`, die
//! [`dependencies`] aus den `META`-Zeilen liest und [`sparse_patterns`]
//! als Muster für `git sparse-checkout add --stdin` schreibt.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::{FileResult, Files, HarnessStatus, Include, Status, parse_meta, resolve_script};

/// Alle Dateien `*.any.js` unter `root`, sortiert. Verzeichnisse, deren
/// Name mit `.` beginnt, etwa `.git`, zählen nicht.
pub fn select_collection(root: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut pending = vec![String::new()];
    while let Some(directory) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(root.join(&directory)) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if name.starts_with('.') {
                continue;
            }
            let path = if directory.is_empty() {
                name.clone()
            } else {
                format!("{directory}/{name}")
            };
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => pending.push(path),
                Ok(kind) if kind.is_file() && name.ends_with(".any.js") => found.push(path),
                _ => {}
            }
        }
    }
    found.sort();
    found
}

/// Die Skripte aus den Zeilen `script=` von `paths`, aufgelöst und
/// umgeschrieben wie im Lauf, sortiert und ohne Doppel. Mehr lädt der
/// Läufer nicht.
pub fn dependencies(files: &dyn Files, paths: &[String]) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for path in paths {
        let Some(source) = files.read(path) else {
            continue;
        };
        for include in parse_meta(&source).includes {
            if let Include::Script(reference) = include
                && let Some(resolved) = resolve_script(path, &reference)
            {
                found.insert(resolved);
            }
        }
    }
    found
}

/// Muster für `git sparse-checkout add --stdin` ohne Kegelmodus, je Pfad
/// eine Zeile mit `/` am Anfang. Zeichen, die in diesen Mustern etwas
/// bedeuten (`*`, `?`, `[`, `\`, `!` und `#` am Anfang), stehen mit `\`
/// davor.
pub fn sparse_patterns(paths: &BTreeSet<String>) -> String {
    let mut text = String::new();
    for path in paths {
        text.push('/');
        for character in path.chars() {
            if matches!(character, '*' | '?' | '[' | '\\' | '!' | '#') {
                text.push('\\');
            }
            text.push(character);
        }
        text.push('\n');
    }
    text
}

/// Der Bereich einer Datei: das oberste Verzeichnis, etwa `encoding`.
pub fn area(path: &str) -> &str {
    path.split_once('/').map_or(path, |(area, _)| area)
}

/// Die Ergebnisse eines Bereichs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AreaSummary {
    pub files: usize,
    pub harness_ok: usize,
    pub passed: usize,
    pub subtests: usize,
}

/// Die Ergebnisse je Bereich, nach Bereich sortiert, und alle zusammen.
pub fn summarize(results: &[(String, FileResult)]) -> (BTreeMap<String, AreaSummary>, AreaSummary) {
    summarize_by(results, area)
}

/// Wie [`summarize`] mit den Bereichen, die `area` den Pfaden zuordnet.
fn summarize_by(
    results: &[(String, FileResult)],
    area: fn(&str) -> &str,
) -> (BTreeMap<String, AreaSummary>, AreaSummary) {
    let mut areas: BTreeMap<String, AreaSummary> = BTreeMap::new();
    let mut total = AreaSummary::default();
    for (path, result) in results {
        let passed = passed(result);
        for summary in [areas.entry(area(path).to_owned()).or_default(), &mut total] {
            summary.files += 1;
            summary.harness_ok += usize::from(result.harness == HarnessStatus::Ok);
            summary.passed += passed;
            summary.subtests += result.subtests.len();
        }
    }
    (areas, total)
}

fn passed(result: &FileResult) -> usize {
    result
        .subtests
        .iter()
        .filter(|subtest| subtest.status == Status::Pass)
        .count()
}

/// Der Kopf der Datei der erwarteten Ergebnisse der ganzen Sammlung.
const HEADER: &str = "\
# Erwartete Ergebnisse des nächtlichen Laufs über alle Dateien *.any.js
# der WPT in der Shell (tools/testrunner, testharness/collection.rs).
# Erst je Bereich Dateien, Harness OK, bestandene Untertests und alle
# Untertests, dann je Datei der Status der Harness, bestandene und alle
# Untertests; Tabulatoren trennen die Felder. Bei einer Abweichung
# schreibt `testrunner --testharness --alle --pruefen` die neue Fassung
# nach target/testrunner/testharness-alle-erwartet.txt.
";

/// Die erwarteten Ergebnisse der ganzen Sammlung, im Format von
/// `testharness-alle-erwartet.txt`.
pub fn render_collection(results: &[(String, FileResult)]) -> String {
    render_summary(HEADER, results, area)
}

/// Die erwarteten Ergebnisse im Format von `testharness-alle-erwartet.txt`
/// mit dem Kopf `header` und den Bereichen, die `area` den Pfaden zuordnet.
pub(super) fn render_summary(
    header: &str,
    results: &[(String, FileResult)],
    area: fn(&str) -> &str,
) -> String {
    let (areas, total) = summarize_by(results, area);
    let mut text = header.to_owned();
    text.push_str(&format!(
        "# {} Dateien, Harness OK in {}; bestanden {} von {} Untertests\n",
        total.files, total.harness_ok, total.passed, total.subtests
    ));
    for (area, summary) in &areas {
        text.push_str(&format!(
            "# {area}\t{}\t{}\t{}\t{}\n",
            summary.files, summary.harness_ok, summary.passed, summary.subtests
        ));
    }
    for (path, result) in results {
        text.push_str(&format!(
            "{path}\t{}\t{}\t{}\n",
            result.harness.name(),
            passed(result),
            result.subtests.len()
        ));
    }
    text
}

/// Der Bericht je Bereich als Tabelle in Markdown, etwa für die
/// Zusammenfassung eines Laufs in GitHub Actions.
pub fn render_report(results: &[(String, FileResult)]) -> String {
    render_report_by(results, area)
}

/// Wie [`render_report`] mit den Bereichen, die `area` den Pfaden zuordnet.
pub(super) fn render_report_by(results: &[(String, FileResult)], area: fn(&str) -> &str) -> String {
    let (areas, total) = summarize_by(results, area);
    let mut text = String::from(
        "| Bereich | Dateien | Harness OK | Untertests bestanden | Anteil |\n|---|---:|---:|---:|---:|\n",
    );
    let row = |name: &str, summary: &AreaSummary| {
        format!(
            "| {name} | {} | {} | {} von {} | {} |\n",
            summary.files,
            summary.harness_ok,
            summary.passed,
            summary.subtests,
            percent(summary.passed, summary.subtests)
        )
    };
    for (area, summary) in &areas {
        text.push_str(&row(&format!("`{area}`"), summary));
    }
    text.push_str(&row("**alle**", &total));
    text
}

/// Der Anteil in Prozent mit einer Stelle nach dem Komma, `–` ohne
/// Untertests. Ganzzahlig gerechnet, damit es überall gleich aussieht.
fn percent(part: usize, whole: usize) -> String {
    if whole == 0 {
        return "–".to_owned();
    }
    let tenths = part.saturating_mul(1000).checked_div(whole).unwrap_or(0);
    format!("{},{} %", tenths / 10, tenths % 10)
}

/// Eine Zeile einer Datei der erwarteten Ergebnisse der ganzen Sammlung.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Line {
    harness: String,
    passed: usize,
    subtests: usize,
}

fn lines(text: &str) -> BTreeMap<&str, Line> {
    let mut found = BTreeMap::new();
    for line in text.lines().filter(|line| !line.starts_with('#')) {
        let mut fields = line.split('\t');
        let (Some(path), Some(harness), Some(passed), Some(subtests)) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        found.insert(
            path,
            Line {
                harness: harness.to_owned(),
                passed: passed.parse().unwrap_or(0),
                subtests: subtests.parse().unwrap_or(0),
            },
        );
    }
    found
}

/// Die Abweichungen von `rendered` gegenüber `expected`, je Datei eine
/// Zeile: ein Rückschritt, wenn weniger Untertests bestehen oder die
/// Harness nicht mehr OK ist, ein unerwarteter Erfolg, wenn mehr bestehen
/// oder die Harness jetzt OK ist, sonst verändert (etwa nur die Zahl der
/// Untertests). Dazu neue und fehlende Dateien. Leer, wenn nur die Zahlen
/// im Kopf abweichen oder nichts.
pub fn compare(expected: &str, rendered: &str) -> Vec<String> {
    let (expected, actual) = (lines(expected), lines(rendered));
    let mut report = Vec::new();
    for (path, now) in &actual {
        let Some(before) = expected.get(path) else {
            report.push(format!(
                "neu: {path} {} {}/{}",
                now.harness, now.passed, now.subtests
            ));
            continue;
        };
        if before == now {
            continue;
        }
        let worse = now.passed < before.passed || (before.harness == "OK" && now.harness != "OK");
        let better = now.passed > before.passed || (before.harness != "OK" && now.harness == "OK");
        report.push(format!(
            "{}: {path} {} {}/{} statt {} {}/{}",
            if worse {
                "Rückschritt"
            } else if better {
                "unerwarteter Erfolg"
            } else {
                "verändert"
            },
            now.harness,
            now.passed,
            now.subtests,
            before.harness,
            before.passed,
            before.subtests
        ));
    }
    for path in expected.keys().filter(|path| !actual.contains_key(*path)) {
        report.push(format!("fehlt: {path}"));
    }
    report
}

/// Die erwarteten Ergebnisse der ganzen Sammlung im Repository.
pub const COLLECTION_EXPECTATIONS: &str = include_str!("../../testharness-alle-erwartet.txt");
