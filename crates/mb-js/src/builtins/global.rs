//! Die Funktionen des globalen Objekts aus Abschnitt 19.2: %eval%,
//! %isFinite%, %isNaN%, %parseFloat%, %parseInt% und die vier für URIs,
//! %decodeURI%, %decodeURIComponent%, %encodeURI% und %encodeURIComponent%.
//! `Number.parseFloat` und `Number.parseInt` sind dieselben
//! Funktionsobjekte (Abschnitte 21.1.2.12 und 21.1.2.13). Ein Aufruf von
//! %eval% hier ist ein indirektes `eval`; ein direktes erkennt der
//! Interpreter am Aufruf.

use crate::agent::{Agent, Completion, ErrorKind};
use crate::builtin::{Builtin, BuiltinCall, create_builtin_function};
use crate::conversion::{parse_float, parse_int, to_int32, to_number, to_string};
use crate::eval::perform_eval;
use crate::heap::{Local, Scope};
use crate::realm::{Intrinsic, RealmId};
use crate::value::{Kind, Value};

static FUNCTIONS: [(Builtin, Intrinsic); 9] = [
    (
        Builtin {
            name: "eval",
            length: 1,
            constructor: false,
            behaviour: eval,
        },
        Intrinsic::Eval,
    ),
    (
        Builtin {
            name: "isFinite",
            length: 1,
            constructor: false,
            behaviour: is_finite,
        },
        Intrinsic::IsFinite,
    ),
    (
        Builtin {
            name: "isNaN",
            length: 1,
            constructor: false,
            behaviour: is_nan,
        },
        Intrinsic::IsNaN,
    ),
    (
        Builtin {
            name: "parseFloat",
            length: 1,
            constructor: false,
            behaviour: parse_float_function,
        },
        Intrinsic::ParseFloat,
    ),
    (
        Builtin {
            name: "parseInt",
            length: 2,
            constructor: false,
            behaviour: parse_int_function,
        },
        Intrinsic::ParseInt,
    ),
    (
        Builtin {
            name: "decodeURI",
            length: 1,
            constructor: false,
            behaviour: decode_uri,
        },
        Intrinsic::DecodeUri,
    ),
    (
        Builtin {
            name: "decodeURIComponent",
            length: 1,
            constructor: false,
            behaviour: decode_uri_component,
        },
        Intrinsic::DecodeUriComponent,
    ),
    (
        Builtin {
            name: "encodeURI",
            length: 1,
            constructor: false,
            behaviour: encode_uri,
        },
        Intrinsic::EncodeUri,
    ),
    (
        Builtin {
            name: "encodeURIComponent",
            length: 1,
            constructor: false,
            behaviour: encode_uri_component,
        },
        Intrinsic::EncodeUriComponent,
    ),
];

pub(super) fn create(agent: &mut Agent, scope: &Scope, realm: RealmId) -> Completion<()> {
    for (builtin, intrinsic) in &FUNCTIONS {
        let function = create_builtin_function(agent, scope, realm, builtin)?;
        agent.set_intrinsic(realm, *intrinsic, function);
    }
    Ok(())
}

fn number<'s>(agent: &Agent, scope: &'s Scope, value: f64) -> Local<'s> {
    agent.heap().local(scope, Value::number(value))
}

fn boolean<'s>(agent: &Agent, scope: &'s Scope, value: bool) -> Local<'s> {
    agent.heap().local(scope, Value::boolean(value))
}

/// Die Codeeinheiten von ToString(`value`).
fn string_units(agent: &mut Agent, scope: &Scope, value: Local<'_>) -> Completion<Vec<u16>> {
    let text = to_string(agent, scope, value)?;
    let heap = agent.heap();
    Ok(match heap.get(text).kind() {
        Kind::String(string) => heap.string_units(string),
        _ => Vec::new(),
    })
}

/// eval ( x ) (Abschnitt 19.2.1): PerformEval mit *direct* gleich
/// *false* im Realm der Funktion.
fn eval<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let source = arguments.argument(agent, scope, 0);
    perform_eval(agent, scope, arguments.realm, source, None)
}

/// isFinite ( number ) (Abschnitt 19.2.2).
fn is_finite<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let value = arguments.argument(agent, scope, 0);
    let number = to_number(agent, scope, value)?;
    Ok(boolean(agent, scope, number.is_finite()))
}

