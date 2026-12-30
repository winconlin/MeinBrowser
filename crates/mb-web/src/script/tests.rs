//! Tests für Skripte im Dokument: Reihenfolge von Skripten, Tasks,
//! Mikroaufgaben und Zeitgebern, mit der virtuellen Uhr.

use std::collections::BTreeMap;

use mb_layout::Fonts;
use mb_scene::{Color, Item, Rect};
use mb_text::FontLibrary;
use mb_url::Url;

use crate::{
    Clock, DocumentReadiness, MAX_TIMERS, PAGE_BYTES, Page, ReportKind, ScriptReport, Scripting,
};

/// Mit der virtuellen Uhr und sonst den Grenzen des Programms.
const VIRTUAL: Scripting = Scripting {
    clock: Clock::Virtual,
    task_steps: crate::TASK_STEPS,
    page_steps: crate::PAGE_STEPS,
    heap_bytes: crate::HEAP_BYTES,
    dom_bytes: crate::DOM_BYTES,
    parser_bytes: crate::PARSER_BYTES,
};

/// Eine Seite aus `a.html` unter `file:///t/`, die Skripte ausführt; die
/// anderen Dateien kann sie laden.
fn load_files(files: &[(&str, &[u8])], scripting: Scripting) -> Page {
    let files: BTreeMap<String, Vec<u8>> = files
        .iter()
        .map(|(name, bytes)| (format!("file:///t/{name}"), bytes.to_vec()))
        .collect();
    let url = Url::parse("file:///t/a.html", None).expect("URL");
    Page::load_with_scripts(
        url,
        Box::new(move |url: &Url, _| files.get(&url.serialize(true)).cloned()),
        PAGE_BYTES,
        scripting,
    )
    .expect("Seite")
}

/// Eine Seite mit `html` unter `file:///t/a.html`, die Skripte ausführt.
fn load_with(html: &str, scripting: Scripting) -> Page {
    load_files(&[("a.html", html.as_bytes())], scripting)
}

/// Wie [`load_with`], mit der virtuellen Uhr.
fn load(html: &str) -> Page {
    load_with(html, VIRTUAL)
}

/// Das Ergebnis von `source` als Text.
fn eval(page: &mut Page, source: &str) -> String {
    page.scripts_mut().expect("Skripte").evaluate(source)
}

/// Der Inhalt des globalen Arrays `log`, mit Kommas verbunden.
fn log(page: &mut Page) -> String {
    eval(page, "log.join()")
}

/// Die Berichte der Seite.
fn reports(page: &Page) -> Vec<ScriptReport> {
    let (reports, dropped) = page.script_reports();
    assert_eq!(dropped, 0);
    reports
}

fn report(kind: ReportKind, message: &str) -> ScriptReport {
    ScriptReport {
        kind,
        message: message.to_owned(),
    }
}

#[test]
fn scripts_run_in_tree_order_with_shared_globals() {
    let mut page = load(
        "<!DOCTYPE html><script>var log = ['eins'];</script>\
         <p><script type=' TEXT/JavaScript '>log.push('zwei')</script></p>\
         <script type=text/plain>log.push('daten')</script>\
         <script type=module>log.push('modul')</script>\
         <script type=importmap>{}</script>\
         <script nomodule>log.push('nomodule')</script>\
         <script src=x.js>log.push('src')</script>\
         <template><script>log.push('template')</script></template>\
         <script for=document event=onload>log.push('for')</script>\
         <script language=vbscript>log.push('vbscript')</script>\
         <script language=JavaScript>log.push('drei')</script>\
         <script type=''>log.push('vier')</script>\
         <script for=' WINDOW ' event='onload()'>log.push('fünf')</script>\
         <noscript><script>log.push('noscript')</script></noscript>\
         <svg><script>log.push('svg')</script></svg>\
         <script>log.push('ohne Ende')",
    );
    // Das Modul läuft nach dem Parsen.
    assert_eq!(log(&mut page), "eins,zwei,drei,vier,fünf,modul");
    assert_eq!(
        reports(&page),
        [report(
            ReportKind::LoadFailed,
            "Skript nicht geladen: file:///t/x.js"
        )]
    );
}

#[test]
fn scripts_run_when_the_parser_reaches_them() {
    // Ein externes Skript ohne `defer` und `async` läuft an seiner Stelle,
    // `defer` nach dem Parsen, `async` in einer eigenen Task. `defer` an
    // einem eingebetteten Skript gilt nicht.
    let mut page = load_files(
        &[
            (
                "a.html",
                b"<script>var log = ['eins']</script><script src=b.js></script>\
                  <script src=d.js defer></script><script src=s.js async></script>\
                  <script defer>log.push('vier')</script><p><script src='sub/c.js'></script>",
            ),
            ("b.js", b"log.push('zwei')"),
            ("d.js", b"log.push('defer')"),
            ("s.js", b"log.push('async')"),
            ("sub/c.js", "log.push('fünf')".as_bytes()),
        ],
        VIRTUAL,
    );
    assert_eq!(log(&mut page), "eins,zwei,vier,fünf,defer");
    assert_eq!(page.ready_state(), DocumentReadiness::Interactive);
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "eins,zwei,vier,fünf,defer,async");
    assert_eq!(page.ready_state(), DocumentReadiness::Complete);
    assert_eq!(reports(&page), []);
}

