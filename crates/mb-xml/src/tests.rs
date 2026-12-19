use mb_base::DomString;
use mb_dom::{Namespace, NodeId, NodeKind};

use super::*;

fn parse_text(text: &str) -> Parsed {
    parse(text.as_bytes(), &Options::default())
}

fn well_formed(text: &str) -> Document {
    let parsed = parse_text(text);
    assert_eq!(parsed.error, None, "{text}");
    parsed.document
}

fn root_element(document: &Document) -> NodeId {
    document
        .children(document.root())
        .find(|&child| document.kind(child) == Some(NodeKind::Element))
        .expect("Wurzelelement")
}

fn children(document: &Document, node: NodeId) -> Vec<NodeId> {
    document.children(node).collect()
}

fn data(document: &Document, node: NodeId) -> String {
    document
        .data(node)
        .map(DomString::to_string_lossy)
        .unwrap_or_default()
}

fn attribute_value(document: &Document, node: NodeId, name: &str) -> Option<String> {
    document
        .element(node)?
        .attribute(name)
        .map(DomString::to_string_lossy)
}

const XHTML_STRICT: &str = r#"<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.0 Strict//EN" "http://www.w3.org/TR/xhtml1/DTD/xhtml1-strict.dtd">"#;

#[test]
fn namespaces_in_the_dom() {
    let document = well_formed(concat!(
        r#"<html xmlns="http://www.w3.org/1999/xhtml"><body>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink">"#,
        r#"<a xlink:href="&#x23;x" xml:lang="de"/><e:x xmlns:e="urn:example" e:y="1"/>"#,
        "</svg></body></html>"
    ));
    assert!(!document.is_html_document(document.root()));
    let html = root_element(&document);
    assert!(document.element(html).is_some_and(|e| e.is_html("html")));
    let body = document.first_child(html).expect("body");
    let svg = document.first_child(body).expect("svg");
    let svg_element = document.element(svg).expect("Element");
    assert!(svg_element.is(Namespace::Svg, "svg"));
    let declarations: Vec<(Option<Namespace>, Option<String>, String)> = svg_element
        .attributes
        .iter()
        .map(|a| {
            (
                a.namespace,
                a.prefix.as_ref().map(DomString::to_string_lossy),
                a.local_name.to_string_lossy(),
            )
        })
        .collect();
    assert_eq!(
        declarations,
        [
            (Some(Namespace::Xmlns), None, "xmlns".to_owned()),
            (
                Some(Namespace::Xmlns),
                Some("xmlns".to_owned()),
                "xlink".to_owned()
            ),
        ]
    );
    let [a, x] = children(&document, svg)[..] else {
        panic!("zwei Kinder erwartet");
    };
    let a = document.element(a).expect("Element");
    assert!(a.is(Namespace::Svg, "a"));
    let namespaces: Vec<(Option<Namespace>, String, String)> = a
        .attributes
        .iter()
        .map(|a| {
            (
                a.namespace,
                a.local_name.to_string_lossy(),
                a.value.to_string_lossy(),
            )
        })
        .collect();
    assert_eq!(
        namespaces,
        [
            (Some(Namespace::XLink), "href".to_owned(), "#x".to_owned()),
            (Some(Namespace::Xml), "lang".to_owned(), "de".to_owned()),
        ]
    );
    let x = document.element(x).expect("Element");
    let other = x.namespace.expect("Namensraum");
    assert_eq!(document.namespace_url(other), Some("urn:example"));
    assert_eq!(
        x.prefix.as_ref().map(DomString::to_string_lossy).as_deref(),
        Some("e")
    );
    assert_eq!(x.attributes.get(1).and_then(|a| a.namespace), Some(other));
}

#[test]
fn without_namespaces() {
    let parsed = parse(
        b"<a:b xmlns:a='urn:a' a:c='1'/>",
        &Options { namespaces: false },
    );
    assert_eq!(parsed.error, None);
    let document = parsed.document;
    let element = document.element(root_element(&document)).expect("Element");
    assert_eq!(element.namespace, None);
    assert_eq!(element.local_name, "a:b");
    assert!(element.attributes.iter().all(|a| a.namespace.is_none()));
    // Mit Namensräumen ist ein nicht deklariertes Präfix ein Fehler.
    assert!(parse_text("<a:b/>").error.is_some());
}

