//! Strukturiertes Klonen aus HTML (Abschnitt 2.7, *safe passing of
//! structured data*): StructuredSerializeWithTransfer und
//! StructuredDeserializeWithTransfer, für `postMessage` und
//! `structuredClone` ([`structured_serialize`],
//! [`structured_deserialize`]).
//!
//! Ein serialisierter Wert ([`Serialized`]) gehört keinem Realm: eine Liste
//! von Datensätzen, einer für jedes Objekt, auf die die Einträge mit ihrer
//! Nummer verweisen wie auf die *memory* der Spezifikation. Primitive
//! Werte, Schlüssel und die Blöcke der ArrayBuffer hält er als dauerhafte
//! Handles des Heaps: Zeichenketten und BigInts gehören keinem Realm, und
//! der Block eines ArrayBuffer wird beim Klonen einmal kopiert und beim
//! Übertragen gar nicht. So zählt alles, was ein serialisierter Wert hält,
//! gegen die Grenze des Heaps. Deserialisieren gibt die Handles frei; ein
//! Wert, der nicht ankommt, gibt sie mit [`Serialized::release`] frei.
//!
//! Beide Richtungen gehen ohne Rekursion. Beim Serialisieren laufen Getter,
//! also zählt die Reihenfolge: Ein Stapel hält die Objekte, deren
//! Eigenschaften oder Einträge noch kommen, und arbeitet sie in derselben
//! Reihenfolge ab wie die rekursiven Schritte des Standards. Beim
//! Deserialisieren läuft kein JavaScript; es legt erst alle Objekte an und
//! füllt sie dann.
//!
//! Serialisierbar sind die primitiven Werte außer Symbolen, Boolean-,
//! Number-, BigInt- und String-Objekte, Date, RegExp, ArrayBuffer (auch
//! veränderliche), DataView und typisierte Arrays, Map, Set, Fehler,
//! Arrays, gewöhnliche Objekte und DOMException. Ein SharedArrayBuffer gibt
//! einen DataCloneError, weil kein Agent *cross-origin isolated* ist,
//! ebenso Symbole, Funktionen, Proxys (auch ein `WindowProxy`), andere
//! Plattformobjekte und Objekte mit anderen internen Feldern. Übertragen
//! lassen sich nur ArrayBuffer. Den Stapel eines Fehlers nimmt der Klon
//! nicht mit.

#![forbid(unsafe_code)]

use super::collection::{self, MAP, SET};
use super::data_view::{data_view_create, data_view_parts};
use super::date::date_create;
use super::regexp::regexp_create;
use super::typed_array::prototype_intrinsic;
use crate::agent::{Abrupt, Agent, Completion};
use crate::buffer::{self, ElementType};
use crate::conversion::to_string;
use crate::descriptor::PropertyDescriptor;
use crate::heap::{Local, ObjectClass, OutOfMemory, Persistent, Scope};
use crate::object::{
    array_create, error_create, get_own_property, initialize_typed_array, ordinary_object_create,
    primitive_object_create, string_create, typed_array_create, typed_array_record_of,
    viewed_buffer,
};
use crate::operations::{
    EnumerableKind, create_data_property, define_property_or_throw, enumerable_own_properties, get,
    has_own_property, is_callable,
};
use crate::platform::{
    DOM_EXCEPTION, DOM_EXCEPTION_MESSAGE, DOM_EXCEPTION_NAME, create_platform_object,
    platform_interface, slot, throw_dom_exception,
};
use crate::realm::{Intrinsic, RealmId};
use crate::value::{Kind, Value};

/// Ein Eintrag eines serialisierten Werts: ein primitiver Wert als Nummer
/// seines Handles oder ein Objekt als Nummer seines Datensatzes.
#[derive(Clone, Copy, Debug)]
enum Item {
    Value(usize),
    Object(usize),
}