#[test]
fn src_follows_the_first_base_parsed_so_far() {
    // Ein Skript vor dem `base` lädt relativ zum Dokument, danach gilt das
    // erste `base` im Baum.
    let mut page = load_files(
        &[
            (
                "a.html",
                b"<script>var log = []</script><script src=b.js></script>\
                  <base href=sub/><script src=b.js></script>\
                  <base href=other/><script src=c.js></script>",
            ),
            ("b.js", b"log.push('dokument')"),
            ("sub/b.js", b"log.push('base')"),
            ("sub/c.js", b"log.push('erstes base')"),
            ("other/c.js", b"log.push('zweites base')"),
        ],
        VIRTUAL,
    );
    assert_eq!(log(&mut page), "dokument,base,erstes base");
    assert_eq!(reports(&page), []);
}

#[test]
fn module_scripts_run_after_parsing_with_deferred_scripts() {
    // Module und `defer` teilen sich die Liste nach dem Parsen; ein Modul
    // lädt, was es importiert, und jedes Modul läuft nur einmal.
    let mut page = load_files(
        &[
            (
                "a.html",
                b"<script>var log = []</script><script type=module>log.push('modul 1')</script>\
                  <script src=d.js defer></script><script type=module src=m.js></script>\
                  <script type=module src=m.js></script><script type=module async>log.push('async')</script>\
                  <script>log.push('klassisch')</script>",
            ),
            ("d.js", b"log.push('defer')"),
            ("m.js", b"import {x} from './lib/x.js'; log.push('modul 2 ' + x)"),
            ("lib/x.js", b"export const x = 'x'; log.push('x')"),
        ],
        VIRTUAL,
    );
    assert_eq!(log(&mut page), "klassisch,modul 1,defer,x,modul 2 x");
    assert_eq!(page.ready_state(), DocumentReadiness::Interactive);
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "klassisch,modul 1,defer,x,modul 2 x,async");
    assert_eq!(page.ready_state(), DocumentReadiness::Complete);
    assert_eq!(reports(&page), []);
}

#[test]
fn import_maps_map_bare_specifiers() {
    let mut page = load_files(
        &[
            (
                "a.html",
                b"<script>var log = []</script>\
                  <script type=importmap>{\"imports\": {\"lib\": \"./lib/x.js\", \"pfad/\": \"./lib/\"}}</script>\
                  <script type=module>import {x} from 'lib'; import {y} from 'pfad/y.js';\
                  log.push(x + y, import.meta.url, import.meta.resolve('pfad/z.js'))</script>\
                  <script type=importmap>{\"imports\": {\"lib\": \"./anders.js\", \"neu\": \"./lib/y.js\"}}</script>\
                  <script type=module>import {x} from 'lib'; import {y} from 'neu'; log.push(x + y)</script>",
            ),
            ("lib/x.js", b"export const x = 'x';"),
            ("lib/y.js", b"export const y = 'y';"),
        ],
        VIRTUAL,
    );
    // Die zweite Importmap lenkt `lib` nicht um, weil es schon aufgelöst
    // ist, bringt aber `neu` dazu.
    assert_eq!(log(&mut page), "xy,file:///t/a.html,file:///t/lib/z.js,xy");
    assert_eq!(reports(&page), []);
}

#[test]
fn broken_import_maps_are_reported() {
    let mut page = load(
        "<script>var log = []</script><script type=importmap>{imports: 1}</script>\
         <script type=importmap>{\"imports\": []}</script><script type=importmap src=m.json></script>",
    );
    assert_eq!(
        reports(&page),
        [
            report(
                ReportKind::Exception,
                "SyntaxError: kein gültiges JSON bei Byte 1"
            ),
            report(
                ReportKind::Exception,
                "TypeError: imports muss ein Objekt sein"
            ),
            report(
                ReportKind::LoadFailed,
                "Skript nicht geladen: Importmap mit src"
            ),
        ]
    );
    assert_eq!(log(&mut page), "");
}

#[test]
fn module_errors_are_reported_when_the_script_runs() {
    // Ein Bezeichner ohne Importmap, ein Parse-Fehler und ein fehlender
    // Export sind Fehler des Skripts; eine fehlende Datei ist ein Fehler
    // beim Laden.
    let mut page = load_files(
        &[
            (
                "a.html",
                b"<script>var log = []</script>\
                  <script type=module>import 'lodash'; log.push('bare')</script>\
                  <script type=module>import './kaputt.js'; log.push('kaputt')</script>\
                  <script type=module>import {fehlt} from './ok.js'; log.push('export')</script>\
                  <script type=module>import './weg.js'; log.push('weg')</script>\
                  <script type=module src=weg.js></script>\
                  <script type=module>throw new Error('modul')</script>\
                  <script type=module>await null; throw new Error('spaeter')</script>\
                  <script type=module>log.push('weiter')</script>",
            ),
            ("kaputt.js", b"export const = 1;"),
            ("ok.js", b"export const da = 1;"),
        ],
        VIRTUAL,
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "weiter");
    assert_eq!(
        reports(&page),
        [
            report(
                ReportKind::LoadFailed,
                "Modulgraph nicht geladen: eingebettetes Modul"
            ),
            report(
                ReportKind::LoadFailed,
                "Modulgraph nicht geladen: file:///t/weg.js"
            ),
            report(
                ReportKind::Exception,
                "TypeError: lodash ist kein gültiger Modulbezeichner"
            ),
            report(
                ReportKind::Exception,
                "SyntaxError bei Codeeinheit 13 in file:///t/kaputt.js"
            ),
            report(ReportKind::Exception, "SyntaxError"),
            report(ReportKind::Exception, "Error: modul"),
            report(ReportKind::Exception, "Error: spaeter"),
        ]
    );
}

