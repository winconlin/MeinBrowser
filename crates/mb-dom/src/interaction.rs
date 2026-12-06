//! Zustand für die Bedienung (HTML, Abschnitte 4.10.5 und 6.6): die
//! *checkedness* von `input` mit `indeterminate`, die Radiogruppe
//! (*radio button group*), das fokussierte Element und was fokussierbar
//! ist (*focusable area*).
//!
//! Ohne Layout weiß das Dokument nicht, was gerendert wird (*being
//! rendered*); als nicht gerendert gilt hier nur, was unter einem HTML-
//! Element mit `hidden` liegt (das UA-Stylesheet macht es `display:
//! none`). Ohne Formularzuordnung nähert die Radiogruppe den
//! Formularbesitzer an: das Formular aus dem Attribut `form` oder das
//! nächste `form` unter den Vorfahren, ohne den Zeiger des Parsers auf das
//! offene Formular.

use std::collections::BTreeMap;

use mb_base::DomString;

use crate::html::State;
use crate::node_api::{Tally, UNITS_PER_NODE};
use crate::{Document, Namespace, NodeId};

/// ASCII-Leerraum (Infra) als UTF-16-Code-Unit.
fn is_ascii_whitespace(unit: u16) -> bool {
    matches!(unit, 0x09 | 0x0A | 0x0C | 0x0D | 0x20)
}

/// *rules for parsing integers*: ob der Wert eine ganze Zahl ergibt.
/// Sehr große Beträge bleiben beim größten Wert stehen.
pub fn parse_integer(input: &DomString) -> Option<i64> {
    let mut units = input.code_units().peekable();
    while units.next_if(|&unit| is_ascii_whitespace(unit)).is_some() {}
    let negative = match units.peek() {
        Some(0x2D) => {
            units.next();
            true
        }
        Some(0x2B) => {
            units.next();
            false
        }
        _ => false,
    };
    let mut value: i64 = 0;
    let mut any_digit = false;
    while let Some(unit) = units.next_if(|unit| (0x30..=0x39).contains(unit)) {
        value = value
            .saturating_mul(10)
            .saturating_add(i64::from(unit.saturating_sub(0x30)));
        any_digit = true;
    }
    any_digit.then_some(if negative {
        value.saturating_neg()
    } else {
        value
    })
}

/// Ob `value` ohne Rücksicht auf ASCII-Groß- und Kleinschreibung `name`
/// ist; `name` ist klein geschrieben.
fn eq_ignore_ascii_case(value: &DomString, name: &str) -> bool {
    value.len() == name.len()
        && value.code_units().zip(name.bytes()).all(|(unit, byte)| {
            let lower = if (0x41..=0x5A).contains(&unit) {
                unit.saturating_add(0x20)
            } else {
                unit
            };
            lower == u16::from(byte)
        })
}

impl Document {
    // Checkedness

    /// Ob `node` ein HTML-`input` ist, dessen Attribut `type` ohne Rücksicht
    /// auf ASCII-Groß- und Kleinschreibung `kind` ist. Ohne gültigen Wert
    /// ist es „text“.
    pub fn is_input_of_type(&self, node: NodeId, kind: &str) -> bool {
        let Some(element) = self.element(node) else {
            return false;
        };
        if !element.is_html("input") {
            return false;
        }
        match element.attribute("type") {
            Some(value) => eq_ignore_ascii_case(value, kind),
            None => kind == "text",
        }
    }

    /// Setzt die *checkedness* eines `input` und sein *dirty checkedness
    /// flag*, wie der Setter von `checked` und die Aktivierung. Die
    /// übrigen Radios der Gruppe ([`Document::radio_group`]) gibt der
    /// Aufrufer frei.
    pub fn set_checkedness(&mut self, input: NodeId, value: bool) {
        if let Some(State::Input { checked, dirty, .. }) = self.state_mut(input) {
            *checked = value;
            *dirty = true;
        }
    }

    /// Nimmt einem `input` die *checkedness*, ohne sein *dirty checkedness
    /// flag* zu ändern, wie es die Radiogruppe mit den übrigen Radios tut.
    pub fn clear_checkedness(&mut self, input: NodeId) {
        if let Some(State::Input { checked, .. }) = self.state_mut(input) {
            *checked = false;
        }
    }

    /// `indeterminate` eines `input`.
    pub fn indeterminate(&self, input: NodeId) -> bool {
        matches!(
            self.state(input),
            Some(State::Input {
                indeterminate: true,
                ..
            })
        )
    }

