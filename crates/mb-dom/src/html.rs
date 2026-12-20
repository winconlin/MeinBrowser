//! Was der HTML Standard an die Algorithmen des DOM hängt: die Schritte beim
//! Einfügen (*insertion steps*, *post-connection steps*), beim Entfernen
//! (*removing steps*), bei Attributänderungen und wenn der Parser ein Element
//! vom Stapel offener Elemente nimmt, dazu der Zustand der Elemente dafür.
//!
//! Bisher für `select`, `option` und `selectedcontent` (Abschnitt
//! „Forms“): die Auswahl (*selectedness*) und das Spiegeln der gewählten
//! `option` in `selectedcontent`. Für `script` (Abschnitt 4.12.1.1) hält
//! das Dokument die Merkmale *already started*, *parser-inserted* und
//! *force async* ([`ScriptFlags`]) und merkt sich, welche Skripte nach
//! ihren *post-connection steps* oder *children changed steps* vorzubereiten
//! sind ([`Document::take_post_connection`]); vorbereiten und ausführen
//! kann nur, wer JavaScript ausführt. Ebenso meldet es jedes `iframe`, das
//! ins Dokument kommt oder es verlässt (Abschnitt 4.8.5): Die Frames dazu
//! legt der Host an und räumt sie ab ([`Document::take_removed_frames`]). Dazu kommen Zustände, die Selektoren
//! abfragen (*checkedness*, *actually disabled*, *heading level*). Noch nicht
//! umgesetzt: die Formularzuordnung (*reset the form owner*), *process
//! internal resource links*, die Schritte beim Verschieben (*moving steps*,
//! es gibt noch kein `moveBefore()`), das Zurücksetzen eines Formulars,
//! Ereignisse und die Schritte der übrigen Elemente, die der Parser beim
//! Herausnehmen auslöst (`style`, `object`, Medienelemente, `textarea`).
//!
//! Damit Einfügen, Entfernen und Wählen einer `option` nicht jedes Mal alle
//! Optionen eines `select` durchgehen, führt das Dokument je `select` die
//! gewählten Optionen seiner Liste (`selected_options`) und merkt sich, bei
//! welchen alle Optionen abgeschaltet sind (`disabled_option_lists`). In
//! welcher Liste eine `option` steht, bestimmt das Dokument beim Ein- und
//! Aushängen jedes Teilbaums neu, bevor die Schritte dafür laufen
//! (`update_option_lists`); der *cached nearest ancestor select element*
//! folgt erst mit diesen Schritten. Die Liste ergibt sich aus dem Baum, und
//! der Baum ändert sich nur dort. Durchsucht werden die Optionen nur noch,
//! wenn die Reihenfolge zählt (mehrere gewählt) oder die erste mögliche zu
//! wählen ist; diese Wege zählen in [`Document::visits`].

use std::collections::BTreeSet;

use mb_base::DomString;

use crate::input::{InputKind, Selection};
use crate::{Attribute, Document, Namespace, NodeId, Payload};

/// Der Zustand eines HTML-Elements über seine Attribute hinaus.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum State {
    #[default]
    None,
    /// Eine `option`: *selectedness*, *dirtiness* und *cached nearest
    /// ancestor select element*, dazu der `select`, in dessen Liste sie
    /// gerade steht (`listed`). Der Cache folgt erst mit den Schritten
    /// beim Einfügen und Entfernen; `listed` gleich mit dem Baum, denn die
    /// Liste ergibt sich aus dem Baum.
    Option {
        selected: bool,
        dirty: bool,
        select: Option<NodeId>,
        listed: Option<NodeId>,
    },
    /// Ein `selectedcontent` mit seinem Merkmal *disabled*.
    SelectedContent { disabled: bool },
    /// Ein `script`.
    Script(ScriptFlags),
    /// Ein `input`: *checkedness*, *dirty checkedness flag* und
    /// `indeterminate` ([`crate::interaction`]), der Zustand von `type`,
    /// der Wert mit *dirty value flag* und die Auswahl im Text
    /// ([`crate::input`]).
    Input {
        checked: bool,
        dirty: bool,
        indeterminate: bool,
        kind: InputKind,
        value: DomString,
        value_dirty: bool,
        selection: Selection,
    },
    /// Ein `textarea`: der *raw value*, solange er vom Inhalt abweicht,
    /// das *dirty value flag* und die Auswahl im Text.
    TextArea {
        raw: Option<DomString>,
        dirty: bool,
        selection: Selection,
    },
    /// Ein `output` mit seinem *default value override*.
    Output { default_override: Option<DomString> },
}

/// Ein Attribut eines `iframe`, dessen Änderung der Host abarbeitet
/// ([`Document::take_frame_changes`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameAttribute {
    /// `src` wurde gesetzt.
    Src,
    /// `srcdoc` wurde gesetzt oder entfernt.
    Srcdoc,
    /// `name` wurde gesetzt oder entfernt.
    Name,
}

/// Die Merkmale eines HTML-`script` (HTML, Abschnitt 4.12.1.1), die über
/// seine Attribute hinausgehen. *parser document* ist hier nur, ob es eins
/// gibt (*parser-inserted*), denn ein Speicher hält ein Dokument.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScriptFlags {
    /// *already started*: Das Skript ist vorbereitet und läuft nicht noch
    /// einmal.
    pub already_started: bool,
    /// Ob ein Parser es eingefügt hat und noch nicht vorbereitet.
    pub parser_inserted: bool,
    /// *force async*: wahr, außer ein Parser hat es angelegt oder es
    /// bekam das Attribut `async`.
    pub force_async: bool,
    /// *preparation-time document*: das Dokument des Elements, als es
    /// vorbereitet wurde; `None` davor und in einer Kopie. Zieht das
    /// Element bis zur Ausführung in ein anderes Dokument, läuft es nicht
    /// (*execute the script element*, Schritt 2).
    pub preparation_document: Option<NodeId>,
}

impl ScriptFlags {
    /// Was ein HTML- oder XML-Parser an einem `script` setzt, das er
    /// anlegt: *parser document* ist sein Dokument, *force async* falsch.
    pub const PARSER_INSERTED: ScriptFlags = ScriptFlags {
        already_started: false,
        parser_inserted: true,
        force_async: false,
        preparation_document: None,
    };
}

impl State {
    /// Der Zustand eines neuen Elements. Eine `option` mit dem Attribut
    /// `selected` ist gewählt („when the element is created, its selectedness
    /// must be set to true if the element has a selected attribute“).
    pub(crate) fn new(
        namespace: Option<Namespace>,
        local_name: &DomString,
        attributes: &[Attribute],
    ) -> State {
        if namespace != Some(Namespace::Html) {
            return State::None;
        }
        match local_name.as_ascii() {
            Some("option") => State::Option {
                selected: attributes.iter().any(|attribute| {
                    attribute.namespace.is_none() && attribute.local_name == "selected"
                }),
                dirty: false,
                select: None,
                listed: None,
            },
            Some("selectedcontent") => State::SelectedContent { disabled: false },
            // „The checkedness of an input element is initially true if the
            // element has a checked content attribute“.
            Some("input") => State::new_input(attributes),
            Some("textarea") => State::TextArea {
                raw: None,
                dirty: false,
                selection: Selection::default(),
            },
            Some("output") => State::Output {
                default_override: None,
            },
            // *force async* ist anfangs wahr und wird falsch, wenn das
            // Element das Attribut `async` bekommt; ein Element entsteht
            // mit seinen Attributen.
            Some("script") => State::Script(ScriptFlags {
                already_started: false,
                parser_inserted: false,
                force_async: !attributes.iter().any(|attribute| {
                    attribute.namespace.is_none() && attribute.local_name == "async"
                }),
                preparation_document: None,
            }),
            _ => State::None,
        }
    }
}

/// Eine Mikroaufgabe aus den Schritten hier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Microtask {
    /// „Update a select's descendant selectedcontent elements“
    UpdateSelectedcontents(NodeId),
}

/// ASCII-Leerraum (Infra, *ASCII whitespace*) als UTF-16-Code-Unit.
fn is_ascii_whitespace(unit: u16) -> bool {
    matches!(unit, 0x09 | 0x0A | 0x0C | 0x0D | 0x20)
}

