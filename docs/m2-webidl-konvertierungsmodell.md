# WebIDL: typisierte JS-Konvertierungen als prüfbares Hostmodell

## 1. Basis, Zuständigkeit und gelesene Quellen

Ausgangspunkt am 3.12.2026 ist Main
`111b58aecea6bfc6e8173bd53775013f3b1b0c37`. #202/#203 sind tatsächlich gemergt,
mit je 33 erfolgreichen CI-Prüfungen. Vor Beginn wurden Main, offene PRs und
beide sichtbaren Werkzeugbereiche abgeglichen. Claude arbeitet in #205 an
DOM-Suche, Selektoren und ParentNode-/ChildNode-Methoden. Seine Dateien, Engine,
Bindings, node_api.rs, README und Standtexte werden nicht geändert.
Der ursprüngliche Arbeitsstand und Git-Index bleiben erhalten.

Gelesen: WHATWG WebIDL
[296213a1d9c8293850295c6e77d3b13dce8681a9](https://github.com/whatwg/webidl/blob/296213a1d9c8293850295c6e77d3b13dce8681a9/index.bs),
§js-type-mapping, §js-any/undefined/boolean, die bestehenden Zahlen-/Stringkerne
und §js-bigint/DOMString/ByteString/USVString/object/symbol/interface/enumeration/
nullable. Zusätzlich §js-to-dictionary für das unabhängige Folgepaket.
Keine fremden Algorithmen, Abhängigkeiten oder Datensätze übernommen.

## 2. Additive Schnittstelle und Werte

`conversion::model::Schema` verbindet Index, Members, Types und Metadata desselben
Aufbaus. `convert[_within]` nimmt einen TypeId und einen gerooteten Hostwert.
TypeId-/Index-Kennungen bleiben wie in den vorhandenen Modellen lokal.
`Host` klassifiziert Werte und liefert die ECMAScript-Operationen ToNumber,
ToString, ToBigInt und ToBoolean; diese werden hier nicht durch erfundene
JavaScript-Konverter ersetzt. Klassifikation, Stringzugriff und Markenprüfung
sind reine Hostabfragen. Ein Host verwaltet die Wurzeln bis zum Verbrauch der
Ergebnisse und begrenzt seine eigene Arbeit und Allokation am gemeinsamen Budget.
Reine Hostabfragen dürfen keinen ungezählten variablen Aufwand verbergen; sie
verwenden vorbereitete, beschränkte Informationen. Kein DOM-/Heap-Borrow darf
einen beobachtbaren Aufruf überleben.

Das Modell verbindet acht Ganzzahltypen und Normal/Clamp/EnforceRange, vier
Float-Typen, Boolean, bigint, drei Stringtypen, Enums, object, symbol, Interfaces,
any und undefined mit den vorhandenen reinen Kernen. Nullable null/undefined
überspringt die nicht-null Konvertierung im unterstützten skalaren Umfang.
Für Number-/String-/BigInt-Eingaben sind identische Hostkonversionen unnötig;
Objektkoerzierung geschieht genau einmal im gewählten Zahlen-/Text-/BigInt-Zweig.
ToBoolean bleibt eine reine Hostoperation einschließlich ihrer ECMAScript-
Sonderfälle. Interface-Werte benötigen die tatsächliche Marke.

Ganzzahlen bleiben bis zum Rückweg exakt, Float-Bits bewahren negative Null und
kanonisches NaN. Strings enthalten UTF-16 einschließlich einzelner Surrogate;
ByteString meldet die erste ungültige Einheit, USVString ersetzt isolierte
Surrogate. Enums vergleichen exakt und liefern nach erfolgreichem ToString
ihren IDL-Wert. Referenzen erhalten die Identität; bigint bleibt beim Host,
statt über Number gerundet oder in eine erfundene Wortdarstellung kopiert zu
werden. `Value::to_js` liefert die reine JS-Repräsentation mit geliehenem Text,
Number-Rundung beziehungsweise Referenz; es erzeugt keine Realm-/Heap-Objekte.

## 3. Validierte lokale Attribute und geschlossene Grenzen

`Types::conversion_attributes` gibt die bereits validierten lokalen fünf
Typassoziationen zurück. Diese liegen auch an Dictionary-Feldern und Argumenten,
nicht nur an expliziten Annotationshüllen. Ein Typedef-Verweis behält seine
eigenen Marker; das Modell löst ihn iterativ auf und verändert keine geteilten
Aliasse. Clamp, EnforceRange und LegacyNullToEmptyString werden übernommen.
AllowShared/AllowResizable bleiben mit den Puffertypen ausdrücklich außerhalb
dieses Umfangs. Der Schema-weite `Metadata::require_known`-Wächter verweigert
unbekannte Attribute vor Hostkoerzierung, auch in einer anderen Deklaration.
Bekannte Namen allein erteilen weiterhin keine Generatorfreigabe.

Unions, Dictionaries, Sequenzen/Records/Promises/Puffer und Callbacks melden
konkrete Unsupported-Fähigkeiten; auch nullable Werte umgehen diesen Wächter
nicht. Die Nullable-Union-Sonderregel für includes undefined wird daher nicht
unvollständig implementiert. Die private Optional-Overload-Normfrage bleibt
unbeantwortet und unabhängig; die Auswahl wird nicht veröffentlicht.
Schema, TypeError/Stringposition, Hostausnahme, Fähigkeiten und Ressourcenfehler
bleiben getrennt und behalten den tatsächlichen Quellort. Bereits erfolgte
beobachtbare Hostaufrufe werden bei einem späteren Fehler nicht zurückgerollt.

Standard: 200.000 Modell-/Attribut-/Enum-Besuche, 1.048.576 Stringeinheiten und
zehn Millionen Gesamtschritte. Stringlänge und Vergleichsarbeit werden vor
Wachstum/Iteration bezahlt; keine Rekursion über Typ-/Eingabetiefe. Alle Kerne
und Hostoperationen teilen dieselbe Quote. Nach erfolgreicher Hostoperation
wird Abbruch geprüft; eine Hostausnahme bleibt als solche erhalten. Es gibt
keinen Teilwert und keinen zweiten Koerzierungslauf nach einer Ausnahme.

## 4. Eigene Nachweise und korrigierte Testeingaben

Zwölf neue Bibliothekstests prüfen Typ-/Attributauswahl, unveränderte geteilte
Aliasse, alle Integer- und Float-Ziele, Rückrepräsentation, negative Null/NaN,
UTF-16 und Fehlerpositionen, Enums, Referenzidentität/Marken, any/undefined,
Nullable/NullToEmpty, fehlende Fähigkeiten, Quellen, Ressourcen und Abbruch.
Ein 1-MiB-Thread baut 2.000 verschachtelte Sequenztypen, verweigert ihre hier
fehlende Fähigkeit ohne Koerzierung und prüft eine separate skalare Abfrage
über zwei Quellen. Tiefe zusammengesetzte Konvertierungen folgen separat.

Zwei ausschließlich neue Testeingaben wurden nach tatsächlichem Normabgleich
korrigiert: §idl-undefined verbietet undefined als Dictionary-Membertyp; der
Test benutzt nun einen zulässigen Operationsrückgabetyp. §idl-typedefs verbietet
das unmittelbare Alias eines anderen typedef; die Stapelprüfung verwendet nun
gültige geschachtelte Sequenzen und ein separates skalares Alias. Der vorhandene
Index/Typprüfer hatte beide ungültigen Eingaben korrekt zurückgewiesen.
Keine bestehenden Tests oder Erwartungslisten wurden angepasst. Die fehlende
Member-Attributanbindung im neuen Modell wurde im Produktionscode korrigiert.

Das neue Fuzz-Modell konstruiert zehn begrenzte Familien und sagt Zielwerte,
UTF-16-Ergebnisse, Referenzen, Hostaufrufe und Fehler direkt aus der Konstruktion
voraus. Clamp/Modulo werden mit kleinen Ganzzahlen, USV mit dem unabhängigen
Standarddecoder geprüft, nicht durch die eigene Typgraph-Traversierung.
Zwei Modelltests variieren Bytewerte/Familien und kurze/lange Eingaben.
`fuzz/seed_webidl_conversion_model.py` ergänzt zwölf eigene synthetische Seeds.
Rohlogs/Korpora/Artefakte bleiben nach SECURITY.md privat.

## Tatsächlich abgeschlossene lokale Prüfungen

Vollständiges cargo test --locked --workspace: 2130 bestanden, 17 regulär ignored; einschließlich 773 JS-Unit- und 2 JS-Doc-Tests (16 JS-Tests regulär ignored).

| Prüfung | Ergebnis |
| --- | --- |
| WebIDL / CLI | 550 / 28 bestanden, davon 12 neue Bibliothekstests |
| Vollständige Fuzz-Bibliothek dieses Standes | 205 bestanden, davon zwei neue Modelltests |
| Linux-/Windows-GNU-Clippy und Fuzz-Clippy, alle Targets | jeweils -D warnings bestanden |
| Beide Formate / Datagen / Abhängigkeitswächter | bestanden; sechs Tabellen aktuell, keine fremden Browser-Crates |
| Gepinnte Sammlungen / Python-Läufertests | elf Sammlungen bereitgestellt; sieben Tests bestanden |
| Unveränderte Renderer-/Fensterkomponenten | 398 Referenzen ohne einfarbige Flächen und zehn Fenster-Messpunkte bestanden |
| Eigenständiges WebIDL-ASAN-Ziel, 30 Sekunden, Seed 1 | 406 Ausführungen, 428 MiB Spitzen-RSS; kein Fund in diesem begrenzten Lauf |
| Eigene synthetische Seeds | 788 erhalten + zwölf neu = 800, davon 405 WebIDL; wiederholt/frisch bytegleich |

ASAN-Symbol und Binärhash wurden geprüft. Die Programme des vollständigen
Basislaufs blieben währenddessen unverändert; separate Buildverzeichnisse
verhindern das Überschreiben durch andere Pakete. Die Ergebnisse enthalten
keine unveröffentlichte Overload-Wertauswahl. Die abschließende Abnahme vor Push
prüft einen frischen CRLF-Checkout des Veröffentlichungskommitts mit beiden
Formaten, Datagen und allen 578 WebIDL-/CLI-Tests; Tabellen bleiben LF.
Die konkrete Commit-/CRLF-Bestätigung steht im zugehörigen PR.
Native Windows-/macOS-Tests und PR-CI werden nicht als lokale Erfolge ausgegeben.

## 5. Einordnung

Architektur §4.10 und ältere Arbeitswegtexte beschreiben teilweise noch erst
nachgelagerte Typ-/Memberprüfung. Dieses Paket folgt den vorhandenen validierten
Modellen und ändert Claudes Standdateien nicht. Der ältere Kommentar in conversion.rs bezeichnet
Literal-Arbeit noch allgemein als linear; maßgeblich ist der vorhandene
Float-Kernel mit seiner quadratischen Vorabquote. Es ist kein Binding-Generator,
keine neue Browser-/WPT-Funktion und kein Abschluss von A2 oder M2.
Als Nächstes folgt die geordnete iterative Dictionary-Konvertierung auf diesem
Hostmodell, anschließend weitere zusammengesetzte Hin-/Rückkonvertierungen.
