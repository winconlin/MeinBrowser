//! Mehrere Dokumente in einem Speicher (DOM Standard, Abschnitt 4.5, mit
//! dem Inhalt eines `template` aus HTML, Abschnitt 4.12.3).
//!
//! Der erste Dokumentknoten ist das Dokument der Seite
//! ([`Document::root`]); weitere entstehen mit
//! [`Document::create_document`], etwa für `createHTMLDocument()`,
//! `new Document()` oder den `DOMParser`. Jeder Knoten hat sein Dokument
//! (DOM: *node document*) in einer eigenen Spalte. Neue Knoten bekommen das
//! Dokument, in dem gerade angelegt wird
//! ([`Document::set_creation_document`], anfangs das der Seite); wer
//! Knoten für ein anderes Dokument anlegt, setzt es vorher. Beim Einfügen
//! in den Baum eines anderen Dokuments und mit `adoptNode` wechselt ein
//! Teilbaum sein Dokument ([`Document::adopt`]).
//!
//! Was ein Dokument über seinen Baum hinaus hat, steht in seinem Knoten
//! ([`DocumentData`]): *type* („html“ oder „xml“), *mode*, *content type*,
//! ob es ein `XMLDocument` ist, ob sein Parser deklarative Shadow Roots
//! anlegt (*allow declarative shadow roots*), und das Dokument für den
//! Inhalt seiner `template` (*associated inert template document*). URL
//! und Kodierung führt mb-web.

#![forbid(unsafe_code)]

use mb_base::DomString;

use crate::{Doctype, Document, DomError, Namespace, NodeId, NodeKind, Payload, QuirksMode};

/// Der *content type* eines Dokuments, soweit Dokumente hier einen haben
/// können.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ContentType {
    TextHtml,
    TextXml,
    #[default]
    ApplicationXml,
    ApplicationXhtmlXml,
    ImageSvgXml,
}

impl ContentType {
    /// Alle, in der Reihenfolge von `DOMParserSupportedType`.
    pub const ALL: [ContentType; 5] = [
        ContentType::TextHtml,
        ContentType::TextXml,
        ContentType::ApplicationXml,
        ContentType::ApplicationXhtmlXml,
        ContentType::ImageSvgXml,
    ];

    /// Der MIME-Typ als Zeichenkette.
    pub fn as_str(self) -> &'static str {
        match self {
            ContentType::TextHtml => "text/html",
            ContentType::TextXml => "text/xml",
            ContentType::ApplicationXml => "application/xml",
            ContentType::ApplicationXhtmlXml => "application/xhtml+xml",
            ContentType::ImageSvgXml => "image/svg+xml",
        }
    }
}

/// Was ein Dokumentknoten über seinen Baum hinaus hat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DocumentData {
    /// DOM: *mode*.
    pub(crate) mode: QuirksMode,
    /// DOM: *type* „html“ statt „xml“.
    pub(crate) html: bool,
    pub(crate) content_type: ContentType,
    /// Ob es die Schnittstelle `XMLDocument` hat.
    pub(crate) xml_document: bool,
    /// DOM: *allow declarative shadow roots*; anfangs falsch.
    pub(crate) allow_declarative_shadow_roots: bool,
    /// HTML: *associated inert template document*, als Nummer im
    /// Speicher; entsteht erst, wenn ein `template` es braucht.
    pub(crate) inert_template_document: Option<u32>,
    /// Ob es selbst so ein Dokument ist („a Document created by this
    /// algorithm“).
    pub(crate) inert: bool,
    /// Bei so einem Dokument das Dokument, für das es entstand, als Nummer.
    pub(crate) template_owner: Option<u32>,
}

impl DocumentData {
    pub(crate) fn new(html: bool, content_type: ContentType, xml_document: bool) -> DocumentData {
        DocumentData {
            mode: QuirksMode::NoQuirks,
            html,
            content_type,
            xml_document,
            allow_declarative_shadow_roots: false,
            inert_template_document: None,
            inert: false,
            template_owner: None,
        }
    }
}

