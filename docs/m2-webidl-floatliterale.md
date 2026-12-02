# WebIDL: Dezimal- und Spezialwerte für Float

## 1. Basis und gelesene Quelle

Basis am 2.12.2026: Main `86902d916f90a4a25954def1bfb3b9391dd82748`.
#193/#194 sind gemergt mit jeweils 33 erfolgreichen CI-Prüfungen; beim Start
waren keine PRs offen; Claudes Arbeitsbranch `claude/project-thread-ohrqli`
war vorhanden. Claudes Schritt 17c ist
inzwischen auf Main. Seine Dateien, Engine, Bindings und Standtexte bleiben.
Der ursprüngliche dirty Arbeitsstand samt Index bleibt erhalten.

Gelesen: WHATWG WebIDL
[296213a1d9c8293850295c6e77d3b13dce8681a9](https://github.com/whatwg/webidl/blob/296213a1d9c8293850295c6e77d3b13dce8681a9/index.bs),
§idl-constants/§decimal-token-value, §idl-float bis §idl-unrestricted-double,
die Vorgabewerte optionaler Argumente und die Decimal-Grammatik.
Keine fremden Algorithmen, Testfälle, Datensätze oder Abhängigkeiten übernommen.

## 2. Eigener begrenzter Einstieg

`conversion::literals::floating::parse[_within]` liest genau ein vollständiges
Decimal-Token oder Infinity/-Infinity/NaN für eines der vier Float-Ziele.
Der vorhandene eigene Lexer prüft Tokentyp und vollständige Abdeckung.
Whitespace, Kommentare, Suffixe und Integer-Tokens gehören nicht zu diesem
Einstieg. Integer-Materialisierung für Float und der vollständige Default-
Dispatcher bleiben separate Arbeit; vorhandene Dispatcher/Fähigkeitstests ändern
sich nicht. Das ist eine sichtbare API-Grenze, keine neue Normlesart.

Wie die bestehende deklarative Gültigkeitsprüfung verwendet dieser Baustein die
erlaubte Standardbibliothek zur Dezimal-Konversion, direkt nach f32 oder f64.
Ein Single-Ziel wird nicht zuerst nach Double konvertiert: Das könnte eine
zweite Rundung auslösen. Ergebnis und Ziel sind typmarkiert; die Ausgabe speichert
Bits, damit negative Null und NaN präzise vergleichbar bleiben.

Restricted Float/Double lehnen nicht-endliche Ergebnisse ab. Unrestricted-Ziele
erlauben die drei Spezialwerte sowie Dezimalüberlauf nach Infinity. NaN bekommt
die ausdrücklich vorgeschriebenen Muster 0x7fc00000/0x7ff8000000000000.
Dezimalunterlauf erhält das Vorzeichen von Null. Keine JS-Konvertierung,
ToNumber, Getter oder Callbacks; unbekannte Attribute erhalten keine Freigabe.

## 3. Arbeit und Fehler

Standard: 4.096 Eingabebytes und eine vorab bezahlte Quote
`1 + 3*n + n*n`. Sie deckt Lexer und auch die Standard-Zahlenkonversion
konservativ ab. Die Bytegrenze steht vor dem Lesen; Kostenarithmetik ist geprüft.
Syntax, Range, Limit und Schritte/Abbruch bleiben getrennt. Auch leere Eingabe
prüft Abbruch; vor erfolgreicher Rückgabe wird ein inzwischen gesetzter Abbruch erneut geprüft.
Keine eigene Heap-Allokation, Eingabetiefenrekursion oder unsafe-Ausnahme.

## 4. Eigene Nachweise

Sieben neue Bibliothekstests prüfen Syntaxformen, negative Null, direkte
Zielpräzision, Ties und ihre Nachbarn, kanonische NaNs, Infinity,
Über-/Unterlauf, binäre Grenzwerte, ungültige vollständige Tokens, Integer-
Abgrenzung, maximale Länge, exakte/um eins zu kleine Quote und Abbruch.
Die Tie-Dezimalzahlen werden exakt über `2^-p = 5^p / 10^p` erzeugt;
der Nachbar oberhalb des Single-Ties deckt die doppelte Rundung gezielt auf.
Bestehende Tests/Erwartungslisten bleiben unverändert.

Das Fuzz-Orakel erzeugt Binärwerte und verwendet den unabhängigen Dezimal-
Formatierungsalgorithmus für einen bitgenauen Rundweg. Eine eigene Grammatik-
Zerlegung prüft Rohdaten-Syntax, ohne den Produktions-Lexer als Orakel.
Zwei Modelltests decken Einzelbytes, Grenzen, Spezialwerte und lange Eingaben ab.
Rohdaten werden auf 64 Bytes begrenzt; jede Abfrage erhält eine eigene Quote.
Zwölf eigene synthetische Seeds ergänzt `fuzz/seed_webidl_float_literals.py`;
Rohlogs/Korpora/Artefakte bleiben nach SECURITY.md privat.

Der erste Referenzlauf wurde vor Abschluss der Testdatenbereitstellung gestartet
und konnte deshalb keine Dateien laden. Nach Bereitstellung der unverändert
gepinnten WPT-Dateien bestand der wiederholte Lauf mit 398/398 Referenzen;
auch der anschließend gestartete Fenster-Selbsttest bestand mit zehn Punkten.
Code oder Erwartungslisten wurden dafür nicht geändert.

## Tatsächlich abgeschlossene lokale Prüfungen

Vollständiges cargo test --locked --workspace: 2055 bestanden, 17 regulär ignored; einschließlich 771 JS-Unit- und zwei JS-Doc-Tests (16 JS-Tests regulär ignored).

| Prüfung | Ergebnis |
| --- | --- |
| WebIDL / CLI | 514 / 28 bestanden, davon sieben neue Bibliothekstests |
| Vollständige Fuzz-Bibliothek dieses Standes | 197 bestanden, davon zwei neue Modelltests |
| Linux-/Windows-GNU-Clippy und Fuzz-Clippy, alle Targets | jeweils -D warnings bestanden |
| Beide Formate / Datagen / Abhängigkeitswächter | bestanden; sechs Tabellen aktuell, keine fremden Browser-Crates |
| Gepinnte Sammlungen / Python-Läufertests | elf Sammlungen bereitgestellt; sieben Tests bestanden |
| Unveränderte Renderer-/Fensterkomponenten | 398 Referenzen ohne einfarbige Flächen und zehn Fenster-Messpunkte bestanden |
| Eigenständiges WebIDL-ASAN-Ziel, 30 Sekunden, Seed 1 | 358 Ausführungen, 424 MiB Spitzen-RSS; kein Fund in diesem begrenzten Lauf |
| Eigene synthetische Seeds | 740 erhalten + zwölf neu = 752, davon 357 WebIDL; wiederholt/frisch bytegleich |

ASAN-Symbol und Binärhash wurden geprüft. Die Programme des vollständigen
Basislaufs blieben währenddessen unverändert; separate Buildverzeichnisse
verhindern das Überschreiben durch andere Pakete. Die Ergebnisse enthalten
keine unveröffentlichte Overload-Wertauswahl. Die abschließende Abnahme vor Push
prüft einen frischen CRLF-Checkout des Veröffentlichungskommitts mit beiden
Formaten, Datagen und allen 542 WebIDL-/CLI-Tests; Tabellen bleiben LF.
Die konkrete Commit-/CRLF-Bestätigung steht im zugehörigen PR.
Native Windows-/macOS-Tests und PR-CI werden nicht als lokale Erfolge ausgegeben.

## 5. Einordnung

Ältere Architektur-/Arbeitswegtexte beschreiben teilweise noch nachgelagerte
Typ-/Memberprüfung. Dieses Paket folgt dem vorhandenen Code und belässt
README/Stand bei Claude. Float-Integer-Tokens, typisierter Float-Dispatcher,
bigint/any-Materialisierung, vollständige JS-Konvertierungen und Generator
bleiben offen. Die private Optional-Overload-Normfrage bleibt unabhängig.
