//! Shadow Trees (DOM Standard, Abschnitte 4.2.2 und 4.8): Shadow Roots,
//! *attach a shadow root*, die Wege durch Shadow Trees (*shadow-including*)
//! und *retarget*.
//!
//! Ein Shadow Root ist ein `DocumentFragment` mit Host und den Daten aus
//! [`ShadowRoot`]; das Element verweist auf ihn wie ein `template` auf
//! seinen Inhalt. Er hat keinen Elternknoten, ist also die Wurzel seines
//! Baums. Sein Dokument ist das des Hosts.
//!
//! Slots stehen in `slots.rs`. Deklarative Shadow Roots legt der
//! HTML-Parser mit [`Document::attach_shadow`] an und macht sie zum Inhalt
//! ihres `template` ([`Document::set_template_contents`]); ob er das darf,
//! sagt das Dokument ([`Document::allows_declarative_shadow_roots`]). Den
//! Schritt von *attach a shadow root*, der nach einer Definition fragt
//! (*disable shadow*), prüfen mb-web vor `attachShadow()` und der Parser
//! mit dem Spiegel der Definitionen
//! ([`Document::custom_element_shadow_disabled`]); eigene Registries kommen
//! mit 22e.

use std::collections::BTreeSet;

use mb_base::DomString;

use crate::node_api::is_valid_element_local_name;
use crate::{CustomElementState, Document, DomError, Namespace, NodeId, Payload};

/// Der Modus eines Shadow Root (DOM: *mode*).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShadowRootMode {
    Open,
    Closed,
}

/// Wie Slots ihre Knoten bekommen (DOM: *slot assignment*).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotAssignment {
    Named,
    Manual,
}

/// Die Daten eines Shadow Root (DOM §4.8) außer dem Host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShadowRoot {
    pub mode: ShadowRootMode,
    pub delegates_focus: bool,
    pub slot_assignment: SlotAssignment,
    pub clonable: bool,
    pub serializable: bool,
    /// Ob ihn der Parser aus `<template shadowrootmode>` anlegte
    /// (*declarative*).
    pub declarative: bool,
    /// *available to element internals*
    pub available_to_element_internals: bool,
}

impl ShadowRoot {
    /// Ein Shadow Root mit dem Modus `mode` und sonst den Vorgaben von
    /// `ShadowRootInit`.
    pub fn new(mode: ShadowRootMode) -> ShadowRoot {
        ShadowRoot {
            mode,
            delegates_focus: false,
            slot_assignment: SlotAssignment::Named,
            clonable: false,
            serializable: false,
            declarative: false,
            available_to_element_internals: false,
        }
    }
}

/// Die Namen, die ein Custom Element nicht haben darf (HTML §4.13.2).
const RESERVED_NAMES: [&str; 8] = [
    "annotation-xml",
    "color-profile",
    "font-face",
    "font-face-src",
    "font-face-uri",
    "font-face-format",
    "font-face-name",
    "missing-glyph",
];

/// Die HTML-Elemente außer Custom Elements, die einen Shadow Root haben
/// dürfen (*valid shadow host name*).
const SHADOW_HOST_NAMES: [&str; 18] = [
    "article",
    "aside",
    "blockquote",
    "body",
    "div",
    "footer",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "main",
    "nav",
    "p",
    "section",
    "span",
];

/// *valid custom element name* (HTML §4.13.2): ein gültiger lokaler Name
/// für ein Element, der mit einem ASCII-Kleinbuchstaben beginnt, keinen
/// ASCII-Großbuchstaben enthält, einen Bindestrich hat und keiner der
/// reservierten Namen ist.
pub fn is_valid_custom_element_name(name: &[u16]) -> bool {
    if !name
        .first()
        .is_some_and(|&first| (0x61..=0x7A).contains(&first))
        || name.iter().any(|&unit| (0x41..=0x5A).contains(&unit))
        || !name.contains(&0x2D)
        || !is_valid_element_local_name(name)
    {
        return false;
    }
    !RESERVED_NAMES
        .iter()
        .any(|reserved| reserved.encode_utf16().eq(name.iter().copied()))
}