#[test]
fn template_contents() {
    let document = well_formed(
        r#"<html xmlns="http://www.w3.org/1999/xhtml"><template><p>x</p></template></html>"#,
    );
    let html = root_element(&document);
    let template = document.first_child(html).expect("template");
    assert_eq!(document.first_child(template), None);
    let contents = document.template_contents(template).expect("Inhalt");
    let p = document.first_child(contents).expect("p");
    assert!(document.element(p).is_some_and(|e| e.is_html("p")));
}

#[test]
fn html_entities_for_xhtml() {
    let document = well_formed(&format!(
        "{XHTML_STRICT}<p a='x&Tab;y'>&nbsp;&amp;&lt;&Tab;</p>"
    ));
    let p = root_element(&document);
    assert_eq!(attribute_value(&document, p, "a").as_deref(), Some("x y"));
    let text = document.first_child(p).expect("Text");
    assert_eq!(data(&document, text), "\u{A0}&<\t");
    // Ohne den öffentlichen Bezeichner gibt es die Entitäten nicht.
    assert!(parse_text("<p>&nbsp;</p>").error.is_some());
    // Mit standalone="yes" zählen sie nicht als deklariert.
    let standalone = format!("<?xml version='1.0' standalone='yes'?>{XHTML_STRICT}<p>&nbsp;</p>");
    assert!(parse_text(&standalone).error.is_some());
    // Der interne Teil geht vor.
    let document = well_formed(&format!(
        "{}[<!ENTITY nbsp 'eigen'>]><p>&nbsp;</p>",
        XHTML_STRICT.trim_end_matches('>')
    ));
    let p = root_element(&document);
    assert_eq!(
        data(&document, document.first_child(p).expect("Text")),
        "eigen"
    );
}

#[test]
fn doctype_and_nodes_outside_the_root() {
    let document = well_formed(&format!(
        "<?xml version='1.0'?>\n<!--a-->\n{XHTML_STRICT}\n<?b c?>\n<p/>\n<!--d-->\n"
    ));
    let kinds: Vec<Option<NodeKind>> = document
        .children(document.root())
        .map(|child| document.kind(child))
        .collect();
    assert_eq!(
        kinds,
        [
            Some(NodeKind::Comment),
            Some(NodeKind::DocumentType),
            Some(NodeKind::ProcessingInstruction),
            Some(NodeKind::Element),
            Some(NodeKind::Comment),
        ]
    );
    let doctype = document
        .children(document.root())
        .find_map(|child| document.doctype(child))
        .expect("Doctype");
    assert_eq!(doctype.name, "html");
    assert_eq!(doctype.public_id, "-//W3C//DTD XHTML 1.0 Strict//EN");
    assert_eq!(
        doctype.system_id,
        "http://www.w3.org/TR/xhtml1/DTD/xhtml1-strict.dtd"
    );
}

#[test]
fn text_cdata_and_entities() {
    let document = well_formed(
        "<!DOCTYPE a [<!ENTITY e 'b<i>c</i>d'><!ENTITY f 'x&e;y'>]>\
         <a>1&f;2<![CDATA[<&>]]>3<?p  q ?></a>",
    );
    let a = root_element(&document);
    let kinds: Vec<(Option<NodeKind>, String)> = document
        .children(a)
        .map(|child| (document.kind(child), data(&document, child)))
        .collect();
    assert_eq!(
        kinds,
        [
            (Some(NodeKind::Text), "1xb".to_owned()),
            (Some(NodeKind::Element), String::new()),
            (Some(NodeKind::Text), "dy2".to_owned()),
            (Some(NodeKind::CdataSection), "<&>".to_owned()),
            (Some(NodeKind::Text), "3".to_owned()),
            (Some(NodeKind::ProcessingInstruction), "q ".to_owned()),
        ]
    );
}

#[test]
fn attribute_defaults_and_normalization() {
    let document = well_formed(
        "<!DOCTYPE a [<!ATTLIST a b NMTOKENS ' x  y ' c CDATA 'd&#9;e' f CDATA #IMPLIED>\
         <!ENTITY t '&#9;'>]><a b='  p&#32;  q ' g='1&t;2&#9;3'/>",
    );
    let a = root_element(&document);
    assert_eq!(attribute_value(&document, a, "b").as_deref(), Some("p q"));
    assert_eq!(attribute_value(&document, a, "c").as_deref(), Some("d\te"));
    assert_eq!(attribute_value(&document, a, "f"), None);
    // Leerraum aus dem Ersetzungstext wird zum Leerzeichen, ein
    // Zeichenverweis bleibt.
    assert_eq!(
        attribute_value(&document, a, "g").as_deref(),
        Some("1 2\t3")
    );
}

