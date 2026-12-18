//! *HTML fragment serialization algorithm* (HTML, Abschnitt 13.3) für
//! `innerHTML` und `outerHTML` in HTML-Dokumenten und für `getHTML()`.
//! Shadow Roots kommen nur mit `getHTML()` mit
//! ([`Document::serialize_children_with_shadows`]), als `template` mit
//! `shadowrootmode` vor den Kindern ihres Host; das Attribut
//! `shadowrootcustomelementregistry` fehlt, bis es Registries gibt (22e),
//! ebenso `is`-Werte (22c). Der Durchlauf kommt ohne Rekursion aus und
//! zählt seine Arbeit wie [`Document::measure_tree`].

use std::collections::BTreeSet;

use mb_base::DomString;

use crate::node_api::Tally;
use crate::shadow::{ShadowRootMode, SlotAssignment};
use crate::{Attribute, Document, Namespace, NodeId, Payload};

/// Elemente aus HTML, die *serializes as void* sind: ohne Inhalt und ohne
/// End-Tag.
const VOID: [&str; 18] = [
    "area", "base", "basefont", "bgsound", "br", "col", "embed", "frame", "hr", "img", "input",
    "keygen", "link", "meta", "param", "source", "track", "wbr",
];

/// Elemente aus HTML, deren Text unverändert herauskommt.
const RAW_TEXT: [&str; 7] = [
    "style",
    "script",
    "xmp",
    "iframe",
    "noembed",
    "noframes",
    "plaintext",
];

/// So viele Codeeinheiten der Ausgabe kosten wie ein Knoten.
const UNITS_PER_STEP: usize = 16;

/// Ein Schritt des Durchlaufs.
enum Step {
    /// Einen Knoten ausgeben, bei einem Element sein Start-Tag.
    Node(NodeId),
    /// Einen Shadow Root als `template` mit `shadowrootmode` ausgeben.
    Shadow(NodeId),
    /// Das End-Tag eines Elements.
    End(DomString),
}

/// Welche Shadow Roots herauskommen: mit `serializable` die, die
/// *serializable* sind, dazu die in `roots` (`getHTML()` mit
/// `serializableShadowRoots` und `shadowRoots`).
struct Shadows<'r> {
    serializable: bool,
    roots: &'r BTreeSet<NodeId>,
}

/// Die Ausgabe mit ihrer Zählung.
struct Output<'t, 'w> {
    text: DomString,
    tally: &'t mut Tally<'w>,
}

impl Output<'_, '_> {
    fn push_str(&mut self, text: &str) -> Option<()> {
        self.tally.add(text.len().div_ceil(UNITS_PER_STEP))?;
        self.text.push_str(text);
        Some(())
    }

    fn push_dom_string(&mut self, text: &DomString) -> Option<()> {
        self.tally.add(text.len().div_ceil(UNITS_PER_STEP))?;
        self.text.push_dom_string(text);
        Some(())
    }

    /// *escaping a string*: `&`, das geschützte Leerzeichen, `<` und `>`,
    /// im Attributmodus dazu `"`.
    fn push_escaped(&mut self, text: &DomString, attribute: bool) -> Option<()> {
        self.tally.add(text.len().div_ceil(UNITS_PER_STEP))?;
        let mut grown = 0usize;
        for unit in text.code_units() {
            let replacement = match unit {
                0x26 => Some("&amp;"),
                0xA0 => Some("&nbsp;"),
                0x3C => Some("&lt;"),
                0x3E => Some("&gt;"),
                0x22 if attribute => Some("&quot;"),
                _ => None,
            };
            match replacement {
                Some(replacement) => {
                    grown = grown.saturating_add(replacement.len());
                    self.text.push_str(replacement);
                }
                None => self.text.push_code_unit(unit),
            }
        }
        // Was das Ersetzen länger macht, kostet dazu.
        self.tally.add(grown.div_ceil(UNITS_PER_STEP))
    }
}

impl Document {
    /// *serializes as void*: ein Element aus HTML ohne Inhalt.
    fn serializes_as_void(&self, node: NodeId) -> bool {
        self.element(node)
            .is_some_and(|element| VOID.iter().any(|name| element.is_html(name)))
    }

