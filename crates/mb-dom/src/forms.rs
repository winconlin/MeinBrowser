//! Formulare (HTML, Abschnitte 4.10.2, 4.10.3, 4.10.4 und 4.10.17.3): die
//! Kategorien der Formularelemente, der Formularbesitzer (*form owner*),
//! die Elemente eines Formulars mit seiner *past names map*, die Labels
//! und welche Elemente ein Formular zurücksetzt. Die formularzugeordneten
//! Custom Elements gehören zu den Kategorien *listed*, *labelable*,
//! *submittable* und *resettable* (`form_associated.rs`).
//!
//! Den Formularbesitzer rechnet das Dokument aus, wenn jemand ihn
//! braucht, statt ihn bei jeder Änderung neu zu setzen (*reset the form
//! owner*). Das ergibt dasselbe: Ohne *parser inserted flag* setzt der
//! Standard ihn bei jedem Einfügen neu, beim Entfernen und bei
//! Attributänderungen immer dann, wenn sich das Ergebnis ändern kann, und
//! das Ergebnis hängt nur am Baum und an den Attributen. Ein Element mit
//! dem Attribut `form` im Dokument gehört dem ersten Element mit dieser ID,
//! wenn das ein `form` ist; jedes andere dem nächsten `form` unter seinen
//! Vorfahren. Gemerkt werden nur die Zuordnungen des Parsers (*parser
//! inserted flag*), denn die folgen nicht aus dem Baum; das Dokument löscht
//! sie in den Fällen, in denen der Standard den Besitzer neu setzt.
//!
//! Wege durch den Baum melden ihre Arbeit an einen Zähler wie
//! [`Document::filter_elements`]; Sammlungen gehen einmal durch den Baum
//! und merken sich unterwegs das nächste `form` und die ersten Elemente je
//! ID, statt für jedes Element neu zu suchen.

use std::collections::{BTreeMap, BTreeSet};

use mb_base::DomString;

use crate::input::InputKind;
use crate::node_api::{Tally, UNITS_PER_NODE};
use crate::{Document, ElementFilter, NodeId, NodeKind};

/// Ein Eintrag der *past names map* eines Formulars.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PastName {
    element: NodeId,
    /// Wann der Eintrag entstand; kleiner ist älter.
    since: u64,
}

/// Was der benannte Zugriff auf ein Formular findet (`form[name]`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormNamed {
    /// Nichts.
    None,
    /// Genau ein Element; es steht jetzt in der *past names map*.
    Element(NodeId),
    /// Mehrere Elemente: eine lebende `RadioNodeList` mit dem Filter
    /// [`ElementFilter::FormNamed`].
    List,
    /// Mehrere `img`: eine lebende `RadioNodeList` mit dem Filter
    /// [`ElementFilter::FormNamedImages`].
    Images,
}

impl Document {
    // Kategorien

    /// *form-associated element*: `button`, `fieldset`, `input`, `object`,
    /// `output`, `select`, `textarea`, `img` und die formularzugeordneten
    /// Custom Elements.
    pub fn is_form_associated(&self, node: NodeId) -> bool {
        self.is_listed(node) || self.html_name(node) == Some("img")
    }

    /// *listed*: die formularzugeordneten Elemente ohne `img`.
    pub fn is_listed(&self, node: NodeId) -> bool {
        matches!(
            self.html_name(node),
            Some("button" | "fieldset" | "input" | "object" | "output" | "select" | "textarea")
        ) || self.is_form_associated_custom_element(node)
    }

    /// *submittable*: `button`, `input`, `select`, `textarea` und die
    /// formularzugeordneten Custom Elements.
    pub fn is_submittable(&self, node: NodeId) -> bool {
        matches!(
            self.html_name(node),
            Some("button" | "input" | "select" | "textarea")
        ) || self.is_form_associated_custom_element(node)
    }

    /// *resettable*: `input`, `output`, `select`, `textarea` und die
    /// formularzugeordneten Custom Elements.
    pub fn is_resettable(&self, node: NodeId) -> bool {
        matches!(
            self.html_name(node),
            Some("input" | "output" | "select" | "textarea")
        ) || self.is_form_associated_custom_element(node)
    }

    /// *labelable*: `button`, `meter`, `output`, `progress`, `select`,
    /// `textarea`, `input`, das nicht „hidden“ ist, und die
    /// formularzugeordneten Custom Elements.
    pub fn is_labelable(&self, node: NodeId) -> bool {
        match self.html_name(node) {
            Some("button" | "meter" | "output" | "progress" | "select" | "textarea") => true,
            Some("input") => !self.is_input_of_type(node, "hidden"),
            _ => self.is_form_associated_custom_element(node),
        }
    }

