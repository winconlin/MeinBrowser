//! Die Umwandlung von JavaScript-Werten in IDL-Werte (WebIDL, Abschnitt
//! 3.2), wie sie die Bindings für Argumente, Attribute und Dictionaries
//! brauchen. Jede Funktion folgt einem Abschnitt; ein Wert, der nicht
//! passt, wirft einen TypeError.
//!
//! Die Zeichenkettentypen bleiben Zeichenketten des Heaps: DOMString kann
//! einzelne Surrogate enthalten (RS-9), USVString nicht mehr. Ganzzahlen
//! kommen als Rust-Zahlen zurück, `double` und `float` als `f64` und `f32`.
//! Unions, Promise-Typen, Puffer und Callback-Schnittstellen wandeln die
//! Bindings bisher selbst.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use crate::agent::{Agent, Completion, ErrorKind};
use crate::conversion::{to_number, to_string};
use crate::heap::{Local, Scope};
use crate::iterator::{get_iterator_from_method, iterator_step_value};
use crate::key::{PropertyKey, WellKnownSymbol};
use crate::object::{get_own_property, own_property_keys};
use crate::operations::{get, get_method, is_callable};
use crate::value::{Kind, Value};

/// Die erweiterten Attribute einer Ganzzahl (Abschnitt 3.3.1 und 3.3.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Integer {
    /// Ohne Attribut: Der Wert läuft modulo 2^Bits um.
    Wrap,
    /// [EnforceRange]: Was nicht passt, wirft einen TypeError.
    EnforceRange,
    /// [Clamp]: Was nicht passt, wird auf die Grenze gesetzt.
    Clamp,
}

/// ConvertToInt (Abschnitt 3.2.4.9) für eine schon umgewandelte Number
/// `x`, mit `bits` Bits (8, 16, 32 oder 64) und mit oder ohne Vorzeichen.
/// `None` steht für den TypeError aus [EnforceRange].
pub fn convert_to_int(x: f64, bits: u32, signed: bool, mode: Integer) -> Option<i128> {
    // Schritte 1 bis 3: die Grenzen; mit 64 Bits die sicheren Ganzzahlen.
    let (lower, upper): (f64, f64) = if bits == 64 {
        let safe = 9_007_199_254_740_991.0;
        (if signed { -safe } else { 0.0 }, safe)
    } else {
        let size = 2f64.powi(i32::try_from(bits).unwrap_or(32));
        if signed {
            (-size / 2.0, size / 2.0 - 1.0)
        } else {
            (0.0, size - 1.0)
        }
    };
    // Schritt 5: −0 wird +0.
    let x = if x == 0.0 { 0.0 } else { x };
    match mode {
        // Schritt 6.
        Integer::EnforceRange => {
            if !x.is_finite() {
                return None;
            }
            let x = x.trunc();
            if x < lower || x > upper {
                return None;
            }
            return Some(exact(x));
        }
        // Schritt 7.
        Integer::Clamp if !x.is_nan() => {
            let x = x.clamp(lower, upper).round_ties_even() + 0.0;
            return Some(exact(x));
        }
        _ => {}
    }
    // Schritt 8.
    if !x.is_finite() || x == 0.0 {
        return Some(0);
    }
    // Schritte 9 bis 12.
    let modulus = 1i128 << bits;
    let x = x.trunc();
    // Ab 2^126 ist jede Number ein Vielfaches von 2^64, also 0 modulo
    // 2^Bits; darunter passt sie genau in i128.
    let wrapped = if x.abs() < 2f64.powi(126) {
        exact(x).rem_euclid(modulus)
    } else {
        0
    };
    if signed && wrapped >= modulus / 2 {
        Some(wrapped - modulus)
    } else {
        Some(wrapped)
    }
}

/// Eine ganzzahlige Number unter 2^126 als i128.
fn exact(x: f64) -> i128 {
    // Die Aufrufer übergeben nur ganzzahlige Werte unter 2^126; `as` ist
    // dort genau.
    #[allow(clippy::cast_possible_truncation)]
    let value = x as i128;
    value
}

fn integer(
    agent: &mut Agent,
    scope: &Scope,
    value: Local<'_>,
    bits: u32,
    signed: bool,
    mode: Integer,
) -> Completion<i128> {
    let x = to_number(agent, scope, value)?;
    convert_to_int(x, bits, signed, mode).ok_or_else(|| agent.throw_error(ErrorKind::TypeError))
}

