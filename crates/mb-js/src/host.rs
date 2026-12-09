//! Der Host (Abschnitt 4.2): die Umgebung, in der die Engine läuft, später
//! der Browser, in den Tests der Läufer für Test262.
//!
//! Die Hooks aus Anhang D.1 werden Methoden des Traits [`Host`], sobald die
//! Engine die Teile hat, die sie aufrufen. Bisher gibt es die Schritte aus
//! InitializeHostDefinedRealm (Abschnitt 9.3.1), in denen der Host das
//! globale Objekt anlegen kann und ihm eigene Eigenschaften gibt,
//! HostPromiseRejectionTracker (Abschnitt 27.5.1.9) und für Module
//! HostLoadImportedModule und HostGetSupportedImportAttributes (Abschnitte
//! 16.2.1.10 und 16.2.1.12.1) sowie HostGetImportMetaProperties und
//! HostFinalizeImportMeta (Abschnitte 13.3.12.1.1 und 13.3.12.1.2). Dazu
//! kommt, was die Spezifikation für `Date` der Umgebung überlässt: die
//! aktuelle Zeit und die Zeitzone (SystemTimeZoneIdentifier, Abschnitt
//! 21.4.1.24), und die Uhr für die Zeitgeber von `Atomics.waitAsync`. Ohne
//! Host gelten dieselben Vorgaben wie für einen Host, der sie nicht ändert.
//!
//! HostEnqueuePromiseJob (Abschnitt 9.5.5) ist kein Hook: Jobs halten Werte
//! des Heaps, darum führt der Agent ihre Warteschlange, und der Host
//! bestimmt nur, wann sie läuft ([`Agent::run_jobs`]), in Test262 nach
//! jedem Script, im Browser an den Stellen für Microtasks.
//! HostMakeJobCallback und HostCallJobCallback (Abschnitte 9.5.2 und 9.5.3)
//! sind die Vorgaben, die die Spezifikation für Hosts außer Browsern
//! verlangt; ein Browser braucht dort später den Hook für das *incumbent
//! settings object*.
//!
//! Eingebaute Funktionen des Hosts erreichen ihren Host über
//! [`Agent::host`]; wer Zustand braucht, wandelt das `Rc` in ein
//! `Rc<dyn Any>` und dann in seinen Typ.

#![forbid(unsafe_code)]

use std::any::Any;
use std::time::Instant;

use crate::agent::{Agent, Completion, ErrorKind};
use crate::date::{self, TimeZone};
use crate::heap::{Local, Scope};
use crate::key::PropertyKey;
use crate::module::{LoadPayload, ModuleId, ModuleRequest, Referrer};
use crate::realm::RealmId;

/// Wann HostPromiseRejectionTracker gerufen wird (Abschnitt 27.5.1.9).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RejectionOperation {
    /// *"reject"*: Ein Promise wurde ohne Handler abgelehnt.
    Reject,
    /// *"handle"*: Ein abgelehntes Promise bekam seinen ersten Handler.
    Handle,
}