impl Document {
    /// Ein neuer, leerer Dokumentknoten im Speicher, ohne Elternknoten:
    /// *type* „html“, wenn `html`, sonst „xml“, *mode* „no-quirks“. Er ist
    /// sein eigenes Dokument.
    pub fn create_document(
        &mut self,
        html: bool,
        content_type: ContentType,
        xml_document: bool,
    ) -> NodeId {
        let data = DocumentData::new(html, content_type, xml_document);
        self.push_document(data)
    }

    /// `createHTMLDocument(title)` (DOM, Abschnitt 4.5.1): ein neues
    /// HTML-Dokument mit Doctype `html`, `html`, `head` und `body`; mit
    /// `title` steht in `head` ein `title` mit diesem Text, auch wenn er
    /// leer ist.
    pub fn create_html_document(&mut self, title: Option<DomString>) -> NodeId {
        let document = self.create_document(true, ContentType::TextHtml, false);
        self.in_document(document, |store| {
            let html_element = |store: &mut Document, name: &str| {
                store.create_element(Some(Namespace::Html), DomString::from(name), Vec::new())
            };
            let attach = |store: &mut Document, parent: NodeId, child: NodeId| {
                let appended = store.append(parent, child);
                debug_assert!(appended.is_ok(), "ein neues Dokument hat Platz");
            };
            let doctype = store.create_doctype(Doctype {
                name: DomString::from("html"),
                public_id: DomString::new(),
                system_id: DomString::new(),
            });
            attach(store, document, doctype);
            let html = html_element(store, "html");
            attach(store, document, html);
            let head = html_element(store, "head");
            attach(store, html, head);
            if let Some(title) = title {
                let element = html_element(store, "title");
                attach(store, head, element);
                let text = store.create_text(title);
                attach(store, element, text);
            }
            let body = html_element(store, "body");
            attach(store, html, body);
        });
        document
    }

    /// Das erste Dokument eines neuen Browsing-Kontexts (HTML, *create a
    /// new browsing context and document*, *initial about:blank*): *type*
    /// „html“, *content type* `text/html`, *mode* „quirks“, *allow
    /// declarative shadow roots* wahr, mit `html`, `head` und `body`, aber
    /// ohne Doctype (*populate with html/head/body*).
    pub fn create_blank_document(&mut self) -> NodeId {
        let document = self.create_document(true, ContentType::TextHtml, false);
        self.set_quirks_mode(document, QuirksMode::Quirks);
        self.set_allow_declarative_shadow_roots(document, true);
        self.in_document(document, |store| {
            let mut element = |name: &str| {
                store.create_element(Some(Namespace::Html), DomString::from(name), Vec::new())
            };
            let (html, head, body) = (element("html"), element("head"), element("body"));
            for (parent, child) in [(document, html), (html, head), (html, body)] {
                let appended = store.append(parent, child);
                debug_assert!(appended.is_ok(), "ein neues Dokument hat Platz");
            }
        });
        document
    }

    /// Legt den Knoten eines Dokuments an, der sein eigenes Dokument ist.
    pub(crate) fn push_document(&mut self, data: DocumentData) -> NodeId {
        let index = self.next_index();
        self.push_owned(Payload::Document(data), index)
    }

    /// Das Dokument eines Knotens (DOM: *node document*); bei einem
    /// Dokument es selbst. `None` für einen unbekannten Knoten.
    pub fn node_document(&self, node: NodeId) -> Option<NodeId> {
        let owner = *self.owner.get(self.slot(node)?)?;
        self.id(owner)
    }

    /// Das Dokument, in dem der Knoten entstand, auch wenn er inzwischen zu
    /// einem anderen gehört; bei einem Dokument es selbst. Danach richtet
    /// sich der Realm seines Objekts in JavaScript (DOM, *create an
    /// element*: der Realm des *node document* beim Anlegen). `None` für
    /// einen unbekannten Knoten.
    pub fn created_in(&self, node: NodeId) -> Option<NodeId> {
        let creator = *self.created_in.get(self.slot(node)?)?;
        self.id(creator)
    }