#[test]
fn json_modules_need_their_type() {
    let mut page = load_files(
        &[
            (
                "a.html",
                b"<script>var log = []</script>\
                  <script type=module>import d from './d.json' with {type: 'json'}; log.push(d.wert)</script>\
                  <script type=module>import './d.json'; log.push('ohne type')</script>\
                  <script type=module>import './m.js' with {type: 'json'}; log.push('js als json')</script>\
                  <script type=module>import './m.js' with {type: 'css'}; log.push('css')</script>",
            ),
            ("d.json", b"{\"wert\": 42}"),
            ("m.js", b"log.push('m')"),
        ],
        VIRTUAL,
    );
    assert_eq!(log(&mut page), "42");
    let failed = report(
        ReportKind::LoadFailed,
        "Modulgraph nicht geladen: eingebettetes Modul",
    );
    assert_eq!(reports(&page), [failed.clone(), failed.clone(), failed]);
}

#[test]
fn classic_scripts_can_import_modules() {
    // `import()` aus einem klassischen Skript löst relativ zum Dokument
    // auf; eine URL mit anderem Fragment ist ein anderes Modul.
    let mut page = load_files(
        &[
            (
                "a.html",
                b"<base href=lib/><script>var log = [];\
                  import('./x.js').then(ns => log.push(ns.x));\
                  import('./x.js#2').then(ns => log.push(ns.x));\
                  import('fehlt').catch(e => log.push(e.name))</script>",
            ),
            ("lib/x.js", b"export const x = 'x'; log.push('laedt')"),
        ],
        VIRTUAL,
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    // Die Datei liegt gleich vor; ein Bezeichner, der sich nicht auflösen
    // lässt, lehnt aber noch eher ab, weil sein Promise ohne Evaluate
    // auskommt.
    assert_eq!(log(&mut page), "laedt,laedt,TypeError,x,x");
    assert_eq!(reports(&page), []);
}

#[test]
fn load_waits_for_async_scripts() {
    // `DOMContentLoaded` kommt nach dem `async`-Skript, das schon vorher in
    // der Warteschlange stand; `load` erst, wenn alle `async`-Skripte
    // gelaufen sind.
    let mut page = load_files(
        &[
            (
                "a.html",
                b"<script>var log = []</script><script src=s.js async></script>",
            ),
            ("s.js", b"log.push('async')"),
        ],
        VIRTUAL,
    );
    assert_eq!(page.ready_state(), DocumentReadiness::Interactive);
    assert_eq!(page.run_tasks(), Some(0.0));
    assert_eq!(log(&mut page), "async");
    assert_eq!(page.ready_state(), DocumentReadiness::Interactive);
    assert_eq!(page.run_tasks(), None);
    assert_eq!(page.ready_state(), DocumentReadiness::Complete);
}

#[test]
fn scripts_that_cannot_load_are_reported() {
    let mut page = load_files(
        &[(
            "a.html",
            b"<script>var log = []</script><script src=''></script>\
              <script src=fehlt.js></script><script src=fehlt.js defer></script>\
              <script src=fehlt.js async></script><script type=importmap src=m.json></script>\
              <script src='http://[x'></script><script>log.push('weiter')</script>",
        )],
        VIRTUAL,
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "weiter");
    let missing = report(
        ReportKind::LoadFailed,
        "Skript nicht geladen: file:///t/fehlt.js",
    );
    assert_eq!(
        reports(&page),
        [
            report(ReportKind::LoadFailed, "Skript nicht geladen: src ist leer"),
            missing.clone(),
            report(
                ReportKind::LoadFailed,
                "Skript nicht geladen: Importmap mit src"
            ),
            report(
                ReportKind::LoadFailed,
                "Skript nicht geladen: src ist keine URL: http://[x"
            ),
            missing.clone(),
            missing,
        ]
    );
}

#[test]
fn external_scripts_are_decoded_like_the_standard_says() {
    // `charset` geht vor der Kodierung des Dokuments, eine BOM vor beidem.
    let mut page = load_files(
        &[
            (
                "a.html",
                b"<meta charset=utf-8><script>var log = []</script>\
                  <script src=latin.js charset=windows-1252></script>\
                  <script src=latin.js></script><script src=bom.js charset=windows-1252></script>",
            ),
            ("latin.js", b"log.push('\xE9')"),
            ("bom.js", b"\xEF\xBB\xBFlog.push('\xC3\xA9')"),
        ],
        VIRTUAL,
    );
    assert_eq!(log(&mut page), "é,\u{FFFD},é");
}

#[test]
fn a_new_encoding_starts_the_scripts_again() {
    // Das `meta` steht hinter den ersten 1024 Bytes, also findet es erst
    // der Parser; dann beginnt alles neu, in einem neuen Realm.
    let html = format!(
        "<!--{}--><script>var log = typeof log == 'undefined' ? ['eins'] : log.concat('zwei');\
         var umlaut = 'ä'.length</script><meta charset=windows-1252>",
        "x".repeat(1100)
    );
    let mut page = load(&html);
    assert_eq!(log(&mut page), "eins");
    // Die zwei Bytes von „ä“ in UTF-8 sind in windows-1252 zwei Zeichen.
    assert_eq!(eval(&mut page, "umlaut"), "2");
}

#[test]
fn the_window_has_no_shared_array_buffer() {
    let mut page = load("<script>var log = []</script>");
    assert_eq!(eval(&mut page, "typeof SharedArrayBuffer"), "undefined");
    assert_eq!(eval(&mut page, "'SharedArrayBuffer' in window"), "false");
    assert_eq!(eval(&mut page, "typeof Atomics"), "object");
}

#[test]
fn a_page_without_scripts_has_no_agent() {
    let mut page = load("<!DOCTYPE html><p>kein Skript</p>");
    assert!(page.scripts_mut().is_none());
    assert_eq!(page.run_tasks(), None);
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(page.clock_time(), 0.0);
    assert_eq!(page.script_reports(), (Vec::new(), 0));

    // Ohne Skripte lädt die Seite wie bisher, auch mit `script`.
    let url = Url::parse("file:///t/a.html", None).expect("URL");
    let mut page = Page::load(
        url,
        Box::new(|_: &Url, _| Some(b"<script>throw 1</script>".to_vec())),
    )
    .expect("Seite");
    assert!(page.scripts_mut().is_none());
    assert_eq!(page.script_reports(), (Vec::new(), 0));
}

#[test]
fn pages_with_scripts_match_the_scripting_media_feature() {
    // Mit Skripten ist `noscript` Rohtext und verborgen (`@media
    // (scripting)` im Stylesheet des Browsers), auch ohne `script`.
    let page = load(
        "<!DOCTYPE html><style>body { margin: 0 } div { height: 10px }\
         @media (scripting) { div { background: green } }\
         @media not (scripting) { div { background: red } }</style>\
         <div></div><noscript><div></div></noscript>",
    );
    let library = FontLibrary::new(Box::new(|_| None));
    let fonts = Fonts::new(&library);
    let rects: Vec<(Rect, Color)> = page
        .render(&fonts, 800.0, 600.0)
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Rect { rect, color } => Some((*rect, *color)),
            _ => None,
        })
        .collect();
    assert_eq!(
        rects,
        [(Rect::new(0.0, 0.0, 800.0, 10.0), Color::rgb(0, 128, 0))]
    );
}

