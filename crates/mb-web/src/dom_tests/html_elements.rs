//! Die Schnittstellen der HTML-Elemente und ihre spiegelnden Attribute
//! (Schritt 19a).

use super::{ReportKind, Scripting, VIRTUAL, check, load_files, loaded, log, report, reports};

#[test]
fn every_html_element_gets_the_interface_from_the_index() {
    let mut page = loaded(
        "<!DOCTYPE html><p id=p>x</p><table><tr><td id=c></table>\
         <script>var log = []; \
         function proto(name) { \
           return Object.getPrototypeOf(document.createElement(name)).constructor.name; }\
         </script>",
    );
    check(
        &mut page,
        &[
            (
                "['div', 'h3', 'xmp', 'listing', 'blockquote', 'q', 'thead', 'th', 'col', \
                  'colgroup', 'ins', 'del', 'img', 'a', 'video', 'audio', 'dir', 'frame'] \
                 .map(proto).join()",
                "HTMLDivElement,HTMLHeadingElement,HTMLPreElement,HTMLPreElement,\
                 HTMLQuoteElement,HTMLQuoteElement,HTMLTableSectionElement,\
                 HTMLTableCellElement,HTMLTableColElement,HTMLTableColElement,HTMLModElement,\
                 HTMLModElement,HTMLImageElement,HTMLAnchorElement,HTMLVideoElement,\
                 HTMLAudioElement,HTMLDirectoryElement,HTMLFrameElement",
            ),
            // Veraltete Elemente, Custom Elements und unbekannte Namen.
            (
                "['center', 'nobr', 'section', 'foo-bar', 'Foo-Bar', 'x-\\u00e9', 'blink', \
                  'keygen', 'font-face', 'foo', 'x_y', 'foo-bar!'].map(proto).join()",
                "HTMLElement,HTMLElement,HTMLElement,HTMLElement,HTMLElement,HTMLElement,\
                 HTMLUnknownElement,HTMLUnknownElement,HTMLUnknownElement,\
                 HTMLUnknownElement,HTMLUnknownElement,HTMLUnknownElement",
            ),
            (
                "Object.getPrototypeOf(document.createElementNS(\
                 'http://www.w3.org/2000/svg', 'a')) === Element.prototype",
                "true",
            ),
            (
                "document.getElementById('p') instanceof HTMLParagraphElement \
                 && document.getElementById('c') instanceof HTMLTableCellElement \
                 && document.documentElement instanceof HTMLHtmlElement",
                "true",
            ),
            (
                "Object.getPrototypeOf(HTMLVideoElement.prototype) === \
                 HTMLMediaElement.prototype && Object.getPrototypeOf(\
                 HTMLMediaElement.prototype) === HTMLElement.prototype",
                "true",
            ),
            (
                "Object.prototype.toString.call(document.createElement('marquee'))",
                "[object HTMLMarqueeElement]",
            ),
            (
                "try { new HTMLDivElement(); 'nein' } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "HTMLParagraphElement.length + HTMLParagraphElement.name",
                "0HTMLParagraphElement",
            ),
            // Die Marke: ein Getter von `a` an einem `div`.
            (
                "try { Object.getOwnPropertyDescriptor(HTMLAnchorElement.prototype, 'target')\
                 .get.call(document.createElement('div')); 'nein' } catch (e) { e.name }",
                "TypeError",
            ),
        ],
    );
}

#[test]
fn strings_urls_and_booleans_reflect_their_attributes() {
    let mut page = loaded("<!DOCTYPE html><script>var log = [];</script>");
    check(
        &mut page,
        &[
            (
                "var d = document.createElement('div'); d.title = 5; d.lang = 'de'; \
                 d.accessKey = null; d.slot = 's'; \
                 [d.getAttribute('title'), d.getAttribute('lang'), d.accessKey, \
                  d.getAttribute('slot'), d.align].join()",
                "5,de,null,s,",
            ),
            (
                "document.body.text = null; document.body.bgColor = 'red'; \
                 JSON.stringify([document.body.getAttribute('text'), document.body.bgColor])",
                "[\"\",\"red\"]",
            ),
            (
                "var i = document.createElement('img'); var before = i.src; i.src = 'x.png'; \
                 [before === '', i.src, i.getAttribute('src')].join()",
                "true,file:///t/x.png,x.png",
            ),
            ("i.setAttribute('src', 'http://['); i.src", "http://["),
            (
                "var input = document.createElement('input'); input.disabled = 'ja'; \
                 var on = input.getAttribute('disabled'); input.disabled = 0; \
                 JSON.stringify([on, input.hasAttribute('disabled'), input.disabled])",
                "[\"\",false,false]",
            ),
            (
                "var f = document.createElement('form'); var empty = f.action; \
                 f.action = 'senden'; [empty, f.action].join()",
                "file:///t/a.html,file:///t/senden",
            ),
            (
                "input.defaultValue = 'v'; input.defaultChecked = true; \
                 [input.getAttribute('value'), input.hasAttribute('checked')].join()",
                "v,true",
            ),
        ],
    );
}

