//! Markup lesen und schreiben (HTML, Abschnitt 8.5, *DOM parsing and
//! serialization APIs*) und die alten Einfügemethoden aus dem DOM Standard
//! (Abschnitt 4.9):
//!
//! ```webidl
//! partial interface Element {
//!   [CEReactions] attribute (TrustedHTML or [LegacyNullToEmptyString] DOMString) innerHTML;
//!   [CEReactions] attribute (TrustedHTML or [LegacyNullToEmptyString] DOMString) outerHTML;
//!   [CEReactions] undefined insertAdjacentHTML(DOMString position, (TrustedHTML or DOMString) string);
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
//! ([`ScriptingMode::Inert`]) und laufen nie.
//!
//! Für XML-Dokumente fehlen *XML serialization* und der Fragment-Parser
//! für XML; dort werfen Getter und Setter *NotSupportedError*. Shadow
//! Roots gibt es noch nicht, also auch nicht ihr `innerHTML`.

#![forbid(unsafe_code)]

use std::rc::Rc;

use mb_base::DomString;
use mb_dom::{Document, DomError, Namespace, NodeId, NodeKind};
use mb_html::{FragmentParser, Options, ScriptingMode};
use mb_js::agent::{Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::heap::{Local, Scope};
use mb_js::platform::{idl, implements, throw_dom_exception, throw_type_error};

use super::element::ELEMENT;
use super::node::{charge_mutation, finish_mutation, node_argument, this_node, wrap_option};
use super::{
    dom_string_value, entry, measure, require_arguments, spend_units, throw_dom_error,
    to_dom_string, to_dom_string_null_empty,
};
use crate::script::host::WindowHost;
use crate::script::parser::charge_written_nodes;

/// So viele Zeichen parst der Fragment-Parser am Stück, und nach so vielen
/// neuen Knoten hält er an; dann bezahlt der Aufrufer, was entstanden ist.
const CHUNK: usize = 4096;

pub(crate) static INNER_HTML_GETTER: Builtin = entry("get innerHTML", 0, get_inner_html);
pub(crate) static INNER_HTML_SETTER: Builtin = entry("set innerHTML", 1, set_inner_html);
pub(crate) static OUTER_HTML_GETTER: Builtin = entry("get outerHTML", 0, get_outer_html);
pub(crate) static OUTER_HTML_SETTER: Builtin = entry("set outerHTML", 1, set_outer_html);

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
    let markup = serialize(agent, scope, call, &host, node, |document, work| {
        document.serialize_children(node, true, work)
    })?;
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
    let markup = serialize(agent, scope, call, &host, node, |document, work| {
        document.serialize_outer(node, true, work)
    })?;
    dom_string_value(agent, scope, &markup)
}

/// Serialisiert mit `run` und bezahlt die Arbeit dabei. Skripte laufen,
/// solange es diese Bindings gibt; der Text in `noscript` kommt also roh
/// heraus.
fn serialize(
    agent: &mut Agent,
    scope: &Scope,
    call: &BuiltinCall<'_, '_>,
    host: &WindowHost,
    node: NodeId,
    run: impl FnOnce(&Document, &mut dyn FnMut(usize) -> bool) -> Option<DomString>,
) -> Completion<DomString> {
    if !host.document.borrow().is_html_document(node) {
        return Err(xml_not_supported(agent, scope, call));
    }
    let document = host.document.borrow();
    measure(agent, |work| run(&document, work))
}

fn xml_not_supported(
    agent: &mut Agent,
    scope: &Scope,
    call: &BuiltinCall<'_, '_>,
) -> mb_js::agent::Abrupt {
    throw_dom_error(agent, scope, call.realm, DomError::NotSupported)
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
        return Err(xml_not_supported(agent, scope, call));
    }
    spend_units(agent, markup.len())?;
    // Was bis hier entstand, ist bezahlt; ab hier ist neu, was der Parser
    // anlegt.
    host.charge_growth()?;
    let options = Options {
        scripting: ScriptingMode::Inert,
        collect_errors: false,
    };
    let parser = {
        let mut document = host.document.borrow_mut();
        FragmentParser::new(&mut document, context, markup.code_points(), options)
    };
    // Der Kontext ist immer ein Element.
    let mut parser = parser.ok_or_else(|| throw_type_error(agent))?;
    loop {
        let finished = parser.resume(&mut host.document.borrow_mut(), CHUNK);
        let grown = parser.take_growth();
        charge_written_nodes(agent, host, grown)?;
        if finished {
            return Ok(parser.fragment());
        }
    }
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
    finish_mutation(agent, scope, &host)?;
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
