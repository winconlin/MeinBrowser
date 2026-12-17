//! Shadow Trees (Schritt 22a): `attachShadow()`, `ShadowRoot`, Knoten in
//! Shadow Trees, Ereignisse mit *retarget*, Fokus und `:host`.

use super::{ReportKind, Scripting, VIRTUAL, check, load_files, loaded, log, report, reports};

#[test]
fn attach_shadow_makes_a_shadow_root() {
    let mut page = loaded(
        "<!DOCTYPE html><div id=h><b>licht</b></div><script>var log = [];\
         var h = document.getElementById('h'); var sr = h.attachShadow({mode: 'open'});</script>",
    );
    check(
        &mut page,
        &[
            (
                "[sr instanceof ShadowRoot, sr instanceof DocumentFragment, \
                 Object.prototype.toString.call(sr), sr.nodeType, sr.nodeName].join()",
                "true,true,[object ShadowRoot],11,#document-fragment",
            ),
            (
                "[sr.mode, sr.host === h, sr.delegatesFocus, sr.slotAssignment, sr.clonable, \
                 sr.serializable, h.shadowRoot === sr, sr.parentNode, sr.ownerDocument === document].join()",
                "open,true,false,named,false,false,true,,true",
            ),
            (
                "try { new ShadowRoot(); 'nein' } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "try { h.attachShadow({mode: 'open'}); 'nein' } catch (e) { e.name }",
                "NotSupportedError",
            ),
            // Nur bestimmte HTML-Elemente und Custom-Element-Namen.
            (
                "['input', 'img', 'span', 'article', 'x-y', 'font-face', 'X-y'].map(n => { \
                 try { document.createElement(n).attachShadow({mode: 'open'}); return 'ja' } \
                 catch (e) { return e.name } }).join()",
                "NotSupportedError,NotSupportedError,ja,ja,ja,NotSupportedError,ja",
            ),
            (
                "try { document.createElementNS('http://www.w3.org/2000/svg', 'div')\
                 .attachShadow({mode: 'open'}); 'nein' } catch (e) { e.name }",
                "NotSupportedError",
            ),
            // `mode` ist Pflicht, die Werte sind ein Enum, eine Registry
            // gibt es noch nicht.
            (
                "[{}, {mode: 'OPEN'}, {mode: 'open', slotAssignment: 'auto'}, \
                 {mode: 'open', customElementRegistry: {}}].map(init => { \
                 try { document.createElement('div').attachShadow(init); return 'ja' } \
                 catch (e) { return e.name } }).join()",
                "TypeError,TypeError,TypeError,TypeError",
            ),
            (
                "var d = document.createElement('div'); \
                 var c = d.attachShadow({mode: 'closed', delegatesFocus: 1, slotAssignment: 'manual', \
                 clonable: 'ja', serializable: true, customElementRegistry: null}); \
                 [d.shadowRoot, c.mode, c.delegatesFocus, c.slotAssignment, c.clonable, c.serializable].join()",
                ",closed,true,manual,true,true",
            ),
            // Die Mitglieder von ShadowRootInit in lexikographischer Folge.
            (
                "var read = []; var init = {}; \
                 for (const name of ['slotAssignment', 'serializable', 'mode', 'delegatesFocus', \
                 'customElementRegistry', 'clonable']) Object.defineProperty(init, name, \
                 { get() { read.push(name); return name === 'mode' ? 'open' : undefined } }); \
                 document.createElement('div').attachShadow(init); read.join()",
                "clonable,customElementRegistry,delegatesFocus,mode,serializable,slotAssignment",
            ),
        ],
    );
}