/// `byte` (Abschnitt 3.2.4.1).
pub fn to_byte(
    agent: &mut Agent,
    scope: &Scope,
    value: Local<'_>,
    mode: Integer,
) -> Completion<i8> {
    let x = integer(agent, scope, value, 8, true, mode)?;
    Ok(i8::try_from(x).unwrap_or_default())
}

/// `octet` (Abschnitt 3.2.4.2).
pub fn to_octet(
    agent: &mut Agent,
    scope: &Scope,
    value: Local<'_>,
    mode: Integer,
) -> Completion<u8> {
    let x = integer(agent, scope, value, 8, false, mode)?;
    Ok(u8::try_from(x).unwrap_or_default())
}

/// `short` (Abschnitt 3.2.4.3).
pub fn to_short(
    agent: &mut Agent,
    scope: &Scope,
    value: Local<'_>,
    mode: Integer,
) -> Completion<i16> {
    let x = integer(agent, scope, value, 16, true, mode)?;
    Ok(i16::try_from(x).unwrap_or_default())
}

/// `unsigned short` (Abschnitt 3.2.4.4).
pub fn to_unsigned_short(
    agent: &mut Agent,
    scope: &Scope,
    value: Local<'_>,
    mode: Integer,
) -> Completion<u16> {
    let x = integer(agent, scope, value, 16, false, mode)?;
    Ok(u16::try_from(x).unwrap_or_default())
}

/// `long` (Abschnitt 3.2.4.5).
pub fn to_long(
    agent: &mut Agent,
    scope: &Scope,
    value: Local<'_>,
    mode: Integer,
) -> Completion<i32> {
    let x = integer(agent, scope, value, 32, true, mode)?;
    Ok(i32::try_from(x).unwrap_or_default())
}

/// `unsigned long` (Abschnitt 3.2.4.6).
pub fn to_unsigned_long(
    agent: &mut Agent,
    scope: &Scope,
    value: Local<'_>,
    mode: Integer,
) -> Completion<u32> {
    let x = integer(agent, scope, value, 32, false, mode)?;
    Ok(u32::try_from(x).unwrap_or_default())
}

/// `long long` (Abschnitt 3.2.4.7).
pub fn to_long_long(
    agent: &mut Agent,
    scope: &Scope,
    value: Local<'_>,
    mode: Integer,
) -> Completion<i64> {
    let x = integer(agent, scope, value, 64, true, mode)?;
    Ok(i64::try_from(x).unwrap_or_default())
}

/// `unsigned long long` (Abschnitt 3.2.4.8).
pub fn to_unsigned_long_long(
    agent: &mut Agent,
    scope: &Scope,
    value: Local<'_>,
    mode: Integer,
) -> Completion<u64> {
    let x = integer(agent, scope, value, 64, false, mode)?;
    Ok(u64::try_from(x).unwrap_or_default())
}

/// `boolean` (Abschnitt 3.2.3): ToBoolean, wirft nie.
pub fn to_boolean(agent: &Agent, value: Local<'_>) -> bool {
    let heap = agent.heap();
    crate::conversion::to_boolean(heap, heap.get(value))
}

/// `double` (Abschnitt 3.2.4.12): NaN und unendliche Werte werfen einen
/// TypeError.
pub fn to_double(agent: &mut Agent, scope: &Scope, value: Local<'_>) -> Completion<f64> {
    let x = to_number(agent, scope, value)?;
    if x.is_finite() {
        Ok(x)
    } else {
        Err(agent.throw_error(ErrorKind::TypeError))
    }
}

/// `unrestricted double` (Abschnitt 3.2.4.13).
pub fn to_unrestricted_double(
    agent: &mut Agent,
    scope: &Scope,
    value: Local<'_>,
) -> Completion<f64> {
    to_number(agent, scope, value)
}

/// `float` (Abschnitt 3.2.4.10): die nächste Zahl einfacher Genauigkeit
/// (gerade Mantisse bei Gleichstand); NaN, unendliche Werte und solche,
/// die zu 2^128 gerundet würden, werfen einen TypeError.
pub fn to_float(agent: &mut Agent, scope: &Scope, value: Local<'_>) -> Completion<f32> {
    let x = to_number(agent, scope, value)?;
    let y = nearest_float(x);
    if x.is_finite() && y.is_finite() {
        Ok(y)
    } else {
        Err(agent.throw_error(ErrorKind::TypeError))
    }
}