    pub fn set_indeterminate(&mut self, input: NodeId, value: bool) {
        if let Some(State::Input { indeterminate, .. }) = self.state_mut(input) {
            *indeterminate = value;
        }
    }

    /// Die anderen Radios in der Radiogruppe von `radio` (*radio button
    /// group*) in Baumreihenfolge: im selben Baum, mit demselben nicht
    /// leeren Namen und demselben (angenäherten) Formularbesitzer. Ohne
    /// Namen ist `radio` allein. `work` zählt die besuchten Knoten, die
    /// Wege zu den Vorfahren und die verglichenen Namen; sagt es nein, gibt
    /// es kein Ergebnis.
    pub fn radio_group(
        &self,
        radio: NodeId,
        work: &mut dyn FnMut(usize) -> bool,
    ) -> Option<Vec<NodeId>> {
        let mut tally = Tally::new(work);
        let mut group = Vec::new();
        let name = self
            .element(radio)
            .and_then(|element| element.attribute("name"))
            .filter(|name| !name.is_empty());
        let Some(name) = name else {
            tally.flush()?;
            return Some(group);
        };
        let mut forms = BTreeMap::new();
        let (owner, root) = self.approximate_form_owner(radio, &mut forms, &mut tally)?;
        let mut current = Some(root);
        while let Some(node) = current {
            tally.visit()?;
            if node != radio
                && self.is_input_of_type(node, "radio")
                && let Some(other) = self
                    .element(node)
                    .and_then(|element| element.attribute("name"))
                && other.len() == name.len()
            {
                tally.add(name.len() / UNITS_PER_NODE)?;
                if other == name
                    && self.approximate_form_owner(node, &mut forms, &mut tally)?.0 == owner
                {
                    group.push(node);
                }
            }
            current = self.following(node, root);
        }
        tally.flush()?;
        Some(group)
    }

    /// Der angenäherte Formularbesitzer von `node` und die Wurzel seines
    /// Baums. `forms` merkt sich die Formulare zu den Werten von `form`.
    fn approximate_form_owner(
        &self,
        node: NodeId,
        forms: &mut BTreeMap<DomString, Option<NodeId>>,
        tally: &mut Tally<'_>,
    ) -> Option<(Option<NodeId>, NodeId)> {
        let mut nearest_form = None;
        let mut root = node;
        let mut current = self.parent(node);
        while let Some(ancestor) = current {
            tally.visit()?;
            if nearest_form.is_none()
                && self
                    .element(ancestor)
                    .is_some_and(|element| element.is_html("form"))
            {
                nearest_form = Some(ancestor);
            }
            root = ancestor;
            current = self.parent(ancestor);
        }
        let form_attribute = self
            .element(node)
            .and_then(|element| element.attribute("form"));
        let Some(id) = form_attribute.filter(|_| root == self.root()) else {
            return Some((nearest_form, root));
        };
        if let Some(&owner) = forms.get(id) {
            return Some((owner, root));
        }
        let found = self.element_by_id(root, id, &mut |count| tally.add(count).is_some())?;
        let owner = found.filter(|&found| {
            self.element(found)
                .is_some_and(|element| element.is_html("form"))
        });
        forms.insert(id.clone(), owner);
        Some((owner, root))
    }

    // Fokus

    /// Das fokussierte Element (*focused area* des Dokuments); `None`, wenn
    /// der Viewport fokussiert ist. Verlässt das Element das Dokument, ist
    /// es wieder `None` (*focus fixup rule*).
    pub fn focused(&self) -> Option<NodeId> {
        self.focused
    }

    pub fn set_focused(&mut self, element: Option<NodeId>) {
        self.focused = element;
    }

