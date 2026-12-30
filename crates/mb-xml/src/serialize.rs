//! *XML serialization* (DOM Parsing and Serialization, Abschnitt 5.2.1)
//! für `XMLSerializer` und `innerHTML` und `outerHTML` in XML-Dokumenten.
//!
//! Der Durchlauf kommt ohne Rekursion aus: Ein Stapel hält die Knoten, die
//! noch kommen, jeder mit dem Namensraum und der *namespace prefix map*
//! seines Elternelements, dazu die End-Tags. Eine Tabelle teilen sich
//! Geschwister, bis eins sie ändert; erst dann bekommt es eine Kopie und
//! bezahlt sie. Die Arbeit zählt wie in mb-dom: jeder Knoten, jedes
//! Attribut und je 16 Codeeinheiten der Ausgabe ein Schritt.
//!
//! Abweichungen wie in Browsern (WPT `XMLSerializer-serializeToString.html`):
//! Ein Attribut ohne Namensraum mit dem lokalen Namen `xmlns` gilt wie eine
//! Deklaration des Standardnamensraums („Drop inconsistent xmlns="..." by
//! matching on local name“). Ein Attribut behält sein Präfix nur, wenn es
//! dort noch für keinen Namensraum gilt; sonst bekommt es ein neues
//! („takes into account of the same prefix declared in an ancestor
//! element“), nicht erst, wenn das Element selbst es deklariert.
//!
//! Mit *require well-formed* weicht es außerdem dort ab, wo der Standard
//! kein gültiges oder ein anderes XML ergäbe: Erzeugte Präfixe überspringen
//! gebundene (DOM Parsing Issue 44), ein Präfix verliert beim Binden seine
//! Bindung an andere Namensräume (Issue 45), und `xmlns=""` ist erlaubt.
//! Ohne die Option bleibt es beim Standard, wie die WPT es festhalten.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use mb_base::DomString;
use mb_dom::{Attribute, Document, Element, Namespace, NodeId, NodeKind};

use crate::chars::is_char;

const XML_NAMESPACE: &str = "http://www.w3.org/XML/1998/namespace";
const XMLNS_NAMESPACE: &str = "http://www.w3.org/2000/xmlns/";

/// Elemente aus HTML, die ohne Kinder als ` />` herauskommen.
const VOID: [&str; 19] = [
    "area", "base", "basefont", "bgsound", "br", "col", "embed", "frame", "hr", "img", "input",
    "keygen", "link", "menuitem", "meta", "param", "source", "track", "wbr",
];

/// So viele Codeeinheiten der Ausgabe kosten wie ein Knoten.
const UNITS_PER_STEP: usize = 16;

/// So viel Arbeit sammelt sich, bevor sie bezahlt wird.
const BATCH: usize = 64;

/// Warum die Serialisierung nichts ergibt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SerializeError {
    /// Mit *require well-formed* wäre die Ausgabe kein wohlgeformtes XML;
    /// die Bindings werfen dann *InvalidStateError*.
    NotWellFormed,
    /// Die Arbeit hat abgesagt.
    Exhausted,
}

type Result<T> = std::result::Result<T, SerializeError>;

/// *namespace prefix map*: je Namensraum (*null* ist `None`) die Präfixe in
/// der Reihenfolge, in der sie dazukamen.
type PrefixMap = BTreeMap<Option<DomString>, Vec<DomString>>;

/// Was ein Knoten von seinem Elternelement bekommt: dessen Namensraum für
/// die Kinder (*inherited ns*) und seine Tabelle.
struct Context {
    namespace: Option<DomString>,
    map: Rc<PrefixMap>,
}

enum Step {
    Node(NodeId, Rc<Context>),
    End(DomString),
}

struct Serializer<'d, 'w> {
    document: &'d Document,
    well_formed: bool,
    /// *prefix index* für erzeugte Präfixe `ns1`, `ns2` …
    prefix_index: u64,
    output: DomString,
    work: &'w mut dyn FnMut(usize) -> bool,
    pending: usize,
}

/// *produce an XML serialization* von `node` mit *require well-formed*.
pub fn serialize(
    document: &Document,
    node: NodeId,
    require_well_formed: bool,
    work: &mut dyn FnMut(usize) -> bool,
) -> Result<DomString> {
    let mut serializer = Serializer::new(document, require_well_formed, work);
    serializer.run(node)?;
    serializer.finish()
}

