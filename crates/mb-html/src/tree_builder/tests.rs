//! Die Baumaufbau-Tests aus den WPT (`html/syntax/parsing/resources/*.dat`,
//! früher html5lib-tests `tree-construction`), mit und ohne Skripte.
//!
//! Gelesen und ausgegeben wird wie in `resources/test.js` (`parseDat` und
//! `serializeTree`), die Bedeutung der Abschnitte steht in
//! `resources/README.md`.
//!
//! Verglichen wird wie in `test.js` nur der Baum. Die README verlangt zwar
//! auch die richtige Zahl an Parse-Fehlern, die Dateien passen aber nicht
//! zum Standard: `#errors` nennt die Fehler des alten html5lib-Parsers,
//! `#new-errors` die Codes des heutigen Tokenizers, teils für denselben
//! Fehler doppelt (`FOO<!-- BAR --!>BAZ` erwartet drei statt zwei), teils
//! fehlen Fehler des Baumaufbaus (`\0filler\0text` in `div` erwartet zwei
//! statt vier, `<svg><title><![CDATA[x]]>` keinen statt zwei). Die Fehler
//! des Tokenizers prüfen dessen Tests mit Code und Stelle; für die Fehler
//! des Baumaufbaus gibt es unten eigene Fälle, nachgerechnet am Standard.

use std::collections::{BTreeMap, BTreeSet};

use mb_base::{CodePoint, DomString};
use mb_dom::{
    ATTRIBUTE_UNITS, CustomElementState, Document, NODE_BYTES, Namespace, NodeId, NodeKind,
    QuirksMode, ScriptFlags, ShadowRootMode, SlotAssignment,
};

use super::{
    DocumentParser, FragmentParser, Options, Pause, ScriptingMode, Written, parse_document,
    parse_fragment,
};
use crate::error::ErrorCode;

/// Diese Dateien erwarten, dass Skripte laufen und den Baum ändern; sie
/// prüft `mb-web` mit der JavaScript-Engine (`script/tests/write.rs`).
const SKIPPED_FILES: [&str; 4] = [
    "scripted_adoption01.dat",
    "scripted_ark.dat",
    "scripted_foster01.dat",
    "scripted_webkit01.dat",
];

/// Ein Test: die Abschnitte nach ihrer Überschrift.
type Case = BTreeMap<String, String>;

/// `parseDat` aus `test.js`: Jeder Abschnitt sammelt seine Zeilen mit
/// Zeilenumbruch; an jeder Grenze zwischen zwei Tests verliert der aktive
/// Abschnitt ein Zeichen (die Leerzeile), danach jeder Abschnitt einen
/// abschließenden Zeilenumbruch.
fn parse_dat(text: &str) -> Vec<Case> {
    let text = text.strip_suffix('\n').unwrap_or(text);
    let lines: Vec<&str> = text.split('\n').collect();
    let mut cases = Vec::new();
    let mut data: Option<Case> = None;
    let mut key: Option<String> = None;
    let normalise = |case: Case| -> Case {
        case.into_iter()
            .map(|(key, mut value)| {
                if value.ends_with('\n') {
                    value.pop();
                }
                (key, value)
            })
            .collect()
    };
    let count = lines.len();
    for (index, line) in lines.into_iter().enumerate() {
        let mut line = line.to_owned();
        if index.saturating_add(1) < count {
            line.push('\n');
        }
        let heading = line
            .strip_prefix('#')
            .map(str::trim)
            .filter(|heading| !heading.is_empty())
            .map(str::to_owned);
        if let Some(heading) = heading {
            if let Some(mut case) = data.take() {
                if heading == "description"
                    || (heading == "data" && key.as_deref() != Some("description"))
                {
                    if let Some(key) = &key
                        && let Some(value) = case.get_mut(key)
                    {
                        value.pop();
                    }
                    cases.push(normalise(case));
                } else {
                    data = Some(case);
                }
            }
            data.get_or_insert_with(Case::new)
                .insert(heading.clone(), String::new());
            key = Some(heading);
        } else if let Some(key) = &key
            && let Some(value) = data.as_mut().and_then(|case| case.get_mut(key))
        {
            value.push_str(&line);
        }
    }
    if let Some(case) = data {
        cases.push(normalise(case));
    }
    cases
}

fn push_line(out: &mut DomString, depth: usize, line: &DomString) {
    if !out.is_empty() {
        out.push('\n');
    }
    out.push('|');
    // „|“, dann zwei Leerzeichen je Ebene, die erste Ebene mit einem.
    for _ in 0..depth.saturating_mul(2).saturating_sub(1) {
        out.push(' ');
    }
    out.push_dom_string(line);
}

fn text(parts: &[&DomString]) -> DomString {
    let mut out = DomString::new();
    for part in parts {
        out.push_dom_string(part);
    }
    out
}

/// `serializeTree` aus `test.js` für die Kinder von `root`, ohne Rekursion.
/// Wie `root.normalize()` dort fasst die Ausgabe benachbarte Textknoten
/// zusammen, nur nicht im Inhalt eines `template` (der gehört nicht zu den
/// Nachkommen).
fn serialize(document: &Document, root: NodeId) -> DomString {
    let mut out = DomString::new();
    // Knoten, Tiefe, innerhalb eines Template-Inhalts.
    let mut stack: Vec<(NodeId, usize, bool)> = Vec::new();
    let push_children = |stack: &mut Vec<(NodeId, usize, bool)>, parent, depth, inside| {
        let children: Vec<NodeId> = document.children(parent).collect();
        for &child in children.iter().rev() {
            stack.push((child, depth, inside));
        }
    };
    push_children(&mut stack, root, 1, false);
    let empty = DomString::new();
    let quote = DomString::from("\"");
    while let Some((node, depth, inside)) = stack.pop() {
        match document.kind(node) {
            Some(NodeKind::DocumentType) => {
                let Some(doctype) = document.doctype(node) else {
                    continue;
                };
                let line = if doctype.name.is_empty() {
                    DomString::from("<!DOCTYPE >")
                } else if !doctype.public_id.is_empty() || !doctype.system_id.is_empty() {
                    text(&[
                        &DomString::from("<!DOCTYPE "),
                        &doctype.name,
                        &DomString::from(" \""),
                        &doctype.public_id,
                        &DomString::from("\" \""),
                        &doctype.system_id,
                        &DomString::from("\">"),
                    ])
                } else {
                    text(&[
                        &DomString::from("<!DOCTYPE "),
                        &doctype.name,
                        &DomString::from(">"),
                    ])
                };
                push_line(&mut out, depth, &line);
            }
            Some(NodeKind::Comment) => {
                let data = document.data(node).unwrap_or(&empty);
                let line = text(&[&DomString::from("<!-- "), data, &DomString::from(" -->")]);
                push_line(&mut out, depth, &line);
            }
            Some(NodeKind::ProcessingInstruction) => {
                let target = document.target(node).unwrap_or(&empty);
                let data = document.data(node).unwrap_or(&empty);
                let line = text(&[
                    &DomString::from("<?"),
                    target,
                    &DomString::from(" "),
                    data,
                    &DomString::from("?>"),
                ]);
                push_line(&mut out, depth, &line);
            }
            Some(NodeKind::Text) => {
                let follows_text = document
                    .previous_sibling(node)
                    .is_some_and(|previous| document.kind(previous) == Some(NodeKind::Text));
                if follows_text && !inside {
                    continue;
                }
                let mut data = document.data(node).cloned().unwrap_or_default();
                let mut next = document.next_sibling(node);
                while !inside
                    && let Some(sibling) = next
                    && document.kind(sibling) == Some(NodeKind::Text)
                {
                    data.push_dom_string(document.data(sibling).unwrap_or(&empty));
                    next = document.next_sibling(sibling);
                }
                push_line(&mut out, depth, &text(&[&quote, &data, &quote]));
            }
            Some(NodeKind::Element) => {
                let Some(element) = document.element(node) else {
                    continue;
                };
                if element.attribute("data-skip").is_some() {
                    continue;
                }
                let prefix = match element.namespace {
                    Some(Namespace::Svg) => "svg ",
                    Some(Namespace::MathMl) => "math ",
                    _ => "",
                };
                let tag = text(&[
                    &DomString::from("<"),
                    &DomString::from(prefix),
                    &element.local_name,
                    &DomString::from(">"),
                ]);
                push_line(&mut out, depth, &tag);
                let mut attributes: Vec<(DomString, &DomString)> = element
                    .attributes
                    .iter()
                    .map(|attribute| {
                        let prefix = match attribute.namespace {
                            Some(Namespace::XLink) => "xlink ",
                            Some(Namespace::Xml) => "xml ",
                            Some(Namespace::Xmlns) => "xmlns ",
                            _ => "",
                        };
                        (
                            text(&[&DomString::from(prefix), &attribute.local_name]),
                            &attribute.value,
                        )
                    })
                    .collect();
                attributes.sort();
                for (name, value) in attributes {
                    let line = text(&[&name, &DomString::from("=\""), value, &quote]);
                    push_line(&mut out, depth.saturating_add(1), &line);
                }
                push_children(&mut stack, node, depth.saturating_add(1), inside);
                if element.is_html("template")
                    && let Some(contents) = document.template_contents(node)
                {
                    // Der Inhalt steht vor den Kindern des Elements.
                    push_children(&mut stack, contents, depth.saturating_add(2), true);
                    push_line(
                        &mut out,
                        depth.saturating_add(1),
                        &DomString::from("content"),
                    );
                }
            }
            _ => {}
        }
    }
    out
}

