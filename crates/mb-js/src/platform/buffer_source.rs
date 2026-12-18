//! Puffer und Promises für Bindings: Argumente vom Typ `BufferSource`
//! (WebIDL, Abschnitte 3.2.26 bis 3.2.28, *get a copy of the bytes held by
//! the buffer source*), neue `ArrayBuffer` und `Uint8Array` (*create*,
//! Abschnitt 3.2.26.2) und Promises, die schon erfüllt oder abgelehnt sind
//! (*a promise resolved with*, *a promise rejected with*, Abschnitt
//! 3.2.23), oder die der Host später auflöst (*a new promise*).
//!
//! `BufferSource` ist `ArrayBufferView or ArrayBuffer` ohne [AllowShared]
//! und ohne [AllowResizable]: Ein `SharedArrayBuffer` gehört nicht dazu,
//! eine Sicht auf einen und jeder veränderliche `ArrayBuffer` werfen bei der
//! Umwandlung einen TypeError (Abschnitte 3.2.26 und 3.2.27).
//! `AllowSharedBufferSource` nimmt dazu `SharedArrayBuffer` und Sichten auf
//! sie, `[AllowShared] Uint8Array` ein Uint8Array über beiden Arten. Die
//! Bytes liest ein Binding erst, wenn sein Algorithmus sie braucht, wie die
//! Spezifikationen es verlangen; ein abgelöster Puffer gibt dann keine.

use crate::agent::{Abrupt, Agent, Completion, ErrorKind};
use crate::buffer::{self, ElementType};
use crate::builtins::data_view::data_view_parts;
use crate::heap::{Local, Scope};
use crate::object::{
    initialize_typed_array, typed_array_create, typed_array_record_of, viewed_buffer,
};
use crate::promise::{promise_create, reject_promise, resolve_promise};
use crate::realm::{Intrinsic, RealmId};
use crate::value::Kind;

/// Ob `value` für einen Typ, der `BufferSource` enthält, als Puffer gilt
/// (Abschnitt 3.2.24, Schritte für [[ArrayBufferData]], [[DataView]] und
/// [[TypedArrayName]]): `false` für einen `SharedArrayBuffer` und alle
/// Werte ohne Puffer, ein TypeError für einen veränderlichen `ArrayBuffer`
/// und für eine Sicht auf einen veränderlichen oder geteilten.
pub fn is_buffer_source(agent: &mut Agent, scope: &Scope, value: Local<'_>) -> Completion<bool> {
    if buffer::has_array_buffer_data(agent, value) {
        if buffer::is_shared_array_buffer(agent, value) {
            return Ok(false);
        }
        if buffer::max_byte_length(agent, value).is_some() {
            return Err(agent.throw_error(ErrorKind::TypeError));
        }
        return Ok(true);
    }
    let Some((buffer, _, _)) = view_parts(agent, scope, value) else {
        return Ok(false);
    };
    if buffer::is_shared_array_buffer(agent, buffer)
        || buffer::max_byte_length(agent, buffer).is_some()
    {
        return Err(agent.throw_error(ErrorKind::TypeError));
    }
    Ok(true)
}

/// Ob `value` für einen Typ, der `AllowSharedBufferSource` enthält, als
/// Puffer gilt (`ArrayBuffer`, `SharedArrayBuffer` und Sichten auf beide,
/// mit [AllowShared], ohne [AllowResizable]): `false` für Werte ohne
/// Puffer, ein TypeError für einen veränderlichen Puffer und eine Sicht auf
/// einen. Die Bytes liest danach [`buffer_source_bytes`].
pub fn is_allow_shared_buffer_source(
    agent: &mut Agent,
    scope: &Scope,
    value: Local<'_>,
) -> Completion<bool> {
    let buffer = if buffer::has_array_buffer_data(agent, value) {
        agent.heap().local(scope, agent.heap().get(value))
    } else {
        match view_parts(agent, scope, value) {
            Some((buffer, _, _)) => buffer,
            None => return Ok(false),
        }
    };
    if buffer::max_byte_length(agent, buffer).is_some() {
        return Err(agent.throw_error(ErrorKind::TypeError));
    }
    Ok(true)
}

