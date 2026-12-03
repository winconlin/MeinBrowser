//! Die Algorithmen des DOM Standard, die die Schnittstellen `Node`,
//! `Document` und `Element` für Skripte brauchen und die es im Kern noch
//! nicht gab (Schritt 17d, „Skripte im Dokument“): Einfügen, Ersetzen und
//! Entfernen mit allen Prüfungen und den Fehlern, die Skripte als
//! `DOMException` sehen (§4.2.3), der Textinhalt (§4.4), Daten von
//! Zeichenknoten (§4.10), die Namensprüfung für Elemente (§1.6), die
//! Elemente, die der HTML Standard am Dokument nennt (`head`, `body`,
//! `title`), und was in den lebenden Sammlungen steht (§4.2.10, `children`
//! und die Suchen `getElementsBy…`). Ob eine Sammlung noch stimmt, sagt
//! [`Document::tree_version`].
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
}

impl DomError {
    /// Der Name der `DOMException`.
    pub const fn name(self) -> &'static str {
        match self {
            DomError::HierarchyRequest => "HierarchyRequestError",
            DomError::NotFound => "NotFoundError",
            DomError::InvalidCharacter => "InvalidCharacterError",
            DomError::NotSupported => "NotSupportedError",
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
fn is_text(kind: NodeKind) -> bool {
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
}

/// So viele verglichene Codeeinheiten zählen beim Suchen wie ein besuchter
/// Knoten, wie bei den Bindings (256 Codeeinheiten oder 16 Knoten je
/// Arbeitsschritt).
const UNITS_PER_NODE: usize = 16;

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

    /// Das Dokumentelement (*document element*): das Element unter den
    /// Kindern des Dokuments.
    pub fn document_element(&self) -> Option<NodeId> {
        self.children(self.root())
            .find(|&child| self.kind(child) == Some(NodeKind::Element))
    }

    /// Das `html`-Element (HTML, *the html element*): das
    /// Dokumentelement, wenn es ein HTML-`html` ist.
    pub fn html_element(&self) -> Option<NodeId> {
        self.document_element()
            .filter(|&element| self.element(element).is_some_and(|e| e.is_html("html")))
    }

    /// Das erste Kind des `html`-Elements, das ein HTML-Element mit einem
    /// der Namen ist.
    fn html_child(&self, names: &[&str]) -> Option<NodeId> {
        let html = self.html_element()?;
        self.children(html).find(|&child| {
            self.element(child)
                .is_some_and(|element| names.iter().any(|name| element.is_html(name)))
        })
    }

    /// `document.head` (HTML, *the head element*).
    pub fn head(&self) -> Option<NodeId> {
        self.html_child(&["head"])
    }

    /// `document.body` (HTML, *the body element*): das erste `body` oder
    /// `frameset` unter dem `html`-Element.
    pub fn body(&self) -> Option<NodeId> {
        self.html_child(&["body", "frameset"])
    }

    /// Das SVG-`svg`, wenn es das Dokumentelement ist.
    fn svg_document_element(&self) -> Option<NodeId> {
        self.document_element().filter(|&element| {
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
    fn title_element(&self) -> Option<NodeId> {
        let root = self.root();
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
    pub fn title_target(&self) -> Option<NodeId> {
        match self.svg_document_element() {
            Some(svg) => self.svg_title(svg),
            None => self.title_element(),
        }
    }

    /// Der Titel des Dokuments (HTML, `document.title`, Getter): Ist das
    /// Dokumentelement ein SVG-`svg`, gilt sein erstes Kind `title` aus
    /// SVG, sonst das erste HTML-`title` im Dokument; davon der
    /// *child text content*, mit zusammengefasstem Leerraum.
    pub fn title(&self) -> DomString {
        self.title_target()
            .map_or_else(DomString::default, |title| {
                strip_and_collapse_ascii_whitespace(&self.child_text_content(title))
            })
    }

    /// `document.title = value` (HTML, Setter): Bei einem SVG-`svg` als
    /// Dokumentelement bekommt sein erstes `title` den Text, notfalls ein
    /// neues als erstes Kind. Bei einem Dokumentelement aus HTML bekommt
    /// ihn das `title`-Element, notfalls ein neues am Ende von `head`; ohne
    /// beide geschieht nichts, ebenso bei anderen Dokumentelementen.
    pub fn set_title(&mut self, value: DomString) {
        let element = if let Some(svg) = self.svg_document_element() {
            match self.svg_title(svg) {
                Some(title) => title,
                None => {
                    let title = self.create_element(
                        Some(Namespace::Svg),
                        DomString::from("title"),
                        Vec::new(),
                    );
                    let first = self.first_child(svg);
                    self.insert(title, svg, first);
                    title
                }
            }
        } else if self
            .document_element()
            .and_then(|element| self.element(element))
            .is_some_and(|element| element.namespace == Some(Namespace::Html))
        {
            match (self.title_element(), self.head()) {
                (Some(title), _) => title,
                (None, Some(head)) => {
                    let title = self.create_element(
                        Some(Namespace::Html),
                        DomString::from("title"),
                        Vec::new(),
                    );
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
    /// seine Daten, sonst nichts (*null*).
    pub fn text_content(&self, node: NodeId) -> Option<DomString> {
        match self.kind(node)? {
            NodeKind::DocumentFragment | NodeKind::Element => {
                Some(self.descendant_text_content(node))
            }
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
        let node = (!value.is_empty()).then(|| self.create_text(value));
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
    /// Die HTML-Elemente `option` und `selectedcontent`. Ihre Schritte
    /// beim Einfügen und Entfernen gehen über das ganze `select`.
    pub options: usize,
    /// Die Codeeinheiten der Daten, der Namen und der Attribute.
    pub units: usize,
}

/// Meldet besuchte Knoten in Portionen an `work`; sagt es nein, ist die
/// Zählung zu Ende.
struct Tally<'w> {
    work: &'w mut dyn FnMut(usize) -> bool,
    pending: usize,
}

impl<'w> Tally<'w> {
    fn new(work: &'w mut dyn FnMut(usize) -> bool) -> Tally<'w> {
        Tally { work, pending: 0 }
    }

    fn visit(&mut self) -> Option<()> {
        self.pending = self.pending.saturating_add(1);
        if self.pending >= BATCH {
            self.flush()
        } else {
            Some(())
        }
    }

    /// Zählt Arbeit, die so viel kostet wie `count` Knoten.
    fn add(&mut self, count: usize) -> Option<()> {
        self.pending = self.pending.saturating_add(count);
        if self.pending >= BATCH {
            self.flush()
        } else {
            Some(())
        }
    }

    fn flush(&mut self) -> Option<()> {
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

    /// Was ein einzelner Knoten zählt, ohne Kinder.
    pub fn measure_node(&self, node: NodeId) -> TreeSize {
        let mut size = TreeSize {
            nodes: 1,
            ..TreeSize::default()
        };
        size.units = match self.payload(node) {
            Some(Payload::Element(element)) => {
                if element.is_html("option") || element.is_html("selectedcontent") {
                    size.options = 1;
                }
                element
                    .attributes
                    .iter()
                    .fold(element.local_name.len(), |units, attribute| {
                        units
                            .saturating_add(attribute.local_name.len())
                            .saturating_add(attribute.value.len())
                    })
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
            Some(Payload::Document | Payload::Fragment { .. }) => 0,
            None => {
                size.nodes = 0;
                0
            }
        };
        size
    }

    /// Zählt `node` und seine Nachkommen, mit allen Template-Inhalten
    /// darin.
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
                current = self.following(visited, root);
            }
        }
        tally.flush()?;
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

    /// Die ID eines Elements (DOM §3.9): sein Attribut `id`, wenn es nicht
    /// leer ist.
    pub fn element_id(&self, node: NodeId) -> Option<&DomString> {
        self.element(node)?
            .attribute("id")
            .filter(|id| !id.is_empty())
    }

    fn matcher(&self, filter: &ElementFilter) -> Matcher {
        let star = |text: &DomString| *text == "*";
        match filter {
            ElementFilter::Children => Matcher::Any,
            ElementFilter::QualifiedName(name) if star(name) => Matcher::Any,
            ElementFilter::QualifiedName(name) => Matcher::QualifiedName {
                name: name.clone(),
                lowered: name.to_ascii_lowercase(),
                html: self.is_html_document(),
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
                let quirks = self.quirks_mode() == crate::QuirksMode::Quirks;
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
        }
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
        let matcher = self.matcher(filter);
        let mut tally = Tally::new(work);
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

    /// *convert nodes into a node* (DOM §4.2.6): Texte werden Textknoten;
    /// ein einzelner Knoten bleibt, mehrere kommen in ein neues Fragment.
    /// Ein Knoten, der nicht in ein Fragment darf, ergibt
    /// `HierarchyRequestError`.
    pub fn convert_nodes_into_node(&mut self, nodes: Vec<NodeOrText>) -> Result<NodeId, DomError> {
        let mut converted = Vec::with_capacity(nodes.len());
        for item in nodes {
            converted.push(match item {
                NodeOrText::Node(node) => node,
                NodeOrText::Text(text) => self.create_text(text),
            });
        }
        if let [node] = converted[..] {
            return Ok(node);
        }
        let fragment = self.create_fragment();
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
        let node = self.convert_nodes_into_node(nodes)?;
        let first = self.first_child(parent);
        self.pre_insert(node, parent, first).map(drop)
    }

    /// `append(nodes)` an `parent`.
    pub fn append_nodes(&mut self, parent: NodeId, nodes: Vec<NodeOrText>) -> Result<(), DomError> {
        let node = self.convert_nodes_into_node(nodes)?;
        self.pre_insert(node, parent, None).map(drop)
    }

    /// `replaceChildren(nodes)` an `parent`: erst prüfen, dann alle Kinder
    /// ersetzen.
    pub fn replace_children(
        &mut self,
        parent: NodeId,
        nodes: Vec<NodeOrText>,
    ) -> Result<(), DomError> {
        let node = self.convert_nodes_into_node(nodes)?;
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
        let node = self.convert_nodes_into_node(nodes)?;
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
        let node = self.convert_nodes_into_node(nodes)?;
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
        let node = self.convert_nodes_into_node(nodes)?;
        if self.parent(child) == Some(parent) {
            self.replace_child(child, node, parent).map(drop)
        } else {
            self.pre_insert(node, parent, viable).map(drop)
        }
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
        assert_eq!(document.title(), DomString::default());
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
        assert_eq!(document.document_element(), Some(html));
        assert_eq!(document.head(), Some(head));
        assert_eq!(document.body(), Some(frameset));
        assert_eq!(document.title(), DomString::from("ein Titel"));
        // Ein `title` außerhalb von `head` zählt auch.
        document.remove(title);
        document.append(body, title).expect("einfügbar");
        assert_eq!(document.title(), DomString::from("ein Titel"));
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
        assert_eq!(other.html_element(), None);
        assert_eq!(other.body(), None);
        assert_eq!(other.title(), DomString::from("Grafik"));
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
        document.set_title(DomString::from("leer"));
        assert_eq!(document.len(), 1);
        let html = element(&mut document, "html");
        document.append(root, html).expect("einfügbar");
        // Ohne `title` und ohne `head` auch nicht.
        document.set_title(DomString::from("leer"));
        assert_eq!(document.title(), DomString::default());
        let head = element(&mut document, "head");
        document.append(html, head).expect("einfügbar");
        document.set_title(DomString::from(" neu "));
        let title = document.first_child(head).expect("neues title");
        assert!(document.element(title).is_some_and(|e| e.is_html("title")));
        assert_eq!(document.title(), DomString::from("neu"));
        // Ein vorhandenes `title` behält seinen Platz und bekommt nur einen
        // Textknoten.
        document.set_title(DomString::from("zwei"));
        assert_eq!(document.first_child(head), Some(title));
        assert_eq!(document.child_text_content(title), DomString::from("zwei"));
        document.set_title(DomString::default());
        assert_eq!(document.first_child(title), None);
        // Bei SVG kommt das `title` an den Anfang.
        let mut other = Document::new();
        let other_root = other.root();
        let svg = other.create_element(Some(Namespace::Svg), DomString::from("svg"), Vec::new());
        let circle =
            other.create_element(Some(Namespace::Svg), DomString::from("circle"), Vec::new());
        other.append(other_root, svg).expect("einfügbar");
        other.append(svg, circle).expect("einfügbar");
        other.set_title(DomString::from("Kreis"));
        let svg_title = other.first_child(svg).expect("title");
        assert!(
            other
                .element(svg_title)
                .is_some_and(|e| e.is(Namespace::Svg, "title"))
        );
        assert_eq!(other.title(), DomString::from("Kreis"));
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
        assert_eq!(document.document_element(), Some(a));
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
        assert_eq!(document.document_element(), Some(html));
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
        document.set_html_document(true);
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
        document.set_quirks_mode(crate::QuirksMode::Quirks);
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
}