/// Der Kontext aus `#document-fragment`: „svg name“, „math name“ oder ein
/// HTML-Name.
fn context_element(document: &mut Document, context: &str) -> NodeId {
    let (namespace, name) = if let Some(name) = context.strip_prefix("svg ") {
        (Namespace::Svg, name)
    } else if let Some(name) = context.strip_prefix("math ") {
        (Namespace::MathMl, name)
    } else {
        (Namespace::Html, context)
    };
    document.create_element(Some(namespace), DomString::from(name), Vec::new())
}

/// Parst einen Test und gibt den Baum zurück.
fn run(data: &str, fragment: Option<&str>, scripting: bool) -> DomString {
    let input = data.chars().map(CodePoint::from);
    let mut document = Document::new();
    match fragment {
        None => {
            let options = Options {
                scripting: if scripting {
                    ScriptingMode::Normal
                } else {
                    ScriptingMode::Disabled
                },
                collect_errors: false,
            };
            if scripting {
                // Mit Skripten hält der Parser an jedem `script` an; ohne
                // Skript, das etwas tut, entsteht derselbe Baum.
                let mut parser = DocumentParser::new(input, options);
                while let Pause::Script(_) = parser.resume(&mut document) {}
            } else {
                parse_document(&mut document, input, options);
            }
            // `test.js` liest den Baum erst beim Ereignis `load`; bis dahin
            // hat die Ereignisschleife die Mikroaufgaben ausgeführt.
            document.perform_microtask_checkpoint();
            let root = document.root();
            serialize(&document, root)
        }
        Some(context) => {
            let options = Options {
                scripting: if scripting {
                    ScriptingMode::Inert
                } else {
                    ScriptingMode::Disabled
                },
                collect_errors: false,
            };
            let context = context_element(&mut document, context);
            let (fragment, _) =
                parse_fragment(&mut document, context, input, options).expect("Kontextelement");
            // Wie `innerHTML` in `test.js`: Das Fragment ersetzt die Kinder
            // des Kontexts (bei `template` die seines Inhalts), und gelesen
            // wird gleich danach, vor den Mikroaufgaben.
            let target = document.template_contents(context).unwrap_or(context);
            document
                .replace_all(Some(fragment), target)
                .expect("Kontext nimmt das Fragment auf");
            serialize(&document, target)
        }
    }
}

#[test]
fn wpt_tree_construction() {
    let files = testdata::files("wpt", "html/syntax/parsing/resources", "dat");
    let mut total = 0;
    let mut failures = Vec::new();
    for file in &files {
        if SKIPPED_FILES.contains(&file.as_str()) {
            continue;
        }
        let source = testdata::read("wpt", &format!("html/syntax/parsing/resources/{file}"));
        for case in parse_dat(&source) {
            let data = case.get("data").map_or("", String::as_str);
            let expected = DomString::from(case.get("document").map_or("", String::as_str));
            let fragment = case.get("document-fragment").map(String::as_str);
            let modes: &[bool] = if case.contains_key("script-off") {
                &[false]
            } else if case.contains_key("script-on") {
                &[true]
            } else {
                &[false, true]
            };
            for &scripting in modes {
                total += 1;
                let tree = run(data, fragment, scripting);
                let label = format!(
                    "{file}: {data:?}{} (Skripte {})",
                    fragment
                        .map(|context| format!(" in {context}"))
                        .unwrap_or_default(),
                    if scripting { "an" } else { "aus" }
                );
                if tree != expected {
                    failures.push(format!(
                        "{label}\n  erwartet:\n{}\n  erhalten:\n{}",
                        expected.to_string_lossy(),
                        tree.to_string_lossy()
                    ));
                }
            }
        }
    }
    assert!(total > 3000, "zu wenige Tests gefunden: {total}");
    let shown: Vec<&str> = failures.iter().take(30).map(String::as_str).collect();
    assert!(
        failures.is_empty(),
        "{} von {total} Läufen ergeben einen anderen Baum:\n{}",
        failures.len(),
        shown.join("\n")
    );
}

/// [`FragmentParser`] in kleinen Stücken baut denselben Baum wie
/// [`parse_fragment`] am Stück. Die Eingabe sind die Daten aller Tests der
/// WPT hintereinander, gekürzt auf [`PIECES_INPUT`] Zeichen, in jedem
/// Kontext der Fragment-Tests: So fallen die Grenzen der Stücke in Tags,
/// Zeichenreferenzen, Tabellen und fremden Inhalt. Ohne die Tests mit
/// `plaintext`, nach dem alles Übrige nur noch Text wäre.
#[test]
fn fragment_parser_in_pieces_builds_the_same_tree() {
    const PIECES_INPUT: usize = 24_000;
    let mut contexts: BTreeSet<String> = BTreeSet::new();
    let mut data = String::new();
    for file in testdata::files("wpt", "html/syntax/parsing/resources", "dat") {
        if SKIPPED_FILES.contains(&file.as_str()) {
            continue;
        }
        let source = testdata::read("wpt", &format!("html/syntax/parsing/resources/{file}"));
        for case in parse_dat(&source) {
            if let Some(context) = case.get("document-fragment") {
                contexts.insert(context.clone());
            }
            let text = case.get("data").map_or("", String::as_str);
            if !text.to_ascii_lowercase().contains("plaintext") {
                data.push_str(text);
            }
        }
    }
    let data: String = data.chars().take(PIECES_INPUT).collect();
    assert_eq!(data.chars().count(), PIECES_INPUT);
    assert!(
        contexts.len() > 20,
        "zu wenige Kontexte: {}",
        contexts.len()
    );
    let options = Options {
        scripting: ScriptingMode::Inert,
        collect_errors: true,
    };
    for context in &contexts {
        let mut whole = Document::new();
        let element = context_element(&mut whole, context);
        let input = data.chars().map(CodePoint::from);
        let (fragment, errors) =
            parse_fragment(&mut whole, element, input, options).expect("Kontextelement");
        let expected = serialize(&whole, fragment);

        let mut document = Document::new();
        let element = context_element(&mut document, context);
        let input = data.chars().map(CodePoint::from);
        let mut parser =
            FragmentParser::new(&mut document, element, input, options).expect("Kontextelement");
        let mut pieces = 0usize;
        while !parser.resume(&mut document, 1) {
            pieces += 1;
        }
        // Fertig bleibt fertig.
        assert!(parser.resume(&mut document, 1));
        assert_eq!(
            serialize(&document, parser.fragment()),
            expected,
            "{context}"
        );
        assert_eq!(parser.take_errors(), errors, "{context}");
        assert!(pieces >= PIECES_INPUT / 128, "{context}: {pieces} Stücke");
    }
}

