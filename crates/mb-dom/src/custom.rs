//! Was Custom Elements im Baum brauchen (HTML Standard, Abschnitt 4.13;
//! DOM Standard, *create an element*): je Element den Zustand (*custom
//! element state*), den *is value* und die Nummer seiner Definition. Die
//! Definitionen selbst, die Registries und die Reaktionen gehören zu
//! JavaScript; sie liegen in mb-web (`bindings/custom_elements.rs`), das
//! die Nummern vergibt.
//!
//! Die meisten Elemente sind *uncustomized*, ohne *is value* und ohne
//! Definition; sie fehlen in der Tabelle. Ein neues HTML-Element mit einem
//! gültigen Namen für ein Custom Element beginnt *undefined*
//! ([`Document::create_element_ns`]), ebenso eines mit *is value*
//! ([`Document::set_is_value`]). Die Kopie eines Elements bekommt seinen
//! *is value* (*clone a single node*). Der Serialisierer schreibt einen
//! *is value* als Attribut `is`, wenn das Element keins hat.
//!
//! Meldungen: Hat die Seite einmal eine Definition
//! ([`Document::watch_custom_elements`]), merkt sich das Dokument, was
//! mb-web für Custom Elements tun muss ([`CustomElementEvent`],
//! [`Document::take_custom_element_events`]), in der Reihenfolge, in der der
//! Standard es mitten in den Algorithmen des Baums vorschreibt:
//!
//! - *try to upgrade* für die *undefined* Elemente, die *insert* ins Dokument
//!   bringt (DOM, *insert*, Schritt 7.7, in *shadow-including tree order*),
//!   und für die *undefined* Kopien, die *clone a single node* anlegt;
//! - `connectedCallback` für die *custom* Elemente, die *insert* ins Dokument
//!   bringt, an derselben Stelle;
//! - `disconnectedCallback` für die *custom* Elemente, die *remove* aus dem
//!   Dokument nimmt (Schritte 15 und 18);
//! - `adoptedCallback` für die *custom* Elemente, die *adopt* in ein anderes
//!   Dokument bringt (Schritt 3.1);
//! - `attributeChangedCallback` für jede Änderung eines Attributs an einem
//!   *custom* Element (*handle attribute changes*, Schritt 2);
//! - `formAssociatedCallback` und `formDisabledCallback`, wenn sich
//!   Formularbesitzer oder Abschaltung eines formularzugeordneten Custom
//!   Element ändern (`form_associated.rs`).
//!
//! Weil dabei kein JavaScript läuft, ist es dasselbe, wenn mb-web die
//! Meldungen gleich danach in die Reaktionen umsetzt. Ob eine Definition den
//! Rückruf hat und das Attribut beobachtet, weiß nur mb-web.
//!
//! Für den Parser spiegelt das Dokument die Namen der Definitionen je
//! Registry ([`Document::add_custom_element_definition`]): Ob ein Start-Tag
//! ein Custom Element mit Konstruktor wird (*create an element for a
//! token*, *will execute script*) und ob die Definition eines Hosts einen
//! deklarativen Shadow Root verbietet (*disable shadow*,
//! [`Document::disable_custom_element_shadow`]), muss mb-html mitten im
//! Baumaufbau wissen, ohne JavaScript.
//!
//! Ebenso spiegelt es die Einträge der *custom state set* eines Elements
//! ([`Document::add_custom_state`]), die Skripte über
//! `ElementInternals.states` ändern: `:state()` in mb-style fragt danach.
//!
//! Abweichung wie die WPT: `connectedCallback` kommt auch in Dokumenten ohne
//! Fenster. Der Standard verlangt dafür eine *custom element registry* am
//! Element, die ein solches Dokument beim Übernehmen nicht vergibt;
//! `connected-callbacks.html` erwartet den Rückruf aber in jedem Dokument.

use std::collections::{BTreeMap, BTreeSet};

use mb_base::DomString;

use crate::node_api::Tally;
use crate::shadow::is_valid_custom_element_name;
use crate::{Document, Namespace, NodeId, Payload};

/// Was mb-web nach einer Änderung des Baums für Custom Elements tun muss
/// (siehe oben).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CustomElementEvent {
    /// *try to upgrade an element*
    TryUpgrade(NodeId),
    /// `connectedCallback` ohne Argumente.
    Connected(NodeId),
    /// `disconnectedCallback` ohne Argumente.
    Disconnected(NodeId),
    /// `adoptedCallback` mit altem und neuem Dokument.
    Adopted {
        element: NodeId,
        old_document: NodeId,
        new_document: NodeId,
    },
    /// `attributeChangedCallback` mit lokalem Namen, altem und neuem Wert
    /// (*null* als `None`) und Namensraum des Attributs.
    AttributeChanged {
        element: NodeId,
        local_name: DomString,
        old_value: Option<DomString>,
        new_value: Option<DomString>,
        namespace: Option<Namespace>,
    },
    /// `formAssociatedCallback` mit dem neuen Formularbesitzer oder *null*.
    FormAssociated {
        element: NodeId,
        form: Option<NodeId>,
    },
    /// `formDisabledCallback` mit der neuen Abschaltung.
    FormDisabled { element: NodeId, disabled: bool },
}

