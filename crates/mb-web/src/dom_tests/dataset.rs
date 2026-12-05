//! `dataset` und `DOMStringMap` (Schritt 19b).

use super::{ReportKind, Scripting, VIRTUAL, check, load_files, loaded, log, report, reports};

#[test]
fn dataset_reads_data_attributes() {
    let mut page = loaded(
        "<!DOCTYPE html><div id=d data-foo=1 data-foo-bar=2 data--x=3 data-a--b=4 \
         data-no-1=5 data-=6 title=t>x</div>\
         <script>var d = document.getElementById('d'); var ds = d.dataset;</script>",
    );
    check(
        &mut page,
        &[
            (
                "Object.prototype.toString.call(ds)",
                "[object DOMStringMap]",
            ),
            (
                "ds === d.dataset && Object.getPrototypeOf(ds) === DOMStringMap.prototype",
                "true",
            ),
            ("Object.keys(ds).join()", "foo,fooBar,X,a-B,no-1,"),
            (
                "ds.foo + ds.fooBar + ds.X + ds['a-B'] + ds['no-1'] + ds['']",
                "123456",
            ),
            (
                "ds['foo-bar'] === undefined && ds.title === undefined",
                "true",
            ),
            ("'fooBar' in ds && !('foo-bar' in ds)", "true"),
            (
                "var keys = []; for (var k in ds) keys.push(k); keys.join()",
                "foo,fooBar,X,a-B,no-1,",
            ),
            (
                "JSON.stringify(Object.getOwnPropertyDescriptor(ds, 'foo'))",
                "{\"value\":\"1\",\"writable\":true,\"enumerable\":true,\"configurable\":true}",
            ),
            // Attribute mit großen Buchstaben oder Namensraum gehören nicht dazu.
            (
                "d.setAttributeNS(null, 'data-Up', 'u'); \
              d.setAttributeNS('urn:x', 'data-ns', 'n'); Object.keys(ds).length",
                "6",
            ),
            ("d.setAttribute('data-late', 'l'); ds.late", "l"),
            (
                "try { new DOMStringMap(); 'nein' } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "'dataset' in document.createElementNS('http://www.w3.org/2000/svg', 'svg')",
                "false",
            ),
        ],
    );
}

#[test]
fn dataset_writes_and_deletes_attributes() {
    let mut page = loaded(
        "<!DOCTYPE html><div id=d data-a=1></div>\
         <script>var d = document.getElementById('d'); var ds = d.dataset;\
         function name(f) { try { f(); return 'nein' } catch (e) { return e.name } }</script>",
    );
    check(
        &mut page,
        &[
            ("ds.fooBar = 'x'; d.getAttribute('data-foo-bar')", "x"),
            ("ds.Up = 7; d.getAttribute('data--up')", "7"),
            ("ds[3] = null; d.getAttribute('data-3')", "null"),
            (
                "ds.a = { toString() { return 'neu' } }; d.getAttribute('data-a')",
                "neu",
            ),
            ("name(() => { ds['foo-bar'] = 1 })", "SyntaxError"),
            ("name(() => { ds['a b'] = 1 })", "InvalidCharacterError"),
            ("name(() => { 'use strict'; ds['-x'] = 1 })", "SyntaxError"),
            ("ds['x-'] = 1; ds['x-']", "1"),
            (
                "Object.defineProperty(ds, 'viaDefine', { value: 'v' }); d.getAttribute('data-via-define')",
                "v",
            ),
            (
                "name(() => Object.defineProperty(ds, 'acc', { get() { return 1 } }))",
                "TypeError",
            ),
            (
                "delete ds.fooBar + ',' + d.hasAttribute('data-foo-bar')",
                "true,false",
            ),
            ("delete ds.nichts", "true"),
            ("delete ds['foo-bar']", "true"),
            // [LegacyOverrideBuiltIns]: Attribute verdecken Eigenschaften des Prototyps.
            (
                "ds.toString = 'z'; d.getAttribute('data-to-string') + typeof ds.toString",
                "zstring",
            ),
            ("delete ds.toString; typeof ds.toString", "function"),
            ("DOMStringMap.prototype.geerbt = 'p'; ds.geerbt", "p"),
            (
                "ds.geerbt = 'q'; d.getAttribute('data-geerbt') + ds.geerbt",
                "qq",
            ),
            // Die Umwandlung kommt vor der Prüfung des Namens.
            (
                "var log = []; name(() => { ds['a-b'] = { toString() { log.push('t'); return '' } } }) \
              + log.join()",
                "SyntaxErrort",
            ),
        ],
    );
}

#[test]
fn dataset_costs_work_for_many_attributes() {
    let small = Scripting {
        task_steps: 300_000,
        ..VIRTUAL
    };
    let mut page = load_files(
        &[(
            "a.html",
            b"<!DOCTYPE html><div id=d></div><script>var log = [];\
              var d = document.getElementById('d');\
              for (var i = 0; i < 50; i++) d.setAttribute('data-' + i + 'x'.repeat(10000), '');\
              log.push('da');\
              </script>\
              <script>for (var i = 0; i < 10000; i++) Object.keys(d.dataset); log.push('nie');</script>\
              <script>var ds = d.dataset; for (var i = 0; i < 10000; i++) for (var k in ds);</script>",
        )],
        small,
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "da");
    let exhausted = report(ReportKind::Exhausted, "Arbeitsschritte der Task verbraucht");
    assert_eq!(reports(&page), [exhausted.clone(), exhausted]);
}
