//! Markup lesen und schreiben (HTML, Abschnitt 8.5, *DOM parsing and
//! serialization APIs*) und die alten Einfügemethoden aus dem DOM Standard
//! (Abschnitt 4.9):
//!
//! ```webidl
//! partial interface Element {
//!   [CEReactions] undefined setHTMLUnsafe((TrustedHTML or DOMString) html, optional (SetHTMLUnsafeOptions or TrustedHTMLParserOptions) options = {});
//!   DOMString getHTML(optional GetHTMLOptions options = {});
//!   [CEReactions] attribute (TrustedHTML or [LegacyNullToEmptyString] DOMString) innerHTML;
//!   [CEReactions] attribute (TrustedHTML or [LegacyNullToEmptyString] DOMString) outerHTML;
//!   [CEReactions] undefined insertAdjacentHTML(DOMString position, (TrustedHTML or DOMString) string);
//! };
//! partial interface ShadowRoot {
//!   [CEReactions] undefined setHTMLUnsafe((TrustedHTML or DOMString) html, optional (SetHTMLUnsafeOptions or TrustedHTMLParserOptions) options = {});
//!   DOMString getHTML(optional GetHTMLOptions options = {});
//!   [CEReactions] attribute (TrustedHTML or [LegacyNullToEmptyString] DOMString) innerHTML;
//! };
//! dictionary SetHTMLUnsafeOptions {
//!   (Sanitizer or SanitizerConfig or SanitizerPresets) sanitizer;
//!   boolean runScripts = false;
//! };
//! dictionary GetHTMLOptions {
//!   boolean serializableShadowRoots = false;
//!   sequence<ShadowRoot> shadowRoots = [];
//! };
//! partial interface Element {
//!   [CEReactions] Element? insertAdjacentElement(DOMString where, Element element); // legacy
//!   undefined insertAdjacentText(DOMString where, DOMString data); // legacy
//! };
//! ```
//!
//! Trusted Types gibt es nicht, ein Wert ist also immer ein String. Die
//! Getter serialisieren mit [`Document::serialize_children`] und
//! [`Document::serialize_outer`] und bezahlen die Ausgabe dabei; die
//! Setter parsen mit [`FragmentParser`] in Stücken und bezahlen nach jedem
//! Stück, was entstanden ist, bevor das nächste beginnt. Skripte im
//! geparsten Markup gelten als schon gestartet
//! ([`ScriptingMode::Inert`]) und laufen nie, außer bei `setHTMLUnsafe()`
//! mit `runScripts` (unten).
//!
//! In XML-Dokumenten (seit 20a) serialisieren die Getter als XML mit
//! *require well-formed* ([`mb_xml::serialize`]); was nicht wohlgeformt
//! wäre, wirft *InvalidStateError*. Die Setter parsen mit dem *XML
//! fragment parsing algorithm*: Das Markup kommt zwischen Start- und
//! End-Tag des Kontexts mit allen Namensräumen, die dort gelten, in ein
//! neues Dokument; ein Fehler wirft *SyntaxError*.
//!
//! `innerHTML` an einem `ShadowRoot` (seit 22a) serialisiert dessen Kinder
//! und parst mit dem Host als Kontext. Ein Element serialisiert seinen
//! Shadow Root dabei nie mit.
//!
//! Seit 22b gibt es `getHTML()` und `setHTMLUnsafe()`, auch an
//! `ShadowRoot`. `getHTML()` serialisiert immer als HTML, auch in
//! XML-Dokumenten, und mit `serializableShadowRoots` und `shadowRoots`
//! auch Shadow Roots ([`Document::serialize_children_with_shadows`]).
//! `setHTMLUnsafe()` parst immer mit dem HTML-Parser, der dabei
//! deklarative Shadow Roots anlegt. Von `SetHTMLUnsafeOptions` liest es
//! nur `runScripts`; einen Sanitizer gibt es nicht, `sanitizer` bleibt
//! ungelesen. Mit `runScripts` laufen die Skripte im Markup, sobald das
//! Fragment eingefügt ist ([`ScriptingMode::Fragment`]), also sehen sie
//! schon das ganze Markup; sonst laufen sie nie.

