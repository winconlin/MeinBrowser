//! `URL` und `URLSearchParams` (Schritt 21a).

use super::{check, eval, loaded, log};

/// Eine Seite mit Skripten und dem Array `log`.
const PAGE: &str = "<!DOCTYPE html><script>var log = [];</script>";

#[test]
fn urls_parse_serialize_and_compare_with_their_base() {
    let mut page = loaded(PAGE);
    check(
        &mut page,
        &[
            (
                "String(new URL('HTTP://Ex%41mple.COM:80/a/../b?c#d'))",
                "http://example.com/b?c#d",
            ),
            (
                "var u = new URL('https://user:pa%20ss@xn--nxasmq6b.example:8443/p/q?x=1&y=2#frag'); \
                 [u.protocol, u.username, u.password, u.host, u.hostname, u.port, u.pathname, \
                 u.search, u.hash, u.origin].join('|')",
                "https:|user|pa%20ss|xn--nxasmq6b.example:8443|xn--nxasmq6b.example|8443|/p/q|?x=1&y=2|#frag|https://xn--nxasmq6b.example:8443",
            ),
            ("new URL('b/c', 'http://h/a/').href", "http://h/a/b/c"),
            ("new URL('//other/x', 'https://h/').href", "https://other/x"),
            (
                "new URL('data:,x').origin + '|' + new URL('blob:https://h:1/u').origin",
                "null|https://h:1",
            ),
            (
                "try { new URL('b/c'); 'kein Fehler' } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "try { new URL('a', 'nicht absolut'); 'kein Fehler' } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "try { URL('http://h/'); 'kein Fehler' } catch (e) { e.name }",
                "TypeError",
            ),
            // Einzelne Surrogate werden U+FFFD, wie bei jedem USVString.
            ("new URL('http://h/\\ud800').pathname", "/%EF%BF%BD"),
            (
                "new URL('http://h/?a=b').toJSON() + '|' + JSON.stringify({ u: new URL('http://h/') })",
                "http://h/?a=b|{\"u\":\"http://h/\"}",
            ),
            (
                "URL.length + '|' + URL.parse.length + '|' + URL.canParse.length",
                "1|1|1",
            ),
            (
                "URL.canParse('http://h/') + '|' + URL.canParse('x') + '|' + URL.canParse('x', 'http://h/')",
                "true|false|true",
            ),
            (
                "URL.parse('x', 'http://h/a/').href + '|' + URL.parse('x')",
                "http://h/a/x|null",
            ),
            (
                "URL.parse('http://h/') !== URL.parse('http://h/') && URL.parse('http://h/') instanceof URL",
                "true",
            ),
            (
                "webkitURL === URL && Object.getOwnPropertyDescriptor(window, 'webkitURL').enumerable",
                "false",
            ),
            (
                "String(Object.getOwnPropertyNames(URL.prototype).sort())",
                "constructor,hash,host,hostname,href,origin,password,pathname,port,protocol,search,searchParams,toJSON,toString,username",
            ),
            (
                "try { URL.prototype.href; 'kein Fehler' } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "try { URL.prototype.toString.call({}); 'kein Fehler' } catch (e) { e.name }",
                "TypeError",
            ),
            // Nur Zeichenketten, auch ein URL als Basis (WPT historical.any.js).
            (
                "var v = new URL('about:blank'); v.toString = () => { throw 1 }; try { new URL(v); 'kein Fehler' } catch (e) { e }",
                "1",
            ),
            (
                "class Sub extends URL {}; var s = new Sub('http://h/'); (s instanceof Sub) + '|' + s.href",
                "true|http://h/",
            ),
        ],
    );
}