/// „Rules for parsing non-negative integers“ über die „rules for parsing
/// integers“. Sehr große Werte bleiben beim größten `u64` stehen; verglichen
/// wird nur mit kleinen Zahlen.
fn parse_non_negative_integer(input: &DomString) -> Option<u64> {
    let mut units = input.code_units().peekable();
    while units.next_if(|&unit| is_ascii_whitespace(unit)).is_some() {}
    let negative = match units.peek() {
        None => return None,
        Some(0x2D) => {
            units.next();
            true
        }
        Some(0x2B) => {
            units.next();
            false
        }
        Some(_) => false,
    };
    let mut value: u64 = 0;
    let mut any_digit = false;
    while let Some(unit) = units.next_if(|unit| (0x30..=0x39).contains(unit)) {
        value = value
            .saturating_mul(10)
            .saturating_add(u64::from(unit.saturating_sub(0x30)));
        any_digit = true;
    }
    // Kein Zeichen oder keine Ziffer nach dem Vorzeichen ist ein Fehler. Von
    // den negativen Werten ist nur null nicht negativ („-0“).
    if !any_digit || (negative && value != 0) {
        return None;
    }
    Some(value)
}

impl Document {
    /// Der lokale Name eines HTML-Elements, wenn er ASCII ist.
    pub(crate) fn html_name(&self, node: NodeId) -> Option<&str> {
        let element = self.element(node)?;
        if element.namespace != Some(Namespace::Html) {
            return None;
        }
        element.local_name.as_ascii()
    }

    pub(crate) fn has_attribute(&self, element: NodeId, name: &str) -> bool {
        self.element(element)
            .is_some_and(|element| element.attribute(name).is_some())
    }

    pub(crate) fn state(&self, node: NodeId) -> Option<&State> {
        Some(&self.element(node)?.state)
    }

    pub(crate) fn state_mut(&mut self, node: NodeId) -> Option<&mut State> {
        let slot = self.slot(node)?;
        match self.payload.get_mut(slot)? {
            Payload::Element(element) => Some(&mut element.state),
            _ => None,
        }
    }

    // Der Zustand von `script`

    /// Die Merkmale eines HTML-`script`; `None` für alles andere.
    pub fn script_flags(&self, script: NodeId) -> Option<ScriptFlags> {
        match self.state(script)? {
            State::Script(flags) => Some(*flags),
            _ => None,
        }
    }

    /// Setzt die Merkmale eines HTML-`script`; für alles andere geschieht
    /// nichts.
    pub fn set_script_flags(&mut self, script: NodeId, flags: ScriptFlags) {
        if let Some(State::Script(current)) = self.state_mut(script) {
            *current = flags;
        }
    }

    /// Die `script`, die seit dem letzten Aufruf vorzubereiten sind, und
    /// die `iframe`, die seitdem in ein Dokument kamen, in der Reihenfolge
    /// ihrer Schritte. Wer Skripte ausführt, ruft das nach jeder Änderung
    /// am Baum und bereitet sie dann vor (*prepare the script element*)
    /// oder legt den Frame an (*the iframe HTML element post-connection
    /// steps*); ob sie noch im Dokument sind, prüft er dabei.
    pub fn take_post_connection(&mut self) -> Vec<NodeId> {
        std::mem::take(&mut self.post_connection)
    }

    /// Ob `script` oder `iframe` auf [`Document::take_post_connection`]
    /// warten.
    pub fn has_post_connection(&self) -> bool {
        !self.post_connection.is_empty()
    }

    /// Die `iframe`, die seit dem letzten Aufruf ein Dokument verlassen
    /// haben (*the iframe HTML element removing steps*): Ihre Frames sind
    /// abzuräumen (*destroy a child navigable*), bevor die Elemente aus
    /// [`Document::take_post_connection`] drankommen.
    pub fn take_removed_frames(&mut self) -> Vec<NodeId> {
        std::mem::take(&mut self.removed_frames)
    }

    /// Ob `iframe` auf [`Document::take_removed_frames`] warten.
    pub fn has_removed_frames(&self) -> bool {
        !self.removed_frames.is_empty()
    }

    /// Die `iframe` im Dokument, deren `src`, `srcdoc` oder `name` sich
    /// seit dem letzten Aufruf geändert hat, in der Reihenfolge der
    /// Änderungen (Abschnitt 4.8.5: Ein Frame navigiert, sein
    /// Browsing-Kontext bekommt einen neuen Namen). Abarbeiten kann das nur
    /// der Host der Frames.
    pub fn take_frame_changes(&mut self) -> Vec<(NodeId, FrameAttribute)> {
        std::mem::take(&mut self.frame_changes)
    }

    /// Ob Änderungen auf [`Document::take_frame_changes`] warten.
    pub fn has_frame_changes(&self) -> bool {
        !self.frame_changes.is_empty()
    }

    /// *The script HTML element post-connection steps*: Ein Skript, das
    /// kein Parser gerade einfügt, ist vorzubereiten.
    fn script_post_connection_steps(&mut self, script: NodeId) {
        if self
            .script_flags(script)
            .is_some_and(|flags| !flags.parser_inserted)
            && self.post_connection.last() != Some(&script)
        {
            self.post_connection.push(script);
        }
    }

    // Der Zustand von `option` und `selectedcontent`

    /// *selectedness* einer `option`; `false` für alles andere.
    pub fn selectedness(&self, option: NodeId) -> bool {
        matches!(
            self.state(option),
            Some(State::Option { selected: true, .. })
        )
    }

    fn set_selectedness(&mut self, option: NodeId, value: bool) {
        let Some(State::Option {
            selected, listed, ..
        }) = self.state_mut(option)
        else {
            return;
        };
        let changed = *selected != value;
        *selected = value;
        let listed = *listed;
        if changed {
            // Die Auswahl steht in `selectedOptions`.
            self.tree_version = self.tree_version.wrapping_add(1);
        }
        if let Some(select) = listed {
            self.note_selected(select, option, value);
        }
    }

    /// Führt `selected_options` nach: `option` steht in der Liste von
    /// `select` und ist gewählt (`selected`) oder nicht.
    fn note_selected(&mut self, select: NodeId, option: NodeId, selected: bool) {
        if selected {
            self.selected_options
                .entry(select)
                .or_default()
                .insert(option);
        } else if let Some(options) = self.selected_options.get_mut(&select) {
            options.remove(&option);
            if options.is_empty() {
                self.selected_options.remove(&select);
            }
        }
    }

    /// Wie viele Optionen in der Liste von `select` gewählt sind.
    fn selected_count(&self, select: NodeId) -> usize {
        self.selected_options.get(&select).map_or(0, BTreeSet::len)
    }

    /// Ob die Auswahl die Abkürzungen nehmen darf; Tests vergleichen mit
    /// den Wegen ohne sie.
    fn select_shortcuts(&self) -> bool {
        #[cfg(test)]
        {
            !self.select_without_shortcuts
        }
        #[cfg(not(test))]
        {
            true
        }
    }

    fn dirtiness(&self, option: NodeId) -> bool {
        matches!(self.state(option), Some(State::Option { dirty: true, .. }))
    }

    /// *cached nearest ancestor select element*
    fn cached_select(&self, option: NodeId) -> Option<NodeId> {
        match self.state(option) {
            Some(State::Option { select, .. }) => *select,
            _ => None,
        }
    }

    fn set_cached_select(&mut self, option: NodeId, value: Option<NodeId>) {
        if let Some(State::Option { select, .. }) = self.state_mut(option) {
            *select = value;
        }
    }

    /// Der `select`, in dessen Liste die Option gerade steht.
    fn listed_select(&self, option: NodeId) -> Option<NodeId> {
        match self.state(option) {
            Some(State::Option { listed, .. }) => *listed,
            _ => None,
        }
    }

    /// Bestimmt nach dem Einhängen oder Aushängen von `root` für jede
    /// `option` darin neu, in welcher Liste sie steht, bevor die Schritte
    /// dafür laufen: Die Liste eines `select` ergibt sich aus dem Baum,
    /// auch für Optionen, deren Schritte noch ausstehen.
    pub(crate) fn update_option_lists(&mut self, root: NodeId) {
        if self.options == 0 {
            return;
        }
        let mut current = Some(root);
        while let Some(node) = current {
            self.visit(1);
            current = self.following(node, root);
            if self.html_name(node) != Some("option") {
                continue;
            }
            let new = self.nearest_ancestor_select(node);
            let Some(State::Option {
                listed, selected, ..
            }) = self.state_mut(node)
            else {
                continue;
            };
            let old = std::mem::replace(listed, new);
            let selected = *selected;
            if old == new {
                continue;
            }
            if selected {
                if let Some(old) = old {
                    self.note_selected(old, node, false);
                }
                if let Some(new) = new {
                    self.note_selected(new, node, true);
                }
            }
            if let Some(new) = new
                && self.disabled_option_lists.contains(&new)
                && !self.option_is_disabled(node)
            {
                self.disabled_option_lists.remove(&new);
            }
        }
    }

    fn selectedcontent_disabled(&self, node: NodeId) -> bool {
        matches!(
            self.state(node),
            Some(State::SelectedContent { disabled: true })
        )
    }

