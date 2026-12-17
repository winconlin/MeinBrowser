//! Slots und Slottables (DOM Standard, Abschnitte 4.2.2.1 bis 4.2.2.5):
//! *find a slot*, *find slottables*, *find flattened slottables*, die
//! Zuordnung (*assign slottables*, *assign slottables for a tree*, *assign
//! a slot*) und *signal a slot change*.
//!
//! Ein Slot ist ein HTML-Element `slot`, ein Slottable ein Element oder
//! Textknoten. Der Name eines Slottable ist sein Attribut `slot`, der
//! eines Slots sein Attribut `name`, beide ohne Namensraum; die *attribute
//! change steps* des Standards setzen sie genau so, also liest das Modul
//! sie aus den Attributen. Je Slot merkt sich das Dokument seine *assigned
//! nodes* und *manually assigned nodes*, je Slottable sein *assigned slot*
//! und seine *manual slot assignment*.
//!
//! Der Standard rechnet die Zuordnung Slot für Slot und Knoten für Knoten.
//! Hier entsteht sie für einen ganzen Baum in einem Durchlauf über seine
//! Slots und die Kinder des Host: Jeder Slottable gehört zum ersten Slot
//! seines Namens. Das Ergebnis ist dasselbe, denn zwischen zwei Änderungen
//! hat jeder Slot genau die Knoten, die *find slottables* für ihn findet;
//! eine Einfügung ändert die Zuordnung also nur, wenn sie ein Kind eines
//! Host oder einen Slot bringt. Die besuchten Knoten zählen in
//! [`Document::take_slot_work`], denn Skripte bezahlen sie erst danach,
//! und in [`Document::visits`] für den Parser.
//!
//! Gemeldete Slots sammelt [`Document::take_signal_slots`]; das Ereignis
//! `slotchange` feuert der Host in seiner Mikroaufgabe (*notify mutation
//! observers*).

use std::collections::{BTreeMap, BTreeSet};

use mb_base::DomString;

use crate::{Document, NodeId, NodeKind, SlotAssignment};

/// Der Name ohne Attribut.
static EMPTY_NAME: DomString = DomString::new();

/// Die Knoten eines Slots.
#[derive(Clone, Debug, Default)]
pub(crate) struct SlotState {
    /// *assigned nodes* samt denen aus `removed`. Verlässt ein Knoten den
    /// Host, bleibt er hier stehen, bis die Liste neu entsteht oder zur
    /// Hälfte aus solchen Einträgen besteht. So kostet das Leeren eines
    /// Host mit vielen Kindern nicht das Quadrat ihrer Zahl.
    assigned: Vec<NodeId>,
    /// Die Einträge von `assigned`, die nicht mehr gelten.
    removed: BTreeSet<NodeId>,
    /// *manually assigned nodes*, für `assign()`.
    manual: Vec<NodeId>,
}

impl Document {
    /// Ob der Knoten ein Slot ist, also ein HTML-Element `slot`.
    pub fn is_slot(&self, node: NodeId) -> bool {
        self.html_name(node) == Some("slot")
    }

    /// Ob der Knoten ein Slottable ist: ein Element oder Textknoten.
    pub fn is_slottable(&self, node: NodeId) -> bool {
        matches!(
            self.kind(node),
            Some(NodeKind::Element | NodeKind::Text | NodeKind::CdataSection)
        )
    }

    /// Der Name eines Slottable (sein Attribut `slot`) oder eines Slots
    /// (sein Attribut `name`); fehlt das Attribut, ist er leer.
    fn slottable_name(&self, node: NodeId) -> &DomString {
        self.element(node)
            .and_then(|element| element.attribute("slot"))
            .unwrap_or(&EMPTY_NAME)
    }

    fn slot_name(&self, slot: NodeId) -> &DomString {
        self.element(slot)
            .and_then(|element| element.attribute("name"))
            .unwrap_or(&EMPTY_NAME)
    }

    /// Zählt `count` besuchte Knoten für [`Document::take_slot_work`] und,
    /// für die Arbeitsgrenze des Parsers, in [`Document::visits`].
    fn slot_visit(&self, count: usize) {
        self.visit(count);
        let count = u64::try_from(count).unwrap_or(u64::MAX);
        self.slot_work
            .set(self.slot_work.get().saturating_add(count));
    }

