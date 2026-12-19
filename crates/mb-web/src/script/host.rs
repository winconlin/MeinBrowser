//! Der Host eines Realms mit `Window`: die Uhr, die Zeitgeber, die
//! Warteschlange der Tasks, die abgelehnten Promises ohne Handler, die
//! Berichte über Fehler und das Dokument der Seite mit den Wrappern seiner
//! Knoten. Die Bindings erreichen ihn über [`window_host`].
//!
//! Der Zustand liegt in `RefCell`s. Ausgeliehen wird er nur, solange kein
//! JavaScript läuft (RS-10); Werte des Heaps hält er als [`Persistent`],
//! bis er sie wieder freigibt. Das Dokument teilt er mit der Seite
//! ([`crate::Page`]), die es zum Parsen und Darstellen ausleiht.

#![forbid(unsafe_code)]

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::rc::Rc;
use std::time::{Duration, Instant};

use mb_base::Budget;
use mb_dom::{Change, Document, NodeId};
use mb_encoding::Encoding;
use mb_js::agent::{Abrupt, Agent, Completion, ErrorKind};
use mb_js::builtin::create_builtin_closure;
use mb_js::conversion::to_string;
use mb_js::heap::{Local, Persistent, Scope};
use mb_js::host::{Host, RejectionOperation, system_time};
use mb_js::key::PropertyKey;
use mb_js::module::{LoadPayload, ModuleId, ModuleRequest, Referrer};
use mb_js::operations::{call, delete_property_or_throw, is_callable};
use mb_js::platform::{self, DOM_EXCEPTION, Serialized};
use mb_js::realm::RealmId;
use mb_js::value::{Kind, Value};
use mb_url::Url;

use super::frames::NavigationTarget;
use super::messaging::WindowOrigin;
use super::modules::{self, IMPORT_META_RESOLVE, ModuleScript, Modules, SharedLoad};
use super::navigate::HistoryHandling;
use super::submission::RequestBody;
use super::windows::{DocumentInfo, NewWindow, WindowState, window_id};
use super::{Clock, DocumentReadiness, MAX_REPORTS, MAX_TIMERS, ReportKind, ScriptReport};
use crate::bindings::associated::Associated;
use crate::bindings::attr::{ATTR, NAMED_NODE_MAP};
use crate::bindings::character_data::{
    CDATA_SECTION, CHARACTER_DATA, COMMENT, PROCESSING_INSTRUCTION, TEXT,
};
use crate::bindings::collections::{
    Collections, HTML_COLLECTION, HTML_FORM_CONTROLS_COLLECTION, HTML_OPTIONS_COLLECTION,
    NODE_LIST, RADIO_NODE_LIST,
};
use crate::bindings::custom_elements::{CUSTOM_ELEMENT_REGISTRY, CustomElements};
use crate::bindings::dataset::DOM_STRING_MAP;
use crate::bindings::document::DOCUMENT;
use crate::bindings::document_fragment::DOCUMENT_FRAGMENT;
use crate::bindings::document_type::DOCUMENT_TYPE;
use crate::bindings::dom_implementation::{DOM_IMPLEMENTATION, XML_DOCUMENT};
use crate::bindings::dom_parsing::{DOM_PARSER, XML_SERIALIZER};
use crate::bindings::element::{
    ELEMENT, HTML_BODY_ELEMENT, HTML_ELEMENT, HTML_FRAME_SET_ELEMENT, HTML_TEMPLATE_ELEMENT,
};
use crate::bindings::element_internals::{CUSTOM_STATE_SET, ELEMENT_INTERNALS, Internals};
use crate::bindings::encoding::{TEXT_DECODER, TEXT_ENCODER};
use crate::bindings::event::{self, ERROR_EVENT, EVENT, PROMISE_REJECTION_EVENT};
use crate::bindings::event_target::{EVENT_TARGET, dispatch, fire_event};
use crate::bindings::file_api::{BLOB, FILE};
use crate::bindings::form_data::{FORM_DATA, FORM_DATA_EVENT};
use crate::bindings::history::HISTORY;
use crate::bindings::html_element::INTERFACES as HTML_INTERFACES;
use crate::bindings::location::LOCATION;
use crate::bindings::measure;
use crate::bindings::messaging::MESSAGE_EVENT;
use crate::bindings::node::{NODE, wrap_option};
use crate::bindings::shadow_root::SHADOW_ROOT;
use crate::bindings::token_list::DOM_TOKEN_LIST;
use crate::bindings::ui_events::{
    self, BEFORE_UNLOAD_EVENT, COMPOSITION_EVENT, CUSTOM_EVENT, FOCUS_EVENT, HASH_CHANGE_EVENT,
    KEYBOARD_EVENT, MOUSE_EVENT, PAGE_TRANSITION_EVENT, SUBMIT_EVENT, TEXT_EVENT, UI_EVENT,
    WHEEL_EVENT,
};
use crate::bindings::url::{URL, URL_SEARCH_PARAMS};
use crate::bindings::validation::VALIDITY_STATE;
use crate::bindings::window::WINDOW;
use crate::page::{BaseTracker, classify_change};

/// So viele Arbeitsschritte darf die Meldung für einen geworfenen Wert
/// kosten (ToString, das ein Objekt mit eigener `toString` aufruft).
/// Festgelegt von diesem Browser.
const REPORT_STEPS: u64 = 100_000;

/// So viele Codeeinheiten hat die Meldung eines Berichts höchstens; der
/// Rest fällt weg. Festgelegt von diesem Browser.
const MESSAGE_UNITS: usize = 4096;

/// Ein Zeitgeber aus `setTimeout` oder `setInterval` in der *map of active
/// timers* (HTML, Abschnitt 8.6).
pub(super) struct Timer {
    /// Das Fenster, zu dessen `Window` er gehört.
    pub(super) window: usize,
    /// Eine Funktion oder eine Zeichenkette mit Quelltext.
    pub(super) handler: Persistent,
    pub(super) arguments: Vec<Persistent>,
    /// Die Wartezeit in Millisekunden, schon angehoben (*timeout*).
    pub(super) timeout: i32,
    pub(super) repeat: bool,
    /// Wann er abläuft, in Millisekunden seit dem Zeitursprung.
    pub(super) due: f64,
    /// Die Reihenfolge des Anlegens; bei gleicher Zeit läuft der ältere
    /// zuerst.
    pub(super) sequence: u64,
    /// *timer nesting level* der Task, die er anstößt.
    pub(super) nesting: u32,
    /// Ob seine Task schon in der Warteschlange steht.
    pub(super) queued: bool,
}

/// Eine Task der Ereignisschleife.
pub(super) enum Task {
    /// Die Task eines abgelaufenen Zeitgebers (*timer task source*).
    Timer { id: i32, nesting: u32 },
    /// *notify about rejected promises*: die Promises, die beim letzten
    /// Checkpoint ohne Handler abgelehnt waren, je mit dem Realm, der bei
    /// der Ablehnung lief (*DOM manipulation task source*).
    Rejections(Vec<(Persistent, RealmId)>),
    /// Ein `async`-Skript, das geladen ist oder nicht (*networking task
    /// source*), mit seinem Element und seiner URL für den Bericht; es hält
    /// `load` im Fenster `window` auf.
    Script {
        window: usize,
        element: NodeId,
        source: Option<Vec<u16>>,
        url: String,
    },
    /// Ein Modulskript mit `async`, dessen Graph geladen ist oder nicht
    /// (*networking task source*), mit seinem Element und ob es extern ist;
    /// es hält `load` im Fenster `window` auf.
    Module {
        window: usize,
        element: NodeId,
        external: bool,
        script: Option<ModuleScript>,
    },
    /// Das Ereignis `error` an einem `script`, das sich nicht vorbereiten
    /// ließ (*prepare the script element*, etwa ein `src`, das keine URL
    /// ist; *DOM manipulation task source*).
    ElementError(NodeId),
    /// *the end*: das Ereignis `DOMContentLoaded` am Dokument des Fensters
    /// mit dieser Nummer (*DOM manipulation task source*).
    ContentLoaded(usize),
    /// *the end*: `readyState` des Dokuments wird `complete`, und das
    /// Ereignis `load` kommt an das Fenster mit dieser Nummer, bei einem
    /// Frame danach an sein `iframe` (*DOM manipulation task source*).
    Load(usize),
    /// *the end* für den Parser von `document.open()` im Fenster mit
    /// dieser Nummer, nachdem er das Dateiende verarbeitet hat und das
    /// Dokument `interactive` ist: die `defer`-Skripte, dann
    /// `DOMContentLoaded` und `load` von Neuem.
    Reopened(usize),
    /// Die Navigation des Frames mit dem Fenster `window` zu einem neuen
    /// Dokument, mit der Nummer der Navigation; eine neuere verdrängt sie
    /// (*navigation and traversal task source*, [`super::navigate`]).
    Navigate {
        window: usize,
        id: u64,
        target: NavigationTarget,
        history: HistoryHandling,
    },
    /// Die geplante Navigation eines abgeschickten `form` mit der Nummer
    /// `id` (*plan to navigate*, *DOM manipulation task source*); was sie
    /// tut, steht in [`WindowHost::planned_navigations`], damit eine
    /// neuere Absendung die Anfrage der alten gleich freigibt
    /// ([`super::submission`]).
    PlannedNavigation { form: NodeId, id: u64 },
    /// Eine `javascript:`-URL im Fenster `window` (*navigate to a
    /// javascript: URL*), mit der Nummer der Navigation; eine neuere
    /// verdrängt sie ([`super::navigate`]). `initial_insertion`: Sie kommt
    /// aus `src` eines gerade eingefügten `iframe`.
    JavascriptUrl {
        window: usize,
        id: u64,
        url: Url,
        initial_insertion: bool,
    },
    /// Das Ereignis `hashchange` am Fenster mit der Nummer `window` nach
    /// dem Sprung zu einem anderen Fragment (*DOM manipulation task
    /// source*).
    HashChange {
        window: usize,
        old_url: String,
        new_url: String,
    },
    /// Das Ereignis `select` an einem `input` oder `textarea`, dessen
    /// Auswahl sich geändert hat (*user interaction task source*).
    Select(NodeId),
    /// Eine Nachricht von `postMessage` an das Fenster mit der Nummer
    /// `window` (*posted message task source*, [`super::messaging`]):
    /// serialisiert, mit der Herkunft und dem Realm des Absenders, dem Ziel
    /// (`None` für `*`) und den Bytes, die sie außerhalb des Heaps belegt.
    Message {
        window: usize,
        message: Serialized,
        origin: String,
        source: RealmId,
        target: Option<WindowOrigin>,
        bytes: usize,
    },
}

