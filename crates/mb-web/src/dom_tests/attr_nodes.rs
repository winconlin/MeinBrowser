//! `Attr` und `NamedNodeMap` (Schritt 19b).

use super::{ReportKind, Scripting, VIRTUAL, check, load_files, loaded, log, report, reports};

#[test]
fn attributes_are_a_live_named_node_map() {
    let mut page = loaded(
        "<!DOCTYPE html><p id=p class=a title=t data-x=1>x</p>\
         <script>var p = document.getElementById('p');</script>",
    );
    check(
        &mut page,
        &[
            (
                "Object.prototype.toString.call(p.attributes)",
                "[object NamedNodeMap]",
            ),
            ("p.attributes === p.attributes", "true"),
            ("p.attributes.length", "4"),
            (
                "p.attributes[0].name + p.attributes.item(1).name",
                "idclass",
            ),
            ("p.attributes.title.value", "t"),
            (
                "p.attributes['data-x'] === p.getAttributeNode('data-x')",
                "true",
            ),
            ("p.attributes.getNamedItem('TITLE').value", "t"),
            (
                "p.attributes[4] === undefined && p.attributes.item(4) === null",
                "true",
            ),
            (
                "Object.getOwnPropertyNames(p.attributes).join()",
                "0,1,2,3,id,class,title,data-x",
            ),
            (
                "p.setAttribute('lang', 'de'); p.attributes.length + p.attributes[4].value",
                "5de",
            ),
            (
                "p.removeAttribute('id'); p.attributes.length + p.attributes[0].name",
                "4class",
            ),
            (
                "Object.getPrototypeOf(p.attributes) === NamedNodeMap.prototype",
                "true",
            ),
            (
                "try { new NamedNodeMap(); 'nein' } catch (e) { e.name }",
                "TypeError",
            ),
        ],
    );
}

#[test]
fn attr_nodes_describe_themselves() {
    let mut page = loaded(
        "<!DOCTYPE html><p id=p class=a>x</p>\
         <script>var p = document.getElementById('p'); var a = p.getAttributeNode('class');\
         </script>",
    );
    check(
        &mut page,
        &[
            ("a instanceof Attr && a instanceof Node", "true"),
            (
                "a.nodeType + ',' + a.nodeName + ',' + a.name + ',' + a.localName",
                "2,class,class,class",
            ),
            (
                "a.prefix === null && a.namespaceURI === null && a.specified",
                "true",
            ),
            (
                "a.ownerElement === p && a.ownerDocument === document",
                "true",
            ),
            (
                "a.parentNode === null && a.firstChild === null && a.hasChildNodes()",
                "false",
            ),
            ("a.value + a.nodeValue + a.textContent", "aaa"),
            ("p.getAttributeNode('class') === a", "true"),
            ("p.getAttributeNode('nichts')", "null"),
            // Werte gehen in beide Richtungen.
            ("p.className = 'b'; a.value", "b"),
            ("a.value = 'c'; p.className", "c"),
            ("a.nodeValue = 'd'; p.getAttribute('class')", "d"),
            ("a.textContent = 'e'; p.getAttribute('class')", "e"),
            ("a.nodeValue = null; p.getAttribute('class') === ''", "true"),
            // Entfernt behält das Attr seinen letzten Wert.
            (
                "p.setAttribute('class', 'f'); p.removeAttribute('class'); a.ownerElement",
                "null",
            ),
            ("a.value", "f"),
            ("a.value = 'g'; p.hasAttribute('class') + a.value", "falseg"),
        ],
    );
}

