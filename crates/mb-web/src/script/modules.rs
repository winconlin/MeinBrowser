//! Modulskripte und Importmaps eines Fensters (HTML, Abschnitte 8.1.4.2,
//! 8.1.5 und 8.1.6.7): die Modulkarte, HostLoadImportedModule und das Laden
//! eines Modulgraphen. Jedes Fenster hat seine eigenen ([`Modules`] in
//! [`super::windows::WindowState`]): Ein Modul gehört zum Realm, in dem es
//! entstand. Bekommt ein Fenster ein neues Dokument, beginnt es mit einer
//! leeren Modulkarte, wie mit einem neuen *environment settings object*.
//!
//! Lokale Dateien liegen sofort vor, also lädt ein Graph in einem Zug, und
//! [`Agent::load_requested_modules`] ist bei der Rückkehr schon fertig. Ein
//! Fetch liefert für Dateien keinen MIME-Typ; hier entscheidet die Endung:
//! `.json` ist JSON, alles andere JavaScript. Ein Modul, dessen Art nicht
//! zur Anfrage passt, lädt nicht, wie bei einem falschen MIME-Typ.
//!
//! Der Zustand liegt in einer `RefCell` im Host. Ausgeliehen wird er nie
//! über einen Aufruf in `mb-js` hinweg, der weiterlädt oder JavaScript
//! ausführt (RS-10).

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use mb_js::PromiseState;
use mb_js::agent::{Abrupt, Agent, Completion, ErrorKind, Exception};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::conversion::to_string;
use mb_js::heap::{Local, Scope};
use mb_js::module::{ModuleId, ModuleRequest, Referrer};
use mb_js::platform;
use mb_js::platform::idl::string_units;
use mb_js::realm::RealmId;
use mb_js::script::ScriptError;
use mb_url::Url;

use super::ReportKind;
use super::host::{describe, error_name, window_host};
use super::import_map::{ImportMap, ImportMapError, ResolvedModule, parse_import_map_string};

/// Lädt eine Datei für die Seite, aus ihrem Budget; `None`, wenn es nicht
/// geht.
pub(crate) type LoadFile = Box<dyn Fn(&Url) -> Option<Vec<u8>>>;

/// [`LoadFile`], geteilt von allen Fenstern der Seite.
pub(crate) type SharedLoad = Rc<dyn Fn(&Url) -> Option<Vec<u8>>>;

/// Die Art eines Moduls (*module type*). CSS- und Textmodule kommen später.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum ModuleType {
    /// *javascript-or-wasm*, ohne WebAssembly.
    JavaScript,
    Json,
}

/// Ein Fehler, den ein Modulskript beim Ausführen meldet, statt zu laufen
/// (*error to rethrow*): ein Parse-Fehler, ein Bezeichner, der sich nicht
/// auflösen lässt, oder ein Fehler beim Linken.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Failure {
    pub(crate) kind: ReportKind,
    pub(crate) message: String,
}

impl Failure {
    fn exception(message: String) -> Failure {
        Failure {
            kind: ReportKind::Exception,
            message,
        }
    }
}

/// Ein Modulskript mit fertig geladenem und gelinktem Graphen, oder dem
/// Fehler, den es beim Ausführen meldet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ModuleScript(pub(crate) Result<ModuleId, Failure>);

/// Ein Eintrag der Modulkarte. Was sich nicht laden ließ, steht nicht
/// darin, wie im Standard.
enum Entry {
    Module(ModuleId),
    Failed(Failure),
}

/// Was ein Fenster über seine Module weiß.
pub(crate) struct Modules {
    load: SharedLoad,
    /// Die Basis-URL des Dokuments, für `import()` aus klassischen
    /// Skripten und für eingebettete Module.
    document_base: Url,
    import_map: ImportMap,
    /// *resolved module set*
    resolved: BTreeSet<ResolvedModule>,
    /// *module map*, nach URL mit Fragment und Art.
    map: BTreeMap<(String, ModuleType), Entry>,
    /// Die Basis-URL jedes Moduls: seine URL, bei einem eingebetteten die
    /// des Dokuments.
    bases: BTreeMap<ModuleId, Url>,
    /// Der erste *error to rethrow* beim Laden des Graphen gerade
    /// (*loadState.[[ErrorToRethrow]]*).
    rethrow: Option<Failure>,
}

