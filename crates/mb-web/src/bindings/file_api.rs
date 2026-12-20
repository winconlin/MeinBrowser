//! `Blob` und `File` aus der File API (W3C, Abschnitte 3 und 4).
//!
//! ```webidl
//! [Exposed=(Window,Worker), Serializable]
//! interface Blob {
//!   constructor(optional sequence<BlobPart> blobParts,
//!               optional BlobPropertyBag options = {});
//!   readonly attribute unsigned long long size;
//!   readonly attribute DOMString type;
//!   Blob slice(optional [Clamp] long long start,
//!              optional [Clamp] long long end,
//!              optional DOMString contentType);
//!   [NewObject] ReadableStream stream();
//!   [NewObject] Promise<USVString> text();
//!   [NewObject] Promise<ArrayBuffer> arrayBuffer();
//!   [NewObject] Promise<Uint8Array> bytes();
//! };
//! enum EndingType { "transparent", "native" };
//! dictionary BlobPropertyBag {
//!   DOMString type = "";
//!   EndingType endings = "transparent";
//! };
//! typedef (BufferSource or Blob or USVString) BlobPart;
//!
//! [Exposed=(Window,Worker), Serializable]
//! interface File : Blob {
//!   constructor(sequence<BlobPart> fileBits, USVString fileName,
//!               optional FilePropertyBag options = {});
//!   readonly attribute DOMString name;
//!   readonly attribute long long lastModified;
//! };
//! dictionary FilePropertyBag : BlobPropertyBag {
//!   long long lastModified;
//! };
//! ```
//!
//! Die Bytes eines Blob liegen in einem `ArrayBuffer`, den kein Skript
//! sieht (Platz [`STORAGE`]); ein Ausschnitt (`slice`) teilt ihn und merkt
//! sich Anfang und Länge. So zählen die Bytes zum Heap der Seite und
//! verschwinden mit dem letzten Blob, der sie nennt. Anfang, Länge, Typ
//! und bei `File` Name und `lastModified` stehen in einer internen Zelle
//! (Platz [`RECORD`]).
//!
//! Abweichungen: `stream()` fehlt, denn es gibt noch keine Streams; `text()`,
//! `arrayBuffer()` und `bytes()` geben ein Promise, das schon erfüllt ist,
//! statt die Bytes in Tasks zu lesen. Blob und File lassen sich noch nicht
//! klonen (`structuredClone`, `postMessage`), es gibt keine Blob-URLs und
//! keinen `FileReader`. Ein Zeilenende für `endings: "native"` ist unter
//! Windows CR LF, sonst LF.

use mb_js::agent::{Agent, Completion, ErrorKind};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::heap::{Local, Scope};
use mb_js::host::Host;
use mb_js::platform::idl::{self, Integer};
use mb_js::platform::{
    Attribute, Interface, array_buffer_bytes, buffer_source_bytes, bytes_fit, create_array_buffer,
    create_platform_object, create_platform_object_for, create_uint8_array, implements,
    is_buffer_source, promise_from_result, require_new_target, slot, this_object, throw_type_error,
};
use mb_js::realm::RealmId;

use super::{
    cell_get, cell_number, cell_set, cell_set_number, entry, interface_object, new_cell, number,
    require_arguments, string_value,
};
use crate::script::host::window_host;

/// Der Platz mit dem `ArrayBuffer` der Bytes, *undefined* für einen leeren
/// Blob.
const STORAGE: usize = 0;
/// Der Platz mit der Zelle aus Anfang, Länge, Typ, Name und
/// `lastModified`.
const RECORD: usize = 1;

// Die Felder der Zelle.
/// Wo der Blob im `ArrayBuffer` beginnt.
const OFFSET: usize = 0;
const SIZE: usize = 1;
const TYPE: usize = 2;
/// `File.name`, *undefined* für einen Blob, der kein File ist.
const NAME: usize = 3;
const LAST_MODIFIED: usize = 4;
const FIELDS: usize = 5;

static BLOB_OBJECT: Builtin = interface_object("Blob", 0, construct_blob);
static SIZE_GETTER: Builtin = entry("get size", 0, get_size);
static TYPE_GETTER: Builtin = entry("get type", 0, get_type);
static BLOB_ATTRIBUTES: [Attribute; 2] = [
    Attribute::readonly("size", &SIZE_GETTER),
    Attribute::readonly("type", &TYPE_GETTER),
];
static BLOB_OPERATIONS: [Builtin; 4] = [
    entry("slice", 0, blob_slice),
    entry("text", 0, blob_text),
    entry("arrayBuffer", 0, blob_array_buffer),
    entry("bytes", 0, blob_bytes_operation),
];