/// Was der Host zwischen den Läufen hält.
pub(super) struct State {
    /// Die aktiven Zeitgeber nach Nummer.
    pub(super) timers: BTreeMap<i32, Timer>,
    next_id: i32,
    /// Die Tasks mit ihrer Nummer in der Reihenfolge, in der sie kamen.
    /// Es gibt eine Warteschlange für alle Taskquellen; HTML überlässt die
    /// Wahl zwischen ihnen dem Browser.
    pub(super) tasks: VecDeque<(u64, Task)>,
    next_sequence: u64,
    /// *about-to-be-notified rejected promises list*
    pub(super) rejected: Vec<(Persistent, RealmId)>,
    pub(super) reports: Vec<ScriptReport>,
    /// Wie viele Berichte über [`MAX_REPORTS`] hinaus fehlen.
    pub(super) dropped: usize,
}

impl State {
    fn next_sequence(&mut self) -> u64 {
        let sequence = self.next_sequence;
        self.next_sequence = sequence.saturating_add(1);
        sequence
    }

    /// Stellt eine Task an das Ende der Warteschlange.
    pub(super) fn queue(&mut self, task: Task) {
        let sequence = self.next_sequence();
        self.tasks.push_back((sequence, task));
    }

    /// Die Nummer, die die nächste Task bekommt.
    pub(super) fn sequence_mark(&self) -> u64 {
        self.next_sequence
    }

    /// Eine freie Nummer für einen Zeitgeber, größer als 0.
    fn free_id(&mut self) -> i32 {
        loop {
            let id = self.next_id;
            self.next_id = if id == i32::MAX { 1 } else { id + 1 };
            if !self.timers.contains_key(&id) {
                return id;
            }
        }
    }
}

/// Der Host eines Realms mit `Window`.
pub(crate) struct WindowHost {
    clock: Clock,
    /// Der Zeitursprung auf der monotonen Uhr des Systems.
    start: Instant,
    /// Die Zeit des Systems zum Zeitursprung, in Millisekunden seit 1970.
    base: f64,
    /// Die virtuelle Uhr in Millisekunden seit dem Zeitursprung.
    now: Cell<f64>,
    /// *timer nesting level* der Task, die gerade läuft, wenn sie von
    /// einem Zeitgeber kommt.
    pub(super) nesting: Cell<Option<u32>>,
    pub(super) state: RefCell<State>,
    /// Lädt Dateien für die Seite; die Modulkarten liegen in den Fenstern.
    load: SharedLoad,
    /// Der Speicher mit allen Dokumenten der Seite.
    pub(crate) document: Rc<RefCell<Document>>,
    /// Die Fenster der Seite nach ihrer Nummer, das oberste zuerst
    /// ([`super::windows`]).
    windows: RefCell<Vec<Rc<WindowState>>>,
    /// Das Fenster jedes Dokuments, das eins hat oder hatte.
    document_windows: RefCell<BTreeMap<NodeId, usize>>,
    /// Das Fenster jedes Realms.
    realm_windows: RefCell<BTreeMap<RealmId, usize>>,
    /// Das Fenster jedes `iframe`, das gerade eins zeigt.
    pub(crate) frames: RefCell<BTreeMap<NodeId, usize>>,
    /// Wie viele Fenster je angelegt wurden, auch solche, die es nicht mehr
    /// gibt ([`super::windows::MAX_FRAMES`]).
    pub(crate) created_windows: Cell<usize>,
    /// Die Nummer der letzten Navigation eines Frames.
    navigations: Cell<u64>,
    /// Wie viele Einträge der Verlauf der Seite hat (*joint session
    /// history*, `history.length`): Jede Navigation, die einen Eintrag
    /// hinzufügt, zählt einen mehr ([`super::navigate`]).
    pub(crate) history_length: Cell<u32>,
    /// Die URL, zu der das oberste Fenster zuletzt navigieren wollte; ein
    /// anderes Dokument im obersten Fenster lädt der Einbetter
    /// ([`crate::Page::requested_navigation`]).
    pub(crate) requested_navigation: RefCell<Option<Url>>,
    /// Der Körper dazu, wenn ein Formular mit POST das oberste Fenster
    /// navigieren wollte ([`crate::Page::requested_body`]).
    pub(crate) requested_body: RefCell<Option<RequestBody>>,
    /// Der `WindowProxy`, den der nächste Realm als [[GlobalThisValue]]
    /// bekommt, wenn ein Browsing-Kontext ein neues `Window` bekommt
    /// ([`Host::create_global_this_value`]).
    pub(super) reused_proxy: RefCell<Option<Persistent>>,
    /// Der Realm der Dokumente ohne Fenster, die Skripte anlegten, etwa mit
    /// `createHTMLDocument()`: der, in dem ihr Objekt entstand.
    document_realms: RefCell<BTreeMap<NodeId, RealmId>>,
    /// Die URLs der anderen Dokumente im Speicher, die nicht
    /// `about:blank` haben ([`WindowHost::document_url`]).
    other_urls: RefCell<BTreeMap<NodeId, Url>>,
    /// Der Wrapper jedes Knotens, der schon einen bekam. Wrapper bleiben,
    /// solange die Seite lebt, wie die Knoten im Speicher des Dokuments.
    pub(crate) wrappers: RefCell<BTreeMap<NodeId, Persistent>>,
    /// Die lebenden Sammlungen (`childNodes`, `children`, `getElementsBy…`)
    /// mit ihren Wrappern, die ebenso bleiben.
    pub(crate) collections: RefCell<Collections>,
    /// Die Objekte, die zu einem Element gehören und immer dieselben sind
    /// (`attributes`, `classList`, `dataset`), mit ihren Wrappern, die
    /// ebenso bleiben ([`crate::bindings::associated`]).
    pub(crate) associated: RefCell<BTreeMap<(NodeId, Associated), Persistent>>,
    /// Die Handler aus Attributen von `html`, `body` und `frameset`, die
    /// schon gelten: Elementknoten und Name des Handlers
    /// ([`crate::bindings::event_handlers::apply_parsed`]).
    pub(crate) handler_attributes: RefCell<BTreeSet<(NodeId, &'static str)>>,
    /// Elemente ohne Wrapper, deren Handler aus Attributen `document.open()`
    /// gelöscht hat: Mit dem ersten Wrapper gelten sie nicht wieder
    /// ([`crate::bindings::event_handlers::erase_unwrapped`]).
    pub(crate) erased_handlers: RefCell<BTreeSet<NodeId>>,
    /// Wie viele Bytes Skripte im Dokument belegt haben, und wie viele sie
    /// dürfen ([`super::Scripting::dom_bytes`]).
    dom_bytes: Cell<u64>,
    dom_limit: u64,
    /// Die Grenze für einen Parser von `document.open()`
    /// ([`super::Scripting::parser_bytes`]).
    pub(crate) parser_limit: u64,
    /// Der Teil von `dom_bytes` für den Eingabestrom, in den
    /// `document.write()` schreibt. Der gibt nichts frei; Gutschriften
    /// gehen also nie darunter.
    written_bytes: Cell<u64>,
    /// Bis zu welcher Nummer die Knoten des Dokuments bezahlt sind oder
    /// vom Parser stammen ([`WindowHost::charge_growth`]).
    dom_counted: Cell<usize>,
    /// Die Elemente, deren `click()` gerade läuft (*click in progress
    /// flag*).
    pub(crate) clicking: RefCell<BTreeSet<NodeId>>,
    /// Die `form`, die gerade `submit` feuern (*firing submission
    /// events*).
    pub(crate) submitting: RefCell<BTreeSet<NodeId>>,
    /// Die `form`, die gerade zurückgesetzt werden (*locked for reset*).
    pub(crate) resetting: RefCell<BTreeSet<NodeId>>,
    /// Die Formulare, deren Eintragsliste gerade entsteht (HTML,
    /// *constructing entry list*), solange das Ereignis `formdata` läuft.
    pub(crate) constructing_entry_list: RefCell<BTreeSet<NodeId>>,
    /// Die geplante Navigation je `form` (*planned navigation*). Eine
    /// neuere Absendung ersetzt sie ([`super::submission`]).
    planned_navigations: RefCell<BTreeMap<NodeId, PlannedNavigation>>,
    /// Wie viele Bytes die Anfragen in `planned_navigations` belegen
    /// ([`super::submission::MAX_PLANNED_BYTES`]).
    planned_bytes: Cell<usize>,
    /// Ob die Navigation, die gerade beginnt, die einer geplanten Absendung
    /// ist ([`super::navigate`]).
    pub(crate) form_navigation: Cell<bool>,
    /// Die Elemente, für die das Ereignis `select` schon in der
    /// Warteschlange steht; jedes höchstens einmal.
    pending_select: RefCell<BTreeSet<NodeId>>,
    /// Die Elemente, deren `focus()` gerade läuft (*locked for focus*).
    pub(crate) focus_locked: RefCell<BTreeSet<NodeId>>,
    /// Wie viele Bytes die Nachrichten in der Warteschlange außerhalb des
    /// Heaps belegen ([`super::MAX_MESSAGE_BYTES`]).
    pub(super) message_bytes: Cell<usize>,
    /// Registries, Definitionen und Reaktionen der Custom Elements
    /// ([`crate::bindings::custom_elements`]).
    pub(crate) custom_elements: RefCell<CustomElements>,
    /// Die Daten für ARIAMixin an `ElementInternals` je Element, das sie
    /// gesetzt hat ([`crate::bindings::element_internals`]).
    pub(crate) element_internals: RefCell<BTreeMap<NodeId, Internals>>,
}

/// Eine geplante Navigation eines Formulars (*planned navigation*): Das
/// Fenster `target` navigiert zu `request`, ausgehend vom Fenster `window`,
/// dessen Dokument `document` das Formular beim Absenden hatte.
pub(crate) struct PlannedNavigation {
    /// Die Nummer ihrer Task.
    pub(crate) id: u64,
    pub(crate) window: usize,
    pub(crate) document: NodeId,
    pub(crate) target: usize,
    pub(crate) request: NavigationTarget,
    pub(crate) history: HistoryHandling,
    /// Wie viele Bytes URL und Körper von `request` belegen.
    pub(crate) bytes: usize,
}

/// Was der Host über das Dokument weiß, wenn er entsteht.
pub(crate) struct HostDocument {
    pub(crate) document: Rc<RefCell<Document>>,
    /// Die Grenze aus [`super::Scripting::dom_bytes`].
    pub(crate) dom_limit: u64,
    /// Die Grenze aus [`super::Scripting::parser_bytes`].
    pub(crate) parser_limit: u64,
    pub(crate) url: Url,
    pub(crate) encoding: Encoding,
    pub(crate) base: BaseTracker,
}

impl WindowHost {
    pub(super) fn new(clock: Clock, load: SharedLoad, info: &HostDocument) -> WindowHost {
        let counted = info.document.borrow().len();
        WindowHost {
            clock,
            start: Instant::now(),
            base: system_time(),
            now: Cell::new(0.0),
            nesting: Cell::new(None),
            state: RefCell::new(State {
                timers: BTreeMap::new(),
                next_id: 1,
                tasks: VecDeque::new(),
                next_sequence: 0,
                rejected: Vec::new(),
                reports: Vec::new(),
                dropped: 0,
            }),
            load,
            document: Rc::clone(&info.document),
            windows: RefCell::new(Vec::new()),
            document_windows: RefCell::new(BTreeMap::new()),
            realm_windows: RefCell::new(BTreeMap::new()),
            frames: RefCell::new(BTreeMap::new()),
            created_windows: Cell::new(0),
            navigations: Cell::new(0),
            history_length: Cell::new(1),
            requested_navigation: RefCell::new(None),
            requested_body: RefCell::new(None),
            reused_proxy: RefCell::new(None),
            document_realms: RefCell::new(BTreeMap::new()),
            other_urls: RefCell::new(BTreeMap::new()),
            wrappers: RefCell::new(BTreeMap::new()),
            collections: RefCell::new(Collections::default()),
            associated: RefCell::new(BTreeMap::new()),
            handler_attributes: RefCell::new(BTreeSet::new()),
            erased_handlers: RefCell::new(BTreeSet::new()),
            dom_bytes: Cell::new(0),
            dom_limit: info.dom_limit,
            parser_limit: info.parser_limit,
            written_bytes: Cell::new(0),
            dom_counted: Cell::new(counted),
            clicking: RefCell::new(BTreeSet::new()),
            submitting: RefCell::new(BTreeSet::new()),
            resetting: RefCell::new(BTreeSet::new()),
            constructing_entry_list: RefCell::new(BTreeSet::new()),
            planned_navigations: RefCell::new(BTreeMap::new()),
            planned_bytes: Cell::new(0),
            form_navigation: Cell::new(false),
            pending_select: RefCell::new(BTreeSet::new()),
            focus_locked: RefCell::new(BTreeSet::new()),
            message_bytes: Cell::new(0),
            custom_elements: RefCell::new(CustomElements::default()),
            element_internals: RefCell::new(BTreeMap::new()),
        }
    }

