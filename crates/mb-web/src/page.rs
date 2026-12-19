//! Eine Seite laden und darstellen.
//!
//! - Was die Seite lädt, holt eine Funktion des Aufrufers ([`Fetch`]); für
//!   lokale Dateien gibt es [`crate::read_file_within`]. Netzwerk, Fetch und
//!   MIME-Typen kommen mit M3. Bis dahin entscheidet die Endung
//!   ([`xml_content_type`]): `.xml`, `.xht`, `.xhtml` und `.svg` liest der
//!   XML-Parser, alles andere der HTML-Parser. Mit Skripten hält der
//!   XML-Parser an jedem HTML-`script` an wie der HTML-Parser; SVG-`script`
//!   laufen noch nicht.
//! - Alles, was die Seite lädt und dekodiert, bezahlt sie aus
//!   [`PAGE_BYTES`]: Dokument, Stylesheets, Bilddateien und die Pixel der
//!   Bilder. Ein Bild wird nur dekodiert, wenn das Budget auch für die
//!   Zwischenpuffer des Dekoders reicht; was nicht mehr passt, fehlt.
//!   Jeder Abruf erhält das Restbudget als Leselimit. Bei null wird kein
//!   weiterer Abruf begonnen. Das ist keine Grenze für alle Zuweisungen
//!   des Parsers oder den gesamten Speicherverbrauch des Prozesses.
//! - Die Kodierung von HTML-Bytes bestimmt [`mb_html::parse_bytes`] aus
//!   der Byte-Order-Mark, dem Vorab-Lesen (*prescan*) und einem `meta`
//!   beim Parsen. Ohne Angabe gilt UTF-8; die Ersatzkodierung nach Sprache
//!   und Region, die der HTML Standard vorschlägt, fehlt noch.
//! - Stylesheets kommen in Baumreihenfolge aus `<style>` und aus
//!   `<link rel=stylesheet>` (ohne `alternate`, `disabled` und andere Typen
//!   als `text/css`), jeweils mit dem Attribut `media`, und aus `@import`
//!   darin. Ein `@import` wird nicht geladen, wenn es zu einem Stylesheet
//!   zurückführt, das es schon einbindet, tiefer als
//!   [`mb_style::MAX_IMPORT_DEPTH`] steht oder mehr als [`MAX_IMPORTS`]
//!   Stylesheets aus `@import` lädt. Es fehlt `<?xml-stylesheet?>`.
//! - Bilder sind PNG oder das erste Einzelbild eines GIF87a/GIF89a.
//!   Die Dateisignatur entscheidet, nicht die Endung; Animationen fehlen.
//! - Kaskaden-Vorbereitung, Stil und Layout fremder Seiten bezahlt [`Page::render_within`] aus
//!   einem Budget ([`RENDER_STEPS`]); ist es verbraucht, gibt es kein Bild,
//!   sondern einen Fehler.
//! - Zum Scrollen wird einmal gesetzt ([`Page::layout_within`]) und an jeder
//!   Scrollposition neu gezeichnet ([`Page::paint`]). Der Viewport kennt die
//!   Gerätepixel je CSS-Pixel ([`Viewport`]) für Media Queries und für die
//!   Breite von Rahmen, die auf ganze Gerätepixel fällt. Die Regeln für einen
//!   Viewport werden neu zusammengestellt, wenn eine Media Query dort anders
//!   ausfällt als für den vorigen.
//! - Die Systemfarben sind die eines hellen Farbschemas, festgelegt von
//!   diesem Browser (CSS Color 4 überlässt sie dem Benutzeragenten), bis es
//!   Farbschemata und die Werte der Plattformen gibt.

use std::cell::{Ref, RefCell};
use std::collections::BTreeMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use mb_base::{Budget, Exhausted};
use mb_dom::{Change, ContentType, Document, NodeId, NodeKind, QuirksMode};
use mb_encoding::Encoding;
use mb_html::encoding::Confidence;
use mb_html::{DocumentParser, Options, Pause, ScriptingMode, parse_bytes};
use mb_layout::{Fonts, FragmentTree, LayoutInput};
use mb_scene::{Image, Scene};
use mb_style::values::ParseContext;
use mb_style::values::color::{Rgba, SystemColor};
use mb_style::{
    Device, DocumentInfo, MAX_IMPORT_DEPTH, MediaQueryList, Origin, StyleSheet, Stylist,
    StylistBuilder,
};
use mb_url::Url;

use crate::bindings::dom_parsing::show_parse_error;
use crate::bindings::event_handlers;
use crate::script::element::{self, Prepared};
use crate::script::{DocumentReadiness, HostDocument, LoadFile, ScriptReport, Scripting, Scripts};

/// Ein Viewport: seine Größe in CSS-Pixeln und wie viele Gerätepixel auf
/// einen CSS-Pixel kommen (`devicePixelRatio`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pub width: f64,
    pub height: f64,
    pub device_pixel_ratio: f64,
}

/// Holt die Bytes hinter einer URL, höchstens so viele wie das zweite
/// Argument erlaubt; `None`, wenn das nicht geht oder die Ressource größer
/// ist. Der Abruf muss schon das Einlesen begrenzen, nicht erst den fertigen
/// Puffer. Die Seite prüft die Länge zusätzlich vor der Verwendung.
pub type Fetch = Box<dyn Fn(&Url, u64) -> Option<Vec<u8>> + Send + Sync>;

/// Eine [`Fetch`], die die Seite mit dem Host ihrer Skripte teilt, damit
/// Module auch nach dem Laden nachladen können.
type SharedFetch = Arc<dyn Fn(&Url, u64) -> Option<Vec<u8>> + Send + Sync>;

/// So viele Pixel darf ein Bild haben; größere werden nicht dekodiert.
const MAX_IMAGE_PIXELS: u64 = 1 << 26;

