#!/usr/bin/env python3
"""Generate small first-party seeds; no downloads or third-party font data."""

from pathlib import Path
import struct
import zlib

ROOT = Path(__file__).resolve().parent / "seeds"


def write(target, name, data):
    directory = ROOT / target
    directory.mkdir(parents=True, exist_ok=True)
    (directory / name).write_bytes(data.encode() if isinstance(data, str) else data)


def font():
    # Small synthetic sfnt, following the project's own OpenType unit fixtures.
    head = bytearray(54)
    struct.pack_into(">H", head, 18, 1000)
    struct.pack_into(">H", head, 50, 1)  # long loca offsets
    hhea = bytearray(36)
    struct.pack_into(">hh", hhea, 4, 800, -200)
    struct.pack_into(">H", hhea, 34, 1)
    cmap = struct.pack(">6H", 0, 1, 3, 1, 0, 12)
    # Printable ASCII maps to glyph 1 through the glyph ID array right after
    # idRangeOffset, then the final segment for U+FFFF.
    cmap += struct.pack(">16H", 4, 32 + 2 * 95, 0, 4, 4, 1, 0, 0x7E, 0xFFFF, 0, 0x20, 0xFFFF, 0, 1, 4, 0)
    cmap += struct.pack(">95H", *[1] * 95)
    glyph = struct.pack(">5h2H", 1, 0, 0, 10, 10, 3, 0)
    glyph += bytes([0x31, 0x33, 0x35, 0x23, 10, 10, 10, 0])
    # A family name, so the page target's font library selects this face.
    family = "Fuzz".encode("utf-16-be")
    name = struct.pack(">9H", 0, 1, 18, 3, 1, 0x409, 1, len(family), 0) + family
    tables = {
        b"cmap": cmap, b"glyf": glyph + glyph, b"head": head, b"hhea": hhea,
        b"hmtx": struct.pack(">Hhh", 500, 0, 0), b"loca": struct.pack(">III", 0, len(glyph), 2 * len(glyph)),
        b"maxp": struct.pack(">IH", 0x00005000, 2), b"name": name,
    }
    header = struct.pack(">I4H", 0x00010000, len(tables), 0, 0, 0)
    directory = bytearray()
    body = bytearray()
    for tag, data in sorted(tables.items()):
        offset = 12 + 16 * len(tables) + len(body)
        # This reader deliberately does not require sfnt checksums.
        directory += tag + struct.pack(">III", 0, offset, len(data))
        body += data
        body += b"\0" * (-len(body) % 4)
    return header + directory + body


def runtime_seeds():
    """Operation programs for the runtime models, not JavaScript source."""
    def heap(name, commands):
        write("js-runtime", name, bytes([0]) + bytes(value for command in commands for value in command))

    def objects(name, commands):
        write("js-runtime", name, bytes([1]) + bytes(value for command in commands for value in command))

    def arrays(name, commands):
        write("js-runtime", name, bytes([2]) + bytes(value for command in commands for value in command))

    def conversions(name, commands):
        write("js-runtime", name, bytes([3]) + bytes(value for command in commands for value in command))

    def text_keys(name, commands):
        write("js-runtime", name, bytes([4]) + bytes(value for command in commands for value in command))

    heap("heap-cycle", [
        (1, 0, 2, 0), (1, 1, 1, 0), (2, 0, 0, 1), (2, 1, 0, 0),
        (4, 2, 0, 0), (5, 0, 0, 0), (5, 1, 0, 0), (6, 0, 0, 0),
        (5, 2, 0, 0), (6, 0, 0, 0),
    ])
    heap("heap-strings", [
        (1, 0, 4, 0), (0, 1, 7, 65), (0, 2, 0xD8, 0),
        (2, 0, 0, 1), (2, 0, 1, 2), (5, 1, 0, 0), (5, 2, 0, 0),
        (6, 0, 0, 0), (3, 0, 0, 255), (6, 0, 0, 0),
        (5, 0, 0, 0), (6, 0, 0, 0),
    ])
    heap("heap-nested-scopes", [
        (7, 0, 16, 32), (4, 1, 0, 0), (6, 0, 0, 0), (5, 0, 0, 0),
        (0, 0, 0, 0), (4, 3, 1, 0), (6, 0, 0, 0),
        (5, 1, 0, 0), (5, 3, 0, 0), (6, 0, 0, 0),
    ])
    heap("heap-boundaries", [
        (0, 0, 0, 0), (1, 1, 0, 0), (2, 1, 0, 0), (3, 1, 4, 128),
        (1, 2, 4, 0), (2, 2, 4, 0), (2, 2, 3, 15), (6, 0, 0, 0),
        (4, 0, 15, 0), (5, 1, 0, 0), (6, 0, 0, 0),
    ])

    # Full data descriptors: low three bits are the opcode, bits 3..5 W/E/C.
    objects("object-descriptors", [
        (56, 0, 7, 42), (24, 0, 8, 1), (24, 0, 8, 2),
        (16, 0, 8, 2), (1, 0, 8, 3), (2, 0, 8, 0),
        (56, 0, 8, 2), (0, 0, 9, 0), (5, 0, 0, 0),
        (4, 0, 0, 0), (56, 0, 10, 9), (1, 0, 7, 43),
        (2, 0, 7, 0), (56, 0, 7, 44),
    ])
    objects("object-key-order", [
        (56, 0, key, key) for key in reversed(range(16))
    ] + [
        (2, 0, 8, 0), (56, 0, 8, 33),
        (2, 0, 15, 0), (56, 0, 15, 34),
        (5, 0, 0, 0), (7, 0, 0, 0),
    ])
    objects("object-prototypes", [
        (48, 0, 7, 12), (3, 1, 0, 0), (1, 1, 7, 13),
        (56, 0, 8, 22), (1, 1, 8, 23), (3, 2, 1, 0),
        (3, 0, 2, 0), (4, 1, 0, 0), (3, 1, 0, 0),
        (3, 1, 3, 0), (5, 0, 0, 0), (7, 2, 8, 0),
    ])
    objects("object-utf16-symbols", [
        (62, 0, 13, 2), (62, 0, 14, 3), (62, 0, 15, 1),
        (3, 3, 0, 0), (5, 0, 0, 0), (1, 3, 14, 255),
        (2, 0, 15, 0), (62, 0, 15, 255), (5, 0, 0, 0),
    ])
    arrays("array-sparse-keys", [
        (56, 0, 6, 12), (56, 0, 7, 13), (56, 0, 8, 14),
        (56, 0, 9, 15), (2, 0, 6, 0), (6, 0, 0, 0),
        (8, 1, 10, 9), (56, 1, 6, 42), (3, 1, 0, 8),
        (1, 1, 7, 43), (6, 0, 0, 0),
    ])
    arrays("array-partial-shrink", [
        (56, 0, 0, 1), (24, 0, 2, 2), (56, 0, 3, 3),
        (56, 0, 4, 4), (19, 0, 0, 1), (1, 0, 1, 5),
        (1, 0, 3, 6), (2, 0, 2, 0), (6, 0, 0, 0),
    ])
    arrays("array-error-priority", [(3, 0, 0, 2), (4, 0, 0, 0)] + [
        command for payload in [11, 12, 13, 14, 15, 20, 21, 22, 23, 25, 28]
        for command in [(56, 0, 10, payload), (1, 0, 10, payload)]
    ] + [(11, 0, 0, 2), (2, 0, 10, 0), (6, 0, 0, 0)])
    arrays("array-length-inputs", [(3, 0, 0, payload) for payload in range(29)])
    arrays("array-nonextensible", [
        (56, 0, 0, 1), (5, 0, 0, 0), (3, 0, 0, 7),
        (1, 0, 0, 2), (1, 0, 1, 3), (1, 0, 9, 4),
        (4, 0, 0, 0), (3, 0, 0, 7), (6, 0, 0, 0),
    ])
    conversions("conversion-numbers", [(1, index, 0, 0) for index in range(25)] + [
        (kind, 255, 0, 255) for kind in range(7)
    ])
    conversions("conversion-exact-strings", [
        command for style in range(6)
        for command in [(7, 1, 128, style), (7, 0, 0, style)]
    ] + [(8, 255, 255, radix) for radix in range(3)] + [
        command for exponent in range(7)
        for command in [(11, 255, 127, exponent), (11, 1, 128, exponent)]
    ])
    conversions("conversion-errors", [(9, 0, index, 0) for index in range(18)] + [
        (9, 1, 0, 0), (9, 2, 0, 0), (6, 0, 0, 0), (6, 255, 255, 255),
    ])
    conversions("conversion-whitespace", [(10, index, 0, 0) for index in range(10)] + [
        (199, 0, 0, 2), (200, 255, 255, 2), (201, 1, 255, 255),
        (202, 3, 0, 0), (203, 1, 128, 6),
    ])
    conversions("conversion-ieee", [
        (0, index * 37 % 256, index * 131 % 256, 255 - index)
        for index in range(64)
    ])
    text_keys("text-key-numbers", [(3, index, 0, 0) for index in range(32)])
    text_keys("text-key-indexes", [(6, index, 0, 0) for index in range(21)])
    text_keys("text-key-primitives-symbols", [
        (0, 0, 0, 0), (1, 0, 0, 0), (2, 0, 0, 0), (2, 1, 0, 0),
        (8, 0, 0, 0), (8, 1, 0, 0), (8, 2, 255, 255), (8, 3, 0, 0),
        (3, 1, 0, 0), (6, 2, 0, 0),
    ])
    text_keys("text-key-dyadics", [
        (5, a, b, exponent)
        for exponent in range(9)
        for a, b in [(1, 0), (255, 255), (255, 127), (0, 128)]
    ])
    text_keys("text-key-utf16", [
        (7, 0xD8, 0, 1), (7, 0xDC, 0, 1), (7, 0, 0, 0), (7, 0, 0, 1),
        (7, 0xFE, 0xFF, 2), (7, 0xFF, 0xFF, 2), (7, 0xD8, 0, 16),
    ])
    text_keys("text-key-noncanonical", [
        (9, a, b, style)
        for style in range(8)
        for a, b in [(0, 0), (1, 0), (255, 255), (0, 16)]
    ])
    text_keys("text-key-max-commands", [
        (index, index * 37 % 256, index * 131 % 256, 255 - index)
        for index in range(64)
    ])


