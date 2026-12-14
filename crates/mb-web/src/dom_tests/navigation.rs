//! Navigation (Schritt 20d-1): `location` in Frames, Links mit `target`,
//! `javascript:`-URLs, `beforeunload`, `pagehide`, `unload` und
//! `pageshow`, der *unload counter* und `History`.

use std::collections::BTreeMap;

use mb_url::Url;

use super::{VIRTUAL, check, eval, load_files, loaded, log, report, reports};
use crate::{PAGE_BYTES, Page, ReportKind};

/// Eine Seite aus `a.html` unter `http://x.test/` mit den Dateien
/// `files` daneben, nachdem alle Tasks liefen.
fn loaded_http(files: &[(&str, &str)]) -> Page {
    let files: BTreeMap<String, Vec<u8>> = files
        .iter()
        .map(|(name, text)| (format!("http://x.test/{name}"), text.as_bytes().to_vec()))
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

/// Wie [`load_files`], und alle Tasks laufen.
fn loaded_files(files: &[(&str, &str)]) -> Page {
    let files: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(name, text)| (*name, text.as_bytes()))
        .collect();
    let mut page = load_files(&files, VIRTUAL);
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    page
}

/// Ein Frame, der jedes Ereignis um das Entladen und Zeigen seines
/// Dokuments in `parent.log` schreibt.
const REPORTER: &str = "<!DOCTYPE html><title>B</title><script>\
     for (let type of ['beforeunload', 'pagehide', 'unload', 'pageshow'])\
       addEventListener(type, e => parent.log.push(document.title + ' ' + type + ' ' +\
         e.constructor.name + ' ' + (e.target === document) + ' ' + e.cancelable));\
     </script>";

