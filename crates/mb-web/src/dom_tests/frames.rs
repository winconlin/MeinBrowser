//! Fenster und Frames (Schritt 20c): `WindowProxy`, ein Realm je Frame,
//! `about:blank` in `iframe`, die Verweise zwischen den Fenstern und das
//! Ende eines Frames.

use super::{VIRTUAL, check, eval, load_files, loaded, log, report, reports};
use crate::ReportKind;
use crate::script::windows::{MAX_FRAME_DEPTH, MAX_FRAMES};

#[test]
fn the_window_is_seen_through_its_proxy() {
    let mut page = loaded("<!DOCTYPE html><script>var self_ = this;</script>");
    check(
        &mut page,
        &[
            ("self_ === window && globalThis === window", "true"),
            (
                "window === self && window === frames && window === top",
                "true",
            ),
            (
                "window === parent && document.defaultView === window",
                "true",
            ),
            ("(function () { return this; })() === window", "true"),
            ("(0, eval)('this') === window", "true"),
            ("length + ',' + frameElement + ',' + opener", "0,null,null"),
            (
                "window instanceof Window && Object.getPrototypeOf(window) === Window.prototype",
                "true",
            ),
            (
                "var e = new Event('x'); var seen; addEventListener('x', function (ev) {\
                 seen = [this === window, ev.target === window, ev.currentTarget === window]; });\
                 dispatchEvent(e); seen.join()",
                "true,true,true",
            ),
            (
                "var t; setTimeout(function () { t = this === window; }, 0); 'ok'",
                "ok",
            ),
            // Ein WindowProxy lässt sich nicht einfrieren und nimmt keine
            // Indizes.
            ("Object.isExtensible(window)", "true"),
            ("Reflect.preventExtensions(window)", "false"),
            (
                "try { Object.preventExtensions(window); 'nein' } catch (e) { e.name }",
                "TypeError",
            ),
            ("Reflect.defineProperty(window, '0', { value: 1 })", "false"),
            ("window[0] = 1; window[0]", "undefined"),
            ("Reflect.setPrototypeOf(window, null)", "false"),
            (
                "try { class C { #x = 1; constructor(o) { return o; } }\
                 class D extends C { #y; constructor() { super(window); } } new D(); 'nein' }\
                 catch (e) { e.name }",
                "TypeError",
            ),
        ],
    );
    page.run_until_idle(f64::INFINITY);
    check(&mut page, &[("t", "true")]);
    assert!(reports(&page).is_empty());
}

#[test]
fn an_iframe_gets_a_window_with_about_blank() {
    let mut page = loaded(
        "<!DOCTYPE html><body><script>var log = [];</script>\
         <iframe id=f onload=\"log.push('load')\"></iframe>\
         <script>var f = document.getElementById('f'); var w = f.contentWindow;\
         var d = f.contentDocument; log.push('script');</script>",
    );
    check(
        &mut page,
        &[
            ("log.join()", "load,script"),
            ("w !== window && w === frames[0] && w === window[0]", "true"),
            ("length + ',' + frames.length + ',' + w.length", "1,1,0"),
            ("d === w.document && d !== document", "true"),
            (
                "d.URL + ',' + d.compatMode + ',' + d.readyState",
                "about:blank,BackCompat,complete",
            ),
            (
                "d.documentElement.outerHTML",
                "<html><head></head><body></body></html>",
            ),
            ("d.doctype", "null"),
            ("d.characterSet + ',' + d.contentType", "UTF-8,text/html"),
            ("w.parent === window && w.top === window", "true"),
            ("w.frameElement === f && frameElement === null", "true"),
            (
                "d.defaultView === w && w.window === w && w.self === w",
                "true",
            ),
            ("Object.keys(window).indexOf('0')", "0"),
            (
                "Object.getOwnPropertyDescriptor(window, 0).value === w",
                "true",
            ),
            (
                "JSON.stringify(Object.getOwnPropertyDescriptor(window, 0), ['writable', 'enumerable', 'configurable'])",
                "{\"writable\":false,\"enumerable\":true,\"configurable\":true}",
            ),
            ("'0' in window && !('1' in window)", "true"),
            ("delete window[0]", "false"),
            ("delete window[1]", "true"),
            // Jeder Frame hat seinen eigenen Realm.
            ("w.Object !== Object && w.Window !== Window", "true"),
            ("w instanceof w.Window && !(w instanceof Window)", "true"),
            (
                "d instanceof w.Document && !(d instanceof Document)",
                "true",
            ),
            ("d.body instanceof w.HTMLBodyElement", "true"),
            (
                "d.createElement('p') instanceof w.HTMLParagraphElement",
                "true",
            ),
            ("w.eval('this') === w && w.eval('globalThis') === w", "true"),
            ("w.Function('return this')() === w", "true"),
            (
                "w.document.location.href + ',' + w.location.href",
                "about:blank,about:blank",
            ),
            ("w.location !== location", "true"),
        ],
    );
    assert!(reports(&page).is_empty());
}

