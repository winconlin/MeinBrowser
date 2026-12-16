//! `TextEncoder` und `TextDecoder` (Schritt 21b).

use super::{check, loaded};

// Seiten sind nicht *cross-origin isolated*, also fehlt
// `SharedArrayBuffer`; die geteilten Puffer prüfen die Tests der
// Laufzeit in mb-js (`buffer_sources_copy_and_create_buffers`).

/// Eine Seite mit Skripten und einer Hilfe, die Bytes als Hex zeigt.
const PAGE: &str = "<!DOCTYPE html><script>\
    function hex(bytes) { \
      return Array.from(bytes, b => b.toString(16).padStart(2, '0')).join(' '); \
    }\
    function codes(text) { \
      return Array.from(text, c => c.codePointAt(0).toString(16)).join(' '); \
    }\
    </script>";

#[test]
fn text_encoder_encodes_utf8_and_fills_buffers() {
    let mut page = loaded(PAGE);
    check(
        &mut page,
        &[
            ("new TextEncoder().encoding", "utf-8"),
            (
                "hex(new TextEncoder().encode('aä€😀'))",
                "61 c3 a4 e2 82 ac f0 9f 98 80",
            ),
            ("new TextEncoder().encode().length", "0"),
            (
                "Object.prototype.toString.call(new TextEncoder().encode('x'))",
                "[object Uint8Array]",
            ),
            // Einzelne Surrogate werden U+FFFD.
            (
                "hex(new TextEncoder().encode('\\ud800x\\udc00'))",
                "ef bf bd 78 ef bf bd",
            ),
            (
                "var target = new Uint8Array(5); \
                 var r = new TextEncoder().encodeInto('a€😀', target); \
                 [r.read, r.written, hex(target), Object.keys(r).join()].join('|')",
                "2|4|61 e2 82 ac 00|read,written",
            ),
            (
                "var target = new Uint8Array(new ArrayBuffer(8), 2, 4); \
                 var r = new TextEncoder().encodeInto('ab😀c', target); \
                 [r.read, r.written, hex(new Uint8Array(target.buffer))].join('|')",
                "2|2|00 00 61 62 00 00 00 00",
            ),
            // Ein abgelöster Puffer hat die Länge 0.
            (
                "var buffer = new ArrayBuffer(4); var target = new Uint8Array(buffer); buffer.transfer(); \
                 var r = new TextEncoder().encodeInto('ab', target); r.read + '|' + r.written",
                "0|0",
            ),
            (
                "var buffer = new ArrayBuffer(2); var view = new Uint8Array(buffer, 1); buffer.transfer(); \
                 '[' + new TextDecoder().decode(view) + '|' + new TextDecoder().decode(buffer) + ']'",
                "[|]",
            ),
            (
                "var r = new TextEncoder().encodeInto('\\ud800', new Uint8Array(3)); r.read + '|' + r.written",
                "1|3",
            ),
            (
                "try { new TextEncoder().encodeInto('a', new Uint16Array(2)); 'kein Fehler' } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "try { new TextEncoder().encodeInto('a', new ArrayBuffer(2)); 'kein Fehler' } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "try { new TextEncoder().encodeInto('a'); 'kein Fehler' } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "try { new TextEncoder().encodeInto('a', new Uint8Array(new ArrayBuffer(2, { maxByteLength: 4 }))); 'kein Fehler' } \
                 catch (e) { e.name }",
                "TypeError",
            ),
            (
                "try { TextEncoder(); 'kein Fehler' } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "TextEncoder.prototype.encode.length + '|' + TextEncoder.prototype.encodeInto.length",
                "0|2",
            ),
        ],
    );
}

#[test]
fn text_decoder_finds_encodings_by_label() {
    let mut page = loaded(PAGE);
    check(
        &mut page,
        &[
            ("new TextDecoder().encoding", "utf-8"),
            ("new TextDecoder(' Latin1 ').encoding", "windows-1252"),
            ("new TextDecoder('sjis').encoding", "shift_jis"),
            ("new TextDecoder('utf-16').encoding", "utf-16le"),
            (
                "new TextDecoder('x-user-defined').encoding",
                "x-user-defined",
            ),
            (
                "try { new TextDecoder('iso-2022-kr'); 'kein Fehler' } catch (e) { e.name }",
                "RangeError",
            ),
            (
                "try { new TextDecoder('nicht da'); 'kein Fehler' } catch (e) { e.name }",
                "RangeError",
            ),
            (
                "var d = new TextDecoder('utf-8', { fatal: 1, ignoreBOM: '' }); d.fatal + '|' + d.ignoreBOM",
                "true|false",
            ),
            (
                "var order = []; new TextDecoder('utf-8', { \
                   get ignoreBOM() { order.push('ignoreBOM'); }, \
                   get fatal() { order.push('fatal'); } }); order.join()",
                "fatal,ignoreBOM",
            ),
            (
                "try { new TextDecoder('utf-8', 1); 'kein Fehler' } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "Object.getOwnPropertyNames(TextDecoder.prototype).sort().join()",
                "constructor,decode,encoding,fatal,ignoreBOM",
            ),
        ],
    );
}

