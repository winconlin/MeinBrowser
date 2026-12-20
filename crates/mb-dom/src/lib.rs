//! Dokumentspeicher (Spaltenspeicher) und Änderungsjournal.
//!
//! Siehe `docs/architektur.md`, Abschnitte 2.1, 2.2 und 4.5. Ein Knoten ist
//! eine Nummer mit Generation ([`NodeId`]); die Baumverweise liegen in
//! eigenen Spalten, die übrigen Eigenschaften je Knotenart in einer
//! weiteren. Jede Änderung am Baum landet im Journal ([`Change`]).
//!
//! Einfügen, Entfernen, Ersetzen und Klonen folgen den Algorithmen des DOM
//! Standard mit den Schritten, die andere Standards daran hängen; die des
//! HTML Standard stehen in `html.rs`. Durch Shadow Trees gehen die
//! Schritte beim Einfügen, Entfernen und Adoptieren wie der Standard
//! (*shadow-including*, `shadow.rs`). Mutation Records, Live Ranges und
//! Slots gibt es noch nicht, also auch nicht deren Teile der Algorithmen.
//!
//! Ein Speicher hält alle Dokumente einer Seite, jeder Knoten kennt sein
//! Dokument (`documents.rs`). Knoten werden noch nicht freigegeben (also
//! bleibt die Generation 0).

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use mb_base::DomString;

mod attributes;
mod custom;
pub mod dataset;
mod directionality;
mod documents;
pub mod entry_list;
mod form_associated;
mod forms;
mod html;
pub mod input;
mod interaction;
mod node_api;
mod serialize;
mod shadow;
mod slots;
pub mod token_list;
pub mod validity;

pub use attributes::{ATTRIBUTE_UNITS, attribute_units};
pub use custom::{CustomElementEvent, CustomElementState};
pub use directionality::Direction;
pub use documents::ContentType;
pub use form_associated::FormValue;
pub use forms::FormNamed;
pub use html::{FrameAttribute, ScriptFlags};
pub use shadow::{
    ShadowRoot, ShadowRootMode, SlotAssignment, is_valid_custom_element_name,
    is_valid_shadow_host_name,
};

pub use node_api::{
    DomError, ElementFilter, ExtractedName, NODE_BYTES, NameContext, NodeOrText, TreeSize,
    is_valid_attribute_local_name, is_valid_element_local_name, is_valid_namespace_prefix,
    ordered_set, strip_and_collapse_ascii_whitespace, validate_and_extract,
};

/// Ein Knoten: Nummer und Generation. Eine veraltete Nummer (falsche
/// Generation) gilt wie eine unbekannte.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId {
    index: u32,
    generation: u32,
}

/// Steht in den Verweisspalten für „kein Knoten“.
const NONE: u32 = u32::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeKind {
    Document,
    DocumentType,
    DocumentFragment,
    Element,
    Text,
    /// Ein `CDATASection`. Im DOM ist das auch ein Textknoten; hier hat er
    /// eine eigene Art, damit niemand ihn versehentlich mit einem
    /// benachbarten `Text` zusammenlegt.
    CdataSection,
    Comment,
    ProcessingInstruction,
    /// Ein `Attr`: ein Attribut als Knoten, ohne Elternknoten und Kinder
    /// ([`Attr`]).
    Attribute,
}

/// Ein Namensraum: die aus Infra („Namespaces“) mit eigenem Namen, alle
/// anderen als Nummer in der Tabelle des Dokuments
/// ([`Document::intern_namespace`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Namespace {
    Html,
    MathMl,
    Svg,
    XLink,
    Xml,
    Xmlns,
    /// Gilt nur im Dokument, das die Nummer vergeben hat.
    Other(u32),
}

impl Namespace {
    const KNOWN: [Namespace; 6] = [
        Namespace::Html,
        Namespace::MathMl,
        Namespace::Svg,
        Namespace::XLink,
        Namespace::Xml,
        Namespace::Xmlns,
    ];