#[test]
fn shadow_trees_hang_off_their_host() {
    let mut page = loaded(
        "<!DOCTYPE html><div id=h><b>licht</b></div><script>var log = [];\
         var h = document.getElementById('h'); var sr = h.attachShadow({mode: 'open'});\
         sr.innerHTML = '<p id=p class=x>innen <i>kursiv</i></p>'; var p = sr.firstChild;</script>",
    );
    check(
        &mut page,
        &[
            (
                "[p.isConnected, sr.isConnected, p.getRootNode() === sr, \
                 p.getRootNode({composed: true}) === document, sr.getRootNode() === sr].join()",
                "true,true,true,true,true",
            ),
            // Der Shadow Tree gehört nicht zu den Kindern des Host.
            (
                "[h.innerHTML, h.childNodes.length, document.getElementById('p'), \
                 document.querySelector('i'), h.textContent].join()",
                "<b>licht</b>,1,,,licht",
            ),
            (
                "[sr.innerHTML, sr.getElementById('p') === p, sr.querySelector('i').textContent, \
                 sr.querySelectorAll('*').length, sr.children.length].join()",
                "<p id=\"p\" class=\"x\">innen <i>kursiv</i></p>,true,kursiv,2,1",
            ),
            // `:host` ist aus dem Shadow Tree heraus der Elternknoten des
            // Shadow Root, ohne Merkmale.
            (
                "[sr.querySelector(':host > p') === p, sr.querySelector(':host(#h) i') !== null, \
                 sr.querySelector('div > p'), sr.querySelector(':host(.y) > p'), \
                 p.matches(':host > p'), h.matches(':host'), document.querySelector(':host')].join()",
                "true,true,,,true,false,",
            ),
            // Der Host verlässt das Dokument mit seinem Shadow Tree.
            (
                "h.remove(); var gone = [p.isConnected, p.getRootNode({composed: true}) === h]; \
                 document.body.appendChild(h); gone.concat(p.isConnected).join()",
                "false,true,true",
            ),
            // Ein Shadow Root lässt sich weder kopieren noch übernehmen; als
            // Fragment gibt er beim Einfügen seine Kinder ab, nur nicht in
            // seinen eigenen Baum.
            (
                "[(() => { try { sr.cloneNode(); return 'nein' } catch (e) { return e.name } })(), \
                 (() => { try { document.adoptNode(sr); return 'nein' } catch (e) { return e.name } })(), \
                 (() => { try { p.appendChild(sr); return 'nein' } catch (e) { return e.name } })()].join()",
                "NotSupportedError,HierarchyRequestError,HierarchyRequestError",
            ),
            (
                "var other = document.createElement('div'); other.appendChild(sr); \
                 [sr.childNodes.length, other.firstChild === p, p.getRootNode() === other].join()",
                "0,true,true",
            ),
        ],
    );
}

#[test]
fn clones_copy_clonable_shadow_roots() {
    let mut page = loaded(
        "<!DOCTYPE html><div id=h><b>licht</b></div><script>var log = [];\
         var h = document.getElementById('h'); \
         var sr = h.attachShadow({mode: 'open', clonable: true, delegatesFocus: true});\
         sr.innerHTML = '<p>innen</p>';</script>",
    );
    check(
        &mut page,
        &[
            (
                "var flat = h.cloneNode(); var copy = flat.shadowRoot; \
                 [flat.childNodes.length, copy !== sr, copy.innerHTML, copy.clonable, \
                 copy.delegatesFocus, copy.host === flat].join()",
                "0,true,<p>innen</p>,true,true,true",
            ),
            (
                "var deep = h.cloneNode(true); [deep.innerHTML, deep.shadowRoot.innerHTML].join()",
                "<b>licht</b>,<p>innen</p>",
            ),
            (
                "var plain = document.createElement('div'); plain.attachShadow({mode: 'open'}); \
                 plain.cloneNode(true).shadowRoot",
                "null",
            ),
            (
                "var imported = document.implementation.createHTMLDocument('').importNode(h, true); \
                 [imported.shadowRoot.innerHTML, imported.shadowRoot.ownerDocument !== document].join()",
                "<p>innen</p>,true",
            ),
        ],
    );
}