#[test]
fn text_decoder_decodes_with_and_without_errors() {
    let mut page = loaded(PAGE);
    check(
        &mut page,
        &[
            (
                "new TextDecoder().decode(new Uint8Array([0x61, 0xC3, 0xA4]))",
                "aä",
            ),
            ("new TextDecoder().decode()", ""),
            (
                "codes(new TextDecoder().decode(new Uint8Array([0x61, 0xFF, 0x62])))",
                "61 fffd 62",
            ),
            (
                "try { new TextDecoder('utf-8', { fatal: true }).decode(new Uint8Array([0xFF])); 'kein Fehler' } \
                 catch (e) { e.name }",
                "TypeError",
            ),
            (
                "new TextDecoder('shift_jis').decode(new Uint8Array([0x82, 0xA0]))",
                "あ",
            ),
            (
                "new TextDecoder('utf-16be').decode(new Uint8Array([0xD8, 0x3D, 0xDE, 0x00]))",
                "😀",
            ),
            (
                "new TextDecoder('windows-1252').decode(new Uint8Array([0x80]).buffer)",
                "€",
            ),
            (
                "new TextDecoder().decode(new DataView(new Uint8Array([0x41, 0x42, 0x43]).buffer, 1, 1))",
                "B",
            ),
            (
                "try { new TextDecoder().decode('abc'); 'kein Fehler' } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "try { new TextDecoder().decode(null); 'kein Fehler' } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "try { new TextDecoder().decode(new ArrayBuffer(1, { maxByteLength: 2 })); 'kein Fehler' } \
                 catch (e) { e.name }",
                "TypeError",
            ),
            // Erst kommen beide Argumente, dann die Bytes: Was ein Getter in
            // den Optionen am Puffer ändert, gilt schon.
            (
                "var bytes = new Uint8Array([0x61]); \
                 new TextDecoder().decode(bytes, { get stream() { bytes[0] = 0x62; return false; } })",
                "b",
            ),
        ],
    );
}

#[test]
fn text_decoder_streams_and_strips_one_byte_order_mark() {
    let mut page = loaded(PAGE);
    check(
        &mut page,
        &[
            (
                "var d = new TextDecoder(); \
                 [d.decode(new Uint8Array([0xE2, 0x82]), { stream: true }), \
                  d.decode(new Uint8Array([0xAC]), { stream: true }), d.decode()].join('|')",
                "|€|",
            ),
            (
                "var d = new TextDecoder(); \
                 codes(d.decode(new Uint8Array([0xE2]), { stream: true }) + d.decode())",
                "fffd",
            ),
            (
                "var d = new TextDecoder('utf-8', { fatal: true }); d.decode(new Uint8Array([0xE2]), { stream: true }); \
                 try { d.decode(); 'kein Fehler' } catch (e) { e.name + '|' + d.decode(new Uint8Array([0x41])) }",
                "TypeError|A",
            ),
            // Auch mit `stream` beginnt nach einem Fehler alles neu: kein
            // zurückgelegtes Byte und wieder eine Byte-Order-Mark, die
            // wegfällt.
            (
                "var d = new TextDecoder('utf-8', { fatal: true }); \
                 try { d.decode(new Uint8Array([0xC3, 0x41]), { stream: true }); 'kein Fehler' } \
                 catch (e) { e.name + '|' + d.decode() + '|' + d.decode(new Uint8Array([0xE2]), { stream: true }) }",
                "TypeError||",
            ),
            (
                "var d = new TextDecoder('utf-8', { fatal: true }); d.decode(new Uint8Array([0x41]), { stream: true }); \
                 try { d.decode(new Uint8Array([0xFF]), { stream: true }); 'kein Fehler' } \
                 catch (e) { e.name + '|' + codes(d.decode(new Uint8Array([0xEF, 0xBB, 0xBF, 0x42]))) }",
                "TypeError|42",
            ),
            (
                "var d = new TextDecoder('iso-2022-jp'); \
                 [0x1B, 0x24, 0x42, 0x24, 0x22, 0x1B, 0x28, 0x42, 0x41].map(b => \
                   d.decode(new Uint8Array([b]), { stream: true })).join('') + d.decode()",
                "あA",
            ),
            (
                "var d = new TextDecoder('utf-16le'); \
                 [0x3D, 0xD8, 0x00, 0xDE].map(b => d.decode(new Uint8Array([b]), { stream: true })).join('') + d.decode()",
                "😀",
            ),
            (
                "codes(new TextDecoder().decode(new Uint8Array([0xEF, 0xBB, 0xBF, 0xEF, 0xBB, 0xBF, 0x41])))",
                "feff 41",
            ),
            (
                "codes(new TextDecoder('utf-8', { ignoreBOM: true }).decode(new Uint8Array([0xEF, 0xBB, 0xBF, 0x41])))",
                "feff 41",
            ),
            (
                "codes(new TextDecoder('utf-16be').decode(new Uint8Array([0xFE, 0xFF, 0x00, 0x41])))",
                "41",
            ),
            // Die Byte-Order-Mark über zwei Stücke, und danach keine mehr.
            (
                "var d = new TextDecoder(); \
                 codes(d.decode(new Uint8Array([0xEF, 0xBB]), { stream: true }) + \
                   d.decode(new Uint8Array([0xBF, 0xEF, 0xBB, 0xBF]), { stream: true }) + d.decode())",
                "feff",
            ),
            // Ohne `stream` beginnt der nächste Aufruf neu, auch mit BOM.
            (
                "var d = new TextDecoder(); var bom = new Uint8Array([0xEF, 0xBB, 0xBF, 0x41]); \
                 d.decode(bom) + d.decode(bom)",
                "AA",
            ),
            // Fremde Kodierungen behalten U+FEFF.
            (
                "codes(new TextDecoder('windows-1252').decode(new Uint8Array([0xEF, 0xBB, 0xBF])))",
                "ef bb bf",
            ),
        ],
    );
}
