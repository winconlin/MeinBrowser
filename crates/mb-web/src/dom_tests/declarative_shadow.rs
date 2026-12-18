//! Deklarative Shadow Roots und Markup mit Shadow Roots (Schritt 22b):
//! `<template shadowrootmode>` im Parser, `getHTML()`, `setHTMLUnsafe()`,
//! `Document.parseHTMLUnsafe()` und die Attribute an `template`.

use super::{check, loaded};

#[test]
fn the_parser_attaches_declarative_shadow_roots() {
    let mut page = loaded(
        "<!DOCTYPE html><div id=h><template shadowrootmode=open shadowrootserializable>\
         <slot></slot></template><b>x</b></div>\
         <div id=c><template shadowrootmode=closed shadowrootdelegatesfocus><i>c</i></template></div>\
         <script>document.write('<p id=w><template shadowrootmode=open>w</template></p>');</script>\
         <iframe srcdoc='<p><template shadowrootmode=open>f</template></p>'></iframe>\
         <script>var h = document.getElementById('h'); var c = document.getElementById('c');</script>",
    );
    check(
        &mut page,
        &[
            // Das `template` steht nicht im Baum, sein Inhalt im Shadow Root.
            (
                "[h.children.length, h.firstChild.localName, h.shadowRoot.innerHTML, \
                 h.shadowRoot.mode, h.shadowRoot.serializable, h.shadowRoot.clonable, \
                 h.firstChild.assignedSlot === h.shadowRoot.firstChild].join()",
                "1,b,<slot></slot>,open,true,false,true",
            ),
            (
                "[c.shadowRoot, c.children.length, \
                 document.querySelectorAll('template').length].join()",
                ",0,0",
            ),
            // Ein deklarativer Shadow Root mit demselben Modus kommt einmal
            // leer zurück, danach wirft `attachShadow()`.
            (
                "var cr = c.attachShadow({mode: 'closed', delegatesFocus: true}); \
                 [cr.childNodes.length, cr.delegatesFocus].join()",
                "0,true",
            ),
            (
                "try { c.attachShadow({mode: 'closed'}); 'nein' } catch (e) { e.name }",
                "NotSupportedError",
            ),
            // `document.write()` und ein Frame nach einer Navigation.
            ("document.getElementById('w').shadowRoot.textContent", "w"),
            (
                "frames[0].document.body.firstChild.shadowRoot.textContent",
                "f",
            ),
            // `innerHTML` und der `DOMParser` legen keine an.
            (
                "var d = document.createElement('div'); \
                 d.innerHTML = '<p><template shadowrootmode=open></template></p>'; \
                 var parsed = new DOMParser().parseFromString(\
                 '<p><template shadowrootmode=open></template></p>', 'text/html'); \
                 [d.firstChild.shadowRoot, d.firstChild.firstChild.localName, \
                 parsed.body.firstChild.shadowRoot, \
                 parsed.body.firstChild.firstChild.localName].join()",
                ",template,,template",
            ),
        ],
    );
}