#[test]
fn setters_change_the_url_and_its_search_params() {
    let mut page = loaded(PAGE);
    check(
        &mut page,
        &[
            (
                "var u = new URL('http://h/p?a=1#f'); var p = u.searchParams; \
                 u.protocol = 'https'; u.username = 'ä'; u.password = 'x y'; u.hostname = 'Other'; \
                 u.port = '444'; u.pathname = 'q r'; u.hash = 'g'; u.href",
                "https://%C3%A4:x%20y@other:444/q%20r?a=1#g",
            ),
            ("u.host = 'n:5'; u.port = ''; u.host", "n"),
            ("u.searchParams === p && p.get('a')", "1"),
            ("u.search = '?b=2&c'; String([...p])", "b,2,c,"),
            (
                "u.search = ''; u.href + '|' + p.size",
                "https://%C3%A4:x%20y@n/q%20r#g|0",
            ),
            (
                "u.href = 'http://z/?d=4'; p.get('d') + '|' + u.searchParams.size",
                "4|1",
            ),
            (
                "try { u.href = '/relativ'; 'kein Fehler' } catch (e) { e.name + '|' + u.href }",
                "TypeError|http://z/?d=4",
            ),
            // Tab und Zeilenumbrüche fehlen auch in der Liste (WPT
            // url-setters-stripping.any.js).
            (
                "u.search = 'te\\tst'; u.search + '|' + String([...p.keys()])",
                "?test|test",
            ),
            // Was sich nicht ändern lässt, bleibt.
            (
                "var m = new URL('mailto:a@b'); m.host = 'x'; m.pathname = 'y'; m.username = 'z'; m.port = '1'; m.href",
                "mailto:a@b",
            ),
            (
                "var f = new URL('file:///c'); f.port = '8'; f.username = 'u'; f.href",
                "file:///c",
            ),
            // Ändert sich die Liste, ändert sich die Query.
            (
                "var w = new URL('http://h/?x=1'); w.searchParams.append('y', 'a b'); w.href",
                "http://h/?x=1&y=a+b",
            ),
            (
                "w.searchParams.delete('x'); w.searchParams.delete('y'); w.href + '|' + w.search",
                "http://h/|",
            ),
            (
                "w.searchParams.set('k', 'v'); w.searchParams.sort(); w.search",
                "?k=v",
            ),
            // Ein undurchsichtiger Pfad mit Leerzeichen am Ende behält sie
            // kodiert (WPT urlsearchparams-delete.any.js).
            (
                "var o = new URL('data:space    ?test'); o.searchParams.delete('test'); o.pathname + '|' + o.href",
                "space   %20|data:space   %20",
            ),
        ],
    );
}

#[test]
fn search_params_come_from_strings_sequences_and_records() {
    let mut page = loaded(PAGE);
    check(
        &mut page,
        &[
            ("String(new URLSearchParams())", ""),
            ("String(new URLSearchParams('?a=b&c=d'))", "a=b&c=d"),
            ("String(new URLSearchParams('??a=b'))", "%3Fa=b"),
            ("String(new URLSearchParams(null))", "null="),
            ("String(new URLSearchParams(undefined))", ""),
            (
                "String(new URLSearchParams('a=%zz&b+c=%C3%A4&=&d'))",
                "a=%25zz&b+c=%C3%A4&=&d=",
            ),
            (
                "String(new URLSearchParams([['a', '1'], new Set(['b', 2])]))",
                "a=1&b=2",
            ),
            (
                "String(new URLSearchParams(new URLSearchParams('x=1&x=2')))",
                "x=1&x=2",
            ),
            (
                "String(new URLSearchParams({ z: 1, a: 'b c' }))",
                "z=1&a=b+c",
            ),
            (
                "String(new URLSearchParams({ '\\uD835x': '1', xx: '2', '\\uD83Dx': '3' }))",
                "%EF%BF%BDx=3&xx=2",
            ),
            (
                "String(new URLSearchParams(Object.create({ geerbt: 1 })))",
                "",
            ),
            (
                "try { new URLSearchParams([['a']]); 'kein Fehler' } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "try { new URLSearchParams([['a', 'b', 'c']]); 'kein Fehler' } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "try { new URLSearchParams([1]); 'kein Fehler' } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "try { new URLSearchParams({ [Symbol()]: 1 }); 'kein Fehler' } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "try { URLSearchParams(); 'kein Fehler' } catch (e) { e.name }",
                "TypeError",
            ),
            ("URLSearchParams.length", "0"),
        ],
    );
}

#[test]
fn search_params_methods_follow_the_list() {
    let mut page = loaded(PAGE);
    check(
        &mut page,
        &[
            (
                "var p = new URLSearchParams('a=1&b=2&a=3'); p.get('a') + '|' + p.get('z') + '|' + p.getAll('a')",
                "1|null|1,3",
            ),
            (
                "p.has('a') + '|' + p.has('a', '3') + '|' + p.has('a', '2') + '|' + p.has('a', undefined)",
                "true|true|false|true",
            ),
            (
                "p.append('a', '4'); p.delete('a', '3'); String(p) + '|' + p.size",
                "a=1&b=2&a=4|3",
            ),
            ("p.delete('a', undefined); String(p)", "b=2"),
            (
                "p.set('b', 'x'); p.set('c', 'y'); p.append('b', 'z'); p.set('b', 'w'); String(p)",
                "b=w&c=y",
            ),
            (
                "var s = new URLSearchParams('z=1&\\uFFFD=2&a=3&z=0&\\uD83D\\uDE00=4&a=5'); s.sort(); String([...s.keys()].map(k => k.length))",
                "1,1,1,1,2,1",
            ),
            ("String([...s.values()])", "3,5,1,0,4,2"),
            (
                "String(new URLSearchParams({ ' *-._~!': 'ü&=+' }))",
                "+*-._%7E%21=%C3%BC%26%3D%2B",
            ),
            (
                "var e = []; new URLSearchParams('a=1&b=2').forEach(function (v, k, o) { e.push(k + v + (o instanceof URLSearchParams)) }); String(e)",
                "a1true,b2true",
            ),
            // Attribute und Operationen sind aufzählbar (WebIDL).
            (
                "String(Object.keys(URLSearchParams.prototype))",
                "size,append,delete,get,getAll,has,set,sort,toString,entries,keys,values,forEach",
            ),
            (
                "typeof URLSearchParams.prototype[Symbol.iterator] + '|' + (URLSearchParams.prototype[Symbol.iterator] === URLSearchParams.prototype.entries)",
                "function|true",
            ),
            (
                "try { p.append('a'); 'kein Fehler' } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "try { URLSearchParams.prototype.get.call(new URL('http://h/'), 'a'); 'kein Fehler' } catch (e) { e.name }",
                "TypeError",
            ),
        ],
    );
    // Der Iterator sieht, was nach seinem Anlegen dazukommt.
    eval(
        &mut page,
        "var l = new URLSearchParams('a=1'); for (const [k, v] of l) { log.push(k + v); \
         if (l.size < 3) l.append(k + 'x', v); }",
    );
    assert_eq!(log(&mut page), "a1,ax1,axx1");
}