#[test]
fn events_are_retargeted_at_the_shadow_boundary() {
    let mut page = loaded(
        "<!DOCTYPE html><div id=h></div><script>var log = [];\
         var h = document.getElementById('h'); var sr = h.attachShadow({mode: 'open'});\
         sr.innerHTML = '<p><i>x</i></p>'; var p = sr.firstChild; var i = p.firstChild;\
         var nm = n => n === window ? 'window' : n === document ? 'document' : n === sr ? 'sr' : \
           n === null ? 'null' : n.nodeName.toLowerCase();\
         var watch = (node, label) => node.addEventListener('x', e => log.push(label + ':' + \
           nm(e.target) + ':' + e.eventPhase + ':' + (window.event === e)));\
         watch(i, 'i'); watch(p, 'p'); watch(sr, 'sr'); watch(h, 'h'); watch(document.body, 'body');\
         watch(window, 'window');</script>",
    );
    check(
        &mut page,
        &[
            // Composed: Außerhalb sieht man den Host als Ziel, im Shadow
            // Tree gibt es kein `window.event`.
            (
                "log = []; var e = new Event('x', {bubbles: true, composed: true}); i.dispatchEvent(e); \
                 log.join(' ')",
                "i:i:2:false p:i:3:false sr:i:3:false h:div:2:true body:div:3:true window:div:3:true",
            ),
            (
                "[nm(e.target), e.composedPath().length, e.eventPhase, nm(e.currentTarget)].join()",
                "div,0,0,null",
            ),
            // Nicht composed: Am Shadow Root ist Schluss, danach ist das Ziel
            // weg.
            (
                "log = []; var f = new Event('x', {bubbles: true}); i.dispatchEvent(f); \
                 [log.join(' '), nm(f.target)].join(' | ')",
                "i:i:2:false p:i:3:false sr:i:3:false | null",
            ),
            // composedPath während des Versands, von innen und von außen.
            (
                "var paths = []; var rec = e => paths.push(e.composedPath().map(nm).join('/')); \
                 i.addEventListener('y', rec); h.addEventListener('y', rec); \
                 i.dispatchEvent(new Event('y', {bubbles: true, composed: true})); paths.join(' | ')",
                "i/p/sr/div/body/html/document/window | i/p/sr/div/body/html/document/window",
            ),
        ],
    );
}

#[test]
fn closed_trees_hide_their_inside() {
    let mut page = loaded(
        "<!DOCTYPE html><div id=h></div><script>var log = [];\
         var h = document.getElementById('h'); var sr = h.attachShadow({mode: 'closed'});\
         sr.innerHTML = '<p>x</p>'; var p = sr.firstChild;\
         var nm = n => n === window ? 'window' : n === document ? 'document' : n === sr ? 'sr' : \
           n === null ? 'null' : n.nodeName.toLowerCase();\
         var paths = []; var rec = label => e => paths.push(label + '=' + e.composedPath().map(nm).join('/'));\
         p.addEventListener('y', rec('p')); h.addEventListener('y', rec('h'));\
         document.addEventListener('y', rec('document'));</script>",
    );
    check(
        &mut page,
        &[
            ("h.shadowRoot", "null"),
            (
                "p.dispatchEvent(new Event('y', {bubbles: true, composed: true})); paths.join(' | ')",
                "p=p/sr/div/body/html/document/window | h=div/body/html/document/window | \
                 document=div/body/html/document/window",
            ),
        ],
    );
}

#[test]
fn related_targets_are_retargeted_too() {
    let mut page = loaded(
        "<!DOCTYPE html><div id=h></div><span id=s></span><script>var log = [];\
         var h = document.getElementById('h'); var s = document.getElementById('s');\
         var sr = h.attachShadow({mode: 'open'}); sr.innerHTML = '<a>1</a><b>2</b>';\
         var a = sr.firstChild; var b = a.nextSibling;\
         var nm = n => n === null ? 'null' : n === sr ? 'sr' : n.nodeName.toLowerCase();\
         var watch = (node, label) => node.addEventListener('focus', e => log.push(label + ':' + \
           nm(e.target) + '>' + nm(e.relatedTarget)));</script>",
    );
    check(
        &mut page,
        &[
            // Vom Shadow Tree in das Dokument: Draußen ist `relatedTarget`
            // der Host.
            (
                "watch(s, 's'); watch(document, 'document'); \
                 s.dispatchEvent(new FocusEvent('focus', {relatedTarget: b, composed: true, bubbles: true})); \
                 log.join(' ')",
                "s:span>div document:span>div",
            ),
            // Innerhalb desselben Shadow Tree bleibt alles innen; Ziel und
            // `relatedTarget` sind danach weg.
            (
                "log = []; watch(a, 'a'); watch(sr, 'sr'); watch(h, 'h'); \
                 var e = new FocusEvent('focus', {relatedTarget: b, composed: true, bubbles: true}); \
                 a.dispatchEvent(e); [log.join(' '), nm(e.target), nm(e.relatedTarget)].join(' | ')",
                "a:a>b sr:a>b | null | null",
            ),
            // Wird das `relatedTarget` zum Ziel selbst, läuft gar nichts.
            (
                "log = []; var r = h.dispatchEvent(new FocusEvent('focus', {relatedTarget: a})); \
                 [r, log.length].join()",
                "true,0",
            ),
        ],
    );
}