#[test]
fn microtasks_run_after_each_script() {
    let mut page = load(
        "<script>var log = []; Promise.resolve().then(() => log.push('m1'));\
         log.push('s1');</script>\
         <script>log.push('s2'); queueMicrotask(() => log.push('m2'));</script>",
    );
    assert_eq!(log(&mut page), "s1,m1,s2,m2");
}

#[test]
fn timers_run_by_due_time_then_by_order() {
    let mut page = load(
        "<script>var log = [];\
         setTimeout(() => log.push('b'), 10);\
         setTimeout(() => log.push('a'), 5);\
         setTimeout(() => log.push('c'), 10);\
         setTimeout(() => log.push('null'));\
         setTimeout(() => log.push('negativ'), -20);\
         Promise.resolve().then(() => log.push('p'));</script>",
    );
    assert_eq!(log(&mut page), "p");
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "p,null,negativ,a,b,c");
    assert_eq!(page.clock_time(), 10.0);
}

#[test]
fn a_timer_task_ends_with_a_microtask_checkpoint() {
    let mut page = load(
        "<script>var log = []; setTimeout(() => {\
         setTimeout(() => log.push('t2'));\
         queueMicrotask(() => log.push('m'));\
         log.push('t1');\
         }); setTimeout(() => log.push('t3'));</script>",
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "t1,m,t3,t2");
}

#[test]
fn run_tasks_leaves_new_tasks_for_the_next_call() {
    let mut page = load(
        "<script>var log = [];\
         setTimeout(function f() { log.push(log.length); if (log.length < 3) setTimeout(f); });\
         setTimeout(() => log.push('spaeter'), 7);</script>",
    );
    assert_eq!(page.run_tasks(), Some(0.0));
    assert_eq!(log(&mut page), "0");
    assert_eq!(page.run_tasks(), Some(0.0));
    assert_eq!(log(&mut page), "0,1");
    assert_eq!(page.run_tasks(), Some(7.0));
    assert_eq!(log(&mut page), "0,1,2");
    // Mit der virtuellen Uhr läuft ohne `run_until_idle` keine Zeit ab.
    assert_eq!(page.run_tasks(), Some(7.0));
    assert_eq!(page.clock_time(), 0.0);
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "0,1,2,spaeter");
}

