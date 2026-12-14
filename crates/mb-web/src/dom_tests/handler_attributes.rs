//! Ereignishandler als Inhaltsattribute wie `<p onclick="…">` (Schritt
//! 18b).

use super::{check, eval, load, loaded, log, report, reports};
use crate::ReportKind;

#[test]
fn attributes_compile_late_with_element_form_and_document_in_scope() {
    let mut page = loaded(
        "<form id=f><input id=i onclick=\"log.push(typeof event, this.id, fromForm, typeof \
         getElementById)\"><div id=d onclick=\"log.push(fromForm)\"></div></form>\
         <input id=o form=f onclick=\"log.push(fromForm)\">\
         <a id=a onclick=\"return false\">\
         <script>var log = []; var fromForm = 'global';</script>",
    );
    check(
        &mut page,
        &[
            (
                "document.getElementById('i').onclick.toString()",
                "function onclick(event) {\nlog.push(typeof event, this.id, fromForm, typeof \
                 getElementById)\n}",
            ),
            (
                "var i = document.getElementById('i'); \
                 i.onclick === i.onclick && i.onclick.name === 'onclick'",
                "true",
            ),
            (
                "document.getElementById('f').fromForm = 'Formular'; \
                 for (var id of ['i', 'd', 'o']) \
                   document.getElementById(id).dispatchEvent(new Event('click')); \
                 log.join()",
                "object,i,Formular,function,global,Formular",
            ),
            (
                "document.getElementById('a').dispatchEvent(new Event('click', \
                 { cancelable: true }))",
                "false",
            ),
        ],
    );
    assert_eq!(reports(&page), []);
}

#[test]
fn scripts_set_change_and_remove_handler_attributes() {
    let mut page = loaded("<script>var log = []</script>");
    check(
        &mut page,
        &[
            (
                "var d = document.createElement('div'); \
                 d.addEventListener('click', () => log.push(1)); \
                 d.setAttribute('onclick', 'log.push(2)'); \
                 d.addEventListener('click', () => log.push(3)); \
                 d.dispatchEvent(new Event('click')); log.join()",
                "1,2,3",
            ),
            (
                "log = []; d.setAttribute('onclick', 'log.push(\"2b\")'); \
                 d.dispatchEvent(new Event('click')); log.join()",
                "1,2b,3",
            ),
            (
                "log = []; d.onclick = () => log.push('idl'); \
                 d.dispatchEvent(new Event('click')); log.join()",
                "1,idl,3",
            ),
            (
                "log = []; d.removeAttribute('onclick'); \
                 d.dispatchEvent(new Event('click')); [d.onclick, log.join()].join()",
                ",1,3",
            ),
            (
                "d.toggleAttribute('onclick'); d.onclick.toString()",
                "function onclick(event) {\n\n}",
            ),
            (
                "d.setAttributeNS('urn:x', 'onkeyup', 'x'); \
                 d.setAttribute('onkeyup2', 'x'); [d.onkeyup].join()",
                "",
            ),
            (
                "var c = document.createElement('p'); c.setAttribute('onclick', 'log.push(\"c\")'); \
                 log = []; c.cloneNode().dispatchEvent(new Event('click')); log.join()",
                "c",
            ),
            (
                "var w = document.createElement('div'); w.setAttribute('onclick', 'log.push(\"w\")'); \
                 w.id = 'w'; document.body.append(w); \
                 log = []; document.getElementById('w').click; \
                 document.getElementById('w').dispatchEvent(new Event('click')); log.join()",
                "w",
            ),
        ],
    );
    assert_eq!(reports(&page), []);
}

#[test]
fn invalid_bodies_report_once_and_keep_their_place() {
    let mut page = loaded(
        "<script>var log = []; window.onerror = (m, source, line, column, error) => \
         (log.push(source === document.URL, typeof line, typeof column, error.name), true) \
         </script>",
    );
    check(
        &mut page,
        &[
            (
                "var d = document.createElement('div'); \
                 d.addEventListener('click', () => log.push('a')); \
                 d.setAttribute('onclick', '}'); \
                 d.addEventListener('click', () => log.push('c')); \
                 d.dispatchEvent(new Event('click')); log.join()",
                "a,true,number,number,SyntaxError,c",
            ),
            ("log = []; [d.onclick, d.onclick, log.length].join()", ",,0"),
            (
                "d.setAttribute('onclick', 'window.open('); \
                 [d.onclick, d.onclick, log.length].join()",
                ",,4",
            ),
            (
                "log = []; d.onclick = () => log.push('b'); \
                 d.dispatchEvent(new Event('click')); log.join()",
                "a,b,c",
            ),
        ],
    );
    assert_eq!(reports(&page), []);
}