    /// Bei einem *associated inert template document* das Dokument, für
    /// dessen `template` es entstand; `None` für andere Dokumente.
    pub fn template_owner(&self, document: NodeId) -> Option<NodeId> {
        let data = match self.payload(document)? {
            Payload::Document(data) => data,
            _ => return None,
        };
        self.id(data.template_owner?)
    }

    /// Das Dokument eines Knotens, für einen unbekannten das der Seite.
    pub fn document_of(&self, node: NodeId) -> NodeId {
        self.node_document(node).unwrap_or_else(|| self.root())
    }

    /// Setzt das Dokument, in dem neue Knoten entstehen, und gibt das
    /// bisherige zurück. Ein Knoten, der kein Dokument ist, steht für sein
    /// Dokument.
    pub fn set_creation_document(&mut self, document: NodeId) -> NodeId {
        let document = self.document_of(document);
        let previous = self
            .id(self.creation_document)
            .unwrap_or_else(|| self.root());
        self.creation_document = document.index;
        previous
    }

    /// Führt `create` mit `document` als Dokument für neue Knoten aus
    /// ([`Document::set_creation_document`]) und setzt es danach zurück.
    pub fn in_document<R>(
        &mut self,
        document: NodeId,
        create: impl FnOnce(&mut Document) -> R,
    ) -> R {
        let previous = self.set_creation_document(document);
        let result = create(self);
        self.set_creation_document(previous);
        result
    }

    pub(crate) fn document_data(&self, node: NodeId) -> Option<&DocumentData> {
        let document = self.node_document(node)?;
        match self.payload(document)? {
            Payload::Document(data) => Some(data),
            _ => None,
        }
    }

    fn document_data_mut(&mut self, document: NodeId) -> Option<&mut DocumentData> {
        let slot = self.slot(document)?;
        match self.payload.get_mut(slot)? {
            Payload::Document(data) => Some(data),
            _ => None,
        }
    }

    /// Der *mode* des Dokuments von `node`.
    pub fn quirks_mode(&self, node: NodeId) -> QuirksMode {
        self.document_data(node)
            .map_or(QuirksMode::NoQuirks, |data| data.mode)
    }

    /// Setzt den *mode* des Dokuments `document`.
    pub fn set_quirks_mode(&mut self, document: NodeId, mode: QuirksMode) {
        if let Some(data) = self.document_data_mut(document) {
            data.mode = mode;
        }
    }

    /// Ob das Dokument von `node` ein HTML-Dokument ist (DOM: *type*
    /// „html“).
    pub fn is_html_document(&self, node: NodeId) -> bool {
        self.document_data(node).is_some_and(|data| data.html)
    }

    /// Setzt den *type* des Dokuments `document`.
    pub fn set_html_document(&mut self, document: NodeId, html: bool) {
        if let Some(data) = self.document_data_mut(document) {
            data.html = html;
        }
    }

    /// Der *content type* des Dokuments von `node`.
    pub fn content_type(&self, node: NodeId) -> ContentType {
        self.document_data(node)
            .map_or_else(ContentType::default, |data| data.content_type)
    }

    /// Setzt den *content type* des Dokuments `document`.
    pub fn set_content_type(&mut self, document: NodeId, content_type: ContentType) {
        if let Some(data) = self.document_data_mut(document) {
            data.content_type = content_type;
        }
    }

    /// Ob das Dokument von `node` deklarative Shadow Roots erlaubt (DOM:
    /// *allow declarative shadow roots*). Ein Parser, der in das Dokument
    /// baut, legt sie dann an.
    pub fn allows_declarative_shadow_roots(&self, node: NodeId) -> bool {
        self.document_data(node)
            .is_some_and(|data| data.allow_declarative_shadow_roots)
    }