/// Legt jedes Zeichen viele Knoten an, weil die Formatierungselemente
/// immer wieder hergestellt werden, hält [`FragmentParser::resume`] nach
/// `max` neuen Knoten an: Ein Aufruf legt dann höchstens `max` Knoten und
/// die eines Tokens an, nicht die von Tausenden Zeichen.
#[test]
fn fragment_parser_stops_after_max_nodes() {
    const SPANS: usize = 200;
    const FORMATTING: usize = 300;
    let mut input = "<span>".repeat(SPANS);
    for index in 0..FORMATTING {
        input.push_str(&format!("<b id={index}>"));
    }
    // Jedes `</span>` schließt auch alle `b`; das Zeichen danach stellt sie
    // wieder her.
    input.push_str(&"</span>x".repeat(SPANS));
    let options = Options {
        scripting: ScriptingMode::Inert,
        collect_errors: false,
    };
    let mut document = Document::new();
    let context = context_element(&mut document, "div");
    let mut parser = FragmentParser::new(
        &mut document,
        context,
        input.chars().map(CodePoint::from),
        options,
    )
    .expect("Kontextelement");
    let mut calls = 0usize;
    loop {
        let before = document.len();
        let done = parser.resume(&mut document, 64);
        calls += 1;
        let created = document.len() - before;
        assert!(
            created <= 64 + FORMATTING + 1,
            "Aufruf {calls}: {created} neue Knoten"
        );
        if done {
            break;
        }
    }
    // Das Wiederherstellen legt mit jedem `x` alle `b` neu an.
    assert!(
        document.len() > SPANS * FORMATTING,
        "{} Knoten",
        document.len()
    );
    assert!(calls > SPANS * FORMATTING / (64 + FORMATTING + 1));
}

/// Die Pausen von [`DocumentParser`] für `input`, je mit dem Namen des
/// Elements, dem seines Elternknotens (leer bei einem Fragment) und der Zahl
/// der Knoten, die es bis dahin gibt.
fn pauses(input: &str) -> Vec<String> {
    let options = Options {
        scripting: ScriptingMode::Normal,
        collect_errors: false,
    };
    let mut parser = DocumentParser::new(input.chars().map(CodePoint::from), options);
    let mut document = Document::new();
    let mut pauses = Vec::new();
    loop {
        match parser.resume(&mut document) {
            Pause::Script(script) => {
                let name = |node: Option<NodeId>| {
                    node.and_then(|node| document.element(node))
                        .map(|element| element.local_name.to_string_lossy())
                        .unwrap_or_default()
                };
                pauses.push(format!(
                    "{} in {} bei {}",
                    name(Some(script)),
                    name(document.parent(script)),
                    document.len()
                ));
            }
            Pause::ChangeEncoding(_) => pauses.push("Kodierung".to_owned()),
            Pause::Connected => panic!("ohne pause_at_connections"),
            Pause::Finished => break,
        }
    }
    assert_eq!(parser.resume(&mut document), Pause::Finished);
    pauses
}

#[test]
fn the_parser_pauses_after_each_script() {
    // Dokument, `html`, `head`, `script` und sein Text: Vor `body` hält der
    // Parser an. Das zweite `script` liegt im ersten `p`, das zweite `p`
    // gibt es noch nicht.
    assert_eq!(
        pauses("<script>a</script><p>x<script src=b></script><p>"),
        ["script in head bei 5", "script in p bei 9"]
    );
    // Auch im Inhalt eines `template` (ob es läuft, entscheidet der
    // Aufrufer); nicht bei Text in `title`, der nur so aussieht, nicht bei
    // SVG und nicht am Dateiende ohne End-Tag. Der Inhalt des `template`
    // bringt sein eigenes Dokument mit.
    assert_eq!(
        pauses(
            "<template><script></script></template><title></script></title><svg><script></script></svg><script>"
        ),
        ["script in  bei 7"]
    );
}

/// Was `mb-web` mit dem Parser tut, im Kleinen: Jedes `script` schreibt
/// seinen Text mit `document.write()`, `{` und `}` stehen darin für `<` und
/// `>`, `(` und `)` für `{` und `}`, und `|` trennt zwei Aufrufe. Ein
/// `script` mit `src` wartet als *pending parsing-blocking script* und
/// schreibt dann den Wert von `src`.
struct Writer {
    parser: DocumentParser,
    document: Document,
    blocking: Option<NodeId>,
    /// Das höchste *script nesting level*, das vorkam.
    deepest: usize,
    /// Wie oft das Verarbeiten nach einem Stück zurückkam.
    pieces: usize,
}

impl Writer {
    fn parse(input: &str) -> Writer {
        let options = Options {
            scripting: ScriptingMode::Normal,
            collect_errors: false,
        };
        let mut writer = Writer {
            parser: DocumentParser::new(input.chars().map(CodePoint::from), options),
            document: Document::new(),
            blocking: None,
            deepest: 0,
            pieces: 0,
        };
        loop {
            match writer.parser.resume(&mut writer.document) {
                Pause::Script(script) => {
                    writer.run_parser_script(script);
                    while let Some(script) = writer.blocking.take() {
                        writer.parser.enter_script();
                        writer.execute(script);
                        writer.parser.leave_script();
                    }
                    assert_eq!(writer.parser.nesting_level(), 0);
                    assert!(!writer.parser.has_insertion_point());
                }
                Pause::ChangeEncoding(_) => panic!("keine Kodierung im Test"),
                Pause::Connected => panic!("ohne pause_at_connections"),
                Pause::Finished => break,
            }
        }
        writer
    }

    /// Am End-Tag eines `script`: vorbereiten und ausführen, oder warten.
    fn run_parser_script(&mut self, script: NodeId) {
        self.parser.enter_script();
        self.deepest = self.deepest.max(self.parser.nesting_level());
        let external = self
            .document
            .element(script)
            .is_some_and(|element| element.attribute("src").is_some());
        if external {
            self.blocking = Some(script);
        } else {
            self.execute(script);
        }
        self.parser.leave_script();
    }

    fn execute(&mut self, script: NodeId) {
        let source = match self
            .document
            .element(script)
            .and_then(|e| e.attribute("src"))
        {
            Some(src) => src.to_string_lossy(),
            None => self.document.child_text_content(script).to_string_lossy(),
        };
        let source = source
            .replace('{', "<")
            .replace('}', ">")
            .replace('(', "{")
            .replace(')', "}");
        for part in source.split('|') {
            self.write(part);
        }
    }

    /// `document.write()` mit einer Einfügestelle.
    fn write(&mut self, text: &str) {
        assert!(self.parser.has_insertion_point());
        self.parser.write(text.chars().map(CodePoint::from));
        if self.blocking.is_some() {
            return;
        }
        loop {
            // Kleine Stücke, damit auch die Grenze dazwischen vorkommt.
            match self.parser.resume_to_insertion_point(&mut self.document, 1) {
                Written::InsertionPoint | Written::Finished => return,
                Written::More => self.pieces += 1,
                Written::Connected => panic!("ohne pause_at_connections"),
                Written::Script(script) => {
                    self.run_parser_script(script);
                    // *parser pause flag*: zurück zum Aufrufer außen.
                    if self.blocking.is_some() {
                        return;
                    }
                }
            }
        }
    }

    /// Der Inhalt von `body` als Markup, ohne Attribute außer `src`.
    fn body(&self) -> String {
        let document = &self.document;
        let html = document.children(document.root()).last().expect("html");
        let body = document.children(html).last().expect("body");
        let mut out = String::new();
        let mut stack: Vec<(NodeId, bool)> = document.children(body).map(|n| (n, false)).collect();
        stack.reverse();
        while let Some((node, closing)) = stack.pop() {
            let element = document.element(node);
            if closing {
                if let Some(element) = element {
                    out.push_str(&format!("</{}>", element.local_name.to_string_lossy()));
                }
                continue;
            }
            match (element, document.kind(node)) {
                (Some(element), _) => {
                    let name = element.local_name.to_string_lossy();
                    match element.attribute("src") {
                        Some(src) => {
                            out.push_str(&format!("<{name} src={}>", src.to_string_lossy()))
                        }
                        None => out.push_str(&format!("<{name}>")),
                    }
                    stack.push((node, true));
                    let children: Vec<NodeId> = document.children(node).collect();
                    stack.extend(children.into_iter().rev().map(|child| (child, false)));
                }
                (None, Some(NodeKind::Comment)) => {
                    let data = document.data(node).map(DomString::to_string_lossy);
                    out.push_str(&format!("<!--{}-->", data.unwrap_or_default()));
                }
                (None, _) => {
                    let data = document.data(node).map(DomString::to_string_lossy);
                    out.push_str(&data.unwrap_or_default());
                }
            }
        }
        out
    }
}

