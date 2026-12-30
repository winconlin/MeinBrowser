//! Tests für das Dokument in Skripten (Schritt 17d): `EventTarget` und
//! `Event`, die Grundlagen von `Node`, `Document` und `Element`, die
//! Ereignisse beim Laden und an Skripten, `error` und `unhandledrejection`
//! am Fenster, die Sammlungen `NodeList` und `HTMLCollection` mit der
//! Suche nach Elementen und die Grenzen für Arbeit und Speicher.

mod attr_nodes;
mod custom_elements;
mod dataset;
mod declarative_shadow;
mod document_collections;
mod documents;
mod dom_parsing;
mod element_internals;
mod encodings;
mod form_associated;
mod form_data;
mod forms;
mod frames;
mod handler_attributes;
mod handlers;
mod html_elements;
mod interaction;
mod markup;
mod messaging;
mod navigation;
mod shadow_trees;
mod slots;
mod submission;
mod token_lists;
mod ui_events;
mod urls;
mod validation;
mod value_as;
mod window_names;
mod xml_documents;

use std::collections::BTreeMap;

use mb_url::Url;

use crate::{Clock, DocumentReadiness, PAGE_BYTES, Page, ReportKind, ScriptReport, Scripting};

/// Mit der virtuellen Uhr und sonst den Grenzen des Programms.
const VIRTUAL: Scripting = Scripting {
    clock: Clock::Virtual,
    task_steps: crate::TASK_STEPS,
    page_steps: crate::PAGE_STEPS,
    heap_bytes: crate::HEAP_BYTES,
    dom_bytes: crate::DOM_BYTES,
    parser_bytes: crate::PARSER_BYTES,
};

/// Eine Seite aus `a.html` unter `file:///t/`, die Skripte ausführt; die
/// anderen Dateien kann sie laden.
fn load_files(files: &[(&str, &[u8])], scripting: Scripting) -> Page {
    let files: BTreeMap<String, Vec<u8>> = files
        .iter()
        .map(|(name, bytes)| (format!("file:///t/{name}"), bytes.to_vec()))
        .collect();
    let url = Url::parse("file:///t/a.html", None).expect("URL");
    Page::load_with_scripts(
        url,
        Box::new(move |url: &Url, _| files.get(&url.serialize(true)).cloned()),
        PAGE_BYTES,
        scripting,
    )
    .expect("Seite")
}

/// Eine Seite aus `a.html` unter `http://x.test/` mit den Dateien
/// `files` daneben, nachdem alle Tasks liefen. Wie ein Server für
/// statische Dateien übergeht der Lader die Anfrage einer URL.
fn loaded_http(files: &[(&str, &str)]) -> Page {
    let files: BTreeMap<String, Vec<u8>> = files
        .iter()
        .map(|(name, text)| (format!("http://x.test/{name}"), text.as_bytes().to_vec()))
        .collect();
    let url = Url::parse("http://x.test/a.html", None).expect("URL");
    let mut page = Page::load_with_scripts(
        url,
        Box::new(move |url: &Url, _| {
            let mut path = url.clone();
            path.set_search("");
            files.get(&path.serialize(true)).cloned()
        }),
        PAGE_BYTES,
        VIRTUAL,
    )
    .expect("Seite");
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    page
}

/// Eine Seite mit `html`, die Skripte ausführt, mit der virtuellen Uhr.
fn load(html: &str) -> Page {
    load_files(&[("a.html", html.as_bytes())], VIRTUAL)
}

/// Wie [`load`], und alle Tasks laufen.
fn loaded(html: &str) -> Page {
    let mut page = load(html);
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    page
}

/// Das Ergebnis von `source` als Text.
fn eval(page: &mut Page, source: &str) -> String {
    page.scripts_mut().expect("Skripte").evaluate(source)
}

/// Der Inhalt des globalen Arrays `log`, mit Kommas verbunden.
fn log(page: &mut Page) -> String {
    eval(page, "log.join()")
}

/// Die Berichte der Seite.
fn reports(page: &Page) -> Vec<ScriptReport> {
    let (reports, dropped) = page.script_reports();
    assert_eq!(dropped, 0);
    reports
}

fn report(kind: ReportKind, message: &str) -> ScriptReport {
    ScriptReport {
        kind,
        message: message.to_owned(),
    }
}

/// Wertet jeden Ausdruck aus und vergleicht mit dem erwarteten Text.
fn check(page: &mut Page, cases: &[(&str, &str)]) {
    for (source, expected) in cases {
        assert_eq!(eval(page, source), *expected, "{source}");
    }
}

#[test]
fn interfaces_and_their_prototypes() {
    let mut page = loaded("<!DOCTYPE html><p>x</p><script>var log = [];</script>");
    check(
        &mut page,
        &[
            (
                "document instanceof Document && document instanceof Node",
                "true",
            ),
            ("window instanceof EventTarget", "true"),
            // Dazwischen steht seit 20b das Objekt der benannten
            // Eigenschaften.
            (
                "Object.getPrototypeOf(Object.getPrototypeOf(Window.prototype)) \
                 === EventTarget.prototype",
                "true",
            ),
            (
                "Object.getPrototypeOf(Node.prototype) === EventTarget.prototype",
                "true",
            ),
            (
                "Object.getPrototypeOf(document.head) === HTMLHeadElement.prototype \
                 && Object.getPrototypeOf(HTMLHeadElement.prototype) === HTMLElement.prototype \
                 && Object.getPrototypeOf(document.body) === HTMLBodyElement.prototype",
                "true",
            ),
            (
                "Object.getPrototypeOf(HTMLElement.prototype) === Element.prototype",
                "true",
            ),
            (
                "Object.getPrototypeOf(CDATASection.prototype) === Text.prototype",
                "true",
            ),
            (
                "Object.getPrototypeOf(Comment.prototype) === CharacterData.prototype",
                "true",
            ),
            (
                "Object.prototype.toString.call(document)",
                "[object Document]",
            ),
            (
                "Object.prototype.toString.call(document.body)",
                "[object HTMLBodyElement]",
            ),
            ("Node.ELEMENT_NODE + Node.prototype.DOCUMENT_NODE", "10"),
            ("Node.DOCUMENT_POSITION_CONTAINED_BY", "16"),
            (
                "try { new Node(); 'nein' } catch (e) { e.name }",
                "TypeError",
            ),
            ("try { Node(); 'nein' } catch (e) { e.name }", "TypeError"),
            (
                "try { new HTMLElement(); 'nein' } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "try { Document(); 'nein' } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "try { Node.prototype.firstChild; 'nein' } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "Object.getOwnPropertyDescriptor(window, 'document').configurable",
                "false",
            ),
            (
                "document.defaultView === window && window.document === document",
                "true",
            ),
        ],
    );
}

#[test]
fn the_same_node_is_the_same_object() {
    let mut page = loaded(
        "<!DOCTYPE html><html><head></head><body><p>x</p></body></html><script>var log = [];</script>",
    );
    check(
        &mut page,
        &[
            ("document.body === document.body", "true"),
            (
                "document.documentElement.firstChild === document.head",
                "true",
            ),
            (
                "document.body.parentNode === document.documentElement",
                "true",
            ),
            (
                "document.body.firstChild.parentElement === document.body",
                "true",
            ),
            ("document.documentElement.parentNode === document", "true"),
            ("document.documentElement.parentElement", "null"),
            ("document.head.nextSibling === document.body", "true"),
            ("document.body.previousSibling === document.head", "true"),
            ("document.parentNode", "null"),
            ("document.ownerDocument", "null"),
            ("document.body.ownerDocument === document", "true"),
            (
                "var p = document.body.firstChild; p.expando = 1; document.body.firstChild.expando",
                "1",
            ),
        ],
    );
}

#[test]
fn nodes_tell_their_kind_name_and_text() {
    let mut page = loaded(
        "<!DOCTYPE html><title> Ein \n Titel </title><p id=a>eins<b>zwei</b><!--drei--></p>\
         <script>var log = [];</script>",
    );
    check(
        &mut page,
        &[
            ("var p = document.body.firstChild; p.nodeType", "1"),
            ("p.nodeName + ' ' + p.tagName + ' ' + p.localName", "P P p"),
            ("p.namespaceURI", "http://www.w3.org/1999/xhtml"),
            ("p.prefix", "null"),
            ("p.textContent", "einszwei"),
            ("p.nodeValue", "null"),
            (
                "p.firstChild.nodeType + ' ' + p.firstChild.nodeName",
                "3 #text",
            ),
            (
                "p.lastChild.nodeType + ' ' + p.lastChild.nodeName",
                "8 #comment",
            ),
            ("p.lastChild.data + ' ' + p.lastChild.length", "drei 4"),
            ("document.nodeType + ' ' + document.nodeName", "9 #document"),
            ("document.textContent", "null"),
            (
                "document.doctype.nodeType + ' ' + document.doctype.nodeName",
                "10 html",
            ),
            (
                "document.doctype.name + '|' + document.doctype.publicId",
                "html|",
            ),
            ("document.title", "Ein Titel"),
            ("p.hasChildNodes() && !p.lastChild.hasChildNodes()", "true"),
            ("p.isConnected && document.isConnected", "true"),
            (
                "p.contains(p.firstChild) && p.contains(p) && !p.contains(null)",
                "true",
            ),
            ("p.firstChild.contains(p)", "false"),
            ("p.getRootNode() === document", "true"),
            (
                "p.isSameNode(document.body.firstChild) && !p.isSameNode(null)",
                "true",
            ),
            ("document.baseURI", "file:///t/a.html"),
        ],
    );
}

#[test]
fn text_and_data_can_change() {
    let mut page = loaded("<!DOCTYPE html><p>eins<b>zwei</b></p><script>var log = [];</script>");
    check(
        &mut page,
        &[
            (
                "var p = document.body.firstChild; p.firstChild.data = 'neu'; p.textContent",
                "neuzwei",
            ),
            (
                "p.firstChild.nodeValue = null; p.firstChild.data.length",
                "0",
            ),
            ("p.firstChild.data = null; p.firstChild.length", "0"),
            (
                "p.textContent = 'ganz <neu>'; p.firstChild.data",
                "ganz <neu>",
            ),
            ("p.firstChild === p.lastChild", "true"),
            ("p.textContent = ''; p.firstChild", "null"),
            ("p.textContent = null; p.hasChildNodes()", "false"),
            (
                "document.textContent = 'nichts'; document.body.isConnected",
                "true",
            ),
            (
                "document.title = 'Neuer Titel'; document.title",
                "Neuer Titel",
            ),
            ("document.head.lastChild.localName", "title"),
        ],
    );
}

