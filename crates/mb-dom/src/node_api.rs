//! Die Algorithmen des DOM Standard, die die Schnittstellen `Node`,
//! `Document` und `Element` für Skripte brauchen und die es im Kern noch
//! nicht gab (Schritt 17d, „Skripte im Dokument“): Einfügen, Ersetzen und
//! Entfernen mit allen Prüfungen und den Fehlern, die Skripte als
//! `DOMException` sehen (§4.2.3), der Textinhalt (§4.4), Daten von
//! Zeichenknoten (§4.10), die Namensprüfung für Elemente (§1.6), die
//! Elemente, die der HTML Standard am Dokument nennt (`head`, `body`,
//! `title`), und was in den lebenden Sammlungen steht (§4.2.10, `children`
//! und die Suchen `getElementsBy…`). Ob eine Sammlung noch stimmt, sagt
//! [`Document::tree_version`]. Dazu Teile der Daten, `splitText`,
//! `wholeText` und `normalize` (§4.10, §4.11, §4.4), Vergleiche von
//! Knoten (`isEqualNode`, `compareDocumentPosition`), *validate and
//! extract* für `createElementNS` (§1.6).
//!
//! Skripte bezahlen die Arbeit an großen Bäumen: Die Zählungen
//! ([`Document::measure_ancestors`], [`Document::measure_children`],
//! [`Document::measure_tree`]) melden die besuchten Knoten in Portionen an
//! den Aufrufer, der sie aus der Arbeitsquote bezahlt, bevor er den
//! eigentlichen Algorithmus ausführt. Verweigert er, endet die Zählung.
//!
//! Was hier fehlt, weil es noch keine Spur hat: Mutation Records und Live
//! Ranges (Codex, siehe `docs/architektur.md` §4.5), Shadow Trees,
//! Custom Elements und eigene Dokumente für Template-Inhalte.

use std::collections::BTreeSet;

use mb_base::DomString;

use crate::attributes::attribute_units;

use crate::html::State;
use crate::{Change, Document, Namespace, NodeId, NodeKind, Payload};

/// Ein Fehler, den der DOM Standard als `DOMException` wirft. Der Name ist
/// der aus der Tabelle der WebIDL (Abschnitt 2.8.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DomError {
    /// „HierarchyRequestError“: Der Knoten passt dort nicht in den Baum.
    HierarchyRequest,
    /// „NotFoundError“: Der Bezugsknoten ist kein Kind des Elternknotens.
    NotFound,
    /// „InvalidCharacterError“: Ein Name taugt nicht.
    InvalidCharacter,
    /// „NotSupportedError“: Das geht hier (noch) nicht.
    NotSupported,
    /// „IndexSizeError“: Die Stelle liegt hinter dem Ende der Daten.
    IndexSize,
    /// „NamespaceError“: Präfix und Namensraum passen nicht zusammen.
    Namespace,
    /// „InUseAttributeError“: Das Attribut hängt schon an einem anderen
    /// Element.
    InUseAttribute,
    /// „SyntaxError“: Ein Wort oder Name ist leer oder hat die falsche Form.
    Syntax,
}

impl DomError {
    /// Der Name der `DOMException`.
    pub const fn name(self) -> &'static str {
        match self {
            DomError::HierarchyRequest => "HierarchyRequestError",
            DomError::NotFound => "NotFoundError",
            DomError::InvalidCharacter => "InvalidCharacterError",
            DomError::NotSupported => "NotSupportedError",
            DomError::IndexSize => "IndexSizeError",
            DomError::Namespace => "NamespaceError",
            DomError::InUseAttribute => "InUseAttributeError",
            DomError::Syntax => "SyntaxError",
        }
    }
}

impl std::fmt::Display for DomError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

impl std::error::Error for DomError {}

impl NodeId {
    /// Nummer und Generation, etwa für die Plätze eines Wrappers in
    /// JavaScript.
    pub const fn to_parts(self) -> (u32, u32) {
        (self.index, self.generation)
    }

    /// Der Knoten zu [`NodeId::to_parts`]. Ob es ihn gibt, sagt erst das
    /// Dokument; eine fremde oder veraltete Nummer gilt dort als unbekannt.
    pub const fn from_parts(index: u32, generation: u32) -> NodeId {
        NodeId { index, generation }
    }
}

/// Ob der Name ein gültiger lokaler Name für ein Element ist (DOM §1.6,
/// *valid element local name*): nicht leer; beginnt er mit einem
/// ASCII-Buchstaben, darf er keinen ASCII-Leerraum, kein U+0000, kein „/“
/// und kein „>“ enthalten; sonst beginnt er mit „:“, „_“ oder einem
/// Codepunkt ab U+0080, gefolgt von ASCII-Buchstaben und -Ziffern, „-“,
/// „.“, „:“, „_“ und Codepunkten ab U+0080. Einzelne Surrogate zählen als
/// Codepunkte ab U+0080.
pub fn is_valid_element_local_name(name: &[u16]) -> bool {
    let Some(&first) = name.first() else {
        return false;
    };
    let alpha = |unit: u16| matches!(unit, 0x41..=0x5A | 0x61..=0x7A);
    if alpha(first) {
        return !name
            .iter()
            .any(|&unit| matches!(unit, 0x09 | 0x0A | 0x0C | 0x0D | 0x20 | 0x00 | 0x2F | 0x3E));
    }
    if !(first == 0x3A || first == 0x5F || first >= 0x80) {
        return false;
    }
    // Eine Codeeinheit ab 0x80 gehört immer zu einem Codepunkt ab U+0080,
    // auch als Teil eines Surrogatpaars.
    name.iter().skip(1).all(|&unit| {
        alpha(unit) || matches!(unit, 0x30..=0x39 | 0x2D | 0x2E | 0x3A | 0x5F) || unit >= 0x80
    })
}

/// Ob die Art ein Zeichenknoten ist (*CharacterData*).
fn is_character_data(kind: NodeKind) -> bool {
    matches!(
        kind,
        NodeKind::Text
            | NodeKind::CdataSection
            | NodeKind::Comment
            | NodeKind::ProcessingInstruction
    )
}

/// Ob die Art ein `Text` ist; ein `CDATASection` erbt von `Text`.
pub(crate) fn is_text(kind: NodeKind) -> bool {
    matches!(kind, NodeKind::Text | NodeKind::CdataSection)
}

/// Entfernt ASCII-Leerraum am Anfang und Ende und fasst ihn dazwischen zu
/// einem Leerzeichen zusammen (Infra, *strip and collapse ASCII
/// whitespace*).
pub fn strip_and_collapse_ascii_whitespace(text: &DomString) -> DomString {
    let mut result = DomString::default();
    let mut pending_space = false;
    for unit in text.code_units() {
        if matches!(unit, 0x09 | 0x0A | 0x0C | 0x0D | 0x20) {
            pending_space = !result.is_empty();
            continue;
        }
        if pending_space {
            result.push_code_unit(0x20);
            pending_space = false;
        }
        result.push_code_unit(unit);
    }
    result
}

/// Die Wörter eines Texts, getrennt durch ASCII-Leerraum, ohne doppelte
/// (*ordered set parser*, DOM §2.3).
pub fn ordered_set(text: &DomString) -> Vec<DomString> {
    let mut seen = BTreeSet::new();
    let mut tokens = Vec::new();
    for_each_token(text, |token| {
        if seen.insert(token.clone()) {
            tokens.push(token);
        }
    });
    tokens
}

/// Ruft `f` für jedes Wort des Texts auf, getrennt durch ASCII-Leerraum,
/// auch für doppelte.
fn for_each_token(text: &DomString, mut f: impl FnMut(DomString)) {
    let mut current = DomString::default();
    for unit in text.code_units().chain(std::iter::once(0x20)) {
        if matches!(unit, 0x09 | 0x0A | 0x0C | 0x0D | 0x20) {
            if !current.is_empty() {
                f(std::mem::take(&mut current));
            }
            continue;
        }
        current.push_code_unit(unit);
    }
}

/// Welche Elemente eine Sammlung enthält (DOM §4.2.10 und §4.4).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ElementFilter {
    /// Die Kinder, die Elemente sind (`children`).
    Children,
    /// Die Nachkommen mit einem qualifizierten Namen, `*` für alle
    /// (*list of elements with qualified name*, `getElementsByTagName`).
    QualifiedName(DomString),
    /// Die Nachkommen mit Namensraum und lokalem Namen, `*` für beliebige;
    /// `None` ist der Namensraum *null* (*list of elements with namespace
    /// and local name*, `getElementsByTagNameNS`).
    NamespaceAndLocalName {
        namespace: Option<DomString>,
        local_name: DomString,
    },
    /// Die Nachkommen mit allen Klassen aus dem Text (*list of elements
    /// with class names*, `getElementsByClassName`).
    ClassNames(DomString),
    /// Die Sammlungen des Dokuments (HTML §3.1.3, *DOM tree accessors*):
    /// HTML-Elemente mit einem dieser lokalen Namen, auf Wunsch nur mit
    /// einem Attribut ohne Namensraum. `images`, `embeds` (und `plugins`),
    /// `forms`, `scripts`, `links` (`a` und `area` mit `href`) und
    /// `anchors` (`a` mit `name`); `applets` hat keine Namen und bleibt leer.
    Html {
        local_names: &'static [&'static str],
        attribute: Option<&'static str>,
    },
    /// Die HTML-Elemente, deren Attribut `name` genau der Text ist
    /// (`getElementsByName`).
    Name(DomString),
    /// Die Elemente eines `form`, das die Wurzel ist (`form.elements`):
    /// die *listed*, die es besitzt, ohne die im Zustand *Image Button*,
    /// im ganzen Baum des `form` (HTML §4.10.3).
    FormElements,
    /// Davon die mit dieser ID oder diesem Attribut `name` (die
    /// `RadioNodeList` von `form[name]` und `elements.namedItem(name)`).
    FormNamed(DomString),
    /// Die `img` mit dieser ID oder diesem Attribut `name`, die das `form`
    /// besitzt (`form[name]`, wenn kein Element aus `form.elements` passt).
    FormNamedImages(DomString),
    /// Die *listed* Nachkommen (`fieldset.elements`).
    Listed,
    /// Die `label` im Baum der Wurzel, die sie beschriften (`labels`).
    Labels,
    /// Die Optionen eines `select` (*list of options*, `options`).
    Options,
    /// Davon die gewählten (`selectedOptions`).
    SelectedOptions,
    /// Die benannten Objekte eines Fensters mit diesem Namen (HTML §7.2.2.3,
    /// *named objects*), soweit sie Elemente sind: die mit dieser ID und
    /// die `embed`, `form`, `img` und `object` im HTML-Namensraum mit
    /// diesem Attribut `name`. Der leere Name passt zu keinem.
    WindowNamed(DomString),
}

/// Die lokalen Namen der HTML-Elemente, die ihr Attribut `name` als
/// benannte Eigenschaft des Fensters zeigen (HTML §7.2.2.3).
const WINDOW_NAMED_ELEMENTS: [&str; 4] = ["embed", "form", "img", "object"];

impl ElementFilter {
    /// `document.images`
    pub const IMAGES: ElementFilter = ElementFilter::Html {
        local_names: &["img"],
        attribute: None,
    };
    /// `document.embeds` und `document.plugins`
    pub const EMBEDS: ElementFilter = ElementFilter::Html {
        local_names: &["embed"],
        attribute: None,
    };
    /// `document.forms`
    pub const FORMS: ElementFilter = ElementFilter::Html {
        local_names: &["form"],
        attribute: None,
    };
    /// `document.scripts`
    pub const SCRIPTS: ElementFilter = ElementFilter::Html {
        local_names: &["script"],
        attribute: None,
    };
    /// `document.links`
    pub const LINKS: ElementFilter = ElementFilter::Html {
        local_names: &["a", "area"],
        attribute: Some("href"),
    };
    /// `document.anchors`
    pub const ANCHORS: ElementFilter = ElementFilter::Html {
        local_names: &["a"],
        attribute: Some("name"),
    };
    /// `document.applets`: immer leer.
    pub const APPLETS: ElementFilter = ElementFilter::Html {
        local_names: &[],
        attribute: None,
    };
}

/// Ein [`ElementFilter`], vorbereitet für die Suche.
enum Matcher {
    Any,
    None,
    QualifiedName {
        name: DomString,
        lowered: DomString,
        html: bool,
    },
    NamespaceAndLocalName {
        namespace: Option<Option<DomString>>,
        local_name: Option<DomString>,
    },
    /// Die gesuchten Klassen, im Quirks-Modus in Kleinbuchstaben.
    ClassNames {
        classes: BTreeSet<DomString>,
        quirks: bool,
    },
    Html {
        local_names: &'static [&'static str],
        attribute: Option<&'static str>,
    },
    Name(DomString),
    WindowNamed(DomString),
}

/// So viele verglichene Codeeinheiten zählen beim Suchen wie ein besuchter
/// Knoten, wie bei den Bindings (256 Codeeinheiten oder 16 Knoten je
/// Arbeitsschritt).
pub(crate) const UNITS_PER_NODE: usize = 16;

/// Ein Attribut, an dem die Suche nach `href` oder `name` vorbeigeht, zählt
/// wie ein besuchter Knoten.
const UNITS_PER_ATTRIBUTE: usize = UNITS_PER_NODE;

impl Document {
    // Lesen

    /// Die Wurzel von `node` (*root*): der oberste Vorfahr, sonst der
    /// Knoten selbst.
    pub fn root_of(&self, node: NodeId) -> NodeId {
        let mut current = node;
        while let Some(parent) = self.parent(current) {
            current = parent;
        }
        current
    }

    /// Das Dokumentelement (*document element*) des Dokuments von
    /// `document`: das Element unter den Kindern des Dokuments.
    pub fn document_element(&self, document: NodeId) -> Option<NodeId> {
        self.children(self.document_of(document))
            .find(|&child| self.kind(child) == Some(NodeKind::Element))
    }

    /// Das `html`-Element (HTML, *the html element*): das
    /// Dokumentelement, wenn es ein HTML-`html` ist.
    pub fn html_element(&self, document: NodeId) -> Option<NodeId> {
        self.document_element(document)
            .filter(|&element| self.element(element).is_some_and(|e| e.is_html("html")))
    }