#![forbid(unsafe_code)]

use std::rc::Rc;

use mb_base::DomString;
use std::collections::BTreeSet;

use mb_dom::{ContentType, Document, DomError, Namespace, NodeId, NodeKind, ScriptFlags};
use mb_html::{FragmentParser, Options, ScriptingMode};
use mb_js::agent::{Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::heap::{Local, Scope};
use mb_js::platform::{idl, implements, throw_dom_exception, throw_type_error};
use mb_xml::SerializeError;

use super::dom_parsing::serialize_well_formed;
use super::element::ELEMENT;
use super::node::{charge_mutation, finish_mutation, node_argument, this_node, wrap_option};
use super::shadow_root::SHADOW_ROOT;
use super::{
    dom_string_value, entry, measure, require_arguments, spend_nodes, spend_units, throw_dom_error,
    to_dom_string, to_dom_string_null_empty,
};
use crate::script::host::WindowHost;
use crate::script::parser::charge_written_nodes;

/// So viele Zeichen parst der Fragment-Parser am Stück, und nach so vielen
/// neuen Knoten hält er an; dann bezahlt der Aufrufer, was entstanden ist.
const CHUNK: usize = 4096;

pub(crate) static INNER_HTML_GETTER: Builtin = entry("get innerHTML", 0, get_inner_html);
pub(crate) static INNER_HTML_SETTER: Builtin =
    entry("set innerHTML", 1, ce_reactions!(set_inner_html));
pub(crate) static SHADOW_INNER_HTML_GETTER: Builtin =
    entry("get innerHTML", 0, get_shadow_inner_html);
pub(crate) static SHADOW_INNER_HTML_SETTER: Builtin =
    entry("set innerHTML", 1, ce_reactions!(set_shadow_inner_html));
pub(crate) static OUTER_HTML_GETTER: Builtin = entry("get outerHTML", 0, get_outer_html);
pub(crate) static OUTER_HTML_SETTER: Builtin =
    entry("set outerHTML", 1, ce_reactions!(set_outer_html));

/// Die Stelle für `insertAdjacent…()`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Position {
    BeforeBegin,
    AfterBegin,
    BeforeEnd,
    AfterEnd,
}

impl Position {
    /// Der Wert ohne Rücksicht auf ASCII-Groß- und Kleinschreibung; ein
    /// anderer wirft *SyntaxError*.
    fn parse(value: &DomString) -> Option<Position> {
        let matches = |name: &str| {
            value.len() == name.len()
                && value
                    .code_units()
                    .zip(name.bytes())
                    .all(|(unit, byte)| ascii_lowercase(unit) == u16::from(byte))
        };
        [
            ("beforebegin", Position::BeforeBegin),
            ("afterbegin", Position::AfterBegin),
            ("beforeend", Position::BeforeEnd),
            ("afterend", Position::AfterEnd),
        ]
        .into_iter()
        .find_map(|(name, position)| matches(name).then_some(position))
    }

    /// Ob die Stelle außerhalb des Elements liegt, also im Elternknoten.
    fn outside(self) -> bool {
        matches!(self, Position::BeforeBegin | Position::AfterEnd)
    }
}

fn ascii_lowercase(unit: u16) -> u16 {
    if (0x41..=0x5A).contains(&unit) {
        unit.saturating_add(0x20)
    } else {
        unit
    }
}

// Lesen

/// `innerHTML` lesen: die Kinder als HTML (*fragment serializing algorithm
/// steps* mit *require well-formed*, das für HTML nichts ändert).
fn get_inner_html<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ELEMENT)?;
    let markup = serialize(
        agent,
        scope,
        call,
        &host,
        node,
        |document, work| document.serialize_children(node, true, work),
        |document, work| mb_xml::serialize_children(document, node, true, work),
    )?;
    dom_string_value(agent, scope, &markup)
}

