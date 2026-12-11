//! Die Fenster einer Seite (HTML, Abschnitt 7.3, *browsing contexts* und
//! *navigables*): das oberste und je eins für jeden Frame darin, jedes mit
//! seinem Realm, seinem `Window` als globalem Objekt hinter einem
//! `WindowProxy` und seinem Dokument.
//!
//! Alle Fenster einer Seite teilen den Agent, den Speicher der Knoten, die
//! Ereignisschleife und die Quoten ([`super::host::WindowHost`]). Was zu
//! einem Fenster und seinem Dokument gehört, steht hier: URL, Kodierung,
//! Basis-URL, wie weit das Dokument geladen ist, das laufende Skript, der
//! Parser und der *error reporting mode*. Ein Fenster bekommt seine Nummer
//! beim Anlegen und behält sie; das `Window` trägt sie im Platz
//! [`WINDOW_ID`]. Verlässt der Frame das Dokument, ist sein Fenster nicht
//! mehr aktiv (*destroy a child navigable*): Sein Dokument hat dann keinen
//! Browsing-Kontext mehr, seine Tasks und Zeitgeber laufen nicht mehr, aber
//! Skripte können das `Window` und das Dokument weiter halten.

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};

use mb_base::DomString;
use mb_dom::{Document, NodeId};
use mb_encoding::Encoding;
use mb_js::agent::Agent;
use mb_js::heap::{Local, Scope};
use mb_js::platform::{implements, slot};
use mb_js::realm::RealmId;
use mb_url::Url;

use super::DocumentReadiness;
use super::modules::Modules;
use super::parser::ParserSlot;
use crate::bindings::window::WINDOW;
use crate::page::BaseTracker;

/// Der Platz des `Window` mit der Nummer seines Fensters.
pub(crate) const WINDOW_ID: usize = 0;

/// So viele Fenster darf eine Seite höchstens anlegen, das oberste
/// mitgezählt. Darüber bekommt ein `iframe` kein Fenster. Festgelegt von
/// diesem Browser: Hier zählt jedes, das je entstand, denn der Speicher
/// gibt weder Knoten noch Realms frei, also auch nicht die eines entfernten
/// Frames. Ein Realm belegt gemessen etwa 350 KB im Heap, 256 also gut ein
/// Drittel von [`crate::HEAP_BYTES`]; ohne diese Grenze wäre der Heap nach
/// rund 750 Frames voll, und die Seite führte keine Skripte mehr aus. Blink
/// lässt 1000 zugleich zu (`kMaxNumberOfFrames`).
pub const MAX_FRAMES: usize = 256;

/// So tief dürfen Frames ineinander stecken, das oberste Fenster ist Tiefe
/// 0; wie Gecko (`MAX_DEPTH_CONTENT_FRAMES`). Tiefer bekommt ein `iframe`
/// kein Fenster.
pub const MAX_FRAME_DEPTH: usize = 10;

/// Die Nummer des Fensters, dessen `Window` (oder `WindowProxy`) `value`
/// ist; `None` für andere Werte.
pub(crate) fn window_id(agent: &Agent, scope: &Scope, value: Local<'_>) -> Option<usize> {
    if !implements(agent, value, &WINDOW) {
        return None;
    }
    let number = agent
        .heap()
        .get(slot(agent, scope, value, WINDOW_ID))
        .as_number()?;
    // Den Platz schreibt nur `create_global_object`, mit einer Zahl aus
    // `u32`.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    Some(number as usize)
}

