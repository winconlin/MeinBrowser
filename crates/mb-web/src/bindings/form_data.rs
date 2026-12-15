//! `FormData` aus XHR (Abschnitt 5), `FormDataEvent` aus HTML (Abschnitt
//! 4.10.21.4) und *constructing the entry list* mit dem Ereignis
//! `formdata` (HTML, Abschnitt 4.10.21.4).
//!
//! ```webidl
//! typedef (File or USVString) FormDataEntryValue;
//!
//! [Exposed=(Window,Worker)]
//! interface FormData {
//!   constructor(optional HTMLFormElement form, optional HTMLElement? submitter = null);
//!   undefined append(USVString name, USVString value);
//!   undefined append(USVString name, Blob blobValue, optional USVString filename);
//!   undefined delete(USVString name);
//!   FormDataEntryValue? get(USVString name);
//!   sequence<FormDataEntryValue> getAll(USVString name);
//!   boolean has(USVString name);
//!   undefined set(USVString name, USVString value);
//!   undefined set(USVString name, Blob blobValue, optional USVString filename);
//!   iterable<USVString, FormDataEntryValue>;
//! };
//!
//! [Exposed=Window]
//! interface FormDataEvent : Event {
//!   constructor(DOMString type, FormDataEventInit eventInitDict);
//!   readonly attribute FormData formData;
//! };
//! dictionary FormDataEventInit : EventInit {
//!   required FormData formData;
//! };
//! ```
//!
//! Die Einträge eines `FormData` stehen in einer internen Zelle am Platz
//! [`ENTRIES`]: im ersten Feld ihre Zahl, danach Name und Wert jedes
//! Eintrags, ein Wert als String oder `File`. Die Zelle wächst wie die
//! Liste der Listener auf das Doppelte.
//!
//! Die Eintragsliste eines Formulars baut mb-dom; daraus wird hier ein
//! `FormData` im Realm des Formulars, das mit dem Ereignis `formdata` an
//! das Formular geht. Was die Listener daran ändern, gilt: `new
//! FormData(form)` übernimmt die Einträge danach (eine Kopie der Liste,
//! dieselben `File`), das Absenden liest sie zurück nach Rust
//! ([`form_data_entries`]). Während die Liste eines Formulars entsteht,
//! entsteht keine zweite (*constructing entry list*): `new FormData(form)`
//! wirft dann `InvalidStateError`, `submit()` tut nichts.

use std::rc::Rc;