/// Die Schnittstelle `Blob`.
pub(crate) static BLOB: Interface = Interface {
    attributes: &BLOB_ATTRIBUTES,
    operations: &BLOB_OPERATIONS,
    ..Interface::new("Blob", &BLOB_OBJECT)
};

static FILE_OBJECT: Builtin = interface_object("File", 2, construct_file);
static NAME_GETTER: Builtin = entry("get name", 0, get_name);
static LAST_MODIFIED_GETTER: Builtin = entry("get lastModified", 0, get_last_modified);
static FILE_ATTRIBUTES: [Attribute; 2] = [
    Attribute::readonly("name", &NAME_GETTER),
    Attribute::readonly("lastModified", &LAST_MODIFIED_GETTER),
];

/// Die Schnittstelle `File`.
pub(crate) static FILE: Interface = Interface {
    parent: Some(&BLOB),
    attributes: &FILE_ATTRIBUTES,
    ..Interface::new("File", &FILE_OBJECT)
};

/// Ein Teil von `blobParts` nach der Umwandlung (WebIDL): Die Bytes eines
/// Puffers liest erst *process blob parts*, nachdem auch die Optionen
/// umgewandelt sind.
enum Part<'s> {
    Blob(Local<'s>),
    Buffer(Local<'s>),
    Text(Vec<u16>),
}

/// Ein Wert vom Typ `BlobPart`: ein Blob, ein Puffer, sonst ein
/// `USVString`.
fn to_blob_part<'s>(agent: &mut Agent, scope: &'s Scope, value: Local<'s>) -> Completion<Part<'s>> {
    if implements(agent, value, &BLOB) {
        return Ok(Part::Blob(value));
    }
    if is_buffer_source(agent, scope, value)? {
        return Ok(Part::Buffer(value));
    }
    let string = idl::to_usv_string(agent, scope, value)?;
    Ok(Part::Text(idl::string_units_charged(agent, string)?))
}

/// `optional sequence<BlobPart>`: *undefined* ist keine Liste.
fn to_blob_parts<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    value: Local<'_>,
) -> Completion<Vec<Part<'s>>> {
    if agent.heap().get(value).is_undefined() {
        return Ok(Vec::new());
    }
    idl::to_sequence(agent, scope, value, to_blob_part)
}

/// Die Mitglieder von `BlobPropertyBag`: `endings` (`true` für `native`)
/// und `type`, in lexikographischer Reihenfolge gelesen.
fn blob_property_bag(
    agent: &mut Agent,
    scope: &Scope,
    options: Local<'_>,
) -> Completion<(bool, Vec<u16>)> {
    let native = match idl::dictionary_member(agent, scope, options, "endings")? {
        Some(value) => {
            let value = idl::to_dom_string(agent, scope, value)?;
            match idl::string_units(agent, value).as_slice() {
                units if units == utf16("native").as_slice() => true,
                units if units == utf16("transparent").as_slice() => false,
                _ => return Err(throw_type_error(agent)),
            }
        }
        None => false,
    };
    let content_type = match idl::dictionary_member(agent, scope, options, "type")? {
        Some(value) => {
            let value = idl::to_dom_string(agent, scope, value)?;
            idl::string_units_charged(agent, value)?
        }
        None => Vec::new(),
    };
    Ok((native, content_type))
}