/// Die Kinder von `node` als XML (*fragment serializing algorithm steps*
/// in einem XML-Dokument): bei einem `template` die seines Inhalts, jedes
/// Kind für sich serialisiert.
pub fn serialize_children(
    document: &Document,
    node: NodeId,
    require_well_formed: bool,
    work: &mut dyn FnMut(usize) -> bool,
) -> Result<DomString> {
    let parent = document.template_contents(node).unwrap_or(node);
    let mut serializer = Serializer::new(document, require_well_formed, work);
    let mut child = document.first_child(parent);
    while let Some(current) = child {
        serializer.prefix_index = 1;
        serializer.run(current)?;
        child = document.next_sibling(current);
    }
    serializer.finish()
}

fn namespace_string(document: &Document, namespace: Option<Namespace>) -> Option<DomString> {
    namespace
        .and_then(|namespace| document.namespace_url(namespace))
        .map(DomString::from)
}

/// *retrieve a preferred prefix string*.
fn preferred_prefix(
    map: &PrefixMap,
    preferred: Option<&DomString>,
    namespace: &Option<DomString>,
) -> Option<DomString> {
    let candidates = map.get(namespace)?;
    if let Some(preferred) = preferred
        && candidates.contains(preferred)
    {
        return Some(preferred.clone());
    }
    candidates.last().cloned()
}

/// Ob `prefix` in der Tabelle für `namespace` steht.
fn is_found(map: &PrefixMap, namespace: &Option<DomString>, prefix: &DomString) -> bool {
    map.get(namespace)
        .is_some_and(|candidates| candidates.contains(prefix))
}

fn add_prefix(map: &mut PrefixMap, namespace: Option<DomString>, prefix: DomString) {
    map.entry(namespace).or_default().push(prefix);
}

/// Ob `text` nur aus Zeichen der Produktion `Char` besteht.
fn all_chars(text: &DomString) -> bool {
    char::decode_utf16(text.code_units()).all(|character| character.is_ok_and(is_char))
}

/// Ob `text` nur aus Zeichen der Produktion `PubidChar` besteht.
fn all_pubid_chars(text: &DomString) -> bool {
    text.code_units().all(|unit| {
        u8::try_from(unit).is_ok_and(|byte| {
            byte.is_ascii_alphanumeric()
                || matches!(byte, b' ' | b'\r' | b'\n')
                || b"-'()+,./:=?;!*#@$_%".contains(&byte)
        })
    })
}

fn contains(text: &DomString, needle: &str) -> bool {
    let needle: Vec<u16> = needle.encode_utf16().collect();
    let units: Vec<u16> = text.code_units().collect();
    units.windows(needle.len()).any(|window| window == needle)
}

/// Ein Attribut, das den Standardnamensraum deklariert: `xmlns` im
/// Namensraum XMLNS oder, wie in Browsern, ohne Namensraum.
fn declares_default(attribute: &Attribute) -> bool {
    attribute.local_name == "xmlns"
        && match attribute.namespace {
            Some(Namespace::Xmlns) => attribute.prefix.is_none(),
            None => true,
            Some(_) => false,
        }
}

fn qualified(prefix: &DomString, local_name: &DomString) -> DomString {
    let mut name = prefix.clone();
    name.push(':');
    name.push_dom_string(local_name);
    name
}

impl<'d, 'w> Serializer<'d, 'w> {
    fn new(
        document: &'d Document,
        well_formed: bool,
        work: &'w mut dyn FnMut(usize) -> bool,
    ) -> Serializer<'d, 'w> {
        Serializer {
            document,
            well_formed,
            prefix_index: 1,
            output: DomString::new(),
            work,
            pending: 0,
        }
    }