/// isNaN ( number ) (Abschnitt 19.2.3).
fn is_nan<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let value = arguments.argument(agent, scope, 0);
    let number = to_number(agent, scope, value)?;
    Ok(boolean(agent, scope, number.is_nan()))
}

/// parseFloat ( string ) (Abschnitt 19.2.4).
fn parse_float_function<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let value = arguments.argument(agent, scope, 0);
    let units = string_units(agent, scope, value)?;
    Ok(number(agent, scope, parse_float(&units)))
}

/// parseInt ( string, radix ) (Abschnitt 19.2.5): erst ToString, dann
/// ToInt32 für die Basis.
fn parse_int_function<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let value = arguments.argument(agent, scope, 0);
    let units = string_units(agent, scope, value)?;
    let radix = arguments.argument(agent, scope, 1);
    let radix = to_int32(agent, scope, radix)?;
    Ok(number(agent, scope, parse_int(&units, radix)))
}

/// Die Zeichen, die encodeURI nicht kodiert und decodeURI nicht dekodiert,
/// über *alwaysUnescaped* hinaus: *uriReserved* und `#` (Abschnitte
/// 19.2.6.1 und 19.2.6.3).
const URI_RESERVED_AND_HASH: &[u8] = b";/?:@&=+$,#";

/// So viele Codeeinheiten kostet ein Arbeitsschritt beim Kodieren und
/// Dekodieren, wie beim Kopieren einer Zeichenkette für den Host.
const UNITS_PER_STEP: usize = crate::platform::idl::UNITS_PER_HOST_STEP;

/// Ob `unit` in `set` liegt, einer Menge von ASCII-Zeichen.
fn in_ascii_set(unit: u16, set: &[u8]) -> bool {
    set.iter().any(|&byte| u16::from(byte) == unit)
}

/// *alwaysUnescaped* aus Encode (Abschnitt 19.2.6.5): die ASCII-Wortzeichen
/// und `-.!~*'()`.
fn always_unescaped(unit: u16) -> bool {
    matches!(unit, 0x30..=0x39 | 0x41..=0x5A | 0x61..=0x7A | 0x5F)
        || in_ascii_set(unit, b"-.!~*'()")
}

/// Bezahlt Kodieren oder Dekodieren von `units` Codeeinheiten.
fn spend_units(agent: &Agent, units: usize) -> Completion<()> {
    let steps = units.div_ceil(UNITS_PER_STEP);
    agent.spend_host_steps(u64::try_from(steps).unwrap_or(u64::MAX))
}

/// Encode ( string, extraUnescaped ) (Abschnitt 19.2.6.5): Was nicht
/// unkodiert bleibt, wird als UTF-8 zu `%XX` mit großen Hexziffern; ein
/// einzelnes Surrogat wirft einen URIError.
fn encode(agent: &mut Agent, string: &[u16], extra_unescaped: &[u8]) -> Completion<Vec<u16>> {
    spend_units(agent, string.len())?;
    let mut result = Vec::with_capacity(string.len());
    let mut k = 0;
    while let Some(&unit) = string.get(k) {
        if always_unescaped(unit) || in_ascii_set(unit, extra_unescaped) {
            result.push(unit);
            k += 1;
            continue;
        }
        let (code_point, count) = match (unit, string.get(k + 1)) {
            (0xD800..=0xDBFF, Some(&low @ 0xDC00..=0xDFFF)) => {
                let high = u32::from(unit) - 0xD800;
                let low = u32::from(low) - 0xDC00;
                (0x10000 + (high << 10) + low, 2)
            }
            (0xD800..=0xDFFF, _) => return Err(agent.throw_error(ErrorKind::URIError)),
            _ => (u32::from(unit), 1),
        };
        let Some(character) = char::from_u32(code_point) else {
            return Err(agent.throw_error(ErrorKind::URIError));
        };
        let mut octets = [0; 4];
        for &octet in character.encode_utf8(&mut octets).as_bytes() {
            result.push(u16::from(b'%'));
            result.push(u16::from(HEX_DIGITS[usize::from(octet >> 4)]));
            result.push(u16::from(HEX_DIGITS[usize::from(octet & 0x0F)]));
        }
        k += count;
    }
    Ok(result)
}

/// Die Hexziffern für Encode, groß geschrieben.
const HEX_DIGITS: [u8; 16] = *b"0123456789ABCDEF";

