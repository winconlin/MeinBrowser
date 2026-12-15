//! `Blob`, `File`, `FormData` und das Ereignis `formdata` (Schritt 20d-2b).

use super::{check, eval, loaded, loaded_http, log, report, reports};
use crate::{ReportKind, RequestBody};

/// Eine Seite mit Skripten und dem Array `log`.
const PAGE: &str = "<!DOCTYPE html><script>var log = [];</script>";

#[test]
fn blobs_hold_bytes_and_types() {
    let mut page = loaded(PAGE);
    // Das Zeilenende der Plattform für `endings: "native"`.
    let native_size = if cfg!(windows) { "10" } else { "7" };
    check(
        &mut page,
        &[
            ("String(new Blob())", "[object Blob]"),
            ("new Blob().size + '|' + new Blob(undefined).type", "0|"),
            (
                "var b = new Blob(['ab', new Uint8Array([67, 68]), new DataView(new Uint8Array([69]).buffer), \
                 new Uint8Array([70]).buffer, new Blob(['gh'])], { type: 'Text/Plain;A=B' }); \
                 b.size + '|' + b.type",
                "8|text/plain;a=b",
            ),
            // Ein Zeichen außerhalb von U+0020 bis U+007E macht den Typ leer.
            ("new Blob([], { type: 'a\\u00e9' }).type", ""),
            ("new Blob([], { type: 'a\\tb' }).type", ""),
            // Text wird UTF-8, ein einzelnes Surrogat U+FFFD.
            ("new Blob(['\\u00fc\\ud800']).size", "5"),
            (
                "new Blob(['a\\r\\nb\\rc\\nd'], { endings: 'native' }).size",
                native_size,
            ),
            (
                "new Blob(['a\\r\\nb'], { endings: 'transparent' }).size",
                "4",
            ),
            ("String(new Blob(new String('xyz')).size)", "3"),
            // Ausschnitte: negativ vom Ende, begrenzt, nie ein File.
            ("b.slice(1, -1).size + '|' + b.slice(1, -1).type", "6|"),
            ("b.slice(-3).size + '|' + b.slice(5, 2).size", "3|0"),
            (
                "b.slice(0, 1e20).size + '|' + b.slice(-1e20, 1).size",
                "8|1",
            ),
            ("b.slice(2, 4, 'X/Y').type", "x/y"),
            ("new File(['abc'], 'n').slice(1) instanceof File", "false"),
        ],
    );
    eval(
        &mut page,
        "b.slice(1, -1).text().then(t => log.push(t)); \
         b.slice(2, 4).arrayBuffer().then(a => log.push(a instanceof ArrayBuffer, new Uint8Array(a).join(' '))); \
         new Blob([new Uint8Array([0xef, 0xbb, 0xbf, 0x41, 0xff])]).text().then(t => log.push(t.length + ' ' + t.charCodeAt(0) + ' ' + t.charCodeAt(1))); \
         b.bytes().then(u => log.push(u instanceof Uint8Array, u.length)); \
         new Blob().text().then(t => log.push('[' + t + ']')); \
         for (const name of ['text', 'arrayBuffer', 'bytes']) \
           Blob.prototype[name].call({}).catch(e => log.push(name + ':' + e.name));",
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(
        log(&mut page),
        "bCDEFg,true,67 68,2 65 65533,true,8,[],text:TypeError,arrayBuffer:TypeError,bytes:TypeError"
    );
    // Fehler bei der Umwandlung: erst die Teile, dann `endings`, dann
    // `type`.
    check(
        &mut page,
        &[
            (
                "var order = []; new Blob([{ toString() { order.push('part'); return ''; } }], \
                 { get type() { order.push('type'); return ''; }, \
                   get endings() { order.push('endings'); return 'native'; } }); order.join()",
                "part,endings,type",
            ),
            (
                "try { new Blob([], { endings: 'unix' }); } catch (e) { e.name }",
                "TypeError",
            ),
            ("try { new Blob('abc'); } catch (e) { e.name }", "TypeError"),
            ("try { Blob(); } catch (e) { e.name }", "TypeError"),
            (
                "try { new Blob([new ArrayBuffer(1, { maxByteLength: 2 })]); } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "var buffer = new ArrayBuffer(4); var view = new Uint8Array(buffer); buffer.transfer(); \
                 new Blob([view, buffer, 'x']).size",
                "1",
            ),
            (
                "try { Blob.prototype.slice.call({}); } catch (e) { e.name }",
                "TypeError",
            ),
        ],
    );
    assert!(reports(&page).is_empty());
}

#[test]
fn files_have_names_and_times() {
    let mut page = loaded(PAGE);
    check(
        &mut page,
        &[
            (
                "var f = new File(['x', 'yz'], 'a/b\\ud800.txt', { type: 'TEXT/html', lastModified: 42 }); \
                 [String(f), f instanceof Blob, f.name, f.size, f.type, f.lastModified].join('|')",
                "[object File]|true|a/b\u{fffd}.txt|3|text/html|42",
            ),
            ("new File([], 'n').lastModified === Date.now()", "true"),
            (
                "new File([], 'n', { lastModified: -1.5 }).lastModified",
                "-1",
            ),
            ("File.length + '|' + Blob.length", "2|0"),
            ("try { new File(['x']); } catch (e) { e.name }", "TypeError"),
            (
                "Object.getPrototypeOf(File.prototype) === Blob.prototype && \
                 Object.getPrototypeOf(File) === Blob",
                "true",
            ),
            (
                "var order = []; new File([], 'n', { \
                   get lastModified() { order.push('lastModified'); return 1; }, \
                   get type() { order.push('type'); return ''; }, \
                   get endings() { order.push('endings'); return 'native'; } }); order.join()",
                "endings,type,lastModified",
            ),
        ],
    );
}

#[test]
fn form_data_keeps_entries_in_order() {
    let mut page = loaded(PAGE);
    check(
        &mut page,
        &[
            (
                "var fd = new FormData(); fd.append('a', 1); fd.append('b\\ud800', 'x\\udc00'); \
                 fd.append('a', '2'); JSON.stringify([...fd])",
                "[[\"a\",\"1\"],[\"b\u{fffd}\",\"x\u{fffd}\"],[\"a\",\"2\"]]",
            ),
            (
                "[fd.get('a'), fd.getAll('a').join('+'), fd.get('z'), fd.has('a'), fd.has('z')].join()",
                "1,1+2,,true,false",
            ),
            ("fd.set('a', '3'); [...fd.keys()].join()", "a,b\u{fffd}"),
            (
                "fd.set('c', '4'); fd.delete('b\\ud800'); [...fd.values()].join()",
                "3,4",
            ),
            // Ein Blob wird ein File namens `blob`, ein File bleibt
            // dasselbe, mit Dateinamen kommt ein neues File.
            (
                "var blob = new Blob(['hi'], { type: 'text/plain' }); fd.append('b', blob); \
                 var v = fd.get('b'); [v instanceof File, v.name, v.type, v.size, v === blob].join()",
                "true,blob,text/plain,2,false",
            ),
            (
                "var file = new File(['x'], 'f.txt', { lastModified: 7 }); fd.set('f', file); \
                 fd.get('f') === file",
                "true",
            ),
            (
                "fd.append('g', file, 'g.txt'); var g = fd.get('g'); \
                 [g === file, g.name, g.lastModified, g.size].join()",
                "false,g.txt,7,1",
            ),
            ("fd.append('h', blob, 'h.bin'); fd.get('h').name", "h.bin"),
            // Ein Dateiname *undefined* fehlt.
            (
                "fd.set('u', file, undefined); fd.append('v', blob, undefined); \
                 var r = [fd.get('u') === file, fd.get('v').name].join(); \
                 fd.delete('u'); fd.delete('v'); r",
                "true,blob",
            ),
            (
                "try { fd.append('x', 'y', undefined); } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "try { fd.append('x', 'y', 'z'); } catch (e) { e.name }",
                "TypeError",
            ),
            ("try { fd.append('x'); } catch (e) { e.name }", "TypeError"),
            ("try { fd.get(); } catch (e) { e.name }", "TypeError"),
            (
                "fd.append('x', { toString() { return 'obj'; } }); fd.get('x')",
                "obj",
            ),
            // Iteratoren nach WebIDL.
            (
                "FormData.prototype[Symbol.iterator] === FormData.prototype.entries",
                "true",
            ),
            ("String(fd.entries())", "[object FormData Iterator]"),
            (
                "var keys = fd.keys(); keys.next().value + (fd.delete('a'), keys.next().value)",
                "ab",
            ),
            (
                "var seen = []; fd.forEach(function (v, k, o) { seen.push(k + (o === fd) + this.t); }, { t: '!' }); \
                 seen.join()",
                "ctrue!,btrue!,ftrue!,gtrue!,htrue!,xtrue!",
            ),
            (
                "Object.prototype.toString.call(new FormData())",
                "[object FormData]",
            ),
        ],
    );
}

#[test]
fn form_data_from_a_form_fires_formdata() {
    let mut page = loaded(
        "<!DOCTYPE html><div id=outer><form id=f accept-charset=windows-1252>\
         <input name=a value=1><textarea name=t>x\r\ny</textarea>\
         <input type=hidden name=_charset_><input type=file name=up>\
         <button id=go name=b value=v>Go</button><button type=button id=plain>P</button>\
         </form></div><form id=other><button id=foreign>F</button></form>\
         <script>var log = []; var form = document.getElementById('f');</script>",
    );
    check(
        &mut page,
        &[
            (
                "document.getElementById('outer').addEventListener('formdata', e => { \
                   log.push(e.type, e.bubbles, e.cancelable, e.isTrusted, e instanceof FormDataEvent, \
                     e.formData instanceof FormData, e.target === form); \
                   window.inEvent = e.formData; e.formData.append('extra', 'z\\nq'); }); \
                 var fd = new FormData(form); log.join()",
                "formdata,true,false,true,true,true,true",
            ),
            (
                "JSON.stringify([...fd].map(([k, v]) => [k, typeof v === 'string' ? v : \
                   [v.constructor.name, v.name, v.type, v.size]]))",
                "[[\"a\",\"1\"],[\"t\",\"x\\ny\"],[\"_charset_\",\"UTF-8\"],\
                 [\"up\",[\"File\",\"\",\"application/octet-stream\",0]],[\"extra\",\"z\\nq\"]]",
            ),
            // Eine Kopie der Liste: Was später an `formData` aus dem
            // Ereignis geschieht, ändert das Ergebnis nicht.
            (
                "fd !== inEvent && (inEvent.append('late', 1), !fd.has('late'))",
                "true",
            ),
            (
                "new FormData(form, document.getElementById('go')).get('b')",
                "v",
            ),
            (
                "try { new FormData(form, document.getElementById('plain')); } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "try { new FormData(form, document.getElementById('foreign')); } catch (e) { e.name }",
                "NotFoundError",
            ),
            (
                "try { new FormData(null); } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "try { new FormData(document.body); } catch (e) { e.name }",
                "TypeError",
            ),
            ("[...new FormData(undefined, null)].length", "0"),
            (
                "log = []; form.onformdata = e => { try { new FormData(form); } catch (x) { log.push(x.name); } \
                   form.submit(); log.push('in'); }; new FormData(form); log.join()",
                // Der Handler am Formular kommt vor dem Listener am `div`.
                "InvalidStateError,in,formdata,true,false,true,true,true,true",
            ),
            (
                "try { new FormDataEvent('formdata'); } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "try { new FormDataEvent('x', { formData: null }); } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "var ev = new FormDataEvent('x', { formData: fd, cancelable: true }); \
                 [ev.formData === fd, ev.cancelable, ev.isTrusted].join()",
                "true,true,false",
            ),
        ],
    );
    assert!(reports(&page).is_empty());
}

#[test]
fn submission_reads_the_entries_after_formdata() {
    let mut page = loaded_http(&[
        (
            "a.html",
            "<!DOCTYPE html><meta charset=utf-8><iframe name=f></iframe>\
             <form id=form action=b.html target=f><input name=n value=1></form>\
             <script>var log = []; var form = document.getElementById('form');</script>",
        ),
        ("b.html", "<!DOCTYPE html><title>B</title>"),
    ]);
    eval(
        &mut page,
        "form.addEventListener('formdata', e => { log.push('fd'); e.formData.append('h', 'a b'); \
           e.formData.set('n', '2'); form.submit(); }); form.submit();",
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    check(
        &mut page,
        &[
            ("log.join()", "fd"),
            ("frames.f.location.search", "?n=2&h=a+b"),
        ],
    );
    // Entfernt ein Listener das Formular, navigiert es nicht mehr.
    eval(
        &mut page,
        "form.onformdata = () => form.remove(); form.action = 'b.html?neu'; form.submit();",
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    check(&mut page, &[("frames.f.location.search", "?n=2&h=a+b")]);
    // Dateien aus dem Ereignis gehen mit ihren Bytes in den Körper; der
    // erste Listener ist noch da.
    eval(
        &mut page,
        "form.onformdata = e => e.formData.append('up', new File(['x\\r\\ny'], 'a\"b.txt', \
           { type: 'text/plain' })); \
         form.method = 'post'; form.enctype = 'multipart/form-data'; form.target = '_self'; \
         form.action = 'c.html'; document.body.append(form); form.submit();",
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    let boundary = "----MeinBrowserFormBoundary0000000000000000";
    assert_eq!(
        page.requested_body(),
        Some(RequestBody {
            content_type: format!("multipart/form-data; boundary={boundary}"),
            bytes: format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"n\"\r\n\r\n2\r\n\
                 --{boundary}\r\nContent-Disposition: form-data; name=\"h\"\r\n\r\na b\r\n\
                 --{boundary}\r\nContent-Disposition: form-data; name=\"up\"; filename=\"a%22b.txt\"\r\n\
                 Content-Type: text/plain\r\n\r\nx\r\ny\r\n--{boundary}--\r\n"
            )
            .into_bytes(),
        })
    );
    assert_eq!(
        reports(&page),
        [report(
            ReportKind::Unsupported,
            "Navigation des obersten Fensters mit POST (lädt der Einbetter): http://x.test/c.html"
        )]
    );
}

#[test]
fn files_in_submissions_have_a_memory_limit() {
    let mut page = loaded_http(&[(
        "a.html",
        "<!DOCTYPE html><meta charset=utf-8>\
         <form id=form method=post enctype=multipart/form-data action=b.html></form>\
         <script>var form = document.getElementById('form'); \
         var big = new File([new Uint8Array(1 << 20)], 'big');</script>",
    )]);
    // 63 Kopien derselben Datei passen in 64 MiB, 65 nicht.
    assert_eq!(
        eval(
            &mut page,
            "form.onformdata = e => { for (var i = 0; i < 63; i++) e.formData.append('f', big); }; \
             form.submit();"
        ),
        "undefined"
    );
    assert_eq!(
        eval(
            &mut page,
            "form.onformdata = e => { for (var i = 0; i < 65; i++) e.formData.append('f', big); }; \
             form.submit();"
        ),
        "Abrupt(OutOfMemory)"
    );
    // Mit GET zählen nur die Namen der Dateien.
    assert_eq!(
        eval(&mut page, "form.method = 'get'; form.submit();"),
        "undefined"
    );
}