    /// Das erste Kind des `html`-Elements, das ein HTML-Element mit einem
    /// der Namen ist.
    fn html_child(&self, document: NodeId, names: &[&str]) -> Option<NodeId> {
        let html = self.html_element(document)?;
        self.children(html).find(|&child| {
            self.element(child)
                .is_some_and(|element| names.iter().any(|name| element.is_html(name)))
        })
    }

    /// `document.head` (HTML, *the head element*).
    pub fn head(&self, document: NodeId) -> Option<NodeId> {
        self.html_child(document, &["head"])
    }

    /// `document.body` (HTML, *the body element*): das erste `body` oder
    /// `frameset` unter dem `html`-Element.
    pub fn body(&self, document: NodeId) -> Option<NodeId> {
        self.html_child(document, &["body", "frameset"])
    }

    /// Das SVG-`svg`, wenn es das Dokumentelement ist.
    fn svg_document_element(&self, document: NodeId) -> Option<NodeId> {
        self.document_element(document).filter(|&element| {
            self.element(element)
                .is_some_and(|element| element.is(Namespace::Svg, "svg"))
        })
    }

    /// Das erste Kind `title` aus SVG von `svg`.
    fn svg_title(&self, svg: NodeId) -> Option<NodeId> {
        self.children(svg).find(|&child| {
            self.element(child)
                .is_some_and(|element| element.is(Namespace::Svg, "title"))
        })
    }

    /// Das `title`-Element (HTML, *the title element*): das erste
    /// HTML-`title` im Dokument in Baumreihenfolge.
    fn title_element(&self, document: NodeId) -> Option<NodeId> {
        let root = self.document_of(document);
        let mut current = self.first_child(root);
        while let Some(node) = current {
            if self
                .element(node)
                .is_some_and(|element| element.is_html("title"))
            {
                return Some(node);
            }
            current = self.following(node, root);
        }
        None
    }

    /// Das Element, dessen Text [`Document::set_title`] ersetzen würde,
    /// wenn es schon da ist.
    pub fn title_target(&self, document: NodeId) -> Option<NodeId> {
        match self.svg_document_element(document) {
            Some(svg) => self.svg_title(svg),
            None => self.title_element(document),
        }
    }

    /// Der Titel des Dokuments (HTML, `document.title`, Getter): Ist das
    /// Dokumentelement ein SVG-`svg`, gilt sein erstes Kind `title` aus
    /// SVG, sonst das erste HTML-`title` im Dokument; davon der
    /// *child text content*, mit zusammengefasstem Leerraum.
    pub fn title(&self, document: NodeId) -> DomString {
        self.title_target(document)
            .map_or_else(DomString::default, |title| {
                strip_and_collapse_ascii_whitespace(&self.child_text_content(title))
            })
    }

    /// `document.title = value` (HTML, Setter): Bei einem SVG-`svg` als
    /// Dokumentelement bekommt sein erstes `title` den Text, notfalls ein
    /// neues als erstes Kind. Bei einem Dokumentelement aus HTML bekommt
    /// ihn das `title`-Element, notfalls ein neues am Ende von `head`; ohne
    /// beide geschieht nichts, ebenso bei anderen Dokumentelementen.
    pub fn set_title(&mut self, document: NodeId, value: DomString) {
        let document = self.document_of(document);
        let element = if let Some(svg) = self.svg_document_element(document) {
            match self.svg_title(svg) {
                Some(title) => title,
                None => {
                    let title = self.in_document(document, |store| {
                        store.create_element(
                            Some(Namespace::Svg),
                            DomString::from("title"),
                            Vec::new(),
                        )
                    });
                    let first = self.first_child(svg);
                    self.insert(title, svg, first);
                    title
                }
            }
        } else if self
            .document_element(document)
            .and_then(|element| self.element(element))
            .is_some_and(|element| element.namespace == Some(Namespace::Html))
        {
            match (self.title_element(document), self.head(document)) {
                (Some(title), _) => title,
                (None, Some(head)) => {
                    let title = self.in_document(document, |store| {
                        store.create_element(
                            Some(Namespace::Html),
                            DomString::from("title"),
                            Vec::new(),
                        )
                    });
                    self.insert(title, head, None);
                    title
                }
                (None, None) => return,
            }
        } else {
            return;
        };
        self.string_replace_all(value, element);
    }

    /// *child text content*: die Daten der `Text`-Kinder, aneinandergehängt.
    pub fn child_text_content(&self, node: NodeId) -> DomString {
        let mut text = DomString::default();
        for child in self.children(node) {
            if self.kind(child).is_some_and(is_text)
                && let Some(data) = self.data(child)
            {
                text.push_dom_string(data);
            }
        }
        text
    }

    /// *descendant text content*: die Daten aller `Text`-Nachkommen in
    /// Baumreihenfolge.
    pub fn descendant_text_content(&self, node: NodeId) -> DomString {
        let mut text = DomString::default();
        let mut current = self.first_child(node);
        while let Some(descendant) = current {
            if self.kind(descendant).is_some_and(is_text)
                && let Some(data) = self.data(descendant)
            {
                text.push_dom_string(data);
            }
            current = self.following(descendant, node);
        }
        text
    }

    /// `textContent` (Getter, *get text content*): für ein Fragment und
    /// ein Element der *descendant text content*, für einen Zeichenknoten
    /// seine Daten, für einen Attr sein Wert, sonst nichts (*null*).
    pub fn text_content(&self, node: NodeId) -> Option<DomString> {
        match self.kind(node)? {
            NodeKind::DocumentFragment | NodeKind::Element => {
                Some(self.descendant_text_content(node))
            }
            NodeKind::Attribute => self.attr_value(node).cloned(),
            kind if is_character_data(kind) => self.data(node).cloned(),
            _ => None,
        }
    }

    /// `textContent` (Setter, *set text content*): Ein Fragment und ein
    /// Element bekommen statt ihrer Kinder einen Textknoten mit `value`
    /// (*string replace all*), ein Zeichenknoten bekommt `value` als Daten;
    /// sonst geschieht nichts.
    pub fn set_text_content(&mut self, node: NodeId, value: DomString) {
        match self.kind(node) {
            Some(NodeKind::DocumentFragment | NodeKind::Element) => {
                self.string_replace_all(value, node);
            }
            Some(kind) if is_character_data(kind) => self.set_data(node, value),
            _ => {}
        }
    }

    /// *string replace all*: Ein neuer Textknoten mit `value`, wenn es
    /// nicht leer ist, ersetzt alle Kinder von `parent`.
    pub fn string_replace_all(&mut self, value: DomString, parent: NodeId) {
        let node =
            (!value.is_empty()).then(|| self.in_document(parent, |store| store.create_text(value)));
        self.replace_all_unchecked(node, parent);
    }

    /// Setzt die Daten eines Zeichenknotens auf `data`, wie *replace data*
    /// mit dem ganzen alten Inhalt (DOM §4.10). Live Ranges und Mutation
    /// Records gibt es noch nicht.
    pub fn set_data(&mut self, node: NodeId, data: DomString) {
        let Some(slot) = self.slot(node) else {
            return;
        };
        let target = match self.payload.get_mut(slot) {
            Some(
                Payload::Text(target)
                | Payload::CdataSection(target)
                | Payload::Comment(target)
                | Payload::ProcessingInstruction { data: target, .. },
            ) => target,
            _ => return,
        };
        *target = data;
        if self.journal.last() != Some(&Change::Data(node)) {
            self.journal.push(Change::Data(node));
        }
        // *replace data*, Schritt 12: die *children changed steps* des
        // Elternknotens.
        if let Some(parent) = self.parent(node) {
            self.children_changed_steps(parent);
        }
    }

    // Einfügen, Ersetzen, Entfernen

    /// Ob `parent` ein Kind hat, auf das `test` zutrifft und das nicht
    /// `except` ist.
    fn has_child(&self, parent: NodeId, except: Option<NodeId>, test: NodeKind) -> bool {
        self.children(parent)
            .any(|child| Some(child) != except && self.kind(child) == Some(test))
    }

    /// Ob nach `child` (ausschließlich) ein Kind der Art `test` folgt.
    fn kind_follows(&self, child: NodeId, test: NodeKind) -> bool {
        let mut current = self.next_sibling(child);
        while let Some(node) = current {
            if self.kind(node) == Some(test) {
                return true;
            }
            current = self.next_sibling(node);
        }
        false
    }

    /// Ob vor `child` (ausschließlich) ein Kind der Art `test` steht.
    fn kind_precedes(&self, child: NodeId, test: NodeKind) -> bool {
        let mut current = self.previous_sibling(child);
        while let Some(node) = current {
            if self.kind(node) == Some(test) {
                return true;
            }
            current = self.previous_sibling(node);
        }
        false
    }

    /// Die Prüfungen 1, 2, 4 und 5, die *ensure pre-insert validity* und
    /// *replace* gemeinsam haben; `child` ist der Bezugsknoten, der schon
    /// geprüft ist.
    fn check_kinds(&self, node: NodeId, parent: NodeId) -> Result<NodeKind, DomError> {
        let parent_kind = self.kind(parent).ok_or(DomError::NotFound)?;
        if !matches!(
            parent_kind,
            NodeKind::Document | NodeKind::DocumentFragment | NodeKind::Element
        ) {
            return Err(DomError::HierarchyRequest);
        }
        let node_kind = self.kind(node).ok_or(DomError::NotFound)?;
        if self.is_host_including_inclusive_ancestor(node, parent) {
            return Err(DomError::HierarchyRequest);
        }
        let fits = matches!(
            node_kind,
            NodeKind::DocumentFragment | NodeKind::DocumentType | NodeKind::Element
        ) || is_character_data(node_kind);
        if !fits {
            return Err(DomError::HierarchyRequest);
        }
        let is_document = parent_kind == NodeKind::Document;
        if (is_text(node_kind) && is_document)
            || (node_kind == NodeKind::DocumentType && !is_document)
        {
            return Err(DomError::HierarchyRequest);
        }
        Ok(node_kind)
    }

    /// Die Element- und Textkinder eines Fragments: ob es ein `Text`-Kind
    /// hat und wie viele Elementkinder.
    fn fragment_children(&self, fragment: NodeId) -> (bool, usize) {
        let mut text = false;
        let mut elements = 0usize;
        for child in self.children(fragment) {
            match self.kind(child) {
                Some(kind) if is_text(kind) => text = true,
                Some(NodeKind::Element) => elements = elements.saturating_add(1),
                _ => {}
            }
        }
        (text, elements)
    }

    /// *ensure pre-insert validity* (DOM §4.2.3): ob `node` vor `child` in
    /// `parent` passt.
    pub fn ensure_pre_insert_validity(
        &self,
        node: NodeId,
        parent: NodeId,
        child: Option<NodeId>,
    ) -> Result<(), DomError> {
        // Schritt 1 und 2 vor 3, wie der Standard sie ordnet.
        let parent_kind = self.kind(parent).ok_or(DomError::NotFound)?;
        if !matches!(
            parent_kind,
            NodeKind::Document | NodeKind::DocumentFragment | NodeKind::Element
        ) {
            return Err(DomError::HierarchyRequest);
        }
        if self.kind(node).is_none() {
            return Err(DomError::NotFound);
        }
        if self.is_host_including_inclusive_ancestor(node, parent) {
            return Err(DomError::HierarchyRequest);
        }
        if let Some(child) = child
            && self.parent(child) != Some(parent)
        {
            return Err(DomError::NotFound);
        }
        let node_kind = self.check_kinds(node, parent)?;
        if parent_kind != NodeKind::Document {
            return Ok(());
        }
        // Schritt 6: Ein Dokument hat höchstens ein Element und einen
        // Doctype, der Doctype vor dem Element.
        let doctype_at_or_after = |child: Option<NodeId>| {
            child.is_some_and(|child| {
                self.kind(child) == Some(NodeKind::DocumentType)
                    || self.kind_follows(child, NodeKind::DocumentType)
            })
        };
        let wrong = match node_kind {
            NodeKind::DocumentFragment => {
                let (text, elements) = self.fragment_children(node);
                text || elements > 1
                    || (elements == 1
                        && (self.has_child(parent, None, NodeKind::Element)
                            || doctype_at_or_after(child)))
            }
            NodeKind::Element => {
                self.has_child(parent, None, NodeKind::Element) || doctype_at_or_after(child)
            }
            NodeKind::DocumentType => {
                self.has_child(parent, None, NodeKind::DocumentType)
                    || match child {
                        Some(child) => self.kind_precedes(child, NodeKind::Element),
                        None => self.has_child(parent, None, NodeKind::Element),
                    }
            }
            _ => false,
        };
        if wrong {
            return Err(DomError::HierarchyRequest);
        }
        Ok(())
    }

    /// *pre-insert* (DOM §4.2.3): prüft und fügt `node` vor `child` in
    /// `parent` ein. Gibt `node` zurück.
    pub fn pre_insert(
        &mut self,
        node: NodeId,
        parent: NodeId,
        child: Option<NodeId>,
    ) -> Result<NodeId, DomError> {
        self.ensure_pre_insert_validity(node, parent, child)?;
        let reference = if child == Some(node) {
            self.next_sibling(node)
        } else {
            child
        };
        self.insert(node, parent, reference);
        Ok(node)
    }