#[test]
fn unread_external_declarations() {
    // Mit externem Teil der DTD ist eine unbekannte Entität kein Fehler.
    let document = well_formed("<!DOCTYPE a SYSTEM 'a.dtd'><a>x&y;z</a>");
    let a = root_element(&document);
    assert_eq!(
        data(&document, document.first_child(a).expect("Text")),
        "xz"
    );
    // Nach einer ungelesenen Parameter-Entität gelten keine Deklarationen
    // von Attributlisten mehr.
    let document = well_formed(
        "<!DOCTYPE a [<!ATTLIST a b CDATA 'v'><!ENTITY % p SYSTEM 'p.dtd'>%p;\
         <!ATTLIST a c CDATA 'w'>]><a/>",
    );
    let a = root_element(&document);
    assert_eq!(attribute_value(&document, a, "b").as_deref(), Some("v"));
    assert_eq!(attribute_value(&document, a, "c"), None);
}

#[test]
fn error_position_and_partial_tree() {
    let parsed = parse_text("<a>text<b>\n  <c></a>");
    assert_eq!(
        parsed.error,
        Some(XmlError {
            line: 2,
            column: 10,
            message: "Endtag passt nicht zum Starttag",
        })
    );
    let document = parsed.document;
    let a = root_element(&document);
    let [text, b] = children(&document, a)[..] else {
        panic!("zwei Kinder erwartet");
    };
    assert_eq!(data(&document, text), "text");
    let c = children(&document, b).last().copied().expect("c");
    assert!(document.element(c).is_some_and(|e| e.local_name == "c"));
    // Ein unzulässiges Zeichen beendet das Dokument an seiner Stelle.
    let parsed = parse_text("<a>x\u{1}</a>");
    assert_eq!(
        parsed.error.map(|error| (error.column, error.message)),
        Some((5, "unzulässiges Zeichen"))
    );
}

#[test]
fn entity_expansion_is_limited() {
    let mut dtd = String::from("<!ENTITY a0 'xxxxxxxxxx'>");
    for level in 1..10 {
        let previous = format!("&a{};", level - 1);
        dtd.push_str(&format!("<!ENTITY a{level} '{}'>", previous.repeat(10)));
    }
    let parsed = parse_text(&format!("<!DOCTYPE r [{dtd}]><r>&a9;</r>"));
    assert_eq!(
        parsed.error.map(|error| error.message),
        Some("Entitäten setzen zu viel Text ein")
    );
    let parsed = parse_text("<!DOCTYPE r [<!ENTITY a '&b;'><!ENTITY b '&a;'>]><r>&a;</r>");
    assert_eq!(
        parsed.error.map(|error| error.message),
        Some("Entität verweist auf sich selbst")
    );
}

#[test]
fn deep_nesting() {
    let depth = 10_000;
    let text = format!("{}{}", "<a>".repeat(depth), "</a>".repeat(depth));
    let document = well_formed(&text);
    let mut node = root_element(&document);
    let mut count = 1;
    while let Some(child) = document.first_child(node) {
        node = child;
        count += 1;
    }
    assert_eq!(count, depth);
}

#[test]
fn encoding_is_reported() {
    let parsed = parse(
        b"<?xml version='1.0' encoding='iso-8859-1'?><a>\xE4</a>",
        &Options::default(),
    );
    assert_eq!(parsed.encoding, Some(mb_encoding::Encoding::Windows1252));
    let a = root_element(&parsed.document);
    assert_eq!(
        data(
            &parsed.document,
            parsed.document.first_child(a).expect("Text")
        ),
        "\u{E4}"
    );
    let parsed = parse(b"<a>\xFF</a>", &Options::default());
    assert_eq!(parsed.encoding, None);
    assert!(parsed.error.is_some());
}