    /// Ob `node` ohne Layout als *focusable area* gilt: ein Element im
    /// Dokument, nicht unter `inert` oder `hidden`, nicht deaktiviert
    /// (*actually disabled*) und kein `input` „hidden“, das nicht gerendert
    /// wird, das ein gültiges `tabindex` hat oder von sich aus fokussierbar
    /// ist: `a` und `area` mit `href`, `button`, `select`, `textarea` und
    /// `input`, `iframe`, das `summary` für sein `details`, `audio` und
    /// `video` mit `controls`, ein *editing host* und SVG-`a` mit `href`.
    /// Der Aufrufer bezahlt den Weg zu den Vorfahren.
    pub fn is_focusable_area(&self, node: NodeId) -> bool {
        let Some(element) = self.element(node) else {
            return false;
        };
        let mut root = node;
        let mut current = Some(node);
        while let Some(ancestor) = current {
            if let Some(element) = self.element(ancestor)
                && element.namespace == Some(Namespace::Html)
                && (element.attribute("inert").is_some() || element.attribute("hidden").is_some())
            {
                return false;
            }
            root = ancestor;
            current = self.parent(ancestor);
        }
        if root != self.root() {
            return false;
        }
        // Auch ein `tabindex` macht ein deaktiviertes Element oder ein
        // verstecktes `input` nicht fokussierbar.
        if self.is_actually_disabled(node) || self.is_input_of_type(node, "hidden") {
            return false;
        }
        if element
            .attribute("tabindex")
            .is_some_and(|value| parse_integer(value).is_some())
        {
            return true;
        }
        let has = |name: &str| element.attribute(name).is_some();
        match element.namespace {
            Some(Namespace::Html) => match element.local_name.as_ascii() {
                Some("a" | "area") => has("href"),
                Some("button" | "select" | "textarea" | "input") => true,
                Some("iframe") => true,
                Some("summary") => self.is_summary_for_details(node),
                Some("audio" | "video") => has("controls"),
                _ => element.attribute("contenteditable").is_some_and(|value| {
                    ["", "true", "plaintext-only"]
                        .iter()
                        .any(|keyword| eq_ignore_ascii_case(value, keyword))
                }),
            },
            Some(Namespace::Svg) => {
                element.local_name == *"a"
                    && (has("href")
                        || element.attributes.iter().any(|attribute| {
                            attribute.namespace == Some(Namespace::XLink)
                                && attribute.local_name == *"href"
                        }))
            }
            _ => false,
        }
    }

    /// Ob `node` das erste `summary`-Kind eines `details` ist (*summary
    /// for its parent details*).
    fn is_summary_for_details(&self, node: NodeId) -> bool {
        let Some(parent) = self.parent(node) else {
            return false;
        };
        if !self
            .element(parent)
            .is_some_and(|parent| parent.is_html("details"))
        {
            return false;
        }
        self.children(parent).find(|&child| {
            self.element(child)
                .is_some_and(|child| child.is_html("summary"))
        }) == Some(node)
    }
}

#[cfg(test)]
mod tests {
    use mb_base::DomString;

    use super::parse_integer;
    use crate::{Attribute, Document, Namespace, NodeId};

    fn element(document: &mut Document, name: &str, attributes: &[(&str, &str)]) -> NodeId {
        let attributes = attributes
            .iter()
            .map(|(name, value)| Attribute {
                namespace: None,
                prefix: None,
                local_name: DomString::from(*name),
                value: DomString::from(*value),
            })
            .collect();
        document.create_element(Some(Namespace::Html), DomString::from(name), attributes)
    }

    fn unlimited(_: usize) -> bool {
        true
    }

    fn set_checked(document: &mut Document, input: NodeId, present: bool) {
        let index = document
            .attributes(input)
            .iter()
            .position(|attribute| attribute.local_name == *"checked");
        match (index, present) {
            (Some(index), false) => {
                document.remove_attribute_at(input, index);
            }
            (None, true) => document.append_attribute(
                input,
                Attribute {
                    namespace: None,
                    prefix: None,
                    local_name: DomString::from("checked"),
                    value: DomString::new(),
                },
            ),
            _ => {}
        }
    }

    #[test]
    fn integers_parse_like_html() {
        let parse = |text: &str| parse_integer(&DomString::from(text));
        assert_eq!(parse(" -12x"), Some(-12));
        assert_eq!(parse("+3"), Some(3));
        assert_eq!(parse("x1"), None);
        assert_eq!(parse("-"), None);
        assert_eq!(parse("99999999999999999999"), Some(i64::MAX));
    }