/// `unrestricted float` (Abschnitt 3.2.4.11): wie `float`, aber 2^128
/// wird +∞.
pub fn to_unrestricted_float(
    agent: &mut Agent,
    scope: &Scope,
    value: Local<'_>,
) -> Completion<f32> {
    let x = to_number(agent, scope, value)?;
    Ok(nearest_float(x))
}

/// Die nächste Zahl einfacher Genauigkeit; was zu 2^128 runden würde, wird
/// unendlich. Das Vorzeichen von 0 bleibt.
fn nearest_float(x: f64) -> f32 {
    // Rust rundet `f64 as f32` zur nächsten Zahl mit gerader Mantisse bei
    // Gleichstand und gibt ±∞, wo WebIDL ±2^128 nimmt.
    #[allow(clippy::cast_possible_truncation)]
    let y = x as f32;
    y
}

/// `DOMString` (Abschnitt 3.2.10): ToString. Symbole werfen einen
/// TypeError.
pub fn to_dom_string<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    value: Local<'_>,
) -> Completion<Local<'s>> {
    to_string(agent, scope, value)
}

/// `DOMString` mit [LegacyNullToEmptyString] (Abschnitt 3.3.10): *null*
/// wird die leere Zeichenkette.
pub fn to_dom_string_null_empty<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    value: Local<'_>,
) -> Completion<Local<'s>> {
    if agent.heap().get(value).is_null() {
        return Ok(agent.heap_mut().alloc_string(scope, &[])?);
    }
    to_string(agent, scope, value)
}

/// `USVString` (Abschnitt 3.2.12): ToString, dann jedes einzelne Surrogat
/// als U+FFFD.
pub fn to_usv_string<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    value: Local<'_>,
) -> Completion<Local<'s>> {
    let string = to_string(agent, scope, value)?;
    let units = string_units(agent, string);
    let scalar = scalar_values(&units);
    if scalar == units {
        return Ok(string);
    }
    Ok(agent.heap_mut().alloc_string(scope, &scalar)?)
}

/// `ByteString` (Abschnitt 3.2.11): ToString; eine Codeeinheit über 255
/// wirft einen TypeError.
pub fn to_byte_string<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    value: Local<'_>,
) -> Completion<Local<'s>> {
    let string = to_string(agent, scope, value)?;
    if string_units(agent, string).iter().any(|&unit| unit > 0xFF) {
        return Err(agent.throw_error(ErrorKind::TypeError));
    }
    Ok(string)
}

/// So viele Codeeinheiten kostet ein Arbeitsschritt des Hosts, wenn er eine
/// Zeichenkette aus dem Heap kopiert oder prüft
/// ([`string_units_charged`]). Festgelegt von diesem Browser.
pub const UNITS_PER_HOST_STEP: usize = 256;

/// Die Codeeinheiten einer Zeichenkette als Kopie für Rust, bezahlt aus der
/// Quote, bevor kopiert wird: ein Arbeitsschritt des Hosts
/// ([`Agent::spend_host_steps`]) je angefangene [`UNITS_PER_HOST_STEP`]
/// Codeeinheiten. Reicht die Quote nicht, wird nichts kopiert, und es kommt
/// [`crate::agent::Abrupt::Exhausted`]. Leer für andere Werte. So kostet
/// der Übergang vom Heap in den Speicher von Rust Arbeit nach seiner Größe,
/// wie jede andere Arbeit eines Bindings; was danach in Rust wächst, muss
/// der Host selbst begrenzen.
pub fn string_units_charged(agent: &Agent, value: Local<'_>) -> Completion<Vec<u16>> {
    let length = {
        let heap = agent.heap();
        match heap.get(value).kind() {
            Kind::String(string) => heap.string_len(string),
            _ => 0,
        }
    };
    let steps = length.div_ceil(UNITS_PER_HOST_STEP);
    agent.spend_host_steps(u64::try_from(steps).unwrap_or(u64::MAX))?;
    Ok(string_units(agent, value))
}

/// Die Codeeinheiten einer Zeichenkette, leer für andere Werte. Kopiert
/// ohne zu bezahlen; für Kopien, deren Größe ein Skript bestimmt, gibt es
/// [`string_units_charged`].
pub fn string_units(agent: &Agent, value: Local<'_>) -> Vec<u16> {
    let heap = agent.heap();
    match heap.get(value).kind() {
        Kind::String(string) => heap.string_units(string),
        _ => Vec::new(),
    }
}