/// Die Hooks, die ein Host umsetzt. Jede Methode hat eine Vorgabe, die
/// nichts tut.
pub trait Host: Any {
    /// Das globale Objekt eines neuen Realms, wenn der Host eins braucht,
    /// das kein gewöhnliches Objekt ist: „If the host requires use of an
    /// exotic object to serve as *realm*'s global object, let *global* be
    /// such an object created in a host-defined manner“
    /// (InitializeHostDefinedRealm, Abschnitt 9.3.1). Ein Browser legt hier
    /// sein `Window` an ([`crate::platform::create_global_object`]).
    ///
    /// Der Realm hat dann alle Intrinsics, aber noch kein globales Objekt.
    /// Der Hook führt kein JavaScript aus; endet er abrupt, gibt es den
    /// Realm nicht. Die Vorgabe `None` steht für ein gewöhnliches Objekt
    /// mit %Object.prototype% als Prototyp.
    fn create_global_object<'s>(
        &self,
        agent: &mut Agent,
        scope: &'s Scope,
        realm: RealmId,
    ) -> Completion<Option<Local<'s>>> {
        let _ = (agent, scope, realm);
        Ok(None)
    }

    /// [[GlobalThisValue]] eines neuen Realms, wenn es ein anderes Objekt
    /// als das globale sein soll: „If the host requires that the `this`
    /// binding in *realm*'s global scope return an object other than the
    /// global object, let *thisValue* be such an object created in a
    /// host-defined manner“ (InitializeHostDefinedRealm, Abschnitt 9.3.1).
    /// Ein Browser gibt hier den `WindowProxy` seines `Window`
    /// ([`crate::platform::create_window_proxy`]).
    ///
    /// Der Realm hat dann alle Intrinsics und sein globales Objekt
    /// `global`, aber noch keine globalen Eigenschaften. Der Hook führt kein
    /// JavaScript aus; endet er abrupt, gibt es den Realm nicht. Die Vorgabe
    /// `None` steht für das globale Objekt selbst.
    fn create_global_this_value<'s>(
        &self,
        agent: &mut Agent,
        scope: &'s Scope,
        realm: RealmId,
        global: Local<'_>,
    ) -> Completion<Option<Local<'s>>> {
        let _ = (agent, scope, realm, global);
        Ok(None)
    }

    /// Wie viele Fenster der `WindowProxy` des globalen Objekts `window`
    /// unter den Indizes 0, 1, … zeigt (HTML, Abschnitt 7.2.3, die
    /// *document-tree child navigables* seines Dokuments). Der Hook führt
    /// kein JavaScript aus. Die Vorgabe ist 0.
    fn window_proxy_length(&self, agent: &mut Agent, window: Local<'_>) -> Completion<u32> {
        let _ = (agent, window);
        Ok(0)
    }

    /// Der `WindowProxy` unter dem Index `index` des `WindowProxy` des
    /// globalen Objekts `window`, `None`, wenn es dort keins gibt. Der Hook
    /// führt kein JavaScript aus. Die Vorgabe ist `None`.
    fn window_proxy_child<'s>(
        &self,
        agent: &mut Agent,
        scope: &'s Scope,
        window: Local<'_>,
        index: u32,
    ) -> Completion<Option<Local<'s>>> {
        let _ = (agent, scope, window, index);
        Ok(None)
    }

    /// „Create any host-defined global object properties on *global*“
    /// (InitializeHostDefinedRealm, Abschnitt 9.3.1, vorletzter Schritt).
    /// Der Realm hat dann alle Intrinsics, sein globales Objekt und die
    /// Eigenschaften aus SetDefaultGlobalBindings.
    ///
    /// Der Hook führt kein JavaScript aus. Endet er abrupt, endet auch
    /// [`Agent::create_realm`] so, und den Realm gibt es nicht; nichts von
    /// ihm darf dann weiter erreichbar sein, auch nicht als geworfener Wert.
    fn define_global_properties(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        realm: RealmId,
    ) -> Completion<()> {
        let _ = (agent, scope, realm);
        Ok(())
    }

    /// Ein Job des Hosts aus [`Agent::enqueue_host_job`] läuft, mit dem
    /// Wert, den der Host dafür hinterlegt hat, und dem Realm des Jobs. Er
    /// steht in derselben Warteschlange wie die Promise-Jobs, so laufen
    /// etwa `queueMicrotask` und die Mikroaufgaben des DOM in der Ordnung,
    /// in der HTML sie in die *microtask queue* stellt. Der Hook darf
    /// JavaScript ausführen; endet er abrupt, gibt [`Agent::run_jobs`] das
    /// zurück, und die übrigen Jobs warten weiter. Die Vorgabe tut nichts.
    fn run_job(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        realm: RealmId,
        value: Local<'_>,
    ) -> Completion<()> {
        let _ = (agent, scope, realm, value);
        Ok(())
    }

    /// HostPromiseRejectionTracker (Abschnitt 27.5.1.9) für `promise`. Der
    /// Hook führt kein JavaScript aus und kann nicht scheitern; die Vorgabe
    /// tut wie die der Spezifikation nichts.
    fn promise_rejection_tracker(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        promise: Local<'_>,
        operation: RejectionOperation,
    ) {
        let _ = (agent, scope, promise, operation);
    }

    /// Die aktuelle Zeit für `Date.now` und `Date`: „the time value (UTC)
    /// identifying the current time“ (Abschnitt 21.4.2.1), Millisekunden
    /// seit dem 1. Januar 1970 UTC. Die Engine kürzt den Wert mit TimeClip
    /// (Abschnitt 21.4.1.31). Die Vorgabe liest die Uhr des Systems
    /// ([`system_time`]); ein Browser kann sie vergröbern.
    fn current_time(&self) -> f64 {
        system_time()
    }

    /// HostSystemUTCEpochNanoseconds (Vorschlag Temporal, Anker
    /// sec-hostsystemutcepochnanoseconds): die aktuelle Zeit in
    /// Nanosekunden seit dem 1. Januar 1970 UTC für `Temporal.Now`. Die
    /// Vorgabe nimmt [`Host::current_time`] in ganzen Millisekunden, damit
    /// ein Host mit eigener Uhr für `Date` und Temporal dieselbe Zeit
    /// liefert; ein Host mit genauerer Uhr gibt hier mehr Stellen, die
    /// Millisekunden sollten dann zu [`Host::current_time`] passen. Die
    /// Engine begrenzt den Wert auf nsMinInstant bis nsMaxInstant.
    fn current_time_nanoseconds(&self) -> i128 {
        milliseconds_to_nanoseconds(self.current_time())
    }

    /// Die Zeitzone der Umgebung, SystemTimeZoneIdentifier (Abschnitt
    /// 21.4.1.24). Die Vorgabe ist UTC wie für eine Implementierung, die
    /// nur UTC kennt; [`TimeZone::from_identifier`] liest auch einen festen
    /// Abstand wie *"+01:00"*.
    fn time_zone(&self) -> TimeZone {
        TimeZone::Utc
    }

    /// Die monotone Uhr für die Zeitgeber von `Atomics.waitAsync`: DoWait
    /// (Abschnitt 25.4.3.14) rechnet [[TimeoutTime]] von der aktuellen
    /// Zeit an, und der Zeitgeber läuft ab, wenn diese Uhr sie erreicht
    /// ([`Agent::next_timer`]). Die Vorgabe ist die Uhr des Systems. Ein
    /// Host mit eigener Uhr, etwa ein Läufer, dessen Uhr nur zwischen den
    /// Aufgaben springt, gibt hier dieselbe Zeit wie für `Date.now`, damit
    /// diese Zeitgeber in derselben Ordnung ablaufen wie seine eigenen.
    /// `Atomics.wait` schläft wirklich und nimmt immer die Uhr des
    /// Systems.
    fn monotonic_now(&self) -> Instant {
        Instant::now()
    }
    /// HostLoadImportedModule (Abschnitt 16.2.1.10): Der Host findet das
    /// Modul zu `request` für `referrer`, legt es bei Bedarf mit
    /// [`Agent::parse_module`] oder [`Agent::parse_json_module`] an und ruft
    /// dann, sofort oder später, [`Agent::finish_loading_imported_module`]
    /// mit `payload` und dem Modul oder einer Ausnahme. Für dieselbe Anfrage
    /// desselben `referrer` muss er stets dasselbe Modul liefern. Die
    /// Vorgabe kennt kein Modul und beendet das Laden mit einem TypeError.
    fn load_imported_module(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        referrer: Referrer,
        request: &ModuleRequest,
        payload: LoadPayload,
    ) -> Completion<()> {
        let error = agent.throw_error(ErrorKind::TypeError);
        agent.finish_loading_imported_module(scope, referrer, request, payload, Err(error))
    }

    /// Ob `key` in HostGetSupportedImportAttributes (Abschnitt 16.2.1.12.1)
    /// steht. Die Vorgabe kennt keinen Schlüssel; dann scheitert jedes
    /// `import` mit `with { … }` beim Laden mit einem SyntaxError.
    fn supports_import_attribute(&self, key: &[u16]) -> bool {
        let _ = key;
        false
    }

    /// HostGetImportMetaProperties (Abschnitt 13.3.12.1.1): die
    /// Eigenschaften, mit denen `import.meta` des Moduls beginnt. Die
    /// Vorgabe hat keine.
    fn import_meta_properties<'s>(
        &self,
        agent: &mut Agent,
        scope: &'s Scope,
        module: ModuleId,
    ) -> Completion<Vec<(PropertyKey<'s>, Local<'s>)>> {
        let _ = (agent, scope, module);
        Ok(Vec::new())
    }

    /// HostFinalizeImportMeta (Abschnitt 13.3.12.1.2) für das neue Objekt
    /// `meta` des Moduls. Die Vorgabe tut nichts.
    fn finalize_import_meta(
        &self,
        agent: &mut Agent,
        scope: &Scope,
        meta: Local<'_>,
        module: ModuleId,
    ) -> Completion<()> {
        let _ = (agent, scope, meta, module);
        Ok(())
    }
}