    /// Setzt *allow declarative shadow roots* des Dokuments `document`:
    /// wahr für Dokumente einer Navigation, das erste eines
    /// Browsing-Kontexts und die von `parseHTMLUnsafe()`.
    pub fn set_allow_declarative_shadow_roots(&mut self, document: NodeId, allow: bool) {
        if let Some(data) = self.document_data_mut(document) {
            data.allow_declarative_shadow_roots = allow;
        }
    }

    /// Ob das Dokument `document` die Schnittstelle `XMLDocument` hat.
    pub fn is_xml_document_interface(&self, document: NodeId) -> bool {
        self.document_data(document)
            .is_some_and(|data| data.xml_document)
    }

    /// HTML: *appropriate template contents owner document*: für ein
    /// Dokument, das nicht selbst eins ist, sein *associated inert template
    /// document*, beim ersten Mal neu (ein `Document` vom selben *type*).
    pub(crate) fn template_contents_owner(&mut self, document: NodeId) -> NodeId {
        let document = self.document_of(document);
        let Some(data) = self.document_data(document).cloned() else {
            return document;
        };
        if data.inert {
            return document;
        }
        if let Some(inert) = data
            .inert_template_document
            .and_then(|index| self.id(index))
        {
            return inert;
        }
        let mut inert_data = DocumentData::new(data.html, ContentType::ApplicationXml, false);
        inert_data.inert = true;
        inert_data.template_owner = Some(document.index);
        let inert = self.push_document(inert_data);
        if let Some(data) = self.document_data_mut(document) {
            data.inert_template_document = Some(inert.index);
        }
        inert
    }

    /// *adopt* (DOM, Abschnitt 4.5): `node` verlässt seinen Elternknoten;
    /// gehört es zu einem anderen Dokument als `document`, bekommen es,
    /// seine Nachkommen und die Attr-Knoten ihrer Attribute `document` als
    /// Dokument. Die *adopting steps* eines `template` geben seinem Inhalt
    /// das Dokument für Template-Inhalte von `document`. Ein Dokument lässt
    /// sich nicht übernehmen (`NotSupportedError`).
    pub fn adopt(&mut self, node: NodeId, document: NodeId) -> Result<(), DomError> {
        if self.kind(node) == Some(NodeKind::Document) {
            return Err(DomError::NotSupported);
        }
        self.remove(node);
        self.adopt_detached(node, document);
        Ok(())
    }

    /// Schritt 3 von *adopt* für einen Knoten ohne Elternknoten.
    ///
    /// Shadow Trees ziehen mit ihrem Host um (*shadow-including inclusive
    /// descendants*). Ein Template-Inhalt ist kein Nachkomme und bekommt
    /// sein Dokument in den *adopting steps* des Templates, also gleich nach
    /// dem Template und vor dessen Nachfolgern; das bestimmt die Reihenfolge
    /// von `adoptedCallback`. Verschachtelte Inhalte kommen auf einen
    /// Arbeitsstapel statt in eine Rekursion, damit die Tiefe der
    /// Verschachtelung den Stapel nicht wachsen lässt.
    pub(crate) fn adopt_detached(&mut self, node: NodeId, document: NodeId) {
        let document = self.document_of(document);
        let mut stack = Vec::new();
        self.begin_adoption(&mut stack, node, document);
        while let Some(adoption) = stack.last_mut() {
            let Some(descendant) = adoption.next else {
                stack.pop();
                continue;
            };
            let (document, old_document) = (adoption.document, adoption.old_document);
            adoption.next = self.following_shadow_including(descendant, adoption.root);
            self.visit(1);
            self.set_owner(descendant, document);
            let attrs: Vec<NodeId> = self.attr_nodes_of(descendant).collect();
            for attr in attrs {
                self.set_owner(attr, document);
            }
            if let Some(old_document) = old_document {
                self.note_adopted_custom_element(descendant, old_document, document);
            }
            // Die *adopting steps* eines `template` übernehmen seinen Inhalt.
            if let Some(contents) = self.template_contents(descendant) {
                let owner = self.template_contents_owner(document);
                self.begin_adoption(&mut stack, contents, owner);
            }
        }
    }

