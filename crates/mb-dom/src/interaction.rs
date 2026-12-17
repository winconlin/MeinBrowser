//! Zustand für die Bedienung (HTML, Abschnitte 4.10.5 und 6.6): die
//! *checkedness* von `input` mit `indeterminate`, die Radiogruppe
//! (*radio button group*), das fokussierte Element und was fokussierbar
//! ist (*focusable area*).
//!
//! Ohne Layout weiß das Dokument nicht, was gerendert wird (*being
//! rendered*); als nicht gerendert gilt hier nur, was unter einem HTML-
//! Element mit `hidden` liegt (das UA-Stylesheet macht es `display:
//! none`). Den Formularbesitzer der Radiogruppe liefert `forms.rs`.

use std::collections::{BTreeMap, BTreeSet};

use mb_base::DomString;

use crate::html::State;
use crate::input::InputKind;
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
    /// leeren Namen und demselben Formularbesitzer. Ohne Namen ist `radio`
    /// allein. `work` zählt die besuchten Knoten und die verglichenen
    /// Namen; sagt es nein, gibt es kein Ergebnis.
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
        let owners = self.owners_in_tree(radio, &mut tally)?;
        let owner = owners
            .iter()
            .find(|&&(element, _)| element == radio)
            .and_then(|&(_, owner)| owner);
        for &(node, other_owner) in &owners {
            if node != radio
                && self.is_input_of_type(node, "radio")
                && let Some(other) = self
                    .element(node)
                    .and_then(|element| element.attribute("name"))
                && other.len() == name.len()
            {
                tally.add(name.len() / UNITS_PER_NODE)?;
                if other == name && other_owner == owner {
                    group.push(node);
                }
            }
        }
        tally.flush()?;
        Some(group)
    }

    /// Die Regel der Radiogruppe: Ist `radio` ein gewähltes Radio, sind die
    /// übrigen Radios seiner Gruppe nicht mehr gewählt. HTML wendet sie an,
    /// wenn die *checkedness* wahr wird, sich `name` oder der
    /// Formularbesitzer ändert, der Typ wechselt oder das Element ins
    /// Dokument kommt. Der Weg durch den Baum zählt in
    /// [`Document::visits`]; Skripte bezahlen ihn vorher
    /// ([`Document::may_settle_radio_group`], [`crate::TreeSize::options`]).
    pub(crate) fn settle_radio_group(&mut self, radio: NodeId) {
        if self.input_kind(radio) != Some(InputKind::Radio) || !self.checkedness(radio) {
            return;
        }
        let group = self.radio_group(radio, &mut |count| {
            self.visit(count);
            true
        });
        for other in group.into_iter().flatten() {
            self.clear_checkedness(other);
        }
    }

    /// Ob eine Änderung des Attributs `local_name` (ohne Namensraum) an
    /// `element` die Regel der Radiogruppe anwenden kann. Dann geht sie
    /// durch den ganzen Baum von `element`, und ein Skript bezahlt den
    /// vorher.
    pub fn may_settle_radio_group(&self, element: NodeId, local_name: &DomString) -> bool {
        let Some(name) = local_name.as_ascii() else {
            return false;
        };
        if self.html_name(element) != Some("input") {
            return false;
        }
        match name {
            "checked" => self.input_kind(element) == Some(InputKind::Radio),
            "name" | "type" | "form" => self.checkedness(element),
            _ => false,
        }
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
    /// Dokument, nicht unter `inert` oder `hidden` (auch nicht über einen
    /// Shadow Host hinweg), kein Shadow Host, der den Fokus weitergibt
    /// (`delegatesFocus`), nicht deaktiviert (*actually disabled*) und kein
    /// `input` „hidden“, das nicht gerendert wird, das ein gültiges
    /// `tabindex` hat oder von sich aus fokussierbar ist: `a` und `area` mit
    /// `href`, `button`, `select`, `textarea` und `input`, `iframe`, das
    /// `summary` für sein `details`, `audio` und `video` mit `controls`, ein
    /// *editing host* und SVG-`a` mit `href`. Der Aufrufer bezahlt den Weg
    /// zu den Vorfahren.
    ///
    /// Ohne Layout heißt gerendert: im flachen Baum (*flat tree*, CSS
    /// Scoping). Ein Kind eines Shadow Host gehört nur dazu, wenn es einem
    /// Slot zugeordnet ist, und hängt dann unter dem Slot; der Ersatzinhalt
    /// eines Slots mit Knoten gehört nicht dazu. Die Vorfahren für `inert`
    /// und `hidden` sind die im flachen Baum.
    pub fn is_focusable_area(&self, node: NodeId) -> bool {
        self.focusable_area_walk(node).0
    }

    /// [`Document::is_focusable_area`] und wie viele Vorfahren der Weg
    /// besucht hat; die anderen Wege (`fieldset`, `select`) sind höchstens
    /// so lang.
    fn focusable_area_walk(&self, node: NodeId) -> (bool, usize) {
        let Some(element) = self.element(node) else {
            return (false, 0);
        };
        let mut steps = 0usize;
        let mut root = node;
        let mut current = Some(node);
        while let Some(ancestor) = current {
            steps = steps.saturating_add(1);
            if let Some(element) = self.element(ancestor)
                && element.namespace == Some(Namespace::Html)
                && (element.attribute("inert").is_some() || element.attribute("hidden").is_some())
            {
                return (false, steps);
            }
            root = ancestor;
            current = match self.parent(ancestor) {
                // Ein Kind eines Host hängt unter seinem Slot, ohne Slot
                // wird es nicht gerendert.
                Some(parent) if self.shadow_root(parent).is_some() => {
                    match self.assigned_slot(ancestor) {
                        Some(slot) => Some(slot),
                        None => return (false, steps),
                    }
                }
                // Hat ein Slot Knoten, wird sein Ersatzinhalt nicht
                // gerendert; Knoten hat nur ein Slot in einem Shadow Tree.
                Some(parent) if self.has_assigned_nodes(parent) => {
                    return (false, steps);
                }
                Some(parent) => Some(parent),
                None => self.shadow_host(ancestor),
            };
        }
        // Nur das Dokument der Seite hat einen Browsing-Kontext und wird
        // dargestellt; Elemente anderer Dokumente sind nie fokussierbar.
        if root != self.root() || self.delegates_focus(node) {
            return (false, steps);
        }
        (self.focusable_element(node, element), steps)
    }

    /// Ob das Element einen Shadow Root mit `delegatesFocus` hat.
    pub fn delegates_focus(&self, element: NodeId) -> bool {
        self.shadow_root(element)
            .and_then(|shadow| self.shadow_root_data(shadow))
            .is_some_and(|shadow| shadow.delegates_focus)
    }

    /// Die Bedingungen von [`Document::is_focusable_area`], die am Element
    /// selbst hängen.
    fn focusable_element(&self, node: NodeId, element: &crate::Element) -> bool {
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

    /// Was `focus()` an `target` fokussiert (HTML, *focusing steps*,
    /// Schritt 1, mit *get the focusable area*): `target` selbst, wenn es
    /// eine *focusable area* ist; für einen Shadow Host mit `delegatesFocus`
    /// das fokussierte Element `focused`, wenn es im Host liegt, sonst
    /// seinen *focus delegate*; sonst nichts. Der Viewport für das
    /// Wurzelelement und Frames kommen hier nicht vor; der Auslöser ist nie
    /// ein Klick.
    ///
    /// Der *focus delegate* eines Host sucht in seinem Shadow Tree erst ein
    /// Element mit `autofocus` (*autofocus delegate*), dann irgendeines, das
    /// fokussierbar ist oder selbst weitergibt. Das geht ohne Rekursion über
    /// einen Stapel; das Ergebnis je Host merkt es sich, also besucht es
    /// jeden Shadow Tree höchstens zweimal. `work` bekommt jeden Knoten und
    /// die Wege zu den Vorfahren; `None`, wenn es nein sagt.
    pub fn focus_target(
        &self,
        target: NodeId,
        focused: Option<NodeId>,
        work: &mut dyn FnMut(usize) -> bool,
    ) -> Option<Option<NodeId>> {
        let mut tally = Tally::new(work);
        let (focusable, steps) = self.focusable_area_walk(target);
        tally.add(steps.saturating_mul(3))?;
        let result = if focusable {
            Some(target)
        } else if self.delegates_focus(target) {
            self.delegated_focus(target, focused, &mut tally)?
        } else {
            None
        };
        tally.flush()?;
        Some(result)
    }

    /// *get the focusable area* für den Shadow Host `host` mit
    /// `delegatesFocus`, siehe [`Document::focus_target`].
    fn delegated_focus(
        &self,
        host: NodeId,
        focused: Option<NodeId>,
        tally: &mut Tally<'_>,
    ) -> Option<Option<NodeId>> {
        /// Ein Host, dessen *focus delegate* noch gesucht wird: wo (`root`),
        /// in welchem Durchgang und bis wohin.
        struct Search {
            host: NodeId,
            root: NodeId,
            autofocus: bool,
            cursor: Option<NodeId>,
        }
        // Liegt das fokussierte Element in einem Host, bleibt es.
        let mut holding = BTreeSet::new();
        let mut current = focused;
        while let Some(node) = current {
            tally.visit()?;
            holding.insert(node);
            current = self.parent(node).or_else(|| self.shadow_host(node));
        }
        let mut known: BTreeMap<NodeId, Option<NodeId>> = BTreeMap::new();
        let start = |host: NodeId| -> Option<Search> {
            let root = self.shadow_root(host)?;
            Some(Search {
                host,
                root,
                autofocus: true,
                cursor: None,
            })
        };
        if holding.contains(&host) {
            return Some(focused);
        }
        let Some(first) = start(host) else {
            return Some(None);
        };
        let mut stack = vec![first];
        while let Some(search) = stack.last_mut() {
            let next = match search.cursor {
                None => self.first_child(search.root),
                Some(node) => self.following(node, search.root),
            };
            let Some(node) = next else {
                if search.autofocus {
                    search.autofocus = false;
                    search.cursor = None;
                    continue;
                }
                // Nichts gefunden: Der Host darunter sucht weiter.
                known.insert(search.host, None);
                stack.pop();
                continue;
            };
            search.cursor = Some(node);
            tally.visit()?;
            if self.element(node).is_none()
                || (search.autofocus && !self.has_attribute(node, "autofocus"))
            {
                continue;
            }
            let (focusable, steps) = self.focusable_area_walk(node);
            tally.add(steps.saturating_mul(3))?;
            let found = if focusable {
                Some(node)
            } else if !self.delegates_focus(node) {
                None
            } else if holding.contains(&node) {
                focused
            } else if let Some(&result) = known.get(&node) {
                result
            } else if let Some(nested) = start(node) {
                stack.push(nested);
                continue;
            } else {
                None
            };
            // Gefunden: Das gilt für alle Hosts auf dem Stapel.
            if found.is_some() {
                return Some(found);
            }
        }
        Some(None)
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
        // Die Kopie übernimmt den Zustand samt `indeterminate`.
        document.set_indeterminate(input, true);
        let copy = document.clone_node(input, false).expect("Kopie");
        assert!(!document.checkedness(copy) && document.indeterminate(copy));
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
    fn checked_radios_settle_their_group() {
        let mut document = Document::new();
        let root = document.root();
        let body = element(&mut document, "body", &[]);
        document.append(root, body).expect("einfügen");
        let radio = |document: &mut Document, extra: &[(&str, &str)]| {
            let mut attributes = vec![("type", "radio"), ("name", "x")];
            attributes.extend_from_slice(extra);
            element(document, "input", &attributes)
        };
        let set = |document: &mut Document, node: NodeId, name: &str, value: &str| {
            let attribute = Attribute::new(DomString::from(name), DomString::from(value));
            match document
                .attributes(node)
                .iter()
                .position(|old| old.local_name == *name)
            {
                Some(index) => {
                    document.change_attribute(node, index, DomString::from(value));
                }
                None => document.append_attribute(node, attribute),
            }
        };
        // Ins Dokument eingefügt gewinnt wie beim Parsen das letzte.
        let a = radio(&mut document, &[("checked", "")]);
        let b = radio(&mut document, &[("checked", "")]);
        document.append(body, a).expect("einfügen");
        document.append(body, b).expect("einfügen");
        let checked = |document: &Document, nodes: &[NodeId]| -> Vec<bool> {
            nodes
                .iter()
                .map(|&node| document.checkedness(node))
                .collect()
        };
        assert_eq!(checked(&document, &[a, b]), [false, true]);
        // Das Attribut `checked` wählt ohne *dirty checkedness flag* und
        // gibt die anderen frei; ein anderer Wert ändert nichts.
        set(&mut document, a, "checked", "x");
        assert_eq!(checked(&document, &[a, b]), [false, true]);
        let index = document
            .attributes(a)
            .iter()
            .position(|attribute| attribute.local_name == *"checked")
            .expect("checked");
        document.remove_attribute_at(a, index);
        set(&mut document, a, "checked", "");
        assert_eq!(checked(&document, &[a, b]), [true, false]);
        // Ein neuer Name und ein neuer Typ zählen ebenso.
        let c = element(
            &mut document,
            "input",
            &[("type", "radio"), ("name", "y"), ("checked", "")],
        );
        document.append(body, c).expect("einfügen");
        assert_eq!(checked(&document, &[a, c]), [true, true]);
        set(&mut document, c, "name", "x");
        assert_eq!(checked(&document, &[a, c]), [false, true]);
        let d = element(&mut document, "input", &[("name", "x"), ("checked", "")]);
        document.append(body, d).expect("einfügen");
        assert!(document.checkedness(c));
        set(&mut document, d, "type", "radio");
        assert_eq!(checked(&document, &[c, d]), [false, true]);
        // In einem abgetrennten Baum ohne Formular bleibt alles; in einem
        // abgetrennten Formular wechselt der Besitzer.
        let div = element(&mut document, "div", &[]);
        let e = radio(&mut document, &[("checked", "")]);
        let f = radio(&mut document, &[("checked", "")]);
        document.append(div, e).expect("einfügen");
        document.append(div, f).expect("einfügen");
        assert_eq!(checked(&document, &[e, f]), [true, true]);
        let form = element(&mut document, "form", &[]);
        let g = radio(&mut document, &[("checked", "")]);
        let h = radio(&mut document, &[("checked", "")]);
        document.append(form, g).expect("einfügen");
        document.append(form, h).expect("einfügen");
        assert_eq!(checked(&document, &[g, h]), [false, true]);
        // Zurücksetzen wählt nach dem Attribut und gibt die anderen frei.
        document.append(body, form).expect("einfügen");
        document.set_checkedness(h, false);
        document.set_checkedness(g, true);
        document.reset_control(h);
        assert_eq!(checked(&document, &[g, h]), [false, true]);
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