#[test]
fn get_html_serializes_shadow_roots_on_request() {
    let mut page = loaded(
        "<!DOCTYPE html><div id=w><div id=h><span>l</span></div></div><script>\
         var w = document.getElementById('w'); var h = document.getElementById('h');\
         var sr = h.attachShadow({mode: 'closed', serializable: true, clonable: true,\
         slotAssignment: 'manual'}); sr.innerHTML = '<p>&lt;</p>';\
         var p = sr.firstChild; var pr = p.attachShadow({mode: 'open'});\
         pr.setHTMLUnsafe('<i>i</i>');</script>",
    );
    check(
        &mut page,
        &[
            (
                "[Element.prototype.getHTML.length, ShadowRoot.prototype.getHTML.length, \
                 Element.prototype.setHTMLUnsafe.length, \
                 ShadowRoot.prototype.setHTMLUnsafe.length].join()",
                "0,0,1,1",
            ),
            ("w.getHTML() === w.innerHTML", "true"),
            (
                "w.getHTML({serializableShadowRoots: false}) === w.innerHTML",
                "true",
            ),
            (
                "w.getHTML({serializableShadowRoots: true})",
                "<div id=\"h\"><template shadowrootmode=\"closed\" shadowrootserializable=\"\" \
                 shadowrootslotassignment=\"manual\" shadowrootclonable=\"\"><p>&lt;</p>\
                 </template><span>l</span></div>",
            ),
            // Genannte Shadow Roots kommen auch ohne `serializable` heraus.
            ("h.getHTML({shadowRoots: [pr]})", "<span>l</span>"),
            (
                "sr.getHTML({shadowRoots: [pr]})",
                "<p><template shadowrootmode=\"open\"><i>i</i></template>&lt;</p>",
            ),
            (
                "[5, 'x'].map(o => { try { w.getHTML(o); return 'ja' } \
                 catch (e) { return e.name } }).join()",
                "TypeError,TypeError",
            ),
            (
                "[[document.body], 7, {}].map(r => { try { w.getHTML({shadowRoots: r}); \
                 return 'ja' } catch (e) { return e.name } }).join()",
                "TypeError,TypeError,TypeError",
            ),
            ("w.getHTML(null) === w.innerHTML", "true"),
            // Die Mitglieder in lexikographischer Folge.
            (
                "var read = []; var options = {}; \
                 for (const name of ['shadowRoots', 'serializableShadowRoots']) \
                 Object.defineProperty(options, name, { get() { read.push(name) } }); \
                 w.getHTML(options); read.join()",
                "serializableShadowRoots,shadowRoots",
            ),
            // Auch in einem XML-Dokument als HTML.
            (
                "var x = document.implementation.createDocument(null, 'r', null); \
                 var xe = x.documentElement; \
                 xe.appendChild(x.createElementNS('http://www.w3.org/1999/xhtml', 'br')); \
                 xe.getHTML()",
                "<br>",
            ),
        ],
    );
}

#[test]
fn set_html_unsafe_parses_declarative_shadow_roots() {
    let mut page = loaded(
        "<!DOCTYPE html><div id=d><b>alt</b></div><script>var log = [];\
         var d = document.getElementById('d'); var old = d.firstChild;</script>",
    );
    check(
        &mut page,
        &[
            (
                "d.setHTMLUnsafe('<p><template shadowrootmode=open><i>s</i></template>t</p>\
                 <template shadowrootmode=open>oben</template><script>log.push(1)</script>'); \
                 [d.children.length, d.firstChild.shadowRoot.innerHTML, \
                 d.firstChild.textContent, d.children[1].localName, \
                 d.children[1].content.textContent, old.parentNode, log.length].join()",
                "3,<i>s</i>,t,template,oben,,0",
            ),
            // Ein `template` bekommt den Inhalt in `content`.
            (
                "var t = document.createElement('template'); t.setHTMLUnsafe('<a></a>'); \
                 [t.childNodes.length, t.content.firstChild.localName].join()",
                "0,a",
            ),
            // Am Shadow Root mit dem Host als Kontext.
            (
                "var e = document.createElement('div'); var er = e.attachShadow({mode: 'open'}); \
                 er.setHTMLUnsafe('<td>z<span><template shadowrootmode=open>q</template></span>'); \
                 [er.firstChild.nodeName, er.lastChild.shadowRoot.textContent].join()",
                "#text,q",
            ),
            // Auch in XML-Dokumenten mit dem HTML-Parser.
            (
                "var x = document.implementation.createDocument(null, 'r', null); \
                 x.documentElement.setHTMLUnsafe('<p><b>1</p>'); x.documentElement.innerHTML",
                "<p xmlns=\"http://www.w3.org/1999/xhtml\"><b>1</b></p>",
            ),
            ("[d.setHTMLUnsafe(null), d.textContent].join()", ",null"),
            (
                "[5, 'x'].map(o => { try { d.setHTMLUnsafe('', o); return 'ja' } \
                 catch (e) { return e.name } }).join()",
                "TypeError,TypeError",
            ),
            (
                "try { d.setHTMLUnsafe(); 'nein' } catch (e) { e.name }",
                "TypeError",
            ),
        ],
    );
}