/// Ein Fenster der Seite.
pub(crate) struct WindowState {
    /// Die Nummer, unter der der Host es führt; 0 ist das oberste.
    pub(crate) id: usize,
    pub(crate) realm: RealmId,
    /// Das Dokument des Fensters (*associated Document*). Es wechselt,
    /// wenn ein Frame von seinem ersten `about:blank` zu einem Dokument
    /// gleicher Herkunft navigiert; das `Window` bleibt dann
    /// ([`super::frames`]).
    document: Cell<NodeId>,
    /// Das Fenster, in dessen Dokument der Frame steckt.
    pub(crate) parent: Option<usize>,
    /// Das `iframe`, das dieses Fenster zeigt (*container*).
    pub(crate) container: Option<NodeId>,
    /// Wie tief es steckt; das oberste hat 0.
    pub(crate) depth: usize,
    /// Die Fenster der Frames im Dokument, in der Reihenfolge, in der ihre
    /// `iframe` ins Dokument kamen.
    pub(crate) children: RefCell<Vec<usize>>,
    /// Die Kinder in der Reihenfolge ihrer `iframe` im Baum, mit der
    /// Fassung des Baums, für die das gilt
    /// ([`super::host::WindowHost::child_windows`]).
    pub(crate) ordered: RefCell<Option<(u64, Vec<usize>)>>,
    /// Die URL des Dokuments (DOM, *URL*); sie ändert sich beim Sprung zu
    /// einem Fragment ([`crate::bindings::location`]).
    url: RefCell<Url>,
    /// Die Kodierung des Dokuments (DOM, *encoding*).
    encoding: Cell<Encoding>,
    /// Hält die Basis-URL des Dokuments auf dem Stand.
    base: RefCell<BaseTracker>,
    /// *current document readiness*
    readiness: Cell<DocumentReadiness>,
    /// Das `script`, das gerade läuft (`document.currentScript`).
    pub(crate) current_script: Cell<Option<NodeId>>,
    /// *error reporting mode* des globalen Objekts.
    pub(crate) error_reporting: Cell<bool>,
    /// Der Parser des Dokuments, solange ein Skript des Parsers läuft, mit
    /// den Skripten, die auf ihn warten.
    pub(crate) parser: RefCell<ParserSlot>,
    /// *ignore-destructive-writes counter*: Solange ein externes Skript
    /// oder ein Modul läuft, öffnet `document.write()` das Dokument nicht
    /// neu.
    pub(crate) ignore_destructive_writes: Cell<u32>,
    /// Ob das Fenster noch einen Browsing-Kontext hat.
    active: Cell<bool>,
    /// Ob das Dokument das erste `about:blank` des Frames ist (*is initial
    /// about:blank*).
    initial_blank: Cell<bool>,
    /// Der Name des Browsing-Kontexts (`window.name`).
    name: RefCell<DomString>,
    /// *the end*: ob `DOMContentLoaded` gefeuert hat.
    pub(crate) content_loaded: Cell<bool>,
    /// *the end*: ob die Task für `load` schon in der Warteschlange steht.
    pub(crate) load_queued: Cell<bool>,
    /// Wie viele Skripte mit eigener Task noch offen sind; sie halten
    /// `load` auf.
    pub(crate) pending_async: Cell<u32>,
    /// Ob das Fenster gerade navigiert oder sein Dokument noch lädt; das
    /// hält `load` im Elternfenster auf (*delay the load event*).
    pub(crate) loading: Cell<bool>,
    /// Die Nummer der Navigation, deren Task noch wartet (*ongoing
    /// navigation*), sonst 0; eine neue verdrängt die ältere, deren Task
    /// dann nichts mehr tut.
    pub(crate) navigation: Cell<u64>,
    /// *iframe load in progress flag* des Dokuments: `load` am `iframe`
    /// läuft gerade.
    pub(crate) iframe_load_in_progress: Cell<bool>,
    /// *mute iframe load flag* des Dokuments: `document.open()` kam während
    /// `load` am `iframe`, und dessen nächstes `load` entfällt.
    pub(crate) mute_iframe_load: Cell<bool>,
    /// Ob `load` des Dokuments vorbei ist (*completely loaded*); bis dahin
    /// ersetzt eine Navigation mit `location` den Eintrag im Verlauf.
    pub(crate) completely_loaded: Cell<bool>,
    /// *unload counter* des Dokuments: Solange `beforeunload`, `pagehide`
    /// oder `unload` läuft, navigiert das Fenster nicht, und
    /// `document.open()` tut nichts (*ignore-opens-during-unload counter*).
    pub(crate) unload_counter: Cell<u32>,
    /// *page showing*: ob `pageshow` schon kam und `pagehide` noch nicht.
    pub(crate) page_showing: Cell<bool>,
    /// Ob `history.scrollRestoration` des aktuellen Eintrags `manual` ist.
    pub(crate) manual_scroll_restoration: Cell<bool>,
    /// Modulkarte, Importmap und was sonst zu den Modulen des Dokuments
    /// gehört.
    pub(crate) modules: RefCell<Modules>,
}

