//! Ereignishandler als IDL-Attribute (Schritt 18a).

use super::{check, eval, load, loaded, log, report, reports};
use crate::ReportKind;

#[test]
fn handlers_stand_where_webidl_puts_them() {
    let mut page = loaded("<body><frameset></frameset><script>var log = []</script>");
    let own = |object: &str, name: &str| {
        format!("Object.prototype.hasOwnProperty.call({object}, '{name}')")
    };
    for name in [
        "onclick",
        "onload",
        "onerror",
        "onpointerdown",
        "onselectionchange",
    ] {
        for object in ["window", "Document.prototype", "HTMLElement.prototype"] {
            assert_eq!(
                eval(&mut page, &own(object, name)),
                "true",
                "{object}.{name}"
            );
        }
        assert_eq!(
            eval(&mut page, &format!("'{name}' in Element.prototype")),
            "false"
        );
    }
    for name in ["onhashchange", "onmessage", "onunload", "onbeforeunload"] {
        for object in [
            "window",
            "HTMLBodyElement.prototype",
            "HTMLFrameSetElement.prototype",
        ] {
            assert_eq!(
                eval(&mut page, &own(object, name)),
                "true",
                "{object}.{name}"
            );
        }
        assert_eq!(
            eval(&mut page, &own("HTMLElement.prototype", name)),
            "false"
        );
        assert_eq!(eval(&mut page, &own("Document.prototype", name)), "false");
    }
    check(
        &mut page,
        &[
            (
                "Object.getPrototypeOf(document.body) === HTMLBodyElement.prototype",
                "true",
            ),
            (
                "document.createElement('frameset') instanceof HTMLFrameSetElement",
                "true",
            ),
            (
                "Object.getPrototypeOf(HTMLBodyElement.prototype) === HTMLElement.prototype",
                "true",
            ),
            (
                "[window.onclick, document.onclick, document.body.onclick].join()",
                ",,",
            ),
            ("document.createElement('p').onclick === null", "true"),
            (
                "document.onreadystatechange === null && document.onvisibilitychange === null",
                "true",
            ),
            (
                "'ontouchstart' in window || 'ongamepadconnected' in window",
                "false",
            ),
            (
                "var d = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'onclick'); \
                 [d.get.name, d.set.name, d.set.length, d.enumerable, d.configurable].join()",
                "get onclick,set onclick,1,true,true",
            ),
            (
                "var d = Object.getOwnPropertyDescriptor(window, 'onload'); \
                 typeof d.get === 'function' && d.configurable",
                "true",
            ),
            // [LegacyLenientThis] nur an `onreadystatechange`.
            (
                "var d = Object.getOwnPropertyDescriptor(Document.prototype, 'onreadystatechange'); \
                 d.set.call({}, () => 1); d.get.call({}) === undefined",
                "true",
            ),
            (
                "try { Object.getOwnPropertyDescriptor(Document.prototype, 'onclick').get.call({}); \
                 'kein Fehler' } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "try { Object.getOwnPropertyDescriptor(HTMLBodyElement.prototype, 'onhashchange') \
                 .get.call(document.createElement('frameset')); 'kein Fehler' } catch (e) { e.name }",
                "TypeError",
            ),
        ],
    );
    assert_eq!(reports(&page), []);
}

#[test]
fn handlers_keep_their_place_among_listeners() {
    let mut page = loaded("<p id=p></p><script>var log = []</script>");
    check(
        &mut page,
        &[
            (
                "var p = document.getElementById('p'); var push = (name) => () => log.push(name); \
                 var h = push('h'); p.addEventListener('click', push('a')); p.onclick = h; \
                 p.addEventListener('click', push('b')); p.dispatchEvent(new Event('click')); \
                 p.onclick === h",
                "true",
            ),
            // Ein neuer Wert behält die Stelle, *null* gibt sie auf.
            (
                "p.onclick = push('h2'); p.dispatchEvent(new Event('click')); \
                 p.onclick = null; p.onclick = push('h3'); p.dispatchEvent(new Event('click')); \
                 log.splice(0).join(' ')",
                "a h b a h2 b a b h3",
            ),
            // `removeEventListener` erreicht den Handler nicht, und derselbe
            // Callback darf zusätzlich ein Listener sein.
            (
                "p.onclick = h; p.removeEventListener('click', h); p.addEventListener('click', h); \
                 p.dispatchEvent(new Event('click')); log.splice(0).join(' ')",
                "a b h h",
            ),
            // Kein Objekt ist *null*; ein Objekt bleibt, auch wenn es sich
            // nicht aufrufen lässt, und tut dann nichts.
            ("p.onclick = 'log.push(1)'; p.onclick", "null"),
            (
                "var o = {}; p.onclick = o; var same = p.onclick === o; \
                 p.dispatchEvent(new Event('click')); same + ' ' + log.splice(0).join(' ')",
                "true a b h",
            ),
        ],
    );
    assert_eq!(reports(&page), []);
}