    fn charge(&mut self, count: usize) -> Result<()> {
        self.pending = self.pending.saturating_add(count);
        if self.pending >= BATCH {
            self.flush()?;
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<()> {
        let pending = std::mem::take(&mut self.pending);
        if pending == 0 || (self.work)(pending) {
            Ok(())
        } else {
            Err(SerializeError::Exhausted)
        }
    }

    fn finish(mut self) -> Result<DomString> {
        self.flush()?;
        Ok(self.output)
    }

    fn check(&self, well_formed: bool) -> Result<()> {
        if self.well_formed && !well_formed {
            Err(SerializeError::NotWellFormed)
        } else {
            Ok(())
        }
    }

    fn push_str(&mut self, text: &str) -> Result<()> {
        self.charge(text.len().div_ceil(UNITS_PER_STEP))?;
        self.output.push_str(text);
        Ok(())
    }

    fn push(&mut self, text: &DomString) -> Result<()> {
        self.charge(text.len().div_ceil(UNITS_PER_STEP))?;
        self.output.push_dom_string(text);
        Ok(())
    }

    /// Text mit `&`, `<` und `>` maskiert, im Attributmodus (*serializing
    /// an attribute value*) dazu `"`, Tabulator und Zeilenenden, aber
    /// nicht `>`.
    fn push_escaped(&mut self, text: &DomString, attribute: bool) -> Result<()> {
        self.charge(text.len().div_ceil(UNITS_PER_STEP))?;
        let mut grown = 0usize;
        for unit in text.code_units() {
            let replacement = match unit {
                0x26 => Some("&amp;"),
                0x3C => Some("&lt;"),
                0x3E => Some("&gt;"),
                0x22 if attribute => Some("&quot;"),
                0x09 if attribute => Some("&#9;"),
                0x0A if attribute => Some("&#xA;"),
                0x0D if attribute => Some("&#xD;"),
                _ => None,
            };
            match replacement {
                Some(replacement) => {
                    grown = grown.saturating_add(replacement.len());
                    self.output.push_str(replacement);
                }
                None => self.output.push_code_unit(unit),
            }
        }
        self.charge(grown.div_ceil(UNITS_PER_STEP))
    }

    /// *serializing an attribute value*; *null* ist die leere Zeichenkette.
    fn push_attribute_value(&mut self, value: Option<&DomString>) -> Result<()> {
        if let Some(value) = value {
            self.check(all_chars(value))?;
            self.push_escaped(value, true)?;
        }
        Ok(())
    }

    /// *generate a prefix*. Mit *require well-formed* überspringt es
    /// Präfixe, die dort schon gebunden sind; sonst käme dasselbe Präfix
    /// zweimal an ein Element.
    fn generate_prefix(
        &mut self,
        map: &mut PrefixMap,
        namespace: Option<DomString>,
    ) -> Result<DomString> {
        loop {
            let prefix = DomString::from(format!("ns{}", self.prefix_index).as_str());
            self.prefix_index = self.prefix_index.saturating_add(1);
            if !self.well_formed || !self.is_bound(map, &prefix)? {
                self.bind(map, namespace, prefix.clone())?;
                return Ok(prefix);
            }
        }
    }

    /// Ob `prefix` in der Tabelle für irgendeinen Namensraum steht; der
    /// Durchlauf ist bezahlt.
    fn is_bound(&mut self, map: &PrefixMap, prefix: &DomString) -> Result<bool> {
        let mut scanned = 0usize;
        let bound = map.values().any(|candidates| {
            scanned = scanned.saturating_add(candidates.len());
            candidates.contains(prefix)
        });
        self.charge(scanned.div_ceil(UNITS_PER_STEP))?;
        Ok(bound)
    }

    /// *add* `prefix` für `namespace`. Mit *require well-formed* verliert
    /// ein Präfix dabei seine Bindung an andere Namensräume, die es hier
    /// verdeckt; sonst wählte *retrieving a preferred prefix string* es
    /// weiter für sie, und ein Element wechselte seinen Namensraum.
    fn bind(
        &mut self,
        map: &mut PrefixMap,
        namespace: Option<DomString>,
        prefix: DomString,
    ) -> Result<()> {
        if self.well_formed {
            let mut scanned = 0usize;
            for (other, candidates) in map.iter_mut() {
                scanned = scanned.saturating_add(candidates.len());
                if *other != namespace {
                    candidates.retain(|candidate| *candidate != prefix);
                }
            }
            self.charge(scanned.div_ceil(UNITS_PER_STEP))?;
        }
        add_prefix(map, namespace, prefix);
        Ok(())
    }

    /// Die Tabelle zum Ändern; eine geteilte wird vorher kopiert und
    /// bezahlt.
    fn own<'m>(&mut self, map: &'m mut Rc<PrefixMap>) -> Result<&'m mut PrefixMap> {
        if Rc::strong_count(map) > 1 {
            let size = map.values().map(Vec::len).sum::<usize>();
            self.charge(size)?;
        }
        Ok(Rc::make_mut(map))
    }