/// So viele Stylesheets darf eine Seite mit `@import` laden. Festgelegt von
/// diesem Browser: Ohne Grenze könnte ein Stylesheet, das sich zweimal unter
/// verschiedenen URLs einbindet, bis zur Tiefe
/// [`mb_style::MAX_IMPORT_DEPTH`] exponentiell viele Abrufe auslösen.
pub const MAX_IMPORTS: usize = 1024;

/// So viele Bytes darf eine Seite laden und dekodieren, zusammen: das
/// Dokument, die Stylesheets, die Bilddateien und die Pixel der Bilder mit
/// vier Bytes je Pixel. Festgelegt von diesem Browser: genug für Seiten mit
/// vielen Bildern, aber auch für Geräte mit wenig Speicher.
pub const PAGE_BYTES: u64 = 256 << 20;

/// So viele Arbeitsschritte dürfen Kaskaden-Vorbereitung, Stil und Layout
/// einer Seite zusammen kosten (siehe `mb_base::budget`). Festgelegt von
/// diesem Browser. Auch Cacheprüfung, Media Queries und Selektorindexierung
/// zählen mit. Schritte sind ungefähre Arbeitseinheiten, keine feste
/// Zeitgrenze; Abbruch wird kooperativ an den budgetierten Stellen geprüft.
pub const RENDER_STEPS: u64 = 100_000_000;

/// Die `file:`-URL eines Pfads, relativ zum Arbeitsverzeichnis, wenn er
/// nicht absolut ist.
pub fn file_url(path: &Path) -> Option<Url> {
    let path = std::path::absolute(path).ok()?;
    let text = path.to_str()?;
    // Unter Windows trennt `\` die Teile des Pfads, sonst gehört es zum Namen.
    let mut text = if cfg!(windows) {
        text.replace('\\', "/")
    } else {
        text.to_owned()
    };
    if !text.starts_with('/') {
        text.insert(0, '/');
    }
    // Was der URL-Parser anders läse oder entfernte, wird vorher kodiert:
    // `%` und `\` selbst, dann die Menge für Pfade, mit `#`, `?` und den
    // Steuerzeichen wie Tabulator und Zeilenumbruch.
    let text = text.replace('%', "%25").replace('\\', "%5C");
    let text = mb_url::percent::utf8_percent_encode(&text, mb_url::percent::PATH);
    Url::parse(&format!("file://{text}"), None).ok()
}

/// Eine geladene Seite. Das Dokument teilt sie mit dem Host ihrer Skripte
/// (`script/host.rs`); ausgeliehen wird es nur, solange kein Skript läuft.
pub struct Page {
    document: Rc<RefCell<Document>>,
    /// Die Basis-URL des Dokuments.
    base: Url,
    /// Was die Stylesheets der Benutzeragenten auswählt.
    info: DocumentInfo,
    /// Die Stylesheets der Seite in Baumreihenfolge, mit den Stylesheets
    /// aus `@import`.
    sheets: Vec<StyleSheet>,
    /// Die Regeln für den zuletzt verwendeten Viewport.
    stylist: Mutex<Option<Arc<Stylist>>>,
    fetch: SharedFetch,
    /// Die Bilder nach URL ohne Fragment, `None`, wo das Laden scheiterte.
    images: Mutex<BTreeMap<String, Option<Arc<Image>>>>,
    /// Was von [`PAGE_BYTES`] übrig ist.
    bytes: Arc<Bytes>,
    /// Ob die Seite Skripte ausführt; dann trifft `@media (scripting)` zu.
    scripting: bool,
    /// Die Skripte, wenn die Seite sie ausführt und eins hatte.
    scripts: Option<Scripts>,
}

/// Ein Budget an Bytes, das mehrere Fäden teilen können.
struct Bytes(AtomicU64);

impl Bytes {
    /// Bezahlt `count` Bytes; `false`, wenn nicht mehr so viele übrig sind.
    fn spend(&self, count: u64) -> bool {
        self.0
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |left| {
                left.checked_sub(count)
            })
            .is_ok()
    }

    fn left(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }

    /// Dokument und Stylesheets laden nacheinander vor Veröffentlichung
    /// der Seite; Bildabrufe sind unter `Page::images` serialisiert. Damit
    /// kann während eines Abrufs kein anderer Abruf dieses Budget ausgeben.
    fn fetch(&self, fetch: &SharedFetch, url: &Url) -> Option<Vec<u8>> {
        let left = self.left();
        if left == 0 {
            return None;
        }
        let bytes = fetch(url, left)?;
        self.spend(length(&bytes)).then_some(bytes)
    }
}

/// Die Länge eines Puffers als Zahl für das Budget.
fn length(bytes: &[u8]) -> u64 {
    u64::try_from(bytes.len()).unwrap_or(u64::MAX)
}

impl std::fmt::Debug for Page {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Page")
            .field("base", &self.base)
            .finish_non_exhaustive()
    }
}

/// Ob ein Attribut fehlt, leer ist oder `text/css` lautet.
fn is_css_type(value: Option<String>) -> bool {
    value.is_none_or(|value| value.is_empty() || value.eq_ignore_ascii_case("text/css"))
}

/// Die Knoten unter `root` in Baumreihenfolge.
fn tree_order(document: &Document, root: NodeId) -> Vec<NodeId> {
    let mut order = Vec::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        order.push(node);
        let children: Vec<NodeId> = document.children(node).collect();
        stack.extend(children.into_iter().rev());
    }
    order
}

/// *child text content*
fn child_text(document: &Document, node: NodeId) -> String {
    document
        .children(node)
        .filter(|&child| {
            matches!(
                document.kind(child),
                Some(NodeKind::Text | NodeKind::CdataSection)
            )
        })
        .filter_map(|child| document.data(child))
        .map(|data| data.to_string_lossy())
        .collect()
}