/// Der Datensatz eines Objekts (*serialized* der Spezifikation). Zahlen in
/// `usize` nennen Handles, Einträge nennen Datensätze.
#[derive(Debug)]
enum Record {
    /// Ein Boolean-, Number-, BigInt- oder String-Objekt mit dem Handle
    /// seines primitiven Werts.
    Primitive(usize),
    Date(f64),
    RegExp {
        source: usize,
        flags: usize,
    },
    /// Ein ArrayBuffer mit dem Handle seines Blocks; `max` ist
    /// [[ArrayBufferMaxByteLength]] eines veränderlichen.
    ArrayBuffer {
        block: usize,
        max: Option<u64>,
    },
    /// Ein ArrayBuffer, der übertragen wird, bis sein Block feststeht.
    Transfer,
    /// Ein DataView (`kind` ist `None`) oder ein typisiertes Array auf dem
    /// ArrayBuffer im Datensatz `buffer`; `length` ist [[ByteLength]]
    /// beziehungsweise [[ArrayLength]], `None` für ~auto~.
    View {
        kind: Option<ElementType>,
        buffer: usize,
        length: Option<u64>,
        offset: u64,
    },
    Map(Vec<(Item, Item)>),
    Set(Vec<Item>),
    /// Ein Fehler mit dem Prototyp zu seinem Namen und seiner Nachricht.
    Error {
        prototype: Intrinsic,
        message: Option<usize>,
    },
    Array {
        length: u32,
        properties: Vec<(usize, Item)>,
    },
    Object(Vec<(usize, Item)>),
    DomException {
        name: usize,
        message: usize,
    },
}

/// Ein serialisierter Wert mit seinen übertragenen ArrayBuffern
/// (*serialize with transfer result*). Er hält Handles des Heaps, bis
/// [`structured_deserialize`] ihn verbraucht oder [`Serialized::release`]
/// sie freigibt.
pub struct Serialized {
    records: Vec<Record>,
    handles: Vec<Persistent>,
    root: Item,
}

impl Serialized {
    /// Wie viele Bytes der Wert außerhalb des Heaps belegt, geschätzt: die
    /// Datensätze mit ihren Einträgen und die Handles mit ihrem Platz in
    /// der Tabelle des Heaps.
    pub fn size(&self) -> usize {
        let entries = self.records.iter().fold(0usize, |sum, record| {
            let bytes = match record {
                Record::Map(entries) => {
                    entries.capacity().saturating_mul(size_of::<(Item, Item)>())
                }
                Record::Set(items) => items.capacity().saturating_mul(size_of::<Item>()),
                Record::Array { properties, .. } | Record::Object(properties) => properties
                    .capacity()
                    .saturating_mul(size_of::<(usize, Item)>()),
                _ => 0,
            };
            sum.saturating_add(bytes)
        });
        let handle = size_of::<Persistent>().saturating_add(size_of::<u64>());
        self.records
            .capacity()
            .saturating_mul(size_of::<Record>())
            .saturating_add(entries)
            .saturating_add(self.handles.capacity().saturating_mul(handle))
    }

    /// Gibt die Handles frei, etwa wenn eine Nachricht nicht mehr ankommt.
    pub fn release(self, agent: &mut Agent) {
        for handle in self.handles {
            agent.heap_mut().release(handle);
        }
    }
}

impl std::fmt::Debug for Serialized {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Serialized")
            .field("records", &self.records.len())
            .field("handles", &self.handles.len())
            .finish()
    }
}

/// Die Namen, unter denen ein Fehler seinen Prototyp behält; jeder andere
/// wird zu `Error`.
const ERROR_NAMES: [(&str, Intrinsic); 7] = [
    ("Error", Intrinsic::ErrorPrototype),
    ("EvalError", Intrinsic::EvalErrorPrototype),
    ("RangeError", Intrinsic::RangeErrorPrototype),
    ("ReferenceError", Intrinsic::ReferenceErrorPrototype),
    ("SyntaxError", Intrinsic::SyntaxErrorPrototype),
    ("TypeError", Intrinsic::TypeErrorPrototype),
    ("URIError", Intrinsic::URIErrorPrototype),
];

/// StructuredSerializeWithTransfer (HTML, Abschnitt 2.7.4) von `value`
/// mit den ArrayBuffern aus `transfer`; `realm` ist der aktuelle Realm,
/// aus dem ein DataCloneError kommt. Getter und `toString` der Nachricht
/// eines Fehlers laufen dabei.
pub fn structured_serialize(
    agent: &mut Agent,
    scope: &Scope,
    realm: RealmId,
    value: Local<'_>,
    transfer: &[Local<'_>],
) -> Completion<Serialized> {
    let memory = collection::table_create(agent, scope)?;
    let mut serializer = Serializer {
        memory,
        records: Vec::new(),
        handles: Vec::new(),
        realm,
    };
    match serializer.run(agent, scope, value, transfer) {
        Ok(root) => Ok(Serialized {
            records: serializer.records,
            handles: serializer.handles,
            root,
        }),
        Err(abrupt) => {
            for handle in serializer.handles {
                agent.heap_mut().release(handle);
            }
            Err(abrupt)
        }
    }
}

/// StructuredDeserializeWithTransfer (HTML, Abschnitt 2.7.6) von
/// `serialized` in den Realm `realm`. Danach sind die Handles frei.
pub fn structured_deserialize<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    serialized: Serialized,
    realm: RealmId,
) -> Completion<Local<'s>> {
    let result = Deserializer {
        serialized: &serialized,
        realm,
    }
    .run(agent, scope);
    serialized.release(agent);
    result
}