/// `innerHTML` an einem `ShadowRoot` lesen: seine Kinder.
fn get_shadow_inner_html<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &SHADOW_ROOT)?;
    let markup = serialize(
        agent,
        scope,
        call,
        &host,
        node,
        |document, work| document.serialize_children(node, true, work),
        |document, work| mb_xml::serialize_children(document, node, true, work),
    )?;
    dom_string_value(agent, scope, &markup)
}

/// `outerHTML` lesen: das Element selbst samt Inhalt, wie die Kinder eines
/// gedachten Elternknotens.
fn get_outer_html<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ELEMENT)?;
    let markup = serialize(
        agent,
        scope,
        call,
        &host,
        node,
        |document, work| document.serialize_outer(node, true, work),
        |document, work| mb_xml::serialize(document, node, true, work),
    )?;
    dom_string_value(agent, scope, &markup)
}

/// `getHTML(options)` an einem Element: seine Kinder als HTML, auch in
/// XML-Dokumenten, mit den Shadow Roots, die `options` verlangt.
pub(crate) fn get_html<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ELEMENT)?;
    serialize_with_shadows(agent, scope, call, &host, node)
}

/// `getHTML(options)` an einem `ShadowRoot`: seine Kinder.
pub(crate) fn get_shadow_html<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &SHADOW_ROOT)?;
    serialize_with_shadows(agent, scope, call, &host, node)
}

/// Liest `GetHTMLOptions` aus dem ersten Argument, in lexikographischer
/// Reihenfolge, und serialisiert dann die Kinder von `node` (*HTML
/// fragment serialization algorithm* mit *serializableShadowRoots* und
/// *shadowRoots*). Erst danach leiht es das Dokument, denn die Umwandlung
/// führt Skript aus.
fn serialize_with_shadows<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    host: &WindowHost,
    node: NodeId,
) -> Completion<Local<'s>> {
    let options = call.argument(agent, scope, 0);
    let serializable =
        match idl::dictionary_member(agent, scope, options, "serializableShadowRoots")? {
            Some(value) => idl::to_boolean(agent, value),
            None => false,
        };
    let mut shadow_roots: BTreeSet<NodeId> = BTreeSet::new();
    if let Some(value) = idl::dictionary_member(agent, scope, options, "shadowRoots")? {
        // Jedes Element kommt gleich in die Menge; die Folge selbst bleibt
        // leer und belegt keinen Speicher.
        idl::to_sequence(agent, scope, value, |agent, scope, item| {
            if !implements(agent, item, &SHADOW_ROOT) {
                return Err(throw_type_error(agent));
            }
            shadow_roots.insert(node_argument(agent, scope, item)?);
            Ok(())
        })?;
    }
    let markup = {
        let document = host.document.borrow();
        measure(agent, |work| {
            document.serialize_children_with_shadows(node, true, serializable, &shadow_roots, work)
        })?
    };
    dom_string_value(agent, scope, &markup)
}

/// Serialisiert in einem HTML-Dokument mit `html`, sonst mit `xml`, und
/// bezahlt die Arbeit dabei. Skripte laufen, solange es diese Bindings
/// gibt; der Text in `noscript` kommt also roh heraus.
fn serialize(
    agent: &mut Agent,
    scope: &Scope,
    call: &BuiltinCall<'_, '_>,
    host: &WindowHost,
    node: NodeId,
    html: impl FnOnce(&Document, &mut dyn FnMut(usize) -> bool) -> Option<DomString>,
    xml: impl FnOnce(&Document, &mut dyn FnMut(usize) -> bool) -> Result<DomString, SerializeError>,
) -> Completion<DomString> {
    let document = host.document.borrow();
    if document.is_html_document(node) {
        return measure(agent, |work| html(&document, work));
    }
    let markup = serialize_well_formed(agent, &document, xml)?;
    drop(document);
    markup.ok_or_else(|| {
        throw_dom_exception(
            agent,
            scope,
            call.realm,
            "InvalidStateError",
            "Das Markup wäre kein wohlgeformtes XML.",
        )
    })
}

// Schreiben