/// ParseHexOctet ( string, position ) (Abschnitt 19.2.6.7): das Byte aus
/// den beiden Hexziffern ab `position`, `None`, wenn es keine sind.
fn parse_hex_octet(string: &[u16], position: usize) -> Option<u8> {
    let digit = |index: usize| {
        let unit = *string.get(index)?;
        char::from_u32(u32::from(unit))?.to_digit(16)
    };
    let high = digit(position)?;
    let low = digit(position.checked_add(1)?)?;
    u8::try_from(high * 16 + low).ok()
}

/// Decode ( string, preserveEscapeSet ) (Abschnitt 19.2.6.6): Jede Folge
/// `%XX` wird zu dem Zeichen, das ihre Bytes in UTF-8 kodieren; ein
/// ASCII-Zeichen aus `preserve_escape_set` bleibt als `%XX` stehen. Eine
/// unvollständige Folge, eine falsche Hexziffer oder Bytes, die kein
/// gültiges UTF-8 für genau ein Zeichen sind, werfen einen URIError.
fn decode(agent: &mut Agent, string: &[u16], preserve_escape_set: &[u8]) -> Completion<Vec<u16>> {
    spend_units(agent, string.len())?;
    let mut result = Vec::with_capacity(string.len());
    let mut k = 0;
    while let Some(&unit) = string.get(k) {
        if unit != u16::from(b'%') {
            result.push(unit);
            k += 1;
            continue;
        }
        let start = k;
        let Some(byte) = parse_hex_octet(string, k + 1) else {
            return Err(agent.throw_error(ErrorKind::URIError));
        };
        k += 3;
        let length = byte.leading_ones();
        if length == 0 {
            if in_ascii_set(u16::from(byte), preserve_escape_set) {
                result.extend_from_slice(string.get(start..k).unwrap_or_default());
            } else {
                result.push(u16::from(byte));
            }
            continue;
        }
        if length == 1 || length > 4 {
            return Err(agent.throw_error(ErrorKind::URIError));
        }
        let mut octets = vec![byte];
        for _ in 1..length {
            if string.get(k) != Some(&u16::from(b'%')) {
                return Err(agent.throw_error(ErrorKind::URIError));
            }
            let Some(continuation) = parse_hex_octet(string, k + 1) else {
                return Err(agent.throw_error(ErrorKind::URIError));
            };
            octets.push(continuation);
            k += 3;
        }
        // `from_utf8` lehnt zu lange Formen, Surrogate und Werte über
        // U+10FFFF ab; die Länge kommt aus dem ersten Byte, also ist es
        // genau ein Zeichen.
        let Ok(text) = std::str::from_utf8(&octets) else {
            return Err(agent.throw_error(ErrorKind::URIError));
        };
        result.extend(text.encode_utf16());
    }
    Ok(result)
}

/// Gibt `units` als neue Zeichenkette zurück.
fn string_result<'s>(agent: &mut Agent, scope: &'s Scope, units: &[u16]) -> Completion<Local<'s>> {
    Ok(agent.heap_mut().alloc_string(scope, units)?)
}

/// decodeURI ( encodedURI ) (Abschnitt 19.2.6.1).
fn decode_uri<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let value = arguments.argument(agent, scope, 0);
    let units = string_units(agent, scope, value)?;
    let decoded = decode(agent, &units, URI_RESERVED_AND_HASH)?;
    string_result(agent, scope, &decoded)
}

/// decodeURIComponent ( encodedURIComponent ) (Abschnitt 19.2.6.2).
fn decode_uri_component<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let value = arguments.argument(agent, scope, 0);
    let units = string_units(agent, scope, value)?;
    let decoded = decode(agent, &units, b"")?;
    string_result(agent, scope, &decoded)
}

/// encodeURI ( uri ) (Abschnitt 19.2.6.3).
fn encode_uri<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let value = arguments.argument(agent, scope, 0);
    let units = string_units(agent, scope, value)?;
    let encoded = encode(agent, &units, URI_RESERVED_AND_HASH)?;
    string_result(agent, scope, &encoded)
}

/// encodeURIComponent ( uriComponent ) (Abschnitt 19.2.6.4).
fn encode_uri_component<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    arguments: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let value = arguments.argument(agent, scope, 0);
    let units = string_units(agent, scope, value)?;
    let encoded = encode(agent, &units, b"")?;
    string_result(agent, scope, &encoded)
}