#[test]
fn location_navigates_a_frame_and_unloads_the_old_document() {
    let mut page = loaded_files(&[
        (
            "a.html",
            "<!DOCTYPE html><body><script>var log = [];</script>\
             <iframe src=b.html onload=\"log.push('iframe load ' + this.contentDocument.title)\"></iframe>",
        ),
        ("b.html", REPORTER),
        ("c.html", "<!DOCTYPE html><title>C</title><p>c"),
    ]);
    assert_eq!(
        log(&mut page),
        "B pageshow PageTransitionEvent true true,iframe load B"
    );
    // `beforeunload` kommt sofort, `pagehide` und `unload` erst, wenn das
    // neue Dokument da ist, und bevor es das alte ersetzt.
    eval(
        &mut page,
        "log = []; var f = document.querySelector('iframe'), w = f.contentWindow, old = w.document;\
         var length = history.length; w.location.href = 'c.html'; log.push('set');",
    );
    assert_eq!(
        log(&mut page),
        "B beforeunload BeforeUnloadEvent false true,set"
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    check(
        &mut page,
        &[
            (
                "log.join()",
                "B beforeunload BeforeUnloadEvent false true,set,\
                 B pagehide PageTransitionEvent true true,B unload Event true false,iframe load C",
            ),
            (
                "[f.contentWindow === w, w.document.title, old.defaultView].join()",
                "true,C,",
            ),
            // Das Dokument war fertig geladen: ein neuer Eintrag.
            ("history.length - length", "1"),
        ],
    );
    assert!(reports(&page).is_empty());
}

#[test]
fn replace_and_reload_keep_the_history_length() {
    let mut page = loaded_files(&[
        (
            "a.html",
            "<!DOCTYPE html><body><script>var log = [];</script>\
             <iframe src=b.html onload=\"log.push(this.contentDocument.title)\"></iframe>",
        ),
        ("b.html", "<!DOCTYPE html><title>B</title>"),
        ("c.html", "<!DOCTYPE html><title>C</title>"),
    ]);
    eval(
        &mut page,
        "var f = document.querySelector('iframe'), w = f.contentWindow;\
         var length = history.length; w.location.replace('c.html');",
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    eval(&mut page, "w.marker = 1; w.location.reload();");
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    // Dieselbe URL von derselben Herkunft ersetzt den Eintrag auch.
    eval(&mut page, "w.location.href = w.location.href;");
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    check(
        &mut page,
        &[
            ("log.join()", "B,C,C,C"),
            (
                "[history.length - length, typeof w.marker].join()",
                "0,undefined",
            ),
        ],
    );
    // Ein Fragment desselben Dokuments fügt einen Eintrag hinzu.
    eval(&mut page, "w.location.hash = 'x';");
    assert_eq!(eval(&mut page, "history.length - length"), "1");
    // `about:blank` holt nichts und ist leer.
    eval(&mut page, "w.location = 'about:blank';");
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    check(
        &mut page,
        &[(
            "[log.at(-1), w.document.URL, w.document.body.childNodes.length].join()",
            ",about:blank,0",
        )],
    );
    assert!(reports(&page).is_empty());
}

#[test]
fn links_navigate_the_frame_they_target() {
    let mut page = loaded_files(&[
        (
            "a.html",
            "<!DOCTYPE html><body><script>var log = [];</script>\
             <iframe name=f src=b.html onload=\"log.push(this.contentDocument.title)\"></iframe>\
             <a id=self href=c.html target=_self></a><a id=named href=c.html target=f></a>\
             <a id=top href=d.html target=_top></a><a id=blank href=d.html target=_blank></a>\
             <a id=unknown href=d.html target=nirgends></a>\
             <a id=dangling href=c.html target=\"f\n<\"></a>",
        ),
        (
            "b.html",
            "<!DOCTYPE html><title>B</title><base target=_parent>\
             <a id=up href=e.html></a><a id=here href=c.html target=_self></a>",
        ),
        ("c.html", "<!DOCTYPE html><title>C</title>"),
    ]);
    // Ein Name eines Frames.
    eval(&mut page, "document.getElementById('named').click()");
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    // `_self` im Frame, dann `<base target=_parent>` zum obersten Fenster.
    eval(
        &mut page,
        "var f = document.querySelector('iframe'); f.src = 'b.html';",
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    eval(
        &mut page,
        "f.contentDocument.getElementById('here').click()",
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "B,C,B,C");
    eval(&mut page, "f.src = 'b.html';");
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    eval(&mut page, "f.contentDocument.getElementById('up').click()");
    assert_eq!(
        page.requested_navigation().map(|url| url.href()),
        Some("file:///t/e.html".to_owned())
    );
    // Ein `area` außerhalb des Dokuments navigiert nicht.
    eval(
        &mut page,
        "var area = document.createElement('area'); area.href = 'd.html'; area.click();",
    );
    for id in ["top", "blank", "unknown", "dangling"] {
        eval(
            &mut page,
            &format!("document.getElementById('{id}').click()"),
        );
    }
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(
        reports(&page),
        [
            report(
                ReportKind::Unsupported,
                "Navigation des obersten Fensters (lädt der Einbetter): file:///t/e.html"
            ),
            report(
                ReportKind::Unsupported,
                "Navigation des obersten Fensters (lädt der Einbetter): file:///t/d.html"
            ),
            report(
                ReportKind::Unsupported,
                "Navigation in ein neues Fenster: file:///t/d.html"
            ),
            report(
                ReportKind::Unsupported,
                "Navigation in ein neues Fenster: file:///t/d.html"
            ),
            // Tabulator oder Zeilenumbruch mit `<` im Namen gibt `_blank`.
            report(
                ReportKind::Unsupported,
                "Navigation in ein neues Fenster: file:///t/c.html"
            ),
        ]
    );
}

#[test]
fn javascript_urls_run_in_the_frame_and_may_give_a_document() {
    let mut page = loaded(
        "<!DOCTYPE html><body><script>var log = []; var marker = 'oben';</script>\
         <iframe id=a src=\"javascript:'<title>J</title>' + parent.marker\"\
           onload=\"log.push('a ' + this.contentDocument.title + ' ' + this.contentDocument.URL)\"></iframe>\
         <iframe id=b src=\"javascript:parent.log.push('b läuft'); 5\"\
           onload=\"log.push('b load')\"></iframe>",
    );
    check(
        &mut page,
        &[
            ("log.join()", "b läuft,b load,a J about:blank"),
            (
                "document.getElementById('a').contentDocument.body.textContent",
                "oben",
            ),
        ],
    );
    // Über `location` und einen Link; ohne String bleibt das Dokument.
    eval(
        &mut page,
        "log = []; var w = document.getElementById('a').contentWindow, d = w.document;\
         w.location.href = 'javascript:void (parent.log.push(typeof marker))';",
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    eval(
        &mut page,
        "var l = d.createElement('a'); l.href = \"javascript:'<title>K</title>'\";\
         d.body.append(l); l.click();",
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    check(
        &mut page,
        &[
            ("log.join()", "undefined,a K about:blank"),
            ("w.document !== d && w.document.title", "K"),
        ],
    );
    assert!(reports(&page).is_empty());
}

#[test]
fn navigation_and_open_wait_while_unloading() {
    let mut page = loaded_files(&[
        (
            "a.html",
            "<!DOCTYPE html><body><script>var log = [];</script>\
             <iframe src=b.html onload=\"log.push(this.contentDocument.title)\"></iframe>",
        ),
        (
            "b.html",
            "<!DOCTYPE html><title>B</title><script>\
             onbeforeunload = () => { location.href = 'd.html'; };\
             onunload = () => { document.open(); document.write('<title>X</title>');\
               parent.log.push(document.title); };</script>",
        ),
        ("c.html", "<!DOCTYPE html><title>C</title>"),
        ("d.html", "<!DOCTYPE html><title>D</title>"),
    ]);
    eval(
        &mut page,
        "document.querySelector('iframe').contentWindow.location = 'c.html';",
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    // `beforeunload` navigiert nicht, `open` und `write` tun in `unload`
    // nichts.
    assert_eq!(log(&mut page), "B,B,C");
}

#[test]
fn onbeforeunload_cancels_with_its_return_value() {
    let mut page = loaded_files(&[
        (
            "a.html",
            "<!DOCTYPE html><body><script>var log = [];</script><iframe src=b.html></iframe>",
        ),
        (
            "b.html",
            "<!DOCTYPE html><script>var values = ['', 'nein', null, undefined, false];\
             onbeforeunload = () => values.shift();\
             addEventListener('beforeunload', e => parent.log.push(e.defaultPrevented + ' ' +\
               JSON.stringify(e.returnValue)));</script>",
        ),
    ]);
    // Ein String bricht ab und wird `returnValue`, *null* und *undefined*
    // nicht; *false* wird zum String „false“.
    for _ in 0..5 {
        eval(
            &mut page,
            "var w = frames[0], e = w.document.createEvent('BeforeUnloadEvent');\
             e.initEvent('beforeunload', false, true); w.dispatchEvent(e);",
        );
    }
    check(
        &mut page,
        &[(
            "log.join()",
            "true \"\",true \"nein\",false \"\",false \"\",true \"false\"",
        )],
    );
    // An einem anderen Ereignis bricht *false* aus `onbeforeunload` nicht ab.
    let mut page = loaded(
        "<!DOCTYPE html><script>onbeforeunload = () => false;\
         var e = new CustomEvent('beforeunload', { cancelable: true });\
         var result = dispatchEvent(e);</script>",
    );
    assert_eq!(
        eval(&mut page, "[result, e.defaultPrevented].join()"),
        "true,false"
    );
}

#[test]
fn page_transition_events_can_be_constructed() {
    let mut page = loaded("<!DOCTYPE html><script>var log = [];</script>");
    check(
        &mut page,
        &[
            (
                "var e = new PageTransitionEvent('pageshow', { persisted: 1, bubbles: true });\
                 [e.type, e.persisted, e.bubbles, e.isTrusted, e instanceof Event].join()",
                "pageshow,true,true,false,true",
            ),
            ("new PageTransitionEvent('x').persisted", "false"),
            (
                "try { document.createEvent('PageTransitionEvent') } catch (e) { e.name }",
                "NotSupportedError",
            ),
            (
                "try { new BeforeUnloadEvent('beforeunload') } catch (e) { e.name }",
                "TypeError",
            ),
        ],
    );
}

#[test]
fn history_pushes_and_replaces_state_and_url() {
    let mut page = loaded_http(&[(
        "a.html",
        "<!DOCTYPE html><script>var log = []; onhashchange = () => log.push('hashchange');\
         function name(f) { try { f(); return 'nein' } catch (e) { return e.name } }</script>",
    )]);
    check(
        &mut page,
        &[
            (
                "[history.length, history.state, history.scrollRestoration, history === history,\
                 history instanceof History, Object.getPrototypeOf(history) === History.prototype].join()",
                "1,,auto,true,true,true",
            ),
            (
                "var data = { a: [1], d: new Date(3) }; history.pushState(data, '', 'b/c?x#y');\
                 [history.length, location.href, document.baseURI, history.state !== data,\
                  history.state.a[0], history.state.d.getTime(), history.state === history.state].join()",
                "2,http://x.test/b/c?x#y,http://x.test/b/c?x#y,true,1,3,true",
            ),
            (
                "history.replaceState(null, '', '#z'); history.replaceState(7, '');\
                 [history.length, location.href, history.state].join()",
                "2,http://x.test/b/c?x#z,7",
            ),
            (
                "[name(() => history.pushState(1, '', 'http://y.test/')),\
                  name(() => history.pushState(Symbol(), '')),\
                  name(() => history.pushState(1, '', 'http://[')),\
                  name(() => history.pushState(1)), history.length, history.state].join()",
                "SecurityError,DataCloneError,SecurityError,TypeError,2,7",
            ),
            (
                "history.scrollRestoration = 'manual'; var a = history.scrollRestoration;\
                 history.scrollRestoration = 'Auto'; [a, history.scrollRestoration].join()",
                "manual,manual",
            ),
            // Voraus gibt es nie einen Eintrag.
            (
                "history.forward(); history.go(1); location.href",
                "http://x.test/b/c?x#z",
            ),
        ],
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "");
    eval(&mut page, "history.back()");
    assert_eq!(
        reports(&page),
        [report(
            ReportKind::Unsupported,
            "Rückkehr im Verlauf um -1 Einträge"
        )]
    );
    // Ein Sprung zu einem Fragment legt einen Eintrag ohne Zustand an, auch
    // wenn er den aktuellen ersetzt.
    check(
        &mut page,
        &[(
            "history.pushState({ a: 1 }, '', '#a'); location.hash = 'b'; var s = history.state;\
             history.replaceState(2, ''); location.replace('#c');\
             [String(s), String(history.state), history.length, location.hash].join()",
            "null,null,4,#c",
        )],
    );
}

#[test]
fn javascript_documents_keep_the_about_base_url() {
    let mut page = loaded_http(&[(
        "a.html",
        "<!DOCTYPE html><iframe id=s srcdoc=\"<p>s\"></iframe>",
    )]);
    eval(
        &mut page,
        "var w = document.getElementById('s').contentWindow;\
         w.location.href = \"javascript:'<title>J</title><a href=b.html>b</a>'\";",
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    check(
        &mut page,
        &[(
            "var d = w.document; [d.title, d.URL, d.baseURI, d.links[0].href].join()",
            "J,about:srcdoc,http://x.test/a.html,http://x.test/b.html",
        )],
    );
    assert!(reports(&page).is_empty());
}

#[test]
fn history_belongs_to_the_document_of_its_frame() {
    let mut page = loaded_files(&[
        (
            "a.html",
            "<!DOCTYPE html><body><script>var log = [];\
             function name(f) { try { f(); return 'nein' } catch (e) { return e.name } }\
             var f = document.createElement('iframe'); document.body.append(f);\
             var w = f.contentWindow, h = w.history; h.pushState(1, '');</script>",
        ),
        ("b.html", "<!DOCTYPE html><title>B</title>"),
    ]);
    check(
        &mut page,
        &[
            // Das erste `about:blank` ersetzt den Eintrag. Seine URLs lösen
            // gegen die Basis-URL des Elternfensters auf und haben so ein
            // anderes Schema.
            (
                "[h.length, h.state, w.location.href, h !== history, h instanceof w.History,\
                 name(() => h.pushState(2, '', '#a')), h.state].join()",
                "1,1,about:blank,true,true,SecurityError,1",
            ),
            // In `file:` darf sich nur Anfrage und Fragment ändern.
            (
                "history.pushState(null, '', '?q'); [name(() => history.pushState(null, '', 'b.html')),\
                 location.href, history.length].join()",
                "SecurityError,file:///t/a.html?q,2",
            ),
        ],
    );
    eval(&mut page, "f.src = 'b.html';");
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    check(
        &mut page,
        &[
            (
                "[w.history !== h, w.history.state, history.length].join()",
                "true,,2",
            ),
            (
                "[name(() => h.length), name(() => h.state), name(() => h.pushState(1, ''))].join()",
                "SecurityError,SecurityError,SecurityError",
            ),
        ],
    );
}
