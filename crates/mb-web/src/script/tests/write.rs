//! `document.write()` und `writeln()`, während der Parser läuft.

use mb_base::DomString;
use mb_dom::{Document, NodeId, NodeKind};

use super::{VIRTUAL, eval, load, load_files, load_with, log, report, reports};
use crate::{ReportKind, Scripting};

/// Der Baum in der Form der Baumaufbau-Tests (`serializeTree` in
/// `html/syntax/parsing/resources/test.js`), für HTML-Elemente, Text,
/// Kommentare und den Doctype; benachbarter Text gilt als ein Knoten.
fn tree(document: &Document) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut stack: Vec<(NodeId, usize)> = Vec::new();
    let push_children = |stack: &mut Vec<(NodeId, usize)>, parent: NodeId, depth: usize| {
        let children: Vec<NodeId> = document.children(parent).collect();
        stack.extend(children.into_iter().rev().map(|child| (child, depth)));
    };
    push_children(&mut stack, document.root(), 0);
    let is_text = |node: NodeId| document.kind(node) == Some(NodeKind::Text);
    while let Some((node, depth)) = stack.pop() {
        let indent = "  ".repeat(depth);
        let previous_text = document.previous_sibling(node).is_some_and(is_text);
        match document.kind(node) {
            Some(NodeKind::Text) => {
                let data = document.data(node).map(DomString::to_string_lossy);
                let data = data.unwrap_or_default();
                match lines.last_mut() {
                    Some(last) if previous_text => {
                        last.pop();
                        last.push_str(&data);
                        last.push('"');
                    }
                    _ => lines.push(format!("| {indent}\"{data}\"")),
                }
            }
            Some(NodeKind::Comment) => {
                let data = document.data(node).map(DomString::to_string_lossy);
                lines.push(format!("| {indent}<!-- {} -->", data.unwrap_or_default()));
            }
            Some(NodeKind::DocumentType) => {
                let name = document
                    .doctype(node)
                    .map(|doctype| doctype.name.to_string_lossy());
                lines.push(format!("| {indent}<!DOCTYPE {}>", name.unwrap_or_default()));
            }
            _ => {
                if let Some(element) = document.element(node) {
                    lines.push(format!(
                        "| {indent}<{}>",
                        element.local_name.to_string_lossy()
                    ));
                    let mut attributes: Vec<String> = element
                        .attributes
                        .iter()
                        .map(|attribute| {
                            format!(
                                "| {indent}  {}=\"{}\"",
                                attribute.local_name.to_string_lossy(),
                                attribute.value.to_string_lossy()
                            )
                        })
                        .collect();
                    attributes.sort();
                    lines.extend(attributes);
                    push_children(&mut stack, node, depth.saturating_add(1));
                }
            }
        }
    }
    lines.join("\n")
}

/// Die Fälle einer `.dat`-Datei: `#data` und `#document`, ohne die
/// Feinheiten von `parseDat` (die Dateien mit Skripten brauchen sie nicht).
fn dat_cases(source: &str) -> Vec<(String, String)> {
    let mut cases = Vec::new();
    for block in source.split("\n\n#data\n") {
        let block = block.strip_prefix("#data\n").unwrap_or(block);
        let Some((data, rest)) = block.split_once("\n#errors\n") else {
            continue;
        };
        let Some((_, document)) = rest.split_once("#document\n") else {
            continue;
        };
        cases.push((data.to_owned(), document.trim_end_matches('\n').to_owned()));
    }
    cases
}

#[test]
fn html5lib_trees_with_scripts() {
    let files = testdata::files("wpt", "html/syntax/parsing/resources", "dat");
    let scripted: Vec<&String> = files
        .iter()
        .filter(|file| file.starts_with("scripted_"))
        .collect();
    assert_eq!(scripted.len(), 4, "{scripted:?}");
    let mut total = 0;
    for file in scripted {
        let source = testdata::read("wpt", &format!("html/syntax/parsing/resources/{file}"));
        for (data, expected) in dat_cases(&source) {
            total += 1;
            let page = load(&data);
            assert_eq!(reports(&page), [], "{file}: {data}");
            assert_eq!(tree(&page.document()), expected, "{file}: {data}");
        }
    }
    assert_eq!(total, 6);
}

/// Der Text der Kinder von `body`, die Text sind.
pub(super) fn body_text(page: &mut crate::Page) -> String {
    eval(
        page,
        "var t = ''; for (var n = document.body.firstChild; n; n = n.nextSibling) \
         if (n.nodeType == 3) t += n.data; t",
    )
}

#[test]
fn writes_go_to_the_insertion_point() {
    // Mehrere Argumente, `writeln`, und ein Tag über zwei Aufrufe.
    let mut page = load(
        "<body>1<script>document.write('2', 3, '<i');document.write('>4</i>');\
         document.writeln('5')</script>6",
    );
    assert_eq!(reports(&page), []);
    assert_eq!(body_text(&mut page), "1235\n6");
    assert_eq!(
        eval(&mut page, "document.querySelector('i').textContent"),
        "4"
    );
    // Was ein Skript im Geschriebenen schreibt, steht vor dem Rest; es ist
    // während seines Laufs `currentScript`.
    let mut page = load(
        "<body><script>var log = [];\
         document.write('a<script id=n>log.push(document.currentScript.id);\
         document.write(\"b\")<\\/script>c'); document.write('d');\
         log.push(document.currentScript.id || 'aussen')</script>e",
    );
    assert_eq!(reports(&page), []);
    assert_eq!(body_text(&mut page), "abcde");
    assert_eq!(log(&mut page), "n,aussen");
}