    #[test]
    fn checkedness_follows_the_attribute_until_dirty() {
        let mut document = Document::new();
        let input = element(
            &mut document,
            "input",
            &[("type", "CheckBox"), ("checked", "")],
        );
        assert!(document.is_input_of_type(input, "checkbox"));
        assert!(document.checkedness(input));
        set_checked(&mut document, input, false);
        assert!(!document.checkedness(input));
        set_checked(&mut document, input, true);
        assert!(document.checkedness(input));
        document.set_checkedness(input, false);
        set_checked(&mut document, input, false);
        set_checked(&mut document, input, true);
        assert!(!document.checkedness(input));
        // Die Kopie übernimmt den Zustand, nicht `indeterminate`.
        document.set_indeterminate(input, true);
        let copy = document.clone_node(input, false).expect("Kopie");
        assert!(!document.checkedness(copy) && !document.indeterminate(copy));
        document.set_checkedness(input, true);
        let copy = document.clone_node(input, false).expect("Kopie");
        set_checked(&mut document, copy, false);
        assert!(document.checkedness(copy));
    }

    #[test]
    fn radio_groups_share_name_tree_and_form() {
        let mut document = Document::new();
        let root = document.root();
        let body = element(&mut document, "body", &[]);
        document.append(root, body).expect("einfügen");
        let form = element(&mut document, "form", &[("id", "f")]);
        document.append(body, form).expect("einfügen");
        let radio = |document: &mut Document, name: &str, extra: &[(&str, &str)]| {
            let mut attributes = vec![("type", "radio"), ("name", name)];
            attributes.extend_from_slice(extra);
            element(document, "input", &attributes)
        };
        let a = radio(&mut document, "x", &[]);
        let b = radio(&mut document, "x", &[]);
        let in_form = radio(&mut document, "x", &[]);
        let by_attribute = radio(&mut document, "x", &[("form", "f")]);
        let other_name = radio(&mut document, "X", &[]);
        let detached = radio(&mut document, "x", &[]);
        for node in [a, b, by_attribute, other_name] {
            document.append(body, node).expect("einfügen");
        }
        document.append(form, in_form).expect("einfügen");
        assert_eq!(document.radio_group(a, &mut unlimited), Some(vec![b]));
        assert_eq!(
            document.radio_group(in_form, &mut unlimited),
            Some(vec![by_attribute])
        );
        assert_eq!(document.radio_group(detached, &mut unlimited), Some(vec![]));
        let unnamed = element(&mut document, "input", &[("type", "radio")]);
        document.append(body, unnamed).expect("einfügen");
        assert_eq!(document.radio_group(unnamed, &mut unlimited), Some(vec![]));
        assert_eq!(document.radio_group(a, &mut |_| false), None);
    }

    #[test]
    fn focusable_areas_and_focus_fixup() {
        let mut document = Document::new();
        let root = document.root();
        let body = element(&mut document, "body", &[]);
        document.append(root, body).expect("einfügen");
        let link = element(&mut document, "a", &[("href", "#")]);
        let plain = element(&mut document, "a", &[]);
        let tab = element(&mut document, "span", &[("tabindex", "-1")]);
        let bad_tab = element(&mut document, "span", &[("tabindex", "x")]);
        let hidden_input = element(&mut document, "input", &[("type", "HIDDEN")]);
        let disabled = element(&mut document, "button", &[("disabled", "")]);
        let disabled_tab = element(
            &mut document,
            "button",
            &[("disabled", ""), ("tabindex", "0")],
        );
        let hidden_tab = element(
            &mut document,
            "input",
            &[("type", "hidden"), ("tabindex", "0")],
        );
        let editable = element(&mut document, "div", &[("contenteditable", "")]);
        let wrapper = element(&mut document, "div", &[("hidden", "")]);
        let inside_hidden = element(&mut document, "button", &[]);
        for node in [
            link,
            plain,
            tab,
            bad_tab,
            hidden_input,
            disabled,
            disabled_tab,
            hidden_tab,
            editable,
            wrapper,
        ] {
            document.append(body, node).expect("einfügen");
        }
        document.append(wrapper, inside_hidden).expect("einfügen");
        let focusable: Vec<bool> = [
            link,
            plain,
            tab,
            bad_tab,
            hidden_input,
            disabled,
            disabled_tab,
            hidden_tab,
            editable,
            inside_hidden,
        ]
        .iter()
        .map(|&node| document.is_focusable_area(node))
        .collect();
        assert_eq!(
            focusable,
            [
                true, false, true, false, false, false, false, false, true, false
            ]
        );
        let detached = element(&mut document, "button", &[]);
        assert!(!document.is_focusable_area(detached));

        document.set_focused(Some(link));
        assert_eq!(document.focused(), Some(link));
        let removed = document.pre_remove(body, root);
        assert!(removed.is_ok());
        assert_eq!(document.focused(), None);
    }
}
