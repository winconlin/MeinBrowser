//! Die Sammlungen des Dokuments und `getElementsByName` (Schritt 19b).

use super::{ReportKind, Scripting, VIRTUAL, check, load_files, loaded, report, reports};

#[test]
fn document_collections_are_live() {
    let mut page = loaded(
        "<!DOCTYPE html><img id=i1><a id=a1 href=x name=n1>1</a><a id=a2>2</a>\
         <a id=a3 name=n3>3</a><map><area id=r1 href=y><area id=r2></map>\
         <form id=f1 name=fn></form><embed id=e1><object><embed id=e2></object>\
         <svg><a href=s id=sa></a><script id=ss></script></svg>\
         <script id=s1>function ids(c) { return Array.from(c, e => e.id).join() }</script>",
    );
    check(
        &mut page,
        &[
            ("ids(document.images)", "i1"),
            ("ids(document.links)", "a1,r1"),
            ("ids(document.anchors)", "a1,a3"),
            ("ids(document.forms)", "f1"),
            ("ids(document.embeds)", "e1,e2"),
            ("ids(document.scripts)", "s1"),
            ("document.applets.length", "0"),
            // [SameObject], `plugins` ist `embeds`.
            (
                "document.images === document.images && document.plugins === document.embeds",
                "true",
            ),
            (
                "document.forms instanceof HTMLCollection && document.forms.fn.id",
                "f1",
            ),
            (
                "document.anchors.n3.id + document.forms.namedItem('f1').id",
                "a3f1",
            ),
            // Lebend.
            (
                "var imgs = document.images; document.body.appendChild(document.createElement('img'));\
              imgs.length",
                "2",
            ),
            (
                "document.getElementById('a2').setAttribute('href', ''); ids(document.links)",
                "a1,a2,r1",
            ),
            (
                "document.getElementById('a1').removeAttribute('name'); ids(document.anchors)",
                "a3",
            ),
            (
                "var f = document.forms; document.getElementById('f1').remove(); f.length",
                "0",
            ),
            // Nur am Dokument.
            (
                "'images' in document.body || 'images' in document.createElement('div')",
                "false",
            ),
            (
                "try { Object.getOwnPropertyDescriptor(Document.prototype, 'images').get.call(document.body); 'nein' } \
              catch (e) { e.name }",
                "TypeError",
            ),
        ],
    );
}

#[test]
fn get_elements_by_name_finds_html_elements() {
    let mut page = loaded(
        "<!DOCTYPE html><div id=d1 name=x></div><input id=i1 name=x><p id=p1 name=y></p>\
         <span id=s1 name=X></span><svg><g id=g1 name=x></g></svg><p id=p2 name=''></p>\
         <script>function ids(c) { return Array.from(c, e => e.id).join() }</script>",
    );
    check(
        &mut page,
        &[
            ("var x = document.getElementsByName('x'); ids(x)", "d1,i1"),
            (
                "x instanceof NodeList && Object.prototype.toString.call(x)",
                "[object NodeList]",
            ),
            ("x === document.getElementsByName('x')", "true"),
            (
                "x !== document.getElementsByName('X') && ids(document.getElementsByName('X'))",
                "s1",
            ),
            ("ids(document.getElementsByName(''))", "p2"),
            ("document.getElementsByName('nichts').length", "0"),
            // Lebend.
            (
                "document.getElementById('p1').setAttribute('name', 'x'); ids(x)",
                "d1,i1,p1",
            ),
            ("document.getElementById('d1').remove(); ids(x)", "i1,p1"),
            (
                "var n = document.createElementNS('http://www.w3.org/2000/svg', 'g'); \
              n.setAttribute('name', 'x'); document.body.append(n); x.length",
                "2",
            ),
            (
                "[...x].map(e => e.localName).join() + ',' + x.item(0).id + ',' + x[1].id",
                "input,p,i1,p1",
            ),
            (
                "try { document.getElementsByName(); 'nein' } catch (e) { e.name }",
                "TypeError",
            ),
            ("'getElementsByName' in document.body", "false"),
        ],
    );
}

#[test]
fn document_collections_cost_work() {
    let small = Scripting {
        task_steps: 300_000,
        ..VIRTUAL
    };
    let mut page = load_files(
        &[(
            "a.html",
            b"<!DOCTYPE html><body><script>var log = [];\
              for (var i = 0; i < 2000; i++) document.body.appendChild(document.createElement('a'));\
              log.push('da');</script>\
              <script>for (var i = 0; i < 100000; i++) { document.body.firstChild.remove(); \
              document.body.append(document.createElement('a')); document.links.length; }</script>\
              <script>var n = document.getElementsByName('x'); for (var i = 0; i < 100000; i++) \
              { document.body.append(document.createElement('b')); n.length; }</script>",
        )],
        small,
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    let exhausted = report(ReportKind::Exhausted, "Arbeitsschritte der Task verbraucht");
    assert_eq!(reports(&page), [exhausted.clone(), exhausted]);
}