#[test]
fn nodes_are_created_and_moved() {
    let mut page = loaded("<!DOCTYPE html><div id=a></div><script>var log = [];</script>");
    check(
        &mut page,
        &[
            (
                "var div = document.body.firstChild; var b = document.createElement('B'); b.localName",
                "b",
            ),
            ("b.isConnected || b.parentNode !== null", "false"),
            (
                "div.appendChild(b) === b && b.parentNode === div && b.isConnected",
                "true",
            ),
            (
                "var t = document.createTextNode('x'); div.insertBefore(t, b) === t && div.firstChild === t",
                "true",
            ),
            (
                "var c = document.createComment('k'); div.replaceChild(c, t) === t && t.parentNode",
                "null",
            ),
            ("div.firstChild === c && c.nextSibling === b", "true"),
            ("div.removeChild(c) === c && div.firstChild === b", "true"),
            (
                "var f = document.createDocumentFragment(); f.appendChild(new Text('1')); f.appendChild(new Comment('2')); f.nodeType",
                "11",
            ),
            (
                "div.appendChild(f) === f && f.firstChild === null && div.lastChild.data",
                "2",
            ),
            ("div.textContent", "1"),
            ("new DocumentFragment().ownerDocument === document", "true"),
            (
                "new Text().data === '' && new Text(undefined).data === ''",
                "true",
            ),
            (
                "class MyText extends Text {} ; new MyText('m') instanceof MyText",
                "true",
            ),
            (
                "var t2 = new Text('y'); div.appendChild(t2) === div.lastChild",
                "true",
            ),
            (
                "try { Text('x'); 'nein' } catch (e) { e.name }",
                "TypeError",
            ),
            ("document.createElement('template').content.nodeType", "11"),
            ("document.createElement('svg:a').nodeName", "SVG:A"),
        ],
    );
}

#[test]
fn tree_changes_throw_like_the_standard() {
    let mut page = loaded("<!DOCTYPE html><div><p></p></div><script>var log = [];</script>");
    check(
        &mut page,
        &[
            (
                "var div = document.body.firstChild; var p = div.firstChild; 0",
                "0",
            ),
            (
                "try { p.appendChild(div); 'nein' } catch (e) { e.name + ' ' + e.code + ' ' + (e instanceof DOMException) }",
                "HierarchyRequestError 3 true",
            ),
            (
                "try { div.insertBefore(document.createElement('a'), document.body); 'nein' } catch (e) { e.name }",
                "NotFoundError",
            ),
            (
                "try { div.removeChild(document.body); 'nein' } catch (e) { e.name }",
                "NotFoundError",
            ),
            (
                "try { div.replaceChild(document.createElement('a'), document.body); 'nein' } catch (e) { e.name }",
                "NotFoundError",
            ),
            (
                "try { document.appendChild(document.createElement('x')); 'nein' } catch (e) { e.name }",
                "HierarchyRequestError",
            ),
            (
                "try { document.appendChild(new Text('x')); 'nein' } catch (e) { e.name }",
                "HierarchyRequestError",
            ),
            (
                "try { p.appendChild(document); 'nein' } catch (e) { e.name }",
                "HierarchyRequestError",
            ),
            (
                "try { p.appendChild('x'); 'nein' } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "try { p.appendChild(); 'nein' } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "try { new Text('x').appendChild(p); 'nein' } catch (e) { e.name }",
                "HierarchyRequestError",
            ),
            (
                "try { document.createElement('1a'); 'nein' } catch (e) { e.name + ' ' + e.code }",
                "InvalidCharacterError 5",
            ),
            (
                "try { document.createElement(''); 'nein' } catch (e) { e.name }",
                "InvalidCharacterError",
            ),
            ("document.createElement('a-ä').localName", "a-ä"),
            (
                "document.cloneNode().nodeType + ',' + document.cloneNode().childNodes.length",
                "9,0",
            ),
            ("div.contains(p) && p.parentNode === div", "true"),
        ],
    );
}

#[test]
fn clones_copy_the_subtree() {
    let mut page =
        loaded("<!DOCTYPE html><div><p>a<b>b</b></p></div><script>var log = [];</script>");
    check(
        &mut page,
        &[
            (
                "var div = document.body.firstChild; var flat = div.cloneNode(); flat.hasChildNodes()",
                "false",
            ),
            (
                "flat.parentNode === null && flat !== div && flat.localName",
                "div",
            ),
            ("var deep = div.cloneNode(true); deep.textContent", "ab"),
            (
                "deep.firstChild !== div.firstChild && deep.isConnected",
                "false",
            ),
            ("document.doctype.cloneNode().name", "html"),
            ("new Text('t').cloneNode().data", "t"),
        ],
    );
}

#[test]
fn the_document_describes_itself() {
    let mut page = loaded("<p>ohne Doctype</p><script>var log = [];</script>");
    check(
        &mut page,
        &[
            ("document.compatMode", "BackCompat"),
            ("document.doctype", "null"),
            (
                "document.URL + ' ' + document.documentURI",
                "file:///t/a.html file:///t/a.html",
            ),
            (
                "document.characterSet + document.charset + document.inputEncoding",
                "UTF-8UTF-8UTF-8",
            ),
            ("document.contentType", "text/html"),
            ("document.readyState", "complete"),
            ("document.currentScript", "null"),
            (
                "document.head.localName + document.body.localName",
                "headbody",
            ),
        ],
    );
    let mut page =
        loaded("<!DOCTYPE html><meta charset=windows-1252><script>var log = [];</script>");
    check(
        &mut page,
        &[
            ("document.compatMode", "CSS1Compat"),
            ("document.characterSet", "windows-1252"),
        ],
    );
}

#[test]
fn body_can_be_replaced() {
    let mut page = loaded("<!DOCTYPE html><body><p>x</p><script>var log = [];</script></body>");
    check(
        &mut page,
        &[
            (
                "var old = document.body; var neu = document.createElement('body'); document.body = neu; document.body === neu",
                "true",
            ),
            ("old.parentNode", "null"),
            ("document.body = neu; document.body === neu", "true"),
            (
                "try { document.body = document.createElement('p'); 'nein' } catch (e) { e.name }",
                "HierarchyRequestError",
            ),
            (
                "try { document.body = null; 'nein' } catch (e) { e.name }",
                "HierarchyRequestError",
            ),
            (
                "try { document.body = new Text('x'); 'nein' } catch (e) { e.name }",
                "TypeError",
            ),
        ],
    );
}

#[test]
fn current_script_is_the_running_classic_script() {
    let mut page = load_files(
        &[
            (
                "a.html",
                b"<!DOCTYPE html><script id=eins>var log = [document.currentScript.textContent.length > 0];\
                  setTimeout(() => log.push(document.currentScript));</script>\
                  <script src=b.js></script><script src=c.js defer></script>\
                  <script type=module>log.push(document.currentScript)</script>",
            ),
            ("b.js", b"log.push(document.currentScript.nodeName)"),
            ("c.js", b"log.push(document.currentScript.nodeName + 'd')"),
        ],
        VIRTUAL,
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "true,SCRIPT,SCRIPTd,,");
    assert_eq!(eval(&mut page, "document.currentScript"), "null");
}

#[test]
fn listeners_run_in_capture_and_bubble_order() {
    let mut page = loaded(
        "<!DOCTYPE html><div><p><b>x</b></p></div><script>var log = [];\
         var div = document.body.firstChild, p = div.firstChild, b = p.firstChild;\
         function note(name) { return e => log.push(name + e.eventPhase); }\
         for (const [target, name] of [[window, 'w'], [document, 'd'], [div, 'div'], [p, 'p'], [b, 'b']]) {\
           target.addEventListener('x', note(name), true);\
           target.addEventListener('x', note(name + '^'));\
         }</script>",
    );
    check(
        &mut page,
        &[
            ("b.dispatchEvent(new Event('x', {bubbles: true}))", "true"),
            ("log.join()", "w1,d1,div1,p1,b2,b^2,p^3,div^3,d^3,w^3"),
            (
                "log = []; b.dispatchEvent(new Event('x')); log.join()",
                "w1,d1,div1,p1,b2,b^2",
            ),
        ],
    );
}

#[test]
fn propagation_can_stop_and_listeners_can_go() {
    let mut page = loaded(
        "<!DOCTYPE html><div><p></p></div><script>var log = [];\
         var div = document.body.firstChild, p = div.firstChild;</script>",
    );
    check(
        &mut page,
        &[
            (
                "div.addEventListener('s', e => { log.push('div'); e.stopPropagation(); });\
                 p.addEventListener('s', () => log.push('p'));\
                 div.addEventListener('s', () => log.push('div2'));\
                 p.dispatchEvent(new Event('s', {bubbles: true})); log.join()",
                "p,div,div2",
            ),
            (
                "log = []; p.addEventListener('i', e => { log.push(1); e.stopImmediatePropagation(); });\
                 p.addEventListener('i', () => log.push(2));\
                 p.dispatchEvent(new Event('i')); log.join()",
                "1",
            ),
            (
                "log = []; p.addEventListener('o', () => log.push('o'), {once: true});\
                 p.dispatchEvent(new Event('o')); p.dispatchEvent(new Event('o')); log.join()",
                "o",
            ),
            (
                "log = []; var f = () => log.push('f'); p.addEventListener('d', f); p.addEventListener('d', f);\
                 p.dispatchEvent(new Event('d')); p.removeEventListener('d', f); p.dispatchEvent(new Event('d')); log.join()",
                "f",
            ),
            (
                "log = []; p.addEventListener('c', f, true); p.removeEventListener('c', f);\
                 p.dispatchEvent(new Event('c')); log.join()",
                "f",
            ),
            (
                "log = []; var g = () => { log.push('g'); p.removeEventListener('r', h); }; var h = () => log.push('h');\
                 p.addEventListener('r', g); p.addEventListener('r', h); p.dispatchEvent(new Event('r')); log.join()",
                "g",
            ),
            (
                "log = []; var obj = { handleEvent(e) { log.push(this === obj, e.type) } };\
                 p.addEventListener('h', obj); p.dispatchEvent(new Event('h')); log.join()",
                "true,h",
            ),
            (
                "p.addEventListener('n', null); p.removeEventListener('n', null); 'ok'",
                "ok",
            ),
        ],
    );
}