#[test]
fn attr_nodes_are_created_moved_and_removed() {
    let mut page = loaded(
        "<!DOCTYPE html><p id=p class=a>x</p><div id=d></div>\
         <script>var p = document.getElementById('p');\
         var d = document.getElementById('d');</script>",
    );
    check(
        &mut page,
        &[
            (
                "var n = document.createAttribute('TITLE'); n.name + n.value.length",
                "title0",
            ),
            (
                "n.ownerElement === null && n.ownerDocument === document",
                "true",
            ),
            ("n.value = 'x'; p.setAttributeNode(n)", "null"),
            (
                "p.title + (p.attributes.title === n) + (n.ownerElement === p)",
                "xtruetrue",
            ),
            // Ein Attr gehört höchstens einem Element.
            (
                "try { d.setAttributeNode(n); 'nein' } catch (e) { e.name }",
                "InUseAttributeError",
            ),
            ("p.setAttributeNode(n) === n", "true"),
            // Ein neues Attr mit demselben Namen tritt an die alte Stelle.
            (
                "var m = document.createAttribute('title'); m.value = 'y';\
              var old = p.setAttributeNode(m); old === n && n.ownerElement === null",
                "true",
            ),
            (
                "n.value + p.title + Array.from(p.attributes, a => a.name).join()",
                "xyid,class,title",
            ),
            (
                "p.removeAttributeNode(m) === m && m.ownerElement === null && !p.hasAttribute('title')",
                "true",
            ),
            (
                "try { p.removeAttributeNode(m); 'nein' } catch (e) { e.name }",
                "NotFoundError",
            ),
            (
                "try { p.removeAttributeNode(d); 'nein' } catch (e) { e.name }",
                "TypeError",
            ),
            ("d.setAttributeNode(n); d.title", "x"),
            // Namensräume.
            (
                "var x = document.createAttributeNS('http://www.w3.org/1999/xlink', 'xl:href');\
              x.prefix + ',' + x.localName + ',' + x.name + ',' + x.namespaceURI",
                "xl,href,xl:href,http://www.w3.org/1999/xlink",
            ),
            (
                "x.value = 'u'; d.setAttributeNodeNS(x); d.getAttributeNS('http://www.w3.org/1999/xlink', 'href')",
                "u",
            ),
            (
                "d.getAttributeNodeNS('http://www.w3.org/1999/xlink', 'href') === x",
                "true",
            ),
            (
                "d.attributes.getNamedItemNS('http://www.w3.org/1999/xlink', 'href') === x",
                "true",
            ),
            (
                "d.attributes.removeNamedItemNS('http://www.w3.org/1999/xlink', 'href') === x",
                "true",
            ),
            (
                "try { d.attributes.removeNamedItem('fehlt'); 'nein' } catch (e) { e.name }",
                "NotFoundError",
            ),
            (
                "d.attributes.setNamedItem(document.createAttribute('lang')); d.hasAttribute('lang')",
                "true",
            ),
            // Ungültige Namen.
            (
                "try { document.createAttribute('a b'); 'nein' } catch (e) { e.name }",
                "InvalidCharacterError",
            ),
            ("document.createAttribute('1a').name", "1a"),
            (
                "try { document.createAttributeNS(null, 'a:b'); 'nein' } catch (e) { e.name }",
                "NamespaceError",
            ),
            (
                "try { document.createAttributeNS('urn:x', 'xmlns'); 'nein' } catch (e) { e.name }",
                "NamespaceError",
            ),
            (
                "try { document.createAttribute(); 'nein' } catch (e) { e.name }",
                "TypeError",
            ),
        ],
    );
}

#[test]
fn attr_nodes_take_part_in_node_operations() {
    let mut page = loaded(
        "<!DOCTYPE html><div id=d a=1 b=2><p id=p c=3></p></div>\
         <script>var d = document.getElementById('d'); var p = document.getElementById('p');\
         var a = d.getAttributeNode('a'); var b = d.getAttributeNode('b');\
         var c = p.getAttributeNode('c');</script>",
    );
    check(
        &mut page,
        &[
            // Attr unter demselben Element: Reihenfolge der Liste.
            ("a.compareDocumentPosition(b)", "36"),
            ("b.compareDocumentPosition(a)", "34"),
            (
                "d.compareDocumentPosition(a) + ',' + a.compareDocumentPosition(d)",
                "20,10",
            ),
            // Ein Attr am Vorfahren liegt vor den Nachkommen, enthält sie aber nicht.
            (
                "a.compareDocumentPosition(p) + ',' + p.compareDocumentPosition(a)",
                "4,2",
            ),
            (
                "a.compareDocumentPosition(c) + ',' + c.compareDocumentPosition(a)",
                "4,2",
            ),
            ("a.compareDocumentPosition(a)", "0"),
            (
                "var free = document.createAttribute('f'); (a.compareDocumentPosition(free) & 1) === 1",
                "true",
            ),
            ("d.contains(a)", "false"),
            // Kopien und Gleichheit.
            (
                "var k = a.cloneNode(); k !== a && k.value + k.name + (k.ownerElement === null)",
                "1atrue",
            ),
            ("k.isEqualNode(a) && !k.isEqualNode(b)", "true"),
            ("d.cloneNode().getAttributeNode('a') !== a", "true"),
            ("d.isEqualNode(d.cloneNode(true))", "true"),
            (
                "var imp = document.importNode(a); imp.value + (imp !== a)",
                "1true",
            ),
            // Attr sind keine Kinder.
            (
                "try { d.appendChild(a); 'nein' } catch (e) { e.name }",
                "HierarchyRequestError",
            ),
            (
                "try { a.appendChild(document.createTextNode('x')); 'nein' } catch (e) { e.name }",
                "HierarchyRequestError",
            ),
            ("a.getRootNode() === a && a.isConnected", "false"),
            ("a.baseURI", "file:///t/a.html"),
            ("d.attributes.length", "3"),
        ],
    );
}

