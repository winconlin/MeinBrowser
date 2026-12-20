//! Formularzugeordnete Custom Elements (Schritte 22d-2a und 22d-2b): die
//! Kategorien, der Formularbesitzer mit `formAssociatedCallback`, die
//! Abschaltung mit `formDisabledCallback`, `formResetCallback`, `form`,
//! `labels` und `setFormValue()` an `ElementInternals`, der Wert beim
//! Absenden und die Gültigkeit mit `setValidity()`.

use super::{
    ReportKind, Scripting, VIRTUAL, check, eval, load_files, loaded, loaded_http, log, report,
    reports,
};

/// Ein formularzugeordnetes Custom Element `x-c`, das sich im Konstruktor
/// `ElementInternals` holt und seine Formular-Rückrufe in `log` an sich
/// schreibt, das Formular mit seinem `title`; dazu `x-p` ohne
/// `formAssociated`.
const CONTROL: &str = "class XC extends HTMLElement { static formAssociated = true; \
                       constructor() { super(); this.i = this.attachInternals(); this.log = []; } \
                       formAssociatedCallback(f) { this.log.push('a:' + (f ? f.title : null)); } \
                       formDisabledCallback(d) { this.log.push('d:' + d); } \
                       formResetCallback() { this.log.push('r'); } } \
                       customElements.define('x-c', XC); \
                       class XP extends HTMLElement {} customElements.define('x-p', XP);";

#[test]
fn form_associated_elements_join_the_form_categories() {
    let mut page = loaded(&format!(
        "<!DOCTYPE html><body><script>var log = []; {CONTROL}</script>\
         <form id=f title=F><fieldset id=fs><legend><x-c id=a name=n></x-c></legend>\
         <x-c id=b name=n></x-c><x-u name=n></x-u></fieldset><input id=c name=n></form>\
         <label id=l1 for=b>B</label><label id=l2><x-c id=d></x-c></label>\
         <table><form id=t><tr><td><x-c id=q></x-c></td></tr><tr><td><input id=r></td></tr>\
         </form></table>"
    ));
    check(
        &mut page,
        &[
            (
                "var f = document.getElementById('f'); var fs = document.getElementById('fs'); \
                 [[...f.elements].map(e => e.id).join(' '), \
                 [...fs.elements].map(e => e.id).join(' '), f.elements.n.length, \
                 f.elements.n instanceof RadioNodeList].join()",
                "fs a b c,a b,3,true",
            ),
            // Der Parser legt sie mit dem Konstruktor an; den Besitzer
            // bekommen sie beim Einfügen, nicht über den Zeiger auf das
            // `form`.
            (
                "var [a, b, d, q] = ['a', 'b', 'd', 'q'].map(id => document.getElementById(id)); \
                 [a.log.join(' '), b.log.join(' '), d.log.length, a.i.form === f, \
                 String(d.i.form), String(q.i.form), \
                 document.getElementById('r').form === document.getElementById('t')].join()",
                "a:F,a:F,0,true,null,null,true",
            ),
            (
                "var l1 = document.getElementById('l1'); var l2 = document.getElementById('l2'); \
                 [b.i.labels.length, b.i.labels[0] === l1, b.i.labels === b.i.labels, \
                 b.i.labels instanceof NodeList, l1.control === b, l2.control === d, \
                 d.i.labels[0] === l2, a.i.labels.length].join()",
                "1,true,true,true,true,true,true,0",
            ),
            // Ohne `formAssociated` werfen die Formularteile.
            (
                "var pi = new XP().attachInternals(); \
                 [() => pi.form, () => pi.labels, () => pi.setFormValue('')].map(f => { \
                 try { f(); return 'nein'; } catch (e) { return e.name; } }).join()",
                "NotSupportedError,NotSupportedError,NotSupportedError",
            ),
            // Abschalten: am Element, über das `fieldset`, nicht im ersten
            // `legend`; nur Änderungen melden.
            (
                "b.setAttribute('disabled', ''); var seen = [b.matches(':disabled'), \
                 b.matches(':enabled')]; fs.disabled = true; \
                 seen.push(a.matches(':enabled')); b.removeAttribute('disabled'); \
                 seen.push(b.matches(':disabled')); fs.disabled = false; \
                 [seen.join(' '), a.log.join(' '), b.log.join(' ')].join()",
                "true false true true,a:F,a:F d:true d:false",
            ),
            (
                "b.setAttribute('tabindex', '0'); b.setAttribute('disabled', ''); b.focus(); \
                 var focused = [document.activeElement === b]; b.removeAttribute('disabled'); \
                 b.focus(); focused.push(document.activeElement === b); focused.join()",
                "false,true",
            ),
            // Im Konstruktor eines Upgrades gehört es noch nicht dazu.
            (
                "var fs2 = document.createElement('fieldset'); \
                 fs2.innerHTML = '<x-late></x-late>'; document.body.append(fs2); \
                 var during = []; class XL extends HTMLElement { static formAssociated = true; \
                 constructor() { super(); during.push(fs2.elements.length); } } \
                 customElements.define('x-late', XL); [during.join(), fs2.elements.length].join()",
                "0,1",
            ),
            // Ein *customized built-in element* bleibt auch mit
            // `formAssociated` das eingebaute Element.
            (
                "class XI extends HTMLInputElement { static formAssociated = true; \
                 formAssociatedCallback() { log.push('falsch'); } } \
                 customElements.define('x-in', XI, { extends: 'input' }); \
                 var gf = document.createElement('form'); \
                 gf.innerHTML = '<input is=x-in name=q value=1>'; document.body.append(gf); \
                 var ni = new XI(); ni.name = 'r'; ni.value = '2'; gf.append(ni); \
                 var gd = new FormData(gf); \
                 [gd.get('q'), gd.get('r'), gf.elements.length, log.length].join()",
                "1,2,2,0",
            ),
        ],
    );
    assert_eq!(reports(&page), []);
}