#[test]
fn handlers_see_the_target_and_cancel_with_false() {
    let mut page = loaded("<p id=p></p><script>var log = []</script>");
    check(
        &mut page,
        &[
            (
                "var p = document.getElementById('p'); \
                 p.onx = null; p.onclick = function (e) { log.push(this === p, e.currentTarget === p); \
                 return false }; var e = new Event('click', { cancelable: true }); \
                 [p.dispatchEvent(e), e.defaultPrevented, log.splice(0)].join()",
                "false,true,true,true",
            ),
            // Nur *false* bricht ab, und ein nicht abbrechbares Ereignis
            // bleibt, wie es ist.
            (
                "p.onclick = () => 0; var e = new Event('click', { cancelable: true }); \
                 p.dispatchEvent(e) + ',' + e.defaultPrevented",
                "true,false",
            ),
            (
                "p.onclick = () => false; var e = new Event('click'); \
                 p.dispatchEvent(e) + ',' + e.defaultPrevented",
                "true,false",
            ),
            // Ein Handler, der wirft, wird gemeldet, die übrigen Listener
            // laufen weiter.
            (
                "p.onclick = () => { throw new Error('h') }; \
                 p.addEventListener('click', () => log.push('danach')); \
                 p.dispatchEvent(new Event('click')); log.splice(0).join()",
                "danach",
            ),
        ],
    );
    assert_eq!(reports(&page), [report(ReportKind::Exception, "Error: h")]);
}

#[test]
fn body_and_frameset_handlers_belong_to_the_window() {
    let mut page = loaded("<body><script>var log = []</script>");
    check(
        &mut page,
        &[
            (
                "var f = () => 1; document.body.onload = f; window.onload === f",
                "true",
            ),
            (
                "document.body.onload === f && document.onload === null",
                "true",
            ),
            (
                "var g = () => 2; document.createElement('body').onhashchange = g; onhashchange === g",
                "true",
            ),
            (
                "var h = () => 3; document.createElement('frameset').onscroll = h; onscroll === h",
                "true",
            ),
            // Die übrigen Handler gehören dem Element selbst.
            (
                "document.body.onclick = f; [onclick, document.body.onclick === f].join()",
                ",true",
            ),
            ("document.body.onload = null; onload", "null"),
        ],
    );
    assert_eq!(reports(&page), []);
}

#[test]
fn handlers_take_part_in_loading() {
    let mut page = load(
        "<script>var log = []; onload = (e) => log.push('load', e.target === document);\
         document.onreadystatechange = () => log.push(document.readyState);\
         addEventListener('DOMContentLoaded', () => log.push('dcl'))</script><body>",
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(reports(&page), []);
    assert_eq!(log(&mut page), "interactive,dcl,complete,load,true");
    // `document.open()` löscht die Handler mit den Listenern.
    check(
        &mut page,
        &[(
            "document.body.onclick = onload; document.open(); \
             [onload, document.onreadystatechange, document.body].join()",
            ",,",
        )],
    );
}

#[test]
fn onerror_gets_five_arguments_and_cancels_with_true() {
    let mut page = load(
        "<script>var log = []; onerror = function (message, source, line, column, error) {\
         log.push(typeof message, typeof source, typeof line, typeof column, error.message,\
         this === window); return true }</script>\
         <script>throw new Error('weg')</script>\
         <script>onerror = () => false</script><script>throw new Error('bleibt')</script>\
         <script>onerror = null; onunhandledrejection = (e) => { log.push('abgelehnt', e.reason);\
         return false }; Promise.reject(7)</script>",
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(
        log(&mut page),
        "string,string,number,number,weg,true,abgelehnt,7"
    );
    // *false* aus `onunhandledrejection` bricht das Ereignis ab, die
    // Ablehnung kommt also nicht in den Bericht.
    assert_eq!(
        reports(&page),
        [report(ReportKind::Exception, "Error: bleibt")]
    );
    // An anderen Zielen bekommt `onerror` das Ereignis, und *false* bricht
    // es ab.
    check(
        &mut page,
        &[(
            "var p = document.createElement('p'); p.onerror = (e) => { log.push(e.type); \
             return false }; var e = new ErrorEvent('error', { cancelable: true }); \
             p.dispatchEvent(e); [e.defaultPrevented, log.pop()].join()",
            "true,error",
        )],
    );
}
