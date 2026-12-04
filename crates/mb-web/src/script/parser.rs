//! Der Parser des Dokuments, während seine Skripte laufen: das Ende eines
//! `script` (HTML, Abschnitt 13.2.6.4.8, Modus „text“, „An end tag whose
//! tag name is "script"“) und `document.write()` (Abschnitt 8.4.3,
//! *document write steps*).
//!
//! Die Seite treibt den Parser an ([`crate::page`]). Hält er am Ende eines
//! `script` an, leiht sie ihn dem Host ([`ParserSlot`]), solange das
//! Skript läuft; so erreicht ihn `document.write()`. Den Parser selbst
//! nimmt ein Aufrufer nur heraus, solange kein JavaScript läuft (RS-10),
//! und legt ihn vorher zurück.
//!
//! - Das *script nesting level* und die Einfügestelle führt der Parser
//!   ([`DocumentParser::enter_script`]).
//! - Ein `script`, das ein Skript schreibt, läuft gleich, eine Ebene
//!   tiefer und mit der Quote, die gerade gilt (*immediately execute the
//!   script element*). Ein externes ohne `async` und `defer` wird das
//!   *pending parsing-blocking script*: Das Schreiben kehrt dann zurück
//!   (*parser pause flag*), weiteres Schreiben wird nur angehängt, und die
//!   Seite führt es aus, wenn das äußerste Skript fertig ist.
//! - Geschriebenes kostet Quote, einen Schritt je Codeeinheit, und
//!   Speicher der Seite: die Zeichen im Eingabestrom, der nichts wieder
//!   freigibt, und die Knoten, die daraus entstehen.
//!
//! Noch nicht umgesetzt: Ohne Einfügestelle, also nachdem das Dokument
//! geparst ist, öffnet `document.write()` das Dokument noch nicht neu
//! (*document open steps*); der Aufruf kommt dann als nicht unterstützt in
//! den Bericht.

#![forbid(unsafe_code)]

use std::rc::Rc;

use mb_base::DomString;
use mb_dom::NodeId;
use mb_html::{DocumentParser, Written};
use mb_js::agent::{Agent, Completion};
use mb_js::heap::Scope;
use mb_url::Url;

use super::element::{self, ModuleSource, Prepared, Timing};
use super::host::{Task, WindowHost};
use super::inserted;
use super::{Deferred, ReportKind};
use crate::bindings::event_target::realm_of;
use crate::bindings::spend_nodes;

/// So viele Zeichen verarbeitet der Parser am Stück, bevor das Schreiben
/// die neuen Knoten bezahlt. Mehr als der längste Blick voraus des
/// Tokenizers, damit jedes Stück vorankommt.
const CHUNK: usize = 4096;

/// Ein *pending parsing-blocking script*: ein externes klassisches Skript,
/// geladen oder nicht, mit seiner URL.
pub(crate) struct Blocking {
    pub(crate) element: NodeId,
    pub(crate) source: Option<Vec<u16>>,
    pub(crate) url: String,
}

/// Was der Host vom Parser des Dokuments hält, solange es ihn gibt.
#[derive(Default)]
pub(crate) struct ParserSlot {
    /// Der Parser, solange ein Skript des Parsers läuft und ihn gerade
    /// niemand antreibt.
    parser: Option<DocumentParser>,
    /// *pending parsing-blocking script*
    pub(crate) blocking: Option<Blocking>,
    /// *list of scripts that will execute when the document has finished
    /// parsing*
    pub(crate) deferred: Vec<Deferred>,
}

impl ParserSlot {
    /// Leiht dem Host den Parser, solange Skripte laufen.
    pub(crate) fn lend(&mut self, parser: DocumentParser) {
        self.parser = Some(parser);
    }

    /// Nimmt den Parser zurück.
    pub(crate) fn take(&mut self) -> Option<DocumentParser> {
        self.parser.take()
    }

    /// Der geliehene Parser, wenn er gerade da ist.
    pub(crate) fn parser_mut(&mut self) -> Option<&mut DocumentParser> {
        self.parser.as_mut()
    }
}

/// Was nach *prepare the script element* mit einem `script` des Parsers
/// geschieht, außer dass ein eingebettetes klassisches läuft; dessen
/// Quelltext kommt zurück. Ein externes ohne `async` und `defer` wird das
/// *pending parsing-blocking script*, eins mit `defer` und jedes Modul ohne
/// `async` kommen in die Liste für nach dem Parsen, die übrigen in eine
/// eigene Task.
pub(crate) fn schedule(
    agent: &mut Agent,
    host: &Rc<WindowHost>,
    element: NodeId,
    prepared: Prepared,
    base: &Url,
) -> Completion<Option<Vec<u16>>> {
    match prepared {
        Prepared::Skip => {}
        Prepared::Inline(source) => return Ok(Some(source)),
        Prepared::External {
            url,
            encoding,
            timing,
        } => {
            let source = host.load_classic_script(&url, encoding);
            let url = url.serialize(false);
            match timing {
                Timing::Blocking => {
                    host.parser.borrow_mut().blocking = Some(Blocking {
                        element,
                        source,
                        url,
                    });
                }
                Timing::Defer => host.parser.borrow_mut().deferred.push(Deferred::Classic {
                    element,
                    source,
                    url,
                }),
                Timing::Async | Timing::InOrder => host.queue_script_task(Task::Script {
                    element,
                    source,
                    url,
                }),
            }
        }
        Prepared::Module { source, timing } => {
            let external = matches!(source, ModuleSource::External(_));
            let source = match &source {
                ModuleSource::Inline(text) => Ok(text.as_slice()),
                ModuleSource::External(url) => Err(url),
            };
            let realm = realm_of(agent, host)?;
            let script = inserted::load_module_graph(agent, host, realm, source)?;
            match timing {
                Timing::Async | Timing::InOrder => host.queue_script_task(Task::Module {
                    element,
                    external,
                    script,
                }),
                Timing::Blocking | Timing::Defer => {
                    host.parser.borrow_mut().deferred.push(Deferred::Module {
                        element,
                        external,
                        script,
                    });
                }
            }
        }
        Prepared::ImportMap(source) => inserted::register_import_map(host, &source, base),
        Prepared::Error(message) => host.queue_element_error(element, message),
    }
    Ok(None)
}