#[test]
fn callbacks_follow_the_form_owner_and_the_disabled_state() {
    let mut page = loaded(&format!(
        "<!DOCTYPE html><body><script>var log = []; {CONTROL}</script><div id=box></div>"
    ));
    check(
        &mut page,
        &[
            // Nach dem Upgrade mit Besitzer und abgeschaltet.
            (
                "var box = document.getElementById('box'); \
                 box.innerHTML = '<form title=G><fieldset disabled><x-c id=e></x-c></fieldset>\
                 </form>'; document.getElementById('e').log.join(' ')",
                "a:G d:true",
            ),
            // Das Attribut `form`, IDs und Entfernen.
            (
                "box.innerHTML = '<form id=h1 title=T1></form><x-c id=p></x-c>\
                 <form id=h2 title=T2></form>'; var p = document.getElementById('p'); \
                 var h1 = document.getElementById('h1'); var h2 = document.getElementById('h2'); \
                 p.setAttribute('form', 'h1'); p.setAttribute('form', 'nein'); \
                 p.setAttribute('form', 'h2'); p.setAttribute('form', 'ziel'); h1.id = 'ziel'; \
                 h2.id = 'ziel'; h1.removeAttribute('id'); box.innerHTML = ''; p.log.join(' ')",
                "a:T1 a:null a:T2 a:null a:T1 a:T2 a:null",
            ),
            // Ein neues erstes `legend` und ein `fieldset` außerhalb des
            // Dokuments.
            (
                "box.innerHTML = '<fieldset disabled><legend><x-c id=lg></x-c></legend>\
                 </fieldset>'; var lg = document.getElementById('lg'); \
                 var nl = document.createElement('legend'); box.firstChild.prepend(nl); \
                 nl.remove(); lg.log.join(' ')",
                "d:true d:false",
            ),
            (
                "var outer = document.createElement('fieldset'); \
                 outer.innerHTML = '<fieldset><fieldset><x-c></x-c></fieldset></fieldset>'; \
                 var mid = outer.firstChild; var w = outer.querySelector('x-c'); \
                 var seen = [w.matches(':enabled')]; mid.disabled = true; \
                 seen.push(w.matches(':disabled')); mid.disabled = false; outer.disabled = true; \
                 w.remove(); seen.push(w.matches(':enabled')); mid.append(w); \
                 seen.push(w.matches(':disabled')); [seen.join(' '), w.log.join(' ')].join()",
                "true true true true,d:true d:false d:true d:false d:true",
            ),
        ],
    );
    assert_eq!(reports(&page), []);
}

