# WebIDL: Zahlen- und UTF-16-Konvertierungskerne (A2)

## 1. Basis und Zuständigkeit

Der volle Basislauf begann auf Main `533fb4610f8ff015d47cc51569878f1948e05858` nach den gemergten
PRs #181 und #182, beide mit 33 erfolgreichen CI-Checks. Die Vorarbeit vom
30.11.2026 wurde auf diesen Stand übernommen; alte Prüfergebnisse werden nicht
als Abnahme dieses Standes ausgegeben. Originalarbeitskopie und Git-Index bleiben
erhalten, ein eigener Codex-Branch trägt das Paket.

Veröffentlichungsbasis ist das integrierte Main
`7f7d29a27e8ae72c2942bc749c9afb840b4f565f` mit der Doku-Abhängigkeit #186.

Der am 1.12.2026 aktualisierte Arbeitsplan ordnet Laufzeit, erste Bindings von
Hand sowie Ereignisse/Textinhalt/Suche Claude zu. Für die spätere Generierung
wurde PR #184 lesend abgeglichen, Head
`0caceecb9a2f6f83ebb9c7d04a63ffc747c09e9c`. Die
[Zuordnung zur Laufzeit](m2-bindings-schnittstelle.md) hält fest, was der Generator
aufruft. Die eigenen Modelle ändern keine Laufzeit und keine Bindings von Hand.

## 2. Norm und genaue Grenze

