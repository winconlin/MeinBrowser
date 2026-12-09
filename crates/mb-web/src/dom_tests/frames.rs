//! Fenster und Frames (Schritt 20c): `WindowProxy`, ein Realm je Frame,
//! `about:blank` in `iframe`, die Verweise zwischen den Fenstern und das
//! Ende eines Frames.

use super::{VIRTUAL, check, load_files, loaded, log, report, reports};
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
fn load_fires_only_for_about_blank() {
    let mut page = loaded(
        "<!DOCTYPE html><body><script>var log = [];\
         function add(src, srcdoc) { var f = document.createElement('iframe');\
         if (src !== null) f.setAttribute('src', src);\
         if (srcdoc !== null) f.setAttribute('srcdoc', srcdoc);\
         f.onload = function () { log.push(src + '|' + srcdoc); };\
         document.body.appendChild(f); return f; }\
         add(null, null); add('', null); add('about:blank', null); add('about:blank?x#y', null);\
         add('ABOUT:BLANK', null); add('about:srcdoc', null); add('b.html', null);\
         add(null, '<p>');</script>",
    );
    // `ABOUT:BLANK` hat den Pfad `BLANK` und ist damit nicht
    // `about:blank`; der Frame würde navigieren, was noch nicht geht.
    assert_eq!(
        log(&mut page),
        "null|null,|null,about:blank|null,about:blank?x#y|null"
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
    assert!(reports(&page).is_empty());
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
fn frame_documents_do_not_write_yet() {
    let mut page = loaded(
        "<!DOCTYPE html><body><iframe></iframe><script>var d = frames[0].document;\
         d.open(); d.write('<p>x</p>'); d.close();</script>",
    );
    check(&mut page, &[("d.body.innerHTML", "")]);
    assert_eq!(
        reports(&page),
        vec![
            report(
                ReportKind::Unsupported,
                "document.open(), write() und close() in Frames"
            );
            3
        ]
    );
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