#[test]
fn numbers_follow_the_rules_for_parsing_integers() {
    let mut page = loaded("<!DOCTYPE html><script>var log = [];</script>");
    check(
        &mut page,
        &[
            (
                "var ol = document.createElement('ol'); var start = ol.start; \
                 ol.setAttribute('start', ' -7x'); var parsed = ol.start; \
                 ol.start = 2 ** 32 + 3; [start, parsed, ol.getAttribute('start')].join()",
                "1,-7,3",
            ),
            ("ol.setAttribute('start', '99999999999'); ol.start", "1"),
            (
                "var input = document.createElement('input'); var max = input.maxLength; \
                 input.setAttribute('maxlength', '-5'); \
                 [max, input.maxLength].join()",
                "-1,-1",
            ),
            (
                "try { input.maxLength = -1; 'nein' } \
                 catch (e) { e.name + ' ' + (e instanceof DOMException) }",
                "IndexSizeError true",
            ),
            (
                "var img = document.createElement('img'); img.hspace = -1; \
                 img.vspace = 7.9; [img.getAttribute('hspace'), img.vspace].join()",
                "0,7",
            ),
            (
                "var size = input.size; input.setAttribute('size', '0'); var zero = input.size; \
                 var area = document.createElement('textarea'); area.cols = 0; \
                 [size, zero, area.getAttribute('cols'), area.rows].join()",
                "20,20,20,2",
            ),
            (
                "try { input.size = 0; 'nein' } catch (e) { e.name }",
                "IndexSizeError",
            ),
            (
                "var td = document.createElement('td'); var spans = [td.colSpan, td.rowSpan]; \
                 td.setAttribute('colspan', '5000'); td.setAttribute('rowspan', '0'); \
                 spans.concat([td.colSpan, td.rowSpan]).join()",
                "1,1,1000,0",
            ),
            (
                "var col = document.createElement('col'); col.span = 0; \
                 [col.getAttribute('span'), col.span].join()",
                "0,1",
            ),
            (
                "var canvas = document.createElement('canvas'); \
                 [canvas.width, canvas.height].join()",
                "300,150",
            ),
        ],
    );
}

#[test]
fn enumerated_attributes_return_canonical_keywords() {
    let mut page = loaded("<!DOCTYPE html><script>var log = [];</script>");
    check(
        &mut page,
        &[
            (
                "var img = document.createElement('img'); var states = [img.crossOrigin]; \
                 for (var value of ['', 'USE-CREDENTIALS', 'foo']) { \
                   img.setAttribute('crossorigin', value); states.push(img.crossOrigin); } \
                 img.crossOrigin = null; states.push(img.hasAttribute('crossorigin')); \
                 states.join()",
                ",anonymous,use-credentials,anonymous,false",
            ),
            (
                "var form = document.createElement('form'); var method = form.method; \
                 form.method = 'POST'; var post = form.method; form.method = 'put'; \
                 [method, post, form.method, form.getAttribute('method'), \
                  form.enctype, form.encoding].join()",
                "get,post,get,put,application/x-www-form-urlencoded,\
                 application/x-www-form-urlencoded",
            ),
            (
                "var button = document.createElement('button'); var missing = button.formMethod; \
                 button.setAttribute('formmethod', 'x'); \
                 JSON.stringify([missing, button.formMethod, button.type])",
                "[\"\",\"get\",\"submit\"]",
            ),
            (
                "var input = document.createElement('input'); input.type = 'Range'; \
                 var range = input.type; input.type = 'zahl'; [range, input.type].join()",
                "range,text",
            ),
            (
                "var track = document.createElement('track'); var kind = track.kind; \
                 track.kind = 'x'; [kind, track.kind].join()",
                "subtitles,metadata",
            ),
            (
                "var d = document.createElement('div'); d.dir = 'LTR'; var ltr = d.dir; \
                 d.dir = 'oben'; JSON.stringify([ltr, d.dir, d.referrerPolicy])",
                "[\"ltr\",\"\",null]",
            ),
            (
                "var p = document.createElement('p'); var states = [p.popover]; \
                 for (var value of ['', 'x', 'HINT']) { \
                   p.setAttribute('popover', value); states.push(p.popover); } \
                 JSON.stringify(states)",
                "[null,\"auto\",\"manual\",\"hint\"]",
            ),
            (
                "var a = document.createElement('a'); a.setAttribute('referrerpolicy', 'x'); \
                 var invalid = a.referrerPolicy; a.referrerPolicy = 'Origin'; \
                 JSON.stringify([invalid, a.referrerPolicy])",
                "[\"\",\"origin\"]",
            ),
        ],
    );
}