#[test]
fn attribute_names_hide_uppercase_in_html() {
    let mut page = loaded(
        "<!DOCTYPE html><div id=d></div>\
         <script>var d = document.getElementById('d');\
         d.setAttributeNS(null, 'Foo', '1'); d.setAttribute('bar', '2');\
         d.setAttributeNS('urn:x', 'p:baz', '3'); d.setAttributeNS('urn:y', 'p:baz', '4');\
         var svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');\
         svg.setAttributeNS(null, 'viewBox', '0');</script>",
    );
    check(
        &mut page,
        &[
            (
                "Object.getOwnPropertyNames(d.attributes).join()",
                "0,1,2,3,4,id,bar,p:baz",
            ),
            (
                "d.attributes.Foo === undefined && d.attributes.item(1).name",
                "Foo",
            ),
            ("d.attributes['p:baz'].value", "3"),
            (
                "Object.getOwnPropertyNames(svg.attributes).join()",
                "0,viewBox",
            ),
            ("svg.attributes.viewBox.value", "0"),
            // Nur die unterstützten Namen selbst sind Eigenschaften, auch
            // wenn `getNamedItem` an HTML-Elementen klein schreibt.
            (
                "d.attributes.ID === undefined && !('ID' in d.attributes) \
              && Object.getOwnPropertyDescriptor(d.attributes, 'BAR') === undefined \
              && d.attributes.getNamedItem('ID').value",
                "d",
            ),
            ("svg.attributes.viewbox === undefined", "true"),
            ("'bar' in d.attributes && !('Foo' in d.attributes)", "true"),
            // Benannte Eigenschaften lassen sich nicht setzen.
            ("d.attributes.bar = 5; d.attributes.bar.value", "2"),
            (
                "(function () { 'use strict'; try { d.attributes.bar = 5; return 'nein' } \
              catch (e) { return e.name } })()",
                "TypeError",
            ),
            ("delete d.attributes.bar", "false"),
        ],
    );
}

#[test]
fn attr_nodes_cost_memory() {
    let small = Scripting {
        dom_bytes: 1 << 20,
        ..VIRTUAL
    };
    // Neue Attr, leere und kopierte mit langem Wert.
    for source in [
        "var keep = []; for (;;) keep.push(document.createAttribute('a'));",
        "var keep = []; var a = document.createAttribute('a'); a.value = 'x'.repeat(1000);\
         for (;;) keep.push(a.cloneNode());",
    ] {
        let html = format!(
            "<!DOCTYPE html><body><script>var log = ['an'];</script>\
             <script>{source}</script><script>log.push('nie')</script>"
        );
        let mut page = load_files(&[("a.html", html.as_bytes())], small);
        assert_eq!(page.run_until_idle(f64::INFINITY), None);
        assert_eq!(
            reports(&page),
            [report(
                ReportKind::OutOfMemory,
                "Speicher der Seite erschöpft"
            )],
            "{source}"
        );
        assert!(page.document().len() < 40_000, "{source}");
    }
}

#[test]
fn detached_attr_values_stay_charged() {
    let small = Scripting {
        dom_bytes: 1 << 20,
        ..VIRTUAL
    };
    // Ein Attr, der beim Entfernen oder Ersetzen des Attributs dessen Wert
    // behält, bezahlt ihn weiter.
    for source in [
        "for (var i = 0; i < 50; i++) { d.setAttribute('a', v); d.getAttributeNode('a'); \
         d.removeAttribute('a'); }",
        "for (var i = 0; i < 50; i++) { d.setAttribute('a', v); \
         d.setAttributeNode(document.createAttribute('a')); }",
        "for (var i = 0; i < 50; i++) { d.dataset.x = v; d.getAttributeNode('data-x'); \
         delete d.dataset.x; }",
    ] {
        let html = format!(
            "<!DOCTYPE html><body><script>var log = ['an']; var d = document.body;\
             var v = 'x'.repeat(100000);</script>\
             <script>{source}</script><script>log.push('nie')</script>"
        );
        let mut page = load_files(&[("a.html", html.as_bytes())], small);
        assert_eq!(page.run_until_idle(f64::INFINITY), None);
        assert_eq!(log(&mut page), "an", "{source}");
        assert_eq!(
            reports(&page),
            [report(
                ReportKind::OutOfMemory,
                "Speicher der Seite erschöpft"
            )],
            "{source}"
        );
    }
    // Wandert derselbe Wert zwischen Attr und Element hin und her, kostet
    // er nicht mehr.
    let mut page = load_files(
        &[(
            "a.html",
            b"<!DOCTYPE html><body><script>var log = []; var d = document.body;\
              var a = document.createAttribute('a'); a.value = 'x'.repeat(100000);\
              var b = a.cloneNode();\
              for (var i = 0; i < 100; i++) { d.setAttributeNode(a); d.removeAttributeNode(a);\
              d.setAttributeNode(a); d.setAttributeNode(b); d.attributes.removeNamedItem('a'); }\
              log.push(a.value.length === b.value.length && d.attributes.length === 0)</script>",
        )],
        small,
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "true");
    assert_eq!(reports(&page), []);
}