    pub(super) fn clock(&self) -> Clock {
        self.clock
    }

    /// Legt ein Fenster an ([`super::windows`]). Seine Nummer ist die Zahl
    /// der Fenster davor; die bekam das globale Objekt seines Realms schon
    /// beim Anlegen ([`Host::create_global_object`]). Ein Frame kommt zu
    /// den Kindern seines Elternfensters.
    pub(super) fn add_window(&self, info: NewWindow) -> Rc<WindowState> {
        let mut windows = self.windows.borrow_mut();
        let id = windows.len();
        let modules = Modules::new(Rc::clone(&self.load), info.base.current().clone());
        let window = Rc::new(WindowState::new(id, info, modules));
        self.document_windows
            .borrow_mut()
            .insert(window.document(), id);
        self.realm_windows.borrow_mut().insert(window.realm, id);
        if let Some(container) = window.container {
            self.frames.borrow_mut().insert(container, id);
        }
        if let Some(parent) = window.parent.and_then(|parent| windows.get(parent)) {
            parent.children.borrow_mut().push(id);
        }
        windows.push(Rc::clone(&window));
        self.created_windows
            .set(self.created_windows.get().saturating_add(1));
        window
    }

    /// Das Fenster mit der Nummer `id`.
    pub(crate) fn window(&self, id: usize) -> Option<Rc<WindowState>> {
        self.windows.borrow().get(id).cloned()
    }

    /// Die Nummer, die das nächste Fenster bekommt.
    pub(super) fn next_window_id(&self) -> usize {
        self.windows.borrow().len()
    }

    /// Das oberste Fenster, das der Seite. [`super::Scripts::new`] legt es
    /// gleich nach seinem Realm an, bevor ein Skript laufen kann.
    pub(crate) fn top(&self) -> Rc<WindowState> {
        let windows = self.windows.borrow();
        let top = windows
            .first()
            .expect("das oberste Fenster entsteht mit dem Agent");
        Rc::clone(top)
    }

    /// Die Fenster, die noch einen Browsing-Kontext haben.
    pub(crate) fn active_windows(&self) -> Vec<Rc<WindowState>> {
        self.windows
            .borrow()
            .iter()
            .filter(|window| window.is_active())
            .cloned()
            .collect()
    }

    /// Das Fenster des Frames, den `iframe` gerade zeigt.
    pub(crate) fn frame_window(&self, iframe: NodeId) -> Option<Rc<WindowState>> {
        let id = *self.frames.borrow().get(&iframe)?;
        self.window(id).filter(|window| window.is_active())
    }

    /// Ob ein Frame im Dokument von `window` gerade navigiert oder lädt;
    /// das hält sein `load` auf.
    pub(crate) fn has_loading_frames(&self, window: &WindowState) -> bool {
        let children = window.children.borrow().clone();
        children
            .into_iter()
            .filter_map(|child| self.window(child))
            .any(|child| child.loading.get())
    }

    /// Eine neue Nummer für die Navigation eines Frames.
    pub(super) fn next_navigation(&self) -> u64 {
        let id = self.navigations.get().saturating_add(1);
        self.navigations.set(id);
        id
    }

    /// Das Fenster, dessen Dokument `document` ist, auch wenn es nicht mehr
    /// aktiv ist.
    pub(crate) fn window_of_document(&self, document: NodeId) -> Option<Rc<WindowState>> {
        let id = *self.document_windows.borrow().get(&document)?;
        self.window(id)
    }

    /// Gibt dem Fenster `window` das neue Dokument `document`; das `Window`
    /// bleibt ([`super::frames`]). Das alte Dokument hat danach kein
    /// Fenster mehr, behält aber seinen Realm und seine URL.
    pub(super) fn replace_window_document(
        &self,
        window: &WindowState,
        document: NodeId,
        info: DocumentInfo,
    ) {
        let old = window.document();
        self.document_windows.borrow_mut().remove(&old);
        self.document_realms.borrow_mut().insert(old, window.realm);
        self.other_urls.borrow_mut().insert(old, window.url());
        window.replace_document(document, info);
        self.document_windows
            .borrow_mut()
            .insert(document, window.id);
    }

    /// Das aktive Fenster des Dokuments von `node`, also sein
    /// Browsing-Kontext.
    pub(crate) fn browsing_window(&self, node: NodeId) -> Option<Rc<WindowState>> {
        let document = self.document.borrow().node_document(node)?;
        self.window_of_document(document)
            .filter(|window| window.is_active())
    }

    /// Das Fenster, dessen `Window` das globale Objekt von `realm` ist.
    pub(crate) fn window_of_realm(&self, realm: RealmId) -> Option<Rc<WindowState>> {
        let id = *self.realm_windows.borrow().get(&realm)?;
        self.window(id)
    }

    /// Das Fenster von `realm`, sonst das oberste. Jeder Realm der Seite
    /// gehört zu einem Fenster; das oberste ist nur die Rückfallebene.
    pub(crate) fn window_or_top(&self, realm: RealmId) -> Rc<WindowState> {
        self.window_of_realm(realm).unwrap_or_else(|| self.top())
    }

    /// Der Realm, zu dem das Dokument `document` gehört (der Realm seines
    /// Objekts): der seines Fensters; bei einem *inert template document*
    /// der des Dokuments, für dessen `template` es entstand; bei einem, das
    /// ein Skript anlegte, der, in dem das geschah; sonst der des obersten
    /// Fensters.
    pub(crate) fn realm_of_document(&self, document: NodeId) -> RealmId {
        let owner = self
            .document
            .borrow()
            .template_owner(document)
            .unwrap_or(document);
        if let Some(window) = self.window_of_document(owner) {
            return window.realm;
        }
        if let Some(&realm) = self.document_realms.borrow().get(&owner) {
            return realm;
        }
        self.top().realm
    }