    /// Die Knoten, die die Slot-Zuordnung seit dem letzten Aufruf besucht
    /// hat; der Host bezahlt sie.
    pub fn take_slot_work(&self) -> u64 {
        self.slot_work.replace(0)
    }

    /// Die Slots, deren Änderung seit dem letzten Aufruf gemeldet wurde
    /// (*signal slots*), in der Reihenfolge der Meldung. Das sind die
    /// Schritte 1, 3 und 4 von *notify mutation observers*: Danach steht
    /// die Mikroaufgabe nicht mehr an.
    pub fn take_signal_slots(&mut self) -> Vec<NodeId> {
        self.mutation_observer_microtask_queued = false;
        std::mem::take(&mut self.signal_slots)
    }

    /// *queue a mutation observer microtask*, soweit es das Dokument
    /// betrifft: Sind Slots gemeldet und steht die Mikroaufgabe noch nicht
    /// an, steht sie danach an, und der Host muss sie einreihen; dann
    /// kommt der erste gemeldete Slot zurück.
    pub fn queue_mutation_observer_microtask(&mut self) -> Option<NodeId> {
        if self.mutation_observer_microtask_queued {
            return None;
        }
        let first = self.signal_slots.first().copied()?;
        self.mutation_observer_microtask_queued = true;
        Some(first)
    }

    /// Die Wurzel von `node`; jeder Schritt zählt.
    fn counted_root(&self, node: NodeId) -> NodeId {
        let mut current = node;
        while let Some(parent) = self.parent(current) {
            self.slot_visit(1);
            current = parent;
        }
        current
    }

    /// *assigned nodes* eines Slots.
    pub fn assigned_nodes(&self, slot: NodeId) -> Vec<NodeId> {
        let Some(state) = self.slot_states.get(&slot) else {
            return Vec::new();
        };
        self.slot_visit(state.assigned.len());
        if state.removed.is_empty() {
            return state.assigned.clone();
        }
        state
            .assigned
            .iter()
            .copied()
            .filter(|node| !state.removed.contains(node))
            .collect()
    }

    /// Ob ein Slot *assigned nodes* hat.
    pub fn has_assigned_nodes(&self, slot: NodeId) -> bool {
        self.slot_states
            .get(&slot)
            .is_some_and(|state| state.assigned.len() > state.removed.len())
    }

    /// *assigned slot* eines Slottable, `None`, wenn er nicht *assigned*
    /// ist.
    pub fn assigned_slot(&self, slottable: NodeId) -> Option<NodeId> {
        self.assigned_slots.get(&slottable).copied()
    }

    /// Die Slots unter den inklusiven Nachkommen von `root`, in
    /// Baumreihenfolge (ohne Template-Inhalte und Shadow Trees darunter).
    fn slots_in(&self, root: NodeId) -> Vec<NodeId> {
        let mut slots = Vec::new();
        let mut current = Some(root);
        while let Some(node) = current {
            self.slot_visit(1);
            if self.is_slot(node) {
                slots.push(node);
            }
            current = self.following(node, root);
        }
        slots
    }

    /// Der erste Slot in Baumreihenfolge unter den Nachkommen von
    /// `shadow` mit dem Namen `name`.
    fn first_slot_named(&self, shadow: NodeId, name: &DomString) -> Option<NodeId> {
        let mut current = self.following(shadow, shadow);
        while let Some(node) = current {
            self.slot_visit(1);
            if self.is_slot(node) && self.slot_name(node) == name {
                return Some(node);
            }
            current = self.following(node, shadow);
        }
        None
    }

    /// *find a slot*: der Slot, dem `slottable` zugeordnet wird; mit
    /// `open` nur in einem offenen Shadow Tree.
    pub fn find_a_slot(&self, slottable: NodeId, open: bool) -> Option<NodeId> {
        let parent = self.parent(slottable)?;
        let shadow = self.shadow_root(parent)?;
        let data = self.shadow_root_data(shadow)?;
        if open && data.mode != crate::ShadowRootMode::Open {
            return None;
        }
        match data.slot_assignment {
            SlotAssignment::Manual => {
                let slot = self.manual_slot_assignments.get(&slottable).copied()?;
                let listed = self
                    .slot_states
                    .get(&slot)
                    .is_some_and(|state| state.manual.contains(&slottable));
                (listed && self.counted_root(slot) == shadow).then_some(slot)
            }
            SlotAssignment::Named => self.first_slot_named(shadow, self.slottable_name(slottable)),
        }
    }