    /// Die Kinder von `node` als HTML (*HTML fragment serialization
    /// algorithm*), für `innerHTML`; bei einem `template` die seines
    /// Inhalts. `scripting` sagt, ob Skripte laufen; dann ist der Text in
    /// `noscript` roh. Shadow Roots kommen nicht mit. `None`, wenn `work`
    /// absagt.
    pub fn serialize_children(
        &self,
        node: NodeId,
        scripting: bool,
        work: &mut dyn FnMut(usize) -> bool,
    ) -> Option<DomString> {
        self.serialize_children_with_shadows(node, scripting, false, &BTreeSet::new(), work)
    }

    /// Wie [`Document::serialize_children`], für `getHTML()`: Ein Shadow
    /// Root von `node` oder eines Elements darunter kommt als `template`
    /// mit `shadowrootmode` vor die Kinder seines Host, wenn `serializable`
    /// gilt und er *serializable* ist oder wenn er in `shadow_roots` steht
    /// (*serializableShadowRoots* und *shadowRoots*).
    pub fn serialize_children_with_shadows(
        &self,
        node: NodeId,
        scripting: bool,
        serializable: bool,
        shadow_roots: &BTreeSet<NodeId>,
        work: &mut dyn FnMut(usize) -> bool,
    ) -> Option<DomString> {
        let mut tally = Tally::new(work);
        if self.serializes_as_void(node) {
            return Some(DomString::new());
        }
        let shadows = Shadows {
            serializable,
            roots: shadow_roots,
        };
        let parent = self.template_contents(node).unwrap_or(node);
        let mut steps: Vec<Step> = Vec::new();
        self.push_children(parent, &mut steps, &mut tally)?;
        if let Some(shadow) = self.shadow_to_serialize(parent, &shadows) {
            steps.push(Step::Shadow(shadow));
        }
        self.serialize_steps(steps, scripting, &shadows, &mut tally)
    }

    /// `node` selbst samt Inhalt als HTML, für `outerHTML`: wie
    /// [`Document::serialize_children`] mit einem gedachten Elternknoten,
    /// dessen einziges Kind `node` ist.
    pub fn serialize_outer(
        &self,
        node: NodeId,
        scripting: bool,
        work: &mut dyn FnMut(usize) -> bool,
    ) -> Option<DomString> {
        let mut tally = Tally::new(work);
        let shadows = Shadows {
            serializable: false,
            roots: &BTreeSet::new(),
        };
        self.serialize_steps(vec![Step::Node(node)], scripting, &shadows, &mut tally)
    }

    /// Der Shadow Root von `host`, wenn er nach `shadows` herauskommt.
    fn shadow_to_serialize(&self, host: NodeId, shadows: &Shadows<'_>) -> Option<NodeId> {
        let shadow = self.shadow_root(host)?;
        let serializable = self
            .shadow_root_data(shadow)
            .is_some_and(|data| data.serializable);
        ((shadows.serializable && serializable) || shadows.roots.contains(&shadow))
            .then_some(shadow)
    }

    /// Legt die Kinder von `parent` umgekehrt auf den Stapel, damit das
    /// erste zuerst herauskommt.
    fn push_children(
        &self,
        parent: NodeId,
        steps: &mut Vec<Step>,
        tally: &mut Tally<'_>,
    ) -> Option<()> {
        let start = steps.len();
        let mut child = self.first_child(parent);
        while let Some(current) = child {
            tally.visit()?;
            steps.push(Step::Node(current));
            child = self.next_sibling(current);
        }
        steps[start..].reverse();
        Some(())
    }