/// Der Zustand eines Elements (HTML: *custom element state*).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CustomElementState {
    Undefined,
    Failed,
    Uncustomized,
    Precustomized,
    Custom,
}

/// Was ein Element über Custom Elements weiß, wenn es nicht nur
/// *uncustomized* ist.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CustomData {
    state: CustomElementState,
    /// *is value*
    is: Option<DomString>,
    /// *custom element definition*, als Nummer aus mb-web.
    definition: Option<u32>,
    /// Die Einträge der *custom state set* (Spiegel aus mb-web).
    states: BTreeSet<DomString>,
}

impl Default for CustomData {
    fn default() -> CustomData {
        CustomData {
            state: CustomElementState::Uncustomized,
            is: None,
            definition: None,
            states: BTreeSet::new(),
        }
    }
}

/// Eine Definition im Spiegel für den Parser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MirroredDefinition {
    local_name: DomString,
    /// *disable shadow*
    disable_shadow: bool,
}

/// Ob ein neues Element mit diesem Namensraum und Namen *undefined* beginnt
/// (DOM, *create an element*, letzter Schritt ohne *is*): im HTML-
/// Namensraum mit einem gültigen Namen für ein Custom Element.
pub(crate) fn starts_undefined(namespace: Option<Namespace>, local_name: &DomString) -> bool {
    namespace == Some(Namespace::Html)
        && local_name.code_units().any(|unit| unit == 0x2D)
        && is_valid_custom_element_name(&local_name.code_units().collect::<Vec<u16>>())
}

impl Document {
    /// Der Eintrag eines Elements in der Tabelle, neu, wenn es noch keinen
    /// hat; `None` für andere Knoten.
    fn custom_data_mut(&mut self, element: NodeId) -> Option<&mut CustomData> {
        self.element(element)?;
        Some(self.custom_elements.entry(element).or_default())
    }

    /// Der Zustand eines Elements (*custom element state*); `None` für
    /// andere Knoten.
    pub fn custom_element_state(&self, element: NodeId) -> Option<CustomElementState> {
        self.element(element)?;
        Some(
            self.custom_elements
                .get(&element)
                .map_or(CustomElementState::Uncustomized, |data| data.state),
        )
    }

    pub fn set_custom_element_state(&mut self, element: NodeId, state: CustomElementState) {
        if let Some(data) = self.custom_data_mut(element) {
            data.state = state;
        }
        // `:defined` hängt daran.
        self.tree_version = self.tree_version.wrapping_add(1);
    }

    /// Ein neues Element beginnt *undefined*, ohne dass sich der Baum
    /// ändert ([`Document::create_element_ns`]).
    pub(crate) fn start_undefined(&mut self, element: NodeId) {
        if let Some(data) = self.custom_data_mut(element) {
            data.state = CustomElementState::Undefined;
        }
    }

    /// Ob das Element *defined* ist: *uncustomized* oder *custom*.
    pub fn is_defined(&self, element: NodeId) -> bool {
        matches!(
            self.custom_element_state(element),
            Some(CustomElementState::Uncustomized | CustomElementState::Custom)
        )
    }

    /// Der *is value* eines Elements.
    pub fn is_value(&self, element: NodeId) -> Option<&DomString> {
        self.custom_elements.get(&element)?.is.as_ref()
    }

    /// Setzt den *is value*. Bekommt ein *uncustomized* HTML-Element einen,
    /// ist es danach *undefined*, wie ein neues Element mit *is* (DOM,
    /// *create an element*, letzter Schritt); so ruft es der Parser und die
    /// Kopie gleich nach dem Anlegen.
    pub fn set_is_value(&mut self, element: NodeId, is: Option<DomString>) {
        let html = self
            .element(element)
            .is_some_and(|data| data.namespace == Some(Namespace::Html));
        let Some(data) = self.custom_data_mut(element) else {
            return;
        };
        if is.is_some() && html && data.state == CustomElementState::Uncustomized {
            data.state = CustomElementState::Undefined;
        }
        data.is = is;
    }

    /// Die Nummer der Definition eines Elements (*custom element
    /// definition*).
    pub fn custom_element_definition(&self, element: NodeId) -> Option<u32> {
        self.custom_elements.get(&element)?.definition
    }