    /// *XML serialization algorithm* für `node` im Ausgangszustand: kein
    /// Standardnamensraum, nur `xml` in der Tabelle.
    fn run(&mut self, node: NodeId) -> Result<()> {
        let mut map = PrefixMap::new();
        add_prefix(
            &mut map,
            Some(DomString::from(XML_NAMESPACE)),
            DomString::from("xml"),
        );
        let context = Rc::new(Context {
            namespace: None,
            map: Rc::new(map),
        });
        let mut steps = vec![Step::Node(node, context)];
        while let Some(step) = steps.pop() {
            match step {
                Step::End(name) => {
                    self.push_str("</")?;
                    self.push(&name)?;
                    self.push_str(">")?;
                }
                Step::Node(node, context) => self.node(node, &context, &mut steps)?,
            }
        }
        Ok(())
    }

    /// Legt die Kinder von `parent` umgekehrt auf den Stapel.
    fn push_children(
        &mut self,
        parent: NodeId,
        context: &Rc<Context>,
        steps: &mut Vec<Step>,
    ) -> Result<()> {
        let start = steps.len();
        let mut child = self.document.first_child(parent);
        while let Some(current) = child {
            self.charge(1)?;
            steps.push(Step::Node(current, Rc::clone(context)));
            child = self.document.next_sibling(current);
        }
        steps[start..].reverse();
        Ok(())
    }

    fn node(&mut self, node: NodeId, context: &Rc<Context>, steps: &mut Vec<Step>) -> Result<()> {
        self.charge(1)?;
        let document = self.document;
        match document.kind(node) {
            Some(NodeKind::Element) => {
                if let Some(element) = document.element(node) {
                    self.element(node, element, context, steps)?;
                }
            }
            Some(NodeKind::Document) => {
                self.check(document.document_element(node).is_some())?;
                self.push_children(node, context, steps)?;
            }
            Some(NodeKind::DocumentFragment) => self.push_children(node, context, steps)?,
            Some(NodeKind::Comment) => {
                let data = document.data(node).cloned().unwrap_or_default();
                let units: Vec<u16> = data.code_units().collect();
                self.check(
                    all_chars(&data) && !contains(&data, "--") && units.last() != Some(&0x2D),
                )?;
                self.push_str("<!--")?;
                self.push(&data)?;
                self.push_str("-->")?;
            }
            Some(NodeKind::CdataSection) => {
                let data = document.data(node).cloned().unwrap_or_default();
                self.push_str("<![CDATA[")?;
                self.push(&data)?;
                self.push_str("]]>")?;
            }
            Some(NodeKind::Text) => {
                let data = document.data(node).cloned().unwrap_or_default();
                self.check(all_chars(&data))?;
                self.push_escaped(&data, false)?;
            }
            Some(NodeKind::DocumentType) => {
                if let Some(doctype) = document.doctype(node) {
                    self.check(all_pubid_chars(&doctype.public_id))?;
                    self.check(
                        all_chars(&doctype.system_id)
                            && !(contains(&doctype.system_id, "\"")
                                && contains(&doctype.system_id, "'")),
                    )?;
                    self.push_str("<!DOCTYPE ")?;
                    self.push(&doctype.name)?;
                    if !doctype.public_id.is_empty() {
                        self.push_str(" PUBLIC ")?;
                        self.push_id(&doctype.public_id)?;
                    }
                    if !doctype.system_id.is_empty() {
                        if doctype.public_id.is_empty() {
                            self.push_str(" SYSTEM")?;
                        }
                        self.push_str(" ")?;
                        self.push_id(&doctype.system_id)?;
                    }
                    self.push_str(">")?;
                }
            }
            Some(NodeKind::ProcessingInstruction) => {
                let target = document.target(node).cloned().unwrap_or_default();
                let data = document.data(node).cloned().unwrap_or_default();
                self.check(!contains(&target, ":") && !target.eq_ignore_ascii_case("xml"))?;
                self.check(all_chars(&data) && !contains(&data, "?>"))?;
                self.push_str("<?")?;
                self.push(&target)?;
                self.push_str(" ")?;
                self.push(&data)?;
                self.push_str("?>")?;
            }
            Some(NodeKind::Attribute) | None => {}
        }
        Ok(())
    }

    /// Ein Bezeichner des Doctype in `"`, auch wenn `"` darin steht (DOM
    /// Parsing, *XML serializing a DocumentType node*, Schritte 6 und 8). So
    /// erwarten es die WPT (`domparsing/xml-serialization.xhtml`) und
    /// Chrome; Firefox nähme dann `'`. Mit *require well-formed* nimmt es
    /// das auch, denn mit `"` ließe sich das Ergebnis nicht wieder lesen.
    fn push_id(&mut self, id: &DomString) -> Result<()> {
        let quote = if self.well_formed && contains(id, "\"") {
            "'"
        } else {
            "\""
        };
        self.push_str(quote)?;
        self.push(id)?;
        self.push_str(quote)
    }