    fn serialize_steps(
        &self,
        mut steps: Vec<Step>,
        scripting: bool,
        shadows: &Shadows<'_>,
        tally: &mut Tally<'_>,
    ) -> Option<DomString> {
        let mut output = Output {
            text: DomString::new(),
            tally,
        };
        while let Some(step) = steps.pop() {
            let node = match step {
                Step::End(tag_name) => {
                    output.push_str("</")?;
                    output.push_dom_string(&tag_name)?;
                    output.push_str(">")?;
                    continue;
                }
                Step::Shadow(shadow) => {
                    output.tally.visit()?;
                    self.push_shadow_start(&mut output, shadow)?;
                    steps.push(Step::End(DomString::from("template")));
                    self.push_children(shadow, &mut steps, output.tally)?;
                    continue;
                }
                Step::Node(node) => node,
            };
            output.tally.visit()?;
            match self.payload(node) {
                Some(Payload::Element(element)) => {
                    // Aus HTML, SVG und MathML nur der lokale Name, sonst
                    // der qualifizierte.
                    let tag_name = match (&element.namespace, &element.prefix) {
                        (Some(Namespace::Html | Namespace::Svg | Namespace::MathMl), _)
                        | (_, None) => element.local_name.clone(),
                        (_, Some(prefix)) => {
                            let mut name = prefix.clone();
                            name.push(':');
                            name.push_dom_string(&element.local_name);
                            name
                        }
                    };
                    output.push_str("<")?;
                    output.push_dom_string(&tag_name)?;
                    // Ein *is value* ohne Attribut `is` kommt als Attribut
                    // vor den anderen heraus.
                    if let Some(is) = self.is_value(node)
                        && !element.attributes.iter().any(|attribute| {
                            attribute.namespace.is_none() && attribute.local_name == "is"
                        })
                    {
                        output.push_str(" is=\"")?;
                        output.push_escaped(is, true)?;
                        output.push_str("\"")?;
                    }
                    for attribute in &element.attributes {
                        output.push_str(" ")?;
                        self.push_attribute_name(&mut output, attribute)?;
                        output.push_str("=\"")?;
                        output.push_escaped(&attribute.value, true)?;
                        output.push_str("\"")?;
                    }
                    output.push_str(">")?;
                    if self.serializes_as_void(node) {
                        continue;
                    }
                    steps.push(Step::End(tag_name));
                    let parent = self.template_contents(node).unwrap_or(node);
                    self.push_children(parent, &mut steps, output.tally)?;
                    // Der Shadow Root kommt vor den Kindern heraus.
                    if let Some(shadow) = self.shadow_to_serialize(node, shadows) {
                        steps.push(Step::Shadow(shadow));
                    }
                }
                Some(Payload::Text(data) | Payload::CdataSection(data)) => {
                    let raw = self
                        .parent(node)
                        .and_then(|parent| self.element(parent))
                        .is_some_and(|parent| {
                            RAW_TEXT.iter().any(|name| parent.is_html(name))
                                || (scripting && parent.is_html("noscript"))
                        });
                    if raw {
                        output.push_dom_string(data)?;
                    } else {
                        output.push_escaped(data, false)?;
                    }
                }
                Some(Payload::Comment(data)) => {
                    output.push_str("<!--")?;
                    output.push_dom_string(data)?;
                    output.push_str("-->")?;
                }
                Some(Payload::ProcessingInstruction { target, data }) => {
                    output.push_str("<?")?;
                    output.push_dom_string(target)?;
                    output.push_str(" ")?;
                    output.push_dom_string(data)?;
                    output.push_str(">")?;
                }
                Some(Payload::Doctype(doctype)) => {
                    output.push_str("<!DOCTYPE ")?;
                    output.push_dom_string(&doctype.name)?;
                    output.push_str(">")?;
                }
                Some(Payload::Document(_) | Payload::Fragment { .. }) => {
                    self.push_children(node, &mut steps, output.tally)?;
                }
                Some(Payload::Attr(_)) | None => {}
            }
        }
        output.tally.flush()?;
        Some(output.text)
    }

    /// Das Start-Tag des `template` für den Shadow Root `shadow`, mit den
    /// Attributen in der Reihenfolge des Standards.
    fn push_shadow_start(&self, output: &mut Output<'_, '_>, shadow: NodeId) -> Option<()> {
        let data = self.shadow_root_data(shadow)?;
        output.push_str("<template shadowrootmode=\"")?;
        output.push_str(match data.mode {
            ShadowRootMode::Open => "open",
            ShadowRootMode::Closed => "closed",
        })?;
        output.push_str("\"")?;
        if data.delegates_focus {
            output.push_str(" shadowrootdelegatesfocus=\"\"")?;
        }
        if data.serializable {
            output.push_str(" shadowrootserializable=\"\"")?;
        }
        if data.slot_assignment == SlotAssignment::Manual {
            output.push_str(" shadowrootslotassignment=\"manual\"")?;
        }
        if data.clonable {
            output.push_str(" shadowrootclonable=\"\"")?;
        }
        output.push_str(">")
    }

