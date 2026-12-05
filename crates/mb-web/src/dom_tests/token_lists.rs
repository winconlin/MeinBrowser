//! `DOMTokenList` an `classList` und den HTML-Elementen (Schritt 19b).

use super::{ReportKind, Scripting, VIRTUAL, check, load_files, loaded, report, reports};

#[test]
fn class_list_follows_the_attribute() {
    let mut page = loaded(
        "<!DOCTYPE html><p id=p class='  a b\ta '>x</p>\
         <script>var p = document.getElementById('p'); var list = p.classList;</script>",
    );
    check(
        &mut page,
        &[
            (
                "Object.prototype.toString.call(list)",
                "[object DOMTokenList]",
            ),
            (
                "list === p.classList && list instanceof DOMTokenList",
                "true",
            ),
            ("list.length + ',' + list[0] + ',' + list.item(1)", "2,a,b"),
            ("list[2] === undefined && list.item(2) === null", "true"),
            (
                "list.value + '|' + list + '|' + list.toString()",
                "  a b\ta |  a b\ta |  a b\ta ",
            ),
            (
                "[...list].join() + ',' + Array.from(list.keys()).join()",
                "a,b,0,1",
            ),
            (
                "var seen = []; list.forEach((t, i) => seen.push(i + t)); seen.join()",
                "0a,1b",
            ),
            (
                "list.contains('a') + ',' + list.contains('A') + ',' + list.contains('')",
                "true,false,false",
            ),
            // Änderungen schreiben die Liste zurück.
            ("list.add('c', 'a'); p.className", "a b c"),
            ("list.remove('a', 'x'); p.className", "b c"),
            ("list.toggle('b') + ',' + p.className", "false,c"),
            ("list.toggle('d') + ',' + p.className", "true,c d"),
            (
                "list.toggle('d', true) + ',' + list.toggle('e', false) + ',' + p.className",
                "true,false,c d",
            ),
            ("list.replace('c', 'z') + ',' + p.className", "true,z d"),
            ("list.replace('x', 'y') + ',' + p.className", "false,z d"),
            ("list.replace('z', 'd') + ',' + p.className", "true,d"),
            // Das Attribut ändert die Liste.
            (
                "p.setAttribute('class', 'q r q'); list.length + list.value",
                "2q r q",
            ),
            ("list.value = 'v  w'; p.getAttribute('class')", "v  w"),
            (
                "p.removeAttribute('class'); list.length + '|' + list.value + '|'",
                "0||",
            ),
            // Ohne Attribut und ohne Wörter bleibt alles, wie es ist.
            (
                "list.remove('x'); list.add(); p.hasAttribute('class')",
                "false",
            ),
            (
                "p.setAttribute('class', ' a  a '); list.add(); p.getAttribute('class')",
                "a",
            ),
            (
                "p.setAttribute('class', ''); list.remove('x'); p.getAttribute('class') === ''",
                "true",
            ),
        ],
    );
}

#[test]
fn token_lists_throw_like_the_standard() {
    let mut page = loaded(
        "<!DOCTYPE html><p id=p class=a>x</p>\
         <script>var p = document.getElementById('p'); var list = p.classList;\
         function name(f) { try { f(); return 'nein' } catch (e) { return e.name } }</script>",
    );
    check(
        &mut page,
        &[
            ("name(() => list.add(''))", "SyntaxError"),
            ("name(() => list.add('a b'))", "InvalidCharacterError"),
            ("name(() => list.add('x', ''))", "SyntaxError"),
            ("name(() => list.remove('\\t'))", "InvalidCharacterError"),
            ("name(() => list.toggle(''))", "SyntaxError"),
            ("name(() => list.replace('a b', ''))", "SyntaxError"),
            (
                "name(() => list.replace('a', 'b c'))",
                "InvalidCharacterError",
            ),
            ("name(() => list.supports('a'))", "TypeError"),
            ("name(() => list.item())", "TypeError"),
            ("name(() => list.toggle())", "TypeError"),
            ("name(() => new DOMTokenList())", "TypeError"),
            // Nach einem Fehler bleibt das Attribut.
            ("p.className", "a"),
            // Die Argumente werden vor dem Prüfen umgewandelt.
            (
                "var log = []; name(() => list.add({ toString() { log.push(1); return 'x' } }, '', \
              { toString() { log.push(2); return 'y' } })) + log.join()",
                "SyntaxError1,2",
            ),
            ("p.className", "a"),
            // Ohne gültiges `this` ein TypeError.
            (
                "name(() => DOMTokenList.prototype.add.call(p, 'x'))",
                "TypeError",
            ),
            (
                "name(() => Object.getOwnPropertyDescriptor(HTMLAnchorElement.prototype, \
              'relList').get.call(document.createElement('form')))",
                "TypeError",
            ),
        ],
    );
}

