//! Selektoren für `querySelector`, `querySelectorAll`, `matches` und
//! `closest` (DOM Standard, Abschnitte 4.2.6 und 4.9; *scope-match a
//! selectors string* und *match a selector against an element* aus
//! Selectors 4). Parser und Abgleich stammen aus mb-style, dieselben wie
//! für die Stile der Seite.
//!
//! Ein Selektor ohne Präfixe für Namensräume, wie der DOM Standard ihn
//! parst; was sich nicht parsen lässt, wirft `SyntaxError`. Der Abgleich
//! bezahlt seine Arbeit aus einem eigenen [`Budget`], das so viel hat, wie
//! die Quote der Task noch erlaubt; danach bezahlt die Quote, was er
//! verbraucht hat ([`with_budget`]). Dazu kostet der Weg durch den Baum
//! wie jeder Durchlauf eines Bindings, auch über Knoten, die keine
//! Elemente sind.

#![forbid(unsafe_code)]

use mb_base::{Budget, DomString};
use mb_css::Source;
use mb_dom::NodeId;
use mb_js::agent::{Abrupt, Agent, Completion};
use mb_js::heap::Scope;
use mb_js::platform::throw_dom_exception;
use mb_js::realm::RealmId;
use mb_style::{MatchingContext, MatchingPass, Namespaces, SelectorList};

use super::{NODES_PER_STEP, spend_units};
use crate::script::host::WindowHost;

/// *parse a selector* aus einem Argument; `SyntaxError` aus dem Realm
/// `realm`, wenn es keine Liste von Selektoren ist.
pub(crate) fn parse(
    agent: &mut Agent,
    scope: &Scope,
    realm: RealmId,
    text: &DomString,
) -> Completion<SelectorList> {
    // Parsen kostet nach der Länge, wie eine Kopie.
    spend_units(agent, text.len())?;
    let units: Vec<u16> = text.code_units().collect();
    SelectorList::parse(&Source::from_utf16(&units), &Namespaces::default()).map_err(|_| {
        throw_dom_exception(
            agent,
            scope,
            realm,
            "SyntaxError",
            "Das ist kein gültiger Selektor.",
        )
    })
}

/// Führt `f` mit einem Budget aus, das so viele Schritte hat, wie die
/// Quote noch erlaubt, und bezahlt danach, was `f` verbraucht hat. War das
/// Budget zu klein, ist auch die Quote erschöpft.
fn with_budget<T>(agent: &Agent, f: impl FnOnce(&Budget) -> T) -> Completion<T> {
    let available = agent.host_steps_remaining().unwrap_or(u64::MAX);
    let budget = Budget::new(available);
    let result = f(&budget);
    if let Some(reason) = budget.exhausted() {
        // Mehr als übrig: Die Quote meldet sich selbst als erschöpft.
        agent.spend_host_steps(available.saturating_add(1))?;
        return Err(Abrupt::Exhausted(reason));
    }
    agent.spend_host_steps(available.saturating_sub(budget.remaining()))?;
    Ok(result)
}

/// *scope-match a selectors string* ohne das Parsen: die Elemente unter
/// `root` in Baumreihenfolge, die `list` trifft, mit `root` als *scoping
/// root*; mit `first` nur das erste (`querySelector`).
pub(crate) fn scope_match(
    agent: &Agent,
    host: &WindowHost,
    list: &SelectorList,
    root: NodeId,
    first: bool,
) -> Completion<Vec<NodeId>> {
    let document = host.document.borrow();
    with_budget(agent, |budget| {
        let pass = MatchingPass::new(budget);
        let context = MatchingContext {
            scoping_root: Some(root),
            pass: Some(&pass),
            ..MatchingContext::new(&document)
        };
        let mut found = Vec::new();
        let mut visited = 0usize;
        let mut current = document.first_child(root);
        while let Some(node) = current {
            visited = visited.wrapping_add(1);
            if visited.is_multiple_of(NODES_PER_STEP) && !budget.spend(1) {
                break;
            }
            if list.matches(node, &context) {
                found.push(node);
                if first {
                    break;
                }
            }
            if budget.exhausted().is_some() {
                break;
            }
            current = document.following(node, root);
        }
        found
    })
}

/// *match a selector against an element* mit `element` als *scoping
/// root* (`matches`).
pub(crate) fn element_matches(
    agent: &Agent,
    host: &WindowHost,
    list: &SelectorList,
    element: NodeId,
) -> Completion<bool> {
    let document = host.document.borrow();
    with_budget(agent, |budget| {
        let pass = MatchingPass::new(budget);
        let context = MatchingContext {
            scoping_root: Some(element),
            pass: Some(&pass),
            ..MatchingContext::new(&document)
        };
        list.matches(element, &context)
    })
}

/// `closest`: das erste Element unter `element` und seinen Vorfahren, das
/// `list` trifft, mit `element` als *scoping root*.
pub(crate) fn closest(
    agent: &Agent,
    host: &WindowHost,
    list: &SelectorList,
    element: NodeId,
) -> Completion<Option<NodeId>> {
    let document = host.document.borrow();
    with_budget(agent, |budget| {
        let pass = MatchingPass::new(budget);
        let context = MatchingContext {
            scoping_root: Some(element),
            pass: Some(&pass),
            ..MatchingContext::new(&document)
        };
        let mut current = Some(element);
        while let Some(node) = current {
            if document.element(node).is_none() || !budget.spend(1) {
                return None;
            }
            if list.matches(node, &context) {
                return Some(node);
            }
            current = document.parent(node);
        }
        None
    })
}