    fn set_selectedcontent_disabled(&mut self, node: NodeId, value: bool) {
        if let Some(State::SelectedContent { disabled }) = self.state_mut(node) {
            *disabled = value;
        }
    }

    // Zustände für Selektoren

    /// *checkedness* eines `input`; `false` für alles andere. Setzen kann
    /// sie [`Document::set_checkedness`]; ohne *dirty checkedness flag*
    /// folgt sie dem Attribut `checked`.
    pub fn checkedness(&self, input: NodeId) -> bool {
        matches!(self.state(input), Some(State::Input { checked: true, .. }))
    }

    /// Ob das Element *actually disabled* ist („Disabled elements“), auch
    /// ein formularzugeordnetes Custom Element.
    pub fn is_actually_disabled(&self, element: NodeId) -> bool {
        let select_disabled = || {
            self.nearest_ancestor_select(element)
                .is_some_and(|select| self.form_control_disabled(select))
        };
        match self.html_name(element) {
            // Ein `fieldset` ist ein *disabled fieldset* unter denselben
            // Bedingungen.
            Some("button" | "input" | "select" | "textarea" | "fieldset") => {
                self.form_control_disabled(element)
            }
            Some("optgroup") => self.has_attribute(element, "disabled") || select_disabled(),
            Some("option") => self.option_is_disabled(element) || select_disabled(),
            _ if self.is_form_associated_custom_element(element) => {
                self.form_control_disabled(element)
            }
            _ => false,
        }
    }

    /// Ob ein Formularsteuerelement *disabled* ist: Es hat das Attribut
    /// `disabled`, oder es liegt in einem `fieldset` mit diesem Attribut, aber
    /// nicht im ersten `legend`-Kind dieses `fieldset`.
    pub(crate) fn form_control_disabled(&self, element: NodeId) -> bool {
        if self.has_attribute(element, "disabled") {
            return true;
        }
        let mut child = element;
        let mut ancestor = self.parent(element);
        while let Some(node) = ancestor {
            if self.html_name(node) == Some("fieldset") && self.has_attribute(node, "disabled") {
                let legend = self
                    .children(node)
                    .find(|&candidate| self.html_name(candidate) == Some("legend"));
                if legend != Some(child) {
                    return true;
                }
            }
            child = node;
            ancestor = self.parent(node);
        }
        false
    }

    /// Die Stufe einer Überschrift `h1` bis `h6` (*heading level*, „get an
    /// element's computed heading level“), mit dem Versatz aus
    /// `headingoffset` und höchstens 9; `None` für alle anderen Elemente.
    pub fn heading_level(&self, element: NodeId) -> Option<u64> {
        let level = match self.html_name(element)? {
            "h1" => 1,
            "h2" => 2,
            "h3" => 3,
            "h4" => 4,
            "h5" => 5,
            "h6" => 6,
            _ => return None,
        };
        Some(self.heading_offset(element).saturating_add(level).min(9))
    }

    /// „Get an element's computed heading offset“ über die Vorfahren im
    /// *flat tree*: von einem Shadow Root weiter zu seinem Host. Bis zu den
    /// Slots (22b) ist der Elternknoten eines Kindes eines Host der Host.
    fn heading_offset(&self, element: NodeId) -> u64 {
        let mut offset: u64 = 0;
        let mut current = Some(element);
        while let Some(node) = current {
            let Some(data) = self.element(node) else {
                break;
            };
            if data.namespace == Some(Namespace::Html) {
                if let Some(value) = data
                    .attribute("headingoffset")
                    .and_then(parse_non_negative_integer)
                {
                    offset = offset.saturating_add(value);
                }
                if data.attribute("headingreset").is_some() {
                    return offset;
                }
            }
            current = self
                .parent(node)
                .map(|parent| self.shadow_host(parent).unwrap_or(parent));
        }
        offset
    }

    // Die Schritte an den Algorithmen des DOM

    /// Die *insertion steps* des HTML Standard.
    pub(crate) fn insertion_steps(&mut self, node: NodeId) {
        match self.html_name(node) {
            // Die zurückgegebenen `select` bleiben hier unbenutzt; das
            // Spiegeln übernehmen die *post-connection steps*.
            Some("option") => {
                self.update_nearest_ancestor_select(node);
            }
            Some("selectedcontent") => {
                self.recalculate_disabledness(node);
            }
            // Ein gewähltes Radio, das ins Dokument kommt oder einen
            // Formularbesitzer bekommt, nimmt den übrigen seiner Gruppe die
            // Wahl. Ohne beides bleibt in einem abgetrennten Baum alles,
            // wie es ist.
            Some("input") if self.checkedness(node) => {
                let owned = || {
                    self.form_owner(node, &mut |count| {
                        self.visit(count);
                        true
                    })
                    .flatten()
                    .is_some()
                };
                if self.is_connected(node) || owned() {
                    self.settle_radio_group(node);
                }
            }
            _ => {}
        }
        self.form_associated_steps(node);
    }

    /// Die Schritte für formularzugeordnete Custom Elements beim Einfügen
    /// und Entfernen von `node`: sein Besitzer und seine Abschaltung, und
    /// hat es eine ID, die der Elemente mit einem Attribut `form`.
    fn form_associated_steps(&mut self, node: NodeId) {
        if self.form_associated.is_empty() {
            return;
        }
        self.refresh_form_associated(node);
        if let Some(id) = self.element_id(node).cloned() {
            self.refresh_form_attribute_owners(Some(&id));
        }
    }

    /// Ob es für den Knoten *post-connection steps* gibt.
    pub(crate) fn has_post_connection_steps(&self, node: NodeId) -> bool {
        matches!(
            self.html_name(node),
            Some("option" | "selectedcontent" | "script" | "iframe")
        )
    }

    /// Die *post-connection steps* des HTML Standard.
    pub(crate) fn post_connection_steps(&mut self, node: NodeId) {
        match self.html_name(node) {
            Some("option") => self.update_selectedcontents_for_option(node),
            Some("selectedcontent") => {
                let select = self.recalculate_disabledness(node);
                if let Some(select) = select
                    && !self.selectedcontent_disabled(node)
                    && !self.has_attribute(select, "multiple")
                {
                    self.update_selectedcontent(select, node);
                }
            }
            Some("script") => self.script_post_connection_steps(node),
            // Den Frame legt der Host an.
            Some("iframe") => self.post_connection.push(node),
            _ => {}
        }
    }

    /// Die *children changed steps* des HTML Standard, wenn sich die
    /// Kinder von `parent` oder ihre Daten ändern. Bisher hat nur `script`
    /// welche: Ist es im Dokument, kommen seine *post-connection steps*.
    pub(crate) fn children_changed_steps(&mut self, parent: NodeId) {
        match self.html_name(parent) {
            Some("script") if self.is_connected(parent) => {
                self.script_post_connection_steps(parent);
            }
            Some("textarea") => self.textarea_children_changed(parent),
            _ => {}
        }
    }

    /// Die *removing steps* des HTML Standard.
    pub(crate) fn removing_steps(&mut self, node: NodeId) {
        // *focus fixup rule*: Verlässt das fokussierte Element das
        // Dokument, ist wieder der Viewport fokussiert, ohne Ereignisse.
        if self.focused() == Some(node) {
            self.set_focused(None);
        }
        match self.html_name(node) {
            Some("option") => {
                for select in self.update_nearest_ancestor_select(node) {
                    self.microtasks
                        .push_back(Microtask::UpdateSelectedcontents(select));
                }
            }
            // Den Frame räumt der Host ab.
            Some("iframe") => self.removed_frames.push(node),
            _ => {}
        }
        self.form_associated_steps(node);
    }