    /// *XML serializing an Element node*.
    fn element(
        &mut self,
        node: NodeId,
        element: &Element,
        context: &Rc<Context>,
        steps: &mut Vec<Step>,
    ) -> Result<()> {
        let local_name = &element.local_name;
        self.check(!contains(local_name, ":") && crate::is_name(&units(local_name)))?;
        self.push_str("<")?;
        let mut ignore_default = false;
        let mut map = Rc::clone(&context.map);
        let mut local_prefixes: BTreeMap<DomString, DomString> = BTreeMap::new();
        let local_default = self.record_namespaces(element, &mut map, &mut local_prefixes)?;
        let mut inherited = context.namespace.clone();
        let namespace = namespace_string(self.document, element.namespace);
        let qualified_name;
        if inherited == namespace {
            if local_default.is_some() {
                ignore_default = true;
            }
            qualified_name = if element.namespace == Some(Namespace::Xml) {
                qualified(&DomString::from("xml"), local_name)
            } else {
                local_name.clone()
            };
            self.push(&qualified_name)?;
        } else {
            let prefix = element.prefix.as_ref();
            let mut candidate = preferred_prefix(&map, prefix, &namespace);
            if let Some(prefix) = prefix.filter(|prefix| **prefix == "xmlns") {
                self.check(false)?;
                candidate = Some(prefix.clone());
            }
            if let Some(candidate) = candidate {
                // Ein passendes Präfix ist schon deklariert.
                qualified_name = qualified(&candidate, local_name);
                if let Some(default) = &local_default
                    && *default != XML_NAMESPACE
                {
                    inherited = (!default.is_empty()).then(|| default.clone());
                }
                self.push(&qualified_name)?;
            } else if let Some(prefix) = prefix {
                // Das eigene Präfix, neu deklariert, oder ein erzeugtes,
                // wenn es hier schon für etwas anderes steht.
                let prefix = if local_prefixes.contains_key(prefix) {
                    let owned = self.own(&mut map)?;
                    self.generate_prefix(owned, namespace.clone())?
                } else {
                    prefix.clone()
                };
                let owned = self.own(&mut map)?;
                self.bind(owned, namespace.clone(), prefix.clone())?;
                qualified_name = qualified(&prefix, local_name);
                self.push(&qualified_name)?;
                self.push_str(" xmlns:")?;
                self.push(&prefix)?;
                self.push_str("=\"")?;
                self.push_attribute_value(namespace.as_ref())?;
                self.push_str("\"")?;
                if let Some(default) = &local_default {
                    inherited = (!default.is_empty()).then(|| default.clone());
                }
            } else if local_default.is_none() || local_default != namespace {
                // Ohne Präfix: eine neue Deklaration des
                // Standardnamensraums, die eine eigene ersetzt.
                ignore_default = true;
                qualified_name = local_name.clone();
                inherited = namespace.clone();
                self.push(&qualified_name)?;
                self.push_str(" xmlns=\"")?;
                self.push_attribute_value(namespace.as_ref())?;
                self.push_str("\"")?;
            } else {
                qualified_name = local_name.clone();
                inherited = namespace.clone();
                self.push(&qualified_name)?;
            }
        }
        self.attributes(element, &mut map, &local_prefixes, ignore_default)?;
        let is_html = element.namespace == Some(Namespace::Html);
        let empty = self.document.first_child(node).is_none();
        if is_html && empty && VOID.iter().any(|name| *local_name == **name) {
            self.push_str(" />")?;
            return Ok(());
        }
        if !is_html && empty {
            self.push_str("/>")?;
            return Ok(());
        }
        self.push_str(">")?;
        steps.push(Step::End(qualified_name));
        let child_context = Rc::new(Context {
            namespace: inherited,
            map,
        });
        let parent = match self.document.template_contents(node) {
            Some(contents) if is_html => contents,
            _ => node,
        };
        self.push_children(parent, &child_context, steps)
    }

