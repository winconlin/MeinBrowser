//! `DOMParser` und `XMLSerializer` (HTML, Abschnitt 8.5.1 und 8.5.2):
//!
//! ```webidl
//! [Exposed=Window]
//! interface DOMParser {
//!   constructor();
//!   [NewObject] Document parseFromString((TrustedHTML or DOMString) string, DOMParserSupportedType type);
//! };
//! enum DOMParserSupportedType {
//!   "text/html",
//!   "text/xml",
//!   "application/xml",
//!   "application/xhtml+xml",
//!   "image/svg+xml"
//! };
//!
//! [Exposed=Window]
//! interface XMLSerializer {
//!   constructor();
//!   DOMString serializeToString(Node root);
//! };
//!
//! partial interface Document {
//!   static Document parseHTMLUnsafe((TrustedHTML or DOMString) html, optional (ParseHTMLUnsafeOptions or TrustedHTMLParserOptions) options = {});
//! };
//! ```
//!
//! `parseFromString` legt ein neues Dokument im Speicher der Seite an, mit
//! dem *content type* aus `type` und der URL des Dokuments des Fensters.
//! HTML parst [`DocumentParser`] mit abgeschalteten Skripten in Stücken,
//! die er nach jedem Stück bezahlt; am Ende jedes `script` wird es wie im
//! Standard vorbereitet und so gestartet, läuft aber nicht. XML liest
//! [`mb_xml::parse_into`] am Stück und bezahlt danach, auch was Entitäten
//! eingesetzt haben. Ein Fehler lässt nur ein Element `parsererror` im
//! Namensraum von Mozilla übrig. Wie in Browsern (WPT
//! `DOMParser-parseFromString-xml-scripting-support-disabled.html`) gelten
//! auch die `script` aus XML als gestartet; der Standard lässt das offen
//! („none of this happens“). Das neue Dokument hat die Schnittstelle
//! `Document`, nicht `XMLDocument`, wie die WPT es erwarten.
//!
//! `Document.parseHTMLUnsafe()` (seit 22b) parst wie `parseFromString`
//! mit `text/html`, nur erlaubt das neue Dokument deklarative Shadow Roots
//! und behält die URL `about:blank`. Von `options` liest es wie
//! `setHTMLUnsafe()` keine Mitglieder (siehe `markup.rs`).
//!
//! Ohne Trusted Types ist `string` immer ein DOMString.

#![forbid(unsafe_code)]

use std::rc::Rc;

use mb_base::DomString;
use mb_dom::{ContentType, Document, NodeId, ScriptFlags};
use mb_html::{DocumentParser, Options, ScriptingMode, Written};
use mb_js::agent::{Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::heap::{Local, Scope};
use mb_js::platform::{Interface, create_platform_object_for, idl, this_object, throw_type_error};
use mb_xml::SerializeError;

use super::node::{finish_mutation, node_argument, wrap_option};
use super::{
    dom_string_value, entry, interface_object, measure, require_arguments, spend_nodes,
    spend_units, to_dom_string,
};
use crate::script::host::{WindowHost, window_host};
use crate::script::parser::charge_written_nodes;

/// So viele Zeichen oder neue Knoten parst der HTML-Parser am Stück, bevor
/// er bezahlt.
const CHUNK: usize = 4096;

/// Der Namensraum des Elements, das einen Fehler im XML meldet.
const PARSERERROR_NAMESPACE: &str = "http://www.mozilla.org/newlayout/xml/parsererror.xml";

static PARSER_OBJECT: Builtin = interface_object("DOMParser", 0, construct_parser);

static PARSER_OPERATIONS: [Builtin; 1] = [entry("parseFromString", 2, parse_from_string)];

/// Die Schnittstelle `DOMParser`.
pub(crate) static DOM_PARSER: Interface = Interface {
    operations: &PARSER_OPERATIONS,
    ..Interface::new("DOMParser", &PARSER_OBJECT)
};

static SERIALIZER_OBJECT: Builtin = interface_object("XMLSerializer", 0, construct_serializer);

static SERIALIZER_OPERATIONS: [Builtin; 1] = [entry("serializeToString", 1, serialize_to_string)];

/// Die Schnittstelle `XMLSerializer`.
pub(crate) static XML_SERIALIZER: Interface = Interface {
    operations: &SERIALIZER_OPERATIONS,
    ..Interface::new("XMLSerializer", &SERIALIZER_OBJECT)
};

fn construct_parser<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    create_platform_object_for(agent, scope, call, &DOM_PARSER, &[])
}