#[test]
fn wait_async_follows_the_page_clock() {
    // Seiten haben keinen `SharedArrayBuffer`; für diesen Test kommt er
    // zurück, und das Skript läuft erst danach.
    let mut page = load("<script>var log = []</script>");
    page.scripts_mut()
        .expect("Skripte")
        .restore_shared_array_buffer();
    eval(
        &mut page,
        "var start = Date.now();\
         var array = new Int32Array(new SharedArrayBuffer(4));\
         var result = Atomics.waitAsync(array, 0, 0, 10);\
         result.value.then((value) => log.push(value, Date.now() - start));\
         setTimeout(() => log.push('zeitgeber'), 5);",
    );
    // Erst die Tasks für `DOMContentLoaded` und `load`.
    assert_eq!(page.run_tasks(), Some(0.0));
    assert_eq!(page.run_tasks(), Some(5.0));
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "zeitgeber,timed-out,10");
    assert_eq!(page.clock_time(), 10.0);
}

#[test]
fn run_until_idle_stops_before_the_limit() {
    let mut page = load(
        "<script>var log = []; setTimeout(() => log.push('a'), 30);\
         setTimeout(() => log.push('b'), 100);</script>",
    );
    assert_eq!(page.run_until_idle(50.0), Some(100.0));
    assert_eq!(log(&mut page), "a");
    assert_eq!(page.clock_time(), 30.0);
    assert_eq!(page.run_until_idle(100.0), None);
    assert_eq!(log(&mut page), "a,b");
}

#[test]
fn nested_timers_are_clamped_to_four_milliseconds() {
    // HTML, *timer initialization steps*, Schritt 10: Ab einer
    // Verschachtelung über 5 wartet ein Zeitgeber mindestens 4 ms.
    let mut page = load(
        "<script>var log = []; var start = Date.now();\
         setTimeout(function f() {\
           log.push(Date.now() - start);\
           if (log.length < 9) setTimeout(f, 1);\
         });</script>",
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "0,1,2,3,4,5,9,13,17");
}

#[test]
fn microtasks_of_a_timer_keep_its_nesting_level() {
    // Die Mikroaufgaben laufen noch in der Task des Zeitgebers (*clean up
    // after running a callback*), also zählen ihre Zeitgeber als
    // verschachtelt.
    let mut page = load(
        "<script>var log = []; var start = Date.now();\
         setTimeout(function f() {\
           log.push(Date.now() - start);\
           if (log.length < 9) Promise.resolve().then(() => setTimeout(f));\
         });</script>",
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "0,0,0,0,0,0,4,8,12");
}

#[test]
fn an_interval_restarts_after_its_microtasks() {
    let mut page = load(
        "<script>var log = []; var count = 0; var id = setInterval(() => {\
           log.push('i');\
           if (++count === 2) clearInterval(id);\
           Promise.resolve().then(() => setTimeout(() => log.push('t'), 10));\
         }, 10);</script>",
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "i,t,i,t");
}

#[test]
fn intervals_repeat_until_cleared() {
    let mut page = load(
        "<script>var log = []; var id = setInterval((a) => {\
           log.push(a + Date.now() % 1 + log.length);\
           if (log.length === 3) clearInterval(id);\
         }, 10, 'x');</script>",
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "x00,x01,x02");
    assert_eq!(page.clock_time(), 30.0);
}

#[test]
fn intervals_and_timeouts_share_their_ids() {
    let mut page = load(
        "<script>var log = [];\
         var a = setTimeout(() => log.push('a'), 5);\
         var b = setInterval(() => log.push('b'), 5);\
         var c = setTimeout(() => log.push('c'), 5);\
         log.push(a > 0, b > a, c > b);\
         clearInterval(a); clearTimeout(b); clearTimeout(12345); clearTimeout();\
         clearTimeout('x');</script>",
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "true,true,true,c");
}

#[test]
fn a_cleared_timer_does_not_run_even_if_its_task_waits() {
    let mut page = load(
        "<script>var log = []; var b;\
         setTimeout(() => { log.push('a'); clearTimeout(b); }, 5);\
         b = setTimeout(() => log.push('b'), 5);</script>",
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "a");
}

#[test]
fn timer_handlers_get_arguments_and_the_window_as_this() {
    let mut page = load(
        "<script>var log = [];\
         setTimeout(function (a, b) { 'use strict'; log.push(this === window, a, b) }, 0, 1, 'zwei');\
         setTimeout(\"log.push('text', typeof this, this === window)\");\
         setTimeout({ toString() { return 'log.push(\\'objekt\\')' } });</script>",
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "true,1,zwei,text,object,true,objekt");
}

#[test]
fn queue_microtask_shares_the_queue_with_promise_jobs() {
    let mut page = load(
        "<script>var log = [];\
         Promise.resolve().then(() => log.push(1));\
         queueMicrotask(() => { log.push(2); queueMicrotask(() => log.push(5)); });\
         Promise.resolve().then(() => log.push(3)).then(() => log.push(6));\
         queueMicrotask(function () { 'use strict'; log.push(this === undefined); });\
         </script>",
    );
    assert_eq!(log(&mut page), "1,2,3,true,5,6");
}

#[test]
fn a_throwing_microtask_is_reported_and_the_others_run() {
    let mut page = load(
        "<script>var log = [];\
         queueMicrotask(() => { throw new TypeError('aus der Mikroaufgabe') });\
         queueMicrotask(() => log.push('danach'));</script>",
    );
    assert_eq!(log(&mut page), "danach");
    assert_eq!(
        reports(&page),
        [report(
            ReportKind::Exception,
            "TypeError: aus der Mikroaufgabe"
        )]
    );
}

