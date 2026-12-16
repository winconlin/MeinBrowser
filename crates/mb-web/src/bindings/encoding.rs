//! `TextDecoder` und `TextEncoder` aus dem Encoding Standard (Abschnitte
//! 7.1 bis 7.4), auf den Kodierungen aus mb-encoding.
//!
//! ```webidl
//! interface mixin TextDecoderCommon {
//!   readonly attribute DOMString encoding;
//!   readonly attribute boolean fatal;
//!   readonly attribute boolean ignoreBOM;
//! };
//!
//! dictionary TextDecoderOptions {
//!   boolean fatal = false;
//!   boolean ignoreBOM = false;
//! };
//!
//! dictionary TextDecodeOptions {
//!   boolean stream = false;
//! };
//!
//! [Exposed=*]
//! interface TextDecoder {
//!   constructor(optional DOMString label = "utf-8", optional TextDecoderOptions options = {});
//!
//!   USVString decode(optional AllowSharedBufferSource input, optional TextDecodeOptions options = {});
//! };
//! TextDecoder includes TextDecoderCommon;
//!
//! interface mixin TextEncoderCommon {
//!   readonly attribute DOMString encoding;
//! };
//!
//! dictionary TextEncoderEncodeIntoResult {
//!   unsigned long long read;
//!   unsigned long long written;
//! };
//!
//! [Exposed=*]
//! interface TextEncoder {
//!   constructor();
//!
//!   [NewObject] Uint8Array encode(optional USVString input = "");
//!   TextEncoderEncodeIntoResult encodeInto(USVString source, [AllowShared] Uint8Array destination);
//! };
//! TextEncoder includes TextEncoderCommon;
//! ```
//!
//! Ein `TextDecoder` hält seine Kodierung als Nummer in
//! [`Encoding::ALL`] (Platz [`ENCODING`]), *fatal*, *ignore BOM*, *BOM
//! seen* und *do not flush* als Bits (Platz [`FLAGS`]) und, solange
//! *do not flush* gilt, den Zustand seines Dekodierers samt zurückgelegter
//! Bytes ([`Decoder::state`]) als Zeichenkette aus Code-Units unter 256
//! (Platz [`STATE`]). So bleibt alles im Heap der Seite, und kein
//! Verzeichnis des Hosts muss wissen, wann der Collector einen
//! `TextDecoder` freigibt. Die Streams-Varianten `TextDecoderStream` und
//! `TextEncoderStream` fehlen, bis es Streams gibt.

use mb_encoding::{Decoder, Encoding};
use mb_js::agent::{Agent, Completion, ErrorKind};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::heap::{Local, Scope};
use mb_js::key::PropertyKey;
use mb_js::object::ordinary_object_create;
use mb_js::operations::create_data_property_or_throw;
use mb_js::platform::idl;
use mb_js::platform::{
    Attribute, Interface, buffer_source_bytes, create_platform_object_for, create_uint8_array,
    is_allow_shared_buffer_source, require_new_target, set_slot, slot, this_object,
    throw_type_error, uint8_array_length, write_uint8_array,
};
use mb_js::realm::Intrinsic;

use super::{
    boolean, entry, interface_object, number, require_arguments, spend_units, str_value,
    to_dom_string,
};

/// Der Platz eines `TextDecoder` mit der Nummer seiner Kodierung.
const ENCODING: usize = 0;
/// Der Platz eines `TextDecoder` mit seinen Schaltern als Bits.
const FLAGS: usize = 1;
/// Der Platz eines `TextDecoder` mit dem Zustand seines Dekodierers,
/// *undefined*, wenn der nächste Aufruf neu beginnt.
const STATE: usize = 2;

// Die Bits am Platz `FLAGS`.
const FATAL: i32 = 1;
const IGNORE_BOM: i32 = 2;
const BOM_SEEN: i32 = 4;
const DO_NOT_FLUSH: i32 = 8;