#[test]
fn reset_calls_form_reset_callback_after_the_built_in_controls() {
    let mut page = loaded(&format!(
        "<!DOCTYPE html><body><script>var log = []; {CONTROL} \
         class XR extends HTMLElement {{ static formAssociated = true; \
         formResetCallback() {{ log.push('r:' + this.nextElementSibling.value); }} }} \
         customElements.define('x-r', XR);</script>\
         <form id=k title=K><x-r></x-r><output>vorher</output><x-c id=c></x-c><input type=reset></form>"
    ));
    check(
        &mut page,
        &[
            (
                "var k = document.getElementById('k'); k.querySelector('output').value = 'neu'; \
                 k.reset(); [log.join(), document.getElementById('c').log.join(' ')].join()",
                "r:vorher,a:K r",
            ),
            // Über die Schaltfläche in einer Mikroaufgabe.
            (
                "log = []; k.querySelector('[type=reset]').click(); log.length",
                "0",
            ),
        ],
    );
    // Mikroaufgaben laufen erst mit der nächsten Task.
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "r:vorher");
    assert_eq!(reports(&page), []);
}

#[test]
fn set_form_value_gives_the_entries_of_the_form() {
    let mut page = loaded_http(&[
        (
            "a.html",
            &format!(
                "<!DOCTYPE html><meta charset=utf-8><script>var log = []; {CONTROL}</script>\
                 <iframe name=f></iframe><form id=form action=b.html target=f>\
                 <input name=a value=1><x-c name=t></x-c><x-c name=''></x-c>\
                 <x-c name=datei></x-c><x-c name=egal></x-c><x-c name=aus disabled></x-c>\
                 <x-c name=nichts></x-c><x-c name=blob></x-c></form>"
            ),
        ),
        ("b.html", "<!DOCTYPE html><title>B</title>"),
    ]);
    check(
        &mut page,
        &[
            (
                "var form = document.getElementById('form'); \
                 var x = form.querySelectorAll('x-c'); x[0].i.setFormValue('wert 1'); \
                 x[1].i.setFormValue('ohne Namen'); \
                 x[2].i.setFormValue(new File(['inhalt'], 'd.txt')); \
                 var fd = new FormData(); fd.append('m1', 'v1'); \
                 fd.append('m2', new File(['z'], 'z.txt')); x[3].i.setFormValue(fd); \
                 fd.append('m3', 'spät'); x[4].i.setFormValue('weg'); \
                 x[5].i.setFormValue('x'); x[5].i.setFormValue(null); \
                 x[6].i.setFormValue(new Blob(['q'])); var d = new FormData(form); \
                 [[...d.keys()].join(' '), d.get('t'), d.get('datei').name, \
                 d.get('datei').size, d.get('m2') instanceof File, d.get('blob')].join()",
                "a t datei m1 m2 blob,wert 1,d.txt,6,true,[object Blob]",
            ),
            // Dateien behalten `lastModified`, auch in einem `FormData`.
            (
                "x[2].i.setFormValue(new File(['inhalt'], 'd.txt', { lastModified: 42 })); \
                 var fl = new FormData(); fl.append('m1', 'v1'); \
                 fl.append('m2', new File(['z'], 'z.txt', { lastModified: 7 })); \
                 x[3].i.setFormValue(fl); var dl = new FormData(form); \
                 [dl.get('datei').lastModified, dl.get('m2').lastModified].join()",
                "42,7",
            ),
            // `undefined` ist *null*; ohne Argument wirft es.
            (
                "x[6].i.setFormValue(undefined); \
                 var missing; try { x[6].i.setFormValue(); missing = 'nein'; } \
                 catch (e) { missing = e.name; } [new FormData(form).has('blob'), missing, \
                 ElementInternals.prototype.setFormValue.length].join()",
                "false,TypeError,1",
            ),
            // Wert und Zustand werden vor der Prüfung umgewandelt.
            (
                "var calls = []; x[0].i.setFormValue({ toString() { calls.push('v'); \
                 return 'neu'; } }, { toString() { calls.push('s'); return 'z'; } }); \
                 var pi = new XP().attachInternals(); \
                 try { pi.setFormValue({ toString() { calls.push('p'); return ''; } }); } \
                 catch (e) { calls.push(e.name); } \
                 [calls.join(' '), new FormData(form).get('t')].join()",
                "v s p NotSupportedError,neu",
            ),
            // Im Konstruktor eines Upgrades geht `setFormValue()` schon.
            (
                "log = []; var fu = document.createElement('form'); \
                 fu.innerHTML = '<x-up name=u></x-up>'; document.body.append(fu); \
                 class XU extends HTMLElement { static formAssociated = true; \
                 constructor() { super(); var i = this.attachInternals(); \
                 i.setFormValue('früh'); log.push(String(i.form)); } } \
                 customElements.define('x-up', XU); [log.join(), new FormData(fu).get('u'), \
                 fu.elements.length].join()",
                "null,früh,1",
            ),
        ],
    );
    eval(&mut page, "form.submit();");
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(
        eval(&mut page, "frames.f.location.search"),
        "?a=1&t=neu&datei=d.txt&m1=v1&m2=z.txt"
    );
    assert_eq!(reports(&page), []);
}

