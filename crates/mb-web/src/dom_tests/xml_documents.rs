//! XML-Dokumente (Schritt 21d): Dateien mit einer XML-Endung in Frames und
//! als Seite liest der XML-Parser, und Skripte in XHTML laufen, wenn er sie
//! zu Ende gelesen hat.

use std::collections::BTreeMap;

use mb_url::Url;

use super::{VIRTUAL, check, load_files, log, reports};
use crate::{PAGE_BYTES, Page};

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

/// Eine Seite aus `a.xhtml` unter `file:///t/` mit den Dateien `files`
/// daneben, nachdem alle Tasks liefen.
fn loaded_xhtml(files: &[(&str, &str)]) -> Page {
    let files: BTreeMap<String, Vec<u8>> = files
        .iter()
        .map(|(name, text)| (format!("file:///t/{name}"), text.as_bytes().to_vec()))
        .collect();
    let url = Url::parse("file:///t/a.xhtml", None).expect("URL");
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

/// Was ein Frame über sein Dokument sagt.
const DESCRIBE: &str = "function describe(d) { return [d.contentType, d.compatMode,\
     d.characterSet, d.documentElement && d.documentElement.namespaceURI,\
     d.createElement('x').namespaceURI, d instanceof XMLDocument].join(' '); }";

#[test]
fn xml_files_in_frames_become_xml_documents() {
    let mut page = loaded_files(&[
        (
            "a.html",
            &format!(
                "<!DOCTYPE html><script>var log = []; {DESCRIBE}</script>\
                 <iframe src=b.xhtml></iframe><iframe src=c.xml></iframe>\
                 <iframe src=d.svg></iframe><iframe src=e.html></iframe>"
            ),
        ),
        (
            "b.xhtml",
            "<?xml version='1.0' encoding='windows-1252'?>\
             <html xmlns='http://www.w3.org/1999/xhtml'><body><p>\u{e4}</p></body></html>",
        ),
        ("c.xml", "<r><x/></r>"),
        (
            "d.svg",
            "<svg xmlns='http://www.w3.org/2000/svg'><script>parent.log.push('svg')</script></svg>",
        ),
        ("e.html", "<p>html"),
    ]);
    check(
        &mut page,
        &[
            (
                "describe(frames[0].document)",
                "application/xhtml+xml CSS1Compat windows-1252 http://www.w3.org/1999/xhtml \
                 http://www.w3.org/1999/xhtml false",
            ),
            (
                "describe(frames[1].document)",
                "application/xml CSS1Compat UTF-8   false",
            ),
            (
                "describe(frames[2].document)",
                "image/svg+xml CSS1Compat UTF-8 http://www.w3.org/2000/svg  false",
            ),
            (
                "describe(frames[3].document)",
                "text/html BackCompat UTF-8 http://www.w3.org/1999/xhtml \
                 http://www.w3.org/1999/xhtml false",
            ),
            // Der Text ist nach der Deklaration dekodiert: die Bytes von „ä“
            // in UTF-8 als windows-1252.
            (
                "frames[0].document.querySelector('p').textContent",
                "\u{c3}\u{a4}",
            ),
            // SVG-Skripte laufen noch nicht.
            ("log.join()", ""),
        ],
    );
    assert!(reports(&page).is_empty());
}

#[test]
fn scripts_in_xhtml_frames_run_as_the_parser_reaches_them() {
    let mut page = loaded_files(&[
        (
            "a.html",
            "<!DOCTYPE html><script>var log = [];</script>\
             <iframe src=b.xhtml onload=\"log.push('iframe load')\"></iframe>",
        ),
        (
            "b.xhtml",
            "<html xmlns='http://www.w3.org/1999/xhtml'><head>\
             <script src='defer.js' defer='defer'/>\
             <script>var log = parent.log;\
               log.push('inline ' + document.querySelectorAll('*').length);\
               try { document.write('x'); } catch (e) { log.push('write ' + e.name); }\
               try { document.open(); } catch (e) { log.push('open ' + e.name); }\
               document.addEventListener('DOMContentLoaded', () => log.push('DOMContentLoaded'));\
               addEventListener('load', () => log.push('load'));\
             </script>\
             <script src='blocking.js'/>\
             <script><![CDATA[log.push('after ' + document.currentScript.previousSibling.localName\
               + ' ' + document.readyState + ' ' + (1 < 2));]]></script>\
             </head><body><iframe/><script>log.push('frames ' + frames.length)</script>\
             <script async='async' src='async.js'></script></body></html>",
        ),
        ("defer.js", "log.push('defer ' + document.readyState);"),
        ("blocking.js", "log.push('blocking ' + document.body);"),
        ("async.js", "log.push('async');"),
    ]);
    assert_eq!(
        log(&mut page),
        "inline 4,write InvalidStateError,open InvalidStateError,blocking null,\
         after script loading true,frames 1,defer interactive,async,DOMContentLoaded,\
         load,iframe load"
    );
    assert!(reports(&page).is_empty());
}

#[test]
fn an_xhtml_page_runs_its_scripts() {
    let mut page = loaded_xhtml(&[
        (
            "a.xhtml",
            "<html xmlns='http://www.w3.org/1999/xhtml'><body>\
             <script>var log = [document.contentType, document.createElement('p').namespaceURI];</script>\
             <script src='s.js'/>\
             <p id='p'/><script>log.push(document.getElementById('p').localName)</script>\
             </body></html>",
        ),
        ("s.js", "log.push('s ' + document.getElementById('p'));"),
    ]);
    assert_eq!(
        log(&mut page),
        "application/xhtml+xml,http://www.w3.org/1999/xhtml,s null,p"
    );
    assert!(reports(&page).is_empty());
}

#[test]
fn a_broken_xml_frame_shows_the_error_and_still_loads() {
    let mut page = loaded_files(&[
        (
            "a.html",
            "<!DOCTYPE html><script>var log = [];</script>\
             <iframe src=b.xhtml onload=\"var r = this.contentDocument.documentElement;\
               log.push('load ' + r.localName + ' ' + r.namespaceURI + ' ' + r.childNodes.length\
                 + ' ' + this.contentDocument.childNodes.length)\"></iframe>",
        ),
        (
            "b.xhtml",
            "<html xmlns='http://www.w3.org/1999/xhtml'><body>\
             <script>parent.log.push('script ' + document.body.localName)</script>ok<p>",
        ),
    ]);
    // Das Skript lief, bevor der Fehler kam; danach steht nur noch die
    // Meldung im Dokument, wie in Firefox.
    assert_eq!(
        log(&mut page),
        "script body,load parsererror http://www.mozilla.org/newlayout/xml/parsererror.xml 1 1"
    );
    assert!(reports(&page).is_empty());
}
