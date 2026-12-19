//! Die Attribute eines Elements (DOM Standard, Abschnitt 4.9.2): suchen
//! nach Name oder nach Namensraum und lokalem Namen, ändern, anhängen und
//! entfernen, jeweils mit *handle attribute changes*.
//!
//! Die Suche geht die Liste der Attribute entlang und meldet ihre Arbeit an
//! `work` wie die Zählungen in `node_api.rs` ([`Tally`]): ein Attribut wie ein Knoten,
//! ein Vergleich gleich langer Namen nach seiner Länge. Die Methoden von
//! `Element` setzen sich daraus zusammen (in mb-web); Mutation Records,
//! Custom Elements und Trusted Types gibt es noch nicht, also auch nicht
//! deren Schritte.

#![forbid(unsafe_code)]

use mb_base::DomString;

use crate::node_api::{Tally, UNITS_PER_NODE};
use crate::{Attr, Attribute, Change, Document, Namespace, NodeId, Payload};

/// Die Länge des *qualified name* eines Attributs.
fn qualified_len(attribute: &Attribute) -> usize {
    match &attribute.prefix {
        Some(prefix) => prefix
            .len()
            .saturating_add(1)
            .saturating_add(attribute.local_name.len()),
        None => attribute.local_name.len(),
    }
}

/// Ob ein Attribut den *qualified name* `name` hat.
fn has_qualified_name(attribute: &Attribute, name: &DomString) -> bool {
    match &attribute.prefix {
        Some(prefix) => prefix
            .code_units()
            .chain(std::iter::once(0x3A))
            .chain(attribute.local_name.code_units())
            .eq(name.code_units()),
        None => attribute.local_name == *name,
    }
}

/// So viele Codeeinheiten zählt ein Attribut über Präfix, Namen und Wert
/// hinaus, wenn Skripte es anlegen oder kopieren (gegen `DOM_BYTES` in
/// mb-web): Ohne das kosteten viele kurze Attribute fast nichts, obwohl
/// jedes einen Eintrag mit drei Zeichenketten belegt. Festgelegt von diesem
/// Browser.
pub const ATTRIBUTE_UNITS: usize = 32;

/// Wie viele Codeeinheiten ein Attribut belegt: Präfix, lokaler Name und
/// Wert, wie [`Document::measure_node`] sie zählt.
pub fn attribute_units(attribute: &Attribute) -> usize {
    attribute
        .prefix
        .as_ref()
        .map_or(0, DomString::len)
        .saturating_add(attribute.local_name.len())
        .saturating_add(attribute.value.len())
}

impl Document {
    /// Wie oft sich die Attribute von `node` geändert haben
    /// (*handle attribute changes*); 0, solange sie noch so sind wie beim
    /// Anlegen des Elements. Wer etwas aus den Attributen ableitet, etwa der
    /// HTML-Parser die Menge ihrer Namen, sieht daran, ob es noch gilt.
    pub fn attribute_version(&self, node: NodeId) -> u64 {
        self.attribute_versions.get(&node).copied().unwrap_or(0)
    }

    /// Die Attribute eines Elements, leer für andere Knoten.
    pub fn attributes(&self, node: NodeId) -> &[Attribute] {
        self.element(node)
            .map_or(&[], |element| element.attributes.as_slice())
    }

    /// Der Name, nach dem *get an attribute by name* sucht: für ein
    /// Element aus HTML in einem HTML-Dokument in ASCII-Kleinbuchstaben.
    /// So legen auch `setAttribute` und `toggleAttribute` ein neues
    /// Attribut an.
    pub fn attribute_lookup_name(&self, node: NodeId, qualified_name: &DomString) -> DomString {
        let html = self
            .element(node)
            .is_some_and(|element| element.namespace == Some(Namespace::Html));
        if html && self.is_html_document(node) {
            qualified_name.to_ascii_lowercase()
        } else {
            qualified_name.clone()
        }
    }