#[test]
fn set_html_unsafe_runs_scripts_only_on_request() {
    let mut page = loaded(
        "<!DOCTYPE html><div id=d></div><script>var log = []; \
         var d = document.getElementById('d');</script>",
    );
    check(
        &mut page,
        &[
            (
                "d.setHTMLUnsafe('<script>log.push(1)<\\/script>'); \
                 d.setHTMLUnsafe('<script>log.push(2)<\\/script>', {runScripts: false}); \
                 log.join()",
                "",
            ),
            // Nach dem Einfügen in Baumreihenfolge, auch im Shadow Root; das
            // letzte Skript hat kein End-Tag.
            (
                "d.setHTMLUnsafe('<script>log.push(document.getElementById(\"n\") !== null)\
                 <\\/script><p id=n><template shadowrootmode=open><script>log.push(3)\
                 <\\/script></template></p><script>log.push(4)', {runScripts: 1}); \
                 [log.join(), d.childNodes.length].join(';')",
                "true,3;3",
            ),
            // Ein Skript entfernt ein späteres, bevor es läuft.
            (
                "log = []; d.setHTMLUnsafe('<script>document.getElementById(\"x\").remove()\
                 <\\/script><script id=x>log.push(5)<\\/script><script>log.push(6)<\\/script>', \
                 {runScripts: true}); log.join()",
                "6",
            ),
            (
                "log = []; d.setHTMLUnsafe('<script>log.push(7)<\\/script>', \
                 {get runScripts() { log.push('g'); return true; }}); log.join()",
                "g,7",
            ),
            (
                "log = []; var r = d.attachShadow({mode: 'open'}); \
                 r.setHTMLUnsafe('<script>log.push(8)<\\/script>', {runScripts: true}); log.join()",
                "8",
            ),
            // Außerhalb des Dokuments läuft es erst beim Einfügen.
            (
                "log = []; var e = document.createElement('div'); \
                 e.setHTMLUnsafe('<script>log.push(9)<\\/script>', {runScripts: true}); \
                 var before = log.length; document.body.append(e); [before, log.join()].join()",
                "0,9",
            ),
        ],
    );
}

#[test]
fn parse_html_unsafe_makes_a_document_with_shadow_roots() {
    let mut page = loaded("<!DOCTYPE html><script>var log = [];</script>");
    check(
        &mut page,
        &[
            (
                "[typeof Document.parseHTMLUnsafe, Document.parseHTMLUnsafe.length, \
                 'parseHTMLUnsafe' in document].join()",
                "function,1,false",
            ),
            (
                "var doc = Document.parseHTMLUnsafe('<div><template shadowrootmode=open>\
                 <script>log.push(1)<\\/script>s</template></div>'); \
                 [doc instanceof Document, doc.URL, doc.contentType, doc.compatMode, \
                 doc.characterSet, doc.defaultView, doc.body.firstChild.shadowRoot.textContent, \
                 log.length].join()",
                "true,about:blank,text/html,BackCompat,UTF-8,,log.push(1)s,0",
            ),
            (
                "try { Document.parseHTMLUnsafe('', 5); 'nein' } catch (e) { e.name }",
                "TypeError",
            ),
        ],
    );
}

#[test]
fn template_reflects_its_shadow_root_attributes() {
    let mut page = loaded(
        "<!DOCTYPE html><template id=t></template>\
         <script>var t = document.getElementById('t');</script>",
    );
    check(
        &mut page,
        &[
            (
                "[t.shadowRootMode, t.shadowRootSlotAssignment, t.shadowRootSerializable].join()",
                ",named,false",
            ),
            (
                "t.setAttribute('shadowrootslotassignment', 'MANUAL'); t.shadowRootSlotAssignment",
                "manual",
            ),
            (
                "t.shadowRootSlotAssignment = 'x'; \
                 [t.getAttribute('shadowrootslotassignment'), t.shadowRootSlotAssignment].join()",
                "x,named",
            ),
            (
                "t.shadowRootMode = 'Closed'; t.shadowRootClonable = true; \
                 [t.shadowRootMode, t.getAttribute('shadowrootclonable')].join('|')",
                "closed|",
            ),
            // In der Reihenfolge der IDL.
            (
                "Object.getOwnPropertyNames(HTMLTemplateElement.prototype)\
                 .filter(name => name.startsWith('shadowRoot')).join()",
                "shadowRootMode,shadowRootDelegatesFocus,shadowRootSerializable,\
                 shadowRootSlotAssignment,shadowRootClonable",
            ),
        ],
    );
}