/// *fragment parsing algorithm steps* mit dem Element `context`: parst
/// `markup` in Stücken zu [`CHUNK`] Zeichen oder neuen Knoten in ein neues
/// `DocumentFragment` und bezahlt jedes Stück, bevor das nächste beginnt.
/// Die Eingabe kostet nach ihren Codeeinheiten.
fn parse_fragment(
    agent: &mut Agent,
    scope: &Scope,
    call: &BuiltinCall<'_, '_>,
    host: &WindowHost,
    context: NodeId,
    markup: &DomString,
) -> Completion<NodeId> {
    if !host.document.borrow().is_html_document(context) {
        return parse_xml_fragment(agent, scope, call, host, context, markup);
    }
    parse_html_fragment(agent, host, context, markup, None)
}

/// *HTML fragment parsing algorithm* mit dem Element `context`, auch in
/// XML-Dokumenten, in Stücken wie [`parse_fragment`]. Mit
/// `Some(run_scripts)` parst es für `setHTMLUnsafe()`: Der Parser legt
/// deklarative Shadow Roots an (*allowDeclarativeShadowRoots*), und mit
/// `run_scripts` laufen die Skripte beim Einfügen.
fn parse_html_fragment(
    agent: &mut Agent,
    host: &WindowHost,
    context: NodeId,
    markup: &DomString,
    unsafe_parse: Option<bool>,
) -> Completion<NodeId> {
    spend_units(agent, markup.len())?;
    // Was bis hier entstand, ist bezahlt; ab hier ist neu, was der Parser
    // anlegt.
    host.charge_growth()?;
    let scripting = if unsafe_parse == Some(true) {
        ScriptingMode::Fragment
    } else {
        ScriptingMode::Inert
    };
    let options = Options {
        scripting,
        collect_errors: false,
    };
    let parser = {
        let mut document = host.document.borrow_mut();
        FragmentParser::new(&mut document, context, markup.code_points(), options)
    };
    // Der Kontext ist immer ein Element.
    let mut parser = parser.ok_or_else(|| throw_type_error(agent))?;
    if unsafe_parse.is_some() {
        parser.allow_declarative_shadow_roots();
    }
    loop {
        let finished = parser.resume(&mut host.document.borrow_mut(), CHUNK);
        let grown = parser.take_growth();
        charge_written_nodes(agent, host, grown)?;
        if finished {
            return Ok(parser.fragment());
        }
    }
}

/// *XML fragment parsing algorithm* mit dem Element `context`: das Markup
/// zwischen Start- und End-Tag des Kontexts, mit den Namensräumen, die
/// dort gelten, in einem neuen Dokument. Ein Fehler wirft *SyntaxError*;
/// sonst kommen die Kinder des Wurzelelements in ein neues
/// `DocumentFragment` im Dokument des Kontexts. Skripte darin gelten als
/// gestartet.
fn parse_xml_fragment(
    agent: &mut Agent,
    scope: &Scope,
    call: &BuiltinCall<'_, '_>,
    host: &WindowHost,
    context: NodeId,
    markup: &DomString,
) -> Completion<NodeId> {
    spend_units(agent, markup.len())?;
    host.charge_growth()?;
    let tags = {
        let document = host.document.borrow();
        measure(agent, |work| context_tags(&document, context, work))?
    };
    let Some((start, end)) = tags else {
        return Err(xml_syntax_error(agent, scope, call));
    };
    let mut text = start;
    text.push_str(&markup.to_string_lossy());
    text.push_str(&end);
    let temporary =
        host.document
            .borrow_mut()
            .create_document(false, ContentType::ApplicationXml, false);
    // Was dort entsteht, zieht in das Dokument des Kontexts und gehört zu
    // dessen Realm, wie beim HTML-Fragment.
    let owner = host.document.borrow().document_of(context);
    host.set_document_realm(temporary, host.realm_of_document(owner));
    let parsed = mb_xml::parse_into(
        &mut host.document.borrow_mut(),
        temporary,
        &text,
        &mb_xml::Options::default(),
    );
    spend_units(agent, parsed.expanded)?;
    charge_written_nodes(agent, host, 0)?;
    let root = {
        let document = host.document.borrow();
        document.document_element(temporary).filter(|&root| {
            document.first_child(temporary) == Some(root) && document.next_sibling(root).is_none()
        })
    };
    let root = match (parsed.error, root) {
        (None, Some(root)) => root,
        _ => return Err(xml_syntax_error(agent, scope, call)),
    };
    let mut store = host.document.borrow_mut();
    let source = store.template_contents(root).unwrap_or(root);
    let fragment = store.in_document(context, Document::create_fragment);
    let mut moved = 0usize;
    while let Some(child) = store.first_child(source) {
        moved = moved.saturating_add(1);
        let appended = store.append(fragment, child);
        debug_assert!(
            appended.is_ok(),
            "ein Fragment nimmt jeden Knoten aus einem Element"
        );
        if appended.is_err() {
            break;
        }
    }
    let mut current = store.first_child(fragment);
    while let Some(node) = current {
        moved = moved.saturating_add(1);
        if let Some(flags) = store.script_flags(node) {
            store.set_script_flags(
                node,
                ScriptFlags {
                    already_started: true,
                    ..flags
                },
            );
        }
        current = store.following(node, fragment);
    }
    drop(store);
    spend_nodes(agent, moved)?;
    Ok(fragment)
}