fn construct_serializer<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    create_platform_object_for(agent, scope, call, &XML_SERIALIZER, &[])
}

/// Der *content type* zu einem Wert von `DOMParserSupportedType`.
fn supported_type(value: &DomString) -> Option<ContentType> {
    ContentType::ALL
        .into_iter()
        .find(|content_type| *value == *content_type.as_str())
}

/// `parseFromString(string, type)`.
fn parse_from_string<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    this_object(agent, scope, call, &DOM_PARSER)?;
    require_arguments(agent, call, 2)?;
    let string = call.argument(agent, scope, 0);
    let string = to_dom_string(agent, scope, string)?;
    let kind = call.argument(agent, scope, 1);
    let kind = to_dom_string(agent, scope, kind)?;
    let content_type = supported_type(&kind).ok_or_else(|| throw_type_error(agent))?;
    let host = window_host(agent)?;
    spend_units(agent, string.len())?;
    // Was bis hier entstand, ist bezahlt; ab hier ist neu, was der Parser
    // anlegt.
    host.charge_growth()?;
    let html = content_type == ContentType::TextHtml;
    let document = host
        .document
        .borrow_mut()
        .create_document(html, content_type, false);
    // URL und Realm kommen vom Fenster des `DOMParser`.
    let url = host.window_or_top(call.realm).url();
    host.set_other_document_url(document, url);
    host.set_document_realm(document, call.realm);
    if html {
        parse_html(agent, &host, document, &string)?;
    } else {
        parse_xml(agent, &host, document, &string)?;
    }
    finish_mutation(agent, scope, &host)?;
    wrap_option(agent, scope, &host, Some(document))
}

/// `Document.parseHTMLUnsafe(html, options)`: ein neues HTML-Dokument
/// ohne Browsing-Kontext, das deklarative Shadow Roots erlaubt, mit dem
/// Inhalt aus `html`.
pub(crate) fn parse_html_unsafe<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    require_arguments(agent, call, 1)?;
    let string = call.argument(agent, scope, 0);
    let string = to_dom_string(agent, scope, string)?;
    let options = call.argument(agent, scope, 1);
    idl::dictionary(agent, options)?;
    let host = window_host(agent)?;
    spend_units(agent, string.len())?;
    host.charge_growth()?;
    let document = {
        let mut store = host.document.borrow_mut();
        let document = store.create_document(true, ContentType::TextHtml, false);
        store.set_allow_declarative_shadow_roots(document, true);
        document
    };
    // Der Realm kommt vom Fenster der Funktion; die URL bleibt
    // `about:blank`.
    host.set_document_realm(document, call.realm);
    parse_html(agent, &host, document, &string)?;
    finish_mutation(agent, scope, &host)?;
    wrap_option(agent, scope, &host, Some(document))
}

/// *parse HTML from a string* in `document`, ohne Skripte.
fn parse_html(
    agent: &mut Agent,
    host: &Rc<WindowHost>,
    document: NodeId,
    string: &DomString,
) -> Completion<()> {
    let options = Options {
        scripting: ScriptingMode::Disabled,
        collect_errors: false,
    };
    let mut parser = DocumentParser::script_created(options);
    parser.build_into(document);
    parser.write(string.code_points());
    parser.close();
    loop {
        let written = parser.resume_to_end(&mut host.document.borrow_mut(), CHUNK);
        let grown = parser.take_growth();
        charge_written_nodes(agent, host, grown)?;
        match written {
            // Dieser Parser hält nicht an Frames an; das Dokument hat
            // keinen Browsing-Kontext.
            Written::More | Written::Connected => {}
            // Das Skript wird gestartet und läuft nicht: Sein Dokument hat
            // keinen Browsing-Kontext.
            Written::Script(script) => {
                let base = host.base_of(script);
                let prepared = crate::script::element::prepare(
                    &mut host.document.borrow_mut(),
                    script,
                    &base,
                    false,
                );
                debug_assert!(matches!(prepared, crate::script::element::Prepared::Skip));
            }
            Written::Finished | Written::InsertionPoint => return Ok(()),
        }
    }
}