/// Die Uhr des Systems in Millisekunden seit dem 1. Januar 1970 UTC, auf
/// ganze Millisekunden abgerundet.
pub fn system_time() -> f64 {
    // Abgerundet, auch vor 1970; jeder Wert passt als Number, TimeClip
    // macht zu große zu NaN.
    system_time_nanoseconds().div_euclid(1_000_000) as f64
}

/// Die Uhr des Systems in Nanosekunden seit dem 1. Januar 1970 UTC.
pub fn system_time_nanoseconds() -> i128 {
    use std::time::{SystemTime, UNIX_EPOCH};
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(elapsed) => i128::try_from(elapsed.as_nanos()).unwrap_or(i128::MAX),
        Err(error) => i128::try_from(error.duration().as_nanos()).map_or(i128::MIN, |value| -value),
    }
}

/// Millisekunden, wie [`Host::current_time`] sie liefert, als
/// Nanosekunden: abgerundet auf ganze Millisekunden, NaN als 0; zu große
/// Werte werden später begrenzt.
pub fn milliseconds_to_nanoseconds(milliseconds: f64) -> i128 {
    // `as` sättigt und macht aus NaN eine 0.
    (milliseconds.floor() as i128).saturating_mul(1_000_000)
}

/// Die aktuelle Zeit in Nanosekunden für Temporal (SystemUTCEpochNanoseconds),
/// vom Host des Agenten oder aus der Uhr des Systems, begrenzt auf
/// nsMinInstant bis nsMaxInstant.
pub(crate) fn current_epoch_nanoseconds(agent: &Agent) -> i128 {
    use mb_temporal::date::NS_MAX_INSTANT;
    let nanoseconds = agent.host().map_or_else(system_time_nanoseconds, |host| {
        host.current_time_nanoseconds()
    });
    nanoseconds.clamp(-NS_MAX_INSTANT, NS_MAX_INSTANT)
}

/// Die aktuelle Zeit nach TimeClip, vom Host des Agenten oder aus der Uhr
/// des Systems.
pub(crate) fn current_time(agent: &Agent) -> f64 {
    let time = agent
        .host()
        .map_or_else(system_time, |host| host.current_time());
    date::time_clip(time)
}

/// Die Uhr des Hosts für die Zeitgeber von `Atomics.waitAsync`, ohne Host
/// die des Systems.
pub(crate) fn monotonic_now(agent: &Agent) -> Instant {
    agent
        .host()
        .map_or_else(Instant::now, |host| host.monotonic_now())
}

/// Die Zeitzone des Hosts, ohne Host UTC.
pub(crate) fn time_zone(agent: &Agent) -> TimeZone {
    agent.host().map_or(TimeZone::Utc, |host| host.time_zone())
}

#[cfg(test)]
mod tests;
