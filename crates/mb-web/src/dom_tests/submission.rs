//! Das Absenden von Formularen (Schritt 20d-2a): die Eintragsliste, GET,
//! POST mit seinen drei Kodierungen, `mailto:`, `javascript:`, das Ziel,
//! die geplante Navigation und die Kodierung des Formulars.

use super::{check, eval, loaded_http, log, report, reports};
use crate::{Page, ReportKind, RequestBody};

/// Die Anfrage im Frame `f` nach allen Tasks.
fn frame_search(page: &mut Page) -> String {
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    eval(page, "frames.f.location.search")
}

#[test]
fn get_puts_the_entry_list_into_the_query() {
    let mut page = loaded_http(&[
        (
            "a.html",
            "<!DOCTYPE html><meta charset=utf-8><iframe name=f></iframe>\
             <form id=form action=b.html target=f>\
             <input name=text value=\"a b&amp;c=d\"><input name=\"\" value=leer><input value=ohne>\
             <textarea name=ta>x\ny\rz</textarea>\
             <input type=checkbox name=c1 checked><input type=checkbox name=c2>\
             <input type=checkbox name=c3 value=wert checked>\
             <input type=radio name=r value=1><input type=radio name=r value=2 checked>\
             <select name=s multiple><option selected>o1<option value=o2 selected disabled>x\
               <option selected value=o3>y</select>\
             <input name=dis value=1 disabled>\
             <fieldset disabled><legend><input name=lg value=1></legend><input name=fs value=1></fieldset>\
             <datalist><input name=dl value=1></datalist>\
             <input type=hidden name=_CHARSET_ value=x><input type=file name=file>\
             <button name=b value=knopf>B</button><input type=submit name=sub value=los>\
             <input type=image name=img><input type=image>\
             <input type=reset name=res value=r><input type=button name=btn value=b>\
             <input name=\u{fc} value=\u{20ac}><input name=gerichtet dir=auto dirname=richtung value=x>\
             </form><input form=form name=draussen value=1>",
        ),
        ("b.html", "<!DOCTYPE html><title>B</title>"),
    ]);
    // `submit()` sendet ohne Schaltfläche.
    eval(
        &mut page,
        "var form = document.getElementById('form'); form.submit();",
    );
    let fields = "text=a+b%26c%3Dd&ta=x%0D%0Ay%0D%0Az&c1=on&c3=wert&r=2&s=o1&s=o3&lg=1\
                  &_CHARSET_=UTF-8&file=";
    let tail = "%C3%BC=%E2%82%AC&gerichtet=x&richtung=ltr&draussen=1";
    assert_eq!(frame_search(&mut page), format!("?{fields}&{tail}"));
    // Die Schaltfläche, die absendet, steht an ihrem Platz; eine mit Bild
    // gibt ihre Koordinate.
    eval(&mut page, "form.querySelector('button').click()");
    assert_eq!(frame_search(&mut page), format!("?{fields}&b=knopf&{tail}"));
    eval(
        &mut page,
        "form.requestSubmit(form.querySelector('[type=submit]'))",
    );
    assert_eq!(frame_search(&mut page), format!("?{fields}&sub=los&{tail}"));
    eval(&mut page, "form.querySelector('[name=img]').click()");
    assert_eq!(
        frame_search(&mut page),
        format!("?{fields}&img.x=0&img.y=0&{tail}")
    );
    eval(
        &mut page,
        "form.querySelectorAll('[type=image]')[1].click()",
    );
    assert_eq!(frame_search(&mut page), format!("?{fields}&x=0&y=0&{tail}"));
    // Ohne Einträge bleibt ein leere Anfrage stehen.
    eval(
        &mut page,
        "form.replaceChildren(); document.querySelector('[name=draussen]').remove();\
         form.action = 'b.html?alt#frag'; form.submit();",
    );
    assert_eq!(frame_search(&mut page), "");
    check(
        &mut page,
        &[("frames.f.location.href", "http://x.test/b.html?#frag")],
    );
    assert!(reports(&page).is_empty());
}