#[test]
fn a_written_external_script_blocks_the_rest() {
    // Das externe Skript wartet, bis das äußere fertig ist; was das äußere
    // danach schreibt, verarbeitet der Parser erst nach ihm.
    let html = "<body><script>var log = [];\
                document.write('<script src=b.js><\\/script>');\
                log.push(typeof b);\
                document.write('X');\
                log.push(document.body.lastChild.nodeName)</script>Y\
                <script>log.push(typeof b)</script>";
    let b = "var b = 1; log.push('b'); document.write('B')";
    let mut page = load_files(
        &[("a.html", html.as_bytes()), ("b.js", b.as_bytes())],
        VIRTUAL,
    );
    assert_eq!(reports(&page), []);
    assert_eq!(body_text(&mut page), "BXY");
    assert_eq!(log(&mut page), "undefined,SCRIPT,b,number");
    // `load` am geschriebenen Skript, und `defer` und `async` aus dem
    // Geschriebenen laufen wie aus dem Dokument.
    let html = "<script>var log = [];\
                document.write('<script src=b.js onload=log.push(\"load\")><\\/script>\
                <script defer src=d.js><\\/script><script async src=c.js><\\/script>')\
                </script><script defer src=e.js></script><script>log.push('ende')</script>";
    let mut page = load_files(
        &[
            ("a.html", html.as_bytes()),
            ("b.js", b"log.push('b')"),
            ("c.js", b"log.push('async')"),
            ("d.js", b"log.push('d')"),
            ("e.js", b"log.push('e')"),
        ],
        VIRTUAL,
    );
    page.run_until_idle(1_000.0);
    assert_eq!(reports(&page), []);
    assert_eq!(log(&mut page), "b,load,ende,d,e,async");
}

#[test]
fn written_scripts_report_their_errors() {
    // Eine Ausnahme im geschriebenen Skript endet nur dieses.
    let mut page = load(
        "<script>var log = []; document.write('<script>throw 1<\\/script>'); \
         log.push('weiter')</script>",
    );
    assert_eq!(log(&mut page), "weiter");
    assert_eq!(reports(&page), [report(ReportKind::Exception, "1")]);
}

#[test]
fn writing_costs_steps_and_memory() {
    // Jede geschriebene Codeeinheit belegt Speicher im Eingabestrom, und
    // jeder Knoten daraus seinen eigenen.
    let small = Scripting {
        dom_bytes: 4_000,
        ..VIRTUAL
    };
    let mut page = load_with(
        "<body><script>var log = []; document.write('x'.repeat(1500)); log.push(1);\
         document.write('x'.repeat(1000)); log.push(2)</script>",
        small,
    );
    assert_eq!(
        reports(&page),
        [report(
            ReportKind::OutOfMemory,
            "Speicher der Seite erschöpft"
        )]
    );
    assert!(page.evaluate("log.join()").is_some());
    let small = Scripting {
        dom_bytes: 100_000,
        ..VIRTUAL
    };
    let page = load_with(
        "<body><script>document.write('<b>'.repeat(1000))</script>",
        small,
    );
    assert_eq!(
        reports(&page),
        [report(
            ReportKind::OutOfMemory,
            "Speicher der Seite erschöpft"
        )]
    );
    // Die Quote: ein Schritt je Codeeinheit.
    let few = Scripting {
        task_steps: 20_000,
        ..VIRTUAL
    };
    let mut page = load_with(
        "<body><script>var log = []; document.write('x'.repeat(30000)); log.push(1)</script>",
        few,
    );
    assert_eq!(
        reports(&page),
        [report(
            ReportKind::Exhausted,
            "Arbeitsschritte der Task verbraucht"
        )]
    );
    assert_eq!(log(&mut page), "");
}