    /// Was ein `button` ist: `submit` (*submit button*), `reset` oder
    /// `button`. Ohne gültiges Attribut `type` (Zustand *Auto*) ist es eine
    /// Schaltfläche zum Absenden, außer es hat `command` oder `commandfor`
    /// oder steht direkt in einem `select`. Das ist auch der Getter von
    /// `type`.
    pub fn button_type(&self, button: NodeId) -> &'static str {
        let Some(data) = self.element(button) else {
            return "button";
        };
        if let Some(value) = data.attribute("type") {
            let value = value.to_ascii_lowercase();
            for keyword in ["submit", "reset", "button"] {
                if value == *keyword {
                    return keyword;
                }
            }
        }
        let in_select = self
            .parent(button)
            .and_then(|parent| self.element(parent))
            .is_some_and(|parent| parent.is_html("select"));
        if data.attribute("command").is_some()
            || data.attribute("commandfor").is_some()
            || in_select
        {
            "button"
        } else {
            "submit"
        }
    }

    /// Ob `element` eine Schaltfläche zum Absenden ist (*submit button*):
    /// ein `button` vom Typ `submit` oder ein `input` in den Zuständen
    /// *Submit Button* und *Image Button*.
    pub fn is_submit_button(&self, element: NodeId) -> bool {
        match self.html_name(element) {
            Some("button") => self.button_type(element) == "submit",
            Some("input") => matches!(
                self.input_kind(element),
                Some(InputKind::Submit | InputKind::Image)
            ),
            _ => false,
        }
    }

    /// Ob `node` ein `input` im Zustand *Image Button* ist; `form.elements`
    /// lässt solche aus.
    fn is_image_button(&self, node: NodeId) -> bool {
        self.is_input_of_type(node, "image")
    }

    // Formularbesitzer

    /// Der Parser ordnet `element`, das er gleich in `parent` einfügt
    /// (*intendedParent*), dem `form` zu, auf das sein Zeiger zeigt, und
    /// setzt das *parser inserted flag*. Der Aufrufer prüft, dass er weder
    /// Template-Inhalte noch ein Fragment liest; hier, dass `element`
    /// formularzugeordnet, aber kein formularzugeordnetes Custom Element
    /// ist, als *listed* kein Attribut `form` hat und `parent` im selben
    /// Baum wie `form` liegt. Die Wege zu den Wurzeln zählen in
    /// [`Document::visits`].
    pub fn set_parser_form_owner(&mut self, element: NodeId, form: NodeId, parent: NodeId) {
        if !self.is_form_associated(element)
            || self.is_form_associated_custom_element(element)
            || self.html_name(form) != Some("form")
            || (self.is_listed(element) && self.has_attribute(element, "form"))
            || self.root_counted(parent) != self.root_counted(form)
        {
            return;
        }
        self.unset_parser_inserted(element);
        self.parser_form_owners.insert(element, form);
        self.parser_form_members
            .entry(form)
            .or_default()
            .insert(element);
    }

    /// Löscht das *parser inserted flag* von `element`, wie es *reset the
    /// form owner* tut; danach folgt der Besitzer aus dem Baum.
    pub(crate) fn unset_parser_inserted(&mut self, element: NodeId) {
        let Some(form) = self.parser_form_owners.remove(&element) else {
            return;
        };
        if let Some(members) = self.parser_form_members.get_mut(&form) {
            members.remove(&element);
            if members.is_empty() {
                self.parser_form_members.remove(&form);
            }
        }
    }

    /// Die *removing steps* für Formulare an `node`, nachdem es mit seinem
    /// Teilbaum aus `old_root` gelöst wurde: Ein Element mit *parser
    /// inserted flag* bekommt seinen Besitzer neu, wenn es und sein `form`
    /// nicht mehr im selben Baum liegen; ist `node` selbst ein `form`, gilt
    /// das für die Elemente, die es besitzt und im alten Baum blieben.
    pub(crate) fn form_removing_steps(&mut self, node: NodeId, subtree: NodeId, old_root: NodeId) {
        if let Some(&form) = self.parser_form_owners.get(&node)
            && self.root_counted(form) != subtree
        {
            self.unset_parser_inserted(node);
        }
        if self.html_name(node) == Some("form")
            && let Some(members) = self.parser_form_members.get(&node)
        {
            let members: Vec<NodeId> = members.iter().copied().collect();
            for member in members {
                if self.root_counted(member) == old_root {
                    self.unset_parser_inserted(member);
                }
            }
        }
    }

    /// Ob es Zuordnungen des Parsers gibt.
    pub(crate) fn has_parser_form_owners(&self) -> bool {
        !self.parser_form_owners.is_empty()
    }

    /// Die Wurzel von `node`; die Vorfahren zählen in [`Document::visits`].
    pub(crate) fn root_counted(&self, node: NodeId) -> NodeId {
        let mut current = node;
        while let Some(parent) = self.parent(current) {
            self.visit(1);
            current = parent;
        }
        current
    }

    /// Der Formularbesitzer von `element` (*form owner*); `None`, wenn es
    /// keinen hat oder nicht formularzugeordnet ist. `work` zählt die
    /// Vorfahren und, bei einem Attribut `form`, die Suche nach der ID.
    pub fn form_owner(
        &self,
        element: NodeId,
        work: &mut dyn FnMut(usize) -> bool,
    ) -> Option<Option<NodeId>> {
        let mut tally = Tally::new(work);
        let owner = self.form_owner_counted(element, &mut tally)?;
        tally.flush()?;
        Some(owner)
    }

    pub(crate) fn form_owner_counted(
        &self,
        element: NodeId,
        tally: &mut Tally<'_>,
    ) -> Option<Option<NodeId>> {
        if !self.is_form_associated(element) {
            return Some(None);
        }
        if let Some(&form) = self.parser_form_owners.get(&element) {
            return Some(Some(form));
        }
        let mut nearest = None;
        let mut root = element;
        let mut current = self.parent(element);
        while let Some(ancestor) = current {
            tally.visit()?;
            if nearest.is_none() && self.html_name(ancestor) == Some("form") {
                nearest = Some(ancestor);
            }
            root = ancestor;
            current = self.parent(ancestor);
        }
        if self.is_connected_root(root)
            && self.is_listed(element)
            && let Some(id) = self
                .element(element)
                .and_then(|data| data.attribute("form"))
        {
            let found = self.element_by_id(root, id, &mut |count| tally.add(count).is_some())?;
            return Some(found.filter(|&found| self.html_name(found) == Some("form")));
        }
        Some(nearest)
    }

    /// Ob `root`, die Wurzel eines Baums, im Dokument liegt: das Dokument
    /// selbst oder ein Shadow Root, dessen Host im Dokument liegt. Nur
    /// dann sucht das Attribut `form` nach seiner ID, und zwar im Baum des
    /// Elements.
    fn is_connected_root(&self, root: NodeId) -> bool {
        self.kind(root) == Some(NodeKind::Document)
            || (self.is_shadow_root(root) && self.is_connected(root))
    }

    /// Die formularzugeordneten Elemente im Baum von `node` in
    /// Baumreihenfolge, jedes mit seinem Besitzer. Ein Durchlauf: das
    /// nächste `form` steht auf dem Stapel, die ersten Elemente je ID
    /// sammelt er unterwegs für die Elemente mit dem Attribut `form`.
    pub(crate) fn owners_in_tree(
        &self,
        node: NodeId,
        tally: &mut Tally<'_>,
    ) -> Option<Vec<(NodeId, Option<NodeId>)>> {
        let mut root = node;
        while let Some(parent) = self.parent(root) {
            tally.visit()?;
            root = parent;
        }
        let connected = self.is_connected_root(root);
        let mut first_by_id: BTreeMap<&DomString, NodeId> = BTreeMap::new();
        let mut by_attribute: Vec<(usize, &DomString)> = Vec::new();
        let mut found = Vec::new();
        let mut stack = vec![(root, None)];
        while let Some((current, form)) = stack.pop() {
            tally.visit()?;
            if let Some(element) = self.element(current) {
                if connected && let Some(id) = self.element_id(current) {
                    first_by_id.entry(id).or_insert(current);
                }
                if self.is_form_associated(current) {
                    let owner = if let Some(&owner) = self.parser_form_owners.get(&current) {
                        Some(owner)
                    } else if connected
                        && self.is_listed(current)
                        && let Some(id) = element.attribute("form")
                    {
                        by_attribute.push((found.len(), id));
                        None
                    } else {
                        form
                    };
                    found.push((current, owner));
                }
            }
            let inner = if self.html_name(current) == Some("form") {
                Some(current)
            } else {
                form
            };
            let mut child = self.last_child(current);
            while let Some(next) = child {
                stack.push((next, inner));
                child = self.previous_sibling(next);
            }
        }
        for (index, id) in by_attribute {
            tally.add(id.len() / UNITS_PER_NODE)?;
            let owner = first_by_id
                .get(id)
                .copied()
                .filter(|&owner| self.html_name(owner) == Some("form"));
            if let Some(entry) = found.get_mut(index) {
                entry.1 = owner;
            }
        }
        Some(found)
    }

    /// Die *listed* Elemente, die `form` besitzt, ohne die im Zustand
    /// *Image Button*, in Baumreihenfolge (`form.elements`).
    fn form_elements_counted(&self, form: NodeId, tally: &mut Tally<'_>) -> Option<Vec<NodeId>> {
        Some(
            self.owners_in_tree(form, tally)?
                .into_iter()
                .filter(|&(element, owner)| {
                    owner == Some(form) && self.is_listed(element) && !self.is_image_button(element)
                })
                .map(|(element, _)| element)
                .collect(),
        )
    }

    /// Die Elemente, die `form` zurücksetzt: die *resettable*, die es
    /// besitzt, in Baumreihenfolge.
    pub fn resettable_elements(
        &self,
        form: NodeId,
        work: &mut dyn FnMut(usize) -> bool,
    ) -> Option<Vec<NodeId>> {
        let mut tally = Tally::new(work);
        let elements = self
            .owners_in_tree(form, &mut tally)?
            .into_iter()
            .filter(|&(element, owner)| owner == Some(form) && self.is_resettable(element))
            .map(|(element, _)| element)
            .collect();
        tally.flush()?;
        Some(elements)
    }

    /// Die Elemente der Formularsammlungen aus [`ElementFilter`]; `None`,
    /// wenn `filter` keine davon ist. Der Aufrufer spült `tally`.
    pub(crate) fn filter_form_elements(
        &self,
        root: NodeId,
        filter: &ElementFilter,
        tally: &mut Tally<'_>,
    ) -> Option<Option<Vec<NodeId>>> {
        let found = match filter {
            ElementFilter::FormElements => self.form_elements_counted(root, tally)?,
            ElementFilter::FormNamed(name) => {
                let mut found = Vec::new();
                for element in self.form_elements_counted(root, tally)? {
                    tally.add(name.len() / UNITS_PER_NODE)?;
                    if self.has_id_or_name(element, name) {
                        found.push(element);
                    }
                }
                found
            }
            ElementFilter::FormNamedImages(name) => {
                let mut found = Vec::new();
                for (element, owner) in self.owners_in_tree(root, tally)? {
                    if owner == Some(root) && self.html_name(element) == Some("img") {
                        tally.add(name.len() / UNITS_PER_NODE)?;
                        if self.has_id_or_name(element, name) {
                            found.push(element);
                        }
                    }
                }
                found
            }
            ElementFilter::Listed => {
                let mut found = Vec::new();
                let mut current = self.first_child(root);
                while let Some(node) = current {
                    tally.visit()?;
                    if self.is_listed(node) {
                        found.push(node);
                    }
                    current = self.following(node, root);
                }
                found
            }
            ElementFilter::Labels => self.labels_counted(root, tally)?,
            ElementFilter::Options | ElementFilter::SelectedOptions => {
                if self.html_name(root) != Some("select") {
                    return Some(Some(Vec::new()));
                }
                let before = self.visits();
                let mut options = self.list_of_options(root);
                let walked = self.visits().saturating_sub(before);
                tally.add(usize::try_from(walked).unwrap_or(usize::MAX))?;
                if *filter == ElementFilter::SelectedOptions {
                    options.retain(|&option| self.selectedness(option));
                }
                options
            }
            _ => return Some(None),
        };
        Some(Some(found))
    }

    /// Ob `element` die ID `name` oder das Attribut `name` mit diesem Wert
    /// hat.
    pub fn has_id_or_name(&self, element: NodeId, name: &DomString) -> bool {
        self.element(element).is_some_and(|data| {
            data.attribute("id") == Some(name) || data.attribute("name") == Some(name)
        })
    }

    // Benannter Zugriff und past names map

    /// `form[name]`: die Elemente aus `form.elements` mit der ID oder dem
    /// Namen `name`, sonst die `img`, die `form` besitzt, sonst der Eintrag
    /// der *past names map*. Ist es genau ein Element, kommt es in die
    /// *past names map*.
    pub fn form_named_item(
        &mut self,
        form: NodeId,
        name: &DomString,
        work: &mut dyn FnMut(usize) -> bool,
    ) -> Option<FormNamed> {
        let mut tally = Tally::new(work);
        let owners = self.owners_in_tree(form, &mut tally)?;
        tally.add(owners.len().saturating_mul(name.len()) / UNITS_PER_NODE)?;
        let mut candidates = owners
            .iter()
            .filter(|&&(element, owner)| {
                owner == Some(form)
                    && self.is_listed(element)
                    && !self.is_image_button(element)
                    && self.has_id_or_name(element, name)
            })
            .map(|&(element, _)| element)
            .collect::<Vec<_>>();
        let mut images = false;
        if candidates.is_empty() {
            images = true;
            candidates = owners
                .iter()
                .filter(|&&(element, owner)| {
                    owner == Some(form)
                        && self.html_name(element) == Some("img")
                        && self.has_id_or_name(element, name)
                })
                .map(|&(element, _)| element)
                .collect();
        }
        tally.flush()?;
        let result = match candidates.as_slice() {
            [] => {
                let entry = self
                    .past_names
                    .get(&form)
                    .and_then(|names| names.get(name))
                    .map(|entry| entry.element);
                match entry {
                    Some(element)
                        if owners
                            .iter()
                            .any(|&(other, owner)| other == element && owner == Some(form)) =>
                    {
                        FormNamed::Element(element)
                    }
                    // Hat das Element den Besitzer gewechselt, ohne dass
                    // [`Document::recheck_past_names`] es sah (über IDs),
                    // fällt es hier heraus.
                    Some(element) => {
                        self.forget_past_names(element, |other| other == form);
                        FormNamed::None
                    }
                    None => FormNamed::None,
                }
            }
            [element] => {
                let element = *element;
                self.remember_past_name(form, name, element);
                FormNamed::Element(element)
            }
            _ if images => FormNamed::Images,
            _ => FormNamed::List,
        };
        Some(result)
    }

    /// Trägt `element` unter `name` in die *past names map* von `form`
    /// ein; ein älterer Eintrag unter dem Namen fällt weg.
    fn remember_past_name(&mut self, form: NodeId, name: &DomString, element: NodeId) {
        self.past_name_clock = self.past_name_clock.wrapping_add(1);
        let since = self.past_name_clock;
        let old = self
            .past_names
            .entry(form)
            .or_default()
            .insert(name.clone(), PastName { element, since });
        if let Some(old) = old
            && old.element != element
            && let Some(forms) = self.past_name_index.get_mut(&old.element)
        {
            if let Some(names) = forms.get_mut(&form) {
                names.remove(name);
                if names.is_empty() {
                    forms.remove(&form);
                }
            }
            if forms.is_empty() {
                self.past_name_index.remove(&old.element);
            }
        }
        self.past_name_index
            .entry(element)
            .or_default()
            .entry(form)
            .or_default()
            .insert(name.clone());
    }

    /// Nimmt `element` aus der *past names map* jedes Formulars, für das
    /// `drop` ja sagt.
    fn forget_past_names(&mut self, element: NodeId, drop: impl Fn(NodeId) -> bool) {
        let Some(forms) = self.past_name_index.get_mut(&element) else {
            return;
        };
        let stale: Vec<NodeId> = forms.keys().copied().filter(|&form| drop(form)).collect();
        for form in stale {
            let Some(names) = forms.remove(&form) else {
                continue;
            };
            if let Some(map) = self.past_names.get_mut(&form) {
                for name in &names {
                    map.remove(name);
                }
                if map.is_empty() {
                    self.past_names.remove(&form);
                }
            }
        }
        if forms.is_empty() {
            self.past_name_index.remove(&element);
        }
    }

    /// Ob `element` in der *past names map* eines Formulars steht.
    pub(crate) fn has_past_names(&self, element: NodeId) -> bool {
        self.past_name_index.contains_key(&element)
    }

    /// Ob das Attribut `local_name` an `element` die *past names map*
    /// berührt: `form` an einem Element, das dort steht. Dann gehen seine
    /// Schritte durch den Baum ([`Document::form_owner`]).
    pub fn may_forget_past_names(&self, element: NodeId, local_name: &DomString) -> bool {
        *local_name == *"form" && self.has_past_names(element)
    }

    /// „If an element listed in a form element's past names map changes
    /// form owner, then its entries must be removed from that map“: nach
    /// einem Schritt, der den Besitzer von `element` neu bestimmt
    /// (Einfügen, Entfernen, Attribut `form`), fällt es aus den Maps aller
    /// anderen Formulare. Der Weg zum Besitzer zählt in
    /// [`Document::visits`]; die Bindings bezahlen ihn über
    /// [`crate::TreeSize::options`] oder [`Document::may_forget_past_names`].
    /// Wechselt der Besitzer nur, weil sich IDs ändern, auf die das
    /// Attribut `form` zeigt, sieht das erst das nächste Nachschlagen.
    pub(crate) fn recheck_past_names(&mut self, element: NodeId) {
        if !self.has_past_names(element) {
            return;
        }
        let owner = self
            .form_owner(element, &mut |count| {
                self.visit(count);
                true
            })
            .flatten();
        self.forget_past_names(element, |form| Some(form) != owner);
    }

    /// Die unterstützten Namen eines `form` in ihrer Reihenfolge: je
    /// Element in Baumreihenfolge erst die ID, dann der Name, dann die
    /// Einträge der *past names map* nach Alter; jeder Name einmal.
    pub fn form_supported_names(
        &mut self,
        form: NodeId,
        work: &mut dyn FnMut(usize) -> bool,
    ) -> Option<Vec<DomString>> {
        let mut tally = Tally::new(work);
        let owners = self.owners_in_tree(form, &mut tally)?;
        let owned: BTreeSet<NodeId> = owners
            .iter()
            .filter(|&&(_, owner)| owner == Some(form))
            .map(|&(element, _)| element)
            .collect();
        let gone: BTreeSet<NodeId> = self
            .past_names
            .get(&form)
            .into_iter()
            .flat_map(|names| names.values())
            .map(|entry| entry.element)
            .filter(|element| !owned.contains(element))
            .collect();
        for element in gone {
            self.forget_past_names(element, |other| other == form);
        }
        let mut past: BTreeMap<NodeId, Vec<(u64, &DomString)>> = BTreeMap::new();
        if let Some(names) = self.past_names.get(&form) {
            for (name, entry) in names {
                past.entry(entry.element)
                    .or_default()
                    .push((entry.since, name));
            }
        }
        let mut seen: BTreeSet<&DomString> = BTreeSet::new();
        let mut names = Vec::new();
        for &(element, owner) in &owners {
            let entries = past.remove(&element);
            if owner != Some(form) {
                continue;
            }
            let listed = self.is_listed(element) && !self.is_image_button(element);
            let image = self.html_name(element) == Some("img");
            let mut own = Vec::new();
            if (listed || image)
                && let Some(data) = self.element(element)
            {
                own.extend(data.attribute("id"));
                own.extend(data.attribute("name"));
            }
            let mut entries = entries.unwrap_or_default();
            entries.sort();
            for name in own
                .into_iter()
                .chain(entries.into_iter().map(|(_, name)| name))
            {
                tally.add(name.len() / UNITS_PER_NODE)?;
                if !name.is_empty() && seen.insert(name) {
                    names.push(name.clone());
                }
            }
        }
        tally.flush()?;
        Some(names)
    }

    // Labels

    /// Das Element, das ein `label` beschriftet (*labeled control*): mit
    /// dem Attribut `for` das erste Element im Baum mit dieser ID, wenn es
    /// *labelable* ist, sonst der erste *labelable* Nachkomme.
    pub fn labeled_control(
        &self,
        label: NodeId,
        work: &mut dyn FnMut(usize) -> bool,
    ) -> Option<Option<NodeId>> {
        let mut tally = Tally::new(work);
        let control = self.labeled_control_counted(label, &mut tally)?;
        tally.flush()?;
        Some(control)
    }

    fn labeled_control_counted(
        &self,
        label: NodeId,
        tally: &mut Tally<'_>,
    ) -> Option<Option<NodeId>> {
        if self.html_name(label) != Some("label") {
            return Some(None);
        }
        if let Some(id) = self.element(label).and_then(|data| data.attribute("for")) {
            let mut root = label;
            while let Some(parent) = self.parent(root) {
                tally.visit()?;
                root = parent;
            }
            let found = if self.element_id(root) == Some(id) {
                Some(root)
            } else {
                self.element_by_id(root, id, &mut |count| tally.add(count).is_some())?
            };
            return Some(found.filter(|&found| self.is_labelable(found)));
        }
        let mut current = self.first_child(label);
        while let Some(node) = current {
            tally.visit()?;
            if self.is_labelable(node) {
                return Some(Some(node));
            }
            current = self.following(node, label);
        }
        Some(None)
    }

    /// Die `label` im Baum von `element`, die es beschriften, in
    /// Baumreihenfolge. Ein Durchlauf: Die `label` ohne `for` warten auf
    /// dem Stapel auf ihren ersten *labelable* Nachkommen, die mit `for`
    /// auf die ersten Elemente je ID.
    fn labels_counted(&self, element: NodeId, tally: &mut Tally<'_>) -> Option<Vec<NodeId>> {
        if !self.is_labelable(element) {
            return Some(Vec::new());
        }
        let mut root = element;
        while let Some(parent) = self.parent(root) {
            tally.visit()?;
            root = parent;
        }
        let mut first_by_id: BTreeMap<&DomString, NodeId> = BTreeMap::new();
        // Je `label` in Baumreihenfolge: sein Element, soweit bekannt.
        let mut labels: Vec<(NodeId, Option<NodeId>)> = Vec::new();
        let mut by_for: Vec<(usize, &DomString)> = Vec::new();
        // Die offenen `label` ohne `for` und ohne Element: Platz in
        // `labels` und die Tiefe, unter der ihr Teilbaum endet.
        let mut waiting: Vec<(usize, usize)> = Vec::new();
        let mut stack = vec![(root, 0usize)];
        while let Some((current, depth)) = stack.pop() {
            tally.visit()?;
            while waiting.last().is_some_and(|&(_, below)| depth <= below) {
                waiting.pop();
            }
            if let Some(id) = self.element_id(current) {
                first_by_id.entry(id).or_insert(current);
            }
            if self.is_labelable(current) {
                for (index, _) in waiting.drain(..) {
                    if let Some(entry) = labels.get_mut(index) {
                        entry.1 = Some(current);
                    }
                }
            }
            if self.html_name(current) == Some("label") {
                match self.element(current).and_then(|data| data.attribute("for")) {
                    Some(id) => {
                        by_for.push((labels.len(), id));
                        labels.push((current, None));
                    }
                    None => {
                        waiting.push((labels.len(), depth));
                        labels.push((current, None));
                    }
                }
            }
            let mut child = self.last_child(current);
            while let Some(next) = child {
                stack.push((next, depth.saturating_add(1)));
                child = self.previous_sibling(next);
            }
        }
        for (index, id) in by_for {
            tally.add(id.len() / UNITS_PER_NODE)?;
            let control = first_by_id
                .get(id)
                .copied()
                .filter(|&control| self.is_labelable(control));
            if let Some(entry) = labels.get_mut(index) {
                entry.1 = control;
            }
        }
        Some(
            labels
                .into_iter()
                .filter(|&(_, control)| control == Some(element))
                .map(|(label, _)| label)
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Attribute, Namespace};

    fn unlimited(_: usize) -> bool {
        true
    }

    fn element(document: &mut Document, name: &str, attributes: &[(&str, &str)]) -> NodeId {
        let attributes = attributes
            .iter()
            .map(|&(name, value)| Attribute::new(DomString::from(name), DomString::from(value)))
            .collect();
        document.create_element_ns(
            Some(Namespace::Html),
            None,
            DomString::from(name),
            attributes,
        )
    }

    fn append(document: &mut Document, parent: NodeId, child: NodeId) {
        document.append(parent, child).ok();
    }

    fn set(document: &mut Document, node: NodeId, name: &str, value: &str) {
        let index = document
            .attributes(node)
            .iter()
            .position(|attribute| attribute.namespace.is_none() && attribute.local_name == *name);
        match index {
            Some(index) => {
                document.change_attribute(node, index, DomString::from(value));
            }
            None => document.append_attribute(
                node,
                Attribute::new(DomString::from(name), DomString::from(value)),
            ),
        }
    }

    fn unset(document: &mut Document, node: NodeId, name: &str) {
        let index = document
            .attributes(node)
            .iter()
            .position(|attribute| attribute.namespace.is_none() && attribute.local_name == *name);
        if let Some(index) = index {
            document.remove_attribute_at(node, index);
        }
    }

    fn owner(document: &Document, element: NodeId) -> Option<NodeId> {
        document.form_owner(element, &mut unlimited).flatten()
    }

    fn elements(document: &Document, form: NodeId) -> Vec<NodeId> {
        document
            .filter_elements(form, &ElementFilter::FormElements, &mut unlimited)
            .unwrap_or_default()
    }

    #[test]
    fn owners_follow_ancestors_and_the_form_attribute() {
        let mut document = Document::new();
        let root = document.root();
        let html = element(&mut document, "html", &[]);
        append(&mut document, root, html);
        let form = element(&mut document, "form", &[("id", "f")]);
        let other = element(&mut document, "form", &[("id", "g")]);
        append(&mut document, html, form);
        append(&mut document, html, other);
        let inside = element(&mut document, "input", &[]);
        let by_attribute = element(&mut document, "input", &[("form", "g")]);
        let image = element(&mut document, "input", &[("type", "image")]);
        let img = element(&mut document, "img", &[]);
        append(&mut document, form, inside);
        append(&mut document, form, by_attribute);
        append(&mut document, form, image);
        append(&mut document, form, img);
        assert_eq!(owner(&document, inside), Some(form));
        assert_eq!(owner(&document, by_attribute), Some(other));
        assert_eq!(owner(&document, img), Some(form));
        assert_eq!(elements(&document, form), [inside]);
        assert_eq!(elements(&document, other), [by_attribute]);
        // Eine ID, die vorher kommt, gewinnt; dann ist es kein `form`.
        let div = element(&mut document, "div", &[("id", "g")]);
        document.insert_before(html, div, Some(form)).ok();
        assert_eq!(owner(&document, by_attribute), None);
        document.remove(div);
        assert_eq!(owner(&document, by_attribute), Some(other));
        // Außerhalb des Dokuments gilt das Attribut nicht.
        document.remove(form);
        assert_eq!(owner(&document, by_attribute), Some(form));
        assert_eq!(elements(&document, form), [inside, by_attribute]);
    }

    #[test]
    fn parser_owners_last_until_reset() {
        let mut document = Document::new();
        let root = document.root();
        let html = element(&mut document, "html", &[]);
        append(&mut document, root, html);
        let container = element(&mut document, "div", &[]);
        let form = element(&mut document, "form", &[]);
        let table = element(&mut document, "table", &[]);
        append(&mut document, html, container);
        append(&mut document, container, form);
        append(&mut document, container, table);
        let input = element(&mut document, "input", &[]);
        document.set_parser_form_owner(input, form, table);
        append(&mut document, table, input);
        assert_eq!(owner(&document, input), Some(form));
        assert_eq!(elements(&document, form), [input]);
        // Zusammen mit dem `form` bewegt, bleibt die Zuordnung.
        let wrapper = element(&mut document, "div", &[]);
        append(&mut document, html, wrapper);
        append(&mut document, wrapper, container);
        assert_eq!(owner(&document, input), Some(form));
        // Allein entfernt, folgt der Besitzer aus dem Baum.
        document.remove(input);
        assert_eq!(owner(&document, input), None);
        append(&mut document, table, input);
        assert_eq!(owner(&document, input), None);
        // Entfernt der Parser das `form`, verlieren die übrigen es.
        let second = element(&mut document, "input", &[]);
        document.set_parser_form_owner(second, form, table);
        append(&mut document, table, second);
        assert_eq!(owner(&document, second), Some(form));
        document.remove(form);
        assert_eq!(owner(&document, second), None);
        assert!(!document.has_parser_form_owners());
        // Ein Attribut `form` setzt den Besitzer neu.
        let third = element(&mut document, "input", &[]);
        let form = element(&mut document, "form", &[]);
        append(&mut document, html, form);
        document.set_parser_form_owner(third, form, html);
        append(&mut document, html, third);
        set(&mut document, third, "form", "x");
        unset(&mut document, third, "form");
        assert_eq!(owner(&document, third), None);
    }

    #[test]
    fn named_items_and_past_names() {
        let mut document = Document::new();
        let root = document.root();
        let form = element(&mut document, "form", &[]);
        append(&mut document, root, form);
        let a = element(&mut document, "input", &[("name", "x"), ("id", "a")]);
        let b = element(&mut document, "input", &[("name", "x")]);
        let img = element(&mut document, "img", &[("name", "pic")]);
        append(&mut document, form, a);
        append(&mut document, form, b);
        append(&mut document, form, img);
        let name = |text: &str| DomString::from(text);
        assert_eq!(
            document.form_named_item(form, &name("x"), &mut unlimited),
            Some(FormNamed::List)
        );
        assert_eq!(
            document.form_named_item(form, &name("a"), &mut unlimited),
            Some(FormNamed::Element(a))
        );
        assert_eq!(
            document.form_named_item(form, &name("pic"), &mut unlimited),
            Some(FormNamed::Element(img))
        );
        // Umbenannt, bleibt der alte Name.
        set(&mut document, a, "id", "c");
        assert_eq!(
            document.form_named_item(form, &name("a"), &mut unlimited),
            Some(FormNamed::Element(a))
        );
        assert_eq!(
            document.form_supported_names(form, &mut unlimited),
            Some(vec![name("c"), name("x"), name("a"), name("pic")])
        );
        // Verlässt das Element das Formular, verschwindet der Eintrag.
        document.remove(a);
        assert_eq!(
            document.form_named_item(form, &name("a"), &mut unlimited),
            Some(FormNamed::None)
        );
    }

    #[test]
    fn past_names_end_when_the_owner_changes() {
        let mut document = Document::new();
        let root = document.root();
        let html = element(&mut document, "html", &[]);
        append(&mut document, root, html);
        let form = element(&mut document, "form", &[("id", "f")]);
        let other = element(&mut document, "form", &[("id", "g")]);
        append(&mut document, html, form);
        append(&mut document, html, other);
        let input = element(&mut document, "input", &[("name", "old")]);
        append(&mut document, form, input);
        let name = |text: &str| DomString::from(text);
        let named = |document: &mut Document, text: &str| {
            document.form_named_item(form, &name(text), &mut unlimited)
        };
        let remember = |document: &mut Document, text: &str| {
            set(document, input, "name", text);
            assert_eq!(named(document, text), Some(FormNamed::Element(input)));
        };
        // Entfernt und wieder eingefügt, bevor jemand nachschlägt: Der
        // Besitzer hat gewechselt, der alte Name ist weg.
        remember(&mut document, "old");
        set(&mut document, input, "name", "new");
        document.remove(input);
        append(&mut document, form, input);
        assert_eq!(named(&mut document, "old"), Some(FormNamed::None));
        // Ebenso über das Attribut `form` hin und zurück.
        remember(&mut document, "old");
        set(&mut document, input, "name", "new");
        set(&mut document, input, "form", "g");
        unset(&mut document, input, "form");
        assert_eq!(named(&mut document, "old"), Some(FormNamed::None));
        // Mit seinem `form` bewegt, bleibt der Besitzer und der Name.
        remember(&mut document, "old");
        set(&mut document, input, "name", "new");
        document.remove(form);
        append(&mut document, html, form);
        assert_eq!(named(&mut document, "old"), Some(FormNamed::Element(input)));
        // Ein Element in der Map zählt beim Messen wie eine `option`: Seine
        // Schritte gehen durch den ganzen Baum.
        assert_eq!(document.measure_node(input).options, 1);
        assert!(document.may_forget_past_names(input, &name("form")));
        document.remove(input);
        assert_eq!(document.measure_node(input).options, 0);
        assert!(document.past_names.is_empty() && document.past_name_index.is_empty());
    }

    #[test]
    fn labels_find_their_controls() {
        let mut document = Document::new();
        let root = document.root();
        let body = element(&mut document, "body", &[]);
        append(&mut document, root, body);
        let wrapping = element(&mut document, "label", &[]);
        let input = element(&mut document, "input", &[("id", "i")]);
        let second = element(&mut document, "input", &[]);
        append(&mut document, body, wrapping);
        append(&mut document, wrapping, input);
        append(&mut document, wrapping, second);
        let pointing = element(&mut document, "label", &[("for", "i")]);
        let hidden = element(&mut document, "input", &[("type", "hidden"), ("id", "h")]);
        let to_hidden = element(&mut document, "label", &[("for", "h")]);
        append(&mut document, body, pointing);
        append(&mut document, body, hidden);
        append(&mut document, body, to_hidden);
        let control = |label| document.labeled_control(label, &mut unlimited).flatten();
        assert_eq!(control(wrapping), Some(input));
        assert_eq!(control(pointing), Some(input));
        assert_eq!(control(to_hidden), None);
        let labels = |element| {
            document
                .filter_elements(element, &ElementFilter::Labels, &mut unlimited)
                .unwrap_or_default()
        };
        assert_eq!(labels(input), [wrapping, pointing]);
        assert_eq!(labels(second), []);
        assert_eq!(labels(hidden), []);
    }
}