impl Page {
    /// Lädt das Dokument hinter `url` mit seinen Stylesheets; `None`, wenn
    /// es sich nicht holen lässt.
    pub fn load(url: Url, fetch: Fetch) -> Option<Page> {
        Page::load_within(url, fetch, PAGE_BYTES)
    }

    /// Wie [`Page::load`], aber mit `bytes` statt [`PAGE_BYTES`] für alles,
    /// was die Seite lädt und dekodiert.
    pub fn load_within(url: Url, fetch: Fetch, bytes: u64) -> Option<Page> {
        Page::load_inner(url, fetch, bytes, None)
    }

    /// Wie [`Page::load_within`], und die Seite führt Skripte aus, wie
    /// `scripting` es sagt: Der HTML-Parser liest mit Skripten
    /// (*scripting flag*) und hält an jedem `script` an. Ein eingebettetes
    /// oder externes klassisches Skript läuft dann gleich, eins mit `defer`
    /// nach dem Parsen, eins mit `async` in einer eigenen Task
    /// (`script/element.rs`). Modulskripte laden ihren Graphen gleich und
    /// laufen nach dem Parsen oder mit `async` in einer eigenen Task;
    /// Importmaps gelten sofort. Was sie an Tasks und Zeitgebern anstoßen,
    /// führt [`Page::run_tasks`] aus, auch die Tasks für
    /// `DOMContentLoaded` und `load` ([`Page::ready_state`]).
    pub fn load_with_scripts(
        url: Url,
        fetch: Fetch,
        bytes: u64,
        scripting: Scripting,
    ) -> Option<Page> {
        Page::load_inner(url, fetch, bytes, Some(scripting))
    }

    fn load_inner(
        url: Url,
        fetch: Fetch,
        bytes: u64,
        scripting: Option<Scripting>,
    ) -> Option<Page> {
        let fetch: SharedFetch = Arc::from(fetch);
        let budget = Arc::new(Bytes(AtomicU64::new(bytes)));
        let bytes = budget.fetch(&fetch, &url)?;
        let xml = xml_content_type(&url);
        let (shared, encoding, scripts) = if let Some(content_type) = xml {
            match scripting {
                Some(scripting) => {
                    parse_xml_with_scripts(&bytes, &url, &fetch, &budget, scripting, content_type)
                }
                None => {
                    let mut parsed = mb_xml::parse(&bytes, &mb_xml::Options::default());
                    let root = parsed.document.root();
                    parsed.document.set_content_type(root, content_type);
                    if let Some(error) = parsed.error {
                        show_parse_error(&mut parsed.document, root, &error);
                    }
                    (
                        Rc::new(RefCell::new(parsed.document)),
                        parsed.encoding.unwrap_or(Encoding::Utf8),
                        None,
                    )
                }
            }
        } else if let Some(scripting) = scripting {
            parse_with_scripts(&bytes, &url, &fetch, &budget, scripting)
        } else {
            let options = Options {
                scripting: ScriptingMode::Disabled,
                collect_errors: false,
            };
            let parsed = parse_bytes(&bytes, Encoding::Utf8, options);
            (
                Rc::new(RefCell::new(parsed.document)),
                parsed.encoding,
                None,
            )
        };
        // Nach einem Lauf mit Skripten ist der Abgleich schon gesetzt.
        crate::pattern::install(&mut shared.borrow_mut());
        shared.borrow_mut().perform_microtask_checkpoint();
        let document = shared.borrow();
        let root = document.root();
        let base = document_base(&document, root, &url);
        let quirks = document.quirks_mode(root) == QuirksMode::Quirks;
        let info = DocumentInfo {
            quirks_mode: document.quirks_mode(root),
            html_document: document.is_html_document(root),
            iso_8859_8: encoding == Encoding::Iso8859_8,
        };
        let mut imports = Imports {
            fetch: &fetch,
            budget: &budget,
            quirks,
            left: MAX_IMPORTS,
        };
        let mut sheets = Vec::new();
        for node in tree_order(&document, root) {
            let Some(element) = document.element(node) else {
                continue;
            };
            let attribute =
                |name: &str| element.attribute(name).map(|value| value.to_string_lossy());
            if element.is_html("style") {
                if !is_css_type(attribute("type")) {
                    continue;
                }
                let context = ParseContext {
                    base_url: Some(&base),
                    quirks_mode: quirks,
                };
                let mut sheet = StyleSheet::parse(&child_text(&document, node), context);
                imports.load(&mut sheet, encoding, &mut Vec::new(), 0);
                if let Some(media) = attribute("media") {
                    sheet.set_media(MediaQueryList::parse(&media));
                }
                sheets.push(sheet);
            } else if element.is_html("link") {
                let rel = attribute("rel").unwrap_or_default().to_ascii_lowercase();
                let tokens: Vec<&str> = rel.split_ascii_whitespace().collect();
                if !tokens.contains(&"stylesheet")
                    || tokens.contains(&"alternate")
                    || attribute("disabled").is_some()
                    || !is_css_type(attribute("type"))
                {
                    continue;
                }
                let Some(href) = attribute("href").filter(|href| !href.is_empty()) else {
                    continue;
                };
                let Ok(sheet_url) = Url::parse(&href, Some(&base)) else {
                    continue;
                };
                let Some(bytes) = budget.fetch(&fetch, &sheet_url) else {
                    continue;
                };
                let (text, sheet_encoding) =
                    mb_css::decode_stylesheet(&bytes, None, Some(encoding));
                let context = ParseContext {
                    base_url: Some(&sheet_url),
                    quirks_mode: quirks,
                };
                let mut sheet = StyleSheet::parse(&text, context);
                let mut chain = vec![sheet_url.serialize(true)];
                imports.load(&mut sheet, sheet_encoding, &mut chain, 0);
                if let Some(media) = attribute("media") {
                    sheet.set_media(MediaQueryList::parse(&media));
                }
                sheets.push(sheet);
            }
        }
        drop(document);
        Some(Page {
            document: shared,
            base,
            info,
            sheets,
            stylist: Mutex::new(None),
            fetch,
            images: Mutex::new(BTreeMap::new()),
            bytes: budget,
            scripting: scripting.is_some(),
            scripts,
        })
    }