    pub fn set_custom_element_definition(&mut self, element: NodeId, definition: Option<u32>) {
        if let Some(data) = self.custom_data_mut(element) {
            data.definition = definition;
        }
    }

    /// Setzt das Präfix eines Elements (*namespace prefix*), wie es
    /// `createElementNS()` nach dem Konstruktor eines Custom Element tut.
    pub fn set_element_prefix(&mut self, element: NodeId, prefix: Option<DomString>) {
        if let Some(Payload::Element(data)) = self
            .slot(element)
            .and_then(|slot| self.payload.get_mut(slot))
        {
            data.prefix = prefix;
            self.tree_version = self.tree_version.wrapping_add(1);
        }
    }

    /// Von jetzt an merkt sich das Dokument, was mb-web für Custom Elements
    /// tun muss; mb-web ruft das bei der ersten Definition. Davor kann kein
    /// Element eine Definition haben.
    pub fn watch_custom_elements(&mut self) {
        self.watch_custom_elements = true;
    }

    /// Merkt sich die Definition `name` mit dem lokalen Namen `local_name`
    /// in der Registry des Dokuments `registry`; mb-web ruft das in
    /// `define()`. Definitionen bleiben, solange die Seite lebt.
    pub fn add_custom_element_definition(
        &mut self,
        registry: NodeId,
        name: DomString,
        local_name: DomString,
    ) {
        self.custom_element_definitions
            .entry(registry)
            .or_default()
            .insert(
                name,
                MirroredDefinition {
                    local_name,
                    disable_shadow: false,
                },
            );
    }

    /// Die Definition `name` in der Registry des Dokuments `registry`
    /// verbietet Shadow Roots (*disable shadow*); mb-web ruft das in
    /// `define()` gleich nach [`Document::add_custom_element_definition`].
    pub fn disable_custom_element_shadow(&mut self, registry: NodeId, name: &DomString) {
        if let Some(definition) = self
            .custom_element_definitions
            .get_mut(&registry)
            .and_then(|names| names.get_mut(name))
        {
            definition.disable_shadow = true;
        }
    }

    /// *look up a custom element definition* im Spiegel: nur im
    /// HTML-Namensraum, eine Definition namens `local_name` für diesen
    /// lokalen Namen, sonst eine namens `is` für ihn.
    fn mirrored_definition(
        &self,
        registry: NodeId,
        namespace: Option<Namespace>,
        local_name: &DomString,
        is: Option<&DomString>,
    ) -> Option<&MirroredDefinition> {
        if namespace != Some(Namespace::Html) {
            return None;
        }
        let names = self.custom_element_definitions.get(&registry)?;
        let fits = |name: &DomString| {
            names
                .get(name)
                .filter(|found| found.local_name == *local_name)
        };
        fits(local_name).or_else(|| is.and_then(fits))
    }

    /// Ob die Registry des Dokuments `registry` eine Definition für ein
    /// Element mit diesem Namensraum, lokalen Namen und *is value* hat
    /// (*look up a custom element definition*).
    pub fn has_custom_element_definition(
        &self,
        registry: NodeId,
        namespace: Option<Namespace>,
        local_name: &DomString,
        is: Option<&DomString>,
    ) -> bool {
        self.mirrored_definition(registry, namespace, local_name, is)
            .is_some()
    }

    /// Ob es diese Definition gibt und sie Shadow Roots verbietet (*attach a
    /// shadow root*, Schritt 3, für deklarative Shadow Roots im Parser).
    pub fn custom_element_shadow_disabled(
        &self,
        registry: NodeId,
        namespace: Option<Namespace>,
        local_name: &DomString,
        is: Option<&DomString>,
    ) -> bool {
        self.mirrored_definition(registry, namespace, local_name, is)
            .is_some_and(|definition| definition.disable_shadow)
    }

    /// Fügt `state` der *custom state set* von `element` hinzu; ob er neu
    /// ist. `:state()` hängt daran.
    pub fn add_custom_state(&mut self, element: NodeId, state: DomString) -> bool {
        let added = self
            .custom_data_mut(element)
            .is_some_and(|data| data.states.insert(state));
        if added {
            self.tree_version = self.tree_version.wrapping_add(1);
        }
        added
    }

    /// Nimmt `state` aus der *custom state set* von `element`; ob er darin
    /// war.
    pub fn remove_custom_state(&mut self, element: NodeId, state: &DomString) -> bool {
        let removed = self
            .custom_elements
            .get_mut(&element)
            .is_some_and(|data| data.states.remove(state));
        if removed {
            self.tree_version = self.tree_version.wrapping_add(1);
        }
        removed
    }