    /// Die Schritte, wenn ein Attribut ohne Namensraum gesetzt wird oder
    /// wegfällt: `was_present` und `is_present` sagen, ob es vorher und
    /// nachher da ist.
    pub(crate) fn attribute_changed(
        &mut self,
        element: NodeId,
        local_name: &DomString,
        was_present: bool,
        is_present: bool,
    ) {
        let toggled = was_present != is_present;
        // `slot` an einem Slottable und `name` an einem Slot ordnen neu zu.
        if *local_name == *"slot" || *local_name == *"name" {
            self.slot_attribute_changed(element, local_name);
        }
        // Ein Attribut `form` setzt den Formularbesitzer eines *listed*
        // Elements neu; der folgt dann aus dem Baum (`forms.rs`).
        if *local_name == *"form" && self.is_listed(element) {
            self.unset_parser_inserted(element);
            self.settle_radio_group(element);
            self.recheck_past_names(element);
            self.refresh_form_associated(element);
        }
        // Formularzugeordnete Custom Elements melden, wenn sich ihre
        // Abschaltung oder, über eine ID, ihr Besitzer ändert.
        if *local_name == *"disabled" {
            if self.html_name(element) == Some("fieldset") {
                self.refresh_form_associated_below(element);
            } else {
                self.refresh_form_associated(element);
            }
        }
        if *local_name == *"id" {
            self.refresh_form_attribute_owners(None);
        }
        match (self.html_name(element), local_name.as_ascii()) {
            // `src` zählt nur, wenn es gesetzt wird, `srcdoc` und `name`
            // auch, wenn sie wegfallen; ob das `iframe` einen Frame hat,
            // weiß der Host.
            (Some("iframe"), Some(name @ ("src" | "srcdoc" | "name")))
                if self.is_connected(element) =>
            {
                let attribute = match name {
                    "src" if is_present => Some(FrameAttribute::Src),
                    "srcdoc" => Some(FrameAttribute::Srcdoc),
                    "name" => Some(FrameAttribute::Name),
                    _ => None,
                };
                if let Some(attribute) = attribute {
                    self.frame_changes.push((element, attribute));
                }
            }
            // Ohne *dirty checkedness flag* folgt die *checkedness* dem
            // Attribut; ein Radio, das so gewählt wird, nimmt den übrigen
            // seiner Gruppe die Wahl.
            (Some("input"), Some("checked")) if toggled => {
                if let Some(State::Input {
                    checked,
                    dirty: false,
                    ..
                }) = self.state_mut(element)
                {
                    *checked = is_present;
                    self.settle_radio_group(element);
                }
            }
            (Some("input"), Some("name")) => self.settle_radio_group(element),
            (
                Some("input"),
                Some(name @ ("value" | "type" | "multiple" | "min" | "max" | "step")),
            ) => {
                self.input_attribute_changed(element, name);
            }
            (Some("option"), Some("disabled")) if toggled => {
                if let Some(listed) = self.listed_select(element) {
                    self.disabled_option_lists.remove(&listed);
                }
                if let Some(select) = self.cached_select(element) {
                    self.reset_selectedness(select, false);
                }
            }
            // Das gilt für die Optionen darin; welche `select` das sind,
            // ist ohne Suche nicht bekannt.
            (Some("optgroup"), Some("disabled")) if toggled => {
                self.disabled_option_lists.clear();
                // Wie bei `disabled` einer `option`; die Auswahl neu zu
                // setzen schadet auch dann nicht, wenn keine Option darin
                // zu diesem `select` gehört.
                if let Some(select) = self.nearest_ancestor_select(element) {
                    self.reset_selectedness(select, false);
                }
            }
            (Some("option"), Some("selected")) if toggled => {
                let mut has_changed = false;
                if !self.dirtiness(element) && self.selectedness(element) != is_present {
                    self.set_selectedness(element, is_present);
                    has_changed = true;
                }
                if let Some(select) = self.cached_select(element) {
                    if has_changed && is_present {
                        self.deselect_others(select, element);
                    }
                    self.reset_selectedness(select, has_changed);
                }
            }
            // Ein neues `async` macht *force async* falsch; ein `src`, das
            // gesetzt wird, während das Skript im Dokument ist, bringt die
            // *post-connection steps*.
            (Some("script"), Some("async")) if !was_present && is_present => {
                if let Some(flags) = self.script_flags(element) {
                    self.set_script_flags(
                        element,
                        ScriptFlags {
                            force_async: false,
                            ..flags
                        },
                    );
                }
            }
            (Some("script"), Some("src")) if is_present && self.is_connected(element) => {
                self.script_post_connection_steps(element);
            }
            (Some("select"), Some("size")) => self.reset_selectedness(element, false),
            (Some("select"), Some("multiple")) if toggled => {
                // Nur bei mehreren gewählten ändert sich etwas.
                if !is_present && (!self.select_shortcuts() || self.selected_count(element) > 1) {
                    let mut first = true;
                    for option in self.list_of_options(element) {
                        if self.selectedness(option) {
                            if first {
                                first = false;
                            } else {
                                self.set_selectedness(option, false);
                            }
                        }
                    }
                }
                self.reset_selectedness(element, true);
            }
            _ => {}
        }
    }

    pub(crate) fn run_microtask(&mut self, task: Microtask) {
        match task {
            Microtask::UpdateSelectedcontents(select) => self.update_selectedcontents(select),
        }
    }

    /// Ein HTML- oder XML-Parser hat `element` vom Stapel offener Elemente
    /// genommen („popped off the stack of open elements“). Bisher hat nur
    /// `option` Schritte dafür.
    pub fn popped_by_parser(&mut self, element: NodeId) {
        match self.html_name(element) {
            Some("option") => self.update_selectedcontents_for_option(element),
            // *The textarea HTML element children parsed steps*
            Some("textarea") => self.reset_control(element),
            _ => {}
        }
    }

    // `select` und `option`

    /// „Get the nearest ancestor select“
    fn nearest_ancestor_select(&self, element: NodeId) -> Option<NodeId> {
        let mut seen_optgroup = false;
        let mut ancestor = self.parent(element);
        while let Some(node) = ancestor {
            self.visit(1);
            match self.html_name(node) {
                Some("datalist" | "hr" | "option") => return None,
                Some("optgroup") => {
                    if seen_optgroup {
                        return None;
                    }
                    seen_optgroup = true;
                }
                Some("select") => return Some(node),
                _ => {}
            }
            ancestor = self.parent(node);
        }
        None
    }

    /// „Update an option's nearest ancestor select“: die `select`, deren
    /// `selectedcontent` neu zu füllen sind.
    fn update_nearest_ancestor_select(&mut self, option: NodeId) -> Vec<NodeId> {
        let old = self.cached_select(option);
        let new = self.nearest_ancestor_select(option);
        self.set_cached_select(option, new);
        if old == new {
            return Vec::new();
        }
        let mut result = Vec::new();
        for select in [old, new].into_iter().flatten() {
            // Kommen mehrere gewählte Optionen auf einmal dazu, etwa in
            // einer `optgroup`, gewinnt wie beim Parsen die letzte; die
            // übrigen neuen haben ihre Schritte noch vor sich und behalten
            // ihre Auswahl bis zum *selectedness setting algorithm*.
            if Some(select) == new && self.selectedness(option) {
                self.deselect_others_where(select, option, |document, other| {
                    document.cached_select(other) == Some(select)
                });
            }
            let has_changed = self.selectedness_setting(select);
            if self.selectedness(option) || has_changed {
                result.push(select);
            }
        }
        result
    }

    /// Ohne `multiple` bleibt nur `option` gewählt: „whenever an option
    /// element in the select element's list of options has its selectedness
    /// set to true, and whenever an option element with its selectedness set
    /// to true is added to the select element's list of options, the user
    /// agent must set the selectedness of all the other option elements in
    /// its list of options to false.“
    /// Nur die gewählten können sich ändern, also genügen die aus
    /// `selected_options`.
    fn deselect_others(&mut self, select: NodeId, option: NodeId) {
        self.deselect_others_where(select, option, |_, _| true);
    }

    /// [`Document::deselect_others`] nur für die Optionen, für die
    /// `affected` gilt.
    fn deselect_others_where(
        &mut self,
        select: NodeId,
        option: NodeId,
        affected: impl Fn(&Self, NodeId) -> bool,
    ) {
        if self.has_attribute(select, "multiple") {
            return;
        }
        let others: Vec<NodeId> = if self.select_shortcuts() {
            self.selected_options
                .get(&select)
                .map(|options| options.iter().copied().collect())
                .unwrap_or_default()
        } else {
            self.list_of_options(select)
        };
        self.visit(others.len());
        for other in others {
            if other != option && affected(self, other) {
                self.set_selectedness(other, false);
            }
        }
    }

    /// „Get the list of options“
    pub(crate) fn list_of_options(&self, select: NodeId) -> Vec<NodeId> {
        let mut options = Vec::new();
        self.walk_options(select, |option| {
            options.push(option);
            true
        });
        options
    }

    /// Geht die Liste der Optionen von `select` in Baumreihenfolge durch,
    /// bis `f` `false` sagt; jeder Knoten auf dem Weg zählt in
    /// [`Document::visits`].
    fn walk_options(&self, select: NodeId, mut f: impl FnMut(NodeId) -> bool) {
        let mut node = self.first_child(select);
        while let Some(current) = node {
            self.visit(1);
            let name = self.html_name(current);
            if name == Some("option") && !f(current) {
                return;
            }
            let skip = matches!(name, Some("select" | "hr" | "option" | "datalist"))
                || (name == Some("optgroup") && self.has_optgroup_between(current, select));
            node = if skip {
                self.following_skipping_children(current, select)
            } else {
                self.following(current, select)
            };
        }
    }

