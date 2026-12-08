//! Formulare und ihre Elemente (Schritt 19d): Formularbesitzer,
//! `form.elements`, Zurücksetzen und Absenden, die Werte von `input`,
//! `textarea` und `output`, die Auswahl im Text, `select` und `option`,
//! Radiogruppen, `progress` und `meter`.

use super::{ReportKind, Scripting, VIRTUAL, check, load_files, loaded, log, report, reports};

#[test]
fn form_owners_and_elements() {
    let mut page = loaded(
        "<!DOCTYPE html><form id=f><input name=a id=a1><fieldset id=fs><button id=b name=b>\
         </button><input type=image name=bild></fieldset><img name=pic id=pic>\
         <output id=o name=o></output><object id=obj></object></form>\
         <input id=draussen form=f name=d><select id=s form=nein></select>\
         <script>var log = []; var $ = id => document.getElementById(id);\
         var f = $('f'), a = $('a1'), fs = $('fs'), draussen = $('draussen'), s = $('s');\
         </script>",
    );
    check(
        &mut page,
        &[
            ("f.elements === f.elements", "true"),
            (
                "Object.getPrototypeOf(f.elements) === HTMLFormControlsCollection.prototype",
                "true",
            ),
            // `image` gehört nicht zu `elements`, wohl aber `form` dazu.
            (
                "Array.from(f.elements, e => e.id || e.localName).join()",
                "a1,fs,b,o,obj,draussen",
            ),
            (
                "f.length + ',' + f[0].id + ',' + (f[6] === undefined)",
                "6,a1,true",
            ),
            (
                "[a.form === f, draussen.form === f, s.form].join()",
                "true,true,",
            ),
            (
                "[fs.form === f, $('o').form === f, $('obj').form === f].join()",
                "true,true,true",
            ),
            // Benannter Zugriff auf Steuerelemente und Bilder.
            (
                "f.a === a && f.d === draussen && f.elements.d === draussen",
                "true",
            ),
            ("f.pic === $('pic') && f.elements.pic", "undefined"),
            // Bildschaltflächen fehlen auch im benannten Zugriff.
            ("f.bild", "undefined"),
            ("fs.elements.length + fs.type", "2fieldset"),
            // Gleiche Namen geben eine RadioNodeList.
            (
                "var r = document.createElement('input'); r.name = 'a'; f.append(r);\
                 var l = f.elements.namedItem('a');\
                 [l instanceof RadioNodeList, l.length, f.a.length].join()",
                "true,2,2",
            ),
            // Die *past names map* hält einen alten Namen fest.
            (
                "r.remove(); a.name = 'neu'; [f.a === a, f.neu === a, 'a' in f].join()",
                "true,true,true",
            ),
            // Das Attribut `form` setzt den Besitzer neu.
            ("a.setAttribute('form', 'nein'); a.form", "null"),
            ("a.removeAttribute('form'); a.form === f", "true"),
            // Hin und zurück hat der Besitzer gewechselt: Der alte Name ist
            // vergessen.
            ("[f.a, f.neu === a].join()", ",true"),
            ("document.createElement('input').form", "null"),
            (
                "var l2 = document.createElement('label'); l2.htmlFor = 'a1';\
                 document.body.append(l2); [l2.control === a, l2.form === f,\
                 a.labels.length, a.labels[0] === l2].join()",
                "true,true,1,true",
            ),
            (
                "var h = document.createElement('input'); h.type = 'hidden';\
                 h.labels",
                "null",
            ),
        ],
    );
    assert_eq!(reports(&page), []);
}