/// Liest `string` als XML in `document`, ohne Skripte; bei einem Fehler
/// bleibt nur `parsererror`.
fn parse_xml(
    agent: &mut Agent,
    host: &Rc<WindowHost>,
    document: NodeId,
    string: &DomString,
) -> Completion<()> {
    // Einzelne Surrogate werden zu U+FFFD.
    let text = string.to_string_lossy();
    let parsed = mb_xml::parse_into(
        &mut host.document.borrow_mut(),
        document,
        &text,
        &mb_xml::Options::default(),
    );
    spend_units(agent, parsed.expanded)?;
    charge_written_nodes(agent, host, 0)?;
    if let Some(error) = parsed.error {
        show_parse_error(&mut host.document.borrow_mut(), document, &error);
        return Ok(());
    }
    mark_scripts_started(agent, &mut host.document.borrow_mut(), document)
}

/// Ersetzt die Kinder des XML-Dokuments `document` nach dem fatalen Fehler
/// `error` durch ein Element `parsererror` im Namensraum von Mozilla mit
/// der Meldung als Text, wie Firefox; so auch bei einem geladenen
/// XML-Dokument, nachdem sein Parser fertig ist.
pub(crate) fn show_parse_error(store: &mut Document, document: NodeId, error: &mb_xml::XmlError) {
    let removed = store.replace_all(None, document);
    debug_assert!(removed.is_ok(), "ein Dokument verliert seine Kinder");
    let namespace = store.intern_namespace(PARSERERROR_NAMESPACE);
    let root = store.in_document(document, |store| {
        let root = store.create_element_ns(
            Some(namespace),
            None,
            DomString::from("parsererror"),
            Vec::new(),
        );
        let message = store.create_text(DomString::from(error.to_string().as_str()));
        let appended = store.append(root, message);
        debug_assert!(appended.is_ok(), "ein Element nimmt Text");
        root
    });
    let appended = store.append(document, root);
    debug_assert!(appended.is_ok(), "ein leeres Dokument nimmt ein Element");
}

/// Setzt *already started* an jedem HTML-`script` unter `root` und
/// bezahlt den Durchlauf.
fn mark_scripts_started(agent: &Agent, store: &mut Document, root: NodeId) -> Completion<()> {
    let mut visited = 0usize;
    let mut current = store.first_child(root);
    while let Some(node) = current {
        visited = visited.saturating_add(1);
        if visited >= 64 {
            spend_nodes(agent, std::mem::take(&mut visited))?;
        }
        if let Some(flags) = store.script_flags(node) {
            store.set_script_flags(
                node,
                ScriptFlags {
                    already_started: true,
                    ..flags
                },
            );
        }
        current = store.following(node, root);
    }
    spend_nodes(agent, visited)
}

/// `serializeToString(root)`: *XML serialization* ohne *require
/// well-formed*.
fn serialize_to_string<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    this_object(agent, scope, call, &XML_SERIALIZER)?;
    require_arguments(agent, call, 1)?;
    let root = call.argument(agent, scope, 0);
    let root = node_argument(agent, scope, root)?;
    let host = window_host(agent)?;
    let markup = {
        let document = host.document.borrow();
        measure(agent, |work| {
            mb_xml::serialize(&document, root, false, work).ok()
        })?
    };
    dom_string_value(agent, scope, &markup)
}

/// Serialisiert als XML mit *require well-formed* und bezahlt die Arbeit;
/// `None`, wenn das Ergebnis nicht wohlgeformt wäre.
pub(crate) fn serialize_well_formed(
    agent: &Agent,
    document: &Document,
    run: impl FnOnce(&Document, &mut dyn FnMut(usize) -> bool) -> Result<DomString, SerializeError>,
) -> Completion<Option<DomString>> {
    measure(agent, |work| match run(document, work) {
        Ok(markup) => Some(Some(markup)),
        Err(SerializeError::NotWellFormed) => Some(None),
        Err(SerializeError::Exhausted) => None,
    })
}