#[test]
fn events_carry_their_state() {
    let mut page = loaded("<!DOCTYPE html><p></p><script>var log = [];</script>");
    check(
        &mut page,
        &[
            (
                "var e = new Event('t', {bubbles: true, cancelable: true}); [e.type, e.bubbles, e.cancelable, e.isTrusted, e.eventPhase, e.target].join()",
                "t,true,true,false,0,",
            ),
            ("e.defaultPrevented", "false"),
            (
                "var p = document.body.firstChild; p.addEventListener('t', ev => { log.push(ev.target === p, ev.currentTarget === p, ev.composedPath().length); ev.preventDefault(); });\
              p.dispatchEvent(e)",
                "false",
            ),
            ("log.join()", "true,true,5"),
            (
                "e.defaultPrevented && e.eventPhase === 0 && e.currentTarget === null && e.target === p",
                "true",
            ),
            ("e.composedPath().length", "0"),
            (
                "var pe = new Event('q', {cancelable: true}); p.addEventListener('q', ev => ev.preventDefault(), {passive: true}); p.dispatchEvent(pe)",
                "true",
            ),
            ("pe.defaultPrevented", "false"),
            (
                "p.addEventListener('z', ev => { try { p.dispatchEvent(ev) } catch (err) { log.push(err.name) } }); p.dispatchEvent(new Event('z')); log[log.length - 1]",
                "InvalidStateError",
            ),
            (
                "try { p.dispatchEvent(new Event('x', {}), 1) && p.dispatchEvent({}); 'nein' } catch (err) { err.name }",
                "TypeError",
            ),
            (
                "var target = new EventTarget(); target.addEventListener('y', () => log.push('y')); target.dispatchEvent(new Event('y')) && log[log.length - 1]",
                "y",
            ),
            (
                "var ee = new ErrorEvent('error', {message: 'm', error: 5}); [ee.message, ee.error, ee.filename, ee.lineno].join()",
                "m,5,,0",
            ),
            (
                "var pr = Promise.resolve(); new PromiseRejectionEvent('u', {promise: pr, reason: 7}).promise === pr",
                "true",
            ),
            (
                "try { new PromiseRejectionEvent('u', {}); 'nein' } catch (err) { err.name }",
                "TypeError",
            ),
        ],
    );
}

#[test]
fn events_mark_the_way_through_loading() {
    let mut page = load_files(
        &[
            (
                "a.html",
                b"<!DOCTYPE html><script>var log = [document.readyState];\
                  document.addEventListener('readystatechange', e => log.push(document.readyState, e.isTrusted));\
                  window.addEventListener('DOMContentLoaded', e => log.push('dcl-w', e.target === document, e.bubbles));\
                  document.addEventListener('DOMContentLoaded', () => log.push('dcl'));\
                  window.addEventListener('load', e => log.push('load', e.target === document, e.currentTarget === window));\
                  document.addEventListener('load', () => log.push('falsch'));\
                  </script><script src=d.js defer></script>",
            ),
            ("d.js", b"log.push('defer', document.readyState)"),
        ],
        VIRTUAL,
    );
    assert_eq!(page.ready_state(), DocumentReadiness::Interactive);
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(
        log(&mut page),
        "loading,interactive,true,defer,interactive,dcl,dcl-w,true,true,complete,true,load,true,true"
    );
    assert!(reports(&page).is_empty());
}