/// Start- und End-Tag von `context` für den XML-Parser: der qualifizierte
/// Name, dazu jedes Präfix und der Standardnamensraum, die dort gelten
/// (*locate a namespace*), vom nächsten Element aus gesucht.
fn context_tags(
    document: &Document,
    context: NodeId,
    work: &mut dyn FnMut(usize) -> bool,
) -> Option<Option<(String, String)>> {
    let Some(name) = document.qualified_name(context) else {
        return Some(None);
    };
    let name = name.to_string_lossy();
    let mut seen: BTreeSet<Option<DomString>> = BTreeSet::new();
    let mut declarations: Vec<(Option<DomString>, DomString)> = Vec::new();
    let mut declare = |prefix: Option<DomString>, value: DomString| {
        let reserved = prefix
            .as_ref()
            .is_some_and(|prefix| *prefix == "xml" || *prefix == "xmlns");
        if !reserved && seen.insert(prefix.clone()) && !value.is_empty() {
            declarations.push((prefix, value));
        }
    };
    let mut current = Some(context);
    while let Some(node) = current {
        if !work(1) {
            return None;
        }
        let element = document.element(node)?;
        if let Some(url) = element
            .namespace
            .and_then(|namespace| document.namespace_url(namespace))
        {
            declare(element.prefix.clone(), DomString::from(url));
        }
        for attribute in &element.attributes {
            if attribute.namespace != Some(Namespace::Xmlns) {
                continue;
            }
            match &attribute.prefix {
                Some(prefix) if *prefix == "xmlns" => {
                    declare(Some(attribute.local_name.clone()), attribute.value.clone());
                }
                None if attribute.local_name == "xmlns" => {
                    declare(None, attribute.value.clone());
                }
                _ => {}
            }
        }
        current = document
            .parent(node)
            .filter(|&parent| document.element(parent).is_some());
    }
    let mut start = format!("<{name}");
    for (prefix, value) in declarations {
        match prefix {
            Some(prefix) => {
                start.push_str(" xmlns:");
                start.push_str(&prefix.to_string_lossy());
            }
            None => start.push_str(" xmlns"),
        }
        start.push_str("=\"");
        for character in value.to_string_lossy().chars() {
            match character {
                '&' => start.push_str("&amp;"),
                '<' => start.push_str("&lt;"),
                '"' => start.push_str("&quot;"),
                other => start.push(other),
            }
        }
        start.push('"');
    }
    start.push('>');
    Some(Some((start, format!("</{name}>"))))
}

fn xml_syntax_error(
    agent: &mut Agent,
    scope: &Scope,
    call: &BuiltinCall<'_, '_>,
) -> mb_js::agent::Abrupt {
    throw_dom_exception(
        agent,
        scope,
        call.realm,
        "SyntaxError",
        "Das Markup ist kein wohlgeformtes XML.",
    )
}