#[test]
fn focus_inside_shadow_trees() {
    let mut page = loaded(
        "<!DOCTYPE html><div id=h></div><div id=d></div><input id=out><script>var log = [];\
         var h = document.getElementById('h'); var d = document.getElementById('d');\
         var out = document.getElementById('out');\
         var sr = h.attachShadow({mode: 'open'}); sr.innerHTML = '<input id=a><input id=b>';\
         var a = sr.firstChild; var b = a.nextSibling;\
         var dr = d.attachShadow({mode: 'closed', delegatesFocus: true});\
         dr.innerHTML = '<span>x</span><button disabled>n</button><input id=c><input id=e autofocus>';\
         var c = dr.querySelector('#c'); var e = dr.querySelector('#e');\
         var nm = n => n === null ? 'null' : n.id || n.nodeName.toLowerCase();</script>",
    );
    check(
        &mut page,
        &[
            (
                "a.focus(); [nm(document.activeElement), nm(sr.activeElement), \
                 nm(dr.activeElement)].join()",
                "h,a,null",
            ),
            // `focusin` steigt aus dem Shadow Tree auf und sieht draußen den
            // Host als Ziel; wechselt der Fokus innerhalb des Shadow Tree,
            // erfährt der Host nichts davon.
            (
                "out.focus(); h.addEventListener('focusin', ev => log.push('h:' + nm(ev.target) + '>' + \
                 nm(ev.relatedTarget))); document.addEventListener('focusin', ev => \
                 log.push('doc:' + nm(ev.target) + '>' + nm(ev.relatedTarget))); \
                 b.focus(); log.join(' ')",
                "h:h>out doc:h>out",
            ),
            (
                "log = []; a.focus(); [log.length, nm(sr.activeElement)].join()",
                "0,a",
            ),
            (
                "out.focus(); [log.join(' '), nm(document.activeElement), \
                 nm(sr.activeElement)].join(' | ')",
                "doc:out>h | out | null",
            ),
            // `delegatesFocus`: erst `autofocus`, der Host selbst nie.
            (
                "log = []; d.focus(); [nm(document.activeElement), nm(dr.activeElement)].join()",
                "d,e",
            ),
            // Liegt der Fokus schon im Host, bleibt er.
            ("c.focus(); d.focus(); nm(dr.activeElement)", "c"),
            // `blur()` am Host nimmt den Fokus aus seinem Shadow Tree, auch
            // über `document.activeElement`; ohne `delegatesFocus` nicht.
            (
                "d.blur(); var first = nm(document.activeElement); d.focus(); \
                 document.activeElement.blur(); var second = nm(document.activeElement); \
                 a.focus(); h.blur(); [first, second, nm(document.activeElement)].join()",
                "body,body,h",
            ),
            (
                "e.remove(); out.focus(); d.focus(); nm(dr.activeElement)",
                "c",
            ),
            // Verlässt der Host das Dokument, ist wieder der Viewport
            // fokussiert.
            (
                "d.remove(); [nm(document.activeElement), nm(dr.activeElement)].join()",
                "body,null",
            ),
        ],
    );
}

