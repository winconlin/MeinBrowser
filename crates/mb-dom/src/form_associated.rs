//! Formularzugeordnete Custom Elements (HTML Standard, Abschnitt 4.13.1
//! *form-associated custom element*, und die Formularteile von *Element
//! internals*): ein *autonomous custom element*, dessen Definition
//! `formAssociated` hat, sobald es *custom* ist.
//!
//! Ob eine Definition formularzugeordnet ist, weiß mb-web; es meldet jedes
//! Element mit einer solchen Definition ([`Document::make_form_associated`]):
//! beim Konstruktor mit `new` gleich, beim Upgrade vor dem Konstruktor. Zu
//! den Kategorien (*listed*, *labelable*, *submittable* und *resettable*,
//! `forms.rs`) gehört es erst als *custom*, wie der Standard es mit
//! *custom element* verlangt; `fieldset-elements-during-construction.html`
//! erwartet es im Konstruktor noch nicht in `fieldset.elements`.
//!
//! Je Element merkt sich das Dokument den Formularbesitzer und ob es
//! abgeschaltet ist (*disabled*), wie es sie zuletzt gemeldet hat, seinen
//! Wert für das Absenden (*submission value*) und seit 22d-2b die
//! Gültigkeit aus `setValidity()`: die Flaggen (*validity flags*) und die
//! *validation message*; mit *customError* steht dieselbe Meldung auch als
//! eigene Meldung (*custom validity error message*, `validity.rs`). Geprüft
//! wird es wie die anderen Formularelemente (`validity.rs`), außer mit
//! `readonly`. Den *validation anchor* hält es nicht, denn ohne Oberfläche
//! zeigt niemand eine Meldung an ihm. Den Besitzer rechnet
//! [`Document::form_owner`] wie für alle Elemente aus dem Baum aus; nach
//! jeder Änderung, nach der der Standard ihn neu setzt (*reset the form
//! owner*) oder nach der sich die Abschaltung ändern kann, vergleicht das
//! Dokument beides mit dem Gemerkten und meldet `formAssociatedCallback`
//! und `formDisabledCallback` ([`CustomElementEvent::FormAssociated`],
//! [`CustomElementEvent::FormDisabled`]):
//!
//! - beim Einfügen und Entfernen für jedes Element im Teilbaum (*insertion
//!   steps*, *removing steps*), dazu für die mit einem Attribut `form`,
//!   wenn ein Element mit ID kommt oder geht;
//! - wenn sich `form` oder `disabled` am Element ändert, `disabled` an
//!   einem `fieldset` darüber oder irgendwo eine ID;
//! - wenn ein `legend` in ein `fieldset` kommt oder es verlässt, für die
//!   Elemente darin, denn das erste `legend` nimmt seinen Inhalt von der
//!   Abschaltung aus.
//!
//! Melden mehrere Elemente nach derselben Änderung, dann in
//! Baumreihenfolge. Die besuchten Knoten zählen in
//! [`Document::take_form_associated_work`], denn Skripte bezahlen sie erst
//! danach, und in [`Document::visits`] für den Parser.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use mb_base::DomString;

use crate::custom::{CustomElementEvent, CustomElementState};
use crate::entry_list::{ENTRY_UNITS, Entry, EntryValue, FileEntry};
use crate::validity::Validity;
use crate::{Document, NodeId};

/// `DOCUMENT_POSITION_FOLLOWING` aus `compareDocumentPosition()`.
const FOLLOWING: u16 = 0x04;

/// Der Wert eines formularzugeordneten Custom Element für das Absenden
/// (*submission value*), wenn er nicht *null* ist.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormValue {
    /// Ein Text, als *scalar value string*.
    Text(DomString),
    /// Ein `File`.
    File(FileEntry),
    /// Die Kopie der Einträge eines `FormData`.
    Entries(Vec<Entry>),
}

