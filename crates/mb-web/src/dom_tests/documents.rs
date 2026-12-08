//! Mehrere Dokumente einer Seite (Schritt 20a): `DOMImplementation`,
//! `new Document()`, `XMLDocument`, `importNode` und `adoptNode`, das
//! Dokument jedes Knotens und was einem Dokument ohne Browsing-Kontext
//! fehlt.

use super::{check, loaded, log, reports};

#[test]
fn implementation_creates_documents() {
    let mut page = loaded(
        "<!DOCTYPE html><title>Seite</title><body><script>\
         var impl = document.implementation;\
         var h = impl.createHTMLDocument('Neu');\
         var x = impl.createDocument('http://www.w3.org/2000/svg', 's:svg', null);\
         var n = new Document();</script>",
    );
    check(
        &mut page,
        &[
            ("impl === document.implementation", "true"),
            ("impl.hasFeature()", "true"),
            (
                "Object.prototype.toString.call(impl)",
                "[object DOMImplementation]",
            ),
            ("HTMLDocument === Document", "true"),
            (
                "h instanceof Document && !(h instanceof XMLDocument)",
                "true",
            ),
            (
                "[h.contentType, h.compatMode, h.characterSet, h.URL, h.readyState].join()",
                "text/html,CSS1Compat,UTF-8,about:blank,complete",
            ),
            ("h.title + '|' + document.title", "Neu|Seite"),
            (
                "h.doctype.name + h.documentElement.outerHTML",
                "html<html><head><title>Neu</title></head><body></body></html>",
            ),
            (
                "h.body.ownerDocument === h && h.implementation !== impl",
                "true",
            ),
            ("h.defaultView === null && h.location === null", "true"),
            ("impl.createHTMLDocument().head.firstChild", "null"),
            ("x instanceof XMLDocument && x.contentType", "image/svg+xml"),
            (
                "[x.documentElement.namespaceURI, x.documentElement.prefix, x.documentElement.localName].join()",
                "http://www.w3.org/2000/svg,s,svg",
            ),
            (
                "impl.createDocument('http://www.w3.org/1999/xhtml', 'html', null).contentType",
                "application/xhtml+xml",
            ),
            (
                "impl.createDocument(null, '', null).documentElement",
                "null",
            ),
            (
                "try { impl.createDocument(null, '1x'); 'nein' } catch (e) { e.name }",
                "InvalidCharacterError",
            ),
            (
                "try { impl.createDocument(null, 'x', document.body); 'nein' } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "Object.getPrototypeOf(n) === Document.prototype && n.contentType",
                "application/xml",
            ),
            ("n.childNodes.length + n.URL", "0about:blank"),
            (
                "n.createElement('A').localName + n.createElement('a').namespaceURI",
                "Anull",
            ),
            (
                "try { new XMLDocument(); 'nein' } catch (e) { e.name }",
                "TypeError",
            ),
            // URLs lösen gegen die URL des eigenen Dokuments auf, in UTF-8.
            ("h.body.baseURI", "about:blank"),
            (
                "var a = h.createElement('a'); a.href = 'http://example.org/?\\u00e4'; a.href",
                "http://example.org/?%C3%A4",
            ),
            ("a.href = 'x'; a.href", "x"),
            ("h.createElement('form').action", "about:blank"),
        ],
    );
}

#[test]
fn document_types_and_cross_document_insertion() {
    let mut page = loaded(
        "<!DOCTYPE html><body><p id=p class=a>Text</p><script>\
         var impl = document.implementation;\
         var t = impl.createDocumentType('svg:svg', 'pub', 'sys');\
         var x = impl.createDocument(null, 'root', t);</script>",
    );
    check(
        &mut page,
        &[
            (
                "[t.name, t.publicId, t.systemId, t.ownerDocument === x].join()",
                "svg:svg,pub,sys,true",
            ),
            ("x.doctype === t && x.firstChild === t", "true"),
            (
                "try { impl.createDocumentType('a>b', '', ''); 'nein' } catch (e) { e.name }",
                "InvalidCharacterError",
            ),
            ("impl.createDocumentType('', '', '').name", ""),
            // Einfügen übernimmt den Teilbaum samt Attr-Knoten.
            (
                "var p = document.getElementById('p'); var a = p.getAttributeNode('class');\
                 x.documentElement.appendChild(p);\
                 [p.ownerDocument === x, a.ownerDocument === x, p.firstChild.ownerDocument === x,\
                  document.getElementById('p'), x.getElementById('p') === p].join()",
                "true,true,true,,true",
            ),
            // Im XML-Dokument werden Namen nicht klein.
            (
                "x.getElementsByTagName('P').length + ',' + document.getElementsByTagName('P').length",
                "0,0",
            ),
            (
                "document.body.appendChild(p); p.ownerDocument === document && a.ownerDocument === document",
                "true",
            ),
            // adoptNode löst den Knoten und gibt ihn dem Dokument.
            (
                "var q = x.adoptNode(p); [q === p, p.parentNode, p.ownerDocument === x].join()",
                "true,,true",
            ),
            (
                "try { document.adoptNode(x); 'nein' } catch (e) { e.name }",
                "NotSupportedError",
            ),
            (
                "var c = document.createElement('template').content;\
                 document.adoptNode(c) === c && c.ownerDocument !== document",
                "true",
            ),
            // importNode kopiert in das Dokument.
            (
                "var i = x.importNode(document.body, true);\
                 [i.ownerDocument === x, i.parentNode, i.isEqualNode(document.body)].join()",
                "true,,true",
            ),
            (
                "try { x.importNode(document); 'nein' } catch (e) { e.name }",
                "NotSupportedError",
            ),
            // Die Kopie eines Dokuments ist ein neues mit derselben URL.
            (
                "var k = document.cloneNode(true);\
                 [k !== document, k.URL === document.URL, k.documentElement.ownerDocument === k,\
                  k.body.textContent === document.body.textContent, k.defaultView].join()",
                "true,true,true,true,",
            ),
        ],
    );
}

