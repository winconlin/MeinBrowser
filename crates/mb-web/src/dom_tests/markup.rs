//! `innerHTML`, `outerHTML` und die `insertAdjacent…()`-Methoden
//! (Schritt 19c).

use super::{ReportKind, Scripting, VIRTUAL, check, load_files, loaded, log, report, reports};

#[test]
fn inner_and_outer_html_serialize() {
    let mut page = loaded(
        "<!DOCTYPE html><div id=d title='a\"&amp;b'>x &lt; y<br><!--c--><p>t</p></div>\
         <template id=t><b>in</b></template>\
         <script id=s type=text/plain>if (a < b) {}</script><noscript>&lt;i&gt;</noscript><script>var log = []</script>",
    );
    check(
        &mut page,
        &[
            (
                "document.getElementById('d').innerHTML",
                "x &lt; y<br><!--c--><p>t</p>",
            ),
            (
                "document.getElementById('d').outerHTML",
                "<div id=\"d\" title=\"a&quot;&amp;b\">x &lt; y<br><!--c--><p>t</p></div>",
            ),
            ("document.getElementById('t').innerHTML", "<b>in</b>"),
            ("document.getElementById('s').innerHTML", "if (a < b) {}"),
            ("document.querySelector('noscript').innerHTML", "&lt;i&gt;"),
            ("document.querySelector('br').outerHTML", "<br>"),
            (
                "var e = document.createElementNS('http://www.w3.org/2000/svg', 'svg:g'); \
                 e.setAttributeNS('http://www.w3.org/1999/xlink', 'xl:href', '#a'); \
                 e.outerHTML",
                "<g xlink:href=\"#a\"></g>",
            ),
            (
                "var p = document.createElement('pre'); p.textContent = '\\u00a0'; p.innerHTML",
                "&nbsp;",
            ),
        ],
    );
}

#[test]
fn inner_html_parses_in_context() {
    let mut page = loaded(
        "<!DOCTYPE html><div id=d><i>old</i></div><table><tbody id=b></tbody></table>\
         <template id=t></template>\
         <script>var log = []; var d = document.getElementById('d'); var old = d.firstChild;</script>",
    );
    check(
        &mut page,
        &[
            (
                "d.innerHTML = '<p>a<b>b</p>c'; d.innerHTML + ',' + (old.parentNode === null)",
                "<p>a<b>b</b></p><b>c</b>,true",
            ),
            ("d.innerHTML = null; d.childNodes.length + d.innerHTML", "0"),
            ("d.innerHTML = undefined; d.innerHTML", "undefined"),
            (
                "var b = document.getElementById('b'); b.innerHTML = '<tr><td>1'; b.innerHTML",
                "<tr><td>1</td></tr>",
            ),
            (
                "var t = document.getElementById('t'); t.innerHTML = '<td>x'; \
                 t.childNodes.length + ',' + t.content.firstChild.localName",
                "0,td",
            ),
            (
                "var x = document.createElement('textarea'); x.innerHTML = '<b>&amp;</b>'; \
                 x.firstChild.data",
                "<b>&</b>",
            ),
            // Skripte aus dem Markup laufen nie, auch nicht eingefügt.
            (
                "d.innerHTML = '<script>log.push(1)<\\/script>'; \
                 document.body.appendChild(d.firstChild); log.length",
                "0",
            ),
        ],
    );
}

#[test]
fn outer_html_replaces_the_element() {
    let mut page = loaded(
        "<!DOCTYPE html><div id=p><span id=s>x</span></div>\
         <script>function name(f) { try { f(); return 'nein' } catch (e) { return e.name } }</script>",
    );
    check(
        &mut page,
        &[
            (
                "var s = document.getElementById('s'); s.outerHTML = '<i>1</i>2'; \
                 document.getElementById('p').innerHTML + ',' + (s.parentNode === null)",
                "<i>1</i>2,true",
            ),
            (
                "var lone = document.createElement('b'); lone.outerHTML = '<i>'; lone.outerHTML",
                "<b></b>",
            ),
            (
                "name(() => { document.documentElement.outerHTML = '<html>' })",
                "NoModificationAllowedError",
            ),
            (
                "var f = document.createDocumentFragment(); var c = f.appendChild(document.createElement('b')); \
                 c.outerHTML = '<tr><td>x'; f.childNodes.length + ',' + f.firstChild.nodeName",
                "1,#text",
            ),
        ],
    );
}

#[test]
fn insert_adjacent_methods() {
    let mut page = loaded(
        "<!DOCTYPE html><div id=p><span id=s>x</span></div>\
         <script>function name(f) { try { f(); return 'nein' } catch (e) { return e.name } }\
         var p = document.getElementById('p'); var s = document.getElementById('s');</script>",
    );
    check(
        &mut page,
        &[
            (
                "s.insertAdjacentHTML('beforeBegin', '<i>1</i>'); \
                 s.insertAdjacentHTML('AFTERBEGIN', '2'); s.insertAdjacentHTML('beforeend', '<b>3'); \
                 s.insertAdjacentHTML('afterend', '4'); p.innerHTML",
                "<i>1</i><span id=\"s\">2x<b>3</b></span>4",
            ),
            (
                "name(() => s.insertAdjacentHTML('middle', 'x'))",
                "SyntaxError",
            ),
            (
                "name(() => document.documentElement.insertAdjacentHTML('afterend', 'x'))",
                "NoModificationAllowedError",
            ),
            (
                "name(() => document.createElement('a').insertAdjacentHTML('beforebegin', 'x'))",
                "NoModificationAllowedError",
            ),
            // Im Kontext `html` parst es wie in `body`.
            (
                "var h = document.createElement('html'); h.insertAdjacentHTML('afterbegin', '<td>x<p>y'); \
                 h.innerHTML",
                "x<p>y</p>",
            ),
            (
                "var e = document.createElement('em'); \
                 [s.insertAdjacentElement('afterend', e) === e, e.previousSibling === s, \
                  document.createElement('a').insertAdjacentElement('beforebegin', e), \
                  name(() => s.insertAdjacentElement('x', e)), \
                  name(() => s.insertAdjacentElement('afterend', document.createTextNode('t')))].join()",
                "true,true,,SyntaxError,TypeError",
            ),
            (
                "s.insertAdjacentText('afterbegin', '<0>'); \
                 [s.firstChild.data, document.createElement('a').insertAdjacentText('afterend', 'x'), \
                  name(() => s.insertAdjacentText('nope', 'x'))].join()",
                "<0>,,SyntaxError",
            ),
            (
                "name(() => s.insertAdjacentElement('afterbegin', p))",
                "HierarchyRequestError",
            ),
        ],
    );
}

/// Großes Markup bezahlt seine Knoten in Stücken, bevor es weiterparst:
/// Auch wenn jedes Zeichen viele Knoten anlegt, endet das Parsen an der
/// Grenze des Speichers.
#[test]
fn parsed_markup_is_charged_in_pieces() {
    let small = Scripting {
        dom_bytes: 1 << 20,
        ..VIRTUAL
    };
    for source in [
        "d.innerHTML = '<p>x</p>'.repeat(100000)",
        "d.insertAdjacentHTML('beforeend', '<span>'.repeat(300) + \
         '<b id=x>'.repeat(300).replace(/x/g, () => Math.random()) + '</span>x'.repeat(300))",
        "var c = d.appendChild(document.createElement('i')); c.outerHTML = 'y'.repeat(600000)",
    ] {
        let html = format!(
            "<!DOCTYPE html><body><div id=d></div><script>var log = ['an']; \
             var d = document.getElementById('d');</script>\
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
}
