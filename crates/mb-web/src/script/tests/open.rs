//! `document.open()` und `close()`, und `document.write()` nach dem Parsen.

use super::write::body_text;
use super::{VIRTUAL, eval, load, load_files, load_with, log, report, reports};
use crate::{ReportKind, Scripting};

#[test]
fn writing_after_the_load_opens_the_document_again() {
    // Ohne Einfügestelle öffnet `write` das Dokument neu; ohne `close`
    // bleibt es `loading`.
    let mut page = load(
        "<!doctype html><body>x<script>var log = [];\
         addEventListener('load', () => { document.write('<p>y'); \
         log.push(document.readyState, document.body.textContent, document.compatMode) })\
         </script>",
    );
    page.run_until_idle(1_000.0);
    assert_eq!(reports(&page), []);
    assert_eq!(log(&mut page), "loading,y,BackCompat");
    assert_eq!(eval(&mut page, "document.readyState"), "loading");
    // Mit `close` endet das Parsen, und das Dokument lädt zu Ende: `defer`
    // aus dem Geschriebenen, `DOMContentLoaded`, `load`. Die Listener von
    // vorher sind dabei entfernt.
    let html = "<!doctype html><body><script>var log = [];\
                addEventListener('load', () => { document.open(); log.push(document.readyState);\
                document.addEventListener('DOMContentLoaded', () => log.push('dcl'));\
                addEventListener('load', () => log.push('load ' + document.readyState));\
                document.write('<!doctype html><p>y<script defer src=d.js><\\/script>');\
                document.close(); log.push(document.readyState, document.compatMode) })\
                </script>";
    let mut page = load_files(
        &[("a.html", html.as_bytes()), ("d.js", b"log.push('defer')")],
        VIRTUAL,
    );
    page.run_until_idle(1_000.0);
    assert_eq!(reports(&page), []);
    assert_eq!(
        log(&mut page),
        "loading,interactive,CSS1Compat,defer,dcl,load complete"
    );
    assert_eq!(body_text(&mut page), "");
    assert_eq!(eval(&mut page, "document.body.textContent"), "y");
}

#[test]
fn a_load_queued_before_open_still_fires() {
    // Läuft `open` zwischen `DOMContentLoaded` und `load`, steht die Task
    // für `load` des alten Dokuments schon an. `open` nimmt sie nicht
    // zurück (HTML, *the end*, Schritt 8): Sie setzt den Zustand auf
    // `complete` und trifft die neuen Listener, danach endet das neue
    // Parsen mit eigenem `DOMContentLoaded` und `load`.
    let mut page = load(
        "<body><script>var log = [];\
         document.addEventListener('DOMContentLoaded', () => log.push('alt'));\
         setTimeout(() => { document.open();\
         document.addEventListener('DOMContentLoaded', () => log.push('dcl'));\
         addEventListener('load', () => log.push('load ' + document.readyState));\
         document.close(); log.push(document.readyState) })</script>",
    );
    page.run_until_idle(1_000.0);
    assert_eq!(reports(&page), []);
    assert_eq!(
        log(&mut page),
        "alt,interactive,load complete,dcl,load complete"
    );
}

#[test]
fn open_removes_the_tree_and_its_listeners() {
    // Listener an Knoten im Baum, am Dokument und am Fenster sind weg, die
    // an einem Knoten außerhalb bleiben.
    let mut page = load(
        "<body><div id=d></div><script>var log = []; var d = document.getElementById('d');\
         var e = document.createElement('i'); var push = (name) => () => log.push(name);\
         d.addEventListener('x', push('d')); e.addEventListener('x', push('e'));\
         document.addEventListener('x', push('doc')); addEventListener('x', push('win'));\
         setTimeout(() => { var returned = document.open();\
         for (var target of [d, e, document, window]) target.dispatchEvent(new Event('x'));\
         log.push(returned === document, document.childNodes.length, d.isConnected,\
         document.body); document.close();\
         var html = document.documentElement;\
         log.push(html.localName, html.firstChild.localName, html.lastChild.childNodes.length) })\
         </script>",
    );
    page.run_until_idle(1_000.0);
    assert_eq!(reports(&page), []);
    assert_eq!(log(&mut page), "e,true,0,false,,html,head,0");
}