/// Die URL-Testdaten der WPT laufen durch die Bindings, wie in
/// `url-constructor.any.js`, `url-origin.any.js`,
/// `url-statics-parse.any.js`, `url-statics-canparse.any.js` und
/// `url-setters.any.js`. Diese Dateien laden die Daten mit `fetch`, das es
/// noch nicht gibt; hier stehen sie im Skript.
#[test]
fn the_wpt_url_test_data_passes_through_the_bindings() {
    let mut page = loaded(PAGE);
    eval(
        &mut page,
        "var failures = []; \
         function runURLTests(tests) { \
           for (const t of tests) { \
             if (typeof t === 'string') continue; \
             const base = t.base !== null ? t.base : undefined; \
             const where = '<' + t.input + '> gegen ' + base; \
             if (t.failure) { \
               try { new URL(t.input, base); failures.push(where + ': kein Fehler'); } \
               catch (e) { if (!(e instanceof TypeError)) failures.push(where + ': ' + e); } \
               if (URL.canParse(t.input, base)) failures.push(where + ': canParse'); \
               if (URL.parse(t.input, base) !== null) failures.push(where + ': parse'); \
               continue; \
             } \
             const url = new URL(t.input, base); \
             for (const key of ['href', 'origin', 'protocol', 'username', 'password', 'host', \
                                'hostname', 'port', 'pathname', 'search', 'hash']) { \
               if (key in t && url[key] !== t[key]) \
                 failures.push(where + ': ' + key + ' ' + url[key] + ' statt ' + t[key]); \
             } \
             if ('searchParams' in t && String(url.searchParams) !== t.searchParams) \
               failures.push(where + ': searchParams ' + url.searchParams); \
             if (!URL.canParse(t.input, base)) failures.push(where + ': nicht canParse'); \
             if (URL.parse(t.input, base).href !== t.href) failures.push(where + ': parse'); \
           } \
         } \
         function runURLSettersTests(all) { \
           for (const [property, cases] of Object.entries(all)) { \
             if (property === 'comment') continue; \
             for (const c of cases) { \
               const url = new URL(c.href); \
               url[property] = c.new_value; \
               for (const [key, value] of Object.entries(c.expected)) { \
                 if (url[key] !== value) failures.push('<' + c.href + '>.' + property + ' = ' + \
                   c.new_value + ': ' + key + ' ' + url[key] + ' statt ' + value); \
               } \
             } \
           } \
         }",
    );
    for (file, runner) in [
        ("urltestdata.json", "runURLTests"),
        ("urltestdata-javascript-only.json", "runURLTests"),
        ("setters_tests.json", "runURLSettersTests"),
    ] {
        let data = testdata::read("wpt", &format!("url/resources/{file}"));
        eval(&mut page, &format!("{runner}({data});"));
        let count = eval(&mut page, "failures.length");
        assert_eq!(
            count,
            "0",
            "{file}:\n{}",
            eval(&mut page, "failures.join('\\n')")
        );
    }
}

#[test]
fn uri_functions_encode_and_decode_utf8() {
    let mut page = loaded(PAGE);
    check(
        &mut page,
        &[
            (
                "encodeURIComponent('a b&c/ä€😀')",
                "a%20b%26c%2F%C3%A4%E2%82%AC%F0%9F%98%80",
            ),
            ("encodeURI('http://h/a b?c=d#e')", "http://h/a%20b?c=d#e"),
            ("decodeURIComponent('%41%c3%a4%2F')", "Aä/"),
            ("decodeURI('%41%2F%23%3f')", "A%2F%23%3f"),
            (
                "try { encodeURIComponent('\\ud800'); 'kein Fehler' } catch (e) { e.name + '|' + (e instanceof URIError) }",
                "URIError|true",
            ),
            (
                "try { decodeURIComponent('%C3'); 'kein Fehler' } catch (e) { e.name }",
                "URIError",
            ),
            (
                "try { decodeURIComponent('%ED%A0%80'); 'kein Fehler' } catch (e) { e.name }",
                "URIError",
            ),
        ],
    );
}
