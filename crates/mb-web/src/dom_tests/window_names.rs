//! Benannte Elemente am `window` (Schritt 20b).

use super::{check, loaded, reports};

#[test]
fn ids_and_names_appear_on_the_window() {
    let mut page = loaded(
        "<!DOCTYPE html><body><div id=solo></div><p id=two></p><span id=two></span>\
         <form name=f></form><img name=pic><embed name=e><object name=o></object>\
         <a name=link></a><input name=field><svg id=grafik></svg>\
         <script>var schon = 'var'; var frueh = typeof solo;</script><b id=schon></b>",
    );
    check(
        &mut page,
        &[
            ("solo === document.getElementById('solo')", "true"),
            ("frueh", "object"),
            ("window.solo === solo && 'solo' in window", "true"),
            ("window.hasOwnProperty('solo')", "false"),
            ("two instanceof HTMLCollection && two.length", "2"),
            ("two === window.two && two[1].localName", "span"),
            (
                "[f.localName, pic.localName, e.localName, o.localName].join()",
                "form,img,embed,object",
            ),
            ("[typeof link, typeof field].join()", "undefined,undefined"),
            ("grafik.namespaceURI", "http://www.w3.org/2000/svg"),
            ("schon", "var"),
            ("window[''] === undefined && !('' in window)", "true"),
            // Was weiter oben in der Kette steht, geht vor.
            (
                "var d = document.createElement('div'); d.id = 'addEventListener';\
                 document.body.append(d); addEventListener === EventTarget.prototype.addEventListener",
                "true",
            ),
            (
                "d.id = 'toString'; window.toString === Object.prototype.toString",
                "true",
            ),
            // Eine Zuweisung legt eine eigene Eigenschaft an.
            (
                "d.id = 'spaeter'; spaeter = 5; spaeter + ',' + window.hasOwnProperty('spaeter')",
                "5,true",
            ),
            (
                "Object.getPrototypeOf(window.spaeter === 5 ? Window.prototype : null) === \
                 Object.getPrototypeOf(Window.prototype)",
                "true",
            ),
        ],
    );
    assert!(reports(&page).is_empty());
}

#[test]
fn named_properties_follow_the_tree() {
    let mut page = loaded(
        "<!DOCTYPE html><body><script>var props = Object.getPrototypeOf(Window.prototype);</script>",
    );
    check(
        &mut page,
        &[
            (
                "Object.prototype.toString.call(props)",
                "[object WindowProperties]",
            ),
            (
                "Object.getPrototypeOf(props) === EventTarget.prototype",
                "true",
            ),
            ("typeof neu", "undefined"),
            (
                "var img = document.createElement('img'); img.name = 'neu';\
                 typeof neu + ',' + ('neu' in window)",
                "undefined,false",
            ),
            ("document.body.append(img); neu === img", "true"),
            (
                "img.name = 'anders'; typeof neu + ',' + (anders === img)",
                "undefined,true",
            ),
            ("img.id = 'anders'; anders === img", "true"),
            ("img.removeAttribute('name'); anders === img", "true"),
            (
                "var many = (function () { var x = document.createElement('i'); x.id = 'anders';\
                 document.body.append(x); return anders; })(); many.length",
                "2",
            ),
            (
                "img.remove(); many.length + ',' + (anders === many[0])",
                "1,true",
            ),
            ("anders.localName", "i"),
            (
                "var desc = Object.getOwnPropertyDescriptor(props, 'anders');\
              [desc.writable, desc.enumerable, desc.configurable].join()",
                "true,false,true",
            ),
            ("Object.getOwnPropertyNames(props).length", "0"),
            (
                "var keys = []; for (var k in window) keys.push(k); keys.indexOf('anders')",
                "-1",
            ),
            // Andere Dokumente zählen nicht.
            (
                "var other = document.implementation.createHTMLDocument('');\
                 var o = other.createElement('div'); o.id = 'fremd'; other.body.append(o);\
                 typeof fremd",
                "undefined",
            ),
            (
                "document.body.append(document.adoptNode(o)); fremd === o",
                "true",
            ),
            (
                "var t = document.createElement('template'); t.innerHTML = '<b id=innen></b>';\
                 document.body.append(t); typeof innen",
                "undefined",
            ),
            (
                "try { Object.defineProperty(props, 'x', { value: 1 }); 'nein' } \
                 catch (err) { err.name }",
                "TypeError",
            ),
            (
                "Reflect.deleteProperty(props, 'anders') + ',' + typeof anders",
                "false,object",
            ),
        ],
    );
    assert!(reports(&page).is_empty());
}
