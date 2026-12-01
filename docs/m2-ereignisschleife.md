# M2: Realm mit `Window` und Ereignisschleife (Schritt 17b)

Eine Seite in `mb-web` kann ihre Skripte ausführen. Sie hat dann einen
eigenen Agent von `mb-js` mit einem Realm, dessen globales Objekt `Window`
ist, und eine Ereignisschleife nach HTML (Abschnitt 8.1.7) mit Tasks,
Microtask-Checkpoints und Zeitgebern. Der Code steht in
`crates/mb-web/src/script.rs` und `script/`, das Binding von `Window` in
`crates/mb-web/src/bindings/window.rs`.

## Benutzung

```rust
let mut page = Page::load_with_scripts(url, fetch, PAGE_BYTES, Scripting::default())?;
// Tasks, die jetzt anstehen; danach, wann wieder etwas ansteht.
let next: Option<f64> = page.run_tasks();
// Oder bis nichts mehr ansteht oder das Nächste nach 5 s käme.
page.run_until_idle(5_000.0);
let (reports, dropped) = page.script_reports();
```

- `Page::load` und `Page::load_within` bleiben ohne Skripte. Das Programm
  schaltet Skripte erst mit Schritt 17c ein.
- Mit Skripten liest der HTML-Parser mit *scripting flag*
  (`ScriptingMode::Normal`), also ist `noscript` Rohtext, und
  `@media (scripting)` trifft zu (`Device::scripting` in `mb-style`), was
  `noscript` im Stylesheet des Browsers verbirgt. Danach laufen die
  eingebetteten klassischen Skripte in Baumreihenfolge, jedes mit einem
  Microtask-Checkpoint danach. Bis der Parser an jedem `script` anhält
  (17c), sehen sie das ganze Dokument; das DOM kommt mit 17d.
- Ausgeführt wird ein HTML-`script` ohne `src` und ohne `nomodule`, dessen
  `type` und `language` es klassisch machen (*prepare the script element*,
  Schritte 7 bis 12). Module, Importmaps und externe Skripte fehlen noch.
- Hat eine Seite kein solches Skript, entsteht kein Agent. Das merkt kein
  Skript, denn keins läuft.

## Reihenfolge

- Eine Warteschlange für alle Tasks. HTML überlässt die Wahl zwischen den
  Taskquellen dem Browser; hier läuft die älteste Task zuerst.
- `run_tasks` stellt zuerst die abgelaufenen Zeitgeber in die
  Warteschlange, nach ihrer Zeit und bei gleicher Zeit in der Reihenfolge,
  in der sie gestellt wurden. Dann laufen die Tasks, die bis dahin
  warteten. Was dabei dazukommt, wartet auf den nächsten Aufruf, damit eine
  Seite den Aufrufer nicht festhält.
- Nach jedem Skript und jeder Task kommt ein Microtask-Checkpoint. Promise-
  Jobs und `queueMicrotask` stehen in derselben Warteschlange des Agents:
  `Agent::enqueue_host_job` stellt einen Wert dorthin, und der Host führt
  ihn mit `Host::run_job` aus. Bleiben Jobs übrig, weil die Quote
  verbraucht war, gibt `run_tasks` ihnen eine eigene Task.
- Zeitgeber folgen den *timer initialization steps*: negative Zeiten
  zählen als 0, ab einer Verschachtelung über 5 wartet ein Zeitgeber
  mindestens 4 ms, auch wenn eine Mikroaufgabe aus seiner Task ihn stellt,
  `setInterval` läuft nach dem Checkpoint seiner Task mit derselben
  Nummer wieder an (*clean up after running a callback*), und
  `clearTimeout` und `clearInterval` nehmen aus derselben Liste. Ein Zeitgeber mit Text statt Funktion läuft als
  klassisches Skript.

## Uhr

`Clock::System` ist die Uhr des Systems: Ein Zeitgeber läuft ab, wenn seine
Zeit vergangen ist, und `run_until_idle` wartet so lange. `Clock::Virtual`
steht, solange Tasks laufen, und springt in `run_until_idle` erst dann zum
nächsten Zeitgeber, wenn nichts anderes mehr wartet. `Date.now` und die
Zeitgeber von `Atomics.waitAsync` folgen ihr (`Host::current_time`,
`Host::monotonic_now`). So ist jeder Lauf gleich und dauert nicht länger
als die Arbeit selbst; Tests und Läufer nehmen diese Uhr. Eine Task, die
ihre Quote verbraucht, kostet auf ihr 1 ms, wie sie auf der Uhr des
Systems Zeit kostet; so endet `run_until_idle` auch bei endlosen
Mikroaufgaben an seiner Grenze. Mit endloser Arbeit, etwa einem Intervall,
endet `run_until_idle` erst dort.

