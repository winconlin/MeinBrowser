//! `click()` mit Aktivierung, `checked`, Fokus und `location` (Schritt
//! 19c).

use super::{check, eval, load, loaded, log};

#[test]
fn checkboxes_toggle_on_click() {
    let mut page = loaded(
        "<!DOCTYPE html><input type=checkbox id=c><input type=checkbox id=d disabled>\
         <script>var log = []; var c = document.getElementById('c');\
         c.oninput = e => log.push('input:' + e.isTrusted + e.bubbles + e.composed + c.checked);\
         c.onchange = e => log.push('change:' + e.bubbles + e.composed);</script>",
    );
    check(
        &mut page,
        &[
            (
                "c.onclick = e => log.push('click:' + c.checked + e.isTrusted + e.composed + \
                 (e instanceof MouseEvent) + e.detail + (e.view === window)); \
                 c.click(); log.join()",
                "click:truefalsetruetrue1true,input:truetruetruetrue,change:truefalse",
            ),
            // Ein abgebrochenes `click` holt den alten Zustand zurück.
            (
                "log = []; c.indeterminate = true; c.onclick = e => { log.push(c.checked, c.indeterminate); \
                 e.preventDefault() }; c.click(); [log.join(), c.checked, c.indeterminate].join()",
                "false,false,true,true",
            ),
            // Auch `dispatchEvent` aktiviert, aber nur mit einem MouseEvent.
            (
                "c.onclick = null; log = []; c.dispatchEvent(new MouseEvent('click')); \
                 var after = c.checked; c.dispatchEvent(new Event('click')); \
                 [after, c.checked, log.join()].join()",
                "false,false,input:truetruetruefalse,change:truefalse",
            ),
            // Deaktiviert tut `click()` nichts; ein versandtes `click` schaltet.
            (
                "var d = document.getElementById('d'); d.click(); var first = d.checked; \
                 d.dispatchEvent(new MouseEvent('click')); first + ',' + d.checked",
                "false,true",
            ),
            // Ohne Dokument schaltet sie, ohne `input` und `change`.
            (
                "var x = document.createElement('input'); x.type = 'checkbox'; var n = 0; \
                 x.onchange = () => n++; x.click(); x.checked + ',' + n",
                "true,0",
            ),
            // Ein `click` an einem Kind steigt auf, aktiviert aber nur bis
            // zum ersten Element mit Verhalten.
            (
                "var l = document.createElement('label'); var y = l.appendChild(document.createElement('input')); \
                 y.type = 'checkbox'; document.body.appendChild(l); \
                 var s = y.appendChild(document.createElement('span')); s.click(); y.checked",
                "true",
            ),
        ],
    );
}

#[test]
fn checked_follows_the_attribute_until_set() {
    let mut page = loaded(
        "<!DOCTYPE html><input type=checkbox id=c checked><script>var c = document.getElementById('c');</script>",
    );
    check(
        &mut page,
        &[
            (
                "var a = c.checked; c.removeAttribute('checked'); var b = c.checked; \
                 c.defaultChecked = true; [a, b, c.checked].join()",
                "true,false,true",
            ),
            (
                "c.checked = false; c.setAttribute('checked', ''); \
                 [c.checked, c.cloneNode().checked, document.querySelectorAll(':checked').length].join()",
                "false,false,0",
            ),
        ],
    );
}

#[test]
fn radios_check_one_per_group() {
    let mut page = loaded(
        "<!DOCTYPE html><input type=radio name=r id=a checked><input type=radio name=r id=b>\
         <form><input type=radio name=r id=f></form><input type=radio name=s id=o>\
         <script>var a = document.getElementById('a'), b = document.getElementById('b'),\
         f = document.getElementById('f'), o = document.getElementById('o');\
         function state() { return [a, b, f, o].map(x => +x.checked).join('') }</script>",
    );
    check(
        &mut page,
        &[
            ("b.click(); state()", "0100"),
            ("f.checked = true; o.click(); state()", "0111"),
            // Abgebrochen ist wieder das vorher gewählte gewählt.
            (
                "a.onclick = e => e.preventDefault(); a.click(); state()",
                "0111",
            ),
            ("a.checked = true; state()", "1011"),
            // Ein schon gewähltes Radio bleibt nach dem Abbruch gewählt.
            ("a.click(); state()", "1011"),
            // Ohne Vorgänger nimmt der Abbruch die Wahl zurück.
            (
                "var x = document.createElement('input'); x.type = 'radio'; \
                 x.onclick = e => e.preventDefault(); x.click(); x.checked",
                "false",
            ),
        ],
    );
}

