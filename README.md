# MeinBrowser
Ein unabhängiger, ressourcenschonender Open-Source-Browser mit eigener Engine. Ziel ist die Unterstützung von Chrome- und Firefox-Erweiterungen; implementiert sind bisher die Grundlagen zur Darstellung lokaler HTML- und XHTML-Dateien (M0 und M1, abgeschlossen) und große Teile der JavaScript-Engine (M2, läuft); Skripte in Seiten laufen im Programm aber noch nicht. Netzwerk, Oberfläche und Erweiterungen fehlen noch.

Architekturkonzept (Deutsch): [docs/architektur.md](docs/architektur.md). Wo die Ziele und die Meilensteine heute stehen, zeigen dort die Abschnitte [1.3](docs/architektur.md#13-stand-der-ziele) und [12.1](docs/architektur.md#121-stand-der-meilensteine).

Grundsatz ist eigener Browsercode. Geplant ist eine optionale Widevine-Anbindung für DRM: standardmäßig deaktiviert, nur nach Zustimmung und in einem eigenen eingeschränkten Prozess. Sie ist noch nicht implementiert; Lizenzierung, Plattformen und Verfügbarkeit bei Streamingdiensten sind gesondert zu klären. Die Entscheidung und Schutzgrenzen stehen in [Abschnitt 4.13 der Architektur](docs/architektur.md#413-bilder-audio-und-video).

Sicherheitslücken bitte vertraulich melden, siehe [SECURITY.md](SECURITY.md).

## Entwicklungsstand

Stand 1.12.2026, nach PR #188. Bis M5 ist der Browser nur für Entwicklung und Tests gedacht: Es gibt noch kein Netzwerk, keine Sandbox und keine Oberfläche. Ausführlich stehen der Stand je Ziel in [1.3](docs/architektur.md#13-stand-der-ziele), je Meilenstein in [12.1](docs/architektur.md#121-stand-der-meilensteine) und die nächsten Schritte in [12.2](docs/architektur.md#122-nächste-schritte) der Architektur.

| Meilenstein | Stand | Erreicht |
|---|---|---|
| M0 Fundament | abgeschlossen | Workspace, CI für Linux, Windows und macOS, Abhängigkeitswächter, Fenster mit Eingabe und CPU-Bildausgabe über einen eigenen X11-Client, Win32 und AppKit |
| M1 Erstes Dokument | abgeschlossen am 26.10.2026 | Lokale HTML- und XHTML-Dateien werden angezeigt, mit Scrollen und hohen Auflösungen. Alle 398 Referenztests aus `css/CSS2/normal-flow/` der WPT bestehen. |
| M2 JavaScript | läuft seit 30.10.2026 | Die Engine `mb-js` mit allen zwölf Schritten des Plans, Schritt 13 mit den übrigen Lücken in der Sprache, Schritt 15 mit allen Unicode-Eigenschaften für `\p{…}` und Schritt 16 mit `Temporal`. Test262 ohne Intl besteht zu gut 95 Prozent, die Grenze von 85 Prozent für M2 ist damit erreicht (siehe unten). testharness.js läuft bisher in einer JavaScript-Shell ohne DOM, nachts über alle Dateien `*.any.js` der WPT (Schritt 14). WebIDL-Parser mit Namensindex und ersten Typ- und Memberprüfungen. Aus Schritt 17 (Skripte im Dokument) die Laufzeit für Plattformobjekte und Bindings mit DOMException (17a) sowie der Realm mit `Window` und die Ereignisschleife in `mb-web` (17b). |
| M3 Netzwerk | Vorarbeiten | Deflate und zlib (`mb-compress`), SHA-256 mit den Testvektoren des NIST (`mb-crypto`) |
| M4 Modernes Layout und GPU | Vorarbeiten | Scrollen des Viewports, Skalierung für hohe Auflösungen |
| M5 Alltagstauglich | Vorarbeiten | PNG und das erste Einzelbild von GIF, in `mb-storage` ein Zwischenspeicher auf der Platte (bisher für Bytecode) |
| M6 bis M10 | nicht begonnen | |

### Was schon geht

- **Seiten ohne Skripte:** `meinbrowser seite.html` zeigt eine lokale Datei mit Encoding (alle 40 Kodierungen des WHATWG Encoding Standard), URL, HTML-Parser, XML und XHTML, Dokumentspeicher, CSS mit Selektoren, Kaskade, `@media`, `@supports`, `@import` und berechneten Werten, Block- und Inline-Layout, Systemschriften (TrueType und OpenType) mit einfacher Textformung, PNG und GIF sowie dem CPU-Renderer. Die Tokenizer-Tests aus html5lib-tests bestehen bis auf `xmlViolation.test`, die Baumaufbau-Tests bis auf vier Dateien, die laufende Skripte erwarten; alle URL-Testdaten der WPT bestehen.
- **JavaScript (`mb-js`):** eigener Lexer und Parser für Scripts, Module und reguläre Ausdrücke, Bytecode für eine Registermaschine mit Interpreter und ein kopierender Garbage Collector mit zwei Generationen und Schreibbarriere. Die Sprache reicht bis zu Klassen mit privaten Feldern, Generatoren, `async` und `await`, async-Generatoren, Destrukturierung, Templates mit Tag, `using` und `await using`, `eval`, `with` und Modulen mit `import()` und `await` auf oberster Ebene, dazu Funktionsdeklarationen mit Marke nach Anhang B.3.1. Eingebaute Objekte ohne Intl: `Object`, `Function`, `Array`, `String`, `RegExp` mit eigener Engine und allen Unicode-Eigenschaften aus ECMA-262 nach Unicode 18.0.0, `Number`, `BigInt`, `Math`, `Date`, `JSON`, `Symbol`, `Boolean`, `Promise`, `Iterator` mit den Helfern, `Map`, `Set`, `WeakMap`, `WeakSet`, `WeakRef`, `FinalizationRegistry`, `DisposableStack`, `AsyncDisposableStack`, `ArrayBuffer`, `SharedArrayBuffer`, `DataView`, die typisierten Arrays, `Atomics`, `Reflect`, `Proxy`, die Fehlerobjekte und von `Temporal` bisher der Namensraum mit `Temporal.Duration`, `Temporal.PlainTime`, `Temporal.PlainDate`, `Temporal.PlainDateTime`, `Temporal.PlainYearMonth`, `Temporal.PlainMonthDay`, `Temporal.Instant`, `Temporal.Now` und `Temporal.ZonedDateTime`, dazu `Date.prototype.toTemporalInstant` und `relativeTo` mit Zeitzone; als Zeitzonen gibt es bisher nur UTC und feste Abstände, als Kalender nur `iso8601`. Die Rechnung für `Temporal` steht in der eigenen Crate `mb-temporal`, siehe [docs/m2-temporal.md](docs/m2-temporal.md). Übersetzter Bytecode von Scripts lässt sich speichern und nach strenger Prüfung ohne Syntaxbaum wieder ausführen, mit einem Zwischenspeicher im Arbeitsspeicher oder auf der Platte (`mb-storage`, mit einer Grenze für die Bytes, die den am längsten ungenutzten Eintrag verdrängt). Kopf und Schlüssel enthalten eine Kennung des Baus der Engine, Einträge eines anderen Baus passen also nicht. Module und Code aus `eval` und `Function` werden noch nicht gespeichert, und das Programm `meinbrowser` nutzt den Speicher noch nicht, weil Seiten noch keine Skripte ausführen. Funktionsrümpfe prüft der Parser zunächst nur vor, mit allen frühen Fehlern, und liest sie erst beim ersten Aufruf ganz; nach der Vorgabe gilt das für Rümpfe ab 32 Knoten mit höchstens 128 Ebenen Verschachtelung, Funktionsausdrücke direkt hinter `(` oder `!` liest er gleich ganz.
- **WPT mit testharness.js:** `tools/testrunner` führt Tests mit testharness.js in einer JavaScript-Shell ohne DOM aus, bisher 87 Dateien: 78 unter `wasm/jsapi/`, die die WPT für die Shell vorsehen, und 9 unter `js/builtins/weakrefs/`. Die Harness läuft in 76 davon, es besteht aber erst 1 von 720 Untertests, vor allem weil WebAssembly fehlt und die Dateien zu `weakrefs` `FinalizationRegistry.prototype.cleanupSome` brauchen, das nicht in ECMA-262 steht. Die erwarteten Ergebnisse stehen in `tools/testrunner/testharness-erwartet.txt`. Nachts und bei Pull Requests, die `crates/mb-js/`, `tools/testrunner/` oder `tools/testdata/` ändern, laufen außerdem alle 1.783 Dateien `*.any.js` der WPT in der Shell, jede als eigene Variante: Beim festen Commit der WPT ist die Harness in 1.194 davon OK, und 228 von 12.014 Untertests bestehen (1,9 Prozent). Meist fehlen Web-APIs wie `WebSocket` oder `Response`. Seit Schritt 17a gibt es DOMException auch in der Shell; unter `webidl/ecmascript-binding/es-exceptions/` bestehen damit 118 von 124 Untertests, die übrigen sechs brauchen `stack` aus dem Vorschlag „Error.prototype.stack“. Die Zahlen je Bereich stehen im Kopf von `tools/testrunner/testharness-alle-erwartet.txt`, die Beschreibung in [docs/m2-wpt-testharness.md](docs/m2-wpt-testharness.md).
- **Kryptografie (`mb-crypto`):** SHA-256 nach FIPS 180-4 hinter einer schmalen Anbieter-Schnittstelle, geprüft mit den Testvektoren des NIST aus CAVP und ACVP. Weitere Verfahren und TLS fehlen noch.
- **WebIDL (`mb-webidl`):** Tokenizer, Syntaxparser, Namensindex über mehrere Quellen und erste semantische Prüfungen für Typen und Member, aufrufbar mit `webidl-check`.
- **Laufzeit für Bindings (`mb_js::platform`, Schritt 17a):** Schnittstellen- und Prototypobjekte nach WebIDL je Realm, Plattformobjekte mit Plätzen für den Host und Markenprüfung, das globale Objekt mit [Global] über einen Hook des Hosts, die Umwandlungen in die Typen von WebIDL und DOMException. Bindings für das DOM gibt es damit noch nicht; die ersten entstehen ab 17d von Hand, später erzeugt sie der Generator, siehe [docs/m2-bindings-laufzeit.md](docs/m2-bindings-laufzeit.md).
- **Window und Ereignisschleife (`mb-web`, Schritt 17b):** Über `Page::load_with_scripts` führt eine Seite ihre eingebetteten klassischen Skripte aus, mit eigenem Agent und einem Realm, dessen globales Objekt `Window` ist (`window`, `self`, `setTimeout`, `setInterval`, `clearTimeout`, `clearInterval`, `queueMicrotask`, `reportError`). Dazu kommen eine Warteschlange für Tasks, Microtask-Checkpoints nach jedem Skript und jeder Task, eine Quote je Task und eine virtuelle Uhr für Tests; mit Skripten trifft `@media (scripting)` zu. Bis 17c laufen die Skripte erst nach dem Parsen in Baumreihenfolge, das Programm `meinbrowser` schaltet sie noch nicht ein, und das DOM kommt mit 17d, siehe [docs/m2-ereignisschleife.md](docs/m2-ereignisschleife.md).
- **Absicherung:** Abhängigkeitswächter, 30 Fuzz-Ziele bei Pull Requests mit Codeänderungen und nachts, Arbeits- und Bytebudgets für Seiten, ein Schrittbudget für JavaScript und nachts Belastungstests für den Garbage Collector, Test262 über die Zwischenspeicher für Bytecode und mit jedem Funktionsrumpf nur vorgeprüft sowie große Nachrichten bei SHA-256.

### Test262

Alle 48.517 Syntaxläufe bestehen. Ausgeführt werden die Teile, deren eingebaute Objekte es schon gibt:

| Bereich | Dateien bestanden | Varianten bestanden |
|---|---|---|
| `test/language/` | 23.252 von 23.296 | 43.742 von 43.794 |
| `test/built-ins/`, fertige Teile mit `Temporal/` | 22.453 von 23.184 | 44.644 von 46.085 |
| `test/annexB/built-ins/` (`Date`, `Function`, `Object`, `RegExp`, `String`) | 168 von 178 | 336 von 356 |
| `test/annexB/language/` | 829 von 845 | 863 von 895 |
| zusammen | 46.702 von 47.503 | 89.585 von 91.130 |

Das sind gut 95 Prozent der 48.882 Testdateien ohne `intl402/` und `staging/`. Für M2 gilt seit dem 28.11.2026 als Grenze mindestens 85 Prozent. Für M5 gilt seit dem 29.11.2026 statt 95 Prozent: mindestens so gut wie die beste große Engine auf test262.fyi, gezählt wie dort, also je Datei, mit den Vorschlägen im Nenner und ohne `intl402/`, `staging/` und `harness/`. Am 29.11.2026 war das JavaScriptCore mit 98,9 Prozent, bei uns sind es so gezählt nach Schritt 16 96,7 Prozent ([12.2](docs/architektur.md#122-nächste-schritte) und [14](docs/architektur.md#14-offene-entscheidungen) der Architektur). Unter `test/built-ins/Temporal/` bestehen 4.586 von 4.595 Dateien, davon 539 der 540 unter `Duration/`, 646 der 648 unter `PlainDate/`, 768 der 770 unter `PlainDateTime/`, 894 der 898 unter `ZonedDateTime/` und alle unter `Instant/`, `Now/`, `PlainMonthDay/`, `PlainTime/` und `PlainYearMonth/`; die neun übrigen machen hunderte Rechnungen in Schleifen und erschöpfen die Quote von 100.000 Arbeitsschritten. `test/built-ins/Date/` besteht seit 16d ganz, auch die acht Dateien unter `prototype/toTemporalInstant/`. Die 441 Dateien unter `test/built-ins/RegExp/property-escapes/generated/` gleichen je Eigenschaft alle 1.114.112 Codepunkte ab und erschöpfen damit die Quote von 100.000 Arbeitsschritten; ihre Mengen sind einmal außerhalb der Läufe geprüft und entsprechen denen aus Unicode 18.0.0. Unter `test/language/` scheitert keine Datei mehr daran, dass der Übersetzer etwas nicht kann. Die 16 übrigen Dateien unter `test/annexB/language/` brauchen `$262.IsHTMLDDA`, also ein Objekt wie `document.all` (Anhang B.3.6), das der Host noch nicht hat. Die Zahlen stehen in den Kopfzeilen der Listen erwarteter Fehlschläge unter `crates/mb-js/src/script/test262/`; welche Teile von `test/built-ins/` fertig sind, steht in `language.rs` daneben. Nachts laufen dieselben Dateien auch über den Zwischenspeicher für Bytecode im Arbeitsspeicher (`test/language/` zusätzlich über den auf der Platte) und mit jedem Funktionsrumpf nur vorgeprüft, jeweils gegen dieselben erwarteten Fehlschläge.

### Was noch fehlt

- **Skripte in Seiten:** Das Programm `meinbrowser` führt noch keine Skripte aus. Von Schritt 17 fehlen 17c bis 17f: ein fortsetzbarer Parser mit dem Ausführen von `script`-Elementen (auch externe Skripte und Module fehlen noch), der erste Umfang des DOM mit Bindings von Hand, testharness.js im Dokument und `document.write`. Dazu fehlt der Binding-Generator für WebIDL.
- **In `mb-js`:** unter anderem die Funktionen für URIs, `Intl` und für `Temporal` die Zeitzonen der IANA, die später als eigener Schritt kommen, und andere Kalender, die mit `Intl` in M5 kommen.
- **Alles ab M3:** Netzwerk und TLS, modernes Layout wie Flex, Grid, Floats, Positionierung und Tabellen, Ausgabe über die GPU, Prozessisolation und Sandbox, Speicherung, Oberfläche, Erweiterungen, Medien und WebAssembly. Die Crates dafür (`mb-net`, `mb-gpu`, `mb-shader`, `mb-ipc`, `mb-ui`, `mb-ext`, `mb-media`, `mb-wasm`, `mb-devtools`) sind noch leer, `mb-crypto` hat bisher nur SHA-256 und `mb-storage` nur den Zwischenspeicher auf der Platte.

Der Plan in zwölf Schritten für `mb-js`, Schritt 13 mit den übrigen Lücken in der Sprache, Schritt 14 mit dem Läufer für testharness.js, Schritt 15 mit den Unicode-Eigenschaften der regulären Ausdrücke und Schritt 16 mit `Temporal` sind umgesetzt, von Schritt 17 mit den Skripten im Dokument die Teile 17a und 17b. Für M2 fehlen noch die geprüfte Beschreibung der Typen und Member in WebIDL mit dem Binding-Generator und die Teile 17c bis 17f bis zum Läufer für testharness.js im Dokument, danach folgt M3.

## Bauen und prüfen

Voraussetzung ist eine aktuelle stabile Rust-Toolchain mit rustfmt und clippy.

```sh
cargo run -p deps-guard                                # keine externen Abhängigkeiten
cargo run -p datagen -- --check                        # generierte Tabellen passen zu data/
cargo fmt --all --check                                # Formatierung
cargo clippy --workspace --all-targets -- -D warnings  # Lints
cargo run -p testdata                                  # externe Testdaten holen (einmal vor den Tests)
cargo test --workspace                                 # Tests
cargo run --release -p testrunner                      # Referenztests für M1 (WPT, normal-flow)
cargo run --release -p testrunner -- --testharness     # WPT mit testharness.js in der Shell
cargo run -p meinbrowser                               # Fenster mit Testbild (Meilenstein M0)
cargo run -p meinbrowser -- --selbsttest               # zeigt das Testbild und prüft es
cargo run -p meinbrowser -- seite.html                 # zeigt eine lokale HTML- oder XHTML-Datei (M1)
```

Unter Linux braucht das Fenster einen X-Server (unter Wayland über XWayland). Ohne Bildschirm geht es mit `xvfb-run cargo run -p meinbrowser -- --selbsttest`.

Fremde Crates sind nicht erlaubt, auch nicht als dev- oder build-dependency.

Einzige Ausnahme ist das Fuzzing unter `fuzz/`: ein eigener Cargo-Workspace mit `cargo-fuzz` und `libfuzzer-sys` (entschieden am 30.10.2026). Es wird nicht ausgeliefert, und kein Crate des Browsers hängt davon ab. Anleitung: [docs/fuzzing.md](docs/fuzzing.md).

Die Belastungstests laufen nachts über `.github/workflows/belastung.yml` im Release-Build, von Hand zum Beispiel mit `cargo test --locked --release -p mb-js --lib -- --ignored script::gc_tests::` für den Garbage Collector und `cargo test --locked --release -p mb-crypto --lib -- --ignored acvp_large_data` für die großen Nachrichten des ACVP bei SHA-256 (1 bis 8 GiB). Die Aufrufe für Test262 im Belastungsmodus, über die Zwischenspeicher für Bytecode und mit vorgeprüften Rümpfen stehen in [docs/m2-test262-ausfuehrung.md](docs/m2-test262-ausfuehrung.md#nächtliche-belastungstests). Den nächtlichen Lauf über alle Dateien `*.any.js` der WPT startet `.github/workflows/wpt.yml`; wie man ihn von Hand aufruft, steht in [docs/m2-wpt-testharness.md](docs/m2-wpt-testharness.md#nächtlicher-lauf-schritt-14b).

WebIDL-Dateien gemeinsam prüfen: `cargo run --locked -p webidl-check -- api.idl dependencies.idl`. Geprüft werden Syntax, Namen und Verweise und erste semantische Regeln für Typen und Member; Bindings erzeugt das Werkzeug nicht. Umfang und noch fehlende Prüfungen stehen in [docs/m2-webidl-index.md](docs/m2-webidl-index.md).

Tabellen aus Rohdaten unter `data/` (zurzeit die Unicode-Zeichendatenbank mit der IDNA-Zuordnungstabelle und den Emoji-Dateien, die Daten des WHATWG Encoding Standard, die benannten Zeichenreferenzen, die CSS-Blöcke aus dem Abschnitt „Rendering“ des HTML Standard und die normative WebIDL-Grammatik) erzeugt `cargo run -p datagen`. Die erzeugten Dateien werden eingecheckt.

Externe Testsammlungen (zurzeit Teile der WPT, html5lib-tests, Testdateien von Unicode, css-parsing-tests, webref, die XML-Testsuite des W3C, Deflate-Testdaten aus Go, die PNG-Testbilder von image-png, Teile von Test262 und die Testvektoren des NIST für SHA-256 aus ACVP-Server und pyca/cryptography) liegen nicht im Repository. `cargo run -p testdata` holt sie mit `git` in der Version, die `tools/testdata/src/lib.rs` festlegt, nach `target/testdata/`.
