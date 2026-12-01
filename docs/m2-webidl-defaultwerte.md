# WebIDL: typisierte Default- und Konstantenwerte

## 1. Basis und gelesene Quellen

Arbeitsbasis am 1.12.2026 ist Main
`b0b475d4f94a01e838151bce1f0437af4cd142c8`. #189/#190 sind gemergt und haben
jeweils 33 erfolgreiche CI-Checks. Beim Start gab es keine offenen PRs oder
Codex-/Claude-Branches. Der ursprüngliche dirty Arbeitsstand samt Index bleibt.
Claudes Engine, Ereignisschleife, DOM-/Binding-Dateien und Standdateien bleiben
unverändert; dieses Paket arbeitet ausschließlich am WebIDL-Modell.
Während der Prüfung wurde Claudes #192 für Schritt 17c geöffnet;
der erneute Dateiabgleich zeigte keine Überschneidung mit diesem Paket.

Gelesen: WHATWG WebIDL,
[296213a1d9c8293850295c6e77d3b13dce8681a9](https://github.com/whatwg/webidl/blob/296213a1d9c8293850295c6e77d3b13dce8681a9/index.bs),
§idl-constants, §string-literal, Vorgabewerte optionaler Argumente einschließlich
leerer Sequenzen/Dictionaries und §idl-dictionaries (Dictionary-Member) (dieselben Regeln für Member).
Für das Folgepaket ist auch §js-to-dictionary gelesen. Keine fremden Algorithmen,
Testsammlungen oder Abhängigkeiten wurden übernommen.

## 2. Quellknoten, deklarierter Typ und konkretes Glied verbinden

`defaults::Input::argument/member` verwendet die bereits vorhandenen Default-
oder ConstValue-NodeIds und die lokale TypeId. Fehlender Default bleibt None;
das ist weder null noch undefined. Index, Members, Types und IDs müssen wie bei
den übrigen Modellen aus demselben Aufbau stammen.

`materialize[_within]` liest ausschließlich ConstValue-/DefaultValue-Produktionen
und deren tatsächliche Token. Produktionsspannen können folgende Trivia enthalten;
sie werden deshalb nicht an die Ganzzahl-/String-Tokenparser weitergereicht.
Kommentare zwischen `[` und `]` ändern die leere Sequenz nicht.

Typedefs, Annotationen, Nullable und Union-Glieder werden iterativ verfolgt.
Die deklarierte TypeId bleibt erhalten; selected bezeichnet das konkrete Glied
beziehungsweise bei null die passende Nullable-Hülle. Die Auswahl erfolgt nach
dem **IDL-Literaltyp**, ohne JS-ToNumber/ToString, Getter oder Realmobjekte.
Die Funktion ist kein Overload-Wertauswahlalgorithmus.

## 3. Unterstützte Werte und ausdrückliche Fähigkeitsgrenzen

| Literal / deklarierter Typ | Ergebnis |
| --- | --- |
| true/false / boolean | boolescher IDL-Wert |
| Integer / acht feste Integer-Typen | exakter typmarkierter i64/u64-Wert über den vorhandenen Literalbaustein |
| String / DOMString, ByteString, USVString | unveränderte UTF-16-Codeeinheiten über den Stringliteralbaustein |
| String / Enumeration | erneut geprüfter und geliehener deklarierter Enumwert samt DefinitionId |
| null / Nullable einschließlich Union-Mitglied | null, auch wenn ein nicht-null Plattformobjekt noch keinen Konverter hat |
| [] / sequence einschließlich Alias/Union | vollständiger leerer Sequenzwert mit Element-TypeId; Elemente werden nicht konvertiert |

Clamp/EnforceRange reparieren keine deklarativen Defaults; u64::MAX bleibt exakt.
Enums vergleichen die deklarativen Skalarfolgen, ohne Escape-Verarbeitung oder
Normalisierung. Stringausgaben sind DomString; Enumtexte bleiben aus der Quelle
geliehen. Es gibt keine rekursiven Wertstrukturen oder rekursiven Destruktoren.

Float, bigint, any und die Materialisierung von {} sind in dieser Stufe ausdrücklich
Unsupported. Bei Dictionary enthält die Meldung die konkrete DefinitionId für
das anschließende zusammengesetzte Modell. Das ist eine Implementierungsgrenze,
keine geratene Normlesart oder Generatorfreigabe. Die ungeklärte Optional-Overload-
Frage aus dem privaten Wertauswahlmodell bleibt von diesem Paket unabhängig.

## 4. Arbeit, Speicher und Diagnosen

Standard: 4.096 Bytes je Literal-Token, 200.000 zusammen besuchte Syntax-/Typ-/
Enumknoten, 4.096 vorgemerkte Knoten und zwei Millionen Arbeitsschritte. Größen
stehen vor Wachstum; Tokenlisten bleiben auf zwei Tokens begrenzt. Typgraphen
werden nicht über Containerparameter expandiert. Vergleiche bezahlen die
betroffenen Textlängen vorab; Stringausgaben bleiben durch die Tokenlänge begrenzt.
Keine Rekursion oder neuen Crates/unsafe-Ausnahmen.

Schemafehler, nicht kompatibler Literaltyp, mehrdeutige Modellzuordnung,
Unsupported, Größenlimits und Schritte/Abbruch bleiben getrennt. Fehler nennen
den ursprünglichen Quellknoten und dessen Spanne. Es wird kein Teilergebnis
zurückgegeben. Eine erfolgreiche Wertbildung gibt unbekannte Attribute nicht für
Bindings frei; deren Metadaten-/Kontextprüfung bleibt separat.

## 5. Unabhängige Nachweise und eigene Seeds

Zwölf neue Bibliothekstests prüfen die acht Integer-Typen, exakte 64-Bit-Werte,
Annotationen, Nullable-Plattformtypen, Union-Reihenfolgen, drei Stringtypen,
Enums, leere Sequenzen, mehrteilige Quellen, Konstanten/Argumente, fehlende
Defaults, Trivia, Unsupported, drei Grenzen, Quellfehler, exakte/um eins zu kleine
Quote und Abbruch. Bestehende Tests/Erwartungslisten bleiben unverändert.

Das Fuzz-Modell erzeugt kleine gültige Deklarationen und vergleicht direkt mit
deren erzeugten booleschen/Integer-/String-/Enum-/Null-/Sequenzwerten. Es traversiert
keinen Typgraph zur Erwartungsbildung. Die vorhandenen unabhängigen Literal-
Orakel bleiben zusätzlich aktiv. Zwei Modelltests variieren acht Familien,
Bytewerte, Aliasse/Annotationen und Union-Reihenfolge; Quellen bleiben klein und
Aufbau/Abfragen haben eigene begrenzte Budgets.
`fuzz/seed_webidl_defaults.py` erzeugt zwölf eigene synthetische Seeds.
Rohlogs/Korpora/Artefakte bleiben nach SECURITY.md privat.

## Tatsächlich abgeschlossene lokale Prüfungen

Vollständiges cargo test --locked --workspace: 2014 bestanden, 17 regulär ignored; einschließlich 770 JS-Unit- und zwei JS-Doc-Tests (16 JS-Tests regulär ignored).

| Prüfung | Ergebnis |
| --- | --- |
| WebIDL / CLI | 495 / 28 bestanden, davon zwölf neue Bibliothekstests |
| Vollständige Fuzz-Bibliothek dieses Standes | 193 bestanden, davon zwei neue Modelltests |
| Linux-/Windows-GNU-Clippy und Fuzz-Clippy, alle Targets | jeweils -D warnings bestanden |
| Beide Formate / Datagen / Abhängigkeitswächter | bestanden; sechs Tabellen aktuell, keine fremden Browser-Crates |
| Gepinnte Sammlungen / Python-Läufertests | elf Sammlungen aktuell; sieben Tests bestanden |
| Unveränderte Renderer-/Fensterkomponenten | 398 Referenzen ohne einfarbige Flächen und zehn Fenster-Messpunkte bestanden |
| Eigenständiges WebIDL-ASAN-Ziel, 30 Sekunden, Seed 1 | 335 Ausführungen, 428 MiB Spitzen-RSS; kein Fund in diesem begrenzten Lauf |
| Eigene synthetische Seeds | 716 erhalten + zwölf neu = 728, davon 333 WebIDL; wiederholt/frisch bytegleich |

ASAN-Symbol und Binärhash wurden geprüft. Die Programme des vollständigen
Basislaufs blieben währenddessen unverändert; separate Buildverzeichnisse
verhindern das Überschreiben durch andere Pakete. Die Ergebnisse enthalten
keine unveröffentlichte Overload-Wertauswahl. Die abschließende Abnahme vor Push
prüft einen frischen CRLF-Checkout des Veröffentlichungskommitts mit beiden
Formaten, Datagen und allen 523 WebIDL-/CLI-Tests; Tabellen bleiben LF.
Die konkrete Commit-/CRLF-Bestätigung steht im zugehörigen PR.
Native Windows-/macOS-Tests und PR-CI werden nicht als lokale Erfolge ausgegeben.

## 6. Einordnung und Folgearbeit

Die früheren Standformulierungen in Architektur §4.10/Arbeitsweg beschreiben
teilweise noch nachgelagerte Typ-/Memberprüfung. Dieses Paket folgt dem vorhandenen
Code nach #189/#190 und ändert keinen von Claude gepflegten Stand.
Das Folgepaket materialisiert Dictionary-Defaults als begrenzte flache Arena,
danach fehlen unter anderem Float/bigint/any, vollständige JS-Konvertierungen,
Wertauswahl, Binding-Modell/Generator und Dokument-WPT für die M2-Abnahme.