// Serialisieren

/// Ein Objekt, dessen Eigenschaften oder Einträge noch serialisiert werden
/// (Schritt 26 von StructuredSerializeInternal).
enum Frame<'s> {
    /// Die aufzählbaren eigenen Eigenschaften eines Arrays oder Objekts.
    Properties {
        record: usize,
        object: Local<'s>,
        keys: Vec<Local<'s>>,
        next: usize,
    },
    /// Die Einträge einer Map oder eines Set aus einer Kopie der Tabelle;
    /// `key` ist der Schlüssel des Eintrags einer Map, dessen Wert noch
    /// kommt.
    Entries {
        record: usize,
        table: Local<'s>,
        size: usize,
        next: usize,
        key: Option<Item>,
    },
}

/// Was nach dem Datensatz eines Objekts noch kommt (*deep*).
enum Deep<'s> {
    No,
    Properties(Local<'s>),
    Entries(Local<'s>),
}

struct Serializer<'s> {
    /// Die *memory*: eine Tabelle von den Objekten zur Nummer ihres
    /// Datensatzes.
    memory: Local<'s>,
    records: Vec<Record>,
    handles: Vec<Persistent>,
    realm: RealmId,
}

impl<'s> Serializer<'s> {
    fn run(
        &mut self,
        agent: &mut Agent,
        scope: &'s Scope,
        value: Local<'_>,
        transfer: &[Local<'_>],
    ) -> Completion<Item> {
        let value = agent.heap().local(scope, agent.heap().get(value));
        let transfer: Vec<Local<'s>> = transfer
            .iter()
            .map(|&item| agent.heap().local(scope, agent.heap().get(item)))
            .collect();
        // Schritt 2: Jeder ArrayBuffer der Liste bekommt einen Platzhalter.
        for &item in &transfer {
            agent.spend_execution_steps(1)?;
            if !buffer::has_array_buffer_data(agent, item) {
                return Err(self.error(agent, scope, "Übertragen lassen sich nur ArrayBuffer."));
            }
            if buffer::is_shared_array_buffer(agent, item) {
                return Err(self.error(
                    agent,
                    scope,
                    "Ein SharedArrayBuffer lässt sich nicht übertragen.",
                ));
            }
            if self.remembered(agent, scope, item).is_some() {
                return Err(self.error(
                    agent,
                    scope,
                    "Ein ArrayBuffer steht zweimal in der Liste.",
                ));
            }
            self.remember(agent, scope, item, Record::Transfer)?;
        }
        let root = self.serialize(agent, scope, value)?;
        // Schritt 5: Die übertragenen ArrayBuffer geben ihren Block ab.
        for &item in &transfer {
            if buffer::is_detached(agent, item) {
                return Err(self.error(
                    agent,
                    scope,
                    "Ein abgelöster ArrayBuffer lässt sich nicht übertragen.",
                ));
            }
            let Some(index) = self.remembered(agent, scope, item) else {
                continue;
            };
            let Some(block) = buffer::data_block_local(agent, scope, item) else {
                continue;
            };
            let max = buffer::max_byte_length(agent, item);
            let block = self.handle(agent, block);
            if let Some(record) = self.records.get_mut(index) {
                *record = Record::ArrayBuffer { block, max };
            }
            buffer::detach_array_buffer(agent, item);
        }
        Ok(root)
    }

    /// StructuredSerializeInternal für `value` und alles, was daran hängt,
    /// mit einem Stapel statt Rekursion.
    fn serialize(
        &mut self,
        agent: &mut Agent,
        scope: &'s Scope,
        value: Local<'s>,
    ) -> Completion<Item> {
        let mut frames = Vec::new();
        let root = self.value(agent, scope, value, &mut frames)?;
        while let Some(frame) = frames.last_mut() {
            match frame {
                Frame::Properties {
                    record,
                    object,
                    keys,
                    next,
                } => {
                    let (record, object) = (*record, *object);
                    let Some(&key) = keys.get(*next) else {
                        frames.pop();
                        continue;
                    };
                    *next = next.saturating_add(1);
                    let Some(property) = agent.key_from_value(scope, key) else {
                        continue;
                    };
                    if !has_own_property(agent, scope, object, property)? {
                        continue;
                    }
                    let input = get(agent, scope, object, property)?;
                    let output = self.value(agent, scope, input, &mut frames)?;
                    let key = self.handle(agent, key);
                    if let Some(Record::Array { properties, .. } | Record::Object(properties)) =
                        self.records.get_mut(record)
                    {
                        properties.push((key, output));
                    }
                }
                Frame::Entries {
                    record,
                    table,
                    size,
                    next,
                    key,
                } => {
                    let (record, table) = (*record, *table);
                    if *next >= *size {
                        frames.pop();
                        continue;
                    }
                    let index = *next;
                    let is_map = matches!(self.records.get(record), Some(Record::Map(_)));
                    if is_map && key.is_none() {
                        // Erst der Schlüssel mit allem, was daran hängt,
                        // dann der Wert: Was der Schlüssel auf den Stapel
                        // legt, liegt über diesem Eintrag.
                        let position = frames.len().saturating_sub(1);
                        let input = collection::key_at(agent, scope, table, index);
                        let output = self.value(agent, scope, input, &mut frames)?;
                        if let Some(Frame::Entries { key, .. }) = frames.get_mut(position) {
                            *key = Some(output);
                        }
                        continue;
                    }
                    let pending = key.take();
                    *next = next.saturating_add(1);
                    let input = if is_map {
                        collection::value_at(agent, scope, table, index)
                    } else {
                        collection::key_at(agent, scope, table, index)
                    };
                    let output = self.value(agent, scope, input, &mut frames)?;
                    match (self.records.get_mut(record), pending) {
                        (Some(Record::Map(entries)), Some(pending)) => {
                            entries.push((pending, output));
                        }
                        (Some(Record::Set(entries)), _) => entries.push(output),
                        _ => {}
                    }
                }
            }
        }
        Ok(root)
    }

    /// Schritte 1 bis 25 von StructuredSerializeInternal für einen Wert:
    /// ein primitiver Wert wird ein Handle, ein Objekt, das schon einen
    /// Datensatz hat, verweist darauf, sonst bekommt es einen, und was
    /// daran hängt, kommt auf den Stapel.
    fn value(
        &mut self,
        agent: &mut Agent,
        scope: &'s Scope,
        value: Local<'s>,
        frames: &mut Vec<Frame<'s>>,
    ) -> Completion<Item> {
        agent.spend_execution_steps(1)?;
        match agent.heap().get(value).kind() {
            Kind::Symbol(_) => {
                return Err(self.error(agent, scope, "Ein Symbol lässt sich nicht klonen."));
            }
            Kind::Object(_) => {}
            _ => return Ok(Item::Value(self.handle(agent, value))),
        }
        if let Some(index) = self.remembered(agent, scope, value) {
            return Ok(Item::Object(index));
        }
        let (record, deep) = self.object(agent, scope, value)?;
        let index = self.remember(agent, scope, value, record)?;
        match deep {
            Deep::No => {}
            Deep::Properties(object) => {
                let keys = enumerable_own_properties(
                    agent,
                    scope,
                    self.realm,
                    object,
                    EnumerableKind::Key,
                )?;
                frames.push(Frame::Properties {
                    record: index,
                    object,
                    keys,
                    next: 0,
                });
            }
            Deep::Entries(table) => {
                // *copiedList*: eine Kopie der Tabelle ohne Lücken.
                let table = collection::copy(agent, scope, table)?;
                let size = collection::size(agent, table);
                frames.push(Frame::Entries {
                    record: index,
                    table,
                    size,
                    next: 0,
                    key: None,
                });
            }
        }
        Ok(Item::Object(index))
    }

    /// Der Datensatz eines Objekts, das noch keinen hat (Schritte 6 bis 24).
    fn object(
        &mut self,
        agent: &mut Agent,
        scope: &'s Scope,
        object: Local<'s>,
    ) -> Completion<(Record, Deep<'s>)> {
        if let Some(interface) = platform_interface(agent, object) {
            if !std::ptr::eq(interface, &DOM_EXCEPTION) {
                return Err(self.error(
                    agent,
                    scope,
                    "Dieses Plattformobjekt lässt sich nicht klonen.",
                ));
            }
            let name = slot(agent, scope, object, DOM_EXCEPTION_NAME);
            let message = slot(agent, scope, object, DOM_EXCEPTION_MESSAGE);
            let record = Record::DomException {
                name: self.handle(agent, name),
                message: self.handle(agent, message),
            };
            return Ok((record, Deep::No));
        }
        let class = match agent.heap().get(object).kind() {
            Kind::Object(cell) => agent.heap().object_class(cell),
            _ => None,
        };
        let record = match class {
            Some(ObjectClass::Primitive) => {
                let data = match agent.heap().get(object).kind() {
                    Kind::Object(cell) => agent.heap().primitive_data(cell),
                    _ => None,
                }
                .unwrap_or(Value::UNDEFINED);
                if matches!(data.kind(), Kind::Symbol(_)) {
                    return Err(self.error(
                        agent,
                        scope,
                        "Ein Symbol-Objekt lässt sich nicht klonen.",
                    ));
                }
                let data = agent.heap().local(scope, data);
                Record::Primitive(self.handle(agent, data))
            }
            Some(ObjectClass::Date) => {
                let time = match agent.heap().get(object).kind() {
                    Kind::Object(cell) => agent.heap().date_value(cell),
                    _ => None,
                };
                Record::Date(time.unwrap_or(f64::NAN))
            }
            Some(ObjectClass::RegExp) => {
                let (source, flags) = {
                    let heap = agent.heap();
                    let field = |index| match heap.get(object).kind() {
                        Kind::Object(cell) => heap.regexp_field(cell, index),
                        _ => None,
                    };
                    let source = field(0).unwrap_or(Value::UNDEFINED);
                    let flags = field(1).unwrap_or(Value::UNDEFINED);
                    (heap.local(scope, source), heap.local(scope, flags))
                };
                Record::RegExp {
                    source: self.handle(agent, source),
                    flags: self.handle(agent, flags),
                }
            }
            Some(ObjectClass::SharedArrayBuffer) => {
                return Err(self.error(
                    agent,
                    scope,
                    "Ein SharedArrayBuffer lässt sich nur klonen, wenn die Seite cross-origin \
                     isolated ist.",
                ));
            }
            Some(ObjectClass::ArrayBuffer) => self.array_buffer(agent, scope, object)?,
            Some(ObjectClass::DataView) => {
                let Some((buffer, length, offset, out_of_bounds)) =
                    data_view_parts(agent, scope, object)
                else {
                    return Err(self.error(agent, scope, "Der DataView ist kaputt."));
                };
                if out_of_bounds {
                    return Err(self.error(
                        agent,
                        scope,
                        "Der DataView liegt außerhalb seines ArrayBuffer.",
                    ));
                }
                let buffer = self.view_buffer(agent, scope, buffer)?;
                Record::View {
                    kind: None,
                    buffer,
                    length,
                    offset,
                }
            }
            Some(ObjectClass::TypedArray) => {
                let Some(typed) = typed_array_record_of(agent, object) else {
                    return Err(self.error(agent, scope, "Das typisierte Array ist kaputt."));
                };
                if typed.is_out_of_bounds() {
                    return Err(self.error(
                        agent,
                        scope,
                        "Das typisierte Array liegt außerhalb seines ArrayBuffer.",
                    ));
                }
                let buffer = viewed_buffer(agent, scope, object);
                let buffer = self.view_buffer(agent, scope, buffer)?;
                Record::View {
                    kind: Some(typed.kind),
                    buffer,
                    length: typed.array_length,
                    offset: typed.byte_offset,
                }
            }
            Some(ObjectClass::Collection) => {
                match collection::kind_and_table(agent, scope, object) {
                    Some((MAP, table)) => {
                        return Ok((Record::Map(Vec::new()), Deep::Entries(table)));
                    }
                    Some((SET, table)) => {
                        return Ok((Record::Set(Vec::new()), Deep::Entries(table)));
                    }
                    _ => {
                        return Err(self.error(
                            agent,
                            scope,
                            "Eine WeakMap oder ein WeakSet lässt sich nicht klonen.",
                        ));
                    }
                }
            }
            Some(ObjectClass::Error) => self.error_record(agent, scope, object)?,
            Some(ObjectClass::Array) => {
                let length_key = agent.key_from_units(scope, &units("length"))?;
                let length = get_own_property(agent, scope, object, length_key)?
                    .and_then(|descriptor| descriptor.value)
                    .and_then(|value| agent.heap().get(value).as_number())
                    .unwrap_or(0.0);
                // Die Länge eines Arrays liegt unter 2³².
                let record = Record::Array {
                    length: length as u32,
                    properties: Vec::new(),
                };
                return Ok((record, Deep::Properties(object)));
            }
            Some(ObjectClass::Ordinary) => {
                return Ok((Record::Object(Vec::new()), Deep::Properties(object)));
            }
            _ if is_callable(agent.heap(), agent.heap().get(object)) => {
                return Err(self.error(agent, scope, "Eine Funktion lässt sich nicht klonen."));
            }
            _ => {
                return Err(self.error(agent, scope, "Dieses Objekt lässt sich nicht klonen."));
            }
        };
        Ok((record, Deep::No))
    }

    /// Der Datensatz eines ArrayBuffer, der nicht geteilt ist: eine Kopie
    /// seines Blocks.
    fn array_buffer(
        &mut self,
        agent: &mut Agent,
        scope: &'s Scope,
        object: Local<'s>,
    ) -> Completion<Record> {
        let Some(source) = buffer::data_block_local(agent, scope, object) else {
            return Err(self.error(
                agent,
                scope,
                "Ein abgelöster ArrayBuffer lässt sich nicht klonen.",
            ));
        };
        let length = buffer::byte_length(agent, object);
        let max = buffer::max_byte_length(agent, object);
        let size = u64::try_from(length).unwrap_or(u64::MAX);
        let block = buffer::create_byte_data_block(agent, scope, size)?;
        buffer::copy_block_bytes(agent, block, 0, source, 0, length)?;
        Ok(Record::ArrayBuffer {
            block: self.handle(agent, block),
            max,
        })
    }

    /// Die Nummer des Datensatzes des ArrayBuffer einer Sicht, mit dem
    /// Datensatz, wenn er noch keinen hat.
    fn view_buffer(
        &mut self,
        agent: &mut Agent,
        scope: &'s Scope,
        buffer: Local<'s>,
    ) -> Completion<usize> {
        if let Some(index) = self.remembered(agent, scope, buffer) {
            return Ok(index);
        }
        if buffer::is_shared_array_buffer(agent, buffer) {
            return Err(self.error(
                agent,
                scope,
                "Ein SharedArrayBuffer lässt sich nur klonen, wenn die Seite cross-origin \
                 isolated ist.",
            ));
        }
        let record = self.array_buffer(agent, scope, buffer)?;
        self.remember(agent, scope, buffer, record)
    }

    /// Der Datensatz eines Fehlers: Name und Nachricht (Schritt 19).
    fn error_record(
        &mut self,
        agent: &mut Agent,
        scope: &'s Scope,
        object: Local<'s>,
    ) -> Completion<Record> {
        let name_key = agent.key_from_units(scope, &units("name"))?;
        let name = get(agent, scope, object, name_key)?;
        let prototype = {
            let heap = agent.heap();
            let name = match heap.get(name).kind() {
                Kind::String(string) => Some(heap.string_units(string)),
                _ => None,
            };
            ERROR_NAMES
                .iter()
                .find(|(known, _)| name.as_deref() == Some(units(known).as_slice()))
                .map_or(Intrinsic::ErrorPrototype, |&(_, intrinsic)| intrinsic)
        };
        let message_key = agent.key_from_units(scope, &units("message"))?;
        let message = match get_own_property(agent, scope, object, message_key)? {
            Some(descriptor) if descriptor.is_data() => {
                let value = descriptor
                    .value
                    .unwrap_or_else(|| agent.heap().local(scope, Value::UNDEFINED));
                let text = to_string(agent, scope, value)?;
                Some(self.handle(agent, text))
            }
            _ => None,
        };
        Ok(Record::Error { prototype, message })
    }

    /// Die Nummer des Datensatzes von `object`, wenn es schon einen hat.
    fn remembered(&self, agent: &Agent, scope: &Scope, object: Local<'_>) -> Option<usize> {
        let entry = collection::find(agent, self.memory, object)?;
        let index = collection::value_at(agent, scope, self.memory, entry);
        let index = agent.heap().get(index).as_number()?;
        // Die Nummern sind ganze Zahlen unter der Zahl der Datensätze.
        Some(index as usize)
    }

    /// Gibt `object` den Datensatz `record` und merkt sich dessen Nummer.
    fn remember(
        &mut self,
        agent: &mut Agent,
        scope: &Scope,
        object: Local<'_>,
        record: Record,
    ) -> Completion<usize> {
        let index = self.records.len();
        // So viele Datensätze passen nicht in den Speicher.
        let number = agent.heap().local(scope, Value::number(index as f64));
        collection::append(agent, scope, self.memory, object, number)?;
        self.records.push(record);
        Ok(index)
    }

    /// Ein dauerhaftes Handle auf `value`, als Nummer.
    fn handle(&mut self, agent: &mut Agent, value: Local<'_>) -> usize {
        self.handles.push(agent.heap_mut().persist(value));
        self.handles.len().saturating_sub(1)
    }

    /// Ein DataCloneError aus dem aktuellen Realm.
    fn error(&self, agent: &mut Agent, scope: &Scope, message: &str) -> Abrupt {
        throw_dom_exception(agent, scope, self.realm, "DataCloneError", message)
    }
}

// Deserialisieren

struct Deserializer<'a> {
    serialized: &'a Serialized,
    realm: RealmId,
}

