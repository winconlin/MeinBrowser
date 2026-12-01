# WebIDL: begrenzte Stringliterale für deklarative Defaults

## 1. Basis und tatsächlich gelesene Norm

Dieses eigene A2-Folgepaket baut auf den Ganzzahlliteralen auf; der genaue
Abhängigkeitshead wird vor Veröffentlichung im PR festgehalten. Das noch private
Overload-Wertauswahlmodell ist keine Voraussetzung. Claude-/JS-/Temporal-/DOM-/
Binding-Dateien und die Standdateien bleiben unverändert.

Gelesen: WHATWG WebIDL,
[296213a1d9c8293850295c6e77d3b13dce8681a9](https://github.com/whatwg/webidl/blob/296213a1d9c8293850295c6e77d3b13dce8681a9/index.bs),
§string-literal und §prod-string. Die Tokenregel ist `"[^"]*"`: Backslashes sind
gewöhnlicher Inhalt; die Regel kennt keine Escape-Sequenzen. Die Quelle besteht
aus Unicode-Skalarwerten. Nach Entfernen der beiden U+0022-Delimiter entspricht
der Wert für DOMString/USVString dieser Skalarfolge. Für ByteString darf kein
Codepunkt über U+00FF enthalten sein (isomorphe Kodierung).
Keine fremden Algorithmen, Testdaten, Sammlungen oder Abhängigkeiten übernommen.

## 2. Ganze Tokens ohne JS-Konvertierung einlesen

`conversion::literals::string[_within]` ergänzt DOMString, ByteString und USVString.
Es entfernt genau die beiden Delimiter und erhält alle übrigen Zeichen, darunter
Backslashes, Zeilenumbrüche, NUL und kombinierende Zeichen. Kein Trimmen,
Unescaping oder Normalisieren. Ein inneres Anführungszeichen beendet nach der
Grammatik das Token; ein solcher vollständiger Eingabestring ist deshalb Syntax.
Ein Backslash vor dem abschließenden Delimiter bleibt dagegen wörtlicher Inhalt.

Die Quelle ist bereits ein gültiger Rust-str aus Skalarwerten; einzelne Surrogate
können darin nicht vorkommen. Ergänzende Codepunkte werden nach UTF-16 kodiert;
DOMString und USVString ergeben hier dieselben Codeeinheiten. Das ersetzt keine
Konvertierung beliebiger JS-Zeichenketten mit möglichen einzelnen Surrogaten.
ByteString prüft jede Codeeinheit auf den Bytebereich und meldet Range statt
abzuschneiden. Wie die vorhandenen reinen Stringkerne gibt der Baustein DomString
zurück; bei ByteString enthalten dessen Einheiten ausschließlich Bytewerte.

## 3. Grenzen vor Wachstum und genaue Fehler

Standard: 4.096 Eingabebytes und 16.385 Schritte. Ein Eingangsschritt, zwei je
Eingabebyte für Syntax/UTF-8 und zwei je ausgegebener UTF-16-Codeeinheit decken
die lineare Prüfung/Kopie einschließlich Latin-1/UTF-16-Erweiterung ab.
Die Eingabelänge steht vor Allokation; die logische Ausgabe wird nie länger als
die begrenzte Eingabe. Ausgabe bezahlt ihre Schritte vor jedem Wachstum.
Syntax, Range, Limit und Exhausted(Steps/Cancelled) bleiben getrennt. Auch ein
leeres Stringliteral prüft Abbruch und Quote. Keine Rekursion oder JS-Aufrufe.

## 4. Unabhängige Nachweise und eigene Seeds

Fünf neue Bibliothekstests prüfen wörtliche Backslashes, Newline/NUL/Tab, ergänzende
Skalarwerte und UTF-16, fehlende Normalisierung, jeden als Inhalt darstellbaren
Latin-1-Wert, ByteString-Grenzfehler, vollständige Tokens, Bytegrenze, exakte/um
eins zu kleine Quote und Abbruch. Bestehende Tests/Erwartungslisten bleiben.

Zwei neue Fuzz-Modelltests verwenden den unabhängig vorhandenen WebIDL-Tokenizer
für die Tokengrenzen und den Standardencoder für erwartete UTF-16-Einheiten.
Die ByteString-Erwartung prüft Skalarwerte statt der Produktions-Codeeinheiten.
Rohdaten werden auf 64 Bytes begrenzt und zu höchstens 192 UTF-8-Lossy-Bytes;
die zusätzlich quotierte Form bleibt unter 256 Bytes/1.025 Schritten je Abfrage.
Einzelbytes, Unicode, Quote-/Backslash-Kombinationen und breite Eingaben werden
geprüft, ohne eine JS-Engine aufzurufen.

`fuzz/seed_webidl_string_literals.py` erzeugt zwölf eigene synthetische Seeds.
Wiederholte/frische Erzeugung wird bytegleich geprüft; die vorherigen 704 Seeds
bleiben erhalten, danach 716 insgesamt / 321 WebIDL. Steuerzeichen bleiben durch
die vorhandene Regel `seeds/** -text -diff` auch bei CRLF-Checkouts unveränderte Bytes.
Rohlogs/Korpora/Artefakte bleiben nach SECURITY.md privat.

## Tatsächlich abgeschlossene lokale Abnahme

| Prüfung | Ergebnis |
| --- | --- |
| Eigener Stand, alle Workspace-Komponenten außer mb-js | 1197 Tests bestanden, ein vorhandener SHA-256-Belastungstest regulär ignored |
| Darin WebIDL / CLI | 483 / 28 bestanden |
| Neue Bibliotheks-/Fuzz-Modelltests | fünf / zwei |
| Vollständige Fuzz-Library auf genau diesem Stand | 191 Tests bestanden |
| Linux-/Windows-Ziel-Clippy und Fuzz-Clippy | jeweils -D warnings bestanden |
| Formate / Datagen / Abhängigkeiten | beide Formatprüfungen, sechs Tabellen und Wächter bestanden |
| WebIDL-ASAN, Seed 1, 30 Sekunden | 748 Ausführungen, 430 MiB Spitzen-RSS; kein Fund in diesem begrenzten Lauf |
| Synthetische Seeds | 704 erhalten + zwölf neu = 716, davon 321 WebIDL; wiederholt/frisch bytegleich |

Die 448 übrigen Quell-/Builddateien sind zum gemeinsamen vollständigen
Basislauf aus Main c1ad66b152335b81d54d8f2b8e3b864b2fc245c7 bytegleich.
Dieser Lauf umfasst 1972 bestandene Tests einschließlich
unveröffentlichter Wertauswahlvorarbeit; daraus stammen 769 JS-Unit- und zwei
Doc-Tests mit 16 regulär ignorierten JS-Tests. Der eigene Stand führt cargo test
--workspace --exclude mb-js aus; kein zweiter vollständiger lokaler Test262-Lauf
wird behauptet. Elf Sammlungen, sieben Python-Läufertests, 398 Referenzen ohne
einfarbige Flächen und zehn Fenster-Messpunkte sind auf den unveränderten
jeweiligen Komponenten bestätigt (siehe Ganzzahlliteral-PR).
Die eigenen Code-/Seeddateien bleiben eingefroren; __asan_init wurde im gebauten
Binary nachgewiesen. Vor Push folgt der frische Veröffentlichungskommitt-CRLF-
Checkout: drei neue Rust-Dateien CRLF, sechs Tabellen LF, beide Formatprüfungen,
Datagen und alle 511 WebIDL-/CLI-Tests; auch die zwölf neuen Binärseeds müssen
bytegleich bleiben. Native Windows-/macOS-Läufe, PR-CI und Merge sind getrennt
von dieser lokalen Abnahme; Matthias mergt nach der CI.

## 5. Weiterhin offen

Die Zuordnung von TypeIds/Default-NodeIds, Enum-Mitgliedschaft, nullable/Union,
Float/bigint und zusammengesetzte Defaults gehören zum anschließenden Dispatcher.
Dieser Baustein ist kein Binding-Generator und erteilt keine Freigabe für unbekannte
Attribute. Die älteren Standformulierungen in Architektur/Arbeitsweg bleiben bei
Claude; das Paket beschreibt den tatsächlichen Code und ändert kein M2-Kriterium.