impl FormValue {
    /// So viele Codeeinheiten zählt der Wert gegen den Speicher der Seite:
    /// Texte, Namen und Typen mit ihren UTF-16-Codeeinheiten, die Bytes
    /// einer Datei mit einer je zwei Bytes, jeder Eintrag einer Liste mit
    /// [`ENTRY_UNITS`] dazu.
    pub fn units(&self) -> usize {
        match self {
            FormValue::Text(text) => text.len(),
            FormValue::File(file) => file_units(file),
            FormValue::Entries(entries) => entries
                .iter()
                .map(|entry| {
                    let bytes = match &entry.value {
                        EntryValue::File(file) => file.bytes.len().div_ceil(2),
                        EntryValue::Text(_) => 0,
                    };
                    entry_units(entry)
                        .saturating_add(bytes)
                        .saturating_add(ENTRY_UNITS)
                })
                .fold(0, usize::saturating_add),
        }
    }
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// Die Codeeinheiten einer Datei mit ihren Bytes.
fn file_units(file: &FileEntry) -> usize {
    file_name_units(file).saturating_add(file.bytes.len().div_ceil(2))
}

/// Die Codeeinheiten von Name und Typ einer Datei ohne ihre Bytes.
pub(crate) fn file_name_units(file: &FileEntry) -> usize {
    utf16_len(&file.name).saturating_add(utf16_len(&file.content_type))
}

/// Die Codeeinheiten von Name und Wert eines Eintrags, bei einer Datei von
/// Name und Typ, wie sie die Grenze einer Eintragsliste zählt.
pub(crate) fn entry_units(entry: &Entry) -> usize {
    utf16_len(&entry.name).saturating_add(match &entry.value {
        EntryValue::Text(text) => utf16_len(text),
        EntryValue::File(file) => file_name_units(file),
    })
}

/// Was das Dokument je Element mit formularzugeordneter Definition hält.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct FormAssociated {
    /// Der zuletzt gemeldete Formularbesitzer.
    owner: Option<NodeId>,
    /// Ob es zuletzt als abgeschaltet gemeldet war.
    disabled: bool,
    /// *submission value*; `None` ist *null*.
    value: Option<FormValue>,
    /// Die *validity flags* aus `setValidity()`.
    validity: Validity,
    /// *validation message*; leer, wenn keine Flagge gilt.
    message: DomString,
}

/// Die Einträge der Tabelle (für [`Document`]).
pub(crate) type FormAssociatedElements = BTreeMap<NodeId, FormAssociated>;

impl Document {
    /// Ob `element` ein formularzugeordnetes Custom Element ist: mit einer
    /// formularzugeordneten Definition und *custom*.
    pub fn is_form_associated_custom_element(&self, element: NodeId) -> bool {
        self.form_associated.contains_key(&element)
            && self.custom_element_state(element) == Some(CustomElementState::Custom)
    }

    /// Ob `element` eine formularzugeordnete Definition hat, auch schon im
    /// Konstruktor eines Upgrades (siehe oben).
    pub fn has_form_associated_definition(&self, element: NodeId) -> bool {
        self.form_associated.contains_key(&element)
    }

    /// Die Definition von `element` ist formularzugeordnet (siehe oben).
    pub fn make_form_associated(&mut self, element: NodeId) {
        if self.element(element).is_some() && !self.form_associated.contains_key(&element) {
            self.form_associated
                .insert(element, FormAssociated::default());
            // Kategorien und Sammlungen hängen daran.
            self.tree_version = self.tree_version.wrapping_add(1);
        }
    }

    /// Ein Upgrade warf, `element` hat keine Definition mehr. Gibt die
    /// Codeeinheiten zurück, die sein Wert und seine Meldungen zählten.
    pub fn forget_form_associated(&mut self, element: NodeId) -> usize {
        let messages = self.form_validity_units(element);
        let Some(data) = self.form_associated.remove(&element) else {
            return 0;
        };
        self.custom_validity.remove(&element);
        self.tree_version = self.tree_version.wrapping_add(1);
        data.value
            .map_or(0, |value| value.units())
            .saturating_add(messages)
    }