/// `innerHTML` schreiben: Das Fragment ersetzt alle Kinder, bei einem
/// `template` die seines Inhalts.
fn set_inner_html<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ELEMENT)?;
    require_arguments(agent, call, 1)?;
    let value = call.argument(agent, scope, 0);
    let markup = to_dom_string_null_empty(agent, scope, value)?;
    let fragment = parse_fragment(agent, scope, call, &host, node, &markup)?;
    let target = host
        .document
        .borrow()
        .template_contents(node)
        .unwrap_or(node);
    replace_all_with(agent, scope, call, &host, target, fragment)
}

/// *replace all* mit `fragment` in `target`: bezahlt die alten Kinder und
/// prüft die Vorfahren, bezahlt das Fragment und schließt die Änderung ab.
fn replace_all_with<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    host: &Rc<WindowHost>,
    target: NodeId,
    fragment: NodeId,
) -> Completion<Local<'s>> {
    {
        let document = host.document.borrow();
        // Die alten Kinder gehen, die Vorfahren werden geprüft.
        charge_mutation(agent, &document, target, Some(target))?;
        charge_mutation(agent, &document, fragment, None)?;
    }
    let result = host
        .document
        .borrow_mut()
        .replace_all(Some(fragment), target);
    finish_mutation(agent, scope, host)?;
    match result {
        Ok(()) => Ok(idl::undefined(agent, scope)),
        Err(_) => Err(throw_dom_error(
            agent,
            scope,
            call.realm,
            DomError::HierarchyRequest,
        )),
    }
}

/// `setHTMLUnsafe(html, options)` an einem Element: Das Fragment aus dem
/// HTML-Parser mit deklarativen Shadow Roots ersetzt alle Kinder, bei
/// einem `template` die seines Inhalts (*target for HTML insertion*).
pub(crate) fn set_html_unsafe<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ELEMENT)?;
    let (markup, run_scripts) = unsafe_markup_argument(agent, scope, call)?;
    let target = host
        .document
        .borrow()
        .template_contents(node)
        .unwrap_or(node);
    let fragment = parse_html_fragment(agent, &host, node, &markup, Some(run_scripts))?;
    replace_all_with(agent, scope, call, &host, target, fragment)
}

/// `setHTMLUnsafe(html, options)` an einem `ShadowRoot`: wie am Element,
/// mit dem Host als Kontext.
pub(crate) fn set_shadow_html_unsafe<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &SHADOW_ROOT)?;
    let (markup, run_scripts) = unsafe_markup_argument(agent, scope, call)?;
    let context = host.document.borrow().shadow_host(node);
    let context = context.ok_or_else(|| throw_type_error(agent))?;
    let fragment = parse_html_fragment(agent, &host, context, &markup, Some(run_scripts))?;
    replace_all_with(agent, scope, call, &host, node, fragment)
}

/// Die Argumente von `setHTMLUnsafe()`: das Markup als DOMString, dann
/// `runScripts` aus `options` (siehe oben).
fn unsafe_markup_argument(
    agent: &mut Agent,
    scope: &Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<(DomString, bool)> {
    require_arguments(agent, call, 1)?;
    let value = call.argument(agent, scope, 0);
    let markup = to_dom_string(agent, scope, value)?;
    let options = call.argument(agent, scope, 1);
    let run_scripts = match idl::dictionary_member(agent, scope, options, "runScripts")? {
        Some(value) => idl::to_boolean(agent, value),
        None => false,
    };
    Ok((markup, run_scripts))
}

/// `innerHTML` an einem `ShadowRoot` schreiben: Der Host ist der Kontext,
/// das Fragment ersetzt alle Kinder des Shadow Root.
fn set_shadow_inner_html<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &SHADOW_ROOT)?;
    require_arguments(agent, call, 1)?;
    let value = call.argument(agent, scope, 0);
    let markup = to_dom_string_null_empty(agent, scope, value)?;
    let context = host.document.borrow().shadow_host(node);
    let context = context.ok_or_else(|| throw_type_error(agent))?;
    let fragment = parse_fragment(agent, scope, call, &host, context, &markup)?;
    replace_all_with(agent, scope, call, &host, node, fragment)
}