#[test]
fn scripts_write_at_the_insertion_point() {
    // html5lib-tests, `scripted/webkit01.dat`: Das Geschriebene steht vor
    // dem Rest des Dokuments.
    let writer = Writer::parse("1<script>2</script>3");
    assert_eq!(writer.body(), "1<script>2</script>23");
    assert_eq!(writer.deepest, 1);
    // Ein Skript im Geschriebenen läuft gleich, eine Ebene tiefer, und
    // schreibt vor den Rest dessen, was das äußere geschrieben hat.
    let writer = Writer::parse("1<script>{script}2{/script}3</script>4");
    assert_eq!(
        writer.body(),
        "1<script>{script}2{/script}3</script><script>2</script>234"
    );
    assert_eq!(writer.deepest, 2);
    // Was das äußere danach schreibt, steht hinter dem des inneren.
    let writer = Writer::parse(".<script>{script}A{/script}|B</script>C");
    assert_eq!(
        writer.body(),
        ".<script>{script}A{/script}|B</script><script>A</script>ABC"
    );
    // Drei Ebenen.
    let writer = Writer::parse(".<script>{script}(script)x(/script)y{/script}z</script>.");
    assert_eq!(writer.deepest, 3);
    assert!(
        writer.body().ends_with("<script>x</script>xyz."),
        "{}",
        writer.body()
    );
}

#[test]
fn the_tokenizer_waits_inside_a_token_at_the_insertion_point() {
    // Ein Tag über zwei Aufrufe; dahinter folgt das Dokument.
    let writer = Writer::parse(".<script>{b|}x</script>y");
    assert_eq!(writer.body(), ".<script>{b|}x</script><b>xy</b>");
    // Vorausschauen: `<!-` wartet, ob ein Kommentar daraus wird, `&am`, ob
    // es `&amp;` wird, `<!DOCTYP` auf das `E`.
    let writer = Writer::parse(".<script>{!-|-x--}</script>");
    assert_eq!(writer.body(), ".<script>{!-|-x--}</script><!--x-->");
    let writer = Writer::parse(".<script>&am|p;|&not|in;|&no|t</script>");
    assert_eq!(writer.body(), ".<script>&am|p;|&not|in;|&no|t</script>&∉¬");
    let writer = Writer::parse("<p><script>{!DOCTYP|E x}</script>");
    assert_eq!(writer.body(), "<p><script>{!DOCTYP|E x}</script></p>");
    // Ohne Fortsetzung entscheidet der Rest des Dokuments.
    let writer = Writer::parse(".<script>&no</script>tx");
    assert_eq!(writer.body(), ".<script>&no</script>¬x");
}

#[test]
fn long_writes_come_back_in_pieces() {
    // 200 Zeichen in Stücken zu 64, und ein Zeichen, das mitten in einem
    // Stück wartet: `&amp;` steht über der Grenze nach 64 Zeichen.
    let long = format!("{}&amp;{}", "a".repeat(62), "b".repeat(133));
    let writer = Writer::parse(&format!(".<script>{long}</script>"));
    let text = format!("{}&{}", "a".repeat(62), "b".repeat(133));
    assert_eq!(writer.body(), format!(".<script>{long}</script>{text}"));
    assert_eq!(writer.pieces, 3);
}

#[test]
fn a_blocking_script_stops_the_writes_above_it() {
    // Das Skript mit `src` wartet; das äußere schreibt weiter, aber erst
    // danach wird verarbeitet, und was das wartende schreibt, kommt davor.
    let writer = Writer::parse("1<script>{script src=2}{/script}|3</script>4");
    assert_eq!(
        writer.body(),
        "1<script>{script src=2}{/script}|3</script><script src=2></script>234"
    );
    // Ein wartendes Skript, das selbst ein wartendes schreibt.
    let writer =
        Writer::parse(".<script>{script src='(script src=b)(/script)a'}{/script}c</script>d");
    assert!(
        writer.body().ends_with("<script src=b></script>bacd"),
        "{}",
        writer.body()
    );
}

/// Skripte laufen, ohne Fehler zu sammeln.
const SCRIPTED: Options = Options {
    scripting: ScriptingMode::Normal,
    collect_errors: false,
};

/// Der Baum, den `parse_document` aus `input` macht, wie [`serialize`].
fn parsed(input: &str) -> DomString {
    let mut document = Document::new();
    parse_document(&mut document, input.chars().map(CodePoint::from), SCRIPTED);
    serialize(&document, document.root())
}

#[test]
fn a_script_created_parser_waits_for_close() {
    let mut document = Document::new();
    let mut parser = DocumentParser::script_created(SCRIPTED);
    assert!(parser.is_script_created() && parser.has_insertion_point());
    let write = |parser: &mut DocumentParser, document: &mut Document, text: &str| {
        parser.write(text.chars().map(CodePoint::from));
        parser.resume_to_insertion_point(document, 4096)
    };
    // `&am` könnte noch `&amp;` werden, und ohne Dateiende wartet der
    // Parser auch am Ende der Eingabe.
    let written = write(&mut parser, &mut document, "<!doctype html><p>a&am");
    assert_eq!(written, Written::InsertionPoint);
    assert_eq!(
        parser.resume_to_end(&mut document, 4096),
        Written::InsertionPoint
    );
    assert!(!parser.is_finished());
    assert_eq!(
        serialize(&document, document.root()),
        parsed("<!doctype html><p>a")
    );
    let script = write(&mut parser, &mut document, "p;b<script>x</script>c");
    assert!(matches!(script, Written::Script(_)), "{script:?}");
    assert_eq!(
        parser.resume_to_insertion_point(&mut document, 4096),
        Written::InsertionPoint
    );
    // Mit dem expliziten Dateiende endet das Parsen; `<b` wird dabei nicht
    // mehr fertig.
    parser.write("d<b".chars().map(CodePoint::from));
    parser.close();
    assert_eq!(parser.resume_to_end(&mut document, 64), Written::Finished);
    assert!(parser.is_finished() && !parser.has_insertion_point());
    assert_eq!(
        serialize(&document, document.root()),
        parsed("<!doctype html><p>a&amp;b<script>x</script>cd<b")
    );
    assert_eq!(
        parser.resume_to_insertion_point(&mut document, 64),
        Written::Finished
    );
    // Ein Parser des Netzes geht nicht bis ans Ende, und `close` ändert
    // nichts an ihm.
    let mut parser = DocumentParser::new("<p>".chars().map(CodePoint::from), SCRIPTED);
    parser.close();
    assert_eq!(
        parser.resume_to_end(&mut Document::new(), 64),
        Written::InsertionPoint
    );
}

/// Die Fehler eines Dokuments: Code oder `None` für Fehler des Baumaufbaus.
fn errors(input: &str) -> Vec<Option<ErrorCode>> {
    let mut document = Document::new();
    let options = Options {
        scripting: ScriptingMode::Normal,
        collect_errors: true,
    };
    parse_document(&mut document, input.chars().map(CodePoint::from), options)
        .into_iter()
        .map(|error| error.code)
        .collect()
}

#[test]
fn tree_construction_errors() {
    // Ohne DOCTYPE: „initial“, „anything else“. Ein offenes `p` am Ende ist
    // erlaubt.
    assert_eq!(errors("<p>"), [None]);
    // U+0000 meldet der Tokenizer und „in body“ noch einmal.
    assert_eq!(
        errors("<!DOCTYPE html>x\0y"),
        [Some(ErrorCode::UnexpectedNullCharacter), None]
    );
    // Ein Fehler je Zeichen, das aus der Tabelle wandert.
    assert_eq!(errors("<!DOCTYPE html><table>xy</table>"), [None, None]);
    assert_eq!(errors("<!DOCTYPE html><table> </table>"), []);
    // Der unbestätigte Schrägstrich, dann das offene `div` am Dateiende.
    assert_eq!(
        errors("<!DOCTYPE html><div/>"),
        [
            Some(ErrorCode::NonVoidHtmlElementStartTagWithTrailingSolidus),
            None
        ]
    );
    // Bei leeren Elementen bestätigt der Baumaufbau den Schrägstrich.
    assert_eq!(errors("<!DOCTYPE html><br/><img/>"), []);
}

/// Ein CDATA-Abschnitt ganz am Anfang eines Fragments: Im Kontext `svg` ist
/// er Text, in einem HTML-Kontext ein Kommentar mit Fehler.
#[test]
fn fragment_starts_with_cdata() {
    let fragment = |context: &str| {
        let mut document = Document::new();
        let context = context_element(&mut document, context);
        let options = Options {
            scripting: ScriptingMode::Inert,
            collect_errors: true,
        };
        let input = "<![CDATA[x]]>".chars().map(CodePoint::from);
        let (fragment, errors) =
            parse_fragment(&mut document, context, input, options).expect("Kontextelement");
        let codes: Vec<Option<ErrorCode>> = errors.into_iter().map(|error| error.code).collect();
        (serialize(&document, fragment), codes)
    };
    assert_eq!(fragment("svg svg"), (DomString::from("| \"x\""), vec![]));
    assert_eq!(fragment("math math"), (DomString::from("| \"x\""), vec![]));
    assert_eq!(
        fragment("div"),
        (
            DomString::from("| <!-- [CDATA[x]] -->"),
            vec![Some(ErrorCode::CdataInHtmlContent)]
        )
    );
}

