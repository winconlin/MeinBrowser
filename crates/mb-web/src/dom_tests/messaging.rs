//! Nachrichten zwischen Fenstern (Schritt 20c-3): `postMessage` mit
//! `targetOrigin`, `origin` und `source`, übertragene ArrayBuffer,
//! `structuredClone` und `MessageEvent`.

use std::collections::BTreeMap;

use mb_url::Url;

use super::{VIRTUAL, check, eval, loaded, log, reports};
use crate::{PAGE_BYTES, Page};

/// Eine Seite aus `a.html` unter `http://x.test/`, nachdem alle Tasks
/// liefen; `b.html` daneben kann sie in einen Frame laden.
fn loaded_http(html: &str, frame: &str) -> Page {
    let files: BTreeMap<String, Vec<u8>> = [
        ("http://x.test/a.html", html),
        ("http://x.test/b.html", frame),
    ]
    .into_iter()
    .map(|(url, text)| (url.to_owned(), text.as_bytes().to_vec()))
    .collect();
    let url = Url::parse("http://x.test/a.html", None).expect("URL");
    let mut page = Page::load_with_scripts(
        url,
        Box::new(move |url: &Url, _| files.get(&url.serialize(true)).cloned()),
        PAGE_BYTES,
        VIRTUAL,
    )
    .expect("Seite");
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    page
}

/// Ein Frame mit `about:blank`, in dem `w` das Fenster ist; seine
/// Nachrichten landen in `log`.
const FRAME: &str = "<!DOCTYPE html><body><script>var log = [];\
     var f = document.createElement('iframe'); document.body.appendChild(f);\
     var w = f.contentWindow;\
     w.addEventListener('message', function (e) { log.push(e.data); });\
     </script>";