#[test]
fn form_values_cost_memory() {
    let small = Scripting {
        dom_bytes: 1 << 20,
        ..VIRTUAL
    };
    // Ersetzte Werte geben ihren Speicher zurück.
    let html = format!(
        "<!DOCTYPE html><body><script>var log = ['an']; {CONTROL} \
         var e = new XC(); var v = 'x'.repeat(100000); var file = new File([v], 'f'); \
         var fd = new FormData(); fd.append('a', v);</script>\
         <script>for (var n = 0; n < 30; n++) {{ e.i.setFormValue(v + n); \
         e.i.setFormValue(file); e.i.setFormValue(fd); }} e.i.setFormValue(null); \
         log.push('fertig');</script>"
    );
    let mut page = load_files(&[("a.html", html.as_bytes())], small);
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "an,fertig");
    assert_eq!(reports(&page), []);
    // Was bleibt, zählt, auch die Bytes einer Datei.
    for value in ["v", "file", "fd"] {
        let html = format!(
            "<!DOCTYPE html><body><script>var log = ['an']; {CONTROL} \
             var v = 'x'.repeat(100000); var file = new File([v], 'f'); \
             var fd = new FormData(); fd.append('a', v);</script>\
             <script>var keep = []; for (;;) {{ var k = new XC(); k.i.setFormValue({value}); \
             keep.push(k); }}</script><script>log.push('nie')</script>"
        );
        let mut page = load_files(&[("a.html", html.as_bytes())], small);
        assert_eq!(page.run_until_idle(f64::INFINITY), None);
        assert_eq!(log(&mut page), "an", "{value}");
        assert_eq!(
            reports(&page),
            [report(
                ReportKind::OutOfMemory,
                "Speicher der Seite erschöpft"
            )],
            "{value}"
        );
    }
}

