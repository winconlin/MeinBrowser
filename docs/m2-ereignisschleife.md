# M2: Realm mit `Window`, Ereignisschleife und Skripte im Dokument (Schritte 17b bis 17f)

Eine Seite in `mb-web` kann ihre Skripte ausführen. Sie hat dann einen
eigenen Agent von `mb-js` mit einem Realm, dessen globales Objekt `Window`
ist, und eine Ereignisschleife nach HTML (Abschnitt 8.1.7) mit Tasks,
Microtask-Checkpoints und Zeitgebern. Der HTML-Parser hält an jedem
`script` an, und die Seite führt es aus, wie *prepare the script element*
es sagt (Abschnitt 4.12.1.1). Der Code steht in
`crates/mb-web/src/script.rs` und `script/`, das Binding von `Window` in
`crates/mb-web/src/bindings/window.rs`, der fortsetzbare Parser in
`crates/mb-html/src/tree_builder.rs` (`DocumentParser`). Was Skripte
seit 17d vom Dokument sehen, und die Ereignisse, die der Browser feuert,
beschreibt [m2-dom-bindings.md](m2-dom-bindings.md).

## Benutzung

```rust
let mut page = Page::load_with_scripts(url, fetch, PAGE_BYTES, Scripting::default())?;
// Tasks, die jetzt anstehen; danach, wann wieder etwas ansteht.
let next: Option<f64> = page.run_tasks();
// Oder bis nichts mehr ansteht oder das Nächste nach 5 s käme.
page.run_until_idle(5_000.0);
let (reports, dropped) = page.script_reports();
// Wie weit das Dokument ist: Loading, Interactive oder Complete.
let readiness = page.ready_state();
// Ein Skript im Fenster der Seite, das Ergebnis als Text (für Läufer).
let title: Option<String> = page.evaluate("document.title");
```

- `Page::load` und `Page::load_within` bleiben ohne Skripte, also auch der
  Läufer der Referenztests. Das Programm `meinbrowser` lädt Seiten seit
  17c mit `Scripting::default()`, also mit der Uhr des Systems. Es führt
  die Tasks der Seite aus, solange kein Auftrag zum Zeichnen wartet, und
  wartet sonst höchstens bis zur nächsten Task. Die Berichte erscheinen
  auf der Standardfehlerausgabe.
- Mit Skripten liest der HTML-Parser mit *scripting flag*
  (`ScriptingMode::Normal`), also ist `noscript` Rohtext, und
  `@media (scripting)` trifft zu (`Device::scripting` in `mb-style`), was
  `noscript` im Stylesheet des Browsers verbirgt.
- Hat eine Seite kein Skript, das läuft, entsteht kein Agent. Das merkt
  kein Skript, denn keins läuft.
