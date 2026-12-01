# WebIDL: exakte Ganzzahlliterale für Defaults und Konstanten

## 1. Basis und genaue Grenze

Dieses eigenständige A2-Teilpaket basiert auf Main
`c1ad66b152335b81d54d8f2b8e3b864b2fc245c7`. Es benötigt das noch unveröffentlichte
Wertauswahlmodell nicht und ergänzt den reinen Baustein für die acht festen
IDL-Ganzzahltypen zur späteren Default-/Konstantenmaterialisierung.
Die genaue Abhängigkeitsbasis und die tatsächlichen Prüfungen stehen im PR.
Claudes Engine, DOM-Modul, Bindings von Hand und Standdateien bleiben unverändert.

Gelesen: WHATWG WebIDL,
[296213a1d9c8293850295c6e77d3b13dce8681a9](https://github.com/whatwg/webidl/blob/296213a1d9c8293850295c6e77d3b13dce8681a9/index.bs),
§idl-byte bis §idl-unsigned-long-long, §idl-const (»value of integer tokens«)
und die Integer-Regel §prod-integer:
`-?([1-9][0-9]*|0[Xx][0-9A-Fa-f]+|0[0-7]*)`.
Der vorhandene Typprüfer dient nur dem Abgleich; sein Verhalten und seine Tests
werden nicht geändert. Keine fremden Algorithmen, Testdaten oder Abhängigkeiten.

## 2. IDL-Token direkt in exakte Ganzzahlen einlesen

`conversion::literals::integer[_within]` liest genau ein vollständiges Token.
Es akzeptiert Dezimal-, Hexadezimal- und Oktalform sowie ein führendes Minus.
Es trimmt keinen Leerraum und akzeptiert keine JS-Präfixe 0b/0o, Unterstriche,
Pluszeichen, Dezimalbrüche, Exponenten oder anschließende Kommentare.
Das Vorzeichen bleibt bei der Betragsprüfung getrennt; i64::MIN und u64::MAX
sind so direkt darstellbar. Negative Null ergibt die jeweilige Integer-Null.

Der Parser verwendet checked_mul/checked_add und den exakten Zielbereich.
Überlauf ergibt Range; ungültige Zeichen bleiben auch nach einem übergelaufenen
Präfix Syntax. Keine Number-/f64-Zwischenstufe: 2^53+1 bleibt exakt.
Erst ein ausdrücklich späterer Aufruf von Integer::to_number rundet nach JS.

IDL-Literale sind bereits Werte des deklarierten Typs: -1 oder 256 werden für
octet abgelehnt, statt wie JS-Zahlen modulo 256 umgerechnet oder geklemmt zu
werden. Clamp/EnforceRange gehören zur JS-Konvertierung, nicht zum Reparieren
ungültiger deklarativer Defaults. Der Aufrufer wählt den bereits geprüften
IntegerType aus seiner Typbeschreibung.

## 3. Ressourcen und Fehler getrennt halten

Standard: 4.096 Eingabebytes und 8.193 Schritte. Ein Eingangsschritt, einer pro
Eingabebyte und einer pro Ziffer decken die lineare Prüfung ab; ein maximal langes
gültiges Token passt in die Standardquote. Die Bytegrenze wird vor dem Lesen
geprüft. Keine Allokation, Rekursion, neuen Crates oder unsafe-Ausnahmen.
Syntax, Range, Limit und Exhausted(Steps/Cancelled) bleiben getrennt.
Auch leere Eingabe beachtet ein gesetztes Abbruchsignal.

## 4. Unabhängige Nachweise und eigene Seeds

Acht neue Bibliothekstests prüfen kleine Zahlen erschöpfend, alle acht Integer-
Grenzen samt Nachbarn in allen Radizes, den Bereich jenseits 2^53, i64::MIN,
u64::MAX, ungültige volle Tokens, Syntax nach Überlauf, negative/führende Null,
maximale Standardlänge, exakte/um eins zu kleine Quote und Abbruch.
Die Erwartung verwendet checked TryFrom für die acht Rust-Integerbreiten.

Das neue Fuzz-Orakel kombiniert den unabhängig vorhandenen WebIDL-Tokenizer mit
dem u128-Standardparser und checked Zielkonvertierungen. Es verwendet nicht die
Produktions-Ziffernschleife oder deren Zielbereichsformel. Rohdaten werden auf
64 Bytes begrenzt, danach als UTF-8-Lossy-Referenztext geprüft; daraus entstehen
höchstens 192 Bytes. Zusätzlich werden aus acht Bytes exakte Werte in fünf
lexikalischen Formen erzeugt. Alle Abfragen haben eigene begrenzte Quoten.
Zwei neue Modelltests decken sämtliche Einzelbytes und Integer-Bitgrenzen ab.

`fuzz/seed_webidl_integer_literals.py` erzeugt zwölf eigene synthetische Seeds.
Vorhandene Seeds bleiben erhalten; Wiederholung und frischer Zielordner werden
bytegleich geprüft. Rohlogs/Korpora/Artefakte bleiben nach SECURITY.md privat.

## Tatsächlich abgeschlossene Abnahme

| Prüfung | Tatsächliches Ergebnis |
| --- | --- |
| Vollständiger begleitender Workspace-Basislauf | 1972 Tests bestanden; enthält zusätzlich die unveröffentlichte Wertauswahlvorarbeit |
| Daraus bytegleiche JS-/Test262-Komponente | 769 Unit- und zwei Doc-Tests bestanden, 16 regulär ignored |
| Eigenständiger Stand, alle Workspace-Komponenten außer mb-js | 1192 bestanden, 1 regulär ignored |
| Darin WebIDL / CLI | 478 / 28 bestanden |
| Neue Bibliotheks-/Fuzz-Modelltests | acht / zwei |
| Eigenständige vollständige Fuzz-Library | 189 Tests bestanden |
| Eigenständige Linux-/Windows-Ziel-Lints und Fuzz-Clippy | jeweils -D warnings bestanden |
| Formatierung / Datagen / Abhängigkeiten | beide Formatprüfungen, sechs Tabellen und Wächter bestanden |
| Gepinnte Sammlungen / Python-Läufer | elf Sammlungen und sieben Läufertests bestanden |
| Gemeinsame unveränderte Renderer-Komponenten | 398 Referenzen ohne einfarbige Flächen und zehn Fenster-Messpunkte bestanden |
| Eigenständiges WebIDL-ASAN-Ziel, 30 Sekunden, Seed 1 | 310 Ausführungen, 425 MiB Spitzen-RSS; kein Fund in diesem begrenzten Lauf |
| Synthetische Seeds | 692 erhalten + zwölf neu = 704, davon 309 WebIDL; wiederholt/frisch bytegleich |

Der volle Basislauf wurde mit Main c1ad66b152335b81d54d8f2b8e3b864b2fc245c7 und der separaten
Wertauswahlvorarbeit gestartet. Die 448 übrigen Dateien einschließlich
mb-js, seiner Abhängigkeiten und der Buildkonfiguration sind zum eigenständigen
Stand bytegleich. Die aktuelle Integration führt cargo test --workspace --exclude
mb-js aus; es wird kein zweiter vollständiger lokaler Test262-Lauf behauptet.
Die vollständige Fuzz-Library und der ASAN-Lauf gehören zum tatsächlichen
eigenständigen Stand ohne das unveröffentlichte Auswahlmodul. Das Integer-
Produktionsmodul und seine Tests blieben über die Trennung hinweg bytegleich.
__asan_init wurde im gebauten Binary nachgewiesen; während des Basislaufs wurden
dessen eigene Testprogramme nicht überschrieben.
Vor Push folgt der frische CRLF-Checkout des Veröffentlichungskommitts: drei neue
Rust-Dateien mit CRLF, sechs Tabellen weiterhin LF, beide Formatprüfungen,
Datagen und alle 506 WebIDL-/CLI-Tests. Native Windows-/macOS-Tests und PR-CI
werden nicht als lokale Erfolge ausgegeben; Matthias mergt nach der CI.

## 5. Weiterhin offen

Dies implementiert keinen vollständigen Default-Dispatcher über TypeIds und
Default-NodeIds, keine beliebig großen bigint-Literale und keine Float-/String-/
Enum-/Container-Materialisierung. Diese Stufen verwenden den Baustein später;
der Binding-Generator ruft weiterhin die tatsächliche Plattformlaufzeit auf.
Die älteren Standformulierungen in Architektur/Arbeitsweg bleiben bei Claude;
dieses Paket beschreibt den tatsächlichen Code und ändert kein M2-Kriterium.