fn utf16(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// Der Typ eines Blob aus `type` oder `contentType`: leer, wenn ein Zeichen
/// außerhalb von U+0020 bis U+007E vorkommt, sonst in ASCII-
/// Kleinbuchstaben.
fn normalized_type(units: &[u16]) -> Vec<u16> {
    if units.iter().any(|&unit| !(0x20..=0x7E).contains(&unit)) {
        return Vec::new();
    }
    units
        .iter()
        .map(|&unit| {
            if (u16::from(b'A')..=u16::from(b'Z')).contains(&unit) {
                unit | 0x20
            } else {
                unit
            }
        })
        .collect()
}

/// *convert line endings to native*: CR LF, CR und LF werden das
/// Zeilenende der Plattform.
fn native_line_endings(units: &[u16]) -> Vec<u16> {
    let native: &[u16] = if cfg!(windows) { &[13, 10] } else { &[10] };
    let mut output = Vec::with_capacity(units.len());
    let mut index = 0;
    while let Some(&unit) = units.get(index) {
        match unit {
            13 => {
                output.extend_from_slice(native);
                if units.get(index.saturating_add(1)) == Some(&10) {
                    index = index.saturating_add(1);
                }
            }
            10 => output.extend_from_slice(native),
            _ => output.push(unit),
        }
        index = index.saturating_add(1);
    }
    output
}

/// Hängt `more` an `bytes`, wenn das Ergebnis noch in einen `ArrayBuffer`
/// passen kann, sonst ein RangeError wie bei einem zu großen Puffer.
fn append(agent: &mut Agent, bytes: &mut Vec<u8>, more: &[u8]) -> Completion<()> {
    let length = bytes.len().saturating_add(more.len());
    if !bytes_fit(agent, length) {
        return Err(agent.throw_error(ErrorKind::RangeError));
    }
    bytes.extend_from_slice(more);
    Ok(())
}

/// *process blob parts*: die Bytes aller Teile hintereinander, Text als
/// UTF-8, mit `native` vorher mit den Zeilenenden der Plattform.
fn process_blob_parts(
    agent: &mut Agent,
    scope: &Scope,
    parts: &[Part<'_>],
    native: bool,
) -> Completion<Vec<u8>> {
    let mut bytes = Vec::new();
    for part in parts {
        match part {
            Part::Text(units) => {
                let units = if native {
                    native_line_endings(units)
                } else {
                    units.clone()
                };
                let text = String::from_utf16_lossy(&units);
                append(agent, &mut bytes, text.as_bytes())?;
            }
            Part::Buffer(buffer) => {
                let more = buffer_source_bytes(agent, scope, *buffer)?;
                append(agent, &mut bytes, &more)?;
            }
            Part::Blob(blob) => {
                let more = blob_bytes(agent, scope, *blob)?;
                append(agent, &mut bytes, &more)?;
            }
        }
    }
    Ok(bytes)
}

/// Die Plätze eines neuen Blob: ein `ArrayBuffer` mit `bytes` (keiner für
/// keine Bytes) und die Zelle mit Länge, Typ und, für ein File, Name und
/// `lastModified`.
fn blob_slots<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    realm: RealmId,
    bytes: &[u8],
    content_type: &[u16],
    file: Option<(&[u16], f64)>,
) -> Completion<[Local<'s>; 2]> {
    let storage = if bytes.is_empty() {
        idl::undefined(agent, scope)
    } else {
        create_array_buffer(agent, scope, realm, bytes)?
    };
    let record = new_cell(agent, scope, FIELDS)?;
    cell_set_number(agent, record, OFFSET, 0.0);
    // Längen von Puffern liegen unter 2⁵³ und sind als Number exakt.
    cell_set_number(agent, record, SIZE, bytes.len() as f64);
    let content_type = string_value(agent, scope, content_type)?;
    cell_set(agent, record, TYPE, content_type);
    if let Some((name, last_modified)) = file {
        let name = string_value(agent, scope, name)?;
        cell_set(agent, record, NAME, name);
        cell_set_number(agent, record, LAST_MODIFIED, last_modified);
    }
    Ok([storage, record])
}

/// Ein neues `File` des Browsers im Realm `realm`, etwa für ein `input
/// type=file` in der Eintragsliste.
pub(crate) fn create_file<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    realm: RealmId,
    bytes: &[u8],
    content_type: &str,
    name: &str,
    last_modified: f64,
) -> Completion<Local<'s>> {
    let slots = blob_slots(
        agent,
        scope,
        realm,
        bytes,
        &utf16(content_type),
        Some((&utf16(name), last_modified)),
    )?;
    create_platform_object(agent, scope, realm, &FILE, &slots)
}

/// Ein neues `File` im Realm `realm` mit den Bytes und dem Typ des Blob
/// `blob` und dem Namen `name` (XHR, *create an entry*). `lastModified`
/// ist das des Blob, wenn er ein File ist, sonst jetzt.
pub(crate) fn renamed_file<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    realm: RealmId,
    blob: Local<'_>,
    name: Local<'_>,
) -> Completion<Local<'s>> {
    let storage = slot(agent, scope, blob, STORAGE);
    let old = slot(agent, scope, blob, RECORD);
    let record = new_cell(agent, scope, FIELDS)?;
    for field in [OFFSET, SIZE, TYPE] {
        let value = cell_get(agent, scope, old, field);
        cell_set(agent, record, field, value);
    }
    let last_modified = match cell_number(agent, old, LAST_MODIFIED) {
        Some(time) if implements(agent, blob, &FILE) => time,
        _ => current_time(agent)?,
    };
    cell_set(agent, record, NAME, name);
    cell_set_number(agent, record, LAST_MODIFIED, last_modified);
    create_platform_object(agent, scope, realm, &FILE, &[storage, record])
}