    /// Führt die Tasks aus, die jetzt anstehen, mit den abgelaufenen
    /// Zeitgebern; Tasks, die dabei dazukommen, warten auf den nächsten
    /// Aufruf. Gibt zurück, wann wieder etwas ansteht, in Millisekunden
    /// der Uhr der Seite ([`Page::clock_time`]), `None`, wenn nichts mehr
    /// wartet oder die Seite keine Skripte ausführt.
    pub fn run_tasks(&mut self) -> Option<f64> {
        self.scripts.as_mut()?.run_tasks()
    }

    /// Wie [`Page::run_tasks`], bis nichts mehr ansteht oder das Nächste
    /// nach `limit` Millisekunden käme. Mit [`crate::Clock::Virtual`]
    /// springt die Uhr zum nächsten Zeitgeber, mit der Uhr des Systems
    /// wartet der Faden.
    pub fn run_until_idle(&mut self, limit: f64) -> Option<f64> {
        self.scripts.as_mut()?.run_until_idle(limit)
    }

    /// Wie weit das Dokument geladen ist. Ohne Skripte ist es gleich
    /// `complete`, denn niemand sieht die Zwischenstände.
    pub fn ready_state(&self) -> DocumentReadiness {
        self.scripts
            .as_ref()
            .map_or(DocumentReadiness::Complete, Scripts::readiness)
    }

    /// Die URL, zu der ein Skript das oberste Fenster zuletzt navigieren
    /// wollte (`location`, Links, `history` nicht), wenn es eine gab. Das
    /// neue Dokument lädt der Einbetter als neue Seite; diese bleibt, wie
    /// sie ist.
    pub fn requested_navigation(&self) -> Option<Url> {
        self.scripts.as_ref()?.requested_navigation()
    }

    /// Der Körper zu [`Page::requested_navigation`], wenn ein Formular mit
    /// POST das oberste Fenster navigieren wollte; bei GET und jeder anderen
    /// Navigation `None`.
    pub fn requested_body(&self) -> Option<crate::RequestBody> {
        self.scripts.as_ref()?.requested_body()
    }

    /// Die Uhr der Seite in Millisekunden seit ihrem Zeitursprung; 0 ohne
    /// Skripte.
    pub fn clock_time(&self) -> f64 {
        self.scripts.as_ref().map_or(0.0, Scripts::now)
    }

    /// Die Berichte über Fehler in Skripten, höchstens
    /// [`crate::MAX_REPORTS`], und wie viele darüber hinaus fehlen.
    pub fn script_reports(&self) -> (Vec<ScriptReport>, usize) {
        self.scripts
            .as_ref()
            .map_or_else(|| (Vec::new(), 0), Scripts::reports)
    }

    /// Wertet `source` als klassisches Skript im Fenster der Seite aus,
    /// für Läufer wie den der WPT (`tools/testrunner`): Zeichenketten,
    /// Zahlen und Wahrheitswerte kommen als Text zurück, andere Werte als
    /// ihre Art (`undefined`, `null`, `object`), eine Ausnahme als ihre
    /// Meldung. Das Skript bekommt eine eigene Quote einer Task, die nicht
    /// zur Quote der Seite zählt ([`crate::Scripting::page_steps`]), und
    /// läuft auch, wenn die verbraucht ist. `None`, wenn die Seite keine
    /// Skripte ausführt.
    pub fn evaluate(&mut self, source: &str) -> Option<String> {
        Some(self.scripts.as_mut()?.evaluate(source))
    }

    /// Die Skripte der Seite, für Tests.
    #[cfg(test)]
    pub(crate) fn scripts_mut(&mut self) -> Option<&mut Scripts> {
        self.scripts.as_mut()
    }

    /// Die Regeln für ein Gerät: die vorigen, wenn jede Media Query dort
    /// gleich ausfällt, sonst neu zusammengestellt.
    fn stylist(
        &self,
        device: &Device,
        fonts: &Fonts<'_>,
        budget: &Budget,
    ) -> Result<Arc<Stylist>, Exhausted> {
        budget.spend(1);
        budget.check()?;
        // Nur den Arc unter dem Lock kopieren. Prüfen und Bauen dürfen
        // weder andere Viewports blockieren noch einen Teilstand publizieren.
        let cached = self
            .stylist
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(stylist) = cached
            && stylist.is_valid_for_within(device, fonts, budget)?
        {
            return Ok(stylist);
        }
        let mut builder = StylistBuilder::for_device(device, fonts);
        builder.add_user_agent_sheets_within(self.info, budget)?;
        for sheet in &self.sheets {
            builder.add_within(Origin::Author, sheet, budget)?;
        }
        let stylist = Arc::new(builder.build_within(budget)?);
        budget.spend(0);
        budget.check()?;
        let previous = self
            .stylist
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .replace(Arc::clone(&stylist));
        drop(previous);
        Ok(stylist)
    }