    /// *replace* (DOM §4.2.3): ersetzt `child` in `parent` durch `node`.
    /// Gibt `child` zurück.
    pub fn replace_child(
        &mut self,
        child: NodeId,
        node: NodeId,
        parent: NodeId,
    ) -> Result<NodeId, DomError> {
        let parent_kind = self.kind(parent).ok_or(DomError::NotFound)?;
        if !matches!(
            parent_kind,
            NodeKind::Document | NodeKind::DocumentFragment | NodeKind::Element
        ) {
            return Err(DomError::HierarchyRequest);
        }
        if self.kind(node).is_none() {
            return Err(DomError::NotFound);
        }
        if self.is_host_including_inclusive_ancestor(node, parent) {
            return Err(DomError::HierarchyRequest);
        }
        if self.parent(child) != Some(parent) {
            return Err(DomError::NotFound);
        }
        let node_kind = self.check_kinds(node, parent)?;
        if parent_kind == NodeKind::Document {
            let wrong = match node_kind {
                NodeKind::DocumentFragment => {
                    let (text, elements) = self.fragment_children(node);
                    text || elements > 1
                        || (elements == 1
                            && (self.has_child(parent, Some(child), NodeKind::Element)
                                || self.kind_follows(child, NodeKind::DocumentType)))
                }
                NodeKind::Element => {
                    self.has_child(parent, Some(child), NodeKind::Element)
                        || self.kind_follows(child, NodeKind::DocumentType)
                }
                NodeKind::DocumentType => {
                    self.has_child(parent, Some(child), NodeKind::DocumentType)
                        || self.kind_precedes(child, NodeKind::Element)
                }
                _ => false,
            };
            if wrong {
                return Err(DomError::HierarchyRequest);
            }
        }
        // Schritte 7 bis 13.
        let mut reference = self.next_sibling(child);
        if reference == Some(node) {
            reference = self.next_sibling(node);
        }
        self.remove(child);
        self.insert(node, parent, reference);
        Ok(child)
    }

    /// *pre-remove* (DOM §4.2.3): entfernt `child` aus `parent`, wenn es
    /// dort ein Kind ist. Gibt `child` zurück.
    pub fn pre_remove(&mut self, child: NodeId, parent: NodeId) -> Result<NodeId, DomError> {
        if self.parent(child) != Some(parent) {
            return Err(DomError::NotFound);
        }
        self.remove(child);
        Ok(child)
    }
}

/// So viele Knoten meldet eine Zählung auf einmal an ihren Auftraggeber.
const BATCH: usize = 64;

/// Was eine Zählung über einen Teilbaum weiß ([`Document::measure_tree`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TreeSize {
    /// Die Knoten, mit denen in Template-Inhalten.
    pub nodes: usize,
    /// Die HTML-Elemente `option` und `selectedcontent`, die gewählten
    /// `input` und die Elemente in einer *past names map*. Ihre Schritte
    /// beim Einfügen und Entfernen gehen über das ganze `select` oder, für
    /// die Regel der Radiogruppe und den Formularbesitzer, über den ganzen
    /// Baum.
    pub options: usize,
    /// Die Codeeinheiten der Daten, der Namen und der Attribute.
    pub units: usize,
}

/// So viele Bytes zählt ein Knoten ohne seine Texte, wenn Speicher für neue
/// Knoten bezahlt oder begrenzt wird ([`TreeSize::bytes`]): die Spalten des
/// Dokumentspeichers, der Inhalt und in mb-web der Eintrag für einen
/// Wrapper, großzügig gerundet.
pub const NODE_BYTES: u64 = 128;

impl TreeSize {
    /// Die Bytes, die diese Knoten ungefähr belegen: [`NODE_BYTES`] je
    /// Knoten und zwei je Codeeinheit.
    pub fn bytes(self) -> u64 {
        let nodes = u64::try_from(self.nodes).unwrap_or(u64::MAX);
        let units = u64::try_from(self.units).unwrap_or(u64::MAX);
        nodes
            .saturating_mul(NODE_BYTES)
            .saturating_add(units.saturating_mul(2))
    }
}

/// Meldet besuchte Knoten in Portionen an `work`; sagt es nein, ist die
/// Zählung zu Ende.
pub(crate) struct Tally<'w> {
    work: &'w mut dyn FnMut(usize) -> bool,
    pending: usize,
}

impl<'w> Tally<'w> {
    pub(crate) fn new(work: &'w mut dyn FnMut(usize) -> bool) -> Tally<'w> {
        Tally { work, pending: 0 }
    }

    pub(crate) fn visit(&mut self) -> Option<()> {
        self.pending = self.pending.saturating_add(1);
        if self.pending >= BATCH {
            self.flush()
        } else {
            Some(())
        }
    }

    /// Zählt Arbeit, die so viel kostet wie `count` Knoten.
    pub(crate) fn add(&mut self, count: usize) -> Option<()> {
        self.pending = self.pending.saturating_add(count);
        if self.pending >= BATCH {
            self.flush()
        } else {
            Some(())
        }
    }

    pub(crate) fn flush(&mut self) -> Option<()> {
        let pending = std::mem::take(&mut self.pending);
        (pending == 0 || (self.work)(pending)).then_some(())
    }
}

impl Document {
    // Zählungen

    /// Zählt `node` und seine Vorfahren, über ein Template-Inhalt hinweg
    /// auch dessen `template` (*host-including inclusive ancestors*).
    pub fn measure_ancestors(
        &self,
        node: NodeId,
        work: &mut dyn FnMut(usize) -> bool,
    ) -> Option<usize> {
        let mut tally = Tally::new(work);
        let mut count = 0usize;
        let mut current = Some(node);
        while let Some(ancestor) = current {
            tally.visit()?;
            count = count.saturating_add(1);
            current = self.parent(ancestor).or_else(|| self.host(ancestor));
        }
        tally.flush()?;
        Some(count)
    }

    /// Zählt die Kinder von `node`.
    pub fn measure_children(
        &self,
        node: NodeId,
        work: &mut dyn FnMut(usize) -> bool,
    ) -> Option<usize> {
        let mut tally = Tally::new(work);
        let mut count = 0usize;
        for _ in self.children(node) {
            tally.visit()?;
            count = count.saturating_add(1);
        }
        tally.flush()?;
        Some(count)
    }

    /// Was ein einzelner Knoten zählt, ohne Kinder. Bei einem Element
    /// zählen Präfix, lokaler Name und *is value*, bei seinen Attributen
    /// auch Präfix und Wert (Skripte können mit `createElementNS` lange
    /// Präfixe anlegen) und je Attribut [`crate::ATTRIBUTE_UNITS`].
    pub fn measure_node(&self, node: NodeId) -> TreeSize {
        let mut size = TreeSize {
            nodes: 1,
            ..TreeSize::default()
        };
        size.units = match self.payload(node) {
            Some(Payload::Element(element)) => {
                if element.is_html("option")
                    || element.is_html("selectedcontent")
                    || matches!(element.state, State::Input { checked: true, .. })
                    || self.past_name_index.contains_key(&node)
                {
                    size.options = 1;
                }
                let name = element
                    .local_name
                    .len()
                    .saturating_add(element.prefix.as_ref().map_or(0, DomString::len))
                    .saturating_add(self.is_value(node).map_or(0, DomString::len));
                element
                    .attributes
                    .iter()
                    .fold(name, |units, attribute| {
                        units
                            .saturating_add(crate::ATTRIBUTE_UNITS)
                            .saturating_add(attribute_units(attribute))
                    })
                    .saturating_add(element.state.value_units())
            }
            Some(Payload::Text(data) | Payload::CdataSection(data) | Payload::Comment(data)) => {
                data.len()
            }
            Some(Payload::ProcessingInstruction { target, data }) => {
                target.len().saturating_add(data.len())
            }
            Some(Payload::Doctype(doctype)) => doctype
                .name
                .len()
                .saturating_add(doctype.public_id.len())
                .saturating_add(doctype.system_id.len()),
            Some(Payload::Attr(attr)) => attr
                .prefix
                .as_ref()
                .map_or(0, DomString::len)
                .saturating_add(attr.local_name.len())
                .saturating_add(attr.value.len()),
            Some(Payload::Document(_) | Payload::Fragment { .. }) => 0,
            None => {
                size.nodes = 0;
                0
            }
        };
        size
    }

    /// Zählt `node` und seine Nachkommen, mit allen Template-Inhalten und
    /// Shadow Trees darin.
    pub fn measure_tree(
        &self,
        node: NodeId,
        work: &mut dyn FnMut(usize) -> bool,
    ) -> Option<TreeSize> {
        let mut tally = Tally::new(work);
        let mut size = TreeSize::default();
        let mut roots = vec![node];
        while let Some(root) = roots.pop() {
            let mut current = Some(root);
            while let Some(visited) = current {
                tally.visit()?;
                let node = self.measure_node(visited);
                size.nodes = size.nodes.saturating_add(node.nodes);
                size.options = size.options.saturating_add(node.options);
                size.units = size.units.saturating_add(node.units);
                if let Some(contents) = self.template_contents(visited) {
                    roots.push(contents);
                }
                current = self.following_shadow_including(visited, root);
            }
        }
        tally.flush()?;
        Some(size)
    }

    /// Zählt, was *clone a node* für `node` anlegt: mit `subtree` den
    /// ganzen Teilbaum ([`Document::measure_tree`]), sonst den Knoten und
    /// seinen Shadow Root mit Inhalt, wenn der *clonable* ist; den kopiert
    /// es auch ohne `subtree`.
    pub fn measure_clone(
        &self,
        node: NodeId,
        subtree: bool,
        work: &mut dyn FnMut(usize) -> bool,
    ) -> Option<TreeSize> {
        if subtree {
            return self.measure_tree(node, work);
        }
        let mut size = self.measure_node(node);
        let clonable = self.shadow_root(node).filter(|&shadow| {
            self.shadow_root_data(shadow)
                .is_some_and(|data| data.clonable)
        });
        if let Some(shadow) = clonable {
            let shadow = self.measure_tree(shadow, work)?;
            size.nodes = size.nodes.saturating_add(shadow.nodes);
            size.options = size.options.saturating_add(shadow.options);
            size.units = size.units.saturating_add(shadow.units);
        }
        Some(size)
    }

    /// Zählt die Knoten, die seit `since` ([`Document::len`] zu dem
    /// Zeitpunkt) angelegt wurden, jeden wie [`Document::measure_node`].
    /// Weil das Dokument keinen Knoten freigibt, ist das alles, was
    /// Algorithmen seitdem angelegt haben, auch nebenbei, etwa die Kopien
    /// für `selectedcontent`. Die Arbeit ist so groß wie das Anlegen
    /// selbst; wer anlegt, hat sie also schon bezahlt.
    pub fn measure_created(&self, since: usize) -> TreeSize {
        let mut size = TreeSize::default();
        for index in since..self.len() {
            let Some(node) = u32::try_from(index).ok().and_then(|index| self.id(index)) else {
                break;
            };
            let node = self.measure_node(node);
            size.nodes = size.nodes.saturating_add(node.nodes);
            size.options = size.options.saturating_add(node.options);
            size.units = size.units.saturating_add(node.units);
        }
        size
    }

    /// Ob `node` zu den Knoten gehört, die [`Document::measure_created`]
    /// ab `since` misst, also ab dieser Nummer angelegt wurde.
    pub fn is_created_since(&self, node: NodeId, since: usize) -> bool {
        self.slot(node).is_some_and(|slot| slot >= since)
    }
}

impl Document {
    // Sammlungen

    /// Der qualifizierte Name eines Elements: Präfix, „:“ und lokaler Name.
    pub fn qualified_name(&self, node: NodeId) -> Option<DomString> {
        let element = self.element(node)?;
        let Some(prefix) = &element.prefix else {
            return Some(element.local_name.clone());
        };
        let mut name = prefix.clone();
        name.push_code_unit(u16::from(b':'));
        for unit in element.local_name.code_units() {
            name.push_code_unit(unit);
        }
        Some(name)
    }

    /// Das Element, bei dem die Suche nach einem Namensraum für `node`
    /// beginnt (DOM §4.4, *locate a namespace*, die Fälle je Art): ein
    /// Element selbst, beim Dokument sein Wurzelelement, bei einem `Attr`
    /// sein Element, bei Doctype und Fragment keins, sonst das
    /// Elternelement.
    fn namespace_scope(&self, node: NodeId) -> Option<NodeId> {
        match self.kind(node)? {
            NodeKind::Element => Some(node),
            NodeKind::Document => self.document_element(node),
            NodeKind::DocumentType | NodeKind::DocumentFragment => None,
            NodeKind::Attribute => self.attr(node)?.element(),
            _ => self
                .parent(node)
                .filter(|&parent| self.element(parent).is_some()),
        }
    }

    /// *locate a namespace* für `node` mit `prefix` (DOM §4.4): die URL,
    /// an die das Präfix (ohne: der Standardnamensraum) dort gebunden ist.
    /// Geht ohne Rekursion die Elternelemente hinauf; `visit` zählt jedes.
    pub fn locate_namespace(
        &self,
        node: NodeId,
        prefix: Option<&DomString>,
        visit: &mut dyn FnMut() -> bool,
    ) -> Option<Option<DomString>> {
        let mut current = self.namespace_scope(node);
        if current.is_none() {
            return Some(None);
        }
        // An einem Element sind `xml` und `xmlns` immer gebunden.
        match prefix {
            Some(prefix) if *prefix == "xml" => {
                return Some(Namespace::Xml.url().map(DomString::from));
            }
            Some(prefix) if *prefix == "xmlns" => {
                return Some(Namespace::Xmlns.url().map(DomString::from));
            }
            _ => {}
        }
        while let Some(node) = current {
            if !visit() {
                return None;
            }
            let element = self.element(node)?;
            if let Some(namespace) = element.namespace
                && element.prefix.as_ref() == prefix
            {
                return Some(self.namespace_url(namespace).map(DomString::from));
            }
            let declaration = element.attributes.iter().find(|attribute| {
                attribute.namespace == Some(Namespace::Xmlns)
                    && match prefix {
                        Some(prefix) => {
                            attribute.prefix.as_ref().is_some_and(|own| *own == "xmlns")
                                && attribute.local_name == *prefix
                        }
                        None => attribute.prefix.is_none() && attribute.local_name == "xmlns",
                    }
            });
            if let Some(declaration) = declaration {
                return Some((!declaration.value.is_empty()).then(|| declaration.value.clone()));
            }
            current = self
                .parent(node)
                .filter(|&parent| self.element(parent).is_some());
        }
        Some(None)
    }