    /// Merkt sich den Realm eines Dokuments ohne Fenster, das ein Skript in
    /// `realm` anlegte (`createHTMLDocument()`, `new Document()`,
    /// `DOMParser`).
    pub(crate) fn set_document_realm(&self, document: NodeId, realm: RealmId) {
        if !self.document_windows.borrow().contains_key(&document) {
            self.document_realms.borrow_mut().insert(document, realm);
        }
    }

    /// Der Realm des Objekts von `node` (*relevant realm*): der seines
    /// Dokuments, als er entstand. Er bleibt, auch wenn der Knoten in ein
    /// Dokument eines anderen Fensters umzieht, wie in den Browsern.
    pub(crate) fn node_realm(&self, node: NodeId) -> RealmId {
        let creator = {
            let document = self.document.borrow();
            document.created_in(node).unwrap_or_else(|| document.root())
        };
        self.realm_of_document(creator)
    }

    /// Die URL des Dokuments `document`: die seines Fensters, für die
    /// anderen die gesetzte, sonst `about:blank`.
    pub(crate) fn document_url(&self, document: NodeId) -> Url {
        if let Some(window) = self.window_of_document(document) {
            return window.url();
        }
        self.other_urls
            .borrow()
            .get(&document)
            .cloned()
            .unwrap_or_else(about_blank)
    }

    /// Setzt die URL eines Dokuments ohne Fenster.
    pub(crate) fn set_other_document_url(&self, document: NodeId, url: Url) {
        if !self.document_windows.borrow().contains_key(&document) {
            self.other_urls.borrow_mut().insert(document, url);
        }
    }

    /// Ob das Dokument von `node` einen Browsing-Kontext hat: das der Seite
    /// und die der Frames, solange ihr `iframe` im Dokument steckt. In den
    /// anderen sind Skripte abgeschaltet (HTML, *scripting is disabled*).
    pub(crate) fn has_browsing_context(&self, node: NodeId) -> bool {
        self.browsing_window(node).is_some()
    }

    /// Die Basis-URL für `node`: in einem Dokument mit Fenster
    /// [`WindowHost::window_base`], in den anderen bisher die URL ihres
    /// Dokuments (*fallback base URL*); ein `base` zählt dort noch nicht.
    pub(crate) fn base_of(&self, node: NodeId) -> Url {
        let document = self.document.borrow().document_of(node);
        match self.window_of_document(document) {
            Some(window) => self.window_base(&window),
            None => self.document_url(document),
        }
    }

    /// Die *fallback base URL* des Dokuments von `node`: bei einem Frame mit
    /// `about:blank` die Basis-URL des Dokuments, in dem er entstand
    /// (*about base URL*), sonst die URL des Dokuments.
    pub(crate) fn fallback_base_url(&self, node: NodeId) -> Url {
        let document = self.document.borrow().document_of(node);
        match self.window_of_document(document) {
            Some(window) => window.fallback_base(),
            None => self.document_url(document),
        }
    }

    /// Die Kodierung des Dokuments von `node`: die seines Fensters;
    /// Dokumente, die Skripte anlegen, haben UTF-8.
    pub(crate) fn encoding_of(&self, node: NodeId) -> Encoding {
        let document = self.document.borrow().document_of(node);
        self.window_of_document(document)
            .map_or(Encoding::Utf8, |window| window.encoding())
    }

    /// Stellt das Ereignis `hashchange` am Fenster `window` mit alter und
    /// neuer URL in die Warteschlange (*DOM manipulation task source*).
    pub(crate) fn queue_hash_change(&self, window: usize, old_url: String, new_url: String) {
        self.state.borrow_mut().queue(Task::HashChange {
            window,
            old_url,
            new_url,
        });
    }

    /// Stellt das Ereignis `select` an `element` in die Warteschlange,
    /// wenn es dort nicht schon steht. So hält die Warteschlange für jedes
    /// Element höchstens eins, auch wenn ein Skript die Auswahl in einer
    /// Schleife ändert; das Ereignis sagt ohnehin nur, dass sie sich
    /// geändert hat.
    pub(crate) fn queue_select(&self, element: NodeId) {
        if self.pending_select.borrow_mut().insert(element) {
            self.state.borrow_mut().queue(Task::Select(element));
        }
    }

    /// Nimmt `element` aus den wartenden `select`, bevor sein Ereignis
    /// kommt.
    pub(super) fn take_select(&self, element: NodeId) {
        self.pending_select.borrow_mut().remove(&element);
    }

    /// Die Basis-URL des Dokuments von `window` nach allen Änderungen bis
    /// jetzt.
    pub(crate) fn window_base(&self, window: &WindowState) -> Url {
        self.drain_journal();
        window.base(&self.document.borrow())
    }

    /// Die Basis-URL des Dokuments der Seite nach allen Änderungen bis
    /// jetzt; auch ihre Module lösen danach auf.
    pub(crate) fn document_base(&self) -> Url {
        self.module_base(&self.top())
    }

    /// Wie [`WindowHost::window_base`], und die Module des Fensters lösen
    /// danach auf.
    pub(crate) fn module_base(&self, window: &WindowState) -> Url {
        let base = self.window_base(window);
        window.modules.borrow_mut().set_document_base(base.clone());
        base
    }

    /// Lädt die Datei hinter `url` aus dem Budget der Seite.
    pub(crate) fn load_file(&self, url: &Url) -> Option<Vec<u8>> {
        (self.load)(url)
    }

    /// *execute the script element*, Schritt 2: ob `script` seit *prepare
    /// the script element* in ein anderes Dokument zog
    /// (*preparation-time document*). Dann läuft es nicht, weder in seinem
    /// alten noch in seinem neuen Fenster.
    pub(crate) fn moved_since_preparation(&self, script: NodeId) -> bool {
        let document = self.document.borrow();
        let prepared = document
            .script_flags(script)
            .and_then(|flags| flags.preparation_document);
        prepared != document.node_document(script)
    }

    /// Die Fenster der Frames im Dokument von `window`, in der Reihenfolge
    /// ihrer `iframe` im Baum (*document-tree child navigables*). Die Liste
    /// bleibt, bis sich der Baum ändert; das Sortieren kostet Quote nach
    /// den Knoten, die es ansieht.
    pub(crate) fn child_windows(
        &self,
        agent: &Agent,
        window: &WindowState,
    ) -> Completion<Vec<usize>> {
        let version = self.document.borrow().tree_version();
        if let Some((cached, list)) = &*window.ordered.borrow()
            && *cached == version
        {
            return Ok(list.clone());
        }
        let containers: Vec<(NodeId, usize)> = window
            .children
            .borrow()
            .iter()
            .filter_map(|&id| Some((self.window(id)?.container?, id)))
            .collect();
        let mut keyed = Vec::with_capacity(containers.len());
        if containers.len() > 1 {
            let document = self.document.borrow();
            for (container, id) in containers {
                let path = measure(agent, |work| tree_path(&document, container, work))?;
                keyed.push((path, id));
            }
            keyed.sort();
        } else {
            keyed.extend(containers.into_iter().map(|(_, id)| (Vec::new(), id)));
        }
        let list: Vec<usize> = keyed.into_iter().map(|(_, id)| id).collect();
        *window.ordered.borrow_mut() = Some((version, list.clone()));
        Ok(list)
    }

    /// Verteilt die Einträge im Journal des Speichers auf die Fenster der
    /// Dokumente, die sie betreffen ([`WindowState::note_change`]), und
    /// nimmt sie heraus; sonst wüchse es mit jeder Änderung. Änderungen an
    /// Dokumenten ohne Fenster zählen für keine Basis-URL.
    fn drain_journal(&self) {
        let mut document = self.document.borrow_mut();
        let changes = document.take_changes();
        if changes.is_empty() {
            return;
        }
        let windows = self.windows.borrow();
        let by_document = self.document_windows.borrow();
        for change in changes {
            let node = match change {
                Change::Inserted(node) | Change::Attributes(node) | Change::Data(node) => node,
                Change::Removed { parent, .. } => parent,
            };
            let Some(owner) = document.node_document(node) else {
                continue;
            };
            let window = by_document.get(&owner).and_then(|&id| windows.get(id));
            if let Some(window) = window {
                let (inserted, moved) = classify_change(&document, change, owner);
                window.note_change(inserted, moved);
            }
        }
    }

    /// Bezahlt `bytes` neue Bytes im Dokument aus der Grenze
    /// ([`super::DOM_BYTES`]); reicht sie nicht, ist der Speicher der Seite
    /// erschöpft, wie bei vollem Heap.
    pub(crate) fn charge_dom_bytes(&self, bytes: u64) -> Completion<()> {
        let total = self.dom_bytes.get().saturating_add(bytes);
        if total > self.dom_limit {
            return Err(Abrupt::OutOfMemory);
        }
        self.dom_bytes.set(total);
        Ok(())
    }

    /// Ob `bytes` neue Bytes noch in die Grenze passten, ohne sie zu
    /// bezahlen; so muss etwa `cloneNode` einen großen Baum nicht erst
    /// kopieren, um zu merken, dass er zu groß ist.
    pub(crate) fn check_dom_bytes(&self, bytes: u64) -> Completion<()> {
        if self.dom_bytes.get().saturating_add(bytes) > self.dom_limit {
            return Err(Abrupt::OutOfMemory);
        }
        Ok(())
    }