/// Die Folge von Skalarwerten zu `units` (Infra, *convert to scalar value
/// string*): Jedes einzelne Surrogat wird U+FFFD.
pub fn scalar_values(units: &[u16]) -> Vec<u16> {
    let mut result = Vec::with_capacity(units.len());
    let mut index = 0;
    while let Some(&unit) = units.get(index) {
        match unit {
            0xD800..=0xDBFF => match units.get(index + 1) {
                Some(&low @ 0xDC00..=0xDFFF) => {
                    result.push(unit);
                    result.push(low);
                    index += 1;
                }
                _ => result.push(0xFFFD),
            },
            0xDC00..=0xDFFF => result.push(0xFFFD),
            _ => result.push(unit),
        }
        index += 1;
    }
    result
}

/// `object` (Abschnitt 3.2.15): Andere Werte als Objekte werfen einen
/// TypeError.
pub fn to_object_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    value: Local<'_>,
) -> Completion<Local<'s>> {
    let found = agent.heap().get(value);
    if matches!(found.kind(), Kind::Object(_)) {
        Ok(agent.heap().local(scope, found))
    } else {
        Err(agent.throw_error(ErrorKind::TypeError))
    }
}

/// Ob der Wert *undefined* oder *null* ist, für nullable Typen (Abschnitt
/// 3.2.21) und optionale Argumente.
pub fn is_nullish(agent: &Agent, value: Local<'_>) -> bool {
    let value = agent.heap().get(value);
    value.is_undefined() || value.is_null()
}

/// Ein Callback-Funktionstyp (Abschnitt 3.2.20): eine aufrufbare Funktion.
/// Mit [LegacyTreatNonObjectAsNull] (Abschnitt 3.3.15, für Attribute von
/// Ereignis-Handlern) wird jeder Wert, der kein Objekt ist, `None`, und
/// ein Objekt, das sich nicht aufrufen lässt, bleibt erhalten; sonst wirft
/// alles, was sich nicht aufrufen lässt, einen TypeError.
pub fn to_callback_function<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    value: Local<'_>,
    treat_non_object_as_null: bool,
) -> Completion<Option<Local<'s>>> {
    let found = agent.heap().get(value);
    if treat_non_object_as_null {
        return Ok(
            matches!(found.kind(), Kind::Object(_)).then(|| agent.heap().local(scope, found))
        );
    }
    if is_callable(agent.heap(), found) {
        Ok(Some(agent.heap().local(scope, found)))
    } else {
        Err(agent.throw_error(ErrorKind::TypeError))
    }
}

/// `sequence<T>` (Abschnitt 3.2.27): Der Wert muss ein Objekt mit
/// @@iterator sein; `convert` wandelt jedes Element in der Reihenfolge des
/// Iterators. Wie in WebIDL schließt ein Fehler den Iterator nicht.
pub fn to_sequence<'s, T>(
    agent: &mut Agent,
    scope: &'s Scope,
    value: Local<'_>,
    convert: impl FnMut(&mut Agent, &'s Scope, Local<'s>) -> Completion<T>,
) -> Completion<Vec<T>> {
    if !matches!(agent.heap().get(value).kind(), Kind::Object(_)) {
        return Err(agent.throw_error(ErrorKind::TypeError));
    }
    let key = PropertyKey::Symbol(agent.well_known_symbol(scope, WellKnownSymbol::Iterator));
    let Some(method) = get_method(agent, scope, value, key)? else {
        return Err(agent.throw_error(ErrorKind::TypeError));
    };
    to_sequence_from_method(agent, scope, value, method, convert)
}

/// `sequence<T>` mit einer Methode für @@iterator, die der Aufrufer schon
/// geholt hat (*create a sequence from an iterable* mit *method*,
/// Abschnitt 3.2.27). So arbeiten Overloads und Unions (Abschnitte 3.7.7
/// und 3.2.24): Die Auswahl holt @@iterator genau einmal, um zu
/// entscheiden, und wandelt dann mit eben dieser Methode um; ein zweites
/// GetMethod würde den Getter noch einmal ausführen. `value` muss ein
/// Objekt sein, `method` aufrufbar; sonst wirft der Aufruf der Methode den
/// TypeError. Fehler, Reihenfolge und Quote wie bei [`to_sequence`].
pub fn to_sequence_from_method<'s, T>(
    agent: &mut Agent,
    scope: &'s Scope,
    value: Local<'_>,
    method: Local<'_>,
    mut convert: impl FnMut(&mut Agent, &'s Scope, Local<'s>) -> Completion<T>,
) -> Completion<Vec<T>> {
    let (iterator, next) = get_iterator_from_method(agent, scope, value, method)?;
    let mut items = Vec::new();
    while let Some(item) = iterator_step_value(agent, scope, iterator, next)? {
        items.push(convert(agent, scope, item)?);
    }
    Ok(items)
}

