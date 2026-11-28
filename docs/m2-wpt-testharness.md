# M2: Tests mit testharness.js in der Shell (Schritte 14a und 14b)

`tools/testrunner/src/testharness.rs` führt Tests der WPT mit
testharness.js in einer JavaScript-Shell aus, ohne DOM. Das ist der erste
Teil des WPT-Läufers für M2 aus
[Architektur, Abschnitt 10](architektur.md#10-kompatibilität-messen) und
Schritt 14a aus [12.2](architektur.md#122-nächste-schritte). Schritt 14b
lässt ihn nachts über alle Dateien `*.any.js` der WPT laufen (siehe
[Nächtlicher Lauf](#nächtlicher-lauf-schritt-14b)). Der Läufer im
Dokument folgt, wenn es die Ereignisschleife und Skripte im Dokument in
`mb-web` gibt.

## Aufruf

```sh
cargo run --locked -p testdata
cargo test --locked -p testrunner testharness
cargo run --locked --release -p testrunner -- --testharness [--wpt VERZEICHNIS] [--erwartet DATEI] [MUSTER …]
```

Der Test `selected_files_match_the_expectations` vergleicht alle
ausgewählten Dateien mit `tools/testrunner/testharness-erwartet.txt`; er
läuft in der CI mit `cargo test --workspace` auf allen drei Systemen. Das
Programm gibt jede Datei aus, deren Harness nicht OK ist, und jeden
Untertest, der nicht besteht, mit Meldung; mit `--erwartet` schreibt es
die erwarteten Ergebnisse in eine Datei.

## Auswahl

Die WPT sehen eine Shell nur für Dateien `*.any.js` vor, deren Zeile
`// META: global=` den Namen `jsshell` enthält. Beim festen Commit der WPT
sind das 78 von 1.783 Dateien `*.any.js`, alle unter `wasm/`. Sie laufen
alle (Bereich `wasm/jsapi/`) und scheitern, bis es WebAssembly gibt
(M7).

Damit der Läufer schon jetzt JavaScript prüft, nimmt er zusätzlich alle 9
Dateien `*.any.js` unter `js/builtins/weakrefs/` als eigene Variante in der
Shell, obwohl die WPT sie nur für `window` und `dedicatedworker` vorsehen.
Sie brauchen nur testharness.js, `/common/gc.js` und
`resources/maybe-garbage-collect.js`. Die Bereiche stehen in `AREAS`.
`tools/testdata` holt dafür `/resources/testharness.js`, `/common/gc.js`,
`/wasm/jsapi/` und `/js/builtins/weakrefs/`.

## Ablauf je Datei

Jede Datei bekommt einen neuen Agent mit 64 MiB Heap und 50 Millionen
Arbeitsschritten, mit `timeout=long` dem Sechsfachen. Die Skripte folgen
dem Wrapper der WPT für klassische Worker (`ClassicWorkerHandler` in
`tools/serve/serve.py`):

1. `self.GLOBAL` mit `isWindow`, `isWorker` und `isShadowRealm`, alle
   *false*,
2. `/resources/testharness.js`,
3. `report.js` an Stelle von `/resources/testharnessreport.js`: Es meldet
   jeden Untertest mit `add_result_callback` und am Ende alle mit dem
   Status der Harness mit `add_completion_callback` an `mbWpt`,
4. die Zeilen `script=` und `title=` aus den `META`-Zeilen in ihrer
   Reihenfolge, `title=` als `self.META_TITLE = "…";`,
5. die Testdatei und
6. `done();`.

Weil es weder `document` noch einen `WorkerGlobalScope` gibt und
`GLOBAL.isShadowRealm()` *false* ergibt, wählt testharness.js seine
`ShellTestEnvironment`. Zwischen den Skripten laufen keine Microtasks.
Wirft eines, laufen die übrigen nicht, wie bei `importScripts`; ein früher
Fehler wird dabei zu einem SyntaxError, ein fehlendes Skript zu einem
Ereignis ohne Wert.

Die `META`-Zeilen liest `meta.rs` wie `tools/manifest/sourcefile.py` der
WPT: Zeilen `// META: name=wert` am Anfang, mit beliebigem Leerraum nach
`//` und `META:`; die erste andere Zeile beendet sie. Es gilt die erste
Zeile mit `global=`; `worker` steht für die drei Arten von Workern,
`shadowrealm` für die sechs `shadowrealm-in-…`, unbekannte Namen für
nichts. `variant=` wird gelesen, aber noch nicht ausgeführt; keine der
ausgewählten Dateien hat eine.

## Host

`host.rs` legt auf dem globalen Objekt an:

- `self`, das globale Objekt selbst,
- `setTimeout(handler, timeout, ...arguments)` und `clearTimeout(id)` nach
  den „timer initialization steps“ von HTML für eine Funktion als Handler.
  `timeout` wird wie der WebIDL-Typ `long` umgewandelt, negative Werte
  zählen als 0. Eine Zeichenkette als Handler wirft einen TypeError.
- `gc()`, eine volle Sammlung, wie in den Shells von V8 und SpiderMonkey.
  `/common/gc.js` nimmt sie, wenn es kein `TestUtils.gc()` gibt.
- `addEventListener(type, callback)` nur für `error` und
  `unhandledrejection`. testharness.js hört darauf und setzt dann den
  Status der Harness auf ERROR, außer bei `allow_uncaught_exception`.
- `mbWpt` mit `result`, `last` und `complete` für `report.js`.

Eine Ausnahme, die kein Skript fängt, kommt wie bei „report an exception“
in HTML als Ereignis `error` mit `message`, `error`, `filename` (leer),
`lineno` und `colno` (0) an. Ein Fehler der Engine wird dafür zum
Fehlerobjekt seines Konstruktors. Abgelehnte Promises ohne Handler merkt
sich `HostPromiseRejectionTracker`; nach den Microtasks gehen sie, wenn
sie noch keinen Handler bekamen, als Ereignis `unhandledrejection` mit
`promise` und `reason` an die Listener. Wirft ein Listener, merkt sich der
Läufer das nur, damit keine Schleife entsteht.

## Ereignisschleife und Zeit

Nach dem Laden laufen die Microtasks, bis keine mehr warten, dann die
Ereignisse `unhandledrejection`, dann der Zeitgeber, der als nächster
abläuft (bei gleicher Zeit der ältere), und so fort. Die Uhr ist
virtuell: Sie steht, solange JavaScript läuft, und springt zum nächsten
Zeitgeber. `Date.now()` folgt ihr. So ist jeder Lauf gleich, und Warten
kostet keine Zeit. Verschachtelte Zeitgeber werden nicht auf 4 ms
angehoben.

## Ende eines Laufs

Ein Lauf endet, wenn `report.js` das Ende meldet. Wird die Harness nicht
von selbst fertig, weil nichts mehr wartet, der nächste Zeitgeber hinter
der Zeitgrenze von 10 s (mit `timeout=long` 60 s) läge oder die
Arbeitsschritte erschöpft sind, ruft der Läufer `timeout()` aus
testharness.js, wie ein Läufer der WPT bei seiner äußeren Zeitgrenze. In
der Shell hat testharness.js keine eigene Zeitgrenze, und genau dann setzt
`timeout()` den Status der Harness auf TIMEOUT, wenn er noch keinen hat,
und schließt ab; offene Tests werden TIMEOUT mit „Test timed out“. Dafür
gibt es ein Zehntel der Arbeitsschritte neu und noch einmal die
Zeitgrenze. Die Meldung der Harness nennt dann den Grund, etwa
„Zeitgrenze von 10 s erreicht“.

Kommt auch so kein Ende, gilt TIMEOUT mit den bis dahin gemeldeten
Untertests; warf vorher etwas, ERROR mit dieser Meldung. Kein Speicher,
nicht unterstützter Code und eine Ausnahme an unerwarteter Stelle ergeben
ERROR.

## Erwartete Ergebnisse

`testharness-erwartet.txt` hat je Datei eine Zeile `pfad<TAB>STATUS`, wenn
die Harness nicht OK ist, und je Untertest, der nicht besteht,
`pfad<TAB>STATUS<TAB>name`; im Namen stehen `\`, Tabulator und
Zeilenwechsel als `\\`, `\t`, `\n` und `\r`. Meldungen gehören nicht dazu,
damit die Datei auf allen Systemen gleich bleibt. Der Kopf zählt Dateien,
Harness OK und bestandene Untertests. Weicht ein Lauf ab, schreibt der
Test die neue Fassung nach `target/testrunner/testharness-erwartet.txt`
und nennt jede Zeile als Rückschritt oder unerwarteten Erfolg.

## Nächtlicher Lauf (Schritt 14b)

`.github/workflows/wpt.yml` führt jede Nacht um 4:30 UTC, von Hand und für
Pull Requests, die `crates/mb-js/`, `tools/testrunner/`, `tools/testdata/`
oder den Workflow ändern, alle Dateien `*.any.js` der WPT in der Shell aus,
jede als eigene Variante wie `js/builtins/weakrefs/`, gleich, was ihre
Zeile `global=` sagt. Ablauf, Grenzen und Ende je Datei sind dieselben wie
oben. Auswahl, Abhängigkeiten und Zählung stehen in
`testharness/collection.rs`.

```sh
cargo run --locked -p testdata
git -C target/testdata/wpt sparse-checkout add '*.any.js'
cargo run --locked --release -p testrunner -- --testharness --abhaengigkeiten > target/wpt-skripte.txt
git -C target/testdata/wpt sparse-checkout add --stdin < target/wpt-skripte.txt
cargo run --locked --release -p testrunner -- --testharness --alle [--pruefen] [--bericht DATEI] [--erwartet DATEI] [MUSTER …]
```

### Dateien holen

`tools/testdata` holt die WPT als Klon ohne Dateiinhalte, mit
`sparse-checkout` ohne Kegelmodus und nur mit dem Teil für jeden Pull
Request. Der Lauf holt erst alle Dateien `*.any.js` und dann die Skripte
aus ihren Zeilen `script=`: `--abhaengigkeiten` löst sie auf wie der Lauf
und schreibt sie als Muster für `git sparse-checkout add --stdin`, je Pfad
eine Zeile mit `/` am Anfang und `\` vor `*`, `?`, `[`, `\`, `!` und `#`.
Beim festen Commit sind das 1.783 Dateien und 203 Skripte; die Skripte zu
holen dauert etwa 3 s.

Wie der Server der WPT (`rewrites` in `tools/serve/serve.py`) liest der
Läufer `/resources/WebIDLParser.js` aus
`/resources/webidl2/lib/webidl2.js`. 67 Dateien laden es; ohne die
Umschreibung fehlte es ihnen.

### Zeitgeber von `Atomics.waitAsync`

mb-js rechnet diese Zeitgeber mit der Uhr, die der Host mit
`Host::monotonic_now` gibt; als Vorgabe ist das die monotone Uhr des
Systems. Der Host des Läufers gibt dort die virtuelle Uhr, ab dem Beginn
des Laufs gezählt. So laufen sie wie die Zeitgeber von `setTimeout`: Die
Ereignisschleife springt zum nächsten Zeitgeber beider Arten, bei gleicher
Zeit zuerst zu dem von `waitAsync`, auf ganze Millisekunden aufgerundet,
und danach erfüllt `run_jobs` sein Promise. Gewartet wird nicht, und die
Ordnung hängt nicht davon ab, wie lange JavaScript läuft. Hinter der
Zeitgrenze endet der Lauf wie bei einem Zeitgeber von `setTimeout` dort.
Ohne das endete
`html/webappapis/scripting/processing-model-2/integration-with-the-javascript-agent-formalism/atomics-wait-async.https.any.js`
mit TIMEOUT. `Atomics.wait` schläft dagegen wirklich und nimmt immer die
Uhr des Systems.

### Ergebnisse

Das Programm gibt eine Tabelle je Bereich aus, dem obersten Verzeichnis,
mit Dateien, Harness OK, bestandenen und allen Untertests und dem Anteil;
`--bericht` hängt sie an eine Datei an, in GitHub Actions an
`$GITHUB_STEP_SUMMARY`. Mit Mustern kommen wie ohne `--alle` die Meldungen
dazu.

`tools/testrunner/testharness-alle-erwartet.txt` hält die Ergebnisse fest:
im Kopf `# bereich<TAB>dateien<TAB>ok<TAB>bestanden<TAB>untertests` je
Bereich und dann je Datei `pfad<TAB>STATUS<TAB>bestanden<TAB>untertests`,
ohne die Namen der Untertests, damit die Datei klein bleibt (gut 100 KB).
Mit `--pruefen` scheitert der Lauf bei jeder Abweichung, schreibt die neue
Fassung nach `target/testrunner/testharness-alle-erwartet.txt` und nennt
jede Datei als Rückschritt (weniger bestanden oder Harness nicht mehr OK),
unerwarteten Erfolg (mehr bestanden oder Harness jetzt OK), verändert
(etwa nur die Zahl der Untertests), neu oder fehlt. `--pruefen` gilt nur
ohne Muster. Weil der Lauf in GitHub Actions keine Dateien ablegt (keine
fremden Actions), entsteht die neue Fassung lokal mit
`--erwartet tools/testrunner/testharness-alle-erwartet.txt`, im
Release-Build.

Die Zeitreihe je Bereich sind die Tabellen in den Zusammenfassungen der
Läufe und, über längere Zeit, die Geschichte der Datei in git: Jede
Änderung der Ergebnisse muss sie ändern. Weil der Lauf auch für Pull
Requests läuft, die die Engine ändern, geschieht das im selben Pull
Request.

In Release laufen alle Dateien in etwa 17 s auf vier Kernen; zwei Läufe
ergeben dieselbe Datei.

### Stand des Laufs am 28.11.2026

1.783 Dateien in 77 Bereichen, Harness OK in 1.194, bestanden 110 von
11.964 Untertests (0,9 %). Die meisten bestandenen Untertests haben
`workers` (51 von 192), `streams` (22 von 1.077) und `html` (10 von 679).

Bei 589 Dateien ist die Harness nicht OK:

- 493 ReferenceError, die meisten unter `webnn/` (180), `websockets/`
  (75), `WebCryptoAPI/` (71) und `fetch/` (36). In Stichproben fehlten
  Web-APIs wie `navigator.ml`, `WebSocket` oder `Response`; welcher Name
  fehlt, sagt die Meldung nicht (siehe Befunde).
- 65 TypeError und 2 abgelehnte Promises ohne Handler.
- 9 SyntaxError: 4 Dateien sind nur für Worker mit Modulen gedacht
  (`global=…-module`) und laufen hier als Script, 3 unter
  `wasm/jsapi/esm-integration/` brauchen `import.source(…)` (siehe unten),
  2 die Ersetzungen des Servers wie `{{ports[http][1]}}`.
- 17 TIMEOUT und 3 weitere Fehler beim Aufräumen von Tests.

## Stand am 28.11.2026

87 Dateien, Harness OK in 76, bestanden 1 von 720 Untertests
(`AbstractModuleSource is not a global` aus
`wasm/jsapi/module/moduleSource.tentative.any.js`). In Release laufen alle
in unter einer Sekunde, in Debug mit den übrigen Tests des Läufers in
etwa 13 s, beides auf einer Maschine mit vier Kernen.

- `wasm/jsapi/`: 78 Dateien, 703 Untertests. Ohne `WebAssembly` werfen 8
  Dateien schon beim Laden einen ReferenceError, 3 unter `esm-integration/`
  scheitern mit einem SyntaxError an `import.source(…)` aus dem Vorschlag
  für Source-Phase-Imports, den mb-js nicht kennt.
- `js/builtins/weakrefs/`: 9 Dateien, Harness überall OK, 0 von 17
  Untertests. 16 brauchen `FinalizationRegistry.prototype.cleanupSome`, das
  nicht in ECMA-262 steht, sondern in einem eigenen Vorschlag. Einer
  wartet auf 1.000 Aufräum-Callbacks, die nicht kommen (siehe Befunde).

Gebraucht werden höchstens knapp 200.000 Arbeitsschritte je Datei
(gemessen: mit 150.000 weicht eine Datei ab, mit 200.000 keine); die 50
Millionen sind für schwerere Dateien gedacht und kosten in Release etwa
eine Sekunde, wenn eine Datei sie ganz braucht.

## Befunde

- **Fehler der Engine haben keine Meldung.** Ein TypeError aus `null.x`
  kommt als Fehlerobjekt ohne `message` an; testharness.js meldet dann
  eine leere Meldung oder nur den Namen. Das betrifft die Meldungen, nicht
  die Status.
- **Register halten Objekte am Leben.** In
  `finalizationregistry-cleanupCallback-gets-a-microtask` legt eine
  `async`-Funktion in einem Block ein Objekt an, registriert es und setzt
  die Variable auf *null*; nach `gc()` wird es nicht gesammelt, auch nicht
  in einer gewöhnlichen Funktion, solange ihr Rahmen läuft. Ein Register
  mit dem Zwischenwert hält es. Die Spezifikation erlaubt das, der Test
  erwartet aber, dass es gesammelt wird. Ist der Rahmen beendet, läuft das
  Aufräumen (Test
  `gc_runs_the_cleanup_of_finalization_registries`).

## Grenzen

- Kein `queueMicrotask`, kein `console`, kein `removeEventListener`, keine
  Zeichenketten als Handler für `setTimeout`, kein `setInterval`.
- Das Ereignis `error` kennt Datei und Lage nicht.
- `variant=` läuft noch nicht; jede Datei läuft einmal.
- Für jeden Pull Request nur die beiden Bereiche aus `AREAS`; alle
  übrigen Dateien `*.any.js` laufen im nächtlichen Lauf.
- Jede Datei läuft als klassisches Script, auch wenn sie nur für Module
  gedacht ist.
- Keine Ersetzungen des Servers: Dateien und Skripte mit `{{…}}`, etwa
  die 35 Dateien `*.sub.any.js`, laufen so, wie sie im Repository stehen.
- Der Lauf holt nur Skripte aus Zeilen `script=`; anderes lädt der Läufer
  nicht.

## Anschluss

Der Läufer im Dokument, sobald `mb-web` Skripte ausführt. Für die Shell
wären danach `variant=`, Dateien für Module als Modul und die Ersetzungen
des Servers die nächsten Schritte.
