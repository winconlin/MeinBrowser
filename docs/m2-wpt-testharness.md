# M2: Tests mit testharness.js in der Shell und im Dokument (Schritte 14a, 14b und 17e)

`tools/testrunner/src/testharness.rs` führt Tests der WPT mit
testharness.js in einer JavaScript-Shell aus, ohne DOM. Das ist der erste
Teil des WPT-Läufers für M2 aus
[Architektur, Abschnitt 10](architektur.md#10-kompatibilität-messen) und
Schritt 14a aus [12.2](architektur.md#122-nächste-schritte). Schritt 14b
lässt ihn nachts über alle Dateien `*.any.js` der WPT laufen (siehe
[Nächtlicher Lauf](#nächtlicher-lauf-schritt-14b)). Seit Schritt 17e
laufen Tests auch im Dokument, in einer Seite von `mb-web` mit Skripten
(siehe [Im Dokument](#im-dokument-schritt-17e)); das ist der Teil, den die
Abnahme von M2 verlangt.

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
Am 15.12.2026, nach Schritt 21a, ist die Harness in 1.199 Dateien OK,
und es bestehen 328 von 12.465 Untertests, vorher 1.194 und 228 von
12.014: Mit den URI-Funktionen der Engine enden vier Dateien in `fetch/`
und `url-setters-stripping.any.js` mit OK statt ERROR, und die 100
Untertests von `json-module/invalid-content-type.any.js`, die ihre
Adressen mit `encodeURIComponent` bauen, bestehen.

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

## Im Dokument (Schritt 17e)

`tools/testrunner/src/testharness/document.rs` lädt jede Testdatei als
Seite von `mb-web` mit Skripten (`Page::load_with_scripts`, siehe
[m2-ereignisschleife.md](m2-ereignisschleife.md)) und der virtuellen Uhr.
testharness.js wählt dann seine `WindowTestEnvironment`, wie in einem
Browser.

```sh
cargo run --locked -p testdata
cargo test --locked -p testrunner document
cargo run --locked --release -p testrunner -- --testharness --dokument [--pruefen] [--bericht DATEI] [--erwartet DATEI] [MUSTER …]
```

Ohne Muster gibt das Programm die Tabelle je Bereich aus, mit Mustern
dazu jede Datei, deren Harness nicht OK ist, und jeden Untertest, der
nicht besteht. `--pruefen` vergleicht mit
`tools/testrunner/testharness-dokument-erwartet.txt` und schreibt bei einer
Abweichung die neue Fassung nach `target/testrunner/`; `--bericht` hängt
die Tabelle an eine Datei an. Die CI prüft so jeden Pull Request
(`ci.yml`, im Job `testharness-im-dokument` nur unter Linux, denn ohne
Schriften und mit der virtuellen Uhr ist das Ergebnis überall gleich; bis
21a war das ein Schritt des Linux-Jobs, seit 21b ist es ein eigener Job
daneben, weil `encoding/` lange dauert), und der Job `testharness-dokument`
in `wpt.yml` misst jede Nacht und schreibt die Tabelle in die
Zusammenfassung. Im Debug-Build dauerte der ganze Lauf zu lange für
`cargo test`; dort prüfen kleine Seiten den Läufer selbst, und ein Test
stellt sicher, dass die Erwartungsdatei genau die ausgewählten Dateien
nennt.

### Auswahl

Zwanzig Bereiche (`DOCUMENT_AREAS`): `FileAPI/blob/` und
`FileAPI/file/` (seit Schritt 20d-2b), `custom-elements/` (seit Schritt
22a), `dom/events/`, `dom/nodes/`,
`domparsing/` (seit Schritt 20a), `encoding/` (seit Schritt 21b),
`html/browsers/` (seit Schritt 20c;
davor seit 20b nur
`html/browsers/the-window-object/named-access-on-the-window-object/`),
`html/dom/reflection-` (seit Schritt 19a; nur die Dateien
`html/dom/reflection-*.html`, ohne Unterverzeichnisse),
`html/semantics/embedded-content/the-iframe-element/` (seit Schritt 20c),
`html/semantics/forms/` (seit Schritt 19d),
`html/semantics/scripting-1/`, `html/semantics/selectors/pseudo-classes/`
(seit Schritt 21c), `html/webappapis/dynamic-markup-insertion/`
(seit Schritt 17f), `html/webappapis/scripting/`,
`html/webappapis/timers/`, `shadow-dom/` (seit Schritt 22a), `url/`
(seit Schritt 21a),
`webidl/ecmascript-binding/` und `xhr/formdata/` (seit Schritt 20d-2b).
Darin zählt
wie im Manifest der WPT jede Seite `*.html` und `*.htm`, seit 21d auch
`*.xhtml` und `*.xht`, die `/resources/testharness.js` lädt, jede Datei
`*.any.js` mit `window` in `global=` und jede Datei `*.window.js`; nicht
dabei sind Dateien in Verzeichnissen `resources`, `support` und `tools`
und Tests von Hand (`-manual`). Vorerst fehlen auch Dateien mit `.sub.`
im Namen, die der Server der WPT umschreibt, und Seiten aus SVG
(`*.svg`), denn deren `script` führt `mb-web` noch nicht aus. Das sind
3.559 Dateien. Die
Testdaten enthalten die zwanzig Bereiche und die 50 Dateien außerhalb, die
ihre Seiten laden (`tools/testdata/src/lib.rs`), darunter die elf
`html/dom/elements-*.js` mit den Attributen, die die Reflexionstests
prüfen.

### Seite und Abrufe

Die Seite kommt von `http://web-platform.test:8000/`, wie bei `wpt serve`.
Abrufe dorthin liest der Läufer aus den Dateien der WPT, mit `%XX`
dekodiert, ohne Wege über die Wurzel hinaus und mit den Umschreibungen des
Servers (`REWRITES`); alles andere scheitert. Dazu:

- An Stelle von `/resources/testharnessreport.js` liefert der Läufer
  `report-document.js`, wie `wptrunner` sein eigenes. Es ruft
  `setup({output: false, explicit_timeout: true})`: keine Ausgabe in das
  Dokument und keine eigene Zeitgrenze von testharness.js, denn die setzt
  der Läufer. Die Ergebnisse sammelt es als Text, den `mbWptResult()`
  zurückgibt.
- Für `x.any.js` und `x.window.js` lädt der Läufer `x.any.html` und
  `x.window.html` und schreibt die Seite wie `AnyHtmlHandler` und
  `WindowHandler` in `tools/serve/serve.py`: `title=` und `timeout=long`
  im Kopf, bei `*.any.js` `self.GLOBAL` mit `isWindow()` gleich *true*,
  dann testharness.js, testharnessreport.js, die Zeilen `script=`, `<div
  id=log>` und die Datei selbst.
- Dateien `*.py` sind Programme für den Server der WPT. Er führt sie aus;
  der Läufer kann das nicht, also scheitert ihr Abruf, statt den
  Quelltext zu liefern.

### Ablauf

Nach dem Laden führt der Läufer die Tasks der Seite aus, Zeitpunkt für
Zeitpunkt der virtuellen Uhr (`Page::run_until_idle` bis zum jeweils
nächsten Zeitpunkt), und fragt nach jedem mit `Page::evaluate`, ob die
Harness fertig ist. testharness.js wartet dabei wie im Browser auf `load`.
Wird sie bis zur Zeitgrenze (10 s, mit `<meta name="timeout"
content="long">` oder `timeout=long` 60 s) nicht fertig oder wartet nichts
mehr, ruft der Läufer wie in der Shell `timeout()` aus testharness.js, hier
aus einem neuen Zeitgeber, damit die Mikroaufgaben danach laufen, und gibt
der Seite noch einmal die Zeitgrenze. Jede Task hat 50 Millionen
Arbeitsschritte (mit `long` das Sechsfache), der Heap 64 MiB, und ein Lauf
geht höchstens 100.000 Zeitpunkte durch.

Kommt die Harness nie zu Ende, meldet der Läufer die Untertests, die bis
dahin fertig waren. Wartet nichts mehr und gab es eine Ausnahme ohne
Fänger oder ein Skript, das sich nicht laden ließ, ist der Status ERROR
mit dieser Meldung, sonst TIMEOUT; mit vollem Heap ist er ERROR.

### Erwartete Ergebnisse

`testharness-dokument-erwartet.txt` hat das Format von
`testharness-alle-erwartet.txt` (siehe [Ergebnisse](#ergebnisse)): je
Bereich eine Kopfzeile, dann je Datei der Status der Harness, bestandene
und alle Untertests. Eine Liste aller Untertests, die nicht bestehen, wäre
hier knapp 900 KB groß. Der Vergleich meldet Rückschritte, unerwartete
Erfolge, neue und fehlende Dateien; tauschen in einer Datei ein
bestandener und ein gescheiterter Untertest die Rollen, sieht er das
nicht. Zwei Läufe ergeben dieselbe Datei.

### Stand am 20.12.2026

| Bereich | Dateien | Harness OK | Untertests bestanden | Anteil |
|---|---:|---:|---:|---:|
| `FileAPI/blob` | 14 | 13 | 270 von 295 | 91,5 % |
| `FileAPI/file` | 15 | 14 | 63 von 173 | 36,4 % |
| `custom-elements` | 194 | 179 | 3.508 von 4.172 | 84,0 % |
| `dom/events` | 178 | 139 | 574 von 797 | 72,0 % |
| `dom/nodes` | 390 | 372 | 10.174 von 11.384 | 89,3 % |
| `domparsing` | 90 | 75 | 449 von 2.161 | 20,7 % |
| `encoding` | 152 | 148 | 1.139.313 von 1.139.696 | 99,9 % |
| `html/browsers` | 660 | 488 | 719 von 2.068 | 34,7 % |
| `html/dom/reflection` | 11 | 11 | 60.921 von 61.302 | 99,3 % |
| `html/semantics/embedded-content/the-iframe-element` | 129 | 107 | 90 von 193 | 46,6 % |
| `html/semantics/forms` | 508 | 484 | 3.570 von 5.026 | 71,0 % |
| `html/semantics/scripting-1` | 504 | 417 | 1.948 von 3.308 | 58,8 % |
| `html/semantics/selectors/pseudo-classes` | 32 | 31 | 48 von 119 | 40,3 % |
| `html/webappapis/dynamic-markup-insertion` | 159 | 149 | 269 von 354 | 75,9 % |
| `html/webappapis/scripting` | 113 | 83 | 199 von 307 | 64,8 % |
| `html/webappapis/timers` | 16 | 15 | 22 von 25 | 88,0 % |
| `shadow-dom` | 298 | 275 | 9.166 von 9.724 | 94,2 % |
| `url` | 34 | 32 | 478 von 565 | 84,6 % |
| `webidl/ecmascript-binding` | 44 | 41 | 224 von 294 | 76,1 % |
| `xhr/formdata` | 18 | 18 | 79 von 81 | 97,5 % |
| **alle** | 3.559 | 3.091 | 1.232.084 von 1.242.044 | 99,1 % |

Seit 22a gibt es Shadow Trees (siehe
[m2-dom-bindings.md](m2-dom-bindings.md#shadow-trees-22a)). Der Läufer
nimmt darum `shadow-dom/` und `custom-elements/` auf, dazu drei Dateien
außerhalb, die ihre Seiten laden. Nach 22b-1 bestanden in `shadow-dom/`
988 von 9.651 Untertests, Harness OK in 262 von 298 Dateien; vor 22a
waren es 143 von 9.548 und 246, nach 22a 806 und 260. Fast alles, was
dort fehlte, lag in `declarative/` (`getHTML()` allein mit 6.908
Untertests, dazu deklarative Shadow Roots im Parser, beides 22b-2, siehe
unten) und in `reference-target/` (ein Vorschlag, `tentative`); ohne
diese beiden Verzeichnisse bestanden 871 von 1.195 (72,8 %). Danach fehlen vor allem
Custom Elements (22c), Mutation Observer, testdriver, das Layout
(`offsetParent`, `caretPositionFromPoint`) und `:focus`. `custom-elements/` braucht
`customElements` aus 22c und besteht vorerst 19 von 3.211 Untertests
(vor 22a 16). In den übrigen Bereichen bestehen 25 Untertests mehr, keine
Datei weniger; drei Dateien enden mit Harness OK statt ERROR, darunter
`shadow-relatedTarget.html`. Mehr bestehen unter anderem
`Node-isConnected-shadow-dom.html`, `rootNode.html`,
`post-connection-steps-shadow-tree.html`, `event-global.html`
(`window.event` in Shadow Trees) und `form-attribute-form-owner.html`
(das Attribut `form` im Shadow Tree). Seit der Korrektur nach 22a besteht
auch `blur-on-shadow-host-delegatesFocus.html` ganz (`blur()` am Host mit
`delegatesFocus`).

Seit 22b ordnen Slots die Kinder eines Host zu, und `slotchange` feuert
(siehe [m2-dom-bindings.md](m2-dom-bindings.md#slots-22b)). Damit
bestehen 182 Untertests mehr in `shadow-dom/`, darunter `slots.html`,
`slots-fallback.html`, `slotchange.html` (vorher TIMEOUT),
`imperative-slot-api.html`, `imperative-slot-api-slotchange.html`,
`HTMLSlotElement-interface.html`, `event-inside-slotted-node.html` und
`event-with-related-target.html` ganz, dazu einer in `dom/nodes/`
(`namespaced-attribute-mutations.html`: ein `slot` mit Namensraum ordnet
nicht zu). In `slotchange-event.html` fehlt einer, denn er braucht
`MutationObserver`. In `imperative-slot-api-cross-shadow-root.html`
erwartet einer `slotchange` an einem Slot, der durch `assign()` einen
Knoten eines anderen Host bekommt, also keine *assigned nodes*; das ist
Chromium, nicht der Standard, und bleibt offen. `cross-origin-objects.html` endete
schon vorher mit vollem Heap: Jeder ihrer Testblöcke lädt alle sieben
Frames neu, mit den Unterframes 22 Realms, und Realms alter Fenster gibt
der Speicher noch nicht frei (siehe unten bei
`location-protocol-setter-non-broken.html`). Mit `ShadowRoot` ist jeder
Realm etwas größer, und der Heap ist einen Block früher voll: 30 statt 33
Untertests laufen, bestanden sind weiter 4. Mit dem ersten Stand von 22a
endete auch `euckr-encode-form-errors-han.html` wieder mit ERROR; die
Ursache lag in mb-js, und 22a behebt sie (siehe unten). Ohne `encoding`
und die Reflexionstests bestehen nach 22b-2 28.321 von 39.921 Untertests
(70,9 %); in den achtzehn Bereichen von vor 22a sind es 19.154 von
27.056 (70,7 %), mit beiden 1.219.388 von 1.228.222, Harness OK in 2.629
Dateien.

Seit 22b-2 legt der Parser deklarative Shadow Roots an, und es gibt
`getHTML()`, `setHTMLUnsafe()` (auch mit `runScripts`) und
`Document.parseHTMLUnsafe()` (siehe
[m2-dom-bindings.md](m2-dom-bindings.md#deklarative-shadow-roots-22b)).
In `shadow-dom/` bestehen jetzt 9.145 von 9.654 Untertests, Harness OK
in 264 Dateien. Ganz bestehen unter anderem `gethtml.html` (6.908),
`declarative-shadow-dom-attachment.html` (654), die Dateien
`declarative-shadow-dom-repeats*.html` und `*-serialization.html`,
`shadow-root-clonable.html` und aus `reference-target/`
`property-reflection-idl-setters.html` (195), denn die Spiegelung lässt
sich jetzt an deklarativen Shadow Roots prüfen. In
`html-unsafe-methods/` bestehen `setHTMLUnsafe.html`,
`setHTMLUnsafe-xml.html`, `Element-setHTMLUnsafe-04.html` und alle
`Document-parseHTMLUnsafe*.html` ganz, in
`domparsing/tentative/unclosed-script-already-started.html` 3 von 4
statt 1 (ein `script` ohne End-Tag gilt am Dateiende als gestartet).
Was in `declarative/` fehlt, braucht andere Teile: `style` an Elementen
aus CSSOM (fünf Fälle in `declarative-shadow-dom-basic.html`, die zwei
mit `iframe` in `declarative-shadow-dom-opt-in.html`), dort außerdem
`createContextualFragment`, `XMLHttpRequest` und `open()` und `write()`
an Dokumenten ohne Fenster; `customElements` mit `attachInternals()`
(22d) in `declarative-shadow-dom-slot-assignment.html`, `innerText` in
`declarative-shadow-dom-write-to-iframe.html` und `adoptedStyleSheets`
in `tentative/shadowrootadoptedstylesheets/`. In den übrigen Bereichen
bestehen 80 Untertests mehr, die meisten in
`dynamic-markup-insertion/` (68).

Drei Dateien laufen jetzt weiter als vorher und enden dann nicht mehr
mit Harness OK; in keiner besteht weniger. `setHTMLUnsafe-runScripts.html`
besteht 20 von 28 statt 0, endet aber mit ERROR: Zwei Skripte rufen
`getComputedStyle()`, das es für Skripte noch nicht gibt, und den
ReferenceError wertet die Harness als Fehler; die übrigen Fälle brauchen
den Sanitizer, `setHTML()` und `customElements`.
`domparsing/html-unsafe-external-scripts-async.html` endet mit TIMEOUT
statt OK bei 0 von 15: Das zweite Skript kommt aus einer `data:`-URL,
die der Läufer nicht ausliefert, und der erste Fall wartet auf sein
Laden; die übrigen Fälle brauchen `appendHTMLUnsafe()` und die Methoden
für Nachbarn. `reference-target/tentative/event-path.html` endet mit
TIMEOUT statt OK bei 0 von 12: Seine Hosts haben jetzt Shadow Roots, und
ein Fall wartet auf `toggle` eines Popovers, das es noch nicht gibt.

Seit 22c-1 gibt es Custom Elements (siehe
[m2-dom-bindings.md](m2-dom-bindings.md#custom-elements-22c)). In
`custom-elements/` bestehen jetzt 2.832 von 4.030 Untertests, Harness OK
in 158 Dateien (vorher 22 von 3.211 und 132). Ganz bestehen unter anderem
`registries/valid-custom-element-names.html` (1.975),
`builtin-coverage.html` (444), `registries/define.html` (70),
`HTMLElement-constructor.html`, die beiden Dateien unter
`htmlconstructor/`, fünf der sieben unter `upgrading/` und
`parser/parser-constructs-custom-elements.html`; `upgrading.html`
besteht 25 von 28 statt TIMEOUT. In `upgrading/` prüft
`Document-importNode.html` `customElementRegistry` (22e), und
`upgrade-custom-element-error-event.html` liest in der Meldung einer
Prüfung `event.target`, wo `window.event` `undefined` ist; der Fehler
selbst kommt wie verlangt am Fenster der Definition an (nachgeprüft mit
einer Kopie der Datei ohne diese Meldung). Drei Fälle in
`define.html` und 110 in `valid-custom-element-names.html` verlangen
Namen nach dem aktuellen Standard (*valid element local name*), etwa
mit `×` oder U+3000; mb-web prüfte bis dahin nach dem älteren
*PCENChar* und nimmt jetzt die Regel aus mb-dom.
`CustomElementRegistry.html` besteht 45 von 46: Ohne `moveBefore()`
erwartet die Datei, dass `define()` `connectedMoveCallback` nicht liest,
und so ist es jetzt; ein Fall zählt aber trotzdem fünf Zugriffe auf den
Prototyp. Was in `custom-elements/` fehlt, braucht vor allem die
Rückrufe und das synchrone Anlegen im Parser (22c-2), `ElementInternals`
und Formulare (22d), eigene Registries (22e), `XMLHttpRequest`,
`element.style` und testdriver.

Zehn Dateien in `custom-elements/` enden schlechter als vorher. In fünf
unter `registries/` bestanden Fälle nur, weil `customElements` fehlte
und `undefined` dem ebenso fehlenden `customElementRegistry` glich; sie
brauchen dieses Attribut aus 22e. `ElementInternals-role.html`,
`element-internals-shadowroot.html` und
`custom-element-reaction-queue.html` enden mit ERROR statt OK (in der
letzten bestehen 4 von 6 statt 0): Ihre Konstruktoren laufen jetzt und
rufen `attachInternals()` (22d) oder `this.style` (CSSOM), und den
gemeldeten Fehler wertet die Harness als Fehler. Die beiden
`throw-on-dynamic-markup-insertion-counter-*.html` enden mit TIMEOUT
statt OK bei 0 von 11: Der dritte Fall wartet auf eine Navigation durch
`document.open()` mit drei Argumenten (`window.open`), die es noch nicht
gibt; vorher scheiterte jeder Fall sofort an `customElements`. In den
übrigen Bereichen bestehen 36 Untertests mehr, keine Datei weniger, und
17 Dateien enden mit Harness OK statt ERROR, darunter
`Element-interface-attachShadow-custom-element.html`,
`focus-method-with-delegatesFocus.html`,
`slotchange-customelements.html`, `innerHTML-setter.xhtml`,
`create-element-realm-after-adoption.html` und
`attach-shadow-realm-after-adoption.html`, die alle ganz bestehen. Ohne
`encoding` und die Reflexionstests bestehen nach 22c-1 31.167 von 40.902
Untertests (76,2 %).

Seit 22c-2a rufen Custom Elements `connectedCallback`,
`disconnectedCallback`, `adoptedCallback` und
`attributeChangedCallback`, alle Bindings mit `[CEReactions]` arbeiten
ihre Reaktionen ab, und der XML-Parser liest `is` (siehe
[m2-dom-bindings.md](m2-dom-bindings.md#custom-elements-22c)). In
`custom-elements/` bestehen jetzt 3.285 von 4.030 Untertests, Harness OK
weiter in 158 Dateien; 55 Dateien bestehen mehr, keine weniger. Ganz
bestehen unter anderem `reactions/Element.html` (47), `Node.html`,
`DOMTokenList.html`, `NamedNodeMap.html`, `ChildNode.html`,
`ParentNode.html`, `DOMStringMap.html`, 26 Dateien unter
`reactions/customized-builtins/`, die vorher keinen Fall bestanden,
`reaction-timing.html`,
`cross-realm-callback-report-exception.html`,
`enqueue-custom-element-callback-reactions-inside-another-callback.html`
und `shadow-descendant-lifecycle-order.html`. `adopted-callback.html`
besteht 61 von 71 statt 0, `connected-callbacks.html` und
`disconnected-callbacks.html` je 35 von 40 statt 7: Was dort fehlt, holt
ein Dokument mit `XMLHttpRequest`, das es noch nicht gibt.
`connectedCallback` feuert dabei wie in der WPT auch in Dokumenten ohne
Fenster; der Standard verlangt dafür inzwischen eine Registry am Element.
In `attribute-changed-callback.html` (11 von 13) fehlen die beiden Fälle
mit `element.style` (CSSOM), in `custom-element-reaction-queue.html`
(5 von 6, weiter ERROR) wirft ein Konstruktor an `this.style`. In
`reactions/` fehlen `draggable`, `spellcheck`, `innerText` und
`outerText` (`HTMLElement.html`, 16 von 22), `width` und `height` an
`img` (`HTMLImageElement.html`, 18 von 22), die Setter mit Index an
`HTMLOptionsCollection` und `HTMLSelectElement` (je zwei Fälle) und
`execCommand()` (`Document.html`, 11 von 12). `innerHTML` am Shadow Root
eines Host außerhalb des Dokuments legt Custom Elements erst mit dem
synchronen Anlegen im Parser (22c-2b) als solche an
(`reactions/ShadowRoot.html`, 2 von 3). Außerhalb von
`custom-elements/` bestehen `Node-appendChild-cereactions-vs-script.window.js`
und `setHTMLUnsafe-CEReactions.html` ganz, keine Datei weniger. Ohne
`encoding` und die Reflexionstests bestehen nach 22c-2a 31.623 von
40.902 Untertests (77,3 %).

Seit 22d-1 gibt es `attachInternals()` mit `ElementInternals`,
`CustomStateSet` und `:state()` (siehe
[m2-dom-bindings.md](m2-dom-bindings.md#elementinternals-22d-1)). In
`custom-elements/` bestehen jetzt 3.425 von 4.172 Untertests, Harness OK
in 178 Dateien. Ganz bestehen `HTMLElement-attachInternals.html`,
`element-internals-shadowroot.html`, `state/ElementInternals-states.html`,
`ElementInternals-accessibility.html` und
`ElementInternals-accessibility-values.html`, in `shadow-dom/`
`declarative-with-disabled-shadow.html`,
`declarative-shadow-dom-available-to-element-internals.html` und
`declarative-shadow-dom-slot-assignment.html` (8 statt 7 von 8).
`element-internals-aria-element-reflection.html` besteht 7 von 9; die
beiden übrigen Fälle fragen über testdriver nach dem zugänglichen Namen,
wie alle 68 Fälle von `ElementInternals-role.html`.
`state-pseudo-class.html` besteht 4 statt 2 von 8; es fehlen
`document.styleSheets`, `:focus`, `::part()` und `getComputedStyle`, ohne
das auch `state-css-selector*.html` nicht bestehen.
`custom-state-set-strong-ref.html` bricht in `garbageCollect()` aus
`common/gc.js` ab, das `console` braucht. Die vorläufige
`element-internals-aria-element-reflection-shadow-including-root.tentative.html`
besteht 4 von 7: Sie erwartet Elemente aus dem eigenen Shadow Tree nach
einem Vorschlag (whatwg/html#8932); der Standard zeigt nur Nachfahren der
*shadow-including ancestors*. Die Dateien in `form-associated/` enden mit
Harness OK, bestehen aber erst mit 22d-2. Zwei Dateien enden schlechter:
`element-internals-behaviors.tentative.html` besteht 1 statt 6 von 15. Es
prüft einen Vorschlag (`behaviors` an `attachInternals()`), und sechs
Fälle bestanden nur, weil `attachInternals` fehlte und der Aufruf deshalb
den erwarteten TypeError gab. `encoding/single-byte-decoder-iframe.window.js`
endet mit ERROR statt Harness OK mit 0 von 168: Die Seite hält 169
Fenster zugleich, und mit den beiden neuen Schnittstellen in jedem Realm
reicht der Heap von 64 MB des Läufers nicht mehr; ohne sie endet sie wie
vorher. Bestanden hat sie nie, denn alle Fälle erwarten den Zeichensatz
aus `resources/text-plain-charset.py`, und Python führt der Läufer nicht
aus. Ohne `encoding` und die Reflexionstests bestehen nach 22d-1 31.766
von 41.046 Untertests (77,3 %).

Seit 22d-2a gibt es formularzugeordnete Custom Elements (siehe
[m2-dom-bindings.md](m2-dom-bindings.md#formularzugeordnete-custom-elements-22d-2a)).
In `custom-elements/` bestehen jetzt 3.491 von 4.172 Untertests, Harness
OK in 179 Dateien. Ganz bestehen in `form-associated/` jetzt
`ElementInternals-form.html`,
`ElementInternals-setFormValue-nullish-value.html`, die drei
`fieldset-elements*.html`, `focusability.html`,
`form-associated-callback.html`, `form-disabled-callback.html` (vorher
ERROR), `form-disabled-legend.html`, `form-elements-namedItem.html` und
`form-reset-callback.html`, dazu
`compile-event-handler-lexical-scopes-form-owner.html` in
`html/webappapis/scripting/` (4 statt 3 von 4).
`ElementInternals-setFormValue.html` besteht 31 statt 1 von 55; die
übrigen 24 Fälle schicken `multipart/form-data` an
`echo-content-escaped.py`, und Python führt der Läufer nicht aus.
`ElementInternals-labels.html` besteht 2 von 3, weil `label` noch kein
Aktivierungsverhalten hat; `label-delegatesFocus.html` klickt über
testdriver. `ElementInternals-validation.html` (0 von 14),
`ElementInternals-setValidity-normalize-newlines.html` und
`ElementInternals-NotSupportedError.html` brauchen die Gültigkeit aus
22d-2b. `ElementInternals-target-element-is-held-strongly.html` bricht
wie `custom-state-set-strong-ref.html` in `garbageCollect()` ab. Keine
Datei endet schlechter. Ohne `encoding` und die Reflexionstests bestehen
nach 22d-2a 31.833 von 41.046 Untertests (77,5 %).

Seit 22d-2b prüfen Formulare auch formularzugeordnete Custom Elements
(`setValidity()` und die übrigen Mitglieder der Gültigkeit an
`ElementInternals`, siehe
[m2-dom-bindings.md](m2-dom-bindings.md#gültigkeit-formularzugeordneter-custom-elements-22d-2b)).
In `custom-elements/` bestehen jetzt 3.508 von 4.172 Untertests. Ganz
bestehen `ElementInternals-validation.html` (14 statt 0 von 14),
`ElementInternals-setValidity-normalize-newlines.html` und
`ElementInternals-NotSupportedError.html`. Keine Datei endet schlechter.
In `form-associated/` fehlen danach noch die 24 Fälle von
`ElementInternals-setFormValue.html` mit dem Python-Handler, der Klick
auf ein `label`, testdriver, `garbageCollect()` und die drei vorläufigen
`*.tentative.html`. Ohne `encoding` und die Reflexionstests bestehen nach
22d-2b 31.850 von 41.046 Untertests (77,5 %).

Seit 22c-2b legt der HTML-Parser Custom Elements mit Definition selbst
an, synchron mit ihrem Konstruktor, und `document.write()`, `open()` und
`close()` werfen währenddessen (siehe
[m2-dom-bindings.md](m2-dom-bindings.md#custom-elements-22c)). In
`custom-elements/` bestehen jetzt 3.302 von 4.032 Untertests, Harness OK
in 159 Dateien; 9 Dateien bestehen mehr, keine weniger. Ganz bestehen
`parser-constructs-custom-element-synchronously.html`,
`parser-constructs-custom-element-in-document-write.html`,
`parser-fallsback-to-unknown-element.html`,
`parser-sets-attributes-and-children.html`,
`parser-uses-constructed-element.html` (vorher ERROR) und
`reactions/ShadowRoot.html`, außerhalb
`opening-the-input-stream/custom-element.window.js`. Die beiden
`throw-on-dynamic-markup-insertion-counter-*.html` bestehen je 2 von 11
statt keinem Fall; der dritte wartet weiter auf `window.open`.
`microtasks-and-constructors.html` (1 von 5) und die beiden
`parser-sets-attributes-after-*-constructor.html` (ERROR) brauchen
`MutationObserver`, `parser-custom-element-in-foreign-content.html` die
Schnittstelle `SVGElement` und der letzte Fall von
`parser-uses-registry-of-owner-document.html` (9 von 10)
`XMLHttpRequest`. Die Fassungen für den XML-Parser laden ihre Seiten
über `URL.createObjectURL()`, das es noch nicht gibt; synchron legt der
XML-Parser Custom Elements ohnehin noch nicht an.
`declarative-with-disabled-shadow.html` endet mit Harness OK statt
ERROR, besteht aber nicht: Der Parser hängt den deklarativen Shadow Root
an, obwohl die Definition *disable shadow* setzt.
`slotchange-customelements.html` besteht nicht mehr (0 von 1 statt 1 von
1): Der Parser fügt die Kinder jetzt in Hosts ein, die ihren Slot schon
im Konstruktor oder im `connectedCallback` bekamen. Den Slot meldet er
ohne Skript, und `slotchange` kommt erst im Checkpoint nach dem nächsten
Skript; der Standard verlangt einen Microtask-Checkpoint vor dem Skript
(*tree construction*, „text“, `</script>`). Diese Abweichung aus 22b-1
bleibt vorerst, der Test `slots_filled_by_the_parser_signal_after_the_next_script`
hält sie fest. Ohne `encoding` und die Reflexionstests bestehen nach
22c-2b 31.640 von 40.905 Untertests (77,3 %).

Seit 21d liest der XML-Parser Frames und Seiten aus `.xml`, `.xhtml`,
`.xht` und `.svg`, und Skripte in XHTML laufen. Der Läufer nimmt darum
die 59 Seiten `*.xhtml` und `*.xht` der Bereiche auf; 56 enden mit
Harness OK und bestehen 550 von 624 Untertests. Was dort scheitert,
scheitert auch in den HTML-Fassungen derselben Tests (die Sprachen in
`script-type-and-language-js-xhtml.xhtml`, Stylesheets, die Skripte
aufhalten, `createContextualFragment`, `fetch`, `MutationObserver`,
`requestAnimationFrame`, `window.open`) oder braucht `<?xml-stylesheet?>`
oder eine `data:`-URL in einem Frame. In älteren Dateien bestehen 532
Untertests mehr, weil Frames aus `.xml`, `.xhtml` und `.svg` jetzt
XML-Dokumente sind: `Document-createElementNS.html` alle 596 (vorher
206), `Document-createElement.html` alle 147 (vorher 49),
`Document-createElement-namespace.html` alle 51 (vorher 21), dazu
`contenttype_xml.html`, die beiden `bailout-*-xml.window.js` und die vier
XML-Fälle in `utf-32.html` und `utf-32-from-win1252.html`, die nach dem
Fehler im Text ein Wurzelelement (`parsererror`) erwarten.
`xml-serialization.xhtml` verlangt Doctypes mit `"` um jeden
Bezeichner, wie der Standard und Chrome; der Serialisierer setzte bis
dahin `'`, wenn `"` darin stand. Ohne `encoding` und die
Reflexionstests bestehen 19.051 von 27.036 Untertests (70,5 %).

Seit 21c-2 hat `input` die Mitglieder `valueAsNumber`, `valueAsDate`,
`stepUp()` und `stepDown()`. Die 17 Dateien zu ihnen unter
`the-input-element/` bestehen ganz (189 Untertests), auch
`input-stepdown.html`, das vorher mit ERROR endete, und
`input-valueasnumber-invalidstateerr.html`, das in die Zeitgrenze lief.
Acht weitere Dateien dort nutzen die Mitglieder ebenfalls und bestehen
jetzt mehr Untertests (`time.html` alle 32, `text.html` 14 von 18,
`range.html` 24 von 25 und andere); in `html/semantics/forms` sind es 236
Untertests und zwei Dateien mit Harness OK mehr. Ohne `encoding` und die
Reflexionstests bestehen 17.977 von 26.412 Untertests (68,1 %).
Mit dem ersten Stand von 21c-2 endete
`euckr-encode-form-errors-han.html` wieder mit ERROR; die Ursache war
ein Fehler in mb-js, den 21c-2 mit behebt (siehe unten).

Seit 21c prüfen Formulare ihre Elemente (`validity`, `checkValidity()`,
`setCustomValidity()`, die Prüfung vor dem Absenden), und `mb-style` kennt
`:valid`, `:invalid`, `:in-range`, `:out-of-range`, `:required` und
`:optional`. In `html/semantics/forms` bestehen 996 Untertests mehr,
in `constraints/` 917 von 921 statt einem; die übrigen vier brauchen
Eingaben des Nutzers. Dazu kommen fünf in `dom/nodes`
(`Element-closest.html` mit `:invalid`, `getElementById-namespaced-id.html`
mit der Gültigkeit eines Elements mit `form`), und
`euckr-encode-form-errors-han.html` endet jetzt mit Harness OK statt
ERROR: Sie nutzt nichts aus 21c, lief aber bisher an die Grenze des
Heaps (siehe unten). Der neue Bereich `html/semantics/selectors/pseudo-classes`
braucht danach vor allem `getComputedStyle`, `:dir`, `:default`,
`:indeterminate`, `:read-only`, `:focus`, `:autofill` und testdriver.
Ohne `encoding` und die Reflexionstests bestehen 17.741 von 26.406
Untertests (67,2 %); in
den siebzehn Bereichen von vorher sind es 1.217.919 von 1.227.478
insgesamt, Harness OK in 2.538 Dateien, und ohne die beiden 17.693 von
26.312 (67,2 %). Die zwei Untertests und die Datei mit Harness OK mehr
in den Formularen bringt `/css/support/parsing-testcommon.js`, das jetzt
in den Testdaten liegt; `select-picker-popover-open-invalid.tentative.html`
lädt es wie `autofill.html`.

Nach 21b, mit `TextEncoder` und `TextDecoder`, kam der Bereich
`encoding` dazu (siehe unten). Er bringt rund dreizehnmal so viele
Untertests mit wie alle übrigen Bereiche zusammen, fast alle aus den 104
Dateien `legacy-mb-*`; die Zeile **alle** sagt also noch weniger als
vorher. Ohne `encoding` und die Reflexionstests bestanden 16.692 von
26.310 Untertests (63,4 %), insgesamt 1.216.918 von 1.227.476, Harness OK
in 2.536 Dateien; in den sechzehn Bereichen von davor waren es
77.613 von 87.612 insgesamt, Harness OK in 2.388 Dateien wie vorher. Die
zehn Untertests mehr sind die von `Blob-array-buffer.any.js`,
`Blob-bytes.any.js` und `Blob-text.any.js`, die ihre Bytes mit
`TextEncoder` bauen.

Nach 21a, mit `URL` und `URLSearchParams`, bestanden in den sechzehn
Bereichen 77.603 von 87.612 Untertests, Harness OK in 2.388 Dateien, und
ohne die Reflexionstests 16.682 von 26.310 (63,4 %); in den
fünfzehn Bereichen von davor waren es 77.125 von 87.049 insgesamt,
Harness OK in 2.358 Dateien, und ohne die Reflexionstests 16.204 von
25.747 (62,9 %). Nach 20d-2b, mit `FormData`, `Blob` und `File`, waren es
76.918 von 86.859 insgesamt in fünfzehn Bereichen, Harness OK in 2.308
Dateien, und ohne die Reflexionstests 15.997 von 25.557 (62,6 %). Nach
dem zweiten Teil von 20d, mit dem Absenden von Formularen, waren es
76.464 von 86.112 insgesamt in zwölf Bereichen, Harness OK in 2.258
Dateien, und ohne die Reflexionstests 15.543 von 24.810 (62,6 %). Nach dem ersten Teil von
20d, mit Navigation, `History`, `beforeunload`, `pagehide`, `unload` und
`pageshow`, waren es 76.433 insgesamt, Harness OK in 2.221 Dateien, und
ohne die Reflexionstests 15.512 (62,5 %). Nach dem dritten Teil von 20c, mit
`postMessage`, waren es 76.135 von 85.951 insgesamt, Harness OK in 2.204
Dateien, und ohne die Reflexionstests 15.214 von 24.649 (61,7 %); nach
dem zweiten Teil von 20c
waren es 76.102 insgesamt, Harness OK in 2.193 Dateien, und ohne die
Reflexionstests 15.181 (61,6 %). Am
9.12.2026, nach dem ersten Teil von 20c, waren es 74.418 von 84.427
insgesamt, Harness OK in 1.934 Dateien, und ohne die Reflexionstests
13.497 von 23.125 (58,4 %). Dass es mehr Untertests gibt, liegt an Tests,
die jetzt weiter kommen. Die beiden neuen Bereiche aus 20c brauchen danach
vor allem die Rückkehr im Verlauf, `window.open`, `sandbox` und Frames
anderer Herkunft (M3). Vor Schritt 20c bestanden in den 1.975
Dateien von damals 73.998 von 82.581 Untertests, Harness OK in 1.564;
ohne die Reflexionstests 13.077 von 21.279 (61,5 %) in 1.553 von 1.964
Dateien.

Die elf Reflexionstests bringen 61.302 Untertests mit, knapp dreimal so
viele wie die übrigen zehn Bereiche zusammen; ihr Anteil sagt also wenig
über den Rest. Ohne sie bestehen 13.077 von 21.279 Untertests (61,4 %),
Harness OK in 1.553 von 1.964 Dateien; ohne den neuen Bereich
`named-access-on-the-window-object/` sind es 13.002 von 21.185 (61,3 %)
und 1.539 von 1.946, vor Schritt 20b 12.970 von 21.160 (61,2 %) und
1.533. Ohne ihn und ohne `domparsing/` bestehen 12.736 von 19.257
(66,1 %), Harness OK in 1.482 von 1.862; nach Schritt 20a waren es
12.705 von 19.232 (66,0 %) und 1.477, nach dem ersten Teil von 20a 12.580
von 19.223 (65,4 %) und 1.475, vor Schritt 20a 7.715 von 14.907 (51,8 %)
und 1.464. Ohne die Reflexionstests, die Formulare und den neuen Bereich
bestehen 10.806 von 16.357 (66,0 %), Harness OK in 1.102, nach Schritt
20a 10.796 von 16.335 und 1.096; ohne `domparsing/` dazu 10.540 von
14.429 (73,0 %) und 1.045, nach Schritt 20a 10.531 von 14.407 (73,0 %)
und 1.040, nach dem ersten Teil von 20a 10.406 von 14.398 (72,3 %) und
1.038; vor Schritt 19d
waren es 5.486 von 10.081 (54,4 %) und 1.026, danach
5.541 von 10.082 (55,0 %) und 1.027; vor Schritt 19c 4.798 (47,7 %) und
1.017, vor Schritt 19b 3.098 (30,8 %) und 1.016, am 4.12.2026 2.690
(26,7 %) und 999. Mehr Untertests als vorher gibt es, weil Dateien, die
früher abbrachen, jetzt weiter kommen. In den Formularen bestanden vor
19d 622 von 4.733 Untertests, Harness OK in 438 Dateien; dass es danach
eine weniger ist, liegt an Dateien zum Absenden, die auf eine Navigation
warten, die `submit()` noch nicht macht.

Der Release-Build brauchte am 9.12.2026 für alle 2.745 Dateien gut zwei Minuten
auf einer Maschine mit vier Kernen. Seit 21b braucht `encoding/` allein
knapp fünf Minuten, fast alles in den Dateien `legacy-mb-*` mit bis zu
23.000 Untertests je Datei; die Harness braucht je Untertest knapp eine
Millisekunde, eine Seite mit 16.000 leeren Untertests zwölf Sekunden. Mit
den beiden Bereichen aus 22a dauerte der ganze Lauf am 16.12.2026 gut
sechs Minuten. Von den Dateien ist die Harness in
508 TIMEOUT und in 303 ERROR. Die meisten Dateien mit TIMEOUT warten auf
Dateien in Frames oder auf Navigation, brauchen Programme des Servers
(`*.py`) oder testdriver.js für Eingaben. Die
meisten mit ERROR werfen beim Laden einen TypeError oder ReferenceError,
weil eine Schnittstelle fehlt, etwa die von HTML-Elementen, Custom
Elements oder Shadow DOM. Viele Untertests scheitern aus demselben Grund:
Sie prüfen Schnittstellen, die es noch nicht gibt.

In `html/webappapis/dynamic-markup-insertion/` bestehen die Tests von
`document.write()` während des Parsens (`document-write/001.html` bis
`046.html`), seit dem zweiten Teil von 17f auch `document-write/049.html`
(`close` ohne Parser von `open` tut nichts) und
`opening-the-input-stream/002.html` (`open` während eines Skripts des
Parsers). `document-write/050.html` ging dabei von OK zu TIMEOUT, weil
sie auf `onload = function` wartete; seit 18a besteht sie. Die übrigen
brauchen vor allem Frames oder `window.open`. Seit
`document.write()` schreibt, warteten in
`html/semantics/scripting-1/the-script-element/execution-timing/` gut ein
Dutzend Dateien auf `onload`, statt am fehlenden `document.write` zu
scheitern; seit 18a laufen sie zu Ende.

Mit den Ereignishandlern als Eigenschaften (18a) wechseln 152 Dateien von
TIMEOUT zu OK und eine von ERROR zu OK; sie warteten auf `onload` und
Verwandte. 22 weitere enden jetzt mit ERROR statt TIMEOUT, weil dahinter
eine Schnittstelle fehlt. In `html/webappapis/scripting/events/` bestehen
32 von 119 Untertests (vorher 21). Eine Datei geht zurück:
`processing-model-2/compile-error-in-body-onerror.html` bestand nur, weil
`window.onerror` nichts tat. Sie setzt den Handler über das
Inhaltsattribut `onerror` von `body` auf einen, der sich nicht übersetzen
lässt; seit 18b besteht sie wieder.

Mit den Handlern aus Inhaltsattributen (18b) wechseln 15 weitere Dateien
von TIMEOUT zu OK, vor allem in `dom/events/scrolling/` und bei Modulen,
deren Tests auf `<script onload>` oder `onerror` warten; 6 enden mit
ERROR statt TIMEOUT. Keine Datei besteht weniger Untertests als vorher.
In `html/webappapis/scripting/events/` bestehen 44 von 119 Untertests,
darunter `event-handler-sourcetext.html`, `inline-event-handler-ordering.html`
und die drei `invalid-uncompiled-raw-handler-*`; in `dom/events`
`Body-FrameSet-Event-Handlers.html` ganz (48 statt 24), in `dom/nodes`
`remove-unscopable.html` (Bereich wie `with`). Die Tests mit `click()`
oder `location` scheitern weiter an diesen Schnittstellen.

Mit den Schnittstellen der HTML-Elemente und den spiegelnden Attributen
(19a) bestehen in den Reflexionstests 60.728 von 61.302 Untertests; sieben
der elf Dateien ganz. Was fehlt, ist Verhalten über das Spiegeln hinaus
([m2-dom-bindings.md](m2-dom-bindings.md#spiegelnde-attribute-19a)):
`progress.max` und `meter` mit `double`, `loading` an Medien,
`autocomplete`, `value` und `label` an `option`, `nonce`, die Maße von
`img` und `input` und `type` und `hreflang` an `area`, die HTML nicht
kennt. In den übrigen Bereichen bestehen 408 Untertests mehr, keine Datei
weniger; 17 Dateien wechseln zu OK, vor allem in
`html/semantics/scripting-1/the-script-element/`, weil
`script.type = "module"`, `noModule`, `text` und `crossOrigin` jetzt das
Attribut setzen. `the-template-element/reflect-html-for.html` besteht 365
statt 41 von 403. Drei Dateien enden mit ERROR statt TIMEOUT, ohne einen
Untertest zu verlieren: In `module/errorhandling.html` lädt das Modul mit
falschem MIME-Typ jetzt wirklich als Modul, weil `type` spiegelt; der
Läufer kennt `?pipe=header(…)` nicht und liefert es als Skript, das
dann mit SyntaxError scheitert.

Mit `Attr` und `NamedNodeMap`, `DOMTokenList`, `dataset` und den
Sammlungen des Dokuments (19b, [m2-dom-bindings.md](m2-dom-bindings.md#attr-domtokenlist-und-dataset-19b))
bestehen in den übrigen Bereichen 1.700 Untertests mehr, keine Datei
weniger. `dom/nodes/Element-classlist.html` besteht ganz (1.420 statt
20), ebenso `case.html` (285 statt 200), `attributes-namednodemap.html`,
`Attr-prefix.html` und `Element-setAttributeNodeNS.html`;
`Node-cloneNode.html` besteht 132 statt 5 von 135 und `attributes.html`
65 statt 27 von 67. In `webidl/ecmascript-binding/legacy-platform-object/`
bestehen 17 statt 5 von 23 Untertests, denn sie prüfen ihre Regeln an
`dataset` (mit benanntem Setter und Löscher) und `attributes`, und in
`put-forwards.html` 4 von 11; die übrigen dort brauchen `style`.
`dom/events/element-click.html` lädt jetzt (OK statt ERROR), besteht aber
noch nichts, denn `click()` fehlt (19c). Weiter scheitern Tests, die ein
zweites Dokument anlegen (`document.implementation`, `DOMParser`,
`new Document()`), und Mutation Records. Die eigenen Tests von `dataset`
unter `html/dom/elements/global-attributes/` liegen außerhalb der
gemessenen Bereiche.

Mit `innerHTML` und den `insertAdjacent…()`, den Unterklassen von
`Event` mit `createEvent`, `click()` mit Aktivierung, Fokus und
`location` (19c, [m2-dom-bindings.md](m2-dom-bindings.md#markup-ereignisse-und-interaktion-19c))
bestehen in den übrigen Bereichen 688 Untertests mehr. Am meisten
gewinnen `dom/nodes/Document-createEvent.https.html` (243 statt 0 von
279), `dom/events/Event-dispatch-single-activation-behavior.html` (55
statt 0 von 132; der Rest braucht Absenden und Zurücksetzen von
Formularen), `Event-subclasses-constructors.html` ganz (49 statt 12),
`ChildNode-before.html`, `ChildNode-after.html` und
`ChildNode-replaceWith.html` ganz, die ihre Bäume mit `innerHTML`
bauen, und `insert-adjacent.html` (12 statt 1 von 14). Zehn Dateien
wechseln von ERROR zu OK, etwa `Event-propagation.html`,
`Event-constants.html` und `module/import-meta/import-meta-url.html`,
drei von TIMEOUT zu OK, darunter `Event-dispatch-detached-click.html`.
Vier Dateien gehen im Status zurück, alle erklärt:

- `dom/events/Event-dispatch-click.html` besteht 30 statt 0 von 33
  Untertests, endet aber mit TIMEOUT statt OK: Ein Untertest klickt einen
  Link mit einer `javascript:`-URL und wartet darauf, dass sie läuft;
  das kommt mit der Navigation (Schritt 20). Zwei weitere brauchen das
  Absenden von Formularen (19d).
- `dom/events/Event-timestamp-safe-resolution.html` legt in einer
  Schleife `MouseEvent`s an, bis sich `timeStamp` ändert. Vorher warf
  der Konstruktor; auf der virtuellen Uhr steht die Zeit innerhalb einer
  Task still, also endet die Schleife erst an der Quote, und die Harness
  meldet TIMEOUT. Bestanden war vorher kein Untertest.
- `processing-model-2/compile-error-cross-origin-setInterval.html` und
  `-setTimeout.html` bauen jetzt mit `location` eine URL auf dem Host
  `www1`, den der Läufer nicht ausliefert, und warten auf das Skript von
  dort. Vorher warf schon der Zugriff auf `location`, und die Harness
  meldete OK ohne bestandenen Untertest. Umgekehrt wechseln
  `compile-error-cross-origin.html` und `runtime-error-cross-origin.html`
  von TIMEOUT zu OK.

Zwei Dateien enden mit TIMEOUT statt ERROR, ohne einen Untertest zu
verlieren: `moveBefore/relevant-mutations.html` baut seinen Baum jetzt
mit `innerHTML` und wartet dann auf `moveBefore`, und
`scrolling/scroll-cross-origin-iframes.html` wartet auf Frames.

Mit den Formularelementen (19d, [m2-dom-bindings.md](m2-dom-bindings.md#formulare-19d))
bestehen in den übrigen Bereichen 248 Untertests mehr, keine Datei
weniger. 193 davon kommen aus `html/dom/reflection/reflection-forms.html`
(8.743 statt 8.550), deren Elemente jetzt eigene Schnittstellen haben.
`dom/events/Event-dispatch-single-activation-behavior.html` besteht 102
statt 55 von 132, weil Absenden und Zurücksetzen jetzt als Aktivierung
laufen. Der neue Bereich `html/semantics/forms/` besteht 2.174 statt
622 von 4.825 Untertests. Dort fehlen vor allem benannte Elemente am
`window`, die Gültigkeitsprüfung, `valueAsNumber` und `valueAsDate`,
`stepUp()`, `FormData`, Labels als Aktivierung und das echte Absenden
mit Navigation.

Mit mehreren Dokumenten je Seite (20a, [m2-dom-bindings.md](m2-dom-bindings.md#mehrere-dokumente-20a))
bestehen 4.865 Untertests mehr in 63 Dateien, keine Datei weniger. Viele
Tests unter `dom/nodes/` bauen ihre Bäume mit
`document.implementation` und brachen vorher beim Laden ab: Elf Dateien
wechseln von ERROR zu OK, am meisten bringen `Node-contains.html`
(1.482), `Node-compareDocumentPosition.html` (1.444) und
`Node-properties.html` (726), alle ganz. `DOMImplementation-createDocument.html`
besteht 434 statt 1 von zuvor 2 Untertests, `DOMImplementation-hasFeature.html`
137 statt 1, `DOMImplementation-createDocumentType.html` 82 statt 0 und
`DOMImplementation-createHTMLDocument.html`, `Document-constructor.html`,
`Document-adoptNode.html` und `Document-importNode.html` ganz. Unter
`the-template-element/` besteht `template-content.html` 216 statt 0, dazu
die Tests zum Dokument der Template-Inhalte, soweit sie keine Frames
brauchen. Weiter scheitern Tests, die ein Dokument in einem `iframe`
laden (20c).

Mit `DOMParser`, `XMLSerializer`, Markup in XML-Dokumenten und der Suche
nach Namensräumen (zweiter Teil von 20a, [m2-dom-bindings.md](m2-dom-bindings.md#domparser-und-xmlserializer-20a))
bestehen in den übrigen Bereichen 125 Untertests mehr, keine Datei
weniger. `Node-lookupNamespaceURI.html` besteht 75 statt 0 von 75, die
Selektortests mit Namensräumen in XML laufen jetzt durch
(`ParentNode-querySelector-namespace-tagname-attribute.html` von ERROR zu
OK), und unter `the-template-element/` bestehen die Tests zum Serialisieren
in XHTML-Dokumenten. Der neue Bereich `domparsing/` besteht 265 von 1.928
Untertests, Harness OK in 56 von 84 Dateien; vorher waren es 110 und 54.
Ganz bestehen etwa `DOMParser-parseFromString-xml.html`,
`DOMParser-parseFromString-xml-parsererror.html`,
`DOMParser-parseFromString-html.html` und
`DOMParser-parseFromString-xml-scripting-support-disabled.html`;
`XMLSerializer-serializeToString.html` besteht 31 von 33 (zu den beiden
übrigen siehe m2-dom-bindings.md). Die meisten übrigen Untertests dort
gehören zu Vorschlägen (`tentative/`, Trusted Types, `setHTMLUnsafe()`
und die anderen neuen Methoden für Markup), zu
`createContextualFragment` (Ranges) oder brauchen Frames.

Mit den benannten Elementen am `window` (20b, [m2-dom-bindings.md](m2-dom-bindings.md#benannte-elemente-am-window-20b))
bestehen in den übrigen Bereichen 32 Untertests mehr, keine Datei
weniger. Viele Tests sprechen ihre Elemente über die ID an, als wären sie
Variablen (`select.value`, `form.submit()`), und brachen vorher mit einem
ReferenceError ab. `the-progress-element/progress.html` besteht ganz (11
statt 0), `customizable-select/select-parsing.html` 17 statt 15 von 17,
`compile-event-handler-lexical-scopes-form-owner.html` 3 statt 0 von 4 und
`class-string-named-properties-object.window.js` ganz; elf Dateien
wechseln von ERROR zu OK, acht davon unter `dom/events/scrolling/` und
`the-input-element/`, ohne dort schon etwas zu bestehen. Der neue Bereich
`html/browsers/the-window-object/named-access-on-the-window-object/`
besteht 75 von 94 Untertests, Harness OK in 14 von 18 Dateien; alles
Übrige dort braucht Frames: Namen von Browsing-Kontexten,
`contentWindow` und das Objekt der benannten Eigenschaften eines anderen
Fensters (wie auch `webidl/ecmascript-binding/window-named-properties-object.html`).
Fünf Dateien gehen im Status zurück und eine wechselt von ERROR zu
TIMEOUT, alle ohne bestandenen Untertest vorher oder nachher. Sie kommen
jetzt weiter bis zu dem, was fehlt:

- `form-submission-0/action-encoding.html`,
  `jsurl-form-submit.tentative.html` und
  `form-double-submit-multiple-targets.html` setzen `onload` an einem
  `iframe` und warten darauf (TIMEOUT statt OK, beim letzten statt
  ERROR); das kommt mit den Frames (20c).
- `dom/events/scrolling/scroll-event-not-fired-on-ancestor-style-change.html`
  wartet auf `scrollend` (TIMEOUT statt OK).
- `dom/events/scrolling/scrollend-event-not-fired-on-no-scroll.html` und
  `customizable-select/select-pseudo-open-top-layer.html` scheitern in
  einer Funktion `add_cleanup` an Rollen und `popover`, die es nicht gibt
  (ERROR statt OK).

Mit Fenstern und Frames (erster Teil von 20c,
[m2-dom-bindings.md](m2-dom-bindings.md#fenster-und-frames-20c))
bestehen in den Dateien von vorher 91 Untertests mehr, und keine Datei
besteht weniger. 36 Dateien bestehen mehr, etwa
`webidl/ecmascript-binding/window-named-properties-object.html` (10 statt
0 von 13), `es-exceptions/exceptions.html` (12 von 12 statt TIMEOUT), die
vier `window-onerror-with-cross-frame-event-listeners-*.html`,
`reporterror-cross-realm-method.html` und
`settimeout-detached-iframe.html`; die Zeitgeber mit Rückrufen aus einem
anderen Realm laufen jetzt zu Ende (OK statt TIMEOUT). In
`named-access-on-the-window-object/` sind es 78 statt 75 von 94, weil
Frames dort jetzt unter ihrem Namen stehen. Vorher bestanden dort vier
Untertests nur, weil `contentWindow` fehlte und *undefined* gab wie der
Name, den es noch nicht gab; ohne die Namen der Frames gingen sie
verloren. 18 Dateien gehen im Status zurück, ohne einen bestandenen
Untertest zu verlieren:

- 13 Dateien in `the-template-element/` (über `testInIFrame` aus
  `html/resources/common.js`), `reparent-form-during-planned-navigation-task.html`
  und `remove-initial-about-blankness.window.js` laden eine Datei in ein
  `iframe` und warten auf dessen `load` (TIMEOUT statt OK). Vorher
  scheiterten sie sofort an `contentDocument`, das es nicht gab. Das
  kommt mit dem zweiten Teil von 20c.
- `execution-timing/094.html` und `101.html` schreiben mit `open` und
  `write` in das Dokument eines Frames, was die Seite noch als nicht
  unterstützt meldet (TIMEOUT statt OK), ebenso im zweiten Teil.
- `module/inactive-context-import.html` besteht seinen Untertest jetzt,
  endet aber mit ERROR: Der dynamische Import im entfernten Frame wird
  abgelehnt, und `unhandledrejection` kommt noch immer an das oberste
  Fenster, wo testharness.js es als Fehler zählt.

Mit Dokumenten in Frames (zweiter Teil von 20c,
[m2-dom-bindings.md](m2-dom-bindings.md#fenster-und-frames-20c))
bestehen 1.684 Untertests mehr und Harness OK in 259 Dateien mehr; 309
Dateien bestehen mehr oder enden mit besserem Status. Die größten Gewinne kommen von Tests, die ihre
Fälle aus einer Datei in einem `iframe` lesen: `Element-matches.html` und
`Element-webkitMatchesSelector.html` (je 665 von 669 statt TIMEOUT),
`DOMParser-parseFromString-url*.html` und
`Document-characterSet-normalization-1.html`; dazu die meisten Tests mit
`document.open` in einem Frame (im Bereich
`dynamic-markup-insertion` 161 statt 74 Untertests) und `promise-job-detached-iframe.html` (14 von
14). Die 18 Rückschritte aus dem ersten Teil sind bis auf zwei behoben:
die 13 Tests in `the-template-element/` bestehen ganz,
`remove-initial-about-blankness.window.js`, `execution-timing/101.html`
und `module/inactive-context-import.html` sind OK.
`execution-timing/094.html` lädt ein Skript aus einer `data:`-URL, und
`reparent-form-during-planned-navigation-task.html` wartet auf eine
Navigation durch ein Formular (20d). Drei Untertests gehen verloren, alle
Scheinerfolge, und drei Dateien gehen nur im Status zurück:

- `iframe-loading-lazy-in-scroller-far.html` und
  `iframe-loading-lazy-adopt-lazy-iframe-from-script-disabled-document.html`
  erwarten, dass ein `iframe` mit `loading="lazy"` außerhalb des
  Viewports nicht lädt. Ohne Layout lädt jeder Frame sofort; vorher
  bestanden sie, weil kein Frame lud. Sieben andere Tests für
  `loading="lazy"` im sichtbaren Bereich bestehen dafür jetzt.
  `iframe-loading-lazy-in-scroller-horizontal-far.html` endet aus
  demselben Grund mit ERROR statt OK (1 von 1 bleibt).
- `global-object-implicit-this-value.any.js` ruft den Setter von
  `window.name` mit `document.all` auf, das es noch nicht gibt; mit
  *undefined* als `this` nimmt WebIDL das globale Objekt, also wirft er
  nicht. Vorher fehlte `name`, und der TypeError kam vom Zugriff auf den
  fehlenden Deskriptor.
- `form-data-set-usv.html` und `navigation-unload-form-submit.html`
  warten jetzt auf das `load` eines Frames nach dem Absenden eines
  Formulars (TIMEOUT statt OK, ohne bestandenen Untertest vorher); das
  kommt mit der Navigation (20d).

Mit `postMessage`, `MessageEvent` und `structuredClone` (dritter Teil von
20c, [m2-dom-bindings.md](m2-dom-bindings.md#fenster-und-frames-20c))
bestehen 33 Untertests mehr und Harness OK in 11 Dateien mehr; 35 Dateien
bestehen mehr oder enden mit besserem Status. Am meisten gewinnen
`messageevent-constructor.https.html` (5 von 9 statt 0; es fehlen
`MessageChannel` und Service Worker), die Tests für `sandbox` im Bereich
`the-iframe-element`, deren Frames ihr Ergebnis per Nachricht melden,
vor allem, dass Skripte mit `allow-scripts` laufen (einige bestehen nur,
weil es das Geblockte, etwa `XMLHttpRequest`, noch nicht gibt), und
`Document-createEvent.https.html` mit `MessageEvent` (249 statt 243 von
279). Zwei Untertests gehen verloren, beide Scheinerfolge, und fünf
Dateien gehen nur im Status zurück, alle wegen Dingen, die noch fehlen:

- `sandbox_005.htm` und der zweite Untertest von
  `sandbox-ascii-case-insensitive.html` erwarten, dass in einem Frame mit
  `sandbox` ohne `allow-scripts` keine Skripte laufen und also keine
  Nachricht kommt. `sandbox` gibt es noch nicht; vorher bestanden sie,
  weil `postMessage` fehlte.
- Die vier `iframe_sandbox_block_modals-*.html` rufen im Frame `alert`,
  `confirm`, `prompt` und `print` auf und warten auf die Antwort per
  Nachricht; ohne die Dialoge kommt keine (TIMEOUT statt OK, 0 von 1
  wie vorher, als schon `postMessage` scheiterte).
  `two-sandboxed-iframes.https.html` schickt ein `WebAssembly.Module`,
  das es noch nicht gibt, und endet ebenso mit TIMEOUT statt OK (0 von
  1).

Mit Navigation, `History` und den Ereignissen beim Entladen (erster Teil
von 20d, [m2-dom-bindings.md](m2-dom-bindings.md#navigation-20d-1))
bestehen 298 Untertests mehr und Harness OK in 17 Dateien mehr; 132
Dateien bestehen mehr oder enden mit besserem Status. Am meisten gewinnen
`beforeunload-canceling.html` (22 von 22 statt 3 von 5),
`no-browsing-context.window.js` für `Location` (42 statt 16 von 46), die
beiden `DOMParser-parseFromString-url-*pushstate.html` (je 27 von 45
statt ERROR), `iframe_javascript_url_in_src.htm` (15 von 15 statt
TIMEOUT) und die Tests für `pushState`, `replaceState`,
`javascript:`-URLs, `unload` und das Ziel von Links. Zwei Untertests
gehen verloren, 37 Dateien gehen nur im Status zurück, und vier enden
mit anderem Status:

- `iframe_sandbox_navigate_ancestor-1.html` bestand nur, weil die
  Navigation des Elternfensters vorher scheiterte; ohne `sandbox` gelingt
  sie jetzt, und die erwartete Nachricht kommt nie (TIMEOUT statt OK).
  Umgekehrt besteht `iframe_sandbox_navigate_history_go_back.html` jetzt
  nur, weil `back()` nicht zurückgeht.
- `location-protocol-setter-non-broken.html` setzt in fünf Frames nach
  jedem `load` `location.protocol` auf ein Schema, das sich an einer
  HTTP-URL nicht setzen lässt. Dann navigiert der Frame nach der
  Spezifikation zur selben URL, lädt neu und bekommt wieder `load`. Auf
  der virtuellen Uhr geschieht das ohne Pause, und jedes Neuladen legt
  einen Realm an, bis der Heap des Läufers (64 MiB) voll ist (ERROR statt
  OK; der Untertest für `file`, der nicht navigiert, geht verloren). Mit
  dem Heap des Browsers hielte vorher die Grenze von 256 Fenstern an.
  Helfen würde ein Speicher, der Realms alter Fenster freigibt.
- Die übrigen Dateien, vor allem in `history-traversal/`,
  `overlapping-navigations-and-traversals/` und `the-history-interface/`,
  warten jetzt auf die Rückkehr im Verlauf mit `popstate`, auf die
  Navigation API, auf `URL`, auf das Absenden von Formularen (20d-2) oder
  auf `sandbox` (meist TIMEOUT statt OK, ohne bestandenen Untertest
  vorher); vorher endeten sie früher, weil `history` oder die Navigation
  fehlte.

Mit dem Absenden von Formularen (20d-2a,
[m2-dom-bindings.md](m2-dom-bindings.md#absenden-von-formularen-20d-2a))
bestehen 31 Untertests mehr und Harness OK in 37 Dateien mehr; 40
Dateien bestehen mehr oder enden mit besserem Status, keine geht zurück.
Am meisten gewinnen `form-submission-algorithm.html` (8 statt 1 von 11),
`url-encoded.html` (3 von 3), `action-encoding.html`,
`request-submit-activation.html`, `button-submit-children.html` und die
Tests, die beim Absenden die Kinder einer Schaltfläche entfernen, und die
Fragmente und `javascript:`-URLs unter
`navigating-across-documents/`, die ein Formular absenden. Dass so viele
Dateien jetzt OK mit 0 bestandenen Untertests enden statt mit TIMEOUT,
liegt an dem, was noch fehlt: Die meisten lesen das Ergebnis mit `URL`
und `URLSearchParams` aus der Adresse des Frames (`form-double-submit-*`,
`form-submit-action.html`, `image-click-form-data.html`,
`hidden-charset-case-sensitive.html` und `wrap-enumerated-…`), andere
brauchen `FormData` und `formdata` (20d-2b) oder ein Skript auf dem
Server, das den Körper von POST zurückgibt (`form-data-set-usv.html`,
`form-data-set-empty-file.window.js`). Die drei `dirname-*.html` enden
deshalb mit ERROR statt TIMEOUT, weiter ohne bestandenen Untertest. In
`form-submission-algorithm.html` fehlen `formdata` und die Prüfung der
Gültigkeit mit `invalid`.

Mit `FormData`, `formdata`, `Blob` und `File` (20d-2b,
[m2-dom-bindings.md](m2-dom-bindings.md#formdata-blob-und-file-20d-2b))
kommen drei Bereiche dazu: `FileAPI/blob` (260 von 295), `FileAPI/file`
(63 von 173) und `xhr/formdata` (77 von 81). In den alten Bereichen
bestehen 54 Untertests mehr und Harness OK in 5 Dateien mehr; 16
Dateien bestehen mehr oder enden mit besserem Status, keine geht zurück.
Dazu gehören `FormDataEvent.window.js` (2 von 2),
`constructing-form-data-set.html` (OK 10 statt ERROR 2 von 13),
`newline-normalization.html` (8 statt 0 von 12), `form-requestsubmit.html`
(OK statt ERROR) und drei Dateien in `webidl/ecmascript-binding/` und
`eventhandler-cancellation.html`, die `Blob` als Beispiel einer
Schnittstelle nehmen. `form-submission-algorithm.html` kommt auf 10 von
11; es fehlt `invalid`. Dass `newline-normalization.html` jetzt besteht,
liegt auch daran, dass `textarea` seinen Wert mit LF in die
Eintragsliste gibt. `multipart-formdata.window.js`, `text-plain.window.js`
und `urlencoded2.window.js` enden jetzt mit OK bei 0 von 62 statt
ERROR: Sie lesen den Körper von POST über ein Skript auf dem Server.
Was sonst fehlt: `TextEncoder` (`Blob-array-buffer`, `Blob-bytes`),
`MessageChannel` zum Ablösen eines Puffers, `FileReader`, Streams
(`Blob-stream`, `Blob-textStream`), `DataTransfer` und die Skripte auf
dem Server, die die Dateien in `send-file-form*` zurückschicken.

Mit `URL` und `URLSearchParams` (21a,
[m2-dom-bindings.md](m2-dom-bindings.md#url-und-urlsearchparams-21a))
und den vier URI-Funktionen der Engine (`encodeURI`, `decodeURI` und die
beiden für Komponenten) kommt der Bereich `url` dazu: Harness OK in 30
von 32 Dateien, 478 von 563 Untertests. Dort fehlt vor allem `fetch`:
Elf Dateien laden ihre Testdaten als JSON mit `fetch` und bestehen
deshalb nichts (`urltestdata.json`, `urltestdata-javascript-only.json`
und `setters_tests.json` laufen dafür in einem Test von `mb-web` über die
Bindings ohne Fehler durch), `urlencoded-parser.any.js` verliert 70
Untertests an `Request` und `Response`, und `idlharness.any.js` endet
mit ERROR. `javascript-urls.window.js` besteht 3 von 6, weil eine neuere
Navigation eine wartende `javascript:`-URL ablöst (die Abweichung aus
20d-1), und `data-uri-fragment.html` läuft in die Zeitgrenze, weil Frames
keine `data:`-URLs laden. In den alten Bereichen bestehen 207 Untertests
mehr und Harness OK in 50 Dateien mehr; 60 Dateien bestehen mehr, keine
weniger. Am meisten gewinnen die Dateien, die das Ergebnis mit `URL` und
`URLSearchParams` aus der Adresse eines Frames lesen
(`form-double-submit-*`, `form-submit-action.html` und die vier
`dirname-*.html`) oder sie mit `new URL` vergleichen
(`initial-empty-document/`, `promise-job-incumbent.html`), dazu
`location-protocol-setter.html` mit 47 von 48, das `encodeURI` braucht,
und vier Dateien in `webidl/ecmascript-binding/`, die `URLSearchParams`
als Beispiel einer Schnittstelle mit Iterator nehmen. 27 Dateien enden jetzt
mit TIMEOUT statt OK, weiter ohne bestandenen Untertest, und zwei weitere
mit TIMEOUT und einem bestandenen statt keinem: Vorher scheiterten sie
sofort, weil `URL` oder `encodeURIComponent` fehlte; jetzt warten sie auf
Frames anderer Herkunft, auf Ersetzungen des Servers wie `{{GET[code]}}`
in `replace-before-load/resources/code-injector.html` oder auf Skripte des
Servers.

Mit `TextEncoder` und `TextDecoder` (21b,
[m2-dom-bindings.md](m2-dom-bindings.md#textencoder-und-textdecoder-21b))
kommt der Bereich `encoding` dazu: Harness OK in 148 von 152 Dateien,
1.139.305 von 1.139.864 Untertests. Die 104 Dateien unter
`legacy-mb-japanese/`, `legacy-mb-korean/`, `legacy-mb-schinese/` und
`legacy-mb-tchinese/` brauchen die beiden Schnittstellen nicht: Sie
prüfen jedes Zeichen der Kodierungen von `mb-encoding` über Dokumente mit
`<meta charset>` in Frames, Formulare mit `accept-charset` und Adressen
in Links und bestehen 1.127.746 von 1.127.747 Untertests. Es fehlt nur
`iso2022jp-encode-form-errors-stateful.html`, das eine `data:`-URL in
einem Frame und `escape` braucht, das der Engine fehlt (Annex B).
`euckr-encode-form-errors-han.html` besteht alle 23.097 Untertests und
endete nach 21b trotzdem mit ERROR, weil der Heap voll schien: Der Läufer kennt keine
`<meta name="variant">`, also laufen alle 24 Teile der Datei in einer
Seite, mit 59 Realms zu je rund 400 KB; nach dem letzten sind rund 57
der 64 MiB belegt. Nach 21c bestand sie, mit dem ersten Stand von 21c-2 wieder
nicht. Die Ursache fand sich in 21c-2: Ob eine neue Zeichenkette ins
Budget passt, prüfte mb-js gegen alle belegten Zellen, auch tote seit der
letzten vollen Sammlung, und je nachdem, wann diese zuletzt lief,
scheiterte auch eine winzige (hier die Flags eines regulären Ausdrucks).
Seit 21c-2 sammelt die Prüfung erst voll, bevor sie scheitert, wie jede
Anforderung im Heap; ein Test in `mb-js`
(`strings_fit_after_dead_cells_are_collected`) prüft das. Mit dem ersten
Stand von 22a, dessen Realms etwas größer sind, scheiterte sie wieder,
diesmal in `join()`: Die Puffer in Rust, aus denen `Array.prototype.join`,
`toBase64()` und `toHex()` ihre Zeichenketten bauen, prüften noch gegen
alle belegten Zellen. Seit 22a sammeln auch sie erst voll
(`join_and_to_hex_fit_after_dead_cells_are_collected`). So rechnen noch
die Rahmen für den Speicher regulärer Ausdrücke und von
BigInt-Rechnungen; das folgt in einem eigenen Schritt. Die Datei
bleibt ein Kandidat für Varianten. In den übrigen 48 Dateien bestehen 11.567 von 12.117 Untertests,
die Tests von `TextDecoder` und `TextEncoder` selbst bis auf diese: 72
brauchen `SharedArrayBuffer`, den die Seiten nicht haben, weil sie nicht
*cross-origin isolated* sind (die geteilten Puffer prüfen dafür die
Tests der Laufzeit in `mb-js`), und einer `MessageChannel` zum Ablösen
eines Puffers. Sonst fehlen `XMLHttpRequest` (194 Untertests in
`single-byte-decoder.any.js`, das jede Kodierung auch über XHR
dekodiert, `unsupported-encodings.any.js` und
`replacement-encodings.any.js`), Programme des Servers (168 in `single-byte-decoder-iframe.window.js`,
drei in `json-document-utf8.html`), Streams (die
13 Dateien unter `streams/` mit 111 Untertests) und `fetch` für
`idlharness.any.js`. `sniffing.html` scheitert, weil ein Dokument ohne
Kodierung als UTF-8 gelesen wird statt als windows-1252.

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

In der Shell:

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

Im Dokument:

- Kein `variant=` und keine `<meta name="variant">`; jede Datei läuft
  einmal, ohne Anfrage in der URL.
- Keine Rückkehr im Verlauf, kein anderes Dokument im obersten Fenster,
  keine neuen Fenster, kein `sandbox`, kein `MessageChannel`, kein
  `fetch`, keine Dialoge wie `alert`; Tests, die mehr brauchen, laufen in
  die Zeitgrenze oder scheitern.
- Keine Programme des Servers (`*.py`), keine Ersetzungen (`.sub.`), kein
  `?pipe=`, kein HTTPS: Dateien mit `.https.` laufen über `http`.
- Kein `SharedArrayBuffer`, denn die Seiten sind nicht *cross-origin
  isolated*; kein `XMLHttpRequest` und keine Streams.
- Keine Seiten aus SVG (`*.svg`), weil das `script` von SVG noch nicht
  läuft.
- testdriver.js ist da, aber ohne Treiber für Eingaben.

## Anschluss

Für beide Läufer wären `variant=`, die Ersetzungen des Servers und für die
Shell Dateien für Module als Modul die nächsten Schritte, im Dokument dazu
`fetch`, die Rückkehr im Verlauf und Seiten aus SVG, wenn `mb-web`
sie kann.