    /// Die erste gewählte Option in der Liste von `select`.
    fn first_selected_option(&self, select: NodeId) -> Option<NodeId> {
        if self.select_shortcuts() {
            match self.selected_options.get(&select) {
                None => return None,
                Some(options) if options.len() == 1 => return options.first().copied(),
                Some(_) => {}
            }
        }
        let mut found = None;
        self.walk_options(select, |option| {
            if self.selectedness(option) {
                found = Some(option);
            }
            found.is_none()
        });
        found
    }

    /// Ob zwischen `node` und seinem Vorfahren `select` ein `optgroup` liegt.
    fn has_optgroup_between(&self, node: NodeId, select: NodeId) -> bool {
        let mut ancestor = self.parent(node);
        while let Some(current) = ancestor {
            self.visit(1);
            if current == select {
                return false;
            }
            if self.html_name(current) == Some("optgroup") {
                return true;
            }
            ancestor = self.parent(current);
        }
        false
    }

    /// Ob eine `option` abgeschaltet ist (*disabled*).
    fn option_is_disabled(&self, option: NodeId) -> bool {
        if self.has_attribute(option, "disabled") {
            return true;
        }
        let mut ancestor = self.parent(option);
        while let Some(node) = ancestor {
            match self.html_name(node) {
                Some("select" | "hr" | "datalist" | "option") => return false,
                Some("optgroup") => return self.has_attribute(node, "disabled"),
                _ => {}
            }
            ancestor = self.parent(node);
        }
        false
    }

    /// *display size* eines `select`
    pub(crate) fn display_size(&self, select: NodeId) -> u64 {
        let size = self
            .element(select)
            .and_then(|element| element.attribute("size"))
            .and_then(parse_non_negative_integer);
        match size {
            Some(size) => size,
            None if self.has_attribute(select, "multiple") => 4,
            None => 1,
        }
    }

    /// „Selectedness setting algorithm“: `true`, wenn sich die Auswahl
    /// geändert hat. Ist genau eine Option gewählt, ändert sich nichts; ist
    /// keine gewählt und sind bekanntlich alle abgeschaltet, auch nicht.
    fn selectedness_setting(&mut self, select: NodeId) -> bool {
        if self.has_attribute(select, "multiple") {
            return false;
        }
        let shortcuts = self.select_shortcuts();
        let selected = self.selected_count(select);
        if shortcuts && selected == 1 {
            return false;
        }
        if !shortcuts || selected > 1 {
            // Alle gewählten bis auf die letzte abwählen.
            let mut in_order = Vec::new();
            self.walk_options(select, |option| {
                if self.selectedness(option) {
                    in_order.push(option);
                }
                true
            });
            if in_order.pop().is_some() {
                let has_changed = !in_order.is_empty();
                for option in in_order {
                    self.set_selectedness(option, false);
                }
                return has_changed;
            }
        }
        if self.display_size(select) != 1
            || (shortcuts && self.disabled_option_lists.contains(&select))
        {
            return false;
        }
        let mut first_enabled = None;
        self.walk_options(select, |option| {
            if !self.option_is_disabled(option) {
                first_enabled = Some(option);
            }
            first_enabled.is_none()
        });
        match first_enabled {
            Some(first) => {
                self.set_selectedness(first, true);
                true
            }
            None => {
                self.disabled_option_lists.insert(select);
                false
            }
        }
    }

    /// „Reset a select's selectedness“
    /// Der *reset algorithm* eines `select`: Jede Option ist gewählt,
    /// wenn sie das Attribut `selected` hat, und nicht mehr *dirty*.
    pub(crate) fn reset_select(&mut self, select: NodeId) {
        for option in self.list_of_options(select) {
            let selected = self.has_attribute(option, "selected");
            self.set_selectedness(option, selected);
            if let Some(State::Option { dirty, .. }) = self.state_mut(option) {
                *dirty = false;
            }
        }
        self.selectedness_setting(select);
        self.update_selectedcontents(select);
    }

    fn reset_selectedness(&mut self, select: NodeId, has_changed: bool) {
        let mut has_changed = has_changed;
        if self.selectedness_setting(select) {
            has_changed = true;
        }
        if has_changed {
            self.update_selectedcontents(select);
        }
    }

    // Die Schnittstellen von `select` und `option`
    //
    // Was hier durch Listen von Optionen geht, zählt in
    // [`Document::visits`]; die Bindings bezahlen vorher den Teilbaum des
    // `select` oder der `option`.

    /// *nearest ancestor select* einer `option`.
    pub fn option_select(&self, option: NodeId) -> Option<NodeId> {
        if self.html_name(option) != Some("option") {
            return None;
        }
        self.nearest_ancestor_select(option)
    }

    /// Die Optionen von `select` (*list of options*).
    pub fn select_options(&self, select: NodeId) -> Vec<NodeId> {
        if self.html_name(select) != Some("select") {
            return Vec::new();
        }
        self.list_of_options(select)
    }

    /// *get HTML-aware text content* ohne `alt`: der Text der Nachkommen
    /// ohne die von `script` (HTML und SVG) und `img`, Leerraum
    /// zusammengefasst.
    pub fn html_aware_text(&self, element: NodeId) -> DomString {
        let mut text = DomString::default();
        let mut current = self.first_child(element);
        while let Some(node) = current {
            self.visit(1);
            let skip = match self.element(node) {
                Some(data) => match data.namespace {
                    Some(Namespace::Html) => {
                        data.local_name == *"script" || data.local_name == *"img"
                    }
                    Some(Namespace::Svg) => data.local_name == *"script",
                    _ => false,
                },
                None => {
                    if self.kind(node).is_some_and(crate::node_api::is_text)
                        && let Some(data) = self.data(node)
                    {
                        text.push_dom_string(data);
                    }
                    false
                }
            };
            current = if skip {
                self.following_skipping_children(node, element)
            } else {
                self.following(node, element)
            };
        }
        crate::strip_and_collapse_ascii_whitespace(&text)
    }

    /// Der Wert einer `option`: das Attribut `value`, sonst ihr Text.
    pub fn option_value(&self, option: NodeId) -> DomString {
        match self
            .element(option)
            .and_then(|data| data.attribute("value"))
        {
            Some(value) => value.clone(),
            None => self.html_aware_text(option),
        }
    }

    /// *get an option element's label* ohne `alt`.
    pub fn option_label(&self, option: NodeId) -> DomString {
        match self
            .element(option)
            .and_then(|data| data.attribute("label"))
        {
            Some(label) if !label.is_empty() => label.clone(),
            _ => self.html_aware_text(option),
        }
    }

    /// Der *index* einer `option`: wie viele Optionen derselben Liste vor
    /// ihr stehen, 0 ohne Liste.
    pub fn option_index(&self, option: NodeId) -> usize {
        let Some(select) = self.listed_select(option) else {
            return 0;
        };
        let mut index = 0usize;
        self.walk_options(select, |other| {
            if other == option {
                return false;
            }
            index = index.saturating_add(1);
            true
        });
        index
    }

    /// Der Setter von `selected`: setzt *selectedness* und *dirtiness*,
    /// dann *reset a select's selectedness*.
    pub fn set_option_selected(&mut self, option: NodeId, value: bool) {
        if self.html_name(option) != Some("option") {
            return;
        }
        self.set_selectedness(option, value);
        if let Some(State::Option { dirty, .. }) = self.state_mut(option) {
            *dirty = true;
        }
        if let Some(select) = self.cached_select(option) {
            // Ohne `multiple` gibt eine neu gewählte Option die anderen
            // frei.
            if value {
                self.deselect_others(select, option);
            }
            self.reset_selectedness(select, true);
        }
    }

    /// Setzt nur die *selectedness* (der Konstruktor `Option`).
    pub fn set_option_selectedness(&mut self, option: NodeId, value: bool) {
        self.set_selectedness(option, value);
    }

    /// *selected index* eines `select`: die erste gewählte Option, -1
    /// ohne.
    pub fn selected_index(&self, select: NodeId) -> i64 {
        let mut index = 0i64;
        let mut found = false;
        self.walk_options(select, |option| {
            if self.selectedness(option) {
                found = true;
                return false;
            }
            index = index.saturating_add(1);
            true
        });
        if found { index } else { -1 }
    }

    /// Wählt die erste Option von `select`, für die `matches` gilt, mit
    /// *dirtiness*, alle anderen ab; dann *update a select's descendant
    /// selectedcontent elements*. `matches` bekommt die Option und ihre
    /// Stelle in der Liste.
    fn choose_option(&mut self, select: NodeId, matches: impl Fn(&Self, NodeId, usize) -> bool) {
        let options = self.list_of_options(select);
        let mut first = None;
        for (index, &option) in options.iter().enumerate() {
            self.set_selectedness(option, false);
            if first.is_none() && matches(self, option, index) {
                first = Some(option);
            }
        }
        if let Some(option) = first {
            self.set_selectedness(option, true);
            if let Some(State::Option { dirty, .. }) = self.state_mut(option) {
                *dirty = true;
            }
        }
        self.update_selectedcontents(select);
    }

