//! Custom Elements (Schritte 22c-1 und 22c-2): `customElements` mit
//! `define()`, `get()`, `getName()`, `whenDefined()` und `upgrade()`,
//! [HTMLConstructor], *create an element* in `createElement()`, Upgrades mit
//! ihren Reaktionen, die Rückrufe beim Einfügen, Entfernen, Übernehmen und
//! Ändern von Attributen, [CEReactions] und `:defined`.

use super::{check, loaded, log};

/// Ein Listener für `error`, der gemeldete Ausnahmen mit ihrem Namen ins
/// Log schreibt.
const ERRORS: &str = "var log = []; window.addEventListener('error', e => { \
                      log.push('error ' + e.error.name); e.preventDefault(); });";

#[test]
fn the_registry_defines_and_finds_constructors() {
    let mut page = loaded(&format!(
        "<!DOCTYPE html><script>{ERRORS} class XA extends HTMLElement {{}}</script>"
    ));
    check(
        &mut page,
        &[
            (
                "[customElements === window.customElements, \
                 customElements instanceof CustomElementRegistry, \
                 Object.prototype.toString.call(customElements), \
                 customElements.get('x-a') === undefined, customElements.getName(XA)].join()",
                "true,true,[object CustomElementRegistry],true,",
            ),
            (
                "customElements.define('x-a', XA); \
                 [customElements.get('x-a') === XA, customElements.getName(XA), \
                 customElements.getName(class extends HTMLElement {})].join()",
                "true,x-a,",
            ),
            (
                "try { customElements.getName({}); 'nein' } catch (e) { e.name }",
                "TypeError",
            ),
            // Erst der Konstruktor, dann der Name, dann was schon definiert
            // ist, dann `extends`.
            (
                "class N extends HTMLElement {} \
                 [['xb', () => {}], ['x-b', {}], ['x-b', () => {}], ['xb', N], ['font-face', N], \
                 ['x-a', N], ['x-c', XA], ['x-d', N, {extends: 'x-e'}], \
                 ['x-d', N, {extends: 'blink'}], ['x-d', N, {extends: 'P'}]].map(args => { \
                 try { customElements.define(...args); return 'ja' } catch (e) { return e.name } \
                 }).join()",
                "TypeError,TypeError,TypeError,SyntaxError,SyntaxError,NotSupportedError,\
                 NotSupportedError,NotSupportedError,NotSupportedError,NotSupportedError",
            ),
            (
                "var p = customElements.whenDefined('x-z'); \
                 [p instanceof Promise, p === customElements.whenDefined('x-z'), \
                 customElements.whenDefined('x-a') === customElements.whenDefined('x-a')].join()",
                "true,true,false",
            ),
            (
                "class XZ extends HTMLElement {} \
                 p.then(c => log.push('z ' + (c === XZ))); \
                 customElements.whenDefined('x-a').then(c => log.push('a ' + (c === XA))); \
                 customElements.whenDefined('nein').catch(e => log.push('nein ' + e.name)); \
                 customElements.define('x-z', XZ); 'ok'",
                "ok",
            ),
        ],
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    // Die erfüllten Promises reihen ihre Reaktionen gleich ein, `p` erst
    // mit `define()`.
    assert_eq!(log(&mut page), "a true,nein SyntaxError,z true");
}

#[test]
fn define_reads_the_constructor_in_order() {
    let mut page = loaded(&format!(
        "<!DOCTYPE html><script>{ERRORS} var order = []; \
         function F() {{}} F.prototype.attributeChangedCallback = function () {{}}; \
         F.prototype = new Proxy(F.prototype, {{ get(t, k, r) {{ order.push(String(k)); \
         return Reflect.get(t, k, r) }} }}); \
         var C = new Proxy(F, {{ get(t, k, r) {{ order.push('C.' + String(k)); \
         if (k === 'observedAttributes') return ['a']; \
         if (k === 'formAssociated') return 1; \
         return Reflect.get(t, k, r) }} }});</script>"
    ));
    check(
        &mut page,
        &[
            (
                "customElements.define('x-o', C); order.join()",
                "C.prototype,connectedCallback,disconnectedCallback,adoptedCallback,\
                 attributeChangedCallback,C.observedAttributes,\
                 C.disabledFeatures,C.formAssociated,formAssociatedCallback,formResetCallback,\
                 formDisabledCallback,formStateRestoreCallback",
            ),
            ("customElements.get('x-o') === C", "true"),
            // Während eine Definition liest, wirft jede weitere.
            (
                "var inner; class XR extends HTMLElement {} \
                 customElements.define('x-outer', new Proxy(XR, { get(t, k, r) { \
                 if (k === 'prototype') { try { customElements.define('x-inner', \
                 class extends HTMLElement {}); inner = 'ja' } catch (e) { inner = e.name } } \
                 return Reflect.get(t, k, r) } })); inner",
                "NotSupportedError",
            ),
            (
                "function F() {} F.prototype = 1; \
                 try { customElements.define('x-np', F); 'nein' } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "class XL extends HTMLElement { get connectedCallback() { return 1 } } \
                 try { customElements.define('x-l', XL); 'nein' } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "[customElements.get('x-np'), customElements.get('x-l'), \
                 customElements.define('x-inner', class extends HTMLElement {})].join()",
                ",,",
            ),
        ],
    );
}

#[test]
fn html_constructors_create_custom_elements() {
    let mut page = loaded(&format!(
        "<!DOCTYPE html><script>{ERRORS} class XA extends HTMLElement {{}} \
         customElements.define('x-a', XA); \
         class XP extends HTMLParagraphElement {{}} \
         customElements.define('x-p', XP, {{extends: 'p'}});</script>"
    ));
    check(
        &mut page,
        &[
            (
                "var a = new XA(); [a instanceof XA, a instanceof HTMLElement, a.localName, \
                 a.namespaceURI, a.prefix, a.ownerDocument === document, a.parentNode, \
                 a.matches(':defined'), a.outerHTML, a === new XA()].join()",
                "true,true,x-a,http://www.w3.org/1999/xhtml,,true,,true,<x-a></x-a>,false",
            ),
            (
                "var p = new XP(); [p instanceof XP, p instanceof HTMLParagraphElement, \
                 p.localName, p.matches(':defined'), p.outerHTML].join()",
                "true,true,p,true,<p is=\"x-p\"></p>",
            ),
            // Die Beispiele aus dem Standard: new.target ist die Schnittstelle
            // selbst, eine autonome Klasse erbt nicht von HTMLElement, eine
            // erweiterte von der falschen Schnittstelle.
            (
                "customElements.define('bad-1', HTMLButtonElement); \
                 customElements.define('bad-2', class extends HTMLParagraphElement {}); \
                 customElements.define('bad-3', class extends HTMLQuoteElement {}, {extends: 'p'}); \
                 [() => new HTMLElement(), () => HTMLElement(), () => new HTMLButtonElement(), \
                 () => new (class extends HTMLElement {})(), \
                 () => new (customElements.get('bad-2'))(), \
                 () => new (customElements.get('bad-3'))()].map(f => { \
                 try { f(); return 'ja' } catch (e) { return e.name } }).join()",
                "TypeError,TypeError,TypeError,TypeError,TypeError,TypeError",
            ),
            (
                "customElements.define('x-m', class extends HTMLMediaElement {}); \
                 customElements.define('x-u', class extends HTMLUnknownElement {}); \
                 ['x-m', 'x-u'].map(n => { try { new (customElements.get(n))(); return 'ja' } \
                 catch (e) { return e.name } }).join()",
                "TypeError,TypeError",
            ),
        ],
    );
}

#[test]
fn create_element_constructs_synchronously() {
    let mut page = loaded(&format!(
        "<!DOCTYPE html><script>{ERRORS} \
         class XA extends HTMLElement {{ constructor() {{ super(); log.push('ctor'); }} }} \
         customElements.define('x-a', XA); \
         class XP extends HTMLParagraphElement {{ constructor() {{ super(); log.push('ctor p'); }} }} \
         customElements.define('x-p', XP, {{extends: 'p'}});</script>"
    ));
    check(
        &mut page,
        &[
            (
                "var a = document.createElement('X-A'); log.push(a instanceof XA); \
                 var b = document.createElementNS('http://www.w3.org/1999/xhtml', 'h:x-a'); \
                 log.push(b instanceof XA, b.prefix, b.tagName); log.join()",
                "ctor,true,ctor,true,h,H:X-A",
            ),
            (
                "log = []; var p = document.createElement('p', {is: 'x-p'}); \
                 log.push(p instanceof XP, p.outerHTML); \
                 var q = document.createElement('x-p'); \
                 log.push(q instanceof XP, q.matches(':defined')); \
                 var d = document.createElement('div', {is: 'x-p'}); \
                 log.push(d instanceof HTMLDivElement, d.matches(':defined'), d.outerHTML); \
                 var s = document.createElementNS('http://www.w3.org/2000/svg', 'x-a'); \
                 log.push(s instanceof XA, s.matches(':defined')); log.join()",
                "ctor p,true,<p is=\"x-p\"></p>,false,false,true,false,<div is=\"x-p\"></div>,\
                 false,true",
            ),
            // Ein Dokument ohne Fenster hat keine Registry.
            (
                "log = []; var o = document.implementation.createHTMLDocument('').createElement('x-a'); \
                 [o instanceof XA, o.matches(':defined'), log.length].join()",
                "false,false,0",
            ),
        ],
    );
}

#[test]
fn a_failing_constructor_gives_an_unknown_element() {
    let mut page = loaded(&format!(
        "<!DOCTYPE html><script>{ERRORS} \
         customElements.define('x-attr', class extends HTMLElement {{ \
         constructor() {{ super(); this.setAttribute('a', 'b'); }} }}); \
         customElements.define('x-child', class extends HTMLElement {{ \
         constructor() {{ super(); this.append('t'); }} }}); \
         customElements.define('x-other', class extends HTMLElement {{ \
         constructor() {{ return document.createElement('div'); }} }}); \
         customElements.define('x-throw', class extends HTMLElement {{ \
         constructor() {{ super(); throw new Error('nein'); }} }}); \
         customElements.define('x-plain', class extends HTMLElement {{ \
         constructor() {{ return {{}}; }} }}); \
         customElements.define('x-doc', class extends HTMLElement {{ \
         constructor() {{ return document.implementation.createHTMLDocument('').createElement('x-doc'); }} }});\
         </script>"
    ));
    check(
        &mut page,
        &[
            (
                "['x-attr', 'x-child', 'x-other', 'x-throw', 'x-plain', 'x-doc'].map(n => { \
                 var e = document.createElement(n); \
                 return [e.constructor.name, e.localName, e.matches(':defined'), \
                 e.attributes.length, e.childNodes.length].join(' ') }).join()",
                "HTMLUnknownElement x-attr false 0 0,HTMLUnknownElement x-child false 0 0,\
                 HTMLUnknownElement x-other false 0 0,HTMLUnknownElement x-throw false 0 0,\
                 HTMLUnknownElement x-plain false 0 0,HTMLUnknownElement x-doc false 0 0",
            ),
            (
                "log.join()",
                "error NotSupportedError,error NotSupportedError,error NotSupportedError,\
                 error Error,error TypeError,error NotSupportedError",
            ),
        ],
    );
}

#[test]
fn define_upgrades_elements_in_the_document() {
    let mut page = loaded(&format!(
        "<!DOCTYPE html><x-a id=one a=1 b=2></x-a><div id=host></div><x-a id=two c=3></x-a>\
         <script>{ERRORS} \
         var host = document.getElementById('host'); \
         var sr = host.attachShadow({{mode: 'closed'}}); sr.innerHTML = '<x-a id=three></x-a>'; \
         var loose = document.createElement('x-a'); loose.id = 'loose'; \
         class XA extends HTMLElement {{ \
           static get observedAttributes() {{ return ['a', 'c']; }} \
           constructor() {{ super(); log.push('ctor ' + this.id); }} \
           connectedCallback() {{ log.push('connected ' + this.id); }} \
           attributeChangedCallback(name, old, value, ns) {{ \
             log.push(['attr', this.id, name, old, value, ns].join(' ')); }} \
         }}</script>"
    ));
    check(
        &mut page,
        &[
            (
                "var one = document.getElementById('one'); \
                 [one.matches(':defined'), loose.matches(':defined'), one instanceof XA, \
                 document.querySelectorAll(':not(:defined)').length].join()",
                "false,false,false,2",
            ),
            (
                "customElements.define('x-a', XA); log.join()",
                "ctor one,attr one a  1 ,connected one,ctor three,connected three,\
                 ctor two,attr two c  3 ,connected two",
            ),
            (
                "[one instanceof XA, one.matches(':defined'), loose.matches(':defined'), \
                 document.querySelectorAll(':not(:defined)').length].join()",
                "true,true,false,0",
            ),
            // Einfügen ins Dokument macht ein Upgrade, vor dem Ende des
            // Aufrufs.
            (
                "log = []; document.body.append(loose); log.push('danach'); log.join()",
                "ctor loose,connected loose,danach",
            ),
            // `upgrade()` auch außerhalb des Dokuments, ohne
            // `connectedCallback`.
            (
                "log = []; var tpl = document.createElement('template'); \
                 tpl.innerHTML = '<x-a id=inner></x-a>'; \
                 var later = document.createElement('div'); later.append(tpl.content); \
                 log.push('vorher'); customElements.upgrade(later); log.join()",
                "vorher,ctor inner",
            ),
            (
                "log = []; customElements.upgrade(document); customElements.upgrade(later); \
                 log.length",
                "0",
            ),
        ],
    );
}

#[test]
fn an_upgrade_runs_once_even_when_reentered() {
    // Das Beispiel aus dem Standard (*upgrade an element*, Schritt 1).
    let mut page = loaded(&format!(
        "<!DOCTYPE html><x-r id=a></x-r><x-r id=b></x-r><script>{ERRORS} \
         customElements.define('x-r', class extends HTMLElement {{ constructor() {{ \
           super(); log.push('r ' + this.id); \
           if (this.id == 'a') {{ var b = document.querySelector('#b'); b.remove(); \
             document.body.appendChild(b); log.push('wieder'); }} }} }});</script>"
    ));
    check(&mut page, &[("log.join()", "r a,r b,wieder")]);
}

#[test]
fn failed_upgrades_are_reported_and_stay_failed() {
    let mut page = loaded(&format!(
        "<!DOCTYPE html><x-f id=f></x-f><x-u id=u></x-u><script>{ERRORS} var fail = true; \
         var f = document.getElementById('f'), u = document.getElementById('u'); \
         u.attachShadow({{mode: 'open'}}); \
         class XF extends HTMLElement {{ constructor() {{ super(); \
           if (fail) throw new Error('kaputt'); log.push('ok ' + this.id); }} }} \
         customElements.define('x-f', XF); \
         customElements.define('x-u', class extends HTMLElement {{ \
           static get disabledFeatures() {{ return ['shadow']; }} \
           constructor() {{ super(); log.push('nie'); }} }});</script>"
    ));
    check(
        &mut page,
        &[
            ("log.join()", "error Error,error NotSupportedError"),
            (
                "[f.matches(':defined'), u.matches(':defined'), u instanceof HTMLElement].join()",
                "false,false,true",
            ),
            // Ein gescheitertes Element bekommt kein zweites Upgrade.
            (
                "log = []; fail = false; document.body.append(f); customElements.upgrade(f); \
                 [f.matches(':defined'), log.length].join()",
                "false,0",
            ),
            (
                "log = []; var g = document.createElement('x-f'); \
                 [g instanceof XF, g.matches(':defined'), log.join()].join()",
                "true,true,ok ",
            ),
            // *disable shadow* verbietet `attachShadow()`.
            (
                "try { document.createElement('x-u').attachShadow({mode: 'open'}); 'nein' } \
                 catch (e) { e.name }",
                "NotSupportedError",
            ),
        ],
    );
}

#[test]
fn copies_and_parsed_elements_are_upgraded() {
    let mut page = loaded(&format!(
        "<!DOCTYPE html><script>{ERRORS} \
         class XK extends HTMLElement {{ constructor() {{ super(); log.push('k ' + this.id); }} \
           connectedCallback() {{ log.push('connected ' + this.id); }} }} \
         class XP extends HTMLParagraphElement {{ constructor() {{ super(); log.push('p ' + this.id); }} }} \
         var early = document.createElement('x-k'); early.id = 'early'; \
         customElements.define('x-k', XK); customElements.define('x-p', XP, {{extends: 'p'}}); \
         log.push('definiert');</script>\
         <x-k id=parsed></x-k><p is=x-p id=para></p>\
         <script>log.push('skript ' + (document.getElementById('parsed') instanceof XK) + ' ' + \
         (document.getElementById('para') instanceof XP));</script>"
    ));
    check(
        &mut page,
        &[
            (
                "log.join()",
                "definiert,k ,connected parsed,p ,skript true true",
            ),
            (
                "log = []; var copy = early.cloneNode(); copy.id = 'copy'; \
                 [copy instanceof XK, early instanceof XK, log.join()].join()",
                "true,false,k early",
            ),
            (
                "log = []; var tpl = document.createElement('template'); \
                 tpl.innerHTML = '<x-k id=t></x-k><p is=x-p id=tp></p>'; \
                 var inert = tpl.content.firstChild; \
                 var imported = document.importNode(tpl.content, true); \
                 [inert instanceof XK, imported.firstChild instanceof XK, \
                 imported.lastChild instanceof XP, imported.lastChild.outerHTML, log.join()].join()",
                "false,true,true,<p is=\"x-p\" id=\"tp\"></p>,k t,p tp",
            ),
        ],
    );
}

#[test]
fn upgrades_at_a_parser_pause_run_their_callbacks_afterwards() {
    // Die Elemente des Parsers kommen an der Pause vor dem zweiten Skript
    // dran, außerhalb von JavaScript. Ein gescheitertes Upgrade ruft
    // `connectedCallback` nicht auf, ein gelungenes erst danach.
    let mut page = loaded(&format!(
        "<!DOCTYPE html><script>{ERRORS} \
         customElements.define('x-bad', class extends HTMLElement {{ \
           constructor() {{ super(); throw new TypeError('b'); }} \
           connectedCallback() {{ log.push('bad connected'); }} }}); \
         customElements.define('x-good', class extends HTMLElement {{ \
           constructor() {{ super(); log.push('good'); }} \
           connectedCallback() {{ log.push('good connected ' + this.matches(':defined')); }} }}); \
         </script><x-bad></x-bad><x-good></x-good><script>log.push('next');</script>"
    ));
    check(
        &mut page,
        &[(
            "log.join()",
            "error TypeError,good,good connected true,next",
        )],
    );
}

/// Ein Custom Element `x-a`, das jeden Rückruf ins Log schreibt; Dokumente
/// heißen `main` (das der Seite) und `neu` (`doc`, ohne Fenster).
const LIFECYCLE: &str = "var doc = document.implementation.createHTMLDocument(); \
     var label = d => d === document ? 'main' : d === doc ? 'neu' : '?'; \
     class XA extends HTMLElement { \
       connectedCallback() { log.push('c ' + this.id + ' ' + label(this.ownerDocument)); } \
       disconnectedCallback() { log.push('d ' + this.id + ' ' + this.isConnected); } \
       adoptedCallback(old, now) { log.push('a ' + this.id + ' ' + label(old) + ' ' + label(now)); } \
     } \
     customElements.define('x-a', XA);";

#[test]
fn lifecycle_callbacks_follow_insertion_removal_and_adoption() {
    let mut page = loaded(&format!(
        "<!DOCTYPE html><body><script>{ERRORS} {LIFECYCLE}</script>"
    ));
    check(
        &mut page,
        &[
            // Außerhalb des Dokuments kein Rückruf; die Rückrufe laufen, bevor
            // der Aufruf zurückkehrt.
            (
                "var a = document.createElement('x-a'); a.id = 'a'; \
                 var div = document.createElement('div'); div.appendChild(a); \
                 log.push('draußen'); document.body.appendChild(div); log.push('drin'); \
                 log.join()",
                "draußen,c a main,drin",
            ),
            // Umziehen im Dokument: erst weg, dann wieder da.
            (
                "log = []; document.body.appendChild(a); a.remove(); log.join()",
                "d a true,c a main,d a false",
            ),
            // In ein Dokument ohne Fenster und zurück, wie die WPT.
            (
                "log = []; doc.body.appendChild(a); document.adoptNode(a); \
                 document.importNode(a); log.join()",
                "a a main neu,c a neu,d a false,a a neu main",
            ),
            // Shadow Trees zählen mit, beim Einfügen und Entfernen.
            (
                "log = []; var host = document.createElement('div'); \
                 var root = host.attachShadow({mode: 'open'}); root.append(a); \
                 var b = new XA(); b.id = 'b'; host.append(b); \
                 document.body.append(host); host.remove(); log.join()",
                "c a main,c b main,d a false,d b false",
            ),
            // `textContent` und `replaceChildren` entfernen in Baumordnung.
            (
                "log = []; div.replaceChildren(a, b); div.textContent = ''; \
                 document.body.append(a, b); document.body.replaceChildren(div); log.join()",
                "c a main,c b main,d a false,d b false,c a main,c b main,d a false,d b false",
            ),
        ],
    );
}

#[test]
fn callbacks_and_upgrades_keep_the_order_of_the_tree() {
    // Ein Element mit Definition aus einem Dokument ohne Fenster ist noch
    // *undefined* und wird beim Einfügen ins Dokument aufgerüstet, nach dem
    // Rückruf des Elements davor.
    let mut page = loaded(&format!(
        "<!DOCTYPE html><body><script>{ERRORS} \
         class XD extends HTMLElement {{ \
           constructor() {{ super(); log.push('new ' + this.id); }} \
           connectedCallback() {{ log.push('c ' + this.id); }} }} \
         customElements.define('x-d', XD);</script>"
    ));
    check(
        &mut page,
        &[(
            "log = []; var doc = document.implementation.createHTMLDocument(); \
             var first = new XD(); first.id = 'first'; \
             var second = doc.createElement('x-d'); second.id = 'second'; \
             var fragment = document.createDocumentFragment(); \
             fragment.append(first, second); log.push(second instanceof XD); \
             document.body.append(fragment); \
             log.push(second instanceof XD); log.join()",
            "new ,false,c first,new second,c second,true",
        )],
    );
}

#[test]
fn attribute_changes_reach_observed_attributes() {
    let mut page = loaded(&format!(
        "<!DOCTYPE html><body><script>{ERRORS} \
         class XB extends HTMLElement {{ \
           static get observedAttributes() {{ return ['title', 'data-x', 'class']; }} \
           attributeChangedCallback(name, old, now, ns) {{ log.push([name, old, now, ns].join('|')); }} }} \
         customElements.define('x-b', XB); var b = new XB();</script>"
    ));
    check(
        &mut page,
        &[
            (
                "log = []; b.setAttribute('title', 'a'); b.title = 'b'; b.setAttribute('lang', 'de'); \
                 b.removeAttribute('title'); log.join()",
                "title||a|,title|a|b|,title|b||",
            ),
            (
                "log = []; b.dataset.x = '1'; delete b.dataset.x; b.classList.add('k'); \
                 b.className = 'm'; b.classList = 'n'; log.join()",
                "data-x||1|,data-x|1||,class||k|,class|k|m|,class|m|n|",
            ),
            (
                "log = []; b.setAttributeNS('urn:x', 'p:title', 'n'); \
                 var attr = document.createAttribute('title'); attr.value = 'v'; \
                 b.setAttributeNode(attr); attr.value = 'w'; b.toggleAttribute('title'); \
                 b.attributes.removeNamedItemNS('urn:x', 'title'); log.join()",
                "title||n|urn:x,title||v|,title|v|w|,title|w||,title|n||urn:x",
            ),
            // Ein Fehler im Rückruf wird gemeldet; der Aufruf geht weiter.
            (
                "log = []; class XE extends HTMLElement { static observedAttributes = ['t']; \
                 attributeChangedCallback() { throw new TypeError('x'); } } \
                 customElements.define('x-e', XE); new XE().setAttribute('t', '1'); \
                 log.push('weiter'); log.join()",
                "error TypeError,weiter",
            ),
        ],
    );
}

#[test]
fn the_xml_parser_reads_the_is_attribute() {
    let mut page = loaded(&format!(
        "<!DOCTYPE html><body><script>{ERRORS} \
         class XP extends HTMLParagraphElement {{}} \
         customElements.define('x-p', XP, {{extends: 'p'}});</script>"
    ));
    check(
        &mut page,
        &[(
            "var xml = new DOMParser().parseFromString(\
             '<p xmlns=\"http://www.w3.org/1999/xhtml\" is=\"x-p\"/>', 'application/xhtml+xml'); \
             var copy = document.importNode(xml.documentElement); \
             [xml.documentElement instanceof XP, copy instanceof XP, copy.outerHTML].join()",
            "false,true,<p xmlns=\"http://www.w3.org/1999/xhtml\" is=\"x-p\"></p>",
        )],
    );
}

#[test]
fn the_parser_constructs_custom_elements_before_attributes_and_children() {
    // *create an element for a token*: Der Konstruktor sieht weder
    // Attribute noch Kinder noch das Markup danach; dann kommen die
    // Attribute (mit `attributeChangedCallback`), das Einfügen (mit
    // `connectedCallback`) und erst danach die Kinder.
    let mut page = loaded(&format!(
        "<!DOCTYPE html><body><script>{ERRORS} \
         class XA extends HTMLElement {{ \
           constructor() {{ super(); log.push(['a', this.attributes.length, this.childNodes.length, \
             this.isConnected, document.getElementById('after') === null].join(' ')); }} \
           static get observedAttributes() {{ return ['id']; }} \
           attributeChangedCallback(name, old, value) {{ \
             log.push(['attr', name, old, value, this.childNodes.length].join(' ')); }} \
           connectedCallback() {{ log.push('c ' + this.parentNode.id + ' ' + this.childNodes.length); }} }} \
         customElements.define('x-a', XA); \
         class XP extends HTMLParagraphElement {{ \
           constructor() {{ super(); log.push('p ' + this.attributes.length); }} }} \
         customElements.define('x-p', XP, {{extends: 'p'}});</script>\
         <div id=before><x-a id=one>text<b>b</b></x-a></div><p is=x-p id=two>p</p><span id=after></span>"
    ));
    check(
        &mut page,
        &[
            (
                "log.join()",
                "a 0 0 false true,attr id  one 0,c before 0,p 0",
            ),
            (
                "var one = document.getElementById('one'), two = document.getElementById('two'); \
                 [one instanceof XA, one.textContent, two instanceof XP, \
                 two.getAttribute('is'), two.textContent].join()",
                "true,textb,true,x-p,p",
            ),
        ],
    );
}

#[test]
fn parser_constructors_block_document_write_and_may_fail() {
    let mut page = loaded(&format!(
        "<!DOCTYPE html><body><script>{ERRORS} \
         customElements.define('x-bad', class extends HTMLElement {{ \
           constructor() {{ super(); throw new TypeError('b'); }} }}); \
         customElements.define('x-w', class extends HTMLElement {{ constructor() {{ super(); \
           for (const [name, call] of [['write', () => document.write('<i>')], \
             ['open', () => document.open()], ['close', () => document.close()]]) {{ \
             try {{ call(); log.push(name + ' ok'); }} catch (e) {{ log.push(name + ' ' + e.name); }} \
           }} }} }});</script>\
         <x-bad id=bad>kind</x-bad><x-w></x-w><script>var bad = document.getElementById('bad'); \
         log.push([bad instanceof HTMLUnknownElement, bad.matches(':defined'), bad.textContent, \
         document.querySelectorAll('i').length].join(' '));</script>"
    ));
    check(
        &mut page,
        &[(
            "log.join()",
            "error TypeError,write InvalidStateError,open InvalidStateError,\
             close InvalidStateError,true false kind 0",
        )],
    );
}

#[test]
fn microtasks_run_before_a_parser_constructor() {
    // Der Parser fügt `span` in den Host ein; `slotchange` wartet als
    // Mikroaufgabe und läuft im Checkpoint vor dem Konstruktor.
    let mut page = loaded(&format!(
        "<!DOCTYPE html><body><div><script>{ERRORS} \
         var root = document.currentScript.parentNode.attachShadow({{mode: 'open'}}); \
         root.innerHTML = '<slot name=s></slot>'; \
         root.firstChild.addEventListener('slotchange', () => log.push('slotchange')); \
         customElements.define('x-m', class extends HTMLElement {{ \
           constructor() {{ super(); log.push('m'); }} }});</script>\
         <span slot=s>s</span><x-m></x-m></div>"
    ));
    check(&mut page, &[("log.join()", "slotchange,m")]);
}

#[test]
fn written_and_reconstructed_custom_elements_are_constructed() {
    // Im Geschriebenen ohne Checkpoint, aber ebenso synchron; ein beim
    // Wiederherstellen neu angelegtes `b` hat seinen eigenen Konstruktor,
    // sein Text kommt danach.
    let mut page = loaded(&format!(
        "<!DOCTYPE html><body><script>{ERRORS} \
         customElements.define('x-a', class extends HTMLElement {{ \
           constructor() {{ super(); \
             log.push('a ' + this.attributes.length + ' ' + (document.getElementById('w') === null)); }} \
           connectedCallback() {{ log.push('c ' + this.id); }} }}); \
         class XB extends HTMLElement {{ \
           constructor() {{ super(); log.push('b ' + this.childNodes.length); }} }} \
         customElements.define('x-b', XB, {{extends: 'b'}}); \
         document.write('<x-a id=w>w</x-a>'); var w = document.getElementById('w'); \
         log.push('nach write ' + (w instanceof customElements.get('x-a')) + ' ' + w.textContent);\
         </script><p><b is=x-b>1</p>2</b><script>var all = [...document.querySelectorAll('b')]; \
         log.push(all.length + ' ' + all.every(b => b instanceof XB) + ' ' + all[1].textContent);</script>"
    ));
    check(
        &mut page,
        &[(
            "log.join()",
            "a 0 true,c w,nach write true w,b 0,b 0,2 true 2",
        )],
    );
}

#[test]
fn parser_custom_elements_activate_their_handler_attributes() {
    // Der Konstruktor legt den Wrapper an, bevor die Attribute des Tokens
    // kommen; die Handler aus ihnen gelten trotzdem.
    let mut page = loaded(&format!(
        "<!DOCTYPE html><body><script>{ERRORS} \
         customElements.define('x-h', class extends HTMLElement {{}}); \
         customElements.define('x-q', class extends HTMLParagraphElement {{}}, {{extends: 'p'}});</script>\
         <x-h id=h onclick=\"log.push('h')\"></x-h><p is=x-q id=q onclick=\"log.push('q')\"></p>"
    ));
    check(
        &mut page,
        &[(
            "var h = document.getElementById('h'), q = document.getElementById('q'); \
             h.dispatchEvent(new Event('click')); q.dispatchEvent(new Event('click')); \
             [typeof h.onclick, typeof q.onclick, log.join()].join()",
            "function,function,h,q",
        )],
    );
}