/// Mit Byte-Order-Mark passt jede Bezeichnung für UTF-16 ohne
/// Bytereihenfolge, eine mit Bytereihenfolge nur, wenn sie stimmt.
#[test]
fn utf16_byte_order_and_declaration() {
    use mb_encoding::Encoding::{Utf16Be, Utf16Le};
    fn utf16(text: &str, encoding: mb_encoding::Encoding) -> Vec<u8> {
        std::iter::once(0xFEFF)
            .chain(text.encode_utf16())
            .flat_map(|unit| match encoding {
                Utf16Be => unit.to_be_bytes(),
                _ => unit.to_le_bytes(),
            })
            .collect()
    }
    for (encoding, label, fits) in [
        (Utf16Le, "UTF-16", true),
        (Utf16Be, "UTF-16", true),
        (Utf16Be, "ucs-2", true),
        (Utf16Le, "UTF-16LE", true),
        (Utf16Be, "unicodeFFFE", true),
        (Utf16Le, "UTF-16BE", false),
        (Utf16Be, "UTF-16LE", false),
        (Utf16Be, "unicodeFEFF", false),
    ] {
        let text = format!("<?xml version='1.0' encoding='{label}'?><a/>");
        let parsed = parse(&utf16(&text, encoding), &Options::default());
        if fits {
            assert_eq!(parsed.error, None, "{encoding:?}, {label}");
            assert_eq!(parsed.encoding, Some(encoding), "{label}");
        } else {
            assert!(parsed.error.is_some(), "{encoding:?}, {label}");
        }
    }
}

#[test]
fn names_for_processing_instructions() {
    let name = |text: &str| is_name(&text.encode_utf16().collect::<Vec<u16>>());
    for good in [
        "xml-stylesheet",
        "a",
        ":b",
        "_c.d-e",
        "é",
        "a\u{B7}",
        "\u{10000}x",
    ] {
        assert!(name(good), "{good}");
    }
    for bad in ["", "1a", "-a", "a b", "a?", "\u{B7}a", "a>"] {
        assert!(!name(bad), "{bad}");
    }
    // Einzelne Surrogate sind keine Zeichen.
    assert!(!is_name(&[0x61, 0xD800]));
    assert!(!is_name(&[0xDC00]));
}

#[test]
fn scripts_are_marked_as_parsed() {
    let parsed = parse(
        b"<html xmlns='http://www.w3.org/1999/xhtml'><script>1</script></html>",
        &Options::default(),
    );
    let mut document = parsed.document;
    let root = document.document_element(document.root()).expect("html");
    let script = document.first_child(root).expect("script");
    assert_eq!(
        document.script_flags(script),
        Some(mb_dom::ScriptFlags::PARSER_INSERTED)
    );
    assert!(document.take_post_connection().is_empty());
}

const XHTML: &str = "http://www.w3.org/1999/xhtml";

/// Liest `text` mit [`DocumentParser`] und Pausen an Skripten in ein neues
/// Dokument; vor jedem Fortsetzen ruft es `at_pause` mit der Pause.
fn parse_pausing(
    text: &str,
    mut at_pause: impl FnMut(&mut Document, Pause),
) -> (Document, Vec<Pause>, Option<XmlError>) {
    let mut parser = DocumentParser::new(text.as_bytes(), &Options::default());
    parser.pause_at_scripts();
    parser.pause_at_connections();
    let mut document = Document::new();
    let mut pauses = Vec::new();
    loop {
        let pause = parser.resume(&mut document);
        pauses.push(pause);
        if pause == Pause::Finished {
            break;
        }
        at_pause(&mut document, pause);
    }
    (document, pauses, parser.error())
}

fn local_names(document: &Document, node: NodeId) -> Vec<String> {
    document
        .children(node)
        .map(|child| match document.element(child) {
            Some(element) => element.local_name.to_string_lossy(),
            None => format!("#{}", data(document, child)),
        })
        .collect()
}

#[test]
fn parser_pauses_after_html_scripts() {
    let text = format!(
        "<html xmlns='{XHTML}'><script>a&amp;b</script><p/>\
         <script src='x'/><svg xmlns='http://www.w3.org/2000/svg'><script>c</script></svg>\
         <s:script xmlns:s='urn:x'>d</s:script></html><!--e-->"
    );
    let mut seen = Vec::new();
    let (document, pauses, error) = parse_pausing(&text, |document, pause| {
        let Pause::Script(script) = pause else {
            return;
        };
        let html = document.document_element(document.root()).expect("html");
        // Das Skript ist ganz gelesen, das Markup danach noch nicht.
        seen.push((
            document
                .text_content(script)
                .map(|text| text.to_string_lossy()),
            local_names(document, html),
        ));
    });
    assert_eq!(error, None);
    assert_eq!(pauses.len(), 3, "{pauses:?}");
    assert_eq!(
        seen,
        [
            (Some("a&b".to_owned()), vec!["script".to_owned()]),
            (
                Some(String::new()),
                vec!["script".to_owned(), "p".to_owned(), "script".to_owned()]
            ),
        ]
    );
    let html = document.document_element(document.root()).expect("html");
    assert_eq!(
        local_names(&document, html),
        ["script", "p", "script", "svg", "script"]
    );
    assert_eq!(local_names(&document, document.root()), ["html", "#e"]);
}