#[test]
fn set_validity_joins_the_constraint_validation() {
    let mut page = loaded(&format!(
        "<!DOCTYPE html><body><script>var log = []; {CONTROL}</script>\
         <form id=v><fieldset id=vf><x-c id=g></x-c></fieldset><input type=submit></form>"
    ));
    check(
        &mut page,
        &[
            (
                "var v = document.getElementById('v'); var vf = document.getElementById('vf'); \
                 var g = document.getElementById('g'); var s = g.i.validity; \
                 g.addEventListener('invalid', e => log.push('invalid:' + e.cancelable)); \
                 [g.i.willValidate, s.valid, g.i.validationMessage === '', g.i.checkValidity(), \
                 v.checkValidity(), g.matches(':valid'), v.matches(':valid'), \
                 vf.matches(':valid'), s === g.i.validity, s instanceof ValidityState].join()",
                "true,true,true,true,true,true,true,true,true,true",
            ),
            // Flaggen mit Meldung, deren Zeilenumbrüche normalisiert sind.
            (
                "g.i.setValidity({ typeMismatch: 1, customError: true }, 'a\\r\\nb'); \
                 [s.typeMismatch, s.customError, s.valid, JSON.stringify(g.i.validationMessage), \
                 g.i.checkValidity(), g.i.reportValidity(), v.checkValidity(), \
                 g.matches(':invalid'), v.matches(':invalid'), vf.matches(':invalid'), \
                 log.join(' ')].join()",
                "true,true,false,\"a\\nb\",false,false,false,true,true,true,\
                 invalid:true invalid:true invalid:true",
            ),
            // `readonly`, ein abgeschaltetes `fieldset` und `datalist`
            // schließen es aus; die Meldung bleibt.
            (
                "log = []; var seen = []; g.setAttribute('readonly', ''); \
                 seen.push(g.i.willValidate, g.matches(':invalid'), v.checkValidity()); \
                 g.removeAttribute('readonly'); vf.disabled = true; seen.push(g.i.willValidate); \
                 vf.disabled = false; var dl = document.createElement('datalist'); dl.append(g); \
                 seen.push(g.i.willValidate, g.i.validationMessage); vf.append(g); \
                 [seen.join(), log.length].join()",
                "false,false,true,false,false,a\nb,0",
            ),
            (
                "var errors = []; for (const f of [() => g.i.setValidity({ valueMissing: true }), \
                 () => g.i.setValidity({ valueMissing: true }, ''), \
                 () => g.i.setValidity({}, 'x', document.body), \
                 () => g.i.setValidity({}, 'x', document.createElementNS('urn:x', 'y')), \
                 () => g.i.setValidity(5)]) { \
                 try { f(); errors.push('ok'); } catch (e) { errors.push(e.name); } } \
                 [errors.join(), s.valid, g.i.validationMessage === ''].join()",
                "TypeError,TypeError,NotFoundError,TypeError,TypeError,true,true",
            ),
            // Der Anker: das Element, ein Nachfahr, auch in Shadow Trees.
            (
                "var inner = document.createElement('span'); g.append(inner); \
                 var sh = g.attachShadow({ mode: 'closed' }); var deep = document.createElement('b'); \
                 sh.append(deep); g.i.setValidity({ badInput: true }, 'm', inner); \
                 g.i.setValidity({ badInput: true }, 'm', deep); \
                 g.i.setValidity({ badInput: true }, 'm', g); \
                 [s.badInput, s.customError, g.i.validationMessage, g.i.validity.valid].join()",
                "true,false,m,false",
            ),
            // Die Mitglieder des Dictionary in lexikographischer Reihenfolge.
            (
                "var order = []; g.i.setValidity(new Proxy({}, { get(t, k) { \
                 order.push(String(k)); return undefined; } })); [order.join(' '), s.valid].join()",
                "badInput customError patternMismatch rangeOverflow rangeUnderflow stepMismatch \
                 tooLong tooShort typeMismatch valueMissing,true",
            ),
            (
                "var pi = new XP().attachInternals(); [() => pi.setValidity({}), \
                 () => pi.willValidate, () => pi.validity, () => pi.validationMessage, \
                 () => pi.checkValidity(), () => pi.reportValidity()].map(f => { \
                 try { f(); return 'nein'; } catch (e) { return e.name; } }).join()",
                "NotSupportedError,NotSupportedError,NotSupportedError,NotSupportedError,\
                 NotSupportedError,NotSupportedError",
            ),
            // Die Schaltfläche sendet nicht ab.
            (
                "log = []; g.i.setValidity({ valueMissing: true }, 'leer'); \
                 v.addEventListener('submit', e => { log.push('submit'); e.preventDefault(); }); \
                 v.querySelector('[type=submit]').click(); log.join(' ')",
                "invalid:true",
            ),
        ],
    );
    assert_eq!(reports(&page), []);
}

#[test]
fn validity_messages_cost_memory() {
    let small = Scripting {
        dom_bytes: 1 << 20,
        ..VIRTUAL
    };
    // Ersetzte Meldungen geben ihren Speicher zurück.
    let html = format!(
        "<!DOCTYPE html><body><script>var log = ['an']; {CONTROL} \
         var e = new XC(); var v = 'x'.repeat(100000);</script>\
         <script>for (var n = 0; n < 30; n++) {{ \
         e.i.setValidity({{ customError: true }}, v + n); }} e.i.setValidity({{}}); \
         log.push('fertig');</script>"
    );
    let mut page = load_files(&[("a.html", html.as_bytes())], small);
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "an,fertig");
    assert_eq!(reports(&page), []);
    // Was bleibt, zählt, mit *customError* doppelt.
    let html = format!(
        "<!DOCTYPE html><body><script>var log = ['an']; {CONTROL} \
         var v = 'x'.repeat(100000);</script>\
         <script>var keep = []; for (;;) {{ var k = new XC(); \
         k.i.setValidity({{ customError: true }}, v); keep.push(k); }}</script>\
         <script>log.push('nie')</script>"
    );
    let mut page = load_files(&[("a.html", html.as_bytes())], small);
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "an");
    assert_eq!(
        reports(&page),
        [report(
            ReportKind::OutOfMemory,
            "Speicher der Seite erschöpft"
        )]
    );
}