- `Page::evaluate` (seit 17e) wertet ein klassisches Skript mit einer
  eigenen Quote einer Task aus, die nicht zur Quote der Seite zählt
  (`Scripting::page_steps`), und gibt Zeichenketten, Zahlen und Wahrheitswerte als
  Text zurück, andere Werte als ihre Art, eine Ausnahme als ihre Meldung.
  Mikroaufgaben, die es anstößt, laufen erst nach der nächsten Task. Der
  Läufer der WPT liest damit die Ergebnisse von testharness.js
  ([m2-wpt-testharness.md](m2-wpt-testharness.md#im-dokument-schritt-17e)).

## Skripte im Dokument

Der Parser (`mb_html::DocumentParser`) gibt nach jedem End-Tag eines
HTML-`script` die Kontrolle ab (`Pause::Script`), mit dem Dokument im
Zustand bis dahin. Die Seite macht dann einen Microtask-Checkpoint, wie der
Baumaufbau es an dieser Stelle sagt, und ruft *prepare the script element*
(`script/element.rs`). Seit 20c hält er auch nach jedem Token an, mit dem
ein Element in das Dokument kam, dessen Schritte nach dem Einfügen jetzt
laufen (`Pause::Connected`, beim Schreiben `Written::Connected`), etwa ein
`iframe`, das sein Fenster und `load` bekommt, bevor das Markup danach im
Dokument steht. Zieht ein vorbereitetes Skript bis zu seiner Ausführung in
ein anderes Dokument, läuft es nicht (*preparation-time document*).

Seit 20c-2 gilt alles in diesem und den nächsten beiden Abschnitten für
jedes Fenster: Ein Frame, der ein Dokument lädt, parst es in der Task
seiner Navigation wie die Seite ihres, und Parser, `defer`- und
`async`-Skripte, `DOMContentLoaded` und `load` gehören dem Fenster
(`Task::ContentLoaded`, `Task::Load` und `Task::Reopened` tragen seine
Nummer). `load` eines Fensters wartet zudem auf jeden Frame darin, der
noch navigiert oder lädt; danach kommt `load` an dessen `iframe`
([m2-dom-bindings.md](m2-dom-bindings.md#fenster-und-frames-20c)).

Seit 20d-1 trägt `Task::Navigate` die Nummer des Fensters und wie die
Navigation den Verlauf ändert; vor dem neuen Dokument bekommt das alte
`pagehide` und `unload`, und nach `load` kommt `pageshow`. Eine
`javascript:`-URL hat ihre eigene Task (`Task::JavascriptUrl`): Ihr
Quelltext läuft als klassisches Skript im Realm des Fensters mit dem
Checkpoint danach; ein String als Ergebnis wird in derselben Task das
neue Dokument. Wann eine Navigation beginnt, steht in
[m2-dom-bindings.md](m2-dom-bindings.md#navigation-20d-1).

Seit 20d-2a beginnt das Absenden eines Formulars seine Navigation in
eigener Task (`Task::PlannedNavigation`, *planned navigation*). Sie
trägt nur das Formular und eine Nummer; die Fenster von Formular und
Ziel, das Dokument des Formulars, die Anfrage und wie sie den Verlauf
ändert, hält der Host je Formular. Ein neues Absenden desselben
Formulars ersetzt das mit einer neuen Nummer und gibt die alte Anfrage
frei, und die alte Task tut dann nichts; ebenso, wenn das Zielfenster
vorher auf anderem Weg navigiert oder das Fenster des Formulars ein
anderes Dokument zeigt
([m2-dom-bindings.md](m2-dom-bindings.md#absenden-von-formularen-20d-2a)).

Seit 21d liest der XML-Parser (`mb_xml::DocumentParser`) Dateien mit
den Endungen `.xml`, `.xhtml`, `.xht` und `.svg`, als Seite wie in einem
Frame. Er hält ebenso nach jedem HTML-`script` an (`Pause::Script`, nach
dem End-Tag oder einem `<script/>`) und nach jedem Element mit Schritten
nach dem Einfügen (`Pause::Connected`), und dann geschieht dasselbe wie
beim HTML-Parser. Den Parser leiht die Seite nicht aus
(`Scripts::run_parser_script_steps` statt `run_parser_script`), denn
`document.write()` und `open()` werfen in XML-Dokumenten. Neu zu parsen
gibt es nichts, weil die Kodierung vor dem ersten Element feststeht. Ein
fataler Fehler beendet das Parsen wie das Dateiende; dann zeigt das
Dokument nur noch die Meldung
([m2-dom-bindings.md](m2-dom-bindings.md#xml-dokumente-21d)).

- Es läuft ein `script` im Dokument mit Quelltext oder `src`, dessen
  `type` und `language` es klassisch machen, ohne `nomodule`, und mit
  einem alten `for` und `event` nur für `window` und `onload`, dazu jedes
  `type=module` und jede eingebettete `type=importmap`. Ein
  `script` in einem `template` hängt nicht im Dokument und läuft erst,
  wenn ein Skript es oder eine Kopie ins Dokument bringt; ein `script`
  ohne End-Tag am Ende der Datei meldet der Parser nicht. Seit 17d laufen
  auch Skripte, die ein Skript einfügt
  ([m2-dom-bindings.md](m2-dom-bindings.md)).
- Wann ein klassisches Skript läuft:

  | Skript | Wann |
  | --- | --- |
  | eingebettet, auch mit `defer` oder `async`, die dort nichts bedeuten | sofort, der Parser wartet |
  | extern ohne `defer` und `async` | sobald es geladen ist, der Parser wartet |
  | extern mit `defer` | nach dem Parsen, in Dokumentreihenfolge |
  | extern mit `async`, auch zusammen mit `defer` | in einer eigenen Task |
  | Modul ohne `async`, eingebettet oder extern | nach dem Parsen, in Dokumentreihenfolge mit den `defer`-Skripten |
  | Modul mit `async` | in einer eigenen Task |
  | Importmap | sofort |

- Externe Skripte holt die Seite mit derselben Funktion und demselben
  Budget wie Stylesheets und Bilder, also bisher nur aus lokalen Dateien
  und sofort. Dekodiert wird mit der Kodierung aus `charset`, sonst mit der
  des Dokuments; eine BOM geht beiden vor. Ein `async`-Skript ist damit
  gleich geladen, aber seine Task läuft erst nach dem Parsen.
- Nach dem Parsen (*the end*) ist das Dokument `interactive`, dann laufen
  die `defer`-Skripte. Danach kommt eine Task für `DOMContentLoaded`;
  sobald sie gelaufen ist und kein `async`-Skript mehr wartet, eine Task
  für `load`, die das Dokument `complete` macht. `Page::ready_state` gibt
  den Stand; ohne Skripte ist eine Seite gleich `complete`. Seit 17d
  kommen dabei `readystatechange`, `DOMContentLoaded` und `load`, und ein
  `script` bekommt `load` oder `error`
  ([m2-dom-bindings.md](m2-dom-bindings.md)).
- Findet der Parser erst nach den ersten 1024 Bytes ein `meta` mit einer
  anderen Kodierung (*change the encoding*), beginnt er von vorn, mit
  einem neuen Dokument und einem neuen Agent. Skripte davor laufen dann
  ein zweites Mal, wie wenn ein Browser die Seite dafür neu lädt.
- Das globale Objekt hat keinen `SharedArrayBuffer`, wie in den Browsern
  auf einer Seite, die nicht *cross-origin isolated* ist (COOP und COEP
  kommen mit dem Netz in M3). `Atomics` bleibt.

## `document.write` (17f)

Seit 17f schreiben `document.write()` und `writeln()` in den Eingabestrom,
solange der Parser läuft (HTML, Abschnitt 8.4.3, *document write steps*).
Der Code steht in `crates/mb-web/src/script/parser.rs`, die Einfügestelle
in `mb_html::DocumentParser`.

- Am Ende eines `script` leiht die Seite den Parser dem Host
  (`ParserSlot`), solange das Skript läuft. Der Parser führt die
  Einfügestelle (*insertion point*) und das *script nesting level*:
  `enter_script` legt die alte Einfügestelle beiseite und setzt die neue
  vor das nächste Zeichen, `leave_script` stellt die alte wieder her.
  Geschriebenes kommt vor die Einfügestelle, und eine alte Einfügestelle
  dahinter rückt mit; so steht, was ein Skript innen schreibt, vor dem,
  was eins außen danach schreibt.
- Danach verarbeitet der Parser die Eingabe bis zur Einfügestelle
  (`resume_to_insertion_point`). Der Tokenizer hält dort an, auch mitten
  in einem Token, und wartet, wenn er vorausschauen muss und das
  Vorhandene der Anfang dessen ist, was er sucht (`<!-`, `<!DOCTYP`,
  `&am`). Die Zeichen liegen in einem Lückenpuffer, damit nicht jedes
  Schreiben den Rest des Dokuments verschiebt.
- Endet im Geschriebenen ein `script`, steigt das *script nesting level*,
  und das Skript wird vorbereitet. Ein eingebettetes klassisches läuft
  gleich, mit der Quote, die gerade gilt, und ohne Microtask-Checkpoint,
  denn außen läuft noch JavaScript. Ein externes ohne `defer` und `async`
  wird das *pending parsing-blocking script*: Das Schreiben kehrt zurück
  (*parser pause flag*), weiteres Schreiben wird nur angehängt, und wenn
  das äußerste Skript fertig ist, führt die Seite es mit eigener Quote aus,
  die Einfügestelle vor dem nächsten Zeichen. `defer`, `async`, Module und
  Importmaps aus dem Geschriebenen gehen dieselben Wege wie aus dem
  Dokument; die Liste für nach dem Parsen hält dafür der Host.
- Geschriebenes kostet einen Arbeitsschritt je Codeeinheit und
  2 Bytes je Codeeinheit aus `dom_bytes`, denn der Eingabestrom gibt nichts
  frei. Diese Bytes bekommt die Seite auch nicht zurück, wenn ein Skript
  später Daten freigibt (`charge_written_bytes`): Sonst ließe sich der
  Eingabestrom mit Schreiben und Leeren eines Textknotens ohne Grenze
  füllen. Der Parser verarbeitet höchstens 4.096 Zeichen am Stück und hält
  auch nach dem Token an, mit dem die neuen Knoten so viel belegen wie
  4.096 Knoten ohne Text (wie bei `innerHTML`, siehe
  [m2-dom-bindings.md](m2-dom-bindings.md)); danach
  bezahlt das Schreiben die neuen Knoten aus `dom_bytes` und einen
  Schritt je 16 Knoten, dazu, was ältere Knoten dazubekamen: Text an einem
  Textknoten und Attribute an `html` und `body`
  (`DocumentParser::take_growth`). Bricht das Schreiben an einer Grenze ab
  oder wartet ein blockierendes Skript, bleibt der Rest im Eingabestrom,
  und die Seite parst ihn nach dem Skript wie das Dokument.
- Was der Parser aus Geschriebenem anlegt, zählt auch gegen seine eigene
  Grenze (`Scripting::parser_bytes`), seine Arbeit gegen seine
  Arbeitsgrenze. Erreicht er eine davon, verwirft er den
  Rest der Eingabe: Ein Parser von `document.open()` endet dann wie nach
  `close()`, der Parser der Seite, sobald das Skript fertig ist, und
  Skripte danach laufen nicht mehr.
- Nach dem ersten Schreiben ist die Kodierung sicher: Ein `meta` mit einer
  anderen Kodierung lässt den Parser dann nicht mehr von vorn beginnen,
  wie Browser ein `meta` im Geschriebenen übergehen. Ein CR am Ende eines
  Aufrufs und ein LF am Anfang des nächsten ergeben zwei Zeilenumbrüche.
- Ohne Einfügestelle, also nach dem Parsen, öffnet `document.write()` das
  Dokument neu (nächster Abschnitt).

## `document.open` und `close` (17f)

Seit dem zweiten Teil von 17f gibt es `document.open()` und `close()`
(HTML, Abschnitte 8.4.1 und 8.4.2, *document open steps* und *document
close steps*), ebenfalls in `script/parser.rs`.

- `open` mit höchstens zwei Argumenten gibt das Dokument zurück. Läuft
  gerade ein Skript des Parsers (*script nesting level* über 0), geschieht
  sonst nichts. Andernfalls verlieren alle Knoten im Baum und das Fenster
  ihre Listener und seit 18a ihre Ereignishandler (*erase all event
  listeners and handlers*), das Dokument verliert seine Kinder (*replace
  all* mit nichts) und den Quirks-Modus, und ein neuer Parser
  (*script-created parser*) kommt in den Slot, die Einfügestelle am Ende
  seiner leeren Eingabe. Der Zustand wird `loading`, mit
  `readystatechange`. Knoten außerhalb des Baums behalten ihre Listener.
  Welche Handler aus Attributen von `html`, `body` und `frameset` schon
  gelten, vergisst der Host (18b); die des neuen `body` gelten, bevor
  wieder JavaScript läuft, wie nach jeder Pause des Parsers.
- `write` ohne Einfügestelle ruft dieses `open` auf, außer während ein
  externes klassisches Skript oder ein Modul läuft: Der Host zählt dann
  den *ignore-destructive-writes counter* hoch, und das Schreiben tut
  nichts. Ein `async`- oder `defer`-Skript nach dem Parsen kann das
  Dokument also nicht löschen, ein Zeitgeber oder ein Listener schon.
- Was ein Skript danach schreibt, verarbeitet der neue Parser wie oben bis
  zur Einfügestelle, mit denselben Kosten. Ein externes blockierendes
  Skript im Geschriebenen läuft gleich, wenn außen kein Skript des
  Parsers läuft (Modus „text“, `</script>`, Zweig „Otherwise“); danach ist
  die Einfügestelle undefiniert, und der Parser verarbeitet weiter bis zum
  Ende der Eingabe. Ein weiteres `write` öffnet dann wieder neu.
- `close` gibt nur einem Parser von `open` sein explizites Dateiende; ohne
  einen solchen geschieht nichts, auch während das Dokument noch aus dem
  Netz geparst wird. Wartet kein Skript, verarbeitet der Parser alles und
  kommt zu *the end*: Er gehört nicht mehr zum Dokument, und der Zustand
  wird gleich `interactive`. Eine Task danach (`Task::Reopened`) setzt
  `DOMContentLoaded` und `load` zurück und führt die `defer`-Skripte aus,
  dann kommen beide Ereignisse wie nach dem ersten Parsen.
- Stand die Task für `load` des alten Dokuments schon an, als `open` kam,
  kommt sie trotzdem (*the end*, Schritt 8, wird nicht zurückgenommen):
  Sie setzt den Zustand auf `complete` und trifft die neuen Listener.
- Ein `open`, das in einem Listener für `readystatechange` wieder `open`
  und `close` aufruft, ergibt eine Kette von Tasks ohne Ende, wie in einem
  Browser; die Grenze sind die `page_steps`. Ruft sich
  `write` über geschriebene Skripte immer tiefer auf, endet das an der
  Tiefe der Aufrufe in `mb-js` mit `RangeError`.
- Für ein Dokument, das kein HTML ist, werfen `open`, `close` und `write`
  `InvalidStateError`. Die Herkunft ist immer die des Fensters. Seit
  20c-2 hält `open` eine Navigation des Frames an, die noch auf ihre Task
  wartet (*stop loading*), und gibt dem Dokument die URL des Dokuments,
  mit dessen Skript JavaScript betreten wurde, ohne Fragment.
- Nicht unterstützt (Bericht `Unsupported`): `open` mit drei Argumenten,
  also `window.open`, und `open`, während das Dokument aus dem Netz
  geparst wird, aber keines seiner Skripte läuft, etwa aus einem Skript,
  das ein DOM-Algorithmus an einer Pause des Parsers einfügt. Diesen
  Parser abzubrechen (*abort*) fehlt noch.

## Module und Importmaps

Der Code steht in `script/modules.rs` (Modulkarte, HostLoadImportedModule,
Laden eines Graphen), `script/import_map.rs` (HTML, Abschnitt 8.1.5) und
`script/json.rs`, einem kleinen JSON-Parser ohne den Heap von `mb-js`.

- Ein Modulskript lädt seinen Graphen schon beim Vorbereiten, also mit
  der Importmap, die bis dahin gilt, und läuft später. Jedes Modul steht
  einmal in der Modulkarte, nach seiner URL mit Fragment und seiner Art,
  und läuft höchstens einmal. Seit 20c-2 hat jedes Fenster seine eigene
  Modulkarte und Importmap, und ein neues Dokument im selben `Window`
  beginnt mit leeren.
- Ein Bezeichner wird über die Importmap aufgelöst (*resolve a module
  specifier*), relativ zur URL des importierenden Moduls; ein
  eingebettetes Modul und `import()` aus einem klassischen Skript nehmen
  die Basis-URL des Dokuments. Was aufgelöst ist, merkt sich das Fenster
  (*resolved module set*). Mehrere Importmaps werden zusammengeführt
  (*merge existing and new import maps*): Was es schon gibt, bleibt, und
  eine neue Regel für einen schon aufgelösten Bezeichner fällt weg. Danach
  werden die Karten wieder sortiert, damit der genauere Bereich zuerst
  kommt, wie die WPT es erwarten.
- `import … with { type: 'json' }` lädt ein JSON-Modul. Andere Arten (CSS,
  Text, WebAssembly) lädt nichts. Weil lokale Dateien keinen MIME-Typ
  haben, entscheidet die Endung: `.json` ist JSON, alles andere
  JavaScript, und eine Datei, die nicht zur Art passt, lädt nicht. Module
  sind immer UTF-8.
- `import.meta.url` ist die URL des Moduls, bei einem eingebetteten die
  Basis-URL des Dokuments; `import.meta.resolve` löst wie `import` auf.
- Fehler: Lässt sich ein Modul nicht laden oder passt seine Art nicht,
  lädt der Graph nicht, das kommt als `LoadFailed` in den Bericht, und
  das Element bekommt `error`. Ein Bezeichner, der sich nicht auflösen
  lässt, ein Parse-Fehler und ein Fehler beim Linken werden zum *error to
  rethrow*: Das Skript läuft dann nicht, sondern meldet ihn als
  `Exception`, wenn es an der Reihe ist. Lehnt Evaluate ab, gleich oder
  nach einem Top-Level-`await`, kommt der Grund als `Exception` in den
  Bericht, nicht als `UnhandledRejection` (*run a module script*); dafür
  setzt `Agent::mark_promise_handled` das Promise als behandelt. Eine
  Importmap, die sich nicht lesen lässt, meldet einen SyntaxError oder
  TypeError und gilt nicht.
- Module lädt die Seite mit derselben Funktion und demselben Budget wie
  alles andere, auch noch nach dem Laden für `import()`.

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
  verbraucht war, gibt `run_tasks` ihnen eine eigene Task. Ein Checkpoint
  in einem Checkpoint tut nichts (*performing a microtask checkpoint*):
  Ruft ein Job des Hosts Listener auf, etwa für `slotchange` (seit 22b),
  laufen die übrigen Jobs erst nach ihm, nicht nach jedem Listener.
- Zeitgeber folgen den *timer initialization steps*: negative Zeiten
  zählen als 0, ab einer Verschachtelung über 5 wartet ein Zeitgeber
  mindestens 4 ms, auch wenn eine Mikroaufgabe aus seiner Task ihn stellt,
  `setInterval` läuft nach dem Checkpoint seiner Task mit derselben
  Nummer wieder an (*clean up after running a callback*), und
  `clearTimeout` und `clearInterval` nehmen aus derselben Liste. Ein Zeitgeber mit Text statt Funktion läuft als
  klassisches Skript.
- Eine Nachricht aus `postMessage` (seit 20c-3) wartet serialisiert als
  eigene Task (*posted message task source*). Hält die Seite an oder
  kommt die Nachricht nicht an, gibt die Task ihre Handles frei
  ([m2-dom-bindings.md](m2-dom-bindings.md#fenster-und-frames-20c)).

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
| `Scripting::page_steps` | `PAGE_STEPS` = ohne Grenze | Alle Tasks und Skripte einer Seite zusammen, ohne `Page::evaluate`. Jede Task und jedes Skript kostet dazu `TASK_COST` = 1.000 für die Arbeit des Hosts, die keine Schritte zählt, und ihre Quote ist höchstens so groß wie der Rest; ist er verbraucht, hält die Seite an wie bei vollem Heap. Das Fuzz-Ziel `page-scripts` setzt eine Grenze, damit jede Seite ein Ende findet (seit 17e). |
| `Scripting::heap_bytes` | `HEAP_BYTES` = 256 MiB | Die Seite verwirft ihre Tasks und Zeitgeber und führt keine Skripte mehr aus. |
| `MAX_TIMERS` | 65.536 | `setTimeout` und `setInterval` werfen einen RangeError. |
| `MAX_MESSAGE_BYTES` | 64 MiB außerhalb des Heaps für Nachrichten aus `postMessage`, die noch warten (seit 20c-3) | `postMessage` wirft einen DataCloneError, wie Chromium bei zu wenig Speicher. |
| `MAX_REPORTS` | 1.024 | Weitere Berichte werden nur gezählt. |
| `Scripting::dom_bytes` | `DOM_BYTES` = 256 MiB für neue Knoten und Geschriebenes | Wie beim Heap; die Arbeit am Baum kostet zudem Quote ([m2-dom-bindings.md](m2-dom-bindings.md)), `document.write` einen Schritt je Codeeinheit. |
| `Scripting::parser_bytes` | `PARSER_BYTES` = 256 MiB für alles, was der Parser der Seite oder von `document.open()` anlegt | Der Parser verwirft den Rest der Eingabe und endet wie am Dateiende, ohne Bericht. |
| Arbeitsgrenze jedes Parsers (`mb-html`) | 16 Mio. Schritte durch Stapel, Formatierungsliste und Baum, dazu 16 je gelesenes Zeichen | Wie bei `parser_bytes`. |

Ein Bericht über einen Wert ruft ToString mit einer eigenen kleinen Quote
auf; wirft das oder ist sie verbraucht, steht „Ausnahme ohne Text“ im
Bericht. Ist der Heap dabei voll, hält die Seite an wie sonst auch. Eine
Meldung hat höchstens 4.096 Codeeinheiten, danach steht „…“. Sind
`MAX_REPORTS` Berichte da, ruft der Host für weitere kein ToString mehr
auf.

## Berichte

Seit 17d kommt jede Ausnahme, die kein Skript fing, zuerst als `error`
und jedes unbehandelte abgelehnte Promise als `unhandledrejection` an das
Fenster. Bricht kein Listener das Ereignis ab, kommt es in die Berichte
der Seite (`ScriptReport`):

- `Exception`: eine Ausnahme, die kein Skript fing, auch aus einer
  Mikroaufgabe oder einem Zeitgeber, ein früher Fehler
  („SyntaxError bei Codeeinheit N“) und ein Wert aus `reportError`.
- `UnhandledRejection`: Abgelehnte Promises ohne Handler sammelt der Host
  (`Host::promise_rejection_tracker`), mit dem Realm, der bei der
  Ablehnung lief. Nach dem Checkpoint kommt eine Task, die sie an dessen
  Fenster meldet, wenn sie bis dahin keinen Handler bekamen (*notify
  about rejected promises*); ein Fenster ohne Browsing-Kontext bekommt
  nichts.
- `LoadFailed`: ein `src`, das leer oder keine URL ist, eine Importmap mit
  `src`, ein Skript, das sich nicht laden lässt, und ein Modulgraph, der
  nicht lädt. Das Element bekommt dazu `error`.
- `Exhausted`, `OutOfMemory` und `Unsupported` für die Grenzen oben und
  für Code, den mb-js noch nicht übersetzen kann, auch in einem Modul.

## `Window`

`Window` ist ein Plattformobjekt mit [Global] aus der Laufzeit von 17a
([m2-bindings-laufzeit.md](m2-bindings-laufzeit.md)). Bisher hat es
`window` mit [LegacyUnforgeable], `self` mit [Replaceable] und aus
`WindowOrWorkerGlobalScope` `reportError`, `setTimeout`, `clearTimeout`,
`setInterval`, `clearInterval` und `queueMicrotask`. Ohne Navigation und
Frames ist WindowProxy nicht vom `Window` zu unterscheiden. Seit 17e ist
die Seite ein Fenster der obersten Ebene ohne Frames und ohne Öffner:
`frames`, `top` ([LegacyUnforgeable]) und `parent` geben das globale
Objekt, `length` ist 0, `opener` und `frameElement` sind *null*. `frames`,
`length` und `parent` sind [Replaceable]; `opener` lässt sich mit jedem
Wert außer *null* durch eine eigene Dateneigenschaft ersetzen.
testharness.js geht so die Kette der Fenster hinauf (`while (w !=
w.parent)`). Dazu sieht der
Realm DOMException. Seit 17d ist `EventTarget` die Elternschnittstelle,
und `document` gibt das Dokument; dazu sieht der Realm die Schnittstellen
aus [m2-dom-bindings.md](m2-dom-bindings.md). Seit 20c-3 hat es
`postMessage` und aus `WindowOrWorkerGlobalScope` `structuredClone`,
seit 20d-1 `history`.

## Was noch fehlt

- CSS-, Text- und WebAssembly-Module, `integrity` aus der Importmap
  (geprüft wird sie erst mit Fetch über das Netz), `modulepreload` und
  Warnungen für die Konsole beim Lesen von Importmaps
- `import()` aus einem externen klassischen Skript löst relativ zum
  Dokument auf statt zur URL des Skripts, weil `mb-js` für Scripts noch
  keinen Script Record hat
- Der Rest des DOM und `rejectionhandled` (siehe
  [m2-dom-bindings.md](m2-dom-bindings.md))
- `window.open` und `document.open()`, während das Dokument aus dem Netz
  geparst wird, ohne dass eines seiner Skripte läuft (den Parser
  abzubrechen fehlt)
- das `script` von SVG
- Laden über das Netz, und damit auch Stylesheets, auf die ein Skript
  warten muss (*has a style sheet that is blocking scripts*)
- `requestAnimationFrame`, `performance.now` und das Darstellen zwischen
  den Tasks

## Prüfung

- `cargo test -p mb-web script` prüft mit der virtuellen Uhr: Reihenfolge
  der Skripte und welche laufen, Mikroaufgaben nach jedem Skript und jeder
  Task, Zeitgeber nach Zeit und Reihenfolge, die Grenze von 4 ms, Intervalle,
  `clearTimeout` auf wartende Tasks, Argumente und `this`, Text als
  Zeitgeber, `queueMicrotask` mit Promise-Jobs, Fehler in Skripten,
  Mikroaufgaben und Zeitgebern, `reportError`, abgelehnte Promises mit und
  ohne späteren Handler, verbrauchte Quoten, den vollen Heap, die
  Eigenschaften von `window` und `self` und seit 17e von `frames`,
  `length`, `top`, `opener`, `parent` und `frameElement`, Zeitgeber über Sammlungen des
  Garbage Collectors, `MAX_TIMERS`, `Atomics.waitAsync` mit der virtuellen
  Uhr (dafür bekommt der Test `SharedArrayBuffer` zurück), Mikroaufgaben
  nach einer verbrauchten Quote, endlose Mikroaufgaben, den vollen Heap beim Melden und
  `@media (scripting)`. Seit 17c dazu: externe Skripte an ihrer Stelle,
  `defer` und `async` in ihrer Reihenfolge, die Phasen des Dokuments und
  `load` nach den `async`-Skripten, Skripte, die sich nicht laden lassen,
  `charset` und BOM, das alte `for`/`event`, `template` und ein `script`
  ohne End-Tag, den Neubeginn bei einer neuen Kodierung und das globale
  Objekt ohne `SharedArrayBuffer`. Für Module: ihre Reihenfolge mit
  `defer` und `async`, Importe, die Modulkarte, Importmaps auch über zwei
  Karten, `import.meta`, JSON-Module, Fehler beim Laden, Auflösen, Parsen,
  Linken und Ausführen, auch nach Top-Level-`await`, und `import()` aus
  klassischen Skripten. Seit 17f (`script/tests/write.rs`): die sechs
  Bäume aus `html/syntax/parsing/resources/scripted_*.dat` der WPT (früher
  html5lib-tests, in `mb-html` ohne JavaScript übersprungen), Schreiben an
  der Einfügestelle mit mehreren Argumenten und `writeln`, Skripte im
  Geschriebenen mit `currentScript`, ein externes, das den Rest aufhält,
  `defer` und `async` aus dem Geschriebenen, Fehler darin, Schreiben nach
  dem Parsen und die Kosten in Schritten und Speicher, auch für Text an
  älteren Knoten und für Geschriebenes, dessen Daten ein Skript wieder
  freigibt. Seit dem zweiten Teil (`script/tests/open.rs`): `open` und
  `close` nach dem Laden mit `defer`, `DOMContentLoaded` und `load` des
  neuen Parsers, das implizite `open` durch `write`, entfernte Listener
  und Kinder, `open` und `close` während eines Skripts des Parsers,
  `window.open`, externe Skripte, die nicht neu öffnen, ein blockierendes
  Skript nach `open`, eine alte Task für `load` und die Kosten. Seit der
  Grenze für den Parser: dass er an ihr endet, auch mitten im
  Geschriebenen oder nach `open`, und dass Geschriebenes, das viele
  Knoten anlegt, an der Grenze für Skripte anhält. Dazu, dass ein
  geschriebenes `<body>` Attribute sieht, die ein Skript vorher an `body`
  geändert hat.
- `cargo test -p mb-web dom_tests` prüft die DOM-Bindings und die
  Ereignisse ([m2-dom-bindings.md](m2-dom-bindings.md)).
- `cargo test -p mb-web import_map` prüft das Lesen und Auflösen mit allen
  264 Erwartungen aus `import-maps/data-driven/resources/` der WPT (der
  Pfad steht dafür in `tools/testdata`), dazu das Zusammenführen.
- `cargo test -p mb-html` prüft, wo der Parser anhält, und seit 17f das
  Schreiben ohne JavaScript: Einfügestellen über drei Ebenen, ein
  wartendes Skript, Stücke zu 64 Zeichen, Tokens über zwei Aufrufe und
  das Warten beim Vorausschauen, dazu den Lückenpuffer und dass
  Geschriebenes dieselben Fehler an denselben Stellen ergibt wie der ganze
  Text. Seit dem zweiten Teil auch einen Parser von `open`, der erst nach
  `close` zum Ende kommt.
- `cargo test -p meinbrowser` prüft, dass das Programm mit einem endlosen
  Intervall weiter zeichnet und `noscript` verbirgt.
- `cargo test -p mb-js host` prüft die Host-Jobs in der Warteschlange der
  Promise-Jobs und `Agent::mark_promise_handled`.