    /// *get an attribute by name* (DOM §4.9.2) für einen Namen, der schon
    /// durch [`Document::attribute_lookup_name`] ging: die Stelle des
    /// ersten Attributs mit diesem *qualified name*. `None`, wenn `work`
    /// die Arbeit verweigert.
    pub fn find_attribute_by_name(
        &self,
        node: NodeId,
        name: &DomString,
        work: &mut dyn FnMut(usize) -> bool,
    ) -> Option<Option<usize>> {
        let mut tally = Tally::new(work);
        let mut found = None;
        for (index, attribute) in self.attributes(node).iter().enumerate() {
            tally.visit()?;
            if qualified_len(attribute) == name.len() {
                tally.add(name.len() / UNITS_PER_NODE)?;
                if has_qualified_name(attribute, name) {
                    found = Some(index);
                    break;
                }
            }
        }
        tally.flush()?;
        Some(found)
    }

    /// *get an attribute by namespace and local name* (DOM §4.9.2): Ein
    /// leerer Namensraum ist keiner. `None`, wenn `work` die Arbeit
    /// verweigert.
    pub fn find_attribute_by_namespace(
        &self,
        node: NodeId,
        namespace: Option<&DomString>,
        local_name: &DomString,
        work: &mut dyn FnMut(usize) -> bool,
    ) -> Option<Option<usize>> {
        let namespace = namespace.filter(|namespace| !namespace.is_empty());
        let mut tally = Tally::new(work);
        let mut found = None;
        for (index, attribute) in self.attributes(node).iter().enumerate() {
            tally.visit()?;
            if attribute.local_name.len() != local_name.len() {
                continue;
            }
            let url = attribute
                .namespace
                .and_then(|namespace| self.namespace_url(namespace));
            let same_namespace = match (url, namespace) {
                (None, None) => true,
                (Some(url), Some(namespace)) => {
                    tally.add(namespace.len() / UNITS_PER_NODE)?;
                    url.encode_utf16().eq(namespace.code_units())
                }
                _ => false,
            };
            tally.add(local_name.len() / UNITS_PER_NODE)?;
            if same_namespace && attribute.local_name == *local_name {
                found = Some(index);
                break;
            }
        }
        tally.flush()?;
        Some(found)
    }

    /// *change an attribute* (DOM §4.9.2): Das Attribut an der Stelle
    /// `index` bekommt `value`. Gibt den alten Wert zurück, `None` ohne
    /// ein solches Attribut.
    pub fn change_attribute(
        &mut self,
        node: NodeId,
        index: usize,
        value: DomString,
    ) -> Option<DomString> {
        let reported = self.reports_custom_callbacks(node).then(|| value.clone());
        let slot = self.slot(node)?;
        let Some(Payload::Element(element)) = self.payload.get_mut(slot) else {
            return None;
        };
        let attribute = element.attributes.get_mut(index)?;
        let old = std::mem::replace(&mut attribute.value, value);
        let (namespace, local_name) = (attribute.namespace, attribute.local_name.clone());
        if let Some(value) = reported {
            self.note_attribute_change(
                node,
                namespace,
                local_name.clone(),
                Some(old.clone()),
                Some(value),
            );
        }
        self.handle_attribute_changes(node, namespace, &local_name, true, true);
        Some(old)
    }

    /// *remove an attribute* (DOM §4.9.2): Das Attribut an der Stelle
    /// `index` fällt weg und kommt zurück. Sein Attr-Knoten, wenn es einen
    /// gibt, hängt danach an keinem Element und behält den Wert.
    pub fn remove_attribute_at(&mut self, node: NodeId, index: usize) -> Option<Attribute> {
        let slot = self.slot(node)?;
        let Some(Payload::Element(element)) = self.payload.get_mut(slot) else {
            return None;
        };
        if index >= element.attributes.len() {
            return None;
        }
        let attribute = element.attributes.remove(index);
        self.detach_attr_node(node, &attribute);
        if self.reports_custom_callbacks(node) {
            self.note_attribute_change(
                node,
                attribute.namespace,
                attribute.local_name.clone(),
                Some(attribute.value.clone()),
                None,
            );
        }
        self.handle_attribute_changes(
            node,
            attribute.namespace,
            &attribute.local_name,
            true,
            false,
        );
        Some(attribute)
    }