    /// *upgrade an element*, Schritt 10, wenn `element` schon *custom* ist:
    /// *reset the form owner* und die Abschaltung, ohne Meldungen. Gibt
    /// beide zurück; mb-web reiht mit einem Besitzer
    /// `formAssociatedCallback` ein und, wenn es abgeschaltet ist,
    /// `formDisabledCallback` mit *true*.
    pub fn settle_form_associated(&mut self, element: NodeId) -> (Option<NodeId>, bool) {
        if !self.is_form_associated_custom_element(element) {
            return (None, false);
        }
        let (owner, disabled) = self.form_associated_now(element);
        if let Some(data) = self.form_associated.get_mut(&element) {
            data.owner = owner;
            data.disabled = disabled;
        }
        (owner, disabled)
    }

    /// Setzt den Wert von `element` für das Absenden und gibt die
    /// Codeeinheiten des alten zurück; `None`, wenn `element` keine
    /// formularzugeordnete Definition hat.
    pub fn set_form_value(&mut self, element: NodeId, value: Option<FormValue>) -> Option<usize> {
        let data = self.form_associated.get_mut(&element)?;
        let old = std::mem::replace(&mut data.value, value);
        Some(old.map_or(0, |old| old.units()))
    }

    /// Der Wert von `element` für das Absenden; `None` ist *null*.
    pub fn form_value(&self, element: NodeId) -> Option<&FormValue> {
        self.form_associated.get(&element)?.value.as_ref()
    }

    /// `setValidity()` nach der Prüfung der Argumente (Schritte 5 bis 7):
    /// setzt die Flaggen, die *validation message* (leer, wenn keine Flagge
    /// gilt) und die eigene Meldung, die nur mit *customError* bleibt.
    /// `message` ist schon normalisiert. Gibt die Codeeinheiten der alten
    /// Meldungen zurück; `None`, wenn `element` keine formularzugeordnete
    /// Definition hat.
    pub fn set_form_validity(
        &mut self,
        element: NodeId,
        validity: Validity,
        message: DomString,
    ) -> Option<usize> {
        let old = self.form_validity_units(element);
        let data = self.form_associated.get_mut(&element)?;
        data.validity = validity;
        data.message = if validity.is_valid() {
            DomString::new()
        } else {
            message
        };
        let custom = if validity.contains(Validity::CUSTOM_ERROR) {
            data.message.clone()
        } else {
            DomString::new()
        };
        self.set_custom_validity(element, custom);
        Some(old)
    }

    /// Die *validation message* von `element`; `None` ohne
    /// formularzugeordnete Definition.
    pub fn form_validation_message(&self, element: NodeId) -> Option<&DomString> {
        Some(&self.form_associated.get(&element)?.message)
    }

    /// So viele Codeeinheiten zählen die Meldungen von `element` gegen den
    /// Speicher der Seite: die *validation message* und die eigene Meldung.
    pub fn form_validity_units(&self, element: NodeId) -> usize {
        let message = self
            .form_associated
            .get(&element)
            .map_or(0, |data| data.message.len());
        let custom = self.custom_validity(element).map_or(0, DomString::len);
        message.saturating_add(custom)
    }

    /// Die Flaggen aus `setValidity()`; `None` ohne formularzugeordnete
    /// Definition.
    pub(crate) fn form_validity_flags(&self, element: NodeId) -> Option<Validity> {
        Some(self.form_associated.get(&element)?.validity)
    }

    /// Die Knoten, die das Nachrechnen seit dem letzten Aufruf besucht hat;
    /// der Host bezahlt sie.
    pub fn take_form_associated_work(&self) -> u64 {
        self.form_work.replace(0)
    }

    /// Zählt `count` besuchte Knoten für
    /// [`Document::take_form_associated_work`] und [`Document::visits`].
    fn form_visit(&self, count: usize) {
        self.visit(count);
        let count = u64::try_from(count).unwrap_or(u64::MAX);
        self.form_work
            .set(self.form_work.get().saturating_add(count));
    }