    /// Legt das Übernehmen von `root` nach `document` auf den Stapel, wenn
    /// `root` noch zu einem anderen Dokument gehört.
    fn begin_adoption(&mut self, stack: &mut Vec<Adoption>, root: NodeId, document: NodeId) {
        if self.node_document(root) == Some(document) {
            return;
        }
        // Sammlungen unter `root` fragen je nach Dokument anders.
        self.tree_version = self.tree_version.wrapping_add(1);
        // `adoptedCallback` bekommt das alte Dokument.
        let old_document = self
            .watch_custom_elements
            .then(|| self.node_document(root))
            .flatten();
        stack.push(Adoption {
            root,
            document,
            old_document,
            next: Some(root),
        });
    }

    fn set_owner(&mut self, node: NodeId, document: NodeId) {
        if let Some(slot) = self.slot(node)
            && let Some(owner) = self.owner.get_mut(slot)
        {
            *owner = document.index;
        }
    }
}

/// Ein Baum, den [`Document::adopt_detached`] gerade übernimmt: seine
/// Wurzel, das neue und (nur mit Custom Elements) das alte Dokument und der
/// nächste Knoten in *shadow-including tree order*.
struct Adoption {
    root: NodeId,
    document: NodeId,
    old_document: Option<NodeId>,
    next: Option<NodeId>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Namespace;
    use mb_base::DomString;

    fn element(document: &mut Document, name: &str) -> NodeId {
        document.create_element(Some(Namespace::Html), DomString::from(name), Vec::new())
    }

    #[test]
    fn new_nodes_belong_to_the_creation_document() {
        let mut document = Document::new();
        let root = document.root();
        let other = document.create_document(false, ContentType::ApplicationXml, true);
        assert_eq!(document.node_document(root), Some(root));
        assert_eq!(document.node_document(other), Some(other));
        let main = element(&mut document, "p");
        let foreign = document.in_document(other, |document| element(document, "p"));
        assert_eq!(document.node_document(main), Some(root));
        assert_eq!(document.node_document(foreign), Some(other));
        // Danach entsteht wieder im Dokument der Seite.
        let after = document.create_text(DomString::from("x"));
        assert_eq!(document.node_document(after), Some(root));
        assert!(document.is_html_document(main));
        assert!(!document.is_html_document(foreign));
        assert!(document.is_xml_document_interface(other));
        assert_eq!(document.content_type(foreign), ContentType::ApplicationXml);
    }

    #[test]
    fn inserting_adopts_the_subtree_and_its_attributes() {
        let mut document = Document::new();
        let root = document.root();
        let other = document.create_document(true, ContentType::TextHtml, false);
        let html = document.in_document(other, |document| element(document, "html"));
        document.append(other, html).unwrap();
        let div = element(&mut document, "div");
        let span = document.create_element(
            Some(Namespace::Html),
            DomString::from("span"),
            vec![crate::Attribute::new(
                DomString::from("id"),
                DomString::from("a"),
            )],
        );
        document.append(div, span).unwrap();
        let attr = document.attribute_node(span, 0).unwrap();
        assert_eq!(document.node_document(attr), Some(root));
        document.append(html, div).unwrap();
        for node in [div, span, attr] {
            assert_eq!(document.node_document(node), Some(other));
        }
        assert!(document.is_connected(span));
        // Zurück ins Dokument der Seite.
        document.adopt(div, root).unwrap();
        assert_eq!(document.parent(div), None);
        assert_eq!(document.node_document(span), Some(root));
        assert_eq!(document.adopt(other, root), Err(DomError::NotSupported));
    }