#[test]
fn nodes_keep_their_realm_when_they_move() {
    let mut page = loaded(
        "<!DOCTYPE html><body><iframe></iframe><script>var w = frames[0]; var d = w.document;\
         var p = d.createElement('p'); var q = document.createElement('q');</script>",
    );
    check(
        &mut page,
        &[
            (
                "document.body.appendChild(p); p instanceof w.HTMLParagraphElement",
                "true",
            ),
            ("p.ownerDocument === document", "true"),
            (
                "d.body.appendChild(q); q instanceof HTMLQuoteElement",
                "true",
            ),
            // Ein neuer Knoten entsteht im Realm seines Dokuments.
            (
                "d.adoptNode(document.createElement('b')) instanceof HTMLElement",
                "true",
            ),
            (
                "d.body.innerHTML = '<i>x</i>'; d.body.firstChild instanceof w.HTMLElement",
                "true",
            ),
            ("d.querySelectorAll('i') instanceof w.NodeList", "true"),
            ("d.body.childNodes instanceof w.NodeList", "true"),
            (
                "d.implementation.createHTMLDocument('') instanceof w.Document",
                "true",
            ),
            (
                "new w.DOMParser().parseFromString('<p>', 'text/html') instanceof w.Document",
                "true",
            ),
            ("d.createEvent('Event') instanceof w.Event", "true"),
        ],
    );
    assert!(reports(&page).is_empty());
}

#[test]
fn frames_are_listed_in_tree_order() {
    let mut page = loaded(
        "<!DOCTYPE html><body><div id=a></div><script>var log = [];\
         var one = document.createElement('iframe'); one.name = 'eins';\
         var two = document.createElement('iframe');\
         document.body.appendChild(one); a.appendChild(two);</script>",
    );
    check(
        &mut page,
        &[
            ("length", "2"),
            (
                "frames[0] === two.contentWindow && frames[1] === one.contentWindow",
                "true",
            ),
            ("Object.keys(window).slice(0, 2).join()", "0,1"),
            // Ein Frame im Frame zählt nur dort.
            (
                "var inner = two.contentDocument.createElement('iframe');\
                 two.contentDocument.body.appendChild(inner);\
                 [length, frames[0].length].join()",
                "2,1",
            ),
            ("frames[0][0] === inner.contentWindow", "true"),
            ("inner.contentWindow.parent === two.contentWindow", "true"),
            ("inner.contentWindow.top === window", "true"),
            ("inner.contentWindow.frameElement === inner", "true"),
        ],
    );
    assert!(reports(&page).is_empty());
}