/// `outerHTML` schreiben: Ohne Elternknoten geschieht nichts, unter dem
/// Dokument wirft es *NoModificationAllowedError*; unter einem
/// `DocumentFragment` parst es im Kontext eines neuen `body`. Dann ersetzt
/// das Fragment das Element.
fn set_outer_html<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ELEMENT)?;
    require_arguments(agent, call, 1)?;
    let value = call.argument(agent, scope, 0);
    let markup = to_dom_string_null_empty(agent, scope, value)?;
    let (parent, kind) = {
        let document = host.document.borrow();
        let parent = document.parent(node);
        (parent, parent.and_then(|parent| document.kind(parent)))
    };
    let Some(parent) = parent else {
        return Ok(idl::undefined(agent, scope));
    };
    let context = match kind {
        Some(NodeKind::Document) => return Err(no_modification_allowed(agent, scope, call)),
        Some(NodeKind::DocumentFragment) => new_body(&host, node),
        _ => parent,
    };
    let fragment = parse_fragment(agent, scope, call, &host, context, &markup)?;
    {
        let document = host.document.borrow();
        charge_mutation(agent, &document, fragment, Some(parent))?;
        charge_mutation(agent, &document, node, None)?;
    }
    let result = host
        .document
        .borrow_mut()
        .replace_child(node, fragment, parent);
    finish_mutation(agent, scope, &host)?;
    match result {
        Ok(_) => Ok(idl::undefined(agent, scope)),
        Err(error) => Err(throw_dom_error(agent, scope, call.realm, error)),
    }
}

/// `insertAdjacentHTML(position, string)`: parst im Kontext des Elements
/// oder seines Elternknotens und fügt das Fragment an der Stelle ein.
pub(crate) fn insert_adjacent_html<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ELEMENT)?;
    require_arguments(agent, call, 2)?;
    let position = call.argument(agent, scope, 0);
    let position = to_dom_string(agent, scope, position)?;
    let markup = call.argument(agent, scope, 1);
    let markup = to_dom_string(agent, scope, markup)?;
    let position = Position::parse(&position).ok_or_else(|| syntax_error(agent, scope, call))?;
    let context = if position.outside() {
        let document = host.document.borrow();
        let parent = document.parent(node);
        let kind = parent.and_then(|parent| document.kind(parent));
        match (parent, kind) {
            (None, _) | (_, Some(NodeKind::Document)) => {
                drop(document);
                return Err(no_modification_allowed(agent, scope, call));
            }
            (Some(parent), _) => parent,
        }
    } else {
        node
    };
    // Kein Element, oder `html` in einem HTML-Dokument: Kontext ist ein
    // neues `body`.
    let needs_body = {
        let document = host.document.borrow();
        match document.element(context) {
            None => true,
            Some(element) => {
                document.is_html_document(context) && element.is(Namespace::Html, "html")
            }
        }
    };
    let context = if needs_body {
        new_body(&host, node)
    } else {
        context
    };
    let fragment = parse_fragment(agent, scope, call, &host, context, &markup)?;
    let (parent, reference) = {
        let document = host.document.borrow();
        match position {
            Position::BeforeBegin => (document.parent(node), Some(node)),
            Position::AfterBegin => (Some(node), document.first_child(node)),
            Position::BeforeEnd => (Some(node), None),
            Position::AfterEnd => (document.parent(node), document.next_sibling(node)),
        }
    };
    // Ohne Skripte beim Parsen bleibt der Elternknoten derselbe.
    let parent = parent.ok_or_else(|| no_modification_allowed(agent, scope, call))?;
    charge_mutation(agent, &host.document.borrow(), fragment, Some(parent))?;
    let result = host
        .document
        .borrow_mut()
        .pre_insert(fragment, parent, reference);
    finish_mutation(agent, scope, &host)?;
    match result {
        Ok(_) => Ok(idl::undefined(agent, scope)),
        Err(error) => Err(throw_dom_error(agent, scope, call.realm, error)),
    }
}