    /// *set the selected index* (`selectedIndex`).
    pub fn set_selected_index(&mut self, select: NodeId, value: i64) {
        self.choose_option(select, |_, _, index| {
            i64::try_from(index).is_ok_and(|index| index == value)
        });
    }

    /// Der Getter von `value` an `select`: der Wert der ersten gewählten
    /// Option, sonst leer.
    pub fn select_value(&self, select: NodeId) -> DomString {
        let mut value = DomString::default();
        self.walk_options(select, |option| {
            if self.selectedness(option) {
                value = self.option_value(option);
                return false;
            }
            true
        });
        value
    }

    /// Der Setter von `value` an `select`.
    pub fn set_select_value(&mut self, select: NodeId, value: &DomString) {
        self.choose_option(select, |document, option, _| {
            document.option_value(option) == *value
        });
    }

    // `selectedcontent`

    /// „Update descendant selectedcontent elements for an option“
    fn update_selectedcontents_for_option(&mut self, option: NodeId) {
        let Some(select) = self.cached_select(option) else {
            return;
        };
        if self.selectedness(option) {
            self.update_selectedcontents(select);
        }
    }

    /// „Update a select's descendant selectedcontent elements“
    fn update_selectedcontents(&mut self, select: NodeId) {
        // Ohne ein einziges `selectedcontent` gibt es nichts zu suchen.
        if self.has_attribute(select, "multiple")
            || (self.select_shortcuts() && self.selectedcontents == 0)
        {
            return;
        }
        let mut targets = Vec::new();
        let mut node = self.first_child(select);
        while let Some(current) = node {
            self.visit(1);
            if self.html_name(current) == Some("selectedcontent")
                && !self.selectedcontent_disabled(current)
            {
                targets.push(current);
            }
            node = self.following(current, select);
        }
        for selectedcontent in targets {
            self.update_selectedcontent(select, selectedcontent);
        }
    }

    /// „Update a selectedcontent“
    fn update_selectedcontent(&mut self, select: NodeId, selectedcontent: NodeId) {
        if self.selectedcontent_disabled(selectedcontent) {
            return;
        }
        match self.first_selected_option(select) {
            // „Clear a selectedcontent“
            None => self.replace_all_unchecked(None, selectedcontent),
            Some(option) => self.clone_option_into(option, selectedcontent),
        }
    }

    /// „Clone an option into a selectedcontent“
    fn clone_option_into(&mut self, option: NodeId, selectedcontent: NodeId) {
        let fragment = self.in_document(selectedcontent, Document::create_fragment);
        let children: Vec<NodeId> = self.children(option).collect();
        for child in children {
            if let Some(copy) = self.clone_node(child, true) {
                self.insert(copy, fragment, None);
            }
        }
        self.replace_all_unchecked(Some(fragment), selectedcontent);
    }