/// Für ein Argument vom Typ `[AllowShared] Uint8Array` (Abschnitt
/// 3.2.27): wie viele Bytes die Sicht `value` fasst, 0, wenn ihr Puffer
/// abgelöst ist oder sie außerhalb von ihm liegt; `None`, wenn `value` kein
/// Uint8Array ist. Ein TypeError für eine Sicht auf einen veränderlichen
/// Puffer, denn [AllowResizable] fehlt.
pub fn uint8_array_length(
    agent: &mut Agent,
    scope: &Scope,
    value: Local<'_>,
) -> Completion<Option<usize>> {
    let Some(record) = typed_array_record_of(agent, value) else {
        return Ok(None);
    };
    if record.kind != ElementType::Uint8 {
        return Ok(None);
    }
    let buffer = viewed_buffer(agent, scope, value);
    if buffer::max_byte_length(agent, buffer).is_some() {
        return Err(agent.throw_error(ErrorKind::TypeError));
    }
    let length = record.length_in_bounds().unwrap_or(0);
    Ok(Some(usize::try_from(length).unwrap_or(0)))
}

/// Schreibt `bytes` an den Anfang des Uint8Array `array`, für das
/// [`uint8_array_length`] mindestens ihre Länge sagte; nichts, wenn sie
/// nicht mehr hineinpassen. Das Schreiben bezahlt die Arbeitsquote wie jede
/// Kopie von Bytes in mb-js.
pub fn write_uint8_array(
    agent: &mut Agent,
    scope: &Scope,
    array: Local<'_>,
    bytes: &[u8],
) -> Completion<()> {
    let Some(record) = typed_array_record_of(agent, array) else {
        return Ok(());
    };
    let fits = record.length_in_bounds().and_then(|length| {
        u64::try_from(bytes.len())
            .ok()
            .map(|needed| needed <= length)
    });
    let Ok(offset) = usize::try_from(record.byte_offset) else {
        return Ok(());
    };
    if fits != Some(true) || record.kind != ElementType::Uint8 {
        return Ok(());
    }
    buffer::pay(agent, bytes.len())?;
    let buffer = viewed_buffer(agent, scope, array);
    let heap = agent.heap();
    if let Kind::Object(object) = heap.get(buffer).kind() {
        buffer::write_block(heap, object, offset, bytes);
    }
    Ok(())
}

/// [[ViewedArrayBuffer]], [[ByteOffset]] und die Länge in Bytes einer
/// Sicht (DataView oder TypedArray); die Länge ist 0, wenn die Sicht
/// außerhalb ihres Puffers liegt. `None` für andere Werte.
fn view_parts<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    value: Local<'_>,
) -> Option<(Local<'s>, u64, u64)> {
    if let Some(record) = typed_array_record_of(agent, value) {
        let buffer = viewed_buffer(agent, scope, value);
        let length = record
            .length_in_bounds()
            .map_or(0, |length| length.saturating_mul(record.size()));
        return Some((buffer, record.byte_offset, length));
    }
    let (buffer, byte_length, byte_offset, out_of_bounds) = data_view_parts(agent, scope, value)?;
    let length = if out_of_bounds {
        0
    } else {
        byte_length.unwrap_or_else(|| {
            u64::try_from(buffer::byte_length(agent, buffer))
                .unwrap_or(0)
                .saturating_sub(byte_offset)
        })
    };
    Some((buffer, byte_offset, length))
}

