//! Tests des strukturierten Klonens zwischen zwei Realms, mit einer
//! Sammlung bei jeder Anlage im Heap: Ein serialisierter Wert muss alles,
//! was er braucht, über seine Handles halten.

use std::rc::Rc;

use crate::agent::{Abrupt, Agent, Completion};
use crate::heap::{Local, Options, Scope};
use crate::host::Host;
use crate::operations::create_data_property_or_throw;
use crate::platform::{
    DOM_EXCEPTION, define_interface, structured_deserialize, structured_serialize,
};
use crate::realm::RealmId;
use crate::value::Kind;

/// Ein Host, der nur DOMException zeigt.
struct Shell;

impl Host for Shell {
    fn define_global_properties(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        realm: RealmId,
    ) -> Completion<()> {
        define_interface(agent, scope, realm, &DOM_EXCEPTION)
    }
}

/// Ein Agent mit zwei Realms, der bei jeder Anlage sammelt.
fn agent() -> (Agent, RealmId, RealmId) {
    let mut agent = Agent::with_options(Options {
        verify: true,
        stress: true,
        ..Options::default()
    })
    .expect("Speicher");
    agent.set_host(Rc::new(Shell));
    let first = agent.create_realm().expect("Realm");
    let second = agent.create_realm().expect("Realm");
    (agent, first, second)
}

/// Führt `f` in einem Bereich mit der Standardquote aus.
fn within<R>(agent: &mut Agent, f: impl FnOnce(&mut Agent, &Scope) -> R) -> R {
    agent.with_default_execution_budget(|agent| agent.scope(f))
}

fn evaluate<'s>(agent: &mut Agent, scope: &'s Scope, realm: RealmId, source: &str) -> Local<'s> {
    let units: Vec<u16> = source.encode_utf16().collect();
    agent
        .evaluate_script(scope, realm, &units)
        .unwrap_or_else(|error| panic!("{source}: {error:?}"))
}

/// Setzt die globale Variable `name` in `realm`.
fn set_global(agent: &mut Agent, scope: &Scope, realm: RealmId, name: &str, value: Local<'_>) {
    let global = agent.global_this(scope, realm);
    let units: Vec<u16> = name.encode_utf16().collect();
    let key = agent.key_from_units(scope, &units).expect("Speicher");
    create_data_property_or_throw(agent, scope, global, key, value).expect("Eigenschaft");
}

/// Ob `source` in `realm` *true* ergibt.
fn holds(agent: &mut Agent, realm: RealmId, source: &str) -> bool {
    within(agent, |agent, scope| {
        let value = evaluate(agent, scope, realm, source);
        matches!(agent.heap().get(value).kind(), Kind::Boolean(true))
    })
}

#[test]
fn values_cross_realms_and_survive_collections() {
    let (mut agent, first, second) = agent();
    let serialized = within(&mut agent, |agent, scope| {
        let value = evaluate(
            agent,
            scope,
            first,
            "var buffer = new ArrayBuffer(8, { maxByteLength: 12 });\
             new Uint8Array(buffer).set([1, 2, 3, 4, 5, 6, 7, 8]);\
             var original = { list: [1, 'zwei', 3n, -0, null, undefined], map: new Map([['k', { v: 1 }]]),\
             set: new Set(['a']), date: new Date(42), regexp: /x+/y, error: new TypeError('t'),\
             wrapped: [new String('s'), new Number(2), new Boolean(true), Object(5n)],\
             view: new Uint16Array(buffer, 2, 2), data: new DataView(buffer), buffer: buffer,\
             exception: new DOMException('d', 'AbortError') };\
             original.self = original; original",
        );
        structured_serialize(agent, scope, first, value, &[]).expect("serialisierbar")
    });
    assert!(serialized.size() > 0);
    // Neue Objekte zwischen Serialisieren und Deserialisieren lösen
    // Sammlungen aus.
    within(&mut agent, |agent, scope| {
        evaluate(
            agent,
            scope,
            first,
            "original = null; for (var i = 0; i < 100; i++) [i, {}];",
        );
    });
    within(&mut agent, |agent, scope| {
        let copy = structured_deserialize(agent, scope, serialized, second).expect("Klon");
        set_global(agent, scope, second, "copy", copy);
    });
    for source in [
        "Object.getPrototypeOf(copy) === Object.prototype && copy.self === copy",
        "copy.list.length === 6 && copy.list[1] === 'zwei' && copy.list[2] === 3n",
        "Object.is(copy.list[3], -0) && copy.list[4] === null && 5 in copy.list",
        "copy.map instanceof Map && copy.map.get('k').v === 1 && copy.set.has('a')",
        "copy.date instanceof Date && copy.date.getTime() === 42",
        "copy.regexp instanceof RegExp && copy.regexp.source === 'x+' && copy.regexp.sticky",
        "copy.error instanceof TypeError && copy.error.message === 't'",
        "copy.wrapped.map(function (w) { return typeof w + w.valueOf(); }).join() === 'objects,object2,objecttrue,object5'",
        "copy.view.buffer === copy.buffer && copy.data.buffer === copy.buffer",
        "copy.view.byteOffset === 2 && copy.view.length === 2 && copy.buffer.maxByteLength === 12",
        "Array.from(new Uint8Array(copy.buffer)).join() === '1,2,3,4,5,6,7,8'",
        "copy.exception instanceof DOMException && copy.exception.name === 'AbortError'",
    ] {
        assert!(holds(&mut agent, second, source), "{source}");
    }
    // Das Original blieb, wie es war.
    assert!(holds(
        &mut agent,
        first,
        "buffer.byteLength === 8 && !buffer.detached"
    ));
}