#[test]
fn a_removed_frame_loses_its_browsing_context() {
    let mut page = loaded(
        "<!DOCTYPE html><body><iframe></iframe><script>var log = [];\
         var f = document.querySelector('iframe'); var w = f.contentWindow;\
         var d = w.document;\
         var inner = d.createElement('iframe'); d.body.appendChild(inner);\
         var iw = inner.contentWindow;</script>",
    );
    check(
        &mut page,
        &[
            (
                "w.setTimeout(function () { log.push('timer'); }, 0); f.remove();\
                 [f.contentWindow, f.contentDocument, length].join()",
                ",,0",
            ),
            (
                "w.parent + ',' + w.top + ',' + w.frameElement",
                "null,null,null",
            ),
            ("w.document === d && w.window === w", "true"),
            ("d.defaultView", "null"),
            ("iw.parent + ',' + inner.contentWindow", "null,null"),
            // Wieder eingefügt bekommt es ein neues Fenster.
            (
                "document.body.appendChild(f); f.contentWindow !== w",
                "true",
            ),
            (
                "f.contentDocument !== d && frames[0] === f.contentWindow",
                "true",
            ),
        ],
    );
    page.run_until_idle(f64::INFINITY);
    assert_eq!(log(&mut page), "");
    assert!(reports(&page).is_empty());
}

#[test]
fn load_fires_at_once_only_for_about_blank() {
    let mut page = loaded(
        "<!DOCTYPE html><body><script>var log = [];\
         function add(src, srcdoc) { var f = document.createElement('iframe');\
         if (src !== null) f.setAttribute('src', src);\
         if (srcdoc !== null) f.setAttribute('srcdoc', srcdoc);\
         f.onload = function () { log.push(src + '|' + srcdoc); };\
         document.body.appendChild(f); return f; }\
         add(null, null); add('', null); add('about:blank', null); add('about:blank?x#y', null);\
         add('ABOUT:BLANK', null); add('about:srcdoc', null); add('b.html', null);\
         add(null, '<p>'); var early = log.join();</script>",
    );
    // `ABOUT:BLANK` hat den Pfad `BLANK` und ist damit nicht
    // `about:blank`: Der Frame navigiert, wie zu `about:srcdoc` als `src`
    // und zu einer Datei, die fehlt, und zeigt ein leeres Dokument. Ihr
    // `load` kommt erst danach, ebenso das des Frames mit `srcdoc`.
    check(
        &mut page,
        &[(
            "early",
            "null|null,|null,about:blank|null,about:blank?x#y|null",
        )],
    );
    assert_eq!(
        log(&mut page),
        "null|null,|null,about:blank|null,about:blank?x#y|null,ABOUT:BLANK|null,\
         about:srcdoc|null,b.html|null,null|<p>"
    );
    // Ein `iframe` außerhalb eines Dokuments oder in einem ohne
    // Browsing-Kontext bekommt kein Fenster.
    check(
        &mut page,
        &[
            ("document.createElement('iframe').contentWindow", "null"),
            (
                "var x = document.implementation.createHTMLDocument('');\
                 var g = x.createElement('iframe'); x.body.appendChild(g); g.contentWindow",
                "null",
            ),
            ("frames.length", "8"),
        ],
    );
    let failed: Vec<String> = reports(&page)
        .into_iter()
        .map(|report| format!("{:?} {}", report.kind, report.message))
        .collect();
    assert_eq!(
        failed,
        [
            "LoadFailed Dokument nicht geladen: about:BLANK",
            "LoadFailed Dokument nicht geladen: about:srcdoc",
            "LoadFailed Dokument nicht geladen: file:///t/b.html",
        ]
    );
}