/// *valid shadow host name*: ein gültiger Name für ein Custom Element oder
/// einer aus [`SHADOW_HOST_NAMES`].
pub fn is_valid_shadow_host_name(name: &DomString) -> bool {
    SHADOW_HOST_NAMES.iter().any(|&known| *name == *known)
        || is_valid_custom_element_name(&name.code_units().collect::<Vec<u16>>())
}

impl Document {
    /// Der Shadow Root eines Elements (*shadow root*), auch ein
    /// geschlossener.
    pub fn shadow_root(&self, element: NodeId) -> Option<NodeId> {
        self.element(element)?.shadow_root
    }

    /// Die Daten eines Shadow Root, `None` für alle anderen Knoten.
    pub fn shadow_root_data(&self, node: NodeId) -> Option<&ShadowRoot> {
        match self.payload(node)? {
            Payload::Fragment { shadow, .. } => shadow.as_deref(),
            _ => None,
        }
    }

    /// Ob der Knoten ein Shadow Root ist.
    pub fn is_shadow_root(&self, node: NodeId) -> bool {
        self.shadow_root_data(node).is_some()
    }

    /// Der Host eines Shadow Root; anders als [`Document::host`] nicht das
    /// `template` eines Template-Inhalts.
    pub fn shadow_host(&self, node: NodeId) -> Option<NodeId> {
        self.is_shadow_root(node).then(|| self.host(node)).flatten()
    }

    /// Ob das Element einen Shadow Root hat (*shadow host*).
    pub fn is_shadow_host(&self, element: NodeId) -> bool {
        self.shadow_root(element).is_some()
    }

    /// Ändert die Daten eines Shadow Root.
    pub fn update_shadow_root(&mut self, node: NodeId, update: impl FnOnce(&mut ShadowRoot)) {
        if let Some(slot) = self.slot(node)
            && let Some(Payload::Fragment {
                shadow: Some(shadow),
                ..
            }) = self.payload.get_mut(slot)
        {
            update(shadow);
        }
    }

    /// *attach a shadow root* (DOM §4.9) an `element` mit den Daten aus
    /// `init`, ohne den Schritt, der nach der Definition fragt (*disable
    /// shadow*, siehe oben). Hat das Element schon einen deklarativen Shadow
    /// Root mit demselben Modus, verliert der seine Kinder und gilt nicht
    /// mehr als deklarativ; den gibt es dann zurück. Sonst
    /// `NotSupportedError`, auch für Elemente, die keinen haben dürfen. Ein
    /// neuer Shadow Root ist *available to element internals*, wenn das
    /// Element *precustomized* oder *custom* ist; sonst nicht, was immer
    /// `init` sagt.
    pub fn attach_shadow(&mut self, element: NodeId, init: ShadowRoot) -> Result<NodeId, DomError> {
        let data = self.element(element).ok_or(DomError::NotSupported)?;
        if data.namespace != Some(Namespace::Html) || !is_valid_shadow_host_name(&data.local_name) {
            return Err(DomError::NotSupported);
        }
        if let Some(current) = data.shadow_root {
            let declarative = self
                .shadow_root_data(current)
                .is_some_and(|shadow| shadow.declarative && shadow.mode == init.mode);
            if !declarative {
                return Err(DomError::NotSupported);
            }
            self.replace_all_unchecked(None, current);
            self.update_shadow_root(current, |shadow| shadow.declarative = false);
            return Ok(current);
        }
        let available = matches!(
            self.custom_element_state(element),
            Some(CustomElementState::Precustomized | CustomElementState::Custom)
        );
        let init = ShadowRoot {
            available_to_element_internals: available,
            ..init
        };
        let owner = self.document_of(element);
        let shadow = self.push_owned(
            Payload::Fragment {
                host: Some(element),
                shadow: Some(Box::new(init)),
            },
            owner.index,
        );
        if let Some(Payload::Element(data)) = self
            .slot(element)
            .and_then(|slot| self.payload.get_mut(slot))
        {
            data.shadow_root = Some(shadow);
        }
        // Ein neuer Shadow Root ändert, was Selektoren und Sammlungen über
        // den Host sehen.
        self.tree_version = self.tree_version.wrapping_add(1);
        Ok(shadow)
    }

