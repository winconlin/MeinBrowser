//! Skripte und Frames, die ein Skript einfügt (HTML, Abschnitt 4.12.1.1
//! und 4.8.5).
//!
//! Das Dokument meldet ein `script`, wenn seine *post-connection steps*
//! oder *children changed steps* es vorbereiten wollen, ein `iframe`, das
//! in ein Dokument kommt oder es verlässt, und eins, dessen `src`, `srcdoc`
//! oder `name` sich ändert ([`mb_dom::Document::take_post_connection`],
//! [`mb_dom::Document::take_removed_frames`],
//! [`mb_dom::Document::take_frame_changes`]). Nach jedem Algorithmus, der
//! den Baum ändert, arbeiten die Bindings die Meldungen ab
//! ([`run_post_connection`]), die Ereignisschleife nach den Mikroaufgaben
//! des Dokuments und die Seite an jeder Pause des Parsers: erst die Frames,
//! die gingen ([`super::frames`]), dann die geänderten, dann die Skripte
//! und Frames, die kamen.
//!
//! Ein Skript läuft im Realm des Fensters seines Dokuments; Module und
//! Importmaps gehören zu dessen Modulkarte ([`super::modules`]).
//!
//! - Ein eingebettetes klassisches Skript läuft sofort, mitten im Aufruf,
//!   der es einfügte (*immediately execute the script element, even if
//!   other scripts are already executing*), mit der Quote, die gerade gilt.
//!   Eine Ausnahme darin wird gemeldet und endet nur dieses Skript; eine
//!   verbrauchte Quote und voller Speicher enden auch das Skript außen.
//!   Weil dann noch JavaScript läuft, kommt danach kein Checkpoint
//!   (*clean up after running script*).
//! - Externe Skripte und Module laufen in einer eigenen Task und halten bis
//!   dahin `load` auf. Dateien sind sofort geladen, also ist die
//!   Reihenfolge der Warteschlange auch die *in order as soon as
//!   possible*.
//! - Eine eingebettete Importmap gilt sofort.

#![forbid(unsafe_code)]

use std::rc::Rc;

use mb_dom::NodeId;
use mb_js::agent::{Abrupt, Agent, Completion, ErrorKind};
use mb_js::heap::Scope;
use mb_js::parser::SyntaxError;
use mb_js::platform::idl::UNITS_PER_HOST_STEP;
use mb_js::realm::RealmId;
use mb_js::script::ScriptError;
use mb_js::value::Value;
use mb_url::Url;

use super::ReportKind;
use super::element::{self, ModuleSource, Prepared};
use super::frames::{connect_frame, disconnect_frame, frame_attribute_changed};
use super::host::{Task, WindowHost, error_name, report_error, report_exception};
use super::modules::{self, ModuleScript};
use super::windows::WindowState;
use crate::bindings::custom_elements::enqueue_tree_reactions;

/// Reiht zuerst die Upgrades und Rückrufe der Custom Elements ein, die ins
/// Dokument kamen, es verließen, übernommen oder kopiert wurden oder deren
/// Attribute sich änderten (vor den *post-connection steps*;
/// [`enqueue_tree_reactions`]). Räumt dann die Frames ab, die das
/// Dokument verlassen haben, bereitet die `script` vor, die das Dokument
/// seit dem letzten Mal gemeldet hat, und legt die Fenster der `iframe`
/// an, in ihrer Reihenfolge; was sofort läuft, läuft. Die Listen werden
/// vorher ganz herausgenommen: Fügt ein Skript dabei selbst Skripte ein,
/// laufen die in seinem Aufruf, vor den übrigen hier, wie im Standard.
pub(crate) fn run_post_connection(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
) -> Completion<()> {
    enqueue_tree_reactions(agent, scope, host)?;
    let (removed, connected, changed) = {
        let mut document = host.document.borrow_mut();
        if !document.has_post_connection()
            && !document.has_removed_frames()
            && !document.has_frame_changes()
        {
            return Ok(());
        }
        (
            document.take_removed_frames(),
            document.take_post_connection(),
            document.take_frame_changes(),
        )
    };
    for iframe in removed {
        disconnect_frame(agent, host, iframe);
    }
    for (iframe, attribute) in changed {
        frame_attribute_changed(agent, scope, host, iframe, attribute)?;
    }
    for node in connected {
        let frame = host
            .document
            .borrow()
            .element(node)
            .is_some_and(|element| element.is_html("iframe"));
        if frame {
            connect_frame(agent, scope, host, node)?;
        } else {
            prepare_and_run(agent, scope, host, node)?;
        }
    }
    Ok(())
}

/// Bezahlt die Kopie von `units` Codeeinheiten Quelltext, mindestens einen
/// Schritt für das Vorbereiten.
pub(super) fn spend_units(agent: &Agent, units: usize) -> Completion<()> {
    let steps = units.div_ceil(UNITS_PER_HOST_STEP).max(1);
    agent.spend_host_steps(u64::try_from(steps).unwrap_or(u64::MAX))
}

