# WebIDL: exakte beliebig große Ganzzahlliterale

## 1. Basis und Norm

Dieses eigene A2-Folgepaket baut auf den Float-Literalbausteinen auf, ausgehend
von Main `86902d916f90a4a25954def1bfb3b9391dd82748` am 2.12.2026.
Vor Beginn waren keine PRs offen, Claudes Arbeitsbranch war vorhanden;
vor Veröffentlichung wird
der Abgleich wiederholt. Claude-/JS-/Temporal-/DOM-/Binding-Dateien und seine
Standdateien bleiben unverändert, ebenso der ursprüngliche dirty Arbeitsstand.

Gelesen: WHATWG WebIDL
[296213a1d9c8293850295c6e77d3b13dce8681a9](https://github.com/whatwg/webidl/blob/296213a1d9c8293850295c6e77d3b13dce8681a9/index.bs),
§idl-constants (value of integer tokens), §prod-integer und §idl-bigint:
bigint ist ein mathematischer Integer ohne feste Bitbreite; die Tokenbasis ist
8/10/16, mit optionalem Minus. Kein JavaScript-n-Suffix oder 0b/0o-Präfix.
Keine fremden Algorithmen, Testsammlungen oder Abhängigkeiten übernommen.

## 2. Eigenes flaches Wertmodell

`conversion::literals::bigint::parse[_within]` ergänzt den Baustein für acht feste
Integer-Breiten um einen exakten signierten Betrag. `Value` hält Basis-2^32-Wörter,
niederwertige zuerst, und ein separates Vorzeichen. Null hat eine leere Wortfolge
und nie ein negatives Vorzeichen; führende Quellnullen erzeugen keine Wörter.
Nur unveränderliche Abfragen werden angeboten; die höchste vorhandene Stelle
ist immer ungleich null. Keine vorzeitige Rundung nach Number/f64 oder Begrenzung
auf i64/u64/u128.

Die Eingabe wird vollständig lexikalisch geprüft, bevor Werte aufgebaut werden.
Danach multipliziert die iterative Wortschleife mit der Tokenbasis und addiert
die nächste Ziffer. Multiplikation/Additionen und Größenkonversionen sind geprüft;
vor jedem Anfügen steht die Wortgrenze. Ungültige Suffixe bleiben Syntax, auch
wenn ein früherer Präfix eine kleine konfigurierte Wortgrenze überschreiten würde.
Es gibt keinen rekursiven Wertaufbau oder Drop und keine JS-/Host-Aufrufe.

Dies ist ein reiner Literalbaustein. Dispatcher, Binding-Generator und
JS-BigInt-Konverter werden dadurch nicht stillschweigend freigegeben;
vorhandene Fähigkeitstests und APIs bleiben unverändert.

## 3. Grenzen und Fehler

Standard: 4.096 Eingabebytes und 1.024 Ausgabewörter, zusätzlich ein gemeinsames
Budget. Die Standardquote `1 + 4096 * (3 + 2 * 1024)` deckt die zwei Textdurchläufe,
Wachstum und zwei Schritte je besuchtem Wort konservativ ab. Die logische
Wortzahl steht vor Wachstum; lange führende Nullen benötigen keinen Ausgabespeicher.
Die Breite des mathematischen Typs bleibt unbegrenzt, der konkrete Aufruf besitzt
ausdrückliche Hostgrenzen. Limit ist kein Typbereichsfehler; Syntax und
Exhausted(Steps/Cancelled) bleiben getrennt. Auch leere Eingabe prüft Abbruch.
Keine neuen Crates oder unsafe-Ausnahmen.

## 4. Unabhängige Nachweise

Sieben neue Bibliothekstests prüfen kleine Zahlen erschöpfend, u128::MAX und
Nachbarn von Wort-/Bitgrenzen, Dezimal-/Hex-/Oktalgleichheit jenseits u128,
normalisierte Null, ungültige ganze Tokens, Bytegrenze und Wachstum, maximale
Standardlänge sowie exakte/um eins zu kleine Quote und Abbruch.
Ein eigener synthetischer Fall erzeugt 2^4800 in zwei Radizes (151 Wörter),
ein anderer prüft 10^1000 über seine durch 2^1000 bestimmten Nullwörter und
einen separat über wrapping_pow berechneten Rest. Bestehende Tests bleiben.

Das Fuzz-Orakel verwendet den unabhängig vorhandenen Lexer für volle Tokens,
den Standard-u128-Parser und eine primitive Bytezerlegung sowie zwei Restklassen
97/65521 für größere Beträge. Die Produktions-Ziffern-/Wortschleife wird nicht
zur Erwartungsbildung aufgerufen. Zwei Modelltests variieren Einzelbytes,
Bitgrenzen, lange Zahlen, ungültige Tokens und breite Eingaben. Rohdaten sind
auf 64 Bytes und jeder Aufruf auf 256 Bytes/64 Wörter/500.000 Schritte begrenzt.
`fuzz/seed_webidl_bigint_literals.py` ergänzt zwölf eigene synthetische Seeds.
Rohlogs/Korpora/Artefakte bleiben nach SECURITY.md privat.

Vor der abschließenden Abnahme meldete Clippy im eigenen neuen Harness
`chunks_exact_to_as_chunks`. Die Bytezerlegung wurde äquivalent auf
`as_chunks::<4>()` umgestellt, ohne Erwartungswerte zu ändern; die betroffenen
Fuzz-Prüfungen wurden danach erneut durchgeführt.

## Tatsächlich abgeschlossene lokale Prüfungen

Alle Workspace-Komponenten außer mb-js: 1289 bestanden; der vollständige Elternlauf besteht mit 2055 Tests. Die 1535 übrigen Dateien einschließlich Engine, Abhängigkeiten und Buildkonfiguration sind bytegleich; kein zweiter vollständiger Test262-Lauf wird behauptet.

| Prüfung | Ergebnis |
| --- | --- |
| WebIDL / CLI | 521 / 28 bestanden, davon sieben neue Bibliothekstests |
| Vollständige Fuzz-Bibliothek dieses Standes | 199 bestanden, davon zwei neue Modelltests |
| Linux-/Windows-GNU-Clippy und Fuzz-Clippy, alle Targets | jeweils -D warnings bestanden |
| Beide Formate / Datagen / Abhängigkeitswächter | bestanden; sechs Tabellen aktuell, keine fremden Browser-Crates |
| Gepinnte Sammlungen / Python-Läufertests | elf Sammlungen bereitgestellt; sieben Tests bestanden |
| Unveränderte Renderer-/Fensterkomponenten | 398 Referenzen ohne einfarbige Flächen und zehn Fenster-Messpunkte bestanden |
| Eigenständiges WebIDL-ASAN-Ziel, 30 Sekunden, Seed 1 | 370 Ausführungen, 427 MiB Spitzen-RSS; kein Fund in diesem begrenzten Lauf |
| Eigene synthetische Seeds | 752 erhalten + zwölf neu = 764, davon 369 WebIDL; wiederholt/frisch bytegleich |

ASAN-Symbol und Binärhash wurden geprüft. Die Programme des vollständigen
Basislaufs blieben währenddessen unverändert; separate Buildverzeichnisse
verhindern das Überschreiben durch andere Pakete. Die Ergebnisse enthalten
keine unveröffentlichte Overload-Wertauswahl. Die abschließende Abnahme vor Push
prüft einen frischen CRLF-Checkout des Veröffentlichungskommitts mit beiden
Formaten, Datagen und allen 549 WebIDL-/CLI-Tests; Tabellen bleiben LF.
Die konkrete Commit-/CRLF-Bestätigung steht im zugehörigen PR.
Native Windows-/macOS-Tests und PR-CI werden nicht als lokale Erfolge ausgegeben.

## 5. Einordnung

Ältere Architektur-/Arbeitswegtexte beschreiben teilweise noch nachgelagerte
Typ-/Memberprüfung. Dieses Paket folgt dem vorhandenen Code und belässt
README/Stand bei Claude. Es fehlen insbesondere die vollständige typisierte
Default-Auswertung mit diesen neuen Kernen, JS-Konvertierungen, Binding-Modell
und Generator. Die private Optional-Overload-Normfrage bleibt unabhängig offen.
