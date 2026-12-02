use std::cell::{Cell, RefCell};
use std::rc::Rc;

use super::*;
use crate::agent::{Abrupt, ErrorKind, Exception};
use crate::builtin::{Builtin, BuiltinCall, define_builtin_function};
use crate::heap::{Local, Options};
use crate::script::ScriptError;
use crate::value::{Kind, Value};

/// Ein Host, der zählt, wie viele Realms er eingerichtet hat, und auf
/// Wunsch scheitert.
#[derive(Default)]
struct Counter {
    realms: Cell<i32>,
    fail: Cell<bool>,
}

static COUNT: Builtin = Builtin {
    name: "count",
    length: 0,
    constructor: false,
    behaviour: count,
};

/// Erreicht den Host über den Agent und gibt seinen Zähler zurück.
fn count<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    _: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let counter = agent.host().and_then(|host| -> Option<Rc<Counter>> {
        let host: Rc<dyn Any> = host;
        host.downcast::<Counter>().ok()
    });
    let Some(counter) = counter else {
        return Err(agent.throw_error(ErrorKind::TypeError));
    };
    Ok(agent
        .heap()
        .local(scope, Value::int32(counter.realms.get())))
}

impl Host for Counter {
    fn define_global_properties(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        realm: RealmId,
    ) -> Completion<()> {
        if self.fail.get() {
            return Err(agent.throw_error(ErrorKind::TypeError));
        }
        self.realms.set(self.realms.get().saturating_add(1));
        let global = agent.global_object(scope, realm);
        define_builtin_function(agent, scope, realm, global, &COUNT)
    }
}

/// Ein Host ohne eigene Hooks.
struct Quiet;

impl Host for Quiet {}

fn agent() -> Agent {
    Agent::with_options(Options {
        verify: true,
        ..Options::default()
    })
    .expect("Speicher")
}

fn run(agent: &mut Agent, realm: RealmId, source: &str) -> String {
    let units: Vec<u16> = source.encode_utf16().collect();
    agent.scope(
        |agent, scope| match agent.evaluate_script(scope, realm, &units) {
            Ok(value) => match agent.heap().get(value).kind() {
                Kind::Number(number) => number.to_string(),
                Kind::String(string) => {
                    String::from_utf16(&agent.heap().string_units(string)).expect("UTF-16")
                }
                kind => format!("{kind:?}"),
            },
            Err(ScriptError::Abrupt(Abrupt::Throw)) => match agent.take_exception(scope) {
                Some(Exception::Error(kind)) => format!("{kind:?}"),
                _ => "throw".to_owned(),
            },
            Err(error) => format!("{error:?}"),
        },
    )
}

#[test]
fn the_host_defines_global_properties_in_every_realm() {
    let mut agent = agent();
    agent.set_host(Rc::new(Counter::default()));
    let first = agent.create_realm().expect("Realm");
    let second = agent.create_realm().expect("Realm");
    assert_eq!(run(&mut agent, first, "count()"), "2");
    assert_eq!(run(&mut agent, second, "count()"), "2");
    assert_eq!(run(&mut agent, second, "typeof count"), "function");
    assert_eq!(
        run(&mut agent, first, "count === this.count"),
        "Boolean(true)"
    );
}

#[test]
fn a_failing_hook_leaves_no_realm_behind() {
    let mut agent = agent();
    let counter = Rc::new(Counter::default());
    agent.set_host(Rc::clone(&counter) as Rc<dyn Host>);
    let first = agent.create_realm().expect("Realm");
    counter.fail.set(true);
    assert_eq!(agent.create_realm(), Err(Abrupt::Throw));
    agent.scope(|agent, scope| {
        assert!(matches!(
            agent.take_exception(scope),
            Some(Exception::Error(ErrorKind::TypeError))
        ));
    });
    counter.fail.set(false);
    let second = agent.create_realm().expect("Realm");
    assert_eq!(Some(second.index()), first.index().checked_add(1));
    assert_eq!(run(&mut agent, second, "count()"), "2");
    agent.heap_mut().collect();
    agent.heap().verify().expect("gültiger Heap");
}