    // Attr-Knoten

    /// Ein Attr ohne Element (`createAttribute`, `createAttributeNS`).
    pub fn create_attr(
        &mut self,
        namespace: Option<Namespace>,
        prefix: Option<DomString>,
        local_name: DomString,
        value: DomString,
    ) -> NodeId {
        self.push(Payload::Attr(Attr {
            namespace,
            prefix,
            local_name,
            value,
            element: None,
        }))
    }

    /// Der Attr-Knoten, wenn `node` einer ist.
    pub fn attr(&self, node: NodeId) -> Option<&Attr> {
        match self.payload(node)? {
            Payload::Attr(attr) => Some(attr),
            _ => None,
        }
    }

    /// Der Wert eines Attr: an einem Element der dortige, sonst sein
    /// eigener.
    pub fn attr_value(&self, node: NodeId) -> Option<&DomString> {
        let attr = self.attr(node)?;
        match self.attr_index(node) {
            Some((element, index)) => self
                .attributes(element)
                .get(index)
                .map(|attribute| &attribute.value),
            None => Some(&attr.value),
        }
    }

    /// Element und Stelle des Attributs, zu dem ein Attr gehört; `None`
    /// ohne Element.
    pub fn attr_index(&self, node: NodeId) -> Option<(NodeId, usize)> {
        let attr = self.attr(node)?;
        let element = attr.element?;
        let index = self.attributes(element).iter().position(|attribute| {
            attribute.namespace == attr.namespace && attribute.local_name == attr.local_name
        })?;
        Some((element, index))
    }

    /// Der Attr-Knoten des Attributs an der Stelle `index`. Beim ersten
    /// Mal entsteht er; danach ist es immer derselbe, bis das Attribut das
    /// Element verlässt. Hat ein Element zwei Attribute mit gleichem
    /// Namensraum und Namen (das legt nur ein Parser an, der Duplikate
    /// nicht verwirft), teilen sie sich den Knoten des ersten.
    pub fn attribute_node(&mut self, element: NodeId, index: usize) -> Option<NodeId> {
        let attribute = self.attributes(element).get(index)?;
        let key = (element, attribute.namespace, attribute.local_name.clone());
        if let Some(&node) = self.attr_nodes.get(&key) {
            return Some(node);
        }
        let attr = Payload::Attr(Attr {
            namespace: attribute.namespace,
            prefix: attribute.prefix.clone(),
            local_name: attribute.local_name.clone(),
            value: DomString::new(),
            element: Some(element),
        });
        let document = self.document_of(element);
        let node = self.in_document(document, |store| store.push(attr));
        self.attr_nodes.insert(key, node);
        Some(node)
    }

    /// Die Attr-Knoten, die es zu den Attributen von `element` gibt.
    pub(crate) fn attr_nodes_of(&self, element: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        self.attr_nodes
            .range((element, None, DomString::new())..)
            .take_while(move |((owner, _, _), _)| *owner == element)
            .map(|(_, &node)| node)
    }

    /// Ob das Attribut an der Stelle `index` einen Attr-Knoten hat. Der
    /// behält den Wert, wenn das Attribut das Element verlässt
    /// ([`Document::remove_attribute_at`], [`Document::replace_attribute_at`]).
    pub fn attribute_has_node(&self, element: NodeId, index: usize) -> bool {
        self.attributes(element)
            .get(index)
            .is_some_and(|attribute| {
                let key = (element, attribute.namespace, attribute.local_name.clone());
                self.attr_nodes.contains_key(&key)
            })
    }