use mb_dom::NodeId;
use mb_dom::entry_list::{ENTRY_UNITS, Entry, EntryValue, FileEntry};
use mb_js::agent::{Abrupt, Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::compare::is_strictly_equal;
use mb_js::heap::{Local, Scope};
use mb_js::operations::create_array_from_list;
use mb_js::platform::idl;
use mb_js::platform::{
    Attribute, Interface, create_platform_object, create_platform_object_for, implements,
    require_new_target, set_slot, slot, this_object, throw_dom_exception, throw_type_error,
};
use mb_js::realm::RealmId;

use super::element::HTML_ELEMENT;
use super::event::{self, EVENT};
use super::event_target::dispatch;
use super::file_api::{self, BLOB, FILE};
use super::forms::is_submit_button;
use super::html_element::HTML_FORM_ELEMENT;
use super::node::{node_of, wrap};
use super::{
    boolean, cell_get, cell_int, cell_len, cell_set, cell_set_int, entry, interface_object,
    measure, new_cell, null, require_arguments, spend_nodes, spend_units, str_value,
};
use crate::script::host::{WindowHost, window_host};
use crate::script::submission::{MAX_ENTRY_UNITS, MAX_PLANNED_BYTES};

/// Der Platz mit der Zelle der Einträge.
const ENTRIES: usize = 0;
/// Für so viele Einträge hat eine Zelle mindestens Platz, wenn sie wächst.
const INITIAL_CAPACITY: usize = 8;

static FORM_DATA_OBJECT: Builtin = interface_object("FormData", 0, construct_form_data);
static FORM_DATA_OPERATIONS: [Builtin; 6] = [
    entry("append", 2, form_data_append),
    entry("delete", 1, form_data_delete),
    entry("get", 1, form_data_get),
    entry("getAll", 1, form_data_get_all),
    entry("has", 1, form_data_has),
    entry("set", 2, form_data_set),
];

/// Die Schnittstelle `FormData`.
pub(crate) static FORM_DATA: Interface = Interface {
    operations: &FORM_DATA_OPERATIONS,
    pair_iterable: Some(form_data_pair),
    ..Interface::new("FormData", &FORM_DATA_OBJECT)
};

static FORM_DATA_EVENT_OBJECT: Builtin =
    interface_object("FormDataEvent", 2, construct_form_data_event);
static FORM_DATA_GETTER: Builtin = entry("get formData", 0, get_form_data);
static FORM_DATA_EVENT_ATTRIBUTES: [Attribute; 1] =
    [Attribute::readonly("formData", &FORM_DATA_GETTER)];

/// Die Schnittstelle `FormDataEvent`.
pub(crate) static FORM_DATA_EVENT: Interface = Interface {
    parent: Some(&EVENT),
    attributes: &FORM_DATA_EVENT_ATTRIBUTES,
    ..Interface::new("FormDataEvent", &FORM_DATA_EVENT_OBJECT)
};

/// `FormDataEvent.formData` im Feld der Zelle des Ereignisses.
const FORM_DATA_FIELD: usize = 6;

// Die Zelle der Einträge

/// Eine leere Zelle für `capacity` Einträge.
fn new_entries<'s>(agent: &mut Agent, scope: &'s Scope, capacity: usize) -> Completion<Local<'s>> {
    let fields = capacity.saturating_mul(2).saturating_add(1);
    let cell = new_cell(agent, scope, fields)?;
    cell_set_int(agent, cell, 0, 0);
    Ok(cell)
}

/// Die Zahl der Einträge einer Zelle.
fn entry_count(agent: &Agent, cell: Local<'_>) -> usize {
    usize::try_from(cell_int(agent, cell, 0)).unwrap_or(0)
}

/// Name und Wert des Eintrags `index`.
fn entry_at<'s>(
    agent: &Agent,
    scope: &'s Scope,
    cell: Local<'_>,
    index: usize,
) -> (Local<'s>, Local<'s>) {
    let name = cell_get(
        agent,
        scope,
        cell,
        index.saturating_mul(2).saturating_add(1),
    );
    let value = cell_get(
        agent,
        scope,
        cell,
        index.saturating_mul(2).saturating_add(2),
    );
    (name, value)
}

/// Die Einträge des `FormData` `form_data` als Paare.
fn all_entries<'s>(
    agent: &Agent,
    scope: &'s Scope,
    form_data: Local<'_>,
) -> Vec<(Local<'s>, Local<'s>)> {
    let cell = slot(agent, scope, form_data, ENTRIES);
    (0..entry_count(agent, cell))
        .map(|index| entry_at(agent, scope, cell, index))
        .collect()
}

/// Hängt einen Eintrag an, an Ort und Stelle, solange Platz ist.
fn push_entry(
    agent: &mut Agent,
    scope: &Scope,
    form_data: Local<'_>,
    name: Local<'_>,
    value: Local<'_>,
) -> Completion<()> {
    let mut cell = slot(agent, scope, form_data, ENTRIES);
    let count = entry_count(agent, cell);
    let next = i32::try_from(count.saturating_add(1)).map_err(|_| Abrupt::OutOfMemory)?;
    if count.saturating_mul(2).saturating_add(3) > cell_len(agent, cell) {
        let capacity = count.saturating_mul(2).max(INITIAL_CAPACITY);
        let grown = new_entries(agent, scope, capacity)?;
        for field in 1..=count.saturating_mul(2) {
            let value = cell_get(agent, scope, cell, field);
            cell_set(agent, grown, field, value);
        }
        set_slot(agent, form_data, ENTRIES, grown);
        cell = grown;
    }
    cell_set(agent, cell, count.saturating_mul(2).saturating_add(1), name);
    cell_set(
        agent,
        cell,
        count.saturating_mul(2).saturating_add(2),
        value,
    );
    cell_set_int(agent, cell, 0, next);
    Ok(())
}