#[test]
fn scripts_run_in_the_frame_realm() {
    let mut page = loaded(
        "<!DOCTYPE html><body><iframe></iframe><script>var log = [];\
         var w = frames[0]; var d = w.document;\
         var s = d.createElement('script'); s.textContent = 'var mine = this; var x = 7;';\
         d.body.appendChild(s);</script>",
    );
    check(
        &mut page,
        &[
            ("w.x + ',' + typeof x", "7,undefined"),
            ("w.mine === w", "true"),
            ("w.eval('document') === d", "true"),
            (
                "var s2 = d.createElement('script'); s2.textContent = 'var cs = document.currentScript;';\
                 d.body.appendChild(s2); w.cs === s2",
                "true",
            ),
            (
                "w.eval('var caught; addEventListener(\"error\", function (e) { caught = e.message; });');\
                 var s3 = d.createElement('script'); s3.textContent = 'throw new Error(\"innen\")';\
                 d.body.appendChild(s3); w.caught",
                "Error: innen",
            ),
            (
                "var hit = 0; w.addEventListener('message', function () { hit++; });\
                 w.dispatchEvent(new w.Event('message')); hit",
                "1",
            ),
        ],
    );
    assert_eq!(
        reports(&page),
        [report(ReportKind::Exception, "Error: innen")]
    );
}

#[test]
fn frame_documents_are_written() {
    let mut page = loaded(
        "<!DOCTYPE html><body><iframe></iframe><script>var log = [];\
         var f = document.querySelector('iframe'), w = frames[0], d = w.document;\
         f.onload = function () { log.push('iframe ' + d.readyState); };\
         d.onreadystatechange = function () { log.push(d.readyState); };\
         d.open(); d.write('<p>x</p><script>parent.log.push(this === parent.w);<\\/script>');\
         log.push('written'); d.close(); log.push('closed');</script>",
    );
    check(
        &mut page,
        &[(
            "d.body.innerHTML",
            "<p>x</p><script>parent.log.push(this === parent.w);</script>",
        )],
    );
    // `open` lässt alle Listener fallen, auch die am Dokument.
    assert_eq!(log(&mut page), "true,written,closed,iframe complete");
    assert!(reports(&page).is_empty());
}

#[test]
fn frames_have_limits() {
    let mut page = loaded(
        "<!DOCTYPE html><body><script>var w = window, depth = 0;\
         for (var i = 0; i < 20; i++) { var f = w.document.createElement('iframe');\
         w.document.body.appendChild(f); if (!f.contentWindow) break;\
         w = f.contentWindow; depth++; }</script>",
    );
    check(&mut page, &[("depth", &MAX_FRAME_DEPTH.to_string())]);
    assert!(reports(&page).is_empty());
    let mut page = loaded(&format!(
        "<!DOCTYPE html><body><script>var made = 0;\
         for (var i = 0; i < {}; i++) {{ var f = document.createElement('iframe');\
         document.body.appendChild(f); if (f.contentWindow) made++; f.remove(); }}</script>",
        MAX_FRAMES + 5
    ));
    // Das oberste Fenster zählt mit, und entfernte Frames zählen weiter.
    check(&mut page, &[("made", &(MAX_FRAMES - 1).to_string())]);
    assert!(reports(&page).is_empty());
}

#[test]
fn frames_are_named_on_the_window() {
    let mut page = loaded(
        "<!DOCTYPE html><body><img name=c><iframe name=c id=one></iframe>\
         <iframe name=c></iframe><iframe id=two></iframe><script>\
         var frames2 = document.querySelectorAll('iframe');</script>",
    );
    check(
        &mut page,
        &[
            ("window.c === frames2[0].contentWindow", "true"),
            ("window.two === frames2[2]", "true"),
            (
                "frames2[2].name = 'd'; window.d === frames2[2].contentWindow",
                "true",
            ),
            (
                "frames2[0].remove(); window.c === frames2[1].contentWindow",
                "true",
            ),
            (
                "frames2[1].removeAttribute('name'); window.c === document.images[0]",
                "true",
            ),
            (
                "var i = document.createElement('iframe'); i.name = 'a\\0b';\
                 document.body.appendChild(i);\
                 [window['a\\0b'] === i.contentWindow, window.a, window.ab].join()",
                "true,,",
            ),
            (
                "frames[0].document.body.innerHTML = '<iframe name=inner></iframe>'; typeof inner",
                "undefined",
            ),
            ("frames[0].inner === frames[0][0]", "true"),
        ],
    );
    assert!(reports(&page).is_empty());
}