    /// Setzt den Wert eines Attr ohne Element (*set an existing attribute
    /// value*, Schritt 1). An einem Element ändert sich der Wert über
    /// [`Document::change_attribute`].
    pub fn set_detached_attr_value(&mut self, node: NodeId, value: DomString) {
        if let Some(slot) = self.slot(node)
            && let Some(Payload::Attr(attr)) = self.payload.get_mut(slot)
            && attr.element.is_none()
        {
            attr.value = value;
        }
    }

    /// *append an attribute* (DOM §4.9.2) mit einem Attr ohne Element: Er
    /// gehört danach zum Element. `false`, wenn er schon an einem hängt.
    pub fn append_attr(&mut self, element: NodeId, node: NodeId) -> bool {
        let Some(attribute) = self.detached_attribute(node) else {
            return false;
        };
        self.link_attr(element, node, &attribute);
        self.append_attribute(element, attribute);
        true
    }

    /// *replace an attribute* (DOM §4.9.2): Ein Attr ohne Element tritt an
    /// die Stelle `index`; der Knoten des alten Attributs, wenn es einen
    /// gibt, hängt danach an keinem Element und behält den alten Wert.
    /// `false`, wenn der neue Attr schon an einem Element hängt.
    pub fn replace_attribute_at(&mut self, element: NodeId, index: usize, node: NodeId) -> bool {
        let Some(attribute) = self.detached_attribute(node) else {
            return false;
        };
        let Some(slot) = self.slot(element) else {
            return false;
        };
        let Some(Payload::Element(data)) = self.payload.get_mut(slot) else {
            return false;
        };
        let Some(old) = data.attributes.get_mut(index) else {
            return false;
        };
        let old = std::mem::replace(old, attribute.clone());
        self.detach_attr_node(element, &old);
        self.link_attr(element, node, &attribute);
        if self.reports_custom_callbacks(element) {
            self.note_attribute_change(
                element,
                attribute.namespace,
                attribute.local_name.clone(),
                Some(old.value.clone()),
                Some(attribute.value.clone()),
            );
        }
        self.handle_attribute_changes(
            element,
            attribute.namespace,
            &attribute.local_name,
            true,
            true,
        );
        true
    }

    /// Das Attribut, das ein Attr ohne Element darstellt.
    fn detached_attribute(&self, node: NodeId) -> Option<Attribute> {
        let attr = self.attr(node).filter(|attr| attr.element.is_none())?;
        Some(Attribute {
            namespace: attr.namespace,
            prefix: attr.prefix.clone(),
            local_name: attr.local_name.clone(),
            value: attr.value.clone(),
        })
    }

    /// Hängt einen Attr an `element`; sein eigener Wert gilt dann nicht
    /// mehr, und er bekommt das Dokument des Elements (*append an
    /// attribute* und *replace an attribute*, je Schritt 3).
    fn link_attr(&mut self, element: NodeId, node: NodeId, attribute: &Attribute) {
        if let Some(slot) = self.slot(node)
            && let Some(Payload::Attr(attr)) = self.payload.get_mut(slot)
        {
            attr.element = Some(element);
            attr.value = DomString::new();
        }
        let document = self.document_of(element);
        self.adopt_detached(node, document);
        let key = (element, attribute.namespace, attribute.local_name.clone());
        self.attr_nodes.insert(key, node);
    }

    /// Löst den Attr-Knoten eines Attributs, das `element` verlässt: Er
    /// behält den Wert und hängt an keinem Element mehr.
    fn detach_attr_node(&mut self, element: NodeId, attribute: &Attribute) {
        let key = (element, attribute.namespace, attribute.local_name.clone());
        let Some(node) = self.attr_nodes.remove(&key) else {
            return;
        };
        if let Some(slot) = self.slot(node)
            && let Some(Payload::Attr(attr)) = self.payload.get_mut(slot)
        {
            attr.element = None;
            attr.value = attribute.value.clone();
        }
    }