    /// *recording the namespace information*: trägt die Präfixe aus den
    /// Deklarationen des Elements ein und gibt den Wert seiner Deklaration
    /// des Standardnamensraums.
    fn record_namespaces(
        &mut self,
        element: &Element,
        map: &mut Rc<PrefixMap>,
        local_prefixes: &mut BTreeMap<DomString, DomString>,
    ) -> Result<Option<DomString>> {
        let mut default = None;
        for attribute in &element.attributes {
            self.charge(1)?;
            if declares_default(attribute) {
                default = Some(attribute.value.clone());
                continue;
            }
            if attribute.namespace != Some(Namespace::Xmlns) {
                continue;
            }
            let prefix = attribute.local_name.clone();
            let value = &attribute.value;
            if *value == XML_NAMESPACE {
                continue;
            }
            let namespace = (!value.is_empty()).then(|| value.clone());
            if is_found(map, &namespace, &prefix) {
                continue;
            }
            let owned = self.own(map)?;
            self.bind(owned, namespace, prefix.clone())?;
            local_prefixes.insert(prefix, value.clone());
        }
        Ok(default)
    }

    /// *XML serialization of the attributes*.
    fn attributes(
        &mut self,
        element: &Element,
        map: &mut Rc<PrefixMap>,
        local_prefixes: &BTreeMap<DomString, DomString>,
        ignore_default: bool,
    ) -> Result<()> {
        let mut local_prefixes = local_prefixes.clone();
        let mut seen: BTreeSet<(Option<Namespace>, DomString)> = BTreeSet::new();
        for attribute in &element.attributes {
            self.charge(1)?;
            let key = (attribute.namespace, attribute.local_name.clone());
            if self.well_formed && seen.contains(&key) {
                return Err(SerializeError::NotWellFormed);
            }
            seen.insert(key);
            let mut candidate = None;
            if attribute.namespace.is_none() && ignore_default && declares_default(attribute) {
                continue;
            }
            if let Some(attribute_namespace) = attribute.namespace {
                let namespace = namespace_string(self.document, Some(attribute_namespace));
                let prefix = attribute.prefix.as_ref();
                candidate = preferred_prefix(map, prefix, &namespace);
                if attribute_namespace == Namespace::Xmlns {
                    let value = &attribute.value;
                    let redeclared = |prefix: &DomString| match local_prefixes.get(prefix) {
                        None => true,
                        Some(local) => {
                            local != value
                                && is_found(map, &Some(value.clone()), &attribute.local_name)
                        }
                    };
                    if *value == XML_NAMESPACE
                        || (prefix.is_none() && ignore_default)
                        || prefix.is_some() && redeclared(&attribute.local_name)
                    {
                        continue;
                    }
                    self.check(*value != XMLNS_NAMESPACE)?;
                    // Nur ein Präfix lässt sich nicht aufheben; `xmlns=""`
                    // ist gültig (Hinweis im Standard).
                    if prefix.is_some() {
                        self.check(!value.is_empty())?;
                    }
                    if prefix.is_some_and(|prefix| *prefix == "xmlns") {
                        candidate = Some(DomString::from("xmlns"));
                    }
                } else if candidate.is_none() {
                    let keep = match prefix {
                        Some(prefix) => {
                            !self.is_bound(map, prefix)? && !local_prefixes.contains_key(prefix)
                        }
                        None => false,
                    };
                    let chosen = match prefix {
                        Some(prefix) if keep => prefix.clone(),
                        _ => {
                            let owned = self.own(map)?;
                            self.generate_prefix(owned, namespace.clone())?
                        }
                    };
                    let owned = self.own(map)?;
                    self.bind(owned, namespace.clone(), chosen.clone())?;
                    local_prefixes.insert(chosen.clone(), namespace.clone().unwrap_or_default());
                    self.push_str(" xmlns:")?;
                    self.push(&chosen)?;
                    self.push_str("=\"")?;
                    self.push_attribute_value(namespace.as_ref())?;
                    self.push_str("\"")?;
                    candidate = Some(chosen);
                }
            }
            self.push_str(" ")?;
            if let Some(candidate) = &candidate {
                self.push(candidate)?;
                self.push_str(":")?;
            }
            let local_name = &attribute.local_name;
            self.check(
                !contains(local_name, ":")
                    && crate::is_name(&units(local_name))
                    && !(*local_name == "xmlns" && attribute.namespace.is_none()),
            )?;
            self.push(local_name)?;
            self.push_str("=\"")?;
            self.push_attribute_value(Some(&attribute.value))?;
            self.push_str("\"")?;
        }
        Ok(())
    }
}