    /// *locate a namespace prefix* für `node` und `namespace` (DOM §4.4,
    /// `lookupPrefix`): das Präfix eines Elements in diesem Namensraum oder
    /// das erste, das ein Attribut `xmlns:…` an ihn bindet, nach oben
    /// gesucht.
    pub fn locate_namespace_prefix(
        &self,
        node: NodeId,
        namespace: &DomString,
        visit: &mut dyn FnMut() -> bool,
    ) -> Option<Option<DomString>> {
        let mut current = self.namespace_scope(node);
        while let Some(node) = current {
            if !visit() {
                return None;
            }
            let element = self.element(node)?;
            let own = element
                .namespace
                .and_then(|own| self.namespace_url(own))
                .is_some_and(|url| *namespace == *url);
            if own && let Some(prefix) = &element.prefix {
                return Some(Some(prefix.clone()));
            }
            let declaration = element.attributes.iter().find(|attribute| {
                attribute
                    .prefix
                    .as_ref()
                    .is_some_and(|prefix| *prefix == "xmlns")
                    && attribute.value == *namespace
            });
            if let Some(declaration) = declaration {
                return Some(Some(declaration.local_name.clone()));
            }
            current = self
                .parent(node)
                .filter(|&parent| self.element(parent).is_some());
        }
        Some(None)
    }

    /// Die ID eines Elements (DOM §3.9): sein Attribut `id`, wenn es nicht
    /// leer ist.
    pub fn element_id(&self, node: NodeId) -> Option<&DomString> {
        self.element(node)?
            .attribute("id")
            .filter(|id| !id.is_empty())
    }

    /// Wonach `filter` sucht; ob Namen klein werden und Klassen ohne
    /// Groß- und Kleinschreibung gelten, sagt das Dokument von `root`.
    fn matcher(&self, root: NodeId, filter: &ElementFilter) -> Matcher {
        let star = |text: &DomString| *text == "*";
        match filter {
            ElementFilter::Children => Matcher::Any,
            ElementFilter::QualifiedName(name) if star(name) => Matcher::Any,
            ElementFilter::QualifiedName(name) => Matcher::QualifiedName {
                name: name.clone(),
                lowered: name.to_ascii_lowercase(),
                html: self.is_html_document(root),
            },
            ElementFilter::NamespaceAndLocalName {
                namespace,
                local_name,
            } => {
                // Der leere Namensraum ist *null*.
                let namespace = namespace.clone().filter(|namespace| !namespace.is_empty());
                Matcher::NamespaceAndLocalName {
                    namespace: (!namespace.as_ref().is_some_and(star)).then_some(namespace),
                    local_name: (!star(local_name)).then(|| local_name.clone()),
                }
            }
            ElementFilter::ClassNames(text) => {
                let quirks = self.quirks_mode(root) == crate::QuirksMode::Quirks;
                let mut classes = BTreeSet::new();
                for_each_token(text, |token| {
                    classes.insert(if quirks {
                        token.to_ascii_lowercase()
                    } else {
                        token
                    });
                });
                if classes.is_empty() {
                    Matcher::None
                } else {
                    Matcher::ClassNames { classes, quirks }
                }
            }
            ElementFilter::Html {
                local_names: [], ..
            } => Matcher::None,
            ElementFilter::Html {
                local_names,
                attribute,
            } => Matcher::Html {
                local_names,
                attribute: *attribute,
            },
            ElementFilter::Name(name) => Matcher::Name(name.clone()),
            ElementFilter::WindowNamed(name) if name.is_empty() => Matcher::None,
            ElementFilter::WindowNamed(name) => Matcher::WindowNamed(name.clone()),
            // Die Formularsammlungen gehen eigene Wege (`forms.rs`).
            ElementFilter::FormElements
            | ElementFilter::FormNamed(_)
            | ElementFilter::FormNamedImages(_)
            | ElementFilter::Listed
            | ElementFilter::Labels
            | ElementFilter::Options
            | ElementFilter::SelectedOptions => Matcher::None,
        }
    }

    /// Ob das Element passt, und wie viele Codeeinheiten der Vergleich dafür
    /// ansehen musste.
    fn matches(&self, node: NodeId, matcher: &Matcher) -> (bool, usize) {
        let Some(element) = self.element(node) else {
            return (false, 0);
        };
        match matcher {
            Matcher::Any => (true, 0),
            Matcher::None => (false, 0),
            Matcher::QualifiedName {
                name,
                lowered,
                html,
            } => {
                let wanted = if *html && element.namespace == Some(Namespace::Html) {
                    lowered
                } else {
                    name
                };
                // Ohne Kopie und nur bei gleicher Länge Einheit für Einheit.
                let length = element
                    .prefix
                    .as_ref()
                    .map_or(0, |prefix| prefix.len().saturating_add(1))
                    .saturating_add(element.local_name.len());
                if length != wanted.len() {
                    return (false, 0);
                }
                let colon = std::iter::once(u16::from(b':'));
                let units = element
                    .prefix
                    .iter()
                    .flat_map(|prefix| prefix.code_units().chain(colon.clone()))
                    .chain(element.local_name.code_units());
                (wanted.code_units().eq(units), length)
            }
            Matcher::NamespaceAndLocalName {
                namespace,
                local_name,
            } => {
                let mut cost = 0;
                if let Some(local_name) = local_name {
                    if element.local_name.len() != local_name.len() {
                        return (false, 0);
                    }
                    cost = local_name.len();
                    if element.local_name != *local_name {
                        return (false, cost);
                    }
                }
                let matched = match namespace {
                    None => true,
                    Some(wanted) => {
                        let own = element
                            .namespace
                            .and_then(|namespace| self.namespace_url(namespace));
                        match (own, wanted) {
                            (None, None) => true,
                            (Some(own), Some(wanted)) => {
                                cost = cost.saturating_add(wanted.len());
                                *wanted == own
                            }
                            _ => false,
                        }
                    }
                };
                (matched, cost)
            }
            Matcher::ClassNames { classes, quirks } => {
                let Some(class) = element.attribute("class") else {
                    return (false, 0);
                };
                // Jedes Wort des Attributs einmal nachschlagen: Die Arbeit
                // wächst mit seiner Länge, nicht mit dem Produkt aus
                // gesuchten und vorhandenen Klassen.
                let mut found = BTreeSet::new();
                for_each_token(class, |token| {
                    let token = if *quirks {
                        token.to_ascii_lowercase()
                    } else {
                        token
                    };
                    if classes.contains(&token) {
                        found.insert(token);
                    }
                });
                (found.len() == classes.len(), class.len())
            }
            Matcher::Html {
                local_names,
                attribute,
            } => {
                let matched = element.namespace == Some(Namespace::Html)
                    && local_names
                        .iter()
                        .any(|local_name| element.local_name == **local_name)
                    && attribute.is_none_or(|name| element.attribute(name).is_some());
                (
                    matched,
                    element.attributes.len().saturating_mul(UNITS_PER_ATTRIBUTE),
                )
            }
            Matcher::Name(name) => {
                if element.namespace != Some(Namespace::Html) {
                    return (false, 0);
                }
                let scanned = element.attributes.len().saturating_mul(UNITS_PER_ATTRIBUTE);
                match element.attribute("name") {
                    Some(value) if value.len() == name.len() => {
                        (value == name, scanned.saturating_add(name.len()))
                    }
                    _ => (false, scanned),
                }
            }
            Matcher::WindowNamed(name) => {
                let mut cost = element.attributes.len().saturating_mul(UNITS_PER_ATTRIBUTE);
                let mut equal = |value: Option<&DomString>| match value {
                    Some(value) if value.len() == name.len() => {
                        cost = cost.saturating_add(name.len());
                        value == name
                    }
                    _ => false,
                };
                let matched = equal(element.attribute("id"))
                    || (element.namespace == Some(Namespace::Html)
                        && WINDOW_NAMED_ELEMENTS
                            .iter()
                            .any(|local_name| element.local_name == **local_name)
                        && equal(element.attribute("name")));
                (matched, cost)
            }
        }
    }

    /// Die Namen der benannten Objekte eines Fensters, das `document` zeigt,
    /// soweit sie Elemente sind (HTML §7.2.2.3, *supported property
    /// names*): je Element in Baumreihenfolge die ID und, für `embed`,
    /// `form`, `img` und `object` im HTML-Namensraum, ein nicht leeres
    /// Attribut `name`, jeder Name einmal. Meldet die Arbeit wie
    /// [`Document::filter_elements`].
    pub fn window_names(
        &self,
        document: NodeId,
        work: &mut dyn FnMut(usize) -> bool,
    ) -> Option<Vec<DomString>> {
        let mut tally = Tally::new(work);
        let mut seen: BTreeSet<&DomString> = BTreeSet::new();
        let mut names = Vec::new();
        let mut current = self.first_child(document);
        while let Some(node) = current {
            tally.visit()?;
            if let Some(element) = self.element(node) {
                tally.add(
                    element.attributes.len().saturating_mul(UNITS_PER_ATTRIBUTE) / UNITS_PER_NODE,
                )?;
                let named = element.namespace == Some(Namespace::Html)
                    && WINDOW_NAMED_ELEMENTS
                        .iter()
                        .any(|local_name| element.local_name == **local_name);
                let name = element
                    .attribute("name")
                    .filter(|name| named && !name.is_empty());
                for name in [self.element_id(node), name].into_iter().flatten() {
                    if seen.insert(name) {
                        tally.add(name.len() / UNITS_PER_NODE)?;
                        names.push(name.clone());
                    }
                }
            }
            current = self.following(node, document);
        }
        tally.flush()?;
        Some(names)
    }

    /// Die Elemente der Sammlung unter `root` in Baumreihenfolge, ohne
    /// `root` selbst. Meldet die besuchten Knoten an `work` wie die
    /// Zählungen; sagt es nein, ist das Ergebnis `None`.
    pub fn filter_elements(
        &self,
        root: NodeId,
        filter: &ElementFilter,
        work: &mut dyn FnMut(usize) -> bool,
    ) -> Option<Vec<NodeId>> {
        let mut tally = Tally::new(work);
        if let Some(found) = self.filter_form_elements(root, filter, &mut tally)? {
            tally.flush()?;
            return Some(found);
        }
        let matcher = self.matcher(root, filter);
        let mut found = Vec::new();
        if *filter == ElementFilter::Children {
            for child in self.children(root) {
                tally.visit()?;
                if self.matches(child, &matcher).0 {
                    found.push(child);
                }
            }
        } else if !matches!(matcher, Matcher::None) {
            let mut current = self.first_child(root);
            while let Some(node) = current {
                tally.visit()?;
                let (matched, units) = self.matches(node, &matcher);
                // Lange Namen und Attribute kosten nach ihrer Länge.
                tally.add(units / UNITS_PER_NODE)?;
                if matched {
                    found.push(node);
                }
                current = self.following(node, root);
            }
        }
        tally.flush()?;
        Some(found)
    }

    /// Die benannten Elemente einer `HTMLCollection` (DOM §4.2.10.2): ihre
    /// unterstützten Namen in Reihenfolge, je Element die ID und, im
    /// HTML-Namensraum, ein nicht leeres Attribut `name`, jeder Name einmal
    /// mit dem ersten Element, das ihn trägt. So findet `namedItem(key)`
    /// das erste Element mit der ID `key` oder dem Namen `key`.
    pub fn named_items(&self, elements: &[NodeId]) -> Vec<(DomString, NodeId)> {
        let mut seen: BTreeSet<&DomString> = BTreeSet::new();
        let mut items = Vec::new();
        for &element in elements {
            let names = [self.element_id(element), self.html_name_attribute(element)];
            for name in names.into_iter().flatten() {
                if seen.insert(name) {
                    items.push((name.clone(), element));
                }
            }
        }
        items
    }

    /// Das Attribut `name` eines HTML-Elements, wenn es nicht leer ist.
    fn html_name_attribute(&self, node: NodeId) -> Option<&DomString> {
        let element = self.element(node)?;
        if element.namespace != Some(Namespace::Html) {
            return None;
        }
        element.attribute("name").filter(|name| !name.is_empty())
    }
}

/// Ein Argument von `append`, `before` und den übrigen Methoden aus
/// `ParentNode` und `ChildNode` (DOM §4.2.6 und §4.2.8): ein Knoten oder
/// Text für einen neuen Textknoten.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NodeOrText {
    Node(NodeId),
    Text(DomString),
}

impl Document {
    // ParentNode, NonElementParentNode und ChildNode

    /// `getElementById(id)` (DOM §4.2.4): das erste Element unter `root`
    /// in Baumreihenfolge mit der ID `id`, ohne `root`; nie für die leere
    /// ID. Meldet die Arbeit wie [`Document::filter_elements`].
    pub fn element_by_id(
        &self,
        root: NodeId,
        id: &DomString,
        work: &mut dyn FnMut(usize) -> bool,
    ) -> Option<Option<NodeId>> {
        let mut tally = Tally::new(work);
        let mut found = None;
        if !id.is_empty() {
            let mut current = self.first_child(root);
            while let Some(node) = current {
                tally.visit()?;
                if let Some(own) = self.element_id(node)
                    && own.len() == id.len()
                {
                    tally.add(id.len() / UNITS_PER_NODE)?;
                    if own == id {
                        found = Some(node);
                        break;
                    }
                }
                current = self.following(node, root);
            }
        }
        tally.flush()?;
        Some(found)
    }

    /// *convert nodes into a node* (DOM §4.2.6) im Dokument von `context`:
    /// Texte werden Textknoten; ein einzelner Knoten bleibt, mehrere kommen
    /// in ein neues Fragment. Ein Knoten, der nicht in ein Fragment darf,
    /// ergibt `HierarchyRequestError`.
    pub fn convert_nodes_into_node(
        &mut self,
        context: NodeId,
        nodes: Vec<NodeOrText>,
    ) -> Result<NodeId, DomError> {
        let document = self.document_of(context);
        let mut converted = Vec::with_capacity(nodes.len());
        for item in nodes {
            converted.push(match item {
                NodeOrText::Node(node) => node,
                NodeOrText::Text(text) => {
                    self.in_document(document, |store| store.create_text(text))
                }
            });
        }
        if let [node] = converted[..] {
            return Ok(node);
        }
        let fragment = self.in_document(document, Document::create_fragment);
        for node in converted {
            self.pre_insert(node, fragment, None)?;
        }
        Ok(fragment)
    }

    /// `prepend(nodes)` an `parent`.
    pub fn prepend_nodes(
        &mut self,
        parent: NodeId,
        nodes: Vec<NodeOrText>,
    ) -> Result<(), DomError> {
        let node = self.convert_nodes_into_node(parent, nodes)?;
        let first = self.first_child(parent);
        self.pre_insert(node, parent, first).map(drop)
    }