    /// Die Wurzel von `node`, von Shadow Roots weiter zu ihrem Host
    /// (*shadow-including root*).
    pub fn shadow_including_root(&self, node: NodeId) -> NodeId {
        let mut current = node;
        loop {
            let root = self.root_of(current);
            match self.shadow_host(root) {
                Some(host) => current = host,
                None => return root,
            }
        }
    }

    /// `getRootNode()`: mit `composed` die Wurzel über Shadow Roots hinweg,
    /// sonst die Wurzel des eigenen Baums.
    pub fn get_root_node(&self, node: NodeId, composed: bool) -> NodeId {
        if composed {
            self.shadow_including_root(node)
        } else {
            self.root_of(node)
        }
    }

    /// Ob `ancestor` ein *shadow-including inclusive ancestor* von `node`
    /// ist: ein Vorfahr, auch über Shadow Roots zu ihrem Host hinweg.
    pub fn is_shadow_including_inclusive_ancestor(&self, ancestor: NodeId, node: NodeId) -> bool {
        let mut current = Some(node);
        while let Some(node) = current {
            self.visit(1);
            if node == ancestor {
                return true;
            }
            current = self.parent(node).or_else(|| self.shadow_host(node));
        }
        false
    }

    /// Ob `node` ein *descendant* eines der *shadow-including ancestors*
    /// von `element` ist (HTML, Element-Referenzen spiegeln, etwa
    /// `ariaLabelledByElements`). Das gilt genau dann, wenn `node` nicht
    /// selbst die Wurzel seines Baums ist und diese Wurzel ein echter
    /// *shadow-including ancestor* von `element`: Jeder Vorfahr von `node`
    /// liegt in dessen Baum, und dessen Wurzel ist Vorfahr aller übrigen
    /// Knoten darin.
    pub fn is_descendant_of_shadow_including_ancestor(
        &self,
        node: NodeId,
        element: NodeId,
    ) -> bool {
        let root = self.root_of(node);
        root != node
            && root != element
            && self.is_shadow_including_inclusive_ancestor(root, element)
    }

    /// *retarget* `a` gegen `b` (DOM §4.8.1): Solange `a` in einem Shadow
    /// Tree liegt, dessen Wurzel kein *shadow-including inclusive ancestor*
    /// von `b` ist, geht es zum Host dieser Wurzel. Ist `b` kein Knoten
    /// (`None`, etwa ein Fenster), geht es aus allen Shadow Trees hinaus.
    ///
    /// Ein Shadow Root ist genau dann ein solcher Vorfahr von `b`, wenn er
    /// die Wurzel eines der Bäume auf dem Weg von `b` nach oben ist. Diese
    /// Wurzeln sammelt es einmal; der Weg kostet also die Tiefe von `a`
    /// und `b` über alle Shadow Trees, nicht ihr Produkt.
    pub fn retarget(&self, a: NodeId, b: Option<NodeId>) -> NodeId {
        let mut roots = BTreeSet::new();
        let mut current = b;
        while let Some(node) = current {
            let root = self.root_of(node);
            roots.insert(root);
            current = self.shadow_host(root);
        }
        let mut current = a;
        loop {
            let root = self.root_of(current);
            match self.shadow_host(root) {
                Some(host) if !roots.contains(&root) => current = host,
                _ => return current,
            }
        }
    }