static TEXT_DECODER_OBJECT: Builtin = interface_object("TextDecoder", 0, construct_text_decoder);
static TEXT_DECODER_GETTERS: [Builtin; 3] = [
    entry("get encoding", 0, decoder_encoding),
    entry("get fatal", 0, decoder_flag::<FATAL>),
    entry("get ignoreBOM", 0, decoder_flag::<IGNORE_BOM>),
];
static TEXT_DECODER_ATTRIBUTES: [Attribute; 3] = [
    Attribute::readonly("encoding", &TEXT_DECODER_GETTERS[0]),
    Attribute::readonly("fatal", &TEXT_DECODER_GETTERS[1]),
    Attribute::readonly("ignoreBOM", &TEXT_DECODER_GETTERS[2]),
];
static TEXT_DECODER_OPERATIONS: [Builtin; 1] = [entry("decode", 0, decoder_decode)];

/// Die Schnittstelle `TextDecoder`.
pub(crate) static TEXT_DECODER: Interface = Interface {
    attributes: &TEXT_DECODER_ATTRIBUTES,
    operations: &TEXT_DECODER_OPERATIONS,
    ..Interface::new("TextDecoder", &TEXT_DECODER_OBJECT)
};

static TEXT_ENCODER_OBJECT: Builtin = interface_object("TextEncoder", 0, construct_text_encoder);
static TEXT_ENCODER_GETTER: Builtin = entry("get encoding", 0, encoder_encoding);
static TEXT_ENCODER_ATTRIBUTES: [Attribute; 1] =
    [Attribute::readonly("encoding", &TEXT_ENCODER_GETTER)];
static TEXT_ENCODER_OPERATIONS: [Builtin; 2] = [
    entry("encode", 0, encoder_encode),
    entry("encodeInto", 2, encoder_encode_into),
];

/// Die Schnittstelle `TextEncoder`.
pub(crate) static TEXT_ENCODER: Interface = Interface {
    attributes: &TEXT_ENCODER_ATTRIBUTES,
    operations: &TEXT_ENCODER_OPERATIONS,
    ..Interface::new("TextEncoder", &TEXT_ENCODER_OBJECT)
};

// TextDecoder

/// Ein Mitglied vom Typ `boolean` eines Dictionary, `false`, wenn es fehlt.
fn boolean_member(
    agent: &mut Agent,
    scope: &Scope,
    dictionary: Local<'_>,
    name: &str,
) -> Completion<bool> {
    let member = idl::dictionary_member(agent, scope, dictionary, name)?;
    Ok(member.is_some_and(|value| idl::to_boolean(agent, value)))
}

/// Eine kleine ganze Zahl von einem Platz, 0, wenn dort keine steht.
fn slot_int(agent: &Agent, scope: &Scope, object: Local<'_>, index: usize) -> i32 {
    let value = slot(agent, scope, object, index);
    let number = agent.heap().get(value).as_number().unwrap_or(0.0);
    // Die Plätze halten nur kleine Zahlen, die dieses Modul schrieb.
    if (0.0..=f64::from(i32::MAX)).contains(&number) {
        number as i32
    } else {
        0
    }
}

/// Die Kodierung eines `TextDecoder`.
fn decoder_encoding_of(agent: &Agent, scope: &Scope, object: Local<'_>) -> Encoding {
    let index = usize::try_from(slot_int(agent, scope, object, ENCODING)).unwrap_or(0);
    Encoding::ALL.get(index).copied().unwrap_or(Encoding::Utf8)
}

/// `new TextDecoder(label, options)`
fn construct_text_decoder<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    require_new_target(agent, call)?;
    let label = call.argument(agent, scope, 0);
    let label = if agent.heap().get(label).is_undefined() {
        String::from("utf-8")
    } else {
        to_dom_string(agent, scope, label)?.to_string_lossy()
    };
    // Die Mitglieder des Dictionary in lexikographischer Reihenfolge.
    let options = call.argument(agent, scope, 1);
    let fatal = boolean_member(agent, scope, options, "fatal")?;
    let ignore_bom = boolean_member(agent, scope, options, "ignoreBOM")?;
    let encoding = match Encoding::for_label(label.as_bytes()) {
        Some(Encoding::Replacement) | None => {
            return Err(agent.throw_error(ErrorKind::RangeError));
        }
        Some(encoding) => encoding,
    };
    let index = Encoding::ALL
        .iter()
        .position(|candidate| *candidate == encoding)
        .unwrap_or(0);
    let mut flags = 0;
    if fatal {
        flags |= FATAL;
    }
    if ignore_bom {
        flags |= IGNORE_BOM;
    }
    let slots = [
        number(agent, scope, index as f64),
        number(agent, scope, f64::from(flags)),
        idl::undefined(agent, scope),
    ];
    create_platform_object_for(agent, scope, call, &TEXT_DECODER, &slots)
}