/// Ersetzt die Einträge von `form_data` durch `entries`.
fn replace_entries(
    agent: &mut Agent,
    scope: &Scope,
    form_data: Local<'_>,
    entries: &[(Local<'_>, Local<'_>)],
) -> Completion<()> {
    let count = i32::try_from(entries.len()).map_err(|_| Abrupt::OutOfMemory)?;
    let cell = new_entries(agent, scope, entries.len().max(INITIAL_CAPACITY))?;
    for (index, &(name, value)) in entries.iter().enumerate() {
        cell_set(agent, cell, index.saturating_mul(2).saturating_add(1), name);
        cell_set(
            agent,
            cell,
            index.saturating_mul(2).saturating_add(2),
            value,
        );
    }
    cell_set_int(agent, cell, 0, count);
    set_slot(agent, form_data, ENTRIES, cell);
    Ok(())
}

/// Ob zwei Namen gleich sind.
fn same_name(agent: &Agent, left: Local<'_>, right: Local<'_>) -> bool {
    let heap = agent.heap();
    is_strictly_equal(heap, heap.get(left), heap.get(right))
}

/// *value pairs to iterate over*: der Eintrag `index`, `None` dahinter.
fn form_data_pair<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    form_data: Local<'_>,
    index: usize,
) -> Completion<Option<(Local<'s>, Local<'s>)>> {
    let cell = slot(agent, scope, form_data, ENTRIES);
    if index >= entry_count(agent, cell) {
        return Ok(None);
    }
    Ok(Some(entry_at(agent, scope, cell, index)))
}

// Konstruktor und Operationen

/// Ein neues, leeres `FormData` des Browsers im Realm `realm`.
fn create_form_data<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    realm: RealmId,
) -> Completion<Local<'s>> {
    let cell = new_entries(agent, scope, INITIAL_CAPACITY)?;
    create_platform_object(agent, scope, realm, &FORM_DATA, &[cell])
}

fn construct_form_data<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    require_new_target(agent, call)?;
    let form = call.argument(agent, scope, 0);
    let form = if agent.heap().get(form).is_undefined() {
        None
    } else if implements(agent, form, &HTML_FORM_ELEMENT) {
        node_of(agent, scope, form)
    } else {
        return Err(throw_type_error(agent));
    };
    let submitter = call.argument(agent, scope, 1);
    let submitter = if idl::is_nullish(agent, submitter) {
        None
    } else if implements(agent, submitter, &HTML_ELEMENT) {
        node_of(agent, scope, submitter)
    } else {
        return Err(throw_type_error(agent));
    };
    let cell = new_entries(agent, scope, INITIAL_CAPACITY)?;
    let object = create_platform_object_for(agent, scope, call, &FORM_DATA, &[cell])?;
    let Some(form) = form else {
        return Ok(object);
    };
    let host = window_host(agent)?;
    if let Some(submitter) = submitter {
        if !is_submit_button(&host.document.borrow(), submitter) {
            return Err(throw_type_error(agent));
        }
        let owner = {
            let document = host.document.borrow();
            measure(agent, |work| document.form_owner(submitter, work))?
        };
        if owner != Some(form) {
            return Err(throw_dom_exception(
                agent,
                scope,
                call.realm,
                "NotFoundError",
                "Die Schaltfläche gehört nicht zu diesem Formular.",
            ));
        }
    }
    let Some(list) = construct_entry_list(
        agent,
        scope,
        &host,
        form,
        submitter.unwrap_or(form),
        "UTF-8",
    )?
    else {
        return Err(throw_dom_exception(
            agent,
            scope,
            call.realm,
            "InvalidStateError",
            "Die Eintragsliste dieses Formulars entsteht gerade.",
        ));
    };
    let entries = all_entries(agent, scope, list);
    spend_nodes(agent, entries.len())?;
    replace_entries(agent, scope, object, &entries)?;
    Ok(object)
}

