# WebIDL: typisierte numerische Defaults und Konstanten

## 1. Basis und gelesene Quellen

Basis am 3.12.2026: Main `8bbd650b14c609d6cc007ac8e640e5ac429a9d00`.
#198/#199 sind gemergt mit je 33 erfolgreichen CI-Prüfungen. Claudes 17d-Teil
mit DOM-Bindings liegt auf Main; sein offener #201 betrifft allein README.
Die Arbeitsbranches wurden mit Main verglichen; keine Dateiüberschneidung.
Seine Engine, `mb-dom/src/node_api.rs`, Bindings, README und Standtexte bleiben
unverändert, ebenso der ursprüngliche dirty Arbeitsstand samt Index.

Gelesen: WHATWG WebIDL
[296213a1d9c8293850295c6e77d3b13dce8681a9](https://github.com/whatwg/webidl/blob/296213a1d9c8293850295c6e77d3b13dce8681a9/index.bs),
§idl-constants/§decimal-token-value, §idl-float bis §idl-unrestricted-double,
§idl-bigint und die Regeln für Vorgabewerte optionaler Argumente und Dictionaries.
Keine fremden Algorithmen, Testsammlungen oder Abhängigkeiten übernommen.

## 2. Additive typisierte Auswertung

`defaults::numeric::materialize[_within]` verbindet Input/TypeId mit den neuen
Float-/bigint-Kernen. Der bisherige skalare Einstieg und seine Fähigkeitstests
bleiben unverändert. Gemeinsame Werte wie Boolean, feste Integer, Strings, Enums,
null und leere Sequenzen werden als Scalar übernommen; die neuen Varianten
Float und BigInt halten ebenfalls deklarierte und konkret ausgewählte TypeIds.
Die Methoden declared/selected vereinheitlichen den Zugriff.

Typedefs, Annotationen und Union-Auswahl folgen dem vorhandenen iterativen Modell.
Das private Literalmodell erhält nun auch bei Decimal/Special den unveränderten
Tokeninhalt; die bisherigen öffentlichen Ergebnisse ändern sich nicht.
Produktionsspannen mit nachfolgender Trivia werden nicht als Zahlentoken gelesen.
Float-Ziele werden aus dem ausgewählten primitiven Typ bestimmt und direkt in
f32/f64 materialisiert. NaN ist kanonisch, negative Null bleibt erhalten.
bigint bleibt ein exakter signierter Betrag ohne vorzeitige Number-Rundung.
Konstanten und Argument-Defaults verwenden ihre tatsächliche Quelldokumentnummer.

Nullable-null braucht auch hier keinen nicht-null Konverter. Eindeutige Union-
Glieder werden nach Literaltyp gewählt; mehrdeutige Modellzuordnungen bleiben
Ambiguous. Noch fehlende Float-Integer-Literale werden spezifisch als
Unsupported(FloatInteger) gemeldet, any und Dictionary bleiben ebenfalls sichtbar
nicht unterstützt. Dies ist eine Implementierungsgrenze, keine neue Normlesart.
Keine JS-Konvertierung, Getter, Callbacks oder Generatorfreigabe.

## 3. Gemeinsame Ressourcen und Fehler

Der erste begrenzte Pass verwendet den bestehenden skalaren Materialisierer.
Nur bei dessen Float-/bigint-Fähigkeitsmeldung folgt ein zweiter begrenzter Pass.
Beide nutzen dasselbe Budget; es wird nicht erneuert. Besuche/Pending gelten je
Pass, die Gesamtarbeit bleibt global begrenzt. Standard: 4.096 Tokenbytes,
200.000 Besuche und 4.096 Pending je Pass, 1.024 bigint-Wörter und 20 Millionen
Gesamtschritte. Die höheren Convenience-Schritte berücksichtigen die vorab
bezahlte quadratische Float-Konversion.

Wachstum und Zahlenkonversion bleiben durch die reinen Kernel begrenzt.
Schema, Incompatible, Ambiguous, Fähigkeiten, Limits und Schritte/Abbruch bleiben
getrennt; Kernel-Limits sind Literal(Limit). Alle Fehler nennen den ursprünglichen
Quellknoten und dessen Spanne. Kein Teilwert oder rekursiver Wert wird ausgegeben.

## 4. Unabhängige Nachweise

Neun neue Bibliothekstests prüfen vier Float-Ziele und Aliasse, den exakten
Doppelrundungsfall, bigint jenseits fester Breiten, Spezialwerte/negative Null,
Nullable, Union-Reihenfolgen, mehrere Quellen, Konstanten/Argumente,
unveränderte Scalar-Ergebnisse, konkrete Fähigkeitsgrenzen, Ressourcen/Schema,
exakte/um eins zu kleine Gesamtquote und Abbruch über beide Pässe.
Eine bewusst falsch zugeordnete Eingabe aus demselben Modell prüft zusätzlich,
dass ein restricted Float mit NaN geschlossen scheitert und die Quelle behält.
Bestehende Tests/Erwartungslisten bleiben unverändert.

Das Fuzz-Modell erzeugt kleine Deklarationen und sagt die konkreten Float-Bits,
bigint-Wörter, Zieltypen und skalaren Fälle direkt aus diesen Konstruktionen
voraus; kein Typgraph wird zur Erwartungsbildung traversiert. Zwei Modelltests
variieren acht Familien, Bytewerte, Aliasse und Union-Reihenfolgen unter getrennten
begrenzten Aufbau-/Abfragequoten. Zwölf eigene synthetische Seeds ergänzt
`fuzz/seed_webidl_numeric_defaults.py`; Rohlogs/Korpora/Artefakte bleiben nach
SECURITY.md privat.

## Tatsächlich abgeschlossene lokale Prüfungen

Vollständiges cargo test --locked --workspace: 2103 bestanden, 17 regulär ignored; einschließlich 771 JS-Unit- und zwei JS-Doc-Tests (16 JS-Tests regulär ignored).

| Prüfung | Ergebnis |
| --- | --- |
| WebIDL / CLI | 530 / 28 bestanden, davon 9 neue Bibliothekstests |
| Vollständige Fuzz-Bibliothek dieses Standes | 201 bestanden, davon zwei neue Modelltests |
| Linux-/Windows-GNU-Clippy und Fuzz-Clippy, alle Targets | jeweils -D warnings bestanden |
| Beide Formate / Datagen / Abhängigkeitswächter | bestanden; sechs Tabellen aktuell, keine fremden Browser-Crates |
| Gepinnte Sammlungen / Python-Läufertests | elf Sammlungen bereitgestellt; sieben Tests bestanden |
| Unveränderte Renderer-/Fensterkomponenten | 398 Referenzen ohne einfarbige Flächen und zehn Fenster-Messpunkte bestanden |
| Eigenständiges WebIDL-ASAN-Ziel, 30 Sekunden, Seed 1 | 382 Ausführungen, 426 MiB Spitzen-RSS; kein Fund in diesem begrenzten Lauf |
| Eigene synthetische Seeds | 764 erhalten + zwölf neu = 776, davon 381 WebIDL; wiederholt/frisch bytegleich |

ASAN-Symbol und Binärhash wurden geprüft. Die Programme des vollständigen
Basislaufs blieben währenddessen unverändert; separate Buildverzeichnisse
verhindern das Überschreiben durch andere Pakete. Die Ergebnisse enthalten
keine unveröffentlichte Overload-Wertauswahl. Die abschließende Abnahme vor Push
prüft einen frischen CRLF-Checkout des Veröffentlichungskommitts mit beiden
Formaten, Datagen und allen 558 WebIDL-/CLI-Tests; Tabellen bleiben LF.
Die konkrete Commit-/CRLF-Bestätigung steht im zugehörigen PR.
Native Windows-/macOS-Tests und PR-CI werden nicht als lokale Erfolge ausgegeben.

## 5. Einordnung

Ältere Architektur-/Arbeitswegtexte beschreiben teilweise noch nachgelagerte
Typ-/Memberprüfung. Dieses Paket folgt dem vorhandenen Code und belässt
README/Stand bei Claude. Als Folge kommen numerische Felder in Dictionary-Arenen;
Float-Integer-Tokens, any, vollständige JS-Konvertierungen und Generator bleiben
offen. Die private Optional-Overload-Normfrage bleibt davon unabhängig.