/// Der Getter von `encoding`: der Name der Kodierung in Kleinbuchstaben.
fn decoder_encoding<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &TEXT_DECODER)?;
    let encoding = decoder_encoding_of(agent, scope, this);
    str_value(agent, scope, &encoding.name().to_ascii_lowercase())
}

/// Die Getter von `fatal` und `ignoreBOM`.
fn decoder_flag<'s, const FLAG: i32>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &TEXT_DECODER)?;
    let flags = slot_int(agent, scope, this, FLAGS);
    Ok(boolean(agent, scope, flags & FLAG != 0))
}

/// Der Dekodierer, mit dem ein Aufruf von `decode` weitermacht: der
/// aufbewahrte, solange *do not flush* gilt, sonst ein neuer.
fn current_decoder(
    agent: &mut Agent,
    scope: &Scope,
    object: Local<'_>,
    encoding: Encoding,
    flags: i32,
) -> Completion<Decoder> {
    if flags & DO_NOT_FLUSH == 0 {
        return Ok(Decoder::new(encoding));
    }
    let state = slot(agent, scope, object, STATE);
    if agent.heap().get(state).is_undefined() {
        return Ok(Decoder::new(encoding));
    }
    let units = idl::string_units_charged(agent, state)?;
    let bytes: Option<Vec<u8>> = units.iter().map(|unit| u8::try_from(*unit).ok()).collect();
    // Nur dieses Modul schreibt den Platz; ein Zustand, der sich nicht
    // lesen lässt, kann es also nicht geben. Sonst beginnt der Dekodierer
    // neu, statt in einem unmöglichen Zustand zu rechnen.
    Ok(bytes
        .and_then(|bytes| Decoder::from_state(encoding, &bytes))
        .unwrap_or_else(|| Decoder::new(encoding)))
}

/// Schreibt die Schalter und, wenn `decoder` weiterläuft, seinen Zustand.
fn store_decoder(
    agent: &mut Agent,
    scope: &Scope,
    object: Local<'_>,
    flags: i32,
    decoder: Option<&Decoder>,
) -> Completion<()> {
    let state = match decoder {
        Some(decoder) => {
            let text: String = decoder.state().into_iter().map(char::from).collect();
            str_value(agent, scope, &text)?
        }
        None => idl::undefined(agent, scope),
    };
    set_slot(agent, object, STATE, state);
    let flags = number(agent, scope, f64::from(flags));
    set_slot(agent, object, FLAGS, flags);
    Ok(())
}

/// `decode(input, options)`
fn decoder_decode<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &TEXT_DECODER)?;
    let input = call.argument(agent, scope, 0);
    let given = !agent.heap().get(input).is_undefined();
    if given && !is_allow_shared_buffer_source(agent, scope, input)? {
        return Err(throw_type_error(agent));
    }
    let options = call.argument(agent, scope, 1);
    let stream = boolean_member(agent, scope, options, "stream")?;

    let encoding = decoder_encoding_of(agent, scope, this);
    let mut flags = slot_int(agent, scope, this, FLAGS);
    // Schritt 1: Ohne *do not flush* beginnen Dekodierer und *BOM seen*
    // neu.
    let mut decoder = current_decoder(agent, scope, this, encoding, flags)?;
    if flags & DO_NOT_FLUSH == 0 {
        flags &= !BOM_SEEN;
    }
    // Schritt 2.
    if stream {
        flags |= DO_NOT_FLUSH;
    } else {
        flags &= !DO_NOT_FLUSH;
    }
    // Schritt 3: eine Kopie der Bytes.
    let bytes = if given {
        buffer_source_bytes(agent, scope, input)?
    } else {
        Vec::new()
    };
    spend_units(agent, bytes.len())?;
    // Schritte 4 und 5.
    let mut output = String::new();
    let result = if flags & FATAL != 0 {
        decoder.decode_or_fail(&bytes, !stream, &mut output)
    } else {
        decoder.decode(&bytes, !stream, &mut output);
        Ok(())
    };
    if result.is_err() {
        // Schritt 5: Vor dem TypeError endet *do not flush*; der nächste
        // Aufruf beginnt also mit einem neuen Dekodierer, statt hinter dem
        // Fehler weiterzumachen.
        flags &= !DO_NOT_FLUSH;
        store_decoder(agent, scope, this, flags, None)?;
        return Err(throw_type_error(agent));
    }
    store_decoder(agent, scope, this, flags, stream.then_some(&decoder))?;
    // *serialize I/O queue*: Bei UTF-8 und UTF-16 fällt ohne *ignore BOM*
    // eine Byte-Order-Mark als erstes Zeichen weg, auch wenn sie erst mit
    // einem späteren Stück kommt.
    let unicode = matches!(
        encoding,
        Encoding::Utf8 | Encoding::Utf16Be | Encoding::Utf16Le
    );
    if unicode && flags & (IGNORE_BOM | BOM_SEEN) == 0 && !output.is_empty() {
        flags |= BOM_SEEN;
        if output.starts_with('\u{FEFF}') {
            output.remove(0);
        }
        let value = number(agent, scope, f64::from(flags));
        set_slot(agent, this, FLAGS, value);
    }
    spend_units(agent, output.len())?;
    str_value(agent, scope, &output)
}