#[test]
fn parse_dat_like_test_js() {
    let text = "#data\n<p>One\n#errors\n(1,3): x\n#document\n| <html>\n|   \"a\n\"\n\n#data\nb\n#errors\n#document\n| \"b\"\n";
    let cases = parse_dat(text);
    assert_eq!(cases.len(), 2);
    let first = cases.first().expect("erster Test");
    assert_eq!(first.get("data").map(String::as_str), Some("<p>One"));
    assert_eq!(first.get("errors").map(String::as_str), Some("(1,3): x"));
    assert_eq!(
        first.get("document").map(String::as_str),
        Some("| <html>\n|   \"a\n\"")
    );
    let second = cases.get(1).expect("zweiter Test");
    assert_eq!(second.get("errors").map(String::as_str), Some(""));
    assert_eq!(second.get("document").map(String::as_str), Some("| \"b\""));
}

/// Markup, bei dem jedes `x` mit dem Wiederherstellen der
/// Formatierungselemente alle `formatting` Elemente `b` neu anlegt, jedes
/// mit seinen Attributen, darunter `title` aus `title` Zeichen.
fn reconstructing(spans: usize, formatting: usize, title: usize) -> String {
    let mut input = "<span>".repeat(spans);
    let value = "t".repeat(title);
    for index in 0..formatting {
        input.push_str(&format!("<b id={index} title=\"{value}\">"));
    }
    // Jedes `</span>` schließt auch alle `b`.
    input.push_str(&"</span>x".repeat(spans));
    input
}

/// Höchstens so viele Bytes belegt ein `b` aus [`reconstructing`], wie
/// [`mb_dom::TreeSize::bytes`] zählt.
fn formatting_bytes(title: usize) -> u64 {
    let units = 2 * ATTRIBUTE_UNITS + 16 + title;
    NODE_BYTES + 2 * u64::try_from(units).expect("klein")
}

#[test]
fn the_document_parser_ends_at_its_limit() {
    const LIMIT: u64 = 1 << 20;
    const FORMATTING: usize = 300;
    let input = reconstructing(200, FORMATTING, 0);
    let parse = |limit: Option<u64>| {
        let mut parser = DocumentParser::new(input.chars().map(CodePoint::from), SCRIPTED);
        if let Some(limit) = limit {
            parser.limit_bytes(limit);
        }
        let mut document = Document::new();
        assert_eq!(parser.resume(&mut document), Pause::Finished);
        assert_eq!(parser.resume(&mut document), Pause::Finished);
        let bytes = document.measure_created(0).bytes();
        (document, parser.is_aborted(), bytes)
    };
    // Ohne eigene Grenze wird das Dokument viel größer als die Eingabe.
    let (_, aborted, unlimited) = parse(None);
    assert!(!aborted && unlimited > 8 * LIMIT, "{unlimited} Bytes");
    // Mit ihr verwirft der Parser den Rest nach dem Token, das sie
    // überschreitet, und endet wie am Dateiende.
    let (document, aborted, bytes) = parse(Some(LIMIT));
    let token = (FORMATTING as u64 + 2) * formatting_bytes(0);
    assert!(
        aborted && bytes > LIMIT && bytes <= LIMIT + token,
        "{bytes} Bytes"
    );
    let body = document.body(document.root()).expect("body");
    assert!(document.first_child(body).is_some());
    // Eine gewöhnliche Seite bleibt weit darunter.
    let mut parser = DocumentParser::new(
        "<!doctype html><p>a<b>b</b>c".chars().map(CodePoint::from),
        SCRIPTED,
    );
    parser.limit_bytes(LIMIT);
    let mut document = Document::new();
    assert_eq!(parser.resume(&mut document), Pause::Finished);
    assert!(!parser.is_aborted());
}

#[test]
fn written_markup_comes_back_in_pieces_of_max_nodes() {
    const FORMATTING: usize = 300;
    let input = reconstructing(200, FORMATTING, 0);
    let write = |max: usize| {
        let mut document = Document::new();
        let mut parser = DocumentParser::script_created(SCRIPTED);
        parser.write(input.chars().map(CodePoint::from));
        let token = (FORMATTING as u64 + 2) * formatting_bytes(0);
        let bound = u64::try_from(max)
            .unwrap_or(u64::MAX)
            .saturating_mul(NODE_BYTES)
            .saturating_add(token);
        let mut calls = 0usize;
        loop {
            let before = document.len();
            let written = parser.resume_to_insertion_point(&mut document, max);
            calls += 1;
            let bytes = document.measure_created(before).bytes();
            assert!(bytes <= bound, "Aufruf {calls}: {bytes} Bytes");
            match written {
                Written::More => {}
                Written::InsertionPoint => break,
                other => panic!("{other:?}"),
            }
        }
        (serialize(&document, document.root()), calls)
    };
    let (pieces, calls) = write(64);
    let (whole, once) = write(usize::MAX);
    assert_eq!(once, 1);
    assert!(pieces == whole, "Stücke ergeben einen anderen Baum");
    // Jedes `x` legt mehr an als 64 Knoten ohne Text; danach hält der
    // Parser an, nicht erst nach 64 Zeichen.
    assert!(calls > 200, "{calls} Aufrufe");
}

#[test]
fn fragment_parser_counts_copied_attributes() {
    const FORMATTING: usize = 10;
    const TITLE: usize = 10_000;
    let input = reconstructing(20, FORMATTING, TITLE);
    let options = Options {
        scripting: ScriptingMode::Inert,
        collect_errors: false,
    };
    let mut document = Document::new();
    let context = context_element(&mut document, "div");
    let mut parser = FragmentParser::new(
        &mut document,
        context,
        input.chars().map(CodePoint::from),
        options,
    )
    .expect("Kontextelement");
    // Ein Token legt höchstens alle `b` samt Attributen und einen Text an.
    let token = (FORMATTING as u64 + 2) * formatting_bytes(TITLE);
    let mut calls = 0usize;
    loop {
        let before = document.len();
        let done = parser.resume(&mut document, 64);
        calls += 1;
        let bytes = document.measure_created(before).bytes();
        assert!(
            bytes <= 64 * NODE_BYTES + token,
            "Aufruf {calls}: {bytes} Bytes"
        );
        if done {
            break;
        }
    }
}

#[test]
fn body_tags_see_attributes_changed_between_runs() {
    let input = "<body a=1 b=1><body c=1><script></script><body a=2 d=2 e=2 x:y=2>";
    let mut parser = DocumentParser::new(input.chars().map(CodePoint::from), SCRIPTED);
    let mut document = Document::new();
    let Pause::Script(_) = parser.resume(&mut document) else {
        panic!("Pause am Skript erwartet");
    };
    // Was ein Skript an `body` ändert, gilt für das nächste `<body>`: `a`
    // fehlt wieder, `d` und `x:y` (mit Präfix) sind schon da.
    let body = document.body(document.root()).expect("body");
    let names = |document: &Document| -> Vec<String> {
        document
            .attributes(body)
            .iter()
            .map(|attribute| {
                let prefix = attribute
                    .prefix
                    .as_ref()
                    .map(|prefix| format!("{}:", prefix.to_string_lossy()))
                    .unwrap_or_default();
                format!(
                    "{prefix}{}={}",
                    attribute.local_name.to_string_lossy(),
                    attribute.value.to_string_lossy()
                )
            })
            .collect()
    };
    assert_eq!(names(&document), ["a=1", "b=1", "c=1"]);
    document.remove_attribute_at(body, 0);
    document.append_attribute(body, mb_dom::Attribute::new("d".into(), "9".into()));
    document.append_attribute(
        body,
        mb_dom::Attribute {
            namespace: Some(Namespace::XLink),
            prefix: Some("x".into()),
            local_name: "y".into(),
            value: "9".into(),
        },
    );
    assert_eq!(parser.resume(&mut document), Pause::Finished);
    assert_eq!(
        names(&document),
        ["b=1", "c=1", "d=9", "x:y=9", "a=2", "e=2"]
    );
}

