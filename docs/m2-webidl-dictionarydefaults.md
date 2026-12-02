# WebIDL: default-initialisierte Dictionaries

## 1. Arbeitsbasis und Quellen

Dieses Folgepaket baut auf dem typisierten Dispatcher aus
`docs/m2-webidl-defaultwerte.md` auf, ausgehend von Main
`b0b475d4f94a01e838151bce1f0437af4cd142c8` am 1.12.2026.
Vor Beginn waren keine fremden PRs/Branches offen; vor Veröffentlichung wird
der Abgleich wiederholt. Der ursprüngliche dirty Arbeitsstand samt Index bleibt.
Engine, Ereignisschleife, DOM-/Binding-Dateien und Claudes Standdateien bleiben
unverändert. Neue Abhängigkeiten, Datensätze oder unsafe-Ausnahmen gibt es nicht.
Während der Prüfung wurde Claudes #192 für Schritt 17c geöffnet;
der erneute Dateiabgleich zeigte keine Überschneidung mit diesem Paket.

Tatsächlich gelesen: WHATWG WebIDL,
[296213a1d9c8293850295c6e77d3b13dce8681a9](https://github.com/whatwg/webidl/blob/296213a1d9c8293850295c6e77d3b13dce8681a9/index.bs),
Vorgabewerte optionaler Argumente (`{}` als Dictionary-Wert wie aus ES null oder
einem Objekt ohne Eigenschaften), §idl-dictionaries (Dictionary-Member) (dieselben Default-Regeln),
§js-to-dictionary (Vererbung, Reihenfolge, Defaults, Pflichtfelder) und
§dictionary-to-js/Dictionary-Werte (Anwesenheit von Einträgen).

## 2. Iterativer Wertaufbau

`defaults::tree::materialize[_within]` ergänzt den skalaren Dispatcher um eine
flache Arena aus Werten, Feldern und lokalen IDs. Der deklarierte Typ bleibt je
Knoten erhalten; Dictionary-Knoten nennen die konkrete DefinitionId und einen
Bereich in der Feldliste. `node` und `fields` prüfen Zugriffe. Wie die Typ-/Syntax-
IDs gelten die IDs nur innerhalb ihres jeweiligen Modells.

Skalare Werte werden mit dem vorhandenen Dispatcher und derselben Arbeitsquote
gebildet. Dessen ausdrückliche Dictionary-Meldung löst die iterative Expansion
aus. Typedefs und Unions bleiben dadurch unterstützt, ohne zweite Typauswahl.
Mehrere Vorkommen desselben Defaults erhalten getrennte Wertknoten.
Leere Sequenzen bleiben leer, ohne Elementkonversion; fehlende optionale Felder
erzeugen keinen Eintrag, auch wenn deren Typ noch keinen Konverter besitzt.

Die Dictionary-Definitionen werden vom ältesten Vorfahren zum abgeleiteten Typ
verarbeitet. Die eigenen Mitglieder jeder Ebene einschließlich Partials werden
lexikografisch sortiert; alle Ebenen gemeinsam zu sortieren wäre falsch.
Validierte Metadaten schließen doppelte Namen über Partials/Vorfahren bereits
aus. Bezeichner stammen unverändert aus den Quellen.

Eine explizite Auftragsliste wertet jeden Default vollständig aus, bevor das
nächste Mitglied folgt. Fehlende Pflichtfelder sind geordnete Fehleraufträge:
`RequiredMember` entspricht dem TypeError aus §js-to-dictionary und nennt den
Bezeichner an seiner ursprünglichen Quellstelle. Er wird nicht vor einem früheren
Default-Fehler vorgezogen. Es gibt keine Getter, Callbacks, JavaScript-Objekte
oder Objektkonversion; das Paket materialisiert ausschließlich IDL-Defaults.

## 3. Begrenzung und Fehler

Standardgrenzen sind 20.000 Wertknoten, 20.000 vorhandene Felder, 200.000 kumulierte
Besuche von Dictionary-Definitionen/Mitgliedern, 20.000 ausstehende Aufträge sowie
20.000 Definitionen je Vererbungskette und 20 Millionen Arbeitsschritte.
Die skalaren Grenzen bleiben separat erhalten: 4.096 Bytes je Token,
200.000 Syntax-/Typ-/Enum-Besuche und 4.096 ausstehende Knoten pro Skalar.
Ein gemeinsames Budget begrenzt die Arbeit über alle Werte hinweg.

Alle Listen werden vor Wachstum geprüft. Sortierarbeit bezahlt vorab eine
konservative Quote aus Anzahl, längstem Namen und logarithmischer Rundenzahl;
überlaufende Kosten scheitern geschlossen. Auch wiederholte Expansion eines
kleinen Typ-DAGs verbraucht für jedes Vorkommen die Wert-/Feld-/Besuchsquote.
Ressourcenfehler können den Aufbau vor einer späteren semantischen Diagnose
abbrechen. Schema-, Pflichtfeld-, Ressourcen- und skalare Fehler bleiben getrennt.
Erst vollständig gefüllte Arenen werden zurückgegeben, nie Teilwerte.

Werte und Felder enthalten keine rekursiven Rust-Werte: Aufbau, Abbruch und Drop
benötigen keinen Stack proportional zur Eingabetiefe. Stringwerte bleiben
DomString mit UTF-16-Codeeinheiten; Enum-/Feldnamen werden geliehen.

## 4. Eigene Tests und Fuzz-Modell

Zwölf neue Bibliothekstests prüfen EventInit-artige Booleans, Abwesenheit,
Vererbung/Partials, Reihenfolge, verschachtelte und mehrfach vorkommende Defaults,
leere Sequenzen, skalare Wurzeln, Aliasse/Union-Reihenfolgen, Pflichtfelder,
Fehlerreihenfolge und Quellzuordnung, alle vier Grenzen, skalare Grenzen,
Expansion eines Typ-DAGs, exakte/um eins zu kleine Arbeitsquote und Abbruch.
2.000 verschachtelte Dictionary-Defaults werden auf einem 1-MiB-Threadstack
aufgebaut, geprüft und fallen gelassen; das Ergebnis enthält 2.001 Wertknoten.

Ein eigener neuer Test enthielt zunächst irrtümlich einen nullable Dictionary-
Member `Alias?`; die unveränderte Typprüfung wies ihn korrekt zurück.
§idl-dictionaries (Dictionary-Member) (Quellzeilen 4712–4714 am genannten Pin) verbietet dies auch nach
Typedef-Auflösung. Nur diese neue ungültige Fixture wurde durch die umgekehrte
gültige Union-Reihenfolge ersetzt; bestehende Tests bleiben unverändert.

Das unabhängige Fuzz-Modell erzeugt höchstens acht verschachtelte Dictionaries.
Es sagt Felder, Abwesenheit, boolesche/Integer-/Sequenzwerte und Pflichtfeld- bzw.
nicht unterstützte Float-Fehler direkt aus der erzeugten Deklaration voraus,
ohne Typgraph/Default-Auswertung als Orakel. Zwei Modelltests variieren Tiefe,
Bytewerte und kurze/lange Eingaben. Aufbau und Abfragen haben begrenzte Budgets.
`fuzz/seed_webidl_default_tree.py` ergänzt zwölf eigene synthetische Seeds.
Rohlogs/Korpora/Artefakte bleiben nach SECURITY.md privat.

## Tatsächlich abgeschlossene lokale Prüfungen

Alle Workspace-Komponenten außer mb-js: 1254 bestanden; der vollständige Elternlauf besteht mit 2014 Tests. Die 1497 übrigen Dateien einschließlich Engine, Abhängigkeiten und Buildkonfiguration sind bytegleich; kein zweiter vollständiger Test262-Lauf wird behauptet.

| Prüfung | Ergebnis |
| --- | --- |
| WebIDL / CLI | 507 / 28 bestanden, davon zwölf neue Bibliothekstests |
| Vollständige Fuzz-Bibliothek dieses Standes | 195 bestanden, davon zwei neue Modelltests |
| Linux-/Windows-GNU-Clippy und Fuzz-Clippy, alle Targets | jeweils -D warnings bestanden |
| Beide Formate / Datagen / Abhängigkeitswächter | bestanden; sechs Tabellen aktuell, keine fremden Browser-Crates |
| Gepinnte Sammlungen / Python-Läufertests | elf Sammlungen aktuell; sieben Tests bestanden |
| Unveränderte Renderer-/Fensterkomponenten | 398 Referenzen ohne einfarbige Flächen und zehn Fenster-Messpunkte bestanden |
| Eigenständiges WebIDL-ASAN-Ziel, 30 Sekunden, Seed 1 | 400 Ausführungen, 431 MiB Spitzen-RSS; kein Fund in diesem begrenzten Lauf |
| Eigene synthetische Seeds | 728 erhalten + zwölf neu = 740, davon 345 WebIDL; wiederholt/frisch bytegleich |

ASAN-Symbol und Binärhash wurden geprüft. Die Programme des vollständigen
Basislaufs blieben währenddessen unverändert; separate Buildverzeichnisse
verhindern das Überschreiben durch andere Pakete. Die Ergebnisse enthalten
keine unveröffentlichte Overload-Wertauswahl. Die abschließende Abnahme vor Push
prüft einen frischen CRLF-Checkout des Veröffentlichungskommitts mit beiden
Formaten, Datagen und allen 535 WebIDL-/CLI-Tests; Tabellen bleiben LF.
Die konkrete Commit-/CRLF-Bestätigung steht im zugehörigen PR.
Native Windows-/macOS-Tests und PR-CI werden nicht als lokale Erfolge ausgegeben.

## 5. Einordnung und nächster Umfang

Der skalare Dispatcher meldet Dictionary weiterhin ausdrücklich Unsupported;
Aufrufer, die zusammengesetzte Werte brauchen, verwenden die neue Tree-API.
Float, bigint und any bleiben auch darin ausdrücklich nicht unterstützt.
Das ist eine sichtbare Implementierungsgrenze, keine Generatorfreigabe.

Ältere Architektur-/Arbeitswegtexte beschreiben teilweise noch nachgelagerte
Typ-/Memberprüfung; dieses Paket folgt den vorhandenen validierten Modellen und
ändert Claudes Standtexte nicht. Die offene Optional-Overload-Normfrage bleibt
unabhängig. Als Nächstes fehlen weitere Default-Familien und vollständige
JS-Konvertierungen, danach Binding-Modell und Generator gegen die Plattformlaufzeit.