#[test]
fn open_and_close_do_nothing_while_the_parser_runs() {
    // Während ein Skript des Parsers läuft, gibt `open` nur das Dokument
    // zurück, und `close` findet keinen Parser von `open`.
    let mut page = load(
        "<body><p id=a>1</p><script>var log = [];\
         log.push(document.open() === document, document.getElementById('a') !== null);\
         document.close(); document.write('2')</script>3",
    );
    assert_eq!(reports(&page), []);
    assert_eq!(log(&mut page), "true,true");
    assert_eq!(body_text(&mut page), "23");
    page.run_until_idle(1_000.0);
    assert_eq!(eval(&mut page, "document.readyState"), "complete");
    // Drei Argumente wären `window.open`.
    let mut page = load("<script>var log = [document.open('a', 'b', 'c')]</script>");
    assert_eq!(log(&mut page), "");
    assert_eq!(eval(&mut page, "log[0] === null"), "true");
    assert_eq!(
        reports(&page),
        [report(
            ReportKind::Unsupported,
            "document.open() mit drei Argumenten (window.open fehlt noch)"
        )]
    );
}

#[test]
fn external_scripts_do_not_reopen_the_document() {
    // Ein `async`- oder `defer`-Skript schreibt nach dem Parsen ins Leere
    // (*ignore-destructive-writes counter*); ein Zeitgeber öffnet neu.
    let html = "<body>x<script async src=a.js></script><script defer src=a.js></script>\
                <script>setTimeout(() => document.write('z'), 10)</script>";
    let mut page = load_files(
        &[
            ("a.html", html.as_bytes()),
            ("a.js", b"document.write('y')"),
        ],
        VIRTUAL,
    );
    page.run_until_idle(5.0);
    assert_eq!(reports(&page), []);
    assert_eq!(body_text(&mut page), "x");
    page.run_until_idle(1_000.0);
    assert_eq!(eval(&mut page, "document.body.textContent"), "z");
}

#[test]
fn a_blocking_script_after_open_runs_at_once() {
    // Ohne Skript des Parsers außen läuft ein geschriebenes externes Skript
    // gleich, und der Parser verarbeitet den Rest bis zum Ende der Eingabe.
    let html = "<body><script>var log = []; setTimeout(() => { document.open();\
                document.write('<script src=b.js><\\/script><p>danach');\
                log.push(document.body.textContent); document.close();\
                log.push(document.readyState) })</script>";
    let mut page = load_files(
        &[
            ("a.html", html.as_bytes()),
            (
                "b.js",
                b"log.push('b', document.currentScript.getAttribute('src'))",
            ),
        ],
        VIRTUAL,
    );
    page.run_until_idle(1_000.0);
    assert_eq!(reports(&page), []);
    assert_eq!(log(&mut page), "b,b.js,danach,interactive");
}

#[test]
fn writing_after_open_costs_like_writing_while_parsing() {
    let small = Scripting {
        dom_bytes: 5_000,
        ..VIRTUAL
    };
    let mut page = load_with(
        "<body><script>var log = []; setTimeout(() => { document.open();\
         document.write('x'.repeat(3000)); log.push(1) })</script>",
        small,
    );
    page.run_until_idle(1_000.0);
    assert_eq!(
        reports(&page),
        [report(
            ReportKind::OutOfMemory,
            "Speicher der Seite erschöpft"
        )]
    );
    assert_eq!(log(&mut page), "");
}

#[test]
fn the_parser_of_open_ends_at_its_limit() {
    // Der Parser von `document.open()` endet an seiner Grenze wie nach
    // `close`: Das Dokument ist danach `interactive`, und `load` kommt.
    let small = Scripting {
        parser_bytes: 1 << 20,
        ..VIRTUAL
    };
    let html = format!(
        "<!DOCTYPE html><body><script>var log = [];\
         onload = () => setTimeout(() => {{ document.open();\
         addEventListener('load', () => log.push('load'));\
         document.write('{}'); log.push(document.readyState) }})</script>",
        super::write::reconstructing(200, 300)
    );
    let mut page = load_with(&html, small);
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(reports(&page), []);
    assert_eq!(log(&mut page), "interactive,load");
}