    /// Das Dokument, ausgeliehen, bis der Wert fällt.
    pub fn document(&self) -> Ref<'_, Document> {
        self.document.borrow()
    }

    /// Ein Bild, beim ersten Mal geladen.
    fn image(&self, url: &Url) -> Option<Arc<Image>> {
        let key = url.serialize(true);
        let mut images = self.images.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(image) = images.get(&key) {
            return image.clone();
        }
        let image = self
            .bytes
            .fetch(&self.fetch, url)
            .and_then(|bytes| decode_image(&bytes, self.bytes.left()))
            .filter(|image| {
                let pixels = u64::from(image.width()).saturating_mul(u64::from(image.height()));
                self.bytes.spend(pixels.saturating_mul(4))
            });
        images.insert(key, image.clone());
        image
    }

    /// Layout und Zeichnen in einem Viewport von `width` × `height` CSS-
    /// Pixeln, ein Gerätepixel je CSS-Pixel, ohne Grenze für die Arbeit.
    /// Für fremde Seiten gibt es [`Page::render_within`].
    pub fn render(&self, fonts: &Fonts<'_>, width: f64, height: f64) -> Scene {
        let viewport = Viewport {
            width,
            height,
            device_pixel_ratio: 1.0,
        };
        let device = device(viewport, self.scripting);
        let stylist = self
            .stylist(&device, fonts, &Budget::unlimited())
            .expect("unbegrenztes Budget");
        let images = |url: &Url| self.image(url);
        let document = self.document.borrow();
        let tree = mb_layout::layout(&LayoutInput {
            document: &document,
            stylist: &stylist,
            device: &device,
            fonts,
            base: &self.base,
            images: &images,
        });
        tree.paint(&images)
    }

    /// Wie [`Page::render`], aber Kaskaden-Vorbereitung, Stil und Layout bezahlt aus `budget`;
    /// `Err`, wenn es verbraucht ist oder der Auftrag abgebrochen wurde.
    pub fn render_within(
        &self,
        fonts: &Fonts<'_>,
        width: f64,
        height: f64,
        budget: &Budget,
    ) -> Result<Scene, Exhausted> {
        let viewport = Viewport {
            width,
            height,
            device_pixel_ratio: 1.0,
        };
        let tree = self.layout_within(fonts, viewport, budget)?;
        Ok(self.paint(&tree, (0.0, 0.0)))
    }

    /// Kaskaden-Vorbereitung, Stil und Layout in `viewport`, bezahlt aus `budget`; `Err`, wenn es
    /// verbraucht ist oder der Auftrag abgebrochen wurde. Wie weit sich
    /// scrollen lässt, sagt [`FragmentTree::scroll_size`].
    pub fn layout_within(
        &self,
        fonts: &Fonts<'_>,
        viewport: Viewport,
        budget: &Budget,
    ) -> Result<FragmentTree, Exhausted> {
        let device = device(viewport, self.scripting);
        let stylist = self.stylist(&device, fonts, budget)?;
        let images = |url: &Url| self.image(url);
        let document = self.document.borrow();
        let input = LayoutInput {
            document: &document,
            stylist: &stylist,
            device: &device,
            fonts,
            base: &self.base,
            images: &images,
        };
        mb_layout::layout_within(&input, budget)
    }

    /// Zeichnet, was der Viewport von `tree` zeigt, wenn er um `scroll`
    /// CSS-Pixel nach rechts und unten gescrollt ist.
    pub fn paint(&self, tree: &FragmentTree, scroll: (f64, f64)) -> Scene {
        tree.paint_scrolled(&|url: &Url| self.image(url), scroll)
    }
}

/// Lädt die Stylesheets hinter `@import`, aus dem Budget der Seite.
struct Imports<'a> {
    fetch: &'a SharedFetch,
    budget: &'a Bytes,
    quirks: bool,
    /// Wie viele Stylesheets noch geladen werden dürfen, siehe
    /// [`MAX_IMPORTS`].
    left: usize,
}

impl Imports<'_> {
    /// Lädt die Stylesheets der `@import`-Regeln von `sheet` und darin
    /// wieder. `encoding` ist die Kodierung von `sheet`, die Ersatzkodierung
    /// der importierten (CSS Cascade 5), `chain` die URLs der Stylesheets bis
    /// hierher ohne Fragment und `depth` deren Tiefe.
    fn load(
        &mut self,
        sheet: &mut StyleSheet,
        encoding: Encoding,
        chain: &mut Vec<String>,
        depth: usize,
    ) {
        if depth >= MAX_IMPORT_DEPTH {
            return;
        }
        for pending in sheet.pending_imports() {
            let key = pending.url().serialize(true);
            if chain.contains(&key) || self.left == 0 {
                continue;
            }
            self.left = self.left.saturating_sub(1);
            let Some(bytes) = self.budget.fetch(self.fetch, pending.url()) else {
                continue;
            };
            let (text, imported_encoding) = mb_css::decode_stylesheet(&bytes, None, Some(encoding));
            let context = ParseContext {
                base_url: Some(pending.url()),
                quirks_mode: self.quirks,
            };
            let mut imported = StyleSheet::parse(&text, context);
            chain.push(key);
            self.load(
                &mut imported,
                imported_encoding,
                chain,
                depth.saturating_add(1),
            );
            chain.pop();
            pending.load(imported);
        }
    }
}