#[test]
fn missing_and_wrong_arguments_throw_type_errors() {
    let mut page = load(
        "<script>var log = [];\
         for (const f of [() => setTimeout(), () => setInterval(), () => queueMicrotask(),\
                          () => queueMicrotask(1), () => reportError(),\
                          () => setTimeout.call({}, 'x'), () => new Window()]) {\
           try { f(); log.push('kein Fehler'); } catch (e) { log.push(e instanceof TypeError); }\
         }</script>",
    );
    assert_eq!(log(&mut page), "true,true,true,true,true,true,true");
}

#[test]
fn exceptions_and_early_errors_are_reported_and_the_next_script_runs() {
    let mut page = load(
        "<script>var log = []; throw new RangeError('eins');</script>\
         <script>log.push(</script>\
         <script>log.push('weiter'); throw 'zwei';</script>\
         <script>setTimeout(() => { throw Symbol('drei') });\
         setTimeout(() => log.push('danach'));</script>",
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "weiter,danach");
    assert_eq!(
        reports(&page),
        [
            report(ReportKind::Exception, "RangeError: eins"),
            report(ReportKind::Exception, "SyntaxError bei Codeeinheit 9"),
            report(ReportKind::Exception, "zwei"),
            report(ReportKind::Exception, "Symbol"),
        ]
    );
}

#[test]
fn report_error_reports_without_throwing() {
    let mut page = load(
        "<script>var log = []; reportError(new Error('gemeldet'));\
         reportError({ toString() { throw 1 } }); log.push('weiter');</script>",
    );
    assert_eq!(log(&mut page), "weiter");
    assert_eq!(
        reports(&page),
        [
            report(ReportKind::Exception, "Error: gemeldet"),
            report(ReportKind::Exception, "Ausnahme ohne Text"),
        ]
    );
}

#[test]
fn unhandled_rejections_are_reported_in_a_task() {
    let mut page = load(
        "<script>var log = [];\
         Promise.reject(new Error('nicht behandelt'));\
         var spaeter = Promise.reject(2);\
         var imCheckpoint = Promise.reject(3);\
         Promise.resolve().then(() => imCheckpoint.catch(() => {}));\
         Promise.reject(4).catch(() => {});</script>\
         <script>spaeter.catch(() => log.push('behandelt'));</script>",
    );
    // Die Meldung ist eine eigene Task; bis dahin bekam `spaeter` einen
    // Handler.
    assert_eq!(reports(&page), []);
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "behandelt");
    assert_eq!(
        reports(&page),
        [report(
            ReportKind::UnhandledRejection,
            "Error: nicht behandelt"
        )]
    );
}