def execution_seeds():
    # Raw source also runs under a strict host quota; templates have oracles.
    write("js-execute", "source-loops", "for(;;); while(true){} do {} while(true);")
    write("js-execute", "source-properties", "var a=[1,,3]; let o={a:1,['b']:2};"
          "o.c=a[2]; delete o.a; 'b' in o; 0 instanceof o;")
    write("js-execute", "source-optional", "var o=null; o?.a?.[0] ?? 42;")
    write("js-execute", "source-unsupported", "function f(){} class A{} try { f(); } catch(e) {}")
    write("js-execute", "source-tagged-templates", "function t(s,...v){return s;} t`a${1}b\\u{`;"
          " var o={m(s){return this;}}; o.m`x`; t`a`===t`a`; (function(){return t`y`;})();")
    write("js-execute", "source-annex-b-labels-and-call-targets",
          "a: b: function f(){return g;} { l: function g(){} } f();"
          " try { f() = 1; } catch (e) {} try { for (f() of [1]) ; } catch (e) {}"
          " (function(){ eval('{ function h(){return h;} }'); return h(); })();")
    write("js-execute", "source-using",
          "var l=[]; function r(n){return {[Symbol.dispose](){l.push(n);}};}"
          " { using a=r(1), b=null; for (using c of [r(2)]) ; for (using d=r(3); ; ) break;"
          " try { using e={[Symbol.dispose](){throw 4;}}; throw 5; } catch (x) { l.push(x.suppressed); } }"
          " try { { using f=1; } } catch (x) {} (function(){ using g=r(6); return 7; })();"
          " (async function(){ { await using h=null, i=r(8); } for (await using j of [r(9)]) ; })();")
    write("js-execute", "source-disposable-stack",
          "var l=[]; var s=new DisposableStack(); s.use({[Symbol.dispose](){l.push(1);}});"
          " s.adopt(2,v=>l.push(v)); s.defer(()=>{throw 3;}); s.defer(()=>{throw 4;}); var t=s.move();"
          " try { t.dispose(); } catch (e) { l.push(e.error, e.suppressed); } try { s.use(null); } catch (e) {}"
          " var a=new AsyncDisposableStack(); a.use(null); a.defer(async()=>l.push(5));"
          " a.use({[Symbol.dispose](){l.push(6);}}); a.disposeAsync().then(()=>l.push(a.disposed));"
          " (async function(){ await using b=new AsyncDisposableStack(); b.defer(()=>Promise.reject(7)); })();")
    write("js-execute", "source-syntax-error", "let = ;")
    write("js-execute", "source-widths", "127;128;32768;70000;")
    write("js-execute", "source-constants", "".join(f"{value}.25;" for value in range(300)))
    write("js-execute", "source-utf16le-surrogate", struct.pack("<4H", 0x27, 0xD800, 0x27, 0x3B))
    write("js-execute", "source-functions", "function f(x){return x+1;} f(2);"
          "var g=function inner(v){if(v>0)return inner(v-1);return 0;};g(2);")
    write("js-execute", "source-lazy-loops", "function forever(){for(;;);}"
          "function recur(){return recur();}")
    write("js-execute", "source-function-unsupported", "function f(){return arguments;}"
          "function outer(x){return function(){return x;};}"
          "function defaults(a=1){return a;}"
          "function pending(){try{return 1;}catch(e){return 2;}}")
    write("js-execute", "source-function-calls", "var o={m(x,y){return x+y;},"
          "get v(){return 1;},set v(x){}};o.m(1,2);o?.m?.(3);o.v+=1;")
    for family in range(64):
        write("js-execute", f"template-{family:02}", bytes([family, 127, 128, 8]))
    write("js-execute", "loop-zero", bytes([1, 250, 3, 0]))
    write("js-execute", "loop-break", bytes([2, 8, 3, 8]))
    write("js-execute", "loop-continue", bytes([2, 1, 8, 8]))
    write("js-execute", "unicode-pair", bytes([10, 0xD8, 0, 1]))
    write("js-execute", "unicode-low", bytes([12, 0xDC, 0, 0]))
    write("js-execute", "unicode-high", bytes([12, 0xD8, 0, 0]))
    write("js-execute", "function-recursion-zero", bytes([25, 123, 45, 0]))
    write("js-execute", "function-recursion-eight", bytes([25, 128, 255, 8]))
    write("js-execute", "function-this-absent", bytes([21, 0, 0, 0]))
    write("js-execute", "function-optional-absent", bytes([22, 5, 0, 0]))
    write("js-execute", "function-optional-present", bytes([22, 5, 1, 0]))
    write("js-execute", "function-arguments", bytes([24, 128, 127, 8]))
    write("js-execute", "function-utf16", bytes([26, 0xD8, 0, 1]))
    write("js-execute", "function-callback", bytes([27, 255, 1, 8]))
    write("js-execute", "closure-loop-zero", bytes([37, 250, 7, 0]))
    write("js-execute", "closure-loop-let", bytes([37, 250, 7, 8]))
    write("js-execute", "closure-loop-var", bytes([38, 250, 7, 8]))
    write("js-execute", "closure-loop-const", bytes([39, 250, 7, 8]))
    write("js-execute", "closure-utf16", bytes([62, 0xD8, 0, 0]))
    write("js-execute", "arguments-mapping", bytes([46, 5, 9, 3]))
    write("js-execute", "arguments-deletion", bytes([48, 5, 9, 3]))
    write("js-execute", "default-environment", bytes([52, 5, 9, 3]))
    write("js-execute", "default-tdz", bytes([53, 5, 9, 3]))
    write("js-execute", "source-closures-parameters", "function make(p=1){"
          "return (q,...rest)=>{p+=q;return arguments[0]+p+rest.length;};}"
          "var f=make(2); f(3,4); f(5);")
    write("js-execute", "source-eval-direct", "var g=1; function f(a){ eval('var v=a+g');"
          "{ let b=2; eval('b'); } return v; } f(3); eval('function h(){} {function k(){}}');")
    write("js-execute", "source-eval-conflict", "function f(){ let x; { eval('var x'); } }"
          "try { f(); } catch (e) {} (0,eval)('var y=1'); delete y;")
    write("js-execute", "source-eval-strict", "'use strict'; var s='var x=1; x';"
          "eval(s); eval?.(s); new Function('a','return a')(1);")
    write("js-execute", "source-eval-parameters", "function f(a=eval('var z=2'), b=z)"
          "{ eval('var w'); return typeof w + b; } f();")