/// Was ein neues Fenster braucht.
pub(crate) struct NewWindow {
    pub(crate) realm: RealmId,
    pub(crate) document: NodeId,
    pub(crate) parent: Option<usize>,
    pub(crate) container: Option<NodeId>,
    pub(crate) depth: usize,
    pub(crate) url: Url,
    pub(crate) encoding: Encoding,
    pub(crate) base: BaseTracker,
    pub(crate) readiness: DocumentReadiness,
    /// Der Name des Browsing-Kontexts.
    pub(crate) name: DomString,
}

/// Was ein Dokument braucht, das in ein bestehendes Fenster kommt.
pub(crate) struct DocumentInfo {
    pub(crate) url: Url,
    pub(crate) encoding: Encoding,
    pub(crate) base: BaseTracker,
}

impl WindowState {
    pub(crate) fn new(id: usize, info: NewWindow, modules: Modules) -> WindowState {
        WindowState {
            id,
            realm: info.realm,
            document: Cell::new(info.document),
            parent: info.parent,
            container: info.container,
            depth: info.depth,
            children: RefCell::new(Vec::new()),
            ordered: RefCell::new(None),
            url: RefCell::new(info.url),
            encoding: Cell::new(info.encoding),
            base: RefCell::new(info.base),
            readiness: Cell::new(info.readiness),
            current_script: Cell::new(None),
            error_reporting: Cell::new(false),
            parser: RefCell::new(ParserSlot::default()),
            ignore_destructive_writes: Cell::new(0),
            active: Cell::new(true),
            initial_blank: Cell::new(info.parent.is_some()),
            name: RefCell::new(info.name),
            content_loaded: Cell::new(false),
            load_queued: Cell::new(false),
            pending_async: Cell::new(0),
            loading: Cell::new(false),
            navigation: Cell::new(0),
            iframe_load_in_progress: Cell::new(false),
            mute_iframe_load: Cell::new(false),
            completely_loaded: Cell::new(false),
            unload_counter: Cell::new(0),
            page_showing: Cell::new(false),
            manual_scroll_restoration: Cell::new(false),
            modules: RefCell::new(modules),
        }
    }

    /// Das Dokument des Fensters.
    pub(crate) fn document(&self) -> NodeId {
        self.document.get()
    }

    /// Ob das Dokument das erste `about:blank` des Frames ist.
    pub(crate) fn is_initial_blank(&self) -> bool {
        self.initial_blank.get()
    }

    /// Das Fenster zeigt nicht mehr sein erstes `about:blank`.
    pub(crate) fn clear_initial_blank(&self) {
        self.initial_blank.set(false);
    }

    /// Der Name des Browsing-Kontexts.
    pub(crate) fn name(&self) -> DomString {
        self.name.borrow().clone()
    }

    /// Setzt den Name des Browsing-Kontexts.
    pub(crate) fn set_name(&self, name: DomString) {
        *self.name.borrow_mut() = name;
    }