#[test]
fn rejections_in_timers_are_reported_too() {
    let mut page = load(
        "<script>setTimeout(async () => { await null; throw new Error('async'); }, 5);</script>",
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(
        reports(&page),
        [report(ReportKind::UnhandledRejection, "Error: async")]
    );
}

#[test]
fn reports_beyond_the_limit_are_only_counted() {
    let mut page = load(
        "<script>var log = [];\
         for (let i = 0; i < 1100; i++) reportError(i);\
         for (let i = 0; i < 10; i++) Promise.reject(i);</script>\
         <script>throw 1</script>",
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    let (reports, dropped) = page.script_reports();
    assert_eq!(reports.len(), crate::MAX_REPORTS);
    assert_eq!(reports.last(), Some(&report(ReportKind::Exception, "1023")));
    assert_eq!(dropped, 1100 + 10 + 1 - crate::MAX_REPORTS);
}

#[test]
fn an_exhausted_task_ends_and_the_page_goes_on() {
    let mut page = load_with(
        "<script>var log = []; for (;;) {}</script>\
         <script>log.push('zwei'); setTimeout(() => { for (;;) {} });\
         setTimeout(() => log.push('drei'), 1);\
         Promise.resolve().then(() => { for (;;) {} });</script>",
        Scripting {
            task_steps: 1_000_000,
            ..VIRTUAL
        },
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "zwei,drei");
    let exhausted = report(ReportKind::Exhausted, "Arbeitsschritte der Task verbraucht");
    assert_eq!(
        reports(&page),
        [exhausted.clone(), exhausted.clone(), exhausted]
    );
}

#[test]
fn microtasks_left_after_an_exhausted_task_get_their_own_task() {
    let small = Scripting {
        task_steps: 1_000_000,
        ..VIRTUAL
    };
    let mut page = load_with(
        "<script>var log = []; queueMicrotask(() => log.push('danach')); for (;;) {}</script>",
        small,
    );
    assert_eq!(log(&mut page), "");
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "danach");
    let exhausted = report(ReportKind::Exhausted, "Arbeitsschritte der Task verbraucht");
    assert_eq!(reports(&page), std::slice::from_ref(&exhausted));

    // Endlose Mikroaufgaben kosten auf der virtuellen Uhr je Quote 1 ms,
    // also endet `run_until_idle` an seiner Grenze.
    let mut page = load_with(
        "<script>(function f() { queueMicrotask(f); for (let i = 0; i < 100000; i++); })()</script>",
        small,
    );
    assert_eq!(page.clock_time(), 1.0);
    assert_eq!(page.run_until_idle(10.0), Some(11.0));
    assert_eq!(page.clock_time(), 11.0);
    assert_eq!(reports(&page), vec![exhausted; 11]);
}

#[test]
fn a_page_that_used_up_its_steps_stops() {
    // Eine Kette von Zeitgebern, jeder mit etwas Arbeit: Ohne Quote der
    // Seite liefe sie ewig, mit endet sie, und nichts wartet mehr.
    let page_end = report(
        ReportKind::Exhausted,
        "Arbeitsschritte der Seite verbraucht",
    );
    let mut page = load_with(
        "<script>var n = 0; (function f() { n++; setTimeout(f);\
         for (let i = 0; i < 100; i++); reportError(n); })()</script>",
        Scripting {
            page_steps: 200_000,
            ..VIRTUAL
        },
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(page.run_tasks(), None);
    let all = reports(&page);
    let (last, before) = all.split_last().expect("Berichte");
    assert_eq!(last, &page_end);
    assert!(before.len() > 10);
    for (index, report) in before.iter().enumerate() {
        assert_eq!(report.kind, ReportKind::Exception);
        assert_eq!(report.message, (index + 1).to_string());
    }
    // Der letzte Zeitgeber kam höchstens bis in seine Schleife. Auswerten
    // kann der Aufrufer weiter, mit eigener Quote.
    let n: usize = eval(&mut page, "n").parse().expect("Zahl");
    assert!(n == before.len() || n == before.len() + 1, "{n}");
    // Eine Kette von Tasks zur selben Zeit: Jede Meldung eines abgelehnten
    // Promise lehnt das nächste ab, und die Uhr steht. Jede Task kostet die
    // Seite mindestens `TASK_COST`.
    let mut page = load_with(
        "<script>addEventListener('unhandledrejection', (e) => {\
         e.preventDefault(); Promise.reject(); }); Promise.reject();</script>",
        Scripting {
            page_steps: 20_000,
            ..VIRTUAL
        },
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(page.clock_time(), 0.0);
    assert_eq!(reports(&page), std::slice::from_ref(&page_end));
    // Zeitgeber mit eingebauten Funktionen kosten kaum Schritte; der Preis
    // je Task beendet sie trotzdem.
    let mut page = load_with(
        "<script>var c = 0; for (let i = 0; i < 1000; i++) setTimeout(Object);\
         setInterval(() => c++, 1);</script>",
        Scripting {
            page_steps: 100_000,
            ..VIRTUAL
        },
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(reports(&page), std::slice::from_ref(&page_end));
    assert_eq!(eval(&mut page, "c"), "0");
    // Eine Task darf ihre Quote verbrauchen; die Seite geht weiter, bis
    // auch ihre verbraucht ist.
    let mut page = load_with(
        "<script>setTimeout(() => { for (;;) {} }); setTimeout(() => reportError('zwei'));\
         setTimeout(() => { for (;;) {} }); setTimeout(() => reportError('vier'));</script>",
        Scripting {
            task_steps: 100_000,
            page_steps: 150_000,
            ..VIRTUAL
        },
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(
        reports(&page),
        [
            report(ReportKind::Exhausted, "Arbeitsschritte der Task verbraucht"),
            report(ReportKind::Exception, "zwei"),
            page_end,
        ]
    );
}

#[test]
fn long_messages_are_cut() {
    let mut page = load("<script>reportError('y'.repeat(5000))</script>");
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    let message = format!("{}…", "y".repeat(4096));
    assert_eq!(reports(&page), [report(ReportKind::Exception, &message)]);
}

#[test]
fn a_full_heap_while_reporting_stops_all_scripts() {
    let full = report(ReportKind::OutOfMemory, "Speicher der Seite erschöpft");
    for (source, expected) in [
        (
            "reportError({ toString() { return 'x'.repeat(10000000) } }); reportError('weiter');",
            vec![full.clone()],
        ),
        (
            "throw { toString() { return 'x'.repeat(10000000) } };",
            vec![full.clone()],
        ),
        // Die Meldung kommt erst in einer Task nach dem zweiten Skript.
        (
            "Promise.reject({ toString() { return 'x'.repeat(10000000) } });",
            vec![report(ReportKind::Exception, "zwei"), full.clone()],
        ),
    ] {
        let mut page = load_with(
            &format!(
                "<script>setTimeout(() => reportError('zeitgeber')); {source}</script>\
                 <script>reportError('zwei')</script>"
            ),
            Scripting {
                heap_bytes: 8 << 20,
                ..VIRTUAL
            },
        );
        assert_eq!(page.run_until_idle(f64::INFINITY), None, "{source}");
        assert_eq!(reports(&page), expected, "{source}");
    }
}

#[test]
fn a_full_heap_stops_all_scripts() {
    let mut page = load_with(
        "<script>var log = []; setTimeout(() => log.push('zeitgeber'));\
         var all = []; for (;;) all.push(new Array(1000).fill(1.5));</script>\
         <script>log.push('danach')</script>",
        Scripting {
            heap_bytes: 8 << 20,
            ..VIRTUAL
        },
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(
        reports(&page),
        [report(
            ReportKind::OutOfMemory,
            "Speicher der Seite erschöpft"
        )]
    );
}

#[test]
fn window_is_the_global_object() {
    let mut page = load("<script>var log = [];</script>");
    for (source, expected) in [
        (
            "window === globalThis && self === window && window.window === window",
            "true",
        ),
        ("Object.getPrototypeOf(window) === Window.prototype", "true"),
        ("window instanceof Window", "true"),
        ("Object.prototype.toString.call(window)", "[object Window]"),
        ("typeof DOMException", "function"),
        ("Window.length", "0"),
        (
            "setTimeout.length + ',' + clearTimeout.length + ',' + queueMicrotask.length",
            "1,0,1",
        ),
        (
            "Object.getOwnPropertyNames(window).filter(n => /Timeout|Interval|Microtask|reportError/.test(n)).join()",
            "reportError,setTimeout,clearTimeout,setInterval,clearInterval,queueMicrotask",
        ),
        // [Global]: Der Prototyp ist nicht zu ändern.
        (
            "try { Object.setPrototypeOf(window, {}); false } catch (e) { e instanceof TypeError }",
            "true",
        ),
        ("Reflect.setPrototypeOf(Window.prototype, null)", "false"),
        // [LegacyUnforgeable]: `window` bleibt.
        ("window = 1; window === globalThis", "true"),
        (
            "Object.getOwnPropertyDescriptor(window, 'window').configurable",
            "false",
        ),
        ("delete window.window", "false"),
        // [Replaceable]: `self` wird zur Dateneigenschaft.
        ("self = 5; self", "5"),
        ("Object.getOwnPropertyDescriptor(window, 'self').value", "5"),
    ] {
        assert_eq!(eval(&mut page, source), expected, "{source}");
    }
}

#[test]
fn replacing_self_checks_the_receiver_first() {
    let mut page = load("<script>var log = [];</script>");
    assert_eq!(
        eval(
            &mut page,
            "var set = Object.getOwnPropertyDescriptor(window, 'self').set;\
             try { set.call({}, 1); 'kein Fehler' } catch (e) { e instanceof TypeError }"
        ),
        "true"
    );
    assert_eq!(eval(&mut page, "self === window"), "true");
}

#[test]
fn the_page_is_a_top_level_window_without_frames() {
    let mut page = load("<script>var log = [];</script>");
    for (source, expected) in [
        (
            "frames === window && top === window && parent === window && window.length",
            "0",
        ),
        ("opener === null && frameElement === null", "true"),
        // So geht testharness.js die Kette der Fenster hinauf.
        (
            "var w = self, n = 0; while (w != w.parent) { w = w.parent; n++; } n",
            "0",
        ),
        (
            "['frames', 'length', 'top', 'opener', 'parent', 'frameElement']\
             .map(n => typeof Object.getOwnPropertyDescriptor(window, n).get).join()",
            "function,function,function,function,function,function",
        ),
        // [LegacyUnforgeable]: `top` bleibt.
        ("top = 1; top === window", "true"),
        (
            "Object.getOwnPropertyDescriptor(window, 'top').configurable",
            "false",
        ),
        // [Replaceable]: `frames`, `length` und `parent` werden zu
        // Dateneigenschaften.
        (
            "frames = 1; length = 2; parent = 3; [frames, length, parent].join()",
            "1,2,3",
        ),
        // `frameElement` hat keinen Setter.
        ("frameElement = 1; frameElement", "null"),
        // `opener`: *null* ändert nichts, alles andere ersetzt den Accessor.
        (
            "opener = null; typeof Object.getOwnPropertyDescriptor(window, 'opener').get",
            "function",
        ),
        (
            "opener = 'x'; var d = Object.getOwnPropertyDescriptor(window, 'opener');\
             [d.value, d.writable, d.enumerable, d.configurable].join()",
            "x,true,true,true",
        ),
    ] {
        assert_eq!(eval(&mut page, source), expected, "{source}");
    }
    // Die Markenprüfung kommt vor dem Ersetzen.
    let mut page = load("<script>var log = [];</script>");
    assert_eq!(
        eval(
            &mut page,
            "['frames', 'length', 'opener', 'parent'].map(n => {\
               try { Object.getOwnPropertyDescriptor(window, n).set.call({}, 1); return 'kein Fehler'; }\
               catch (e) { return e instanceof TypeError; } }).join()"
        ),
        "true,true,true,true"
    );
    assert_eq!(eval(&mut page, "parent === window && opener"), "null");
}

#[test]
fn timers_keep_their_handlers_and_arguments_alive() {
    let mut page = load(
        "<script>var log = [];\
         (function () {\
           const captured = { text: 'gefangen' };\
           setTimeout((argument) => log.push(captured.text, argument.text), 5, { text: 'argument' });\
           window.id = setInterval(\"log.push('text'); clearInterval(id)\", 6);\
         })();</script>",
    );
    page.scripts_mut().expect("Skripte").collect();
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "gefangen,argument,text");
}

#[test]
fn a_page_has_a_limited_number_of_timers() {
    let mut page = load(
        "<script>var log = []; var count = 0;\
         var f = () => {};\
         try { for (;;) { setTimeout(f, 1000); count++; } }\
         catch (e) { log.push(e instanceof RangeError, count); }</script>",
    );
    assert_eq!(log(&mut page), format!("true,{MAX_TIMERS}"));
    // Ist einer wieder frei, gibt es Platz für den nächsten.
    assert_eq!(
        eval(&mut page, "clearTimeout(7); setTimeout(() => {}) > 0"),
        "true"
    );
}

mod open;
mod write;