/// *prepare the script element* für ein gemeldetes `script` und was danach
/// kommt.
fn prepare_and_run(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    script: NodeId,
) -> Completion<()> {
    let window = host.browsing_window(script);
    let base = match &window {
        Some(window) => host.module_base(window),
        None => host.base_of(script),
    };
    let prepared = element::prepare(
        &mut host.document.borrow_mut(),
        script,
        &base,
        window.is_some(),
    );
    let Some(window) = window else {
        return agent.spend_host_steps(1);
    };
    match prepared {
        Prepared::Skip => agent.spend_host_steps(1),
        Prepared::Inline(source) => {
            spend_units(agent, source.len())?;
            run_classic(agent, scope, host, &window, script, &source)
        }
        Prepared::External { url, encoding, .. } => {
            spend_units(agent, 0)?;
            let source = host.load_classic_script(&url, encoding, window.encoding());
            spend_units(agent, source.as_ref().map_or(0, Vec::len))?;
            host.queue_script_task(
                &window,
                Task::Script {
                    window: window.id,
                    element: script,
                    source,
                    url: url.serialize(false),
                },
            );
            Ok(())
        }
        Prepared::Module { source, .. } => {
            let external = matches!(source, ModuleSource::External(_));
            let source = match &source {
                ModuleSource::Inline(text) => {
                    spend_units(agent, text.len())?;
                    Ok(text.as_slice())
                }
                ModuleSource::External(url) => {
                    spend_units(agent, 0)?;
                    Err(url)
                }
            };
            let graph = load_module_graph(agent, host, &window, source)?;
            host.queue_script_task(
                &window,
                Task::Module {
                    window: window.id,
                    element: script,
                    external,
                    script: graph,
                },
            );
            Ok(())
        }
        Prepared::ImportMap(source) => {
            spend_units(agent, source.len())?;
            register_import_map(host, &window, &source, &base);
            Ok(())
        }
        Prepared::Error(message) => {
            spend_units(agent, 0)?;
            host.queue_element_error(script, message);
            Ok(())
        }
    }
}

/// *execute the script element* für ein eingebettetes klassisches Skript
/// im Fenster `window`, während schon JavaScript läuft: mit dem Element als
/// `document.currentScript` und ohne Checkpoint danach.
pub(super) fn run_classic(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    window: &WindowState,
    element: NodeId,
    source: &[u16],
) -> Completion<()> {
    let realm = window.realm;
    // In einem Shadow Tree bleibt `currentScript` *null*.
    let current = {
        let document = host.document.borrow();
        (!document.is_shadow_root(document.root_of(element))).then_some(element)
    };
    let old = window.current_script.replace(current);
    let result = agent.evaluate_script(scope, realm, source).map(|_| ());
    window.current_script.set(old);
    match result {
        Ok(()) => Ok(()),
        Err(ScriptError::Syntax(error)) => report_syntax_error(agent, scope, host, realm, error),
        Err(
            ScriptError::Unsupported(position) | ScriptError::Abrupt(Abrupt::Unsupported(position)),
        ) => {
            report_unsupported(host, position);
            Ok(())
        }
        Err(ScriptError::Abrupt(Abrupt::Throw)) => {
            match report_exception(agent, scope, host, realm) {
                // Wirft *report an exception* selbst, ist das nicht mehr zu
                // melden.
                Err(Abrupt::Throw) => {
                    let _ = agent.take_exception(scope);
                    Ok(())
                }
                other => other,
            }
        }
        Err(ScriptError::Abrupt(abrupt)) => Err(abrupt),
    }
}

/// Meldet etwas, das mb-js noch nicht übersetzen kann.
pub(super) fn report_unsupported(host: &WindowHost, position: usize) {
    host.report(
        ReportKind::Unsupported,
        format!("nicht unterstützt an Codeeinheit {position}"),
    );
}

/// *error to rethrow* eines klassischen Skripts mit frühem Fehler: ein
/// SyntaxError aus dem Realm des Fensters, die Meldung mit der Stelle
/// (*report an exception*).
pub(super) fn report_syntax_error(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    realm: RealmId,
    error: SyntaxError,
) -> Completion<()> {
    let message = format!(
        "{} bei Codeeinheit {}",
        error_name(ErrorKind::SyntaxError),
        error.position
    );
    let _ = agent.throw_error(ErrorKind::SyntaxError);
    let value = match agent.take_exception_value(scope, realm)? {
        Some(value) => value,
        None => agent.heap().local(scope, Value::NULL),
    };
    report_error(agent, scope, host, realm, message, value)
}

/// Lädt den Graphen eines Modulskripts, eingebettet mit seinem Quelltext
/// oder extern mit seiner URL. Lässt sich ein Modul nicht laden, kommt das
/// in den Bericht (statt `error` am Element), und es gibt `None`.
pub(super) fn load_module_graph(
    agent: &mut Agent,
    host: &WindowHost,
    window: &WindowState,
    source: Result<&[u16], &Url>,
) -> Completion<Option<ModuleScript>> {
    let modules = &window.modules;
    let realm = window.realm;
    let result = match source {
        Ok(source) => modules::fetch_inline_graph(modules, agent, realm, source)?,
        Err(url) => modules::fetch_external_graph(modules, agent, realm, url)?,
    };
    if result.is_none() {
        let name = match source {
            Ok(_) => "eingebettetes Modul".to_owned(),
            Err(url) => url.serialize(false),
        };
        host.report(
            ReportKind::LoadFailed,
            format!("Modulgraph nicht geladen: {name}"),
        );
    }
    Ok(result)
}

/// *register an import map* für eine eingebettete Importmap im Fenster
/// `window` mit der Basis-URL `base`. Lässt sie sich nicht lesen, kommt das
/// in den Bericht.
pub(super) fn register_import_map(
    host: &WindowHost,
    window: &WindowState,
    source: &[u16],
    base: &Url,
) {
    let source = String::from_utf16_lossy(source);
    let result = window
        .modules
        .borrow_mut()
        .register_import_map(&source, base);
    if let Err(message) = result {
        host.report(ReportKind::Exception, message);
    }
}
