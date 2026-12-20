//! `attachInternals()` und `ElementInternals` ohne Formulare (Schritt
//! 22d-1): `shadowRoot`, `states` mit `CustomStateSet` und `:state()`,
//! ARIAMixin mit Zeichenketten und Element-Referenzen, dazu *disable
//! shadow* bei deklarativen Shadow Roots.

use super::{ReportKind, Scripting, VIRTUAL, check, load_files, loaded, log, report, reports};

/// Ein Custom Element `x-i`, das sich im Konstruktor `ElementInternals`
/// holt und als `i` behält.
const WITH_INTERNALS: &str = "class XI extends HTMLElement { constructor() { super(); \
                              this.i = this.attachInternals(); } } \
                              customElements.define('x-i', XI);";

#[test]
fn attach_internals_refuses_like_the_standard() {
    let mut page = loaded(
        "<!DOCTYPE html><body><script>var log = []; \
         class XA extends HTMLElement {} customElements.define('x-a', XA); \
         class XN extends HTMLElement { static disabledFeatures = ['internals']; } \
         customElements.define('x-n', XN); \
         class XE extends HTMLElement { static disabledFeatures = ['Internals', 'shadow']; } \
         customElements.define('x-e', XE); \
         class XP extends HTMLParagraphElement {} \
         customElements.define('x-p', XP, {extends: 'p'});</script>",
    );
    let attempt = "function attempt(e) { try { return e.attachInternals() instanceof \
                   ElementInternals } catch (x) { return x.name } }";
    check(
        &mut page,
        &[
            (
                &format!(
                    "{attempt} var f = HTMLElement.prototype.attachInternals; \
                     [typeof f, f.length, f.name].join()"
                ),
                "function,0,attachInternals",
            ),
            // Ohne Definition, mit *is value*, mit *disable internals*.
            (
                "[document.createElement('div'), document.createElement('x-u'), \
                 document.createElement('x-n'), document.createElement('p', {is: 'x-p'}), \
                 new XP()].map(attempt).join()",
                "NotSupportedError,NotSupportedError,NotSupportedError,NotSupportedError,\
                 NotSupportedError",
            ),
            // `disabledFeatures` unterscheidet Groß- und Kleinschreibung.
            ("[attempt(new XE()), attempt(new XA())].join()", "true,true"),
            // Nur einmal je Element.
            (
                "var a = new XA(); var i = a.attachInternals(); \
                 [Object.prototype.toString.call(i), attempt(a), \
                 Object.getPrototypeOf(i) === ElementInternals.prototype].join()",
                "[object ElementInternals],NotSupportedError,true",
            ),
            (
                "try { new ElementInternals(); 'nein' } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "try { HTMLElement.prototype.attachInternals.call(document); 'nein' } \
                 catch (e) { e.name }",
                "TypeError",
            ),
            (
                "try { HTMLElement.prototype.attachInternals.call(\
                 document.createElementNS('http://www.w3.org/2000/svg', 'x-a')); 'nein' } \
                 catch (e) { e.name }",
                "TypeError",
            ),
            // Erst nach dem Konstruieren: nicht, solange das Element
            // *undefined* ist, wohl aber im Konstruktor eines Upgrades.
            (
                "var u = document.createElement('x-b'); \
                 class XB extends HTMLElement { constructor() { super(); \
                 log.push(attempt(this)); } } \
                 customElements.define('x-b', XB); var before = attempt(u); \
                 customElements.upgrade(u); [before, log.join(), attempt(u)].join()",
                "NotSupportedError,true,NotSupportedError",
            ),
        ],
    );
}

#[test]
fn internals_show_only_available_shadow_roots() {
    let mut page = loaded(&format!(
        "<!DOCTYPE html><body><x-d id=d><template shadowrootmode=closed><i></i></template>\
         </x-d><script>var log = []; var pre = document.createElement('x-i'); \
         var preRoot = pre.attachShadow({{mode: 'closed'}}); {WITH_INTERNALS}</script>"
    ));
    check(
        &mut page,
        &[
            (
                "var e = new XI(); var before = e.i.shadowRoot; \
                 var root = e.attachShadow({mode: 'closed'}); \
                 [before, e.i.shadowRoot === root, e.shadowRoot].join()",
                ",true,",
            ),
            // Vor dem Upgrade angehängt: nicht *available to element
            // internals*.
            (
                "customElements.upgrade(pre); [pre.i instanceof ElementInternals, \
                 pre.i.shadowRoot].join()",
                "true,",
            ),
            // Deklarativ angehängt schon.
            (
                "customElements.define('x-d', class extends HTMLElement { constructor() { \
                 super(); this.i = this.attachInternals(); } }); var d = \
                 document.getElementById('d'); \
                 [d.shadowRoot, d.i.shadowRoot.mode, d.i.shadowRoot.firstChild.localName].join()",
                ",closed,i",
            ),
            (
                "try { Object.getOwnPropertyDescriptor(ElementInternals.prototype, \
                 'shadowRoot').get.call(document.body); 'nein' } catch (e) { e.name }",
                "TypeError",
            ),
        ],
    );
}

