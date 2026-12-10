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
//!
//! `document.open()` (Abschnitt 8.4.1, *document open steps*) entfernt die
//! Listener im Baum und am Fenster, ersetzt den Baum durch nichts und legt
//! einen *script-created parser* in den Slot, dessen Einfügestelle am Ende
//! seiner Eingabe steht. `write` ohne Einfügestelle öffnet so implizit,
//! außer während ein externes klassisches Skript oder ein Modul läuft
//! (*ignore-destructive-writes counter*). `document.close()` gibt diesem
//! Parser sein explizites Ende; danach verarbeitet er alles, führt
//! blockierende Skripte gleich aus und kommt zu *the end*: Der Zustand
//! wird `interactive`, und eine Task ([`Task::Reopened`]) bringt `defer`,
//! `DOMContentLoaded` und `load` noch einmal.
//!
//! Das alles gilt bisher nur für das Dokument des obersten Fensters; der
//! Parser und seine Skripte gehören zu ihm ([`super::windows`]).
//!
//! Noch nicht umgesetzt: `open` zwischen den Pausen des Parsers aus dem
//! Netz, ohne dass eines seiner Skripte läuft (ihn abzubrechen fehlt),
//! `open` mit drei Argumenten (`window.open`) und `open`, `write` und
//! `close` an den Dokumenten von Frames. Das kommt als nicht unterstützt
//! in den Bericht.

#![forbid(unsafe_code)]

use std::rc::Rc;

use mb_base::DomString;
use mb_dom::{NodeId, QuirksMode};
use mb_html::{DocumentParser, Options, ScriptingMode, Written};
use mb_js::agent::{Agent, Completion};
use mb_js::heap::Scope;
use mb_url::Url;