    #[test]
    fn nodes_remember_where_they_were_created() {
        let mut document = Document::new();
        let root = document.root();
        let other = document.create_html_document(None);
        let div = document.in_document(other, |document| element(document, "div"));
        let p = document.in_document(other, |document| element(document, "p"));
        document.append(div, p).unwrap();
        document.adopt(div, root).unwrap();
        assert_eq!(document.node_document(p), Some(root));
        assert_eq!(document.created_in(p), Some(other));
        assert_eq!(document.created_in(div), Some(other));
        assert_eq!(document.created_in(other), Some(other));
        assert_eq!(document.created_in(root), Some(root));
        // Ein Template-Inhalt entsteht im Dokument für Template-Inhalte, das
        // weiß, für welches Dokument es da ist.
        let template = document.in_document(other, |document| element(document, "template"));
        let contents = document.template_contents(template).expect("Inhalt");
        let inert = document.created_in(contents).expect("Dokument");
        assert_ne!(inert, other);
        assert_eq!(document.template_owner(inert), Some(other));
        assert_eq!(document.template_owner(other), None);
    }

    #[test]
    fn a_blank_document_has_html_head_and_body() {
        let mut document = Document::new();
        let blank = document.create_blank_document();
        assert_eq!(document.quirks_mode(blank), QuirksMode::Quirks);
        assert!(document.is_html_document(blank));
        assert_eq!(document.content_type(blank), ContentType::TextHtml);
        let html = document.first_child(blank).expect("html");
        assert_eq!(document.children(blank).count(), 1);
        let names: Vec<String> = document
            .children(html)
            .map(|child| {
                document
                    .element(child)
                    .expect("Element")
                    .local_name
                    .to_string_lossy()
            })
            .collect();
        assert_eq!(names, ["head", "body"]);
        assert_eq!(document.node_document(html), Some(blank));
        assert!(document.is_connected(html));
    }

    #[test]
    fn template_contents_live_in_the_inert_template_document() {
        let mut document = Document::new();
        let root = document.root();
        let template = element(&mut document, "template");
        let contents = document.template_contents(template).unwrap();
        let inert = document.node_document(contents).unwrap();
        assert_ne!(inert, root);
        assert!(document.is_html_document(contents));
        // Jedes Template eines Dokuments nimmt dasselbe, und dessen
        // Templates auch.
        let second = element(&mut document, "template");
        assert_eq!(
            document.node_document(document.template_contents(second).unwrap()),
            Some(inert)
        );
        let nested = document.in_document(inert, |document| element(document, "template"));
        assert_eq!(
            document.node_document(document.template_contents(nested).unwrap()),
            Some(inert)
        );
        // Mit dem Template zieht der Inhalt um.
        let other = document.create_document(false, ContentType::ApplicationXml, true);
        document.adopt(template, other).unwrap();
        let moved = document.node_document(contents).unwrap();
        assert_ne!(moved, inert);
        assert_ne!(moved, other);
        assert!(!document.is_html_document(contents));
    }

    #[test]
    fn deeply_nested_template_contents_move_without_recursion() {
        // So tief, dass eine Rekursion je Ebene den Stapel des Testthreads
        // sprengen würde.
        const DEPTH: usize = 100_000;
        let mut document = Document::new();
        let outer = element(&mut document, "template");
        let outer_contents = document.template_contents(outer).unwrap();
        let inert = document.node_document(outer_contents).unwrap();
        // Von innen nach außen gebaut, damit kein Einfügen die ganze Kette
        // der Vorfahren abläuft.
        let template = document.in_document(inert, |document| element(document, "template"));
        let innermost = document.template_contents(template).unwrap();
        let mut nested = template;
        for _ in 1..DEPTH {
            let wrapper = document.in_document(inert, |document| element(document, "template"));
            let contents = document.template_contents(wrapper).unwrap();
            document.append(contents, nested).unwrap();
            nested = wrapper;
        }
        document.append(outer_contents, nested).unwrap();
        let other = document.create_document(false, ContentType::ApplicationXml, true);
        document.adopt(outer, other).unwrap();
        let moved = document.node_document(innermost).unwrap();
        assert_eq!(
            document.node_document(document.template_contents(outer).unwrap()),
            Some(moved)
        );
        assert_ne!(moved, other);
        assert!(!document.is_html_document(innermost));
    }