/// `record<K, V>` (Abschnitt 3.2.28) mit einem Zeichenkettentyp als `K`,
/// wie WebIDL es verlangt: die eigenen aufzählbaren Eigenschaften in der
/// Reihenfolge von [[OwnPropertyKeys]], jeder Schlüssel mit `convert_key`
/// gewandelt (ein Symbol wirft dabei den TypeError aus ToString), dann
/// sein Wert mit Get und `convert_value`. Ergibt ein Schlüssel nach der
/// Umwandlung einen schon vorhandenen, etwa zwei verschiedene einzelne
/// Surrogate als `USVString`, ersetzt der neue Wert den alten an dessen
/// Stelle (Infra, *set*). Andere Werte als Objekte werfen einen
/// TypeError. Jeder Schlüssel wird für den Vergleich kopiert und kostet
/// Arbeit wie [`string_units_charged`].
pub fn to_record<'s, V>(
    agent: &mut Agent,
    scope: &'s Scope,
    value: Local<'_>,
    mut convert_key: impl FnMut(&mut Agent, &'s Scope, Local<'s>) -> Completion<Local<'s>>,
    mut convert_value: impl FnMut(&mut Agent, &'s Scope, Local<'s>) -> Completion<V>,
) -> Completion<Vec<(Local<'s>, V)>> {
    if !matches!(agent.heap().get(value).kind(), Kind::Object(_)) {
        return Err(agent.throw_error(ErrorKind::TypeError));
    }
    let mut result: Vec<(Local<'s>, V)> = Vec::new();
    let mut positions: BTreeMap<Vec<u16>, usize> = BTreeMap::new();
    for key in own_property_keys(agent, scope, value)? {
        let Some(descriptor) = get_own_property(agent, scope, value, key)? else {
            continue;
        };
        if descriptor.enumerable != Some(true) {
            continue;
        }
        let key_value = agent.key_as_value(scope, key)?;
        let typed_key = convert_key(agent, scope, key_value)?;
        let property = get(agent, scope, value, key)?;
        let typed_value = convert_value(agent, scope, property)?;
        let units = string_units_charged(agent, typed_key)?;
        match positions.get(&units) {
            Some(&index) => {
                if let Some(entry) = result.get_mut(index) {
                    entry.1 = typed_value;
                }
            }
            None => {
                positions.insert(units, result.len());
                result.push((typed_key, typed_value));
            }
        }
    }
    Ok(result)
}

/// Schritt 1 der Umwandlung in ein Dictionary (Abschnitt 3.2.19): ob der
/// Wert Mitglieder liefern kann. *undefined* und *null* stehen für ein
/// leeres Dictionary (`false`), andere Werte als Objekte werfen einen
/// TypeError.
pub fn dictionary(agent: &mut Agent, value: Local<'_>) -> Completion<bool> {
    let found = agent.heap().get(value);
    if found.is_undefined() || found.is_null() {
        return Ok(false);
    }
    if matches!(found.kind(), Kind::Object(_)) {
        Ok(true)
    } else {
        Err(agent.throw_error(ErrorKind::TypeError))
    }
}

/// Der Wert eines Mitglieds `name` eines Dictionary (Abschnitt 3.2.19,
/// Schritte 4.1.4.1 bis 4.1.4.3), `None` für *undefined* oder ein leeres
/// Dictionary. Die Bindings lesen die Mitglieder in lexikographischer
/// Reihenfolge, erst die der Eltern-Dictionaries.
pub fn dictionary_member<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    value: Local<'_>,
    name: &str,
) -> Completion<Option<Local<'s>>> {
    if !dictionary(agent, value)? {
        return Ok(None);
    }
    let units: Vec<u16> = name.encode_utf16().collect();
    let key = agent.key_from_units(scope, &units)?;
    let member = get(agent, scope, value, key)?;
    Ok((!agent.heap().get(member).is_undefined()).then_some(member))
}

/// Der Wert eines IDL-Typs `undefined` (Abschnitt 3.2.1) und das Ergebnis
/// einer Operation ohne Rückgabewert.
pub fn undefined<'s>(agent: &Agent, scope: &'s Scope) -> Local<'s> {
    agent.heap().local(scope, Value::UNDEFINED)
}