#[test]
fn reset_and_submit() {
    let mut page = loaded(
        "<!DOCTYPE html><form id=f><input id=t value=start><input type=checkbox id=c checked>\
         <textarea id=ta>Text</textarea><select id=s><option>a<option selected>b</select>\
         <output id=o>vorher</output><button id=sub>los</button>\
         <button type=reset id=res>zurück</button><button type=button id=nix></button>\
         <input type=submit id=is></form>\
         <script>var log = []; var $ = id => document.getElementById(id);\
         var f = $('f'), t = $('t'), c = $('c'), ta = $('ta'), s = $('s'), o = $('o'),\
         sub = $('sub'), res = $('res'), nix = $('nix'), is = $('is');\
         f.addEventListener('submit', e => { log.push('submit:' + (e.submitter && e.submitter.id)\
           + ':' + (e instanceof SubmitEvent) + ':' + e.isTrusted); e.preventDefault(); });\
         f.addEventListener('reset', e => log.push('reset:' + e.isTrusted));</script>",
    );
    check(
        &mut page,
        &[
            (
                "t.value = 'neu'; c.checked = false; ta.value = 'anders'; s.selectedIndex = 0;\
                 o.value = 'nachher'; f.reset();\
                 [t.value, c.checked, ta.value, s.value, o.value, o.defaultValue].join()",
                "start,true,Text,b,vorher,vorher",
            ),
            ("log.join()", "reset:true"),
            // `submit()` feuert nichts, `requestSubmit()` und die
            // Schaltflächen schon.
            (
                "log = []; f.submit(); f.requestSubmit(); log.join()",
                "submit:null:true:true",
            ),
            (
                "log = []; f.requestSubmit(sub); log.join()",
                "submit:sub:true:true",
            ),
            (
                "try { f.requestSubmit(nix); 'nein' } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "var fremd = document.createElement('button'); \
                 try { f.requestSubmit(fremd); 'nein' } catch (e) { e.name }",
                "NotFoundError",
            ),
            (
                "log = []; sub.click(); is.click(); res.click(); nix.click(); log.join()",
                "submit:sub:true:true,submit:is:true:true,reset:true",
            ),
            // Der Typ gilt bei der Aktivierung, nicht beim Klick davor.
            (
                "log = []; sub.onclick = () => sub.type = 'reset'; sub.click();\
                 sub.onclick = null; sub.type = 'submit'; log.join()",
                "reset:true",
            ),
            (
                "[sub.type, nix.type, res.type].join()",
                "submit,button,reset",
            ),
            (
                "var b = document.createElement('button'); b.setAttribute('type', 'quatsch'); b.type",
                "submit",
            ),
            // Abgeschaltet tut die Schaltfläche nichts.
            ("log = []; sub.disabled = true; sub.click(); log.join()", ""),
            (
                "var e = new SubmitEvent('submit', {submitter: sub}); \
                 [e.submitter === sub, e.bubbles, new SubmitEvent('x').submitter].join()",
                "true,false,",
            ),
            (
                "try { new SubmitEvent('x', {submitter: document}); 'nein' } catch (e) { e.name }",
                "TypeError",
            ),
        ],
    );
    assert_eq!(reports(&page), []);
}

#[test]
fn input_values_by_mode() {
    let mut page = loaded(
        "<!DOCTYPE html><body><script>var log = [];\
         function input(type, value) { var i = document.createElement('input');\
           i.type = type; if (value !== undefined) i.value = value; return i; }</script>",
    );
    check(
        &mut page,
        &[
            // *value*: bereinigt, ohne das Attribut zu ändern.
            (
                "var t = input('text', 'a\\nb\\rc'); [t.value, t.getAttribute('value')].join()",
                "abc,",
            ),
            (
                "t.defaultValue = 'd'; [t.value, t.defaultValue].join()",
                "abc,d",
            ),
            ("input('text').value", ""),
            ("var n = input('number'); n.value = '1e3'; n.value", "1e3"),
            (
                "n.value = '1,5'; n.value + '|' + input('number', '2e308').value",
                "|",
            ),
            (
                "input('range').value + ',' + input('range', '500').value",
                "50,100",
            ),
            (
                "input('color').value + ',' + input('color', '#ABC').value",
                "#000000,#aabbcc",
            ),
            ("input('email', ' a@b ').value", "a@b"),
            (
                "input('date', '2023-02-29').value + '|' + input('time', '07:30').value",
                "|07:30",
            ),
            // *default* und *default/on*: das Attribut.
            (
                "var h = input('hidden', 'x'); [h.value, h.getAttribute('value')].join()",
                "x,x",
            ),
            (
                "input('checkbox').value + ',' + input('radio', 'r').value",
                "on,r",
            ),
            // *filename*: nur das Leeren geht.
            (
                "var f = input('file'); f.value = ''; \
                 try { f.value = 'C:\\\\x'; 'nein' } catch (e) { e.name + f.value }",
                "InvalidStateError",
            ),
            // Ein Typwechsel nimmt den Wert mit oder holt ihn vom Attribut.
            (
                "var w = input('text', 'eins'); w.type = 'hidden';\
                 [w.value, w.getAttribute('value')].join()",
                "eins,eins",
            ),
            (
                "w.setAttribute('value', 'zwei'); w.type = 'text'; w.value",
                "zwei",
            ),
            ("var c = input('color'); c.type = 'text'; c.value", ""),
            // `checked` und `defaultChecked`.
            (
                "var k = input('checkbox'); k.defaultChecked = true; var vorher = k.checked;\
                 k.checked = false; k.defaultChecked = true;\
                 [vorher, k.checked, k.hasAttribute('checked')].join()",
                "true,false,true",
            ),
            (
                "k.indeterminate = true; k.cloneNode().indeterminate",
                "true",
            ),
            (
                "var tc = input('text', 'wert'); tc.cloneNode().value",
                "wert",
            ),
        ],
    );
    assert_eq!(reports(&page), []);
}