impl Modules {
    pub(crate) fn new(load: SharedLoad, document_base: Url) -> Modules {
        Modules {
            load,
            document_base,
            import_map: ImportMap::default(),
            resolved: BTreeSet::new(),
            map: BTreeMap::new(),
            bases: BTreeMap::new(),
            rethrow: None,
        }
    }

    /// Leere Module für ein neues Dokument mit der Basis-URL
    /// `document_base`, die Dateien wie diese laden.
    pub(crate) fn fresh(&self, document_base: Url) -> Modules {
        Modules::new(Rc::clone(&self.load), document_base)
    }

    pub(crate) fn set_document_base(&mut self, base: Url) {
        self.document_base = base;
    }

    /// Die Basis-URL eines Moduls.
    pub(crate) fn base(&self, module: ModuleId) -> Option<&Url> {
        self.bases.get(&module)
    }

    /// *register an import map*: Eine Importmap, die sich nicht lesen
    /// lässt, kommt als Fehler zurück, den der Aufrufer meldet.
    pub(crate) fn register_import_map(&mut self, source: &str, base: &Url) -> Result<(), String> {
        match parse_import_map_string(source, base) {
            Ok(map) => {
                self.import_map.merge(map, &self.resolved);
                Ok(())
            }
            Err(error @ (ImportMapError::Syntax(_) | ImportMapError::Type(_))) => {
                Err(error.to_string())
            }
        }
    }

    /// *resolve a module specifier* mit `base`; ein Erfolg kommt ins
    /// *resolved module set*.
    fn resolve(&mut self, base: &Url, specifier: &str) -> Result<Url, String> {
        let (url, record) = self.import_map.resolve(base, specifier)?;
        self.resolved.insert(record);
        Ok(url)
    }
}

/// Der erste Fehler eines Graphen bleibt.
fn set_rethrow(modules: &RefCell<Modules>, failure: Failure) {
    modules.borrow_mut().rethrow.get_or_insert(failure);
}

/// Der Fehler, den der Agent nach [`Abrupt::Throw`] hält, als Text.
fn failure_from_exception(agent: &mut Agent, scope: &Scope) -> Completion<Failure> {
    let message = match agent.take_exception(scope) {
        Some(Exception::Error(kind)) => error_name(kind).to_owned(),
        Some(Exception::Value(value)) => describe(agent, scope, value)?,
        None => "Ausnahme ohne Text".to_owned(),
    };
    Ok(Failure::exception(message))
}

/// HostLoadImportedModule: die Art aus dem Attribut `type`, die URL aus
/// der Importmap, dann das Modul aus der Modulkarte oder neu geladen. Ein
/// Bezeichner, der sich nicht auflösen lässt, und ein Modul mit
/// Parse-Fehler werden zum *error to rethrow* des Graphen; was sich nicht
/// laden lässt, nicht.
pub(super) fn load_imported_module(
    modules: &RefCell<Modules>,
    agent: &mut Agent,
    scope: &Scope,
    referrer: Referrer,
    request: &ModuleRequest,
) -> Completion<ModuleId> {
    let module_type = match request.attribute("type") {
        None => ModuleType::JavaScript,
        Some(value) if value.iter().copied().eq("json".encode_utf16()) => ModuleType::Json,
        // *module type allowed* ist falsch: wie ein Fehler beim Laden.
        Some(_) => return Err(agent.throw_error(ErrorKind::TypeError)),
    };
    let specifier = String::from_utf16_lossy(&request.specifier);
    let resolved = {
        let mut state = modules.borrow_mut();
        let base = match referrer {
            Referrer::Module(module) => state.bases.get(&module).cloned(),
            Referrer::Realm(_) => None,
        }
        .unwrap_or_else(|| state.document_base.clone());
        state.resolve(&base, &specifier)
    };
    let url = match resolved {
        Ok(url) => url,
        Err(message) => {
            set_rethrow(modules, Failure::exception(format!("TypeError: {message}")));
            return Err(agent.throw_error(ErrorKind::TypeError));
        }
    };
    let realm = match referrer {
        Referrer::Module(module) => agent.module_realm(module),
        Referrer::Realm(realm) => Some(realm),
    };
    let Some(realm) = realm else {
        return Err(agent.throw_error(ErrorKind::TypeError));
    };
    match fetch_module(modules, agent, scope, realm, &url, module_type)? {
        Some(Ok(module)) => Ok(module),
        Some(Err(failure)) => {
            set_rethrow(modules, failure);
            Err(agent.throw_error(ErrorKind::SyntaxError))
        }
        None => Err(agent.throw_error(ErrorKind::TypeError)),
    }
}