Gelesene Quelle: WHATWG WebIDL,
[296213a1d9c8293850295c6e77d3b13dce8681a9](https://github.com/whatwg/webidl/blob/296213a1d9c8293850295c6e77d3b13dce8681a9/index.bs),
§js-integer-types / ConvertToInt, §js-float bis §js-unrestricted-double sowie
§js-DOMString, §js-ByteString und §js-USVString.

Die Kerne erwarten bereits erfolgtes ToNumber bzw. ToString. Sie führen keine
JS-Getter oder ToPrimitive-Aufrufe aus. LegacyNullToEmptyString behandelt der
spätere Host vor ToString. Die Funktionen sind kein vollständiger Konverter
beliebiger TypeIds und keine Binding-Freigabe für unbekannte Attribute.

## 3. Exakte Ganzzahlen

Normal, Clamp und EnforceRange bleiben getrennt. Normal berechnet mathematisches
Modulo über die IEEE-754-Darstellung, statt beim negativen 64-Bit-Rest durch
Addition von 2^64 niederwertige Bits zu verlieren. Etwa -1 ergibt für unsigned
long long exakt u64::MAX. Clamp rundet Halbwerte zum geraden Integer; EnforceRange
schneidet vor dem Bereichstest ab und meldet TypeError. Beide Modi verwenden für
64 Bit ausdrücklich die normativen sicheren Number-Grenzen bis 2^53-1.
Ganzzahlwerte bewahren ihre exakten i64/u64-Werte; der Rückweg nach JS rundet erst
bei Integer::to_number. Alle Zahlenkerne benötigen feste Arbeit ohne Allokation.

## 4. Fließkommazahlen und Rückweg

Restricted float prüft auch Überlauf nach der Rundung auf f32; restricted double
lehnt nichtendliche Eingaben ab. Unrestricted float und double kanonisieren NaN
auf die normativen Bitmuster 0x7fc00000 und 0x7ff8000000000000. Negative Null bleibt
bei Fließkommazahlen erhalten. float_to_number erhält den numerischen Wert und
liefert für NaN die kanonische Number-Darstellung. Diese Stufe ersetzt weder
BigInt-Verarbeitung noch objektbezogene Konvertierungen.

## 5. Zeichenketten und Ressourcen

DOMString erhält jede UTF-16-Codeeinheit einschließlich einzelner Surrogate.
ByteString meldet die erste Codeeinheit über 255 als TypeError-Position.
USVString erhält gültige Surrogatpaare und ersetzt alleinstehende Surrogate
jeweils durch U+FFFD; keine Normalisierung, kein Trimmen und keine verlustbehaftete
DOMString-Konvertierung. Die Rückgabe als DomString enthält die Codeeinheiten der
IDL-Zeichenkette und ihrer JS-Darstellung.

Die Eingabelänge wird vor Ausgabewachstum begrenzt. Standard: 1.048.576
Codeeinheiten, 2.097.153 Schritte; ein Eingangsschritt und zwei pro Codeeinheit.
Die logische Ausgabe wächst nie über die Eingabelänge. Ein Surrogatpaar bezahlt
beide Einheiten. Limit, TypeError und Schritte/Abbruch bleiben getrennt; auch
leere Eingabe beachtet das Abbruchsignal. Keine Rekursion, keine neuen Abhängigkeiten.

## 6. Unabhängige Tests

17 neue Bibliothekstests prüfen mathematisches u128-Modulo über acht Ganzzahltypen,
Halbwerte, sichere 64-Bit-Grenzen, nichtendliche Werte, Float-Überlauf, NaN-Bitmuster,
negative Null, UTF-16, erste ungültige Byte-Einheiten, Grenzpaare, idempotentes USV,
exakte Limits/Budgets und Abbruch. Bestehende Tests werden nicht verändert.

Fünf neue Fuzz-Modelltests verwenden andere Verfahren als die Kerne: mathematischen
f64-Rest mit anschließender Ganzzahlarithmetik statt Bitzerlegung sowie den
Skalarwert-Decoder aus std statt der eigenen Surrogatschleife. Sie decken alle
2048 IEEE-754-Exponentenklassen, beide Vorzeichen, Halbwert-/Bereichsgrenzen,
alle 65.536 einzelnen UTF-16-Codeeinheiten, Paare und kurze Eingaben ab.
Das Zeichenkettenmodell liest höchstens 64 Codeeinheiten je Fuzz-Eingabe.

## 7. Eigene Seeds

fuzz/seed_webidl_conversion.py erzeugt 21 eigene synthetische Zahlen-/UTF-16-Seeds,
keine übernommenen Testvektoren. Zweimalige Erzeugung und ein frischer Ordner
werden bytegleich geprüft; alle 671 Seeds der Main-Basis bleiben erhalten.
Insgesamt liegen 692 Seeds vor, davon 297 WebIDL. Neue Weak-/Temporal-Seeds aus
Main werden nicht als eigene Ergänzungen gezählt. Rohlogs und Artefakte bleiben
nach SECURITY.md privat.

## 8. Tatsächliche Abnahme

| Prüfung | Tatsächliches Ergebnis |
| --- | --- |
| Vollständiger Workspace-Basislauf auf 533fb4610f8ff015d47cc51569878f1948e05858 | 1942 Tests bestanden, davon 756 mb-js; 17 vorhandene Tests regulär ignored (16 mb-js, 1 SHA-256) |
| Eigene WebIDL-/CLI-Tests auch nach Runtime-Integration | 470 / 28 bestanden |
| Neue Bibliotheks-/Fuzz-Modelltests | 17 / 5 |
| Vollständige Fuzz-Library auf integriertem Main | 187 Tests bestanden |
| Gemergte Runtime #184, unverändert übernommen | 40 erfolgreiche CI-Checks des gelesenen Heads; zusätzlich 13 lokale Plattformtests bestanden |
| Aktuelles Linux-/Windows-Ziel-Clippy sowie Fuzz-Clippy | jeweils -D warnings bestanden |
| Formatierung / Datagen / Abhängigkeiten / Testdaten | beide Formatprüfungen, sechs Tabellen, Abhängigkeitswächter und elf gepinnte Sammlungen bestanden |
| Python-Läufer | sieben Tests bestanden |
| M1-Referenzen / Fenster | 398 ohne einfarbige Flächen; alle zehn Messpunkte stimmen |
| Geändertes WebIDL-ASAN-Ziel, Seed 1, 30 Sekunden | 340 Ausführungen, 429 MiB Spitzen-RSS; kein Fund in diesem begrenzten Lauf |

Der volle Basislauf wurde vor dem zwischenzeitlichen Merge von #184 gestartet.
Die unveränderten eigenen Code-/Seeddateien wurden bytegleich auf Main
7f7d29a27e8ae72c2942bc749c9afb840b4f565f und die Doku-Abhängigkeit #186
übernommen. Die Runtime stammt vollständig aus ihrem mit 40 Checks bestätigten
CI-Head; die lokale Integration prüft ihre 13 Plattformtests, die eigenen
Pakete, komplette Fuzz-Library, Lints, M1-Referenzen und Fenster. Das ist keine
Behauptung eines zweiten vollständigen lokalen Test262-Laufs auf dem neuen Main.
Der ASAN-Lauf prüfte denselben eigenen WebIDL-Code vor der Runtime-Integration;
das Ziel ruft keine JS-Laufzeit auf. __asan_init wurde im gebauten Binary geprüft.
Die eigenen Workspace-Testprogramme wurden während ihres Basislaufs nicht
überschrieben; ihre Prüfsummen blieben bis zum Abschluss identisch.
Native Windows-/macOS-Läufe und die CI des neuen PRs werden als ausstehend geführt.

Der endgültige Veröffentlichungskommitt wird mit core.autocrlf=true und
core.eol=crlf frisch ausgecheckt. Sieben neue Rust-Dateien müssen CRLF, die sechs
generierten Tabellen weiterhin LF enthalten. Beide Formatprüfungen, Tabellencheck
und alle 498 WebIDL-/CLI-Tests werden vor Push auf diesem Checkout bestätigt.

## 9. Nächster Schritt

Auf diese Kerne folgen JS-Wertauswahl, exakte IDL-Default-Literale und
zusammengesetzte Konvertierungen. IDL-Literale wie u64::MAX dürfen nicht zuerst durch f64 laufen.
Matthias hat für ungeklärte ArrayBuffer-/SharedArrayBuffer- und symbol-Overload-
Kombinationen eine ausdrückliche Nicht-unterstützt-Meldung freigegeben; die übrige
Wertauswahl folgt dem Normalgorithmus. Diese Ausnahme beeinflusst die hier
geprüften Zahlen-/UTF-16-Kerne nicht. Danach fehlen weiterhin Binding-Modell,
Generator und Dokument-WPT für den Abschluss von M2.
