//! Die Schreibrichtung eines Elements (HTML, Abschnitt 3.2.6.4, *the
//! directionality*): `ltr` oder `rtl` aus dem Attribut `dir`, bei `auto`
//! aus dem ersten stark gerichteten Zeichen im Wert oder Text, sonst vom
//! Elternelement.
//!
//! Gebraucht wird sie bisher nur für `dirname` beim Absenden eines
//! Formulars. Die Wege durch den Baum melden ihre Arbeit an einen Zähler
//! wie [`Document::filter_elements`]; Schattenbäume und `slot` gibt es noch
//! nicht.

use mb_base::DomString;
use mb_unicode::{BidiClass, bidi_class};

use crate::input::{InputKind, ValueMode};
use crate::node_api::{Tally, UNITS_PER_NODE, is_text};
use crate::{Document, Namespace, NodeId};

/// Eine Schreibrichtung.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Ltr,
    Rtl,
}

impl Direction {
    /// `ltr` oder `rtl`.
    pub fn keyword(self) -> &'static str {
        match self {
            Direction::Ltr => "ltr",
            Direction::Rtl => "rtl",
        }
    }
}

/// Der Zustand des Attributs `dir`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DirState {
    Ltr,
    Rtl,
    Auto,
    /// Kein oder ein ungültiger Wert.
    Undefined,
}

impl Document {
    /// *the directionality* von `element`. `work` zählt die Vorfahren, die
    /// Knoten unter einem Element mit `dir=auto` und die Zeichen, die die
    /// Suche nach einem stark gerichteten Zeichen liest.
    pub fn directionality(
        &self,
        element: NodeId,
        work: &mut dyn FnMut(usize) -> bool,
    ) -> Option<Direction> {
        let mut tally = Tally::new(work);
        let direction = self.directionality_counted(element, &mut tally)?;
        tally.flush()?;
        Some(direction)
    }

    pub(crate) fn directionality_counted(
        &self,
        element: NodeId,
        tally: &mut Tally<'_>,
    ) -> Option<Direction> {
        // Die Schritte für *undefined* gehen zum Elternelement
        // (*parent directionality*), solange keins sie entscheidet.
        let mut current = element;
        loop {
            tally.visit()?;
            let auto = match self.dir_state(current) {
                DirState::Ltr => return Some(Direction::Ltr),
                DirState::Rtl => return Some(Direction::Rtl),
                DirState::Auto => true,
                DirState::Undefined => self.html_name(current) == Some("bdi"),
            };
            if auto {
                return Some(
                    self.auto_directionality(current, tally)?
                        .unwrap_or(Direction::Ltr),
                );
            }
            if self.input_kind(current) == Some(InputKind::Tel) {
                return Some(Direction::Ltr);
            }
            match self
                .parent(current)
                .filter(|&parent| self.element(parent).is_some())
            {
                Some(parent) => current = parent,
                None => return Some(Direction::Ltr),
            }
        }
    }

    /// Der Zustand des Attributs `dir` eines HTML-Elements; andere Elemente
    /// haben keins.
    fn dir_state(&self, element: NodeId) -> DirState {
        let Some(data) = self.element(element) else {
            return DirState::Undefined;
        };
        if data.namespace != Some(Namespace::Html) {
            return DirState::Undefined;
        }
        let Some(value) = data.attribute("dir") else {
            return DirState::Undefined;
        };
        let value = value.to_ascii_lowercase();
        if value == *"ltr" {
            DirState::Ltr
        } else if value == *"rtl" {
            DirState::Rtl
        } else if value == *"auto" {
            DirState::Auto
        } else {
            DirState::Undefined
        }
    }

    /// *auto-directionality form-associated element*: `input` in den
    /// Zuständen *Hidden*, *Text*, *Search*, *Telephone*, *URL*, *Email*,
    /// *Password*, *Submit Button*, *Reset Button* und *Button* und
    /// `textarea`.
    pub fn is_auto_directionality_form_element(&self, element: NodeId) -> bool {
        match self.html_name(element) {
            Some("textarea") => true,
            Some("input") => matches!(
                self.input_kind(element),
                Some(
                    InputKind::Hidden
                        | InputKind::Text
                        | InputKind::Search
                        | InputKind::Tel
                        | InputKind::Url
                        | InputKind::Email
                        | InputKind::Password
                        | InputKind::Submit
                        | InputKind::Reset
                        | InputKind::Button
                )
            ),
            _ => false,
        }
    }

    /// Der Wert eines `input` oder `textarea`, wie ihn die Schreibrichtung
    /// und das Absenden lesen: bei `input` je nach Modus der Wert, das
    /// Attribut `value` oder „on“, bei `textarea` der *API value*.
    pub(crate) fn control_value(&self, element: NodeId) -> DomString {
        match self.html_name(element) {
            Some("textarea") => self.textarea_api_value(element).unwrap_or_default(),
            Some("input") => {
                let attribute = || {
                    self.element(element)
                        .and_then(|data| data.attribute("value"))
                        .cloned()
                };
                match self.input_kind(element).map(InputKind::value_mode) {
                    Some(ValueMode::Value) => {
                        self.input_value(element).cloned().unwrap_or_default()
                    }
                    Some(ValueMode::DefaultOn) => {
                        attribute().unwrap_or_else(|| DomString::from("on"))
                    }
                    Some(ValueMode::Default) => attribute().unwrap_or_default(),
                    Some(ValueMode::Filename) | None => DomString::default(),
                }
            }
            _ => DomString::default(),
        }
    }

    /// *auto directionality*: beim Formularelement aus seinem Wert, sonst
    /// aus dem ersten Text darunter, der ein stark gerichtetes Zeichen hat
    /// (*contained text auto directionality*). `None`, wenn keins da ist.
    fn auto_directionality(
        &self,
        element: NodeId,
        tally: &mut Tally<'_>,
    ) -> Option<Option<Direction>> {
        if self.is_auto_directionality_form_element(element) {
            let value = self.control_value(element);
            tally.add(value.len() / UNITS_PER_NODE)?;
            return Some(match first_strong(&value) {
                Some(direction) => Some(direction),
                None if value.is_empty() => None,
                None => Some(Direction::Ltr),
            });
        }
        let mut current = self.first_child(element);
        while let Some(node) = current {
            tally.visit()?;
            let skip = self.element(node).is_some_and(|data| {
                data.namespace == Some(Namespace::Html)
                    && (matches!(
                        data.local_name.as_ascii(),
                        Some("bdi" | "script" | "style" | "textarea")
                    ) || self.dir_state(node) != DirState::Undefined)
            });
            if skip {
                current = self.following_skipping_children(node, element);
                continue;
            }
            if self.kind(node).is_some_and(is_text)
                && let Some(data) = self.data(node)
            {
                tally.add(data.len() / UNITS_PER_NODE)?;
                if let Some(direction) = first_strong(data) {
                    return Some(Some(direction));
                }
            }
            current = self.following(node, element);
        }
        Some(None)
    }
}

/// Die Richtung des ersten Zeichens mit der Bidi-Klasse L, R oder AL in
/// `text` (*text node directionality*); `None` ohne ein solches.
fn first_strong(text: &DomString) -> Option<Direction> {
    text.code_points()
        .find_map(|code_point| match bidi_class(code_point.value()) {
            BidiClass::LeftToRight => Some(Direction::Ltr),
            BidiClass::RightToLeft | BidiClass::ArabicLetter => Some(Direction::Rtl),
            _ => None,
        })
}