    /// *plan to navigate*: ersetzt die geplante Navigation von `form` durch
    /// `planned`. Die Anfragen aller geplanten Navigationen dürfen außerhalb
    /// des Heaps zusammen höchstens
    /// [`super::submission::MAX_PLANNED_BYTES`] belegen; reicht das nicht,
    /// ist der Speicher der Seite erschöpft, und die alte bleibt nicht.
    pub(crate) fn plan_navigation(
        &self,
        form: NodeId,
        planned: PlannedNavigation,
    ) -> Completion<()> {
        let mut navigations = self.planned_navigations.borrow_mut();
        if let Some(old) = navigations.remove(&form) {
            self.planned_bytes
                .set(self.planned_bytes.get().saturating_sub(old.bytes));
        }
        let total = self.planned_bytes.get().saturating_add(planned.bytes);
        if total > super::submission::MAX_PLANNED_BYTES {
            return Err(Abrupt::OutOfMemory);
        }
        self.planned_bytes.set(total);
        navigations.insert(form, planned);
        Ok(())
    }

    /// Nimmt die geplante Navigation von `form` heraus, wenn sie noch die
    /// mit der Nummer `id` ist.
    pub(crate) fn take_planned_navigation(
        &self,
        form: NodeId,
        id: u64,
    ) -> Option<PlannedNavigation> {
        let mut navigations = self.planned_navigations.borrow_mut();
        if navigations.get(&form)?.id != id {
            return None;
        }
        let planned = navigations.remove(&form)?;
        self.planned_bytes
            .set(self.planned_bytes.get().saturating_sub(planned.bytes));
        Some(planned)
    }

    /// Verwirft die geplanten Navigationen, die das Fenster `window`
    /// navigieren würden.
    pub(crate) fn cancel_planned_navigations(&self, window: usize) {
        let mut freed = 0usize;
        self.planned_navigations.borrow_mut().retain(|_, planned| {
            let keep = planned.target != window;
            if !keep {
                freed = freed.saturating_add(planned.bytes);
            }
            keep
        });
        self.planned_bytes
            .set(self.planned_bytes.get().saturating_sub(freed));
    }

    /// Bezahlt `bytes` für Text, der in den Eingabestrom des Parsers kommt
    /// (`document.write()`), wie [`WindowHost::charge_dom_bytes`], aber für
    /// immer: Was daraus wird, kann der Parser auch nach dem Skript parsen,
    /// ohne es zu bezahlen, und gibt ein Skript diese Daten frei, bleibt der
    /// Eingabestrom doch belegt.
    pub(crate) fn charge_written_bytes(&self, bytes: u64) -> Completion<()> {
        self.charge_dom_bytes(bytes)?;
        self.written_bytes
            .set(self.written_bytes.get().saturating_add(bytes));
        Ok(())
    }

    /// Gibt `bytes` zurück, etwa wenn neue Daten alte ersetzen, aber nie
    /// den Eingabestrom ([`WindowHost::charge_written_bytes`]).
    pub(crate) fn credit_dom_bytes(&self, bytes: u64) {
        let rest = self.dom_bytes.get().saturating_sub(bytes);
        self.dom_bytes.set(rest.max(self.written_bytes.get()));
    }

    /// Bezahlt alle Knoten, die seit der letzten Abrechnung ins Dokument
    /// kamen, aus der Grenze ([`crate::bindings::tree_bytes`]). Das
    /// Dokument gibt keinen Knoten frei; was seine Algorithmen nebenbei
    /// anlegen, etwa Kopien für `selectedcontent`, zählt also mit. Bindings
    /// rufen das nach jedem Algorithmus, der Knoten anlegen kann, die
    /// Ereignisschleife nach den Mikroaufgaben des Dokuments.
    pub(crate) fn charge_growth(&self) -> Completion<()> {
        let size = {
            let document = self.document.borrow();
            let since = self.dom_counted.replace(document.len());
            if document.len() <= since {
                return Ok(());
            }
            document.measure_created(since)
        };
        self.charge_dom_bytes(crate::bindings::tree_bytes(size))
    }

    /// Wie viele Knoten seit der letzten Abrechnung dazukamen.
    pub(crate) fn uncounted_nodes(&self) -> usize {
        self.document
            .borrow()
            .len()
            .saturating_sub(self.dom_counted.get())
    }

    /// Was der Parser bis jetzt angelegt hat, zählt nicht gegen die Grenze;
    /// dafür hat er seine eigene. Die Seite ruft das, bevor nach dem Parser
    /// wieder ein Skript läuft; was Skripte davor anlegten, ist dann schon
    /// bezahlt ([`WindowHost::charge_growth`] im Checkpoint).
    pub(crate) fn skip_parser_nodes(&self) {
        self.dom_counted.set(self.document.borrow().len());
    }

    /// Führt `run` aus, während der *ignore-destructive-writes counter*
    /// des Dokuments von `window` um eins höher steht (*execute the script
    /// element* für ein externes Skript oder ein Modul).
    pub(crate) fn ignoring_destructive_writes<T>(
        &self,
        window: &WindowState,
        run: impl FnOnce() -> T,
    ) -> T {
        let counter = &window.ignore_destructive_writes;
        counter.set(counter.get().saturating_add(1));
        let result = run();
        counter.set(counter.get().saturating_sub(1));
        result
    }

    /// Die Zeit der Seite in Millisekunden seit dem Zeitursprung.
    pub(crate) fn now(&self) -> f64 {
        match self.clock {
            Clock::System => self.start.elapsed().as_secs_f64() * 1000.0,
            Clock::Virtual => self.now.get(),
        }
    }

    /// Stellt die virtuelle Uhr vor, nie zurück.
    pub(super) fn advance(&self, to: f64) {
        if self.clock == Clock::Virtual && to > self.now.get() {
            self.now.set(to);
        }
    }

    /// Die Zeit der Seite für einen Zeitpunkt der monotonen Uhr, auf
    /// ganze Millisekunden aufgerundet, damit er dann sicher erreicht ist.
    pub(super) fn time_of(&self, instant: Instant) -> f64 {
        let nanos = instant.saturating_duration_since(self.start).as_nanos();
        let millis = u64::try_from(nanos.div_ceil(1_000_000)).unwrap_or(u64::MAX);
        // Bis 2⁵³ Millisekunden genau, weit mehr als ein Lauf dauert.
        #[allow(clippy::cast_precision_loss)]
        let millis = millis as f64;
        millis
    }

    /// Wann der nächste Zeitgeber abläuft, dessen Task noch nicht wartet.
    pub(super) fn next_due(&self) -> Option<f64> {
        self.state
            .borrow()
            .timers
            .values()
            .filter(|timer| !timer.queued)
            .map(|timer| timer.due)
            .min_by(f64::total_cmp)
    }

    /// Stellt die Tasks der Zeitgeber, die bis `now` ablaufen, in die
    /// Warteschlange, nach Ablaufzeit und bei gleicher Zeit in der
    /// Reihenfolge des Anlegens (HTML, *run steps after a timeout* mit
    /// derselben *orderingIdentifier*).
    pub(super) fn queue_due_timers(&self, now: f64) {
        let mut state = self.state.borrow_mut();
        let mut due: Vec<(f64, u64, i32, u32)> = state
            .timers
            .iter()
            .filter(|(_, timer)| !timer.queued && timer.due <= now)
            .map(|(&id, timer)| (timer.due, timer.sequence, id, timer.nesting))
            .collect();
        due.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        for (_, _, id, nesting) in due {
            if let Some(timer) = state.timers.get_mut(&id) {
                timer.queued = true;
            }
            state.queue(Task::Timer { id, nesting });
        }
    }