#[test]
fn links_jump_to_fragments() {
    let mut page = load(
        "<!DOCTYPE html><a id=l href='#ziel'>x</a><a id=o href='other.html'>y</a>\
         <a id=b href='#neu' target=_blank>z</a>\
         <script>var log = []; onhashchange = e => log.push(e.constructor.name, e.isTrusted, \
         e.oldURL.split('/').pop(), e.newURL.split('/').pop());\
         document.getElementById('l').click(); log.push(location.hash);\
         document.getElementById('o').click(); document.getElementById('b').click();\
         log.push(location.hash, document.URL.split('/').pop())</script>",
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(
        log(&mut page),
        "#ziel,#ziel,a.html#ziel,HashChangeEvent,true,a.html,a.html#ziel"
    );
}

#[test]
fn location_reads_and_moves_to_fragments() {
    let mut page = load(
        "<!DOCTYPE html><script>var log = []; onhashchange = e => log.push(e.newURL.split('#')[1]);\
         function name(f) { try { f(); return 'nein' } catch (e) { return e.name } }</script>",
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    check(
        &mut page,
        &[
            (
                "[location.href, location.protocol, location.host, location.pathname, location.search, \
                 location.hash, location.origin, String(location), location === document.location, \
                 Object.getOwnPropertyNames(location).length].join()",
                "file:///t/a.html,file:,,/t/a.html,,,null,file:///t/a.html,true,9",
            ),
            (
                "location.hash = 'eins'; var a = location.href; location.hash = '#eins'; \
                 location.href = '#zwei'; window.location = '#drei'; location.assign('a.html#vier'); \
                 location.hash = ''; [a, location.href, document.URL].join()",
                "file:///t/a.html#eins,file:///t/a.html#,file:///t/a.html#",
            ),
            (
                "[name(() => location.assign('b.html')), name(() => location.reload()), \
                 name(() => { location.search = 'x' }), name(() => location.replace('http://[')), \
                 name(() => { location.protocol = '1x' }), location.href].join()",
                "nein,nein,nein,SyntaxError,SyntaxError,file:///t/a.html#",
            ),
        ],
    );
    // Ein anderes Dokument im obersten Fenster lädt der Einbetter.
    assert_eq!(
        page.requested_navigation().map(|url| url.href()),
        Some("file:///t/a.html?x#".to_owned())
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    // Je geändertes Fragment eine Task, in der Reihenfolge der Sprünge.
    assert_eq!(log(&mut page), "eins,zwei,drei,vier,");
    assert_eq!(eval(&mut page, "document.baseURI"), "file:///t/a.html#");
}

#[test]
fn focus_moves_between_elements() {
    let mut page = loaded(
        "<!DOCTYPE html><input id=a><button id=b>b</button><div id=d>d</div>\
         <div id=t tabindex=-1></div><button id=x disabled></button>\
         <button id=y disabled tabindex=0></button><input type=hidden id=h tabindex=0>\
         <script>var log = []; var a = document.getElementById('a'), b = document.getElementById('b');\
         for (var type of ['focus', 'blur', 'focusin', 'focusout']) {\
           document.addEventListener(type, e => log.push(e.type + ':' + e.target.id + '>' + \
             (e.relatedTarget ? e.relatedTarget.id : '') + (e instanceof FocusEvent) + e.isTrusted), true);\
         }</script>",
    );
    check(
        &mut page,
        &[
            (
                "[document.activeElement === document.body, document.hasFocus()].join()",
                "true,true",
            ),
            (
                "a.focus(); a.focus(); b.focus({ preventScroll: true }); \
                 [log.join(' '), document.activeElement.id].join('|')",
                "focus:a>truetrue focusin:a>truetrue blur:a>btruetrue focusout:a>btruetrue \
                 focus:b>atruetrue focusin:b>atruetrue|b",
            ),
            // Nicht fokussierbar: `div` ohne `tabindex`, deaktiviert, auch
            // mit `tabindex`, und ein verstecktes `input` mit `tabindex`.
            (
                "log = []; for (var id of ['d', 'x', 'y', 'h']) document.getElementById(id).focus(); \
                 a.blur(); document.activeElement.id + log.length",
                "b0",
            ),
            (
                "document.getElementById('t').focus(); var t = document.activeElement.id; \
                 log = []; document.activeElement.blur(); \
                 [t, document.activeElement === document.body, log.join(' ')].join()",
                "t,true,blur:t>truetrue focusout:t>truetrue",
            ),
            // Entfernt oder deaktiviert ist wieder der Viewport fokussiert,
            // ohne Ereignisse.
            (
                "a.focus(); log = []; a.remove(); var removed = document.activeElement === document.body; \
                 b.focus(); b.disabled = true; \
                 [removed, document.activeElement === document.body, log.join(' ')].join()",
                "true,true,focus:b>truetrue focusin:b>truetrue",
            ),
            (
                "var n = 0; b.disabled = false; b.onfocus = () => { n++; b.focus() }; b.focus(); n",
                "1",
            ),
            // Während `blur` ist schon der Viewport fokussiert; `blur()`
            // dort tut nichts.
            (
                "var m = [], c = document.body.appendChild(document.createElement('input')); c.focus(); \
                 c.onblur = () => { m.push(document.activeElement === document.body); c.blur() }; \
                 c.blur(); [m.join(), document.activeElement === document.body].join()",
                "true,true",
            ),
        ],
    );
}