#[test]
fn scripts_and_frames_in_shadow_trees_run_once_connected() {
    let mut page = loaded(
        "<!DOCTYPE html><div id=h></div><script>var log = [];\
         var h = document.getElementById('h'); var sr = h.attachShadow({mode: 'open'});</script>",
    );
    check(
        &mut page,
        &[
            (
                "var s = document.createElement('script'); s.textContent = 'log.push(\"lief\")'; \
                 sr.appendChild(s); log.join()",
                "lief",
            ),
            // In einem losen Host läuft nichts, bis er ins Dokument kommt.
            (
                "var loose = document.createElement('div'); var lr = loose.attachShadow({mode: 'open'}); \
                 var t = document.createElement('script'); t.textContent = 'log.push(\"spaeter\")'; \
                 lr.appendChild(t); var before = log.join(); document.body.appendChild(loose); \
                 before + '|' + log.join()",
                "lief|lief,spaeter",
            ),
            (
                "var f = sr.appendChild(document.createElement('iframe')); \
                 [f.contentWindow !== null, f.contentDocument.URL].join()",
                "true,about:blank",
            ),
            ("f.remove(); f.contentWindow", "null"),
            // innerHTML parst Skripte, ohne sie auszuführen.
            (
                "sr.innerHTML = '<script>log.push(\"nie\")<\\/script>'; log.join()",
                "lief,spaeter",
            ),
        ],
    );
}

#[test]
fn the_form_attribute_looks_in_the_own_shadow_tree() {
    let mut page = loaded(
        "<!DOCTYPE html><form id=f></form><div id=h></div><script>\
         var outer = document.getElementById('f'); var h = document.getElementById('h'); \
         var sr = h.attachShadow({mode: 'open'}); \
         sr.innerHTML = '<form id=f></form><button form=f></button>'; \
         var inner = sr.firstChild; var b = sr.lastChild;</script>",
    );
    check(
        &mut page,
        &[
            (
                "[b.form === inner, inner.elements.length, outer.elements.length].join()",
                "true,1,0",
            ),
            // Ein loser Host liegt nicht im Dokument: dann zählt nur der
            // Vorfahre.
            ("h.remove(); [b.form, inner.elements.length].join()", ",0"),
            ("document.body.appendChild(h); b.form === inner", "true"),
            // Ein Element im Dokument findet die Form im Shadow Tree nicht.
            (
                "var d = document.body.appendChild(document.createElement('button')); \
                 d.setAttribute('form', 'f'); [d.form === outer, outer.elements.length].join()",
                "true,1",
            ),
        ],
    );
}

#[test]
fn deep_shadow_nesting_costs_work_and_stays_linear() {
    let small = Scripting {
        task_steps: 1_000_000,
        ..VIRTUAL
    };
    let mut page = load_files(
        &[(
            "a.html",
            b"<!DOCTYPE html><body><script>var log = [];\
              var node = document.body; var outer = null;\
              for (let i = 0; i < 1500; i++) { const d = node.appendChild(document.createElement('div')); \
                outer = outer || d; node = d.attachShadow({mode: 'open', delegatesFocus: true}); }\
              var inner = node.appendChild(document.createElement('input'));\
              log.push('gebaut');</script>\
              <script>inner.focus(); log.push(document.activeElement === outer);\
              inner.dispatchEvent(new FocusEvent('x', {bubbles: true, composed: true, relatedTarget: inner}));\
              log.push(inner.getRootNode({composed: true}) === document);</script>\
              <script>inner.blur(); outer.focus(); log.push(node.activeElement === inner)</script>\
              <script>for (let i = 0; i < 2000; i++) inner.dispatchEvent(new Event('y', {composed: true}));\
              log.push('nie')</script>",
        )],
        small,
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    // Ein Versand über 1500 Shadow Trees kostet einen Schritt je Eintrag
    // des Pfads, nicht das Quadrat der Tiefe; zweitausend davon aber mehr,
    // als die Task hat.
    assert_eq!(log(&mut page), "gebaut,true,true,true");
    let exhausted = report(ReportKind::Exhausted, "Arbeitsschritte der Task verbraucht");
    assert_eq!(reports(&page), [exhausted]);
}