#[test]
fn template_contents_have_their_own_document() {
    let mut page = loaded(
        "<!DOCTYPE html><template id=t><p>x</p></template><script>\
         var t = document.getElementById('t'); var c = t.content;</script>",
    );
    check(
        &mut page,
        &[
            ("c.ownerDocument !== document", "true"),
            (
                "c.ownerDocument === document.createElement('template').content.ownerDocument",
                "true",
            ),
            ("c.firstChild.ownerDocument === c.ownerDocument", "true"),
            ("c.ownerDocument.defaultView", "null"),
            (
                "var t2 = c.ownerDocument.createElement('template');\
                 t2.content.ownerDocument === c.ownerDocument",
                "true",
            ),
            // Mit dem Template zieht der Inhalt in das Dokument für
            // Template-Inhalte des neuen Dokuments.
            (
                "var h = document.implementation.createHTMLDocument();\
                 h.body.appendChild(t);\
                 [t.ownerDocument === h, c.ownerDocument !== h, c.ownerDocument !== document,\
                  c.ownerDocument === h.createElement('template').content.ownerDocument].join()",
                "true,true,true,true",
            ),
        ],
    );
}

#[test]
fn documents_without_browsing_context_run_no_scripts() {
    let mut page = loaded(
        "<!DOCTYPE html><body><script>var log = [];\
         var h = document.implementation.createHTMLDocument('');\
         var s = h.createElement('script'); s.textContent = 'log.push(1)';\
         h.body.appendChild(s);\
         var d = h.createElement('div'); d.setAttribute('onclick', 'log.push(2)');\
         h.body.appendChild(d);</script>",
    );
    check(
        &mut page,
        &[
            ("log.join()", ""),
            // Das Skript ist gestartet und läuft auch im Dokument des
            // Fensters nicht mehr.
            ("document.body.appendChild(s); log.join()", ""),
            // Der Handler aus dem Attribut gilt nicht, solange das Element
            // in dem anderen Dokument ist.
            ("d.onclick", "null"),
            ("d.click(); log.join()", ""),
            ("document.body.appendChild(d); typeof d.onclick", "function"),
            ("d.click(); log.join()", "2"),
            // Ein Skript mit Text ist mit dem Einfügen in das andere
            // Dokument gestartet, auch wenn es aus dem des Fensters kam.
            (
                "var s2 = document.createElement('script'); s2.textContent = 'log.push(3)';\
                 h.body.appendChild(s2); document.body.appendChild(s2); log.join()",
                "2",
            ),
            // Ein leeres nicht; es läuft, sobald es im Dokument des Fensters
            // Text bekommt.
            (
                "var s3 = h.createElement('script'); h.body.appendChild(s3);\
                 document.body.appendChild(s3); s3.textContent = 'log.push(4)'; log.join()",
                "2,4",
            ),
            // Ereignisse gehen nicht bis zum Fenster.
            (
                "var seen = []; window.addEventListener('x', function () { seen.push('w'); });\
                 h.addEventListener('x', function () { seen.push('d'); });\
                 h.body.dispatchEvent(new Event('x', { bubbles: true })); seen.join()",
                "d",
            ),
            // Die Handler des Fensters an `body` haben dort kein Ziel.
            (
                "var before = window.onload; h.body.setAttribute('onload', 'log.push(5)');\
                 h.body.onload = function () {};\
                 [window.onload === before, h.body.onload].join()",
                "true,",
            ),
            ("h.hasFocus() + ',' + document.hasFocus()", "false,true"),
            ("h.activeElement === h.body", "true"),
            (
                "h.body.focus(); document.activeElement === document.body",
                "true",
            ),
            (
                "try { h.write('x'); 'nein' } catch (e) { e.name }",
                "NotSupportedError",
            ),
            (
                "try { new Document().open(); 'nein' } catch (e) { e.name }",
                "InvalidStateError",
            ),
            // Links und Formulare dort *cannot navigate*: Das Fenster
            // bleibt, wo es ist, und `submit` kommt nicht.
            (
                "h.body.innerHTML = '<a href=\"#weg\">x</a><form><button>b</button></form>';                 h.body.firstChild.click(); location.hash",
                "",
            ),
            (
                "var submits = 0; var f = h.querySelector('form');                 f.addEventListener('submit', function (e) { submits++; e.preventDefault(); });                 f.requestSubmit(); h.querySelector('button').click(); submits",
                "0",
            ),
        ],
    );
    assert_eq!(log(&mut page), "2,4");
    assert!(reports(&page).is_empty());
}