/// Parst `input` mit der Arbeitsgrenze `base` plus `per_char` je Zeichen;
/// gibt das Dokument, ob der Parser abbrach, die gezählte Arbeit und die
/// gelesenen Zeichen zurück.
fn parse_with_work_limit(input: &str, base: u64, per_char: u64) -> (Document, bool, u64, u64) {
    let mut parser = DocumentParser::new(input.chars().map(CodePoint::from), SCRIPTED);
    parser.builder.work_base = base;
    parser.builder.work_per_char = per_char;
    let mut document = Document::new();
    assert_eq!(parser.resume(&mut document), Pause::Finished);
    let read = u64::try_from(parser.builder.tokenizer.position()).expect("klein");
    let work = parser.builder.work.get();
    (document, parser.is_aborted(), work, read)
}

/// Tiefe Stapel offener Elemente: Die Zählungen beantworten, ob ein
/// Element eines Namens offen ist, ohne Suche, und neue Knoten kommen ohne
/// Weg zu den Vorfahren in den Baum. So bleibt die Arbeit je Element klein.
#[test]
fn deep_stacks_need_no_searches() {
    const DEPTH: usize = 3_000;
    let tails = [
        "</p>", "<br>", "<li>", "<dd>", "<body>", "</x>", "</div>", "x<i></i>", "<p></p>",
    ];
    for tail in tails {
        for open in ["<div>", "<span>"] {
            let input = open.repeat(DEPTH) + &tail.repeat(DEPTH);
            let (document, aborted, work, _) = parse_with_work_limit(&input, u64::MAX, 0);
            let nodes = u64::try_from(document.len()).expect("klein");
            assert!(
                !aborted && work <= 4 * nodes,
                "{open}…{tail}: {work} Schritte für {nodes} Knoten"
            );
        }
    }
}

/// Ob das Dokument das `p` vom Ende der Eingabe hat.
fn has_end(document: &Document) -> bool {
    document
        .element_by_id(document.root(), &DomString::from("ende"), &mut |_| true)
        .flatten()
        .is_some()
}

/// Was trotzdem sucht, zählt gegen die Arbeitsgrenze; darüber verwirft der
/// Parser den Rest und endet wie am Dateiende.
#[test]
fn the_parser_ends_at_its_work_limit() {
    const BASE: u64 = 200_000;
    const DEPTH: usize = 2_000;
    let cases = [
        // Suchen im Stapel: Das `p` liegt hinter einem `button`.
        ("<p><button>".to_string() + &"<div>".repeat(DEPTH), "</p>"),
        // Die Adoption Agency verschiebt immer wieder.
        ("<b>".to_string() + &"<div>".repeat(DEPTH), "</b>"),
        // Wege durch den Baum: Jedes `option` sucht ein `select` darüber.
        ("<div>".repeat(DEPTH), "<option>"),
        // Fremdinhalt sucht ein End-Tag bis zum HTML-Element darunter.
        ("<svg>".to_string() + &"<g>".repeat(DEPTH), "</x>"),
    ];
    for (start, tail) in cases {
        let input = start.clone() + &tail.repeat(DEPTH) + "<p id=ende>";
        // Ohne Grenze wächst die Arbeit mit dem Quadrat der Tiefe.
        let (whole, aborted, work, _) = parse_with_work_limit(&input, u64::MAX, 0);
        assert!(
            !aborted && work > 4 * BASE,
            "{tail}: {work} Schritte ohne Grenze"
        );
        assert!(has_end(&whole));
        // Mit ihr endet der Parser kurz nach der Grenze. Ein Token kostet
        // höchstens einige Wege durch Stapel und Baum, beim End-Tag eines
        // Formatierungselements bis zu acht Runden der Adoption Agency.
        let (document, aborted, work, read) = parse_with_work_limit(&input, BASE, 1);
        let allowed = BASE + read;
        let token = 128 * (DEPTH as u64 + 8);
        assert!(
            aborted && work > allowed && work <= allowed + token,
            "{tail}: {work} Schritte, erlaubt {allowed}"
        );
        assert!(read < input.chars().count() as u64);
        assert!(!has_end(&document));
        let body = document.body(document.root()).expect("body");
        assert!(document.first_child(body).is_some());
    }
}

/// Ein `select` mit vielen Optionen: Die Auswahl geht beim Einfügen nicht
/// jedes Mal alle Optionen durch. Mit viermal so vielen Optionen ist die
/// Arbeit etwa viermal so groß, nicht sechzehnmal.
#[test]
fn many_options_need_no_searches() {
    for option in [
        "<option>",
        "<option selected>",
        "<option disabled>",
        "<optgroup><option>x",
    ] {
        let work = |count: usize| {
            let input = "<select>".to_string() + &option.repeat(count);
            let (_, aborted, work, _) = parse_with_work_limit(&input, u64::MAX, 0);
            assert!(!aborted);
            work
        };
        let (small, large) = (work(1_000), work(4_000));
        assert!(large <= 5 * small, "{option}: {small} und {large} Schritte");
    }
}

