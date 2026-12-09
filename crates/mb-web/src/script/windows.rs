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

use mb_dom::{Document, NodeId};
use mb_encoding::Encoding;
use mb_js::agent::Agent;
use mb_js::heap::{Local, Scope};
use mb_js::platform::{implements, slot};
use mb_js::realm::RealmId;
use mb_url::Url;

use super::DocumentReadiness;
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
    /// Das Dokument des Fensters (*associated Document*).
    pub(crate) document: NodeId,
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
    encoding: Encoding,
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
}

impl WindowState {
    pub(crate) fn new(id: usize, info: NewWindow) -> WindowState {
        WindowState {
            id,
            realm: info.realm,
            document: info.document,
            parent: info.parent,
            container: info.container,
            depth: info.depth,
            children: RefCell::new(Vec::new()),
            ordered: RefCell::new(None),
            url: RefCell::new(info.url),
            encoding: info.encoding,
            base: RefCell::new(info.base),
            readiness: Cell::new(info.readiness),
            current_script: Cell::new(None),
            error_reporting: Cell::new(false),
            parser: RefCell::new(ParserSlot::default()),
            ignore_destructive_writes: Cell::new(0),
            active: Cell::new(true),
        }
    }

    /// Ob es das oberste Fenster ist, das der Seite.
    pub(crate) fn is_top(&self) -> bool {
        self.parent.is_none()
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

    /// Die Kodierung des Dokuments.
    pub(crate) fn encoding(&self) -> Encoding {
        self.encoding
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
            .resolve(document, self.document)
            .clone()
    }
}