    /// *find slottables*: die Knoten, die `slot` zugeordnet werden.
    pub fn find_slottables(&self, slot: NodeId) -> Vec<NodeId> {
        let root = self.counted_root(slot);
        let Some(host) = self.shadow_host(root) else {
            return Vec::new();
        };
        let Some(data) = self.shadow_root_data(root) else {
            return Vec::new();
        };
        match data.slot_assignment {
            SlotAssignment::Manual => {
                let manual = self
                    .slot_states
                    .get(&slot)
                    .map_or(&[][..], |state| state.manual.as_slice());
                self.slot_visit(manual.len());
                manual
                    .iter()
                    .copied()
                    .filter(|&node| self.parent(node) == Some(host))
                    .collect()
            }
            SlotAssignment::Named => {
                // Ein Kind des Host mit diesem Namen gehört zum ersten Slot
                // des Namens; ist `slot` das nicht, bekommt er keins.
                let name = self.slot_name(slot);
                if self.first_slot_named(root, name) != Some(slot) {
                    return Vec::new();
                }
                self.children(host)
                    .inspect(|_| self.slot_visit(1))
                    .filter(|&child| self.is_slottable(child) && self.slottable_name(child) == name)
                    .collect()
            }
        }
    }

    /// Die Slottables unter den Kindern von `slot`, sein Ersatzinhalt.
    fn slottable_children(&self, slot: NodeId) -> Vec<NodeId> {
        self.children(slot)
            .inspect(|_| self.slot_visit(1))
            .filter(|&child| self.is_slottable(child))
            .collect()
    }

    /// *find flattened slottables*: die Knoten von `slot`, wobei
    /// zugeordnete Slots (oder Slots im Ersatzinhalt) durch ihre eigenen
    /// ersetzt werden. Ohne Rekursion: ein Stapel der Listen, die gerade
    /// abgearbeitet werden. Die Knoten eines Slots sind seine *assigned
    /// nodes*, wie sie *find slottables* fände (siehe oben). Ob ein Slot in
    /// einem Shadow Tree liegt, fragt es je Elternknoten einmal, denn alle
    /// Knoten einer Liste haben denselben; die Wurzeln merkt es sich, so
    /// wächst der Weg nicht mit Tiefe mal Zahl der Slots.
    pub fn find_flattened_slottables(&self, slot: NodeId) -> Vec<NodeId> {
        let mut result = Vec::new();
        let mut roots = BTreeMap::new();
        if !self.in_shadow_tree(slot, &mut roots) {
            return result;
        }
        let own = |slot: NodeId| {
            let assigned = self.assigned_nodes(slot);
            if assigned.is_empty() {
                self.slottable_children(slot)
            } else {
                assigned
            }
        };
        let mut stack = vec![(own(slot), 0usize, None::<bool>)];
        while let Some((nodes, index, in_shadow)) = stack.last_mut() {
            let Some(&node) = nodes.get(*index) else {
                stack.pop();
                continue;
            };
            *index = index.saturating_add(1);
            self.slot_visit(1);
            let nested = self.is_slot(node)
                && *in_shadow.get_or_insert_with(|| self.in_shadow_tree(node, &mut roots));
            if nested {
                stack.push((own(node), 0, None));
            } else {
                result.push(node);
            }
        }
        result
    }

    /// Ob die Wurzel von `node` ein Shadow Root ist. `roots` merkt sich die
    /// Wurzel jedes besuchten Vorfahren.
    fn in_shadow_tree(&self, node: NodeId, roots: &mut BTreeMap<NodeId, NodeId>) -> bool {
        let mut path = Vec::new();
        let mut current = node;
        let root = loop {
            if let Some(&root) = roots.get(&current) {
                break root;
            }
            path.push(current);
            self.slot_visit(1);
            match self.parent(current) {
                Some(parent) => current = parent,
                None => break current,
            }
        };
        for visited in path {
            roots.insert(visited, root);
        }
        self.is_shadow_root(root)
    }

    /// *signal a slot change*: `slot` kommt einmal auf die Liste der zu
    /// meldenden Slots.
    fn signal_slot_change(&mut self, slot: NodeId) {
        if !self.signal_slots.contains(&slot) {
            self.signal_slots.push(slot);
        }
    }

