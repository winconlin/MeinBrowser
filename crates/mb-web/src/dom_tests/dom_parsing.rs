//! `DOMParser`, `XMLSerializer`, die Suche nach Namensräumen an `Node`
//! und Markup in XML-Dokumenten (Schritt 20a).

use super::{check, loaded, reports};

#[test]
fn dom_parser_builds_documents_without_scripts() {
    let mut page = loaded(
        "<!DOCTYPE html><body><script>window.mark = 0; var p = new DOMParser();\
         var h = p.parseFromString('<p>a<script>window.mark = 1<\\/script>\
         <noscript><b>n</b></noscript>', 'text/html');\
         var x = p.parseFromString('<r xmlns=\"urn:r\"><s/></r>', 'application/xml');\
         var e = p.parseFromString('<r>', 'text/xml');</script>",
    );
    check(
        &mut page,
        &[
            (
                "[h.contentType, h.compatMode, h.characterSet].join()",
                "text/html,BackCompat,UTF-8",
            ),
            ("h.URL === document.URL", "true"),
            // Ohne Skripte ist `noscript` gewöhnliches Markup.
            ("h.querySelector('noscript b').textContent", "n"),
            (
                "document.body.appendChild(h.querySelector('script')); window.mark",
                "0",
            ),
            (
                "[x.contentType, x.documentElement.namespaceURI, x instanceof XMLDocument].join()",
                "application/xml,urn:r,false",
            ),
            (
                "e.documentElement.localName + ' ' + e.documentElement.namespaceURI",
                "parsererror http://www.mozilla.org/newlayout/xml/parsererror.xml",
            ),
            (
                "e.childNodes.length + ',' + (e.documentElement.textContent.length > 0)",
                "1,true",
            ),
            (
                "try { p.parseFromString('', 'text/plain'); 'nein' } catch (err) { err.name }",
                "TypeError",
            ),
            (
                "p.parseFromString('<svg xmlns=\"http://www.w3.org/2000/svg\"/>', 'image/svg+xml')\
                 .rootElement.localName + ',' + h.rootElement",
                "svg,null",
            ),
            // Auch ein `script` aus XML gilt als gestartet.
            (
                "var xs = p.parseFromString('<html xmlns=\"http://www.w3.org/1999/xhtml\">\
                 <script>window.mark = 2</script></html>', 'application/xhtml+xml');\
                 document.body.appendChild(xs.documentElement.firstChild); window.mark",
                "0",
            ),
        ],
    );
    assert!(reports(&page).is_empty());
}

#[test]
fn xml_serializer_writes_xml() {
    let mut page = loaded(
        "<!DOCTYPE html><body><script>var s = new XMLSerializer();\
         var x = new DOMParser().parseFromString('<r xmlns=\"urn:r\"><s a=\"&lt;\"/></r>', 'text/xml');\
         </script>",
    );
    check(
        &mut page,
        &[
            (
                "s.serializeToString(x)",
                "<r xmlns=\"urn:r\"><s a=\"&lt;\"/></r>",
            ),
            (
                "s.serializeToString(document.createElement('br'))",
                "<br xmlns=\"http://www.w3.org/1999/xhtml\" />",
            ),
            // Ohne *require well-formed* kommt auch das heraus.
            (
                "s.serializeToString(document.createComment('a--b'))",
                "<!--a--b-->",
            ),
            ("s.serializeToString(document.createAttribute('a'))", ""),
            (
                "try { s.serializeToString({}); 'nein' } catch (err) { err.name }",
                "TypeError",
            ),
        ],
    );
}

#[test]
fn nodes_look_up_namespaces_and_prefixes() {
    let mut page = loaded(
        "<!DOCTYPE html><body><script>var p = new DOMParser();\
         var r = p.parseFromString('<r xmlns=\"urn:r\"/>', 'text/xml').documentElement;\
         var y = p.parseFromString('<a:r xmlns:a=\"urn:a\" xmlns:b=\"urn:b\"><c/></a:r>', \
         'text/xml').documentElement;</script>",
    );
    check(
        &mut page,
        &[
            (
                "[r.lookupNamespaceURI(null), r.isDefaultNamespace('urn:r'), r.lookupPrefix('urn:r')].join()",
                "urn:r,true,",
            ),
            (
                "[y.lookupPrefix('urn:b'), y.firstChild.lookupNamespaceURI('a'), \
                 y.firstChild.lookupNamespaceURI('xml'), y.lookupNamespaceURI('')].join()",
                "b,urn:a,http://www.w3.org/XML/1998/namespace,",
            ),
            (
                "document.lookupNamespaceURI(null)",
                "http://www.w3.org/1999/xhtml",
            ),
            ("document.isDefaultNamespace('')", "false"),
            (
                "[document.doctype.lookupNamespaceURI(null), \
                 document.createDocumentFragment().lookupPrefix('urn:a')].join()",
                ",",
            ),
        ],
    );
}

#[test]
fn markup_in_xml_documents() {
    let mut page = loaded(
        "<!DOCTYPE html><body><script>var z = new DOMParser().parseFromString(\
         '<r xmlns=\"urn:r\" xmlns:q=\"urn:q\"><s a=\"1\">t</s></r>', 'text/xml').documentElement;\
         </script>",
    );
    check(
        &mut page,
        &[
            ("z.innerHTML", "<s xmlns=\"urn:r\" a=\"1\">t</s>"),
            (
                "z.outerHTML",
                "<r xmlns=\"urn:r\" xmlns:q=\"urn:q\"><s a=\"1\">t</s></r>",
            ),
            // Das Markup sieht die Namensräume, die am Kontext gelten.
            (
                "z.innerHTML = '<q:u/><v/>';\
                 [z.firstChild.namespaceURI, z.lastChild.namespaceURI, z.childNodes.length].join()",
                "urn:q,urn:r,2",
            ),
            (
                "try { z.innerHTML = '<a>'; 'nein' } catch (err) { err.name + z.childNodes.length }",
                "SyntaxError2",
            ),
            (
                "z.firstChild.outerHTML = '<w/>'; z.firstChild.localName + ' ' + z.firstChild.namespaceURI",
                "w urn:r",
            ),
            (
                "z.insertAdjacentHTML('beforeend', '<x/>'); z.lastChild.localName",
                "x",
            ),
            (
                "z.appendChild(z.ownerDocument.createComment('a--b'));\
                 try { z.innerHTML; 'nein' } catch (err) { err.name }",
                "InvalidStateError",
            ),
        ],
    );
}