#[test]
fn without_hooks_the_global_object_stays_as_it_is() {
    for host in [None, Some(Rc::new(Quiet))] {
        let mut agent = agent();
        let installed = host.is_some();
        if let Some(host) = host {
            agent.set_host(host);
        }
        assert_eq!(agent.host().is_some(), installed);
        let realm = agent.create_realm().expect("Realm");
        assert_eq!(run(&mut agent, realm, "typeof count"), "undefined");
    }
}

/// Ein Host, der festhält, wie HostPromiseRejectionTracker gerufen wird.
#[derive(Default)]
struct Tracker {
    operations: RefCell<Vec<RejectionOperation>>,
}

impl Host for Tracker {
    fn promise_rejection_tracker(
        &self,
        _: &mut Agent,
        _: &Scope,
        _: Local<'_>,
        operation: RejectionOperation,
    ) {
        self.operations.borrow_mut().push(operation);
    }
}

#[test]
fn the_rejection_tracker_hears_unhandled_rejections_and_late_handlers() {
    let mut agent = agent();
    let tracker = Rc::new(Tracker::default());
    agent.set_host(Rc::clone(&tracker) as Rc<dyn Host>);
    let realm = agent.create_realm().expect("Realm");
    let source = "var p = Promise.reject(1);
        p.then(undefined, function () {});
        var q = new Promise(function (resolve, reject) { reject(2); });
        q.catch(function () {});
        var r = Promise.reject(3);
        r.then();
        r.then();
        Promise.resolve(4);
        new Promise(function (resolve, reject) { reject(5); reject(6); });
        var later;
        var s = new Promise(function (resolve, reject) { later = reject; });
        s.then(undefined, function () {});
        later(7);
        'ok'";
    assert_eq!(run(&mut agent, realm, source), "ok");
    use RejectionOperation::{Handle, Reject};
    let expected = [Reject, Handle, Reject, Handle, Reject, Handle, Reject];
    assert_eq!(*tracker.operations.borrow(), expected);
    // In den Jobs werden die beiden Promises aus `r.then()` abgelehnt,
    // und niemand behandelt sie; die übrigen aus `then` und `catch` werden
    // erfüllt.
    assert_eq!(agent.run_jobs(), Ok(()));
    assert_eq!(
        *tracker.operations.borrow(),
        [
            Reject, Handle, Reject, Handle, Reject, Handle, Reject, Reject, Reject
        ]
    );
}

#[test]
fn a_host_can_mark_a_promise_as_handled() {
    let mut agent = agent();
    let tracker = Rc::new(Tracker::default());
    agent.set_host(Rc::clone(&tracker) as Rc<dyn Host>);
    let realm = agent.create_realm().expect("Realm");
    assert_eq!(
        run(
            &mut agent,
            realm,
            "var p = Promise.reject(1); var q = new Promise(() => {}); 'ok'"
        ),
        "ok"
    );
    use RejectionOperation::{Handle, Reject};
    agent.scope(|agent, scope| {
        for (name, handled) in [("p", false), ("q", false), ("p", true)] {
            let promise = agent
                .evaluate_script(scope, realm, &name.encode_utf16().collect::<Vec<u16>>())
                .expect("Promise");
            assert_eq!(agent.promise_is_handled(promise), Some(handled));
            agent.mark_promise_handled(scope, promise);
            assert_eq!(agent.promise_is_handled(promise), Some(true));
        }
        // Kein Promise: nichts passiert.
        let number = agent.heap().local(scope, Value::int32(1));
        agent.mark_promise_handled(scope, number);
        assert_eq!(agent.promise_is_handled(number), None);
    });
    // Nur das abgelehnte `p` meldet „handle“, und nur beim ersten Mal.
    assert_eq!(*tracker.operations.borrow(), [Reject, Handle]);
}