    /// `append(nodes)` an `parent`.
    pub fn append_nodes(&mut self, parent: NodeId, nodes: Vec<NodeOrText>) -> Result<(), DomError> {
        let node = self.convert_nodes_into_node(parent, nodes)?;
        self.pre_insert(node, parent, None).map(drop)
    }

    /// `replaceChildren(nodes)` an `parent`: erst prüfen, dann alle Kinder
    /// ersetzen.
    pub fn replace_children(
        &mut self,
        parent: NodeId,
        nodes: Vec<NodeOrText>,
    ) -> Result<(), DomError> {
        let node = self.convert_nodes_into_node(parent, nodes)?;
        self.ensure_pre_insert_validity(node, parent, None)?;
        self.replace_all_unchecked(Some(node), parent);
        Ok(())
    }

    /// Der erste Geschwisterknoten in Richtung `step`, der nicht unter den
    /// Knoten aus `nodes` ist (*viable previous sibling* und *viable next
    /// sibling*). Er überspringt höchstens so viele, wie es Argumente gibt.
    fn viable_sibling(
        &self,
        start: Option<NodeId>,
        nodes: &[NodeOrText],
        step: fn(&Document, NodeId) -> Option<NodeId>,
    ) -> Option<NodeId> {
        let excluded: BTreeSet<NodeId> = nodes
            .iter()
            .filter_map(|item| match item {
                NodeOrText::Node(node) => Some(*node),
                NodeOrText::Text(_) => None,
            })
            .collect();
        let mut current = start;
        while let Some(sibling) = current
            && excluded.contains(&sibling)
        {
            current = step(self, sibling);
        }
        current
    }

    /// `before(nodes)` an `child`; ohne Elternknoten geschieht nichts.
    pub fn before_nodes(&mut self, child: NodeId, nodes: Vec<NodeOrText>) -> Result<(), DomError> {
        let Some(parent) = self.parent(child) else {
            return Ok(());
        };
        let start = self.previous_sibling(child);
        let viable = self.viable_sibling(start, &nodes, Document::previous_sibling);
        let node = self.convert_nodes_into_node(child, nodes)?;
        let reference = match viable {
            Some(sibling) => self.next_sibling(sibling),
            None => self.first_child(parent),
        };
        self.pre_insert(node, parent, reference).map(drop)
    }

    /// `after(nodes)` an `child`.
    pub fn after_nodes(&mut self, child: NodeId, nodes: Vec<NodeOrText>) -> Result<(), DomError> {
        let Some(parent) = self.parent(child) else {
            return Ok(());
        };
        let start = self.next_sibling(child);
        let viable = self.viable_sibling(start, &nodes, Document::next_sibling);
        let node = self.convert_nodes_into_node(child, nodes)?;
        self.pre_insert(node, parent, viable).map(drop)
    }

    /// `replaceWith(nodes)` an `child`: Steht `child` nach dem Umwandeln
    /// noch in seinem Elternknoten, ersetzt der neue Knoten ihn, sonst
    /// kommt er dorthin, wo `child` stand.
    pub fn replace_with_nodes(
        &mut self,
        child: NodeId,
        nodes: Vec<NodeOrText>,
    ) -> Result<(), DomError> {
        let Some(parent) = self.parent(child) else {
            return Ok(());
        };
        let start = self.next_sibling(child);
        let viable = self.viable_sibling(start, &nodes, Document::next_sibling);
        let node = self.convert_nodes_into_node(child, nodes)?;
        if self.parent(child) == Some(parent) {
            self.replace_child(child, node, parent).map(drop)
        } else {
            self.pre_insert(node, parent, viable).map(drop)
        }
    }
}

/// Wofür [`validate_and_extract`] einen Namen prüft.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameContext {
    Element,
    Attribute,
}

/// Was *validate and extract* ergibt: Namensraum (nie leer), Präfix und
/// lokaler Name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtractedName {
    pub namespace: Option<DomString>,
    pub prefix: Option<DomString>,
    pub local_name: DomString,
}

/// Ob `unit` ASCII-Leerraum ist (Infra).
fn is_ascii_whitespace_unit(unit: u16) -> bool {
    matches!(unit, 0x09 | 0x0A | 0x0C | 0x0D | 0x20)
}

/// *valid namespace prefix* (DOM §1.6): nicht leer, ohne ASCII-Leerraum,
/// U+0000, „/“ und „>“.
pub fn is_valid_namespace_prefix(name: &[u16]) -> bool {
    !name.is_empty()
        && !name
            .iter()
            .any(|&unit| is_ascii_whitespace_unit(unit) || matches!(unit, 0x00 | 0x2F | 0x3E))
}

/// *valid attribute local name* (DOM §1.6): nicht leer, ohne
/// ASCII-Leerraum, U+0000, „/“, „=“ und „>“.
pub fn is_valid_attribute_local_name(name: &[u16]) -> bool {
    !name.is_empty()
        && !name.iter().any(|&unit| {
            is_ascii_whitespace_unit(unit) || matches!(unit, 0x00 | 0x2F | 0x3D | 0x3E)
        })
}

/// *validate and extract* (DOM §1.6): teilt `qualified_name` am ersten
/// „:“ in Präfix und lokalen Namen, prüft beide für `context` und dann, ob
/// Präfix und Namensraum zusammenpassen. Ein leerer Namensraum ist keiner.
pub fn validate_and_extract(
    namespace: Option<&DomString>,
    qualified_name: &DomString,
    context: NameContext,
) -> Result<ExtractedName, DomError> {
    let namespace = namespace.filter(|namespace| !namespace.is_empty()).cloned();
    let units: Vec<u16> = qualified_name.code_units().collect();
    let (prefix, local_name) = match units.iter().position(|&unit| unit == 0x3A) {
        Some(colon) => {
            let (prefix, rest) = units.split_at(colon);
            if !is_valid_namespace_prefix(prefix) {
                return Err(DomError::InvalidCharacter);
            }
            (Some(prefix), rest.get(1..).unwrap_or_default())
        }
        None => (None, &units[..]),
    };
    let valid = match context {
        NameContext::Attribute => is_valid_attribute_local_name(local_name),
        NameContext::Element => is_valid_element_local_name(local_name),
    };
    if !valid {
        return Err(DomError::InvalidCharacter);
    }
    let is = |name: Option<&[u16]>, text: &str| {
        name.is_some_and(|name| name.iter().copied().eq(text.encode_utf16()))
    };
    let in_namespace = |known: Namespace| {
        namespace
            .as_ref()
            .is_some_and(|namespace| Some(namespace) == known.url().map(DomString::from).as_ref())
    };
    if prefix.is_some() && namespace.is_none() {
        return Err(DomError::Namespace);
    }
    if is(prefix, "xml") && !in_namespace(Namespace::Xml) {
        return Err(DomError::Namespace);
    }
    let xmlns = is(Some(&units), "xmlns") || is(prefix, "xmlns");
    if xmlns != in_namespace(Namespace::Xmlns) {
        return Err(DomError::Namespace);
    }
    Ok(ExtractedName {
        namespace,
        prefix: prefix.map(DomString::from_code_units),
        local_name: DomString::from_code_units(local_name),
    })
}

/// Wie viele Codeeinheiten ein Vergleich so viel kostet wie ein besuchter
/// Knoten, wie bei den Sammlungen.
const COMPARED_UNITS_PER_NODE: usize = 16;

/// Ein Teil von `units` ab `offset`, höchstens `count` lang; *substring
/// data* nach der Prüfung.
fn substring(units: &[u16], offset: usize, count: usize) -> &[u16] {
    let rest = units.get(offset..).unwrap_or_default();
    rest.get(..count).unwrap_or(rest)
}

impl Document {
    // Daten und Texte

    /// *substring data* (DOM §4.10): höchstens `count` Codeeinheiten ab
    /// `offset`; `IndexSizeError` hinter dem Ende. `None`, wenn der Knoten
    /// keine Daten hat.
    pub fn substring_data(
        &self,
        node: NodeId,
        offset: usize,
        count: usize,
    ) -> Option<Result<DomString, DomError>> {
        let data = self.data(node)?;
        if offset > data.len() {
            return Some(Err(DomError::IndexSize));
        }
        let units: Vec<u16> = data.code_units().collect();
        Some(Ok(DomString::from_code_units(substring(
            &units, offset, count,
        ))))
    }

    /// *replace data* (DOM §4.10): ersetzt höchstens `count` Codeeinheiten
    /// ab `offset` durch `data`; `IndexSizeError` hinter dem Ende. Gibt die
    /// neue Länge zurück. Live Ranges, Mutation Records und die Attribute
    /// einer Verarbeitungsanweisung gibt es noch nicht.
    pub fn replace_data(
        &mut self,
        node: NodeId,
        offset: usize,
        count: usize,
        data: &DomString,
    ) -> Result<usize, DomError> {
        let Some(old) = self.data(node) else {
            return Ok(0);
        };
        let length = old.len();
        if offset > length {
            return Err(DomError::IndexSize);
        }
        let count = count.min(length.saturating_sub(offset));
        let old: Vec<u16> = old.code_units().collect();
        let mut units = Vec::with_capacity(length.saturating_sub(count).saturating_add(data.len()));
        units.extend_from_slice(old.get(..offset).unwrap_or_default());
        units.extend(data.code_units());
        units.extend_from_slice(old.get(offset.saturating_add(count)..).unwrap_or_default());
        let length = units.len();
        self.set_data(node, DomString::from_code_units(&units));
        Ok(length)
    }

    /// *split a Text node* (DOM §4.11): Die Daten ab `offset` kommen in
    /// einen neuen Textknoten, der gleich hinter `node` steht, wenn es
    /// einen Elternknoten gibt. `None` für Knoten, die kein `Text` sind.
    pub fn split_text(&mut self, node: NodeId, offset: usize) -> Option<Result<NodeId, DomError>> {
        if !self.kind(node).is_some_and(is_text) {
            return None;
        }
        let length = self.data(node)?.len();
        if offset > length {
            return Some(Err(DomError::IndexSize));
        }
        let count = length.saturating_sub(offset);
        let new_data = match self.substring_data(node, offset, count)? {
            Ok(data) => data,
            Err(error) => return Some(Err(error)),
        };
        let new_node = self.in_document(node, |store| store.create_text(new_data));
        if let Some(parent) = self.parent(node) {
            let next = self.next_sibling(node);
            self.insert(new_node, parent, next);
        }
        if let Err(error) = self.replace_data(node, offset, count, &DomString::default()) {
            return Some(Err(error));
        }
        Some(Ok(new_node))
    }

    /// `wholeText` (DOM §4.11): die Daten der *contiguous Text nodes* von
    /// `node` in Baumreihenfolge. Meldet die besuchten Knoten an `work`.
    pub fn whole_text(
        &self,
        node: NodeId,
        work: &mut dyn FnMut(usize) -> bool,
    ) -> Option<DomString> {
        let mut tally = Tally::new(work);
        let is_text_node = |node: NodeId| self.kind(node).is_some_and(is_text);
        let mut first = node;
        while let Some(previous) = self
            .previous_sibling(first)
            .filter(|&node| is_text_node(node))
        {
            tally.visit()?;
            first = previous;
        }
        let mut units = Vec::new();
        let mut current = Some(first);
        while let Some(text) = current.filter(|&node| is_text_node(node)) {
            tally.visit()?;
            let data = self.data(text)?;
            tally.add(data.len() / COMPARED_UNITS_PER_NODE)?;
            units.extend(data.code_units());
            current = self.next_sibling(text);
        }
        tally.flush()?;
        Some(DomString::from_code_units(&units))
    }

    /// `normalize()` (DOM §4.4): Leere `Text`-Knoten unter `node` gehen,
    /// direkt aufeinanderfolgende werden einer. CDATA-Abschnitte bleiben,
    /// wie sie sind. Gibt zurück, um wie viele Codeeinheiten die Daten
    /// verbliebener Knoten gewachsen sind; die Arbeit ist so groß wie der
    /// Teilbaum mit seinen Daten.
    pub fn normalize(&mut self, node: NodeId) -> usize {
        let exclusive =
            |document: &Document, node: NodeId| document.kind(node) == Some(NodeKind::Text);
        let mut grown = 0usize;
        let mut current = self.first_child(node);
        while let Some(text) = current {
            if !exclusive(self, text) {
                current = self.following(text, node);
                continue;
            }
            let length = self.data(text).map_or(0, DomString::len);
            if length == 0 {
                current = self.following(text, node);
                self.remove(text);
                continue;
            }
            let mut merged = Vec::new();
            let mut next = self.next_sibling(text);
            while let Some(sibling) = next.filter(|&sibling| exclusive(self, sibling)) {
                merged.push(sibling);
                next = self.next_sibling(sibling);
            }
            if !merged.is_empty() {
                let mut units: Vec<u16> = Vec::new();
                for &sibling in &merged {
                    if let Some(data) = self.data(sibling) {
                        units.extend(data.code_units());
                    }
                }
                grown = grown.saturating_add(units.len());
                let data = DomString::from_code_units(&units);
                // Die Stelle ist das Ende, also gibt es keinen Fehler.
                let _ = self.replace_data(text, length, 0, &data);
                for sibling in merged {
                    self.remove(sibling);
                }
            }
            current = self.following(text, node);
        }
        grown
    }

    // Vergleiche