#[test]
fn hidden_translate_and_tab_index_have_their_own_rules() {
    let mut page = loaded(
        "<!DOCTYPE html><div id=n translate=no><span id=s></span></div>\
         <details><p id=p></p><summary id=one></summary><summary id=two></summary></details>\
         <script>var log = [];</script>",
    );
    check(
        &mut page,
        &[
            (
                "var d = document.createElement('div'); var states = [d.hidden]; \
                 for (var value of ['UNTIL-FOUND', 0, {}, '', \
                   { toString() { return 'until-found'; } }, 1, null, true]) { \
                   d.hidden = value; states.push(JSON.stringify(d.getAttribute('hidden'))); } \
                 states.push(d.hidden); states.join()",
                "false,\"until-found\",null,\"\",null,\"until-found\",\"\",null,\"\",true",
            ),
            (
                "d.setAttribute('hidden', 'Until-Found'); d.hidden",
                "until-found",
            ),
            (
                "var s = document.getElementById('s'); var states = [d.translate, s.translate]; \
                 d.translate = false; states.push(d.getAttribute('translate')); \
                 s.translate = 1; states.push(s.getAttribute('translate'), s.translate); \
                 states.join()",
                "true,false,no,yes,true",
            ),
            (
                "['div', 'a', 'button', 'summary'].map(name => \
                   document.createElement(name).tabIndex).join()",
                "-1,0,0,-1",
            ),
            (
                "[document.getElementById('one').tabIndex, \
                  document.getElementById('two').tabIndex].join()",
                "0,-1",
            ),
            (
                "d.setAttribute('tabindex', ' 3 '); var three = d.tabIndex; d.tabIndex = -2; \
                 [three, d.getAttribute('tabindex')].join()",
                "3,-2",
            ),
        ],
    );
}

#[test]
fn text_async_and_supports() {
    let mut page =
        loaded("<!DOCTYPE html><title>a<!--b-->c</title><script id=parsed>var log = [];</script>");
    check(
        &mut page,
        &[
            // Im Titel ist `<!--b-->` Text (RCDATA).
            ("document.querySelector('title').text", "a<!--b-->c"),
            (
                "var t = document.createElement('title'); \
                 t.append('a', document.createComment('b'), 'c'); \
                 t.appendChild(document.createElement('i')).textContent = 'x'; t.text",
                "ac",
            ),
            (
                "var a = document.createElement('a'); \
                 a.appendChild(document.createElement('b')).textContent = 'fett'; \
                 a.append('!'); var text = a.text; a.text = 'neu'; \
                 [text, a.childNodes.length, a.textContent].join()",
                "fett!,1,neu",
            ),
            (
                "var s = document.createElement('script'); \
                 s.appendChild(document.createElement('b')).textContent = 'x'; s.append('y'); \
                 var text = s.text; s.text = 'z'; [text, s.childNodes.length].join()",
                "y,1",
            ),
            (
                "var created = s.async; s.async = false; \
                 [created, s.async, s.hasAttribute('async'), \
                  document.getElementById('parsed').async].join()",
                "true,false,false,false",
            ),
            (
                "s.async = 'ja'; [s.async, JSON.stringify(s.getAttribute('async'))].join()",
                "true,\"\"",
            ),
            (
                "['classic', 'module', 'importmap', 'speculationrules', 'Classic'] \
                 .map(type => HTMLScriptElement.supports(type)).join()",
                "true,true,true,false,false",
            ),
            ("typeof HTMLScriptElement.prototype.supports", "undefined"),
        ],
    );
}