/// *fetch a single module script*: `None`, wenn es sich nicht laden lässt
/// oder nicht die erwartete Art hat, sonst das Modul oder sein
/// Parse-Fehler.
fn fetch_module(
    modules: &RefCell<Modules>,
    agent: &mut Agent,
    scope: &Scope,
    realm: RealmId,
    url: &Url,
    module_type: ModuleType,
) -> Completion<Option<Result<ModuleId, Failure>>> {
    let key = (url.serialize(false), module_type);
    let bytes = {
        let state = modules.borrow();
        match state.map.get(&key) {
            Some(Entry::Module(module)) => return Ok(Some(Ok(*module))),
            Some(Entry::Failed(failure)) => return Ok(Some(Err(failure.clone()))),
            None => (state.load)(url),
        }
    };
    let Some(bytes) = bytes else {
        return Ok(None);
    };
    let json = url.pathname().to_ascii_lowercase().ends_with(".json");
    if json != (module_type == ModuleType::Json) {
        return Ok(None);
    }
    let units: Vec<u16> = mb_encoding::utf8_decode(&bytes).encode_utf16().collect();
    let parsed = match module_type {
        ModuleType::JavaScript => parse_javascript(agent, scope, realm, &units, &key.0)?,
        ModuleType::Json => match agent.parse_json_module(scope, realm, &units) {
            Ok(module) => Ok(module),
            Err(Abrupt::Throw) => Err(failure_from_exception(agent, scope)?),
            Err(abrupt) => return Err(abrupt),
        },
    };
    let mut state = modules.borrow_mut();
    match &parsed {
        Ok(module) => {
            state.map.insert(key, Entry::Module(*module));
            state.bases.insert(*module, url.clone());
        }
        Err(failure) => {
            state.map.insert(key, Entry::Failed(failure.clone()));
        }
    }
    Ok(Some(parsed))
}

/// *create a JavaScript module script*: das Modul oder sein Parse-Fehler,
/// für den Bericht mit `name`.
fn parse_javascript(
    agent: &mut Agent,
    scope: &Scope,
    realm: RealmId,
    source: &[u16],
    name: &str,
) -> Completion<Result<ModuleId, Failure>> {
    Ok(match agent.parse_module(scope, realm, source) {
        Ok(module) => Ok(module),
        Err(ScriptError::Syntax(error)) => Err(Failure::exception(format!(
            "{} bei Codeeinheit {} in {name}",
            error_name(ErrorKind::SyntaxError),
            error.position
        ))),
        Err(ScriptError::Unsupported(position)) => Err(Failure {
            kind: ReportKind::Unsupported,
            message: format!("nicht unterstützt an Codeeinheit {position} in {name}"),
        }),
        Err(ScriptError::Abrupt(Abrupt::Throw)) => Err(failure_from_exception(agent, scope)?),
        Err(ScriptError::Abrupt(abrupt)) => return Err(abrupt),
    })
}

