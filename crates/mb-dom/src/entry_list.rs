//! Die Eintragsliste eines Formulars (HTML, Abschnitt 4.10.21.4,
//! *constructing the entry list*): die Namen und Werte, die ein Formular
//! absendet, in Baumreihenfolge seiner Elemente.
//!
//! Ein Eintrag hat einen Namen und einen Wert, beide als *scalar value
//! string* (einzelne Surrogate werden U+FFFD); der Wert ist Text oder eine
//! Datei. Ein `input type=file` liefert ohne gewählte Dateien eine leere
//! Datei ohne Namen mit dem Typ `application/octet-stream`; wählen lässt
//! sich noch nichts. Eine Schaltfläche mit Bild gibt die gewählte
//! Koordinate; ohne Zeigegerät ist das (0, 0).
//!
//! Was noch fehlt: das Ereignis `formdata` mit einem `FormData` (das gibt es
//! noch nicht), formularzugeordnete Custom Elements und der harte
//! Zeilenumbruch eines `textarea` mit `wrap=hard`.

use mb_base::DomString;

use crate::input::InputKind;
use crate::node_api::{Tally, UNITS_PER_NODE};
use crate::{Document, NodeId};

/// Der Wert eines Eintrags.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EntryValue {
    Text(String),
    File(FileEntry),
}

/// Eine Datei in der Eintragsliste.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileEntry {
    pub name: String,
    pub content_type: String,
    pub bytes: Vec<u8>,
}

/// Ein Eintrag (*entry*).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub value: EntryValue,
}

impl Entry {
    /// *create an entry* mit einem Text als Wert.
    fn text(name: String, value: &DomString) -> Entry {
        Entry {
            name,
            value: EntryValue::Text(value.to_string_lossy()),
        }
    }
}

impl Document {
    /// *constructing the entry list* für `form`, abgeschickt von
    /// `submitter` (das Formular selbst oder eine Schaltfläche zum
    /// Absenden). `charset` ist der Name der Kodierung für ein verstecktes
    /// `_charset_`. `work` zählt den Baum des Formulars, die Vorfahren
    /// jedes Elements und die Länge der Werte.
    pub fn form_entry_list(
        &self,
        form: NodeId,
        submitter: NodeId,
        charset: &str,
        work: &mut dyn FnMut(usize) -> bool,
    ) -> Option<Vec<Entry>> {
        let mut tally = Tally::new(work);
        let controls: Vec<NodeId> = self
            .owners_in_tree(form, &mut tally)?
            .into_iter()
            .filter(|&(element, owner)| owner == Some(form) && self.is_submittable(element))
            .map(|(element, _)| element)
            .collect();
        let mut entries = Vec::new();
        for field in controls {
            if self.skipped_field(field, submitter, &mut tally)? {
                continue;
            }
            let kind = self.input_kind(field);
            let name = self
                .element(field)
                .and_then(|data| data.attribute("name"))
                .filter(|name| !name.is_empty());
            if kind == Some(InputKind::Image) {
                // Nur die Schaltfläche, die absendet, und ihre Koordinate.
                let prefix = name.map_or_else(String::new, |name| {
                    let mut prefix = name.to_string_lossy();
                    prefix.push('.');
                    prefix
                });
                for axis in ["x", "y"] {
                    entries.push(Entry {
                        name: format!("{prefix}{axis}"),
                        value: EntryValue::Text("0".to_owned()),
                    });
                }
                continue;
            }
            let Some(name) = name else {
                continue;
            };
            tally.add(name.len() / UNITS_PER_NODE)?;
            let entry_name = name.to_string_lossy();
            match (self.html_name(field), kind) {
                (Some("select"), _) => {
                    for option in self.select_options(field) {
                        tally.visit()?;
                        if self.selectedness(option) && !self.is_actually_disabled(option) {
                            let value = self.option_value(option);
                            tally.add(value.len() / UNITS_PER_NODE)?;
                            entries.push(Entry::text(entry_name.clone(), &value));
                        }
                    }
                }
                (_, Some(InputKind::File)) => entries.push(Entry {
                    name: entry_name,
                    value: EntryValue::File(FileEntry {
                        name: String::new(),
                        content_type: "application/octet-stream".to_owned(),
                        bytes: Vec::new(),
                    }),
                }),
                (_, Some(InputKind::Hidden)) if name.eq_ignore_ascii_case("_charset_") => {
                    entries.push(Entry {
                        name: entry_name,
                        value: EntryValue::Text(charset.to_owned()),
                    });
                }
                _ => {
                    let value = self.submission_value(field);
                    tally.add(value.len() / UNITS_PER_NODE)?;
                    entries.push(Entry::text(entry_name, &value));
                }
            }
            // `dirname` sagt dazu, in welche Richtung der Wert läuft.
            if let Some(dirname) = self
                .element(field)
                .and_then(|data| data.attribute("dirname"))
                .filter(|dirname| !dirname.is_empty())
                && self.is_auto_directionality_form_element(field)
            {
                let direction = self.directionality_counted(field, &mut tally)?;
                entries.push(Entry {
                    name: dirname.to_string_lossy(),
                    value: EntryValue::Text(direction.keyword().to_owned()),
                });
            }
        }
        tally.flush()?;
        Some(entries)
    }