fn units(text: &DomString) -> Vec<u16> {
    text.code_units().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Options, parse};

    fn unlimited(_: usize) -> bool {
        true
    }

    fn markup(document: &Document, node: NodeId, well_formed: bool) -> Result<String> {
        serialize(document, node, well_formed, &mut unlimited).map(|text| text.to_string_lossy())
    }

    fn parsed(text: &str) -> (Document, NodeId) {
        let parsed = parse(text.as_bytes(), &Options::default());
        assert_eq!(parsed.error, None, "{text}");
        let document = parsed.document;
        let root = document.document_element(document.root()).expect("Wurzel");
        (document, root)
    }

    #[test]
    fn round_trips_markup_with_namespaces_and_escapes() {
        let text = "<r xmlns=\"u\" xmlns:p=\"v\" a=\"1\" p:b=\"&lt;&amp;&quot;&gt;&#9;\">\
                    <p:c/><!--k--><?pi x?><![CDATA[a<b]]>t&gt;&amp;</r>";
        let (document, root) = parsed(text);
        let expected = "<r xmlns=\"u\" xmlns:p=\"v\" a=\"1\" p:b=\"&lt;&amp;&quot;&gt;&#9;\">\
                        <p:c/><!--k--><?pi x?><![CDATA[a<b]]>t&gt;&amp;</r>";
        assert_eq!(markup(&document, root, true).unwrap(), expected);
        // Das Dokument mit Doctype, ohne Kinder: nur das Wurzelelement
        // fehlt noch zur Wohlgeformtheit.
        let (document, _) = parsed("<!DOCTYPE r SYSTEM \"x.dtd\"><r/>");
        assert_eq!(
            markup(&document, document.root(), true).unwrap(),
            "<!DOCTYPE r SYSTEM \"x.dtd\"><r/>"
        );
    }

    #[test]
    fn doctype_identifiers_with_quotes_stay_readable() {
        // Mit *require well-formed* lässt sich das Ergebnis wieder lesen;
        // ohne bleibt es bei `"`, wie die WPT es festhalten.
        for (text, loose) in [
            (
                "<!DOCTYPE r SYSTEM 'a\"b'><r/>",
                "<!DOCTYPE r SYSTEM \"a\"b\"><r/>",
            ),
            (
                "<!DOCTYPE r PUBLIC \"p'\" 's\"'><r/>",
                "<!DOCTYPE r PUBLIC \"p'\" \"s\"\"><r/>",
            ),
        ] {
            let (document, _) = parsed(text);
            assert_eq!(markup(&document, document.root(), true).unwrap(), text);
            assert_eq!(markup(&document, document.root(), false).unwrap(), loose);
        }
    }

    #[test]
    fn namespaces_are_declared_where_they_change() {
        let (mut document, root) = parsed("<root><child xmlns=\"\"/></root>");
        assert_eq!(
            markup(&document, root, true).unwrap(),
            "<root><child/></root>"
        );
        // Ein Element in einem neuen Namensraum ohne Präfix setzt den
        // Standardnamensraum, sein Kind ohne Namensraum setzt ihn zurück.
        let namespace = document.intern_namespace("urn:a");
        let outer = document.create_element(Some(namespace), DomString::from("o"), Vec::new());
        let inner = document.create_element(None, DomString::from("i"), Vec::new());
        document.append(outer, inner).unwrap();
        assert_eq!(
            markup(&document, outer, true).unwrap(),
            "<o xmlns=\"urn:a\"><i xmlns=\"\"/></o>"
        );
        // Ein Attribut in einem Namensraum ohne Präfix bekommt eins.
        let other = document.intern_namespace("urn:b");
        document.append_attribute(
            inner,
            Attribute {
                namespace: Some(other),
                prefix: None,
                local_name: DomString::from("n"),
                value: DomString::from("v"),
            },
        );
        assert_eq!(
            markup(&document, inner, true).unwrap(),
            "<i xmlns:ns1=\"urn:b\" ns1:n=\"v\"/>"
        );
    }

    #[test]
    fn well_formed_output_keeps_prefixes_unique_and_in_scope() {
        // Ein erzeugtes Präfix, das am Element schon gebunden ist: Die WPT
        // halten für `XMLSerializer` den Standard fest (DOM Parsing Issue
        // 44), mit *require well-formed* kommt ein freies.
        let (mut document, root) = parsed("<r xmlns:ns1=\"u\"/>");
        let namespace = document.intern_namespace("v");
        document.append_attribute(
            root,
            Attribute {
                namespace: Some(namespace),
                prefix: None,
                local_name: DomString::from("a"),
                value: DomString::from("1"),
            },
        );
        assert_eq!(
            markup(&document, root, false).unwrap(),
            "<r xmlns:ns1=\"u\" xmlns:ns1=\"v\" ns1:a=\"1\"/>"
        );
        assert_eq!(
            markup(&document, root, true).unwrap(),
            "<r xmlns:ns1=\"u\" xmlns:ns2=\"v\" ns2:a=\"1\"/>"
        );
        // Ein verdecktes Präfix steht nicht mehr für seinen alten
        // Namensraum (Issue 45).
        let (document, root) =
            parsed("<p:r xmlns:p=\"u\"><x xmlns:p=\"v\"><y xmlns=\"u\"/></x></p:r>");
        assert_eq!(
            markup(&document, root, false).unwrap(),
            "<p:r xmlns:p=\"u\"><x xmlns:p=\"v\"><p:y xmlns=\"u\"/></x></p:r>"
        );
        assert_eq!(
            markup(&document, root, true).unwrap(),
            "<p:r xmlns:p=\"u\"><x xmlns:p=\"v\"><y xmlns=\"u\"/></x></p:r>"
        );
        // `xmlns=""` ist gültig, nur ein Präfix lässt sich nicht aufheben.
        let text = "<r xmlns=\"u\" xmlns:p=\"v\"><p:s xmlns=\"\"/></r>";
        let (document, root) = parsed(text);
        assert_eq!(markup(&document, root, true).unwrap(), text);
    }

    #[test]
    fn html_elements_close_void_elements_only() {
        let mut document = Document::new();
        let br = document.create_element(Some(Namespace::Html), DomString::from("br"), Vec::new());
        let div =
            document.create_element(Some(Namespace::Html), DomString::from("div"), Vec::new());
        document.append(div, br).unwrap();
        assert_eq!(
            markup(&document, div, true).unwrap(),
            "<div xmlns=\"http://www.w3.org/1999/xhtml\"><br /></div>"
        );
    }

    #[test]
    fn require_well_formed_rejects_what_xml_cannot_hold() {
        let mut document = Document::new();
        let comment = document.create_comment(DomString::from("a--b"));
        assert_eq!(
            markup(&document, comment, true),
            Err(SerializeError::NotWellFormed)
        );
        assert_eq!(markup(&document, comment, false).unwrap(), "<!--a--b-->");
        let text = document.create_text(DomString::from_code_units(&[0x61, 0xD800]));
        assert_eq!(
            markup(&document, text, true),
            Err(SerializeError::NotWellFormed)
        );
        // Ein Dokument ohne Wurzelelement ist nicht wohlgeformt.
        let empty = document.create_document(false, mb_dom::ContentType::ApplicationXml, true);
        assert_eq!(
            markup(&document, empty, true),
            Err(SerializeError::NotWellFormed)
        );
        assert_eq!(markup(&document, empty, false).unwrap(), "");
    }

    #[test]
    fn children_of_a_template_come_from_its_contents() {
        let mut document = Document::new();
        let template = document.create_element(
            Some(Namespace::Html),
            DomString::from("template"),
            Vec::new(),
        );
        let contents = document.template_contents(template).unwrap();
        let text = document.create_text(DomString::from("x<"));
        document.append(contents, text).unwrap();
        let children = serialize_children(&document, template, true, &mut unlimited).unwrap();
        assert_eq!(children.to_string_lossy(), "x&lt;");
    }

    #[test]
    fn work_is_paid_and_can_run_out() {
        let (document, root) = parsed("<r><a/><b/><c/></r>");
        let mut paid = 0usize;
        let mut count = |steps: usize| {
            paid = paid.saturating_add(steps);
            true
        };
        serialize(&document, root, true, &mut count).unwrap();
        assert!(paid >= 4, "{paid}");
        let mut refuse = |_: usize| false;
        assert_eq!(
            serialize(&document, root, true, &mut refuse),
            Err(SerializeError::Exhausted)
        );
    }

    #[test]
    fn deep_trees_need_no_recursion() {
        const DEPTH: usize = 100_000;
        let text = format!("{}{}", "<a>".repeat(DEPTH), "</a>".repeat(DEPTH));
        let (document, root) = parsed(&text);
        let output = markup(&document, root, true).unwrap();
        assert_eq!(output.len(), text.len() - 3);
        assert!(output.contains("<a><a/></a></a>"));
    }
}