/// Parst ein HTML-Dokument mit Skripten: An jedem `script` hält der Parser
/// an, und die Seite bereitet es vor und führt es aus (*prepare the script
/// element*, *execute the script element*); an jedem `iframe` legt sie sein
/// Fenster an; nach dem Dateiende kommt *the end*
/// ([`Scripts::finish_parsing`]). Den Agent gibt es erst, wenn ein
/// Skript laufen soll. Verlangt ein `meta` eine andere Kodierung, beginnt
/// alles neu, auch die Skripte, so wie der Standard das Dokument neu lädt.
fn parse_with_scripts(
    bytes: &[u8],
    url: &Url,
    fetch: &SharedFetch,
    budget: &Arc<Bytes>,
    scripting: Scripting,
) -> (Rc<RefCell<Document>>, Encoding, Option<Scripts>) {
    let options = Options {
        scripting: ScriptingMode::Normal,
        collect_errors: false,
    };
    // Der Parser hat seine eigene Grenze; was er anlegt, zählt nicht gegen
    // die für Skripte.
    let mut parser = DocumentParser::from_bytes(bytes, Encoding::Utf8, options);
    parser.limit_bytes(scripting.parser_bytes);
    parser.pause_at_connections();
    loop {
        let encoding = parser.encoding();
        let document = Rc::new(RefCell::new(Document::new()));
        crate::pattern::install(&mut document.borrow_mut());
        let mut scripts = ScriptsOnDemand::new(scripting, fetch, budget, &document, url, encoding);
        loop {
            let pause = parser.resume(&mut document.borrow_mut());
            match pause {
                Pause::Script(node) => {
                    // *tree construction*, „text“, `</script>`: erst die
                    // Mikroaufgaben, dann das Skript.
                    document.borrow_mut().perform_microtask_checkpoint();
                    prepare_reported_scripts(&mut scripts, &document);
                    let base = scripts.base();
                    let prepared = {
                        let mut document = document.borrow_mut();
                        // Der Parser der Seite baut das Dokument des
                        // obersten Fensters, nicht aber einen
                        // Template-Inhalt.
                        let scripting = document.node_document(node) == Some(document.root());
                        element::prepare(&mut document, node, &base, scripting)
                    };
                    if prepared == Prepared::Skip {
                        continue;
                    }
                    let Some(running) = scripts.get() else {
                        continue;
                    };
                    let top = running.top();
                    match running.run_parser_script(&top, parser, node, prepared, &base) {
                        Some(back) => parser = back,
                        // Die Bindings geben den Parser immer zurück; sonst
                        // endet das Dokument hier.
                        None => return finish_document(scripts, document, encoding),
                    }
                }
                Pause::ChangeEncoding(new) => {
                    parser =
                        DocumentParser::with_encoding(bytes, new, Confidence::Certain, options);
                    parser.limit_bytes(scripting.parser_bytes);
                    parser.pause_at_connections();
                    break;
                }
                // *create an element for a token* für Custom Elements, dann
                // *insert an element at the adjusted insertion location*:
                // Die *post-connection steps*, etwa das Fenster eines
                // `iframe` mit `load`, laufen gleich beim Einfügen, bevor
                // das Markup danach im Dokument steht. Definitionen gibt es
                // nur mit Agent.
                Pause::Connected => {
                    if parser.pending_custom_element().is_some() {
                        match scripts.get() {
                            Some(running) => running.create_parser_elements(&mut parser),
                            None => parser.place_custom_elements(&mut document.borrow_mut()),
                        }
                    }
                    prepare_reported_scripts(&mut scripts, &document);
                }
                Pause::Finished => return finish_document(scripts, document, encoding),
            }
        }
    }
}

/// Parst ein XML-Dokument mit Skripten wie [`parse_with_scripts`]: Der
/// XML-Parser hält an jedem HTML-`script` an (HTML, „Parsing XML
/// documents“, *XML scripting support enabled*) und an jedem `iframe`.
/// `document.write()` wirft in einem XML-Dokument, also leiht die Seite den
/// Parser nicht aus, und neu zu parsen gibt es nichts: Die Kodierung steht
/// vor dem ersten Element fest. Nach einem fatalen Fehler zeigt das
/// Dokument nur noch `parsererror` ([`show_parse_error`]).
fn parse_xml_with_scripts(
    bytes: &[u8],
    url: &Url,
    fetch: &SharedFetch,
    budget: &Arc<Bytes>,
    scripting: Scripting,
    content_type: ContentType,
) -> (Rc<RefCell<Document>>, Encoding, Option<Scripts>) {
    let mut parser = mb_xml::DocumentParser::new(bytes, &mb_xml::Options::default());
    parser.pause_at_scripts();
    parser.pause_at_connections();
    parser.limit_bytes(scripting.parser_bytes);
    let encoding = parser.encoding().unwrap_or(Encoding::Utf8);
    let document = Rc::new(RefCell::new(Document::new()));
    {
        let mut document = document.borrow_mut();
        let root = document.root();
        document.set_html_document(root, false);
        document.set_content_type(root, content_type);
        crate::pattern::install(&mut document);
    }
    let mut scripts = ScriptsOnDemand::new(scripting, fetch, budget, &document, url, encoding);
    loop {
        let pause = parser.resume(&mut document.borrow_mut());
        match pause {
            mb_xml::Pause::Script(node) => {
                // *when the element's end tag is subsequently parsed*: erst
                // die Mikroaufgaben, dann das Skript.
                document.borrow_mut().perform_microtask_checkpoint();
                prepare_reported_scripts(&mut scripts, &document);
                let base = scripts.base();
                let prepared = {
                    let mut document = document.borrow_mut();
                    let scripting = document.node_document(node) == Some(document.root());
                    element::prepare(&mut document, node, &base, scripting)
                };
                if prepared == Prepared::Skip {
                    continue;
                }
                let Some(running) = scripts.get() else {
                    continue;
                };
                let top = running.top();
                running.run_parser_script_steps(&top, node, prepared, &base);
            }
            mb_xml::Pause::Connected => prepare_reported_scripts(&mut scripts, &document),
            mb_xml::Pause::Finished => {
                if let Some(error) = parser.error() {
                    let mut document = document.borrow_mut();
                    let root = document.root();
                    show_parse_error(&mut document, root, &error);
                }
                return finish_document(scripts, document, encoding);
            }
        }
    }
}

