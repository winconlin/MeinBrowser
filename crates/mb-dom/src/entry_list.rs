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
//! Das Ereignis `formdata` mit einem `FormData` aus dieser Liste feuert
//! mb-web (`bindings/form_data.rs`), denn es braucht Skripte.
//!
//! Ein formularzugeordnetes Custom Element gibt seinen Wert aus
//! `setFormValue()` (*entry construction algorithm*): die Einträge eines
//! `FormData` ohne Rücksicht auf `name`, sonst mit `name` einen Eintrag mit
//! Text oder Datei, ohne Wert keinen.
//!
//! Was noch fehlt: der harte Zeilenumbruch eines `textarea` mit `wrap=hard`.

use mb_base::DomString;

use crate::form_associated::{FormValue, entry_units, file_name_units};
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
#[derive(Clone, Debug)]
pub struct FileEntry {
    pub name: String,
    pub content_type: String,
    pub bytes: Vec<u8>,
    /// `lastModified` des `File`, aus dem sie stammt; *None* für eine neue
    /// Datei des Browsers, die beim Anlegen des `File` die aktuelle Zeit
    /// bekommt.
    pub last_modified: Option<f64>,
}

/// Gleich sind zwei Dateien, wenn alle Teile gleich sind, die Zeit Bit für
/// Bit.
impl PartialEq for FileEntry {
    fn eq(&self, other: &FileEntry) -> bool {
        self.name == other.name
            && self.content_type == other.content_type
            && self.bytes == other.bytes
            && self.last_modified.map(f64::to_bits) == other.last_modified.map(f64::to_bits)
    }
}

impl Eq for FileEntry {}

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
    /// jedes Elements und die Länge jedes Namens und Werts, auch jeder
    /// Kopie eines Namens, denn ein `select` gibt jeder gewählten Option
    /// seinen Namen. Namen und Werte aller Einträge dürfen zusammen mit
    /// [`ENTRY_UNITS`] je Eintrag höchstens `max_units` Code-Einheiten
    /// haben; `None`, wenn `work` absagt oder die Liste größer würde.
    pub fn form_entry_list(
        &self,
        form: NodeId,
        submitter: NodeId,
        charset: &str,
        max_units: usize,
        work: &mut dyn FnMut(usize) -> bool,
    ) -> Option<Vec<Entry>> {
        let mut tally = Tally::new(work);
        let mut size = EntrySize {
            units: 0,
            max_units,
        };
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
            let name = self
                .element(field)
                .and_then(|data| data.attribute("name"))
                .filter(|name| !name.is_empty());
            if self.is_form_associated_custom_element(field) {
                match self.form_value(field) {
                    Some(FormValue::Entries(list)) => {
                        for found in list {
                            size.take(entry_units(found), &mut tally)?;
                            entries.push(found.clone());
                        }
                    }
                    Some(FormValue::Text(text)) => {
                        if let Some(name) = name {
                            size.take(name.len().saturating_add(text.len()), &mut tally)?;
                            entries.push(Entry::text(name.to_string_lossy(), text));
                        }
                    }
                    Some(FormValue::File(file)) => {
                        if let Some(name) = name {
                            size.take(
                                name.len().saturating_add(file_name_units(file)),
                                &mut tally,
                            )?;
                            entries.push(Entry {
                                name: name.to_string_lossy(),
                                value: EntryValue::File(file.clone()),
                            });
                        }
                    }
                    None => {}
                }
                continue;
            }
            let kind = self.input_kind(field);
            if kind == Some(InputKind::Image) {
                // Nur die Schaltfläche, die absendet, und ihre Koordinate.
                let prefix = name.map_or_else(String::new, |name| {
                    let mut prefix = name.to_string_lossy();
                    prefix.push('.');
                    prefix
                });
                for axis in ["x", "y"] {
                    let units = name.map_or(0, |name| name.len()).saturating_add(3);
                    size.take(units, &mut tally)?;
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
            match (self.html_name(field), kind) {
                (Some("select"), _) => {
                    for option in self.select_options(field) {
                        tally.visit()?;
                        if self.selectedness(option) && !self.is_actually_disabled(option) {
                            // Jede Option kopiert den Namen; jede Kopie zählt.
                            let value = self.option_value(option);
                            size.take(name.len().saturating_add(value.len()), &mut tally)?;
                            entries.push(Entry::text(name.to_string_lossy(), &value));
                        }
                    }
                }
                (_, Some(InputKind::File)) => {
                    size.take(name.len(), &mut tally)?;
                    entries.push(Entry {
                        name: name.to_string_lossy(),
                        value: EntryValue::File(FileEntry {
                            name: String::new(),
                            content_type: "application/octet-stream".to_owned(),
                            bytes: Vec::new(),
                            last_modified: None,
                        }),
                    });
                }
                (_, Some(InputKind::Hidden)) if name.eq_ignore_ascii_case("_charset_") => {
                    size.take(name.len().saturating_add(charset.len()), &mut tally)?;
                    entries.push(Entry {
                        name: name.to_string_lossy(),
                        value: EntryValue::Text(charset.to_owned()),
                    });
                }
                _ => {
                    let value = self.submission_value(field);
                    size.take(name.len().saturating_add(value.len()), &mut tally)?;
                    entries.push(Entry::text(name.to_string_lossy(), &value));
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
                size.take(dirname.len().saturating_add(3), &mut tally)?;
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
    /// mit jedem Zeilenende als LF (*textarea wrapping transformation*
    /// ohne harten Umbruch, also der *API value*; CR LF machen erst die
    /// Kodierungen daraus), beim `button` das Attribut `value`, sonst wie
    /// bei der Schreibrichtung.
    fn submission_value(&self, field: NodeId) -> DomString {
        match self.html_name(field) {
            Some("textarea") => self.textarea_api_value(field).unwrap_or_default(),
            Some("button") => self
                .element(field)
                .and_then(|data| data.attribute("value"))
                .cloned()
                .unwrap_or_default(),
            _ => self.control_value(field),
        }
    }
}

/// So viele Code-Einheiten zählt jeder Eintrag zu Name und Wert dazu, für
/// die Zeilen, die eine Kodierung um ihn legt, etwa die Kopfzeilen eines
/// Teils von `multipart/form-data`.
pub const ENTRY_UNITS: usize = 16;

/// Die Größe einer Eintragsliste in Code-Einheiten und ihre Grenze.
struct EntrySize {
    units: usize,
    max_units: usize,
}

impl EntrySize {
    /// Bezahlt einen Eintrag mit `units` Code-Einheiten in Name und Wert,
    /// bevor er angelegt wird: als Arbeit und mit [`ENTRY_UNITS`] dazu aus
    /// der Grenze der Liste. `None`, wenn die Arbeit absagt oder die Grenze
    /// nicht reicht.
    fn take(&mut self, units: usize, tally: &mut Tally<'_>) -> Option<()> {
        tally.add(units / UNITS_PER_NODE)?;
        self.units = self.units.saturating_add(units).saturating_add(ENTRY_UNITS);
        (self.units <= self.max_units).then_some(())
    }
}
