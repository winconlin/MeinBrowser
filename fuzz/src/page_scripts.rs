//! Eine Seite, die ihre Skripte auf der virtuellen Uhr ausführt und dann
//! gezeichnet wird: der HTML-Parser mit Skripten, die Bindings von `mb-web`
//! und die Ereignisschleife mit Tasks, Zeitgebern und Mikroaufgaben.
//!
//! Die Eingabe hat das Format des Ziels `page`: Teil 0 ist das Dokument
//! `0.html`, Teil `N` kommt für jede URL unter dem Ursprung, deren Pfad mit
//! `N` beginnt, für externe Skripte, Module, Stylesheets, Bilder und
//! Frames. Einen Frame mit einer XML-Endung, etwa `1.xhtml`, liest der
//! XML-Parser mit Skripten; eine Seite aus XML ohne Skripte prüft `page`.

use std::hint::black_box;

use super::{MAX_INPUT, MAX_PAGE_BYTES, MAX_RENDER_STEPS, ORIGIN, font_library, parts, resource};

/// Schritte je Task. Klein, damit eine endlose Schleife bald an die
/// nächste Task abgibt.
const TASK_STEPS: u64 = 50_000;
/// Schritte aller Tasks und Skripte einer Seite zusammen, mit
/// `mb_web::TASK_COST` je Task. Ohne diese Grenze hielte eine Kette von
/// Zeitgebern oder von Tasks zur selben Zeit die Seite ewig beschäftigt.
/// Gemessen am 3.12.2026 mit AddressSanitizer: Je nach Art der Schritte
/// dauern 500.000 bis zu 1,7 s, Zeitgeber mit Schleifen über Vergleiche am
/// längsten.
const PAGE_STEPS: u64 = 500_000;
/// Heap und Wachstum des Dokuments: viel mehr, als 4 KiB Eingabe für
/// beliebige Strukturen brauchen, und wenig genug für AddressSanitizer
/// unter der Grenze von 512 MiB für den ganzen Prozess.
const HEAP_BYTES: usize = 8 << 20;
const DOM_BYTES: u64 = 1 << 20;
/// Was der Parser anlegt, ebenso: So erreichen auch Eingaben, bei denen
/// wenige Zeichen viele Knoten anlegen, die Grenze des Parsers.
const PARSER_BYTES: u64 = 1 << 20;
/// So viele Millisekunden der virtuellen Uhr darf eine Seite laufen, wie
/// ein Test mit `long` im Läufer der WPT für das Dokument.
const TIME_LIMIT: f64 = 60_000.0;

const SCRIPTING: mb_web::Scripting = mb_web::Scripting {
    clock: mb_web::Clock::Virtual,
    task_steps: TASK_STEPS,
    page_steps: PAGE_STEPS,
    heap_bytes: HEAP_BYTES,
    dom_bytes: DOM_BYTES,
    parser_bytes: PARSER_BYTES,
};

/// Lädt Teil 0 als `0.html`; seine Skripte laufen, während der Parser
/// liest.
pub(super) fn load_page_with_scripts(data: &[u8]) -> mb_web::Page {
    let parts = parts(data);
    let url = mb_url::Url::parse(&format!("{ORIGIN}0.html"), None).expect("feste URL");
    mb_web::Page::load_with_scripts(
        url,
        Box::new(move |url: &mb_url::Url, limit| resource(&parts, url, limit)),
        MAX_PAGE_BYTES,
        SCRIPTING,
    )
    .expect("Dokument innerhalb der Bytes der Seite")
}

/// Führt die Tasks der Seite bis [`TIME_LIMIT`] aus. Die Quote der Seite
/// beendet jede Seite, und die virtuelle Uhr geht nur vorwärts.
pub(super) fn run_scripts(page: &mut mb_web::Page) {
    let start = page.clock_time();
    let next = page.run_until_idle(TIME_LIMIT);
    let now = page.clock_time();
    assert!(start.is_finite() && start <= now);
    if let Some(next) = next {
        assert!(next > TIME_LIMIT && next >= now);
    }
    let (reports, _) = page.script_reports();
    assert!(reports.len() <= mb_web::MAX_REPORTS);
}