#[test]
fn script_as_root_element_pauses_before_the_epilog() {
    let text = format!("<script xmlns='{XHTML}'>1</script><!--nach-->");
    let mut comments = Vec::new();
    let (document, pauses, error) = parse_pausing(&text, |document, _| {
        comments.push(document.children(document.root()).count());
    });
    assert_eq!(error, None);
    assert!(matches!(
        pauses.as_slice(),
        [Pause::Script(_), Pause::Finished]
    ));
    assert_eq!(comments, [1]);
    assert_eq!(local_names(&document, document.root()), ["script", "#nach"]);
}

#[test]
fn scripts_may_change_the_tree_between_pauses() {
    let text = format!("<html xmlns='{XHTML}'><body><script/><p>x</p></body></html><?pi?>");
    let mut body = None;
    let (document, _, error) = parse_pausing(&text, |document, pause| {
        if !matches!(pause, Pause::Script(_)) {
            return;
        }
        // Das Skript nimmt das Wurzelelement heraus und setzt ein neues ein.
        let root = document.root();
        let html = document.document_element(root).expect("html");
        body = document.first_child(html);
        document.remove(html);
        let other =
            document.create_element(Some(Namespace::Html), DomString::from("div"), Vec::new());
        assert!(document.append(root, other).is_ok());
    });
    assert_eq!(error, None);
    // Der Parser baut im herausgenommenen Element weiter.
    let body = body.expect("body");
    assert_eq!(local_names(&document, body), ["script", "p"]);
    assert_eq!(local_names(&document, document.root()), ["div", "#"]);
}

#[test]
fn parser_pauses_when_frames_are_inserted() {
    let text = format!("<html xmlns='{XHTML}'><iframe/><p/></html>");
    let mut frames = Vec::new();
    let (_, pauses, error) = parse_pausing(&text, |document, pause| {
        if pause == Pause::Connected {
            let html = document.document_element(document.root()).expect("html");
            assert_eq!(local_names(document, html), ["iframe"]);
            frames.extend(document.take_post_connection());
        }
    });
    assert_eq!(error, None);
    assert_eq!(pauses, [Pause::Connected, Pause::Finished]);
    assert_eq!(frames.len(), 1);
}

#[test]
fn parser_builds_into_another_document() {
    let mut document = Document::new();
    let frame = document.create_document(false, mb_dom::ContentType::ApplicationXhtmlXml, false);
    let mut parser = DocumentParser::new(
        format!("<html xmlns='{XHTML}'><a/></html>").as_bytes(),
        &Options::default(),
    );
    parser.build_into(frame);
    assert_eq!(parser.resume(&mut document), Pause::Finished);
    assert_eq!(parser.error(), None);
    assert_eq!(parser.encoding(), Some(Encoding::Utf8));
    assert_eq!(document.children(document.root()).count(), 0);
    let html = document.document_element(frame).expect("html");
    assert_eq!(document.node_document(html), Some(frame));
    let a = document.first_child(html).expect("a");
    assert_eq!(document.node_document(a), Some(frame));
}

#[test]
fn resuming_without_pauses_builds_the_same_tree() {
    let texts = [
        format!(
            "<?xml version='1.0'?><!DOCTYPE html [<!ENTITY e '<b>&#38;amp;</b>'>]><html xmlns='{XHTML}'>&e;<script>1</script><![CDATA[x]]></html>"
        ),
        "<a><b></a>".to_owned(),
        "<a/><b/>".to_owned(),
        "".to_owned(),
    ];
    for text in texts {
        let parsed = parse(text.as_bytes(), &Options::default());
        let mut parser = DocumentParser::new(text.as_bytes(), &Options::default());
        let mut document = Document::new();
        assert_eq!(parser.resume(&mut document), Pause::Finished);
        assert_eq!(parser.error(), parsed.error, "{text}");
        let expected =
            serialize_children(&parsed.document, parsed.document.root(), false, &mut |_| {
                true
            });
        let built = serialize_children(&document, document.root(), false, &mut |_| true);
        assert_eq!(built, expected, "{text}");
    }
}