#[test]
fn disable_shadow_keeps_declarative_templates() {
    let mut page = loaded(
        "<!DOCTYPE html><body><script>var log = []; \
         customElements.define('x-s', class extends HTMLElement { \
         static disabledFeatures = ['shadow']; });</script>\
         <x-s id=s><template shadowrootmode=open><b></b></template></x-s>\
         <x-o id=o><template shadowrootmode=open><b></b></template></x-o>",
    );
    check(
        &mut page,
        &[
            (
                "var s = document.getElementById('s'); [s.shadowRoot, s.firstChild.localName, \
                 s.firstChild.content.firstChild.localName].join()",
                ",template,b",
            ),
            (
                "var o = document.getElementById('o'); \
                 [o.shadowRoot.firstChild.localName, o.firstChild].join()",
                "b,",
            ),
            (
                "s.setHTMLUnsafe('<template shadowrootmode=open><i></i></template>'); \
                 [s.shadowRoot, s.firstChild.localName].join()",
                ",template",
            ),
        ],
    );
}

#[test]
fn custom_states_match_state_selectors() {
    let mut page = loaded(&format!(
        "<!DOCTYPE html><body><script>var log = []; {WITH_INTERNALS}</script>\
         <x-i id=t></x-i><x-i id=u></x-i>"
    ));
    check(
        &mut page,
        &[
            (
                "var t = document.getElementById('t'), u = document.getElementById('u'); \
                 var s = t.i.states; [s instanceof CustomStateSet, s === t.i.states, s.size, \
                 String(s), s.has('open')].join()",
                "true,true,0,[object CustomStateSet],false",
            ),
            (
                "s.add('open'); u.i.states.add('Open'); \
                 [t.matches(':state(open)'), t.matches(':state(Open)'), \
                 u.matches(':state(Open)'), document.querySelector(':state(open)') === t, \
                 document.querySelectorAll('x-i:not(:state(open))').length].join()",
                "true,false,true,true,1",
            ),
            // Jeder Text ist erlaubt.
            (
                "s.add(''); s.add('--a\\tb'); s.add(5); [...s].join('|')",
                "open||--a\tb|5",
            ),
            (
                "s.delete('open'); [t.matches(':state(open)'), s.size].join()",
                "false,3",
            ),
            (
                "var it = s.values(); it.next(); s.add('z'); s.delete('--a\\tb'); \
                 [it.next().value, it.next().value, it.next().done].join()",
                "5,z,true",
            ),
            (
                "s.clear(); [t.matches(':state(z)'), s.size, u.matches(':state(Open)')].join()",
                "false,0,true",
            ),
            (
                "try { document.querySelector(':state(1)'); 'nein' } catch (e) { e.name }",
                "SyntaxError",
            ),
            (
                "try { new CustomStateSet(); 'nein' } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "try { CustomStateSet.prototype.add.call(new Set(), 'a'); 'nein' } \
                 catch (e) { e.name }",
                "TypeError",
            ),
            // Die Einträge bleiben beim Element, auch in einem anderen
            // Dokument.
            (
                "s.add('kept'); var other = document.implementation.createHTMLDocument(''); \
                 other.body.append(t); [t.matches(':state(kept)'), \
                 other.querySelector(':state(kept)') === t, t.i.states === s].join()",
                "true,true,true",
            ),
        ],
    );
}

#[test]
fn aria_strings_stay_out_of_the_attributes() {
    let mut page = loaded(&format!(
        "<!DOCTYPE html><body><script>var log = []; {WITH_INTERNALS}</script>"
    ));
    check(
        &mut page,
        &[
            (
                "var names = Object.getOwnPropertyNames(ElementInternals.prototype); \
                 [names.filter(n => n.startsWith('aria')).length, names.includes('role'), \
                 names.includes('ariaDescription')].join()",
                "48,true,false",
            ),
            (
                "var d = Object.getOwnPropertyDescriptor(ElementInternals.prototype, \
                 'ariaLabel'); [d.enumerable, d.configurable, d.get.name, d.set.name].join()",
                "true,true,get ariaLabel,set ariaLabel",
            ),
            (
                "var e = new XI(); var i = e.i; JSON.stringify([i.role, i.ariaLabel, \
                 i.ariaValueText])",
                "[null,null,null]",
            ),
            (
                "i.role = 'button'; i.ariaLabel = 5; i.ariaValueText = ''; \
                 JSON.stringify([i.role, i.ariaLabel, i.ariaValueText, \
                 e.getAttributeNames()])",
                "[\"button\",\"5\",\"\",[]]",
            ),
            (
                "i.role = null; i.ariaLabel = undefined; JSON.stringify([i.role, i.ariaLabel])",
                "[null,null]",
            ),
            // Das Attribut am Element ist etwas anderes.
            (
                "e.setAttribute('aria-label', 'x'); i.ariaBusy = 'true'; \
                 JSON.stringify([i.ariaLabel, e.getAttribute('aria-busy')])",
                "[null,null]",
            ),
            (
                "try { i.role = Symbol(); 'nein' } catch (e) { e.name }",
                "TypeError",
            ),
        ],
    );
}