    /// Leert die *custom state set* von `element` und gibt zurück, wie
    /// viele Codeeinheiten die Einträge zusammen hatten.
    pub fn clear_custom_states(&mut self, element: NodeId) -> usize {
        let Some(data) = self.custom_elements.get_mut(&element) else {
            return 0;
        };
        let states = std::mem::take(&mut data.states);
        if !states.is_empty() {
            self.tree_version = self.tree_version.wrapping_add(1);
        }
        states
            .iter()
            .map(DomString::len)
            .fold(0, usize::saturating_add)
    }

    /// Ob die *custom state set* von `element` `state` enthält
    /// (`:state()`), genau, auch in Groß- und Kleinschreibung.
    pub fn has_custom_state(&self, element: NodeId, state: &DomString) -> bool {
        self.custom_elements
            .get(&element)
            .is_some_and(|data| data.states.contains(state))
    }

    /// Ob seit dem letzten Abholen Meldungen dazukamen.
    pub fn has_custom_element_events(&self) -> bool {
        !self.custom_element_events.is_empty()
    }

    /// Nimmt alle Meldungen heraus, in der Reihenfolge, in der sie
    /// entstanden.
    pub fn take_custom_element_events(&mut self) -> Vec<CustomElementEvent> {
        std::mem::take(&mut self.custom_element_events)
    }

    /// Ob unter den Meldungen Kandidaten für *try to upgrade* sind.
    pub fn has_custom_element_candidates(&self) -> bool {
        self.custom_element_events
            .iter()
            .any(|event| matches!(event, CustomElementEvent::TryUpgrade(_)))
    }

    /// Nimmt nur die Kandidaten für *try to upgrade* heraus, in der
    /// Reihenfolge, in der sie entstanden oder ins Dokument kamen; die
    /// übrigen Meldungen bleiben.
    pub fn take_custom_element_candidates(&mut self) -> Vec<NodeId> {
        let mut candidates = Vec::new();
        self.custom_element_events.retain(|event| match event {
            CustomElementEvent::TryUpgrade(element) => {
                candidates.push(*element);
                false
            }
            _ => true,
        });
        candidates
    }

    /// Merkt sich `element` als Kandidaten, wenn das Dokument Meldungen
    /// sammelt und das Element *undefined* ist. Der Fragment-Parser ruft
    /// das für jedes neue Element: Dort reiht *create an element* das
    /// Upgrade gleich beim Anlegen ein, auch wenn das Element nie ins
    /// Dokument kommt.
    pub fn note_custom_element_candidate(&mut self, element: NodeId) {
        if self.watch_custom_elements
            && self
                .custom_elements
                .get(&element)
                .is_some_and(|data| data.state == CustomElementState::Undefined)
        {
            self.custom_element_events
                .push(CustomElementEvent::TryUpgrade(element));
        }
    }

    /// Ob das Dokument Meldungen sammelt und `element` *custom* ist: Nur
    /// dann gibt es Rückrufe.
    pub(crate) fn reports_custom_callbacks(&self, element: NodeId) -> bool {
        self.watch_custom_elements
            && self
                .custom_elements
                .get(&element)
                .is_some_and(|data| data.state == CustomElementState::Custom)
    }

    /// *insert*, Schritt 7.7 für ein Element, das ins Dokument kam:
    /// `connectedCallback`, wenn es *custom* ist, sonst *try to upgrade*.
    pub(crate) fn note_connected_custom_element(&mut self, element: NodeId) {
        if self.reports_custom_callbacks(element) {
            self.custom_element_events
                .push(CustomElementEvent::Connected(element));
        } else {
            self.note_custom_element_candidate(element);
        }
    }

    /// *remove*, Schritte 15 und 18 für ein Element, das das Dokument
    /// verließ.
    pub(crate) fn note_disconnected_custom_element(&mut self, element: NodeId) {
        if self.reports_custom_callbacks(element) {
            self.custom_element_events
                .push(CustomElementEvent::Disconnected(element));
        }
    }

    /// *adopt*, Schritt 3.1 für ein Element, das von `old_document` nach
    /// `new_document` kam.
    pub(crate) fn note_adopted_custom_element(
        &mut self,
        element: NodeId,
        old_document: NodeId,
        new_document: NodeId,
    ) {
        if self.reports_custom_callbacks(element) {
            self.custom_element_events
                .push(CustomElementEvent::Adopted {
                    element,
                    old_document,
                    new_document,
                });
        }
    }

    /// *handle attribute changes*, Schritt 2: Der Aufrufer prüft vorher mit
    /// [`Document::reports_custom_callbacks`], damit er die Werte nur dann
    /// kopiert.
    pub(crate) fn note_attribute_change(
        &mut self,
        element: NodeId,
        namespace: Option<Namespace>,
        local_name: DomString,
        old_value: Option<DomString>,
        new_value: Option<DomString>,
    ) {
        self.custom_element_events
            .push(CustomElementEvent::AttributeChanged {
                element,
                local_name,
                old_value,
                new_value,
                namespace,
            });
    }