static DRAIN: Builtin = Builtin {
    name: "drain",
    length: 0,
    constructor: false,
    behaviour: drain,
};

/// Ruft Agent::run_jobs aus JavaScript und meldet, ob danach noch Jobs
/// warten.
fn drain<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    _: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    agent.run_jobs()?;
    let pending = agent.has_pending_jobs();
    Ok(agent.heap().local(scope, Value::boolean(pending)))
}

#[test]
fn jobs_never_run_inside_a_script() {
    let mut agent = agent();
    let realm = agent.create_realm().expect("Realm");
    agent.scope(|agent, scope| {
        let global = agent.global_object(scope, realm);
        define_builtin_function(agent, scope, realm, global, &DRAIN).expect("Funktion");
    });
    let source = "var log = '';
        Promise.resolve().then(function () { log += 'job,'; });
        var pending = drain();
        log += 'script,' + pending;";
    assert_eq!(run(&mut agent, realm, source), "script,true");
    assert!(agent.has_pending_jobs());
    assert_eq!(agent.run_jobs(), Ok(()));
    assert!(!agent.has_pending_jobs());
    assert_eq!(run(&mut agent, realm, "log"), "script,truejob,");
}

/// Ein Host mit `later(f)`: stellt `f` als Job des Hosts in die
/// Warteschlange und ruft es, wenn er läuft.
struct Later;

static LATER: Builtin = Builtin {
    name: "later",
    length: 1,
    constructor: false,
    behaviour: later,
};

fn later<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let callback = call.argument(agent, scope, 0);
    agent.enqueue_host_job(scope, call.realm, callback)?;
    Ok(agent.heap().local(scope, Value::UNDEFINED))
}

impl Host for Later {
    fn define_global_properties(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        realm: RealmId,
    ) -> Completion<()> {
        let global = agent.global_object(scope, realm);
        define_builtin_function(agent, scope, realm, global, &LATER)?;
        Ok(())
    }

    fn run_job(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        _: RealmId,
        value: Local<'_>,
    ) -> Completion<()> {
        let undefined = agent.heap().local(scope, Value::UNDEFINED);
        crate::operations::call(agent, scope, value, undefined, &[])?;
        Ok(())
    }
}

#[test]
fn host_jobs_share_the_queue_with_promise_jobs() {
    let mut agent = agent();
    agent.set_host(Rc::new(Later));
    let realm = agent.create_realm().expect("Realm");
    let source = "var log = [];
        Promise.resolve().then(function () { log.push('p1'); later(function () { log.push('h3'); }); });
        later(function () { log.push('h1'); Promise.resolve().then(function () { log.push('p3'); }); });
        Promise.resolve().then(function () { log.push('p2'); });
        later(function () { log.push('h2'); throw 'aus h2'; });
        later(function () { log.push('h4'); });
        'ok'";
    assert_eq!(run(&mut agent, realm, source), "ok");
    // Ein Job, der wirft, hält die Warteschlange an; die übrigen warten.
    assert_eq!(agent.run_jobs(), Err(Abrupt::Throw));
    let thrown = agent.scope(|agent, scope| match agent.take_exception(scope) {
        Some(crate::agent::Exception::Value(value)) => {
            crate::platform::idl::string_units(agent, value)
        }
        _ => Vec::new(),
    });
    assert_eq!(String::from_utf16_lossy(&thrown), "aus h2");
    assert!(agent.has_pending_jobs());
    assert_eq!(agent.run_jobs(), Ok(()));
    assert_eq!(run(&mut agent, realm, "log.join()"), "p1,h1,p2,h2,h4,h3,p3");
    // Werte in wartenden Jobs überleben eine Sammlung.
    run(
        &mut agent,
        realm,
        "later(function () { log.push('nach gc'); })",
    );
    agent.heap_mut().collect();
    assert_eq!(agent.run_jobs(), Ok(()));
    assert_eq!(run(&mut agent, realm, "log[log.length - 1]"), "nach gc");
}