#[test]
fn undecodable_documents_stay_empty() {
    let mut parser = DocumentParser::new(
        b"<?xml version='1.0' encoding='x-unbekannt'?><a/>",
        &Options::default(),
    );
    let mut document = Document::new();
    assert_eq!(parser.resume(&mut document), Pause::Finished);
    assert_eq!(parser.encoding(), None);
    assert!(parser.error().is_some());
    assert_eq!(document.children(document.root()).count(), 0);
}

#[test]
fn byte_limit_ends_the_document() {
    let mut text = format!("<html xmlns='{XHTML}'>");
    for _ in 0..1000 {
        text.push_str("<p>Text</p>");
    }
    text.push_str("</html>");
    let read = |limit: u64| {
        let mut parser = DocumentParser::new(text.as_bytes(), &Options::default());
        parser.limit_bytes(limit);
        let mut document = Document::new();
        assert_eq!(parser.resume(&mut document), Pause::Finished);
        let html = document.document_element(document.root()).expect("html");
        (
            parser.error().map(|error| error.message),
            document.children(html).count(),
        )
    };
    assert_eq!(read(u64::MAX), (None, 1000));
    let (error, count) = read(20_000);
    assert_eq!(error, Some("das Dokument braucht zu viel Speicher"));
    assert!(count > 10 && count < 1000, "{count}");
    // Entitäten dürfen nicht mehr Text einsetzen, als in die Grenze passt.
    let bomb = "<!DOCTYPE a [<!ENTITY a 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa'>\
                <!ENTITY b '&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;'>\
                <!ENTITY c '&b;&b;&b;&b;&b;&b;&b;&b;&b;&b;&b;&b;&b;&b;&b;&b;'>]><a>&c;</a>";
    let mut parser = DocumentParser::new(bomb.as_bytes(), &Options::default());
    parser.limit_bytes(10_000);
    let mut document = Document::new();
    assert_eq!(parser.resume(&mut document), Pause::Finished);
    assert_eq!(
        parser.error().map(|error| error.message),
        Some("Entitäten setzen zu viel Text ein")
    );
    assert!(parse(bomb.as_bytes(), &Options::default()).error.is_none());
}

#[test]
fn byte_limit_counts_the_nodes_before_pauses_and_after_the_root() {
    let spaces = " ".repeat(100_000);
    let comments = "<!--x-->".repeat(10_000);
    let documents = [
        // Der Text kommt erst mit dem Endtag des Wurzelelements in den Baum.
        format!("<r>{spaces}</r>"),
        // Der Text des Skripts kommt direkt vor der Pause in den Baum.
        format!("<html xmlns='{XHTML}'><script>{spaces}</script></html>"),
        // Knoten im Epilog.
        format!("<r/>{comments}"),
    ];
    for text in &documents {
        let mut parser = DocumentParser::new(text.as_bytes(), &Options::default());
        parser.pause_at_scripts();
        parser.limit_bytes(2000);
        let mut document = Document::new();
        assert_eq!(parser.resume(&mut document), Pause::Finished, "{text:.40}");
        assert_eq!(
            parser.error().map(|error| error.message),
            Some("das Dokument braucht zu viel Speicher"),
            "{text:.40}"
        );
        let mut parser = DocumentParser::new(text.as_bytes(), &Options::default());
        parser.pause_at_scripts();
        let mut document = Document::new();
        while parser.resume(&mut document) != Pause::Finished {}
        assert!(parser.error().is_none(), "{text:.40}");
    }
}

#[test]
fn the_is_attribute_becomes_the_is_value() {
    let text = format!(
        "<html xmlns='{XHTML}'><p is='x-p'/><g xmlns='http://www.w3.org/2000/svg' is='x-g'/>\
         <p xmlns:a='urn:a' a:is='x-a'/></html>"
    );
    let document = well_formed(&text);
    let html = root_element(&document);
    let &[p, g, other] = children(&document, html).as_slice() else {
        panic!("drei Kinder erwartet");
    };
    assert_eq!(document.is_value(p), Some(&DomString::from("x-p")));
    assert_eq!(
        document.custom_element_state(p),
        Some(mb_dom::CustomElementState::Undefined)
    );
    // Den *is value* bekommt jedes Element, *undefined* wird nur eines aus
    // HTML.
    assert_eq!(document.is_value(g), Some(&DomString::from("x-g")));
    assert_eq!(
        document.custom_element_state(g),
        Some(mb_dom::CustomElementState::Uncustomized)
    );
    // Ein Attribut mit Präfix heißt nicht `is`.
    assert_eq!(document.is_value(other), None);
    assert_eq!(attribute_value(&document, p, "is").as_deref(), Some("x-p"));
}