    /// Formularbesitzer und Abschaltung von `element`, wie sie jetzt sind.
    fn form_associated_now(&self, element: NodeId) -> (Option<NodeId>, bool) {
        let mut walked = 0usize;
        let owner = self
            .form_owner(element, &mut |count| {
                walked = walked.saturating_add(count);
                true
            })
            .flatten();
        // Die Abschaltung geht dieselben Vorfahren noch einmal.
        self.form_visit(walked.saturating_mul(2));
        (owner, self.form_control_disabled(element))
    }

    /// Rechnet Besitzer und Abschaltung von `element` nach, wenn es ein
    /// formularzugeordnetes Custom Element ist, und meldet, was sich
    /// änderte: erst den Besitzer, dann die Abschaltung.
    pub(crate) fn refresh_form_associated(&mut self, element: NodeId) {
        if !self.is_form_associated_custom_element(element) {
            return;
        }
        let (owner, disabled) = self.form_associated_now(element);
        let Some(data) = self.form_associated.get_mut(&element) else {
            return;
        };
        let moved = std::mem::replace(&mut data.owner, owner) != owner;
        let toggled = std::mem::replace(&mut data.disabled, disabled) != disabled;
        if !self.watch_custom_elements {
            return;
        }
        if moved {
            self.custom_element_events
                .push(CustomElementEvent::FormAssociated {
                    element,
                    form: owner,
                });
        }
        if toggled {
            self.custom_element_events
                .push(CustomElementEvent::FormDisabled { element, disabled });
        }
    }

    /// Nach einer Änderung an `disabled` eines `fieldset` oder an seinem
    /// ersten `legend`: die formularzugeordneten Custom Elements darunter.
    pub(crate) fn refresh_form_associated_below(&mut self, fieldset: NodeId) {
        if self.form_associated.is_empty() {
            return;
        }
        let candidates: Vec<NodeId> = self.form_associated.keys().copied().collect();
        let mut below = Vec::new();
        for element in candidates {
            self.form_visit(1);
            let mut ancestor = self.parent(element);
            while let Some(node) = ancestor {
                self.form_visit(1);
                if node == fieldset {
                    below.push(element);
                    break;
                }
                ancestor = self.parent(node);
            }
        }
        self.refresh_in_tree_order(below);
    }

    /// *reset the form owners with a form attribute*: die
    /// formularzugeordneten Custom Elements mit einem Attribut `form`, mit
    /// `id` nur die, deren Attribut diesen Wert hat. Ob sie im Baum der
    /// Änderung liegen, braucht es nicht: Woanders ändert sich nichts.
    pub(crate) fn refresh_form_attribute_owners(&mut self, id: Option<&DomString>) {
        if self.form_associated.is_empty() {
            return;
        }
        self.form_visit(self.form_associated.len());
        let found: Vec<NodeId> = self
            .form_associated
            .keys()
            .copied()
            .filter(|&element| {
                self.element(element)
                    .and_then(|data| data.attribute("form"))
                    .is_some_and(|value| id.is_none_or(|id| value == id))
            })
            .collect();
        self.refresh_in_tree_order(found);
    }