    /// *serialized name* eines Attributs: ohne Namensraum der lokale Name,
    /// in XML, XMLNS und XLink mit festem Präfix, sonst der qualifizierte
    /// Name.
    fn push_attribute_name(
        &self,
        output: &mut Output<'_, '_>,
        attribute: &Attribute,
    ) -> Option<()> {
        let prefix = match attribute.namespace {
            None => None,
            Some(Namespace::Xml) => Some("xml"),
            Some(Namespace::Xmlns) if attribute.local_name == "xmlns" => None,
            Some(Namespace::Xmlns) => Some("xmlns"),
            Some(Namespace::XLink) => Some("xlink"),
            Some(_) => {
                if let Some(prefix) = &attribute.prefix {
                    output.push_dom_string(prefix)?;
                    output.push_str(":")?;
                }
                None
            }
        };
        if let Some(prefix) = prefix {
            output.push_str(prefix)?;
            output.push_str(":")?;
        }
        output.push_dom_string(&attribute.local_name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn free(_: usize) -> bool {
        true
    }

    fn string(text: &str) -> DomString {
        DomString::from(text)
    }

    #[test]
    fn html_fragments_serialize_with_escaping() {
        let mut document = Document::new();
        document.set_html_document(document.root(), true);
        let div = document.create_element(Some(Namespace::Html), string("div"), Vec::new());
        let p = document.create_element(
            Some(Namespace::Html),
            string("p"),
            vec![Attribute::new(string("title"), string("a\"b<c>&\u{a0}"))],
        );
        let text = document.create_text(string("x<y>&z\u{a0}\""));
        let br = document.create_element(Some(Namespace::Html), string("br"), Vec::new());
        let script = document.create_element(Some(Namespace::Html), string("script"), Vec::new());
        let code = document.create_text(string("a<b && c"));
        let comment = document.create_comment(string(" c "));
        document.append(p, text).expect("einfügen");
        document.append(div, p).expect("einfügen");
        document.append(div, br).expect("einfügen");
        document.append(script, code).expect("einfügen");
        document.append(div, script).expect("einfügen");
        document.append(div, comment).expect("einfügen");
        assert_eq!(
            document.serialize_children(div, true, &mut free),
            Some(string(
                "<p title=\"a&quot;b&lt;c&gt;&amp;&nbsp;\">x&lt;y&gt;&amp;z&nbsp;\"</p><br>\
                 <script>a<b && c</script><!-- c -->"
            ))
        );
        assert_eq!(
            document.serialize_outer(br, true, &mut free),
            Some(string("<br>"))
        );
        assert_eq!(
            document.serialize_children(br, true, &mut free),
            Some(DomString::new())
        );
        // Ohne Erlaubnis zur Arbeit gibt es kein Ergebnis.
        assert_eq!(document.serialize_children(div, true, &mut |_| false), None);
    }

    #[test]
    fn names_follow_namespaces() {
        let mut document = Document::new();
        document.set_html_document(document.root(), true);
        let other = document.intern_namespace("urn:x");
        let svg = document.create_element(
            Some(Namespace::Svg),
            string("svg"),
            vec![
                Attribute {
                    namespace: Some(Namespace::XLink),
                    prefix: Some(string("xl")),
                    local_name: string("href"),
                    value: string("#a"),
                },
                Attribute {
                    namespace: Some(Namespace::Xmlns),
                    prefix: None,
                    local_name: string("xmlns"),
                    value: string("urn:y"),
                },
                Attribute {
                    namespace: Some(Namespace::Xml),
                    prefix: Some(string("foo")),
                    local_name: string("lang"),
                    value: string("de"),
                },
                Attribute {
                    namespace: Some(other),
                    prefix: Some(string("p")),
                    local_name: string("q"),
                    value: string("1"),
                },
            ],
        );
        let foreign =
            document.create_element_ns(Some(other), Some(string("x")), string("y"), Vec::new());
        document.append(svg, foreign).expect("einfügen");
        assert_eq!(
            document.serialize_outer(svg, true, &mut free),
            Some(string(
                "<svg xlink:href=\"#a\" xmlns=\"urn:y\" xml:lang=\"de\" p:q=\"1\"><x:y></x:y></svg>"
            ))
        );
    }

    #[test]
    fn shadow_roots_serialize_as_templates_before_the_children() {
        use crate::{ShadowRoot, ShadowRootMode, SlotAssignment};

        let mut document = Document::new();
        let element = |document: &mut Document, name: &str| {
            document.create_element(Some(Namespace::Html), string(name), Vec::new())
        };
        let wrapper = element(&mut document, "div");
        let host = element(&mut document, "div");
        let light = element(&mut document, "span");
        document.append(wrapper, host).expect("einfügen");
        document.append(host, light).expect("einfügen");
        let shadow = document
            .attach_shadow(
                host,
                ShadowRoot {
                    delegates_focus: true,
                    serializable: true,
                    slot_assignment: SlotAssignment::Manual,
                    clonable: true,
                    ..ShadowRoot::new(ShadowRootMode::Open)
                },
            )
            .expect("Shadow Root");
        let inner = element(&mut document, "p");
        document.append(shadow, inner).expect("einfügen");
        let text = document.create_text(string("<"));
        document.append(shadow, text).expect("einfügen");
        let closed = document
            .attach_shadow(inner, ShadowRoot::new(ShadowRootMode::Closed))
            .expect("Shadow Root");
        let slot = element(&mut document, "slot");
        document.append(closed, slot).expect("einfügen");

        let none = BTreeSet::new();
        let with = |document: &Document, node, serializable, roots: &BTreeSet<NodeId>| {
            document.serialize_children_with_shadows(node, true, serializable, roots, &mut free)
        };
        // Ohne Wunsch wie `innerHTML`.
        assert_eq!(
            with(&document, wrapper, false, &none),
            document.serialize_children(wrapper, true, &mut free)
        );
        assert_eq!(
            with(&document, wrapper, false, &none),
            Some(string("<div><span></span></div>"))
        );
        // Der Shadow Root des Host selbst und die darunter, die
        // *serializable* sind; der geschlossene nur, wenn er genannt ist.
        let open = "<template shadowrootmode=\"open\" shadowrootdelegatesfocus=\"\" \
                    shadowrootserializable=\"\" shadowrootslotassignment=\"manual\" \
                    shadowrootclonable=\"\">";
        assert_eq!(
            with(&document, wrapper, true, &none),
            Some(string(&format!(
                "<div>{open}<p></p>&lt;</template><span></span></div>"
            )))
        );
        assert_eq!(
            with(&document, host, true, &none),
            Some(string(&format!(
                "{open}<p></p>&lt;</template><span></span>"
            )))
        );
        let roots = BTreeSet::from([shadow, closed]);
        assert_eq!(
            with(&document, wrapper, false, &roots),
            Some(string(&format!(
                "<div>{open}<p><template shadowrootmode=\"closed\"><slot></slot></template>\
                 </p>&lt;</template><span></span></div>"
            )))
        );
        // Am Shadow Root selbst nur seine Kinder.
        assert_eq!(
            with(&document, shadow, true, &none),
            Some(string("<p></p>&lt;"))
        );
        // `outerHTML` lässt Shadow Roots weg.
        assert_eq!(
            document.serialize_outer(host, true, &mut free),
            Some(string("<div><span></span></div>"))
        );
    }

    #[test]
    fn deep_trees_and_templates_serialize_without_recursion() {
        let mut document = Document::new();
        document.set_html_document(document.root(), true);
        let root = document.create_element(Some(Namespace::Html), string("div"), Vec::new());
        let mut parent = root;
        for _ in 0..10_000 {
            let child = document.create_element(Some(Namespace::Html), string("b"), Vec::new());
            document.append(parent, child).expect("einfügen");
            parent = child;
        }
        let html = document
            .serialize_children(root, true, &mut free)
            .expect("Ergebnis");
        assert_eq!(html.len(), 10_000 * 7);
        let template =
            document.create_element(Some(Namespace::Html), string("template"), Vec::new());
        let contents = document.template_contents(template).expect("Inhalt");
        let i = document.create_element(Some(Namespace::Html), string("i"), Vec::new());
        document.append(contents, i).expect("einfügen");
        assert_eq!(
            document.serialize_outer(template, true, &mut free),
            Some(string("<template><i></i></template>"))
        );
        // Text in `noscript` ist nur mit Skripten roh.
        let noscript =
            document.create_element(Some(Namespace::Html), string("noscript"), Vec::new());
        let text = document.create_text(string("<&>"));
        document.append(noscript, text).expect("einfügen");
        assert_eq!(
            document.serialize_children(noscript, true, &mut free),
            Some(string("<&>"))
        );
        assert_eq!(
            document.serialize_children(noscript, false, &mut free),
            Some(string("&lt;&amp;&gt;"))
        );
    }
}