#[test]
fn body_attributes_belong_to_the_window() {
    let mut page = loaded(
        "<script>var log = []; addEventListener('load', () => log.push('vorher'))</script>\
         <body onload=\"log.push('load', typeof event, this === window, typeof getElementById)\" \
         onclick=\"log.push('click')\">",
    );
    check(
        &mut page,
        &[
            ("log.join()", "vorher,load,object,true,undefined"),
            (
                "window.onload.toString()",
                "function onload(event) {\nlog.push('load', typeof event, this === window, \
                 typeof getElementById)\n}",
            ),
            (
                "[window.onclick === null, typeof document.body.onclick].join()",
                "true,function",
            ),
            (
                "document.body.setAttribute('onerror', 'return 1'); window.onerror.toString()",
                "function onerror(event, source, lineno, colno, error) {\nreturn 1\n}",
            ),
            (
                "var b = document.createElement('body'); b.setAttribute('onhashchange', 'x'); \
                 [document.body.onhashchange === window.onhashchange, \
                  typeof window.onhashchange].join()",
                "true,function",
            ),
            (
                "window.onload = null; document.body.removeAttribute('onload'); \
                 [window.onload, document.body.getAttribute('onload')].join()",
                ",",
            ),
        ],
    );
    assert_eq!(reports(&page), []);
}

#[test]
fn body_onload_runs_without_any_script() {
    let mut page = loaded("<body onload=\"window.done = document.readyState\">");
    assert_eq!(eval(&mut page, "done"), "complete");
    assert_eq!(reports(&page), []);
}

#[test]
fn the_parser_adds_handlers_to_html_and_body() {
    let mut page = loaded(
        "<body><script>var log = []; document.body; document.documentElement</script>\
         <body onclick=\"log.push('body')\" onpageshow=\"log.push('pageshow')\">\
         <html onclick=\"log.push('html')\">\
         <script>document.write('<p id=w onclick=\"log.push(1)\">')</script>",
    );
    check(
        &mut page,
        &[
            (
                "document.getElementById('w').dispatchEvent(new Event('click', { bubbles: true })); \
                 log.join()",
                "pageshow,1,body,html",
            ),
            ("typeof window.onpageshow", "function"),
        ],
    );
    assert_eq!(reports(&page), []);
}

#[test]
fn a_body_onerror_that_does_not_compile_reports_both_errors() {
    let mut page = load(
        "<script>var log = []; window.onerror = () => log.push('alt')</script>\
         <body onerror=\"{\"><script>throw new Error('x')</script>\
         <script>log.push(window.onerror)</script>",
    );
    assert_eq!(log(&mut page), "");
    let reports = reports(&page);
    assert_eq!(reports.len(), 2, "{reports:?}");
    assert_eq!(reports[1], report(ReportKind::Exception, "Error: x"));
    assert_eq!(reports[0].kind, ReportKind::Exception);
    assert!(reports[0].message.starts_with("SyntaxError"), "{reports:?}");
}

#[test]
fn document_open_forgets_parsed_handlers() {
    let mut page = load(
        "<body onload=\"log.push('alt')\"><script>var log = []; \
         addEventListener('load', () => setTimeout(() => { document.open(); \
         document.write('<body onload=\"log.push(1)\">'); document.close(); }))</script>",
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "alt,1");
    assert_eq!(reports(&page), []);
}

#[test]
fn document_open_also_erases_handlers_of_elements_without_wrapper() {
    let mut page = load(
        "<body onload=\"log.push('alt')\"><div id=p><span onclick=\"log.push('span')\"></span></div>\
         <script>var log = []; var h = document.documentElement, p = document.getElementById('p'); \
         addEventListener('load', () => setTimeout(() => { document.open(); document.close(); \
         var s = p.firstChild; s.dispatchEvent(new Event('click')); \
         log.push(String(s.onclick), h.lastChild.localName, String(window.onload)); \
         s.setAttribute('onkeyup', 'x'); log.push(typeof s.onkeyup, String(s.onclick)); \
         }))</script>",
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "alt,null,body,null,function,null");
    assert_eq!(reports(&page), []);
}