    /// Die *timer initialization steps* (HTML, Abschnitt 8.6) für einen
    /// neuen Zeitgeber am `Window` des Fensters `window`; `this` ist beim
    /// Aufruf immer sein `WindowProxy`. Gibt seine Nummer zurück. Die
    /// Nummern zählen für alle Fenster der Seite zusammen; HTML verlangt nur,
    /// dass sie je `Window` eindeutig sind.
    pub(crate) fn initialize_timer(
        &self,
        agent: &mut Agent,
        window: usize,
        handler: Local<'_>,
        timeout: i32,
        arguments: &[Local<'_>],
        repeat: bool,
    ) -> Completion<i32> {
        // Schritte 3 bis 5.
        let level = self.nesting.get().unwrap_or(0);
        let mut timeout = timeout.max(0);
        if level > 5 && timeout < 4 {
            timeout = 4;
        }
        let due = self.now() + f64::from(timeout);
        let mut state = self.state.borrow_mut();
        if state.timers.len() >= MAX_TIMERS {
            drop(state);
            return Err(agent.throw_error(ErrorKind::RangeError));
        }
        let id = state.free_id();
        let sequence = state.next_sequence();
        let nesting = level.saturating_add(1);
        let heap = agent.heap_mut();
        let timer = Timer {
            window,
            handler: heap.persist(handler),
            arguments: arguments
                .iter()
                .map(|&argument| heap.persist(argument))
                .collect(),
            timeout,
            repeat,
            due,
            sequence,
            nesting,
            queued: false,
        };
        state.timers.insert(id, timer);
        Ok(id)
    }

    /// Lässt den Zeitgeber `id` von `setInterval` nach seiner Task wieder
    /// anlaufen (Schritt 9.6: die *timer initialization steps* mit
    /// derselben Nummer), aus der Task heraus, die gerade läuft.
    pub(super) fn restart_timer(&self, id: i32) {
        let level = self.nesting.get().unwrap_or(0);
        let now = self.now();
        let mut state = self.state.borrow_mut();
        let sequence = state.next_sequence();
        if let Some(timer) = state.timers.get_mut(&id) {
            if level > 5 && timer.timeout < 4 {
                timer.timeout = 4;
            }
            timer.due = now + f64::from(timer.timeout);
            timer.sequence = sequence;
            timer.nesting = level.saturating_add(1);
            timer.queued = false;
        }
    }

    /// Nimmt den Zeitgeber `id` des Fensters `window` aus der *map of
    /// active timers* (`clearTimeout`, `clearInterval`), falls es ihn dort
    /// gibt.
    pub(crate) fn clear_timer(&self, agent: &mut Agent, window: usize, id: i32) {
        let removed = {
            let mut state = self.state.borrow_mut();
            match state.timers.get(&id) {
                Some(timer) if timer.window == window => state.timers.remove(&id),
                _ => None,
            }
        };
        if let Some(timer) = removed {
            release_timer(agent, timer);
        }
    }

    /// Nimmt alle Zeitgeber des Fensters `window` aus der Liste, etwa wenn
    /// sein Frame das Dokument verlässt (*destroy a document*: *clear the
    /// map of active timers*).
    pub(crate) fn clear_window_timers(&self, agent: &mut Agent, window: usize) {
        let removed: Vec<Timer> = {
            let mut state = self.state.borrow_mut();
            let ids: Vec<i32> = state
                .timers
                .iter()
                .filter(|(_, timer)| timer.window == window)
                .map(|(&id, _)| id)
                .collect();
            ids.iter()
                .filter_map(|id| state.timers.remove(id))
                .collect()
        };
        for timer in removed {
            release_timer(agent, timer);
        }
    }

    /// Ob schon [`MAX_REPORTS`] Berichte da sind. Dann zählt der Host nur
    /// noch und ruft für die Meldung keinen Code der Seite mehr auf.
    pub(super) fn reports_full(&self) -> bool {
        self.state.borrow().reports.len() >= MAX_REPORTS
    }

    /// Zählt einen Bericht, der nicht mehr in die Liste passt.
    pub(super) fn drop_report(&self) {
        let mut state = self.state.borrow_mut();
        state.dropped = state.dropped.saturating_add(1);
    }

    /// Meldet einen Fehler. Mehr als [`MAX_REPORTS`] Berichte behält der
    /// Host nicht, er zählt sie nur.
    pub(crate) fn report(&self, kind: ReportKind, message: String) {
        let mut state = self.state.borrow_mut();
        if state.reports.len() < MAX_REPORTS {
            state.reports.push(ScriptReport { kind, message });
        } else {
            state.dropped = state.dropped.saturating_add(1);
        }
    }

    /// Ein Skript, das in einer eigenen Task läuft ([`Task::Script`] oder
    /// [`Task::Module`]) und bis dahin das Ereignis `load` im Fenster
    /// `window` aufhält.
    pub(super) fn queue_script_task(&self, window: &WindowState, task: Task) {
        window
            .pending_async
            .set(window.pending_async.get().saturating_add(1));
        self.state.borrow_mut().queue(task);
    }

    /// Ein `script`, das sich nicht vorbereiten ließ: `error` kommt in
    /// einer eigenen Task an das Element, mit der Meldung im Bericht.
    pub(super) fn queue_element_error(&self, element: NodeId, message: String) {
        self.report(ReportKind::LoadFailed, message);
        self.state.borrow_mut().queue(Task::ElementError(element));
    }

    /// Lädt ein klassisches Skript aus dem Budget der Seite und dekodiert
    /// es: Eine Byte-Order-Mark geht vor `encoding`, ohne `encoding` gilt
    /// `fallback`, die des Dokuments (*fetch a classic script*).
    pub(super) fn load_classic_script(
        &self,
        url: &Url,
        encoding: Option<Encoding>,
        fallback: Encoding,
    ) -> Option<Vec<u16>> {
        let bytes = self.load_file(url)?;
        let (text, _) = mb_encoding::decode(&bytes, encoding.unwrap_or(fallback));
        Some(text.encode_utf16().collect())
    }

    /// Nimmt die Liste der abgelehnten Promises ohne Handler.
    pub(super) fn take_rejected(&self) -> Vec<(Persistent, RealmId)> {
        std::mem::take(&mut self.state.borrow_mut().rejected)
    }

    /// Gibt alle Handles frei, die der Host hält.
    pub(super) fn release_all(&self, agent: &mut Agent) {
        let (timers, tasks, rejected) = {
            let mut state = self.state.borrow_mut();
            (
                std::mem::take(&mut state.timers),
                std::mem::take(&mut state.tasks),
                std::mem::take(&mut state.rejected),
            )
        };
        for timer in timers.into_values() {
            release_timer(agent, timer);
        }
        for (_, task) in tasks {
            if let Task::Rejections(promises) = task {
                for (promise, _) in promises {
                    agent.heap_mut().release(promise);
                }
            }
        }
        for (promise, _) in rejected {
            agent.heap_mut().release(promise);
        }
        let wrappers = std::mem::take(&mut *self.wrappers.borrow_mut());
        for wrapper in wrappers.into_values() {
            agent.heap_mut().release(wrapper);
        }
        if let Some(proxy) = self.reused_proxy.borrow_mut().take() {
            agent.heap_mut().release(proxy);
        }
        std::mem::take(&mut *self.custom_elements.borrow_mut()).release(agent);
    }
}

/// *report an exception* (HTML, Abschnitt 8.1.4.7) für die Ausnahme, die
/// der Agent nach [`Abrupt::Throw`] hält, am globalen Objekt von `realm`,
/// mit einem Objekt aus diesem Realm für eine Ausnahme der Engine.
pub(crate) fn report_exception(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    realm: RealmId,
) -> Completion<()> {
    // Ein Fehler der Engine heißt nach seiner Art, wie bei ToString seines
    // neuen Objekts; ToString bräuchte JavaScript, und für das ist etwa nach
    // einem RangeError am Ende des Stapels kein Platz mehr.
    let engine = agent.pending_error_kind();
    match agent.take_exception_value(scope, realm)? {
        Some(value) => match engine {
            Some(kind) => {
                let message = error_name(kind).to_owned();
                report_error(agent, scope, host, realm, message, value)
            }
            None => report_value(agent, scope, host, realm, value),
        },
        None => Ok(()),
    }
}

/// *report an exception* für die Ausnahme, die der Agent hält, mit der
/// Datei `filename` im `ErrorEvent`, etwa für einen Handler aus einem
/// Attribut, der sich nicht übersetzen ließ. Zeile und Spalte sind 0.
pub(crate) fn report_exception_at(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    realm: RealmId,
    filename: &str,
) -> Completion<()> {
    match agent.take_exception_value(scope, realm)? {
        Some(value) => {
            let message = describe(agent, scope, value)?;
            report_error_from(agent, scope, host, realm, message, value, filename)
        }
        None => Ok(()),
    }
}

/// *report an exception* für den Wert `value` am globalen Objekt von
/// `realm`, auch aus `reportError`, mit seiner Beschreibung als Meldung
/// ([`report_error`]).
pub(crate) fn report_value(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    realm: RealmId,
    value: Local<'_>,
) -> Completion<()> {
    let message = describe(agent, scope, value)?;
    report_error(agent, scope, host, realm, message, value)
}

/// Der Rest von *report an exception*: Außerhalb des *error reporting
/// mode* kommt ein `ErrorEvent` namens `error` mit `message` und `error` an
/// das Fenster von `realm`; bricht kein Listener es ab, kommt die Meldung
/// in den Bericht. Wirft ein Listener dabei selbst, kommt das nur in den
/// Bericht. Verbraucht ein Listener die Quote, steht die Meldung trotzdem
/// im Bericht, und die Quote meldet sich danach.
pub(crate) fn report_error(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    realm: RealmId,
    message: String,
    error: Local<'_>,
) -> Completion<()> {
    report_error_from(agent, scope, host, realm, message, error, "")
}

/// [`report_error`] mit der Datei `filename` im `ErrorEvent`.
fn report_error_from(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    realm: RealmId,
    message: String,
    error: Local<'_>,
    filename: &str,
) -> Completion<()> {
    let window = host.window_or_top(realm);
    let mut after = Ok(());
    if !window.error_reporting.get() {
        window.error_reporting.set(true);
        let fired = fire_error_event(agent, scope, host, &window, &message, filename, error);
        window.error_reporting.set(false);
        match fired {
            Ok(false) => return Ok(()),
            Ok(true) => {}
            Err(Abrupt::Throw) => {
                let _ = agent.take_exception(scope);
            }
            Err(abrupt @ Abrupt::Exhausted(_)) => after = Err(abrupt),
            Err(abrupt) => return Err(abrupt),
        }
    }
    host.report(ReportKind::Exception, message);
    after
}

/// Das `ErrorEvent` aus *report an exception* an `window`:
/// vertrauenswürdig, abbrechbar, mit der Datei `filename` (bisher meist
/// leer) und ohne Position. Gibt zurück, ob es nicht abgebrochen wurde.
fn fire_error_event(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    window: &WindowState,
    message: &str,
    filename: &str,
    error: Local<'_>,
) -> Completion<bool> {
    let realm = window.realm;
    let (event, record) =
        event::create_event(agent, scope, realm, &ERROR_EVENT, "error", false, true)?;
    event::set_error_fields(agent, scope, record, message, filename, error)?;
    event::set_trusted(agent, record);
    let target = agent.global_this(scope, realm);
    dispatch(agent, scope, host, event, target, false)
}

/// Für ein abgelehntes Promise, das bis zu seiner Task keinen Handler
/// bekam (HTML, *notify about rejected promises*, Schritt 5.4): ein
/// `PromiseRejectionEvent` namens `unhandledrejection` an das Fenster von
/// `realm`, dem Realm, der bei der Ablehnung lief (*current settings
/// object* in HostPromiseRejectionTracker); bricht kein Listener es ab,
/// kommt der Grund in den Bericht. Hat das Fenster keinen
/// Browsing-Kontext mehr, kommt nichts.
pub(super) fn notify_rejection(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    realm: RealmId,
    promise: Local<'_>,
    reason: Local<'_>,
) -> Completion<()> {
    let window = host.window_or_top(realm);
    if !window.is_active() {
        return Ok(());
    }
    let realm = window.realm;
    let (event, record) = event::create_event(
        agent,
        scope,
        realm,
        &PROMISE_REJECTION_EVENT,
        "unhandledrejection",
        false,
        true,
    )?;
    event::set_rejection_fields(agent, record, promise, reason);
    event::set_trusted(agent, record);
    let target = agent.global_this(scope, realm);
    if !dispatch(agent, scope, host, event, target, false)? {
        return Ok(());
    }
    if host.reports_full() {
        host.drop_report();
        return Ok(());
    }
    let message = describe(agent, scope, reason)?;
    host.report(ReportKind::UnhandledRejection, message);
    Ok(())
}

/// *update the current document readiness* (HTML, Abschnitt 3.1.3) für das
/// Dokument von `window`: Ändert sie sich, kommt `readystatechange` an das
/// Dokument.
pub(super) fn update_readiness(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    window: &WindowState,
    readiness: DocumentReadiness,
) -> Completion<()> {
    if window.replace_readiness(readiness) == readiness {
        return Ok(());
    }
    fire_at_document(
        agent,
        scope,
        host,
        window.document(),
        "readystatechange",
        false,
    )
}

/// Ein einfaches Ereignis an das Dokument `document`.
pub(super) fn fire_at_document(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    document: NodeId,
    event_type: &str,
    bubbles: bool,
) -> Completion<()> {
    let document = wrap_option(agent, scope, host, Some(document))?;
    fire_event(
        agent, scope, host, document, event_type, bubbles, false, false,
    )?;
    Ok(())
}

/// Ein einfaches Ereignis an ein Element, etwa `load` oder `error` an einem
/// `script`.
pub(super) fn fire_at_element(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    element: NodeId,
    event_type: &str,
) -> Completion<()> {
    let target = wrap_option(agent, scope, host, Some(element))?;
    fire_event(agent, scope, host, target, event_type, false, false, false)?;
    Ok(())
}

/// `load` am Fenster `window` mit seinem Dokument als Ziel (*legacy
/// target override*, HTML, *the end*, Schritt 7.4).
pub(super) fn fire_load(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    window: &WindowState,
) -> Completion<()> {
    let target = agent.global_this(scope, window.realm);
    fire_event(agent, scope, host, target, "load", false, false, true)?;
    Ok(())
}

/// `pageshow` am Fenster `window` mit seinem Dokument als Ziel, wenn es
/// sich noch nicht zeigt (HTML, *the end*, Schritt 7.7, *fire a page
/// transition event*).
pub(super) fn fire_page_show(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    window: &WindowState,
) -> Completion<()> {
    if !window.is_active() || window.page_showing.replace(true) {
        return Ok(());
    }
    let (event, record) =
        ui_events::create_page_transition(agent, scope, window.realm, "pageshow", false)?;
    event::set_trusted(agent, record);
    let target = agent.global_this(scope, window.realm);
    dispatch(agent, scope, host, event, target, true)?;
    Ok(())
}

/// Gibt die Handles eines Zeitgebers frei.
pub(super) fn release_timer(agent: &mut Agent, timer: Timer) {
    let heap = agent.heap_mut();
    heap.release(timer.handler);
    for argument in timer.arguments {
        heap.release(argument);
    }
}

/// Der Name der Fehlerart, wie ihn ein Fehlerobjekt hätte.
pub(super) fn error_name(kind: ErrorKind) -> &'static str {
    match kind {
        ErrorKind::RangeError => "RangeError",
        ErrorKind::ReferenceError => "ReferenceError",
        ErrorKind::SyntaxError => "SyntaxError",
        ErrorKind::TypeError => "TypeError",
        ErrorKind::URIError => "URIError",
    }
}

/// Die Meldung für die Ausnahme, die der Agent hält, und nimmt sie heraus.
/// Ist der Heap dabei voll, kommt das zurück.
pub(super) fn describe_thrown(agent: &mut Agent) -> Completion<String> {
    use mb_js::agent::Exception;

    agent.scope(|agent, scope| match agent.take_exception(scope) {
        Some(Exception::Value(value)) => describe(agent, scope, value),
        Some(Exception::Error(kind)) => Ok(error_name(kind).to_owned()),
        None => Ok("Ausnahme".to_owned()),
    })
}

/// Eine Meldung für einen geworfenen Wert: ToString, mit höchstens
/// [`REPORT_STEPS`] Arbeitsschritten und höchstens [`MESSAGE_UNITS`]
/// Codeeinheiten. Wirft das selbst oder dauert es zu lange, steht da nur,
/// dass es eine Ausnahme war; ist der Heap voll, kommt das zurück, damit die
/// Seite anhält. HTML überlässt die Meldung dem Browser.
pub(super) fn describe(agent: &mut Agent, scope: &Scope, value: Local<'_>) -> Completion<String> {
    if let Kind::Symbol(_) = agent.heap().get(value).kind() {
        return Ok("Symbol".to_owned());
    }
    let budget = Rc::new(Budget::new(REPORT_STEPS));
    let text = agent.with_execution_budget(budget, |agent| to_string(agent, scope, value));
    match text {
        Ok(text) => {
            let mut units = platform::idl::string_units(agent, text);
            let long = units.len() > MESSAGE_UNITS;
            units.truncate(MESSAGE_UNITS);
            let mut message = String::from_utf16_lossy(&units);
            if long {
                message.push('…');
            }
            Ok(message)
        }
        Err(Abrupt::OutOfMemory) => Err(Abrupt::OutOfMemory),
        Err(_) => {
            let _ = agent.take_exception(scope);
            Ok("Ausnahme ohne Text".to_owned())
        }
    }
}

/// Der Host des Agents als [`WindowHost`]; sonst wirft es einen TypeError.
pub(crate) fn window_host(agent: &mut Agent) -> Completion<Rc<WindowHost>> {
    let host = agent.host().and_then(|host| -> Option<Rc<WindowHost>> {
        let host: Rc<dyn Any> = host;
        host.downcast::<WindowHost>().ok()
    });
    host.ok_or_else(|| agent.throw_error(ErrorKind::TypeError))
}

impl Host for WindowHost {
    /// Das globale Objekt ist ein Plattformobjekt `Window`; sein Platz
    /// [`WINDOW_ID`] hält die Nummer des Fensters, das gleich zu seinem
    /// Realm entsteht ([`WindowHost::add_window`]).
    fn create_global_object<'s>(
        &self,
        agent: &mut Agent,
        scope: &'s Scope,
        realm: RealmId,
    ) -> Completion<Option<Local<'s>>> {
        let id = u32::try_from(self.next_window_id()).map_err(|_| Abrupt::OutOfMemory)?;
        let id = agent.heap().local(scope, Value::number(f64::from(id)));
        platform::create_global_object(agent, scope, realm, &WINDOW, &[id]).map(Some)
    }

    /// `this` im globalen Gültigkeitsbereich ist der `WindowProxy` des
    /// `Window` (HTML, Abschnitt 8.1.3.1, *create a new realm*).
    fn create_global_this_value<'s>(
        &self,
        agent: &mut Agent,
        scope: &'s Scope,
        _: RealmId,
        global: Local<'_>,
    ) -> Completion<Option<Local<'s>>> {
        // Bekommt ein Browsing-Kontext ein neues `Window`, bleibt sein
        // `WindowProxy` und zeigt auf das neue.
        let reused = self.reused_proxy.borrow_mut().take();
        if let Some(handle) = reused {
            let heap = agent.heap();
            let proxy = heap.local(scope, heap.get_persistent(&handle));
            agent.heap_mut().release(handle);
            if platform::set_window_proxy_window(agent, proxy, global) {
                return Ok(Some(proxy));
            }
        }
        platform::create_window_proxy(agent, scope, global).map(Some)
    }

    /// Die Zahl der Frames im Dokument des Fensters von `window`.
    fn window_proxy_length(&self, agent: &mut Agent, window: Local<'_>) -> Completion<u32> {
        let id = agent.scope(|agent, scope| window_id(agent, scope, window));
        let Some(window) = id.and_then(|id| self.window(id)) else {
            return Ok(0);
        };
        let children = self.child_windows(agent, &window)?;
        Ok(u32::try_from(children.len()).unwrap_or(u32::MAX))
    }

    /// Der `WindowProxy` des Frames `index` im Dokument des Fensters von
    /// `window`, in der Reihenfolge des Baums.
    fn window_proxy_child<'s>(
        &self,
        agent: &mut Agent,
        scope: &'s Scope,
        window: Local<'_>,
        index: u32,
    ) -> Completion<Option<Local<'s>>> {
        let Some(window) = window_id(agent, scope, window).and_then(|id| self.window(id)) else {
            return Ok(None);
        };
        let children = self.child_windows(agent, &window)?;
        let child = usize::try_from(index)
            .ok()
            .and_then(|index| children.get(index))
            .and_then(|&id| self.window(id));
        Ok(child.map(|child| agent.global_this(scope, child.realm)))
    }

    /// Die Schnittstellen des Fensters, Eltern vor Kindern.
    /// `SharedArrayBuffer` verschwindet,
    /// weil keine Seite *cross-origin isolated* ist: Das verlangt
    /// COOP/COEP aus HTTP (M3), und ohne Prozesse je Herkunft wären
    /// geteilte Puffer ein genauer Zeitgeber für Spectre. So machen es auch
    /// die Browser (HTML, *cross-origin isolated capability*).
    fn define_global_properties(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        realm: RealmId,
    ) -> Completion<()> {
        for interface in [
            &EVENT_TARGET,
            &EVENT,
            &ERROR_EVENT,
            &PROMISE_REJECTION_EVENT,
            &CUSTOM_EVENT,
            &UI_EVENT,
            &FOCUS_EVENT,
            &MOUSE_EVENT,
            &WHEEL_EVENT,
            &KEYBOARD_EVENT,
            &COMPOSITION_EVENT,
            &TEXT_EVENT,
            &HASH_CHANGE_EVENT,
            &BEFORE_UNLOAD_EVENT,
            &PAGE_TRANSITION_EVENT,
            &SUBMIT_EVENT,
            &FORM_DATA_EVENT,
            &MESSAGE_EVENT,
            &BLOB,
            &FILE,
            &FORM_DATA,
            &URL,
            &URL_SEARCH_PARAMS,
            &TEXT_DECODER,
            &TEXT_ENCODER,
            &LOCATION,
            &HISTORY,
            &NODE,
            &NODE_LIST,
            &RADIO_NODE_LIST,
            &HTML_COLLECTION,
            &HTML_FORM_CONTROLS_COLLECTION,
            &HTML_OPTIONS_COLLECTION,
            &DOCUMENT,
            &XML_DOCUMENT,
            &DOM_IMPLEMENTATION,
            &DOM_PARSER,
            &XML_SERIALIZER,
            &DOCUMENT_TYPE,
            &DOCUMENT_FRAGMENT,
            &SHADOW_ROOT,
            &ELEMENT,
            &HTML_ELEMENT,
            &HTML_TEMPLATE_ELEMENT,
            &HTML_BODY_ELEMENT,
            &HTML_FRAME_SET_ELEMENT,
        ]
        .into_iter()
        .chain(HTML_INTERFACES)
        .chain([
            &CHARACTER_DATA,
            &TEXT,
            &CDATA_SECTION,
            &COMMENT,
            &PROCESSING_INSTRUCTION,
            &ATTR,
            &NAMED_NODE_MAP,
            &DOM_TOKEN_LIST,
            &DOM_STRING_MAP,
            &VALIDITY_STATE,
            &CUSTOM_ELEMENT_REGISTRY,
            &ELEMENT_INTERNALS,
            &CUSTOM_STATE_SET,
            &WINDOW,
            &DOM_EXCEPTION,
        ]) {
            platform::define_interface(agent, scope, realm, interface)?;
        }
        // HTML: `HTMLDocument` ist das Schnittstellenobjekt von `Document`.
        platform::define_legacy_window_alias(agent, scope, realm, "HTMLDocument", &DOCUMENT)?;
        platform::define_legacy_window_alias(agent, scope, realm, "webkitURL", &URL)?;
        platform::define_legacy_factory_function(
            agent,
            scope,
            realm,
            &crate::bindings::forms::OPTION_FACTORY,
            &crate::bindings::html_element::HTML_OPTION_ELEMENT,
        )?;
        let global = agent.global_object(scope, realm);
        let units: Vec<u16> = "SharedArrayBuffer".encode_utf16().collect();
        let key = agent.key_from_units(scope, &units)?;
        delete_property_or_throw(agent, scope, global, key)
    }

    /// Eine Mikroaufgabe aus `queueMicrotask`: die Funktion ohne
    /// Argumente und mit *undefined* als `this` aufrufen. Wirft sie, meldet
    /// die Ereignisschleife das (*invoke … with "report"*). *undefined*
    /// ist die Mikroaufgabe der Mutation Observer
    /// ([`crate::bindings::slots::notify_mutation_observers`]), *null* die
    /// der *backup element queue*
    /// ([`crate::bindings::custom_elements::process_backup_queue`]).
    fn run_job(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        _: RealmId,
        value: Local<'_>,
    ) -> Completion<()> {
        if agent.heap().get(value).is_undefined() {
            return crate::bindings::slots::notify_mutation_observers(agent, scope);
        }
        if agent.heap().get(value).is_null() {
            return crate::bindings::custom_elements::process_backup_queue(agent);
        }
        if !is_callable(agent.heap(), agent.heap().get(value)) {
            return Ok(());
        }
        let undefined = agent.heap().local(scope, Value::UNDEFINED);
        call(agent, scope, value, undefined, &[])?;
        Ok(())
    }

    /// HostPromiseRejectionTracker nach HTML (Abschnitt 8.1.6.7): ein
    /// abgelehntes Promise ohne Handler auf die Liste. Bekommt es danach
    /// einen Handler, bleibt es auf der Liste; die Task, die die Liste
    /// meldet, überspringt es, weil [[PromiseIsHandled]] dann gesetzt ist.
    /// So kostet ein später Handler keine Suche in der Liste. Das Ereignis
    /// `rejectionhandled` für Promises, die schon gemeldet wurden, fehlt
    /// noch: Es braucht die *outstanding rejected promises weak set*, also
    /// schwache Verweise des Hosts in den Heap.
    fn promise_rejection_tracker(
        &self,
        agent: &mut Agent,
        _: &Scope,
        promise: Local<'_>,
        operation: RejectionOperation,
    ) {
        if operation == RejectionOperation::Reject {
            let realm = platform::current_realm(agent).unwrap_or_else(|| self.top().realm);
            let handle = agent.heap_mut().persist(promise);
            self.state.borrow_mut().rejected.push((handle, realm));
        }
    }

    /// HostLoadImportedModule nach HTML ([`modules::load_imported_module`]).
    fn load_imported_module(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        referrer: Referrer,
        request: &ModuleRequest,
        payload: LoadPayload,
    ) -> Completion<()> {
        // Die Modulkarte gehört zum Fenster des Realms. Ein Fenster ohne
        // Browsing-Kontext lädt nichts mehr, wie ein Fetch aus einem
        // Dokument, das nicht *fully active* ist.
        let realm = match referrer {
            Referrer::Module(module) => agent.module_realm(module),
            Referrer::Realm(realm) => Some(realm),
        };
        let window = realm
            .and_then(|realm| self.window_of_realm(realm))
            .filter(|window| window.is_active());
        let Some(window) = window else {
            let error = Err(agent.throw_error(ErrorKind::TypeError));
            return agent.finish_loading_imported_module(scope, referrer, request, payload, error);
        };
        // Die Basis-URL kann sich seit dem letzten Blick geändert haben.
        self.module_base(&window);
        let result =
            modules::load_imported_module(&window.modules, agent, scope, referrer, request);
        agent.finish_loading_imported_module(scope, referrer, request, payload, result)
    }

    /// HTML kennt nur das Attribut `type` (HostGetSupportedImportAttributes).
    fn supports_import_attribute(&self, key: &[u16]) -> bool {
        key.iter().copied().eq("type".encode_utf16())
    }

    /// `import.meta.url` und `import.meta.resolve` (HostGetImportMetaProperties).
    fn import_meta_properties<'s>(
        &self,
        agent: &mut Agent,
        scope: &'s Scope,
        module: ModuleId,
    ) -> Completion<Vec<(PropertyKey<'s>, Local<'s>)>> {
        let Some(realm) = agent.module_realm(module) else {
            return Ok(Vec::new());
        };
        let base = self
            .window_or_top(realm)
            .modules
            .borrow()
            .base(module)
            .map(|url| url.serialize(false));
        let Some(base) = base else {
            return Ok(Vec::new());
        };
        let units: Vec<u16> = base.encode_utf16().collect();
        let url = agent.heap_mut().alloc_string(scope, &units)?;
        let resolve = create_builtin_closure(agent, scope, realm, &IMPORT_META_RESOLVE, url)?;
        let url_key = agent.key_from_units(scope, &"url".encode_utf16().collect::<Vec<u16>>())?;
        let resolve_key =
            agent.key_from_units(scope, &"resolve".encode_utf16().collect::<Vec<u16>>())?;
        Ok(vec![(url_key, url), (resolve_key, resolve)])
    }

    fn current_time(&self) -> f64 {
        match self.clock {
            Clock::System => system_time(),
            Clock::Virtual => self.base + self.now.get(),
        }
    }

    fn monotonic_now(&self) -> Instant {
        match self.clock {
            Clock::System => Instant::now(),
            Clock::Virtual => {
                // Aufgerundet, damit ein Zeitpunkt, den `time_of` in ganze
                // Millisekunden umrechnet, danach sicher erreicht ist. `as`
                // sättigt und macht aus NaN eine 0.
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let nanos = (self.now.get() * 1_000_000.0).ceil() as u64;
                self.start
                    .checked_add(Duration::from_nanos(nanos))
                    .unwrap_or(self.start)
            }
        }
    }
}

/// Die Stelle von `node` im Baum als Folge der Plätze unter den
/// Geschwistern, von der Wurzel an. In Baumreihenfolge stehen die Folgen
/// lexikographisch; so sortiert, kann kein Vergleich scheitern. Meldet die
/// gezählten Geschwister an `work`.
fn tree_path(
    document: &Document,
    node: NodeId,
    work: &mut dyn FnMut(usize) -> bool,
) -> Option<Vec<usize>> {
    let mut path = Vec::new();
    let mut current = node;
    while let Some(parent) = document.parent(current) {
        let mut index = 0usize;
        let mut sibling = document.previous_sibling(current);
        while let Some(previous) = sibling {
            index = index.saturating_add(1);
            sibling = document.previous_sibling(previous);
        }
        if !work(index.saturating_add(1)) {
            return None;
        }
        path.push(index);
        current = parent;
    }
    path.reverse();
    Some(path)
}

/// Die URL `about:blank`.
pub(crate) fn about_blank() -> Url {
    Url::parse("about:blank", None).expect("about:blank ist eine URL")
}