#[test]
fn submissions_are_planned_and_can_be_canceled() {
    let mut page = loaded_http(&[
        (
            "a.html",
            "<!DOCTYPE html><script>var log = [];</script>\
             <iframe name=f1 onload=\"log.push('f1 ' + this.contentWindow.location.search)\"></iframe>\
             <iframe name=f2 onload=\"log.push('f2 ' + this.contentWindow.location.search)\"></iframe>\
             <form id=form action=b.html target=f1><input name=n value=1>\
             <input type=submit id=sub></form>",
        ),
        ("b.html", "<!DOCTYPE html><title>B</title>"),
        ("c.html", "<!DOCTYPE html><title>C</title>"),
    ]);
    // Die Schaltfläche verdrängt das `submit()` aus ihrem `click`.
    eval(
        &mut page,
        "log = []; var form = document.getElementById('form'), sub = document.getElementById('sub');\
         form.onclick = () => { form.submit(); form.target = 'f2'; }; sub.click(); form.onclick = null;",
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "f2 ?n=1");
    // Ein abgesagtes `submit` sendet nichts, ebenso ein Formular ohne
    // Dokument mit Fenster oder außerhalb des Dokuments.
    eval(
        &mut page,
        "log = []; form.onsubmit = e => { log.push('submit'); e.preventDefault(); };\
         form.requestSubmit(); sub.click(); form.onsubmit = null;\
         var draussen = document.createElement('form'); draussen.action = 'b.html';\
         draussen.target = 'f1'; draussen.submit();\
         var d = document.implementation.createHTMLDocument('');\
         d.body.innerHTML = '<form action=b.html target=f1></form>';\
         d.querySelector('form').submit(); d.querySelector('form').requestSubmit();",
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "submit,submit");
    eval(&mut page, "form.target = 'f1';");
    // Eine Navigation, die das Fenster vorher beginnt, verdrängt die
    // geplante Absendung, wie in den Browsern.
    eval(
        &mut page,
        "log = []; form.submit(); frames.f1.location = 'c.html?ort';",
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "f1 ?ort");
    // Zieht das Formular in ein anderes Dokument, bleibt die geplante
    // Navigation.
    eval(
        &mut page,
        "log = []; form.submit(); new Document().append(form);",
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "f1 ?n=1");
    assert!(reports(&page).is_empty());
}