    /// *handle attribute changes* (DOM §4.9.2), soweit es ihn hier gibt:
    /// ein Eintrag im Journal, eine neue Version des Baums für die
    /// Sammlungen und die *attribute change steps* aus HTML, die nur
    /// Attribute ohne Namensraum betreffen. `was_present` und `is_present`
    /// sagen, ob der alte und der neue Wert nicht *null* sind.
    pub(crate) fn handle_attribute_changes(
        &mut self,
        node: NodeId,
        namespace: Option<Namespace>,
        local_name: &DomString,
        was_present: bool,
        is_present: bool,
    ) {
        if self.journal.last() != Some(&Change::Attributes(node)) {
            self.journal.push(Change::Attributes(node));
        }
        self.tree_version = self.tree_version.wrapping_add(1);
        let version = self.attribute_versions.entry(node).or_insert(0);
        *version = version.wrapping_add(1);
        if namespace.is_none() {
            self.attribute_changed(node, local_name, was_present, is_present);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn free(_: usize) -> bool {
        true
    }

    fn string(text: &str) -> DomString {
        DomString::from(text)
    }

    #[test]
    fn attributes_are_found_changed_and_removed() {
        let mut document = Document::new();
        document.set_html_document(document.root(), true);
        let svg = document.intern_namespace("http://www.w3.org/2000/svg");
        let xlink = document.intern_namespace("http://www.w3.org/1999/xlink");
        let div = document.create_element_ns(
            Some(Namespace::Html),
            None,
            string("div"),
            vec![Attribute::new(string("id"), string("a"))],
        );
        let path = document.create_element_ns(Some(svg), None, string("path"), Vec::new());
        document.append_attribute(
            path,
            Attribute {
                namespace: Some(xlink),
                prefix: Some(string("xlink")),
                local_name: string("href"),
                value: string("#x"),
            },
        );
        document.append_attribute(path, Attribute::new(string("viewBox"), string("0 0 1 1")));

        // Nach Namen: in HTML klein, sonst genau.
        let name = document.attribute_lookup_name(div, &string("ID"));
        assert_eq!(name, string("id"));
        assert_eq!(
            document.find_attribute_by_name(div, &name, &mut free),
            Some(Some(0))
        );
        let name = document.attribute_lookup_name(path, &string("viewbox"));
        assert_eq!(
            document.find_attribute_by_name(path, &name, &mut free),
            Some(None)
        );
        let name = document.attribute_lookup_name(path, &string("xlink:href"));
        assert_eq!(
            document.find_attribute_by_name(path, &name, &mut free),
            Some(Some(0))
        );

        // Nach Namensraum: der leere ist keiner, ein unbekannter findet nichts.
        let found = |document: &Document, namespace: Option<&str>, local: &str| {
            let namespace = namespace.map(string);
            document
                .find_attribute_by_namespace(path, namespace.as_ref(), &string(local), &mut free)
                .flatten()
        };
        assert_eq!(
            found(&document, Some("http://www.w3.org/1999/xlink"), "href"),
            Some(0)
        );
        assert_eq!(found(&document, None, "href"), None);
        assert_eq!(found(&document, Some(""), "viewBox"), Some(1));
        assert_eq!(found(&document, Some("urn:x"), "href"), None);

        // Ändern und Entfernen schreiben ins Journal und zählen die Version hoch.
        let version = document.tree_version();
        document.take_changes();
        assert_eq!(
            document.change_attribute(div, 0, string("b")),
            Some(string("a"))
        );
        assert_eq!(
            document.element(div).and_then(|e| e.attribute("id")),
            Some(&string("b"))
        );
        assert_eq!(document.change_attribute(div, 1, string("c")), None);
        let removed = document.remove_attribute_at(path, 0);
        assert_eq!(
            removed.map(|attribute| attribute.local_name),
            Some(string("href"))
        );
        assert_eq!(document.remove_attribute_at(path, 5), None);
        assert_eq!(document.attributes(path).len(), 1);
        assert_eq!(document.attributes(document.root()), &[]);
        assert_eq!(
            document.take_changes(),
            vec![Change::Attributes(div), Change::Attributes(path)]
        );
        assert_ne!(document.tree_version(), version);
    }

    #[test]
    fn attr_nodes_follow_their_attributes() {
        let mut document = Document::new();
        let div = document.create_element(
            Some(Namespace::Html),
            string("div"),
            vec![
                Attribute::new(string("a"), string("1")),
                Attribute::new(string("b"), string("2")),
            ],
        );
        // Derselbe Knoten bei jeder Frage; er liest den Wert am Element.
        assert!(!document.attribute_has_node(div, 0));
        let a = document.attribute_node(div, 0).expect("Attr");
        assert_eq!(document.attribute_node(div, 0), Some(a));
        assert!(document.attribute_has_node(div, 0));
        assert!(!document.attribute_has_node(div, 1));
        assert!(!document.attribute_has_node(div, 5));
        assert_eq!(document.kind(a), Some(crate::NodeKind::Attribute));
        assert_eq!(document.attr_index(a), Some((div, 0)));
        document.change_attribute(div, 0, string("neu"));
        assert_eq!(document.attr_value(a), Some(&string("neu")));
        assert_eq!(document.text_content(a), Some(string("neu")));
        assert_eq!(document.attribute_node(div, 5), None);
        // Entfernt behält er den Wert, ohne Element; ein neues Attribut
        // gleichen Namens bekommt einen neuen Knoten.
        let b = document.attribute_node(div, 1).expect("Attr");
        document.remove_attribute_at(div, 0);
        assert_eq!(document.attr(a).and_then(Attr::element), None);
        assert_eq!(document.attr_value(a), Some(&string("neu")));
        assert_eq!(document.attr_index(b), Some((div, 0)));
        document.append_attribute(div, Attribute::new(string("a"), string("3")));
        assert_ne!(document.attribute_node(div, 1), Some(a));
        // Ein Attr ohne Element ändert seinen eigenen Wert und ersetzt ein
        // Attribut; der ersetzte Knoten behält den alten Wert.
        let c = document.create_attr(None, None, string("b"), string("x"));
        document.set_detached_attr_value(c, string("y"));
        assert!(document.replace_attribute_at(div, 0, c));
        assert_eq!(document.attr_index(c), Some((div, 0)));
        assert_eq!(
            document.element(div).and_then(|e| e.attribute("b")),
            Some(&string("y"))
        );
        assert_eq!(document.attr(b).and_then(Attr::element), None);
        assert_eq!(document.attr_value(b), Some(&string("2")));
        assert!(!document.replace_attribute_at(div, 0, c));
        // Anhängen geht nur ohne Element.
        let span = document.create_element(Some(Namespace::Html), string("span"), Vec::new());
        assert!(document.append_attr(span, b));
        assert_eq!(document.attr_index(b), Some((span, 0)));
        assert_eq!(document.attribute_node(span, 0), Some(b));
        assert_eq!(
            document.element(span).and_then(|e| e.attribute("b")),
            Some(&string("2"))
        );
        assert!(!document.append_attr(span, c));
        // Eine Kopie hängt an keinem Element und hat den Wert.
        let copy = document.clone_node(c, false).expect("Kopie");
        assert_eq!(document.attr(copy).and_then(Attr::element), None);
        assert_eq!(document.attr_value(copy), Some(&string("y")));
        assert_eq!(document.is_equal_node(copy, c, &mut free), Some(true));
        document.set_detached_attr_value(copy, string("z"));
        assert_eq!(document.is_equal_node(copy, c, &mut free), Some(false));
        // Einfügen lässt sich ein Attr nirgends.
        assert!(document.append(div, copy).is_err());
    }

    #[test]
    fn attr_nodes_have_a_position() {
        let mut document = Document::new();
        let root = document.root();
        let html = document.create_element(Some(Namespace::Html), string("html"), Vec::new());
        let p = document.create_element(
            Some(Namespace::Html),
            string("p"),
            vec![
                Attribute::new(string("x"), string("1")),
                Attribute::new(string("y"), string("2")),
            ],
        );
        document.append(root, html).expect("einfügen");
        document.append(html, p).expect("einfügen");
        let x = document.attribute_node(p, 0).expect("Attr");
        let y = document.attribute_node(p, 1).expect("Attr");
        let position = |document: &Document, a, b| {
            document
                .compare_document_position(a, b, &mut free)
                .expect("Position")
        };
        // Zwei Attr desselben Elements nach ihrer Liste.
        assert_eq!(position(&document, x, y), 0x20 | 0x04);
        assert_eq!(position(&document, y, x), 0x20 | 0x02);
        // Element und sein Attr.
        assert_eq!(position(&document, p, x), 0x10 | 0x04);
        assert_eq!(position(&document, x, p), 0x08 | 0x02);
        // Ein Attr am Vorfahren steht davor, enthält aber nichts.
        let z = {
            document.append_attribute(html, Attribute::new(string("z"), string("3")));
            document.attribute_node(html, 0).expect("Attr")
        };
        assert_eq!(position(&document, p, z), 0x02);
        assert_eq!(position(&document, z, p), 0x04);
        assert_eq!(position(&document, x, z), 0x02);
        // Ohne Element getrennt, aber immer gleich herum.
        let loose = document.create_attr(None, None, string("w"), DomString::new());
        let there = position(&document, loose, x);
        assert_eq!(there & 0x21, 0x21);
        assert_eq!(position(&document, x, loose) & 0x06, 0x06 - (there & 0x06));
    }

    #[test]
    fn searching_attributes_reports_its_work() {
        let mut document = Document::new();
        let element = document.create_element(None, string("p"), Vec::new());
        for index in 0..200 {
            document.append_attribute(
                element,
                Attribute::new(string(&format!("a{index:03}")), DomString::new()),
            );
        }
        let mut counted = 0;
        let mut count = |work: usize| {
            counted += work;
            true
        };
        let name = string("a199");
        assert_eq!(
            document.find_attribute_by_name(element, &name, &mut count),
            Some(Some(199))
        );
        assert_eq!(counted, 200);
        // Verweigerte Arbeit beendet die Suche.
        let mut refuse = |_: usize| false;
        assert_eq!(
            document.find_attribute_by_name(element, &name, &mut refuse),
            None
        );
        assert_eq!(
            document.find_attribute_by_namespace(element, None, &name, &mut refuse),
            None
        );
    }

    #[test]
    fn attribute_versions_count_changes_per_element() {
        let mut document = Document::new();
        let element = |document: &mut Document| {
            document.create_element(
                Some(Namespace::Html),
                string("body"),
                vec![Attribute::new(string("a"), string("1"))],
            )
        };
        let (body, other) = (element(&mut document), element(&mut document));
        // Angelegt mit Attributen ist noch nichts geändert.
        assert_eq!(document.attribute_version(body), 0);
        document.append_new_attribute(body, Attribute::new(string("b"), string("2")));
        assert_eq!(document.attribute_version(body), 1);
        document.change_attribute(body, 0, string("3"));
        document.remove_attribute_at(body, 1);
        assert_eq!(document.attribute_version(body), 3);
        assert_eq!(document.attribute_version(other), 0);
        assert_eq!(
            document.attributes(body),
            &[Attribute::new(string("a"), string("3"))]
        );
        // Ohne Suche wie `append_attribute`: dieselben Schritte, dieselbe
        // Liste.
        document.append_attribute(other, Attribute::new(string("b"), string("2")));
        assert_eq!(document.attribute_version(other), 1);
        assert_eq!(document.attributes(other).len(), 2);
    }
}