#[test]
fn messages_reach_a_frame_of_the_same_origin_later() {
    let mut page = loaded_http(
        "<!DOCTYPE html><body><script>var log = []; var events = [];\
         var f = document.createElement('iframe'); document.body.appendChild(f);\
         var w = f.contentWindow;\
         w.addEventListener('message', function (e) { events.push(e); log.push('frame'); });\
         addEventListener('message', function (e) { events.push(e); log.push('top'); });\
         var sent = { a: [1, 'x'], d: new Date(5) };\
         w.postMessage(sent, '*'); log.push('posted');</script>",
        "",
    );
    // Die Nachricht kommt in einer eigenen Task, nach dem Skript.
    assert_eq!(log(&mut page), "posted,frame");
    check(
        &mut page,
        &[
            ("var e = events[0]; e instanceof w.MessageEvent", "true"),
            (
                "e.type + ',' + e.isTrusted + ',' + e.bubbles",
                "message,true,false",
            ),
            ("e.target === w && e.currentTarget === null", "true"),
            ("e.origin + '|' + e.lastEventId + '|'", "http://x.test||"),
            ("e.source === window", "true"),
            (
                "e.data !== sent && JSON.stringify(e.data)",
                "{\"a\":[1,\"x\"],\"d\":\"1970-01-01T00:00:00.005Z\"}",
            ),
            // Der Klon gehört dem Realm des Frames.
            (
                "e.data instanceof w.Object && e.data.a instanceof w.Array",
                "true",
            ),
            (
                "e.data.d instanceof w.Date && !(e.data.d instanceof Date)",
                "true",
            ),
            ("Array.isArray(e.ports) && e.ports.length === 0", "true"),
            ("Object.isFrozen(e.ports) && e.ports === e.ports", "true"),
        ],
    );
    // Aus dem Frame an das oberste Fenster: `source` ist der Frame.
    eval(
        &mut page,
        "log = []; w.eval(\"parent.postMessage('hi', '/')\")",
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    check(
        &mut page,
        &[
            ("log.join()", "top"),
            ("events[1].data + ',' + (events[1].source === w)", "hi,true"),
            ("events[1].origin", "http://x.test"),
            ("events[1] instanceof MessageEvent", "true"),
        ],
    );
    assert!(reports(&page).is_empty());
}

#[test]
fn the_sender_is_the_script_behind_built_in_functions() {
    let mut page = loaded_http(
        "<!DOCTYPE html><body><script>var log = [];\
         var f = document.createElement('iframe'); document.body.appendChild(f);\
         var w = f.contentWindow;\
         function who(s) { return s === window ? 'top' : s === w ? 'frame' : 'other'; }\
         w.addEventListener('message', function (e) { log.push('frame<' + e.data + ':' + who(e.source)); });\
         addEventListener('message', function (e) { log.push('top<' + e.data + ':' + who(e.source)); });\
         </script>",
        "",
    );
    // `call`, `apply` und `Reflect.apply` des Ziels sind eingebaute
    // Funktionen und zählen nicht; der Absender ist das Skript davor.
    eval(
        &mut page,
        "w.postMessage.call(w, 'a', '*'); w.Reflect.apply(w.postMessage, w, ['b', '*']);\
         w.Function.prototype.apply.call(w.postMessage, w, ['c', '*']);\
         [1].forEach(w.eval(\"(function () { parent.postMessage('d', '*'); })\"));\
         w.eval(\"parent.Function.prototype.call.call(parent.postMessage, parent, 'e', '*')\")",
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(
        log(&mut page),
        "frame<a:top,frame<b:top,frame<c:top,top<d:frame,top<e:frame"
    );
    assert!(reports(&page).is_empty());
}

#[test]
fn the_target_origin_decides_which_messages_arrive() {
    let mut page = loaded_http(FRAME, "");
    eval(
        &mut page,
        "w.postMessage(1, '*'); w.postMessage(2, '/'); w.postMessage(3, 'http://x.test');\
         w.postMessage(4, 'http://x.test/b/c?d#e'); w.postMessage(5, 'http://x.test:81');\
         w.postMessage(6, 'https://x.test'); w.postMessage(7, 'http://y.test');\
         w.postMessage(8, 'about:blank'); w.postMessage(9, 'data:,x');\
         w.postMessage(10, { targetOrigin: 'http://x.test' }); w.postMessage(11, {});\
         w.postMessage(12); w.postMessage(13, undefined); w.postMessage(14, null);\
         w.postMessage(15, { targetOrigin: 'file:///t/a.html' });",
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    // Das Fenster im Frame hat die Herkunft seines Elternfensters.
    assert_eq!(log(&mut page), "1,2,3,4,10,11,12,13,14");
    check(
        &mut page,
        &[
            (
                "try { w.postMessage(1, 'x'); 'nein' } catch (e) {\
                 e.name + ',' + (e instanceof w.DOMException) + ',' + e.code }",
                "SyntaxError,true,12",
            ),
            (
                "try { w.postMessage(1, ''); 'nein' } catch (e) { e.name }",
                "SyntaxError",
            ),
            // Mit drei Argumenten bleibt nur die Form mit `targetOrigin`:
            // Das Objekt wird zum Text und ist keine URL.
            (
                "try { w.postMessage(1, { targetOrigin: '*' }, []); 'nein' } catch (e) { e.name }",
                "SyntaxError",
            ),
            (
                "try { w.postMessage(); 'nein' } catch (e) { e.constructor === w.TypeError }",
                "true",
            ),
            (
                "try { w.postMessage(1, '*', null); 'nein' } catch (e) { e.constructor === w.TypeError }",
                "true",
            ),
            (
                "try { w.postMessage(1, '*', [1]); 'nein' } catch (e) { e.constructor === w.TypeError }",
                "true",
            ),
            (
                "try { w.postMessage(1, { transfer: 5 }); 'nein' } catch (e) { e.constructor === w.TypeError }",
                "true",
            ),
            (
                "try { w.postMessage(1, Symbol()); 'nein' } catch (e) { e.constructor === w.TypeError }",
                "true",
            ),
            (
                "window.postMessage.length + ',' + window.hasOwnProperty('postMessage')",
                "1,true",
            ),
            (
                "typeof postMessage + ',' + postMessage.name",
                "function,postMessage",
            ),
        ],
    );
    // Der Getter von `targetOrigin` läuft nach dem von `transfer`, beide
    // vor dem Serialisieren.
    check(
        &mut page,
        &[(
            "var order = []; w.postMessage({ get x() { order.push('x'); } }, {\
             get targetOrigin() { order.push('targetOrigin'); return '*'; },\
             get transfer() { order.push('transfer'); return []; } }); order.join()",
            "transfer,targetOrigin,x",
        )],
    );
    // Ist `targetOrigin` keine URL, läuft kein Getter der Nachricht mehr.
    check(
        &mut page,
        &[(
            "order = []; try { w.postMessage({ get x() { order.push('x'); } }, 'x'); }\
             catch (e) {} order.join()",
            "",
        )],
    );
    assert!(reports(&page).is_empty());
}

#[test]
fn files_share_one_origin_that_serializes_as_null() {
    let mut page = loaded(
        "<!DOCTYPE html><body><script>var log = [];\
         var f = document.createElement('iframe'); document.body.appendChild(f);\
         var w = f.contentWindow;\
         w.addEventListener('message', function (e) { log.push(e.data + ':' + e.origin); });\
         w.postMessage(1, '/'); w.postMessage(2, 'file:///other/x.html');\
         w.postMessage(3, 'http://x.test'); w.postMessage(4, '*');</script>",
    );
    assert_eq!(log(&mut page), "1:null,2:null,4:null");
    assert!(reports(&page).is_empty());
}

#[test]
fn messages_to_frames_that_are_gone_do_not_arrive() {
    let mut page = loaded_http(FRAME, "");
    // Der Frame verlässt das Dokument, bevor seine Nachricht dran ist.
    eval(
        &mut page,
        "w.postMessage(1, '*'); f.remove(); w.postMessage(2, '*'); 'ok'",
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "");
    // Ein neues Dokument im Frame bekommt die alte Nachricht nicht.
    let mut page = loaded_http(
        "<!DOCTYPE html><body><script>var log = [];\
         var f = document.createElement('iframe'); document.body.appendChild(f);\
         var w = f.contentWindow; w.postMessage(1, '*'); f.src = 'b.html';</script>",
        "<!DOCTYPE html><script>addEventListener('message', function (e) {\
         parent.log.push(e.data); });</script>",
    );
    check(&mut page, &[("log.join()", "")]);
    eval(&mut page, "f.contentWindow.postMessage(2, 'http://x.test')");
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    check(&mut page, &[("log.join()", "2")]);
    assert!(reports(&page).is_empty());
}

#[test]
fn transferred_buffers_move_with_the_message() {
    let mut page = loaded_http(FRAME, "");
    check(
        &mut page,
        &[
            (
                "var b = new ArrayBuffer(4); new Uint8Array(b).set([1, 2, 3, 4]);\
                 var v = new Uint8Array(b, 1, 2);\
                 w.postMessage({ b: b, v: v }, '*', [b]); b.byteLength + ',' + v.length + ',' + b.detached",
                "0,0,true",
            ),
            // Ein Fehler beim Übertragen schickt nichts und löst nichts ab.
            (
                "var c = new ArrayBuffer(2);\
                 try { w.postMessage(c, '*', [c, c]); } catch (e) { e.name + ',' + c.byteLength }",
                "DataCloneError,2",
            ),
            (
                "try { w.postMessage(c, { transfer: [b] }); } catch (e) { e.name + ',' + c.byteLength }",
                "DataCloneError,2",
            ),
            (
                "try { w.postMessage(1, '*', [{}]); } catch (e) { e.name }",
                "DataCloneError",
            ),
            (
                "try { w.postMessage(function () {}, '*', [c]); } catch (e) { e.name + ',' + c.byteLength }",
                "DataCloneError,2",
            ),
        ],
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    check(
        &mut page,
        &[
            ("log.length", "1"),
            (
                "var m = log[0]; m.b instanceof w.ArrayBuffer && m.v instanceof w.Uint8Array",
                "true",
            ),
            (
                "m.v.buffer === m.b && m.b.byteLength + ',' + Array.from(m.v)",
                "4,2,3",
            ),
        ],
    );
    assert!(reports(&page).is_empty());
}

#[test]
fn structured_clone_copies_values_of_the_standard() {
    let mut page = loaded("<!DOCTYPE html><script>var log = [];</script>");
    check(
        &mut page,
        &[
            (
                "structuredClone.length + ',' + typeof structuredClone",
                "1,function",
            ),
            (
                "[1, -0, NaN, 'a', true, null, undefined, 10n].map(function (v) {\
                 return Object.is(structuredClone(v), v); }).join()",
                "true,true,true,true,true,true,true,true",
            ),
            (
                "var o = { a: 1 }; o.self = o; o.list = [o, o]; var c = structuredClone(o);\
                 c !== o && c.self === c && c.list[0] === c && c.list[1] === c",
                "true",
            ),
            (
                "var m = new Map([[{ k: 1 }, new Set([1, 2])]]); var mc = structuredClone(m);\
                 var entry = Array.from(mc)[0]; mc instanceof Map && entry[0].k + ',' + Array.from(entry[1])",
                "1,1,2",
            ),
            (
                "var r = /a+/gi; r.lastIndex = 2; var rc = structuredClone(r);\
                 rc.source + rc.flags + rc.lastIndex + (rc !== r)",
                "a+gi0true",
            ),
            (
                "var d = structuredClone(new Date(7)); d instanceof Date && d.getTime()",
                "7",
            ),
            (
                "var p = structuredClone([new Number(1), new String('s'), new Boolean(false), Object(2n)]);\
                 p.map(function (x) { return typeof x + ':' + x.valueOf(); }).join()",
                "object:1,object:s,object:false,object:2",
            ),
            (
                "var sparse = [1, , 3]; sparse.x = 'y'; var sc = structuredClone(sparse);\
                 sc.length + ',' + (1 in sc) + ',' + sc.x",
                "3,false,y",
            ),
            // Prototypen, Symbole als Schlüssel und nicht aufzählbare
            // Eigenschaften gehen verloren.
            (
                "class K { constructor() { this.a = 1; } get b() { return 2; } }\
                 var kc = structuredClone(Object.assign(new K(), { [Symbol()]: 3 }));\
                 Object.getPrototypeOf(kc) === Object.prototype && JSON.stringify(kc)",
                "{\"a\":1}",
            ),
            (
                "var hidden = {}; Object.defineProperty(hidden, 'x', { value: 1 });\
                 'x' in structuredClone(hidden)",
                "false",
            ),
            (
                "var buffer = new ArrayBuffer(8, { maxByteLength: 16 });\
                 var views = structuredClone([new Int16Array(buffer, 2, 2), new DataView(buffer, 4), buffer]);\
                 (views[0].buffer === views[2] && views[1].buffer === views[2]) + ','\
                 + views[0].byteOffset + ',' + views[0].length + ',' + views[1].byteLength + ','\
                 + views[2].resizable + ',' + views[2].maxByteLength",
                "true,2,2,4,true,16",
            ),
            (
                "var tracking = new Uint8Array(new ArrayBuffer(4, { maxByteLength: 8 }));\
                 var tc = structuredClone(tracking); tc.buffer.resize(8); tc.length",
                "8",
            ),
            (
                "var t = new ArrayBuffer(3); var tcopy = structuredClone(t, { transfer: [t] });\
                 t.byteLength + ',' + tcopy.byteLength",
                "0,3",
            ),
        ],
    );
    assert!(reports(&page).is_empty());
}

#[test]
fn structured_clone_keeps_errors_and_dom_exceptions() {
    let mut page = loaded("<!DOCTYPE html><script>var log = [];</script>");
    check(
        &mut page,
        &[
            (
                "var e = structuredClone(new RangeError('zu groß'));\
                 (e instanceof RangeError) + ',' + e.name + ',' + e.message + ',' + e.hasOwnProperty('message')",
                "true,RangeError,zu groß,true",
            ),
            (
                "var odd = new TypeError('m'); odd.name = 'Eigen'; var oc = structuredClone(odd);\
                 Object.getPrototypeOf(oc) === Error.prototype && oc.message",
                "m",
            ),
            (
                "var plain = structuredClone(new Error()); plain.hasOwnProperty('message')",
                "false",
            ),
            (
                "var x = new DOMException('weg', 'NotFoundError'); var xc = structuredClone(x);\
                 xc !== x && (xc instanceof DOMException) + ',' + xc.name + ',' + xc.message + ',' + xc.code",
                "true,NotFoundError,weg,8",
            ),
        ],
    );
    assert!(reports(&page).is_empty());
}

#[test]
fn structured_clone_refuses_what_cannot_be_cloned() {
    let mut page = loaded("<!DOCTYPE html><body><script>var log = [];</script>");
    check(
        &mut page,
        &[
            (
                "[function () {}, Symbol(), new WeakMap(), new WeakSet(), new Proxy({}, {}),\
                 window, document.body, { f: function () {} }, new Event('x'),\
                 Promise.resolve(), new WeakRef({})].map(function (v) {\
                 try { structuredClone(v); return 'nein'; }\
                 catch (e) { return e instanceof DOMException ? e.name : e.constructor.name; } }).join()",
                "DataCloneError,DataCloneError,DataCloneError,DataCloneError,DataCloneError,\
                 DataCloneError,DataCloneError,DataCloneError,DataCloneError,DataCloneError,\
                 DataCloneError",
            ),
            (
                "try { structuredClone(); 'nein' } catch (e) { e.constructor === TypeError }",
                "true",
            ),
            (
                "try { structuredClone(1, 5); 'nein' } catch (e) { e.constructor === TypeError }",
                "true",
            ),
            (
                "var gone = new ArrayBuffer(1); structuredClone(0, { transfer: [gone] });\
                 try { structuredClone(gone); 'nein' } catch (e) { e.name }",
                "DataCloneError",
            ),
        ],
    );
    assert!(reports(&page).is_empty());
}

#[test]
fn getters_run_in_the_order_of_the_standard() {
    let mut page = loaded("<!DOCTYPE html><script>var log = [];</script>");
    check(
        &mut page,
        &[
            (
                "structuredClone({ get a() { log.push('a'); return { get x() { log.push('x'); } }; },\
                 get b() { log.push('b'); } }); log.join()",
                "a,x,b",
            ),
            (
                "log = []; structuredClone(new Map([[{ get k() { log.push('k'); } },\
                 { get v() { log.push('v'); } }], [{ get k2() { log.push('k2'); } }, 1]]));\
                 log.join()",
                "k,v,k2",
            ),
            // Ein Getter, der wirft, bricht ab.
            (
                "try { structuredClone({ get a() { throw new Error('innen'); } }); }\
                 catch (e) { e.message }",
                "innen",
            ),
            // Eigenschaften, die ein Getter löscht, fehlen; neue kommen
            // nicht dazu.
            (
                "var o = { get a() { delete this.b; this.c = 1; return 1; }, b: 2 };\
                 JSON.stringify(structuredClone(o))",
                "{\"a\":1}",
            ),
        ],
    );
    assert!(reports(&page).is_empty());
}

#[test]
fn message_events_can_be_made_by_scripts() {
    let mut page = loaded("<!DOCTYPE html><script>var log = [];</script>");
    check(
        &mut page,
        &[
            (
                "try { MessageEvent(''); 'nein' } catch (e) { e.constructor === TypeError }",
                "true",
            ),
            (
                "var e = new MessageEvent('test'); [e.data, e.origin, e.lastEventId, e.source,\
                 e.ports.length, e.isTrusted].map(String).join()",
                "null,,,null,0,false",
            ),
            (
                "e = new MessageEvent('test', { data: 'd', origin: 'o', lastEventId: 'i', source: window,\
                 ports: [], bubbles: true }); [e.data, e.origin, e.lastEventId, e.source === window,\
                 e.bubbles].join()",
                "d,o,i,true,true",
            ),
            (
                "try { new MessageEvent('t', { ports: null }); 'nein' } catch (x) { x.constructor === TypeError }",
                "true",
            ),
            (
                "try { new MessageEvent('t', { ports: [{}] }); 'nein' } catch (x) { x.constructor === TypeError }",
                "true",
            ),
            (
                "try { new MessageEvent('t', { source: {} }); 'nein' } catch (x) { x.constructor === TypeError }",
                "true",
            ),
            (
                "var ports = e.ports; Object.isFrozen(ports) && Array.isArray(ports) && ports === e.ports",
                "true",
            ),
            (
                "e.initMessageEvent('neu', false, true, 5, 'x', 'y', null, ports);\
                 [e.type, e.cancelable, e.data, e.origin, e.lastEventId, e.source, e.ports !== ports]\
                 .map(String).join()",
                "neu,true,5,x,y,null,true",
            ),
            ("MessageEvent.prototype.initMessageEvent.length", "1"),
            (
                "var c = document.createEvent('MessageEvent'); c instanceof MessageEvent && \
                 [c.type, c.data, c.origin, c.source, c.ports.length].map(String).join()",
                ",null,,null,0",
            ),
            (
                "c.initMessageEvent('m'); [c.type, c.bubbles, c.data, c.origin, c.lastEventId].map(String).join()",
                "m,false,null,,",
            ),
            (
                "try { c.initMessageEvent('m', true, false, 1, '', '', window, null); 'nein' }\
                 catch (x) { x.constructor === TypeError }",
                "true",
            ),
            // Während des Versands ändert `initMessageEvent` nichts.
            (
                "addEventListener('m', function (ev) { ev.initMessageEvent('n', false, false, 'neu'); });\
                 dispatchEvent(c); c.type + ',' + c.data",
                "m,null",
            ),
        ],
    );
    assert!(reports(&page).is_empty());
}

#[test]
fn handlers_see_message_events() {
    let mut page = loaded_http(
        "<!DOCTYPE html><body onmessage=\"log.push('body ' + event.data)\"><script>var log = [];\
         postMessage('a', '*'); onmessage = function (e) { log.push('handler ' + e.data); };\
         postMessage('b', '*');</script>",
        "",
    );
    assert_eq!(log(&mut page), "handler a,handler b");
    assert!(reports(&page).is_empty());
}

#[test]
fn waiting_messages_have_a_memory_limit() {
    let mut page = loaded_http(
        "<!DOCTYPE html><script>var log = []; var count = 0;\
         addEventListener('message', function (e) { count++; });</script>",
        "",
    );
    // Große Nachrichten in einer Task: Irgendwann wirft `postMessage`.
    check(
        &mut page,
        &[(
            "var big = new Array(100000).fill(0); var sent = 0; var error;\
             try { for (;;) { postMessage(big, '*'); sent++; } } catch (e) { error = e; }\
             error.name + ',' + (sent > 0)",
            "DataCloneError,true",
        )],
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    // Sind sie angekommen, ist wieder Platz.
    check(
        &mut page,
        &[
            ("count === sent", "true"),
            ("postMessage(big, '*'); 'ok'", "ok"),
        ],
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    check(&mut page, &[("count === sent + 1", "true")]);
    assert!(reports(&page).is_empty());
}
