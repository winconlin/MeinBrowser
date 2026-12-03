# WebIDL: numerische Felder in Dictionary-Default-Arenen

## 1. Basis und Quellen

Dieses eigene A2-Folgepaket baut auf der typisierten numerischen Auswertung auf,
ausgehend von Main `8bbd650b14c609d6cc007ac8e640e5ac429a9d00` am 3.12.2026.
Vor Beginn wurde die Basis erneut geholt und gegen laufende Arbeit geprüft;
Claudes offener #201 betrifft allein README. Sein DOM-Modul `mb-dom/src/node_api.rs`,
JS-/Temporal-/Binding-Dateien und Standtexte bleiben unverändert, ebenso der
ursprüngliche dirty Arbeitsstand samt Index. Keine neuen Abhängigkeiten,
Datensätze oder unsafe-Ausnahmen.

Tatsächlich gelesen: WHATWG WebIDL
[296213a1d9c8293850295c6e77d3b13dce8681a9](https://github.com/whatwg/webidl/blob/296213a1d9c8293850295c6e77d3b13dce8681a9/index.bs),
§idl-constants/§decimal-token-value, §idl-bigint, §idl-dictionaries und
§js-to-dictionary: `{}` initialisiert wie aus null/ohne Eigenschaften;
Vorfahren zuerst, eigene Member lexikografisch, fehlende optionale Felder bleiben
abwesend und Pflichtfelder führen zum Fehler. Keine fremden Algorithmen oder Tests.

## 2. Additiver Arena-Einstieg

`defaults::tree::materialize_numeric[_within]` ergänzt die bestehenden
Arena-Funktionen. Diese verwenden weiterhin denselben skalaren Einstieg wie
bisher; ihre Ergebnisse/Fähigkeiten und alle bisherigen Tests bleiben unverändert.
Die neuen Funktionen wählen stattdessen den numerischen Materialisierer.
Ein gemeinsamer privater iterativer Builder führt beide Varianten aus; es gibt
keine zweite Kopie der Dictionary-, Vererbungs- oder Sortieralgorithmen.
Die intern übergebene reine Rust-Funktion ist kein öffentlicher Hostcallback.

Der bisherige Kind::Scalar bleibt für gemeinsame Werte bestehen, dazu kommen
Kind::Float und Kind::BigInt. Node hält weiter den deklarierten Typ; die neuen
Varianten speichern den ausgewählten primitiven Typ und den exakten Kernelwert.
Float-Bits einschließlich NaN/negativer Null und bigint-Wörter bleiben erhalten.
Nullable-null und leere Sequenzen bleiben skalare Werte. Jedes Vorkommen eines
zusammengesetzten Defaults erhält eigene Knoten; der Rückgabewert bleibt flach.

Die Vorfahren-/lexikografische Reihenfolge und verzögerte Pflichtfeldaufträge
bleiben erhalten. Im neuen Modus kann ein früherer Float-Default erfolgreich
gebildet werden, bevor ein späteres fehlendes Pflichtfeld scheitert. Ein noch
nicht unterstütztes Float-Integer-Literal bleibt dagegen ein konkreter früherer
Fähigkeitsfehler. Es wird keine neue Normlesart oder Generatorfreigabe abgeleitet.

## 3. Gemeinsame Grenzen

NumericLimits enthält die bisherigen Tree-Limits und zusätzlich die Wortgrenze
für jeden bigint-Wert (standardmäßig 1.024). Werte/Felder/Pending sind auf 20.000,
Definition-/Member-Besuche auf 200.000 und die Gesamtarbeit auf 20 Millionen
Schritte begrenzt. Die skalaren Token-/Besuchs-/Pending-Limits bleiben.
Alle Kernel und Strukturaufträge benutzen dasselbe Budget; es wird nie erneuert.
Wachstum und Sortierquote stehen wie bisher vor der Arbeit/Allokation.

Grenzen können vor einer späteren semantischen Diagnose abbrechen. Kernel- und
Typfehler behalten den tatsächlichen Quellknoten; Strukturfehler bleiben getrennt.
Keine Teilwerte, keine Rekursion über die Eingabetiefe, kein rekursiver Drop,
keine JS-Objekte, Getter oder Callbacks.

## 4. Eigene Nachweise

Acht neue Bibliothekstests prüfen numerische Felder mit Vererbung/Aliassen,
mehrfach verschachtelte Werte und getrennte IDs, NaN, nullable/Sequenzen,
identische gewöhnliche Arenen, explizite Moduswahl, numerische skalare Wurzeln
und Unions, Fehlerreihenfolge, Wort-/Arena-Limits, Quellspannen, exakte/um eins
zu kleine gemeinsame Quote und Abbruch. 2.000 verschachtelte Dictionaries mit
bigint-Blatt werden auf einem 1-MiB-Stack aufgebaut, geprüft und fallengelassen;
2.001 Wertknoten. Bestehende Tests/Erwartungslisten bleiben unverändert.

Das unabhängige Fuzz-Modell konstruiert höchstens acht Dictionary-Ebenen mit
Float-/bigint-Feldern und sagt Form, Reihenfolge, Bits/Wörter und Fehler direkt
aus der Konstruktion voraus. Kein Produktions-Typgraph oder Materialisierer wird
als Erwartungsorakel verwendet. Zwei Modelltests variieren Tiefe, Bytewerte,
Fehlerarten und lange/kurze Eingaben unter festen Aufbau-/Abfragequoten.
`fuzz/seed_webidl_numeric_tree.py` ergänzt zwölf eigene synthetische Seeds;
Rohlogs/Korpora/Artefakte bleiben nach SECURITY.md privat.

## Tatsächlich abgeschlossene lokale Prüfungen

Alle Workspace-Komponenten außer mb-js: 1338 bestanden; der vollständige Elternlauf besteht mit 2103 Tests. Die 1580 übrigen Dateien einschließlich Engine, Abhängigkeiten und Buildkonfiguration sind bytegleich; kein zweiter vollständiger Test262-Lauf wird behauptet.

| Prüfung | Ergebnis |
| --- | --- |
| WebIDL / CLI | 538 / 28 bestanden, davon 8 neue Bibliothekstests |
| Vollständige Fuzz-Bibliothek dieses Standes | 203 bestanden, davon zwei neue Modelltests |
| Linux-/Windows-GNU-Clippy und Fuzz-Clippy, alle Targets | jeweils -D warnings bestanden |
| Beide Formate / Datagen / Abhängigkeitswächter | bestanden; sechs Tabellen aktuell, keine fremden Browser-Crates |
| Gepinnte Sammlungen / Python-Läufertests | elf Sammlungen bereitgestellt; sieben Tests bestanden |
| Unveränderte Renderer-/Fensterkomponenten | 398 Referenzen ohne einfarbige Flächen und zehn Fenster-Messpunkte bestanden |
| Eigenständiges WebIDL-ASAN-Ziel, 30 Sekunden, Seed 1 | 394 Ausführungen, 426 MiB Spitzen-RSS; kein Fund in diesem begrenzten Lauf |
| Eigene synthetische Seeds | 776 erhalten + zwölf neu = 788, davon 393 WebIDL; wiederholt/frisch bytegleich |

ASAN-Symbol und Binärhash wurden geprüft. Die Programme des vollständigen
Basislaufs blieben währenddessen unverändert; separate Buildverzeichnisse
verhindern das Überschreiben durch andere Pakete. Die Ergebnisse enthalten
keine unveröffentlichte Overload-Wertauswahl. Die abschließende Abnahme vor Push
prüft einen frischen CRLF-Checkout des Veröffentlichungskommitts mit beiden
Formaten, Datagen und allen 566 WebIDL-/CLI-Tests; Tabellen bleiben LF.
Die konkrete Commit-/CRLF-Bestätigung steht im zugehörigen PR.
Native Windows-/macOS-Tests und PR-CI werden nicht als lokale Erfolge ausgegeben.

## 5. Einordnung

Die älteren Architektur-/Arbeitswegtexte beschreiben teilweise noch nachgelagerte
Typ-/Memberprüfung. Dieses Paket folgt dem vorhandenen Code und belässt
README/Stand bei Claude. Float-Integer-Literale, any und weitere JS-Konvertierungen,
Binding-Modell/Generator und Dokument-WPT bleiben offen; M2 ist nicht abgeschlossen.
Die private Optional-Overload-Normfrage bleibt unabhängig zurückgestellt.