    /// Ein neues Dokument im selben `Window` (*initialize the document
    /// object*, wenn das `Window` bleibt): Es lädt von vorn.
    pub(crate) fn replace_document(&self, document: NodeId, info: DocumentInfo) {
        self.document.set(document);
        *self.url.borrow_mut() = info.url;
        self.encoding.set(info.encoding);
        *self.base.borrow_mut() = info.base;
        self.readiness.set(DocumentReadiness::Loading);
        self.initial_blank.set(false);
        self.current_script.set(None);
        *self.parser.borrow_mut() = ParserSlot::default();
        self.ignore_destructive_writes.set(0);
        self.content_loaded.set(false);
        self.load_queued.set(false);
        self.pending_async.set(0);
        self.iframe_load_in_progress.set(false);
        self.mute_iframe_load.set(false);
        self.completely_loaded.set(false);
        self.unload_counter.set(0);
        self.page_showing.set(false);
        self.manual_scroll_restoration.set(false);
        let modules = self.modules.borrow().fresh(self.fallback_base());
        *self.modules.borrow_mut() = modules;
    }

    /// Die URL des Dokuments.
    pub(crate) fn url(&self) -> Url {
        self.url.borrow().clone()
    }

    /// Setzt die URL des Dokuments (*navigate to a fragment*); ohne `base`
    /// folgt ihr die Basis-URL.
    pub(crate) fn set_url(&self, url: Url) {
        self.base.borrow_mut().set_document_url(&url);
        *self.url.borrow_mut() = url;
    }

    /// Setzt die URL des Dokuments nach einem Sprung zu einem Fragment oder
    /// nach `pushState` und `replaceState`. Bei `about:`-URLs bleibt die
    /// *fallback base URL*; sie ist dort die *about base URL* oder die URL
    /// selbst.
    pub(crate) fn update_url(&self, url: Url) {
        if url.scheme() == "about" {
            self.set_blank_url(url);
        } else {
            self.set_url(url);
        }
    }

    /// Setzt die URL eines `about:blank` (*URL and history update steps*);
    /// seine *fallback base URL* bleibt die *about base URL*.
    pub(crate) fn set_blank_url(&self, url: Url) {
        *self.url.borrow_mut() = url;
    }

    /// Die Kodierung des Dokuments.
    pub(crate) fn encoding(&self) -> Encoding {
        self.encoding.get()
    }

    /// Wie weit das Dokument geladen ist.
    pub(crate) fn readiness(&self) -> DocumentReadiness {
        self.readiness.get()
    }

    /// Setzt, wie weit das Dokument geladen ist, und gibt den alten Stand.
    pub(crate) fn replace_readiness(&self, readiness: DocumentReadiness) -> DocumentReadiness {
        self.readiness.replace(readiness)
    }

    /// Ob das Fenster noch einen Browsing-Kontext hat.
    pub(crate) fn is_active(&self) -> bool {
        self.active.get()
    }

    /// Nimmt dem Fenster den Browsing-Kontext.
    pub(crate) fn deactivate(&self) {
        self.active.set(false);
    }

    /// Die *fallback base URL* des Dokuments: ohne `base` seine
    /// Basis-URL; bei `about:blank` die *about base URL*.
    pub(crate) fn fallback_base(&self) -> Url {
        self.base.borrow().fallback().clone()
    }

    /// Bringt die Basis-URL nach einer Änderung am Dokument auf den Stand:
    /// `base_changed`, wenn ein `base` in sein Dokument kam, `moved`, wenn
    /// Knoten umzogen oder Attribute sich änderten.
    pub(crate) fn note_change(&self, base_changed: bool, moved: bool) {
        self.base.borrow_mut().note_change(base_changed, moved);
    }

    /// Die Basis-URL des Dokuments nach den gemeldeten Änderungen.
    pub(crate) fn base(&self, document: &Document) -> Url {
        self.base
            .borrow_mut()
            .resolve(document, self.document.get())
            .clone()
    }
}