#[test]
fn text_selection() {
    let mut page = loaded(
        "<!DOCTYPE html><input id=i value=Hallo><textarea id=ta>abc</textarea>\
         <script>var log = []; var i = document.getElementById('i'),\
         ta = document.getElementById('ta');\
         i.addEventListener('select', () => log.push('select:i'));\
         ta.addEventListener('select', () => log.push('select:ta'));</script>",
    );
    check(
        &mut page,
        &[
            (
                "[i.selectionStart, i.selectionEnd, i.selectionDirection].join()",
                "0,0,none",
            ),
            (
                "i.setSelectionRange(1, 3, 'backward'); [i.selectionStart, i.selectionEnd,\
              i.selectionDirection].join()",
                "1,3,backward",
            ),
            (
                "i.setSelectionRange(4, 2); [i.selectionStart, i.selectionEnd].join()",
                "2,2",
            ),
            ("i.selectionEnd = 99; i.selectionEnd", "5"),
            (
                "i.selectionStart = 4; i.selectionStart + ',' + i.selectionEnd",
                "4,5",
            ),
            // Ein kürzerer Wert klemmt die Auswahl; sie bleibt so, wenn er
            // wieder länger wird.
            (
                "i.defaultValue = 'x'; i.defaultValue = 'Hallo';\
                 [i.selectionStart, i.selectionEnd].join()",
                "1,1",
            ),
            // `setRangeText` mit den vier Arten.
            (
                "i.setSelectionRange(1, 3); i.setRangeText('EL');\
                 [i.value, i.selectionStart, i.selectionEnd].join()",
                "HELlo,1,3",
            ),
            (
                "i.setRangeText('x', 0, 1, 'select'); [i.value, i.selectionStart,\
                 i.selectionEnd].join()",
                "xELlo,0,1",
            ),
            (
                "i.setRangeText('yy', 0, 1, 'end'); [i.value, i.selectionStart].join()",
                "yyELlo,2",
            ),
            (
                "i.setRangeText('', 0, 6, 'start'); [i.value, i.selectionStart].join()",
                ",0",
            ),
            (
                "try { i.setRangeText('a', 2, 1); 'nein' } catch (e) { e.name }",
                "IndexSizeError",
            ),
            (
                "try { i.setRangeText('a', 0); 'nein' } catch (e) { e.name }",
                "TypeError",
            ),
            // Typen ohne Auswahl.
            (
                "var z = document.createElement('input'); z.type = 'number';\
                 [z.selectionStart, z.selectionDirection].join() + \
                 (() => { try { z.selectionStart = 0; return 'nein' } catch (e) { return e.name } })()",
                ",InvalidStateError",
            ),
            // `select()` feuert ein Ereignis in einer Task, auch zweimal nur
            // eines.
            ("i.value = 'Welt'; i.select(); i.select(); log.join()", ""),
        ],
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    check(
        &mut page,
        &[
            ("log.join()", "select:i"),
            ("[i.selectionStart, i.selectionEnd].join()", "0,4"),
            // Das `textarea` und sein Text: `textContent` entfernt erst
            // das alte Kind, die Auswahl rückt ans Ende des leeren Werts.
            (
                "ta.setSelectionRange(1, 3); ta.textContent = 'x';\
                 [ta.value, ta.selectionStart, ta.selectionEnd, ta.textLength].join()",
                "x,0,0,1",
            ),
            (
                "ta.setSelectionRange(1, 1); ta.append('yz'); ta.firstChild.data = '';\
                 [ta.value, ta.selectionStart, ta.selectionEnd].join()",
                "yz,1,1",
            ),
            (
                "ta.value = 'ab\\r\\ncd'; [ta.value.length, ta.textLength].join()",
                "5,5",
            ),
            (
                "ta.defaultValue = 'neu'; [ta.value, ta.textContent, ta.type].join()",
                "ab\ncd,neu,textarea",
            ),
        ],
    );
    assert_eq!(reports(&page), []);
}

#[test]
fn select_and_options() {
    let mut page = loaded(
        "<!DOCTYPE html><form id=f><select id=s name=wahl><option>eins\
         <option value=2 id=zwei>zwei<optgroup label=g><option label=L>drei</optgroup></select>\
         </form><select id=m multiple><option selected>a<option selected>b</select>\
         <script>var log = []; var $ = id => document.getElementById(id);\
         var f = $('f'), s = $('s'), m = $('m'), zwei = $('zwei'), o = s.options;</script>",
    );
    check(
        &mut page,
        &[
            (
                "[s.type, m.type, o === s.options, o.length, s.length].join()",
                "select-one,select-multiple,true,3,3",
            ),
            (
                "[s.selectedIndex, s.value, o[1].value, o[2].label, o[2].text].join()",
                "0,eins,2,L,drei",
            ),
            (
                "[o[1].index, o[2].form === f, zwei.selected].join()",
                "1,true,false",
            ),
            // Wahl über `value`, `selectedIndex` und `selected`.
            (
                "s.value = '2'; [s.selectedIndex, zwei.selected].join()",
                "1,true",
            ),
            ("s.selectedIndex = 2; s.value", "drei"),
            (
                "o[0].selected = true; [s.selectedIndex, o[2].selected].join()",
                "0,false",
            ),
            ("s.value = 'nichts'; s.selectedIndex", "-1"),
            (
                "var so = s.selectedOptions; so === s.selectedOptions && so.length",
                "0",
            ),
            ("zwei.selected = true; so.length + ':' + so[0].id", "1:zwei"),
            ("Array.from(m.selectedOptions, x => x.text).join()", "a,b"),
            // Einfügen und Entfernen über die Sammlung und das `select`.
            (
                "s.add(new Option('neu', 'n'), 0); [s.length, s.options[0].value,\
                 s.selectedIndex].join()",
                "4,n,2",
            ),
            ("s.add(new Option('ende')); s.options[4].text", "ende"),
            (
                "s.add(new Option('vor zwei'), zwei); s.options[2].text",
                "vor zwei",
            ),
            (
                "try { s.add(new Option('x'), new Option('y')); 'nein' } catch (e) { e.name }",
                "NotFoundError",
            ),
            ("s.remove(0); s.options.remove(-1); s.length", "5"),
            (
                "s.length = 2; [s.length, s.options[1].text].join()",
                "2,vor zwei",
            ),
            (
                "s.options.length = 4; s.options[3].outerHTML",
                "<option></option>",
            ),
            (
                "s.item(1).text + ',' + s.namedItem('zwei') + ',' + s[1].text",
                "vor zwei,null,vor zwei",
            ),
            ("s.remove(); s.isConnected", "false"),
            // Der Konstruktor `Option`.
            (
                "var x = new Option('Text', 'Wert', true, false);\
                 [x.text, x.value, x.defaultSelected, x.selected, x instanceof HTMLOptionElement,\
                  Option.prototype === HTMLOptionElement.prototype].join()",
                "Text,Wert,true,false,true,true",
            ),
            (
                "new Option().outerHTML + new Option('', undefined, false, true).selected",
                "<option></option>true",
            ),
            // Text ohne Leerraum am Rand, ohne Skripte.
            (
                "var t = new Option(); t.innerHTML = '  a <b>b</b><script>c<\\/script>  d ';\
                 [t.text, t.label, t.value].join('|')",
                "a b d|a b d|a b d",
            ),
        ],
    );
    assert_eq!(reports(&page), []);
}

#[test]
fn output_fieldset_and_legend() {
    let mut page = loaded(
        "<!DOCTYPE html><form id=f><fieldset id=fs disabled><legend id=lg><input id=frei>\
         </legend><input id=gesperrt></fieldset><output id=o for='a b'>x</output></form>\
         <script>var log = []; var $ = id => document.getElementById(id);\
         var f = $('f'), fs = $('fs'), lg = $('lg'), o = $('o'), frei = $('frei'),\
         gesperrt = $('gesperrt');</script>",
    );
    check(
        &mut page,
        &[
            (
                "[lg.form === f, fs.type, o.type, o.htmlFor.value].join()",
                "true,fieldset,output,a b",
            ),
            (
                "o.value = 'y'; [o.value, o.defaultValue, o.textContent].join()",
                "y,x,y",
            ),
            (
                "o.defaultValue = 'z'; [o.value, o.defaultValue].join()",
                "y,z",
            ),
            ("f.reset(); [o.value, o.defaultValue].join()", "z,z"),
            ("o.labels.length", "0"),
            (
                "frei.matches(':disabled') + ',' + gesperrt.matches(':disabled')",
                "false,true",
            ),
        ],
    );
    assert_eq!(reports(&page), []);
}

#[test]
fn radio_groups_follow_the_tree() {
    let mut page = loaded(
        "<!DOCTYPE html><input type=radio name=r id=a checked><input type=radio name=r id=b checked>\
         <form id=f><input type=radio name=r id=c checked></form>\
         <script>var log = []; var $ = id => document.getElementById(id);\
         var a = $('a'), b = $('b'), c = $('c'); function state() {\
           return [a, b, c].map(x => +x.checked).join('') }</script>",
    );
    check(
        &mut page,
        &[
            // Beim Parsen gewinnt das letzte; das im Formular ist eine
            // eigene Gruppe.
            ("state()", "011"),
            ("a.checked = true; state()", "101"),
            // Ein anderer Formularbesitzer, ein anderer Name, ein neues
            // Element im Dokument.
            ("c.setAttribute('form', 'nein'); state()", "001"),
            ("b.name = 'q'; b.checked = true; state()", "011"),
            ("b.name = 'r'; state()", "010"),
            (
                "var d = document.createElement('input'); d.type = 'radio'; d.name = 'r';\
                 d.checked = true; document.body.append(d); state() + +d.checked",
                "0001",
            ),
            // Abgetrennt ohne Formular bleibt jedes gewählt.
            (
                "var div = document.createElement('div');\
                 div.innerHTML = '<input type=radio name=r checked><input type=radio name=r checked>';\
                 Array.from(div.children, x => +x.checked).join('')",
                "11",
            ),
            // Ein Typwechsel und `form.reset()`.
            (
                "var e = document.createElement('input'); e.name = 'r'; e.checked = true;\
                 document.body.append(e); var vorher = d.checked; e.type = 'radio';\
                 [vorher, d.checked, e.checked].join()",
                "true,false,true",
            ),
            (
                "var g = document.createElement('form'); g.innerHTML = \
                 '<input type=radio name=x checked><input type=radio name=x>';\
                 var [g1, g2] = g.children; document.body.append(g); g2.checked = true;\
                 var zwischen = g1.checked; g.reset(); [zwischen, g1.checked, g2.checked].join()",
                "false,true,false",
            ),
        ],
    );
    assert_eq!(reports(&page), []);
}

#[test]
fn progress_and_meter() {
    let mut page = loaded(
        "<!DOCTYPE html><progress id=p></progress><progress id=q value=3 max=4></progress>\
         <meter id=m value=7 min=2 max=5 low=1 high=9 optimum=-3></meter>\
         <script>var log = []; var p = document.getElementById('p'),\
         q = document.getElementById('q'), m = document.getElementById('m');</script>",
    );
    check(
        &mut page,
        &[
            ("[p.value, p.max, p.position].join()", "0,1,-1"),
            ("[q.value, q.max, q.position].join()", "3,4,0.75"),
            (
                "q.value = 9; [q.value, q.getAttribute('value')].join()",
                "4,9",
            ),
            ("q.max = -1; q.max = 0; q.getAttribute('max')", "4"),
            ("p.value = 0.5; p.position", "0.5"),
            (
                "try { p.value = NaN; 'nein' } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "[m.value, m.min, m.max, m.low, m.high, m.optimum].join()",
                "5,2,5,2,5,2",
            ),
            ("m.max = 1; [m.max, m.value, m.optimum].join()", "2,2,2"),
            (
                "var n = document.createElement('meter'); [n.value, n.min, n.max, n.low, n.high,\
                 n.optimum].join()",
                "0,0,1,0,1,0.5",
            ),
            ("n.setAttribute('value', '+0.25'); n.value", "0.25"),
            ("n.labels.length + ',' + p.labels.length", "0,0"),
        ],
    );
    assert_eq!(reports(&page), []);
}

#[test]
fn form_steps_cost_work() {
    let small = Scripting {
        task_steps: 1_000_000,
        ..VIRTUAL
    };
    let mut page = load_files(
        &[(
            "a.html",
            b"<!DOCTYPE html><body><form id=f></form><script>var log = [];\
              for (let k = 0; k < 3000; k++) document.body.append(document.createElement('i'), 'x');\
              var r = document.createElement('input'); r.type = 'radio'; r.name = 'a';\
              r.checked = true; document.body.append(r); log.push('gebaut');</script>\
              <script>for (let k = 0; k < 10000; k++) r.name = 'n' + (k % 2);\
              log.push('nie');</script>\
              <script>for (let k = 0; k < 10000; k++) r.form;\
              log.push('nah');</script>",
        )],
        small,
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    // Jeder neue Name geht durch 6000 Knoten auf der Suche nach der Gruppe;
    // `form` geht nur die Vorfahren hinauf.
    assert_eq!(log(&mut page), "gebaut,nah");
    let exhausted = report(ReportKind::Exhausted, "Arbeitsschritte der Task verbraucht");
    assert_eq!(reports(&page), [exhausted]);
}