    /// Der nächste Knoten nach `node` in *shadow-including tree order*, der
    /// noch zu `root` gehört (ohne Template-Inhalte): Nach einem Host kommt
    /// sein Shadow Root mit dessen Baum, danach erst die Kinder des Hosts.
    pub fn following_shadow_including(&self, node: NodeId, root: NodeId) -> Option<NodeId> {
        if let Some(shadow) = self.shadow_root(node) {
            return Some(shadow);
        }
        if let Some(child) = self.first_child(node) {
            return Some(child);
        }
        let mut current = node;
        loop {
            if current == root {
                return None;
            }
            if let Some(next) = self.next_sibling(current) {
                return Some(next);
            }
            match self.parent(current) {
                Some(parent) => current = parent,
                // Am Ende eines Shadow Tree geht es mit den Kindern des
                // Hosts weiter.
                None => {
                    let host = self.shadow_host(current)?;
                    if let Some(child) = self.first_child(host) {
                        return Some(child);
                    }
                    current = host;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Attribute, NodeKind};

    fn element(document: &mut Document, name: &str) -> NodeId {
        document.create_element(Some(Namespace::Html), DomString::from(name), Vec::new())
    }

    fn element_with(document: &mut Document, name: &str, attribute: &str) -> NodeId {
        document.create_element(
            Some(Namespace::Html),
            DomString::from(name),
            vec![Attribute::new(DomString::from(attribute), DomString::new())],
        )
    }

    fn units(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    /// Ein Dokument mit `html` und `body`; gibt das `body` zurück.
    fn page(document: &mut Document) -> NodeId {
        let html = element(document, "html");
        let body = element(document, "body");
        document.append(document.root(), html).unwrap();
        document.append(html, body).unwrap();
        body
    }

    fn open() -> ShadowRoot {
        ShadowRoot::new(ShadowRootMode::Open)
    }

    #[test]
    fn valid_custom_element_names() {
        for name in ["a-b", "my-element", "x-\u{e9}", "a-", "a.b-c_d", "math-α"] {
            assert!(is_valid_custom_element_name(&units(name)), "{name}");
        }
        for name in [
            "ab",
            "-ab",
            "A-b",
            "a-B",
            "1-a",
            "font-face",
            "annotation-xml",
            "missing-glyph",
            "",
        ] {
            assert!(!is_valid_custom_element_name(&units(name)), "{name}");
        }
    }

    #[test]
    fn only_some_elements_take_a_shadow_root_and_only_once() {
        let mut document = Document::new();
        for name in ["div", "span", "body", "h1", "p", "my-el"] {
            let host = element(&mut document, name);
            let shadow = document.attach_shadow(host, open()).unwrap();
            assert_eq!(document.shadow_root(host), Some(shadow));
            assert_eq!(document.shadow_host(shadow), Some(host));
            assert_eq!(document.kind(shadow), Some(NodeKind::DocumentFragment));
            assert_eq!(document.parent(shadow), None);
            assert_eq!(document.node_document(shadow), document.node_document(host));
            assert_eq!(
                document.attach_shadow(host, open()),
                Err(DomError::NotSupported)
            );
        }
        for name in ["input", "img", "template", "font-face", "My-el"] {
            let host = element(&mut document, name);
            assert_eq!(
                document.attach_shadow(host, open()),
                Err(DomError::NotSupported),
                "{name}"
            );
        }
        let svg = document.create_element(Some(Namespace::Svg), DomString::from("div"), Vec::new());
        assert_eq!(
            document.attach_shadow(svg, open()),
            Err(DomError::NotSupported)
        );
        // Ein Template-Inhalt ist kein Shadow Root.
        let template = element(&mut document, "template");
        let contents = document.template_contents(template).unwrap();
        assert!(!document.is_shadow_root(contents));
        assert_eq!(document.shadow_host(contents), None);
    }

    #[test]
    fn a_declarative_root_is_emptied_and_reused_for_the_same_mode() {
        let mut document = Document::new();
        let host = element(&mut document, "div");
        let shadow = document.attach_shadow(host, open()).unwrap();
        document.update_shadow_root(shadow, |data| data.declarative = true);
        let child = element(&mut document, "p");
        document.append(shadow, child).unwrap();
        assert_eq!(
            document.attach_shadow(host, ShadowRoot::new(ShadowRootMode::Closed)),
            Err(DomError::NotSupported)
        );
        assert_eq!(document.attach_shadow(host, open()), Ok(shadow));
        assert_eq!(document.first_child(shadow), None);
        assert!(!document.shadow_root_data(shadow).unwrap().declarative);
        assert_eq!(
            document.attach_shadow(host, open()),
            Err(DomError::NotSupported)
        );
    }

    #[test]
    fn shadow_trees_are_connected_through_their_host() {
        let mut document = Document::new();
        let body = page(&mut document);
        let host = element(&mut document, "div");
        let shadow = document.attach_shadow(host, open()).unwrap();
        let inner = element(&mut document, "span");
        document.append(shadow, inner).unwrap();
        assert!(!document.is_connected(inner));
        assert_eq!(document.root_of(inner), shadow);
        assert_eq!(document.get_root_node(inner, false), shadow);
        assert_eq!(document.get_root_node(inner, true), host);
        document.append(body, host).unwrap();
        assert!(document.is_connected(inner));
        assert!(document.is_connected(shadow));
        assert_eq!(document.get_root_node(inner, true), document.root());
        assert!(document.is_shadow_including_inclusive_ancestor(body, inner));
        assert!(!document.is_shadow_including_inclusive_ancestor(inner, body));
        // Nach dem Entfernen des Host ist auch sein Shadow Tree draußen.
        document.remove(host);
        assert!(!document.is_connected(inner));
    }

    #[test]
    fn shadow_including_order_puts_the_shadow_tree_before_the_children() {
        let mut document = Document::new();
        let host = element(&mut document, "div");
        let light = element(&mut document, "b");
        document.append(host, light).unwrap();
        let shadow = document.attach_shadow(host, open()).unwrap();
        let first = element(&mut document, "span");
        let nested = element(&mut document, "p");
        document.append(shadow, first).unwrap();
        document.append(first, nested).unwrap();
        let inner = document.attach_shadow(nested, open()).unwrap();
        let deepest = element(&mut document, "i");
        document.append(inner, deepest).unwrap();
        let mut order = vec![host];
        let mut current = host;
        while let Some(next) = document.following_shadow_including(current, host) {
            order.push(next);
            current = next;
        }
        assert_eq!(order, [host, shadow, first, nested, inner, deepest, light]);
        // Von einem Shadow Root aus bleibt der Weg in seinem Baum.
        assert_eq!(
            document.following_shadow_including(first, shadow),
            Some(nested)
        );
        assert_eq!(document.following_shadow_including(deepest, shadow), None);
    }

    #[test]
    fn retarget_climbs_out_of_trees_the_other_node_does_not_see() {
        let mut document = Document::new();
        let body = page(&mut document);
        let outer = element(&mut document, "div");
        document.append(body, outer).unwrap();
        let outer_shadow = document.attach_shadow(outer, open()).unwrap();
        let middle = element(&mut document, "span");
        document.append(outer_shadow, middle).unwrap();
        let middle_shadow = document.attach_shadow(middle, open()).unwrap();
        let inner = element(&mut document, "p");
        document.append(middle_shadow, inner).unwrap();
        let sibling = element(&mut document, "b");
        document.append(outer_shadow, sibling).unwrap();
        assert_eq!(document.retarget(inner, Some(body)), outer);
        assert_eq!(document.retarget(inner, Some(sibling)), middle);
        assert_eq!(document.retarget(inner, Some(middle_shadow)), inner);
        assert_eq!(document.retarget(inner, Some(inner)), inner);
        assert_eq!(document.retarget(inner, None), outer);
        assert_eq!(document.retarget(body, Some(inner)), body);
        // Ein anderer Baum sieht nur den äußersten Host.
        let detached = element(&mut document, "div");
        assert_eq!(document.retarget(inner, Some(detached)), outer);
    }

    #[test]
    fn clones_copy_clonable_shadow_roots_even_without_subtree() {
        let mut document = Document::new();
        let host = element(&mut document, "div");
        let light = element(&mut document, "b");
        document.append(host, light).unwrap();
        let shadow = document
            .attach_shadow(
                host,
                ShadowRoot {
                    clonable: true,
                    delegates_focus: true,
                    ..ShadowRoot::new(ShadowRootMode::Closed)
                },
            )
            .unwrap();
        let inner = element(&mut document, "span");
        document.append(shadow, inner).unwrap();
        let size = document.measure_clone(host, false, &mut |_| true).unwrap();
        assert_eq!(size.nodes, 3);
        let copy = document.clone_node(host, false).unwrap();
        assert_eq!(document.first_child(copy), None);
        let copied = document.shadow_root(copy).unwrap();
        assert_ne!(copied, shadow);
        let data = document.shadow_root_data(copied).unwrap();
        assert_eq!(data.mode, ShadowRootMode::Closed);
        assert!(data.clonable && data.delegates_focus);
        let copied_inner = document.first_child(copied).unwrap();
        assert_ne!(copied_inner, inner);
        assert_eq!(document.html_name(copied_inner), Some("span"));
        // Ein Shadow Root selbst lässt sich nicht kopieren.
        assert_eq!(document.clone_node(shadow, true), None);
        // Ohne `clonable` bleibt die Kopie ohne Shadow Root.
        let plain = element(&mut document, "div");
        document.attach_shadow(plain, open()).unwrap();
        let copy = document.clone_node(plain, true).unwrap();
        assert_eq!(document.shadow_root(copy), None);
    }

    #[test]
    fn adopting_a_host_moves_its_shadow_tree() {
        let mut document = Document::new();
        let root = document.root();
        let other = document.create_html_document(None);
        let host = element(&mut document, "div");
        let shadow = document.attach_shadow(host, open()).unwrap();
        let inner = element(&mut document, "span");
        document.append(shadow, inner).unwrap();
        document.adopt(host, other).unwrap();
        for node in [host, shadow, inner] {
            assert_eq!(document.node_document(node), Some(other));
        }
        document.adopt(host, root).unwrap();
        assert_eq!(document.node_document(inner), Some(root));
    }

    #[test]
    fn delegates_focus_finds_the_first_focusable_element() {
        let mut document = Document::new();
        let body = page(&mut document);
        let host = element(&mut document, "div");
        document.append(body, host).unwrap();
        let shadow = document
            .attach_shadow(
                host,
                ShadowRoot {
                    delegates_focus: true,
                    ..open()
                },
            )
            .unwrap();
        let text = document.create_text(DomString::from("x"));
        let disabled = element_with(&mut document, "button", "disabled");
        let hidden = element_with(&mut document, "div", "hidden");
        let in_hidden = element(&mut document, "input");
        let first = element(&mut document, "input");
        let second = element(&mut document, "textarea");
        for node in [text, disabled, hidden, first, second] {
            document.append(shadow, node).unwrap();
        }
        document.append(hidden, in_hidden).unwrap();
        let mut work = |_| true;
        // Der Host selbst ist keine *focusable area*, auch mit `tabindex`.
        assert!(!document.is_focusable_area(host));
        assert!(document.is_focusable_area(first));
        assert_eq!(
            document.focus_target(host, None, &mut work),
            Some(Some(first))
        );
        // Liegt der Fokus schon im Host, bleibt er.
        assert_eq!(
            document.focus_target(host, Some(second), &mut work),
            Some(Some(second))
        );
        // `autofocus` geht vor.
        let autofocus = element_with(&mut document, "select", "autofocus");
        document.append(shadow, autofocus).unwrap();
        assert_eq!(
            document.focus_target(host, None, &mut work),
            Some(Some(autofocus))
        );
        // Ohne `delegatesFocus` gibt der Host nichts weiter.
        let plain = element(&mut document, "div");
        document.append(body, plain).unwrap();
        let plain_shadow = document.attach_shadow(plain, open()).unwrap();
        let input = element(&mut document, "input");
        document.append(plain_shadow, input).unwrap();
        assert_eq!(document.focus_target(plain, None, &mut work), Some(None));
        // Ohne Arbeit kein Ergebnis.
        assert_eq!(document.focus_target(host, None, &mut |_| false), None);
    }

    #[test]
    fn nested_delegating_hosts_hand_focus_down() {
        let mut document = Document::new();
        let body = page(&mut document);
        let delegating = || ShadowRoot {
            delegates_focus: true,
            ..ShadowRoot::new(ShadowRootMode::Closed)
        };
        let outer = element(&mut document, "div");
        document.append(body, outer).unwrap();
        let outer_shadow = document.attach_shadow(outer, delegating()).unwrap();
        // Ein innerer Host ohne fokussierbares Element: weiter suchen.
        let empty = element(&mut document, "span");
        document.append(outer_shadow, empty).unwrap();
        let empty_shadow = document.attach_shadow(empty, delegating()).unwrap();
        let nothing = element(&mut document, "p");
        document.append(empty_shadow, nothing).unwrap();
        let inner = element_with(&mut document, "span", "autofocus");
        document.append(outer_shadow, inner).unwrap();
        let inner_shadow = document.attach_shadow(inner, delegating()).unwrap();
        let target = element(&mut document, "button");
        document.append(inner_shadow, target).unwrap();
        let mut work = |_| true;
        assert_eq!(
            document.focus_target(outer, None, &mut work),
            Some(Some(target))
        );
        // Ein Host unter `hidden` gibt nichts weiter.
        document.append_attribute(
            outer,
            Attribute::new(DomString::from("hidden"), DomString::new()),
        );
        assert_eq!(document.focus_target(outer, None, &mut work), Some(None));
    }

    #[test]
    fn removing_a_host_clears_the_focus_inside_it() {
        let mut document = Document::new();
        let body = page(&mut document);
        let host = element(&mut document, "div");
        document.append(body, host).unwrap();
        let shadow = document.attach_shadow(host, open()).unwrap();
        let input = element(&mut document, "input");
        document.append(shadow, input).unwrap();
        document.set_focused(Some(input));
        document.remove(host);
        assert_eq!(document.focused(), None);
        assert!(!document.is_focusable_area(input));
    }

    #[test]
    fn only_custom_hosts_make_shadow_roots_available_to_element_internals() {
        let mut document = Document::new();
        let asked = ShadowRoot {
            available_to_element_internals: true,
            ..open()
        };
        for (name, state, available) in [
            ("div", None, false),
            ("my-el", Some(CustomElementState::Undefined), false),
            ("my-el", Some(CustomElementState::Failed), false),
            ("my-el", Some(CustomElementState::Precustomized), true),
            ("my-el", Some(CustomElementState::Custom), true),
            ("div", Some(CustomElementState::Custom), true),
        ] {
            let host = element(&mut document, name);
            if let Some(state) = state {
                document.set_custom_element_state(host, state);
            }
            let shadow = document.attach_shadow(host, asked).unwrap();
            let data = document.shadow_root_data(shadow).expect("Daten");
            assert_eq!(
                data.available_to_element_internals, available,
                "{name} {state:?}"
            );
        }
    }

    #[test]
    fn descendants_of_shadow_including_ancestors() {
        let mut document = Document::new();
        let body = page(&mut document);
        let host = element(&mut document, "div");
        let sibling = element(&mut document, "p");
        let child = element(&mut document, "span");
        document.append(body, host).unwrap();
        document.append(body, sibling).unwrap();
        document.append(host, child).unwrap();
        let shadow = document.attach_shadow(host, open()).unwrap();
        let inner = element(&mut document, "b");
        let deeper = element(&mut document, "i");
        document.append(shadow, inner).unwrap();
        document.append(inner, deeper).unwrap();
        let top = element(&mut document, "div");
        let below = element(&mut document, "em");
        document.append(top, below).unwrap();
        let check =
            |node, element| document.is_descendant_of_shadow_including_ancestor(node, element);
        // Aus dem Shadow Tree reicht der Blick in den Baum des Hosts.
        assert!(check(sibling, inner));
        assert!(check(host, inner));
        assert!(check(body, deeper));
        assert!(check(deeper, inner));
        assert!(check(inner, deeper));
        // Aus dem Dokument aber nicht in den Shadow Tree.
        assert!(!check(inner, sibling));
        assert!(!check(deeper, host));
        // Das Element selbst und seine Kinder liegen unter dem Dokument.
        assert!(check(child, host));
        assert!(check(host, host));
        // Wurzeln sind nie Nachfahren, und ohne gemeinsamen Baum gilt es
        // nicht.
        assert!(!check(document.root(), host));
        assert!(!check(shadow, inner));
        assert!(!check(below, top));
        assert!(!check(top, host));
        assert!(!check(host, below));
    }
}