    /// Die Kopie `copy` von `source` bekommt deren *is value* (*clone a
    /// single node*) und ist dann vielleicht ein Kandidat.
    pub(crate) fn copy_is_value(&mut self, source: NodeId, copy: NodeId) {
        if let Some(is) = self.is_value(source).cloned() {
            self.set_is_value(copy, Some(is));
        }
        self.note_custom_element_candidate(copy);
    }

    /// Die Elemente für *upgrade particular elements within a document*:
    /// alle *shadow-including descendants* von `document` im HTML-
    /// Namensraum mit dem lokalen Namen `local_name`, mit `is` nur die mit
    /// diesem *is value*, in *shadow-including tree order*. Template-Inhalte
    /// gehören nicht dazu. `None`, wenn `work` absagt.
    pub fn upgrade_candidates(
        &self,
        document: NodeId,
        local_name: &DomString,
        is: Option<&DomString>,
        work: &mut dyn FnMut(usize) -> bool,
    ) -> Option<Vec<NodeId>> {
        let mut tally = Tally::new(work);
        let mut found = Vec::new();
        let mut current = self.following_shadow_including(document, document);
        while let Some(node) = current {
            tally.visit()?;
            if let Some(element) = self.element(node)
                && element.namespace == Some(Namespace::Html)
                && element.local_name == *local_name
                && is.is_none_or(|is| self.is_value(node) == Some(is))
            {
                found.push(node);
            }
            current = self.following_shadow_including(node, document);
        }
        tally.flush()?;
        Some(found)
    }

    /// Die Elemente unter den *shadow-including inclusive descendants* von
    /// `root` in *shadow-including tree order*, ohne Template-Inhalte, für
    /// `customElements.upgrade(root)`. `None`, wenn `work` absagt.
    pub fn shadow_including_elements(
        &self,
        root: NodeId,
        work: &mut dyn FnMut(usize) -> bool,
    ) -> Option<Vec<NodeId>> {
        let mut tally = Tally::new(work);
        let mut found = Vec::new();
        let mut current = Some(root);
        while let Some(node) = current {
            tally.visit()?;
            if self.element(node).is_some() {
                found.push(node);
            }
            current = self.following_shadow_including(node, root);
        }
        tally.flush()?;
        Some(found)
    }
}