/// Die aktuelle Zeit in ganzen Millisekunden seit 1970, wie `Date.now()`.
fn current_time(agent: &mut Agent) -> Completion<f64> {
    Ok(window_host(agent)?.current_time().floor())
}

/// Die Bytes des Blob `blob`, bezahlt aus der Arbeitsquote.
pub(crate) fn blob_bytes(agent: &mut Agent, scope: &Scope, blob: Local<'_>) -> Completion<Vec<u8>> {
    let storage = slot(agent, scope, blob, STORAGE);
    let record = slot(agent, scope, blob, RECORD);
    let offset = cell_number(agent, record, OFFSET).unwrap_or(0.0);
    let size = cell_number(agent, record, SIZE).unwrap_or(0.0);
    // Anfang und Länge sind ganze Zahlen innerhalb des Puffers.
    array_buffer_bytes(agent, storage, offset as usize, size as usize)
}

/// Typ und, bei einem File, Name des Blob `blob` als Rust-Text.
pub(crate) fn blob_type_and_name(
    agent: &mut Agent,
    scope: &Scope,
    blob: Local<'_>,
) -> Completion<(String, String)> {
    let record = slot(agent, scope, blob, RECORD);
    let content_type = cell_get(agent, scope, record, TYPE);
    let name = cell_get(agent, scope, record, NAME);
    let content_type = idl::string_units_charged(agent, content_type)?;
    let name = idl::string_units_charged(agent, name)?;
    Ok((
        String::from_utf16_lossy(&content_type),
        String::from_utf16_lossy(&name),
    ))
}

/// `lastModified` des Blob `blob`, wenn er ein File ist.
pub(crate) fn file_last_modified(agent: &mut Agent, scope: &Scope, blob: Local<'_>) -> Option<f64> {
    if !implements(agent, blob, &FILE) {
        return None;
    }
    let record = slot(agent, scope, blob, RECORD);
    cell_number(agent, record, LAST_MODIFIED)
}

/// Die Länge des Blob `blob` in Bytes.
pub(crate) fn blob_size(agent: &mut Agent, scope: &Scope, blob: Local<'_>) -> f64 {
    let record = slot(agent, scope, blob, RECORD);
    cell_number(agent, record, SIZE).unwrap_or(0.0)
}

// Konstruktoren

fn construct_blob<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    require_new_target(agent, call)?;
    let parts = call.argument(agent, scope, 0);
    let parts = to_blob_parts(agent, scope, parts)?;
    let options = call.argument(agent, scope, 1);
    let (native, content_type) = blob_property_bag(agent, scope, options)?;
    let bytes = process_blob_parts(agent, scope, &parts, native)?;
    let content_type = normalized_type(&content_type);
    let slots = blob_slots(agent, scope, call.realm, &bytes, &content_type, None)?;
    create_platform_object_for(agent, scope, call, &BLOB, &slots)
}

fn construct_file<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    require_new_target(agent, call)?;
    require_arguments(agent, call, 2)?;
    let parts = call.argument(agent, scope, 0);
    let parts = idl::to_sequence(agent, scope, parts, to_blob_part)?;
    let name = call.argument(agent, scope, 1);
    let name = idl::to_usv_string(agent, scope, name)?;
    let name = idl::string_units_charged(agent, name)?;
    let options = call.argument(agent, scope, 2);
    let (native, content_type) = blob_property_bag(agent, scope, options)?;
    let last_modified = match idl::dictionary_member(agent, scope, options, "lastModified")? {
        // Ein `long long` liegt nicht immer unter 2⁵³; als Number wird es
        // gerundet wie in den Browsern.
        Some(value) => idl::to_long_long(agent, scope, value, Integer::Wrap)? as f64,
        None => current_time(agent)?,
    };
    let bytes = process_blob_parts(agent, scope, &parts, native)?;
    let content_type = normalized_type(&content_type);
    let slots = blob_slots(
        agent,
        scope,
        call.realm,
        &bytes,
        &content_type,
        Some((&name, last_modified)),
    )?;
    create_platform_object_for(agent, scope, call, &FILE, &slots)
}

// Attribute

/// Die Zelle des Blob `this`.
fn this_record<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    interface: &'static Interface,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, interface)?;
    Ok(slot(agent, scope, this, RECORD))
}