    /// Ob die Eintragsliste `field` auslässt: unter einem `datalist`,
    /// abgeschaltet, eine Schaltfläche, die nicht absendet, oder eine
    /// Checkbox oder ein Radio, die nicht gewählt sind.
    fn skipped_field(
        &self,
        field: NodeId,
        submitter: NodeId,
        tally: &mut Tally<'_>,
    ) -> Option<bool> {
        let mut depth = 0usize;
        let mut ancestor = self.parent(field);
        while let Some(node) = ancestor {
            tally.visit()?;
            depth = depth.saturating_add(1);
            if self.html_name(node) == Some("datalist") {
                return Some(true);
            }
            ancestor = self.parent(node);
        }
        // Ob es abgeschaltet ist, sagen noch einmal dieselben Vorfahren.
        tally.add(depth)?;
        if self.is_actually_disabled(field) {
            return Some(true);
        }
        let kind = self.input_kind(field);
        let button = self.html_name(field) == Some("button")
            || matches!(
                kind,
                Some(InputKind::Submit | InputKind::Image | InputKind::Reset | InputKind::Button)
            );
        if button && field != submitter {
            return Some(true);
        }
        Some(
            matches!(kind, Some(InputKind::Checkbox | InputKind::Radio))
                && !self.checkedness(field),
        )
    }

    /// Der Wert, den ein Element absendet: beim `textarea` der *raw value*
    /// mit jedem Zeilenende als CR LF (*textarea wrapping transformation*
    /// ohne harten Umbruch), beim `button` das Attribut `value`, sonst wie
    /// bei der Schreibrichtung.
    fn submission_value(&self, field: NodeId) -> DomString {
        match self.html_name(field) {
            Some("textarea") => self
                .textarea_raw_value(field)
                .map(|raw| crlf_newlines(&raw))
                .unwrap_or_default(),
            Some("button") => self
                .element(field)
                .and_then(|data| data.attribute("value"))
                .cloned()
                .unwrap_or_default(),
            _ => self.control_value(field),
        }
    }
}

/// Ersetzt jedes CR ohne folgendes LF und jedes LF ohne CR davor durch CR
/// LF.
pub fn crlf_newlines(value: &DomString) -> DomString {
    let mut output = Vec::with_capacity(value.len());
    let mut previous_cr = false;
    for unit in value.code_units() {
        match unit {
            0x0D => {
                output.extend([0x0D, 0x0A]);
                previous_cr = true;
                continue;
            }
            0x0A if previous_cr => {}
            0x0A => output.extend([0x0D, 0x0A]),
            _ => output.push(unit),
        }
        previous_cr = false;
    }
    DomString::from_code_units(&output)
}