/// Die Einträge der Tabelle (für [`Document`]).
pub(crate) type CustomElements = BTreeMap<NodeId, CustomData>;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Attribute, ContentType, ShadowRoot, ShadowRootMode};

    fn element(document: &mut Document, namespace: Namespace, name: &str) -> NodeId {
        document.create_element(Some(namespace), DomString::from(name), Vec::new())
    }

    fn free(_: usize) -> bool {
        true
    }

    #[test]
    fn new_elements_start_undefined_only_with_a_custom_name_or_is() {
        let mut document = Document::new();
        let custom = element(&mut document, Namespace::Html, "my-element");
        let reserved = element(&mut document, Namespace::Html, "font-face");
        let svg = element(&mut document, Namespace::Svg, "my-element");
        let div = element(&mut document, Namespace::Html, "div");
        let text = document.create_text(DomString::from("x"));
        assert_eq!(
            document.custom_element_state(custom),
            Some(CustomElementState::Undefined)
        );
        assert!(!document.is_defined(custom));
        for node in [reserved, svg, div] {
            assert_eq!(
                document.custom_element_state(node),
                Some(CustomElementState::Uncustomized)
            );
            assert!(document.is_defined(node));
        }
        assert_eq!(document.custom_element_state(text), None);
        // Ein *is value* macht nur HTML-Elemente *undefined*.
        document.set_is_value(div, Some(DomString::from("my-div")));
        document.set_is_value(svg, Some(DomString::from("my-svg")));
        assert_eq!(
            document.custom_element_state(div),
            Some(CustomElementState::Undefined)
        );
        assert_eq!(
            document.custom_element_state(svg),
            Some(CustomElementState::Uncustomized)
        );
        assert_eq!(document.is_value(svg), Some(&DomString::from("my-svg")));
        document.set_custom_element_state(custom, CustomElementState::Custom);
        document.set_custom_element_definition(custom, Some(3));
        assert!(document.is_defined(custom));
        assert_eq!(document.custom_element_definition(custom), Some(3));
        document.set_is_value(text, Some(DomString::from("x-y")));
        assert_eq!(document.is_value(text), None);
    }

    #[test]
    fn candidates_come_from_connected_inserts_and_clones_once_watched() {
        let mut document = Document::new();
        let root = document.root();
        let html = element(&mut document, Namespace::Html, "html");
        document.append(root, html).unwrap();
        let early = element(&mut document, Namespace::Html, "x-early");
        document.append(html, early).unwrap();
        assert!(!document.has_custom_element_candidates());
        document.watch_custom_elements();
        // Ein Host mit Shadow Tree: erst der Host, dann sein Shadow Tree,
        // dann seine Kinder.
        let host = element(&mut document, Namespace::Html, "x-host");
        let shadow = document
            .attach_shadow(host, ShadowRoot::new(ShadowRootMode::Open))
            .unwrap();
        let inner = element(&mut document, Namespace::Html, "x-inner");
        document.append(shadow, inner).unwrap();
        let child = element(&mut document, Namespace::Html, "div");
        document.set_is_value(child, Some(DomString::from("x-child")));
        document.append(host, child).unwrap();
        let plain = element(&mut document, Namespace::Html, "p");
        document.append(host, plain).unwrap();
        // Außerhalb des Dokuments zählt nichts.
        assert!(!document.has_custom_element_candidates());
        document.append(html, host).unwrap();
        assert_eq!(
            document.take_custom_element_candidates(),
            vec![host, inner, child]
        );
        // Ein *custom* Element ist kein Kandidat.
        let done = element(&mut document, Namespace::Html, "x-done");
        document.set_custom_element_state(done, CustomElementState::Custom);
        document.append(html, done).unwrap();
        assert!(!document.has_custom_element_candidates());
        // Kopien behalten den *is value*, auch außerhalb des Dokuments.
        let copy = document.clone_node(child, false).unwrap();
        assert_eq!(document.is_value(copy), Some(&DomString::from("x-child")));
        assert_eq!(document.take_custom_element_candidates(), vec![copy]);
    }

    #[test]
    fn upgrade_candidates_walk_shadow_trees_but_not_templates() {
        let mut document = Document::new();
        let root = document.root();
        let html = element(&mut document, Namespace::Html, "html");
        document.append(root, html).unwrap();
        let first = element(&mut document, Namespace::Html, "x-a");
        let host = element(&mut document, Namespace::Html, "div");
        let shadow = document
            .attach_shadow(host, ShadowRoot::new(ShadowRootMode::Closed))
            .unwrap();
        let inner = element(&mut document, Namespace::Html, "x-a");
        document.append(shadow, inner).unwrap();
        let template = element(&mut document, Namespace::Html, "template");
        let contents = document.template_contents(template).unwrap();
        let hidden = element(&mut document, Namespace::Html, "x-a");
        document.append(contents, hidden).unwrap();
        let customized = element(&mut document, Namespace::Html, "p");
        document.set_is_value(customized, Some(DomString::from("x-p")));
        let other = element(&mut document, Namespace::Html, "p");
        let svg = element(&mut document, Namespace::Svg, "x-a");
        for node in [first, host, template, customized, other, svg] {
            document.append(html, node).unwrap();
        }
        let name = DomString::from("x-a");
        assert_eq!(
            document.upgrade_candidates(root, &name, None, &mut free),
            Some(vec![first, inner])
        );
        let p = DomString::from("p");
        let is = DomString::from("x-p");
        assert_eq!(
            document.upgrade_candidates(root, &p, Some(&is), &mut free),
            Some(vec![customized])
        );
        assert_eq!(
            document.upgrade_candidates(root, &name, None, &mut |_| false),
            None
        );
        // `upgrade(root)`: alle Elemente ab `root`, mit Shadow Tree.
        assert_eq!(
            document.shadow_including_elements(host, &mut free),
            Some(vec![host, inner])
        );
        assert_eq!(
            document.shadow_including_elements(html, &mut |_| false),
            None
        );
    }

    #[test]
    fn callbacks_come_from_inserts_removals_adoptions_and_attribute_changes() {
        let mut document = Document::new();
        let root = document.root();
        let html = element(&mut document, Namespace::Html, "html");
        document.append(root, html).unwrap();
        let custom = element(&mut document, Namespace::Html, "x-a");
        document.set_custom_element_state(custom, CustomElementState::Custom);
        // Vor der ersten Definition meldet das Dokument nichts.
        document.append(html, custom).unwrap();
        assert!(!document.has_custom_element_events());
        document.watch_custom_elements();
        let undefined = element(&mut document, Namespace::Html, "x-b");
        document.append(custom, undefined).unwrap();
        document.append_attribute(
            custom,
            Attribute::new(DomString::from("title"), DomString::from("a")),
        );
        document.change_attribute(custom, 0, DomString::from("b"));
        document.remove_attribute_at(custom, 0);
        // Umziehen im Dokument: erst weg, dann wieder da, das Kind wieder
        // als Kandidat.
        let div = element(&mut document, Namespace::Html, "div");
        document.append(html, div).unwrap();
        document.append(div, custom).unwrap();
        // In ein anderes Dokument: weg, dann übernommen; Attribute zählen
        // auch dort.
        let other = document.create_document(false, ContentType::ApplicationXml, true);
        document.adopt(custom, other).unwrap();
        document.append_new_attribute(
            custom,
            Attribute::new(DomString::from("lang"), DomString::from("de")),
        );
        assert!(document.has_custom_element_candidates());
        let title = || DomString::from("title");
        assert_eq!(
            document.take_custom_element_events(),
            vec![
                CustomElementEvent::TryUpgrade(undefined),
                CustomElementEvent::AttributeChanged {
                    element: custom,
                    local_name: title(),
                    old_value: None,
                    new_value: Some(DomString::from("a")),
                    namespace: None,
                },
                CustomElementEvent::AttributeChanged {
                    element: custom,
                    local_name: title(),
                    old_value: Some(DomString::from("a")),
                    new_value: Some(DomString::from("b")),
                    namespace: None,
                },
                CustomElementEvent::AttributeChanged {
                    element: custom,
                    local_name: title(),
                    old_value: Some(DomString::from("b")),
                    new_value: None,
                    namespace: None,
                },
                CustomElementEvent::Disconnected(custom),
                CustomElementEvent::Connected(custom),
                CustomElementEvent::TryUpgrade(undefined),
                CustomElementEvent::Disconnected(custom),
                CustomElementEvent::Adopted {
                    element: custom,
                    old_document: root,
                    new_document: other,
                },
                CustomElementEvent::AttributeChanged {
                    element: custom,
                    local_name: DomString::from("lang"),
                    old_value: None,
                    new_value: Some(DomString::from("de")),
                    namespace: None,
                },
            ]
        );
        assert!(!document.has_custom_element_events());
        // Außerhalb des Dokuments gibt es weder `connectedCallback` noch
        // `disconnectedCallback`.
        let outside = document.in_document(other, |store| {
            store.create_element(Some(Namespace::Html), DomString::from("div"), Vec::new())
        });
        document.append(outside, custom).unwrap();
        document.remove(custom);
        assert!(!document.has_custom_element_events());
    }

    #[test]
    fn template_contents_are_adopted_before_the_next_node() {
        // DOM, *adopt*, Schritt 3: Die *adopting steps* des `template`
        // übernehmen seinen Inhalt, bevor es mit dem nächsten Knoten
        // weitergeht.
        let mut document = Document::new();
        let root = document.root();
        let div = element(&mut document, Namespace::Html, "div");
        let template = element(&mut document, Namespace::Html, "template");
        let contents = document.template_contents(template).unwrap();
        let inert = document.node_document(contents).unwrap();
        let inner = document.in_document(inert, |store| {
            store.create_element(Some(Namespace::Html), DomString::from("x-a"), Vec::new())
        });
        document.append(contents, inner).unwrap();
        let after = element(&mut document, Namespace::Html, "x-b");
        document.append(div, template).unwrap();
        document.append(div, after).unwrap();
        for custom in [inner, after] {
            document.set_custom_element_state(custom, CustomElementState::Custom);
        }
        document.watch_custom_elements();
        let other = document.create_document(false, ContentType::ApplicationXml, true);
        document.adopt(div, other).unwrap();
        let moved = document.node_document(contents).unwrap();
        assert_eq!(
            document.take_custom_element_events(),
            vec![
                CustomElementEvent::Adopted {
                    element: inner,
                    old_document: inert,
                    new_document: moved,
                },
                CustomElementEvent::Adopted {
                    element: after,
                    old_document: root,
                    new_document: other,
                },
            ]
        );
    }

    #[test]
    fn the_definition_mirror_answers_like_the_registry() {
        let mut document = Document::new();
        let root = document.root();
        let other = document.create_document(true, ContentType::TextHtml, false);
        let name = |text: &str| DomString::from(text);
        document.add_custom_element_definition(root, name("x-a"), name("x-a"));
        document.add_custom_element_definition(root, name("x-p"), name("p"));
        let html = Some(Namespace::Html);
        let has = |document: &Document, registry, namespace, local: &str, is: Option<&str>| {
            document.has_custom_element_definition(
                registry,
                namespace,
                &name(local),
                is.map(name).as_ref(),
            )
        };
        assert!(has(&document, root, html, "x-a", None));
        // Der Name allein reicht nicht: Ein `div` mit `is=x-a` hat keine.
        assert!(!has(&document, root, html, "div", Some("x-a")));
        assert!(has(&document, root, html, "p", Some("x-p")));
        assert!(!has(&document, root, html, "p", None));
        assert!(!has(&document, root, html, "x-p", None));
        // `is` zählt nicht, wenn der Name schon passt.
        assert!(has(&document, root, html, "x-a", Some("x-p")));
        assert!(!has(&document, root, Some(Namespace::Svg), "x-a", None));
        assert!(!has(&document, root, None, "x-a", None));
        // Jede Registry für sich.
        assert!(!has(&document, other, html, "x-a", None));
    }

    #[test]
    fn the_serializer_writes_a_missing_is_attribute() {
        let mut document = Document::new();
        document.set_html_document(document.root(), true);
        let div = element(&mut document, Namespace::Html, "div");
        let plain = element(&mut document, Namespace::Html, "p");
        document.set_is_value(plain, Some(DomString::from("x-\"p")));
        let marked = document.create_element(
            Some(Namespace::Html),
            DomString::from("p"),
            vec![Attribute::new(
                DomString::from("is"),
                DomString::from("x-q"),
            )],
        );
        document.set_is_value(marked, Some(DomString::from("x-p")));
        document.append(div, plain).unwrap();
        document.append(div, marked).unwrap();
        assert_eq!(
            document.serialize_children(div, true, &mut free),
            Some(DomString::from(
                "<p is=\"x-&quot;p\"></p><p is=\"x-q\"></p>"
            ))
        );
    }

    #[test]
    fn the_definition_mirror_knows_disable_shadow() {
        let mut document = Document::new();
        let root = document.root();
        let other = document.create_document(true, ContentType::TextHtml, false);
        let name = |text: &str| DomString::from(text);
        document.add_custom_element_definition(root, name("x-a"), name("x-a"));
        document.add_custom_element_definition(root, name("x-p"), name("p"));
        document.add_custom_element_definition(other, name("x-a"), name("x-a"));
        let html = Some(Namespace::Html);
        let disabled = |document: &Document, registry, local: &str, is: Option<&str>| {
            document.custom_element_shadow_disabled(
                registry,
                html,
                &name(local),
                is.map(name).as_ref(),
            )
        };
        assert!(!disabled(&document, root, "x-a", None));
        document.disable_custom_element_shadow(root, &name("x-a"));
        document.disable_custom_element_shadow(root, &name("x-p"));
        // Ohne Definition legt es keine an.
        document.disable_custom_element_shadow(root, &name("x-none"));
        assert!(!document.has_custom_element_definition(root, html, &name("x-none"), None));
        assert!(disabled(&document, root, "x-a", None));
        assert!(disabled(&document, root, "p", Some("x-p")));
        assert!(!disabled(&document, root, "p", None));
        assert!(!disabled(&document, root, "div", Some("x-a")));
        assert!(!document.custom_element_shadow_disabled(
            root,
            Some(Namespace::Svg),
            &name("x-a"),
            None
        ));
        // Jede Registry für sich.
        assert!(!disabled(&document, other, "x-a", None));
        assert!(document.has_custom_element_definition(other, html, &name("x-a"), None));
    }

    #[test]
    fn custom_states_are_mirrored_exactly() {
        let mut document = Document::new();
        let host = element(&mut document, Namespace::Html, "x-a");
        let plain = element(&mut document, Namespace::Html, "div");
        let state = |text: &str| DomString::from(text);
        let version = document.tree_version();
        assert!(document.add_custom_state(host, state("open")));
        assert_ne!(document.tree_version(), version);
        let version = document.tree_version();
        assert!(!document.add_custom_state(host, state("open")));
        assert_eq!(document.tree_version(), version);
        assert!(document.add_custom_state(host, state("Open")));
        assert!(document.has_custom_state(host, &state("open")));
        assert!(document.has_custom_state(host, &state("Open")));
        assert!(!document.has_custom_state(host, &state("OPEN")));
        assert!(!document.has_custom_state(plain, &state("open")));
        assert!(document.remove_custom_state(host, &state("Open")));
        assert!(!document.remove_custom_state(host, &state("Open")));
        assert!(!document.remove_custom_state(plain, &state("open")));
        assert!(!document.has_custom_state(host, &state("Open")));
        assert!(document.add_custom_state(host, state("ab")));
        let version = document.tree_version();
        // Vier und zwei Codeeinheiten.
        assert_eq!(document.clear_custom_states(host), 6);
        assert_ne!(document.tree_version(), version);
        assert!(!document.has_custom_state(host, &state("open")));
        let version = document.tree_version();
        assert_eq!(document.clear_custom_states(host), 0);
        assert_eq!(document.clear_custom_states(plain), 0);
        assert_eq!(document.tree_version(), version);
        // Nur Elemente haben welche.
        let root = document.root();
        assert!(!document.add_custom_state(root, state("open")));
        assert!(!document.has_custom_state(root, &state("open")));
    }
}