    /// Ob zwei Knoten ohne ihre Kinder gleich sind (*equals*, DOM §4.4,
    /// die ersten drei Bedingungen), und was der Vergleich an Arbeit
    /// gekostet hat, in Codeeinheiten.
    fn shallow_equals(&self, a: NodeId, b: NodeId) -> (bool, usize) {
        let (Some(first), Some(second)) = (self.payload(a), self.payload(b)) else {
            return (false, 0);
        };
        let same = |x: &DomString, y: &DomString| x == y;
        match (first, second) {
            (Payload::Doctype(x), Payload::Doctype(y)) => (
                same(&x.name, &y.name)
                    && same(&x.public_id, &y.public_id)
                    && same(&x.system_id, &y.system_id),
                x.name
                    .len()
                    .saturating_add(x.public_id.len())
                    .saturating_add(x.system_id.len()),
            ),
            (Payload::Element(x), Payload::Element(y)) => {
                if x.namespace != y.namespace
                    || x.prefix != y.prefix
                    || x.local_name != y.local_name
                    || x.attributes.len() != y.attributes.len()
                {
                    return (false, x.local_name.len());
                }
                // Die Attribute des zweiten nach Namensraum und Namen, damit
                // der Vergleich nicht mit dem Quadrat ihrer Zahl wächst.
                let others: std::collections::BTreeMap<
                    (Option<Namespace>, &DomString),
                    &DomString,
                > = y
                    .attributes
                    .iter()
                    .map(|attribute| {
                        (
                            (attribute.namespace, &attribute.local_name),
                            &attribute.value,
                        )
                    })
                    .collect();
                let mut units = x.local_name.len();
                let equal = x.attributes.iter().all(|attribute| {
                    units = units
                        .saturating_add(attribute.local_name.len())
                        .saturating_add(attribute.value.len());
                    others.get(&(attribute.namespace, &attribute.local_name))
                        == Some(&&attribute.value)
                });
                (equal, units)
            }
            (
                Payload::ProcessingInstruction { target, data },
                Payload::ProcessingInstruction {
                    target: other_target,
                    data: other_data,
                },
            ) => (
                same(target, other_target) && same(data, other_data),
                target.len().saturating_add(data.len()),
            ),
            (Payload::Text(x), Payload::Text(y))
            | (Payload::CdataSection(x), Payload::CdataSection(y))
            | (Payload::Comment(x), Payload::Comment(y)) => (same(x, y), x.len()),
            (Payload::Attr(x), Payload::Attr(y)) => {
                let (Some(x_value), Some(y_value)) = (self.attr_value(a), self.attr_value(b))
                else {
                    return (false, 0);
                };
                let units = x.local_name.len().saturating_add(x_value.len());
                let equal = x.namespace == y.namespace
                    && same(&x.local_name, &y.local_name)
                    && same(x_value, y_value);
                (equal, units)
            }
            (Payload::Document(_), Payload::Document(_))
            | (Payload::Fragment { .. }, Payload::Fragment { .. }) => (true, 0),
            _ => (false, 0),
        }
    }

    /// *equals* (DOM §4.4): ob die Bäume unter `a` und `b` gleich sind.
    /// Beide werden gleichzeitig in Baumreihenfolge durchlaufen; mit
    /// gleicher Zahl von Kindern an jeder Stelle haben sie dann dieselbe
    /// Form. Meldet die Arbeit an `work`.
    pub fn is_equal_node(
        &self,
        a: NodeId,
        b: NodeId,
        work: &mut dyn FnMut(usize) -> bool,
    ) -> Option<bool> {
        let mut tally = Tally::new(work);
        let mut pair = Some((a, b));
        while let Some((x, y)) = pair {
            tally.visit()?;
            let (equal, units) = self.shallow_equals(x, y);
            tally.add(units / COMPARED_UNITS_PER_NODE)?;
            if !equal {
                tally.flush()?;
                return Some(false);
            }
            let mut first = self.children(x);
            let mut second = self.children(y);
            loop {
                tally.visit()?;
                match (first.next(), second.next()) {
                    (Some(_), Some(_)) => {}
                    (None, None) => break,
                    _ => {
                        tally.flush()?;
                        return Some(false);
                    }
                }
            }
            pair = match (self.following(x, a), self.following(y, b)) {
                (Some(x), Some(y)) => Some((x, y)),
                _ => None,
            };
        }
        tally.flush()?;
        Some(true)
    }

    /// `compareDocumentPosition(other)` (DOM §4.4) an `node`. Ein Attr
    /// steht für sein Element, kommt aber nach ihm; zwei Attr desselben
    /// Elements stehen in der Reihenfolge seiner Liste. In verschiedenen
    /// Bäumen, auch für einen Attr ohne Element, entscheidet die Nummer der
    /// Knoten, wer vorn steht; das bleibt sich gleich. Meldet die
    /// Vorfahren, die Attribute und die verglichenen Geschwister an `work`.
    pub fn compare_document_position(
        &self,
        node: NodeId,
        other: NodeId,
        work: &mut dyn FnMut(usize) -> bool,
    ) -> Option<u16> {
        const DISCONNECTED: u16 = 0x01;
        const PRECEDING: u16 = 0x02;
        const FOLLOWING: u16 = 0x04;
        const CONTAINS: u16 = 0x08;
        const CONTAINED_BY: u16 = 0x10;
        const IMPLEMENTATION_SPECIFIC: u16 = 0x20;
        if node == other {
            return Some(0);
        }
        let mut tally = Tally::new(work);
        let disconnected = || {
            let order = if other.index < node.index {
                PRECEDING
            } else {
                FOLLOWING
            };
            DISCONNECTED | IMPLEMENTATION_SPECIFIC | order
        };
        // Schritte 4 und 5: Ein Attr steht für sein Element.
        let attr1 = self.attr(other);
        let attr2 = self.attr(node);
        let node1 = match attr1 {
            Some(attr) => attr.element,
            None => Some(other),
        };
        let node2 = match attr2 {
            Some(attr) => attr.element,
            None => Some(node),
        };
        let (Some(node1), Some(node2)) = (node1, node2) else {
            tally.flush()?;
            return Some(disconnected());
        };
        if node1 == node2 {
            match (attr1, attr2) {
                (Some(first), Some(second)) => {
                    for attribute in self.attributes(node1) {
                        tally.visit()?;
                        let is = |attr: &crate::Attr| {
                            attribute.namespace == attr.namespace
                                && attribute.local_name == attr.local_name
                        };
                        if is(first) {
                            tally.flush()?;
                            return Some(IMPLEMENTATION_SPECIFIC | PRECEDING);
                        }
                        if is(second) {
                            tally.flush()?;
                            return Some(IMPLEMENTATION_SPECIFIC | FOLLOWING);
                        }
                    }
                    tally.flush()?;
                    return Some(disconnected());
                }
                (None, Some(_)) => return Some(CONTAINS | PRECEDING),
                (Some(_), None) => return Some(CONTAINED_BY | FOLLOWING),
                (None, None) => return Some(0),
            }
        }
        let (other, node) = (node1, node2);
        // Die Vorfahren beider, von der Wurzel an.
        let mut chains = [Vec::new(), Vec::new()];
        for (chain, start) in chains.iter_mut().zip([other, node]) {
            let mut current = Some(start);
            while let Some(ancestor) = current {
                tally.visit()?;
                chain.push(ancestor);
                current = self.parent(ancestor);
            }
            chain.reverse();
        }
        let [other_chain, node_chain] = chains;
        if other_chain.first() != node_chain.first() {
            tally.flush()?;
            return Some(disconnected());
        }
        // Die Länge des gemeinsamen Anfangs.
        let common = other_chain
            .iter()
            .zip(&node_chain)
            .take_while(|(x, y)| x == y)
            .count();
        // Ein Attr am Vorfahren enthält nichts, er steht nur davor
        // (Schritte 7 und 8).
        if common == other_chain.len() {
            tally.flush()?;
            return Some(if attr1.is_none() {
                CONTAINS | PRECEDING
            } else {
                PRECEDING
            });
        }
        if common == node_chain.len() {
            tally.flush()?;
            return Some(if attr2.is_none() {
                CONTAINED_BY | FOLLOWING
            } else {
                FOLLOWING
            });
        }
        // Die Kinder des letzten gemeinsamen Vorfahren, unter denen die
        // beiden stehen: Steht das von `other` vorn, geht `other` voraus.
        let (Some(&from), Some(&to)) = (other_chain.get(common), node_chain.get(common)) else {
            return None;
        };
        let mut current = self.next_sibling(from);
        while let Some(sibling) = current {
            tally.visit()?;
            if sibling == to {
                tally.flush()?;
                return Some(PRECEDING);
            }
            current = self.next_sibling(sibling);
        }
        tally.flush()?;
        Some(FOLLOWING)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Attribute, Doctype};

    fn element(document: &mut Document, name: &str) -> NodeId {
        document.create_element(Some(Namespace::Html), DomString::from(name), Vec::new())
    }