#[test]
fn transfers_take_the_block_and_release_frees_it() {
    let (mut agent, first, second) = agent();
    let serialized = within(&mut agent, |agent, scope| {
        let value = evaluate(
            agent,
            scope,
            first,
            "var t = new ArrayBuffer(4); new Uint8Array(t)[0] = 9; t",
        );
        structured_serialize(agent, scope, first, value, &[value]).expect("serialisierbar")
    });
    assert!(holds(&mut agent, first, "t.detached && t.byteLength === 0"));
    within(&mut agent, |agent, scope| {
        let copy = structured_deserialize(agent, scope, serialized, second).expect("Klon");
        set_global(agent, scope, second, "moved", copy);
    });
    assert!(holds(
        &mut agent,
        second,
        "moved.byteLength === 4 && new Uint8Array(moved)[0] === 9"
    ));
    // Ein Wert, der nie ankommt, gibt seine Handles frei.
    let unused = within(&mut agent, |agent, scope| {
        let value = evaluate(agent, scope, first, "({ a: 'x', b: new ArrayBuffer(2) })");
        structured_serialize(agent, scope, first, value, &[]).expect("serialisierbar")
    });
    unused.release(&mut agent);
    assert!(holds(&mut agent, first, "true"));
}

#[test]
fn shared_buffers_and_functions_give_data_clone_errors() {
    let (mut agent, first, _) = agent();
    for source in [
        "new SharedArrayBuffer(1)",
        "new Int8Array(new SharedArrayBuffer(1))",
        "[function () {}]",
        "Symbol()",
        "new WeakMap()",
        "new Proxy({}, {})",
    ] {
        let name = within(&mut agent, |agent, scope| {
            let value = evaluate(agent, scope, first, source);
            match structured_serialize(agent, scope, first, value, &[]) {
                Ok(_) => "geklont".to_owned(),
                Err(Abrupt::Throw) => {
                    let error = agent.take_exception_value(scope, first).expect("Speicher");
                    let error = error.expect("Ausnahme");
                    set_global(agent, scope, first, "error", error);
                    "geworfen".to_owned()
                }
                Err(abrupt) => format!("{abrupt:?}"),
            }
        });
        assert_eq!(name, "geworfen", "{source}");
        assert!(
            holds(
                &mut agent,
                first,
                "error instanceof DOMException && error.name === 'DataCloneError'"
            ),
            "{source}"
        );
    }
    // Eine SharedArrayBuffer lässt sich auch nicht übertragen.
    let thrown = within(&mut agent, |agent, scope| {
        let value = evaluate(agent, scope, first, "new SharedArrayBuffer(1)");
        let result = structured_serialize(agent, scope, first, value, &[value]).is_err();
        agent.take_exception(scope);
        result
    });
    assert!(thrown);
}