/// `insertAdjacentElement(where, element)`: das Element oder *null*.
pub(crate) fn insert_adjacent_element<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ELEMENT)?;
    require_arguments(agent, call, 2)?;
    let place = call.argument(agent, scope, 0);
    let place = to_dom_string(agent, scope, place)?;
    let element = call.argument(agent, scope, 1);
    if !implements(agent, element, &ELEMENT) {
        return Err(throw_type_error(agent));
    }
    let element = node_argument(agent, scope, element)?;
    let inserted = insert_adjacent(agent, scope, call, &host, node, &place, || element)?;
    wrap_option(agent, scope, &host, inserted)
}

/// `insertAdjacentText(where, data)`: ein neuer Textknoten an der Stelle.
pub(crate) fn insert_adjacent_text<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &ELEMENT)?;
    require_arguments(agent, call, 2)?;
    let place = call.argument(agent, scope, 0);
    let place = to_dom_string(agent, scope, place)?;
    let data = call.argument(agent, scope, 1);
    let data = to_dom_string(agent, scope, data)?;
    insert_adjacent(agent, scope, call, &host, node, &place, || {
        host.document.borrow_mut().create_text(data)
    })?;
    Ok(idl::undefined(agent, scope))
}

/// *insert adjacent* mit `element` und `place`; den einzufügenden Knoten
/// liefert `node` erst, wenn die Stelle gültig ist. Ohne Elternknoten für
/// eine Stelle außerhalb kommt `None`.
fn insert_adjacent(
    agent: &mut Agent,
    scope: &Scope,
    call: &BuiltinCall<'_, '_>,
    host: &Rc<WindowHost>,
    element: NodeId,
    place: &DomString,
    node: impl FnOnce() -> NodeId,
) -> Completion<Option<NodeId>> {
    let position = Position::parse(place).ok_or_else(|| syntax_error(agent, scope, call))?;
    let (parent, reference) = {
        let document = host.document.borrow();
        match position {
            Position::BeforeBegin => (document.parent(element), Some(element)),
            Position::AfterBegin => (Some(element), document.first_child(element)),
            Position::BeforeEnd => (Some(element), None),
            Position::AfterEnd => (document.parent(element), document.next_sibling(element)),
        }
    };
    let Some(parent) = parent else {
        return Ok(None);
    };
    let node = node();
    charge_mutation(agent, &host.document.borrow(), node, Some(parent))?;
    let result = host
        .document
        .borrow_mut()
        .pre_insert(node, parent, reference);
    finish_mutation(agent, scope, host)?;
    match result {
        Ok(node) => Ok(Some(node)),
        Err(error) => Err(throw_dom_error(agent, scope, call.realm, error)),
    }
}

/// Ein neues `body` ohne Elternknoten als Kontext für den Parser; die
/// nächste Abrechnung bezahlt es.
/// Ein neues `body` im Dokument von `node`.
fn new_body(host: &WindowHost, node: NodeId) -> NodeId {
    host.document.borrow_mut().in_document(node, |document| {
        document.create_element(Some(Namespace::Html), DomString::from("body"), Vec::new())
    })
}

fn no_modification_allowed(
    agent: &mut Agent,
    scope: &Scope,
    call: &BuiltinCall<'_, '_>,
) -> mb_js::agent::Abrupt {
    throw_dom_exception(
        agent,
        scope,
        call.realm,
        "NoModificationAllowedError",
        "Hier lässt sich nichts ändern.",
    )
}

fn syntax_error(
    agent: &mut Agent,
    scope: &Scope,
    call: &BuiltinCall<'_, '_>,
) -> mb_js::agent::Abrupt {
    throw_dom_exception(
        agent,
        scope,
        call.realm,
        "SyntaxError",
        "Die Stelle ist keine von beforebegin, afterbegin, beforeend und afterend.",
    )
}