#[test]
fn script_elements_get_load_and_error() {
    let mut page = load_files(
        &[
            (
                "a.html",
                b"<!DOCTYPE html><script>var log = [];\
                  document.addEventListener('load', e => log.push('load ' + e.target.textContent), true);\
                  document.addEventListener('error', e => log.push('error ' + e.target.textContent), true);\
                  </script>\
                  <script src=da.js>1</script><script src=fehlt.js>2</script><script src=''>3</script>\
                  <script>log.push('inline')</script><script type=module src=m.js>4</script>\
                  <script type=module src=fehlt.mjs>5</script><script src=da.js async>6</script>",
            ),
            ("da.js", b"log.push('da')"),
            ("m.js", b"log.push('modul')"),
        ],
        VIRTUAL,
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(
        log(&mut page),
        "da,load 1,error 2,inline,modul,load 4,error 5,error 3,da,load 6"
    );
}

#[test]
fn uncaught_exceptions_go_to_the_window_first() {
    let mut page = loaded(
        "<!DOCTYPE html><script>var log = [];\
         window.addEventListener('error', e => {\
           log.push(e.constructor.name, e.message, e.error && e.error.message, e.isTrusted, e.cancelable);\
           if (e.error === 'still') e.preventDefault();\
         });</script>\
         <script>throw new Error('laut')</script>\
         <script>throw 'still'</script>\
         <script>reportError(42); setTimeout(() => { throw new TypeError('später') })</script>",
    );
    assert_eq!(
        log(&mut page),
        "ErrorEvent,Error: laut,laut,true,true,ErrorEvent,still,,true,true,ErrorEvent,42,,true,true,\
         ErrorEvent,TypeError: später,später,true,true"
    );
    assert_eq!(
        reports(&page),
        [
            report(ReportKind::Exception, "Error: laut"),
            report(ReportKind::Exception, "42"),
            report(ReportKind::Exception, "TypeError: später"),
        ]
    );
}

#[test]
fn errors_while_reporting_are_only_reported() {
    let mut page = loaded(
        "<!DOCTYPE html><script>var log = [];\
         window.addEventListener('error', e => { log.push(e.message); throw new Error('im Listener'); });\
         </script><script>throw new Error('zuerst')</script>\
         <script>(</script>",
    );
    assert_eq!(
        log(&mut page),
        "Error: zuerst,SyntaxError bei Codeeinheit 1"
    );
    assert_eq!(
        reports(&page),
        [
            report(ReportKind::Exception, "Error: im Listener"),
            report(ReportKind::Exception, "Error: zuerst"),
            report(ReportKind::Exception, "Error: im Listener"),
            report(ReportKind::Exception, "SyntaxError bei Codeeinheit 1"),
        ]
    );
}

#[test]
fn unhandled_rejections_go_to_the_window_first() {
    let mut page = loaded(
        "<!DOCTYPE html><script>var log = [];\
         window.addEventListener('unhandledrejection', e => {\
           log.push(e.constructor.name, e.reason, e.promise instanceof Promise, e.cancelable);\
           if (e.reason === 'still') e.preventDefault();\
         });\
         Promise.reject('laut'); Promise.reject('still');</script>",
    );
    assert_eq!(
        log(&mut page),
        "PromiseRejectionEvent,laut,true,true,PromiseRejectionEvent,still,true,true"
    );
    assert_eq!(
        reports(&page),
        [report(ReportKind::UnhandledRejection, "laut")]
    );
}

#[test]
fn microtasks_run_between_listeners_of_browser_events() {
    let mut page = loaded(
        "<!DOCTYPE html><script>var log = [];\
         window.addEventListener('load', () => { Promise.resolve().then(() => log.push('mikro')); log.push('eins'); });\
         window.addEventListener('load', () => log.push('zwei'));\
         </script>",
    );
    assert_eq!(log(&mut page), "eins,mikro,zwei");
    // Aus einem Skript heraus warten sie, bis das Skript zu Ende ist.
    check(
        &mut page,
        &[(
            "log = []; window.dispatchEvent(new Event('load')); log.join()",
            "eins,zwei",
        )],
    );
}

#[test]
fn deep_trees_cost_work() {
    let small = Scripting {
        task_steps: 1_000_000,
        ..VIRTUAL
    };
    let mut page = load_files(
        &[(
            "a.html",
            b"<!DOCTYPE html><body><script>var log = [];\
              var node = document.body;\
              for (let i = 0; i < 2000; i++) node = node.appendChild(document.createElement('i'));\
              log.push('gebaut');</script>\
              <script>for (let i = 0; i < 10000; i++) document.body.getRootNode(); log.push('flach');</script>\
              <script>for (let i = 0; i < 10000; i++) node.getRootNode(); log.push('tief');</script>\
              <script>log.push(node.isConnected)</script>",
        )],
        small,
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    // Zweitausend Vorfahren kosten je Aufruf 125 Schritte, zehntausend
    // Aufrufe also mehr, als die Task hat; drei kosten einen.
    assert_eq!(log(&mut page), "gebaut,flach,true");
    let exhausted = report(ReportKind::Exhausted, "Arbeitsschritte der Task verbraucht");
    assert_eq!(reports(&page), [exhausted]);
}

#[test]
fn scripts_cannot_grow_the_document_without_end() {
    let small = Scripting {
        dom_bytes: 1 << 20,
        ..VIRTUAL
    };
    let mut page = load_files(
        &[(
            "a.html",
            b"<!DOCTYPE html><body><script>var log = ['an'];\
              var div = document.body.appendChild(document.createElement('div'));\
              div.appendChild(document.createTextNode('x'.repeat(1000)));\
              for (;;) div.appendChild(div.cloneNode(true));</script>\
              <script>log.push('nie')</script>",
        )],
        small,
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(
        reports(&page),
        [report(
            ReportKind::OutOfMemory,
            "Speicher der Seite erschöpft"
        )]
    );
    // Die Seite steht danach; das Dokument blieb klein.
    assert!(page.document().len() < 20_000);
}

#[test]
fn copies_for_selectedcontent_count_against_the_limit() {
    let small = Scripting {
        dom_bytes: 64 << 10,
        ..VIRTUAL
    };
    // Jedes Einfügen der Option kopiert ihren Text in `selectedcontent`;
    // das Dokument gibt die alten Kopien nie frei.
    let mut page = load_files(
        &[(
            "a.html",
            b"<!DOCTYPE html><body><script>var log = [];\
              var select = document.body.appendChild(document.createElement('select'));\
              select.appendChild(document.createElement('selectedcontent'));\
              var option = select.appendChild(document.createElement('option'));\
              option.appendChild(document.createTextNode('x'.repeat(100)));\
              for (let i = 0; i < 100000; i++) { select.removeChild(option); select.appendChild(option); }\
              log.push('nie');</script>",
        )],
        small,
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(
        reports(&page),
        [report(
            ReportKind::OutOfMemory,
            "Speicher der Seite erschöpft"
        )]
    );
    assert!(page.document().len() < 2_000);
}

#[test]
fn replaced_data_counts_only_the_difference() {
    let small = Scripting {
        dom_bytes: 1024,
        ..VIRTUAL
    };
    // Ein Textknoten mit 400 Codeeinheiten belegt 928 Bytes; dieselbe
    // Länge noch einmal passt, und kürzere Daten geben Platz frei.
    let mut page = load_files(
        &[(
            "a.html",
            b"<!DOCTYPE html><body><script>var log = [];\
              var t = new Text('x'.repeat(400));\
              t.data = 'y'.repeat(400); log.push('gleich');\
              t.nodeValue = 'z'; log.push('kurz');\
              new Text('w'.repeat(200)); log.push('frei');</script>",
        )],
        small,
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "gleich,kurz,frei");
    assert_eq!(reports(&page), []);
}

#[test]
fn split_text_and_prefixes_count_right() {
    // Ein Textknoten mit 300 Codeeinheiten belegt 728 Bytes. Geteilt am
    // Anfang kommt nur ein Knoten dazu, denn die Daten ziehen um.
    let small = Scripting {
        dom_bytes: 1024,
        ..VIRTUAL
    };
    let mut page = load_files(
        &[(
            "a.html",
            b"<!DOCTYPE html><body><script>var log = [];\
              var t = new Text('x'.repeat(300)); t.splitText(0); log.push('geteilt');</script>",
        )],
        small,
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "geteilt");
    assert_eq!(reports(&page), []);
    // Ein langes Präfix zählt wie ein langer Name.
    let small = Scripting {
        dom_bytes: 64 << 10,
        ..VIRTUAL
    };
    let mut page = load_files(
        &[(
            "a.html",
            b"<!DOCTYPE html><body><script>var log = [];\
              for (let k = 0; k < 10; k++) document.createElementNS('urn:x', 'a'.repeat(10000) + ':b');\
              log.push('nie');</script>",
        )],
        small,
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "");
    assert_eq!(
        reports(&page),
        [report(
            ReportKind::OutOfMemory,
            "Speicher der Seite erschöpft"
        )]
    );
}

#[test]
fn attributes_follow_the_standard() {
    let mut page = loaded(
        "<!DOCTYPE html><body><script>var log = []; var d = document.createElement('div');\
         var svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');\
         var X = 'http://www.w3.org/1999/xlink';</script>",
    );
    check(
        &mut page,
        &[
            // Nach Namen: In HTML gilt der Name klein, beim Lesen wie beim Setzen.
            (
                "d.setAttribute('Data-X', 'a');\
                 [d.getAttribute('data-x'), d.getAttribute('DATA-X'), d.getAttributeNames().join(),\
                  d.hasAttribute('data-X'), d.hasAttributes()].join()",
                "a,a,data-x,true,true",
            ),
            (
                "d.setAttribute('data-x', 'b'); [d.getAttribute('data-x'), d.getAttributeNames().length].join()",
                "b,1",
            ),
            (
                "d.setAttribute('n', 5); d.setAttribute('m', null);\
                 [typeof d.getAttribute('n'), d.getAttribute('m'), d.getAttribute('fehlt')].join()",
                "string,null,",
            ),
            ("d.getAttribute('fehlt') === null", "true"),
            // Der Name wird wie ein lokaler Name geprüft; „:“ ist darin erlaubt.
            (
                "['a b', '', 'a>b', 'a=b', 'a/b'].map((name) => {\
                 try { d.setAttribute(name, ''); return 'ja' } catch (e) { return e.name } }).join()",
                "InvalidCharacterError,InvalidCharacterError,InvalidCharacterError,\
                 InvalidCharacterError,InvalidCharacterError",
            ),
            (
                "d.setAttribute('a:b', 'c'); [d.getAttribute('a:b'), d.getAttributeNS(null, 'a:b')].join()",
                "c,c",
            ),
            (
                "d.removeAttribute('DATA-X'); d.removeAttribute('fehlt');\
                 [d.hasAttribute('data-x'), d.getAttributeNames().join()].join()",
                "false,n,m,a:b",
            ),
            // toggleAttribute mit und ohne force; undefined zählt wie kein force.
            (
                "[d.toggleAttribute('hidden'), d.getAttribute('hidden'), d.toggleAttribute('HIDDEN'),\
                  d.hasAttribute('hidden'), d.toggleAttribute('x', false), d.hasAttribute('x'),\
                  d.toggleAttribute('x', true), d.toggleAttribute('x', true),\
                  d.toggleAttribute('x', undefined), d.hasAttribute('x')].join()",
                "true,,false,false,false,false,true,true,false,false",
            ),
            (
                "try { d.toggleAttribute('a b') } catch (e) { e.name }",
                "InvalidCharacterError",
            ),
            // id und className spiegeln ihre Attribute.
            (
                "d.id = 'k'; d.className = 'x y';\
                 [d.id, d.getAttribute('id'), d.getAttribute('class'), document.createElement('p').id === '',\
                  document.createElement('p').className === ''].join()",
                "k,k,x y,true,true",
            ),
            ("d.setAttribute('class', 'z'); d.className", "z"),
            ("d.id = null; d.id", "null"),
            // Mit Namensraum: validate and extract, ein Präfix bleibt beim Ändern.
            (
                "d.setAttributeNS(X, 'xlink:href', '#a');\
                 [d.getAttributeNS(X, 'href'), d.getAttribute('xlink:href'), d.hasAttributeNS(X, 'href'),\
                  d.hasAttributeNS(null, 'href'), d.getAttributeNames().includes('xlink:href')].join()",
                "#a,#a,true,false,true",
            ),
            (
                "d.setAttributeNS(X, 'x:href', '#b'); [d.getAttribute('xlink:href'), d.getAttribute('x:href')].join()",
                "#b,",
            ),
            (
                "[[null, 'a:b'], ['urn:x', 'xmlns'], ['urn:x', 'xml:a'], [X, 'xmlns:a'], ['urn:x', 'a b'],\
                  ['urn:x', ':a']].map(([ns, name]) => {\
                 try { d.setAttributeNS(ns, name, ''); return 'ja' } catch (e) { return e.name } }).join()",
                "NamespaceError,NamespaceError,NamespaceError,NamespaceError,InvalidCharacterError,\
                 InvalidCharacterError",
            ),
            (
                "d.setAttributeNS('http://www.w3.org/2000/xmlns/', 'xmlns', 'u');\
                 d.setAttributeNS('', 'q', '1');\
                 [d.getAttributeNS('http://www.w3.org/2000/xmlns/', 'xmlns'), d.getAttribute('q'),\
                  d.getAttributeNS('', 'q'), d.getAttributeNS('urn:unbekannt', 'q')].join()",
                "u,1,1,",
            ),
            // Groß geschrieben über setAttributeNS findet getAttribute in HTML nicht.
            (
                "d.setAttributeNS(null, 'ABC', '1'); [d.getAttribute('ABC'), d.getAttributeNS(null, 'ABC')].join()",
                ",1",
            ),
            (
                "d.removeAttributeNS(X, 'href'); d.removeAttributeNS('urn:x', 'nichts');\
                 [d.hasAttributeNS(X, 'href'), d.hasAttribute('xlink:href')].join()",
                "false,false",
            ),
            // Außerhalb von HTML gilt der Name, wie er ist.
            (
                "svg.setAttribute('viewBox', '0 0 1 1');\
                 [svg.getAttribute('viewbox'), svg.getAttribute('viewBox'), svg.getAttributeNames().join()].join()",
                ",0 0 1 1,viewBox",
            ),
            // Sammlungen, Selektoren und getElementById sehen die Änderungen.
            (
                "var hc = document.getElementsByClassName('neu'); document.body.append(d);\
                 var vorher = hc.length; d.className = 'neu'; var mitte = hc.length;\
                 d.removeAttribute('class'); [vorher, mitte, hc.length].join()",
                "0,1,0",
            ),
            (
                "d.id = 'neu-id'; d.setAttribute('data-y', '1');\
                 [document.getElementById('neu-id') === d, document.querySelector('[data-y=\"1\"]') === d,\
                  d.matches('#neu-id')].join()",
                "true,true,true",
            ),
            // Argumente und Marken
            (
                "try { d.setAttribute('a') } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "try { d.getAttributeNS(null) } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "try { Element.prototype.getAttribute.call(document, 'x') } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "[Element.prototype.setAttribute.length, Element.prototype.setAttributeNS.length,\
                  Element.prototype.toggleAttribute.length, typeof Object.getOwnPropertyDescriptor(\
                  Element.prototype, 'id').set].join()",
                "2,3,1,function",
            ),
        ],
    );
}

#[test]
fn attributes_start_scripts() {
    let mut page = load_files(
        &[
            (
                "a.html",
                b"<!DOCTYPE html><body><script>var log = [];\
                  var s = document.createElement('script'); document.body.append(s);\
                  s.setAttribute('src', 'e.js'); s.setAttribute('src', 'f.js');\
                  var t = document.createElement('script'); t.setAttribute('src', 'f.js');\
                  log.push('gesetzt'); document.body.append(t);</script>",
            ),
            ("e.js", b"log.push('e')"),
            ("f.js", b"log.push('f')"),
        ],
        VIRTUAL,
    );
    // Ein `src` an einem Skript im Dokument startet es, ein zweites nicht
    // mehr; eines außerhalb startet erst beim Einfügen.
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "gesetzt,e,f");
    assert_eq!(reports(&page), []);
}

#[test]
fn attributes_cost_quota_and_memory() {
    // Neue Attribute zählen gegen die Grenze, auch kurze.
    let small = Scripting {
        dom_bytes: 64 << 10,
        ..VIRTUAL
    };
    let mut page = load_files(
        &[(
            "a.html",
            b"<!DOCTYPE html><body><script>var log = []; var d = document.createElement('div');\
              for (let k = 0; k < 2000; k++) d.setAttribute('a' + k, ''); log.push('nie');</script>",
        )],
        small,
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "");
    assert_eq!(
        reports(&page),
        [report(
            ReportKind::OutOfMemory,
            "Speicher der Seite erschöpft"
        )]
    );
    // Entfernte Attribute und kürzere Werte geben frei.
    let mut page = load_files(
        &[(
            "a.html",
            b"<!DOCTYPE html><body><script>var log = []; var d = document.createElement('div');\
              var lang = 'y'.repeat(20000);\
              for (let k = 0; k < 50; k++) { d.setAttribute('x', lang); d.removeAttribute('x');\
                d.id = lang; d.id = ''; d.toggleAttribute('t' + lang); d.toggleAttribute('t' + lang) }\
              log.push('frei');</script>",
        )],
        small,
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "frei");
    assert_eq!(reports(&page), []);
    // Suchen kostet nach der Zahl der Attribute.
    let few = Scripting {
        task_steps: 200_000,
        ..VIRTUAL
    };
    let many: String = (0..10_000).map(|k| format!(" a{k}")).collect();
    let exhausted = [report(
        ReportKind::Exhausted,
        "Arbeitsschritte der Task verbraucht",
    )];
    // Entfernen von vorn kostet die Attribute, die aufrücken, auch wenn die
    // Suche jedes Mal gleich am Anfang fündig wird.
    let some: String = (0..2000).map(|k| format!(" a{k}")).collect();
    let (search, remove) = ("p.getAttribute('fehlt')", "p.removeAttribute('a' + k)");
    for (attributes, call, expected, reported) in [
        ("", search, "fertig", &[][..]),
        (many.as_str(), search, "", &exhausted[..]),
        (some.as_str(), remove, "fertig", &[][..]),
        (many.as_str(), remove, "", &exhausted[..]),
    ] {
        let html = format!(
            "<!DOCTYPE html><body><p id=p{attributes}></p><script>var log = [];\
             var p = document.getElementById('p');\
             for (let k = 0; k < 2000; k++) {call}; log.push('fertig');</script>"
        );
        let mut page = load_files(&[("a.html", html.as_bytes())], few);
        assert_eq!(page.run_until_idle(f64::INFINITY), None);
        assert_eq!(log(&mut page), expected);
        assert_eq!(reports(&page), reported);
    }
}

#[test]
fn collections_are_live_lists() {
    let mut page = loaded(
        "<!DOCTYPE html><body><p id=eins>a</p>text<!--c--><p name=zwei class=x>b</p>\
         <p id=length></p><script>var log = []; var c = document.body.children;\
         var l = document.body.childNodes;</script>",
    );
    check(
        &mut page,
        &[
            (
                "l === document.body.childNodes && l instanceof NodeList",
                "true",
            ),
            (
                "c === document.body.children && c instanceof HTMLCollection",
                "true",
            ),
            ("[l.length, c.length].join()", "6,4"),
            ("c[0] === document.body.firstChild && c[1] === l[3]", "true"),
            ("[c[4], c.item(4), l.item(6)].join()", ",,"),
            ("c.item(4) === null && c.item(-4294967296) === c[0]", "true"),
            // Benannte Eigenschaften: ID und `name`, verdeckt vom Prototyp.
            ("c.eins === c[0] && c.namedItem('zwei') === c[1]", "true"),
            ("typeof c.length + typeof c.item", "numberfunction"),
            (
                "c.namedItem('length') === c[2] && c.namedItem('') === null",
                "true",
            ),
            ("'eins' in l", "false"),
            ("Object.keys(c).join()", "0,1,2,3"),
            // `length` bleibt unsichtbar, der Prototyp hat es.
            ("Object.getOwnPropertyNames(c).join()", "0,1,2,3,eins,zwei"),
            ("Object.keys(l).join()", "0,1,2,3,4,5"),
            (
                "var d = Object.getOwnPropertyDescriptor(c, 0);\
                 [d.writable, d.enumerable, d.configurable].join()",
                "false,true,true",
            ),
            (
                "var d = Object.getOwnPropertyDescriptor(c, 'eins');\
                 [d.writable, d.enumerable, d.configurable].join()",
                "false,false,true",
            ),
            // Indizes und unterstützte Namen lassen sich nicht ändern.
            (
                "c[0] = 1; c.eins = 2; c[0] === c.eins && c[0] !== 1",
                "true",
            ),
            (
                "(function () { 'use strict'; try { c[0] = 1; return 'nein'; }\
                 catch (e) { return e instanceof TypeError; } })()",
                "true",
            ),
            (
                "[delete c[0], delete c[10], delete c.eins].join()",
                "false,true,false",
            ),
            ("c.neu = 3; c.neu", "3"),
            ("Reflect.preventExtensions(c)", "false"),
            (
                "Reflect.defineProperty(c, 'zwei', { value: 1 }) ||\
                 Reflect.defineProperty(l, 0, { value: 1 })",
                "false",
            ),
            // Iteration wie bei Arrays.
            (
                "NodeList.prototype[Symbol.iterator] === Array.prototype.values &&\
                 NodeList.prototype.forEach === Array.prototype.forEach &&\
                 NodeList.prototype.entries === Array.prototype.entries &&\
                 NodeList.prototype.keys === Array.prototype.keys &&\
                 NodeList.prototype.values === Array.prototype.values",
                "true",
            ),
            (
                "HTMLCollection.prototype[Symbol.iterator] === Array.prototype.values &&\
                 !('forEach' in HTMLCollection.prototype)",
                "true",
            ),
            ("[[...l].length, Array.from(c).length].join()", "6,4"),
            (
                "var n = 0; for (const x of c) n++; l.forEach(() => n++); n",
                "10",
            ),
            // Die Listen leben.
            (
                "var b = document.body.appendChild(document.createElement('b'));\
                 [l.length, c.length, l[6] === b, c[4] === b].join()",
                "7,5,true,true",
            ),
            (
                "document.body.removeChild(c[0]); [l.length, c.length, c.eins].join()",
                "6,4,",
            ),
            // Marken und Konstruktoren.
            (
                "try { new NodeList(); 'nein' } catch (e) { e instanceof TypeError }",
                "true",
            ),
            (
                "try { NodeList.prototype.item.call(c, 0); 'nein' }\
                 catch (e) { e instanceof TypeError }",
                "true",
            ),
            (
                "Object.prototype.toString.call(c)",
                "[object HTMLCollection]",
            ),
        ],
    );
    assert_eq!(reports(&page), []);
}

#[test]
fn element_neighbours_skip_other_nodes() {
    let mut page = loaded(
        "<!DOCTYPE html><body><script>var log = [];\
         var div = document.createElement('div');\
         div.appendChild(document.createTextNode('a'));\
         var b = div.appendChild(document.createElement('b'));\
         var t = div.appendChild(document.createTextNode('t'));\
         div.appendChild(document.createComment('c'));\
         var i = div.appendChild(document.createElement('i'));\
         div.appendChild(document.createTextNode('z'));</script>",
    );
    check(
        &mut page,
        &[
            (
                "div.firstElementChild === b && div.lastElementChild === i",
                "true",
            ),
            ("[div.childElementCount, div.children.length].join()", "2,2"),
            (
                "t.previousElementSibling === b && t.nextElementSibling === i",
                "true",
            ),
            (
                "[b.previousElementSibling, i.nextElementSibling].join()",
                ",",
            ),
            (
                "b.nextElementSibling === i && i.previousElementSibling === b",
                "true",
            ),
            (
                "document.firstElementChild === document.documentElement &&\
                 document.lastElementChild === document.documentElement &&\
                 document.childElementCount === 1",
                "true",
            ),
            (
                "var f = new DocumentFragment(); f.appendChild(new Text('x'));\
                 var e = f.appendChild(document.createElement('e'));\
                 [f.firstElementChild === e, f.childElementCount, f.children[0] === e].join()",
                "true,1,true",
            ),
            // Jeder Prototyp hat eigene Funktionen, die ihre Schnittstelle
            // prüfen.
            (
                "try { Object.getOwnPropertyDescriptor(Document.prototype, 'children')\
                 .get.call(div); 'nein' } catch (e) { e instanceof TypeError }",
                "true",
            ),
            (
                "Object.getOwnPropertyDescriptor(Element.prototype, 'children')\
                 .get.call(div) === div.children",
                "true",
            ),
            (
                "'children' in t || 'nextElementSibling' in document",
                "false",
            ),
            ("'nextElementSibling' in document.doctype", "false"),
            (
                "'previousElementSibling' in CharacterData.prototype",
                "true",
            ),
        ],
    );
    assert_eq!(reports(&page), []);
}

#[test]
fn elements_are_found_by_name_and_class() {
    let mut page = loaded(
        "<!DOCTYPE html><body><div class='a b'><p class=a>1</p><P class='b A'>2</P>\
         <svg><circle class=a /></svg></div><p class='a  b'>3</p>\
         <script>var log = []; var d = document.body.firstChild;</script>",
    );
    check(
        &mut page,
        &[
            // Im HTML-Dokument werden Namen für HTML-Elemente klein.
            ("document.getElementsByTagName('p').length", "3"),
            ("document.getElementsByTagName('P').length", "3"),
            ("document.getElementsByTagName('circle').length", "1"),
            ("document.getElementsByTagName('CIRCLE').length", "0"),
            ("document.getElementsByTagName('*').length", "10"),
            ("d.getElementsByTagName('*').length", "4"),
            (
                "document.getElementsByTagNameNS('http://www.w3.org/2000/svg', '*').length",
                "2",
            ),
            ("document.getElementsByTagNameNS('*', 'p').length", "3"),
            ("document.getElementsByTagNameNS(null, 'p').length", "0"),
            (
                "document.getElementsByTagNameNS('', 'p') === \
                 document.getElementsByTagNameNS(null, 'p')",
                "true",
            ),
            ("document.getElementsByClassName('a').length", "4"),
            ("document.getElementsByClassName(' b\\ta ').length", "2"),
            ("document.getElementsByClassName(' ').length", "0"),
            ("d.getElementsByClassName('a').length", "2"),
            // Dieselbe Suche gibt dieselbe Sammlung, und sie lebt.
            (
                "document.getElementsByTagName('p') === document.getElementsByTagName('p')",
                "true",
            ),
            (
                "d.getElementsByTagName('p') !== document.getElementsByTagName('p')",
                "true",
            ),
            (
                "var ps = document.getElementsByTagName('p');\
                 document.body.appendChild(document.createElement('p')); ps.length",
                "4",
            ),
            (
                "try { document.getElementsByTagName(); 'nein' }\
                 catch (e) { e instanceof TypeError }",
                "true",
            ),
        ],
    );
    // Im Quirks-Modus zählen Klassen ohne Groß- und Kleinschreibung.
    let mut quirks = loaded("<p class=A>x</p><script>var log = [];</script>");
    check(
        &mut quirks,
        &[("document.getElementsByClassName('a').length", "1")],
    );
    assert_eq!(reports(&page), []);
}

#[test]
fn collections_cost_work_and_memory() {
    let small = Scripting {
        task_steps: 1_000_000,
        ..VIRTUAL
    };
    let mut page = load_files(
        &[(
            "a.html",
            b"<!DOCTYPE html><body><script>var log = [];\
              for (let k = 0; k < 3000; k++) document.body.appendChild(document.createElement('i'));\
              log.push('gebaut');</script>\
              <script>var c = document.getElementsByTagName('i'); var n = 0;\
              for (let k = 0; k < c.length; k++) n += c[k].nodeType; log.push(n);</script>\
              <script>for (let k = 0; k < 10000; k++) document.getElementsByTagName('x' + k).length;\
              log.push('nie');</script>\
              <script>log.push('danach')</script>",
        )],
        small,
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    // Die Schleife über die Sammlung geht einmal durch den Baum; jede neue
    // Suche geht wieder hindurch, und zehntausend sind zu viel.
    assert_eq!(log(&mut page), "gebaut,3000,danach");
    let exhausted = report(ReportKind::Exhausted, "Arbeitsschritte der Task verbraucht");
    assert_eq!(reports(&page), [exhausted]);

    let tiny = Scripting {
        dom_bytes: 64 << 10,
        ..VIRTUAL
    };
    let mut page = load_files(
        &[(
            "a.html",
            b"<!DOCTYPE html><body><script>var log = [];\
              for (let k = 0; k < 100000; k++) document.getElementsByClassName('k' + k);\
              log.push('nie');</script>",
        )],
        tiny,
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(
        reports(&page),
        [report(
            ReportKind::OutOfMemory,
            "Speicher der Seite erschöpft"
        )]
    );
}

#[test]
fn selectors_find_and_match_elements() {
    let mut page = loaded(
        "<!DOCTYPE html><body><div class=x><p class=y>1</p><p id=b>2</p>\
         <span><p class='y z'>3</p></span></div><p id=c class=y>4</p>\
         <script>var log = []; var d = document.body.firstChild;\
         var b = document.getElementById('b');</script>",
    );
    check(
        &mut page,
        &[
            (
                "b.textContent + document.getElementById('c').textContent",
                "24",
            ),
            (
                "[document.getElementById('nein'), document.getElementById('')].join()",
                ",",
            ),
            ("'getElementById' in d", "false"),
            ("document.querySelector('p.y').textContent", "1"),
            ("document.querySelectorAll('p.y').length", "3"),
            ("document.querySelector('#c').textContent", "4"),
            ("d.querySelectorAll('p').length", "3"),
            ("d.querySelectorAll(':scope > p').length", "2"),
            ("d.querySelector(':scope p p, span > .z').textContent", "3"),
            ("document.querySelectorAll('div p').length", "3"),
            ("document.querySelector('p::before')", "null"),
            (
                "[...document.querySelectorAll('p.y')].map(e => e.textContent).join()",
                "1,3,4",
            ),
            // querySelectorAll gibt jedes Mal ein neues, festes NodeList.
            (
                "var all = document.querySelectorAll('p'); var n = all.length;\
                 document.body.appendChild(document.createElement('p'));\
                 [n, all.length, all instanceof NodeList,\
                 all !== document.querySelectorAll('p')].join()",
                "4,4,true,true",
            ),
            (
                "all[0] === d.firstChild && all.item(3) === all[3] && all[4] === undefined",
                "true",
            ),
            ("Object.keys(all).join()", "0,1,2,3"),
            // Ungültige Selektoren und Präfixe für Namensräume.
            (
                "try { document.querySelector('##'); 'nein' }\
                 catch (e) { e.name + (e instanceof DOMException) }",
                "SyntaxErrortrue",
            ),
            (
                "try { d.querySelectorAll('svg|a'); 'nein' } catch (e) { e.name }",
                "SyntaxError",
            ),
            (
                "b.matches('div > p') && b.webkitMatchesSelector('#b')",
                "true",
            ),
            ("b.matches('span p')", "false"),
            (
                "try { b.matches(''); 'nein' } catch (e) { e.name }",
                "SyntaxError",
            ),
            (
                "b.closest('div') === d && b.closest(':scope') === b",
                "true",
            ),
            ("b.closest('span')", "null"),
            // Ein Fragment hat getElementById, querySelector und die übrigen.
            (
                "var f = new DocumentFragment(); f.append(b);\
                 [f.getElementById('b') === b, f.querySelector('p') === b,\
                 document.getElementById('b')].join()",
                "true,true,",
            ),
        ],
    );
    assert_eq!(reports(&page), []);
}

#[test]
fn nodes_and_text_go_in_with_append_and_relatives() {
    let mut page = loaded(
        "<!DOCTYPE html><body><script>var log = [];\
         var div = document.createElement('div');</script>",
    );
    check(
        &mut page,
        &[
            (
                "div.append('a', document.createElement('b'), 'c');\
                 [div.childNodes.length, div.textContent].join()",
                "3,ac",
            ),
            ("div.prepend('x'); div.firstChild.data", "x"),
            (
                "var b = div.children[0]; b.before('1', '2');\
                 b.after(document.createElement('i'), '3'); div.textContent",
                "xa123c",
            ),
            ("div.childNodes.length", "8"),
            (
                "b.replaceWith('B', { toString() { return 'o' } });\
                 [div.contains(b), b.parentNode, div.textContent].join()",
                "false,,xa12Bo3c",
            ),
            (
                "div.replaceChildren('neu'); [div.childNodes.length, div.textContent].join()",
                "1,neu",
            ),
            ("div.replaceChildren(); div.childNodes.length", "0"),
            (
                "var t = div.appendChild(new Text('t')); t.remove();\
                 t.remove(); [t.parentNode, div.childNodes.length].join()",
                ",0",
            ),
            // Ohne Elternknoten tun before, after und replaceWith nichts.
            (
                "var q = document.createElement('q'); q.before('x'); q.after('y');\
                 q.replaceWith('z'); q.parentNode",
                "null",
            ),
            // Knoten ziehen um, auch der Bezug selbst.
            (
                "var p = div.appendChild(document.createElement('p'));\
                 var s = div.appendChild(document.createElement('s'));\
                 s.before(p, 'v'); [div.firstChild === p, div.lastChild === s,\
                 div.childNodes.length].join()",
                "true,true,3",
            ),
            (
                "try { div.append(document); 'nein' } catch (e) { e.name }",
                "HierarchyRequestError",
            ),
            (
                "try { document.doctype.after(document.createElement('x')); 'nein' }\
                 catch (e) { e.name }",
                "HierarchyRequestError",
            ),
            (
                "try { div.replaceChildren(div); 'nein' } catch (e) { e.name }",
                "HierarchyRequestError",
            ),
            ("div.childNodes.length", "3"),
            // [Unscopable]
            (
                "Object.keys(Element.prototype[Symbol.unscopables]).join()",
                "prepend,append,replaceChildren,before,after,replaceWith,remove",
            ),
            (
                "Object.keys(Document.prototype[Symbol.unscopables]).join() + ' ' +\
                 Object.keys(CharacterData.prototype[Symbol.unscopables]).join()",
                "prepend,append,replaceChildren before,after,replaceWith,remove",
            ),
            (
                "var u = Object.getOwnPropertyDescriptor(DocumentType.prototype,\
                 Symbol.unscopables); [u.writable, u.enumerable, u.configurable,\
                 Object.getPrototypeOf(u.value)].join()",
                "false,false,true,",
            ),
            ("with (div) { typeof append }", "undefined"),
        ],
    );
    assert_eq!(reports(&page), []);
}

#[test]
fn searches_cost_work() {
    let small = Scripting {
        task_steps: 1_000_000,
        ..VIRTUAL
    };
    let mut page = load_files(
        &[(
            "a.html",
            b"<!DOCTYPE html><body><script>var log = [];\
              for (let k = 0; k < 3000; k++) document.body.append(document.createElement('i'), 'x');\
              log.push('gebaut');</script>\
              <script>for (let k = 0; k < 10000; k++) document.getElementById('nein');\
              log.push('nie');</script>\
              <script>for (let k = 0; k < 10000; k++) document.querySelector('b');\
              log.push('nie');</script>\
              <script>for (let k = 0; k < 10000; k++) document.body.firstChild.closest('b');\
              log.push('nah');</script>",
        )],
        small,
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    // Die Suchen gehen jedes Mal durch 6000 Knoten; zehntausend sind zu
    // viel. `closest` geht nur zwei Vorfahren hinauf.
    assert_eq!(log(&mut page), "gebaut,nah");
    let exhausted = report(ReportKind::Exhausted, "Arbeitsschritte der Task verbraucht");
    assert_eq!(reports(&page), [exhausted.clone(), exhausted]);
}

#[test]
fn character_data_in_parts() {
    let mut page = loaded("<!DOCTYPE html><body><script>var log = [];</script>");
    check(
        &mut page,
        &[
            (
                "var t = new Text('Hallo Welt'); t.substringData(6, 4)",
                "Welt",
            ),
            ("t.substringData(6, 100) + t.substringData(10, 1)", "Welt"),
            (
                "try { t.substringData(11, 0); 'nein' } catch (e) { e.name }",
                "IndexSizeError",
            ),
            (
                "t.appendData('!'); t.insertData(5, ','); t.data",
                "Hallo, Welt!",
            ),
            ("t.deleteData(0, 7); t.data", "Welt!"),
            (
                "t.replaceData(0, 4, 'Mond'); t.replaceData(4, 4294967295, '?'); t.data",
                "Mond?",
            ),
            // -1 wird als unsigned long 4294967295, also hinter dem Ende.
            (
                "try { t.insertData(-1, 'x'); 'nein' } catch (e) { e.name + t.length }",
                "IndexSizeError5",
            ),
            (
                "[t.substringData.length, t.appendData.length, t.insertData.length,\
                 t.deleteData.length, t.replaceData.length].join()",
                "2,1,2,2,3",
            ),
            (
                "try { t.appendData(); 'nein' } catch (e) { e instanceof TypeError }",
                "true",
            ),
            (
                "var c = document.createComment('abc'); c.appendData(1); c.substringData(1, 9)",
                "bc1",
            ),
            // splitText und wholeText
            (
                "var p = document.createElement('p'); var a = p.appendChild(new Text('eins zwei'));\
                 var b = a.splitText(5); [a.data, b.data, a.nextSibling === b,\
                 b instanceof Text, p.childNodes.length].join()",
                "eins ,zwei,true,true,2",
            ),
            (
                "try { a.splitText(6); 'nein' } catch (e) { e.name }",
                "IndexSizeError",
            ),
            ("new Text('frei').splitText(2).data", "ei"),
            (
                "p.append(document.createElement('i'), 'drei');\
                 [a.wholeText, b.wholeText, p.lastChild.wholeText].join('|')",
                "eins zwei|eins zwei|drei",
            ),
            ("'splitText' in c || 'wholeText' in c", "false"),
            // normalize
            (
                "p.prepend(''); p.append('!', ''); p.normalize();\
                 [p.childNodes.length, p.firstChild.data, p.lastChild.data,\
                 a.parentNode === p, b.parentNode].join()",
                "3,eins zwei,drei!,true,",
            ),
        ],
    );
    assert_eq!(reports(&page), []);
}

#[test]
fn nodes_compare_and_move_between_documents() {
    let mut page = loaded("<!DOCTYPE html><body><script>var log = [];</script>");
    check(
        &mut page,
        &[
            // isEqualNode
            (
                "var x = document.createElement('div'); x.append('a', document.createElement('b'));\
                 var y = x.cloneNode(true); [x.isEqualNode(y), x.isEqualNode(null),\
                 x.isEqualNode(x.firstChild)].join()",
                "true,false,false",
            ),
            ("y.lastChild.append('c'); x.isEqualNode(y)", "false"),
            (
                "document.doctype.isEqualNode(document.doctype.cloneNode()) &&\
                 new Text('t').isEqualNode(new Text('t')) && !new Text('t').isEqualNode(new Comment('t'))",
                "true",
            ),
            // compareDocumentPosition
            (
                "document.body.append(x, y); [x.compareDocumentPosition(y),\
                 y.compareDocumentPosition(x), x.compareDocumentPosition(x.firstChild),\
                 x.firstChild.compareDocumentPosition(x), document.compareDocumentPosition(x),\
                 x.compareDocumentPosition(x), x.firstChild.compareDocumentPosition(y.lastChild)].join()",
                "4,2,20,10,20,0,4",
            ),
            (
                "var lone = document.createElement('q'); var r = x.compareDocumentPosition(lone);\
                 var s = lone.compareDocumentPosition(x);\
                 [r & 0x21, s & 0x21, (r & 6) + (s & 6), r === x.compareDocumentPosition(lone)].join()",
                "33,33,6,true",
            ),
            (
                "try { x.compareDocumentPosition(null); 'nein' } catch (e) { e instanceof TypeError }",
                "true",
            ),
            // createElementNS
            (
                "var svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg:rect');\
                 [svg.namespaceURI, svg.prefix, svg.localName, svg.tagName,\
                 svg instanceof HTMLElement].join()",
                "http://www.w3.org/2000/svg,svg,rect,svg:rect,false",
            ),
            (
                "var h = document.createElementNS('http://www.w3.org/1999/xhtml', 'DIV');\
                 [h.localName, h.tagName, h instanceof HTMLElement].join()",
                "DIV,DIV,true",
            ),
            (
                "[document.createElementNS(null, 'x').namespaceURI,\
                 document.createElementNS('', 'x').namespaceURI,\
                 document.createElementNS('urn:x', 'a:b').prefix,\
                 document.createElementNS('urn:x', 'b').namespaceURI,\
                 document.createElementNS('http://www.w3.org/2000/xmlns/', 'xmlns').localName].join()",
                ",,a,urn:x,xmlns",
            ),
            (
                "[[null, 'a:b'], ['urn:x', '1a'], ['urn:x', 'xml:a'], ['urn:x', 'xmlns'],\
                 ['http://www.w3.org/2000/xmlns/', 'a'], ['urn:x', 'a b:c']].map(([n, q]) => {\
                 try { document.createElementNS(n, q); return 'ja' } catch (e) { return e.name } }).join()",
                "NamespaceError,InvalidCharacterError,NamespaceError,NamespaceError,NamespaceError,InvalidCharacterError",
            ),
            (
                "try { document.createElementNS('urn:x'); 'nein' } catch (e) { e instanceof TypeError }",
                "true",
            ),
            // createCDATASection und createProcessingInstruction
            (
                "try { document.createCDATASection('a'); 'nein' } catch (e) { e.name }",
                "NotSupportedError",
            ),
            (
                "var pi = document.createProcessingInstruction('xml-stylesheet', 'href=\"a\"');\
                 [pi.nodeType, pi.target, pi.data, pi instanceof ProcessingInstruction].join()",
                "7,xml-stylesheet,href=\"a\",true",
            ),
            (
                "[['1x', ''], ['a b', ''], ['x', 'a?>b'], ['', '']].map(([t, d]) => {\
                 try { document.createProcessingInstruction(t, d); return 'ja' }\
                 catch (e) { return e.name } }).join()",
                "InvalidCharacterError,InvalidCharacterError,InvalidCharacterError,InvalidCharacterError",
            ),
            // importNode
            (
                "var src = document.createElement('div'); src.append('t', document.createElement('i'));\
                 [document.importNode(src), document.importNode(src, true), document.importNode(src, {}),\
                 document.importNode(src, { selfOnly: true }), document.importNode(src, null),\
                 document.importNode(src, 1), document.importNode(src, undefined)]\
                 .map(n => n.childNodes.length).join()",
                "0,2,2,0,2,2,0",
            ),
            (
                "document.importNode(src) !== src && document.importNode(src).parentNode === null",
                "true",
            ),
            (
                "try { document.importNode(document); 'nein' } catch (e) { e.name }",
                "NotSupportedError",
            ),
            (
                "try { document.importNode(src, { customElementRegistry: 1 }); 'nein' }\
                 catch (e) { e instanceof TypeError }",
                "true",
            ),
            (
                "var order = []; document.importNode(src, { get selfOnly() { order.push('s') },\
                 get customElementRegistry() { order.push('c') } }); order.join()",
                "c,s",
            ),
            // adoptNode
            (
                "var child = src.firstChild; [document.adoptNode(child) === child,\
                 child.parentNode, src.childNodes.length].join()",
                "true,,1",
            ),
            (
                "try { document.adoptNode(document); 'nein' } catch (e) { e.name }",
                "NotSupportedError",
            ),
            (
                "document.adoptNode(document.body).isConnected + ' ' + document.body",
                "false null",
            ),
        ],
    );
    assert_eq!(reports(&page), []);
}

#[test]
fn comparisons_and_data_cost_work() {
    let small = Scripting {
        task_steps: 1_000_000,
        ..VIRTUAL
    };
    let mut page = load_files(
        &[(
            "a.html",
            b"<!DOCTYPE html><body><script>var log = [];\
              var d = document.createElement('div');\
              for (let k = 0; k < 3000; k++) d.append(document.createElement('i'), 'x');\
              var e = d.cloneNode(true); log.push('gebaut');</script>\
              <script>for (let k = 0; k < 10000; k++) d.isEqualNode(e); log.push('nie');</script>\
              <script>var a = d.firstChild, z = d.lastChild;\
              for (let k = 0; k < 10000; k++) z.compareDocumentPosition(a); log.push('nie');</script>\
              <script>var t = new Text(''); var hundred = 'x'.repeat(100);\
              for (let k = 0; k < 3000; k++) t.appendData(hundred); log.push('nie');</script>\
              <script>for (let k = 0; k < 10000; k++) z.compareDocumentPosition(z.previousSibling);\
              log.push('nah');</script>",
        )],
        small,
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    // Vergleiche über 6000 Knoten und eine wachsende Kopie sind zu viel,
    // ein Vergleich mit dem Nachbarn nicht. `compareDocumentPosition`
    // sucht vom Knoten `other` aus nach vorn, hier also über alle Kinder.
    assert_eq!(log(&mut page), "gebaut,nah");
    let exhausted = report(ReportKind::Exhausted, "Arbeitsschritte der Task verbraucht");
    assert_eq!(
        reports(&page),
        [exhausted.clone(), exhausted.clone(), exhausted]
    );
}

#[test]
fn inserted_scripts_run_at_once() {
    let mut page = loaded(
        "<!DOCTYPE html><body><script>var log = []; var order = [];\
         addEventListener('error', (e) => log.push(e.error instanceof SyntaxError ? 'syntax' : e.message));\
         </script>",
    );
    check(
        &mut page,
        &[
            // Mitten im Aufruf, mit dem Element als `currentScript`.
            (
                "var s = document.createElement('script');\
                 s.textContent = \"log.push('a:' + (document.currentScript === s))\";\
                 log.push('vor'); document.body.appendChild(s);\
                 log.push('nach:' + (document.currentScript === null)); log.join()",
                "vor,a:true,nach:true",
            ),
            // Gestartet ist gestartet, auch nach Entfernen.
            (
                "document.body.appendChild(s); s.remove(); document.body.append(s); log.length",
                "3",
            ),
            // Außerhalb des Dokuments läuft es erst, wenn es hineinkommt.
            (
                "var d = document.createElement('div'); var t = document.createElement('script');\
                 t.textContent = \"log.push('t')\"; d.append(t); var before = log.length;\
                 document.body.append(d); [before, log.at(-1)].join()",
                "3,t",
            ),
            // Ein leeres Skript läuft, sobald es Text bekommt, auch über
            // die Daten eines Kindes, und dann nicht wieder.
            (
                "var e = document.createElement('script'); document.body.append(e);\
                 e.append(\"log.push('e')\"); e.append(\"log.push('e2')\"); log.at(-1)",
                "e",
            ),
            (
                "var f = document.createElement('script'); f.append(''); document.body.append(f);\
                 f.firstChild.data = \"log.push('f')\"; log.at(-1)",
                "f",
            ),
            (
                "var g = document.createElement('script'); g.append(''); document.body.append(g);\
                 g.firstChild.appendData(\"log.push('g')\"); log.at(-1)",
                "g",
            ),
            (
                "var h = document.createElement('script'); h.append('', \"log.push('h')\");\
                 document.body.append(h); log.at(-1)",
                "h",
            ),
            // Das Beispiel aus dem Standard: Das erste Skript entfernt das
            // zweite, bevor es vorbereitet wird.
            (
                "var one = document.createElement('script');\
                 one.textContent = \"log.push('eins'); two.remove()\";\
                 var two = document.createElement('script'); two.textContent = \"log.push('zwei')\";\
                 document.body.append(one, two); [log.at(-1), log.includes('zwei')].join()",
                "eins,false",
            ),
            // Was ein eingefügtes Skript einfügt, läuft in dessen Aufruf,
            // vor dem nächsten aus demselben Aufruf.
            (
                "var s1 = document.createElement('script');\
                 s1.textContent = \"var outer = document.currentScript; order.push(1);\
                 var s3 = document.createElement('script');\
                 s3.textContent = 'order.push(document.currentScript === s3 ? 3 : 0)';\
                 document.body.append(s3); order.push(document.currentScript === outer ? '1b' : 0)\";\
                 var s2 = document.createElement('script'); s2.textContent = 'order.push(2)';\
                 var fragment = document.createDocumentFragment(); fragment.append(s1, s2);\
                 document.body.append(fragment); order.join()",
                "1,3,1b,2",
            ),
            // Ausnahmen enden nur das eingefügte Skript.
            (
                "var x = document.createElement('script'); x.textContent = \"throw new Error('kaputt')\";\
                 document.body.append(x); var y = document.createElement('script');\
                 y.textContent = '(('; document.body.append(y); log.slice(-2).join()",
                "Error: kaputt,syntax",
            ),
            // Kein Checkpoint, solange noch JavaScript läuft.
            (
                "var p = document.createElement('script');\
                 p.textContent = \"Promise.resolve().then(() => log.push('job'))\";\
                 document.body.append(p); log.push('danach'); log.at(-1)",
                "danach",
            ),
        ],
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(eval(&mut page, "log.at(-1)"), "job");
    assert_eq!(
        reports(&page),
        [
            report(ReportKind::Exception, "Error: kaputt"),
            report(ReportKind::Exception, "SyntaxError bei Codeeinheit 2"),
        ]
    );
}

#[test]
fn inserted_scripts_from_templates_and_files() {
    let mut page = load_files(
        &[
            (
                "a.html",
                b"<!DOCTYPE html><body><script>var log = [];</script>\
                  <template id=t><script>log.push('vorlage')</script></template>\
                  <template id=e><script src=e.js></script><script src=f.js></script></template>\
                  <template id=m><script type=module>log.push('modul')</script></template>\
                  <template id=i><script type=importmap>{\"imports\": {\"x\": \"./x.js\"}}</script>\
                  </template>\
                  <template id=n><script type=module>import x from 'x'; log.push(x)</script></template>\
                  <template id=d><script type=text/plain>log.push('daten')</script>\
                  <script nomodule>log.push('nomodule')</script></template>\
                  <template id=bad><script src=''></script><script src=fehlt.js></script></template>\
                  <script>var [t, e, m, i, n, d, bad] = ['t', 'e', 'm', 'i', 'n', 'd', 'bad']\
                    .map((id) => document.getElementById(id));\
                  document.addEventListener('DOMContentLoaded', () => {\
                    document.body.append(e.content.cloneNode(true)); log.push('dcl') });\
                  addEventListener('load', () => log.push('fensterload'));</script>",
            ),
            ("e.js", b"log.push('e')"),
            ("f.js", b"log.push('f')"),
            ("x.js", b"export default 'x';"),
        ],
        VIRTUAL,
    );
    // Was ein Listener von `DOMContentLoaded` einfügt, hält `load` auf.
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "dcl,e,f,fensterload");
    check(
        &mut page,
        &[
            (
                "[t instanceof HTMLTemplateElement, t.content === t.content,\
                 t.content instanceof DocumentFragment, t.content.isConnected,\
                 Object.getPrototypeOf(HTMLTemplateElement) === HTMLElement,\
                 document.createElement('template').content.childNodes.length].join()",
                "true,true,true,false,true,0",
            ),
            // Skripte in einer Vorlage hat der Parser vorbereitet, aber
            // nicht gestartet: Kopien laufen, und das Original auch, wenn
            // es umzieht.
            (
                "log = []; document.body.append(t.content.cloneNode(true));\
                 document.body.append(document.importNode(t.content, true));\
                 document.body.append(t.content); [log.join(), t.content.childNodes.length].join()",
                "vorlage,vorlage,vorlage,0",
            ),
            // Externe Skripte laufen später, in ihrer Reihenfolge, mit
            // `load`.
            (
                "log = []; var c = e.content.cloneNode(true);\
                 for (const s of c.children) s.addEventListener('load', () => log.push('load'));\
                 document.body.append(c); log.push('sofort'); log.join()",
                "sofort",
            ),
        ],
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "sofort,e,load,f,load");
    check(
        &mut page,
        &[
            (
                "log = []; document.body.append(m.content.cloneNode(true));\
                 document.body.append(i.content.cloneNode(true));\
                 document.body.append(n.content.cloneNode(true)); log.push('sync'); log.join()",
                "sync",
            ),
            // Datenblöcke und `nomodule` laufen nicht, Kopien gestarteter
            // Skripte des Parsers auch nicht (sonst wäre `log` leer).
            (
                "document.body.append(d.content.cloneNode(true));\
                 document.body.append(document.querySelector('script').cloneNode(true));\
                 log.join()",
                "sync",
            ),
            (
                "var b = bad.content.cloneNode(true);\
                 for (const s of b.children) s.addEventListener('error', () => log.push('error'));\
                 document.body.append(b); log.join()",
                "sync",
            ),
        ],
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "sync,modul,x,error,error");
    assert_eq!(
        reports(&page),
        [
            report(ReportKind::LoadFailed, "Skript nicht geladen: src ist leer"),
            report(
                ReportKind::LoadFailed,
                "Skript nicht geladen: file:///t/fehlt.js"
            ),
        ]
    );
}

#[test]
fn inserted_scripts_cannot_escape_the_quota() {
    let small = Scripting {
        task_steps: 1_000_000,
        ..VIRTUAL
    };
    let mut page = load_files(
        &[(
            "a.html",
            b"<!DOCTYPE html><body><script>var log = []; var depth = 0;\
              function deeper() { depth++; var s = document.createElement('script');\
              s.textContent = 'deeper()'; document.body.append(s); }\
              deeper(); log.push('tief');</script>\
              <script>for (;;) { var s = document.createElement('script'); s.textContent = '0';\
              document.body.append(s); } log.push('nie');</script>\
              <script>function again() { for (let k = 0; k < 100000; k++) {}\
              var s = document.createElement('script'); s.textContent = 'again()';\
              document.body.append(s); log.push('nie'); }\
              again(); log.push('nie');</script>\
              <script>log.push('weiter');</script>",
        )],
        small,
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    // Zu tief verschachtelt wirft im innersten Skript einen RangeError,
    // die äußeren laufen zu Ende. Endlos viele Skripte verbrauchen die
    // Quote, auch über verschachtelte Skripte hinweg.
    assert_eq!(log(&mut page), "tief,weiter");
    assert_eq!(eval(&mut page, "depth > 10"), "true");
    let exhausted = report(ReportKind::Exhausted, "Arbeitsschritte der Task verbraucht");
    assert_eq!(
        reports(&page),
        [
            report(ReportKind::Exception, "RangeError"),
            exhausted.clone(),
            exhausted
        ]
    );
}

#[test]
fn load_waits_for_scripts_from_microtasks() {
    // Was Mikroaufgaben nach Listenern von `DOMContentLoaded` und
    // `readystatechange` einfügen, hält `load` auf, auch über mehrere
    // Mikroaufgaben hinweg und aus einem Modul mit `async`.
    for (listener, expected) in [
        (
            "document.addEventListener('DOMContentLoaded', () => {\
             Promise.resolve().then(() => document.body.append(e.content.cloneNode(true)));\
             log.push('dcl') });",
            "dcl,e,fensterload",
        ),
        (
            "document.addEventListener('DOMContentLoaded', () => {\
             queueMicrotask(() => queueMicrotask(() =>\
             document.body.append(e.content.cloneNode(true)))); log.push('dcl') });",
            "dcl,e,fensterload",
        ),
        (
            "document.addEventListener('readystatechange', () => {\
             if (document.readyState == 'interactive') Promise.resolve()\
             .then(() => document.body.append(e.content.cloneNode(true))) });",
            "e,fensterload",
        ),
        (
            "</script><script type=module async>Promise.resolve()\
             .then(() => document.body.append(e.content.cloneNode(true)));\
             log.push('modul')",
            "modul,e,fensterload",
        ),
    ] {
        let html = format!(
            "<!DOCTYPE html><body><script>var log = [];\
             addEventListener('load', () => log.push('fensterload'));</script>\
             <template id=e><script src=e.js></script></template>\
             <script>var e = document.getElementById('e'); {listener}</script>"
        );
        let mut page = load_files(
            &[("a.html", html.as_bytes()), ("e.js", b"log.push('e')")],
            VIRTUAL,
        );
        assert_eq!(page.run_until_idle(f64::INFINITY), None);
        assert_eq!(log(&mut page), expected, "{listener}");
    }
}