/// *get a copy of the bytes held by the buffer source* (Abschnitt
/// 3.2.26.3) für einen Wert, für den [`is_buffer_source`] oder
/// [`is_allow_shared_buffer_source`] `true` sagte:
/// die Bytes der Sicht oder des ganzen `ArrayBuffer`, keine, wenn er
/// inzwischen abgelöst ist oder kein Puffer. Die Kopie bezahlt die
/// Arbeitsquote wie jede Kopie von Bytes in mb-js.
pub fn buffer_source_bytes(
    agent: &mut Agent,
    scope: &Scope,
    value: Local<'_>,
) -> Completion<Vec<u8>> {
    let (buffer, offset, length) = if buffer::has_array_buffer_data(agent, value) {
        let length = u64::try_from(buffer::byte_length(agent, value)).unwrap_or(0);
        (
            agent.heap().local(scope, agent.heap().get(value)),
            0,
            length,
        )
    } else {
        match view_parts(agent, scope, value) {
            Some(parts) => parts,
            None => return Ok(Vec::new()),
        }
    };
    if buffer::is_detached(agent, buffer) {
        return Ok(Vec::new());
    }
    let (Ok(offset), Ok(length)) = (usize::try_from(offset), usize::try_from(length)) else {
        return Ok(Vec::new());
    };
    buffer::pay(agent, length)?;
    let mut bytes = vec![0; length];
    let heap = agent.heap();
    if let Kind::Object(object) = heap.get(buffer).kind()
        && buffer::read_block(heap, object, offset, &mut bytes)
    {
        return Ok(bytes);
    }
    Ok(Vec::new())
}

/// `length` Bytes ab `offset` aus dem `ArrayBuffer` `buffer`, bezahlt wie
/// [`buffer_source_bytes`]; keine, wenn er abgelöst ist, kein
/// `ArrayBuffer` oder der Bereich nicht ganz in ihm liegt. Für Bindings,
/// die Bytes in einem `ArrayBuffer` aufbewahren, den kein Skript sieht,
/// etwa die eines `Blob` und seiner Ausschnitte.
pub fn array_buffer_bytes(
    agent: &mut Agent,
    buffer: Local<'_>,
    offset: usize,
    length: usize,
) -> Completion<Vec<u8>> {
    if !buffer::is_array_buffer(agent, buffer) || buffer::is_detached(agent, buffer) {
        return Ok(Vec::new());
    }
    buffer::pay(agent, length)?;
    let mut bytes = vec![0; length];
    let heap = agent.heap();
    if let Kind::Object(object) = heap.get(buffer).kind()
        && buffer::read_block(heap, object, offset, &mut bytes)
    {
        return Ok(bytes);
    }
    Ok(Vec::new())
}

/// Ob ein `ArrayBuffer` aus `length` Bytes überhaupt in den Heap passt,
/// wenn sonst nichts belegt ist; sonst wirft [`create_array_buffer`] einen
/// RangeError. Ein Binding, das Bytes erst in Rust sammelt, prüft so, bevor
/// es weiter sammelt.
pub fn bytes_fit(agent: &Agent, length: usize) -> bool {
    u64::try_from(length).is_ok_and(|length| agent.heap().bytes_fit(length))
}

/// Ein neuer `ArrayBuffer` aus dem Realm `realm` mit einer Kopie von
/// `bytes` (*create* für `ArrayBuffer`, Abschnitt 3.2.26.2). Ein RangeError,
/// wenn der Heap ihn nicht fassen kann.
pub fn create_array_buffer<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    realm: RealmId,
    bytes: &[u8],
) -> Completion<Local<'s>> {
    let size = u64::try_from(bytes.len()).map_err(|_| agent.throw_error(ErrorKind::RangeError))?;
    let block = buffer::create_byte_data_block(agent, scope, size)?;
    let heap = agent.heap();
    if let Kind::Internal(cell) = heap.get(block).kind() {
        heap.write_bytes(cell, 0, bytes);
    }
    let prototype = agent.intrinsic(scope, realm, Intrinsic::ArrayBufferPrototype);
    buffer::array_buffer_with_block(agent, scope, prototype, block, None)
}

