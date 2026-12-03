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
use crate::{Attribute, Change, Document, Namespace, NodeId, Payload};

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
        if html && self.is_html_document() {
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
        let slot = self.slot(node)?;
        let Some(Payload::Element(element)) = self.payload.get_mut(slot) else {
            return None;
        };
        let attribute = element.attributes.get_mut(index)?;
        let old = std::mem::replace(&mut attribute.value, value);
        let (namespace, local_name) = (attribute.namespace, attribute.local_name.clone());
        self.handle_attribute_changes(node, namespace, &local_name, true, true);
        Some(old)
    }

    /// *remove an attribute* (DOM §4.9.2): Das Attribut an der Stelle
    /// `index` fällt weg und kommt zurück.
    pub fn remove_attribute_at(&mut self, node: NodeId, index: usize) -> Option<Attribute> {
        let slot = self.slot(node)?;
        let Some(Payload::Element(element)) = self.payload.get_mut(slot) else {
            return None;
        };
        if index >= element.attributes.len() {
            return None;
        }
        let attribute = element.attributes.remove(index);
        self.handle_attribute_changes(
            node,
            attribute.namespace,
            &attribute.local_name,
            true,
            false,
        );
        Some(attribute)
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
        document.set_html_document(true);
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
}