def main():
    execution_seeds()
    runtime_seeds()
    write("webidl", "interface", "[Exposed=Window] interface Example { readonly attribute DOMString name; undefined run(optional long x=0); };")
    write("webidl", "types", "dictionary Options { required DOMString name; sequence<long> values; }; typedef (DOMString or long) Choice; callback Handler = undefined (Choice value);")
    write("webidl", "numbers", "0 08 0129 -0Xff 0x 08.5 -.5 .5E-2 1e+ 1... ....5 -Infinity NaN")
    write("webidl", "comments-strings", '/* a /* b */ tail // CR\rstill\u2028here\n"raw\\"next" "multi\nline"')
    write("webidl", "unicode", "\u000c\u00a0\ufeffé🦀 _interface __x -name a-b")
    write("webidl", "unfinished-comments", "/*x" * 1024)
    write("webidl", "invalid-utf8", bytes([0xff, 0xc0, 0xaf, 0, 0xe2, 0x28, 0xa1]))
    write("webidl", "parser-definitions", 'interface mixin M { undefined f(); }; interface X { constructor(); }; X includes M; namespace N { readonly attribute long n; }; enum E {"a","b"};')
    write("webidl", "parser-extended-attributes", '[Exposed=(Window,Worker), Named=(A(B,C))] dictionary D { required DOMString x; sequence<long> values = []; };')
    write("webidl", "parser-deep-types", "typedef " + "sequence<" * 200 + "long" + ">" * 200 + " Deep;")
    write("webidl", "parser-many-members", "interface X {" + "attribute long n;" * 200 + "};")
    write("webidl", "parser-invalid", 'partial interface X { constructor(); }; typedef sequence<> Bad;')
    write("webidl", "index-forward-partials", 'partial interface X { attribute Options options; }; X includes M; partial interface mixin M { undefined run(X value); }; interface X : Base {}; interface Base {}; interface mixin M {}; dictionary Options {};')
    write("webidl", "index-inheritance-cycle", 'interface A : B {}; interface B : A {};')
    write("webidl", "index-typedef-cycle", 'typedef sequence<B> A; typedef FrozenArray<A> B;')
    write("webidl", "index-escaped-names", 'interface _interface {}; partial interface _interface { attribute _interface value; }; interface mixin _mixin {}; _interface includes _mixin;')
    write("webidl", "index-duplicate-definition", 'interface Example {}; dictionary _Example {};')
    write("webidl", "index-unknown-type", 'interface Example { undefined run(Missing value); };')
    write("webidl", "members-valid", 'interface X { constructor(); undefined run(optional long count = 0, DOMString... rest); }; dictionary D { required long value; }; enum E {"on","off"};')
    write("webidl", "members-dictionary-duplicate", 'dictionary A { long value; }; dictionary B : A { long _value; };')
    write("webidl", "members-mixin-collision", 'interface X { attribute long value; }; interface mixin M { undefined value(); }; X includes M;')
    write("webidl", "members-argument-duplicate", 'callback F = undefined (long value, DOMString _value);')
    write("webidl", "members-enum-duplicate", 'enum E {"on","on"};')
    write("webidl", "members-partial-overload", 'interface X { undefined run(); }; partial interface X { undefined run(long value); };')
    write("webidl", "members-variadic-not-last", 'interface X { undefined run(long... values, long other); };')
    write("webidl", "members-reserved-name", 'interface X { static attribute long prototype; };')
    write("webidl", "types-annotated-generics", 'interface Item {}; typedef [Tag] FrozenArray<sequence<[Element] Item?>> Values; interface X { readonly attribute Values values; };')
    write("webidl", "types-attribute-alias", 'typedef sequence<long> Values; interface X { attribute Values value; };')
    write("webidl", "types-nullable-alias", 'typedef long? Maybe; typedef Maybe? Invalid;')
    write("webidl", "types-union-nullable", 'typedef (long? or DOMString?) Invalid;')
    write("webidl", "types-constant-alias", 'typedef DOMString Text; interface X { const Text invalid = 1; };')
    write("webidl", "types-nullable-dictionary", 'dictionary D {}; callback F = undefined (D? value);')
    write("webidl", "types-promise-attribute", 'typedef Promise<long> P; interface X { attribute P value; };')
    write("webidl", "types-union-any-alias", 'typedef any A; typedef (A or DOMString) Invalid;')



    write("html", "document", "<!doctype html><table><tr><td>x</table><template><p>y</template>")
    write("html", "text-modes", "<textarea>&amp;</textarea><script>'<&'</script><svg><title>x</title></svg>")
    write("html", "declarative-shadow", "<!doctype html><div><template shadowrootmode=open><p>"
          "<template shadowrootmode=closed shadowrootdelegatesfocus>x</template></p>"
          "<template shadowrootmode=open>y</template></template><table><template shadowrootmode=open>"
          "</template></table><slot></slot></div>")
    write("css", "stylesheet", "@layer a { div:nth-child(2n+1) { color: red; width: 10px } }")
    write("css", "selector", ":is(div, span) > a[href^='https:']:not(.hidden)")
    write("url", "absolute", "https://user:pass@example.test:443/a/../b?q=%FF#part")
    write("url", "relative", "../%2e%2e/c?x=a+b&y=%E2%82%AC")
    write("xml", "document", "<?xml version='1.0'?><a xmlns='urn:test'><b x='&amp;'/></a>")
    write("xml", "entity", "<!DOCTYPE a [<!ENTITY x 'text'>]><a>&x;</a>")
    write("xml", "serialize", "<!DOCTYPE p:a SYSTEM 'a.dtd'><?pi data?><p:a xmlns:p='urn:p' xmlns='urn:d'"
          " p:x='&lt;&#9;&#13;&quot;'><b xmlns=''>t&gt;<![CDATA[c]]></b><!--k--><p:c xml:lang='de'/></p:a>")
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 1, 1, 8, 6, 0, 0, 0))
    png += chunk(b"IDAT", zlib.compress(b"\0\xff\0\0\xff")) + chunk(b"IEND", b"")
    write("png", "red-pixel", png)
    write("png", "truncated", png[:20])
    # Self-authored 1x1 GIF: palette black/white, LZW Clear/black/End.
    gif = b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff"
    gif += b",\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0;"
    write("gif", "black-pixel", gif)
    write("gif", "truncated", gif[:20])
    write("deflate", "zlib", zlib.compress(b"abc" * 20))
    compressor = zlib.compressobj(wbits=-15)
    write("deflate", "raw", compressor.compress(b"abc" * 20) + compressor.flush())
    write("font", "synthetic-sfnt", font())
    write("font", "truncated-collection", b"ttcf\0\x01\0\0\0\0\0\x01")
    write("json", "document", '{"a":[null,true,false,-1.5e2,"\\uD834\\uDD1E"]}')
    write("json", "truncated", '{"a":[1,')
    for selector in range(40):
        write("encoding", f"encoding-{selector:02}", bytes([selector]) + b"a\xe2\x82\xac\xff\0\x1b$B")
    write("unicode", "combining", "e\u0301 A\u030a\r\n\U0001f600")
    write("unicode", "idna", "xn--bcher-kva.example")
    write("js", "script", '"use strict";\n'
          "class A extends Object { #x = 1; static #y; static { this.z = 2; } get x() { return this.#x; }"
          " set x(v) { this.#x = v; } static m() { return #y in A; } }\n"
          "async function* g(a, [b, c] = [], {d, ...e} = {}) { for await (const x of a) yield* x;"
          " await using r = null; }\n"
          "label: for (let i = 0, j; i < 10; i++) { if (i % 2) continue label; else break label; }\n"
          "const f = async (x = 1, ...y) => ({ x, y, [`k${x}`]: /a[b-c]+/giu.test?.(`t${y}`) ?? 0n, n: 0x1_0 + .5e-3 });\n"
          'try { throw new Error("x"); } catch ({ message }) {} finally { switch (f) { case 1: default: } }\n')
    write("js", "module", 'import def, * as ns from "./a.js" with { type: "json" };\n'
          'import { a as b, "c d" as e } from "./b.js";\n'
          'export { b as other, e as "f g" };\n'
          'export * as all from "./c.js";\n'
          "export default class { static async *[Symbol.iterator]() {} }\n"
          'export const h = await import("./d.js", { with: { type: "json" } });\n'
          "using u = null;\n"
          "await using v = null;\n"
          "export let i = import.meta.url;\n")
    write("js", "annex-b", "<!-- comment\n"
          "var x = 010 + 08; with (Math) { if (x) function f() {} else ; }\n"
          "l: function g() {}\n"
          "--> comment\n"
          "a = { __proto__: null, __proto__() {} };\n"
          "for (var k = 0 in {}) ;\n")
    write("js", "early-error", '"use strict"; function f(a, a) {}')
    write("js", "deep", "(" * 300 + "a" + ")" * 300)
    write("js", "utf16le-surrogate", struct.pack("<8H", *b"x = '", 0xD800, *b"';"))
    write("js", "regexp", r"(?<a>x)|(?<a>[\p{L}--\q{ab|c}])\k<a>{2,3}?(?i-m:\u{1F600}.)(?<=\b[^\d])\1")

    def regexp(name, flags, pattern, subject):
        # Flags as bits in the order dgimsuvy, then pattern, NUL, subject (src/regexp.rs).
        bits = sum(1 << "dgimsuvy".index(flag) for flag in flags)
        write("regexp", name, bytes([bits]) + pattern.encode() + b"\0" + subject.encode())
    regexp("groups", "dg", r"(?<x>a)|(b)\k<x>", "xaby")
    regexp("unicode-case", "iu", r"\u{1F600}|[^\p{Lu}]", "A\U0001f600b")
    regexp("class-sets", "v", r"[\p{L}--[a-z]]+|\q{ab|c}", "abc\u00c4\u00d6")
    regexp("lookaround", "y", r"(?<=a)b\1(c)?(?!d)", "abc")
    regexp("quantifiers", "s", r"(a|ab)*?c{2,3}.$", "ababccc\n")
    regexp("multiline", "gm", r"^\w+\b|\B$", "one\ntwo\r\nthree")
    regexp("modifiers", "", r"(?i:a)(?-i:B)", "AB")
    regexp("invalid", "", r"(?<a>x)(?<a>y)", "xy")
    regexp("backtracking", "", r"(a*)*b", "a" * 30)
    regexp("properties", "iv", r"\p{sc=Grek}+|[\p{RGI_Emoji}--\q{\u{1F600}}]|\P{scx=Latn}\p{Emoji_Presentation}",
           "\u00b5\u03b1\U0001f600\U0001f468\u200d\U0001f469\u200d\U0001f467x\u231a")

    def bigint(name, control, a, b):
        # Signs in bits 0 and 1, shift in bits 2 to 7, the length of a as two bytes, low first,
        # then a and b (src/bigint.rs).
        write("bigint", name, bytes([control]) + struct.pack("<H", len(a)) + a + b)
    bigint("small", 1 | 5 << 2, b"\x12\x34", b"\x05")
    bigint("zero-divisor", 2 | 3 << 2, b"\xff" * 9, b"")
    bigint("long-division", 1 << 2, b"\x80" + b"\x00" * 16, b"\xff" * 9)
    bigint("signs", 3 | 63 << 2, b"\xff" * 17, b"\x80" * 9)
    bigint("near-number", 1, b"\x20\x00\x00\x00\x00\x00\x01", b"\x01")

    def date(name, control, parameter, time, clock, text):
        # Zone, raw time and raw clock in the control byte, the zone parameter as two bytes,
        # time and clock as eight bytes each, low first, then the text (src/date.rs).
        time = struct.pack("<d", time) if control & 4 else struct.pack("<q", time)
        clock = struct.pack("<d", clock) if control & 8 else struct.pack("<q", clock)
        write("date", name, bytes([control]) + struct.pack("<H", parameter) + time + clock + text)
    now = 1577977445123
    date("iso", 0, 0, 0, now, b"2020-01-02T15:04:05.123Z")
    date("local-text", 1, 117, now, now, b"Thu Jan 02 2020 20:34:05 GMT+0530 (India)")
    date("legacy", 2, 2 * 1439, -1, now, b"1/2/2020, 3:04:05 PM")
    date("edges", 1, 0, -8640000000000000, now, b"+275760-09-13T00:00:00.000Z")
    date("identifier", 3, 0, 253402300799999, now, b"-23:59:59.999999999")
    date("raw", 4 | 8, 0, -0.0, float("nan"), b"Sat, 13 Sep 275760 00:00:00 GMT")

    def arraybuffer(name, length, extra, resizable, steps):
        # Length, extra maximum and resizability, then eleven bytes per step: the step (bits 3 and
        # 4 choose the kind of Number), the element type (bit 7 for little-endian), an offset and
        # eight value bytes, low first (src/arraybuffer.rs).
        data = bytes([length, extra, resizable])
        for op, kind, offset, value in steps:
            data += bytes([op, kind, offset]) + value
        write("arraybuffer", name, data)
    pi = struct.pack("<d", 3.141592653589793)
    arraybuffer("every-type", 16, 0, 0, [(0, kind, 3, struct.pack("<q", -5 << 4)) for kind in range(11)]
                + [(1, kind | 128, 2, bytes(8)) for kind in range(11)])
    arraybuffer("floats", 8, 0, 0, [(1 << 3, 8 | 128, 0, pi), (3 << 3, 8, 2, bytes([5]) + bytes(7)),
                                    (3 << 3, 9, 4, bytes([10]) + bytes(7)), (1 << 3, 10, 0, pi)])
    arraybuffer("resize", 4, 20, 1, [(5, 0, 2, b"\x41" * 8), (2, 0, 22, bytes(8)), (6, 0, 3, b"\x41" * 8),
                                     (2, 0, 1, bytes(8)), (4, 1, 22, b"\x41" * 8)])
    arraybuffer("transfer", 8, 8, 1, [(3, 129, 9, b"\x40" * 8), (3, 1, 30, b"\x40" * 8),
                                      (3, 0, 0, b"\x41" * 8), (0, 0, 0, bytes(8)), (7, 128, 7, b"\x41" * 8)])
    arraybuffer("bigints", 8, 0, 0, [(0, 6, 0, struct.pack("<q", -1)), (0, 7 | 128, 0, struct.pack("<q", 1 << 62)),
                                     (0, 6 + 11 * 10, 0, struct.pack("<q", -(1 << 63)))])
    typed = 0x20  # bit 5 of the step: the steps with typed arrays
    minus = struct.pack("<q", -5 << 4)
    arraybuffer("typed-arrays", 16, 8, 1, [
        step for kind in (0, 5, 6, 8, 10) for step in [
            (typed, kind | 128, 8, bytes([3]) * 8), (typed | 1, kind, 1, minus), (typed | 2, kind, 12, bytes([25]) * 8),
            (typed | 3, kind, 11, bytes([9]) * 8), (typed | 6, 1, 0, bytes(8)), (typed | 7, 9, 1, bytes([0x1b]) * 8),
        ]])
    arraybuffer("typed-resize", 16, 8, 1, [
        (typed, 133, 4, bytes([3]) * 8), (typed | 1, 1, 0, struct.pack("<q", 300 << 4)), (2, 0, 2, bytes(8)),
        (typed | 2, 1, 0, bytes(8)), (typed | 4, 1, 0, bytes(8)), (2, 0, 20, bytes(8)), (typed | 4, 0, 30, bytes(8)),
        (typed | 5, 1, 9, bytes([15]) * 8), (3, 0, 0, b"\x41" * 8), (typed, 2, 0, bytes([3]) * 8)])
    def weak(name, steps):
        # Four bytes per step: the kind (modulo 12, 11 ends a round), a slot, a second slot or a
        # WeakRef, and switches (src/weak.rs).
        write("weak", name, b"".join(bytes(step) for step in steps))
    weak("keys-and-refs", [(0, 0, 0, 0), (0, 1, 0, 0), (3, 0, 1, 0), (4, 1, 0, 8), (7, 0, 0, 0), (7, 1, 1, 0),
                           (9, 1, 2, 16 | 8), (11, 0, 0, 0), (2, 0, 0, 0), (2, 1, 0, 0), (11, 0, 0, 0),
                           (8, 2, 0, 0), (8, 3, 1, 0)])
    weak("ephemeron-chain", [(0, 0, 0, 0), (0, 1, 0, 0), (1, 2, 0, 0), (4, 0, 1, 8), (4, 1, 2, 9), (7, 1, 0, 0),
                             (7, 2, 1, 0), (9, 2, 0, 1), (2, 1, 0, 0), (2, 2, 0, 0), (11, 0, 0, 0), (8, 3, 0, 0),
                             (8, 4, 1, 0), (2, 0, 0, 0), (11, 0, 0, 0), (8, 5, 0, 0), (2, 3, 0, 0), (2, 4, 0, 0),
                             (2, 5, 0, 0)])
    weak("registries", [step for slot in range(8) for step in [(slot % 2, slot, 0, 0), (9, slot, slot * 8 + 7, 16 | slot)]]
         + [(10, 1, 0, 0), (10, 3, 0, 1), (2, 0, 0, 0), (2, 2, 0, 0), (2, 5, 0, 0), (11, 0, 0, 0),
            (0, 0, 0, 0), (9, 0, 1, 8), (2, 1, 0, 0), (11, 0, 0, 0), (2, 0, 0, 0)])
    weak("sets-and-errors", [(4, 0, 0, 0), (7, 0, 0, 0), (9, 0, 0, 0), (10, 0, 0, 0), (0, 0, 0, 0), (9, 0, 0, 8),
                             (6, 0, 0, 0), (6, 0, 0, 0), (1, 1, 0, 0), (6, 1, 0, 0), (6, 0, 0, 1), (5, 0, 0, 0),
                             (4, 1, 0, 9), (5, 1, 0, 1), (7, 1, 3, 0), (2, 1, 0, 0), (11, 0, 0, 0), (8, 2, 3, 0)])
    # Both run with forced GC (byte sum divisible by 8): a held value that only the record keeps
    # is lost once its callback ran, and a lost value can be a target with its own callback.
    weak("lost-held-value", [(1, 2, 0, 3), (1, 0, 0, 0), (7, 0, 0, 0), (9, 2, 0, 45), (0, 2, 0, 0), (0, 0, 0, 0)])
    weak("lost-target-cascade", [(0, 0, 0, 0), (0, 1, 0, 0), (9, 1, 0, 0), (0, 0, 0, 0), (9, 4, 0, 0), (1, 0, 0, 0),
                                 (9, 0, 0, 0), (9, 0, 1, 8), (11, 0, 0, 0), (0, 0, 0, 0), (0, 9, 0, 0)])
    # With forced GC the target is emptied before a cleanup job runs; unregister still finds it.
    weak("unregister-emptied", [(0, 0, 0, 0), (0, 1, 0, 0), (9, 0, 8, 16), (2, 0, 0, 0), (0, 2, 0, 0), (0, 3, 0, 0),
                                (0, 4, 0, 0), (10, 1, 0, 0)])
    def atomics(name, header, steps):
        # Lengths, extra maximum and growth, then twelve bytes per step: the operation (modulo 13),
        # the element type with switches, an index, switches for the value and eight value bytes,
        # low first (src/atomics.rs).
        data = bytes(header)
        for op, kind, position, flags, value in steps:
            data += bytes([op, kind, position, flags]) + struct.pack("<q", value)
        write("atomics", name, data)
    atomics("read-modify-write", (3, 2, 1), [(op, 4, 1, 0, 5 + op) for op in range(9)]
            + [(0, 6, 1, 1, -5), (0, 6, 1, 0, -5), (0, 0x80, 0, 0, 1), (0, 4, 11, 0, 1), (7, 4, 0x82, 0, 0)])
    atomics("every-type", (4, 0, 0), [(index % 9, index // 6, 3, (0, 2, 4, 6, 0x11, 0xF0)[index % 6],
                                       -0x123456789ABCDEF1) for index in range(48)])
    atomics("grow-and-slice", (1, 4, 1), [(9, 0, 20, 0, 0), (8, 1, 19, 0, 7), (9, 0, 12, 0, 0), (9, 0x40, 30, 0, 0),
                                          (12, 0, 4, 0, 30), (12, 0, 0x2f, 8, 0), (12, 0x40, 4, 8, 0),
                                          (9, 0, 40, 0, 0), (0, 6, 4, 1, 1 << 62)])
    atomics("wait-and-notify", (2, 0, 0), [(10, 4 | 0x10, 2, 8, 0), (10, 6 | 0x20, 1, 8, 0), (10, 4, 2, 8, 0),
                                           (10, 4 | 0x30, 2, 8, 0), (10, 4 | 0x10, 3, 0, 1), (10, 0x44, 0, 8, 0),
                                           (11, 4, 2, 0x10, 0), (11, 6, 1, 8, 0), (11, 0x44, 2, 8, 0),
                                           (11, 2, 0, 8, 0), (10, 4 | 0x10, 0x87, 8, 0), (11, 4, 0x85, 0x40, 0)])
    def sha256(name, control, message):
        # The first byte splits the message for update(): bits 0-1 the kind, bits 2-7 a fixed
        # length (src/sha256.rs).
        write("sha256", name, bytes([control]) + message)
    sha256("empty", 0, b"")
    sha256("abc", 3, b"abc")
    sha256("padding-edge", 1 | 54 << 2, bytes(range(56)))
    sha256("two-blocks", 2, b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq" * 3)
    sha256("blocks", 1 | 63 << 2, bytes(index * 37 % 256 for index in range(1000)))
    def code_cache(name, source, changes=b""):
        # Bit 0 of the first byte: 0 compares fresh, stored and loaded runs; 1 changes the stored
        # entry after a zero byte, three bytes per change (src/code_cache.rs).
        if changes:
            write("code-cache", name, b"\x01" + source.encode() + b"\x00" + changes)
        else:
            write("code-cache", name, b"\x00" + source.encode())
    code_cache("functions", "function f(a, b = 2, ...c) { return a + b + c.length; } f(1)")
    code_cache("closures", "function outer() { let n = 0; return () => ++n; } var g = outer(); g(); g()")
    code_cache("classes", "class A { #x = 1; static s = 2; get x() { return this.#x; } static { A.t = 3; } }"
               " class B extends A { constructor() { super(); } } class C extends B {} new C().x + String(C)")
    code_cache("generators", "function* g() { yield 1; yield* [2, 3]; } async function f() { await 1; }"
               " async function* h() { yield 1; } [...g()].length")
    code_cache("eval-and-with", "var x = 1; function f() { var y = 2; return eval('x + y'); }"
               " with ({ z: 3 }) { f() + z }")
    code_cache("literals", "[1.5, 123n ** 3n, 'text', /a(b)?c/gu.exec('abc'), `t${1}`].length")
    code_cache("tail-calls", "'use strict'; function t(n) { return n ? t(n - 1) : 0; } t(100)")
    code_cache("tagged-templates", "function t(s, ...v) { return s.raw.join() + v.length; }"
               " var o = { m(s) { return this === o; } }; function f() { return t`x`; }"
               " [t`a${1}b\\u{`, o.m`y`, f() === f(), String.raw`\\n${2}`].join()")
    code_cache("annex-b-labels-and-call-targets", "l: function f() { return 1; }"
               " var r = []; { m: function g() { return 2; } r.push(g()); }"
               " try { f()++; } catch (e) { r.push(e.name); } r.push(f(), typeof g); r.join()")
    code_cache("using", "var l = []; function r(n) { return { [Symbol.dispose]() { l.push(n); } }; }"
               " async function f() { await using x = null, y = r(9); }"
               " { using a = r(1), b = null; for (using c of [r(2)]) ;"
               " try { using d = { [Symbol.dispose]() { throw 3; } }; throw 4; }"
               " catch (e) { l.push(e.error, e.suppressed); } } l.join()")
    code_cache("changed-constants", "var g = function (a) { return [a, typeof a]; }; g(1)",
               bytes([20, 0, 0, 40, 0, 0xFF, 60, 0, 1]))
    code_cache("changed-code", "function f(a) { return a + 1; } f(1)", bytes([5, 0, 0x7F, 9, 0, 0x80]))
    def pre_check(name, control, source):
        # Bit 0 module, bit 1 UTF-16LE, bits 2-3 smallest body, bits 4-6 deepest body, bit 7
        # keeps `(function` whole (src/pre_check.rs); 0x70 pre-checks every body that can be.
        data = source.encode("utf-16-le", "surrogatepass") if control & 2 else source.encode()
        write("js-pre-check", name, bytes([control]) + data)
    pre_check("closures", 0x70, "function f(a, b = 2) { var c = a + b; return function g() { return c; }; }"
              " var h = (x) => { return () => this.y + x; };")
    pre_check("classes", 0x70, "class A extends Object { #p = 1; constructor() { super(); }"
              " m() { return () => super.m + this.#p; } static { var s = () => { return this; }; } }")
    pre_check("eval-and-with", 0x70, "function f(a) { return () => { return eval('a') + arguments[0]; }; }"
              " function g(o) { with (o) { return function () { return x; }; } }")
    pre_check("generators", 0x70, "function* g() { yield function* () { yield 1; }; }"
              " async function* h() { for await (const x of y) { yield () => x; } }")
    pre_check("using", 0x70, "function f(a) { using b = a; { using c = null; } for (using d of a) ; }"
              " async function g() { await using e = null; for (await using h of []) { using i = h; } }")
    pre_check("early-error", 0x70, "function f() { 'use strict'; with (a) {} }")
    pre_check("spread-after-body", 0x70, "function f() { [...(a), ]; } [...b] = c;")
    pre_check("module", 0x71, "import { a } from 'x'; export default function () { return () => a + import.meta.url; }"
              " await 1; export async function h() { await 2; }")
    pre_check("thresholds", 0x24, "function f() { return 1; } function g() { return [[[[[[[[1]]]]]]]]; }"
              " function h() { var a = 1, b = 2, c = 3; return function () { return a + b + c; }; }")
    pre_check("utf16le", 0x72, "function f() { return '\ud800'; }")
    pre_check("immediate", 0xF0, "(function () { var a = 1; return function () { return a; }; })();"
              " !function () { return this; }();")
    part = b"\x1f\x1f"  # PART_SEPARATOR in src/lib.rs
    write("page", "document", "<!doctype html><style>@media (max-width: 400px) { p { margin: 0 } }"
          " p { border: 2px dashed red; padding: 4px; font-style: italic }"
          " div { overflow: scroll; height: 20px }</style><p>Text <b>bold</b></p><div>x<br>y</div>")
    write("page", "resources", b"<!doctype html><link rel=stylesheet href=1.css><p>Text</p><img src=2.png>"
          + part + b'@import "3.css"; img { width: 10px; height: 10px }' + part + png
          + part + b"p { background: rgb(0, 128, 0) }")
    write("page", "xhtml", '<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml">'
          "<head><style>p { color: blue }</style></head><body><p>x</p></body></html>")
    write("page", "charset", b"<meta charset=windows-1252><link rel=stylesheet href=1><p>\xe9</p>"
          + part + b'p::after { content: "\xfc" }')
    # page-scripts: Seiten mit Skripten auf der virtuellen Uhr (src/page_scripts.rs).
    write("page-scripts", "dom", "<!doctype html><style>.b { color: green } div { margin: 4px }</style>"
          "<p id=p class=a>Text <b>fett</b></p><ul><li>1<li>2</ul><script>"
          "var p = document.getElementById('p'), log = [];"
          "p.textContent = 'Neu'; p.setAttribute('title', 'x'); p.removeAttribute('class');"
          "for (var li of document.querySelectorAll('ul > li')) li.append(document.createTextNode('!'));"
          "var d = document.createElement('div'); d.id = 'd'; document.body.insertBefore(d, p);"
          "d.addEventListener('ping', function (e) { log.push(e.type, e.eventPhase); e.stopPropagation(); });"
          "document.body.addEventListener('ping', function () { log.push('body'); }, true);"
          "d.dispatchEvent(new Event('ping', { bubbles: true }));"
          "Promise.resolve().then(function () { p.className = 'b'; });"
          "queueMicrotask(function () { d.textContent = log.join(); });"
          "setTimeout(function () { d.appendChild(p.cloneNode(true)); }, 10);"
          "document.addEventListener('DOMContentLoaded', function () { document.title = document.readyState; });"
          "addEventListener('load', function () { p.remove(); });</script>")
    write("page-scripts", "external", b"<!doctype html><script src=1.js></script><script src=2.js defer></script>"
          b"<script src=3.js async></script><script type=module src=4.mjs></script><p id=p>x</p>"
          + part + b"var order = ['eins']; document.write('<i>geschrieben</i>');"
          + part + b"order.push('defer', document.readyState);"
          + part + b"order.push('async');"
          + part + b"import { wert } from './5.mjs'; order.push('modul', wert, import.meta.url);"
          b" document.getElementById('p').textContent = order.join(' ');"
          + part + b"export const wert = await Promise.resolve(5);")
    write("page-scripts", "endless", "<!doctype html><p>x</p><script>var n = 0;"
          "(function f() { n++; setTimeout(f); for (var i = 0; i < 1000; i++); })();"
          "(function g() { queueMicrotask(g); })();</script>"
          "<script>setInterval(function () { document.body.append(n); }, 4); for (;;) {}</script>")
    write("page-scripts", "errors", "<!doctype html><script>onerror = function (m) { document.title = m; };"
          "addEventListener('unhandledrejection', function (e) { e.preventDefault(); });"
          "reportError(new TypeError('a')); Promise.reject(1); new Promise(function (_, r) { r(2); });"
          "setTimeout('throw 3'); setTimeout(function () { null.x; }, 1);</script>"
          "<script src=9.js onerror=\"this.title = 'fehlt'\"></script><script>throw new RangeError('b')</script>"
          "<script>function (</script><p>ok</p>")
    write("page-scripts", "write", b"<!doctype html><p>1<script>var log = [];"
          b"document.write('2<b', '>3</b><script>log.push(document.currentScript.id || 0);"
          b"document.writeln(\"4\")<\\/script>');"
          b"document.write('<script src=1.js><\\/script>&am'); document.write('p;5');"
          b"log.push(typeof eins)</script>6<script>log.push(typeof eins);"
          b"document.write('<script defer src=2.js><\\/script><script async src=3.js><\\/script>')</script>"
          b"<table><tr><script>document.write('<td>7</td>')</script></table>"
          + part + b"var eins = 1; log.push('blockiert'); document.write('<i>8</i>')"
          + part + b"log.push('defer')"
          + part + b"log.push('async')")
    write("page-scripts", "open", b"<!doctype html><p>alt<script>var log = [];"
          b"setTimeout(function () { document.open(); log.push(document.readyState, document.childNodes.length);"
          b"document.write('<!doctype html><p>neu<script src=1.js><\\/script>"
          b"<script defer src=2.js><\\/script><script async src=3.js><\\/script>');"
          b"document.close(); log.push(document.readyState);"
          b"document.addEventListener('DOMContentLoaded', function () { log.push('dcl'); });"
          b"addEventListener('load', function () { log.push(document.readyState);"
          b"setTimeout(function () { document.write('<b>wieder</b>'); log.push(document.readyState); }); });"
          b"});</script>"
          + part + b"log.push('blockiert')"
          + part + b"log.push('defer')"
          + part + b"document.write('weg'); log.push('async')")
    write("page-scripts", "handlers", "<!doctype html><body><p id=p>x</p><script>var log = [];"
          "var p = document.getElementById('p');"
          "document.body.onerror = function (message, source, line, column, error) {"
          " log.push('fehler', error.message); return true; };"
          "document.onreadystatechange = function () { log.push(document.readyState); };"
          "onunhandledrejection = function () { return false; }; Promise.reject(1);"
          "onload = function () { log.push('load'); p.onclick = function (e) { log.push(this.id); return false; };"
          " p.addEventListener('click', function () { log.push('danach'); });"
          " var e = new Event('click', { cancelable: true }); p.dispatchEvent(e);"
          " p.onclick = null; p.dispatchEvent(new Event('click')); log.push(e.defaultPrevented); };"
          "</script><script>throw new Error('x')</script>")
    write("page-scripts", "attributes", "<!doctype html>"
          "<body onload=\"log.push('load', typeof getElementById);"
          " document.getElementById('p').dispatchEvent(new Event('click', { bubbles: true }))\""
          " onerror=\"{\">"
          "<form id=f><input id=p form=f onclick=\"log.push(this.id, typeof elements, kopf)\"></form>"
          "<p id=q onclick=\"}\"></p><script>var log = []; document.getElementById('f').kopf = 'f';"
          "var q = document.getElementById('q'); log.push(q.onclick);"
          "q.setAttribute('onclick', 'return false'); q.removeAttribute('onclick');"
          "document.body.setAttribute('onclick', 'log.push(event.type)');"
          "document.write('<body onpageshow=\"x\">');</script>")
    write("page-scripts", "reflection", "<!doctype html><body><a id=a href=\"x?q#h\">t<b>u</b></a>"
          "<table><tr><td id=c colspan=5000></table><script>var log = [];"
          "var a = document.getElementById('a');"
          "log.push(a instanceof HTMLAnchorElement, a.text, a.pathname, a.hash);"
          "a.port = '8'; a.protocol = 'http'; log.push(a.href);"
          "var i = document.createElement('input'); i.type = 'RANGE'; i.maxLength = 3;"
          "log.push(i.type, i.getAttribute('maxlength'));"
          "try { i.maxLength = -1; } catch (e) { log.push(e.name); }"
          "log.push(document.getElementById('c').colSpan);"
          "var d = document.createElement('div'); d.hidden = 'until-found'; d.tabIndex = 2; d.dir = 'RTL';"
          "log.push(d.hidden, d.tabIndex, d.dir);"
          "var s = document.createElement('script'); s.async = false; s.text = 'log.push(\"lief\")';"
          "document.body.appendChild(s);"
          "log.push(HTMLScriptElement.supports('module'), document.createElement('x-y').constructor.name,"
          " document.createElement('blink').constructor.name);"
          "document.fgColor = 'red'; log.push(document.body.text);</script>")
    write("page-scripts", "tokens", "<!doctype html><body><p id=p class=\"a b\" data-x-y=1 title=t>x</p>"
          "<a href=x name=n rel=noopener>a</a><form name=f></form><img><script>var log = [];"
          "var p = document.getElementById('p'), l = p.classList, m = p.attributes;"
          "l.add('c'); l.toggle('a'); l.replace('b', 'z'); log.push(p.className, l.length, l.contains('c'));"
          "try { l.add(''); } catch (e) { log.push(e.name); }"
          "p.dataset.neuWert = 2; delete p.dataset.xY; log.push(p.getAttribute('data-neu-wert'),"
          " Object.keys(p.dataset).join('+'));"
          "var t = m.title; p.removeAttribute('title'); t.value = 'los'; p.setAttributeNode(t);"
          "var n = document.createAttributeNS('urn:x', 'q:k'); n.value = 'v'; m.setNamedItemNS(n);"
          "log.push(m.length, p.title, n.ownerElement === p, m[0].compareDocumentPosition(t));"
          "log.push(document.links.length, document.anchors[0].relList.supports('noopener'),"
          " document.forms.f === document.getElementsByName('f')[0], document.images.length);"
          "</script>")
    write("page-scripts", "interaction", "<!doctype html><body><div id=d><p>a</p></div>"
          "<input type=checkbox id=c><input type=radio name=r id=r1 checked><input type=radio name=r id=r2>"
          "<button id=b>b</button><a id=l href=#z>l</a><script>var log = [];"
          "var d = document.getElementById('d');"
          "d.innerHTML = '<table><td>1<script>log.push(\"nie\")<\\/script></table><b>x';"
          "log.push(d.children.length, d.querySelectorAll('td').length);"
          "d.insertAdjacentHTML('beforeend', '<i>i</i>'); d.firstChild.outerHTML = '<span>s</span>';"
          "log.push(d.innerHTML);"
          "var c = document.getElementById('c');"
          "c.onchange = function () { log.push(window.event.type, c.checked); }; c.click();"
          "document.getElementById('r2').click(); log.push(document.getElementById('r1').checked);"
          "document.getElementById('b').focus(); log.push(document.activeElement.id);"
          "var e = document.createEvent('MouseEvents');"
          "e.initMouseEvent('click', true, true, window, 1, 0, 0, 0, 0, false, false, false, false, 0, null);"
          "c.dispatchEvent(e); log.push(c.checked, new KeyboardEvent('keydown', { key: 'a' }).key,"
          " new CustomEvent('x', { detail: 3 }).detail);"
          "onhashchange = function () { log.push(location.hash); };"
          "document.getElementById('l').click();"
          "</script>")
    write("page-scripts", "forms", "<!doctype html><body><form id=f><input name=t value=a>"
          "<input type=radio name=r checked><input type=radio name=r checked id=r2>"
          "<select name=s><option>x<option selected>y</select><textarea name=ta>z</textarea>"
          "<output name=o>o</output><button id=b>b</button></form>"
          "<meter id=m value=3 max=2></meter><script>var log = [];"
          "var f = document.getElementById('f'), e = f.elements;"
          "f.onsubmit = function (ev) { log.push(ev.submitter.id); ev.preventDefault(); };"
          "f.onreset = function () { log.push('reset'); };"
          "log.push(e.length, e.r.length, document.getElementById('r2').checked, e.s.value);"
          "e.t.value = 'Hallo'; e.t.setRangeText('X', 1, 3, 'select');"
          "log.push(e.t.value, e.t.selectionStart, e.t.selectionEnd);"
          "e.t.onselect = function () { log.push('select'); }; e.t.select();"
          "e.s.add(new Option('n', 'w', false, true), 0);"
          "log.push(e.s.selectedIndex, e.s.options.length);"
          "e.ta.value = 'neu'; e.o.value = 'p'; f.requestSubmit(document.getElementById('b'));"
          "f.reset(); log.push(e.t.value, e.ta.value, e.o.value, e.s.value,"
          " document.getElementById('m').value);"
          "</script>")
    write("page-scripts", "inserted", "<!doctype html><div id=a></div><script>"
          "var a = document.getElementById('a'), s = document.createElement('script');"
          "s.textContent = 'window.eingefuegt = a.children.length; a.setAttribute(\"data-x\", \"1\")';"
          "a.appendChild(s); var t = document.createElement('table');"
          "for (var r = 0; r < 20; r++) { var row = t.appendChild(document.createElement('tr'));"
          " row.appendChild(document.createElement('td')).textContent = r; }"
          "a.after(t); a.setAttribute('style', 'border: 2px solid blue');"
          "var m = document.createElement('script'); m.setAttribute('type', 'module');"
          "m.textContent = 'window.modul = import.meta.url'; document.head.append(m);"
          "var c = s.cloneNode(true); c.textContent = 'window.kopie = 1'; document.body.append(c);"
          "document.body.append(String(window.eingefuegt), a.matches('div#a'), t.querySelectorAll('td').length);"
          "</script>")
    write("page-scripts", "documents", "<!doctype html><body><template id=t><p>x</p></template>"
          "<p id=p class=a>Text</p><script>var log = [];"
          "var impl = document.implementation, h = impl.createHTMLDocument('Neu');"
          "var x = impl.createDocument('http://www.w3.org/2000/svg', 's:svg',"
          " impl.createDocumentType('svg', '', '')), n = new Document();"
          "var p = document.getElementById('p'); x.documentElement.appendChild(p);"
          "log.push(p.ownerDocument === x, p.getAttributeNode('class').ownerDocument === x);"
          "var t = document.getElementById('t'); h.body.appendChild(t);"
          "log.push(t.content.ownerDocument === h.createElement('template').content.ownerDocument);"
          "var s = h.createElement('script'); s.textContent = 'log.push(\"nein\")';"
          "h.body.appendChild(s); h.body.setAttribute('onclick', 'log.push(\"nein\")'); h.body.click();"
          "document.body.appendChild(document.importNode(h.body, true));"
          "document.body.appendChild(document.adoptNode(x.documentElement));"
          "log.push(h.title, x.contentType, n.contentType, document.cloneNode(true).body.childNodes.length > 0);"
          "</script>")
    write("page-scripts", "dom-parsing", "<!doctype html><body><p id=p>x</p><script>var log = [];"
          "var p = new DOMParser(), s = new XMLSerializer();"
          "var h = p.parseFromString('<p>a<script>log.push(1)<\\/script><noscript><b>n</b></noscript>', 'text/html');"
          "var x = p.parseFromString('<q:r xmlns:q=\"urn:q\" xmlns=\"urn:d\"><s a=\"&amp;\"/></q:r>', 'text/xml');"
          "var e = p.parseFromString('<r>', 'application/xml');"
          "document.body.appendChild(h.querySelector('script'));"
          "var r = x.documentElement; r.innerHTML = '<q:t/><u/>'; r.insertAdjacentHTML('beforeend', '<v/>');"
          "log.push(s.serializeToString(x), r.outerHTML, e.documentElement.localName,"
          " r.lookupPrefix('urn:q'), r.lastChild.lookupNamespaceURI(null), r.isDefaultNamespace('urn:d'));"
          "try { r.innerHTML = '<a>'; } catch (err) { log.push(err.name); }"
          "document.getElementById('p').textContent = log.join();"
          "</script>")
    write("page-scripts", "window-names", "<!doctype html><body><div id=a></div><img name=b>"
          "<form name=b></form><a name=c></a><script>var log = [], w = Object.getPrototypeOf(Window.prototype);"
          "log.push(a.id, b.length, typeof c, Object.prototype.toString.call(w));"
          "var o = document.createElement('object'); o.name = 'named'; document.body.append(o);"
          "log.push(o === window.named, Reflect.defineProperty(w, 'named', {}), Reflect.deleteProperty(w, 'named'));"
          "o.id = 'addEventListener'; log.push(addEventListener === EventTarget.prototype.addEventListener);"
          "var list = b; b[0].remove(); log.push(list.length, b.localName);"
          "o.remove(); log.push(typeof window.named, 'b' in w); b = 1; log.push(window.hasOwnProperty('b'));"
          "</script>")
    write("page-scripts", "frames", "<!doctype html><body><iframe id=g></iframe><script>var log = [], f = g;"
          "var w = f.contentWindow, d = f.contentDocument; log.push(w === frames[0], w.parent === window, length);"
          "var i = d.createElement('iframe'); d.body.appendChild(i); log.push(w.length, i.contentWindow.top === window);"
          "var s = d.createElement('script'); s.text = 'var x = 1; setTimeout(function () { parent.log.push(x); }, 0);';"
          "d.body.appendChild(s); var p = d.createElement('p'); document.body.appendChild(p); log.push(p.ownerDocument === document);"
          "w.addEventListener('message', function (e) { log.push(e.type, frameElement === null); });"
          "w.dispatchEvent(new w.Event('message')); f.onload = function () { log.push('load'); };"
          "f.remove(); log.push(f.contentWindow, w.parent, d.defaultView); document.body.append(f);"
          "log.push(f.contentWindow !== w, Object.keys(window).indexOf('0'));"
          "</script>")
    write("page-scripts", "frame-documents", b"<!doctype html><body><script>var log = [];</script>"
          b"<iframe src=1.html name=a onload=\"log.push('load', frames[0].document.title)\"></iframe>"
          b"<iframe srcdoc=\"<p>s<script>parent.log.push(document.URL, document.compatMode)</script>\"></iframe>"
          b"<script>var f = document.querySelector('iframe'), w = f.contentWindow;"
          b"onload = function () { log.push(w.name, w.done, frames[1].document.querySelector('p').firstChild.data);"
          b"w.name = 'b'; log.push(window.b === w);"
          b"var d = frames[1].document; d.open(); d.write('<b>neu</b>'); d.close(); log.push(d.URL === document.URL);"
          b"frames[1].eval('Promise.reject(1)');"
          b"frames[1].onunhandledrejection = function (e) { log.push('abgelehnt', e.reason); e.preventDefault(); };"
          b"f.src = '3.html'; };</script>"
          + part + b"<!doctype html><title>Eins</title><script type=importmap>{\"imports\": {\"m\": \"./2.mjs\"}}"
          b"</script><script type=module>import { v } from 'm'; window.done = v;</script>"
          b"<script>document.write('<p>geschrieben</p>')</script>"
          + part + b"export var v = 'modul';"
          + part + b"<title>Drei</title>")
    write("page-scripts", "post-message", "<!doctype html><body><script>var log = [];"
          "onmessage = function (e) { log.push(e.data.n, e.origin, e.source === frames[0], e.data.b.byteLength); };"
          "</script><iframe srcdoc=\"<script>onmessage = function (e) { var b = e.data;"
          " parent.postMessage({ n: new Uint8Array(b)[0], b: b }, '/', [b]); };</script>\"></iframe>"
          "<script>var w = frames[0], b = new ArrayBuffer(2); new Uint8Array(b)[0] = 7;"
          "onload = function () { w.postMessage(b, '*', [b]); log.push(b.byteLength); };"
          "var c = structuredClone(new Map([[1, { d: new Date(0), r: /x/g, e: new RangeError('m') }]]));"
          "log.push(c.get(1).e.name);"
          "try { postMessage(1, 'x'); } catch (e) { log.push(e.name); }"
          "try { structuredClone(window); } catch (e) { log.push(e.name); }"
          "var m = new MessageEvent('message', { data: 'd', source: w }); log.push(m.source === w, m.ports.length);"
          "w.postMessage('weg', 'https://anders.test');"
          "</script>")
    write("page-scripts", "navigation", b"<!doctype html><body><script>var log = [];</script>"
          b"<iframe name=f src=1.html onload=\"log.push('load', this.contentDocument.title)\"></iframe>"
          b"<a id=l href=2.html target=f></a><iframe src=\"javascript:'<p>j'\"></iframe>"
          b"<script>var f = document.querySelector('iframe');"
          b"onload = function () { var w = f.contentWindow; w.history.pushState({ n: 1 }, '', '#a');"
          b"log.push(history.length, w.history.state.n, w.location.hash);"
          b"w.onbeforeunload = function () { return 'x'; };"
          b"w.addEventListener('beforeunload', function (e) { log.push(e.defaultPrevented, e.returnValue); });"
          b"document.getElementById('l').click(); log.push(frames[1].document.body.textContent); };</script>"
          + part + b"<!doctype html><title>Eins</title><script>addEventListener('pagehide', function (e) {"
          b" parent.log.push(e.type, e.persisted); document.open(); });</script>"
          + part + b"<!doctype html><title>Zwei</title><script>history.replaceState(null, '', '?q');"
          b"parent.log.push(location.search, history.length);</script>")
    write("page-scripts", "form-submission", "<!doctype html><meta charset=utf-8><body><script>var log = [];</script>"
          "<iframe name=f onload=\"log.push('f', this.contentWindow.location.search)\"></iframe>"
          "<iframe name=g onload=\"log.push('g', this.contentDocument.title)\"></iframe><iframe name=h></iframe>"
          "<form id=a action=1.html target=f accept-charset='bogus windows-1252'><input name=t value='\u00e4 \u20ac\u2603'>"
          "<textarea name=ta dir=rtl dirname=d>x\ny</textarea><input type=checkbox name=c checked>"
          "<select name=s><option>o<option selected>p</select><input type=hidden name=_charset_>"
          "<input type=file name=file><input type=image name=i></form>"
          "<form id=b action=2.html method=post enctype=multipart/form-data><input name='n\"' value=1>"
          "<button id=s formtarget=g formenctype=text/plain>s</button></form>"
          "<form id=m action='mailto:x@example.test' method=post enctype=text/plain><input name=n value='a b'></form>"
          "<form id=j action=\"javascript:parent.log.push('js')\" target=h></form>"
          "<script>onload = function () { var b = document.getElementById('b');"
          "b.onsubmit = function (e) { log.push(e.submitter.id); };"
          "document.getElementById('a').submit(); document.getElementById('s').click();"
          "document.getElementById('j').requestSubmit(); document.getElementById('m').submit(); };</script>"
          + part.decode() + "<!doctype html><title>Eins</title>"
          + part.decode() + "<!doctype html><title>Zwei</title>")
    write("page-scripts", "form-data", "<!doctype html><meta charset=utf-8><body><script>var log = [];</script>"
          "<iframe name=f onload=\"log.push('f', this.contentWindow.location.search)\"></iframe>"
          "<form id=a action=1.html target=f><input name=n value=1><input type=file name=up></form>"
          "<script>var b = new Blob(['ab', new Uint8Array([67]), new Blob(['d'])], { type: 'Text/X' });"
          "log.push(b.size, b.type, b.slice(1, -1).size); b.slice(1).text().then(function (t) { log.push(t); });"
          "var fd = new FormData(); fd.append('x', b); fd.append('y', new File(['z'], 'z.txt'), 'w.txt');"
          "fd.set('x', '1'); log.push([...fd.keys()].join('+'), fd.get('y').name, String(fd.entries()));"
          "var a = document.getElementById('a'); a.addEventListener('formdata', function (e) {"
          " e.formData.append('h', 'i'); log.push(e.formData.get('up').size); });"
          "log.push([...new FormData(a)].length); onload = function () { a.submit(); };</script>"
          + part.decode() + "<!doctype html><title>Eins</title>")
    write("page-scripts", "url", "<!doctype html><meta charset=utf-8><body><script>var log = [];"
          "var u = new URL('../a b?x=1&y=%C3%A4#f', 'https://user:pw@h\u00e9.example:8443/p/q');"
          "log.push(u.href, u.origin, u.host, u.pathname, u.searchParams.get('y'));"
          "u.search = '?k=v&k=w'; u.searchParams.append('z', '1 2'); u.searchParams.sort();"
          "u.hostname = 'other'; u.port = ''; u.hash = ''; u.pathname = '/n'; log.push(String(u));"
          "var p = new URLSearchParams({ b: 2, a: 1 }); p.set('a', 3); p.delete('b', '2');"
          "for (var [k, v] of new URLSearchParams([['x', 'y'], ['x', 'z']])) log.push(k + v);"
          "log.push(p.size, String(p), URL.canParse('nope'), URL.parse('x', 'data:,y'));"
          "log.push(encodeURIComponent('\u00e4 &'), decodeURI('%41%2F'));"
          "try { decodeURIComponent('%E0%A4'); } catch (e) { log.push(e.name); }"
          "try { u.href = 'relativ'; } catch (e) { log.push(e.name); }</script>")
    write("page-scripts", "encoding", "<!doctype html><meta charset=utf-8><body><script>var log = [];"
          "var e = new TextEncoder(); var bytes = e.encode('a\\u00e4\\u20ac\\ud83d\\ude00\\ud800');"
          "log.push(e.encoding, bytes.length);"
          "var target = new Uint8Array(6); var r = e.encodeInto('x\\u20ac\\ud83d\\ude00', target);"
          "log.push(r.read, r.written);"
          "var d = new TextDecoder('utf-8', { fatal: false }); log.push(d.decode(bytes.subarray(0, 4), { stream: true }));"
          "log.push(d.decode(bytes.subarray(4), { stream: true }) + d.decode());"
          "var j = new TextDecoder('iso-2022-jp'); [27, 36, 66, 36, 34, 27, 40, 66].forEach("
          "function (b) { log.push(j.decode(new Uint8Array([b]), { stream: true })); }); log.push(j.decode());"
          "log.push(new TextDecoder('utf-16be').decode(new Uint8Array([254, 255, 0, 65]).buffer));"
          "log.push(new TextDecoder('shift_jis').decode(new DataView(new Uint8Array([130, 160]).buffer)));"
          "try { new TextDecoder('utf-8', { fatal: true }).decode(new Uint8Array([255])); } catch (x) { log.push(x.name); }"
          "try { new TextDecoder('replacement'); } catch (x) { log.push(x.name); }</script>")
    write("page-scripts", "validation", "<!doctype html><meta charset=utf-8>"
          "<style>:invalid { color: red } input:in-range + b { color: green } :optional:valid { color: blue }</style>"
          "<body><script>var log = [];</script>"
          "<form id=f><input id=m name=m required><input id=e type=email multiple value='a@b, c'>"
          "<input id=p pattern='(a+)+b' value=aaaaaaaac>"
          "<input id=n type=number min=1 max=5 step=2 value=4><b></b>"
          "<input id=w type=week min=2026-W10 value=2026-W02><input id=t type=time min=22:00 max=02:00 value=12:00>"
          "<select id=s required><option value=''>-<option>x</select><input type=radio name=r required>"
          "<button id=go>los</button></form>"
          "<script>var f = document.getElementById('f');"
          "f.addEventListener('invalid', function (e) { log.push('i:' + e.target.id); }, true);"
          "f.onsubmit = function () { log.push('submit'); return false; };"
          "['m', 'e', 'p', 'n', 'w', 't', 's'].forEach(function (id) { var v = document.getElementById(id).validity;"
          " log.push(id + (v.valid ? '+' : '-') + ['valueMissing', 'typeMismatch', 'patternMismatch', 'rangeUnderflow',"
          " 'rangeOverflow', 'stepMismatch'].filter(function (k) { return v[k]; }).join('/')); });"
          "var m = document.getElementById('m'); m.setCustomValidity('nein'); log.push(m.validationMessage, m.willValidate);"
          "log.push(f.checkValidity(), document.querySelectorAll(':invalid').length, f.matches(':invalid'));"
          "document.getElementById('go').click(); f.noValidate = true; f.requestSubmit();"
          "m.setCustomValidity(''); m.value = 'x'; m.readOnly = true;"
          "log.push(m.willValidate, document.querySelectorAll(':in-range, :out-of-range, :required').length);</script>")
    write("page-scripts", "value-as", "<!doctype html><meta charset=utf-8><body><script>var log = [];</script>"
          "<input id=n type=number min=0 max=10 step=0.1 value=1.2><input id=d type=date value=2026-12-31>"
          "<input id=m type=month value=2026-12><input id=w type=week value=2026-W53>"
          "<input id=t type=time value=00:30><input id=l type=datetime-local value=2026-12-16T12:00><input id=x>"
          "<script>var $ = function (id) { return document.getElementById(id); };"
          "log.push($('n').valueAsNumber, $('d').valueAsNumber, $('m').valueAsNumber,"
          " $('w').valueAsDate.toISOString(), $('l').valueAsDate);"
          "$('n').stepDown(3); $('d').stepUp(); $('m').stepUp(13); $('w').stepUp(); $('t').stepDown(30);"
          "log.push($('n').value, $('d').value, $('m').value, $('w').value, $('t').value);"
          "$('t').valueAsNumber = 2.7343337071894478e26; $('l').valueAsNumber = 8.64e15;"
          "$('d').valueAsDate = new Date(-62135596800001); log.push($('t').value, $('l').value, $('d').value);"
          "$('m').valueAsDate = new Date(Date.UTC(2020, 1, 29)); log.push($('m').value);"
          "try { $('x').stepUp(); } catch (e) { log.push(e.name); }"
          "try { $('n').valueAsNumber = -Infinity; } catch (e) { log.push(e.name); }"
          "try { $('d').valueAsDate = {}; } catch (e) { log.push(e.name); }</script>")
    write("page-scripts", "shadow-trees", "<!doctype html><meta charset=utf-8><body><script>var log = [];</script>"
          "<div id=h><b>licht</b></div><div id=d></div><input id=out>"
          "<script>var h = document.getElementById('h'); var sr = h.attachShadow({mode: 'open', clonable: true});"
          "sr.innerHTML = '<p id=p><i>innen</i><input id=a></p>'; var i = sr.querySelector('i');"
          "var d = document.getElementById('d');"
          "var dr = d.attachShadow({mode: 'closed', delegatesFocus: true}); dr.innerHTML = '<span>x</span><input autofocus>';"
          "h.addEventListener('x', function (e) { log.push(e.target.id, e.composedPath().length); });"
          "i.dispatchEvent(new Event('x', {bubbles: true, composed: true}));"
          "sr.querySelector('#a').focus(); log.push(document.activeElement.id, sr.activeElement.id);"
          "d.focus(); log.push(document.activeElement.id, dr.activeElement === null);"
          "log.push(sr.querySelector(':host(#h) > p').id, i.getRootNode({composed: true}) === document);"
          "log.push(h.cloneNode().shadowRoot.innerHTML.length, d.shadowRoot);"
          "var s = document.createElement('script'); s.textContent = 'log.push(document.currentScript)';"
          "sr.appendChild(s); d.remove(); log.push(document.activeElement.localName);"
          "try { h.attachShadow({mode: 'open'}); } catch (e) { log.push(e.name); }</script>")
    write("page-scripts", "slots", "<!doctype html><meta charset=utf-8><body><script>var log = [];</script>"
          "<div id=h><b slot=s>b</b>t<i>i</i></div><div id=m><p>1</p><p>2</p></div>"
          "<script>var h = document.getElementById('h'); var sr = h.attachShadow({mode: 'open'});"
          "sr.innerHTML = '<slot id=d><u>f</u></slot><div id=in></div><slot id=s name=s></slot>';"
          "var d = sr.getElementById('d'); var s = sr.getElementById('s'); var n = sr.getElementById('in');"
          "n.attachShadow({mode: 'closed'}).innerHTML = '<slot></slot>'; n.appendChild(document.createElement('slot'));"
          "sr.addEventListener('slotchange', function (e) { log.push('c:' + e.target.id); });"
          "h.querySelector('i').slot = 's'; h.append('x'); s.name = 'z';"
          "log.push(d.assignedNodes().length, s.assignedElements().length, h.firstChild.assignedSlot === null);"
          "log.push(d.assignedNodes({flatten: true}).length);"
          "var m = document.getElementById('m'); var mr = m.attachShadow({mode: 'open', slotAssignment: 'manual'});"
          "mr.innerHTML = '<slot></slot>'; mr.firstChild.assign(m.lastChild, m.firstChild);"
          "log.push(mr.firstChild.assignedNodes()[0].textContent);"
          "m.firstChild.addEventListener('y', function (e) { log.push(e.composedPath().length); });"
          "m.firstChild.dispatchEvent(new Event('y', {bubbles: true}));"
          "h.replaceChildren(); log.push(d.assignedNodes().length);</script>"
          "<script>log.push('next');</script>")
    write("page-scripts", "custom-elements", "<!doctype html><meta charset=utf-8><body><script>var log = [];"
          "addEventListener('error', function (e) { log.push('error ' + e.error.name); e.preventDefault(); });</script>"
          "<x-a id=a title=t></x-a><p is=x-p id=p></p>"
          "<script>class A extends HTMLElement { constructor() { super(); log.push('A ' + this.id); }"
          "connectedCallback() { log.push('c ' + this.id); }"
          "attributeChangedCallback(n, o, v) { log.push('ac ' + n + ' ' + v); }"
          "static get observedAttributes() { return ['title']; } }"
          "customElements.whenDefined('x-a').then(function (c) { log.push('when ' + (c === A)); });"
          "customElements.define('x-a', A); log.push(document.getElementById('a') instanceof A);"
          "class P extends HTMLParagraphElement { constructor() { super(); log.push('P'); } }"
          "customElements.define('x-p', P, {extends: 'p'});"
          "var b = document.createElement('x-a'); log.push(b.isConnected, customElements.getName(A));"
          "customElements.define('x-f', class extends HTMLElement { constructor() { super(); throw new TypeError('f'); } });"
          "var f = document.createElement('x-f'); log.push(f.constructor.name, f.matches(':defined'));"
          "var k = document.getElementById('a').cloneNode(true); log.push(k instanceof A);"
          "try { new (class extends HTMLElement {})(); } catch (e) { log.push(e.name); }"
          "try { customElements.define('x-a', class extends HTMLElement {}); } catch (e) { log.push(e.name); }"
          "try { customElements.define('nodash', class extends HTMLElement {}); } catch (e) { log.push(e.name); }"
          "var u = document.createElement('x-u');"
          "customElements.define('x-u', class extends HTMLElement { constructor() { super(); log.push('U'); } });"
          "customElements.upgrade(u);</script>")
    write("page-scripts", "custom-element-callbacks", "<!doctype html><meta charset=utf-8><body><script>var log = [];"
          "class C extends HTMLElement { connectedCallback() { log.push('c ' + this.id + ' ' + (this.ownerDocument === document)); }"
          "disconnectedCallback() { log.push('d ' + this.id); }"
          "adoptedCallback(o, n) { log.push('a ' + this.id + ' ' + (o === document) + ' ' + (n === document)); }"
          "attributeChangedCallback(n, o, v, ns) { log.push('ac ' + n + ' ' + o + ' ' + v + ' ' + ns); }"
          "static get observedAttributes() { return ['title', 'lang', 'class']; } }"
          "customElements.define('x-c', C);</script><x-c id=p title=t></x-c>"
          "<script>var p = document.getElementById('p'); p.title = 'u'; p.removeAttribute('title');"
          "p.setAttributeNS('urn:x', 'x:lang', 'de'); p.classList.add('q'); p.dataset.k = 1;"
          "var doc = document.implementation.createHTMLDocument(''); doc.body.appendChild(p);"
          "document.body.append(p); p.remove();"
          "var x = new DOMParser().parseFromString('<p xmlns=\"http://www.w3.org/1999/xhtml\" is=\"x-q\"/>',"
          " 'application/xhtml+xml');"
          "customElements.define('x-q', class extends HTMLParagraphElement {"
          " connectedCallback() { log.push('q ' + this.localName); } }, {extends: 'p'});"
          "document.body.appendChild(document.importNode(x.documentElement, true));</script>")
    write("page-scripts", "custom-element-parser", "<!doctype html><meta charset=utf-8><body><script>var log = [];"
          "addEventListener('error', function (e) { log.push('error ' + e.error.name); e.preventDefault(); });"
          "class A extends HTMLElement { constructor() { super(); log.push('A ' + this.attributes.length);"
          " try { document.write('<i>'); } catch (e) { log.push(e.name); } }"
          "static get observedAttributes() { return ['id']; }"
          "attributeChangedCallback(n, o, v) { log.push('ac ' + v); }"
          "connectedCallback() { log.push('c ' + this.id + ' ' + this.childNodes.length); } }"
          "customElements.define('x-a', A);"
          "customElements.define('x-b', class extends HTMLElement {"
          " constructor() { super(); log.push('B ' + this.childNodes.length); } }, {extends: 'b'});"
          "customElements.define('x-f', class extends HTMLElement { constructor() { super(); throw new TypeError('f'); } });"
          "customElements.define('x-in', class extends HTMLInputElement {"
          " constructor() { super(); log.push('I'); } }, {extends: 'input'});"
          "document.write('<x-a id=w>w</x-a>');</script>"
          "<x-a id=p>t</x-a><p><b is=x-b>1</p>2</b><x-f id=f>k</x-f>"
          "<table><x-a id=t></x-a><tr><td>c</td></tr></table><form id=fm><input is=x-in id=in></form>"
          "<script>log.push(document.getElementById('f').constructor.name,"
          " document.getElementById('t').nextSibling.localName,"
          " document.getElementById('in').form === document.getElementById('fm'),"
          " document.querySelectorAll('b').length, document.querySelectorAll('i').length);</script>")
    write("page-scripts", "element-internals", "<!doctype html><meta charset=utf-8><body><script>var log = [];"
          "class I extends HTMLElement { constructor() { super(); this.i = this.attachInternals(); } }"
          "customElements.define('x-i', I);"
          "customElements.define('x-s', class extends HTMLElement {"
          " static disabledFeatures = ['shadow', 'internals']; });</script>"
          "<x-i id=d><template shadowrootmode=closed><b>s</b></template></x-i>"
          "<x-s id=s><template shadowrootmode=open>t</template></x-s><p id=l>l</p>"
          "<script>var d = document.getElementById('d'); var i = d.i; var s = i.states;"
          "s.add('open'); s.add('--x'); log.push(i.shadowRoot.mode, d.matches(':state(open)'),"
          " document.querySelectorAll(':state(--x)').length);"
          "s.delete('open'); log.push(d.matches(':state(open)'), [...s].join(' '));"
          "i.role = 'tab'; i.ariaLabelledByElements = [document.getElementById('l'), i.shadowRoot.firstChild];"
          "log.push(i.role, i.ariaLabelledByElements.length, i.ariaLabelledByElements === i.ariaLabelledByElements);"
          "i.ariaActiveDescendantElement = d; log.push(i.ariaActiveDescendantElement === d);"
          "var x = document.getElementById('s'); log.push(x.shadowRoot, x.firstChild.localName);"
          "try { x.attachInternals(); } catch (e) { log.push(e.name); }"
          "try { d.attachInternals(); } catch (e) { log.push(e.name); }"
          "s.clear(); log.push(s.size);</script>")
    write("page-scripts", "form-associated", "<!doctype html><meta charset=utf-8><body><script>var log = [];"
          "class C extends HTMLElement { static formAssociated = true;"
          " constructor() { super(); this.i = this.attachInternals(); }"
          " formAssociatedCallback(f) { log.push('a:' + (f && f.id)); }"
          " formDisabledCallback(d) { log.push('d:' + d); }"
          " formResetCallback() { log.push('r'); } }"
          "customElements.define('x-c', C);</script>"
          "<form id=f><fieldset id=s><x-c id=c name=n></x-c></fieldset><label for=c>l</label></form>"
          "<script>var c = document.getElementById('c'); var f = document.getElementById('f');"
          "var s = document.getElementById('s'); c.i.setFormValue('w');"
          "log.push(new FormData(f).get('n'), c.i.form === f, c.i.labels.length, f.elements.length);"
          "s.disabled = true; log.push(c.matches(':disabled'), new FormData(f).has('n'));"
          "s.disabled = false; f.reset(); c.remove(); log.push(String(c.i.form));"
          "var d = new FormData(); d.append('x', 'y'); c.i.setFormValue(d); f.append(c);"
          "log.push([...new FormData(f).keys()].join(' '));</script>")
    write("page-scripts", "form-validity", "<!doctype html><meta charset=utf-8><body><script>var log = [];"
          "class C extends HTMLElement { static formAssociated = true;"
          " constructor() { super(); this.i = this.attachInternals(); } }"
          "customElements.define('x-v', C);</script>"
          "<form id=f><fieldset id=s><x-v id=c><span id=a></span></x-v></fieldset>"
          "<input type=submit></form>"
          "<script>var c = document.getElementById('c'); var f = document.getElementById('f');"
          "c.addEventListener('invalid', e => log.push('i'));"
          "f.addEventListener('submit', e => { log.push('s'); e.preventDefault(); });"
          "log.push(c.i.willValidate, c.i.validity.valid);"
          "c.i.setValidity({ valueMissing: true, customError: true }, 'm\\r\\n',"
          " document.getElementById('a'));"
          "log.push(c.i.validity.valueMissing, JSON.stringify(c.i.validationMessage),"
          " c.i.checkValidity(), f.checkValidity(), c.matches(':invalid'),"
          " document.getElementById('s').matches(':invalid'));"
          "f.querySelector('input').click(); c.setAttribute('readonly', '');"
          "log.push(c.i.willValidate, f.checkValidity()); c.removeAttribute('readonly');"
          "c.i.setValidity({}); log.push(c.i.reportValidity());"
          "f.querySelector('input').click();</script>")
    write("page-scripts", "declarative-shadow", "<!doctype html><meta charset=utf-8><body><script>var log = [];</script>"
          "<div id=h><template shadowrootmode=open shadowrootserializable shadowrootslotassignment=manual>"
          "<slot></slot><p><template shadowrootmode=closed><i>x</i></template></p></template><b>l</b></div>"
          "<script>var h = document.getElementById('h'); var sr = h.shadowRoot;"
          "log.push(sr.slotAssignment, h.getHTML({serializableShadowRoots: true}), sr.getHTML());"
          "sr.setHTMLUnsafe('<p><template shadowrootmode=open><script>log.push(7)<\\/script></template></p>"
          "<script>log.push(8)', {runScripts: true}); log.push(sr.childNodes.length);"
          "var d = document.createElement('div');"
          "d.setHTMLUnsafe('<span><template shadowrootmode=open shadowrootclonable><u>s</u></template></span>');"
          "log.push(d.firstChild.shadowRoot.textContent, d.cloneNode(true).firstChild.shadowRoot.innerHTML);"
          "var doc = Document.parseHTMLUnsafe('<div><template shadowrootmode=open>p</template></div>');"
          "log.push(doc.body.firstChild.shadowRoot.textContent,"
          " doc.body.getHTML({shadowRoots: [doc.body.firstChild.shadowRoot]}));"
          "try { d.firstChild.attachShadow({mode: 'closed'}); } catch (e) { log.push(e.name); }</script>")
    write("page-scripts", "xml-documents", b"<!doctype html><body><script>var log = [];</script>"
          b"<iframe src=1.xhtml onload=\"log.push('load', this.contentDocument.contentType)\"></iframe>"
          b"<iframe src=3.xml></iframe><iframe src=4.svg></iframe>"
          b"<script>onload = function () { log.push(frames[1].document.documentElement.localName,"
          b" frames[2].document.contentType, frames[0].document.querySelectorAll('p').length); };</script>"
          + part + b"<?xml version='1.0'?><!DOCTYPE html [<!ENTITY e 'Entit&#228;t'>]>"
          b"<html xmlns='http://www.w3.org/1999/xhtml'><body><p>&e;</p>"
          b"<script>parent.log.push(document.querySelector('p').textContent);"
          b" try { document.write('x'); } catch (e) { parent.log.push(e.name); }</script>"
          b"<script src='2.js'/><iframe/><script><![CDATA[parent.log.push(frames.length < 2);"
          b" document.body.remove();]]></script><p>weiter</p>"
          b"<svg xmlns='http://www.w3.org/2000/svg'><script>parent.log.push('svg')</script></svg>"
          b"</body></html>"
          + part + b"parent.log.push('extern', document.body.childNodes.length);"
          + part + b"<r><x/>"
          + part + b"<svg xmlns='http://www.w3.org/2000/svg'/>")

    for target in ("sha384", "sha512"):
        for name, length, width in (
            ("leer", 0, 1),
            ("polster-ein-block", 111, 1),
            ("polster-zwei-bloecke", 112, 112),
            ("block", 128, 128),
            ("block-mit-rest", 129, 127),
            ("mehrere-bloecke", 512, 129),
        ):
            message = bytes(index % 256 for index in range(length))
            write(target, name, bytes([width - 1]) + message)

    for name, algorithm, key_len, message_len, piece in (
        ("leer", 0, 0, 0, 1),
        ("sha256-block", 0, 64, 64, 1),
        ("sha256-langer-schluessel", 0, 65, 130, 63),
        ("sha384-block", 1, 128, 128, 128),
        ("sha384-langer-schluessel", 1, 129, 250, 127),
        ("sha512-langer-schluessel", 2, 255, 511, 129),
    ):
        header = bytes([algorithm]) + key_len.to_bytes(2, "big") + bytes([piece - 1])
        payload = bytes(index % 256 for index in range(key_len + message_len))
        write("hmac", name, header + payload)

    for name, flags, salt_len, ikm_len, info_len, output_len in (
        ("leer", 0, 0, 0, 0, 0),
        ("sha256-ohne-salz", 6, 0, 22, 0, 42),
        ("sha256-mehrere-bloecke", 0, 64, 80, 80, 130),
        ("sha384-teilblock", 1, 128, 22, 7, 49),
        ("sha512-zwei-bloecke", 2, 129, 128, 37, 128),
    ):
        header = bytes([flags, salt_len, ikm_len, output_len])
        payload = bytes(index % 256 for index in range(salt_len + ikm_len + info_len))
        write("hkdf", name, header + payload)

    write("aes", "aes128", bytes([0]) + bytes(range(32)))
    write("aes", "aes256", bytes([1]) + bytes(range(48)))
    write("aes-gcm", "leer", bytes(3 + 16 + 12))
    write("aes-gcm", "zusatzdaten", bytes([1, 0, 21]) + bytes(range(32 + 12 + 21 + 47)))
    write("aes-gcm", "anderer-iv", bytes([2, 14, 17]) + bytes(range(16 + 15 + 17 + 65)))
    write("x25519", "basispunkt", bytes(range(32)) + bytes([9]) + bytes(31))
    write("x25519", "nichtkanonisch", bytes(range(32)) + bytes([246]) + bytes([255]) * 31)
    write("x25519", "nullkoordinate", bytes(64))
    write("ecdsa", "p256", bytes([0]))
    write("ecdsa", "p384", bytes([5]) + b"Nachricht")
    write("ecdsa", "rohdaten", bytes([8, 65, 4]) + bytes(63) + bytes([1, 0]) + bytes([1]) * 63)


if __name__ == "__main__":
    main()