    /// Der Rest von *assign slottables*, wenn die neuen Knoten von `slot`
    /// schon feststehen: melden, wenn sie sich ändern, dann setzen. Knoten,
    /// die `slot` verlieren, sind danach nicht mehr *assigned*, wie in den
    /// Browsern; der Standard lässt ihr *assigned slot* stehen, bis ein
    /// anderer Slot sie bekommt, und schickte Ereignisse sonst durch einen
    /// Slot, der sie nicht mehr hat.
    fn assign_slottables_with(&mut self, slot: NodeId, slottables: Vec<NodeId>) {
        let old = self.assigned_nodes(slot);
        if old == slottables {
            return;
        }
        self.signal_slot_change(slot);
        self.slot_visit(old.len().saturating_add(slottables.len()));
        let new = slottables.clone();
        let state = self.slot_states.entry(slot).or_default();
        state.removed.clear();
        state.assigned = slottables;
        let kept: BTreeSet<NodeId> = new.iter().copied().collect();
        for node in old {
            if !kept.contains(&node) && self.assigned_slots.get(&node) == Some(&slot) {
                self.assigned_slots.remove(&node);
            }
        }
        for node in new {
            self.assigned_slots.insert(node, slot);
        }
        self.forget_empty_slot(slot);
    }

    /// Ein Slot ohne Knoten braucht keinen Eintrag.
    fn forget_empty_slot(&mut self, slot: NodeId) {
        if self.slot_states.get(&slot).is_some_and(|state| {
            state.assigned.len() == state.removed.len() && state.manual.is_empty()
        }) {
            self.slot_states.remove(&slot);
        }
    }

    /// *assign slottables* für `slot`.
    fn assign_slottables(&mut self, slot: NodeId) {
        let slottables = self.find_slottables(slot);
        self.assign_slottables_with(slot, slottables);
    }

    /// *assign slottables for a tree*: für jeden Slot unter den inklusiven
    /// Nachkommen von `root` in Baumreihenfolge, in einem Durchlauf.
    pub(crate) fn assign_slottables_for_tree(&mut self, root: NodeId) {
        let slots = self.slots_in(root);
        if slots.is_empty() {
            return;
        }
        let mut lists = self.tree_assignment(root, &slots);
        for slot in slots {
            let slottables = lists.remove(&slot).unwrap_or_default();
            self.assign_slottables_with(slot, slottables);
        }
    }

    /// Die Knoten aller `slots` des Baums von `root` nach *find
    /// slottables*; Slots ohne Knoten fehlen.
    fn tree_assignment(&self, root: NodeId, slots: &[NodeId]) -> BTreeMap<NodeId, Vec<NodeId>> {
        let mut lists: BTreeMap<NodeId, Vec<NodeId>> = BTreeMap::new();
        let (Some(host), Some(data)) = (self.shadow_host(root), self.shadow_root_data(root)) else {
            return lists;
        };
        match data.slot_assignment {
            SlotAssignment::Manual => {
                for &slot in slots {
                    let manual = self
                        .slot_states
                        .get(&slot)
                        .map_or(&[][..], |state| state.manual.as_slice());
                    self.slot_visit(manual.len());
                    let found: Vec<NodeId> = manual
                        .iter()
                        .copied()
                        .filter(|&node| self.parent(node) == Some(host))
                        .collect();
                    if !found.is_empty() {
                        lists.insert(slot, found);
                    }
                }
            }
            SlotAssignment::Named => {
                let first = self.first_slots_by_name(slots);
                for child in self.children(host) {
                    self.slot_visit(1);
                    if self.is_slottable(child)
                        && let Some(&slot) = first.get(self.slottable_name(child))
                    {
                        lists.entry(slot).or_default().push(child);
                    }
                }
            }
        }
        lists
    }