// TextEncoder

/// `new TextEncoder()`
fn construct_text_encoder<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    require_new_target(agent, call)?;
    create_platform_object_for(agent, scope, call, &TEXT_ENCODER, &[])
}

/// Der Getter von `encoding`: immer "utf-8".
fn encoder_encoding<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    this_object(agent, scope, call, &TEXT_ENCODER)?;
    str_value(agent, scope, "utf-8")
}

/// Das Argument `index` als `USVString` in Rust; einzelne Surrogate hat die
/// Umwandlung schon durch U+FFFD ersetzt.
fn usv_argument(
    agent: &mut Agent,
    scope: &Scope,
    call: &BuiltinCall<'_, '_>,
    index: usize,
) -> Completion<String> {
    let value = call.argument(agent, scope, index);
    let value = idl::to_usv_string(agent, scope, value)?;
    let units = idl::string_units_charged(agent, value)?;
    Ok(String::from_utf16_lossy(&units))
}

/// `encode(input)`: die Bytes von UTF-8 in einem neuen `Uint8Array`.
fn encoder_encode<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    this_object(agent, scope, call, &TEXT_ENCODER)?;
    let input = if agent
        .heap()
        .get(call.argument(agent, scope, 0))
        .is_undefined()
    {
        String::new()
    } else {
        usv_argument(agent, scope, call, 0)?
    };
    spend_units(agent, input.len())?;
    create_uint8_array(agent, scope, call.realm, input.as_bytes())
}

/// `encodeInto(source, destination)`: so viele ganze Zeichen von `source`,
/// wie in `destination` passen; das Ergebnis nennt die gelesenen
/// Code-Units und die geschriebenen Bytes.
fn encoder_encode_into<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    this_object(agent, scope, call, &TEXT_ENCODER)?;
    require_arguments(agent, call, 2)?;
    let source = usv_argument(agent, scope, call, 0)?;
    let destination = call.argument(agent, scope, 1);
    let Some(capacity) = uint8_array_length(agent, scope, destination)? else {
        return Err(throw_type_error(agent));
    };
    let mut read: u64 = 0;
    let mut written: usize = 0;
    for character in source.chars() {
        let length = written.saturating_add(character.len_utf8());
        if length > capacity {
            break;
        }
        written = length;
        read = read.saturating_add(character.len_utf16() as u64);
    }
    spend_units(agent, written)?;
    let bytes = source.as_bytes().get(..written).unwrap_or_default();
    write_uint8_array(agent, scope, destination, bytes)?;
    // Das Dictionary als neues Objekt, die Mitglieder in lexikographischer
    // Reihenfolge.
    let prototype = agent.intrinsic(scope, call.realm, Intrinsic::ObjectPrototype);
    let result = ordinary_object_create(agent, scope, Some(prototype))?;
    for (name, value) in [("read", read as f64), ("written", written as f64)] {
        let key: PropertyKey<'_> =
            agent.key_from_units(scope, &name.encode_utf16().collect::<Vec<u16>>())?;
        let value = number(agent, scope, value);
        create_data_property_or_throw(agent, scope, result, key, value)?;
    }
    Ok(result)
}