/// Laden mit Skripten, die Ereignisschleife, dann Kaskade, Layout und
/// Zeichnen dessen, was die Skripte hinterlassen haben.
pub fn page_scripts(data: &[u8]) {
    if data.len() > MAX_INPUT {
        return;
    }
    let mut page = load_page_with_scripts(data);
    run_scripts(&mut page);
    let library = font_library();
    let fonts = mb_layout::Fonts::new(&library);
    let budget = mb_base::Budget::new(MAX_RENDER_STEPS);
    match page.render_within(&fonts, 800.0, 600.0, &budget) {
        Ok(scene) => {
            black_box(scene);
        }
        Err(error) => assert_eq!(error, mb_base::Exhausted::Steps),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mb_web::ReportKind;

    /// Der Seed `name` nach dem Lauf seiner Skripte.
    fn seed(name: &str) -> mb_web::Page {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("seeds/page-scripts")
            .join(name);
        let mut page = load_page_with_scripts(&std::fs::read(path).expect("Seed"));
        run_scripts(&mut page);
        page
    }

    fn kinds(page: &mb_web::Page) -> Vec<ReportKind> {
        let (reports, dropped) = page.script_reports();
        assert_eq!(dropped, 0);
        reports.iter().map(|report| report.kind).collect()
    }

    fn evaluate(page: &mut mb_web::Page, source: &str) -> String {
        page.evaluate(source).expect("Seite mit Skripten")
    }

    #[test]
    fn page_scripts_seeds_reach_the_event_loop() {
        // Ereignisse mit Einfangen, Mikroaufgaben, ein Zeitgeber und die
        // Ereignisse des Dokuments.
        let mut page = seed("dom");
        assert_eq!(kinds(&page), []);
        let text = "document.getElementById('d').firstChild.data + ' ' + document.title";
        assert_eq!(evaluate(&mut page, text), "body,ping,2 interactive");

        // Externe, `defer`- und `async`-Skripte und Module mit `await`.
        let mut page = seed("external");
        assert_eq!(
            evaluate(&mut page, "order.join()"),
            "eins,defer,interactive,modul,5,https://example.test/4.mjs,async"
        );

        // Die Quote der Seite beendet endlose Schleifen und Zeitgeber.
        // Danach läuft nur noch, was der Aufrufer auswertet.
        let mut page = seed("endless");
        let exhausted = kinds(&page);
        assert!(exhausted.len() > 2, "{exhausted:?}");
        assert!(exhausted.iter().all(|kind| *kind == ReportKind::Exhausted));
        let (reports, _) = page.script_reports();
        let last = reports.last().expect("Bericht");
        assert_eq!(last.message, "Arbeitsschritte der Seite verbraucht");
        assert_eq!(evaluate(&mut page, "n > 10"), "true");

        // Ausnahmen, ein fehlendes Skript und ein Syntaxfehler.
        let mut page = seed("errors");
        let mut expected = vec![ReportKind::Exception; 6];
        expected[1] = ReportKind::LoadFailed;
        assert_eq!(kinds(&page), expected);
        assert_eq!(evaluate(&mut page, "document.body.textContent"), "ok");

        // `document.write()` mit Skripten im Geschriebenen, einem externen,
        // das auf das äußere wartet, und `defer` und `async` daraus.
        let mut page = seed("write");
        assert_eq!(kinds(&page), []);
        assert_eq!(
            evaluate(&mut page, "log.join()"),
            "0,undefined,blockiert,number,defer,async"
        );
        let written = "[document.querySelector('td'), document.querySelector('i')]\
                       .map(function (e) { return e.textContent; }).join()";
        assert_eq!(evaluate(&mut page, written), "7,8");

        // `document.open()` und `close()` aus einem Zeitgeber zwischen
        // `DOMContentLoaded` und `load`: Ein blockierendes Skript läuft
        // gleich. Die Task für `load` des alten Dokuments stand schon an
        // und kommt trotzdem, `open` nimmt sie nicht zurück. Danach ein
        // `async`-Skript, das ins Leere schreibt, und `defer` vor dem neuen
        // `DOMContentLoaded`. Ein `write` nach dem Laden öffnet neu.
        let mut page = seed("open");
        assert_eq!(kinds(&page), []);
        assert_eq!(
            evaluate(&mut page, "log.join()"),
            "loading,0,blockiert,interactive,complete,async,defer,dcl,loading"
        );
        assert_eq!(evaluate(&mut page, "document.body.textContent"), "wieder");

        // Ereignishandler als Eigenschaften: `onerror` an `body` gehört dem
        // Fenster und fängt den Fehler mit *true*, *false* aus
        // `onunhandledrejection` die Ablehnung, `onclick` bricht ab und
        // behält seine Stelle vor dem späteren Listener.
        let mut page = seed("handlers");
        assert_eq!(kinds(&page), []);
        assert_eq!(
            evaluate(&mut page, "log.join()"),
            "fehler,x,interactive,complete,load,p,danach,danach,true"
        );

        // Handler aus Attributen: `onload` an `body` gehört dem Fenster und
        // sieht nur die globale Umgebung, `onclick` am `input` sieht
        // Element, Formular (seit Schritt 19d mit `elements`) und Dokument,
        // ein Rumpf, der sich nicht übersetzen lässt, meldet einen
        // SyntaxError und ist *null*; das gilt auch für `onerror="{"` am
        // `body`, das den ersten deshalb nicht fängt. Seit Schritt 20d-1
        // kommt `pageshow`, und dessen Handler `x` aus `document.write`
        // wirft einen ReferenceError: drei Berichte.
        let mut page = seed("attributes");
        assert_eq!(
            kinds(&page),
            [
                ReportKind::Exception,
                ReportKind::Exception,
                ReportKind::Exception
            ]
        );
        assert_eq!(
            evaluate(&mut page, "log.join()"),
            ",load,undefined,p,object,f,click"
        );

        // Die Schnittstellen der HTML-Elemente und spiegelnde Attribute:
        // Teile der URL an `a`, aufgezählte und begrenzte Zahlen, `hidden`
        // und `tabIndex`, `text` und `async` an einem eingefügten Skript,
        // Custom Elements, unbekannte Elemente und die Farben am Dokument.
        let mut page = seed("reflection");
        assert_eq!(kinds(&page), []);
        assert_eq!(
            evaluate(&mut page, "log.join()"),
            "true,tu,/x,#h,http://example.test:8/x?q#h,range,3,IndexSizeError,1000,\
             until-found,2,rtl,lief,true,HTMLElement,HTMLUnknownElement,red"
        );

        // Attr und NamedNodeMap, DOMTokenList, dataset und die Sammlungen
        // des Dokuments (Schritt 19b).
        let mut page = seed("tokens");
        assert_eq!(kinds(&page), []);
        assert_eq!(
            evaluate(&mut page, "log.join()"),
            "z c,2,true,SyntaxError,2,neuWert,5,los,true,36,1,true,true,1"
        );

        // innerHTML und insertAdjacentHTML ohne Skripte, click() mit
        // Aktivierung, Fokus, createEvent und ein Sprung zum Fragment
        // (Schritt 19c).
        let mut page = seed("interaction");
        assert_eq!(kinds(&page), []);
        assert_eq!(
            evaluate(&mut page, "log.join()"),
            "2,1,<span>s</span><b>x</b><i>i</i>,change,true,false,b,change,false,false,a,3,#z"
        );

        // Formulare: `elements` mit RadioNodeList, beim Parsen gewinnt das
        // letzte gewählte Radio, Werte und `setRangeText`, eine neue
        // gewählte Option, `requestSubmit` mit `submitter`, `reset` und
        // `meter`; das Ereignis `select` kommt in einer eigenen Task
        // (Schritt 19d).
        let mut page = seed("forms");
        assert_eq!(kinds(&page), []);
        assert_eq!(
            evaluate(&mut page, "log.join()"),
            "7,2,true,y,HXlo,1,2,0,3,b,reset,a,z,o,y,2,select"
        );

        // Eingefügte Skripte und Module; die Kopie eines gelaufenen
        // Skripts läuft nicht noch einmal.
        let mut page = seed("inserted");
        assert_eq!(kinds(&page), []);
        let globals = "[window.eingefuegt, window.modul, window.kopie].join()";
        assert_eq!(
            evaluate(&mut page, globals),
            "1,https://example.test/0.html,"
        );

        // Mehrere Dokumente: Einfügen übernimmt samt `Attr`, Template-Inhalte
        // ziehen mit, im Dokument ohne Browsing-Kontext laufen weder
        // Skript noch Handler, `importNode`, `adoptNode` und die Kopie des
        // Dokuments (Schritt 20a).
        let mut page = seed("documents");
        assert_eq!(kinds(&page), []);
        assert_eq!(
            evaluate(&mut page, "log.join()"),
            "true,true,true,Neu,image/svg+xml,application/xml,true"
        );
        assert_eq!(
            evaluate(
                &mut page,
                "document.body.lastChild.firstChild.ownerDocument === document"
            ),
            "true"
        );

        // DOMParser und XMLSerializer, Markup in einem XML-Dokument und die
        // Suche nach Namensräumen; das Skript aus dem HTML läuft nicht.
        let mut page = seed("dom-parsing");
        assert_eq!(kinds(&page), []);
        let root = "<q:r xmlns:q=\"urn:q\" xmlns=\"urn:d\"><q:t/><u/><v/></q:r>";
        assert_eq!(
            evaluate(&mut page, "log.join()"),
            format!("{root},{root},parsererror,q,urn:d,true,SyntaxError")
        );

        // Benannte Elemente am `window` und ihr Objekt der benannten
        // Eigenschaften; Zuweisen legt eine eigene Eigenschaft an
        // (Schritt 20b).
        let mut page = seed("window-names");
        assert_eq!(kinds(&page), []);
        assert_eq!(
            evaluate(&mut page, "log.join()"),
            "a,2,undefined,[object WindowProperties],true,false,false,true,1,form,undefined,true,true"
        );

        // Frames mit eigenem Fenster und Realm, ein Frame im Frame, ein
        // Skript dort, dessen Zeitgeber mit dem Frame endet, und ein neues
        // Fenster mit `load` beim Wiedereinfügen (Schritt 20c).
        let mut page = seed("frames");
        assert_eq!(kinds(&page), []);
        assert_eq!(
            evaluate(&mut page, "log.join()"),
            "true,true,1,1,true,true,message,true,,,,load,true,0"
        );

        // Frames, die Dokumente laden: eine Datei mit Importmap, Modul und
        // `document.write`, ein `srcdoc`, `window.name`, eine Ablehnung am
        // Fenster des Frames, `document.open` mit der URL der Seite und
        // ein neues `Window` nach `src` (Schritt 20c-2).
        let mut page = seed("frame-documents");
        assert_eq!(kinds(&page), []);
        assert_eq!(
            evaluate(&mut page, "log.join()"),
            "about:srcdoc,CSS1Compat,load,Eins,a,modul,s,true,true,abgelehnt,1,load,Drei"
        );

        // Nachrichten zwischen Fenstern: ein übertragener ArrayBuffer hin
        // und zurück, `origin` und `source`, `structuredClone`, Fehler und
        // eine Nachricht an eine andere Herkunft, die nicht ankommt
        // (Schritt 20c-3).
        let mut page = seed("post-message");
        assert_eq!(kinds(&page), []);
        assert_eq!(
            evaluate(&mut page, "log.join()"),
            "RangeError,SyntaxError,DataCloneError,true,0,0,7,https://example.test,true,2"
        );

        // Navigation: `pushState` in einem Frame, ein Link mit `target`,
        // `onbeforeunload` mit Rückgabe, `pagehide` mit `document.open`,
        // das nichts tut, `replaceState` im neuen Dokument und eine
        // `javascript:`-URL, die ein Dokument ergibt (Schritt 20d-1).
        let mut page = seed("navigation");
        assert_eq!(kinds(&page), []);
        assert_eq!(
            evaluate(&mut page, "log.join()"),
            "load,Eins,2,1,#a,true,x,j,pagehide,false,?q,3,load,Zwei"
        );

        // Formulare, die absenden: GET mit `accept-charset`, `_charset_`,
        // `dirname` und einem Zeichen, das windows-1252 nicht hat, POST
        // nach `formenctype` der Schaltfläche in einen Frame, eine
        // `javascript:`-URL aus `requestSubmit()` und `mailto:`, das das
        // oberste Fenster dem Einbetter meldet (Schritt 20d-2a).
        let mut page = seed("form-submission");
        assert_eq!(kinds(&page), [ReportKind::Unsupported]);
        assert_eq!(
            evaluate(&mut page, "log.join()"),
            "f,,g,,s,js,f,?t=%E4+%80%26%239731%3B&ta=x%0D%0Ay&d=rtl&c=on&s=p\
             &_charset_=windows-1252&file=,g,Zwei"
        );
        assert_eq!(
            page.requested_navigation().map(|url| url.href()),
            Some("mailto:x@example.test?body=n=a%20b%0D%0A".to_owned())
        );
        assert!(page.requested_body().is_none());

        // Blob, File und FormData: Teile aus Text, Puffer und Blob, ein
        // Ausschnitt mit `text()`, Einträge mit Dateinamen, ein Iterator und
        // das Ereignis `formdata`, dessen Eintrag mitgeht (Schritt 20d-2b).
        let mut page = seed("form-data");
        assert_eq!(kinds(&page), []);
        assert_eq!(
            evaluate(&mut page, "log.join()"),
            "f,,4,text/x,2,x+y,w.txt,[object FormData Iterator],0,3,bCd,0,f,?n=1&up=&h=i"
        );

        // URL und URLSearchParams: eine relative URL zu einer Basis mit
        // Benutzer, Port und Host aus IDNA, Setter, die die Suchparameter
        // nachführen, eine Liste aus einem Record und aus Paaren, die
        // statischen Methoden und die URI-Funktionen der Engine mit
        // `URIError` (Schritt 21a).
        let mut page = seed("url");
        assert_eq!(kinds(&page), []);
        assert_eq!(
            evaluate(&mut page, "log.join()"),
            "https://user:pw@xn--h-bga.example:8443/a%20b?x=1&y=%C3%A4#f,\
             https://xn--h-bga.example:8443,xn--h-bga.example:8443,/a%20b,\u{e4},\
             https://user:pw@other/n?k=v&k=w&z=1+2,xy,xz,1,a=3,false,,\
             %C3%A4%20%26,A%2F,URIError,TypeError"
        );

        // TextEncoder und TextDecoder: UTF-8 mit einem einzelnen Surrogat,
        // `encodeInto` in einen zu kleinen Puffer, ein Zeichen über zwei
        // Stücke, ISO-2022-JP Byte für Byte mit Escape-Folgen, eine
        // Byte-Order-Mark in UTF-16BE und die Fehler (Schritt 21b).
        let mut page = seed("encoding");
        assert_eq!(kinds(&page), []);
        assert_eq!(
            evaluate(&mut page, "log.join()"),
            "utf-8,13,2,4,a\u{e4},\u{20ac}\u{1f600}\u{fffd},,,,,\u{3042},,,,,A,\u{3042},\
             TypeError,RangeError"
        );

        // Prüfung von Formularen: jeder Zustand an seinem Element, ein
        // Muster, das zurückverfolgt, eine eigene Meldung,
        // `invalid` in Baumreihenfolge vor dem Absenden, `novalidate` und
        // die Pseudoklassen in Stilen und Selektoren (Schritt 21c).
        let mut page = seed("validation");
        assert_eq!(kinds(&page), []);
        assert_eq!(
            evaluate(&mut page, "log.join()"),
            "m-valueMissing,e-typeMismatch,p-patternMismatch,n-stepMismatch,\
             w-rangeUnderflow,t-rangeUnderflow/rangeOverflow,s-valueMissing,nein,true,\
             i:m,i:e,i:p,i:n,i:w,i:t,i:s,i:,false,9,true,\
             i:m,i:e,i:p,i:n,i:w,i:t,i:s,i:,submit,false,6"
        );

        // Zahlen und Daten an `input`: `valueAsNumber` und `valueAsDate`
        // je Typ, Schritte mit dezimalem Runden und über die Grenze des
        // Jahres, Zahlen am Rand der Zeiten eines Date-Objekts und die
        // Fehler (Schritt 21c-2).
        let mut page = seed("value-as");
        assert_eq!(kinds(&page), []);
        assert_eq!(
            evaluate(&mut page, "log.join()"),
            "1.2,1798675200000,683,2026-12-28T00:00:00.000Z,,\
             0.9,2027-01-01,2028-01,2027-W01,00:00,\
             10:54:10.944,275760-09-13T00:00,,2020-02,\
             InvalidStateError,TypeError,TypeError"
        );

        // Shadow Trees: Ereignisse über die Grenze, Fokus mit
        // `delegatesFocus`, `:host`, Kopien mit `clonable` und ein Skript im
        // Shadow Tree ohne `currentScript` (Schritt 22a).
        let mut page = seed("shadow-trees");
        assert_eq!(kinds(&page), []);
        assert_eq!(
            evaluate(&mut page, "log.join()"),
            "h,8,h,a,d,false,p,true,40,,,body,NotSupportedError"
        );

        // Slots: Zuordnung nach Namen mit Ersatzinhalt und verschachteltem
        // Slot, `slot` und `name` ändern sich, `assign()`, der Pfad durch
        // einen Slot und `slotchange` als Mikroaufgabe vor dem nächsten
        // Skript; den Slot im geschlossenen Baum sieht der Listener nicht
        // (Schritt 22b).
        let mut page = seed("slots");
        assert_eq!(kinds(&page), []);
        assert_eq!(
            evaluate(&mut page, "log.join()"),
            "2,0,true,2,2,8,0,c:d,c:s,next"
        );

        // Deklarative Shadow Roots aus dem Parser, `getHTML()` mit
        // `serializableShadowRoots` und `shadowRoots`, `setHTMLUnsafe()`
        // mit `runScripts` und mit `clonable`, `Document.parseHTMLUnsafe()`
        // und `attachShadow()` mit anderem Modus (Schritt 22b).
        let mut page = seed("declarative-shadow");
        assert_eq!(kinds(&page), []);
        assert_eq!(
            evaluate(&mut page, "log.join()"),
            "manual,<template shadowrootmode=\"open\" shadowrootserializable=\"\" \
             shadowrootslotassignment=\"manual\"><slot></slot><p></p></template><b>l</b>,\
             <slot></slot><p></p>,7,2,s,<u>s</u>,p,\
             <div><template shadowrootmode=\"open\">p</template></div>,NotSupportedError"
        );

        // Custom Elements: Upgrade eines Elements aus dem Parser mit
        // `attributeChangedCallback` und `connectedCallback`, ein
        // angepasstes `p`, `createElement()` synchron und mit einem
        // Konstruktor, der wirft, eine Kopie, die Fehler von `define()`,
        // `upgrade()` und `whenDefined()` als Mikroaufgabe (Schritt 22c-1).
        let mut page = seed("custom-elements");
        assert_eq!(kinds(&page), []);
        assert_eq!(
            evaluate(&mut page, "log.join()"),
            "A a,ac title t,c a,true,P,A ,false,x-a,error TypeError,HTMLUnknownElement,false,\
             A a,ac title t,true,TypeError,NotSupportedError,SyntaxError,U,when true"
        );

        // Rückrufe: Upgrade an der Parser-Pause, `attributeChangedCallback`
        // aus Reflexion, `removeAttribute()`, `setAttributeNS()` und
        // `classList`, Wechsel in ein Dokument ohne Fenster und zurück mit
        // `disconnectedCallback`, `adoptedCallback` und `connectedCallback`,
        // `is` aus dem XML-Parser über `importNode()` (Schritt 22c-2a).
        let mut page = seed("custom-element-callbacks");
        assert_eq!(kinds(&page), []);
        assert_eq!(
            evaluate(&mut page, "log.join()"),
            "ac title null t null,c p true,ac title t u null,ac title u null null,\
             ac lang null de urn:x,ac class null q null,d p,a p true false,c p false,\
             d p,a p false true,c p true,d p,q p"
        );

        // Der Parser legt Custom Elements synchron an: Konstruktor vor den
        // Attributen, `document.write()` wirft darin, auch im
        // Geschriebenen; neu angelegte Formatierungselemente, ein
        // Konstruktor, der wirft, Pflegeeltern in `table` und ein
        // angepasstes `input` im Formular (Schritt 22c-2b).
        let mut page = seed("custom-element-parser");
        assert_eq!(kinds(&page), []);
        assert_eq!(
            evaluate(&mut page, "log.join()"),
            "A 0,InvalidStateError,ac w,c w 0,A 0,InvalidStateError,ac p,c p 0,B 0,B 0,\
             error TypeError,A 0,InvalidStateError,ac t,c t 0,I,HTMLUnknownElement,table,true,2,0"
        );

        // `ElementInternals` aus dem Konstruktor beim Parsen: der
        // deklarative geschlossene Shadow Root, `states` mit `:state()`,
        // ARIA-Text und Element-Referenzen ohne den eigenen Shadow Tree;
        // *disable shadow* lässt das `template` stehen, *disable
        // internals* und ein zweites `attachInternals()` werfen (Schritt
        // 22d-1).
        let mut page = seed("element-internals");
        assert_eq!(kinds(&page), []);
        assert_eq!(
            evaluate(&mut page, "log.join()"),
            "closed,true,1,false,--x,tab,1,true,true,,template,NotSupportedError,\
             NotSupportedError,0"
        );

        // Formularzugeordnete Custom Elements: Besitzer beim Parsen,
        // `setFormValue()` in `FormData`, `form`, `labels`, Abschalten über
        // das `fieldset`, `reset()`, Entfernen und Einträge aus einem
        // `FormData` (Schritt 22d-2a).
        let mut page = seed("form-associated");
        assert_eq!(kinds(&page), []);
        assert_eq!(
            evaluate(&mut page, "log.join()"),
            "a:f,w,true,1,2,d:true,true,false,d:false,r,a:null,null,a:f,x"
        );

        // Die Gültigkeit formularzugeordneter Custom Elements:
        // `setValidity()` mit Anker, `checkValidity()` am Element und am
        // Formular, `:invalid`, `readonly` und die Schaltfläche, die erst
        // ohne Fehler absendet (Schritt 22d-2b).
        let mut page = seed("form-validity");
        assert_eq!(kinds(&page), []);
        assert_eq!(
            evaluate(&mut page, "log.join()"),
            "true,true,i,i,true,\"m\\n\",false,false,true,true,i,false,true,true,s"
        );

        // XML-Dokumente in Frames: Skripte in XHTML mit Entität,
        // `document.write`, externem `<script/>`, einem `iframe` davor und
        // einem Skript, das das offene `body` herausnimmt; ein kaputtes
        // XML zeigt `parsererror`, SVG-Skripte laufen nicht (Schritt 21d).
        let mut page = seed("xml-documents");
        assert_eq!(kinds(&page), []);
        assert_eq!(
            evaluate(&mut page, "log.join()"),
            "Entit\u{e4}t,InvalidStateError,extern,3,true,load,application/xhtml+xml,\
             parsererror,image/svg+xml,0"
        );
    }
}