    /// Die URL eines Namensraums aus Infra, sonst `None`; die übrigen
    /// kennt [`Document::namespace_url`].
    pub const fn url(self) -> Option<&'static str> {
        match self {
            Namespace::Html => Some("http://www.w3.org/1999/xhtml"),
            Namespace::MathMl => Some("http://www.w3.org/1998/Math/MathML"),
            Namespace::Svg => Some("http://www.w3.org/2000/svg"),
            Namespace::XLink => Some("http://www.w3.org/1999/xlink"),
            Namespace::Xml => Some("http://www.w3.org/XML/1998/namespace"),
            Namespace::Xmlns => Some("http://www.w3.org/2000/xmlns/"),
            Namespace::Other(_) => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attribute {
    pub namespace: Option<Namespace>,
    pub prefix: Option<DomString>,
    pub local_name: DomString,
    pub value: DomString,
}

impl Attribute {
    /// Ein Attribut ohne Namensraum.
    pub fn new(local_name: DomString, value: DomString) -> Attribute {
        Attribute {
            namespace: None,
            prefix: None,
            local_name,
            value,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Element {
    pub namespace: Option<Namespace>,
    pub prefix: Option<DomString>,
    pub local_name: DomString,
    pub attributes: Vec<Attribute>,
    /// Der Inhalt eines HTML-`template` (*template contents*).
    template_contents: Option<NodeId>,
    /// Der Shadow Root des Elements (*shadow root*), siehe `shadow.rs`.
    shadow_root: Option<NodeId>,
    /// Zustand nach dem HTML Standard, zum Beispiel die Auswahl einer
    /// `option`.
    state: html::State,
}

impl Element {
    /// Ob das Element im HTML-Namensraum liegt und so heißt.
    pub fn is_html(&self, local_name: &str) -> bool {
        self.namespace == Some(Namespace::Html) && self.local_name == *local_name
    }

    pub fn is(&self, namespace: Namespace, local_name: &str) -> bool {
        self.namespace == Some(namespace) && self.local_name == *local_name
    }

    /// Ein Attribut ohne Namensraum nach seinem Namen.
    pub fn attribute(&self, local_name: &str) -> Option<&DomString> {
        self.attributes
            .iter()
            .find(|attribute| attribute.namespace.is_none() && attribute.local_name == *local_name)
            .map(|attribute| &attribute.value)
    }
}

/// Ein Attribut als Knoten (`Attr`, DOM §4.9.2). Am Element steht das
/// Attribut weiter als [`Attribute`] in dessen Liste; der Knoten entsteht
/// erst, wenn ein Skript nach ihm fragt ([`Document::attribute_node`]),
/// und gehört dann zu diesem Eintrag, bis das Attribut das Element
/// verlässt. Solange es an einem Element hängt, gilt dessen Wert; danach
/// behält der Knoten den letzten.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attr {
    pub namespace: Option<Namespace>,
    pub prefix: Option<DomString>,
    pub local_name: DomString,
    /// Der Wert ohne Element.
    value: DomString,
    /// Das Element (DOM: *element*).
    element: Option<NodeId>,
}

impl Attr {
    /// Das Element, an dem das Attribut hängt.
    pub fn element(&self) -> Option<NodeId> {
        self.element
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Doctype {
    pub name: DomString,
    pub public_id: DomString,
    pub system_id: DomString,
}

#[derive(Clone, Debug)]
enum Payload {
    Document(documents::DocumentData),
    Doctype(Doctype),
    /// `host` ist bei einem Template-Inhalt das `template` (DOM: *host*),
    /// bei einem Shadow Root sein Host; nur der hat `shadow`.
    Fragment {
        host: Option<NodeId>,
        shadow: Option<Box<ShadowRoot>>,
    },
    Element(Element),
    Text(DomString),
    CdataSection(DomString),
    Comment(DomString),
    ProcessingInstruction {
        target: DomString,
        data: DomString,
    },
    Attr(Attr),
}

/// Der Modus eines Dokuments (DOM: *mode*).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum QuirksMode {
    #[default]
    NoQuirks,
    Quirks,
    LimitedQuirks,
}

/// Ein Eintrag im Änderungsjournal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// Der Knoten wurde in einen Elternknoten eingefügt.
    Inserted(NodeId),
    /// Der Knoten wurde aus `parent` entfernt.
    Removed { node: NodeId, parent: NodeId },
    /// Die Attribute des Elements haben sich geändert.
    Attributes(NodeId),
    /// Die Daten eines Text-, Kommentar- oder Verarbeitungsknotens haben
    /// sich geändert. Aufeinanderfolgende Änderungen desselben Knotens
    /// ergeben einen Eintrag.
    Data(NodeId),
}

/// Der Baum passt nicht: ein Knoten würde sein eigener Vorfahr, die
/// Knotenarten passen nicht zusammen, der Bezugsknoten ist kein Kind des
/// Elternknotens, oder ein Verweis ist unbekannt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HierarchyError;

impl std::fmt::Display for HierarchyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ungültige Einfügung in den Dokumentbaum")
    }
}

impl std::error::Error for HierarchyError {}

/// Ein Dokument mit allen seinen Knoten.
pub struct Document {
    generation: Vec<u32>,
    parent: Vec<u32>,
    first_child: Vec<u32>,
    last_child: Vec<u32>,
    previous_sibling: Vec<u32>,
    next_sibling: Vec<u32>,
    payload: Vec<Payload>,
    /// Das Dokument jedes Knotens (*node document*), als Nummer.
    owner: Vec<u32>,
    /// Das Dokument, in dem jeder Knoten entstand, als Nummer; es bleibt,
    /// wenn er umzieht ([`Document::created_in`]).
    created_in: Vec<u32>,
    /// Das Dokument, in dem neue Knoten entstehen
    /// ([`Document::set_creation_document`]).
    creation_document: u32,
    /// Die URLs der Namensräume [`Namespace::Other`], nach Nummer.
    namespaces: Vec<String>,
    /// Die Nummern zu den URLs in `namespaces`, damit das Nachschlagen
    /// nicht mit ihrer Zahl wächst; Skripte können viele anlegen.
    namespace_numbers: BTreeMap<String, u32>,
    journal: Vec<Change>,
    /// Zählt jede Änderung am Baum und an Attributen
    /// ([`Document::tree_version`]).
    tree_version: u64,
    /// Mikroaufgaben aus den Schritten in `html.rs`. Bis es eine
    /// Ereignisschleife gibt, liegen sie hier, bis jemand
    /// [`Document::perform_microtask_checkpoint`] aufruft.
    microtasks: VecDeque<html::Microtask>,
    /// Die `script`, die vorzubereiten sind, und die `iframe`, die ins
    /// Dokument kamen, in der Reihenfolge ihrer Schritte
    /// ([`Document::take_post_connection`]).
    post_connection: Vec<NodeId>,
    /// Die `iframe`, die das Dokument verlassen haben
    /// ([`Document::take_removed_frames`]).
    removed_frames: Vec<NodeId>,
    /// Die `iframe` im Dokument, deren `src`, `srcdoc` oder `name` sich
    /// geändert hat ([`Document::take_frame_changes`]).
    frame_changes: Vec<(NodeId, html::FrameAttribute)>,
    /// Die Attr-Knoten der Attribute an Elementen, nach Element,
    /// Namensraum und lokalem Namen; diese drei bestimmen ein Attribut in
    /// der Liste eines Elements.
    attr_nodes: BTreeMap<(NodeId, Option<Namespace>, DomString), NodeId>,
    /// Das fokussierte Element (*focused area*); `None` heißt der
    /// Viewport ([`Document::focused`]).
    focused: Option<NodeId>,
    /// Wie oft sich die Attribute eines Elements geändert haben
    /// ([`Document::attribute_version`]); Elemente ohne Änderung fehlen.
    attribute_versions: BTreeMap<NodeId, u64>,
    /// Die Knoten, die Wege durch den Baum bisher besucht haben
    /// ([`Document::visits`]); eine `Cell`, weil auch lesende Methoden
    /// zählen.
    visits: Cell<u64>,
    /// Je `select` die gewählten `option` in seiner Liste (*list of
    /// options*); `select` ohne gewählte fehlen. Siehe `html.rs`.
    selected_options: BTreeMap<NodeId, BTreeSet<NodeId>>,
    /// Die `select`, deren Optionen bekanntlich alle abgeschaltet sind.
    disabled_option_lists: BTreeSet<NodeId>,
    /// Wie viele `selectedcontent` und `option` es im Speicher gibt.
    selectedcontents: usize,
    options: usize,
    /// In Tests: die Auswahl ohne die Abkürzungen über
    /// `selected_options`, `disabled_option_lists` und `selectedcontents`
    /// berechnen, zum Vergleich.
    #[cfg(test)]
    select_without_shortcuts: bool,
    /// Die Formularbesitzer, die der Parser gesetzt hat (*parser inserted
    /// flag*), und umgekehrt je `form` seine Elemente daraus. Alle anderen
    /// Besitzer folgen aus dem Baum, siehe `forms.rs`.
    parser_form_owners: BTreeMap<NodeId, NodeId>,
    parser_form_members: BTreeMap<NodeId, BTreeSet<NodeId>>,
    /// Die *past names map* je `form` und ein Zähler für das Alter ihrer
    /// Einträge; dazu umgekehrt je Element die Formulare und Namen, unter
    /// denen es dort steht.
    past_names: BTreeMap<NodeId, BTreeMap<DomString, forms::PastName>>,
    past_name_clock: u64,
    past_name_index: BTreeMap<NodeId, BTreeMap<NodeId, BTreeSet<DomString>>>,
    /// Die eigenen Meldungen aus `setCustomValidity()`, nur die nicht
    /// leeren ([`Document::custom_validity`]).
    custom_validity: BTreeMap<NodeId, DomString>,
    /// Der Abgleich mit `pattern` ([`Document::set_pattern_matcher`]).
    pattern_matcher: Option<validity::PatternMatcher>,
    /// Je Slot mit Knoten seine *assigned nodes* und *manually assigned
    /// nodes*, je Slottable sein *assigned slot* und seine *manual slot
    /// assignment* (`slots.rs`).
    slot_states: BTreeMap<NodeId, slots::SlotState>,
    assigned_slots: BTreeMap<NodeId, NodeId>,
    manual_slot_assignments: BTreeMap<NodeId, NodeId>,
    /// Die gemeldeten Slots (*signal slots*,
    /// [`Document::take_signal_slots`]) und ob die Mikroaufgabe dafür
    /// ansteht (*mutation observer microtask queued*).
    signal_slots: Vec<NodeId>,
    mutation_observer_microtask_queued: bool,
    /// Die Knoten, die die Slot-Zuordnung besucht hat
    /// ([`Document::take_slot_work`]).
    slot_work: Cell<u64>,
    /// Zustand, *is value* und Definition der Elemente, die nicht nur
    /// *uncustomized* sind (`custom.rs`).
    custom_elements: custom::CustomElements,
    /// Ob die Seite Custom Elements definiert hat; erst dann sammelt das
    /// Dokument, was mb-web für sie tun muss
    /// ([`Document::take_custom_element_events`]).
    watch_custom_elements: bool,
    custom_element_events: Vec<CustomElementEvent>,
    /// Je Registry (das Dokument ihres Fensters) die Namen ihrer
    /// Definitionen mit dem lokalen Namen und *disable shadow*, als Spiegel
    /// für den Parser ([`Document::has_custom_element_definition`]).
    custom_element_definitions: BTreeMap<NodeId, BTreeMap<DomString, custom::MirroredDefinition>>,
    /// Die Elemente mit formularzugeordneter Definition
    /// (`form_associated.rs`) und die Knoten, die ihr Nachrechnen besucht
    /// hat ([`Document::take_form_associated_work`]).
    form_associated: form_associated::FormAssociatedElements,
    form_work: Cell<u64>,
}

impl Default for Document {
    fn default() -> Document {
        Document::new()
    }
}

impl Document {
    /// Ein leeres Dokument; sein Dokumentknoten ist [`Document::root`].
    /// Wie jedes Dokument, das eine Seite lädt, erlaubt er deklarative
    /// Shadow Roots ([`Document::allows_declarative_shadow_roots`]).
    pub fn new() -> Document {
        let mut document = Document {
            generation: Vec::new(),
            parent: Vec::new(),
            first_child: Vec::new(),
            last_child: Vec::new(),
            previous_sibling: Vec::new(),
            next_sibling: Vec::new(),
            payload: Vec::new(),
            owner: Vec::new(),
            created_in: Vec::new(),
            creation_document: 0,
            namespaces: Vec::new(),
            namespace_numbers: BTreeMap::new(),
            journal: Vec::new(),
            tree_version: 0,
            microtasks: VecDeque::new(),
            post_connection: Vec::new(),
            removed_frames: Vec::new(),
            frame_changes: Vec::new(),
            attr_nodes: BTreeMap::new(),
            focused: None,
            attribute_versions: BTreeMap::new(),
            visits: Cell::new(0),
            selected_options: BTreeMap::new(),
            disabled_option_lists: BTreeSet::new(),
            selectedcontents: 0,
            options: 0,
            #[cfg(test)]
            select_without_shortcuts: false,
            parser_form_owners: BTreeMap::new(),
            parser_form_members: BTreeMap::new(),
            past_names: BTreeMap::new(),
            past_name_clock: 0,
            past_name_index: BTreeMap::new(),
            custom_validity: BTreeMap::new(),
            pattern_matcher: None,
            slot_states: BTreeMap::new(),
            assigned_slots: BTreeMap::new(),
            manual_slot_assignments: BTreeMap::new(),
            signal_slots: Vec::new(),
            mutation_observer_microtask_queued: false,
            slot_work: Cell::new(0),
            custom_elements: BTreeMap::new(),
            watch_custom_elements: false,
            custom_element_events: Vec::new(),
            custom_element_definitions: BTreeMap::new(),
            form_associated: BTreeMap::new(),
            form_work: Cell::new(0),
        };
        let mut data = documents::DocumentData::new(true, ContentType::TextHtml, false);
        data.allow_declarative_shadow_roots = true;
        document.push_document(data);
        document
    }

    /// Der Knoten des ersten Dokuments im Speicher, des Dokuments der
    /// Seite. Ein neuer Speicher hält ein leeres HTML-Dokument.
    pub fn root(&self) -> NodeId {
        NodeId {
            index: 0,
            generation: self.generation.first().copied().unwrap_or(0),
        }
    }

    /// Der Namensraum mit dieser URL. Für eine URL außerhalb von Infra
    /// vergibt das Dokument beim ersten Mal eine Nummer.
    pub fn intern_namespace(&mut self, url: &str) -> Namespace {
        if let Some(known) = Namespace::KNOWN
            .into_iter()
            .find(|namespace| namespace.url() == Some(url))
        {
            return known;
        }
        if let Some(&number) = self.namespace_numbers.get(url) {
            return Namespace::Other(number);
        }
        // So viele verschiedene Namensräume passen nicht in den Speicher.
        let number = u32::try_from(self.namespaces.len()).expect("Tabelle der Namensräume voll");
        self.namespaces.push(url.to_owned());
        self.namespace_numbers.insert(url.to_owned(), number);
        Namespace::Other(number)
    }

    /// Wie viele Namensräume außerhalb von Infra das Dokument kennt
    /// ([`Document::intern_namespace`]).
    pub fn interned_namespaces(&self) -> usize {
        self.namespaces.len()
    }

    /// Die URL eines Namensraums; `None` für eine Nummer, die dieses
    /// Dokument nicht vergeben hat.
    pub fn namespace_url(&self, namespace: Namespace) -> Option<&str> {
        match namespace {
            Namespace::Other(index) => self
                .namespaces
                .get(usize::try_from(index).ok()?)
                .map(String::as_str),
            known => known.url(),
        }
    }

    /// Die Zahl der angelegten Knoten.
    pub fn len(&self) -> usize {
        self.payload.len()
    }

    pub fn is_empty(&self) -> bool {
        self.payload.is_empty()
    }

    /// Die Nummer des nächsten Knotens.
    fn next_index(&self) -> u32 {
        // Vier Milliarden Knoten brauchen weit mehr Speicher, als ein Rechner
        // hat; vorher endet die Speicheranforderung.
        u32::try_from(self.payload.len())
            .ok()
            .filter(|&index| index != NONE)
            .expect("Dokumentspeicher voll")
    }

    /// Ein neuer Knoten im Dokument, in dem gerade angelegt wird.
    fn push(&mut self, payload: Payload) -> NodeId {
        self.push_owned(payload, self.creation_document)
    }

    /// Ein neuer Knoten mit dem Dokument der Nummer `owner`.
    fn push_owned(&mut self, payload: Payload, owner: u32) -> NodeId {
        let index = self.next_index();
        self.generation.push(0);
        self.owner.push(owner);
        self.created_in.push(owner);
        self.parent.push(NONE);
        self.first_child.push(NONE);
        self.last_child.push(NONE);
        self.previous_sibling.push(NONE);
        self.next_sibling.push(NONE);
        self.payload.push(payload);
        NodeId {
            index,
            generation: 0,
        }
    }

    /// Die Zeile eines gültigen Verweises.
    fn slot(&self, node: NodeId) -> Option<usize> {
        let slot = usize::try_from(node.index).ok()?;
        (self.generation.get(slot) == Some(&node.generation)).then_some(slot)
    }

    fn id(&self, index: u32) -> Option<NodeId> {
        if index == NONE {
            return None;
        }
        let generation = *self.generation.get(usize::try_from(index).ok()?)?;
        Some(NodeId { index, generation })
    }

    fn link(column: &[u32], slot: usize) -> u32 {
        column.get(slot).copied().unwrap_or(NONE)
    }

    fn set_link(column: &mut [u32], node: NodeId, value: Option<NodeId>) {
        if let Some(cell) = usize::try_from(node.index)
            .ok()
            .and_then(|slot| column.get_mut(slot))
        {
            *cell = value.map_or(NONE, |value| value.index);
        }
    }

    // Knoten anlegen

    /// Ein Element ohne Präfix. Ein HTML-`template` bekommt gleich seinen
    /// Inhalt, im Dokument für Template-Inhalte seines Dokuments.
    pub fn create_element(
        &mut self,
        namespace: Option<Namespace>,
        local_name: DomString,
        attributes: Vec<Attribute>,
    ) -> NodeId {
        self.create_element_ns(namespace, None, local_name, attributes)
    }

    /// Wie [`Document::create_element`], mit Präfix.
    pub fn create_element_ns(
        &mut self,
        namespace: Option<Namespace>,
        prefix: Option<DomString>,
        local_name: DomString,
        attributes: Vec<Attribute>,
    ) -> NodeId {
        let is_template = namespace == Some(Namespace::Html) && local_name == "template";
        let undefined = custom::starts_undefined(namespace, &local_name);
        let state = html::State::new(namespace, &local_name, &attributes);
        match state {
            html::State::SelectedContent { .. } => {
                self.selectedcontents = self.selectedcontents.saturating_add(1);
            }
            html::State::Option { .. } => self.options = self.options.saturating_add(1),
            _ => {}
        }
        let element = self.push(Payload::Element(Element {
            namespace,
            prefix,
            local_name,
            attributes,
            template_contents: None,
            shadow_root: None,
            state,
        }));
        if undefined {
            self.start_undefined(element);
        }
        if is_template {
            let owner = self.template_contents_owner(element);
            let contents = self.push_owned(
                Payload::Fragment {
                    host: Some(element),
                    shadow: None,
                },
                owner.index,
            );
            if let Some(Payload::Element(data)) = self
                .slot(element)
                .and_then(|slot| self.payload.get_mut(slot))
            {
                data.template_contents = Some(contents);
            }
        }
        element
    }

    pub fn create_text(&mut self, data: DomString) -> NodeId {
        self.push(Payload::Text(data))
    }

    pub fn create_cdata_section(&mut self, data: DomString) -> NodeId {
        self.push(Payload::CdataSection(data))
    }

    pub fn create_comment(&mut self, data: DomString) -> NodeId {
        self.push(Payload::Comment(data))
    }

    pub fn create_processing_instruction(&mut self, target: DomString, data: DomString) -> NodeId {
        self.push(Payload::ProcessingInstruction { target, data })
    }

    pub fn create_doctype(&mut self, doctype: Doctype) -> NodeId {
        self.push(Payload::Doctype(doctype))
    }

    pub fn create_fragment(&mut self) -> NodeId {
        self.push(Payload::Fragment {
            host: None,
            shadow: None,
        })
    }

    // Lesen

    fn payload(&self, node: NodeId) -> Option<&Payload> {
        self.payload.get(self.slot(node)?)
    }

    pub fn kind(&self, node: NodeId) -> Option<NodeKind> {
        Some(match self.payload(node)? {
            Payload::Document(_) => NodeKind::Document,
            Payload::Doctype(_) => NodeKind::DocumentType,
            Payload::Fragment { .. } => NodeKind::DocumentFragment,
            Payload::Element(_) => NodeKind::Element,
            Payload::Text(_) => NodeKind::Text,
            Payload::CdataSection(_) => NodeKind::CdataSection,
            Payload::Comment(_) => NodeKind::Comment,
            Payload::ProcessingInstruction { .. } => NodeKind::ProcessingInstruction,
            Payload::Attr(_) => NodeKind::Attribute,
        })
    }

    pub fn element(&self, node: NodeId) -> Option<&Element> {
        match self.payload(node)? {
            Payload::Element(element) => Some(element),
            _ => None,
        }
    }

    pub fn doctype(&self, node: NodeId) -> Option<&Doctype> {
        match self.payload(node)? {
            Payload::Doctype(doctype) => Some(doctype),
            _ => None,
        }
    }

    /// Die Daten eines Text-, CDATA- oder Kommentarknotens oder einer
    /// Verarbeitungsanweisung.
    pub fn data(&self, node: NodeId) -> Option<&DomString> {
        match self.payload(node)? {
            Payload::Text(data) | Payload::CdataSection(data) | Payload::Comment(data) => {
                Some(data)
            }
            Payload::ProcessingInstruction { data, .. } => Some(data),
            _ => None,
        }
    }

    /// Das Ziel einer Verarbeitungsanweisung.
    pub fn target(&self, node: NodeId) -> Option<&DomString> {
        match self.payload(node)? {
            Payload::ProcessingInstruction { target, .. } => Some(target),
            _ => None,
        }
    }

    pub fn template_contents(&self, node: NodeId) -> Option<NodeId> {
        self.element(node)?.template_contents
    }

    /// Setzt den *template contents* des `template` `node` auf `contents`.
    /// Das tut nur der Parser, wenn ein `template` einen deklarativen
    /// Shadow Root anlegt: Was danach im `template` steht, kommt in den
    /// Shadow Root, und das `template` selbst kommt nie in den Baum.
    pub fn set_template_contents(&mut self, node: NodeId, contents: NodeId) {
        if let Some(Payload::Element(data)) =
            self.slot(node).and_then(|slot| self.payload.get_mut(slot))
            && data.template_contents.is_some()
        {
            data.template_contents = Some(contents);
        }
    }

    /// Der *host* eines Fragments, beim Template-Inhalt das `template`.
    pub fn host(&self, node: NodeId) -> Option<NodeId> {
        match self.payload(node)? {
            Payload::Fragment { host, .. } => *host,
            _ => None,
        }
    }

    pub fn parent(&self, node: NodeId) -> Option<NodeId> {
        self.id(Self::link(&self.parent, self.slot(node)?))
    }

    pub fn first_child(&self, node: NodeId) -> Option<NodeId> {
        self.id(Self::link(&self.first_child, self.slot(node)?))
    }

    pub fn last_child(&self, node: NodeId) -> Option<NodeId> {
        self.id(Self::link(&self.last_child, self.slot(node)?))
    }

    pub fn previous_sibling(&self, node: NodeId) -> Option<NodeId> {
        self.id(Self::link(&self.previous_sibling, self.slot(node)?))
    }

    pub fn next_sibling(&self, node: NodeId) -> Option<NodeId> {
        self.id(Self::link(&self.next_sibling, self.slot(node)?))
    }

    pub fn children(&self, node: NodeId) -> Children<'_> {
        Children {
            document: self,
            next: self.first_child(node),
        }
    }

    /// Ob `ancestor` ein inklusiver Vorfahr von `node` ist (*inclusive
    /// ancestor*).
    pub fn is_inclusive_ancestor(&self, ancestor: NodeId, node: NodeId) -> bool {
        let mut current = Some(node);
        while let Some(node) = current {
            if node == ancestor {
                return true;
            }
            current = self.parent(node);
        }
        false
    }

    /// *Host-including inclusive ancestor*: wie [`Document::is_inclusive_ancestor`],
    /// geht aber von einem Fragment mit *host* zu diesem weiter.
    pub fn is_host_including_inclusive_ancestor(&self, ancestor: NodeId, node: NodeId) -> bool {
        // Ohne Kinder und Template-Inhalt ist `ancestor` nur sein eigener
        // Vorfahr; neue Knoten brauchen so keinen Weg nach oben.
        if self.first_child(ancestor).is_none()
            && self.template_contents(ancestor).is_none()
            && self.shadow_root(ancestor).is_none()
        {
            return ancestor == node;
        }
        let mut current = Some(node);
        while let Some(node) = current {
            self.visit(1);
            if node == ancestor {
                return true;
            }
            current = self.parent(node).or_else(|| self.host(node));
        }
        false
    }

    /// Ob der Knoten in seinem Dokument hängt (*connected*): Seine Wurzel
    /// über Shadow Roots hinweg ist ein Dokument. Ein Template-Inhalt hängt
    /// nie, er ist kein Shadow Root.
    pub fn is_connected(&self, node: NodeId) -> bool {
        let mut current = node;
        loop {
            while let Some(parent) = self.parent(current) {
                self.visit(1);
                current = parent;
            }
            match self.shadow_host(current) {
                Some(host) => current = host,
                None => return self.kind(current) == Some(NodeKind::Document),
            }
        }
    }

    /// Wie viele Knoten Wege durch den Baum bisher besucht haben, die mit
    /// seiner Tiefe oder der Größe verschobener Teilbäume wachsen:
    /// Vorfahren beim Prüfen auf Zyklen, auf `connected` und beim Suchen
    /// des nächsten `select`, Nachkommen beim Einfügen und Entfernen und
    /// die Optionen eines `select`, wenn die Auswahl sie durchsucht. Der
    /// HTML-Parser rechnet sie seiner Arbeitsgrenze an; Skripte bezahlen
    /// solche Wege vorher über die Zählungen in `node_api`.
    pub fn visits(&self) -> u64 {
        self.visits.get()
    }

    /// Zählt besuchte Knoten in [`Document::visits`].
    pub(crate) fn visit(&self, count: usize) {
        let count = u64::try_from(count).unwrap_or(u64::MAX);
        self.visits.set(self.visits.get().saturating_add(count));
    }

    /// Der nächste Knoten nach `node` in Baumreihenfolge, der noch zu
    /// `root` gehört (ohne Template-Inhalte).
    pub fn following(&self, node: NodeId, root: NodeId) -> Option<NodeId> {
        self.first_child(node)
            .or_else(|| self.following_skipping_children(node, root))
    }

    /// Wie [`Document::following`], aber ohne die Nachkommen von `node`.
    fn following_skipping_children(&self, node: NodeId, root: NodeId) -> Option<NodeId> {
        let mut current = node;
        while current != root {
            if let Some(next) = self.next_sibling(current) {
                return Some(next);
            }
            current = self.parent(current)?;
        }
        None
    }

    // Ändern

    /// Hängt den Codepunkt an die Daten eines Textknotens. Das ist der Weg
    /// der Parser, Zeichen für Zeichen; die *children changed steps* lässt
    /// es aus, denn ein Parser schreibt nur in Elemente auf seinem Stapel,
    /// und ein `script` dort hat er selbst eingefügt (dessen Schritte tun
    /// dann nichts).
    pub fn append_data(&mut self, node: NodeId, code_point: mb_base::CodePoint) {
        let Some(slot) = self.slot(node) else {
            return;
        };
        if let Some(Payload::Text(data)) = self.payload.get_mut(slot) {
            data.push_code_point(code_point);
            if self.journal.last() != Some(&Change::Data(node)) {
                self.journal.push(Change::Data(node));
            }
        }
    }

    /// Hängt ein Attribut an ein Element an (*append an attribute*, DOM
    /// §4.9.2) und führt die Schritte für Attributänderungen aus. Gab es
    /// schon eines mit Namensraum und Namen, bleibt der alte Wert für diese
    /// Schritte bestehen; die Methoden von `Element` hängen so nie an.
    pub fn append_attribute(&mut self, node: NodeId, attribute: Attribute) {
        let was_present = self.element(node).is_some_and(|element| {
            element.attributes.iter().any(|existing| {
                existing.namespace == attribute.namespace
                    && existing.local_name == attribute.local_name
            })
        });
        self.push_attribute(node, attribute, was_present);
    }

    /// Wie [`Document::append_attribute`] für ein Attribut, von dem der
    /// Aufrufer weiß, dass das Element keines mit demselben Namensraum und
    /// lokalen Namen hat. Das spart die Suche durch alle Attribute.
    pub fn append_new_attribute(&mut self, node: NodeId, attribute: Attribute) {
        self.push_attribute(node, attribute, false);
    }

    fn push_attribute(&mut self, node: NodeId, attribute: Attribute, was_present: bool) {
        // Für `attributeChangedCallback` mit *null* als altem Wert.
        let reported = self
            .reports_custom_callbacks(node)
            .then(|| attribute.value.clone());
        let Some(slot) = self.slot(node) else {
            return;
        };
        let Some(Payload::Element(element)) = self.payload.get_mut(slot) else {
            return;
        };
        let (namespace, local_name) = (attribute.namespace, attribute.local_name.clone());
        element.attributes.push(attribute);
        if let Some(value) = reported {
            self.note_attribute_change(node, namespace, local_name.clone(), None, Some(value));
        }
        self.handle_attribute_changes(node, namespace, &local_name, was_present, true);
    }

    /// Die Prüfungen vor dem Einfügen (*ensure pre-insert validity*), soweit
    /// sie Knotenarten und Zyklen betreffen.
    fn check_insertion(&self, parent: NodeId, node: NodeId) -> Result<(), HierarchyError> {
        let parent_fits = matches!(
            self.kind(parent),
            Some(NodeKind::Document | NodeKind::DocumentFragment | NodeKind::Element)
        );
        let node_fits = !matches!(
            self.kind(node),
            None | Some(NodeKind::Document | NodeKind::Attribute)
        );
        if !parent_fits || !node_fits || self.is_host_including_inclusive_ancestor(node, parent) {
            return Err(HierarchyError);
        }
        Ok(())
    }

    /// Fügt `node` vor `reference` in `parent` ein, ohne `reference` am
    /// Ende (*pre-insert*). Von den Prüfungen macht es nur die auf
    /// Knotenarten, Zyklen und den Bezugsknoten; ob etwa ein Dokument schon
    /// ein Element hat, prüft der Aufrufer. Ein `DocumentFragment` gibt seine
    /// Kinder ab. Hat `node` schon einen Elternknoten, wird es dort zuerst
    /// entfernt.
    pub fn insert_before(
        &mut self,
        parent: NodeId,
        node: NodeId,
        reference: Option<NodeId>,
    ) -> Result<(), HierarchyError> {
        self.check_insertion(parent, node)?;
        if reference.is_some_and(|reference| self.parent(reference) != Some(parent)) {
            return Err(HierarchyError);
        }
        // Wird `node` vor sich selbst eingefügt, gilt sein Nachfolger als
        // Bezug.
        let reference = if reference == Some(node) {
            self.next_sibling(node)
        } else {
            reference
        };
        self.insert(node, parent, reference);
        Ok(())
    }

    pub fn append(&mut self, parent: NodeId, node: NodeId) -> Result<(), HierarchyError> {
        self.insert_before(parent, node, None)
    }

    /// *insert* aus dem DOM Standard, die Prüfungen sind gemacht.
    fn insert(&mut self, node: NodeId, parent: NodeId, child: Option<NodeId>) {
        if self.slot(node).is_none() || self.slot(parent).is_none() {
            return;
        }
        let nodes: Vec<NodeId> = if self.kind(node) == Some(NodeKind::DocumentFragment) {
            let children: Vec<NodeId> = self.children(node).collect();
            for &fragment_child in &children {
                self.remove(fragment_child);
            }
            children
        } else {
            vec![node]
        };
        let document = self.document_of(parent);
        let mut brings_slots = false;
        for &node in &nodes {
            // *adopt*: Hat der Knoten einen Elternknoten, wird er dort
            // entfernt; dann bekommt er das Dokument von `parent`.
            self.remove(node);
            self.adopt_detached(node, document);
            self.attach(node, parent, child);
            self.journal.push(Change::Inserted(node));
            self.tree_version = self.tree_version.wrapping_add(1);
            self.update_option_lists(node);
            // Die *insertion steps* ändern den Baum nicht, also darf der
            // Durchlauf ihn dabei lesen. Sie gelten auch in Shadow Trees.
            // Vor ihnen kommen die Schritte für Custom Elements (7.7.1);
            // die Meldungen sammelt das Dokument nur im Dokument.
            let connected = self.watch_custom_elements && self.is_connected(node);
            let mut named = Vec::new();
            let mut current = Some(node);
            while let Some(descendant) = current {
                self.visit(1);
                if connected {
                    self.note_connected_custom_element(descendant);
                }
                self.insertion_steps(descendant);
                if self.has_past_names(descendant) {
                    named.push(descendant);
                }
                brings_slots |= self.is_slot(descendant);
                current = self.following_shadow_including(descendant, node);
            }
            for element in named {
                self.recheck_past_names(element);
            }
            // Ein neues `legend` kann das erste seines `fieldset` sein.
            if self.html_name(node) == Some("legend") && self.html_name(parent) == Some("fieldset")
            {
                self.refresh_form_associated_below(parent);
            }
        }
        // Die Slot-Schritte (7.3 bis 7.5) für alle Knoten zusammen; sie
        // ändern den Baum nicht. Ein Slot in einem Shadow Tree unter den
        // Knoten zählt mit, dann rechnet die Zuordnung umsonst.
        self.slots_after_insertion(parent, &nodes, brings_slots);
        self.children_changed_steps(parent);
        // Erst alle Knoten sammeln, dann die *post-connection steps*, denn
        // die dürfen den Baum ändern. Gesammelt werden nur Knoten, die
        // solche Schritte haben.
        let mut static_nodes = Vec::new();
        for &node in &nodes {
            let mut current = Some(node);
            while let Some(descendant) = current {
                self.visit(1);
                if self.has_post_connection_steps(descendant) {
                    static_nodes.push(descendant);
                }
                current = self.following_shadow_including(descendant, node);
            }
        }
        for node in static_nodes {
            if self.is_connected(node) {
                self.post_connection_steps(node);
            }
        }
    }

    /// Hängt `node` vor `before` in `parent` ein (oder ans Ende).
    fn attach(&mut self, node: NodeId, parent: NodeId, before: Option<NodeId>) {
        let previous = match before {
            Some(before) => self.previous_sibling(before),
            None => self.last_child(parent),
        };
        Self::set_link(&mut self.parent, node, Some(parent));
        Self::set_link(&mut self.previous_sibling, node, previous);
        Self::set_link(&mut self.next_sibling, node, before);
        match previous {
            Some(previous) => Self::set_link(&mut self.next_sibling, previous, Some(node)),
            None => Self::set_link(&mut self.first_child, parent, Some(node)),
        }
        match before {
            Some(before) => Self::set_link(&mut self.previous_sibling, before, Some(node)),
            None => Self::set_link(&mut self.last_child, parent, Some(node)),
        }
    }

    /// Löst den Knoten aus seinem Elternknoten, falls er einen hat
    /// (*remove*), und führt für ihn und seine Nachkommen die *removing
    /// steps* aus.
    pub fn remove(&mut self, node: NodeId) {
        let Some(parent) = self.parent(node) else {
            return;
        };
        let previous = self.previous_sibling(node);
        let next = self.next_sibling(node);
        match previous {
            Some(previous) => Self::set_link(&mut self.next_sibling, previous, next),
            None => Self::set_link(&mut self.first_child, parent, next),
        }
        match next {
            Some(next) => Self::set_link(&mut self.previous_sibling, next, previous),
            None => Self::set_link(&mut self.last_child, parent, previous),
        }
        Self::set_link(&mut self.parent, node, None);
        Self::set_link(&mut self.previous_sibling, node, None);
        Self::set_link(&mut self.next_sibling, node, None);
        self.journal.push(Change::Removed { node, parent });
        self.tree_version = self.tree_version.wrapping_add(1);
        self.update_option_lists(node);
        // Die alte Wurzel brauchen nur Zuordnungen des Parsers.
        let old_root = self
            .has_parser_form_owners()
            .then(|| self.root_counted(parent));
        // `disconnectedCallback` vor den *removing steps* jedes Knotens
        // (Schritte 15 und 18), nur wenn `parent` im Dokument ist.
        let parent_connected = self.watch_custom_elements && self.is_connected(parent);
        let mut named = Vec::new();
        let mut held_slots = false;
        let mut current = Some(node);
        while let Some(descendant) = current {
            self.visit(1);
            if parent_connected {
                self.note_disconnected_custom_element(descendant);
            }
            self.removing_steps(descendant);
            if let Some(old_root) = old_root {
                self.form_removing_steps(descendant, node, old_root);
            }
            if self.has_past_names(descendant) {
                named.push(descendant);
            }
            held_slots |= self.is_slot(descendant);
            current = self.following_shadow_including(descendant, node);
        }
        for element in named {
            self.recheck_past_names(element);
        }
        if self.html_name(node) == Some("legend") && self.html_name(parent) == Some("fieldset") {
            self.refresh_form_associated_below(parent);
        }
        self.slots_after_removal(node, parent, held_slots);
        self.children_changed_steps(parent);
    }

    /// *replace all*: Entfernt alle Kinder von `parent` und fügt dann
    /// `node` ein, falls angegeben. Geprüft wird wie bei
    /// [`Document::insert_before`], bevor sich etwas ändert.
    pub fn replace_all(
        &mut self,
        node: Option<NodeId>,
        parent: NodeId,
    ) -> Result<(), HierarchyError> {
        match node {
            Some(node) => self.check_insertion(parent, node)?,
            None if self.slot(parent).is_none() => return Err(HierarchyError),
            None => {}
        }
        self.replace_all_unchecked(node, parent);
        Ok(())
    }

    fn replace_all_unchecked(&mut self, node: Option<NodeId>, parent: NodeId) {
        let children: Vec<NodeId> = self.children(parent).collect();
        for child in children {
            self.remove(child);
        }
        if let Some(node) = node {
            self.insert(node, parent, None);
        }
    }

    /// *clone a node* in das Dokument von `node`, mit `subtree` samt allen
    /// Nachkommen. Die Kopie eines Dokuments ist ein neues Dokument
    /// ([`Document::clone_node_into`]).
    pub fn clone_node(&mut self, node: NodeId, subtree: bool) -> Option<NodeId> {
        let document = self.node_document(node)?;
        self.clone_node_into(node, subtree, document)
    }

    /// *clone a node* mit `document` als Dokument der Kopie, wie
    /// `importNode`. Die Kopie eines Dokuments ist ein neues mit denselben
    /// Daten ([`documents::DocumentData`], ohne das Dokument für
    /// Template-Inhalte), und die Kopien seiner Kinder gehören zu ihr.
    pub fn clone_node_into(
        &mut self,
        node: NodeId,
        subtree: bool,
        document: NodeId,
    ) -> Option<NodeId> {
        /// Ein Schritt des Durchlaufs ohne Rekursion: erst die Kopie
        /// anlegen, dann sie einhängen und die Kinder kopieren, mit
        /// `subtree` auch deren Nachkommen. Die Kinder eines Shadow Root
        /// kommen immer mit Nachkommen mit.
        enum Work {
            Clone {
                source: NodeId,
                parent: Option<NodeId>,
                document: NodeId,
                subtree: bool,
            },
            Attach {
                source: NodeId,
                copy: NodeId,
                parent: Option<NodeId>,
                document: NodeId,
                subtree: bool,
            },
        }
        // Einen Shadow Root kopiert niemand (`cloneNode` und `importNode`
        // werfen vorher).
        if self.is_shadow_root(node) {
            return None;
        }
        let mut result = None;
        let mut work = vec![Work::Clone {
            source: node,
            parent: None,
            document: self.document_of(document),
            subtree,
        }];
        while let Some(step) = work.pop() {
            match step {
                Work::Clone {
                    source,
                    parent,
                    document,
                    subtree,
                } => {
                    let (copy, document) = match self.payload(source)? {
                        Payload::Document(data) => {
                            let mut data = data.clone();
                            data.inert_template_document = None;
                            data.inert = false;
                            let copy = self.push_document(data);
                            (copy, copy)
                        }
                        _ => {
                            let copy = self
                                .in_document(document, |store| store.clone_single_node(source))?;
                            self.copy_is_value(source, copy);
                            (copy, document)
                        }
                    };
                    result.get_or_insert(copy);
                    work.push(Work::Attach {
                        source,
                        copy,
                        parent,
                        document,
                        subtree,
                    });
                    // Die *cloning steps* eines `template` (HTML Standard)
                    // kopieren seinen Inhalt in den Inhalt der Kopie, bevor
                    // die Kopie eingehängt wird.
                    if subtree
                        && let Some(from) = self.template_contents(source)
                        && let Some(to) = self.template_contents(copy)
                    {
                        let contents_document = self.document_of(to);
                        let children: Vec<NodeId> = self.children(from).collect();
                        for child in children.into_iter().rev() {
                            work.push(Work::Clone {
                                source: child,
                                parent: Some(to),
                                document: contents_document,
                                subtree: true,
                            });
                        }
                    }
                }
                Work::Attach {
                    source,
                    copy,
                    parent,
                    document,
                    subtree,
                } => {
                    if let Some(parent) = parent {
                        self.insert(copy, parent, None);
                    }
                    // Schritt 7: Ein Shadow Root mit *clonable* kommt mit
                    // seinen Kindern mit, auch ohne `subtree`. Seine Kinder
                    // liegen unter denen des Elements auf dem Stapel, kommen
                    // also nach ihnen dran, wie im Standard.
                    if let Some(shadow) = self.shadow_root(source)
                        && let Some(&data) = self.shadow_root_data(shadow)
                        && data.clonable
                        && let Ok(copied) = self.attach_shadow(
                            copy,
                            ShadowRoot {
                                available_to_element_internals: false,
                                ..data
                            },
                        )
                    {
                        let children: Vec<NodeId> = self.children(shadow).collect();
                        for child in children.into_iter().rev() {
                            work.push(Work::Clone {
                                source: child,
                                parent: Some(copied),
                                document,
                                subtree: true,
                            });
                        }
                    }
                    if subtree {
                        let children: Vec<NodeId> = self.children(source).collect();
                        for child in children.into_iter().rev() {
                            work.push(Work::Clone {
                                source: child,
                                parent: Some(copy),
                                document,
                                subtree: true,
                            });
                        }
                    }
                }
            }
        }
        result
    }

    /// *clone a single node*, mit den *cloning steps* eines `script`: Die
    /// Kopie übernimmt *already started*. Die Kopie eines Attr hängt an
    /// keinem Element und hat dessen Wert.
    fn clone_single_node(&mut self, node: NodeId) -> Option<NodeId> {
        if let Some(attr) = self.attr(node) {
            let value = self.attr_value(node).cloned().unwrap_or_default();
            let (namespace, prefix, local_name) =
                (attr.namespace, attr.prefix.clone(), attr.local_name.clone());
            return Some(self.create_attr(namespace, prefix, local_name, value));
        }
        let payload = self.payload(node)?.clone();
        // Die *cloning steps* eines `input` übernehmen Wert, *dirty value
        // flag*, *checkedness*, *dirty checkedness flag* und
        // *indeterminateness*.
        if let Some(html::State::Input {
            checked,
            dirty,
            indeterminate,
            value,
            value_dirty,
            ..
        }) = self.state(node).cloned()
        {
            let copy = self.clone_single_payload(payload)?;
            if let Some(html::State::Input {
                checked: copied_checked,
                dirty: copied_dirty,
                indeterminate: copied_indeterminate,
                value: copied_value,
                value_dirty: copied_value_dirty,
                ..
            }) = self.state_mut(copy)
            {
                *copied_checked = checked;
                *copied_dirty = dirty;
                *copied_indeterminate = indeterminate;
                *copied_value = value;
                *copied_value_dirty = value_dirty;
            }
            return Some(copy);
        }
        // Die eines `textarea` übernehmen *raw value* und *dirty value
        // flag*. Die Kopie hat noch keine Kinder, also wird der Wert hier
        // festgehalten; kopierte Kinder setzen ihn ohne *dirty* wieder auf
        // ihren Text.
        if let Some(html::State::TextArea { dirty, .. }) = self.state(node) {
            let dirty = *dirty;
            let raw = self.textarea_raw_value(node);
            let copy = self.clone_single_payload(payload)?;
            if let Some(html::State::TextArea {
                raw: copied_raw,
                dirty: copied_dirty,
                ..
            }) = self.state_mut(copy)
            {
                *copied_raw = raw;
                *copied_dirty = dirty;
            }
            return Some(copy);
        }
        if let Some(flags) = self.script_flags(node) {
            let copy = self.clone_single_payload(payload)?;
            if let Some(copied) = self.script_flags(copy) {
                self.set_script_flags(
                    copy,
                    ScriptFlags {
                        already_started: flags.already_started,
                        ..copied
                    },
                );
            }
            return Some(copy);
        }
        self.clone_single_payload(payload)
    }

    fn clone_single_payload(&mut self, payload: Payload) -> Option<NodeId> {
        Some(match payload {
            Payload::Document(_) => return None,
            Payload::Doctype(doctype) => self.create_doctype(doctype),
            Payload::Fragment { .. } => self.create_fragment(),
            Payload::Element(element) => self.create_element_ns(
                element.namespace,
                element.prefix,
                element.local_name,
                element.attributes,
            ),
            Payload::Text(data) => self.create_text(data),
            Payload::CdataSection(data) => self.create_cdata_section(data),
            Payload::Comment(data) => self.create_comment(data),
            Payload::ProcessingInstruction { target, data } => {
                self.create_processing_instruction(target, data)
            }
            Payload::Attr(attr) => self.push(Payload::Attr(Attr {
                element: None,
                ..attr
            })),
        })
    }

    /// Führt die Mikroaufgaben aus, bis keine mehr da ist (*perform a
    /// microtask checkpoint*), auch die, die dabei neu entstehen.
    pub fn perform_microtask_checkpoint(&mut self) {
        while let Some(task) = self.microtasks.pop_front() {
            self.run_microtask(task);
        }
    }

    /// Ein Zähler, der sich bei jeder Änderung am Baum, an Attributen und
    /// an der Auswahl einer `option` ändert, nicht bei Daten. Wer etwas aus dem Baum zwischenspeichert,
    /// etwa die Elemente einer Sammlung, weiß damit, ob es noch stimmt.
    pub fn tree_version(&self) -> u64 {
        self.tree_version
    }

    /// Nimmt die Einträge des Journals heraus.
    pub fn take_changes(&mut self) -> Vec<Change> {
        std::mem::take(&mut self.journal)
    }
}

/// Die Kinder eines Knotens in Baumreihenfolge.
pub struct Children<'a> {
    document: &'a Document,
    next: Option<NodeId>,
}