/// Ein neues `Uint8Array` aus dem Realm `realm` über einem neuen
/// `ArrayBuffer` mit einer Kopie von `bytes`.
pub fn create_uint8_array<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    realm: RealmId,
    bytes: &[u8],
) -> Completion<Local<'s>> {
    let buffer = create_array_buffer(agent, scope, realm, bytes)?;
    let prototype = agent.intrinsic(scope, realm, Intrinsic::Uint8ArrayPrototype);
    let array = typed_array_create(agent, scope, prototype, ElementType::Uint8)?;
    let length = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    initialize_typed_array(agent, array, buffer, Some(length), 0);
    Ok(array)
}

/// *a promise resolved with* `value` (Abschnitt 3.2.23) mit %Promise% aus
/// dem Realm `realm`. Ist `value` ein Objekt mit `then`, folgt das Promise
/// ihm wie bei `Promise.resolve`.
pub fn promise_resolved_with<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    realm: RealmId,
    value: Local<'_>,
) -> Completion<Local<'s>> {
    let prototype = agent.intrinsic(scope, realm, Intrinsic::PromisePrototype);
    let promise = promise_create(agent, scope, prototype)?;
    resolve_promise(agent, scope, realm, promise, value)?;
    Ok(promise)
}

/// *a new promise* (Abschnitt 3.2.23) mit %Promise% aus dem Realm
/// `realm`: ein Promise, das aussteht, bis der Host es mit
/// [`resolve_new_promise`] auflöst. Ein Binding wie
/// `customElements.whenDefined()` hält es so lange als Persistent.
pub fn new_promise<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    realm: RealmId,
) -> Completion<Local<'s>> {
    let prototype = agent.intrinsic(scope, realm, Intrinsic::PromisePrototype);
    Ok(promise_create(agent, scope, prototype)?)
}

/// *resolve* (Abschnitt 3.2.23) für ein Promise aus [`new_promise`] mit
/// `value`, wie die Funktion *resolve* seiner Fähigkeit: Ein Objekt mit
/// `then` macht das Promise zu seinem Folger. Der Host ruft das höchstens
/// einmal je Promise; `realm` ist der aktuelle Realm.
pub fn resolve_new_promise(
    agent: &mut Agent,
    scope: &Scope,
    realm: RealmId,
    promise: Local<'_>,
    value: Local<'_>,
) -> Completion<()> {
    resolve_promise(agent, scope, realm, promise, value)
}

/// *a promise rejected with* `reason` (Abschnitt 3.2.23) mit %Promise% aus
/// dem Realm `realm`.
pub fn promise_rejected_with<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    realm: RealmId,
    reason: Local<'_>,
) -> Completion<Local<'s>> {
    let prototype = agent.intrinsic(scope, realm, Intrinsic::PromisePrototype);
    let promise = promise_create(agent, scope, prototype)?;
    reject_promise(agent, scope, realm, promise, reason)?;
    Ok(promise)
}

/// Das Ergebnis eines Schritts, der in einem Promise endet: erfüllt mit
/// dem Wert, abgelehnt mit der geworfenen Ausnahme, wie es ein Handler
/// eines Promise täte (etwa der, der für `Blob.arrayBuffer()` den
/// `ArrayBuffer` anlegt). Andere Abbrüche (Speicher, Arbeitsquote) gehen
/// weiter.
pub fn promise_from_result<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    realm: RealmId,
    result: Completion<Local<'_>>,
) -> Completion<Local<'s>> {
    match result {
        Ok(value) => promise_resolved_with(agent, scope, realm, value),
        Err(Abrupt::Throw) => {
            let reason = match agent.take_exception_value(scope, realm)? {
                Some(reason) => reason,
                None => agent.heap().local(scope, crate::value::Value::UNDEFINED),
            };
            promise_rejected_with(agent, scope, realm, reason)
        }
        Err(abrupt) => Err(abrupt),
    }
}