impl Deserializer<'_> {
    /// StructuredDeserialize: erst die Objekte, die Sichten nach ihren
    /// ArrayBuffern, dann Eigenschaften und Einträge.
    fn run<'s>(&self, agent: &mut Agent, scope: &'s Scope) -> Completion<Local<'s>> {
        let records = &self.serialized.records;
        let mut objects: Vec<Option<Local<'s>>> = vec![None; records.len()];
        for (index, record) in records.iter().enumerate() {
            if matches!(record, Record::View { .. }) {
                continue;
            }
            agent.spend_execution_steps(1)?;
            let object = self.create(agent, scope, record)?;
            if let Some(slot) = objects.get_mut(index) {
                *slot = Some(object);
            }
        }
        for (index, record) in records.iter().enumerate() {
            let Record::View {
                kind,
                buffer,
                length,
                offset,
            } = record
            else {
                continue;
            };
            agent.spend_execution_steps(1)?;
            let Some(buffer) = objects.get(*buffer).copied().flatten() else {
                return Err(OutOfMemory.into());
            };
            let object = match kind {
                None => {
                    let prototype =
                        agent.intrinsic(scope, self.realm, Intrinsic::DataViewPrototype);
                    data_view_create(agent, scope, prototype, buffer, *length, *offset)?
                }
                Some(kind) => {
                    let prototype = agent.intrinsic(scope, self.realm, prototype_intrinsic(*kind));
                    let object = typed_array_create(agent, scope, prototype, *kind)?;
                    initialize_typed_array(agent, object, buffer, *length, *offset);
                    object
                }
            };
            if let Some(slot) = objects.get_mut(index) {
                *slot = Some(object);
            }
        }
        for (index, record) in records.iter().enumerate() {
            let Some(object) = objects.get(index).copied().flatten() else {
                continue;
            };
            match record {
                Record::Map(entries) => {
                    let Some((_, table)) = collection::kind_and_table(agent, scope, object) else {
                        continue;
                    };
                    for &(key, value) in entries {
                        agent.spend_execution_steps(1)?;
                        let key = self.item(agent, scope, &objects, key);
                        let value = self.item(agent, scope, &objects, value);
                        collection::append(agent, scope, table, key, value)?;
                    }
                }
                Record::Set(entries) => {
                    let Some((_, table)) = collection::kind_and_table(agent, scope, object) else {
                        continue;
                    };
                    for &value in entries {
                        agent.spend_execution_steps(1)?;
                        let value = self.item(agent, scope, &objects, value);
                        collection::append(agent, scope, table, value, value)?;
                    }
                }
                Record::Array { properties, .. } | Record::Object(properties) => {
                    for &(key, value) in properties {
                        agent.spend_execution_steps(1)?;
                        let key = self.value(agent, scope, key);
                        let Some(key) = agent.key_from_value(scope, key) else {
                            continue;
                        };
                        let value = self.item(agent, scope, &objects, value);
                        create_data_property(agent, scope, object, key, value)?;
                    }
                }
                _ => {}
            }
        }
        Ok(self.item(agent, scope, &objects, self.serialized.root))
    }

    /// Das Objekt zu einem Datensatz, der keine Sicht ist, noch ohne
    /// Eigenschaften und Einträge.
    fn create<'s>(
        &self,
        agent: &mut Agent,
        scope: &'s Scope,
        record: &Record,
    ) -> Completion<Local<'s>> {
        let realm = self.realm;
        Ok(match record {
            Record::Primitive(handle) => {
                let value = self.value(agent, scope, *handle);
                let intrinsic = match agent.heap().get(value).kind() {
                    Kind::Boolean(_) => Intrinsic::BooleanPrototype,
                    Kind::BigInt(_) => Intrinsic::BigIntPrototype,
                    Kind::String(_) => {
                        let prototype = agent.intrinsic(scope, realm, Intrinsic::StringPrototype);
                        return string_create(agent, scope, value, prototype);
                    }
                    _ => Intrinsic::NumberPrototype,
                };
                let prototype = agent.intrinsic(scope, realm, intrinsic);
                primitive_object_create(agent, scope, value, prototype)?
            }
            Record::Date(time) => {
                let prototype = agent.intrinsic(scope, realm, Intrinsic::DatePrototype);
                date_create(agent, scope, prototype, *time)?
            }
            Record::RegExp { source, flags } => {
                let source = self.value(agent, scope, *source);
                let flags = self.value(agent, scope, *flags);
                regexp_create(agent, scope, realm, source, flags)?
            }
            Record::ArrayBuffer { block, max } => {
                let block = self.value(agent, scope, *block);
                let prototype = agent.intrinsic(scope, realm, Intrinsic::ArrayBufferPrototype);
                buffer::array_buffer_with_block(agent, scope, prototype, block, *max)?
            }
            // Jeder Platzhalter hat seinen Block, bevor serialisiert ist.
            Record::Transfer | Record::View { .. } => return Err(OutOfMemory.into()),
            Record::Map(_) | Record::Set(_) => {
                let (intrinsic, kind) = if matches!(record, Record::Map(_)) {
                    (Intrinsic::MapPrototype, MAP)
                } else {
                    (Intrinsic::SetPrototype, SET)
                };
                let prototype = agent.intrinsic(scope, realm, intrinsic);
                let table = collection::table_create(agent, scope)?;
                collection::collection_create(agent, scope, prototype, kind, table)?
            }
            Record::Error { prototype, message } => {
                let prototype = agent.intrinsic(scope, realm, *prototype);
                let object = error_create(agent, scope, prototype)?;
                if let Some(message) = message {
                    let message = self.value(agent, scope, *message);
                    let key = agent.key_from_units(scope, &units("message"))?;
                    let descriptor = PropertyDescriptor::data(message, true, false, true);
                    define_property_or_throw(agent, scope, object, key, &descriptor)?;
                }
                object
            }
            Record::Array { length, .. } => {
                let prototype = agent.intrinsic(scope, realm, Intrinsic::ArrayPrototype);
                array_create(agent, scope, u64::from(*length), Some(prototype))?
            }
            Record::Object(_) => {
                let prototype = agent.intrinsic(scope, realm, Intrinsic::ObjectPrototype);
                ordinary_object_create(agent, scope, Some(prototype))?
            }
            Record::DomException { name, message } => {
                let name = self.value(agent, scope, *name);
                let message = self.value(agent, scope, *message);
                create_platform_object(agent, scope, realm, &DOM_EXCEPTION, &[name, message])?
            }
        })
    }

    /// Der Wert hinter dem Handle `handle`.
    fn value<'s>(&self, agent: &Agent, scope: &'s Scope, handle: usize) -> Local<'s> {
        let heap = agent.heap();
        let value = self
            .serialized
            .handles
            .get(handle)
            .map_or(Value::UNDEFINED, |handle| heap.get_persistent(handle));
        heap.local(scope, value)
    }

    /// Der Wert eines Eintrags.
    fn item<'s>(
        &self,
        agent: &Agent,
        scope: &'s Scope,
        objects: &[Option<Local<'s>>],
        item: Item,
    ) -> Local<'s> {
        match item {
            Item::Value(handle) => self.value(agent, scope, handle),
            Item::Object(index) => objects
                .get(index)
                .copied()
                .flatten()
                .unwrap_or_else(|| agent.heap().local(scope, Value::UNDEFINED)),
        }
    }
}

/// Die Codeeinheiten von `text`.
fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

#[cfg(test)]
mod tests;