impl Iterator for Children<'_> {
    type Item = NodeId;

    fn next(&mut self) -> Option<NodeId> {
        let node = self.next?;
        self.next = self.document.next_sibling(node);
        Some(node)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn element(document: &mut Document, name: &str) -> NodeId {
        document.create_element(Some(Namespace::Html), DomString::from(name), Vec::new())
    }

    #[test]
    fn insert_and_remove() {
        let mut document = Document::new();
        let root = document.root();
        let html = element(&mut document, "html");
        let head = element(&mut document, "head");
        let body = element(&mut document, "body");
        document.append(root, html).expect("einfügbar");
        document.append(html, body).expect("einfügbar");
        document
            .insert_before(html, head, Some(body))
            .expect("einfügbar");
        let children: Vec<NodeId> = document.children(html).collect();
        assert_eq!(children, [head, body]);
        assert_eq!(document.parent(head), Some(html));
        assert_eq!(document.previous_sibling(body), Some(head));
        assert_eq!(document.first_child(root), Some(html));
        // Umhängen entfernt zuerst.
        document.append(head, body).expect("einfügbar");
        assert_eq!(document.children(html).collect::<Vec<_>>(), [head]);
        assert_eq!(document.last_child(html), Some(head));
        assert_eq!(document.parent(body), Some(head));
        document.remove(head);
        assert_eq!(document.first_child(html), None);
        assert_eq!(document.last_child(html), None);
        assert_eq!(document.parent(head), None);
        let changes = document.take_changes();
        assert_eq!(changes.len(), 6);
        assert_eq!(
            changes.last(),
            Some(&Change::Removed {
                node: head,
                parent: html
            })
        );
        assert!(document.take_changes().is_empty());
    }

    #[test]
    fn hierarchy_errors() {
        let mut document = Document::new();
        let a = element(&mut document, "a");
        let b = element(&mut document, "b");
        let c = element(&mut document, "c");
        document.append(a, b).expect("einfügbar");
        assert_eq!(document.append(b, a), Err(HierarchyError));
        assert_eq!(document.append(a, a), Err(HierarchyError));
        assert_eq!(document.insert_before(c, a, Some(b)), Err(HierarchyError));
        let stale = NodeId {
            index: 99,
            generation: 0,
        };
        assert_eq!(document.append(a, stale), Err(HierarchyError));
        assert_eq!(document.parent(stale), None);
    }

    #[test]
    fn clone_and_replace_all() {
        let mut document = Document::new();
        let id = Attribute::new(DomString::from("id"), DomString::from("a"));
        let div = document.create_element(
            Some(Namespace::Html),
            DomString::from("div"),
            vec![id.clone()],
        );
        let text = document.create_text(DomString::from("x"));
        let template = element(&mut document, "template");
        let contents = document.template_contents(template).expect("Inhalt");
        let inner = element(&mut document, "p");
        document.append(div, text).expect("einfügbar");
        document.append(div, template).expect("einfügbar");
        document.append(contents, inner).expect("einfügbar");

        let shallow = document.clone_node(div, false).expect("Kopie");
        assert_eq!(
            document
                .element(shallow)
                .map(|element| element.attributes.clone()),
            Some(vec![id])
        );
        assert_eq!(document.first_child(shallow), None);
        let deep = document.clone_node(div, true).expect("Kopie");
        let children: Vec<NodeId> = document.children(deep).collect();
        let [text_copy, template_copy] = children.as_slice() else {
            panic!("zwei Kinder erwartet: {children:?}");
        };
        assert_ne!(*text_copy, text);
        assert_eq!(
            document.data(*text_copy).map(DomString::to_string_lossy),
            Some("x".to_owned())
        );
        // Der Inhalt des `template` wird mitkopiert.
        let contents_copy = document
            .template_contents(*template_copy)
            .expect("Inhalt der Kopie");
        let inner_copy = document.first_child(contents_copy).expect("Kind");
        assert_ne!(inner_copy, inner);
        assert!(document.element(inner_copy).is_some_and(|e| e.is_html("p")));
        // Die Kopie eines Dokuments ist ein neues (siehe `documents.rs`).
        let root = document.root();
        let document_copy = document.clone_node(root, true).expect("Kopie");
        assert_ne!(document_copy, root);
        assert_eq!(document.kind(document_copy), Some(NodeKind::Document));

        let target = element(&mut document, "section");
        let old = element(&mut document, "span");
        document.append(target, old).expect("einfügbar");
        let fragment = document.create_fragment();
        let a = element(&mut document, "a");
        let b = element(&mut document, "b");
        document.append(fragment, a).expect("einfügbar");
        document.append(fragment, b).expect("einfügbar");
        assert_eq!(document.replace_all(Some(fragment), target), Ok(()));
        assert_eq!(document.children(target).collect::<Vec<_>>(), [a, b]);
        assert_eq!(document.first_child(fragment), None);
        assert_eq!(document.parent(old), None);
        // Ein Zyklus wird abgelehnt, bevor sich etwas ändert.
        assert_eq!(document.replace_all(Some(target), a), Err(HierarchyError));
        assert_eq!(document.parent(a), Some(target));
        assert_eq!(document.replace_all(None, target), Ok(()));
        assert_eq!(document.first_child(target), None);
    }

    #[test]
    fn connected_nodes() {
        let mut document = Document::new();
        let root = document.root();
        let html = element(&mut document, "html");
        let template = element(&mut document, "template");
        let contents = document.template_contents(template).expect("Inhalt");
        let inner = element(&mut document, "p");
        document.append(root, html).expect("einfügbar");
        document.append(html, template).expect("einfügbar");
        document.append(contents, inner).expect("einfügbar");
        assert!(document.is_connected(root));
        assert!(document.is_connected(template));
        assert!(!document.is_connected(inner));
        document.remove(html);
        assert!(!document.is_connected(template));
    }

    #[test]
    fn namespaces_and_cdata_sections() {
        let mut document = Document::new();
        assert_eq!(
            document.intern_namespace("http://www.w3.org/2000/svg"),
            Namespace::Svg
        );
        let first = document.intern_namespace("urn:a");
        let second = document.intern_namespace("urn:b");
        assert_eq!(first, Namespace::Other(0));
        assert_eq!(second, Namespace::Other(1));
        assert_eq!(document.intern_namespace("urn:a"), first);
        assert_eq!(document.namespace_url(second), Some("urn:b"));
        assert_eq!(
            document.namespace_url(Namespace::Xml),
            Some("http://www.w3.org/XML/1998/namespace")
        );
        assert_eq!(document.namespace_url(Namespace::Other(7)), None);

        let element = document.create_element_ns(
            Some(first),
            Some(DomString::from("a")),
            DomString::from("x"),
            Vec::new(),
        );
        let cdata = document.create_cdata_section(DomString::from("<&>"));
        document.append(element, cdata).expect("einfügbar");
        assert_eq!(document.kind(cdata), Some(NodeKind::CdataSection));
        let copy = document.clone_node(element, true).expect("Kopie");
        assert_eq!(
            document.element(copy).and_then(|e| e.prefix.clone()),
            Some(DomString::from("a"))
        );
        let inner = document.first_child(copy).expect("Kind");
        assert_eq!(document.kind(inner), Some(NodeKind::CdataSection));
        assert_eq!(
            document.data(inner).map(DomString::to_string_lossy),
            Some("<&>".to_owned())
        );
    }

    /// Ein Knoten ohne Kinder und Template-Inhalt ist nur sein eigener
    /// Vorfahr: Ihn einzufügen braucht keinen Weg nach oben. Verschobene
    /// Teilbäume und Wege nach oben zählen in `visits`.
    #[test]
    fn new_nodes_need_no_way_to_the_root() {
        const DEPTH: usize = 1_000;
        let mut document = Document::new();
        let root = document.root();
        let top = element(&mut document, "div");
        document.append(root, top).expect("einfügbar");
        let mut deepest = top;
        for _ in 0..DEPTH {
            let child = element(&mut document, "div");
            document.append(deepest, child).expect("einfügbar");
            deepest = child;
        }
        let leaf = element(&mut document, "p");
        let before = document.visits();
        assert!(!document.is_host_including_inclusive_ancestor(leaf, deepest));
        assert!(document.is_host_including_inclusive_ancestor(deepest, deepest));
        document.append(deepest, leaf).expect("einfügbar");
        // Der neue Knoten selbst, beim Einfügen und bei den Schritten
        // danach.
        assert_eq!(document.visits() - before, 2);
        // Ein Knoten mit Kindern braucht den Weg, und er zählt.
        let before = document.visits();
        assert_eq!(document.append(leaf, top), Err(HierarchyError));
        assert!(document.visits() - before > DEPTH as u64);
        // Ein verschobener Teilbaum zählt jeden seiner Knoten.
        let before = document.visits();
        let other = element(&mut document, "div");
        document.append(root, other).expect("einfügbar");
        let moved = document.first_child(top).expect("Kind");
        document.append(other, moved).expect("einfügbar");
        assert!(document.visits() - before > 2 * DEPTH as u64);
    }

    #[test]
    fn template_contents_and_text() {
        let mut document = Document::new();
        let template = element(&mut document, "template");
        let contents = document.template_contents(template).expect("Inhalt");
        assert_eq!(document.kind(contents), Some(NodeKind::DocumentFragment));
        assert_eq!(document.host(contents), Some(template));
        let inner = element(&mut document, "p");
        document.append(contents, inner).expect("einfügbar");
        // Das Template liegt über seinem Inhalt.
        assert!(document.is_host_including_inclusive_ancestor(template, inner));
        assert!(!document.is_inclusive_ancestor(template, inner));
        assert_eq!(document.append(inner, template), Err(HierarchyError));
        let text = document.create_text(DomString::from("a"));
        document.append_data(text, mb_base::CodePoint::from('b'));
        document.append_data(text, mb_base::CodePoint::from('c'));
        assert_eq!(
            document
                .data(text)
                .map(DomString::to_string_lossy)
                .as_deref(),
            Some("abc")
        );
        assert_eq!(
            document
                .take_changes()
                .iter()
                .filter(|c| matches!(c, Change::Data(_)))
                .count(),
            1
        );
    }
}