#[test]
fn aria_element_references_show_reachable_elements() {
    let mut page = loaded(&format!(
        "<!DOCTYPE html><body><div id=a></div><div id=b></div><script>var log = []; \
         {WITH_INTERNALS}</script><x-i id=r></x-i>"
    ));
    check(
        &mut page,
        &[
            (
                "var r = document.getElementById('r'), i = r.i, \
                 a = document.getElementById('a'), b = document.getElementById('b'); \
                 [i.ariaActiveDescendantElement, i.ariaLabelledByElements].map(String).join()",
                "null,null",
            ),
            (
                "i.ariaActiveDescendantElement = a; var first = i.ariaActiveDescendantElement; \
                 i.ariaActiveDescendantElement = undefined; \
                 [first === a, i.ariaActiveDescendantElement].join()",
                "true,",
            ),
            // Dasselbe eingefrorene Array, solange sich nichts ändert.
            (
                "i.ariaLabelledByElements = [a, b]; var l = i.ariaLabelledByElements; \
                 [Object.isFrozen(l), Array.isArray(l), l.length, l[0] === a, l[1] === b, \
                 l === i.ariaLabelledByElements, r.hasAttribute('aria-labelledby')].join()",
                "true,true,2,true,true,true,false",
            ),
            (
                "i.ariaLabelledByElements = [a, b]; var same = l === i.ariaLabelledByElements; \
                 i.ariaLabelledByElements = [b]; [same, i.ariaLabelledByElements[0] === b, \
                 l.length].join()",
                "true,true,2",
            ),
            (
                "i.ariaLabelledByElements = []; var empty = i.ariaLabelledByElements; \
                 i.ariaLabelledByElements = null; \
                 [empty.length, Object.isFrozen(empty), i.ariaLabelledByElements].join()",
                "0,true,",
            ),
            // Entfernte Elemente fehlen, bis sie zurück sind.
            (
                "i.ariaControlsElements = [a, b]; b.remove(); var c = i.ariaControlsElements; \
                 document.body.append(b); var back = i.ariaControlsElements; \
                 [c.length, c[0] === a, back.length, back !== c].join()",
                "1,true,2,true",
            ),
            // Nicht in den eigenen Shadow Tree und nicht in ein anderes
            // Dokument.
            (
                "var inner = document.createElement('span'); \
                 r.attachShadow({mode: 'open'}).append(inner); \
                 var foreign = document.implementation.createHTMLDocument('').body; \
                 i.ariaActiveDescendantElement = inner; var hidden = \
                 i.ariaActiveDescendantElement; i.ariaOwnsElements = [foreign, a, inner, r]; \
                 [hidden, i.ariaOwnsElements.map(e => e.id || e.localName).join(' ')].join()",
                ",a r",
            ),
            // Falsche Typen ändern nichts.
            (
                "i.ariaDetailsElements = [a]; var errors = [document, [a, 'x'], 5, \
                 [document.createTextNode('x')]].map(v => { try { \
                 i.ariaDetailsElements = v; return 'nein' } catch (e) { return e.name } }); \
                 errors.push(i.ariaDetailsElements.length); errors.join()",
                "TypeError,TypeError,TypeError,TypeError,1",
            ),
            (
                "try { i.ariaActiveDescendantElement = document.createTextNode('x'); 'nein' } \
                 catch (e) { e.name }",
                "TypeError",
            ),
        ],
    );
}

#[test]
fn internals_data_costs_memory() {
    let small = Scripting {
        dom_bytes: 1 << 20,
        ..VIRTUAL
    };
    // Ersetzte und gelöschte Werte geben ihren Speicher zurück.
    let html = format!(
        "<!DOCTYPE html><body><script>var log = ['an']; {WITH_INTERNALS} \
         var e = new XI(); document.body.append(e); var v = 'x'.repeat(100000);</script>\
         <script>for (var n = 0; n < 50; n++) {{ e.i.role = v + n; e.i.states.add(v + n); \
         e.i.states.delete(v + n); e.i.ariaOwnsElements = Array(1000).fill(e); \
         e.i.ariaOwnsElements; }} e.i.states.add(v); e.i.states.clear(); \
         log.push('fertig');</script>"
    );
    let mut page = load_files(&[("a.html", html.as_bytes())], small);
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "an,fertig");
    assert_eq!(reports(&page), []);
    // Was bleibt, zählt.
    for source in [
        "for (var n = 0;; n++) e.i.states.add(v + n);",
        "var keep = []; for (;;) { var k = new XI(); k.i.role = v; keep.push(k); }",
        "var keep = []; var many = Array(10000).fill(e); \
         for (;;) { var k = new XI(); k.i.ariaFlowToElements = many; keep.push(k); }",
    ] {
        let html = format!(
            "<!DOCTYPE html><body><script>var log = ['an']; {WITH_INTERNALS} \
             var e = new XI(); var v = 'x'.repeat(100000);</script>\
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