use super::element::{self, ModuleSource, Prepared, Timing};
use super::host::{Task, WindowHost, fire_at_element, update_readiness};
use super::inserted;
use super::{Deferred, DocumentReadiness, ReportKind};
use crate::bindings::event_handlers;
use crate::bindings::event_target::erase_listeners;
use crate::bindings::node::{charge_mutation, finish_mutation};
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
            let source = host.load_classic_script(&url, encoding, host.top().encoding());
            let url = url.serialize(false);
            match timing {
                Timing::Blocking => {
                    host.top().parser.borrow_mut().blocking = Some(Blocking {
                        element,
                        source,
                        url,
                    });
                }
                Timing::Defer => host
                    .top()
                    .parser
                    .borrow_mut()
                    .deferred
                    .push(Deferred::Classic {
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
            let realm = host.top().realm;
            let script = inserted::load_module_graph(agent, host, realm, source)?;
            match timing {
                Timing::Async | Timing::InOrder => host.queue_script_task(Task::Module {
                    element,
                    external,
                    script,
                }),
                Timing::Blocking | Timing::Defer => {
                    host.top()
                        .parser
                        .borrow_mut()
                        .deferred
                        .push(Deferred::Module {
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

/// *document write steps* ab Schritt 3 für ein HTML-Dokument; abgebrochen
/// wird ein Parser hier nie. Ohne Einfügestelle öffnet das Schreiben das
/// Dokument neu ([`open`]), außer während ein externes Skript oder ein
/// Modul läuft (*ignore-destructive-writes counter*). Dann kommt `text` an
/// die Einfügestelle, und gibt es kein *pending parsing-blocking script*,
/// verarbeitet der Parser es bis dorthin, mit den Skripten darin.
pub(crate) fn write(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    text: &DomString,
) -> Completion<()> {
    if !has_insertion_point(host) {
        if host.top().ignore_destructive_writes.get() > 0 {
            return Ok(());
        }
        open(agent, scope, host)?;
        if !has_insertion_point(host) {
            return Ok(());
        }
    }
    // Der Eingabestrom gibt nichts frei, und jedes Zeichen will verarbeitet
    // werden.
    let units = text.len();
    let count = u64::try_from(units).unwrap_or(u64::MAX);
    agent.spend_host_steps(count)?;
    host.charge_written_bytes(count.saturating_mul(2))?;
    if let Some(parser) = host.top().parser.borrow_mut().parser_mut() {
        parser.write(text.code_points());
    }
    if host.top().parser.borrow().blocking.is_some() {
        return Ok(());
    }
    process(agent, scope, host, Until::InsertionPoint)
}

/// Ob der Parser des Dokuments da ist und eine Einfügestelle hat.
fn has_insertion_point(host: &WindowHost) -> bool {
    host.top()
        .parser
        .borrow_mut()
        .parser_mut()
        .is_some_and(|parser| parser.has_insertion_point())
}

/// *document open steps* ab Schritt 5 für ein HTML-Dokument, das dem
/// Fenster gehört; die Herkunft ist immer dieselbe, und Navigationen gibt
/// es nicht. Läuft ein Skript des Parsers, geschieht nichts. Sonst verliert
/// alles im Baum und das Fenster seine Listener, das Dokument seine Kinder
/// und seinen Quirks-Modus, und ein neuer Parser (*script-created parser*)
/// wartet auf Geschriebenes; das Dokument lädt wieder (`loading`).
pub(crate) fn open(agent: &mut Agent, scope: &Scope, host: &Rc<WindowHost>) -> Completion<()> {
    let nesting = host
        .top()
        .parser
        .borrow_mut()
        .parser_mut()
        .map(|parser| parser.nesting_level());
    match nesting {
        Some(level) if level > 0 => return Ok(()),
        // Der Parser des Netzes ist noch nicht fertig, aber kein Skript von
        // ihm läuft, etwa eines, das ein DOM-Algorithmus an einer Pause
        // einfügte. Ihn abzubrechen fehlt noch.
        None if host.top().readiness() == DocumentReadiness::Loading => {
            host.report(
                ReportKind::Unsupported,
                "document.open() zwischen den Skripten des Parsers".to_owned(),
            );
            return Ok(());
        }
        _ => {}
    }
    erase_all_listeners(agent, scope, host)?;
    let root = host.document.borrow().root();
    charge_mutation(agent, &host.document.borrow(), root, Some(root))?;
    let replaced = host.document.borrow_mut().replace_all(None, root);
    debug_assert!(replaced.is_ok(), "Das Dokument hat immer einen Platz");
    finish_mutation(agent, scope, host)?;
    host.document
        .borrow_mut()
        .set_quirks_mode(root, QuirksMode::NoQuirks);
    {
        let mut parser = DocumentParser::script_created(Options {
            scripting: ScriptingMode::Normal,
            collect_errors: false,
        });
        // Wie der Parser der Seite hat er seine eigene Grenze und hält an,
        // wo Frames hinzukommen.
        parser.limit_bytes(host.parser_limit);
        parser.pause_at_connections();
        let top = host.top();
        let mut slot = top.parser.borrow_mut();
        slot.lend(parser);
        slot.blocking = None;
    }
    update_readiness(agent, scope, host, &host.top(), DocumentReadiness::Loading)
}

/// `document.open()` mit drei Argumenten, also `window.open`: Das gibt es
/// noch nicht, und der Bericht sagt es.
pub(crate) fn open_window(host: &WindowHost) {
    host.report(
        ReportKind::Unsupported,
        "document.open() mit drei Argumenten (window.open fehlt noch)".to_owned(),
    );
}

/// `open()`, `write()` und `close()` an dem Dokument eines Frames: Das
/// fehlt noch, und der Bericht sagt es.
pub(crate) fn frame_unsupported(host: &WindowHost) {
    host.report(
        ReportKind::Unsupported,
        "document.open(), write() und close() in Frames".to_owned(),
    );
}

/// *erase all event listeners and handlers* für jeden Knoten im Baum des
/// Dokuments und für das Fenster.
fn erase_all_listeners(agent: &mut Agent, scope: &Scope, host: &Rc<WindowHost>) -> Completion<()> {
    let nodes: Vec<NodeId> = {
        let document = host.document.borrow();
        let root = document.root();
        std::iter::successors(Some(root), |&node| document.following(node, root)).collect()
    };
    spend_nodes(agent, nodes.len())?;
    host.handler_attributes.borrow_mut().clear();
    for node in nodes {
        let wrapper = host.wrappers.borrow().get(&node).map(|handle| {
            let heap = agent.heap();
            heap.local(scope, heap.get_persistent(handle))
        });
        if let Some(wrapper) = wrapper {
            erase_listeners(agent, scope, wrapper)?;
        } else {
            event_handlers::erase_unwrapped(agent, host, node)?;
        }
    }
    let window = agent.global_this(scope, host.top().realm);
    erase_listeners(agent, scope, window)
}

/// *document close steps* ab Schritt 3 für ein HTML-Dokument: Nur der
/// Parser von `document.open()` bekommt ein explizites Dateiende. Wartet
/// kein Skript, verarbeitet er alles bis dorthin, und dann kommt *the end*.
pub(crate) fn close(agent: &mut Agent, scope: &Scope, host: &Rc<WindowHost>) -> Completion<()> {
    let closed = match host.top().parser.borrow_mut().parser_mut() {
        Some(parser) if parser.is_script_created() => {
            parser.close();
            true
        }
        _ => false,
    };
    if !closed || host.top().parser.borrow().blocking.is_some() {
        return Ok(());
    }
    process(agent, scope, host, Until::End)
}

/// Bis wohin der Parser verarbeitet.
#[derive(Clone, Copy)]
enum Until {
    /// Bis zur Einfügestelle (`document.write()`).
    InsertionPoint,
    /// Bis zum Ende der Eingabe, nach `document.close()` samt Dateiende.
    End,
}

/// Lässt den Parser verarbeiten, in Stücken zu [`CHUNK`] Zeichen, die das
/// Schreiben jeweils bezahlt. Endet ein `script`, läuft es eine Ebene
/// tiefer; wird es das *pending parsing-blocking script*, kehrt der Aufruf
/// zurück, wenn außen ein Skript des Parsers läuft (*parser pause flag*),
/// sonst läuft es gleich ([`run_blocking_scripts`]). Hat der Parser das
/// Dateiende verarbeitet, kommt *the end*.
fn process(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    until: Until,
) -> Completion<()> {
    let mut finished = false;
    loop {
        // Was Skripte bis hier anlegten, ist bezahlt; ab hier ist neu, was
        // der Parser anlegt.
        host.charge_growth()?;
        let Some(mut parser) = host.top().parser.borrow_mut().take() else {
            break;
        };
        let written = {
            let mut document = host.document.borrow_mut();
            match until {
                Until::InsertionPoint => parser.resume_to_insertion_point(&mut document, CHUNK),
                Until::End => parser.resume_to_end(&mut document, CHUNK),
            }
        };
        let grown = parser.take_growth();
        // Ein fertiger Parser gehört nicht mehr zum Dokument.
        if written != Written::Finished {
            host.top().parser.borrow_mut().lend(parser);
        }
        charge_written_nodes(agent, host, grown)?;
        event_handlers::apply_parsed(agent, scope, host)?;
        match written {
            Written::InsertionPoint => break,
            Written::More => {}
            // Die *post-connection steps* eines Elements aus dem
            // Geschriebenen, etwa `load` an einem `iframe`, bevor das
            // Markup danach im Dokument steht.
            Written::Connected => inserted::run_post_connection(agent, scope, host)?,
            Written::Finished => {
                finished = true;
                break;
            }
            Written::Script(script) => {
                run_written_script(agent, scope, host, script)?;
                if host.top().parser.borrow().blocking.is_some() {
                    let nesting = host
                        .top()
                        .parser
                        .borrow_mut()
                        .parser_mut()
                        .map_or(0, |parser| parser.nesting_level());
                    if nesting > 0 {
                        break;
                    }
                    run_blocking_scripts(agent, scope, host)?;
                }
            }
        }
    }
    inserted::run_post_connection(agent, scope, host)?;
    if finished {
        the_end(agent, scope, host)?;
    }
    Ok(())
}

/// Das *pending parsing-blocking script*, wenn außen kein Skript des
/// Parsers läuft (Modus „text“, `</script>`, „Otherwise“): Es läuft gleich,
/// eine Ebene tief, mit der Einfügestelle vor dem nächsten Zeichen. Danach
/// ist die Einfügestelle undefiniert, und der Parser verarbeitet bis zum
/// Ende der Eingabe. Das wiederholt sich, solange wieder eins wartet.
fn run_blocking_scripts(agent: &mut Agent, scope: &Scope, host: &Rc<WindowHost>) -> Completion<()> {
    loop {
        let blocking = host.top().parser.borrow_mut().blocking.take();
        let Some(blocking) = blocking else {
            return Ok(());
        };
        with_parser(host, DocumentParser::enter_script);
        let result = run_external(agent, scope, host, blocking);
        with_parser(host, DocumentParser::leave_script);
        with_parser(host, DocumentParser::forget_insertion_point);
        result?;
    }
}

/// *execute the script element* für ein externes klassisches Skript,
/// während schon JavaScript läuft: `error`, wenn es sich nicht laden ließ,
/// sonst läuft es mit dem *ignore-destructive-writes counter* und bekommt
/// danach `load`.
fn run_external(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    blocking: Blocking,
) -> Completion<()> {
    let Some(source) = blocking.source else {
        host.report(
            ReportKind::LoadFailed,
            format!("Skript nicht geladen: {}", blocking.url),
        );
        return fire_at_element(agent, scope, host, blocking.element, "error");
    };
    inserted::spend_units(agent, source.len())?;
    let top = host.top();
    host.ignoring_destructive_writes(&top, || {
        inserted::run_classic(agent, scope, host, &top, blocking.element, &source)
    })?;
    fire_at_element(agent, scope, host, blocking.element, "load")
}

/// *the end* für den Parser von `document.open()`, soweit es gleich
/// geschieht: Er gehört nicht mehr zum Dokument, und das Dokument wird
/// `interactive`. Die `defer`-Skripte, `DOMContentLoaded` und `load`
/// kommen in einer Task danach ([`Task::Reopened`]).
fn the_end(agent: &mut Agent, scope: &Scope, host: &Rc<WindowHost>) -> Completion<()> {
    let result = update_readiness(
        agent,
        scope,
        host,
        &host.top(),
        DocumentReadiness::Interactive,
    );
    host.state.borrow_mut().queue(Task::Reopened);
    result
}

/// Bezahlt die Knoten, die der Parser aus Geschriebenem angelegt hat, ihren
/// Speicher und einen Schritt je 16, und die `grown` Codeeinheiten, um die
/// ältere Knoten gewachsen sind (Text an einem Textknoten, Attribute an
/// `html` und `body`).
pub(crate) fn charge_written_nodes(
    agent: &Agent,
    host: &WindowHost,
    grown: usize,
) -> Completion<()> {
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
    inserted::run_post_connection(agent, scope, host)?;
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
    let scripting = host.has_browsing_context(script);
    let prepared = element::prepare(&mut host.document.borrow_mut(), script, &base, scripting);
    if let Prepared::Inline(source) = &prepared {
        inserted::spend_units(agent, source.len())?;
    } else {
        inserted::spend_units(agent, 0)?;
    }
    match schedule(agent, host, script, prepared, &base)? {
        Some(source) => inserted::run_classic(agent, scope, host, &host.top(), script, &source),
        None => Ok(()),
    }
}

/// Wendet `change` auf den geliehenen Parser an, wenn er da ist.
fn with_parser(host: &WindowHost, change: fn(&mut DocumentParser)) {
    if let Some(parser) = host.top().parser.borrow_mut().parser_mut() {
        change(parser);
    }
}