#[test]
fn targets_methods_and_actions_come_from_the_submitter() {
    let mut page = loaded_http(&[
        (
            "a.html",
            "<!DOCTYPE html><base target=f><script>var log = [];</script>\
             <iframe name=f></iframe><iframe name=g></iframe>\
             <form id=form action=b.html method=bogus><input name=n value=1>\
             <button id=other formaction=c.html formtarget=g formmethod=GET>c</button>\
             <button id=blank formtarget=_blank>x</button>\
             <button id=dangling formtarget=\"g\n<\">x</button>\
             <button id=js formaction=\"javascript:parent.log.push(location.href)\">js</button>\
             <input type=reset formaction=d.html></form>",
        ),
        ("b.html", "<!DOCTYPE html><title>B</title>"),
        ("c.html", "<!DOCTYPE html><title>C</title>"),
    ]);
    // `<base target>` gilt ohne `target`; eine ungültige Methode ist GET.
    eval(
        &mut page,
        "var form = document.getElementById('form'); form.submit();",
    );
    assert_eq!(frame_search(&mut page), "?n=1");
    eval(&mut page, "document.getElementById('other').click()");
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    check(
        &mut page,
        &[
            ("frames.g.location.href", "http://x.test/c.html?n=1"),
            ("frames.f.document.title", "B"),
        ],
    );
    // Eine `javascript:`-URL läuft im Ziel, ihre Anfrage bleibt.
    eval(&mut page, "document.getElementById('js').click()");
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(log(&mut page), "http://x.test/b.html?n=1");
    // Ohne `action` geht es an das Dokument selbst, hier das oberste
    // Fenster; neue Fenster gibt es noch nicht.
    eval(
        &mut page,
        "form.removeAttribute('action'); form.target = '_top'; form.submit();\
         document.getElementById('blank').click(); document.getElementById('dangling').click();",
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(
        page.requested_navigation().map(|url| url.href()),
        Some("http://x.test/a.html?n=1".to_owned())
    );
    assert_eq!(page.requested_body(), None);
    assert_eq!(
        reports(&page),
        [
            report(
                ReportKind::Unsupported,
                "Navigation in ein neues Fenster: http://x.test/a.html"
            ),
            report(
                ReportKind::Unsupported,
                "Navigation in ein neues Fenster: http://x.test/a.html"
            ),
            report(
                ReportKind::Unsupported,
                "Navigation des obersten Fensters (lädt der Einbetter): http://x.test/a.html?n=1"
            ),
        ]
    );
}

#[test]
fn post_sends_a_body_in_three_encodings() {
    let mut page = loaded_http(&[
        (
            "a.html",
            "<!DOCTYPE html><meta charset=utf-8><script>var log = [];</script>\
             <iframe name=f onload=\"log.push(this.contentDocument.title)\"></iframe>\
             <form id=form method=post action=c.html target=f>\
             <textarea name=\"a\nb\">x y\r\nz</textarea><input type=file name=datei>\
             <input name=\u{fc} value=\"&quot;\u{20ac}\">\
             <button id=plain formenctype=text/plain>p</button></form>",
        ),
        ("c.html", "<!DOCTYPE html><title>C</title>"),
    ]);
    // Den Körper bekommt der Lader nicht; der Frame zeigt die Datei. Sein
    // erstes `about:blank` ersetzt den Eintrag.
    eval(
        &mut page,
        "log = []; var form = document.getElementById('form'); form.submit();",
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    check(&mut page, &[("log.join()", "C"), ("history.length", "1")]);
    // Im obersten Fenster bekommt der Einbetter URL und Körper.
    eval(&mut page, "form.target = '_top'; form.submit();");
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(
        page.requested_navigation().map(|url| url.href()),
        Some("http://x.test/c.html".to_owned())
    );
    assert_eq!(
        page.requested_body(),
        Some(RequestBody {
            content_type: "application/x-www-form-urlencoded".to_owned(),
            bytes: b"a%0D%0Ab=x+y%0D%0Az&datei=&%C3%BC=%22%E2%82%AC".to_vec(),
        })
    );
    eval(&mut page, "document.getElementById('plain').click()");
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    assert_eq!(
        page.requested_body(),
        Some(RequestBody {
            content_type: "text/plain".to_owned(),
            bytes: "a\r\nb=x y\r\nz\r\ndatei=\r\n\u{fc}=\"\u{20ac}\r\n"
                .as_bytes()
                .to_vec(),
        })
    );
    eval(
        &mut page,
        "form.enctype = 'MULTIPART/form-data'; form.submit();",
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    let boundary = "----MeinBrowserFormBoundary0000000000000000";
    assert_eq!(
        page.requested_body(),
        Some(RequestBody {
            content_type: format!("multipart/form-data; boundary={boundary}"),
            bytes: format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"a%0D%0Ab\"\r\n\r\n\
                 x y\r\nz\r\n\
                 --{boundary}\r\nContent-Disposition: form-data; name=\"datei\"; filename=\"\"\r\n\
                 Content-Type: application/octet-stream\r\n\r\n\r\n\
                 --{boundary}\r\nContent-Disposition: form-data; name=\"\u{fc}\"\r\n\r\n\
                 \"\u{20ac}\r\n--{boundary}--\r\n"
            )
            .into_bytes(),
        })
    );
}

#[test]
fn mailto_puts_the_entries_into_the_url() {
    let mut page = loaded_http(&[(
        "a.html",
        "<!DOCTYPE html><script>var form;</script><form id=form action=\"mailto:a@x.test?subject=s\">\
         <input name=n value=\"b c+d\"><button id=post formmethod=post>p</button>\
         <button id=plain formmethod=post formenctype=text/plain>t</button></form>",
    )]);
    let cases = [
        ("form.submit()", "mailto:a@x.test?n=b%20c%2Bd"),
        (
            "document.getElementById('post').click()",
            "mailto:a@x.test?subject=s&body=n=b+c%2Bd",
        ),
        (
            "document.getElementById('plain').click()",
            "mailto:a@x.test?subject=s&body=n=b%20c+d%0D%0A",
        ),
    ];
    eval(&mut page, "form = document.getElementById('form');");
    for (source, expected) in cases {
        eval(&mut page, source);
        assert_eq!(page.run_until_idle(f64::INFINITY), None);
        assert_eq!(
            page.requested_navigation().map(|url| url.href()),
            Some(expected.to_owned()),
            "{source}"
        );
        assert_eq!(page.requested_body(), None);
    }
}

#[test]
fn the_form_picks_its_encoding() {
    let mut page = loaded_http(&[
        (
            "a.html",
            "<!DOCTYPE html><meta charset=windows-1252><iframe name=f></iframe>\
             <form id=form action=b.html target=f><input name=v>\
             <input type=hidden name=_charset_></form>\
             <script>document.querySelector('[name=v]').value = '\\xe4\\u20ac\\u2603';</script>",
        ),
        ("b.html", "<!DOCTYPE html><title>B</title>"),
    ]);
    eval(
        &mut page,
        "var form = document.getElementById('form'); form.submit();",
    );
    assert_eq!(
        frame_search(&mut page),
        "?v=%E4%80%26%239731%3B&_charset_=windows-1252"
    );
    // Die erste bekannte aus `accept-charset`, sonst UTF-8; UTF-16 sendet
    // als UTF-8.
    for (labels, charset, value) in [
        (
            "bogus  ISO-8859-2 utf-8",
            "ISO-8859-2",
            "%E4%26%238364%3B%26%239731%3B",
        ),
        ("bogus", "UTF-8", "%C3%A4%E2%82%AC%E2%98%83"),
        ("utf-16le", "UTF-8", "%C3%A4%E2%82%AC%E2%98%83"),
    ] {
        eval(
            &mut page,
            &format!("form.acceptCharset = '{labels}'; form.submit();"),
        );
        assert_eq!(
            frame_search(&mut page),
            format!("?v={value}&_charset_={charset}"),
            "{labels}"
        );
    }
}

#[test]
fn dirname_sends_the_direction_of_the_value() {
    let mut page = loaded_http(&[
        (
            "a.html",
            "<!DOCTYPE html><meta charset=utf-8><iframe name=f></iframe>\
             <form id=form action=b.html target=f>\
             <input name=a dir=auto dirname=a.dir value=\"1 \u{5d0}b\">\
             <input name=b dir=auto dirname=b.dir value=\"1 b\u{5d0}\">\
             <input name=c dir=auto dirname=c.dir>\
             <div dir=rtl><p><textarea name=d dirname=d.dir>x</textarea></p></div>\
             <div dir=auto>\u{5d0}<input name=e dirname=e.dir value=x></div>\
             <input type=checkbox name=g checked dirname=g.dir>\
             <input type=tel name=h dirname=h.dir dir=xyz></form>",
        ),
        ("b.html", "<!DOCTYPE html><title>B</title>"),
    ]);
    eval(&mut page, "document.getElementById('form').submit()");
    assert_eq!(
        frame_search(&mut page),
        "?a=1+%D7%90b&a.dir=rtl&b=1+b%D7%90&b.dir=ltr&c=&c.dir=ltr&d=x&d.dir=rtl\
         &e=x&e.dir=rtl&g=on&h=&h.dir=ltr"
    );
}

#[test]
fn submitting_before_the_load_replaces_the_entry() {
    let mut page = loaded_http(&[
        (
            "a.html",
            "<!DOCTYPE html><script>var log = [];</script>\
             <form id=form action=b.html><input name=n value=1></form>\
             <iframe name=f src=c.html></iframe>",
        ),
        (
            "c.html",
            "<!DOCTYPE html><form action=b.html><input name=n value=2></form>\
             <script>document.forms[0].submit(); parent.log.push(history.length)</script>",
        ),
        ("b.html", "<!DOCTYPE html><title>B</title>"),
    ]);
    // Das Formular im Frame sendet, bevor sein Dokument geladen ist: Der
    // Eintrag wird ersetzt.
    check(
        &mut page,
        &[
            ("log.join()", "1"),
            ("frames.f.location.search", "?n=2"),
            ("history.length", "1"),
        ],
    );
    // Später kommt ein Eintrag hinzu.
    eval(
        &mut page,
        "var form = document.getElementById('form'); form.target = 'f'; form.submit();",
    );
    assert_eq!(frame_search(&mut page), "?n=1");
    check(&mut page, &[("history.length", "2")]);
}

#[test]
fn submissions_have_a_memory_limit() {
    // Ein `select` gibt jeder gewählten Option seinen Namen. 63 Kopien
    // eines Namens mit 64 Ki Zeichen passen in die Eintragsliste.
    let files = [
        (
            "a.html",
            "<!DOCTYPE html><meta charset=utf-8><iframe name=f></iframe>\
             <form id=form action=b.html target=f><select multiple id=s></select></form>\
             <script>var s = document.getElementById('s'), form = document.getElementById('form');\
             s.name = 'n'.repeat(65536);\
             function options(count) { for (var i = 0; i < count; i++) s.add(new Option('', '', true, true)); }\
             </script>",
        ),
        ("b.html", "<!DOCTYPE html><title>B</title>"),
    ];
    let mut page = loaded_http(&files);
    eval(&mut page, "options(63); form.submit();");
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    check(
        &mut page,
        &[(
            "frames.f.location.search.length",
            &(1 + 63 * 65538 - 1).to_string(),
        )],
    );
    assert!(reports(&page).is_empty());
    // 65 Kopien sind zu viele, auch wenn das Dokument sie hält: Der
    // Speicher der Seite ist erschöpft, bevor sie entstehen.
    assert_eq!(
        eval(&mut page, "options(2); form.submit();"),
        "Abrupt(OutOfMemory)"
    );

    // Die Anfragen aller geplanten Absendungen zusammen haben eine Grenze
    // von 64 MiB: Jedes U+2603 wird zu `%E2%98%83`, so ergeben zwei
    // Formulare mit je 64 Kopien eines Namens mit 60.000 davon zwei Körper
    // mit je über 34 MB. Eine neue Absendung desselben Formulars gibt die
    // Anfrage der alten frei.
    let mut page = loaded_http(&[(
        "a.html",
        "<!DOCTYPE html><meta charset=utf-8><iframe name=f></iframe>\
         <form action=b.html method=post target=f><select multiple></select></form>\
         <form action=b.html method=post target=f><select multiple></select></form>\
         <script>var forms = document.forms;\
         for (var s of document.querySelectorAll('select')) { s.name = '\\u2603'.repeat(60000);\
         for (var i = 0; i < 64; i++) s.add(new Option('', '', true, true)); }</script>",
    )]);
    for _ in 0..2 {
        assert_eq!(eval(&mut page, "forms[0].submit();"), "undefined");
    }
    assert_eq!(eval(&mut page, "forms[1].submit();"), "Abrupt(OutOfMemory)");
}