fn get_size<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let record = this_record(agent, scope, call, &BLOB)?;
    let size = cell_number(agent, record, SIZE).unwrap_or(0.0);
    Ok(number(agent, scope, size))
}

fn get_type<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let record = this_record(agent, scope, call, &BLOB)?;
    Ok(cell_get(agent, scope, record, TYPE))
}

fn get_name<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let record = this_record(agent, scope, call, &FILE)?;
    Ok(cell_get(agent, scope, record, NAME))
}

fn get_last_modified<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let record = this_record(agent, scope, call, &FILE)?;
    let time = cell_number(agent, record, LAST_MODIFIED).unwrap_or(0.0);
    Ok(number(agent, scope, time))
}

// Operationen

/// Ein Argument vom Typ `optional [Clamp] long long`, `None`, wenn es fehlt
/// oder *undefined* ist.
fn optional_clamped(
    agent: &mut Agent,
    scope: &Scope,
    call: &BuiltinCall<'_, '_>,
    index: usize,
) -> Completion<Option<i64>> {
    let value = call.argument(agent, scope, index);
    if agent.heap().get(value).is_undefined() {
        return Ok(None);
    }
    idl::to_long_long(agent, scope, value, Integer::Clamp).map(Some)
}

/// Eine Stelle aus `slice` relativ zur Länge `size`: negativ vom Ende,
/// beschränkt auf 0 bis `size`.
fn relative(position: i64, size: f64) -> f64 {
    // Die Stelle wird mit einer Länge unter 2⁵³ verglichen; als Number
    // genügt das.
    let position = position as f64;
    if position < 0.0 {
        (size + position).max(0.0)
    } else {
        position.min(size)
    }
}

/// `slice(start, end, contentType)`: ein neuer Blob, der dieselben Bytes
/// teilt, nie ein File.
fn blob_slice<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &BLOB)?;
    let start = optional_clamped(agent, scope, call, 0)?;
    let end = optional_clamped(agent, scope, call, 1)?;
    let content_type = call.argument(agent, scope, 2);
    let content_type = if agent.heap().get(content_type).is_undefined() {
        Vec::new()
    } else {
        let value = idl::to_dom_string(agent, scope, content_type)?;
        normalized_type(&idl::string_units_charged(agent, value)?)
    };
    let storage = slot(agent, scope, this, STORAGE);
    let old = slot(agent, scope, this, RECORD);
    let offset = cell_number(agent, old, OFFSET).unwrap_or(0.0);
    let size = cell_number(agent, old, SIZE).unwrap_or(0.0);
    let relative_start = start.map_or(0.0, |start| relative(start, size));
    let relative_end = end.map_or(size, |end| relative(end, size));
    let span = (relative_end - relative_start).max(0.0);
    let record = new_cell(agent, scope, FIELDS)?;
    cell_set_number(agent, record, OFFSET, offset + relative_start);
    cell_set_number(agent, record, SIZE, span);
    let content_type = string_value(agent, scope, &content_type)?;
    cell_set(agent, record, TYPE, content_type);
    create_platform_object(agent, scope, call.realm, &BLOB, &[storage, record])
}

/// `text()`: die Bytes als UTF-8 (*UTF-8 decode*, ohne BOM am Anfang).
fn blob_text<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let result = text_steps(agent, scope, call);
    promise_from_result(agent, scope, call.realm, result)
}

/// Die Schritte von `text()`. Wie bei jeder Operation, die ein Promise
/// gibt, wird auch ein Fehler der Markenprüfung zum abgelehnten Promise
/// (WebIDL, *operations*).
fn text_steps<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &BLOB)?;
    let bytes = blob_bytes(agent, scope, this)?;
    let text = mb_encoding::utf8_decode(&bytes);
    let units: Vec<u16> = text.encode_utf16().collect();
    super::spend_units(agent, units.len())?;
    string_value(agent, scope, &units)
}

/// `arrayBuffer()`
fn blob_array_buffer<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let result = this_object(agent, scope, call, &BLOB).and_then(|this| {
        let bytes = blob_bytes(agent, scope, this)?;
        create_array_buffer(agent, scope, call.realm, &bytes)
    });
    promise_from_result(agent, scope, call.realm, result)
}

/// `bytes()`
fn blob_bytes_operation<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let result = this_object(agent, scope, call, &BLOB).and_then(|this| {
        let bytes = blob_bytes(agent, scope, this)?;
        create_uint8_array(agent, scope, call.realm, &bytes)
    });
    promise_from_result(agent, scope, call.realm, result)
}