/// Nach dem Dateiende: die letzten Mikroaufgaben des Dokuments, die
/// gemeldeten `script`, und *the end*, soweit es gleich geschieht.
fn finish_document(
    mut scripts: ScriptsOnDemand,
    document: Rc<RefCell<Document>>,
    encoding: Encoding,
) -> (Rc<RefCell<Document>>, Encoding, Option<Scripts>) {
    document.borrow_mut().perform_microtask_checkpoint();
    prepare_reported_scripts(&mut scripts, &document);
    // Handler des Fensters an `body` brauchen JavaScript, auch ohne `script`.
    if event_handlers::has_window_handlers(&document.borrow()) {
        scripts.get();
    }
    scripts.base();
    let mut scripts = scripts.into_inner();
    if let Some(scripts) = scripts.as_mut() {
        let top = scripts.top();
        scripts.finish_parsing(&top);
    }
    (document, encoding, scripts)
}

/// Bereitet die `script` vor und legt die Fenster der `iframe` an, die
/// das Dokument während des Parsens meldet, etwa Kopien in einem
/// `selectedcontent` oder Frames im Markup, nach den Upgrades und Rückrufen
/// der Custom Elements, die der Parser einfügte. Kann die Seite keine Skripte
/// ausführen, fallen sie weg; ohne Skripte sieht niemand die Fenster.
fn prepare_reported_scripts(scripts: &mut ScriptsOnDemand, document: &RefCell<Document>) {
    let waiting = {
        let document = document.borrow();
        document.has_post_connection()
            || document.has_removed_frames()
            || document.has_custom_element_events()
    };
    if !waiting {
        return;
    }
    match scripts.get() {
        Some(scripts) => scripts.run_post_connection(),
        None => {
            let mut document = document.borrow_mut();
            drop(document.take_post_connection());
            drop(document.take_removed_frames());
            drop(document.take_custom_element_events());
        }
    }
}

/// Der Typ eines geholten Dokuments, bis M3 MIME-Typen bringt: nach der
/// Endung des Pfads einer der XML-Typen, sonst keiner, und das Dokument ist
/// HTML. Die Endungen sind die, für die der Server der WPT diese Typen
/// schickt.
pub(crate) fn xml_content_type(url: &Url) -> Option<ContentType> {
    let pathname = url.pathname().to_ascii_lowercase();
    let has = |extension: &str| pathname.ends_with(extension);
    if has(".xml") {
        Some(ContentType::ApplicationXml)
    } else if has(".xhtml") || has(".xht") {
        Some(ContentType::ApplicationXhtmlXml)
    } else if has(".svg") {
        Some(ContentType::ImageSvgXml)
    } else {
        None
    }
}

/// Die Basis-URL des Dokuments, während der Parser oder Skripte es ändern.
/// Sie ändert sich nur, wenn ein `base` dazukommt oder, sobald es eins
/// gibt, wenn Knoten umziehen; nur dann sucht sie [`document_base`] im
/// ganzen Baum. So kostet ein `script` ohne `base` im Dokument nicht den
/// ganzen Baum, wie in den Browsern, die die Basis-URL auch nur beim
/// Einfügen eines `base` neu bestimmen.
#[derive(Clone, Debug)]
pub(crate) struct BaseTracker {
    url: Url,
    base: Url,
    /// Ob es schon ein HTML-`base` gab.
    seen: bool,
    /// Ob `base` neu zu bestimmen ist.
    dirty: bool,
}

impl BaseTracker {
    pub(crate) fn new(url: &Url) -> BaseTracker {
        BaseTracker {
            url: url.clone(),
            base: url.clone(),
            seen: false,
            dirty: false,
        }
    }

    /// Die neue URL des Dokuments; ohne `base` ist sie die Basis-URL.
    pub(crate) fn set_document_url(&mut self, url: &Url) {
        self.url = url.clone();
        if self.seen {
            self.dirty = true;
        } else {
            self.base = url.clone();
        }
    }

    /// Die URL, gegen die `base` auflöst und die ohne `base` gilt (*fallback
    /// base URL*).
    pub(crate) fn fallback(&self) -> &Url {
        &self.url
    }

    /// Die Basis-URL nach dem letzten Aufruf von [`BaseTracker::resolve`].
    pub(crate) fn current(&self) -> &Url {
        &self.base
    }

    /// Merkt sich eine Änderung aus dem Journal des Speichers: `inserted`,
    /// wenn ein HTML-`base` in das Dokument kam, `moved`, wenn Knoten
    /// irgendwo umzogen oder Attribute sich änderten. Das Zweite zählt erst,
    /// sobald es ein `base` gab.
    pub(crate) fn note_change(&mut self, inserted: bool, moved: bool) {
        if inserted {
            self.seen = true;
            self.dirty = true;
        } else if moved {
            self.dirty |= self.seen;
        }
    }

    /// Die Basis-URL des Dokuments `root` nach den gemerkten Änderungen.
    pub(crate) fn resolve(&mut self, document: &Document, root: NodeId) -> &Url {
        if self.dirty {
            self.base = document_base(document, root, &self.url);
            self.dirty = false;
        }
        &self.base
    }

    /// Die Basis-URL des Dokuments der Seite nach den Änderungen am
    /// Speicher seit dem letzten Aufruf, die das Journal nennt; nimmt die
    /// Einträge heraus. Nur solange es kein anderes Dokument mit Fenster
    /// gibt, also bevor Skripte laufen.
    pub(crate) fn base(&mut self, document: &mut Document) -> &Url {
        let root = document.root();
        for change in document.take_changes() {
            let (inserted, moved) = classify_change(document, change, root);
            self.note_change(inserted, moved);
        }
        self.resolve(document, root)
    }
}

/// Was eine Änderung aus dem Journal für die Basis-URL des Dokuments
/// `root` bedeutet: ob ein HTML-`base` hineinkam, und ob etwas umzog oder
/// Attribute sich änderten.
pub(crate) fn classify_change(document: &Document, change: Change, root: NodeId) -> (bool, bool) {
    match change {
        Change::Inserted(node) => (
            document
                .element(node)
                .is_some_and(|element| element.is_html("base"))
                && document.node_document(node) == Some(root),
            false,
        ),
        Change::Data(_) => (false, false),
        Change::Removed { .. } | Change::Attributes(_) => (false, true),
    }
}