/// Ein Argument vom Typ `USVString` als String.
fn usv_argument<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    index: usize,
) -> Completion<Local<'s>> {
    let value = call.argument(agent, scope, index);
    idl::to_usv_string(agent, scope, value)
}

/// Die Argumente von `append` und `set` nach der Auswahl unter den
/// Overloads, als Eintrag (*create an entry*): Mit drei Argumenten gilt
/// nur der mit Blob, mit zweien entscheidet, ob der Wert ein Blob ist. Ein
/// Blob, der kein File ist, wird ein File namens `blob`, mit Dateinamen
/// ein File mit diesem Namen. Ein Dateiname *undefined* fehlt, wie jedes
/// optionale Argument ohne Vorgabe (WebIDL, *overload resolution
/// algorithm*: „missing“).
fn entry_arguments<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<(Local<'s>, Local<'s>)> {
    require_arguments(agent, call, 2)?;
    let name = usv_argument(agent, scope, call, 0)?;
    let value = call.argument(agent, scope, 1);
    let is_blob = implements(agent, value, &BLOB);
    if call.arguments.len() >= 3 && !is_blob {
        return Err(throw_type_error(agent));
    }
    if !is_blob {
        let value = idl::to_usv_string(agent, scope, value)?;
        return Ok((name, value));
    }
    let filename = call.argument(agent, scope, 2);
    let filename = if agent.heap().get(filename).is_undefined() {
        None
    } else {
        Some(idl::to_usv_string(agent, scope, filename)?)
    };
    let value = match filename {
        Some(filename) => file_api::renamed_file(agent, scope, call.realm, value, filename)?,
        None if implements(agent, value, &FILE) => value,
        None => {
            let blob = str_value(agent, scope, "blob")?;
            file_api::renamed_file(agent, scope, call.realm, value, blob)?
        }
    };
    Ok((name, value))
}

/// `append(name, value)` und `append(name, blobValue, filename)`
fn form_data_append<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &FORM_DATA)?;
    let (name, value) = entry_arguments(agent, scope, call)?;
    push_entry(agent, scope, this, name, value)?;
    Ok(idl::undefined(agent, scope))
}

/// `set(name, value)` und `set(name, blobValue, filename)`: ersetzt den
/// ersten Eintrag des Namens und entfernt die anderen, sonst hängt es an.
fn form_data_set<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &FORM_DATA)?;
    let (name, value) = entry_arguments(agent, scope, call)?;
    let entries = all_entries(agent, scope, this);
    spend_nodes(agent, entries.len())?;
    if !entries
        .iter()
        .any(|&(found, _)| same_name(agent, found, name))
    {
        push_entry(agent, scope, this, name, value)?;
        return Ok(idl::undefined(agent, scope));
    }
    let mut replaced = false;
    let mut kept = Vec::with_capacity(entries.len());
    for (found, old) in entries {
        if !same_name(agent, found, name) {
            kept.push((found, old));
        } else if !replaced {
            kept.push((name, value));
            replaced = true;
        }
    }
    replace_entries(agent, scope, this, &kept)?;
    Ok(idl::undefined(agent, scope))
}

/// Der `FormData` von `this` und der Name aus dem ersten Argument.
fn this_and_name<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<(Local<'s>, Local<'s>)> {
    let this = this_object(agent, scope, call, &FORM_DATA)?;
    require_arguments(agent, call, 1)?;
    let name = usv_argument(agent, scope, call, 0)?;
    Ok((this, name))
}

/// `delete(name)`
fn form_data_delete<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (this, name) = this_and_name(agent, scope, call)?;
    let entries = all_entries(agent, scope, this);
    spend_nodes(agent, entries.len())?;
    if entries
        .iter()
        .any(|&(found, _)| same_name(agent, found, name))
    {
        let kept: Vec<_> = entries
            .into_iter()
            .filter(|&(found, _)| !same_name(agent, found, name))
            .collect();
        replace_entries(agent, scope, this, &kept)?;
    }
    Ok(idl::undefined(agent, scope))
}