#[test]
fn base_href_and_hyperlink_parts() {
    let mut page = loaded("<!DOCTYPE html><base href=unter/><script>var log = [];</script>");
    check(
        &mut page,
        &[
            (
                "var base = document.createElement('base'); var empty = base.href; \
                 base.href = 'x/'; [empty, base.href, document.querySelector('base').href].join()",
                "file:///t/a.html,file:///t/x/,file:///t/unter/",
            ),
            (
                "var a = document.createElement('a'); \
                 var none = [a.href, a.protocol, a.host, a.origin]; a.hash = 'x'; \
                 JSON.stringify(none.concat([a.hasAttribute('href')]))",
                "[\"\",\":\",\"\",\"\",false]",
            ),
            (
                "a.href = 'seite?q#h'; [a.href, a.pathname, a.search, a.hash].join()",
                "file:///t/unter/seite?q#h,/t/unter/seite,?q,#h",
            ),
            (
                "a.href = 'http://nutzer:pw@example.com:8080/p?q#h'; \
                 [a.protocol, a.username, a.password, a.host, a.hostname, a.port, \
                  a.origin].join()",
                "http:,nutzer,pw,example.com:8080,example.com,8080,http://example.com:8080",
            ),
            (
                "a.pathname = 'x y'; a.port = '81'; a.search = ''; a.hash = 'neu'; \
                 a.getAttribute('href')",
                "http://nutzer:pw@example.com:81/x%20y#neu",
            ),
            (
                "a.setAttribute('href', 'http://['); [a.href, a.protocol, a.pathname].join()",
                "http://[,:,",
            ),
            // Kann die URL den Teil nicht haben, bleibt das Attribut, wie es
            // ist, auch relativ (Datei-URL, undurchsichtiger Pfad).
            (
                "a.setAttribute('href', 'seite'); a.username = 'u'; a.password = 'p'; \
                 a.port = '1'; var file = a.getAttribute('href'); \
                 a.setAttribute('href', 'mailto:x '); a.host = 'h'; a.hostname = 'h'; \
                 a.pathname = 'p'; [file, a.getAttribute('href')].join()",
                "seite,mailto:x ",
            ),
            (
                "a.setAttribute('href', 'seite'); a.search = 'q'; a.getAttribute('href')",
                "file:///t/unter/seite?q",
            ),
            (
                "var area = document.createElement('area'); area.href = 'https://a.test/'; \
                 area.protocol = 'http'; \
                 [area.href, String(area), Object.prototype.toString.call(area)].join()",
                "http://a.test/,http://a.test/,[object HTMLAreaElement]",
            ),
        ],
    );
}

#[test]
fn the_document_reflects_dir_and_the_colors_of_body() {
    let mut page = loaded("<!DOCTYPE html><body text=red><script>var log = [];</script>");
    check(
        &mut page,
        &[
            (
                "var colors = [document.fgColor, document.linkColor]; \
                 document.bgColor = null; document.vlinkColor = 'blue'; \
                 JSON.stringify(colors.concat([document.body.getAttribute('bgcolor'), \
                   document.body.vLink]))",
                "[\"red\",\"\",\"\",\"blue\"]",
            ),
            (
                "document.dir = 'RTL'; var rtl = document.dir; document.dir = 'x'; \
                 JSON.stringify([rtl, document.dir, document.documentElement.dir, \
                   document.documentElement.getAttribute('dir')])",
                "[\"rtl\",\"\",\"\",\"x\"]",
            ),
            (
                "document.body.remove(); document.fgColor = 'green'; \
                 var frameset = document.documentElement.appendChild(\
                   document.createElement('frameset')); frameset.setAttribute('text', 'x'); \
                 document.documentElement.remove(); document.dir = 'ltr'; \
                 JSON.stringify([document.fgColor, document.dir])",
                "[\"\",\"\"]",
            ),
        ],
    );
}

#[test]
fn long_attribute_values_cost_work_on_every_read() {
    let small = Scripting {
        task_steps: 1_000_000,
        ..VIRTUAL
    };
    let mut page = load_files(
        &[(
            "a.html",
            b"<!DOCTYPE html><body><script>var log = [];\
              var i = document.createElement('input');\
              i.setAttribute('maxlength', '1'.repeat(400000));\
              i.setAttribute('type', 'x'.repeat(400000));\
              i.setAttribute('disabled', 'x'.repeat(400000));\
              log.push(i.maxLength, i.type, i.disabled);</script>\
              <script>for (let k = 0; k < 1000; k++) i.maxLength; log.push('nie');</script>\
              <script>for (let k = 0; k < 1000; k++) i.type; log.push('nie');</script>\
              <script>for (let k = 0; k < 1000; k++) i.disabled; log.push('nie');</script>",
        )],
        small,
    );
    assert_eq!(page.run_until_idle(f64::INFINITY), None);
    // Einmal lesen geht; tausendmal 400.000 Codeeinheiten sind zu viel,
    // ob als Zahl, Schlüsselwort oder Wahrheitswert.
    assert_eq!(log(&mut page), "-1,text,true");
    let exhausted = report(ReportKind::Exhausted, "Arbeitsschritte der Task verbraucht");
    assert_eq!(
        reports(&page),
        [exhausted.clone(), exhausted.clone(), exhausted]
    );
}