    /// „Recalculate a selectedcontent element's disabledness“: gibt das
    /// nächste `select` darüber zurück.
    fn recalculate_disabledness(&mut self, selectedcontent: NodeId) -> Option<NodeId> {
        let mut nearest = None;
        let mut disabled = false;
        let mut ancestor = self.parent(selectedcontent);
        while let Some(node) = ancestor {
            self.visit(1);
            match self.html_name(node) {
                Some("select") if nearest.is_none() => nearest = Some(node),
                Some("select" | "option" | "selectedcontent") => {
                    disabled = true;
                    break;
                }
                _ => {}
            }
            ancestor = self.parent(node);
        }
        self.set_selectedcontent_disabled(selectedcontent, disabled);
        nearest
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn element(document: &mut Document, name: &str, attributes: &[(&str, &str)]) -> NodeId {
        let attributes = attributes
            .iter()
            .map(|&(name, value)| Attribute::new(DomString::from(name), DomString::from(value)))
            .collect();
        document.create_element(Some(Namespace::Html), DomString::from(name), attributes)
    }

    fn append(document: &mut Document, parent: NodeId, child: NodeId) {
        document.append(parent, child).expect("einfügbar");
    }

    /// Eine `option` mit einem Textknoten.
    fn option(document: &mut Document, label: &str, attributes: &[(&str, &str)]) -> NodeId {
        let option = element(document, "option", attributes);
        let text = document.create_text(DomString::from(label));
        append(document, option, text);
        option
    }

    /// Der Text der Kinder, Elemente als `<name>`.
    fn contents(document: &Document, node: NodeId) -> String {
        let mut out = String::new();
        let mut current = document.first_child(node);
        while let Some(child) = current {
            match (document.element(child), document.data(child)) {
                (Some(element), _) => {
                    out.push('<');
                    out.push_str(&element.local_name.to_string_lossy());
                    out.push('>');
                }
                (None, Some(data)) => out.push_str(&data.to_string_lossy()),
                (None, None) => {}
            }
            current = document.following(child, node);
        }
        out
    }

    #[test]
    fn parse_non_negative_integers() {
        let parse = |input: &str| parse_non_negative_integer(&DomString::from(input));
        assert_eq!(parse("3"), Some(3));
        assert_eq!(parse(" \t+12px"), Some(12));
        assert_eq!(parse("-0"), Some(0));
        assert_eq!(parse("-1"), None);
        assert_eq!(parse(""), None);
        assert_eq!(parse("+"), None);
        assert_eq!(parse("x1"), None);
        assert_eq!(parse("99999999999999999999999"), Some(u64::MAX));
    }

    #[test]
    fn options_follow_insertion_and_removal() {
        let mut document = Document::new();
        let root = document.root();
        let select = element(&mut document, "select", &[]);
        append(&mut document, root, select);
        let a = option(&mut document, "A", &[]);
        append(&mut document, select, a);
        // Ohne gewählte Option wählt der Algorithmus die erste mögliche.
        assert!(document.selectedness(a));
        let b = option(&mut document, "B", &[("selected", "")]);
        append(&mut document, select, b);
        assert!(!document.selectedness(a));
        assert!(document.selectedness(b));
        assert_eq!(document.cached_select(b), Some(select));
        document.remove(b);
        assert_eq!(document.cached_select(b), None);
        assert!(document.selectedness(a));
        // Mit `size` über 1 wählt niemand von selbst.
        let list = element(&mut document, "select", &[("size", "2")]);
        let c = option(&mut document, "C", &[]);
        append(&mut document, list, c);
        assert!(!document.selectedness(c));
    }

    /// Prüft, was das Dokument je `select` führt, gegen die Liste seiner
    /// Optionen.
    fn check_select_bookkeeping(document: &Document) {
        for index in 0..document.len() {
            let Some(node) = document.id(u32::try_from(index).expect("klein")) else {
                continue;
            };
            if document.html_name(node) != Some("select") {
                continue;
            }
            let options = document.list_of_options(node);
            let selected: BTreeSet<NodeId> = options
                .iter()
                .copied()
                .filter(|&option| document.selectedness(option))
                .collect();
            assert_eq!(
                document
                    .selected_options
                    .get(&node)
                    .cloned()
                    .unwrap_or_default(),
                selected,
                "gewählte Optionen von {node:?}"
            );
            for &option in &options {
                assert_eq!(document.listed_select(option), Some(node));
                assert_eq!(document.cached_select(option), Some(node));
            }
            if document.disabled_option_lists.contains(&node) {
                assert!(
                    options
                        .iter()
                        .all(|&option| document.option_is_disabled(option)),
                    "{node:?} hat eine mögliche Option"
                );
            }
        }
    }

    /// Zufällige Änderungen an Optionen, Gruppen, `select` und
    /// `selectedcontent` ergeben mit den Abkürzungen dieselbe Auswahl und
    /// dieselben Bäume wie ohne sie.
    #[test]
    fn select_shortcuts_change_nothing() {
        const KINDS: [(&str, &[(&str, &str)]); 14] = [
            ("select", &[]),
            ("select", &[("multiple", "")]),
            ("select", &[("size", "3")]),
            ("optgroup", &[]),
            ("optgroup", &[("disabled", "")]),
            ("option", &[]),
            ("option", &[("selected", "")]),
            ("option", &[("disabled", "")]),
            ("option", &[("selected", ""), ("disabled", "")]),
            ("div", &[]),
            ("hr", &[]),
            ("datalist", &[]),
            ("selectedcontent", &[]),
            ("button", &[]),
        ];
        const NAMES: [&str; 4] = ["selected", "disabled", "multiple", "size"];
        for seed in 1..=12u64 {
            let mut state = seed;
            let mut next = |bound: usize| {
                state = state
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                usize::try_from(state >> 33).expect("klein") % bound
            };
            let mut documents = [Document::new(), Document::new()];
            documents[1].select_without_shortcuts = true;
            let mut pool = Vec::new();
            for document in &mut documents {
                let root = document.root();
                let container = element(document, "div", &[]);
                append(document, root, container);
                pool = vec![container];
            }
            let container = pool[0];
            for step in 0..1_500 {
                let op = next(10);
                let a = pool[next(pool.len())];
                let b = pool[next(pool.len())];
                let kind = next(KINDS.len());
                let name = NAMES[next(NAMES.len())];
                let mut created = None;
                for document in &mut documents {
                    match op {
                        0..=3 => {
                            let (tag, attributes) = KINDS[kind];
                            let node = if tag == "option" {
                                option(document, "o", attributes)
                            } else {
                                element(document, tag, attributes)
                            };
                            let _ = document.append(a, node);
                            created = Some(node);
                        }
                        4 | 5 => {
                            let _ = document.append(a, b);
                        }
                        6 => {
                            let parent = document.parent(b);
                            if let Some(parent) = parent {
                                let _ = document.insert_before(parent, a, Some(b));
                            }
                        }
                        7 => {
                            if a != container {
                                document.remove(a);
                            }
                        }
                        8 => {
                            let present = document
                                .attributes(a)
                                .iter()
                                .position(|attribute| attribute.local_name == name);
                            match present {
                                Some(index) => {
                                    document.remove_attribute_at(a, index);
                                }
                                None => document.append_attribute(
                                    a,
                                    Attribute::new(DomString::from(name), DomString::new()),
                                ),
                            }
                        }
                        _ => {
                            if document.len() < 3_000
                                && let Some(copy) = document.clone_node(a, true)
                            {
                                let _ = document.append(b, copy);
                                created = Some(copy);
                            }
                            document.perform_microtask_checkpoint();
                        }
                    }
                }
                if let Some(node) = created {
                    pool.push(node);
                }
                let [fast, slow] = &documents;
                assert_eq!(fast.len(), slow.len(), "Lauf {seed}, Schritt {step}");
                for index in 0..fast.len() {
                    let node = fast
                        .id(u32::try_from(index).expect("klein"))
                        .expect("Knoten");
                    assert_eq!(
                        fast.selectedness(node),
                        slow.selectedness(node),
                        "Lauf {seed}, Schritt {step}: {node:?}"
                    );
                }
                assert_eq!(
                    contents(fast, container),
                    contents(slow, container),
                    "Lauf {seed}, Schritt {step}"
                );
                check_select_bookkeeping(fast);
            }
        }
    }

    /// Ein `select` mit vielen Optionen: Einfügen und Wählen gehen nicht
    /// jedes Mal alle Optionen durch. Mit viermal so vielen Optionen ist
    /// die Arbeit etwa viermal so groß, nicht sechzehnmal.
    #[test]
    fn many_options_need_no_searches() {
        let lists: [&[(&str, &str)]; 3] = [&[], &[("selected", "")], &[("disabled", "")]];
        for attributes in lists {
            let fill = |count: usize| {
                let mut document = Document::new();
                let root = document.root();
                let select = element(&mut document, "select", &[]);
                append(&mut document, root, select);
                let before = document.visits();
                let mut options = Vec::new();
                for _ in 0..count {
                    let option = option(&mut document, "o", attributes);
                    append(&mut document, select, option);
                    options.push(option);
                }
                let visits = document.visits() - before;
                check_select_bookkeeping(&document);
                // Die letzte gewählte bleibt gewählt, ohne `selected` die
                // erste, ohne mögliche keine.
                let expected = match attributes.first() {
                    None => options.first(),
                    Some(("selected", _)) => options.last(),
                    Some(_) => None,
                };
                let chosen: Vec<NodeId> = options
                    .iter()
                    .copied()
                    .filter(|&option| document.selectedness(option))
                    .collect();
                assert_eq!(chosen.first(), expected);
                assert!(chosen.len() <= 1);
                visits
            };
            let small = fill(1_000);
            let large = fill(4_000);
            assert!(
                large <= 5 * small,
                "{attributes:?}: {small} und {large} besuchte Knoten"
            );
        }
    }

    #[test]
    fn list_of_options_skips_nested_groups() {
        let mut document = Document::new();
        let select = element(&mut document, "select", &[]);
        let group = element(&mut document, "optgroup", &[]);
        let inner = element(&mut document, "optgroup", &[]);
        let hidden = option(&mut document, "versteckt", &[]);
        let div = element(&mut document, "div", &[]);
        let shown = option(&mut document, "sichtbar", &[]);
        let datalist = element(&mut document, "datalist", &[]);
        let listed = option(&mut document, "Liste", &[]);
        append(&mut document, select, group);
        append(&mut document, group, inner);
        append(&mut document, inner, hidden);
        append(&mut document, select, div);
        append(&mut document, div, shown);
        append(&mut document, select, datalist);
        append(&mut document, datalist, listed);
        assert_eq!(document.list_of_options(select), [shown]);
        assert_eq!(document.nearest_ancestor_select(hidden), None);
        assert_eq!(document.nearest_ancestor_select(shown), Some(select));
        // Ein `disabled` am `optgroup` gilt für seine Optionen.
        let disabled_group = element(&mut document, "optgroup", &[("disabled", "")]);
        let grouped = option(&mut document, "G", &[]);
        append(&mut document, disabled_group, grouped);
        assert!(document.option_is_disabled(grouped));
        assert!(!document.option_is_disabled(shown));
    }

    #[test]
    fn selected_option_deselects_the_others() {
        let mut document = Document::new();
        let root = document.root();
        let select = element(&mut document, "select", &[]);
        let button = element(&mut document, "button", &[]);
        let selectedcontent = element(&mut document, "selectedcontent", &[]);
        append(&mut document, root, select);
        append(&mut document, select, button);
        append(&mut document, button, selectedcontent);
        let a = option(&mut document, "A", &[]);
        let b = option(&mut document, "B", &[("selected", "")]);
        append(&mut document, select, a);
        append(&mut document, select, b);
        assert_eq!(contents(&document, selectedcontent), "B");
        // `selected` an einer früheren Option wählt sie statt der letzten.
        document.append_attribute(
            a,
            Attribute::new(DomString::from("selected"), DomString::new()),
        );
        assert!(document.selectedness(a));
        assert!(!document.selectedness(b));
        assert_eq!(contents(&document, selectedcontent), "A");
        // Ebenso eine gewählte Option, die davor eingefügt wird.
        let c = option(&mut document, "C", &[("selected", "")]);
        document
            .insert_before(select, c, Some(a))
            .expect("einfügbar");
        assert!(document.selectedness(c));
        assert!(!document.selectedness(a));
        assert_eq!(contents(&document, selectedcontent), "C");
        // Mit `multiple` bleiben alle gewählt.
        document.append_attribute(
            select,
            Attribute::new(DomString::from("multiple"), DomString::new()),
        );
        let d = option(&mut document, "D", &[("selected", "")]);
        document
            .insert_before(select, d, Some(c))
            .expect("einfügbar");
        assert!(document.selectedness(c));
        assert!(document.selectedness(d));
    }

    #[test]
    fn option_setter_and_groups() {
        let mut document = Document::new();
        let root = document.root();
        let select = element(&mut document, "select", &[]);
        append(&mut document, root, select);
        let a = option(&mut document, "A", &[]);
        let b = option(&mut document, "B", &[]);
        let c = option(&mut document, "C", &[]);
        for option in [a, b, c] {
            append(&mut document, select, option);
        }
        assert!(document.selectedness(a));
        // Der Setter von `selected` gibt die anderen frei, auch eine
        // spätere, und die Auswahl ändert die Version des Baums.
        let version = document.tree_version();
        document.set_option_selected(c, true);
        assert_ne!(document.tree_version(), version);
        document.set_option_selected(b, true);
        assert_eq!(
            [a, b, c].map(|option| document.selectedness(option)),
            [false, true, false]
        );
        assert_eq!(document.selected_index(select), 1);
        // Abgewählt ist wieder die erste erlaubte gewählt.
        document.append_attribute(
            a,
            Attribute::new(DomString::from("disabled"), DomString::new()),
        );
        document.set_option_selected(b, false);
        assert_eq!(document.selected_index(select), 1);
        // Kommen zwei gewählte Optionen in einer `optgroup` zugleich
        // dazu, gewinnt die letzte wie beim Parsen.
        let group = element(&mut document, "optgroup", &[]);
        let d = option(&mut document, "D", &[("selected", "")]);
        let e = option(&mut document, "E", &[("selected", "")]);
        append(&mut document, group, d);
        append(&mut document, group, e);
        append(&mut document, select, group);
        assert_eq!(
            [b, d, e].map(|option| document.selectedness(option)),
            [false, false, true]
        );
        // Eine abgeschaltete `optgroup` wieder einzuschalten wählt neu.
        let other = element(&mut document, "select", &[]);
        let disabled = element(&mut document, "optgroup", &[("disabled", "")]);
        let f = option(&mut document, "F", &[]);
        append(&mut document, root, other);
        append(&mut document, other, disabled);
        append(&mut document, disabled, f);
        assert_eq!(document.selected_index(other), -1);
        let index = document
            .attributes(disabled)
            .iter()
            .position(|attribute| attribute.local_name == *"disabled")
            .expect("disabled");
        document.remove_attribute_at(disabled, index);
        assert!(document.selectedness(f));
    }

    #[test]
    fn disabled_controls() {
        let mut document = Document::new();
        let fieldset = element(&mut document, "fieldset", &[("disabled", "")]);
        let legend = element(&mut document, "legend", &[]);
        let in_legend = element(&mut document, "input", &[]);
        let second = element(&mut document, "legend", &[]);
        let in_second = element(&mut document, "button", &[]);
        let outside = element(&mut document, "textarea", &[]);
        append(&mut document, fieldset, legend);
        append(&mut document, legend, in_legend);
        append(&mut document, fieldset, second);
        append(&mut document, second, in_second);
        let select = element(&mut document, "select", &[]);
        let group = element(&mut document, "optgroup", &[]);
        let grouped = option(&mut document, "A", &[]);
        append(&mut document, fieldset, select);
        append(&mut document, select, group);
        append(&mut document, group, grouped);
        assert!(document.is_actually_disabled(fieldset));
        // Nur das erste `legend` nimmt sich aus.
        assert!(!document.is_actually_disabled(in_legend));
        assert!(document.is_actually_disabled(in_second));
        assert!(!document.is_actually_disabled(outside));
        // Das `select` ist abgeschaltet, also auch seine Gruppen und Optionen.
        assert!(document.is_actually_disabled(group));
        assert!(document.is_actually_disabled(grouped));
        assert!(!document.is_actually_disabled(legend));
        let checked = element(&mut document, "input", &[("checked", "")]);
        assert!(document.checkedness(checked));
        assert!(!document.checkedness(outside));
    }

    #[test]
    fn selectedcontent_mirrors_the_selected_option() {
        let mut document = Document::new();
        let root = document.root();
        let select = element(&mut document, "select", &[]);
        let button = element(&mut document, "button", &[]);
        let selectedcontent = element(&mut document, "selectedcontent", &[]);
        append(&mut document, root, select);
        append(&mut document, select, button);
        append(&mut document, button, selectedcontent);
        let a = option(&mut document, "A", &[]);
        let bold = element(&mut document, "b", &[]);
        append(&mut document, a, bold);
        append(&mut document, select, a);
        assert_eq!(contents(&document, selectedcontent), "A<b>");
        let b = option(&mut document, "B", &[]);
        append(&mut document, select, b);
        assert_eq!(contents(&document, selectedcontent), "A<b>");
        // Das Entfernen meldet sich über eine Mikroaufgabe.
        document.remove(a);
        assert_eq!(contents(&document, selectedcontent), "A<b>");
        document.perform_microtask_checkpoint();
        assert_eq!(contents(&document, selectedcontent), "B");
        // Das Attribut `selected` wählt um.
        let c = option(&mut document, "C", &[]);
        append(&mut document, select, c);
        document.append_attribute(
            c,
            Attribute::new(DomString::from("selected"), DomString::new()),
        );
        assert_eq!(contents(&document, selectedcontent), "C");
        // Ein `selectedcontent` in einer `option` bleibt außen vor.
        let nested = element(&mut document, "selectedcontent", &[]);
        append(&mut document, c, nested);
        assert!(document.selectedcontent_disabled(nested));
        assert!(!document.selectedcontent_disabled(selectedcontent));
        // `multiple` schaltet das Spiegeln ab: Ohne bliebe nach dem Entfernen
        // von C nur B.
        document.append_attribute(
            select,
            Attribute::new(DomString::from("multiple"), DomString::new()),
        );
        document.remove(c);
        document.perform_microtask_checkpoint();
        assert_eq!(contents(&document, selectedcontent), "C");
    }

    #[test]
    fn frames_are_reported_on_connection_and_removal() {
        let mut document = Document::new();
        let root = document.root();
        let html = element(&mut document, "html", &[]);
        append(&mut document, root, html);
        let div = element(&mut document, "div", &[]);
        let frame = element(&mut document, "iframe", &[]);
        let script = element(&mut document, "script", &[]);
        append(&mut document, div, frame);
        append(&mut document, div, script);
        // Ohne Dokument nichts.
        assert!(!document.has_post_connection());
        append(&mut document, html, div);
        assert!(document.has_post_connection());
        assert_eq!(document.take_post_connection(), [frame, script]);
        assert!(!document.has_removed_frames());
        document.remove(div);
        assert_eq!(document.take_removed_frames(), [frame]);
        assert!(!document.has_removed_frames());
        // Ein `iframe` in einem anderen Namensraum ist keins.
        let svg =
            document.create_element(Some(Namespace::Svg), DomString::from("iframe"), Vec::new());
        append(&mut document, html, svg);
        document.remove(svg);
        assert!(!document.has_post_connection() && !document.has_removed_frames());
    }

    #[test]
    fn scripts_wait_for_preparation() {
        let mut document = Document::new();
        let root = document.root();
        let html = element(&mut document, "html", &[]);
        append(&mut document, root, html);
        // Ein neues `script` hat *force async*, außer mit `async`.
        let script = element(&mut document, "script", &[]);
        let flags = document.script_flags(script).expect("script");
        assert!(flags.force_async && !flags.already_started && !flags.parser_inserted);
        let with_async = element(&mut document, "script", &[("async", "")]);
        assert_eq!(
            document.script_flags(with_async).map(|f| f.force_async),
            Some(false)
        );
        assert_eq!(document.script_flags(html), None);
        // Außerhalb des Dokuments geschieht nichts, im Dokument kommt es in
        // die Liste, auch wenn seine Kinder sich ändern.
        let text = document.create_text(DomString::from("code"));
        append(&mut document, script, text);
        assert!(!document.has_post_connection());
        append(&mut document, html, script);
        assert_eq!(document.take_post_connection(), [script]);
        document.set_data(text, DomString::from("anders"));
        let more = document.create_text(DomString::from("!"));
        append(&mut document, script, more);
        document.remove(more);
        // Gleiche Einträge hintereinander kommen nur einmal.
        assert_eq!(document.take_post_connection(), [script]);
        // Ein Skript eines Parsers bleibt draußen, auch mit `src`.
        let parsed = element(&mut document, "script", &[]);
        document.set_script_flags(parsed, ScriptFlags::PARSER_INSERTED);
        append(&mut document, html, parsed);
        document.append_attribute(
            parsed,
            Attribute::new(DomString::from("src"), DomString::from("a.js")),
        );
        assert!(!document.has_post_connection());
        // `src` an einem Skript im Dokument bringt es in die Liste, `async`
        // nimmt *force async*.
        document.append_attribute(
            script,
            Attribute::new(DomString::from("src"), DomString::from("b.js")),
        );
        document.append_attribute(
            script,
            Attribute::new(DomString::from("async"), DomString::new()),
        );
        assert_eq!(document.take_post_connection(), [script]);
        assert_eq!(
            document.script_flags(script).map(|f| f.force_async),
            Some(false)
        );
        // Ein Fragment mit Skripten: in Baumreihenfolge, Kinder vor dem
        // Elternknoten des nächsten.
        let fragment = document.create_fragment();
        let div = element(&mut document, "div", &[]);
        let first = element(&mut document, "script", &[]);
        let second = element(&mut document, "script", &[]);
        append(&mut document, div, first);
        append(&mut document, fragment, div);
        append(&mut document, fragment, second);
        append(&mut document, html, fragment);
        assert_eq!(document.take_post_connection(), [first, second]);
        // Die Kopie übernimmt nur *already started*.
        document.set_script_flags(
            parsed,
            ScriptFlags {
                already_started: true,
                ..ScriptFlags::PARSER_INSERTED
            },
        );
        let copy = document.clone_node(parsed, true).expect("Kopie");
        assert_eq!(
            document.script_flags(copy),
            Some(ScriptFlags {
                already_started: true,
                parser_inserted: false,
                force_async: true,
                preparation_document: None,
            })
        );
        // Ein `script` in einem anderen Namensraum hat keine Merkmale.
        let svg =
            document.create_element(Some(Namespace::Svg), DomString::from("script"), Vec::new());
        append(&mut document, html, svg);
        assert_eq!(document.script_flags(svg), None);
        assert!(!document.has_post_connection());
    }
}