    #[test]
    fn a_cloned_document_owns_the_cloned_tree() {
        let mut document = Document::new();
        let root = document.root();
        let html = element(&mut document, "html");
        document.append(root, html).unwrap();
        let template = element(&mut document, "template");
        document.append(html, template).unwrap();
        let contents = document.template_contents(template).unwrap();
        let p = element(&mut document, "p");
        document.append(contents, p).unwrap();
        document.set_quirks_mode(root, QuirksMode::Quirks);
        let copy = document.clone_node(root, true).unwrap();
        assert_eq!(document.node_document(copy), Some(copy));
        assert_eq!(document.quirks_mode(copy), QuirksMode::Quirks);
        assert!(document.is_html_document(copy));
        assert_eq!(document.content_type(copy), ContentType::TextHtml);
        let html_copy = document.first_child(copy).unwrap();
        assert_eq!(document.node_document(html_copy), Some(copy));
        assert!(document.is_connected(html_copy));
        let template_copy = document.first_child(html_copy).unwrap();
        let contents_copy = document.template_contents(template_copy).unwrap();
        let inert = document.node_document(contents_copy).unwrap();
        assert_ne!(inert, document.node_document(contents).unwrap());
        assert_eq!(
            document
                .first_child(contents_copy)
                .and_then(|p| document.node_document(p)),
            Some(inert)
        );
        // `importNode`: die Kopie gehört zum Ziel.
        let other = document.create_document(false, ContentType::ApplicationXml, false);
        let imported = document.clone_node_into(html, true, other).unwrap();
        assert_eq!(document.node_document(imported), Some(other));
        assert_eq!(document.parent(imported), None);
    }

    #[test]
    fn declarative_shadow_roots_are_allowed_where_pages_load() {
        let mut document = Document::new();
        let root = document.root();
        // Das Dokument der Seite und das erste eines Browsing-Kontexts.
        assert!(document.allows_declarative_shadow_roots(root));
        let blank = document.create_blank_document();
        assert!(document.allows_declarative_shadow_roots(blank));
        // Neue Dokumente aus Skripten nicht, ihre Knoten fragen ihr Dokument.
        let other = document.create_html_document(None);
        assert!(!document.allows_declarative_shadow_roots(other));
        let body = document.body(other).unwrap();
        assert!(!document.allows_declarative_shadow_roots(body));
        document.set_allow_declarative_shadow_roots(other, true);
        assert!(document.allows_declarative_shadow_roots(body));
        // Eine Kopie übernimmt die Einstellung.
        let copy = document.clone_node(other, false).unwrap();
        assert!(document.allows_declarative_shadow_roots(copy));
        let xml = document.create_document(false, ContentType::ApplicationXml, false);
        let copy = document.clone_node(xml, false).unwrap();
        assert!(!document.allows_declarative_shadow_roots(copy));
    }

    #[test]
    fn create_html_document_builds_the_skeleton() {
        let mut document = Document::new();
        let created = document.create_html_document(Some(DomString::from("T")));
        assert!(document.is_html_document(created));
        assert_eq!(document.content_type(created), ContentType::TextHtml);
        let doctype = document.first_child(created).unwrap();
        assert_eq!(document.kind(doctype), Some(NodeKind::DocumentType));
        let html = document.document_element(created).unwrap();
        assert_eq!(document.node_document(html), Some(created));
        let head = document.head(created).unwrap();
        let body = document.body(created).unwrap();
        assert_eq!(document.parent(head), Some(html));
        assert_eq!(document.parent(body), Some(html));
        assert_eq!(document.title(created), DomString::from("T"));
        // Ohne Titel kein `title`, mit leerem eins mit leerem Text.
        let untitled = document.create_html_document(None);
        assert_eq!(document.title_target(untitled), None);
        let empty = document.create_html_document(Some(DomString::new()));
        assert!(document.title_target(empty).is_some());
        // Das Dokument der Seite bleibt, wie es war.
        assert_eq!(document.first_child(document.root()), None);
    }
}
