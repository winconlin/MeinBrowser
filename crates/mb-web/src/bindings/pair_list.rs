//! Eine Liste von Name-Wert-Paaren in einer internen Zelle, wie sie
//! `FormData` (die *entry list*) und `URLSearchParams` (die *list*) an
//! einem Platz halten: im ersten Feld die Zahl der Paare, danach Name und
//! Wert jedes Paars. Die Zelle wächst wie die Liste der Listener auf das
//! Doppelte; Änderungen mitten in der Liste schreiben eine neue Zelle.

use mb_js::agent::{Abrupt, Agent, Completion};
use mb_js::compare::is_strictly_equal;
use mb_js::heap::{Local, Scope};
use mb_js::platform::{set_slot, slot};

use super::{cell_get, cell_int, cell_len, cell_set, cell_set_int, new_cell};

/// Für so viele Paare hat eine Zelle mindestens Platz, wenn sie wächst.
const INITIAL_CAPACITY: usize = 8;

/// Eine leere Zelle für `capacity` Paare.
pub(crate) fn new_list<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    capacity: usize,
) -> Completion<Local<'s>> {
    let fields = capacity
        .max(INITIAL_CAPACITY)
        .saturating_mul(2)
        .saturating_add(1);
    let cell = new_cell(agent, scope, fields)?;
    cell_set_int(agent, cell, 0, 0);
    Ok(cell)
}

/// Die Zahl der Paare einer Zelle.
fn list_len(agent: &Agent, cell: Local<'_>) -> usize {
    usize::try_from(cell_int(agent, cell, 0)).unwrap_or(0)
}

/// Name und Wert des Paars `index` einer Zelle.
fn pair_at<'s>(
    agent: &Agent,
    scope: &'s Scope,
    cell: Local<'_>,
    index: usize,
) -> (Local<'s>, Local<'s>) {
    let field = index.saturating_mul(2);
    let name = cell_get(agent, scope, cell, field.saturating_add(1));
    let value = cell_get(agent, scope, cell, field.saturating_add(2));
    (name, value)
}

/// Die Zahl der Paare in der Liste am Platz `place` von `object`.
pub(crate) fn len(agent: &Agent, scope: &Scope, object: Local<'_>, place: usize) -> usize {
    list_len(agent, slot(agent, scope, object, place))
}

/// Alle Paare der Liste am Platz `place` von `object`.
pub(crate) fn all_pairs<'s>(
    agent: &Agent,
    scope: &'s Scope,
    object: Local<'_>,
    place: usize,
) -> Vec<(Local<'s>, Local<'s>)> {
    let cell = slot(agent, scope, object, place);
    (0..list_len(agent, cell))
        .map(|index| pair_at(agent, scope, cell, index))
        .collect()
}

/// Das Paar `index` der Liste, `None` dahinter: die *value pairs to
/// iterate over* eines *pair iterator*.
pub(crate) fn pair<'s>(
    agent: &Agent,
    scope: &'s Scope,
    object: Local<'_>,
    place: usize,
    index: usize,
) -> Option<(Local<'s>, Local<'s>)> {
    let cell = slot(agent, scope, object, place);
    (index < list_len(agent, cell)).then(|| pair_at(agent, scope, cell, index))
}

/// Hängt ein Paar an, an Ort und Stelle, solange Platz ist.
pub(crate) fn push_pair(
    agent: &mut Agent,
    scope: &Scope,
    object: Local<'_>,
    place: usize,
    name: Local<'_>,
    value: Local<'_>,
) -> Completion<()> {
    let mut cell = slot(agent, scope, object, place);
    let count = list_len(agent, cell);
    let next = i32::try_from(count.saturating_add(1)).map_err(|_| Abrupt::OutOfMemory)?;
    let used = count.saturating_mul(2);
    if used.saturating_add(3) > cell_len(agent, cell) {
        let grown = new_list(agent, scope, used)?;
        for field in 1..=used {
            let value = cell_get(agent, scope, cell, field);
            cell_set(agent, grown, field, value);
        }
        set_slot(agent, object, place, grown);
        cell = grown;
    }
    cell_set(agent, cell, used.saturating_add(1), name);
    cell_set(agent, cell, used.saturating_add(2), value);
    cell_set_int(agent, cell, 0, next);
    Ok(())
}

/// Ersetzt die Paare der Liste am Platz `place` von `object` durch
/// `pairs`.
pub(crate) fn replace_pairs(
    agent: &mut Agent,
    scope: &Scope,
    object: Local<'_>,
    place: usize,
    pairs: &[(Local<'_>, Local<'_>)],
) -> Completion<()> {
    let count = i32::try_from(pairs.len()).map_err(|_| Abrupt::OutOfMemory)?;
    let cell = new_list(agent, scope, pairs.len())?;
    for (index, &(name, value)) in pairs.iter().enumerate() {
        let field = index.saturating_mul(2);
        cell_set(agent, cell, field.saturating_add(1), name);
        cell_set(agent, cell, field.saturating_add(2), value);
    }
    cell_set_int(agent, cell, 0, count);
    set_slot(agent, object, place, cell);
    Ok(())
}

/// Ob zwei Zeichenketten gleich sind, Code-Einheit für Code-Einheit.
pub(crate) fn same_string(agent: &Agent, left: Local<'_>, right: Local<'_>) -> bool {
    let heap = agent.heap();
    is_strictly_equal(heap, heap.get(left), heap.get(right))
}