#[test]
fn the_parser_pauses_where_frames_connect() {
    let options = Options {
        scripting: ScriptingMode::Normal,
        collect_errors: false,
    };
    let input = "<!DOCTYPE html><body><iframe></iframe><p id=later></p><b><iframe></iframe></b>x";
    let mut parser = DocumentParser::new(input.chars().map(CodePoint::from), options);
    parser.pause_at_connections();
    let mut document = Document::new();
    let mut seen = Vec::new();
    loop {
        match parser.resume(&mut document) {
            Pause::Connected => {
                // Das Markup nach dem `iframe` ist noch nicht im Dokument.
                let frames = document.take_post_connection();
                let mut later = false;
                let mut node = Some(document.root());
                while let Some(current) = node {
                    later |= document
                        .element(current)
                        .is_some_and(|element| element.local_name == "p");
                    node = document.following(current, document.root());
                }
                seen.push(format!("{} {later}", frames.len()));
            }
            Pause::Finished => break,
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(seen, ["1 false", "1 true"]);

    // Ohne den Schalter sammelt das Dokument sie bis zum Ende.
    let mut parser = DocumentParser::new(input.chars().map(CodePoint::from), options);
    let mut document = Document::new();
    assert_eq!(parser.resume(&mut document), Pause::Finished);
    assert_eq!(document.take_post_connection().len(), 2);

    // Ebenso beim Schreiben: Erst das `iframe`, dann der Rest.
    let mut parser = DocumentParser::script_created(options);
    parser.pause_at_connections();
    let mut document = Document::new();
    parser.build_into(document.root());
    parser.write("<iframe></iframe><p>".chars().map(CodePoint::from));
    parser.close();
    assert_eq!(
        parser.resume_to_end(&mut document, 1024),
        Written::Connected
    );
    assert_eq!(document.take_post_connection().len(), 1);
    assert_eq!(parser.resume_to_end(&mut document, 1024), Written::Finished);
}

#[test]
fn iframe_srcdoc_documents_are_never_in_quirks_mode() {
    let options = Options {
        scripting: ScriptingMode::Disabled,
        collect_errors: true,
    };
    let legacy = "<!DOCTYPE html PUBLIC \"-//W3O//DTD W3 HTML 3.0//EN//\"><p>";
    let transitional = "<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.0 Transitional//EN\" \"\"><p>";
    // Die Parse-Fehler eines DOCTYPE bleiben; nur der fehlende entfällt.
    for (input, srcdoc, mode, errors) in [
        ("<p>", false, QuirksMode::Quirks, 1),
        ("<p>", true, QuirksMode::NoQuirks, 0),
        (legacy, false, QuirksMode::Quirks, 1),
        (legacy, true, QuirksMode::NoQuirks, 1),
        (transitional, false, QuirksMode::LimitedQuirks, 1),
        (transitional, true, QuirksMode::NoQuirks, 1),
    ] {
        let mut parser = DocumentParser::new(input.chars().map(CodePoint::from), options);
        if srcdoc {
            parser.iframe_srcdoc();
        }
        let mut document = Document::new();
        assert_eq!(parser.resume(&mut document), Pause::Finished);
        assert_eq!(
            document.quirks_mode(document.root()),
            mode,
            "{input} {srcdoc}"
        );
        assert_eq!(parser.take_errors().len(), errors, "{input} {srcdoc}");
    }
}

/// Die Elementkinder von `node` mit ihrem lokalen Namen.
fn element_names(document: &Document, node: NodeId) -> Vec<String> {
    document
        .children(node)
        .filter_map(|child| document.element(child))
        .map(|element| element.local_name.to_string_lossy())
        .collect()
}

#[test]
fn templates_with_shadowrootmode_attach_declarative_shadow_roots() {
    let options = Options {
        scripting: ScriptingMode::Disabled,
        collect_errors: false,
    };
    let input = "<body><div id=h><template shadowrootmode=OPEN shadowrootdelegatesfocus \
                 shadowrootserializable shadowrootslotassignment=Manual shadowrootclonable>\
                 <slot></slot><p><template shadowrootmode=closed><i></i></template></p>\
                 </template><span>x</span><template shadowrootmode=open><b></b></template>\
                 <template shadowrootmode=invalid></template></div>";
    let mut document = Document::new();
    parse_document(&mut document, input.chars().map(CodePoint::from), options);
    let body = document.body(document.root()).expect("body");
    let host = document.first_child(body).expect("div");
    // Das erste `template` ist der Shadow Root und steht nicht im Baum;
    // das zweite findet schon einen Host, das dritte keinen Modus.
    assert_eq!(
        element_names(&document, host),
        ["span", "template", "template"]
    );
    let shadow = document.shadow_root(host).expect("Shadow Root");
    let data = *document.shadow_root_data(shadow).expect("Daten");
    assert_eq!(data.mode, ShadowRootMode::Open);
    assert!(data.delegates_focus && data.serializable && data.clonable);
    assert!(data.declarative && data.available_to_element_internals);
    assert_eq!(data.slot_assignment, SlotAssignment::Manual);
    assert_eq!(element_names(&document, shadow), ["slot", "p"]);
    // Verschachtelt im Shadow Tree.
    let p = document.last_child(shadow).expect("p");
    let inner = document.shadow_root(p).expect("innerer Shadow Root");
    let inner_data = *document.shadow_root_data(inner).expect("Daten");
    assert_eq!(inner_data.mode, ShadowRootMode::Closed);
    assert!(!inner_data.serializable && !inner_data.clonable);
    assert_eq!(element_names(&document, inner), ["i"]);
    assert_eq!(document.children(p).count(), 0);
    // Das zweite `template` behält seinen Inhalt.
    let second = document.children(host).nth(1).expect("template");
    let contents = document.template_contents(second).expect("Inhalt");
    assert_eq!(element_names(&document, contents), ["b"]);
    // Ein Dokument ohne *allow declarative shadow roots*, etwa vom
    // `DOMParser`: lauter gewöhnliche `template`.
    let mut document = Document::new();
    let other = document.create_document(true, mb_dom::ContentType::TextHtml, false);
    let mut parser = DocumentParser::script_created(options);
    parser.build_into(other);
    parser.write(input.chars().map(CodePoint::from));
    parser.close();
    assert_eq!(
        parser.resume_to_end(&mut document, usize::MAX),
        Written::Finished
    );
    let host = document
        .first_child(document.body(other).expect("body"))
        .expect("div");
    assert_eq!(document.shadow_root(host), None);
    assert_eq!(
        element_names(&document, host),
        ["template", "span", "template", "template"]
    );
}

#[test]
fn definitions_with_disable_shadow_keep_their_templates() {
    let options = Options {
        scripting: ScriptingMode::Disabled,
        collect_errors: false,
    };
    let input = "<body><x-h><template shadowrootmode=open><b></b></template></x-h>\
                 <p is=x-p><template shadowrootmode=open><i></i></template></p>\
                 <x-o><template shadowrootmode=open><u></u></template></x-o>";
    let mut document = Document::new();
    let root = document.root();
    let name = |text: &str| DomString::from(text);
    document.add_custom_element_definition(root, name("x-h"), name("x-h"));
    document.add_custom_element_definition(root, name("x-p"), name("p"));
    document.add_custom_element_definition(root, name("x-o"), name("x-o"));
    document.disable_custom_element_shadow(root, &name("x-h"));
    document.disable_custom_element_shadow(root, &name("x-p"));
    parse_document(&mut document, input.chars().map(CodePoint::from), options);
    let body = document.body(root).expect("body");
    let hosts: Vec<NodeId> = document.children(body).collect();
    // Bei *disable shadow* bleibt das `template` ein gewöhnliches; sonst
    // wird es der Shadow Root.
    for (index, kept) in [(0, true), (1, true), (2, false)] {
        let host = *hosts.get(index).expect("Host");
        assert_eq!(document.shadow_root(host).is_none(), kept, "{index}");
        let names = element_names(&document, host);
        if kept {
            assert_eq!(names, ["template"], "{index}");
        } else {
            assert_eq!(names, Vec::<String>::new(), "{index}");
        }
    }
}

/// *already started*, *parser-inserted* und *force async* der `script`
/// unter `parent`.
fn script_flags(document: &Document, parent: NodeId) -> Vec<(bool, bool, bool)> {
    document
        .children(parent)
        .filter_map(|child| document.script_flags(child))
        .map(|flags: ScriptFlags| {
            (
                flags.already_started,
                flags.parser_inserted,
                flags.force_async,
            )
        })
        .collect()
}

#[test]
fn fragment_scripts_stay_unstarted_only_for_the_context_document() {
    let input = "<script>a</script><script async>b</script><script>c";
    // Gestartet, außer mit `runScripts`; dann ohne Parser und ohne `async`
    // mit *force async*. Das letzte hat kein End-Tag und gilt immer als
    // gestartet, ohne Parser.
    let cases = [
        (
            ScriptingMode::Inert,
            [
                (true, true, false),
                (true, true, false),
                (true, false, false),
            ],
        ),
        (
            ScriptingMode::Fragment,
            [
                (false, false, true),
                (false, false, false),
                (true, false, false),
            ],
        ),
    ];
    for (scripting, expected) in cases {
        let options = Options {
            scripting,
            collect_errors: false,
        };
        let mut document = Document::new();
        let context = context_element(&mut document, "div");
        let (fragment, _) = parse_fragment(
            &mut document,
            context,
            input.chars().map(CodePoint::from),
            options,
        )
        .expect("Kontextelement");
        assert_eq!(script_flags(&document, fragment), expected, "{scripting:?}");
    }
    // Im Dokument behält ein `script` ohne End-Tag seinen Parser.
    let options = Options {
        scripting: ScriptingMode::Normal,
        collect_errors: false,
    };
    let mut document = Document::new();
    parse_document(
        &mut document,
        "<head><script>x".chars().map(CodePoint::from),
        options,
    );
    let head = document.head(document.root()).expect("head");
    assert_eq!(script_flags(&document, head), [(true, true, false)]);
}

#[test]
fn the_fragment_parser_attaches_shadow_roots_only_when_allowed() {
    let options = Options {
        scripting: ScriptingMode::Inert,
        collect_errors: false,
    };
    let input = "<template shadowrootmode=open><b></b></template>\
                 <div><template shadowrootmode=open><i></i></template></div>";
    for allowed in [false, true] {
        let mut document = Document::new();
        let context = context_element(&mut document, "div");
        let mut parser = FragmentParser::new(
            &mut document,
            context,
            input.chars().map(CodePoint::from),
            options,
        )
        .expect("Kontextelement");
        if allowed {
            parser.allow_declarative_shadow_roots();
        }
        assert!(parser.resume(&mut document, usize::MAX));
        let fragment = parser.fragment();
        // Ein `template` ganz oben hängt nie etwas an den Kontext.
        assert_eq!(element_names(&document, fragment), ["template", "div"]);
        assert_eq!(document.shadow_root(context), None);
        let div = document.last_child(fragment).expect("div");
        match document.shadow_root(div) {
            Some(shadow) => {
                assert!(allowed);
                assert_eq!(element_names(&document, shadow), ["i"]);
                assert_eq!(document.children(div).count(), 0);
            }
            None => {
                assert!(!allowed);
                assert_eq!(element_names(&document, div), ["template"]);
            }
        }
    }
}

#[test]
fn the_is_attribute_becomes_the_is_value() {
    let options = Options {
        scripting: ScriptingMode::Disabled,
        collect_errors: false,
    };
    let input = "<body><p is=x-p></p><x-a is=x-b></x-a><b></b><svg is=x-s></svg>";
    let mut document = Document::new();
    parse_document(&mut document, input.chars().map(CodePoint::from), options);
    let html = document.first_child(document.root()).expect("html");
    let body = document.last_child(html).expect("body");
    let found: Vec<(String, Option<String>, Option<CustomElementState>)> = document
        .children(body)
        .map(|child| {
            (
                document
                    .element(child)
                    .map(|element| element.local_name.to_string_lossy())
                    .unwrap_or_default(),
                document.is_value(child).map(DomString::to_string_lossy),
                document.custom_element_state(child),
            )
        })
        .collect();
    let state =
        |name: &str, is: Option<&str>, state| (name.to_owned(), is.map(str::to_owned), Some(state));
    assert_eq!(
        found,
        [
            state("p", Some("x-p"), CustomElementState::Undefined),
            state("x-a", Some("x-b"), CustomElementState::Undefined),
            state("b", None, CustomElementState::Uncustomized),
            // Außerhalb von HTML bleibt es beim *is value*.
            state("svg", Some("x-s"), CustomElementState::Uncustomized),
        ]
    );
}

/// Ein Dokument, dessen Registry `x-a` und `x-b` (für `b`) definiert.
fn document_with_definitions() -> Document {
    let mut document = Document::new();
    let root = document.root();
    document.add_custom_element_definition(root, DomString::from("x-a"), DomString::from("x-a"));
    document.add_custom_element_definition(root, DomString::from("x-b"), DomString::from("b"));
    document
}

/// Ob im Baum unter `root` schon ein Element namens `name` steht.
fn has_element(document: &Document, root: NodeId, name: &str) -> bool {
    let mut node = Some(root);
    while let Some(current) = node {
        if document
            .element(current)
            .is_some_and(|element| element.local_name == *name)
        {
            return true;
        }
        node = document.following(current, root);
    }
    false
}

#[test]
fn custom_elements_with_a_definition_wait_for_the_caller() {
    let options = Options {
        scripting: ScriptingMode::Normal,
        collect_errors: false,
    };
    let input = "<!DOCTYPE html><body><p>a<x-a id=one class=c>b</x-a>c</p>\
                 <b is=x-b>d</b><x-z></x-z><i is=x-b></i>";
    let mut parser = DocumentParser::new(input.chars().map(CodePoint::from), options);
    parser.pause_at_connections();
    let mut document = document_with_definitions();
    let root = document.root();
    let mut seen = Vec::new();
    loop {
        match parser.resume(&mut document) {
            Pause::Connected => {
                while let Some(pending) = parser.pending_custom_element().cloned() {
                    assert_eq!((pending.document, pending.parser_document), (root, root));
                    let attributes: Vec<String> = pending
                        .attributes
                        .iter()
                        .map(|attribute| {
                            format!(
                                "{}={}",
                                attribute.local_name.to_string_lossy(),
                                attribute.value.to_string_lossy()
                            )
                        })
                        .collect();
                    // Das Markup danach ist noch nicht im Dokument.
                    seen.push(format!(
                        "{} {:?} {} {}",
                        pending.local_name.to_string_lossy(),
                        pending.is.as_ref().map(DomString::to_string_lossy),
                        attributes.join(" "),
                        has_element(&document, root, "x-z")
                    ));
                    // Wie der Aufrufer: das Element, dann seine Attribute.
                    let element = document.create_element(
                        Some(Namespace::Html),
                        pending.local_name.clone(),
                        Vec::new(),
                    );
                    for attribute in pending.attributes {
                        document.append_attribute(element, attribute);
                    }
                    parser.place_custom_element(&mut document, Some(element));
                }
            }
            Pause::Finished => break,
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(
        seen,
        [
            "x-a None id=one class=c false",
            "b Some(\"x-b\") is=x-b false",
        ]
    );
    assert_eq!(
        serialize(&document, root),
        "| <!DOCTYPE html>\n\
         | <html>\n\
         |   <head>\n\
         |   <body>\n\
         |     <p>\n\
         |       \"a\"\n\
         |       <x-a>\n\
         |         class=\"c\"\n\
         |         id=\"one\"\n\
         |         \"b\"\n\
         |       \"c\"\n\
         |     <b>\n\
         |       is=\"x-b\"\n\
         |       \"d\"\n\
         |     <x-z>\n\
         |     <i>\n\
         |       is=\"x-b\""
    );

    // Ohne den Schalter legt der Parser alles selbst an.
    let mut parser = DocumentParser::new(input.chars().map(CodePoint::from), options);
    let mut document = document_with_definitions();
    assert_eq!(parser.resume(&mut document), Pause::Finished);
    assert!(has_element(&document, document.root(), "x-a"));
}

#[test]
fn placed_custom_elements_take_over_the_place_of_the_placeholder() {
    let options = Options {
        scripting: ScriptingMode::Normal,
        collect_errors: false,
    };
    // Das zweite `b` entsteht beim Wiederherstellen der
    // Formatierungselemente, sein Text zuerst im Platzhalter; das Ende von
    // `b` findet danach das eingesetzte Element. `x-a` setzt der Aufrufer
    // nicht ein, dann kommt der Platzhalter mit den Attributen.
    let input = "<!DOCTYPE html><body><p><b is=x-b id=l>1</p>2</b>3<x-a id=n>4</x-a>";
    let mut parser = DocumentParser::new(input.chars().map(CodePoint::from), options);
    parser.pause_at_connections();
    let mut document = document_with_definitions();
    let root = document.root();
    let mut placed = Vec::new();
    loop {
        match parser.resume(&mut document) {
            Pause::Connected => {
                while let Some(pending) = parser.pending_custom_element().cloned() {
                    if pending.local_name == "x-a" {
                        parser.place_custom_element(&mut document, None);
                        continue;
                    }
                    let element = document.create_element(
                        Some(Namespace::Html),
                        pending.local_name.clone(),
                        Vec::new(),
                    );
                    for attribute in pending.attributes {
                        document.append_attribute(element, attribute);
                    }
                    placed.push(element);
                    parser.place_custom_element(&mut document, Some(element));
                }
            }
            Pause::Finished => break,
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(placed.len(), 2);
    assert_eq!(
        serialize(&document, root),
        "| <!DOCTYPE html>\n\
         | <html>\n\
         |   <head>\n\
         |   <body>\n\
         |     <p>\n\
         |       <b>\n\
         |         id=\"l\"\n\
         |         is=\"x-b\"\n\
         |         \"1\"\n\
         |     <b>\n\
         |       id=\"l\"\n\
         |       is=\"x-b\"\n\
         |       \"2\"\n\
         |     \"3\"\n\
         |     <x-a>\n\
         |       id=\"n\"\n\
         |       \"4\""
    );
    for element in placed {
        assert!(document.parent(element).is_some());
    }

    // Beim Schreiben ebenso; setzt der Aufrufer nichts ein, tut es der
    // Parser, bevor er weiterparst.
    let mut parser = DocumentParser::script_created(options);
    parser.pause_at_connections();
    let mut document = document_with_definitions();
    let root = document.root();
    parser.build_into(root);
    parser.write("<x-a id=w>w</x-a><p>".chars().map(CodePoint::from));
    parser.close();
    assert_eq!(
        parser.resume_to_end(&mut document, 1024),
        Written::Connected
    );
    let pending = parser.pending_custom_element().cloned().expect("x-a");
    assert_eq!(pending.local_name, "x-a");
    assert_eq!(parser.resume_to_end(&mut document, 1024), Written::Finished);
    assert!(parser.pending_custom_element().is_none());
    assert_eq!(
        serialize(&document, root),
        "| <html>\n\
         |   <head>\n\
         |   <body>\n\
         |     <x-a>\n\
         |       id=\"w\"\n\
         |       \"w\"\n\
         |     <p>"
    );
}

#[test]
fn fragment_parsing_makes_new_elements_upgrade_candidates() {
    let options = Options {
        scripting: ScriptingMode::Inert,
        collect_errors: false,
    };
    let mut document = document_with_definitions();
    let context =
        document.create_element(Some(Namespace::Html), DomString::from("div"), Vec::new());
    let input = "<x-a></x-a><b is=x-b></b><i></i><x-z></x-z>";
    // Ohne Definitionen auf der Seite merkt sich das Dokument nichts.
    parse_fragment(
        &mut document,
        context,
        input.chars().map(CodePoint::from),
        options,
    )
    .expect("Fragment");
    assert!(document.take_custom_element_candidates().is_empty());
    document.watch_custom_elements();
    parse_fragment(
        &mut document,
        context,
        input.chars().map(CodePoint::from),
        options,
    )
    .expect("Fragment");
    let names: Vec<String> = document
        .take_custom_element_candidates()
        .into_iter()
        .filter_map(|node| document.element(node))
        .map(|element| element.local_name.to_string_lossy())
        .collect();
    // Jedes *undefined* Element, ob mit Definition oder nicht; die sucht
    // erst mb-web.
    assert_eq!(names, ["x-a", "b", "x-z"]);
}