/// *fetch an external module script graph*: `None`, wenn sich das Modul
/// oder eins, das es braucht, nicht laden lässt.
pub(super) fn fetch_external_graph(
    modules: &RefCell<Modules>,
    agent: &mut Agent,
    realm: RealmId,
    url: &Url,
) -> Completion<Option<ModuleScript>> {
    agent.scope(|agent, scope| {
        match fetch_module(modules, agent, scope, realm, url, ModuleType::JavaScript)? {
            None => Ok(None),
            Some(Err(failure)) => Ok(Some(ModuleScript(Err(failure)))),
            Some(Ok(module)) => descendants_and_link(modules, agent, scope, module),
        }
    })
}

/// *fetch an inline module script graph* mit der Basis-URL des Dokuments.
pub(super) fn fetch_inline_graph(
    modules: &RefCell<Modules>,
    agent: &mut Agent,
    realm: RealmId,
    source: &[u16],
) -> Completion<Option<ModuleScript>> {
    let base = modules.borrow().document_base.clone();
    agent.scope(|agent, scope| {
        match parse_javascript(agent, scope, realm, source, &base.serialize(false))? {
            Err(failure) => Ok(Some(ModuleScript(Err(failure)))),
            Ok(module) => {
                modules.borrow_mut().bases.insert(module, base);
                descendants_and_link(modules, agent, scope, module)
            }
        }
    })
}

/// *fetch the descendants of and link a module script*
fn descendants_and_link(
    modules: &RefCell<Modules>,
    agent: &mut Agent,
    scope: &Scope,
    module: ModuleId,
) -> Completion<Option<ModuleScript>> {
    modules.borrow_mut().rethrow = None;
    let promise = agent.load_requested_modules(scope, module)?;
    // Das Promise ist ein Werkzeug des Hosts; seine Ablehnung ist kein
    // Fall für `unhandledrejection`.
    agent.mark_promise_handled(scope, promise);
    let rethrow = modules.borrow_mut().rethrow.take();
    match agent.promise_state(promise) {
        Some(PromiseState::Fulfilled) => match agent.link_module(module) {
            Ok(()) => Ok(Some(ModuleScript(Ok(module)))),
            Err(Abrupt::Throw) => Ok(Some(ModuleScript(Err(failure_from_exception(
                agent, scope,
            )?)))),
            Err(abrupt) => Err(abrupt),
        },
        Some(PromiseState::Rejected) => {
            // Das Ablehnen hält die Ausnahme im Promise, nicht im Agenten.
            Ok(rethrow.map(|failure| ModuleScript(Err(failure))))
        }
        // Lokale Dateien laden sofort; ein offenes Promise kommt nicht vor.
        Some(PromiseState::Pending) | None => Ok(None),
    }
}

/// `import.meta.resolve` (HostGetImportMetaProperties): fängt die
/// Basis-URL des Moduls als Zeichenkette ein.
pub(super) static IMPORT_META_RESOLVE: Builtin = Builtin {
    name: "resolve",
    length: 1,
    constructor: false,
    behaviour: import_meta_resolve,
};

fn import_meta_resolve<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let captures = call.captures(agent, scope);
    let base = String::from_utf16_lossy(&string_units(agent, captures));
    let specifier = to_string(agent, scope, call.argument(agent, scope, 0))?;
    let specifier = String::from_utf16_lossy(&string_units(agent, specifier));
    let host = window_host(agent)?;
    // Die Funktion gehört zum Realm ihres Moduls und läuft in ihm.
    let window = match platform::current_realm(agent) {
        Some(realm) => host.window_or_top(realm),
        None => host.top(),
    };
    let resolved = match Url::parse(&base, None) {
        Ok(base) => window.modules.borrow_mut().resolve(&base, &specifier),
        Err(_) => Err(String::new()),
    };
    let Ok(url) = resolved else {
        return Err(agent.throw_error(ErrorKind::TypeError));
    };
    let units: Vec<u16> = url.serialize(false).encode_utf16().collect();
    Ok(agent.heap_mut().alloc_string(scope, &units)?)
}