    /// Je Name der erste der `slots` (in Baumreihenfolge) mit diesem Namen.
    fn first_slots_by_name<'d>(&'d self, slots: &[NodeId]) -> BTreeMap<&'d DomString, NodeId> {
        let mut first = BTreeMap::new();
        for &slot in slots {
            first.entry(self.slot_name(slot)).or_insert(slot);
        }
        first
    }

    /// *assign a slot* für `slottable`.
    fn assign_a_slot(&mut self, slottable: NodeId) {
        if let Some(slot) = self.find_a_slot(slottable, false) {
            self.assign_slottables(slot);
        }
    }

    /// Die Slot-Schritte von *insert* (Schritte 7.3 bis 7.5) für alle
    /// `nodes`, die eben in `parent` kamen. `brings_slots` sagt, ob unter
    /// ihnen oder ihren Nachkommen ein Slot ist.
    ///
    /// Gehen Kinder in einen Host, bekommen ihre Slots ihre Knoten neu, in
    /// der Reihenfolge, in der die Kinder sie zuerst treffen, so wie
    /// *assign a slot* Kind für Kind. Der Standard tut das nur bei der
    /// Zuordnung nach Namen; die Browser und die Web Platform Tests auch
    /// bei `assign()`, sonst bliebe ein Knoten, der erst nach `assign()`
    /// in den Host kommt, ohne Slot. Ohne Slot unter den neuen Knoten
    /// ändert *assign slottables for a tree* nichts (siehe oben), sonst
    /// läuft es einmal für den ganzen Baum. Ohne Knoten (ein leeres
    /// Fragment) ändert sich nichts, wie *insert* Schritt 3.
    pub(crate) fn slots_after_insertion(
        &mut self,
        parent: NodeId,
        nodes: &[NodeId],
        brings_slots: bool,
    ) {
        if nodes.is_empty() {
            return;
        }
        if let Some(shadow) = self.shadow_root(parent)
            && nodes.iter().any(|&node| self.is_slottable(node))
        {
            let slots = self.slots_in(shadow);
            let touched = self.slots_touched_by(shadow, &slots, nodes);
            if !touched.is_empty() {
                let mut lists = self.tree_assignment(shadow, &slots);
                for slot in touched {
                    let slottables = lists.remove(&slot).unwrap_or_default();
                    self.assign_slottables_with(slot, slottables);
                }
            }
        }
        self.signal_empty_slot_parent(parent);
        if brings_slots {
            let root = self.counted_root(parent);
            self.assign_slottables_for_tree(root);
        }
    }

    /// Die Slots aus `slots` (denen des Shadow Tree `shadow`), die *find a
    /// slot* für die Slottables unter `nodes` findet, je einmal in der
    /// Reihenfolge des ersten Treffers.
    fn slots_touched_by(&self, shadow: NodeId, slots: &[NodeId], nodes: &[NodeId]) -> Vec<NodeId> {
        let mut touched = Vec::new();
        let named = self
            .shadow_root_data(shadow)
            .is_some_and(|data| data.slot_assignment == SlotAssignment::Named);
        let (first, own) = if named {
            (self.first_slots_by_name(slots), BTreeSet::new())
        } else {
            (BTreeMap::new(), slots.iter().copied().collect())
        };
        for &node in nodes {
            self.slot_visit(1);
            if !self.is_slottable(node) {
                continue;
            }
            let slot = if named {
                first.get(self.slottable_name(node)).copied()
            } else {
                self.manual_slot_assignments
                    .get(&node)
                    .copied()
                    .filter(|slot| own.contains(slot))
            };
            if let Some(slot) = slot
                && !touched.contains(&slot)
            {
                touched.push(slot);
            }
        }
        touched
    }

    /// Schritt 7.4 von *insert* und Schritt 7 von *remove*: Ändert sich
    /// der Ersatzinhalt eines Slots in einem Shadow Tree, der keine Knoten
    /// hat, wird er gemeldet.
    fn signal_empty_slot_parent(&mut self, parent: NodeId) {
        if self.is_slot(parent)
            && !self.has_assigned_nodes(parent)
            && self.is_shadow_root(self.counted_root(parent))
        {
            self.signal_slot_change(parent);
        }
    }

    /// Die Slot-Schritte von *remove* (Schritte 6 bis 8), nachdem `node`
    /// aus `parent` genommen wurde. War `node` zugeordnet, verliert sein
    /// Slot nur ihn: Die Slots dieses Baums und die übrigen Kinder des
    /// Host bleiben, wie sie waren, denn `node` lag im Baum des Host, nicht
    /// in dem des Slots. Der Eintrag in der Liste des Slots gilt damit
    /// nicht mehr (siehe [`SlotState`]).
    pub(crate) fn slots_after_removal(&mut self, node: NodeId, parent: NodeId, held_slots: bool) {
        if let Some(slot) = self.assigned_slots.remove(&node) {
            self.signal_slot_change(slot);
            let mut compacted = 0;
            if let Some(state) = self.slot_states.get_mut(&slot) {
                state.removed.insert(node);
                if state.removed.len().saturating_mul(2) > state.assigned.len() {
                    compacted = state.assigned.len();
                    let removed = std::mem::take(&mut state.removed);
                    state.assigned.retain(|listed| !removed.contains(listed));
                }
            }
            self.slot_visit(compacted);
            self.forget_empty_slot(slot);
        }
        self.signal_empty_slot_parent(parent);
        if held_slots {
            let root = self.counted_root(parent);
            self.assign_slottables_for_tree(root);
            self.assign_slottables_for_tree(node);
        }
    }

    /// Die *attribute change steps* für `slot` an einem Slottable und
    /// `name` an einem Slot. Ob sich der Wert wirklich änderte, prüft das
    /// nicht: Mit dem alten Wert fänden die Schritte dieselben Knoten und
    /// meldeten nichts.
    pub(crate) fn slot_attribute_changed(&mut self, element: NodeId, local_name: &DomString) {
        if *local_name == *"slot" {
            if let Some(slot) = self.assigned_slot(element) {
                self.assign_slottables(slot);
            }
            self.assign_a_slot(element);
        } else if *local_name == *"name" && self.is_slot(element) {
            let root = self.counted_root(element);
            self.assign_slottables_for_tree(root);
        }
    }

    /// `assign(...nodes)` an einem `slot` (HTML, Abschnitt 4.12.4): Die
    /// Knoten werden die *manually assigned nodes* von `slot`, jeder nur
    /// einmal, und verlassen dafür die Liste eines anderen Slots. Danach
    /// ordnet es den Baum von `slot` neu zu und, wie die Browser und die
    /// Web Platform Tests, auch jeden anderen Slot, der so Knoten verlor;
    /// der Standard ließe einen solchen in einem anderen Baum stehen.
    pub fn assign_slot_manually(&mut self, slot: NodeId, nodes: &[NodeId]) {
        let previous = self
            .slot_states
            .get(&slot)
            .map(|state| state.manual.clone())
            .unwrap_or_default();
        self.slot_visit(previous.len().saturating_add(nodes.len()));
        for node in previous {
            if self.manual_slot_assignments.get(&node) == Some(&slot) {
                self.manual_slot_assignments.remove(&node);
            }
        }
        let mut set = Vec::new();
        let mut seen = BTreeSet::new();
        let mut taken: BTreeMap<NodeId, BTreeSet<NodeId>> = BTreeMap::new();
        for &node in nodes {
            if let Some(other) = self.manual_slot_assignments.insert(node, slot)
                && other != slot
            {
                taken.entry(other).or_default().insert(node);
            }
            if seen.insert(node) {
                set.push(node);
            }
        }
        for (&other, gone) in &taken {
            if let Some(state) = self.slot_states.get_mut(&other) {
                let listed = state.manual.len();
                state.manual.retain(|node| !gone.contains(node));
                self.slot_visit(listed);
            }
            self.forget_empty_slot(other);
        }
        self.slot_states.entry(slot).or_default().manual = set;
        self.forget_empty_slot(slot);
        let root = self.counted_root(slot);
        self.assign_slottables_for_tree(root);
        for other in taken.into_keys() {
            self.assign_slottables(other);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Attribute, Namespace, ShadowRoot, ShadowRootMode};

    fn element(document: &mut Document, name: &str) -> NodeId {
        document.create_element(Some(Namespace::Html), DomString::from(name), Vec::new())
    }

    fn text(document: &mut Document, data: &str) -> NodeId {
        document.create_text(DomString::from(data))
    }

    /// Setzt ein Attribut ohne Namensraum, neu oder geändert.
    fn set(document: &mut Document, node: NodeId, name: &str, value: &str) {
        let index = document.element(node).and_then(|element| {
            element.attributes.iter().position(|attribute| {
                attribute.namespace.is_none() && attribute.local_name == *name
            })
        });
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

    fn shadow(
        document: &mut Document,
        host: NodeId,
        mode: ShadowRootMode,
        assignment: SlotAssignment,
    ) -> NodeId {
        let mut init = ShadowRoot::new(mode);
        init.slot_assignment = assignment;
        document.attach_shadow(host, init).expect("Shadow Root")
    }

    /// Ein Host im Dokument mit offenem Shadow Root.
    fn host(document: &mut Document, assignment: SlotAssignment) -> (NodeId, NodeId) {
        let html = element(document, "html");
        let body = element(document, "body");
        document.append(document.root(), html).expect("einfügen");
        document.append(html, body).expect("einfügen");
        let host = element(document, "div");
        document.append(body, host).expect("einfügen");
        let shadow = shadow(document, host, ShadowRootMode::Open, assignment);
        (host, shadow)
    }

    #[test]
    fn children_go_to_the_first_slot_of_their_name() {
        let mut document = Document::new();
        let (host, shadow) = host(&mut document, SlotAssignment::Named);
        let a = element(&mut document, "slot");
        let b = element(&mut document, "slot");
        let named = element(&mut document, "slot");
        set(&mut document, named, "name", "x");
        for slot in [a, b, named] {
            document.append(shadow, slot).expect("einfügen");
        }
        let text = text(&mut document, "t");
        let p = element(&mut document, "p");
        let q = element(&mut document, "p");
        set(&mut document, q, "slot", "x");
        for child in [text, p, q] {
            document.append(host, child).expect("einfügen");
        }
        assert_eq!(document.assigned_nodes(a), [text, p]);
        assert!(document.assigned_nodes(b).is_empty());
        assert_eq!(document.assigned_nodes(named), [q]);
        assert_eq!(document.assigned_slot(q), Some(named));
        assert_eq!(document.find_a_slot(p, true), Some(a));
        // Nimmt `a` den Namen `x`, wird `b` der Standard-Slot und `a` der
        // erste mit `x`.
        document.take_signal_slots();
        set(&mut document, a, "name", "x");
        assert_eq!(document.assigned_nodes(a), [q]);
        assert_eq!(document.assigned_nodes(b), [text, p]);
        assert!(document.assigned_nodes(named).is_empty());
        assert_eq!(document.take_signal_slots(), [a, b, named]);
        // Ein entfernter Knoten verlässt seinen Slot.
        document.remove(p);
        assert_eq!(document.assigned_nodes(b), [text]);
        assert_eq!(document.assigned_slot(p), None);
        assert_eq!(document.take_signal_slots(), [b]);
        assert!(document.take_slot_work() > 0);
    }

    #[test]
    fn fallback_changes_and_moved_slots_are_signalled() {
        let mut document = Document::new();
        let (host, shadow) = host(&mut document, SlotAssignment::Named);
        let slot = element(&mut document, "slot");
        document.append(shadow, slot).expect("einfügen");
        document.take_signal_slots();
        // Ersatzinhalt eines leeren Slots.
        let fallback = text(&mut document, "f");
        document.append(slot, fallback).expect("einfügen");
        assert_eq!(document.take_signal_slots(), [slot]);
        // Ein leeres Fragment ändert nichts.
        let empty = document.create_fragment();
        document.append(slot, empty).expect("einfügen");
        assert!(document.take_signal_slots().is_empty());
        let child = element(&mut document, "span");
        document.append(host, child).expect("einfügen");
        assert_eq!(document.take_signal_slots(), [slot]);
        // Mit Knoten zählt der Ersatzinhalt nicht.
        document.remove(fallback);
        assert!(document.take_signal_slots().is_empty());
        // Verlässt der Slot den Shadow Tree, verliert er seine Knoten.
        document.remove(slot);
        assert!(document.assigned_nodes(slot).is_empty());
        assert_eq!(document.assigned_slot(child), None);
        assert_eq!(document.take_signal_slots(), [slot]);
        assert!(document.find_flattened_slottables(slot).is_empty());
    }

    #[test]
    fn manual_assignment_follows_assign() {
        let mut document = Document::new();
        let (host, shadow) = host(&mut document, SlotAssignment::Manual);
        let first = element(&mut document, "slot");
        let second = element(&mut document, "slot");
        document.append(shadow, first).expect("einfügen");
        document.append(shadow, second).expect("einfügen");
        let a = element(&mut document, "p");
        let b = element(&mut document, "p");
        document.append(host, a).expect("einfügen");
        // Namen zählen nicht.
        assert_eq!(document.find_a_slot(a, false), None);
        document.assign_slot_manually(first, &[b, a, a]);
        assert_eq!(document.assigned_nodes(first), [a]);
        document.append(host, b).expect("einfügen");
        assert_eq!(document.assigned_nodes(first), [b, a]);
        // Ein anderer Slot nimmt `a` weg.
        document.assign_slot_manually(second, &[a]);
        assert_eq!(document.assigned_nodes(first), [b]);
        assert_eq!(document.assigned_nodes(second), [a]);
        assert_eq!(document.find_a_slot(a, true), Some(second));
    }

    #[test]
    fn flattened_slottables_follow_nested_slots() {
        let mut document = Document::new();
        let (outer, outer_shadow) = host(&mut document, SlotAssignment::Named);
        // Im Shadow Tree von `outer` ein Host `inner`, dem ein Slot von
        // `outer` zugeordnet ist.
        let inner = element(&mut document, "div");
        document.append(outer_shadow, inner).expect("einfügen");
        let inner_shadow = shadow(
            &mut document,
            inner,
            ShadowRootMode::Closed,
            SlotAssignment::Named,
        );
        let inner_slot = element(&mut document, "slot");
        document.append(inner_shadow, inner_slot).expect("einfügen");
        let outer_slot = element(&mut document, "slot");
        document.append(inner, outer_slot).expect("einfügen");
        let light = element(&mut document, "b");
        document.append(outer, light).expect("einfügen");
        assert_eq!(document.assigned_nodes(inner_slot), [outer_slot]);
        assert_eq!(document.assigned_nodes(outer_slot), [light]);
        assert_eq!(document.find_flattened_slottables(inner_slot), [light]);
        // Ohne Knoten zählt der Ersatzinhalt von `outer_slot`.
        document.remove(light);
        let fallback = text(&mut document, "f");
        document.append(outer_slot, fallback).expect("einfügen");
        assert_eq!(document.find_flattened_slottables(inner_slot), [fallback]);
        // Im geschlossenen Baum findet `open` nichts.
        assert_eq!(document.find_a_slot(outer_slot, true), None);
        assert_eq!(document.find_a_slot(outer_slot, false), Some(inner_slot));
    }

    #[test]
    fn emptying_a_host_stays_linear_and_correct() {
        let mut document = Document::new();
        let (host, shadow) = host(&mut document, SlotAssignment::Named);
        let slot = element(&mut document, "slot");
        document.append(shadow, slot).expect("einfügen");
        let children: Vec<NodeId> = (0..1000)
            .map(|_| {
                let child = element(&mut document, "span");
                document.append(host, child).expect("einfügen");
                child
            })
            .collect();
        document.take_slot_work();
        for &child in &children {
            document.remove(child);
        }
        // Ohne die liegengelassenen Einträge wären es gut 500.000.
        assert!(document.take_slot_work() < 10_000);
        assert!(document.assigned_nodes(slot).is_empty());
        assert!(!document.has_assigned_nodes(slot));
        // Die Listen stimmen nach jedem Schritt, auch wenn ein entfernter
        // Knoten zurückkommt, bevor seine Liste neu entsteht.
        let few = &children[..6];
        for &child in few {
            document.append(host, child).expect("einfügen");
        }
        document.remove(few[1]);
        document.remove(few[3]);
        assert_eq!(
            document.assigned_nodes(slot),
            [few[0], few[2], few[4], few[5]]
        );
        document.append(host, few[1]).expect("einfügen");
        assert_eq!(
            document.assigned_nodes(slot),
            [few[0], few[2], few[4], few[5], few[1]]
        );
        assert_eq!(document.assigned_slot(few[3]), None);
        assert_eq!(document.assigned_slot(few[1]), Some(slot));
        // Wechselt ein Knoten den Slot, meldet auch der alte, gleich in
        // welcher Reihenfolge die Slots im Baum stehen.
        let other = element(&mut document, "slot");
        set(&mut document, other, "name", "o");
        document
            .insert_before(shadow, other, Some(slot))
            .expect("einfügen");
        document.take_signal_slots();
        set(&mut document, few[0], "slot", "o");
        assert_eq!(document.assigned_nodes(other), [few[0]]);
        assert_eq!(
            document.assigned_nodes(slot),
            [few[2], few[4], few[5], few[1]]
        );
        assert_eq!(document.take_signal_slots(), [slot, other]);
        // Ohne Slot namens `o` hat `few[0]` keinen mehr.
        set(&mut document, other, "name", "");
        assert_eq!(
            document.assigned_nodes(other),
            [few[2], few[4], few[5], few[1]]
        );
        assert!(document.assigned_nodes(slot).is_empty());
        assert_eq!(document.assigned_slot(few[0]), None);
        assert_eq!(document.take_signal_slots(), [other, slot]);
    }
}