    fn units(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    #[test]
    fn element_names() {
        for name in [
            "a",
            "div",
            "a-b",
            "A:B",
            "x\u{0}",
            "_x",
            ":x",
            "\u{e9}t\u{e9}",
            "a\u{3000}",
        ] {
            let valid = !name.contains('\u{0}');
            assert_eq!(is_valid_element_local_name(&units(name)), valid, "{name:?}");
        }
        for name in ["", "a b", "a/b", "a>", "1a", "-a", "_ x", "_<", "\u{7f}a"] {
            assert!(!is_valid_element_local_name(&units(name)), "{name:?}");
        }
        // Ein einzelnes Surrogat zählt als Codepunkt ab U+0080.
        assert!(is_valid_element_local_name(&[0xD800]));
        assert!(is_valid_element_local_name(&[0x5F, 0xDC00]));
    }

    #[test]
    fn text_content() {
        let mut document = Document::new();
        let root = document.root();
        let div = element(&mut document, "div");
        let span = element(&mut document, "span");
        let one = document.create_text(DomString::from("eins "));
        let two = document.create_text(DomString::from("zwei"));
        let comment = document.create_comment(DomString::from("nicht"));
        document.append(root, div).expect("einfügbar");
        document.append(div, one).expect("einfügbar");
        document.append(div, comment).expect("einfügbar");
        document.append(div, span).expect("einfügbar");
        document.append(span, two).expect("einfügbar");
        assert_eq!(
            document.text_content(div),
            Some(DomString::from("eins zwei"))
        );
        assert_eq!(document.child_text_content(div), DomString::from("eins "));
        assert_eq!(
            document.text_content(comment),
            Some(DomString::from("nicht"))
        );
        assert_eq!(document.text_content(root), None);
        document.set_text_content(div, DomString::from("neu"));
        assert_eq!(document.children(div).count(), 1);
        assert_eq!(document.parent(span), None);
        assert_eq!(document.text_content(div), Some(DomString::from("neu")));
        document.set_text_content(div, DomString::default());
        assert_eq!(document.first_child(div), None);
        document.take_changes();
        document.set_text_content(comment, DomString::from("a"));
        document.set_text_content(comment, DomString::from("b"));
        assert_eq!(document.take_changes(), [Change::Data(comment)]);
        assert_eq!(document.data(comment), Some(&DomString::from("b")));
        // Das Dokument und ein Doctype haben keinen Textinhalt.
        let doctype = document.create_doctype(Doctype {
            name: DomString::from("html"),
            public_id: DomString::default(),
            system_id: DomString::default(),
        });
        document.set_text_content(doctype, DomString::from("x"));
        assert_eq!(document.text_content(doctype), None);
    }

    #[test]
    fn head_body_and_title() {
        let mut document = Document::new();
        let root = document.root();
        assert_eq!(document.title(document.root()), DomString::default());
        let html = element(&mut document, "html");
        let head = element(&mut document, "head");
        let title = element(&mut document, "title");
        let frameset = element(&mut document, "frameset");
        let body = element(&mut document, "body");
        let text = document.create_text(DomString::from("  ein \n  Titel "));
        document.append(root, html).expect("einfügbar");
        document.append(html, head).expect("einfügbar");
        document.append(head, title).expect("einfügbar");
        document.append(title, text).expect("einfügbar");
        document.append(html, frameset).expect("einfügbar");
        document.append(html, body).expect("einfügbar");
        assert_eq!(document.document_element(document.root()), Some(html));
        assert_eq!(document.head(document.root()), Some(head));
        assert_eq!(document.body(document.root()), Some(frameset));
        assert_eq!(
            document.title(document.root()),
            DomString::from("ein Titel")
        );
        // Ein `title` außerhalb von `head` zählt auch.
        document.remove(title);
        document.append(body, title).expect("einfügbar");
        assert_eq!(
            document.title(document.root()),
            DomString::from("ein Titel")
        );
        // Ein `html` aus einem anderen Namensraum ist nicht *the html
        // element*.
        let mut other = Document::new();
        let other_root = other.root();
        let svg = other.create_element(Some(Namespace::Svg), DomString::from("svg"), Vec::new());
        let svg_title =
            other.create_element(Some(Namespace::Svg), DomString::from("title"), Vec::new());
        let words = other.create_text(DomString::from(" Grafik "));
        other.append(other_root, svg).expect("einfügbar");
        other.append(svg, svg_title).expect("einfügbar");
        other.append(svg_title, words).expect("einfügbar");
        assert_eq!(other.html_element(other.root()), None);
        assert_eq!(other.body(other.root()), None);
        assert_eq!(other.title(other.root()), DomString::from("Grafik"));
    }

    #[test]
    fn measurements_count_in_batches() {
        let mut document = Document::new();
        let root = document.root();
        let html = element(&mut document, "html");
        let select = element(&mut document, "select");
        let option = element(&mut document, "option");
        let template = element(&mut document, "template");
        let text = document.create_text(DomString::from("abc"));
        document.append(root, html).expect("einfügbar");
        document.append(html, select).expect("einfügbar");
        document.append(select, option).expect("einfügbar");
        document.append(html, template).expect("einfügbar");
        let contents = document.template_contents(template).expect("Inhalt");
        document.append(contents, text).expect("einfügbar");
        let mut reported = Vec::new();
        let mut work = |nodes: usize| {
            reported.push(nodes);
            true
        };
        let size = document.measure_tree(root, &mut work).expect("gezählt");
        // Dokument, html, select, option, template und im Inhalt Fragment
        // und Text.
        assert_eq!(size.nodes, 7);
        assert_eq!(size.options, 1);
        // Die Namen der Elemente und der Text.
        assert_eq!(size.units, 4 + 6 + 6 + 8 + 3);
        // Text, Fragment, template, html und Dokument.
        assert_eq!(document.measure_ancestors(text, &mut work), Some(5));
        assert_eq!(document.measure_children(html, &mut work), Some(2));
        assert_eq!(reported, [7, 5, 2]);
        // Wer nein sagt, beendet die Zählung.
        let mut refuse = |_: usize| false;
        assert_eq!(document.measure_tree(root, &mut refuse), None);
        let mut deep = document.root();
        for _ in 0..BATCH * 3 {
            let child = element(&mut document, "div");
            document.append(deep, child).expect("einfügbar");
            deep = child;
        }
        let mut batches = Vec::new();
        let mut record = |nodes: usize| {
            batches.push(nodes);
            batches.len() < 2
        };
        assert_eq!(document.measure_ancestors(deep, &mut record), None);
        assert_eq!(batches, [BATCH, BATCH]);
        // Was seit einem Zeitpunkt neu ist, auch als Kopie.
        let since = document.len();
        assert_eq!(document.measure_created(since), TreeSize::default());
        document.clone_node(select, true).expect("Kopie");
        let size = document.measure_created(since);
        assert_eq!((size.nodes, size.options, size.units), (2, 1, 6 + 6));
        assert_eq!(
            document.measure_created(document.len() + 5),
            TreeSize::default()
        );
    }

    #[test]
    fn title_can_be_set() {
        let mut document = Document::new();
        let root = document.root();
        // Ohne Dokumentelement geschieht nichts.
        document.set_title(document.root(), DomString::from("leer"));
        assert_eq!(document.len(), 1);
        let html = element(&mut document, "html");
        document.append(root, html).expect("einfügbar");
        // Ohne `title` und ohne `head` auch nicht.
        document.set_title(document.root(), DomString::from("leer"));
        assert_eq!(document.title(document.root()), DomString::default());
        let head = element(&mut document, "head");
        document.append(html, head).expect("einfügbar");
        document.set_title(document.root(), DomString::from(" neu "));
        let title = document.first_child(head).expect("neues title");
        assert!(document.element(title).is_some_and(|e| e.is_html("title")));
        assert_eq!(document.title(document.root()), DomString::from("neu"));
        // Ein vorhandenes `title` behält seinen Platz und bekommt nur einen
        // Textknoten.
        document.set_title(document.root(), DomString::from("zwei"));
        assert_eq!(document.first_child(head), Some(title));
        assert_eq!(document.child_text_content(title), DomString::from("zwei"));
        document.set_title(document.root(), DomString::default());
        assert_eq!(document.first_child(title), None);
        // Bei SVG kommt das `title` an den Anfang.
        let mut other = Document::new();
        let other_root = other.root();
        let svg = other.create_element(Some(Namespace::Svg), DomString::from("svg"), Vec::new());
        let circle =
            other.create_element(Some(Namespace::Svg), DomString::from("circle"), Vec::new());
        other.append(other_root, svg).expect("einfügbar");
        other.append(svg, circle).expect("einfügbar");
        other.set_title(other.root(), DomString::from("Kreis"));
        let svg_title = other.first_child(svg).expect("title");
        assert!(
            other
                .element(svg_title)
                .is_some_and(|e| e.is(Namespace::Svg, "title"))
        );
        assert_eq!(other.title(other.root()), DomString::from("Kreis"));
    }

    #[test]
    fn pre_insert_checks_like_the_standard() {
        let mut document = Document::new();
        let root = document.root();
        let html = element(&mut document, "html");
        let other = element(&mut document, "p");
        let text = document.create_text(DomString::from("x"));
        let doctype = document.create_doctype(Doctype {
            name: DomString::from("html"),
            public_id: DomString::default(),
            system_id: DomString::default(),
        });
        assert_eq!(document.pre_insert(html, root, None), Ok(html));
        // Ein zweites Element, Text oder ein Doctype nach dem Element passen
        // nicht ins Dokument.
        assert_eq!(
            document.pre_insert(other, root, None),
            Err(DomError::HierarchyRequest)
        );
        assert_eq!(
            document.pre_insert(text, root, None),
            Err(DomError::HierarchyRequest)
        );
        assert_eq!(
            document.pre_insert(doctype, root, None),
            Err(DomError::HierarchyRequest)
        );
        assert_eq!(document.pre_insert(doctype, root, Some(html)), Ok(doctype));
        // Ein Doctype passt nicht in ein Element, das Dokument nirgends hin,
        // ein Vorfahr nicht in seinen Nachkommen.
        assert_eq!(
            document.pre_insert(doctype, html, None),
            Err(DomError::HierarchyRequest)
        );
        assert_eq!(
            document.pre_insert(root, html, None),
            Err(DomError::HierarchyRequest)
        );
        assert_eq!(
            document.pre_insert(html, html, None),
            Err(DomError::HierarchyRequest)
        );
        // Der Bezugsknoten muss ein Kind sein; ein Text kann nichts
        // aufnehmen.
        assert_eq!(
            document.pre_insert(other, html, Some(text)),
            Err(DomError::NotFound)
        );
        assert_eq!(
            document.pre_insert(other, text, None),
            Err(DomError::HierarchyRequest)
        );
        // Ein Fragment mit zwei Elementen passt nicht ins Dokument, eins mit
        // Text auch nicht.
        let fragment = document.create_fragment();
        let a = element(&mut document, "a");
        let b = element(&mut document, "b");
        document.append(fragment, a).expect("einfügbar");
        document.append(fragment, b).expect("einfügbar");
        document.remove(html);
        assert_eq!(
            document.pre_insert(fragment, root, None),
            Err(DomError::HierarchyRequest)
        );
        document.remove(b);
        assert_eq!(document.pre_insert(fragment, root, None), Ok(fragment));
        assert_eq!(document.document_element(document.root()), Some(a));
        assert_eq!(document.first_child(fragment), None);
        // Vor sich selbst eingefügt bleibt ein Knoten, wo er ist.
        let c = element(&mut document, "c");
        document.append(a, b).expect("einfügbar");
        document.append(a, c).expect("einfügbar");
        assert_eq!(document.pre_insert(b, a, Some(b)), Ok(b));
        assert_eq!(document.children(a).collect::<Vec<_>>(), [b, c]);
    }

    #[test]
    fn replace_and_remove() {
        let mut document = Document::new();
        let root = document.root();
        let html = element(&mut document, "html");
        let body = element(&mut document, "body");
        let a = element(&mut document, "a");
        let b = element(&mut document, "b");
        document.append(root, html).expect("einfügbar");
        document.append(html, body).expect("einfügbar");
        document.append(body, a).expect("einfügbar");
        // Das Dokumentelement darf sich selbst ersetzen, durch ein anderes
        // Element auch.
        assert_eq!(document.replace_child(html, html, root), Ok(html));
        assert_eq!(document.document_element(document.root()), Some(html));
        assert_eq!(document.replace_child(a, b, body), Ok(a));
        assert_eq!(document.children(body).collect::<Vec<_>>(), [b]);
        assert_eq!(document.parent(a), None);
        assert_eq!(document.replace_child(a, b, body), Err(DomError::NotFound));
        assert_eq!(
            document.replace_child(b, html, body),
            Err(DomError::HierarchyRequest)
        );
        let text = document.create_text(DomString::from("x"));
        assert_eq!(
            document.replace_child(html, text, root),
            Err(DomError::HierarchyRequest)
        );
        // Ersetzen durch den nächsten Geschwisterknoten.
        let c = element(&mut document, "c");
        document.append(body, c).expect("einfügbar");
        assert_eq!(document.replace_child(b, c, body), Ok(b));
        assert_eq!(document.children(body).collect::<Vec<_>>(), [c]);
        assert_eq!(document.pre_remove(b, body), Err(DomError::NotFound));
        assert_eq!(document.pre_remove(c, body), Ok(c));
        assert_eq!(document.first_child(body), None);
        // Attribute bleiben beim Umhängen.
        let with = document.create_element(
            Some(Namespace::Html),
            DomString::from("i"),
            vec![Attribute::new(DomString::from("id"), DomString::from("x"))],
        );
        document.append(body, with).expect("einfügbar");
        assert_eq!(
            document.element(with).and_then(|e| e.attribute("id")),
            Some(&DomString::from("x"))
        );
    }

    #[test]
    fn whitespace_is_collapsed() {
        assert_eq!(
            strip_and_collapse_ascii_whitespace(&DomString::from(" \t a  b\n\nc ")),
            DomString::from("a b c")
        );
        assert_eq!(
            strip_and_collapse_ascii_whitespace(&DomString::from("   ")),
            DomString::default()
        );
    }

    #[test]
    fn node_ids_round_trip() {
        let mut document = Document::new();
        let node = element(&mut document, "p");
        let (index, generation) = node.to_parts();
        assert_eq!(NodeId::from_parts(index, generation), node);
        assert_eq!(document.kind(NodeId::from_parts(index, 7)), None);
    }

    #[test]
    fn collections_find_their_elements() {
        assert_eq!(
            ordered_set(&DomString::from(" a\tb  a\nc ")),
            ["a", "b", "c"].map(DomString::from)
        );
        let mut document = Document::new();
        let root = document.root();
        let attribute =
            |name: &str, value: &str| Attribute::new(DomString::from(name), DomString::from(value));
        let html = element(&mut document, "html");
        let one = document.create_element(
            Some(Namespace::Html),
            DomString::from("p"),
            vec![attribute("id", "eins"), attribute("class", "a b")],
        );
        let two = document.create_element(
            Some(Namespace::Html),
            DomString::from("p"),
            vec![attribute("name", "zwei"), attribute("class", "B a")],
        );
        let svg = document.create_element_ns(
            Some(Namespace::Svg),
            Some(DomString::from("s")),
            DomString::from("P"),
            vec![attribute("id", ""), attribute("name", "nur-html")],
        );
        let text = document.create_text(DomString::from("x"));
        document.append(root, html).expect("einfügbar");
        document.append(html, one).expect("einfügbar");
        document.append(one, two).expect("einfügbar");
        document.append(html, svg).expect("einfügbar");
        document.append(html, text).expect("einfügbar");
        let mut work = |_: usize| true;
        let mut find = |document: &Document, filter: ElementFilter| {
            document
                .filter_elements(root, &filter, &mut work)
                .expect("gesucht")
        };
        let name = |text: &str| ElementFilter::QualifiedName(DomString::from(text));
        assert_eq!(find(&document, ElementFilter::Children), [html]);
        assert_eq!(find(&document, name("*")), [html, one, two, svg]);
        // Im HTML-Dokument zählt für HTML-Elemente der kleingeschriebene
        // Name, für andere der Name, wie er ist.
        document.set_html_document(root, true);
        assert_eq!(find(&document, name("P")), [one, two]);
        assert_eq!(find(&document, name("s:P")), [svg]);
        assert_eq!(find(&document, name("s:p")), Vec::<NodeId>::new());
        let ns = |namespace: Option<&str>, local: &str| ElementFilter::NamespaceAndLocalName {
            namespace: namespace.map(DomString::from),
            local_name: DomString::from(local),
        };
        assert_eq!(find(&document, ns(Some("*"), "P")), [svg]);
        assert_eq!(
            find(&document, ns(Some("http://www.w3.org/1999/xhtml"), "*")),
            [html, one, two]
        );
        assert_eq!(find(&document, ns(Some(""), "*")), Vec::<NodeId>::new());
        assert_eq!(find(&document, ns(None, "p")), Vec::<NodeId>::new());
        let classes = |text: &str| ElementFilter::ClassNames(DomString::from(text));
        assert_eq!(find(&document, classes("a")), [one, two]);
        assert_eq!(find(&document, classes(" b a ")), [one]);
        assert_eq!(find(&document, classes("  ")), Vec::<NodeId>::new());
        document.set_quirks_mode(root, crate::QuirksMode::Quirks);
        assert_eq!(find(&document, classes("b a")), [one, two]);
        // Namen: IDs, im HTML-Namensraum auch `name`, keine leeren.
        let all = [html, one, two, svg];
        assert_eq!(
            document.named_items(&all),
            [
                (DomString::from("eins"), one),
                (DomString::from("zwei"), two)
            ]
        );
        // Ein Name zählt einmal, mit dem ersten Element, ob als ID oder
        // als `name`.
        let three = document.create_element(
            Some(Namespace::Html),
            DomString::from("a"),
            vec![attribute("id", "zwei"), attribute("name", "eins")],
        );
        assert_eq!(
            document.named_items(&[three, one, two]),
            [
                (DomString::from("zwei"), three),
                (DomString::from("eins"), three)
            ]
        );
        assert_eq!(document.qualified_name(svg), Some(DomString::from("s:P")));
        // Wer nein sagt, beendet die Suche.
        let mut refuse = |_: usize| false;
        assert_eq!(
            document.filter_elements(root, &name("*"), &mut refuse),
            None
        );
        // Ein langes Attribut `class` kostet nach seiner Länge, und viele
        // Klassen auf beiden Seiten gehen ohne quadratische Arbeit.
        let long: String = (0..20_000).map(|k| format!("c{k} ")).collect();
        let many = document.create_element(
            Some(Namespace::Html),
            DomString::from("p"),
            vec![attribute("class", &long)],
        );
        document.append(html, many).expect("einfügbar");
        let mut reported = 0usize;
        let mut count = |nodes: usize| {
            reported = reported.saturating_add(nodes);
            true
        };
        let wanted = ElementFilter::ClassNames(DomString::from(format!("{long} c7 c7").as_str()));
        assert_eq!(
            document.filter_elements(root, &wanted, &mut count),
            Some(vec![many])
        );
        assert!(reported >= long.len() / UNITS_PER_NODE);
        // Der Zähler ändert sich mit Baum und Attributen, nicht mit Daten.
        let version = document.tree_version();
        document.set_data(text, DomString::from("y"));
        assert_eq!(document.tree_version(), version);
        document.append_attribute(two, attribute("id", "neu"));
        let attributed = document.tree_version();
        assert_ne!(attributed, version);
        document.remove(text);
        assert_ne!(document.tree_version(), attributed);
    }

    #[test]
    fn parent_and_child_node_methods() {
        let mut document = Document::new();
        let root = document.root();
        let html = element(&mut document, "html");
        document.append(root, html).expect("einfügbar");
        let [a, b, c] = ["a", "b", "c"].map(|name| element(&mut document, name));
        document.append(html, a).expect("einfügbar");
        document.append(html, b).expect("einfügbar");
        let text = |value: &str| NodeOrText::Text(DomString::from(value));
        // Was die Kinder sind: Namen der Elemente, Daten der Texte.
        let children = |document: &Document| -> Vec<String> {
            document
                .children(html)
                .map(|child| match document.element(child) {
                    Some(element) => element.local_name.to_string_lossy(),
                    None => format!("#{}", document.data(child).expect("Text").to_string_lossy()),
                })
                .collect()
        };
        document
            .append_nodes(html, vec![text("x"), NodeOrText::Node(c)])
            .expect("angehängt");
        assert_eq!(children(&document), ["a", "b", "#x", "c"]);
        document
            .prepend_nodes(html, vec![NodeOrText::Node(c)])
            .expect("vorn");
        assert_eq!(children(&document), ["c", "a", "b", "#x"]);
        // Der Bezug überspringt Knoten, die selbst umziehen.
        document
            .before_nodes(b, vec![NodeOrText::Node(a), text("y")])
            .expect("davor");
        assert_eq!(children(&document), ["c", "a", "#y", "b", "#x"]);
        document
            .after_nodes(c, vec![NodeOrText::Node(b)])
            .expect("danach");
        assert_eq!(children(&document), ["c", "b", "a", "#y", "#x"]);
        document
            .replace_with_nodes(a, vec![text("z"), NodeOrText::Node(a)])
            .expect("ersetzt");
        assert_eq!(children(&document), ["c", "b", "#z", "a", "#y", "#x"]);
        // Ohne Elternknoten geschieht nichts.
        let alone = element(&mut document, "d");
        assert_eq!(document.before_nodes(alone, vec![text("w")]), Ok(()));
        document
            .replace_children(html, vec![NodeOrText::Node(b)])
            .expect("ersetzt");
        assert_eq!(children(&document), ["b"]);
        // Das Dokument passt in kein Element und in kein Fragment.
        assert_eq!(
            document.append_nodes(html, vec![NodeOrText::Node(root)]),
            Err(DomError::HierarchyRequest)
        );
        assert_eq!(
            document.append_nodes(html, vec![NodeOrText::Node(root), text("v")]),
            Err(DomError::HierarchyRequest)
        );
        assert_eq!(
            document.replace_children(html, vec![NodeOrText::Node(html)]),
            Err(DomError::HierarchyRequest)
        );
        assert_eq!(children(&document), ["b"]);
        // getElementById: das erste in Baumreihenfolge, nie die leere ID.
        let first = document.create_element(
            Some(Namespace::Html),
            DomString::from("p"),
            vec![Attribute::new(DomString::from("id"), DomString::from("k"))],
        );
        let second = document.create_element(
            Some(Namespace::Svg),
            DomString::from("g"),
            vec![Attribute::new(DomString::from("id"), DomString::from("k"))],
        );
        document.append(b, second).expect("einfügbar");
        document.append(html, first).expect("einfügbar");
        let mut work = |_: usize| true;
        let id = |text: &str| DomString::from(text);
        assert_eq!(
            document.element_by_id(root, &id("k"), &mut work),
            Some(Some(second))
        );
        assert_eq!(
            document.element_by_id(html, &id("x"), &mut work),
            Some(None)
        );
        assert_eq!(document.element_by_id(root, &id(""), &mut work), Some(None));
        let mut refuse = |_: usize| false;
        assert_eq!(document.element_by_id(root, &id("k"), &mut refuse), None);
    }
    #[test]
    fn data_and_texts() {
        let mut document = Document::new();
        let html = element(&mut document, "p");
        let text =
            |document: &mut Document, data: &str| document.create_text(DomString::from(data));
        let data = |document: &Document, node: NodeId| {
            document.data(node).expect("Daten").to_string_lossy()
        };
        let a = text(&mut document, "Hallo Welt");
        document.append(html, a).expect("einfügbar");
        // Teile der Daten, auch über das Ende hinaus.
        let part = |document: &Document, offset, count| {
            document
                .substring_data(a, offset, count)
                .expect("Zeichenknoten")
                .map(|data| data.to_string_lossy())
        };
        assert_eq!(part(&document, 6, 4), Ok("Welt".to_owned()));
        assert_eq!(part(&document, 6, 100), Ok("Welt".to_owned()));
        assert_eq!(part(&document, 10, 1), Ok(String::new()));
        assert_eq!(part(&document, 11, 0), Err(DomError::IndexSize));
        assert_eq!(document.substring_data(html, 0, 1), None);
        assert_eq!(
            document.replace_data(a, 5, 1, &DomString::from(", liebe ")),
            Ok(17)
        );
        assert_eq!(data(&document, a), "Hallo, liebe Welt");
        assert_eq!(
            document.replace_data(a, 12, usize::MAX, &DomString::default()),
            Ok(12)
        );
        assert_eq!(
            document.replace_data(a, 13, 0, &DomString::from("x")),
            Err(DomError::IndexSize)
        );
        // splitText: der Rest hinter dem Knoten, auch ohne Elternknoten.
        let b = document
            .split_text(a, 7)
            .expect("Text")
            .expect("in den Daten");
        assert_eq!(
            (data(&document, a), data(&document, b)),
            ("Hallo, ".to_owned(), "liebe".to_owned())
        );
        assert_eq!(document.next_sibling(a), Some(b));
        assert_eq!(document.split_text(a, 8), Some(Err(DomError::IndexSize)));
        assert_eq!(document.split_text(html, 0), None);
        let alone = text(&mut document, "ab");
        let rest = document
            .split_text(alone, 0)
            .expect("Text")
            .expect("Stelle");
        assert_eq!(
            (data(&document, alone), document.parent(rest)),
            (String::new(), None)
        );
        // wholeText über CDATA-Abschnitte hinweg, bis zum ersten Element.
        let cdata = document.create_cdata_section(DomString::from("!"));
        document.append(html, cdata).expect("einfügbar");
        let em = element(&mut document, "em");
        document.append(html, em).expect("einfügbar");
        let after = text(&mut document, "danach");
        document.append(html, after).expect("einfügbar");
        let mut work = |_: usize| true;
        let whole = |document: &Document, node, work: &mut dyn FnMut(usize) -> bool| {
            document
                .whole_text(node, work)
                .map(|text| text.to_string_lossy())
        };
        assert_eq!(
            whole(&document, b, &mut work),
            Some("Hallo, liebe!".to_owned())
        );
        assert_eq!(
            whole(&document, after, &mut work),
            Some("danach".to_owned())
        );
        assert_eq!(whole(&document, b, &mut |_| false), None);
        // normalize: leere weg, benachbarte zusammen, CDATA bleibt.
        let empty = text(&mut document, "");
        document
            .insert_before(html, empty, Some(a))
            .expect("einfügbar");
        let more = text(&mut document, " und mehr");
        document.append(em, more).expect("einfügbar");
        let tail = text(&mut document, "!");
        document.append(html, tail).expect("einfügbar");
        assert_eq!(document.normalize(html), 6);
        let children: Vec<String> = document
            .children(html)
            .map(|child| match document.data(child) {
                Some(data) => data.to_string_lossy(),
                None => "<em>".to_owned(),
            })
            .collect();
        assert_eq!(children, ["Hallo, liebe", "!", "<em>", "danach!"]);
        assert_eq!(document.parent(empty), None);
        assert_eq!(document.parent(b), None);
    }

    #[test]
    fn equal_nodes_and_positions() {
        let mut document = Document::new();
        let root = document.root();
        let html = element(&mut document, "html");
        document.append(root, html).expect("einfügbar");
        let tree = |document: &mut Document, class: &str, words: &[&str]| {
            let div = document.create_element(
                Some(Namespace::Html),
                DomString::from("div"),
                vec![
                    Attribute::new(DomString::from("id"), DomString::from("x")),
                    Attribute::new(DomString::from("class"), DomString::from(class)),
                ],
            );
            for word in words {
                let child = element(document, "b");
                document.append(div, child).expect("einfügbar");
                let text = document.create_text(DomString::from(*word));
                document.append(child, text).expect("einfügbar");
            }
            div
        };
        let a = tree(&mut document, "k", &["eins", "zwei"]);
        let b = tree(&mut document, "k", &["eins", "zwei"]);
        let c = tree(&mut document, "k", &["eins", "drei"]);
        let d = tree(&mut document, "l", &["eins", "zwei"]);
        let e = tree(&mut document, "k", &["eins"]);
        let mut work = |_: usize| true;
        assert_eq!(document.is_equal_node(a, b, &mut work), Some(true));
        assert_eq!(document.is_equal_node(a, a, &mut work), Some(true));
        for other in [c, d, e] {
            assert_eq!(document.is_equal_node(a, other, &mut work), Some(false));
        }
        // Die Reihenfolge der Attribute zählt nicht.
        let reversed = document.create_element(
            Some(Namespace::Html),
            DomString::from("div"),
            vec![
                Attribute::new(DomString::from("class"), DomString::from("k")),
                Attribute::new(DomString::from("id"), DomString::from("x")),
            ],
        );
        let plain = tree(&mut document, "k", &[]);
        assert_eq!(
            document.is_equal_node(plain, reversed, &mut work),
            Some(true)
        );
        assert_eq!(document.is_equal_node(a, b, &mut |_| false), None);
        // compareDocumentPosition: a vor b, darin ihre Kinder.
        document.append(html, a).expect("einfügbar");
        document.append(html, b).expect("einfügbar");
        let position = |document: &Document, node, other| {
            document.compare_document_position(node, other, &mut |_| true)
        };
        let a_text = document
            .first_child(document.first_child(a).expect("b"))
            .expect("Text");
        assert_eq!(position(&document, a, a), Some(0));
        assert_eq!(position(&document, a, b), Some(0x04));
        assert_eq!(position(&document, b, a), Some(0x02));
        assert_eq!(position(&document, a, a_text), Some(0x10 | 0x04));
        assert_eq!(position(&document, a_text, a), Some(0x08 | 0x02));
        assert_eq!(position(&document, a_text, b), Some(0x04));
        assert_eq!(position(&document, root, a_text), Some(0x10 | 0x04));
        // Getrennte Bäume: getrennt, nach Art des Hauses, und gegenläufig.
        let one = position(&document, a, c).expect("Position");
        let two = position(&document, c, a).expect("Position");
        assert_eq!(one & 0x21, 0x21);
        assert_eq!((one & 0x06) ^ (two & 0x06), 0x06);
        assert_eq!(
            document.compare_document_position(a, b, &mut |_| false),
            None
        );
        // adopt löst den Knoten, ein Dokument geht nicht.
        assert_eq!(document.adopt(b, root), Ok(()));
        assert_eq!(document.parent(b), None);
        assert_eq!(document.adopt(root, root), Err(DomError::NotSupported));
    }

    #[test]
    fn names_for_create_element_ns() {
        let html = "http://www.w3.org/1999/xhtml";
        let xml = "http://www.w3.org/XML/1998/namespace";
        let xmlns = "http://www.w3.org/2000/xmlns/";
        let extract = |namespace: Option<&str>, name: &str, context| {
            validate_and_extract(
                namespace.map(DomString::from).as_ref(),
                &DomString::from(name),
                context,
            )
            .map(|name| {
                (
                    name.namespace.map(|namespace| namespace.to_string_lossy()),
                    name.prefix.map(|prefix| prefix.to_string_lossy()),
                    name.local_name.to_string_lossy(),
                )
            })
        };
        let element = NameContext::Element;
        let ok = |namespace: Option<&str>, prefix: Option<&str>, local: &str| {
            Ok((
                namespace.map(str::to_owned),
                prefix.map(str::to_owned),
                local.to_owned(),
            ))
        };
        assert_eq!(
            extract(Some(html), "svg:Rect", element),
            ok(Some(html), Some("svg"), "Rect")
        );
        assert_eq!(extract(Some(""), "a", element), ok(None, None, "a"));
        // Nur der erste Doppelpunkt trennt.
        assert_eq!(
            extract(Some(html), "a:b:c", element),
            ok(Some(html), Some("a"), "b:c")
        );
        assert_eq!(
            extract(Some(html), ":a", element),
            Err(DomError::InvalidCharacter)
        );
        assert_eq!(
            extract(Some(html), "a:", element),
            Err(DomError::InvalidCharacter)
        );
        assert_eq!(
            extract(Some(html), "a b:c", element),
            Err(DomError::InvalidCharacter)
        );
        assert_eq!(
            extract(Some(html), "1a", element),
            Err(DomError::InvalidCharacter)
        );
        assert_eq!(
            extract(Some(html), "a:1", element),
            Err(DomError::InvalidCharacter)
        );
        assert_eq!(
            extract(None, "1a", NameContext::Attribute),
            ok(None, None, "1a")
        );
        assert_eq!(
            extract(None, "a=b", NameContext::Attribute),
            Err(DomError::InvalidCharacter)
        );
        // Die Regeln für Namensräume.
        assert_eq!(extract(None, "a:b", element), Err(DomError::Namespace));
        assert_eq!(extract(Some(""), "a:b", element), Err(DomError::Namespace));
        assert_eq!(
            extract(Some(html), "xml:a", element),
            Err(DomError::Namespace)
        );
        assert_eq!(
            extract(Some(xml), "xml:a", element),
            ok(Some(xml), Some("xml"), "a")
        );
        assert_eq!(
            extract(Some(html), "xmlns", element),
            Err(DomError::Namespace)
        );
        assert_eq!(
            extract(Some(xmlns), "xmlns", element),
            ok(Some(xmlns), None, "xmlns")
        );
        assert_eq!(
            extract(Some(xmlns), "xmlns:a", element),
            ok(Some(xmlns), Some("xmlns"), "a")
        );
        assert_eq!(extract(Some(xmlns), "a", element), Err(DomError::Namespace));
        assert_eq!(
            extract(Some(xmlns), "a:xmlns", element),
            Err(DomError::Namespace)
        );
        // Namensräume außerhalb von Infra bekommen einmal eine Nummer.
        let mut document = Document::new();
        let first = document.intern_namespace("urn:eins");
        assert_eq!(document.intern_namespace("urn:zwei"), Namespace::Other(1));
        assert_eq!(document.intern_namespace("urn:eins"), first);
        assert_eq!(document.intern_namespace(html), Namespace::Html);
        assert_eq!(document.interned_namespaces(), 2);
    }
}