#[test]
fn token_list_setters_forward_to_value() {
    let mut page = loaded(
        "<!DOCTYPE html><p id=p class=a>x</p>\
         <script>var p = document.getElementById('p');</script>",
    );
    check(
        &mut page,
        &[
            (
                "var list = p.classList; p.classList = 'b c'; p.className + (p.classList === list)",
                "b ctrue",
            ),
            (
                "(function () { 'use strict'; p.classList = 'd'; return p.className })()",
                "d",
            ),
            // [[Get]] und [[Set]] gehen durch überschriebene Eigenschaften.
            (
                "var fake = { value: 'alt' }; var desc = Object.getOwnPropertyDescriptor(\
              Element.prototype, 'classList');\
              Object.defineProperty(p, 'classList', { get: () => fake, set: desc.set, \
              configurable: true });\
              p.classList = 'neu'; fake.value + ',' + p.className",
                "neu,d",
            ),
            (
                "Object.defineProperty(p, 'classList', { get: () => 5, set: desc.set, \
              configurable: true });\
              try { p.classList = 'x'; 'nein' } catch (e) { e.name }",
                "TypeError",
            ),
            ("try { desc.set.call(p) } catch (e) { e.name }", "TypeError"),
            ("delete p.classList; p.classList.value", "d"),
        ],
    );
}

#[test]
fn html_elements_have_their_token_lists() {
    let mut page = loaded(
        "<!DOCTYPE html><script>var log = [];\
         function list(tag, idl) { return document.createElement(tag)[idl]; }</script>",
    );
    check(
        &mut page,
        &[
            (
                "['a', 'area', 'form', 'link'].map(t => list(t, 'relList') instanceof DOMTokenList).join()",
                "true,true,true,true",
            ),
            (
                "var a = document.createElement('a'); a.relList.add('noopener'); a.rel",
                "noopener",
            ),
            (
                "a.relList.supports('NoOpener') + ',' + a.relList.supports('stylesheet')",
                "true,false",
            ),
            (
                "var l = document.createElement('link'); l.relList.value = 'stylesheet'; \
              l.getAttribute('rel') + l.relList.supports('alternate') + l.relList.supports('preload')",
                "stylesheettruefalse",
            ),
            (
                "l.sizes.add('16x16', '32x32'); l.getAttribute('sizes')",
                "16x16 32x32",
            ),
            (
                "try { l.sizes.supports('x') } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "l.blocking.supports('render') + ',' + list('script', 'blocking').supports('RENDER') \
              + ',' + list('style', 'blocking').supports('x')",
                "true,true,false",
            ),
            (
                "var f = document.createElement('iframe'); f.sandbox = 'allow-scripts'; \
              f.getAttribute('sandbox') + f.sandbox.supports('allow-same-origin')",
                "allow-scriptstrue",
            ),
            (
                "var o = document.createElement('output'); o.htmlFor.add('a', 'b'); o.getAttribute('for')",
                "a b",
            ),
            (
                "try { o.htmlFor.supports('a') } catch (e) { e.name }",
                "TypeError",
            ),
            // Jede Liste gehört zu ihrem Attribut.
            ("l.relList !== l.sizes && l.relList === l.relList", "true"),
            (
                "'relList' in document.createElement('div') || 'sandbox' in document.createElement('a')",
                "false",
            ),
            (
                "Object.getOwnPropertyDescriptor(HTMLLinkElement.prototype, 'sizes').set.name",
                "set sizes",
            ),
            // `classList` gibt es an jedem Element.
            (
                "var svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg'); \
              svg.classList.add('k'); svg.getAttribute('class')",
                "k",
            ),
        ],
    );
}

#[test]
fn long_token_lists_cost_work() {
    let small = Scripting {
        task_steps: 300_000,
        ..VIRTUAL
    };
    let mut page = load_files(
        &[(
            "a.html",
            b"<!DOCTYPE html><p id=p>x</p><script>var log = [];\
              var p = document.getElementById('p');\
              p.className = 'x '.repeat(200000);</script>\
              <script>for (var i = 0; i < 1000; i++) p.classList.length; log.push('nie');</script>\
              <script>for (var i = 0; i < 1000; i++) p.classList.contains('y');</script>\
              <script>var l = p.classList; for (var i = 0; i < 1000; i++) l[0];</script>\
              <script>for (var i = 0; i < 1000; i++) l.toggle('x', true);</script>",
        )],
        small,
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    let exhausted = report(ReportKind::Exhausted, "Arbeitsschritte der Task verbraucht");
    assert_eq!(
        reports(&page),
        [
            exhausted.clone(),
            exhausted.clone(),
            exhausted.clone(),
            exhausted
        ]
    );
}