/// Die Werte der Einträge namens `name`.
fn values_named<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    this: Local<'_>,
    name: Local<'_>,
) -> Completion<Vec<Local<'s>>> {
    let entries = all_entries(agent, scope, this);
    spend_nodes(agent, entries.len())?;
    Ok(entries
        .into_iter()
        .filter(|&(found, _)| same_name(agent, found, name))
        .map(|(_, value)| value)
        .collect())
}

/// `get(name)`: der Wert des ersten Eintrags des Namens, sonst *null*.
fn form_data_get<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (this, name) = this_and_name(agent, scope, call)?;
    let values = values_named(agent, scope, this, name)?;
    Ok(values
        .first()
        .copied()
        .unwrap_or_else(|| null(agent, scope)))
}

/// `getAll(name)`
fn form_data_get_all<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (this, name) = this_and_name(agent, scope, call)?;
    let values = values_named(agent, scope, this, name)?;
    create_array_from_list(agent, scope, call.realm, &values)
}

/// `has(name)`
fn form_data_has<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (this, name) = this_and_name(agent, scope, call)?;
    let found = !values_named(agent, scope, this, name)?.is_empty();
    Ok(boolean(agent, scope, found))
}

// FormDataEvent

fn construct_form_data_event<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    require_new_target(agent, call)?;
    require_arguments(agent, call, 2)?;
    let event_type = call.argument(agent, scope, 0);
    let event_type = idl::to_dom_string(agent, scope, event_type)?;
    let init = call.argument(agent, scope, 1);
    let flags = event::event_init(agent, scope, init)?;
    // `formData` ist verlangt: Ohne Mitglied, auch bei *null* oder
    // *undefined* als Wörterbuch, wirft es.
    let form_data = match idl::dictionary_member(agent, scope, init, "formData")? {
        Some(value) if implements(agent, value, &FORM_DATA) => value,
        _ => return Err(throw_type_error(agent)),
    };
    let (event, record) =
        event::construct(agent, scope, call, &FORM_DATA_EVENT, event_type, flags)?;
    cell_set(agent, record, FORM_DATA_FIELD, form_data);
    Ok(event)
}

fn get_form_data<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    event::field(agent, scope, call, &FORM_DATA_EVENT, FORM_DATA_FIELD)
}

// Die Eintragsliste eines Formulars

/// *constructing the entry list* für `form` und `submitter` mit dem Namen
/// der Kodierung `charset` für `_charset_`: die Liste aus mb-dom als
/// `FormData` im Realm des Formulars, nachdem das Ereignis `formdata` an
/// das Formular ging. `None`, wenn die Liste dieses Formulars gerade
/// entsteht.
pub(crate) fn construct_entry_list<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    host: &Rc<WindowHost>,
    form: NodeId,
    submitter: NodeId,
    charset: &str,
) -> Completion<Option<Local<'s>>> {
    if !host.constructing_entry_list.borrow_mut().insert(form) {
        return Ok(None);
    }
    let result = entry_list_steps(agent, scope, host, form, submitter, charset);
    host.constructing_entry_list.borrow_mut().remove(&form);
    result.map(Some)
}

/// Ob die Eintragsliste von `form` gerade entsteht.
pub(crate) fn constructing_entry_list(host: &WindowHost, form: NodeId) -> bool {
    host.constructing_entry_list.borrow().contains(&form)
}

