# M2: erste Ausführungstests aus Test262

Die 48.517 bisherigen Test262-Läufe in `parser/test262.rs` prüfen die Syntax.
`script/test262.rs` führt zusätzlich eine feste Auswahl unveränderter externer
Tests durch Parser, Compiler und Interpreter aus, und `script/test262/language.rs`
alle Dateien unter `test/language/` gegen eine Datei der erwarteten
Fehlschläge (siehe [unten](#ganz-language-mit-erwarteten-ergebnissen)), die
unter den fertigen Teilen von `test/built-ins/` gegen eine zweite
die unter den fertigen Teilen von `test/annexB/built-ins/` gegen eine
dritte (siehe
[unten](#built-ins-und-annexbbuilt-ins-mit-erwarteten-ergebnissen)) und
alle unter `test/annexB/language/` gegen eine vierte (siehe
[unten](#annexblanguage-mit-erwarteten-ergebnissen)). Das ergänzt die M2-Arbeit
aus [Architektur, Abschnitt 10](architektur.md#10-kompatibilität-messen), ohne
die Implementierung der Engine zu ändern.

## Auswahl und Aufruf

```sh
cargo run --locked -p testdata
cargo test --locked -p mb-js script::test262 -- --nocapture
```

Die Auswahl steht in `crates/mb-js/src/script/test262/runtime.txt`: 215 Dateien,
davon 197 positive und 18 mit erwartetem Fehler beim Ausführen oder beim
Laden eines Moduls. Sie ergeben 380 Sprachvarianten und mit zwei GC-Modi 760
Ausführungen. Seit Schritt 9c-1 sind 14 Module darunter, mit Live-Bindungen,
Namensräumen, Zyklen, `import.meta`, JSON-Modulen und Fehlern beim Laden,
Linken und Auswerten. Seit Teil 9c-2 kommen sieben Module mit `await` auf
oberster Ebene dazu (Reihenfolge des Erfüllens und Ablehnens, Zyklen,
Geschwister, die nicht warten, ein Modul, das sich selbst importiert) und
sechs Scripts mit `import()`, auch eines, das ein noch wartendes Modul
importiert. Geprüft werden unter
anderem Exponentiation, `??`, logische Zuweisungen, Pfeilfunktionen, Closures,
Vorgabewerte, `arguments`, Methoden, Schleifenbindungen, TDZ-Fehler, `try`
mit `catch` und `finally`, `new` mit [[Construct]] und `new.target`,
`assert.throws` und Kommentare mit Zeilenenden, deren Tests einen
`Test262Error` erwarten. Die
Sammlung bleibt im bereits festgelegten Commit
`91c70759363c46557b694792bf34a2551a7af5ba`; `tools/testdata` holt nun auch
`harness/`, `INTERPRETING.md`, die Teile von `test/built-ins/` aus dem
Abschnitt [unten](#built-ins-und-annexbbuilt-ins-mit-erwarteten-ergebnissen)
und `test/annexB/built-ins/Date/`, `Object/`, `RegExp/` und `String/`. Kein externer Testcode
wird ausgeliefert.

Jede Sprachvariante läuft in einem frischen Agent und Realm, einmal mit
normaler und einmal mit erzwungener Garbage Collection. Standardmäßig gibt
es eine nicht strikte und eine strikt ausgeführte Variante; `onlyStrict`,
`noStrict` und `raw` folgen den Testmetadaten. `raw` bleibt unverändert und
lädt keinen Harness. Harness-Scripts bleiben nicht strikt; der strikten
Testquelle wird ausschließlich `"use strict";` mit Zeilenumbruch vorangestellt.
`includes` werden in ihrer Reihenfolge vor dem Test ausgewertet. Ein Test mit
dem Flag `module` läuft genau einmal als Modul, ohne Zusatz am Anfang (siehe
[unten](#module)).

## Harness und heutige Grenzen

Die originalen Dateien `assert.js` und `sta.js` werden unverändert im Realm
ausgewertet, ohne eigene Anpassung. Sie brauchen `Function.prototype.call`,
`Object.prototype.toString`, `String` und Fehlerkonstruktoren; diese
eingebauten Funktionen hat die Engine jetzt.

Jeder Agent bekommt vor seinem Realm den Host aus
`script/test262/host.rs`. Er legt in jedem neuen Realm, auch in denen von
`$262.createRealm()`, die Eigenschaften `print` und `$262` des globalen
Objekts an, beschreibbar, konfigurierbar und nicht aufzählbar, wie
`INTERPRETING.md` es verlangt. `$262` hat `createRealm`, `detachArrayBuffer`,
`evalScript`, `gc` und `global` mit denselben Attributen; das ist eine Lesart, denn
`INTERPRETING.md` nennt für diese keine. `evalScript` und `print` wandeln ihr
Argument mit ToString. `evalScript` wertet im Realm seines `$262` aus und
wirft bei einem frühen Fehler einen SyntaxError dieses Realms. `print` hält
die Ausgaben für den Läufer fest; ausgewertet werden sie für Tests mit dem
Flag `async` (siehe [unten](#jobs-und-asynchrone-tests)). `detachArrayBuffer`
löst den Puffer mit DetachArrayBuffer (Abschnitt 25.1.3.5) ohne Schlüssel ab
und gibt *undefined* zurück; für etwas anderes als einen ArrayBuffer wirft
es einen TypeError, wo die abstrakte Operation nur zusichert. Beides ist eine
Lesart, `INTERPRETING.md` legt es nicht fest. Auch für einen
SharedArrayBuffer wirft es einen TypeError, denn den kann
DetachArrayBuffer nicht ablösen. Es fehlen
`IsHTMLDDA`, `agent` und `AbstractModuleSource`, bis die Engine die Teile
dafür hat; Tests, die sie brauchen, schlagen fehl, außer einigen mit
`IsHTMLDDA`, für die *undefined* an seiner Stelle genügt (siehe
[unten](#annexblanguage-mit-erwarteten-ergebnissen)). Für `agent` braucht es
Worker, also Agents in eigenen Fäden; bis dahin scheitern die Tests unter
`Atomics/`, die mehrere Agents starten, schon in `atomicsHelper.js`, das
`$262.agent` liest, und stehen in den erwarteten Fehlschlägen.

Die Flags `CanBlockIsFalse` und `CanBlockIsTrue` setzen [[CanBlock]] des
Agents mit `Agent::set_can_block`; ohne eines davon darf der Agent
blockieren, wie in einer Shell. Beide zusammen sind ein Fehler der
Metadaten.

Die Uhr für `Date` ist die des Systems, aber jede Ablesung liegt mindestens
eine Millisekunde nach der vorigen. Das ist eine Lesart, `INTERPRETING.md`
legt die Uhr nicht fest. `dynamic-import/await-import-evaluation_FIXTURE.js`
wartet in einer Schleife, bis 100 ms vergangen sind; mit der reinen Uhr des
Systems hinge es von der Geschwindigkeit der Engine ab, ob die Schleife vor
dem Ende der 100.000 Arbeitsschritte fertig wird. Im Debug-Build wurde sie
es, im Release-Build der nächtlichen Belastungstests nicht. So braucht sie
höchstens 101 Ablesungen.

`locale` und weitere Flags werden als nicht unterstützt
abgelehnt, ebenso `async` zusammen mit `raw`, denn ohne Harness gäbe es kein
`$DONE`, das das Ergebnis meldet, und `module` zusammen mit `noStrict` oder
`onlyStrict`. Vorschlags-Features
aus `features.txt` sind nicht zugelassen. Der Metadatenleser unterstützt nur
den hier benötigten Teil des Test262-Formats, keinen allgemeinen YAML-Parser;
nicht unterstützte Formen der ausgewerteten Felder werden abgelehnt.

Die Auswahl ist eine Regressionstest-Grundlage für den vorhandenen
Sprachumfang, auch im Belastungsmodus. Die Bestehensquoten für
`test/language/`, die fertigen Teile von `test/built-ins/` und
`test/annexB/built-ins/` und `test/annexB/language/` liefern die Läufe
weiter unten; für das übrige `built-ins/` und `annexB/built-ins/` gibt es
noch keine, und keine der Zahlen
ist ein vollständiger ECMAScript-Konformitätsnachweis. Die Syntaxzahlen werden getrennt geführt;
Syntax-Negativtests dürfen nicht in diese Auswahl.

## Module

Seit Schritt 9c-1 laufen Tests mit dem Flag `module`. Der Läufer wertet
zuerst die Harness als Scripts aus, dann ruft er ParseModule,
LoadRequestedModules, Link und Evaluate für den Test auf, alles mit
derselben Quote, und leert danach wie bei einem Script die Warteschlange der
Jobs. Ein früher Fehler im Test ist das Ergebnis `Syntax`. Ein Fehler beim
Laden, also ein früher Fehler in einer Hilfsdatei, eine fehlende Datei oder
ein nicht unterstütztes Attribut, und ein Fehler beim Linken, etwa ein
Import, den ResolveExport nicht oder nicht eindeutig auflöst, gehören zur
Phase `resolution` (`negative: phase: resolution`). Ein Fehler beim Auswerten
lehnt das Promise von Evaluate ab und zählt wie ein Laufzeitfehler eines
Scripts.

Der Host lädt Hilfsdateien so, wie es `INTERPRETING.md` unter „Modules“
beschreibt: Ein Bezeichner beginnt mit `./`, der Rest ist der Name einer
Datei im Verzeichnis des Tests. Andere Bezeichner beenden das Laden mit
einem TypeError, ebenso eine fehlende Datei; ein früher Fehler in einer
Hilfsdatei ist ein SyntaxError. Ohne Attribut wird die Datei ein Modul aus
Quelltext, mit `type: "json"` ein JSON-Modul (ParseJSONModule); einen
anderen Typ lehnt der Host mit einem TypeError ab, einen anderen Schlüssel
als `type` schon die Engine mit einem SyntaxError, weil der Host nur diesen
unterstützt (HostGetSupportedImportAttributes). Jede Datei gibt je Typ einmal
ein Modul, auch die des Tests selbst, sodass ein Test sich selbst importieren
kann. Kann der Übersetzer eine Hilfsdatei nicht, zählt der Test als
`Unsupported`. `import.meta` hat vom Host keine Eigenschaften.

Seit Teil 9c-2 laufen auch `await` auf oberster Ebene und `import()`, in
Modulen wie in Scripts. Ein Script hat noch keinen Script Record (Abschnitt
16.1.4); `import()` darin, auch im Code aus `eval` oder `Function`, fragt
den Host wie GetActiveScriptOrModule ohne Ergebnis mit dem aktuellen Realm
als *referrer* (Abschnitt 13.3.10.2). Der Host lädt dann ebenso aus dem
Verzeichnis des Tests. Kann der Übersetzer eine Hilfsdatei nicht, die erst
`import()` lädt, zählt der Test auch dann als `Unsupported`, wenn er sonst
bestanden hätte.

## Jobs und asynchrone Tests

Nach jedem Script, das normal endet, auch nach jeder Datei der Harness, leert
der Läufer mit `Agent::run_jobs` die Warteschlange der Jobs, mit derselben
Quote wie Harness und Test. So hält es ein Browser nach jedem Script, und so
sieht es der Plan für Schritt 7 vor. Wirft ein Job, zählt das wie eine
Ausnahme des Scripts; erschöpft er die Quote, ist das ein Hostabbruch.

Für Tests mit dem Flag `async` wird `harness/doneprintHandle.js` nach
`assert.js` und `sta.js` und vor den `includes` ausgewertet, wie es
`INTERPRETING.md` verlangt. Endet der Test normal, entscheiden danach die
Ausgaben von `print`: Er besteht, wenn er `Test262:AsyncTestComplete`
ausgab und nie etwas, das mit `Test262:AsyncTestFailure:` beginnt; sonst ist
das Ergebnis `AsyncFailure`. Gab er keines von beiden aus, ist er nicht
fertig geworden (`AsyncIncomplete`). `INTERPRETING.md` lässt den Läufer eine
Weile auf `print` warten. Zeitgeber gibt es nur für die Warter von
`Atomics.waitAsync` mit endlicher Wartezeit: Ist die Warteschlange leer und
läuft der nächste Zeitgeber innerhalb einer Sekunde nach dem Ende des
Scripts ab, schläft der Läufer bis dahin und leert die Warteschlange
wieder, mit derselben Quote. Sonst geschieht nach dem Leeren nichts mehr. Dass auch eine
Meldung eines Fehlschlags nach `Test262:AsyncTestComplete` den Test scheitern
lässt, ist eine Lesart: `INTERPRETING.md` sagt nur, dass ein Test mit einer
solchen Meldung als gescheitert gilt.

## Ganz `language/` mit erwarteten Ergebnissen

```sh
cargo test --locked -p mb-js script::test262::language -- --nocapture
```

Der Lauf nimmt alle 23.828 Dateien unter `test/language/`, außer den 532 mit
Vorschlägen aus `features.txt`. Jede Variante läuft wie in der Auswahl in
einem frischen Agent mit dem Host für Test262 und denselben Quoten, hier
mit normaler Garbage Collection; im Belastungsmodus laufen bei jedem Push die
Auswahl und nachts die ganzen Läufe (siehe
[Nächtliche Belastungstests](#nächtliche-belastungstests)). Die Dateien verteilen sich auf so viele Fäden, wie das System
anbietet. Auf vier Kernen dauert der Lauf im Debug-Build knapp vier Minuten.

Die Datei `crates/mb-js/src/script/test262/erwartete-fehlschlaege.txt` nennt
jede Variante, die noch nicht besteht: eine Zeile je Datei, wenn alle ihre
Varianten scheitern, sonst eine Zeile je Variante mit `sloppy` oder `strict`.
Ein Modul hat nur die Variante `module`, also immer eine Zeile ohne Modus.
Ihre Kopfzeile nennt die Zahlen. Der Test vergleicht den ganzen Text, also
lassen ein Rückschritt, ein unerwarteter Erfolg und geänderte Zahlen ihn
scheitern. Er nennt dann jede abweichende Variante und schreibt die neue
Fassung nach `target/test262/erwartete-fehlschlaege.txt`. Die Datei wird
nicht von Hand gepflegt: Wer die Abweichungen geprüft hat, übernimmt die neue
Fassung in den PR. So zeigt jeder PR, welche Tests er besteht oder verliert.

Dateien, deren Metadaten der Leser ablehnt, scheitern als Ganzes; bis
Schritt 9c-1 waren das die mit `module`, jetzt keine mehr. Eine Panik der Engine lässt den Test immer scheitern,
sie kann nicht erwartet werden. Jede Datei der festen Auswahl muss auch hier
bestehen.

Mit diesem Stand bestehen 23.252 von 23.296 ausgeführten Dateien und 43.742
von 43.794 Varianten. Seit Schritt 7 gibt es async-Funktionen, `for await`
und async-Generatoren, seit Schritt 8a `Object` mit allen Funktionen,
`Object.prototype` und `Function.prototype` vollständig und gebundene
Funktionen, seit Schritt 8b `Array` vollständig und `for`-`in`, seit Schritt
8c die Fehlerobjekte, `Symbol`, `Boolean`, `Number`, `Math` und die globalen
Funktionen für Zahlen, seit Schritt 8d `Iterator` mit den Helfern und
`JSON`, seit Schritt 8e `Map` und `Set`, seit Schritt 8f `Reflect` und
`Proxy`, seit Schritt 8g `String` und `RegExp` mit der Engine für reguläre
Ausdrücke und den Literalen, seit Schritt 8h BigInt mit den Literalen, seit
Schritt 8i `Date`, seit Schritt 8j `ArrayBuffer`, `DataView` und die
typisierten Arrays, seit Schritt 8k `WeakMap`, `WeakSet`, `WeakRef` und
`FinalizationRegistry` und seit dem letzten Teil von Schritt 8
`SharedArrayBuffer` und `Atomics`; damit bestehen auch die beiden
`subclass-builtins/subclass-SharedArrayBuffer.js` unter `expressions/class/`
und `statements/class/`. Seit Schritt 9a gibt es `eval`, direkt und
indirekt, und die Konstruktoren `Function`, `GeneratorFunction`,
`AsyncFunction` und `AsyncGeneratorFunction`, seit Schritt 9b `with` mit
@@unscopables, seit Schritt 9c-1 Module mit `import.meta` und
JSON-Modulen und seit Teil 9c-2 `import()` und `await` auf oberster Ebene.
Seit
Schritt 8c endet keine Datei
der Harness mehr an `Math.pow`. Bis Schritt 9a fehlte den meisten Dateien,
die scheiterten, `eval`: Der Name stand im Quelltext aller 520 Dateien, die
mit einem ReferenceError scheiterten, und aller 388 mit `Test262Error` in
mindestens einer Variante. Mit dem Schritt bestehen 1.052 Dateien mehr: 328
unter `eval-code/`, 304 unter `statements/`, 282 unter `expressions/`, 40
unter `statementList/`, 29 unter `function-code/`, 23 unter `literals/`, 16
unter `white-space/`, zehn unter `directive-prologue/`, neun unter
`line-terminators/`, fünf unter `comments/`, je zwei unter `types/` und
`arguments-object/` und je eine unter `global-code/` und `destructuring/`.
Keine Datei scheitert neu, und keine scheitert mehr mit einem
ReferenceError, mit `Test262Error`, in der Harness oder mit `AsyncFailure`.
Mit `with` bestehen 282 Dateien mehr: 182 unter `statements/`, davon alle
160, die unter `statements/with/` scheiterten, 90 unter `expressions/`,
davon 44 unter `compound-assignment/`, fünf unter `identifier-resolution/`,
drei unter `eval-code/` und je eine unter `destructuring/` und `comments/`.
Keine Datei scheitert neu.
Mit den Modulen bestehen 402 Dateien mehr, alle mit dem Flag `module`: 351
unter `module-code/`, 22 unter `expressions/` (davon 17 unter
`import.meta/`), 15 unter `import/` (darunter elf JSON-Module), fünf unter
`statements/`, vier unter `eval-code/`, drei unter `export/` und je eine
unter `reserved-words/` und `comments/`. Davon erwarten 194 einen frühen
Fehler, 33 einen beim Laden oder Linken und vier einen beim Auswerten; 171
müssen normal enden. Keine Datei scheitert neu.
Mit `import()` und `await` auf oberster Ebene bestehen 675 Dateien mehr:
422 unter `expressions/dynamic-import/`, 242 unter
`module-code/top-level-await/`, je vier unter `expressions/class/` und
`statements/class/` und je eine unter `expressions/object/`, `import/`
(`import-attributes/json-idempotency.js`) und `module-code/`
(`verify-dfs.js`). 390 davon sind Scripts mit `import()`, 285 sind Module.
Die neun unter `class/` und `object/` bilden einen berechneten Namen mit
`await` auf oberster Ebene. Vier Module erwarten einen Fehler beim
Auswerten, alle übrigen Dateien müssen normal enden. Keine Datei scheitert
neu.
Vor Schritt 8g scheiterten weitere 130 Dateien mit `Test262Error`, in denen
String-Objekte oder Methoden von `String` stehen: Ohne
`String.prototype.valueOf` und `toString` wurde ein String-Objekt mit
`Object.prototype.toString` zu `"[object String]"`. Mit dem Schritt bestehen
157 Dateien mehr, darunter diese 130. Mit `RegExp` bestehen 72 Dateien
mehr, die an einem regulären Ausdruck als Literal scheiterten: 29 unter
`literals/`, 25 unter `white-space/` (`after-regular-expression-literal-*.js`),
acht unter `statementList/` und je fünf unter `expressions/` und
`statements/`. Mit BigInt bestehen 170 Dateien mehr, die an einem
BigInt-Literal scheiterten: 148 unter `expressions/`, meist zu den
Operatoren für Rechnen, Vergleichen und Verschieben, 20 unter
`literals/bigint/` und zwei unter `statements/class/elements/`
(`privatefieldget-primitive-receiver.js` und
`privatefieldput-primitive-receiver.js`). Von den Dateien, die danach noch
scheiterten und BigInt nennen, brauchten vor Schritt 9a sechs die Harness
`resizableArrayBufferUtils.js` für typisierte Arrays auf veränderlichen
ArrayBuffern, die `Function` aufruft, und drei `import()`. Mit `Date` bestehen
neun Dateien mehr: vier mit Unterklassen von `Date`, drei davon unter
`statements/class/` und eine unter `expressions/class/subclass-builtins/`,
je zwei unter `expressions/property-accessors/` und `expressions/typeof/`
und `expressions/addition/S11.6.1_A2.2_T2.js`. Mit `ArrayBuffer` und
`DataView` bestehen acht Dateien mehr, alle mit Unterklassen der beiden:
`subclass-ArrayBuffer.js` und `subclass-DataView.js` unter
`expressions/class/subclass-builtins/` und `statements/class/subclass-builtins/`
und je `regular-subclassing.js` und `super-must-be-called.js` unter
`statements/class/subclass/builtin-objects/ArrayBuffer/` und `DataView/`.
Mit den typisierten Arrays bestehen 43 Dateien mehr: die Unterklassen von elf
Konstruktoren (`subclass-*Array.js` unter `expressions/class/subclass-builtins/`
und `statements/class/subclass-builtins/`, für `Float16Array` gibt es keine),
`regular-subclassing.js` und `super-must-be-called.js` unter
`statements/class/subclass/builtin-objects/TypedArray/`, die vorher an der
Harness `testTypedArray.js` scheiterten, `statements/class/subclass/builtins.js`
und unter `statements/for-of/` die 18 Dateien `*array.js` und
`*array-mutate.js` zu neun Konstruktoren.
Mit den schwachen Sammlungen bestehen zehn Dateien mehr, alle mit
Unterklassen: `subclass-WeakMap.js`, `subclass-WeakRef.js` und
`subclass-WeakSet.js` unter `expressions/class/subclass-builtins/` und
`statements/class/subclass-builtins/` und je `regular-subclassing.js` und
`super-must-be-called.js` unter
`statements/class/subclass/builtin-objects/WeakMap/` und `WeakSet/`.
Seit Schritt 13a gibt es Templates mit Tag; damit bestehen 44 der 46
Dateien, die an ihnen scheiterten, darunter alle unter
`expressions/template-literal/`, die die Werte der Teile über einen Tag
prüfen. Die beiden übrigen, `tco-call.js` und `tco-member.js` unter
`expressions/tagged-template/`, erschöpfen jetzt wie die anderen `tco-*.js`
die Arbeitsschritte.
Seit Schritt 13c gibt es `using` und `await using`; damit bestehen alle 119
Dateien, an denen der Übersetzer bis dahin scheiterte (`Unsupported`): 67
unter `statements/await-using/`, 48 unter `statements/using/` und vier
unter `statements/for-of/` (`head-using-*.js` und `head-await-using-*.js`).
Elf davon sind Module, 70 haben das Flag `async`, zwei erwarten einen
Fehler. Keine Datei scheitert neu, und keine scheitert mehr mit
`Unsupported`.

Es scheitern noch 44 Dateien. 42 davon
erschöpfen die Arbeitsschritte: 34 `tco-*.js`, die sich im strikten Modus
100.000-mal als Endaufruf aufrufen (siehe [unten](#anschluss-für-claude)),
`comments/S7.4_A5.js` und `S7.4_A6.js` und vier unter `literals/regexp/`
(`S7.8.5_A1.1_T2.js`, `S7.8.5_A1.4_T2.js`, `S7.8.5_A2.1_T2.js` und
`S7.8.5_A2.4_T2.js`), die `eval` für jede der 65.536 Codeeinheiten
aufrufen, und die beiden `statements/for-of/typedarray-backed-by-resizable-buffer-*.js`
über die Harness `resizableArrayBufferUtils.js`. Die sechs mit `eval`
scheiterten vor Schritt 9a am ReferenceError, die beiden mit der Harness an
`Function`; mit größerer Quote sind sie nicht nachgeprüft.
Die beiden Dateien mit dem Feature `caller`
(`arguments-object/10.6-13-a-2.js` und `-3.js`) lesen `caller` einer nicht
strikten Funktion; diese Erweiterung aus Abschnitt 17.1 gibt es nicht, und
`caller` an %Function.prototype% wirft (Abschnitt 10.2.4). Die Gründe der
Fehlschläge gibt der Test mit `--nocapture` aus:

| Varianten | Grund |
| ---: | --- |
| 50 | Die Arbeitsschritte sind erschöpft |
| 2 | TypeError im Test: die beiden Dateien mit dem Feature `caller` |

## `built-ins/` und `annexB/built-ins/` mit erwarteten Ergebnissen

```sh
cargo test --locked -p mb-js script::test262::language::test262_built_ins -- --nocapture
cargo test --locked -p mb-js script::test262::language::test262_annex_b_built_ins -- --nocapture
```

Derselbe Läufer nimmt die Teile von `test/built-ins/`, deren eingebaute
Objekte es schon mit allen Eigenschaften gibt: `AggregateError/`, `Array/`,
`ArrayBuffer/`, `ArrayIteratorPrototype/`, `AsyncDisposableStack/`, `AsyncFunction/`, `AsyncGeneratorFunction/`, `AsyncIteratorPrototype/`, `Atomics/`, `BigInt/`, `Boolean/`, `DataView/`, `Date/`, `DisposableStack/`, `Error/`, `FinalizationRegistry/`, `Function/`, `GeneratorFunction/`, `Iterator/`, `JSON/`, `Map/`,
`MapIteratorPrototype/`, `Math/`, `NativeErrors/`, `Number/`, `Object/`,
`Promise/`, `Proxy/`, `Reflect/`, `RegExp/`, `RegExpStringIteratorPrototype/`,
`Set/`, `SetIteratorPrototype/`, `SharedArrayBuffer/`, `String/`, `StringIteratorPrototype/`,
`SuppressedError/`, `Symbol/`, `Temporal/`, `TypedArray/`, `TypedArrayConstructors/`, `Uint8Array/`, `WeakMap/`,
`WeakRef/`, `WeakSet/` und die globalen Funktionen `eval/`, `isFinite/`,
`isNaN/`, `parseFloat/` und `parseInt/`. Ihre erwarteten Fehlschläge stehen in
`crates/mb-js/src/script/test262/erwartete-fehlschlaege-built-ins.txt`, mit
Pfaden relativ zu `test/built-ins/`, sonst wie oben. Dass es eine eigene
Datei ist und nicht die für `language/`, ist eine Lesart von „in denselben
Lauf aufnehmen“ aus dem Anschluss unten: Beide bleiben für sich lesbar, und
ein neuer Teil von `built-ins/` ändert nur die zweite. Ein dritter Lauf
nimmt ebenso die Teile von `test/annexB/built-ins/`, bisher `Date/`,
`Function/`, `Object/`, `RegExp/` und `String/`, gegen `erwartete-fehlschlaege-annexb-built-ins.txt`.

Von 23.397 Dateien laufen 23.184. Übersprungen werden 213 mit Vorschlägen aus
`features.txt`: 89 unter `Promise/`, 61 mit `immutable-arraybuffer`, 29 unter
`ArrayBuffer/`, elf unter `DataView/`, neun unter `Atomics/`, acht unter `TypedArray/` und je zwei
unter `TypedArrayConstructors/` und `Uint8Array/`, 35 unter `Error/` mit
`error-stack-accessor`, 18 unter `Iterator/prototype/join/` mit
`Iterator.prototype.join` und zehn unter `Temporal/` mit `Intl.Era-monthcode`.
Es bestehen 21.328 Dateien und 42.394 von 46.085 Varianten:

| Teil | Dateien | Varianten |
| --- | ---: | ---: |
| `AggregateError/` | 25 von 25 | 50 von 50 |
| `Array/` | 3.061 von 3.083 | 6.075 von 6.119 |
| `ArrayBuffer/` | 192 von 192 | 384 von 384 |
| `ArrayIteratorPrototype/` | 27 von 27 | 46 von 46 |
| `AsyncDisposableStack/` | 104 von 104 | 208 von 208 |
| `AsyncFunction/` | 18 von 18 | 36 von 36 |
| `AsyncGeneratorFunction/` | 23 von 23 | 46 von 46 |
| `AsyncIteratorPrototype/` | 13 von 13 | 26 von 26 |
| `Atomics/` | 268 von 380 | 536 von 760 |
| `BigInt/` | 77 von 77 | 154 von 154 |
| `Boolean/` | 51 von 51 | 101 von 101 |
| `DataView/` | 549 von 549 | 1.098 von 1.098 |
| `Date/` | 594 von 594 | 1.188 von 1.188 |
| `DisposableStack/` | 93 von 93 | 186 von 186 |
| `Error/` | 58 von 58 | 116 von 116 |
| `FinalizationRegistry/` | 47 von 47 | 94 von 94 |
| `Function/` | 486 von 509 | 868 von 893 |
| `GeneratorFunction/` | 23 von 23 | 46 von 46 |
| `Iterator/` | 660 von 666 | 1.320 von 1.332 |
| `JSON/` | 166 von 166 | 332 von 332 |
| `Map/` | 204 von 204 | 405 von 405 |
| `MapIteratorPrototype/` | 11 von 11 | 22 von 22 |
| `Math/` | 324 von 327 | 648 von 654 |
| `NativeErrors/` | 94 von 94 | 188 von 188 |
| `Number/` | 340 von 340 | 680 von 680 |
| `Object/` | 3.405 von 3.411 | 6.790 von 6.802 |
| `Promise/` | 643 von 643 | 1.280 von 1.280 |
| `Proxy/` | 311 von 311 | 607 von 607 |
| `Reflect/` | 153 von 153 | 306 von 306 |
| `RegExp/` | 1.429 von 1.879 | 2.856 von 3.756 |
| `RegExpStringIteratorPrototype/` | 17 von 17 | 34 von 34 |
| `Set/` | 383 von 383 | 764 von 764 |
| `SetIteratorPrototype/` | 11 von 11 | 22 von 22 |
| `SharedArrayBuffer/` | 104 von 104 | 208 von 208 |
| `String/` | 1.222 von 1.223 | 2.441 von 2.443 |
| `StringIteratorPrototype/` | 7 von 7 | 14 von 14 |
| `SuppressedError/` | 22 von 22 | 44 von 44 |
| `Symbol/` | 98 von 98 | 192 von 192 |
| `Temporal/` | 3.461 von 4.595 | 6.922 von 9.190 |
| `TypedArray/` | 1.355 von 1.445 | 2.694 von 2.874 |
| `TypedArrayConstructors/` | 731 von 736 | 1.432 von 1.442 |
| `Uint8Array/` | 68 von 68 | 136 von 136 |
| `WeakMap/` | 141 von 141 | 281 von 281 |
| `WeakRef/` | 29 von 29 | 58 von 58 |
| `WeakSet/` | 85 von 85 | 170 von 170 |
| `eval/` | 10 von 10 | 20 von 20 |
| `isFinite/` | 15 von 15 | 30 von 30 |
| `isNaN/` | 15 von 15 | 30 von 30 |
| `parseFloat/` | 53 von 54 | 106 von 108 |
| `parseInt/` | 52 von 55 | 104 von 110 |

Unter `annexB/built-ins/` bestehen 168 von 178 Dateien und 336 von 356
Varianten. Die 24 Dateien unter `Date/` zu `getYear`, `setYear` und
`toGMTString` aus Anhang B.2.3 bestehen alle, ebenso die sechs unter
`Function/`, die seit Schritt 9a laufen; sie prüfen die Kommentare im Stil
von HTML aus Anhang B.1.1 in Parametern und Rumpf von `Function`. Unter `RegExp/` laufen 36 der 62 Dateien, die übrigen 26 haben
das Feature `legacy-regexp`, das `features.txt` unter den Vorschlägen führt;
von den 36 rufen `RegExp-leading-escape-BMP.js` und
`RegExp-trailing-escape-BMP.js` `eval` für jede der 65.536 Codeeinheiten
auf und erschöpfen seit Schritt 9a die Arbeitsschritte, vorher scheiterten
sie am ReferenceError. Die eine Datei
unter `Object/` und sechs der 111 unter `String/`
(`custom-*-emulates-undefined.js` zu `match`, `matchAll`, `replace`,
`replaceAll`, `search` und `split`) brauchen `$262.IsHTMLDDA`, das der Host
noch nicht hat, und scheitern;
`String/prototype/substr/start-and-length-as-numbers.js` erschöpft die
Arbeitsschritte.

Seit Welle 8c endet `propertyHelper.js` nicht mehr an `Math.pow`; vorher
scheiterten daran 1.077 Dateien.

Mit Schritt 9a laufen `AsyncFunction/`, `AsyncGeneratorFunction/`,
`GeneratorFunction/` und `eval/` neu mit; alle 74 Dateien bestehen. In den
älteren Teilen bestehen 421 Dateien mehr: 163 unter `Function/`, 82 unter
`TypedArray/`, 71 unter `Array/`, je 17 unter `Object/` und `String/`, 13
unter `TypedArrayConstructors/`, je neun unter `Promise/` und `RegExp/`,
sieben unter `Proxy/`, sechs unter `NativeErrors/`, je drei unter
`Boolean/`, `Date/` und `Iterator/`, je zwei unter `AggregateError/`,
`DataView/`, `Error/`, `Map/` und `WeakMap/` und je eine unter
`ArrayBuffer/`, `FinalizationRegistry/`, `Number/`, `Reflect/`, `Set/`,
`SharedArrayBuffer/`, `WeakRef/` und `WeakSet/`. Sie riefen `eval` oder den
Konstruktor `Function` auf, im Test, in der Harness
(`resizableArrayBufferUtils.js`, `wellKnownIntrinsicObjects.js`) oder über
`$262.createRealm()` wie die `proto-from-ctor-realm.js`. Keine Datei
scheitert neu. Mit Schritt 9b bestehen die zwölf Dateien, die `with`
brauchten und nur ohne strikten Modus laufen: neun unter `Proxy/has/`,
`String/S15.5.5.1_A4_T1.js` und die beiden `infinity-with-detached-buffer.js`
unter `TypedArrayConstructors/internals/HasProperty/`. Auch dabei scheitert
keine Datei neu. Mit Schritt 9c-1 besteht auch die einzige Datei mit dem
Flag `module`, `Proxy/preventExtensions/trap-is-undefined-target-is-proxy.js`.
Mit Schritt 13a bestehen die vier Dateien unter `String/raw/`, die Templates
mit Tag brauchten. Mit Schritt 13c laufen `AsyncIteratorPrototype/` und
`SuppressedError/` neu mit, und alle 35 Dateien bestehen, darunter die neun
zu @@asyncDispose an %AsyncIteratorPrototype%. Mit Schritt 13d laufen
`DisposableStack/` und `AsyncDisposableStack/` neu mit, und alle 197 Dateien
bestehen, auch die 29 mit dem Flag `async`, die unter anderem zählen, nach
wie vielen Jobs `disposeAsync` sein Promise erfüllt. Mit Schritt 16a läuft
`Temporal/` neu mit, mit Schritt 16b bestehen dort 1.075 Dateien mehr, mit
16c weitere 1.448 und mit 16d weitere 492; das steht im eigenen Abschnitt
unten. Mit 16d bestehen auch die acht Dateien unter
`Date/prototype/toTemporalInstant/`.
Jede der 722 Dateien außerhalb von `Temporal/`, die noch scheitern, ist einem Grund
zugeordnet, nach dem Grund, den der Läufer meldet, und den Namen in der
Datei:

| Dateien | Grund unter `built-ins/` außerhalb von `Temporal/` |
| ---: | --- |
| 583 | Die Arbeitsschritte sind erschöpft, siehe unten; 377 davon unter `RegExp/` scheiterten bis Schritt 15 an einer Unicode-Eigenschaft ohne Daten |
| 112 | Die Harness `atomicsHelper.js` liest `$262.agent`, das der Host noch nicht hat (alle unter `Atomics/`, siehe unten) |
| 21 | Das Feature `caller` unter `Function/`: Die Dateien setzen die Erweiterung aus Abschnitt 17.1 voraus |
| 1 | `RegExp/property-escapes/generated/Script_Extensions_-_Devanagari.js` mit `Test262Error`, siehe unten |
| 4 | Die globalen Funktionen für URIs fehlen: `15.2.3.3-4-9.js`, `-10.js` und `-11.js` unter `Object/getOwnPropertyDescriptor/` lesen `decodeURI`, `decodeURIComponent` und `encodeURIComponent`, `Object/getOwnPropertyNames/15.2.3.4-4-1.js` erwartet ihre Namen am globalen Objekt |
| 1 | `Function/prototype/toString/line-terminator-normalisation-CR.js`: ein ReferenceError, obwohl die Datei keinen fehlenden Namen nennt |

Vor Schritt 9a nannten von den 35 Dateien mit einem ReferenceError im Test
außerhalb von Kommentaren 34 `eval`. Vor dem letzten Teil von Schritt 8 waren es
außerhalb von `ArrayBuffer/`, `DataView/`, `TypedArray/` und
`TypedArrayConstructors/` 36; `Object/seal/seal-sharedarraybuffer.js`, das
`SharedArrayBuffer` nannte, besteht jetzt. Vor Welle 8k waren es 45 Dateien; die neun, die die
schwachen Sammlungen, `WeakRef` oder `FinalizationRegistry` nannten,
scheitern nicht mehr daran. Vor Teil 2 von Welle 8j waren es 60 Dateien, 17
davon nannten typisierte Arrays, vor Welle 8j 63. Vor Welle 8i
nannten von damals 206 Dateien 141 `Date`. Vor Teil 2 von Welle 8g nannten von damals 315 Dateien 120
`RegExp`. Seit Welle 8d gibt es `JSON`, daran scheiterten
vorher 68 dieser Dateien, seit Welle 8f `Proxy` und `Reflect`: Vor der Welle
nannten von damals 419 Dateien mit einem ReferenceError 125 `Proxy` und 34
`Reflect`. Unter `Function/` riefen
vor Schritt 9a 140 der damals 188 gescheiterten Dateien `Function` auf; jetzt
scheitern dort 23: die 21 mit dem Feature `caller`,
`line-terminator-normalisation-CR.js` und
`prototype/toString/built-in-function-object.js`, das mit
`nativeFunctionMatcher.js` den Quelltext der bekannten eingebauten
Funktionen prüft und jetzt bis an die Quote kommt. Das sind Suchen nach den
Namen; dass es jeweils der Grund des Fehlschlags ist, ist nur für die Teile
aus den Wellen 8c bis 8g für jede Datei einzeln geprüft. Mit Welle 8g
bestehen in den älteren Teilen 67 Dateien mehr, die an einem Teil von
`String` scheiterten: 39 unter `Object/`, 16 unter `Array/`, fünf unter
`Iterator/`, drei unter `JSON/`, zwei unter `parseInt/` und je eine unter
`Number/` und `parseFloat/`. Mit `RegExp` bestehen dort weitere 135
Dateien: 69 unter `Object/`, 36 unter `Array/`, 16 unter `Function/`, sieben
unter `Proxy/`, drei unter `Iterator/`, zwei unter `Symbol/` und je eine
unter `Error/` und `JSON/`. Keine Datei scheitert neu.

Mit Welle 8h bestand `BigInt/` bis auf
`wrapper-object-ordinary-toprimitive.js`, das am Ende `new Date` aufruft
und seit Welle 8i besteht.
In den älteren Teilen bestehen 95 Dateien mehr, die an BigInt scheiterten:
22 unter `Set/`, 18 unter `Iterator/`, elf unter `String/`, zehn unter
`RegExp/`, neun unter `Array/`, acht unter `Object/`, sieben unter `JSON/`,
vier unter `Promise/`, je zwei unter `Map/` und `Number/` und je eine unter
`Error/` und `Math/`. Neu scheiterte nur die Datei unter `BigInt/`; drei
Dateien, die an einem BigInt-Literal scheiterten, kommen jetzt bis an ein
fehlendes Objekt: `Array/prototype/toString/non-callable-join-string-tag.js`
an `Date`, `Map/valid-keys.js` und `Set/valid-values.js` an den typisierten
Arrays.

Mit Welle 8i bestand `Date/` bis auf elf Dateien, seit Schritt 9a bis auf
acht, seit Teil 16d ganz: Die drei `proto-from-ctor-realm-*.js` holen den Konstruktor `Function`
aus `$262.createRealm()` und bestehen seit Schritt 9a, die acht unter
`prototype/toTemporalInstant/` brauchten Temporal, das `features.txt` nicht mehr unter den Vorschlägen
führt. In den älteren Teilen bestehen 149 Dateien mehr, die an `Date`
scheiterten, zwei davon unter `RegExp/match-indices/` über die Harness
`deepEqual.js`. Es sind 115 unter `Object/`, die meisten zu den Funktionen
für Eigenschaften und Deskriptoren, 21 unter `Array/`, drei unter `RegExp/`, je zwei unter
`Boolean/`, `Function/`, `Number/` und `Reflect/` und je eine unter
`BigInt/` und `Symbol/`. Keine Datei außerhalb von `Date/` scheitert neu.

Unter `ArrayBuffer/` bestehen alle 192 Dateien und unter `DataView/` alle
549. Nach Teil 1 von Welle 8j waren es 149 und 479, nach Teil 2 182 und
509; die 46 Dateien, die danach noch an einem ReferenceError an
`SharedArrayBuffer` scheiterten, bestehen seit dem letzten Teil von Schritt
8, ebenso `ArrayBuffer/prototype/slice/this-is-sharedarraybuffer.js`, in dem
dieser ReferenceError in `assert.throws(TypeError, …)` fiel. Bis Schritt 9a
scheiterten nur die drei Dateien, die den Konstruktor `Function` aus
`$262.createRealm()` holen (`Unsupported`): `proto-from-ctor-realm.js` beider
Konstruktoren und `DataView/proto-from-ctor-realm-sab.js`.

Mit Teil 2 laufen `ArrayIteratorPrototype/`, `TypedArray/`,
`TypedArrayConstructors/` und `Uint8Array/` neu mit. `ArrayIteratorPrototype/`
und `Uint8Array/` bestehen ganz, `TypedArray/` mit 1.355 von 1.445 Dateien
und `TypedArrayConstructors/` mit 731 von 736; nach Teil 2 waren es 1.269 und
663, vor Schritt 9a 1.273 und 716, vor Schritt 9b 1.355 und 729. Von den 61 Dateien, die damals an einem ReferenceError an
`SharedArrayBuffer` scheiterten, bestehen 57, die übrigen vier kommen bis an
die Quote. Vor Schritt 9a war jede der damals 192 gescheiterten Dateien so
zugeordnet:

| Dateien | Grund unter `TypedArray/` und `TypedArrayConstructors/` |
| ---: | --- |
| 101 | `Unsupported` in der Harness: `resizableArrayBufferUtils.js` ruft `Function` auf (99 unter `TypedArray/`, zwei unter `TypedArrayConstructors/`) |
| 77 | Die Arbeitsschritte sind erschöpft (73 unter `TypedArray/`, vier unter `TypedArrayConstructors/`), siehe unten |
| 12 | `Unsupported`: die `proto-from-ctor-realm.js` und `proto-from-ctor-realm-sab.js` unter `ctors/` und `ctors-bigint/` holen den Konstruktor `Function` aus `$262.createRealm()` |
| 2 | `Unsupported`: `with` in `internals/HasProperty/infinity-with-detached-buffer.js` und `internals/HasProperty/BigInt/infinity-with-detached-buffer.js` (die Dateien laufen nur ohne strikten Modus) |

Seit Schritt 9a bestehen die zwölf `proto-from-ctor-realm*.js` und 83 der
101 Dateien mit `resizableArrayBufferUtils.js`; die übrigen 18 (17 unter
`TypedArray/` und `TypedArrayConstructors/ctors/typedarray-arg/src-typedarray-resizable-buffer.js`)
kommen bis an die Quote. Nach Schritt 9a scheiterten 97 Dateien: 95 an der
Quote und die beiden mit `with`. Seit Schritt 9b bestehen auch diese beiden.

In den älteren Teilen bestehen mit Teil 2 87 Dateien mehr, die die
typisierten Arrays brauchten: 33 unter `ArrayBuffer/` (fünf davon unter
`isView/` über die Harness `testTypedArray.js`), 30 unter `DataView/`, 13
unter `Array/` (die elf `callbackfn-resize-arraybuffer.js` über
`testTypedArray.js` und zwei unter `flatMap/`) und elf unter `Object/seal/`.
`Array.prototype.concat_large-typed-array.js` und
`Array.prototype.concat_small-typed-array.js` unter `Array/prototype/concat/`
kommen jetzt bis an die Quote. Keine Datei scheitert neu.

Unter `Array/` war vor Schritt 9a jede der damals 93 gescheiterten Dateien
nach dem Grund zugeordnet, den der Läufer meldet:

| Dateien | Grund unter `Array/` |
| ---: | --- |
| 71 | `Unsupported` in der Harness: `resizableArrayBufferUtils.js` ruft `Function` auf |
| 11 | Die Arbeitsschritte sind erschöpft, siehe unten |
| 6 | ReferenceError im Test an `eval` |
| 5 | `Unsupported` im Test: der Konstruktor `Function` |

Seit Schritt 9a bestehen die sechs mit `eval`, die fünf mit `Function` und
60 der 71 mit `resizableArrayBufferUtils.js`. Es scheitern 22 Dateien, alle
an der Quote: die elf von vorher und elf mit der Harness.

In den Teilen aus Welle 8c scheiterten vor Schritt 9a 21 Dateien. Hier ist jede Datei
einzeln gelesen und dem Konstrukt zugeordnet, an dem sie zuerst scheitert:

| Dateien | Grund in den Teilen aus Welle 8c |
| ---: | --- |
| 11 | `proto-from-ctor-realm.js` der zehn Konstruktoren und `Error/isError/non-error-objects-other-realm.js`: der Konstruktor `Function` aus `$262.createRealm()` |
| 2 | `eval` in `Boolean/S9.2_A1_T1.js` und der Konstruktor `Function` in `Boolean/S9.2_A6_T1.js` |
| 7 | Die Arbeitsschritte sind erschöpft: Schleifen über 2.000 Werte in `Math.ceil`, `floor` und `round`, über alle Basen in `parseInt` und über alle 65.536 Codeeinheiten in `parseFloat/S15.1.2.3_A6.js` und `parseInt/S15.1.2.2_A8.js` |
| 1 | Der Konstruktor `Function` in `AggregateError/newtarget-proto-fallback.js` |

Seit Schritt 9a scheitern dort nur die sieben an der Quote.

Unter `Iterator/` und `JSON/` aus Welle 8d scheiterten vor Schritt 9a neun
Dateien, alle unter `Iterator/`, ebenso einzeln zugeordnet:

| Dateien | Grund in den Teilen aus Welle 8d |
| ---: | --- |
| 6 | Die Arbeitsschritte sind erschöpft: `basic-longest.js`, `basic-shortest.js` und `basic-strict.js` unter `Iterator/zip/` und `zipKeyed/`, die mit `forEachSequenceCombination` aus `iteratorZipUtils.js` viele Kombinationen von Eingaben durchgehen |
| 2 | Die Harness: `wellKnownIntrinsicObjects.js`, das `Function` aufruft |
| 1 | `Iterator/proto-from-ctor-realm.js`: der Konstruktor `Function` aus `$262.createRealm()` |

Seit Schritt 9a scheitern dort nur die sechs an der Quote.

Unter `Map/` und `Set/` aus Welle 8e und den Teilen für ihre Iteratoren
bestehen seit Schritt 9a alle Dateien. Davor scheiterten drei, die den
Konstruktor `Function` brauchen: `Map/prototype/getOrInsertComputed/different-types-function-callbackfn-does-not-throw.js`
und `proto-from-ctor-realm.js` beider Konstruktoren, die ihn aus
`$262.createRealm()` holen. Vor Welle 8k waren es 24; die 21 übrigen
brauchten `WeakMap` und `WeakSet`, 19 davon, weil die Methoden sie als
falsches *this* ablehnen müssen, dazu `Map/valid-keys.js` und
`Set/valid-values.js`.

Mit Welle 8k laufen `FinalizationRegistry/`, `WeakMap/`, `WeakRef/` und
`WeakSet/` neu mit. Von ihren 302 Dateien bestanden 297, seit Schritt 9a
alle. Die fünf übrigen endeten als `Unsupported`, weil sie den Konstruktor
`Function` brauchen: die
`proto-from-ctor-realm.js` aller vier holen ihn aus `$262.createRealm()`,
und `WeakMap/prototype/getOrInsertComputed/adds-value-different-callbackfn.js`
übergibt `new Function()`. Keine dieser Dateien ruft `$262.gc` auf oder hat
das Feature `host-gc-required`; was der Collector mit schwachen Zielen tut,
prüfen die Einheitstests und das Fuzz-Ziel `weak` ([fuzzing.md](fuzzing.md)).
In den älteren Teilen bestehen 27 Dateien mehr, die die schwachen
Sammlungen brauchten: die 21 unter `Map/` und `Set/`, vier unter
`Object/seal/` und `symbol-tag-weakmap-builtin.js` und
`symbol-tag-weakset-builtin.js` unter `Object/prototype/toString/`. Keine
Datei scheitert neu.

Mit dem letzten Teil von Schritt 8 laufen `Atomics/` und
`SharedArrayBuffer/` neu mit. Unter `SharedArrayBuffer/` bestehen seit
Schritt 9a alle 104 Dateien; vorher scheiterte `proto-from-ctor-realm.js`,
das den Konstruktor `Function` aus `$262.createRealm()` holt. Unter `Atomics/` laufen 380 der 389 Dateien, die neun
`immutable-buffer*.js` haben das Feature `immutable-arraybuffer`. Es
bestehen 268. Die übrigen 112 sind genau die Dateien, die `$262.agent`
nennen; sie scheitern schon in der Harness `atomicsHelper.js` mit einem
TypeError, weil der Host `$262.agent` noch nicht hat (siehe
[oben](#harness-und-heutige-grenzen)). 109 davon starten mit
`$262.agent.start` weitere Agents. Die drei übrigen,
`waitAsync/true-for-timeout.js`, `waitAsync/bigint/true-for-timeout.js` und
`waitAsync/returns-result-object-value-is-promise-resolves-to-timed-out.js`,
warten nur im eigenen Agent, messen die Zeit aber mit
`$262.agent.monotonicNow` und warten mit `$262.agent.setTimeout`. Die zwei
Dateien mit dem Flag `CanBlockIsFalse` erwarten, dass `Atomics.wait` einen
TypeError wirft, die sieben mit `CanBlockIsTrue` warten kurz; alle neun
bestehen.
In den älteren Teilen bestehen 105 Dateien mehr, die `SharedArrayBuffer`
brauchten: neun unter `ArrayBuffer/`, 38 unter `DataView/`, vier unter
`TypedArray/`, 53 unter `TypedArrayConstructors/` und
`Object/seal/seal-sharedarraybuffer.js`. Vier kommen jetzt bis an die Quote,
wie ihre Gegenstücke ohne SharedArrayBuffer (siehe unten). Keine Datei
scheitert neu.

Unter `Proxy/` und `Reflect/` aus Welle 8f scheiterten vor Schritt 9a 18
Dateien, ebenso einzeln zugeordnet:

| Dateien | Grund in den Teilen aus Welle 8f |
| ---: | --- |
| 9 | `with` unter `Proxy/has/` (die Dateien laufen nur ohne strikten Modus) |
| 4 | Der Konstruktor `Function` aus `$262.createRealm()`: `Proxy/get-fn-realm.js`, `get-fn-realm-recursive.js` und die beiden `trap-is-undefined-proto-from-*-realm.js` unter `Proxy/construct/` |
| 3 | `eval`: `Proxy/create-target-is-not-a-constructor.js` und `arguments-realm.js` unter `Proxy/apply/` und `Proxy/construct/`, die `eval` aus einem anderen Realm aufrufen |
| 1 | Flag `module`: `Proxy/preventExtensions/trap-is-undefined-target-is-proxy.js` |
| 1 | `new Function()` in `Reflect/apply/arguments-list-is-not-array-like-but-still-valid.js` |

Seit Schritt 9a bestehen die acht mit `eval` und `Function`, seit Schritt 9b
die neun mit `with` und seit Schritt 9c-1 die mit `module`; damit bestehen
die Teile aus Welle 8f ganz.

Unter `String/` aus Welle 8g scheiterten vor Schritt 9a 28 Dateien, der
Teil `StringIteratorPrototype/` besteht ganz. Vor Teil 2 der Welle waren es 204,
die meisten an regulären Ausdrücken. Jede Datei ist dem Konstrukt
zugeordnet, an dem sie zuerst scheitert; bei denen mit einem ReferenceError
ist es der einzige fehlende Name, den sie nennen:

| Dateien | Grund unter `String/` |
| ---: | --- |
| 12 | ReferenceError an `eval`; `split/separator-regexp-limit-string-via-eval.js` scheiterte vorher an `RegExp` |
| 5 | Der Konstruktor `Function`: `proto-from-ctor-realm.js` holt ihn aus `$262.createRealm()`, je zwei Dateien unter `replace/` und je eine unter `slice/` und `substring/` rufen ihn auf |
| 5 | Eine Unicode-Eigenschaft ohne Daten in den Dateien `regexp-prototype-*-v-u-flag.js` und `regexp-prototype-search-v-flag.js` unter `match/`, `matchAll/`, `replace/` und `search/` |
| 4 | Templates mit Tag unter `String/raw/` |
| 1 | `with` in `S15.5.5.1_A4_T1.js` |
| 1 | Die Arbeitsschritte sind erschöpft: `repeat/repeat-string-n-times.js` baut in einer Schleife eine Zeichenkette aus 10.000 Punkten |

Seit Schritt 9a bestehen die zwölf mit `eval` und die fünf mit `Function`,
seit Schritt 9b auch die mit `with` und seit Schritt 13a die vier unter
`String/raw/`; es scheitern sechs. Seit Schritt 15 bestehen auch die fünf
mit Unicode-Eigenschaften; es scheitert nur noch
`repeat/repeat-string-n-times.js`.

Unter `RegExp/` aus Welle 8g scheiterten vor Schritt 9a 534 der 1.879
Dateien, der Teil
`RegExpStringIteratorPrototype/` besteht ganz. Auch hier ist jede Datei
zugeordnet; die Gruppen nennen die Verzeichnisse und Namen, nach denen
sortiert wurde, und für die Arbeitsschritte hat ein Lauf mit größeren
Quoten nachgeprüft:

| Dateien | Grund unter `RegExp/` |
| ---: | --- |
| 453 | Eine Unicode-Eigenschaft ohne Daten (`Unsupported`): 386 unter `property-escapes/`, 66 unter `unicodeSets/generated/` und `prototype/exec/regexp-builtin-exec-v-u-flag.js` mit `\p{Script=Han}` |
| 72 | Die Arbeitsschritte sind erschöpft: 64 unter `property-escapes/generated/` und sechs unter `CharacterClassEscapes/`, die mit `buildString` aus `regExpUtils.js` Zeichenketten aus allen Codepunkten eines Bereichs bauen, dazu `character-class-escape-non-whitespace.js` und `S15.10.2_A1_T1.js` |
| 7 | `eval`: die fünf `prototype/source/value*.js`, `S15.10.4.1_A8_T11.js` und `S15.10.4.1_A5_T3.js`, die den ReferenceError fängt und dann einen SyntaxError erwartet |
| 2 | Der Konstruktor `Function` aus `$262.createRealm()`: `proto-from-ctor-realm.js` und `prototype/Symbol.split/splitter-proto-from-ctor-realm.js` |

Seit Schritt 9a bestehen die sieben mit `eval` und die beiden mit
`$262.createRealm()`; es scheitern 525.

Bis Schritt 15 gab es von den Unicode-Eigenschaften nur General_Category,
`Any`, `ASCII` und `Assigned`. Seitdem erzeugt `tools/datagen` auch Script,
Script_Extensions, die übrigen 50 binären Eigenschaften aus Tabelle 67 von
ECMA-262 und die Folgen der Eigenschaften von Zeichenketten aus UTS #51 für
`v` (Tabelle 68), alles aus Unicode 18.0.0; kein Muster endet mehr als nicht
unterstützt. Es bestehen 75 Dateien mehr: 66 unter `unicodeSets/generated/`,
sechs der sieben positiven unter `property-escapes/generated/strings/` (die
21 negativen bestanden schon vorher, weil sie nur einen SyntaxError
erwarten), `property-escapes/character-class.js`,
`property-escapes/special-property-value-Script_Extensions-Unknown.js` und
`prototype/exec/regexp-builtin-exec-v-u-flag.js`. Es scheitern 450:

| Dateien | Grund unter `RegExp/` seit Schritt 15 |
| ---: | --- |
| 449 | Die Arbeitsschritte sind erschöpft: 440 unter `property-escapes/generated/`, `property-escapes/generated/strings/RGI_Emoji.js`, die sechs unter `CharacterClassEscapes/` und die beiden Einzeldateien von oben |
| 1 | `property-escapes/generated/Script_Extensions_-_Devanagari.js` mit `Test262Error`: Zwei Codepunkte haben Devanagari in Unicode 18.0.0 nicht mehr unter Script_Extensions |

Jede der 441 Dateien direkt unter `property-escapes/generated/` baut mit
`buildString` aus `regExpUtils.js` eine Zeichenkette aus allen Codepunkten
mit der Eigenschaft und eine aus allen ohne sie, zusammen alle 1.114.112
Codepunkte, und gleicht beide ganz ab. Das geht weit über die 100.000
Arbeitsschritte hinaus, und die Quote bleibt. Die Mengen sind deshalb
einmalig außerhalb der Läufe geprüft: Ein Skript hat aus allen 441 Dateien
die Bereiche aus `buildString` gelesen und mit der Menge verglichen, die
`charset::property` in `mb-js` liefert. 351 sind gleich, 90 verschieden. Ein
zweites, davon unabhängiges Skript hat dieselben Mengen aus den Dateien der
Zeichendatenbank beider Versionen gebildet (`UnicodeData.txt`,
`Scripts.txt`, `ScriptExtensions.txt`, `PropList.txt`,
`DerivedCoreProperties.txt`, `DerivedNormalizationProps.txt`,
`DerivedBinaryProperties.txt` und `emoji-data.txt`): Die aus 17.0.0, für das
die Dateien erzeugt sind, gleichen in allen 441 Dateien denen von Test262,
die aus 18.0.0 in allen 441 denen der Engine. Die 90 Unterschiede sind also
genau die zwischen den Versionen. Für die Eigenschaften von Zeichenketten
enthält jede Menge der Engine alle Folgen aus `matchStrings` der Dateien
unter `property-escapes/generated/strings/` und
`unicodeSets/generated/rgi-emoji-*.js`, dazu 19 aus Emoji 18.0: neun unter
Basic_Emoji und zehn unter RGI_Emoji_Modifier_Sequence.

`\p{RGI_Emoji}` hat 1.202 einzelne Codepunkte und 2.770 Folgen aus
mindestens zwei. Die Engine übersetzt die Folgen einer Klasse in einen
Präfixbaum, vor dem ein Lookahead prüft, ob das nächste Zeichen eine
Folge beginnen kann. Damit bestehen `Basic_Emoji.js`,
`RGI_Emoji_ZWJ_Sequence.js` und `unicodeSets/generated/rgi-emoji-14.0.js`,
die mit einer Alternative je Folge die Quote erschöpften.

Für die 72 Dateien an der Quote lief einmalig ein Lauf über `built-ins/` mit
20.000.000 Arbeitsschritten. Dabei bestanden `S15.10.2_A1_T1.js` und
`character-class-escape-non-whitespace.js`. Von den 64 unter
`property-escapes/` kamen 21 bis zu einer Eigenschaft ohne Daten, 42 und die
sechs unter `CharacterClassEscapes/` erschöpften weiter die Schritte, und
`Assigned.js` erschöpfte die 8 MiB des Heaps. Stichproben mit 400.000.000
Schritten und 512 MiB Heap: `character-class-digit-class-escape-negative-cases.js`
und `Any.js` bestanden, `General_Category_-_Cased_Letter.js` und
`Assigned.js` scheiterten mit `Test262Error`. Diese Dateien sind für Unicode
17.0.0 erzeugt, die Tabellen von `mb-unicode` stammen aus Unicode 18.0.0,
und der Vergleich mit `UnicodeData.txt` ergibt genau die Unterschiede der
Versionen: 103 Codepunkte sind in 18.0.0 neu in Lu, Ll oder Lt, 13.007 neu
vergeben, und keiner fehlt. Die beiden scheitern also auch mit mehr Quote
und mehr Heap, bis die Sammlung auf Unicode 18 umgestellt ist; die übrigen
40 sind darauf nicht einzeln geprüft.

Die 18 Dateien unter `Iterator/prototype/join/` überspringt der Läufer, weil
`features.txt` `Iterator.prototype.join` noch unter den Vorschlägen führt,
obwohl die Methode im Entwurf der Spezifikation steht und umgesetzt ist. In
einem einmaligen Lauf ohne diese Ausnahme bestanden vor Welle 8h 17 davon;
die achtzehnte, `receiver-not-object.js`, enthält ein BigInt-Literal und ist
seitdem nicht wieder geprüft.

Seit Schritt 9a erschöpfen 206 Dateien die 100.000 Arbeitsschritte, 32
mehr als vorher: 31 mit der Harness `resizableArrayBufferUtils.js`, die
vorher an `Function` scheiterten (17 unter `TypedArray/`, elf unter
`Array/`, zwei unter `Object/` und eine unter `TypedArrayConstructors/`),
und `Function/prototype/toString/built-in-function-object.js`. Mit größerer
Quote sind diese 32 nicht nachgeprüft. Für die übrigen gilt, was vor
Schritt 9a galt: Von den 174 Dateien, die die 100.000 Arbeitsschritte erschöpften, gehören 72
zu `RegExp/` (siehe oben) und 77 zu `TypedArray/` und
`TypedArrayConstructors/`. Diese 77 nehmen alle die Harness
`testTypedArray.js`, deren `testWithTypedArrayConstructors` den Test für
jeden Konstruktor mit acht Arten von Argument wiederholt: dem Wert selbst,
einem Array, einem Array-ähnlichen Objekt, einem Iterable und vier
ArrayBuffern, von denen drei veränderlich sind und Byte für Byte in
JavaScript gefüllt werden. Ein einmaliger Lauf mit
100.000.000 Arbeitsschritten und 64 MiB Heap brachte alle 73 zum normalen
Ende, 70 mit 102.872 bis 483.527 Schritten, `sort/stability.js` mit gut 3
Millionen und die drei `coerced-values-*-detached*.js` unter `copyWithin/`
mit je knapp 27 Millionen, die für jeden Konstruktor und jede Art von
Argument ein Array mit 10.000 Elementen umwandeln. Die vier übrigen sind
die Fassungen mit SharedArrayBuffer von `set/typedarray-arg-set-values-diff-buffer-*.js`
und `ctors/buffer-arg/typedarray-backed-by-sharedarraybuffer.js`, die vorher
an `SharedArrayBuffer` scheiterten; mit denselben Quoten endeten auch sie
in einem einmaligen Lauf normal. Die beiden
`Array.prototype.concat_*-typed-array.js` unter `Array/prototype/concat/`
vergleichen Arrays mit 4.000 Elementen; sie endeten im selben Lauf nach 1,0
und 3,2 Millionen Schritten normal. Von den übrigen 23 laufen sieben unter `Array/`
mit `every`, `filter`, `forEach`, `indexOf`,
`lastIndexOf`, `map` und `some` über dünn besetzte Arrays mit einer Länge
bis 1.000.000. Abschnitt 23.1.3 verlangt HasProperty für jeden Index, und
jeder Index kostet einen Arbeitsschritt; Lücken zu überspringen, wenn weder
das Objekt noch seine Prototypen Index-Eigenschaften haben oder exotisch
sind, wäre ein späterer Schnellweg. Zwei weitere vergleichen mit
`compareArray.js` 4.000 Elemente und sortieren 2.048 Elemente mit einer
Vergleichsfunktion in JavaScript. Die übrigen 14 sind Schleifen in
JavaScript selbst: drei unter `Math/`, drei unter `parseInt/`, eine unter
`parseFloat/`, sechs unter `Iterator/zip/` und `zipKeyed/` und eine unter
`String/`. Neun davon scheiterten vor Welle 8g an einer fehlenden Methode
von `String` und kommen jetzt bis an die Quote. In einem einmaligen Lauf mit
20.000.000 Arbeitsschritten bestanden alle 23 und die Datei aus Anhang B.

Die Gründe aller Varianten:

| Varianten | Grund |
| ---: | --- |
| 916 | Ein Muster nennt eine Unicode-Eigenschaft ohne Daten (`Unsupported`) |
| 412 | Die Arbeitsschritte sind erschöpft |
| 224 | Eine Datei der Harness wirft einen TypeError: `atomicsHelper.js` liest `$262.agent` |
| 33 | TypeError im Test: das Feature `caller`, Temporal und die fehlenden Funktionen für URIs |
| 12 | `Test262Error`: Eine Assertion schlug fehl |
| 2 | ReferenceError im Test |

### `Temporal/`

Seit Schritt 16a gibt es den Namensraum `Temporal` und `Temporal.Duration`,
seit 16b `Temporal.PlainTime`, `Temporal.PlainDate` und `relativeTo` mit
einem Datum, seit 16c `Temporal.PlainDateTime`, `Temporal.PlainYearMonth`,
`Temporal.PlainMonthDay` und `relativeTo` mit einem Datum mit Uhrzeit, seit
16d `Temporal.Instant`, `Temporal.Now` und
`Date.prototype.toTemporalInstant` ([m2-temporal.md](m2-temporal.md)), und
`tools/testdata` holt `test/built-ins/Temporal/` mit. Von den 4.605 Dateien
laufen 4.595; die zehn mit `Intl.Era-monthcode` (vier unter `PlainDate/`,
je drei unter `PlainDateTime/` und `ZonedDateTime/`) überspringt der Läufer
als Vorschlag. Es bestehen 3.461 Dateien: 473 der 540 unter `Duration/`,
443 der 467 unter `Instant/`, 51 der 66 unter `Now/`, 583 der 648 unter
`PlainDate/`, 719 der 770 unter `PlainDateTime/`, 196 der 199 unter
`PlainMonthDay/`, 481 der 493 unter `PlainTime/`, 503 der 509 unter
`PlainYearMonth/`, vier der fünf direkt unter `Temporal/` und acht der 898
unter `ZonedDateTime/`. Die acht erwarten nur einen `TypeError`, etwa beim
Aufruf des Konstruktors ohne `new`, und bekommen ihn, weil der Konstruktor
fehlt; sie zählen erst als Fortschritt, wenn 16e kommt. Nach 16c waren es
zwölf; die vier unter `Instant/` bestehen weiter. Mit 16d bestehen 439
Dateien unter `Instant/` und 51 unter `Now/` neu, dazu
`round/smallestunit-plurals-accepted.js` unter `PlainDateTime/prototype/`
und `PlainTime/prototype/`, die in `checkPluralUnitsAccepted` an
`instanceof Temporal.Instant` scheiterten. Außerhalb von `Temporal/`
bestehen die acht Dateien unter `Date/prototype/toTemporalInstant/` neu,
und keine Datei scheitert neu.

| Dateien | Grund unter `Temporal/Duration/` |
| ---: | --- |
| 38 | `TypeError`: Die Datei baut ein `ZonedDateTime` für `relativeTo`, selbst (35) oder über `checkToTemporalCalendarFastPath` in `temporalHelpers.js` (3) |
| 25 | `RangeError`: `relativeTo` ist eine Zeichenkette mit Zeitzone oder ein Objekt mit `timeZone`, also ein `ZonedDateTime` (16e) |
| 3 | `TypeError`: `toString/smallestunit-plurals-accepted.js`, `total/unit-plurals-accepted.js` und `total/unit-plurals-accepted-string.js` kommen in `checkPluralUnitsAccepted` aus `temporalHelpers.js` an `instanceof Temporal.ZonedDateTime`, das für Ergebnisse ohne Typ von Temporal zuletzt geprüft wird |
| 1 | Die Arbeitsschritte sind erschöpft: `total/precision-exact-mathematical-values-7.js` vergleicht in Schleifen über BigInt viele Gesamtwerte |

| Dateien | Grund unter `Temporal/Instant/` |
| ---: | --- |
| 18 | Die Methode `toZonedDateTimeISO` fehlt bis 16e (9 mit `Test262Error`, 9 mit `TypeError`) |
| 5 | `TypeError`: `argument-zoneddatetime.js` unter `compare/`, `from/`, `prototype/equals/`, `prototype/since/` und `prototype/until/` bauen ein `ZonedDateTime` |
| 1 | `TypeError`: `prototype/toString/smallestunit-plurals-accepted.js` kommt in `checkPluralUnitsAccepted` an `instanceof Temporal.ZonedDateTime` |

Unter `Now/` scheitern die 15 Dateien unter `zonedDateTimeISO/`, weil die
Funktion bis 16e fehlt (sieben mit `Test262Error`, acht mit `TypeError`).

| Dateien | Grund unter `Temporal/PlainDate/` |
| ---: | --- |
| 44 | Die Methode `toZonedDateTime` fehlt bis 16e (24 mit `Test262Error`, 20 mit `TypeError`) |
| 19 | `TypeError`: Die Datei baut ein `ZonedDateTime`, selbst oder über `checkToTemporalCalendarFastPath` |
| 2 | Die Arbeitsschritte sind erschöpft: `since/basic-arithmetic.js` und `until/basic-arithmetic.js` prüfen je 156 Differenzen zwischen 78 Paaren von Daten mit `assertDuration` |

| Dateien | Grund unter `Temporal/PlainDateTime/` |
| ---: | --- |
| 28 | Die Methode `toZonedDateTime` fehlt bis 16e (13 mit `Test262Error`, 15 mit `TypeError`) |
| 20 | `TypeError`: Die Datei baut ein `ZonedDateTime`, selbst oder über `checkToTemporalCalendarFastPath` |
| 1 | `TypeError`: `toString/smallestunit-plurals-accepted.js` kommt in `checkPluralUnitsAccepted` an `instanceof Temporal.ZonedDateTime` |
| 2 | Die Arbeitsschritte sind erschöpft: `since/roundingmode-half-boundary.js` und `until/roundingmode-half-boundary.js` prüfen jede Rundungsart für jede Einheit an der Grenze von genau einem halben Schritt |

| Dateien | Grund unter `Temporal/PlainTime/` |
| ---: | --- |
| 11 | `TypeError`: Die Datei baut ein `ZonedDateTime` |
| 1 | `TypeError`: `toString/smallestunit-plurals-accepted.js` kommt in `checkPluralUnitsAccepted` an `instanceof Temporal.ZonedDateTime` |

Unter `PlainYearMonth/` scheitern sechs Dateien und unter `PlainMonthDay/`
drei, alle mit `TypeError`, weil sie ein `ZonedDateTime` bauen: die
Dateien `calendar-temporal-object.js` über
`checkToTemporalCalendarFastPath` und `yearmonthlike-invalid.js` und
`monthdaylike-invalid.js` unter `prototype/with/` selbst.

Unter `ZonedDateTime/` scheitert jede Datei, die nicht zu den acht gehört,
mit `TypeError` oder `Test262Error`, weil der Konstruktor fehlt. Direkt
unter `Temporal/` scheitert `getOwnPropertyNames.js`, das auch
`ZonedDateTime` erwartet.

## `annexB/language/` mit erwarteten Ergebnissen

```sh
cargo test --locked -p mb-js script::test262::language::test262_annex_b_language -- --nocapture
```

Seit Schritt 13b läuft derselbe Läufer über alle 845 Dateien unter
`test/annexB/language/`, gegen
`crates/mb-js/src/script/test262/erwartete-fehlschlaege-annexb-language.txt`
mit Pfaden relativ zu `test/annexB/language/`, sonst wie oben. Keine Datei
hat einen Vorschlag aus `features.txt`. Es bestehen 829 von 845 Dateien und
863 von 895 Varianten; 469 Dateien liegen unter `eval-code/`, 159 unter
`function-code/` und 153 unter `global-code/`, meist zu den Funktionen in
Blöcken nach Anhang B.3.2 und B.3.3.

Für den Lauf kamen in Schritt 13b drei Teile dazu: Funktionsdeklarationen
mit Marke nach Anhang B.3.1 (`statements/labeled/function-declaration.js`),
außerhalb des strikten Modus Aufrufe als Ziel von `=`, einer
zusammengesetzten Zuweisung, `++`, `--` und dem Kopf von `for`-`in` und
`for`-`of`, bei denen erst der Aufruf läuft und dann ein ReferenceError
folgt, vor der rechten Seite und ohne den Wert zu lesen (Anhang B, Runtime
Errors for Function Call Assignment Targets; die sieben Dateien unter
`expressions/assignmenttargettype/`), und `EvalError` als erwartete Art
(siehe [unten](#fehler-und-ressourcen)) für die drei
`comments/single-line-html-close-first-line-*.js`, die mit `-->` in der
ersten Zeile beginnen. Außerdem fand der Lauf einen Fehler: Nannte eine
innere Funktion den Namen einer Funktion in einem Block eines direkten
`eval` in einer Funktion, hatte der Block einen eigenen Kontext, und die
Funktion kam nach Anhang B.3.2.3 eine Stufe zu weit innen statt in die
var-Bindung. Das traf die acht `eval-code/direct/func-*-eval-func-block-scoping.js`.

Es scheitern noch 16 Dateien, alle mit dem Feature `IsHTMLDDA`: Sie
brauchen `$262.IsHTMLDDA` (Anhang B.3.6), das der Host noch nicht hat
(siehe [oben](#harness-und-heutige-grenzen)). Zehn weitere Dateien mit dem
Feature bestehen, prüfen aber nichts: Ohne die Eigenschaft ist
`$262.IsHTMLDDA` *undefined*, und für *undefined* gilt, was sie von einem
Objekt mit [[IsHTMLDDA]] verlangen (`typeof`, `==`, `!=`, `!`, `&&`,
`||`, `&&=`, `||=`, `?:` und `if`). Die Gründe der 32 Varianten:

| Varianten | Grund |
| ---: | --- |
| 22 | `Test262Error`: Eine Assertion schlug fehl |
| 4 | ReferenceError im Test: Mit *undefined* statt des Objekts werten `??` und `??=` die rechte Seite aus, einen unbekannten Namen (`expressions/coalesce/`, `expressions/logical-assignment/`) |
| 4 | TypeError im Test: *undefined* statt des Objekts als Oberklasse (`statements/class/subclass/`) |
| 2 | `AsyncFailure`: `statements/for-await-of/iterator-close-return-emulates-undefined-throws-when-called.js` |

## Nächtliche Belastungstests

Der Workflow `.github/workflows/belastung.yml` läuft jede Nacht um 03:45 UTC,
von Hand und bei Pull Requests, die den Heap (`crates/mb-js/src/heap.rs`,
`crates/mb-js/src/heap/`), den Zwischenspeicher für Bytecode
(`crates/mb-js/src/code_cache.rs`, `crates/mb-js/src/code_cache/`), den
Speicher auf der Platte (`crates/mb-storage/src/cache.rs`,
`crates/mb-storage/src/cache/`), die Vorprüfung der Funktionsrümpfe
(`crates/mb-js/src/parser/lazy.rs`, `crates/mb-js/src/parser/lazy/`,
`crates/mb-js/src/unit.rs`) oder den Workflow ändern. Er führt im Release-Build die Tests aus, die in `cargo test`
mit `#[ignore]` übersprungen werden. Für die JavaScript-Engine sind es fünf
Jobs:

```sh
cargo test --locked --release -p mb-js --lib -- --ignored test262_language_under_stress test262_annex_b_language_under_stress
cargo test --locked --release -p mb-js --lib -- --ignored test262_built_ins_under_stress test262_annex_b_built_ins_under_stress
cargo test --locked --release -p mb-js --lib -- --ignored script::gc_tests::
cargo test --locked --release -p mb-js --lib -- --ignored test262_language_through_code_cache test262_built_ins_through_code_cache test262_annex_b_built_ins_through_code_cache test262_annex_b_language_through_code_cache test262_language_through_disk_cache
cargo test --locked --release -p mb-js --lib -- --ignored test262_language_every_body_pre_checked test262_built_ins_every_body_pre_checked test262_annex_b_built_ins_every_body_pre_checked test262_annex_b_language_every_body_pre_checked
```

Seit Schritt 13b läuft `annexB/language/` in allen drei Arten mit: im
Belastungsmodus im ersten Job, über den Zwischenspeicher im vierten und
vorgeprüft im fünften. Die drei Läufe darüber brauchten am
28.11.2026 im Release-Build auf vier Kernen zusammen gut 11 Sekunden, mit
denselben erwarteten Fehlschlägen.

Die ersten beiden sind die Läufe über `language/`, `built-ins/` und
`annexB/built-ins/` von oben, aber im Belastungsmodus: Der Heap sammelt vor
jeder Anforderung, abwechselnd jung und voll, und prüft sich nach jeder
Sammlung. Sie vergleichen mit denselben Dateien der erwarteten Fehlschläge,
denn das Ergebnis eines Tests darf nicht davon abhängen, wann gesammelt
wird. Am 26.11.2026 brauchten sie auf vier Kernen 11 Minuten für
`language/` und 15 Minuten für `built-ins/` mit `annexB/built-ins/`; ohne
Belastungsmodus brauchen alle drei im Release-Build zusammen 1,5 Minuten.
Die Zahlen waren in beiden Modi gleich.

Der dritte Job führt die zehn GC-lastigen Programme aus
`crates/mb-js/src/script/gc_tests.rs` aus. Jedes baut Daten auf, die
Sammlungen überstehen müssen, vor allem Verweise aus alten Zellen auf junge:
Felder, verkettete Listen, Map und Set, schwache Sammlungen, Closures und
Generatoren, Promise-Ketten mit `await`, Prototypen und Gestalten, Puffer und
Zeichenketten, Klassen mit privaten Feldern sowie JSON, Ausbreitung und
Destrukturierung. Es prüft sich selbst und meldet `"ok"`. Nachts laufen sie
mit `N = 300.000` ohne Belastungsmodus, jedes mit mindestens zehn jungen
Sammlungen (13 bis 246 junge und 3 bis 8 volle), und mit `N = 400` im
Belastungsmodus (je 1.400 bis 8.500 junge und ebenso viele volle
Sammlungen), zusammen in knapp 2 Minuten. Bei jedem Push laufen sie
im Debug-Build mit `N = 20.000` (jedes mit mindestens einer jungen
Sammlung) und mit `N = 8` im Belastungsmodus.

Der vierte Job führt dieselben drei Läufe über Test262 mit einem
Zwischenspeicher für Bytecode aus (`mb_js::code_cache`, Schritt 11b), den
alle Tests teilen, 256 MiB groß. Jede Variante außer Modulen läuft zweimal:
beim ersten Mal übersetzt der Agent die Hilfsdateien, soweit sie noch nicht
im Speicher liegen, und den Test und legt sie ab, beim zweiten Mal lädt er
alles aus dem Speicher und führt es ohne Syntaxbaum aus. Vorher muss sich
jedes Script, das der Übersetzer kann, speichern lassen und unverändert
zurückkommen; sonst scheitert die Variante, statt unbemerkt ohne Speicher
zu laufen. Auch hier gelten dieselben Dateien der erwarteten Fehlschläge.
Am 27.11.2026 brauchten die Läufe im Release-Build auf vier Kernen gut
1,5 Minuten für `language/` und knapp 2 Minuten für `built-ins/` mit
`annexB/built-ins/`, und die Zahlen waren dieselben wie ohne Speicher.
Derselbe Job läuft `language/` noch einmal über den Speicher auf der
Platte aus `mb-storage` (Schritt 11c), in einem eigenen Ordner unter dem
temporären Verzeichnis und mit einer Grenze von 16 MiB. Die Einträge von
`language/` brauchen weit mehr, also entfernt der Speicher beim Ablegen
immer wieder die ältesten Dateien; die Hilfsdateien und der Test bleiben
zwischen den zwei Läufen einer Variante, denn sie wurden zuletzt gebraucht.
Am 27.11.2026 brauchte dieser Lauf im Release-Build 81 Sekunden, mit
denselben erwarteten Fehlschlägen.

Der fünfte Job führt die drei Läufe mit jedem Funktionsrumpf nur vorgeprüft
aus (`PreCheck::ALL`, Schritt 12): Der Parser behält keinen Rumpf, den er
verwerfen kann, auch keinen kleinen, tiefen oder sofort aufgerufenen, und
jede Funktion wird erst bei ihrem ersten Aufruf nachgelesen. Die Läufe bei
jedem Push nutzen die Vorgabe des Agents (`PreCheck::DEFAULT`), dieser Job
also auch die Fälle, die sie ausnimmt. Es gelten dieselben Dateien der
erwarteten Fehlschläge. Am 28.11.2026 brauchten die drei Läufe im
Release-Build auf vier Kernen zusammen knapp 1,5 Minuten, so lange wie mit
der Vorgabe.

Ein fünfter Job gehört nicht zur Engine: Er hasht die vier großen
Nachrichten des ACVP für SHA-256 (1, 2, 4 und 8 GiB) mit `mb-crypto`
(`cargo test --locked --release -p mb-crypto --lib -- --ignored
acvp_large_data`). Am 27.11.2026 brauchte er dafür gut 70 Sekunden und 1 GiB
Speicher.

## Fehler und Ressourcen

Harness und Test teilen 100.000 Arbeitsschritte. Der logische Heap ist auf
8 MiB begrenzt. Wie bei der [Ausführungsquote](m2-ausfuehrungsbudget.md) sind
dies keine vollständigen Grenzen für Prozess-RAM, Parser-/Compilerarbeit,
native Einzelkosten oder Wandzeit.

Ein positiver Test muss normal enden. Bei einem negativen Laufzeittest
müssen sowohl Phase als auch die genaue Fehlerart passen. Die Engine
meldet ein Größenlimit des äußeren Compilers derzeit ebenfalls als
`RangeError`; deshalb werden Parse und Übersetzen bei negativen
Laufzeittests vorab separat geprüft. Ein Compilerlimit kann so keinen
erwarteten Laufzeitfehler erfüllen.

`INTERPRETING.md` vergleicht den Namen des Konstruktors der geworfenen
Ausnahme. Der Läufer liest dafür weder `constructor` noch `name`, sondern
ordnet ohne JavaScript ein: Ein Fehler der Engine, den kein `catch` fing,
zählt nach seiner Art. Ein Fehlerobjekt zählt als RangeError,
ReferenceError, SyntaxError, TypeError oder EvalError, wenn sein direkter
Prototyp der Prototyp dieser Art in einem Realm des Agents ist; einen
EvalError wirft die Engine selbst nie, nur ein Test mit
`throw new EvalError(…)`. Ein Objekt, dessen
direkter Prototyp `Test262Error.prototype` ist, gelesen als eigene
Dateneigenschaften des globalen Objekts und des Konstruktors, zählt als
`Test262Error`. Strings, Objekte mit passendem `name` oder `constructor` und
Objekte, die nur weiter oben in ihrer Prototypkette einen dieser Prototypen
haben, zählen nicht; das ist strenger als der Vergleich der Namen. Als
erwartete Art liest der Metadatenleser bisher nur diese sechs, EvalError
seit Schritt 13b für drei Dateien unter `annexB/language/comments/`, und
nur in der Phase `runtime`; URIError und Error lehnt er ab, sie erwartet
kein Test.
Bei der Beobachtung werden keine JavaScript-Getter oder Konversionen
aufgerufen.

Harness-Fehler, nicht unterstützter Code, fehlende Testdaten, Speicher- und
Arbeitserschöpfung sind Fehlschläge. Sie werden nicht übersprungen und können
keinen erwarteten JavaScript-Fehler erfüllen. Nach jeder Auswertung werden
Register, ausstehende Ausnahme und Heap geprüft, nach dem Test zusätzlich
eine Sammlung mit Heapprüfung durchgeführt. Eigene Tests des Läufers prüfen
unter anderem absichtlich falsche Assertions und ihre Meldungen,
`assert.throws`, NaN und +/-0, falsche Fehlerart und Phase, `Test262Error`
als erwartete Art, Harness-Fehler, Realm-Isolation, `print` und `$262`
samt den Attributen, gemeinsame Quoten und geworfene Objekte mit nicht
aufzurufenden Gettern.

## Anschluss für Claude

1. Die übrigen Teile der Host-API aus `INTERPRETING.md` mit den Teilen der
   Engine ergänzen, die sie brauchen. Module laufen seit Teil 9c-1, `import()`
   und `await` auf oberster Ebene seit Teil 9c-2; mit Script Records wird
   bei `import()` aus einem Script das Script der *referrer* statt des
   Realms. Neue Anforderungen im Metadatenleser ausdrücklich ergänzen.
2. Neue Fälle mit Pfad in die feste Liste aufnehmen, wenn sie auch im
   Belastungsmodus laufen sollen. Für die feste Liste gibt es keine
   Ausnahmeliste; die erwarteten Fehlschläge gelten nur für den Lauf über
   `language/`.
3. Mit jedem neuen eingebauten Objekt weitere Teile von `built-ins/` und
   `annexB/built-ins/` in den Lauf mit erwarteten Ergebnissen aufnehmen: je
   Teil ein Eintrag in `BUILT_INS` oder `ANNEX_B_BUILT_INS` in
   `language.rs` und sein Pfad in `tools/testdata`. `annexB/language/` läuft
   seit Schritt 13b ganz.
4. `$262.IsHTMLDDA` mit einem Objekt mit [[IsHTMLDDA]] (Anhang B.3.6), wenn
   die Engine es für `document.all` bekommt: `typeof` ergibt
   `"undefined"`, ToBoolean *false*, `==` mit *null* und *undefined*
   *true*. Danach müssen die 16 Dateien unter `annexB/language/` und die
   sieben unter `annexB/built-ins/` bestehen.

Von elf bei der Vorbereitung untersuchten Dateien sind fünf seit Schritt 8a
in der Auswahl (`expressions/call/11.2.3-3_4.js`, `11.2.3-3_6.js`,
`11.2.3-3_7.js` und die beiden unter `expressions/instanceof/`) und drei
seit Schritt 8b (`expressions/arrow-function/cannot-override-this-with-thisArg.js`,
`expressions/exponentiation/exp-operator-evaluation-order.js` und
`expressions/new/ctorExpr-isCtor-after-args-eval.js`, die `Array` mit
`forEach` und `push` brauchen). Drei benötigten bei der Vorbereitung noch
fehlende Standardbibliothek und sind deshalb nicht Teil dieser Auswahl:

| Test unter `test/language/` | Voraussetzung |
| --- | --- |
| `expressions/call/11.2.3-3_5.js` | `eval` |
| `expressions/exponentiation/applying-the-exp-operator_A23.js` | `Math.PI`, `Math.E` |
| `expressions/exponentiation/exp-operator-precedence-update-expression-semantics.js` | `Math.pow` |

Alle drei Voraussetzungen gibt es inzwischen, `Math` seit Schritt 8c und
`eval` seit Schritt 9a, und die drei Dateien bestehen im Lauf über
`language/`. Sie sind konkrete Kandidaten für die nächste Erweiterung der
Liste.

Die 34 Dateien mit dem Feature `tail-call-optimization` sind ebenfalls nicht
in der Auswahl. Mit `$MAX_ITERATIONS` aus `tcoHelper.js` brauchen sie etwa
1,5 bis 2,6 Millionen Arbeitsschritte, gemessen an den 30, die mit größerem
Budget bestehen; das ist mehr als die 100.000 der Auswahl. Von den übrigen
vier brauchten zwei `eval`, eine davon auch `with`, und zwei Templates mit
Tag. Seit Schritt 9a kommt die ohne `with` wie die 30 bis an die Quote,
seit Schritt 9b auch `expressions/call/tco-non-eval-with.js`. Dafür ist ein
Aufruf eines Bezeichners `eval` in Endposition, dessen Wert nicht %eval%
ist, jetzt ein echter Endaufruf; vorher legte er einen Rahmen an und hätte
den Stapel wachsen lassen. Ihre Endpositionen prüfen auch eigene Tests in `compiler/tests.rs`, die
Rekursion ohne wachsenden Registerstapel `script/tests.rs`. Weitere
Sprachfunktionen bleiben mit ihren Implementierungen zu ergänzen. Iteratoren, Destrukturierung, Generatoren, Klassen mit Feldern
und privaten Namen, async-Funktionen, `for await` und async-Generatoren gibt es schon, Dateien dazu stehen aber noch nicht in der
Auswahl; sie laufen bisher nur im Lauf über `test/language/` ohne
erzwungene Sammlungen.
Diese Auswahl behauptet nicht, sie abzudecken.