    /// [`Document::refresh_form_associated`] für `elements` in
    /// Baumreihenfolge, je Baum; die Bäume nach der Nummer ihrer Wurzel.
    fn refresh_in_tree_order(&mut self, elements: Vec<NodeId>) {
        let mut ordered: Vec<(NodeId, NodeId)> = Vec::with_capacity(elements.len());
        if elements.len() > 1 {
            for element in elements {
                let mut root = element;
                while let Some(parent) = self.parent(root) {
                    self.form_visit(1);
                    root = parent;
                }
                ordered.push((root, element));
            }
            let mut walked = 0usize;
            ordered.sort_by(|&(first_root, first), &(second_root, second)| {
                first_root.cmp(&second_root).then_with(|| {
                    if first == second {
                        return Ordering::Equal;
                    }
                    let position = self
                        .compare_document_position(first, second, &mut |count| {
                            walked = walked.saturating_add(count);
                            true
                        })
                        .unwrap_or(0);
                    if position & FOLLOWING != 0 {
                        Ordering::Less
                    } else {
                        Ordering::Greater
                    }
                })
            });
            self.form_visit(walked);
        } else {
            ordered.extend(elements.into_iter().map(|element| (element, element)));
        }
        for (_, element) in ordered {
            self.refresh_form_associated(element);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Namespace;

    fn element(document: &mut Document, name: &str) -> NodeId {
        document.create_element(Some(Namespace::Html), DomString::from(name), Vec::new())
    }

    /// Ein formularzugeordnetes Custom Element `x-f`, wie mb-web es nach
    /// `new` meldet.
    fn custom(document: &mut Document) -> NodeId {
        let face = element(document, "x-f");
        document.set_custom_element_state(face, CustomElementState::Custom);
        document.make_form_associated(face);
        face
    }

    fn set(document: &mut Document, element: NodeId, name: &str, value: &str) {
        let index = document
            .attributes(element)
            .iter()
            .position(|attribute| attribute.local_name == *name);
        match index {
            Some(index) => {
                document.change_attribute(element, index, DomString::from(value));
            }
            None => document.append_attribute(
                element,
                crate::Attribute::new(DomString::from(name), DomString::from(value)),
            ),
        }
    }

    fn remove(document: &mut Document, element: NodeId, name: &str) {
        let index = document
            .attributes(element)
            .iter()
            .position(|attribute| attribute.local_name == *name)
            .expect("Attribut vorhanden");
        document.remove_attribute_at(element, index);
    }

    #[test]
    fn categories_need_the_custom_state() {
        let mut document = Document::new();
        document.watch_custom_elements();
        let face = element(&mut document, "x-f");
        document.make_form_associated(face);
        // Im Konstruktor eines Upgrades: noch nicht *custom*.
        document.set_custom_element_state(face, CustomElementState::Precustomized);
        assert!(document.has_form_associated_definition(face));
        assert!(!document.is_form_associated_custom_element(face));
        assert!(!document.is_listed(face));
        assert!(!document.is_labelable(face));
        document.set_custom_element_state(face, CustomElementState::Custom);
        assert!(document.is_form_associated_custom_element(face));
        assert!(document.is_form_associated(face));
        assert!(document.is_listed(face));
        assert!(document.is_labelable(face));
        assert!(document.is_submittable(face));
        assert!(document.is_resettable(face));
        // Ein anderes Custom Element gehört zu keiner Kategorie.
        let other = element(&mut document, "x-o");
        document.set_custom_element_state(other, CustomElementState::Custom);
        assert!(!document.is_listed(other));
        // Ein Upgrade, das warf, vergisst die Definition.
        document.set_form_value(face, Some(FormValue::Text(DomString::from("abc"))));
        assert_eq!(document.forget_form_associated(face), 3);
        assert!(!document.is_listed(face));
        assert_eq!(document.set_form_value(face, None), None);
    }

    #[test]
    fn owner_and_disabled_changes_are_reported() {
        let mut document = Document::new();
        document.watch_custom_elements();
        let root = document.root();
        let html = element(&mut document, "html");
        document.append(root, html).unwrap();
        let form = element(&mut document, "form");
        document.append(html, form).unwrap();
        let face = custom(&mut document);
        document.take_custom_element_events();
        document.append(form, face).unwrap();
        assert_eq!(
            document.take_custom_element_events(),
            [
                CustomElementEvent::Connected(face),
                CustomElementEvent::FormAssociated {
                    element: face,
                    form: Some(form),
                },
            ]
        );
        assert_eq!(document.form_owner(face, &mut |_| true), Some(Some(form)));
        // `disabled` am Element, Änderungen des Werts melden nichts.
        set(&mut document, face, "disabled", "");
        set(&mut document, face, "disabled", "x");
        let events = document.take_custom_element_events();
        assert!(events.contains(&CustomElementEvent::FormDisabled {
            element: face,
            disabled: true,
        }));
        assert_eq!(
            events
                .iter()
                .filter(|event| matches!(event, CustomElementEvent::FormDisabled { .. }))
                .count(),
            1
        );
        assert!(document.is_actually_disabled(face));
        remove(&mut document, face, "disabled");
        assert!(document.take_custom_element_events().contains(
            &CustomElementEvent::FormDisabled {
                element: face,
                disabled: false,
            }
        ));
        // Entfernen nimmt den Besitzer.
        document.remove(face);
        assert_eq!(
            document.take_custom_element_events(),
            [
                CustomElementEvent::Disconnected(face),
                CustomElementEvent::FormAssociated {
                    element: face,
                    form: None,
                },
            ]
        );
        assert!(!document.has_custom_element_events());
    }

    #[test]
    fn fieldsets_legends_and_form_attributes() {
        let mut document = Document::new();
        document.watch_custom_elements();
        let root = document.root();
        let html = element(&mut document, "html");
        document.append(root, html).unwrap();
        let fieldset = element(&mut document, "fieldset");
        document.append(html, fieldset).unwrap();
        let legend = element(&mut document, "legend");
        document.append(fieldset, legend).unwrap();
        let in_legend = custom(&mut document);
        document.append(legend, in_legend).unwrap();
        let outside = custom(&mut document);
        document.append(fieldset, outside).unwrap();
        document.take_custom_element_events();
        set(&mut document, fieldset, "disabled", "");
        assert_eq!(
            document.take_custom_element_events(),
            [CustomElementEvent::FormDisabled {
                element: outside,
                disabled: true,
            }]
        );
        // Ein neues erstes `legend` nimmt dem alten die Ausnahme.
        let first = element(&mut document, "legend");
        document
            .insert_before(fieldset, first, Some(legend))
            .unwrap();
        assert_eq!(
            document.take_custom_element_events(),
            [CustomElementEvent::FormDisabled {
                element: in_legend,
                disabled: true,
            }]
        );
        document.remove(first);
        assert_eq!(
            document.take_custom_element_events(),
            [CustomElementEvent::FormDisabled {
                element: in_legend,
                disabled: false,
            }]
        );
        // Zwei Elemente nach derselben Änderung in Baumreihenfolge, auch
        // wenn das spätere zuerst entstand.
        remove(&mut document, fieldset, "disabled");
        document.take_custom_element_events();
        let late = custom(&mut document);
        let early = custom(&mut document);
        document.append(html, late).unwrap();
        document.insert_before(html, early, Some(late)).unwrap();
        set(&mut document, late, "form", "f");
        set(&mut document, early, "form", "f");
        document.take_custom_element_events();
        let form = element(&mut document, "form");
        set(&mut document, form, "id", "f");
        document.append(html, form).unwrap();
        assert_eq!(
            document.take_custom_element_events(),
            [
                CustomElementEvent::FormAssociated {
                    element: early,
                    form: Some(form),
                },
                CustomElementEvent::FormAssociated {
                    element: late,
                    form: Some(form),
                },
            ]
        );
        // Eine ID, die sich ändert.
        remove(&mut document, form, "id");
        assert_eq!(document.take_custom_element_events().len(), 2);
        assert_eq!(document.form_owner(late, &mut |_| true), Some(None));
        assert!(document.take_form_associated_work() > 0);
    }

    #[test]
    fn the_parser_pointer_skips_them() {
        let mut document = Document::new();
        let root = document.root();
        let html = element(&mut document, "html");
        document.append(root, html).unwrap();
        let form = element(&mut document, "form");
        document.append(html, form).unwrap();
        let table = element(&mut document, "table");
        document.append(html, table).unwrap();
        let face = custom(&mut document);
        let input = element(&mut document, "input");
        document.set_parser_form_owner(face, form, table);
        document.set_parser_form_owner(input, form, table);
        document.append(table, face).unwrap();
        document.append(table, input).unwrap();
        assert_eq!(document.form_owner(face, &mut |_| true), Some(None));
        assert_eq!(document.form_owner(input, &mut |_| true), Some(Some(form)));
    }

    #[test]
    fn values_count_their_units() {
        let file = FileEntry {
            name: "ä.txt".to_owned(),
            content_type: "text/plain".to_owned(),
            bytes: vec![0; 5],
            last_modified: Some(42.0),
        };
        assert_eq!(FormValue::Text(DomString::from("abc")).units(), 3);
        assert_eq!(FormValue::File(file.clone()).units(), 5 + 10 + 3);
        let entries = vec![
            Entry {
                name: "n".to_owned(),
                value: EntryValue::Text("wert".to_owned()),
            },
            Entry {
                name: "f".to_owned(),
                value: EntryValue::File(file),
            },
        ];
        assert_eq!(
            FormValue::Entries(entries).units(),
            (1 + 4 + ENTRY_UNITS) + (1 + 15 + 3 + ENTRY_UNITS)
        );
    }

    #[test]
    fn set_validity_feeds_the_constraint_validation() {
        let mut document = Document::new();
        let root = document.root();
        let html = element(&mut document, "html");
        document.append(root, html).unwrap();
        let form = element(&mut document, "form");
        document.append(html, form).unwrap();
        let face = custom(&mut document);
        document.append(form, face).unwrap();
        assert_eq!(document.will_validate(face, &mut |_| true), Some(true));
        assert_eq!(
            document.validity_match(face, &mut |_| true),
            Some(Some(true))
        );
        // Flaggen und Meldung; mit *customError* auch die eigene Meldung.
        let flags = Validity::TYPE_MISMATCH.union(Validity::CUSTOM_ERROR);
        assert_eq!(
            document.set_form_validity(face, flags, DomString::from("falsch")),
            Some(0)
        );
        assert_eq!(document.validity(face, &mut |_| true), Some(flags));
        assert_eq!(
            document.form_validation_message(face),
            Some(&DomString::from("falsch"))
        );
        assert_eq!(
            document.custom_validity(face),
            Some(&DomString::from("falsch"))
        );
        assert_eq!(document.form_validity_units(face), 12);
        assert_eq!(
            document.invalid_controls(form, &mut |_| true),
            Some(vec![face])
        );
        assert_eq!(
            document.validity_match(form, &mut |_| true),
            Some(Some(false))
        );
        assert_eq!(
            document.validity_match(face, &mut |_| true),
            Some(Some(false))
        );
        // `readonly` schließt es von der Prüfung aus.
        set(&mut document, face, "readonly", "");
        assert_eq!(document.will_validate(face, &mut |_| true), Some(false));
        assert_eq!(document.validity_match(face, &mut |_| true), Some(None));
        assert_eq!(document.invalid_controls(form, &mut |_| true), Some(vec![]));
        remove(&mut document, face, "readonly");
        // Ohne *customError* keine eigene Meldung, ohne Flaggen keine.
        assert_eq!(
            document.set_form_validity(face, Validity::VALUE_MISSING, DomString::from("leer")),
            Some(12)
        );
        assert_eq!(document.custom_validity(face), None);
        assert_eq!(document.form_validity_units(face), 4);
        assert_eq!(
            document.set_form_validity(face, Validity::default(), DomString::from("egal")),
            Some(4)
        );
        assert_eq!(
            document.form_validation_message(face),
            Some(&DomString::new())
        );
        assert_eq!(
            document.validity(face, &mut |_| true),
            Some(Validity::default())
        );
        // Ein Upgrade, das warf, gibt auch die Meldungen zurück.
        document.set_form_validity(face, Validity::CUSTOM_ERROR, DomString::from("abc"));
        assert_eq!(document.forget_form_associated(face), 6);
        assert_eq!(document.custom_validity(face), None);
        let other = element(&mut document, "x-o");
        assert_eq!(
            document.set_form_validity(other, Validity::CUSTOM_ERROR, DomString::from("x")),
            None
        );
    }
}