/// Der Agent einer Seite, der erst entsteht, wenn ein Skript ihn braucht;
/// reicht der Heap dafür nicht, wird es nicht noch einmal versucht.
/// Module lädt der Agent mit derselben Funktion und aus demselben Budget
/// wie die Seite. Bis es ihn gibt, hält diese Hülle die Basis-URL auf dem
/// Stand, danach sein Host.
struct ScriptsOnDemand {
    scripting: Scripting,
    fetch: SharedFetch,
    budget: Arc<Bytes>,
    document: Rc<RefCell<Document>>,
    url: Url,
    encoding: Encoding,
    base: BaseTracker,
    scripts: Option<Option<Scripts>>,
}

impl ScriptsOnDemand {
    fn new(
        scripting: Scripting,
        fetch: &SharedFetch,
        budget: &Arc<Bytes>,
        document: &Rc<RefCell<Document>>,
        url: &Url,
        encoding: Encoding,
    ) -> ScriptsOnDemand {
        ScriptsOnDemand {
            scripting,
            fetch: Arc::clone(fetch),
            budget: Arc::clone(budget),
            document: Rc::clone(document),
            url: url.clone(),
            encoding,
            base: BaseTracker::new(url),
            scripts: None,
        }
    }

    /// Die Basis-URL des Dokuments jetzt.
    fn base(&mut self) -> Url {
        match &self.scripts {
            Some(Some(scripts)) => scripts.document_base(),
            _ => self.base.base(&mut self.document.borrow_mut()).clone(),
        }
    }

    /// Der Agent, beim ersten Mal neu.
    fn get(&mut self) -> Option<&mut Scripts> {
        if self.scripts.is_none() {
            self.base.base(&mut self.document.borrow_mut());
            let fetch = Arc::clone(&self.fetch);
            let budget = Arc::clone(&self.budget);
            let load: LoadFile = Box::new(move |url: &Url| budget.fetch(&fetch, url));
            let info = HostDocument {
                document: Rc::clone(&self.document),
                dom_limit: self.scripting.dom_bytes,
                parser_limit: self.scripting.parser_bytes,
                url: self.url.clone(),
                encoding: self.encoding,
                base: self.base.clone(),
            };
            self.scripts = Some(Scripts::new(self.scripting, load, info));
        }
        self.scripts.as_mut()?.as_mut()
    }

    fn into_inner(self) -> Option<Scripts> {
        self.scripts.flatten()
    }
}

fn device(viewport: Viewport, scripting: bool) -> Device {
    Device {
        viewport_width: viewport.width,
        viewport_height: viewport.height,
        device_pixel_ratio: viewport.device_pixel_ratio,
        system_color,
        scripting,
    }
}

/// Die Basis-URL des Dokuments `root`: `href` des ersten `<base>` mit
/// `href`, sonst `url`, die URL des Dokuments oder seine *fallback base URL*
/// (HTML, *document base URL*).
fn document_base(document: &Document, root: NodeId, url: &Url) -> Url {
    tree_order(document, root)
        .into_iter()
        .filter_map(|node| document.element(node))
        .find(|element| element.is_html("base") && element.attribute("href").is_some())
        .and_then(|element| element.attribute("href"))
        .and_then(|href| Url::parse(&href.to_string_lossy(), Some(url)).ok())
        .unwrap_or_else(|| url.clone())
}

fn decode_image(bytes: &[u8], remaining: u64) -> Option<Arc<Image>> {
    // Die Eingabe ist bereits bezahlt. GIF schreibt direkt in die
    // RGBA-Ausgabe; PNG braucht zusätzlich Zwischenpuffer und eine Kopie
    // der komprimierten Bilddaten. Feste Dekodertabellen zählen hier nicht.
    let image = if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        let max_pixels = MAX_IMAGE_PIXELS.min(remaining / 4);
        let gif = mb_image::gif::decode(bytes, max_pixels).ok()?;
        Image::new(gif.width(), gif.height(), gif.into_rgba8())
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        let left = remaining.saturating_sub(length(bytes));
        let max_pixels = MAX_IMAGE_PIXELS.min(left / mb_image::png::DECODE_BYTES_PER_PIXEL);
        let png = mb_image::png::decode(bytes, max_pixels).ok()?;
        Image::new(png.width(), png.height(), png.to_rgba8())
    } else {
        None
    };
    image.map(Arc::new)
}

/// Die Systemfarben eines hellen Farbschemas. Links, besuchte und aktive
/// Links haben die Farben, die der HTML Standard früher fest vorgab.
fn system_color(color: SystemColor) -> Rgba {
    let rgb = |red, green, blue| Rgba {
        red,
        green,
        blue,
        alpha: 255,
    };
    match color {
        SystemColor::Canvas
        | SystemColor::Field
        | SystemColor::HighlightText
        | SystemColor::SelectedItemText
        | SystemColor::AccentColorText => rgb(0xFF, 0xFF, 0xFF),
        SystemColor::ButtonFace => rgb(0xF0, 0xF0, 0xF0),
        SystemColor::ButtonBorder | SystemColor::GrayText => rgb(0x80, 0x80, 0x80),
        SystemColor::LinkText => rgb(0x00, 0x00, 0xEE),
        SystemColor::VisitedText => rgb(0x55, 0x1A, 0x8B),
        SystemColor::ActiveText => rgb(0xFF, 0x00, 0x00),
        SystemColor::Mark => rgb(0xFF, 0xFF, 0x00),
        SystemColor::AccentColor | SystemColor::Highlight | SystemColor::SelectedItem => {
            rgb(0x00, 0x66, 0xCC)
        }
        _ => rgb(0x00, 0x00, 0x00),
    }
}