## Grenzen

| Grenze | Wert | Was passiert |
| --- | --- | --- |
| `Scripting::task_steps` | `TASK_STEPS` = 50 Mio. Arbeitsschritte | Das Skript oder die Task bricht ab, mit dem Checkpoint danach in derselben Quote; die Seite läuft weiter. |
| `Scripting::heap_bytes` | `HEAP_BYTES` = 256 MiB | Die Seite verwirft ihre Tasks und Zeitgeber und führt keine Skripte mehr aus. |
| `MAX_TIMERS` | 65.536 | `setTimeout` und `setInterval` werfen einen RangeError. |
| `MAX_REPORTS` | 1.024 | Weitere Berichte werden nur gezählt. |

Ein Bericht über einen Wert ruft ToString mit einer eigenen kleinen Quote
auf; wirft das oder ist sie verbraucht, steht „Ausnahme ohne Text“ im
Bericht. Ist der Heap dabei voll, hält die Seite an wie sonst auch. Eine
Meldung hat höchstens 4.096 Codeeinheiten, danach steht „…“. Sind
`MAX_REPORTS` Berichte da, ruft der Host für weitere kein ToString mehr
auf.

## Berichte

Was die Ereignisse `error` und `unhandledrejection` am globalen Objekt
melden würden, kommt bis Schritt 17d, der `EventTarget` bringt, in die
Berichte der Seite (`ScriptReport`):

- `Exception`: eine Ausnahme, die kein Skript fing, auch aus einer
  Mikroaufgabe oder einem Zeitgeber, ein früher Fehler
  („SyntaxError bei Codeeinheit N“) und ein Wert aus `reportError`.
- `UnhandledRejection`: Abgelehnte Promises ohne Handler sammelt der Host
  (`Host::promise_rejection_tracker`). Nach dem Checkpoint kommt eine Task,
  die sie meldet, wenn sie bis dahin keinen Handler bekamen (*notify about
  rejected promises*).
- `Exhausted`, `OutOfMemory` und `Unsupported` für die Grenzen oben und für
  Code, den mb-js noch nicht übersetzen kann.

## `Window`

`Window` ist ein Plattformobjekt mit [Global] aus der Laufzeit von 17a
([m2-bindings-laufzeit.md](m2-bindings-laufzeit.md)). Bisher hat es
`window` mit [LegacyUnforgeable], `self` mit [Replaceable] und aus
`WindowOrWorkerGlobalScope` `reportError`, `setTimeout`, `clearTimeout`,
`setInterval`, `clearInterval` und `queueMicrotask`. Ohne Navigation und
Frames ist WindowProxy nicht vom `Window` zu unterscheiden. Dazu sieht der
Realm DOMException. `EventTarget` als Elternschnittstelle und `document`
kommen mit 17d.

## Was noch fehlt

- Der fortsetzbare Parser und `script`-Elemente, die beim Einfügen laufen,
  externe Skripte, `defer`, `async` und Module (17c)
- Das DOM, `EventTarget` und die Ereignisse `error`, `unhandledrejection`
  und `rejectionhandled` (17d)
- `requestAnimationFrame`, `performance.now` und das Darstellen zwischen
  den Tasks
- Das Programm mit Skripten (17c). Vorher muss `SharedArrayBuffer` aus dem
  globalen Objekt verschwinden, solange die Seite nicht *cross-origin
  isolated* ist, wie in den Browsern; bisher sieht der Realm ihn, und
  `Atomics.waitAsync` folgt der Uhr der Seite.

## Prüfung

- `cargo test -p mb-web script` prüft mit der virtuellen Uhr: Reihenfolge
  der Skripte und welche laufen, Mikroaufgaben nach jedem Skript und jeder
  Task, Zeitgeber nach Zeit und Reihenfolge, die Grenze von 4 ms, Intervalle,
  `clearTimeout` auf wartende Tasks, Argumente und `this`, Text als
  Zeitgeber, `queueMicrotask` mit Promise-Jobs, Fehler in Skripten,
  Mikroaufgaben und Zeitgebern, `reportError`, abgelehnte Promises mit und
  ohne späteren Handler, verbrauchte Quoten, den vollen Heap, die
  Eigenschaften von `window` und `self`, Zeitgeber über Sammlungen des
  Garbage Collectors, `MAX_TIMERS`, `Atomics.waitAsync` mit der virtuellen
  Uhr, Mikroaufgaben nach einer verbrauchten Quote, endlose Mikroaufgaben,
  den vollen Heap beim Melden und `@media (scripting)`.
- `cargo test -p mb-js host` prüft die Host-Jobs in der Warteschlange der
  Promise-Jobs.