#[test]
fn written_text_stays_paid_for() {
    let small = Scripting {
        dom_bytes: 5_000,
        ..VIRTUAL
    };
    let oom = [report(
        ReportKind::OutOfMemory,
        "Speicher der Seite erschöpft",
    )];
    // Text, der an einen älteren Textknoten kommt, kostet wie ein neuer
    // Knoten, ebenso Attribute, die `body` dazubekommt.
    let mut page = load_with(
        "<body><script>var log = []; document.write('x'); \
         document.write('x'.repeat(1000)); log.push(document.body.lastChild.data.length)</script>",
        small,
    );
    assert_eq!(reports(&page), []);
    assert_eq!(log(&mut page), "1001");
    let mut page = load_with(
        "<body><script>var log = []; document.write('x'); \
         document.write('x'.repeat(1500)); log.push(1)</script>",
        small,
    );
    assert_eq!(reports(&page), oom);
    assert_eq!(log(&mut page), "");
    let mut page = load_with(
        "<body><script>var log = []; \
         document.write('<body a=' + 'x'.repeat(1500) + '>'); log.push(1)</script>",
        small,
    );
    assert_eq!(reports(&page), oom);
    assert_eq!(log(&mut page), "");
    // Daten freizugeben gibt den Eingabestrom nicht frei.
    let mut page = load_with(
        "<body><script>var log = []; document.write('x'); var t = document.body.lastChild; \
         for (var i = 0; i < 100; i++) { document.write('x'.repeat(1000)); t.data = '' } \
         log.push(i)</script>",
        small,
    );
    assert_eq!(reports(&page), oom);
    assert_eq!(log(&mut page), "");
    // Auch nicht, wenn der Parser den Rest erst nach dem Skript parst.
    let html = "<body><script>document.write('<script src=b.js><\\/script>' + 'x'.repeat(2000))\
                </script><script>var log = []; var t = document.currentScript.previousSibling; \
                log.push(t.data.length); t.data = ''; t.data = 'y'.repeat(2000); \
                log.push('weiter')</script>";
    let mut page = load_files(&[("a.html", html.as_bytes()), ("b.js", b"")], small);
    assert_eq!(reports(&page), oom);
    assert_eq!(log(&mut page), "2000");
}

/// Markup, bei dem jedes `x` mit dem Wiederherstellen der
/// Formatierungselemente alle `formatting` Elemente `b` neu anlegt.
pub(super) fn reconstructing(spans: usize, formatting: usize) -> String {
    let mut markup = "<span>".repeat(spans);
    for index in 0..formatting {
        markup.push_str(&format!("<b id={index}>"));
    }
    markup.push_str(&"</span>x".repeat(spans));
    markup
}

#[test]
fn the_parser_ends_at_its_own_limit() {
    let small = Scripting {
        parser_bytes: 1 << 20,
        ..VIRTUAL
    };
    // Der Parser verwirft den Rest und endet wie am Dateiende, ohne
    // Bericht; Skripte danach laufen nicht mehr.
    let html = format!(
        "<!DOCTYPE html><body><script>var log = ['an'];\
         addEventListener('DOMContentLoaded', () => log.push('geladen'));\
         addEventListener('load', () => log.push('load'))</script>{}\
         <script>log.push('nie')</script>",
        reconstructing(200, 300)
    );
    let mut page = load_with(&html, small);
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(reports(&page), []);
    assert_eq!(log(&mut page), "an,geladen,load");
    let count: usize = eval(&mut page, "document.getElementsByTagName('b').length")
        .parse()
        .expect("Zahl");
    assert!((1_000..8_192).contains(&count), "{count} b");
    // Auch wenn der Parser die Grenze erst mit Geschriebenem erreicht: Das
    // Skript läuft weiter, und das Dokument endet einmal.
    let html = format!(
        "<!DOCTYPE html><body><script>var log = [];\
         addEventListener('DOMContentLoaded', () => log.push('geladen'));\
         addEventListener('load', () => log.push('load'))</script>{}\
         <script>document.write('<p>x</p>'.repeat(1000)); log.push('weiter')</script>\
         <script>log.push('nie')</script>",
        "<p>x</p>".repeat(3500)
    );
    let mut page = load_with(&html, small);
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(reports(&page), []);
    assert_eq!(log(&mut page), "weiter,geladen,load");
    let count: usize = eval(&mut page, "document.getElementsByTagName('p').length")
        .parse()
        .expect("Zahl");
    assert!((3_501..4_500).contains(&count), "{count} p");
}

#[test]
fn written_markup_is_paid_for_in_pieces() {
    // Auch wenn wenige geschriebene Zeichen viele Knoten anlegen, endet das
    // Schreiben an der Grenze für Skripte.
    let small = Scripting {
        dom_bytes: 1 << 20,
        ..VIRTUAL
    };
    let html = format!(
        "<!DOCTYPE html><body><script>var log = ['an']; document.write('{}');\
         log.push('nie')</script><script>log.push('nie')</script>",
        reconstructing(200, 300)
    );
    let mut page = load_with(&html, small);
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(
        reports(&page),
        [report(
            ReportKind::OutOfMemory,
            "Speicher der Seite erschöpft"
        )]
    );
    assert_eq!(log(&mut page), "an");
}

#[test]
fn written_body_tags_see_attributes_from_scripts() {
    // Was ein Skript an `body` ändert, gilt für das nächste geschriebene
    // `<body>`, auch wenn der Parser die Namen davor schon kannte.
    let mut page = load(
        "<body a=1><script>var log = []; document.write('<body b=1>');\
         document.body.removeAttribute('a'); document.body.setAttribute('b', '2');\
         document.write('<body a=3 b=3 c=3>');\
         log.push(['a', 'b', 'c'].map(n => document.body.getAttribute(n)).join())</script>",
    );
    assert_eq!(reports(&page), []);
    assert_eq!(log(&mut page), "3,2,3");
}