/// *document write steps* ab Schritt 4 für ein HTML-Dokument, dessen
/// Parser nicht abgebrochen ist: `text` kommt an die Einfügestelle, und
/// gibt es kein *pending parsing-blocking script*, verarbeitet der Parser
/// es bis dorthin, mit den Skripten darin.
pub(crate) fn write(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    text: &DomString,
) -> Completion<()> {
    let has_insertion_point = host
        .parser
        .borrow_mut()
        .parser_mut()
        .is_some_and(|parser| parser.has_insertion_point());
    if !has_insertion_point {
        host.report(
            ReportKind::Unsupported,
            "document.write() nach dem Parsen (document.open() fehlt noch)".to_owned(),
        );
        return Ok(());
    }
    // Der Eingabestrom gibt nichts frei, und jedes Zeichen will verarbeitet
    // werden.
    let units = text.len();
    let count = u64::try_from(units).unwrap_or(u64::MAX);
    agent.spend_host_steps(count)?;
    host.charge_written_bytes(count.saturating_mul(2))?;
    if let Some(parser) = host.parser.borrow_mut().parser_mut() {
        parser.write(text.code_points());
    }
    if host.parser.borrow().blocking.is_some() {
        return Ok(());
    }
    loop {
        // Was Skripte bis hier anlegten, ist bezahlt; ab hier ist neu, was
        // der Parser anlegt.
        host.charge_growth()?;
        let Some(mut parser) = host.parser.borrow_mut().take() else {
            return Ok(());
        };
        let written = parser.resume_to_insertion_point(&mut host.document.borrow_mut(), CHUNK);
        let grown = parser.take_growth();
        host.parser.borrow_mut().lend(parser);
        charge_written_nodes(agent, host, grown)?;
        match written {
            Written::InsertionPoint => break,
            Written::More => {}
            Written::Script(script) => {
                run_written_script(agent, scope, host, script)?;
                // *parser pause flag*: zurück zum Aufrufer außen.
                if host.parser.borrow().blocking.is_some() {
                    break;
                }
            }
        }
    }
    inserted::run_inserted_scripts(agent, scope, host)
}

/// Bezahlt die Knoten, die der Parser aus Geschriebenem angelegt hat, ihren
/// Speicher und einen Schritt je 16, und die `grown` Codeeinheiten, um die
/// ältere Knoten gewachsen sind (Text an einem Textknoten, Attribute an
/// `html` und `body`).
fn charge_written_nodes(agent: &Agent, host: &WindowHost, grown: usize) -> Completion<()> {
    let created = host.uncounted_nodes();
    host.charge_growth()?;
    let grown = u64::try_from(grown).unwrap_or(u64::MAX);
    host.charge_dom_bytes(grown.saturating_mul(2))?;
    spend_nodes(agent, created)
}

/// Das Ende eines `script` im Geschriebenen: Die Einfügestelle rückt vor
/// das nächste Zeichen, das *script nesting level* steigt, und das Skript
/// wird vorbereitet. Ein eingebettetes klassisches läuft gleich, ohne
/// Microtask-Checkpoint, denn außen läuft noch JavaScript.
fn run_written_script(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    script: NodeId,
) -> Completion<()> {
    inserted::run_inserted_scripts(agent, scope, host)?;
    with_parser(host, DocumentParser::enter_script);
    let result = prepare_and_run(agent, scope, host, script);
    with_parser(host, DocumentParser::leave_script);
    result
}

fn prepare_and_run(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    script: NodeId,
) -> Completion<()> {
    let base = host.document_base();
    let prepared = element::prepare(&mut host.document.borrow_mut(), script, &base);
    if let Prepared::Inline(source) = &prepared {
        inserted::spend_units(agent, source.len())?;
    } else {
        inserted::spend_units(agent, 0)?;
    }
    match schedule(agent, host, script, prepared, &base)? {
        Some(source) => inserted::run_classic(agent, scope, host, script, &source),
        None => Ok(()),
    }
}

/// Wendet `change` auf den geliehenen Parser an, wenn er da ist.
fn with_parser(host: &WindowHost, change: fn(&mut DocumentParser)) {
    if let Some(parser) = host.parser.borrow_mut().parser_mut() {
        change(parser);
    }
}