#[test]
fn scripts_moved_before_they_run_do_not_run() {
    let page_source = "<!DOCTYPE html><body><iframe></iframe><script>var log = [];\
         var d = frames[0].document;\
         var a = document.createElement('script'); a.src = 's.js'; document.body.appendChild(a);\
         d.body.appendChild(a);\
         var b = d.createElement('script'); b.src = 's.js'; d.body.appendChild(b);\
         document.body.appendChild(b);\
         var c = document.createElement('script'); c.src = 's.js'; document.body.appendChild(c);\
         document.body.appendChild(c);</script>\
         <script defer src=s.js></script><script>\
         d.body.appendChild(document.querySelector('script[defer]'));</script>";
    let mut page = load_files(
        &[
            ("a.html", page_source.as_bytes()),
            (
                "s.js",
                b"top.log.push(window === top ? 'top' : 'frame'); var executed = 42;",
            ),
        ],
        VIRTUAL,
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    // Nur `c` lief: Es blieb in seinem Dokument, auch wenn es darin umzog.
    assert_eq!(log(&mut page), "top");
    check(&mut page, &[("typeof frames[0].executed", "undefined")]);
    assert!(reports(&page).is_empty());
}

#[test]
fn frames_from_markup_load_where_they_are_inserted() {
    let mut page = loaded(
        r#"<!DOCTYPE html><body><script>var seen = [];</script>
        <iframe onload="seen.push(!!document.getElementById('later'), frames.length)"></iframe>
        <p id=later></p><script>
        document.write("<iframe onload=\"seen.push(!!document.getElementById('w'))\"></iframe><i id=w></i>");
        </script>"#,
    );
    // Beim Einfügen steht das Markup danach noch nicht im Dokument, auch
    // nicht im Geschriebenen.
    check(&mut page, &[("seen.join()", "false,1,false")]);
    assert!(reports(&page).is_empty());
}

#[test]
fn srcdoc_documents_load_in_the_frame() {
    let mut page = loaded(
        "<!DOCTYPE html><head><base href='http://x.test/dir/'></head><body><script>\
         var log = []; onload = function () { log.push('window'); };\
         var f = document.createElement('iframe');\
         f.srcdoc = '<p id=p>a</p><a href=b></a><script>parent.log.push(document.URL,\
         document.compatMode, document.querySelector(\"a\").href)<\\/script>';\
         f.onload = function () { var p = f.contentDocument.getElementById('p');\
         log.push('iframe ' + (p ? p.textContent : '-')); };\
         document.body.appendChild(f); var w = f.contentWindow; w.marker = 1;\
         log.push(f.contentDocument.URL);</script>",
    );
    // Ohne DOCTYPE kein Quirks-Modus, und die Basis-URL ist die des
    // Dokuments mit dem `iframe`. Das erste `about:blank` hat dasselbe
    // `Window` wie das Dokument aus `srcdoc`.
    assert_eq!(
        log(&mut page),
        "about:blank,about:srcdoc,CSS1Compat,http://x.test/dir/b,iframe a,window"
    );
    check(
        &mut page,
        &[
            ("f.contentWindow === w", "true"),
            ("w.marker", "1"),
            ("w.document.readyState", "complete"),
        ],
    );
    // Ein neues `srcdoc` navigiert wieder, nun mit neuem `Window`.
    eval(&mut page, "log = []; f.srcdoc = '<i>2</i>'");
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    check(
        &mut page,
        &[
            ("w.document.body.innerHTML", "<i>2</i>"),
            ("log.join()", "iframe -"),
            (
                "[f.contentWindow === w, typeof w.marker].join()",
                "true,undefined",
            ),
        ],
    );
    assert!(reports(&page).is_empty());
}

#[test]
fn files_load_in_frames() {
    let top = "<!DOCTYPE html><body><script>var log = [];\
         onload = function () { log.push('window ' + frames[0].document.readyState); };</script>\
         <iframe src=b.html onload=\"log.push('iframe ' + frames[0].document.title)\"></iframe>\
         <script>var first = frames[0]; log.push(frames[0].document.URL);</script>";
    let frame = "<!DOCTYPE html><title>B</title><script defer src=d.js></script><script>\
         var inner = 1; document.addEventListener('DOMContentLoaded', function () {\
         parent.log.push('frame DOMContentLoaded'); });\
         onload = function () { parent.log.push('frame load'); };\
         document.write('<i id=w>w</i>'); parent.log.push(document.URL, parent === top);</script>";
    let mut page = load_files(
        &[
            ("a.html", top.as_bytes()),
            ("b.html", frame.as_bytes()),
            ("d.js", b"parent.log.push('defer');"),
        ],
        VIRTUAL,
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    // Bis die Task der Navigation läuft, zeigt der Frame sein erstes
    // `about:blank`. `load` an der Seite wartet auf das des Frames.
    assert_eq!(
        log(&mut page),
        "about:blank,file:///t/b.html,true,defer,frame DOMContentLoaded,frame load,iframe B,\
         window complete"
    );
    check(
        &mut page,
        &[
            ("frames[0] === first", "true"),
            ("frames[0].inner", "1"),
            ("frames[0].document.getElementById('w').textContent", "w"),
            (
                "frames[0].document.characterSet === document.characterSet",
                "true",
            ),
        ],
    );
    assert!(reports(&page).is_empty());
}

#[test]
fn frames_navigate_again_with_a_new_window() {
    let top = "<!DOCTYPE html><body><iframe src=b.html></iframe><script>var log = [];\
         var f = document.querySelector('iframe'), w = f.contentWindow;\
         f.onload = function () { log.push(f.contentDocument.URL); };</script>";
    let mut page = load_files(
        &[
            ("a.html", top.as_bytes()),
            ("b.html", b"<p>b"),
            ("c.html", b"<p>c"),
        ],
        VIRTUAL,
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "file:///t/b.html");
    // Die letzte Navigation verdrängt die beiden davor.
    eval(
        &mut page,
        "var old = w.document, oldName = w.eval('(function () { return name; })');\
         w.marker = 1; w.name = 'k';\
         f.src = 'c.html'; f.src = 'b.html#x'; f.src = 'c.html';",
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    check(
        &mut page,
        &[
            ("log.join()", "file:///t/b.html,file:///t/c.html"),
            ("f.contentWindow === w", "true"),
            ("[typeof w.marker, w.name].join()", "undefined,k"),
            ("w.document.body.textContent", "c"),
            // Das alte `Window` hat keinen Browsing-Kontext mehr.
            ("[old.defaultView, oldName()].join()", ","),
        ],
    );
    // `about:blank` lädt dann auch in einer Task.
    eval(&mut page, "f.src = 'about:blank'; var early = log.length;");
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    check(&mut page, &[("early", "2"), ("log[2]", "about:blank")]);
    assert!(reports(&page).is_empty());
}

#[test]
fn frames_have_a_name() {
    let mut page = loaded(
        "<!DOCTYPE html><body><iframe name=a></iframe><script>\
         var f = document.querySelector('iframe');</script>",
    );
    check(
        &mut page,
        &[
            ("name", ""),
            ("name = 'top'; name", "top"),
            ("name = 5; typeof name", "string"),
            ("frames[0].name", "a"),
            ("f.name = 'b'; frames[0].name", "b"),
            (
                "frames[0].name = 'c'; [f.name, frames[0].name, window.c === frames[0]].join()",
                "b,c,true",
            ),
            ("f.removeAttribute('name'); frames[0].name", ""),
            ("var w = frames[0]; f.remove(); w.name = 'd'; w.name", ""),
        ],
    );
    assert!(reports(&page).is_empty());
}

#[test]
fn rejections_reach_the_window_of_their_realm() {
    let mut page = loaded(
        "<!DOCTYPE html><body><iframe></iframe><script>var log = [];\
         onunhandledrejection = function (e) { log.push('top ' + e.reason); e.preventDefault(); };\
         frames[0].onunhandledrejection = function (e) { log.push('frame ' + e.reason);\
         e.preventDefault(); };\
         frames[0].eval('Promise.reject(1)'); Promise.reject(2);\
         setTimeout(function () { var w = frames[0]; document.querySelector('iframe').remove();\
         w.eval('Promise.reject(3)'); });</script>",
    );
    // Ein Fenster ohne Browsing-Kontext bekommt nichts.
    assert_eq!(log(&mut page), "frame 1,top 2");
    assert!(reports(&page).is_empty());
}

#[test]
fn frames_of_other_origins_stay_blank() {
    let mut page = loaded(
        "<!DOCTYPE html><body><iframe src='http://other.test/'></iframe>\
         <iframe src='javascript:1'></iframe><iframe src='data:text/html,x'></iframe>",
    );
    check(
        &mut page,
        &[(
            "[frames[0].document.URL, frames[1].document.URL, frames[2].document.URL].join()",
            "about:blank,about:blank,about:blank",
        )],
    );
    assert_eq!(
        reports(&page),
        [
            report(
                ReportKind::Unsupported,
                "Frame anderer Herkunft (bis M3 nicht geladen): http://other.test/"
            ),
            report(
                ReportKind::Unsupported,
                "javascript:-URL in einem Frame noch nicht: javascript:1"
            ),
            report(
                ReportKind::Unsupported,
                "Frame anderer Herkunft (bis M3 nicht geladen): data:text/html,x"
            ),
        ]
    );
}

#[test]
fn frames_do_not_load_their_ancestors() {
    let mut page = load_files(
        &[
            (
                "a.html",
                b"<!DOCTYPE html><body><iframe src=b.html></iframe>",
            ),
            (
                "b.html",
                b"<iframe src=a.html#x></iframe><iframe src=b.html></iframe>\
                  <iframe src=c.html></iframe>",
            ),
            ("c.html", b"<p>c"),
        ],
        VIRTUAL,
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    check(
        &mut page,
        &[(
            "var b = frames[0]; [b.length, b[0].document.URL, b[1].document.URL,\
             b[2].document.URL].join()",
            "3,about:blank,about:blank,file:///t/c.html",
        )],
    );
    // `about:`-URLs nimmt die Prüfung aus: Auch ein `iframe` in einem Frame
    // mit `about:blank` bekommt sein `load`.
    check(
        &mut page,
        &[(
            "var seen = [], c = document.createElement('iframe'); document.body.appendChild(c);\
             var n = c.contentDocument.createElement('iframe');\
             n.onload = function () { seen.push('load'); };\
             c.contentDocument.body.appendChild(n); seen.join()",
            "load",
        )],
    );
    assert!(reports(&page).is_empty());
}

#[test]
fn opened_frame_documents_take_the_entry_url() {
    let mut page = loaded(
        "<!DOCTYPE html><body><iframe></iframe><iframe></iframe><script>var log = [];\
         location.hash = 'h'; var f = document.querySelector('iframe'), d = f.contentDocument;\
         d.open(); log.push(d.URL);\
         f.onload = function () { log.push('load'); d.open(); d.write('again'); d.close(); };\
         d.write('x'); d.close();\
         frames[1].eval(\"setTimeout(function () { document.open();\
         parent.log.push(document.URL); document.close(); })\");</script>",
    );
    // Das Skript der Seite betrat JavaScript: Der Frame bekommt ihre URL
    // ohne Fragment. Der Zeitgeber des zweiten Frames läuft in dessen
    // Realm, also bleibt dort die URL. Nach `open` während `load` am
    // `iframe` kommt das nächste `load` nicht.
    assert_eq!(log(&mut page), "file:///t/a.html,about:blank,load");
    check(&mut page, &[("d.body.textContent", "again")]);
    assert!(reports(&page).is_empty());
}

#[test]
fn frames_have_their_own_modules() {
    let top = "<!DOCTYPE html><body><script>var log = [], flog = [];</script>\
         <script type=importmap>{\"imports\": {\"m\": \"./top.js\"}}</script>\
         <iframe src=b.html></iframe><script type=module>import 'm';\
         import {w} from './shared.js'; log.push('top ' + (w === window));</script>";
    let frame = "<!DOCTYPE html><script type=importmap>{\"imports\": {\"m\": \"./frame.js\"}}\
         </script><script type=module>import 'm'; import {w} from './shared.js';\
         parent.flog.push('frame ' + (w === window) + ' ' + import.meta.url);</script>\
         <script>import('./shared.js').then(function (m) {\
         parent.flog.push('dynamic ' + (m.w === window)); });</script>";
    let mut page = load_files(
        &[
            ("a.html", top.as_bytes()),
            ("b.html", frame.as_bytes()),
            ("top.js", b"log.push('top.js');"),
            ("frame.js", b"parent.flog.push('frame.js');"),
            ("shared.js", b"export var w = self;"),
        ],
        VIRTUAL,
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    // Jedes Fenster hat seine Importmap und seine Modulkarte: `shared.js`
    // entsteht in beiden Realms einmal.
    check(
        &mut page,
        &[
            ("log.join()", "top.js,top true"),
            (
                "flog.join()",
                "dynamic true,frame.js,frame true file:///t/b.html",
            ),
        ],
    );
    assert!(reports(&page).is_empty());
}

#[test]
fn frame_bodies_set_window_handlers() {
    let top = "<!DOCTYPE html><body><script>var log = [];</script>\
         <iframe src=b.html></iframe><iframe srcdoc=\"<body onload=parent.log.push(2)>\"></iframe>";
    let mut page = load_files(
        &[
            ("a.html", top.as_bytes()),
            (
                "b.html",
                b"<!DOCTYPE html><body onload=\"parent.log.push(1)\">",
            ),
        ],
        VIRTUAL,
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    // `onload` am `body` eines Frames gilt für dessen Fenster, auch ohne
    // Skript im Frame.
    check(
        &mut page,
        &[
            ("log.slice().sort().join()", "1,2"),
            ("typeof frames[0].onload", "function"),
        ],
    );
    assert!(reports(&page).is_empty());
}

#[test]
fn deferred_scripts_stop_with_their_frame() {
    let top = "<!DOCTYPE html><body><script>var log = [];</script><iframe src=b.html></iframe>";
    let frame = "<!DOCTYPE html><script defer src=d.js></script>\
         <script type=module>p.log.push('module');</script>\
         <script defer src=e.js></script>";
    let mut page = load_files(
        &[
            ("a.html", top.as_bytes()),
            ("b.html", frame.as_bytes()),
            (
                "d.js",
                b"var p = parent; p.log.push('d'); frameElement.remove();",
            ),
            ("e.js", b"p.log.push('e');"),
        ],
        VIRTUAL,
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    // Nach dem Entfernen läuft im Frame nichts mehr, auch kein Modul.
    check(&mut page, &[("log.join()", "d")]);
}

#[test]
fn navigation_retires_frames_of_the_initial_blank_document() {
    let top = "<!DOCTYPE html><body><script>var log = [];</script>\
         <iframe src=b.html></iframe><script>\
         var d = frames[0].document, inner = d.createElement('iframe');\
         d.body.appendChild(inner); var w = inner.contentWindow;\
         w.setTimeout(function () { log.push('timer'); }, 0);</script>";
    let mut page = load_files(&[("a.html", top.as_bytes()), ("b.html", b"<p>b")], VIRTUAL);
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    // Das erste `about:blank` des Frames geht mit seinem Frame darin.
    check(
        &mut page,
        &[
            ("frames[0].length", "0"),
            ("inner.contentWindow", "null"),
            ("w.parent", "null"),
            ("log.join()", ""),
            ("frames[0].document.body.textContent", "b"),
        ],
    );
}