fn entry_list_steps<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    host: &Rc<WindowHost>,
    form: NodeId,
    submitter: NodeId,
    charset: &str,
) -> Completion<Local<'s>> {
    // Ist die Liste größer als erlaubt, ist der Speicher der Seite
    // erschöpft ([`measure`] ohne Absage der Arbeit).
    let entries = {
        let document = host.document.borrow();
        measure(agent, |work| {
            document.form_entry_list(form, submitter, charset, MAX_ENTRY_UNITS, work)
        })?
    };
    let realm = host.node_realm(form);
    let form_data = create_form_data(agent, scope, realm)?;
    for found in &entries {
        let units = found.name.len().saturating_add(match &found.value {
            EntryValue::Text(text) => text.len(),
            EntryValue::File(file) => file.name.len().saturating_add(file.content_type.len()),
        });
        spend_units(agent, units)?;
        let name = str_value(agent, scope, &found.name)?;
        let value = match &found.value {
            EntryValue::Text(text) => str_value(agent, scope, text)?,
            EntryValue::File(file) => {
                let now = file_time(agent)?;
                file_api::create_file(
                    agent,
                    scope,
                    realm,
                    &file.bytes,
                    &file.content_type,
                    &file.name,
                    now,
                )?
            }
        };
        push_entry(agent, scope, form_data, name, value)?;
    }
    let (event, record) = event::create_event(
        agent,
        scope,
        realm,
        &FORM_DATA_EVENT,
        "formdata",
        true,
        false,
    )?;
    cell_set(agent, record, FORM_DATA_FIELD, form_data);
    event::set_trusted(agent, record);
    let target = wrap(agent, scope, host, form)?;
    dispatch(agent, scope, host, event, target, false)?;
    Ok(form_data)
}

/// `lastModified` eines neuen `File` des Browsers: jetzt.
fn file_time(agent: &mut Agent) -> Completion<f64> {
    use mb_js::host::Host;
    Ok(window_host(agent)?.current_time().floor())
}

/// Die Einträge des `FormData` `form_data` für das Absenden, mit den Bytes
/// jeder Datei, wenn `with_bytes`. Namen und Texte dürfen wie in mb-dom
/// mit [`ENTRY_UNITS`] je Eintrag höchstens [`MAX_ENTRY_UNITS`]
/// Code-Einheiten haben, die Dateien zusammen höchstens
/// [`MAX_PLANNED_BYTES`] Bytes, denn größer darf keine geplante Anfrage
/// werden; sonst ist der Speicher der Seite erschöpft. Ohne die Grenze
/// ergäbe dieselbe große Datei, oft angehängt, beliebig viele Kopien.
pub(crate) fn form_data_entries(
    agent: &mut Agent,
    scope: &Scope,
    form_data: Local<'_>,
    with_bytes: bool,
) -> Completion<Vec<Entry>> {
    let mut units = 0usize;
    let mut bytes = 0usize;
    let mut entries = Vec::new();
    for (name, value) in all_entries(agent, scope, form_data) {
        let name = idl::string_units_charged(agent, name)?;
        let found = if implements(agent, value, &FILE) {
            let (content_type, file_name) = file_api::blob_type_and_name(agent, scope, value)?;
            units = units.saturating_add(content_type.len().saturating_add(file_name.len()));
            let size = file_api::blob_size(agent, scope, value);
            if with_bytes {
                // Längen von Blobs sind ganze Zahlen unter 2⁵³.
                bytes = bytes.saturating_add(size as usize);
            }
            if bytes > MAX_PLANNED_BYTES {
                return Err(Abrupt::OutOfMemory);
            }
            let file_bytes = if with_bytes {
                file_api::blob_bytes(agent, scope, value)?
            } else {
                Vec::new()
            };
            EntryValue::File(FileEntry {
                name: file_name,
                content_type,
                bytes: file_bytes,
            })
        } else {
            let text = idl::string_units_charged(agent, value)?;
            units = units.saturating_add(text.len());
            EntryValue::Text(String::from_utf16_lossy(&text))
        };
        units = units.saturating_add(name.len()).saturating_add(ENTRY_UNITS);
        if units > MAX_ENTRY_UNITS {
            return Err(Abrupt::OutOfMemory);
        }
        entries.push(Entry {
            name: String::from_utf16_lossy(&name),
            value: found,
        });
    }
    Ok(entries)
}
