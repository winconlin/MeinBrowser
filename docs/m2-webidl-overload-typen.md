# A2.1: strukturelle Overload-Typregeln

Dieses Paket folgt auf die [effektiven Mengen und Anzahlauswahl](m2-webidl-overloads.md)
und die [Attribut-Metadaten aus A1](m2-webidl-attributmetadaten.md). Es ergänzt den
kleinsten gemeinsamen Unterscheidungsindex, gleiche Typ-/Optionalitätspräfixe und
die besondere bigint/Zahlen-Regel. Es wählt noch keinen Callable anhand konkreter
JavaScript-Werte aus und führt keine Konvertierungen aus. A2 ist damit noch nicht
insgesamt abgeschlossen.

## 1. Basis, Arbeitsreihenfolge und Zuständigkeiten prüfen

Geprüfte Codebasis ist der unveränderte A1-Head `67e63fa2e3d8a1f37e7fdd4860d60b8785459825`, PR #178. A1 ist inzwischen mit allen 33 erfolgreichen CI-Checks gemergt;
aktuelles Main `50d90199a1a7a4bb9a417e049b6eff98a14ecd52` wurde vor Veröffentlichung abgeglichen.
Dieses Paket richtet sich gegen main. Auch A0 ist bereits gemergt. Der Stand der
sichtbaren Claude-Branches und offenen PR-Dateilisten wurde geprüft; JS, Temporal,
README, Architektur-Stand, Testläufer und fremde Fuzz-Harnesses bleiben unberührt.
Die Originalarbeitskopie und ihr echter Git-Index bleiben erhalten.

Die bereits vor dem neuen Arbeitsplan vorbereiteten Dateien wurden getrennt in
eine Vorschau mit A1 integriert. Konflikte an CLI-Optionen und WebIDL-Fuzz-Einstiegen
wurden mit beiden Funktionen aufgelöst. Alte Compiler-/Testergebnisse werden dabei
nicht als Prüfungen des neuen Standes übernommen. Höchstens zwei eigene PRs
bleiben offen; Matthias mergt, keine fremden Branches werden geändert.

## 2. Normative Regeln und deren unterschiedliche Aufgaben lesen

Grundlage ist der tatsächlich gelesene WHATWG-WebIDL-Stand
[`296213a1d9c8293850295c6e77d3b13dce8681a9`](https://github.com/whatwg/webidl/blob/296213a1d9c8293850295c6e77d3b13dce8681a9/index.bs),
insbesondere Overloading, die zwölfteilige Unterscheidbarkeitstabelle mit ihren
Zusatzbedingungen, distinguishing argument index, die separate bigint/numeric-
Einschränkung, annotated types samt Attributassoziationen und die JavaScript-
Overload-Auflösung bis zur Anzahlauswahl. Die spätere Wertkonvertierung wurde zur
Abgrenzung mitgelesen, wird hier aber nicht implementiert.

| Regel | Bedeutung |
| --- | --- |
| Paarweise unterscheidbare Typen | alle Typenpaare an derselben Position müssen die Tabelle samt Zusatzbedingungen erfüllen |
| Gemeinsamer Index | verschiedene geeignete Positionen je Paar reichen bei drei Signaturen nicht aus |
| Kleinster Index | geprüft wird der niedrigste gemeinsame Index, nicht ein späterer bequem passender |
| Gleiches Präfix | an jeder früheren Position müssen exakter IDL-Typ und Optionalitätsmarker gleich sein |
| bigint/numeric | die Unterscheidbarkeit der Grundtypen allein erlaubt diese direkte Kombination am Unterscheidungsindex nicht |
| Unions | jedes Gliedpaar muss unterscheidbar sein; Unionglieder sind keine zusätzlichen Overload-Callables |
| Nullbarkeit | tatsächliche Dictionary-/Nullable-Vorbedingungen stehen vor der Kategorien-Tabelle |

Promise und any haben keinen positiven Tabelleneintrag. Callback-Interfaces und
Records sind dictionary-like, aber nicht allein deshalb tatsächliche Dictionary-
Typen für die Nullable-Vorbedingung. LegacyTreatNonObjectAsNull verhindert die
zusätzliche Callback-/dictionary-like-Unterscheidbarkeit. Interface-/Buffer-Typen
benötigen die nominalen Zusatzregeln, nicht bloß unterschiedliche TypeIds.

## 3. Begrenzte Typbeziehungen auf dem vorhandenen Graphen aufbauen

Der interne Relations-Kontext verarbeitet zusammengehörige Index-/Types-Modelle.
Explizite Stapel bestimmen transparente Köpfe und verfolgen Unionpaare. Typedefs,
Annotationshüllen und Nullbarkeit werden für die Kategorien aufgelöst; Generics
und Records behalten ihre eigene Klasse, ihre Parameter sind keine zusätzlichen
Unterscheidungskandidaten.

Zwei getrennte, gemeinsam begrenzte Caches speichern Identitäts- und
Unterscheidbarkeitspaare. Wiederholte Alias-/Unionpfade werden nicht beliebig
expandiert. Ein fehlerhaftes Paar macht den Gesamtvergleich falsch, ohne noch
ungeprüfte Paare als wahr zu speichern. Interface-Vererbung wird bei Bedarf einmal
in iterative Baumintervalle des vorhandenen Einfachvererbungsmodells übersetzt.
Es gibt keine wiederholten rekursiven Vorfahrensuchen pro Paar.

Alle 144 Kategorienpaare werden in beiden Richtungen gegen eine unabhängige
Tabelle geprüft; zusätzliche Fälle decken Vererbung, Buffer-Unterarten, Callback-
Marker, Nullbarkeit und Unionglieder ab. Hier wird die normative binäre Beziehung
geprüft; der erfolgreiche Union-Validator wird nicht als Overload-Beweis benutzt.

## 4. Exakte Präfixtypen einschließlich bekannter Annotationen vergleichen

Der bestehende Typattribut-Prüfer behält seinen bereits geprüften lokalen
Fünfbitvektor jetzt im Types-Modell. Der bisher nur temporäre Vektor wird weiter
verwendet, keine zusätzlichen Quellen oder Hostkopien entstehen. Ohne entsprechende
Typattribute bleibt er leer. Geteilte Aliasse werden weiterhin nicht durch Flags
einer einzelnen Verwendung verändert.

Die Identitätsprüfung entfernt Typedef-/Grammatikhüllen, erhält aber Clamp,
EnforceRange, LegacyNullToEmptyString, AllowShared und AllowResizable an den
assoziierten Typen. Nullable- und Unionassoziationen werden weitergegeben;
Containerparameter beginnen mit ihrem eigenen Typkontext. Parameterisierte Typen,
Record-Schlüssel und nominale Namen bleiben relevant. Unions werden für diesen
Vergleich abgeflacht, mit Nullable-Information und geordneter Gliedzuordnung;
Reihenfolge und unnötige Klammerung ändern ihre Identität nicht.

Unbekannte Annotationen erhalten hier keine neue Bedeutung. A1s Metadatenprüfung
muss sie vor einem künftigen Binding-Modell ausdrücklich ablehnen. Das ist keine
pauschale Erlaubnis, neue HTML-/Erweiterungsattribute zu ignorieren.

## 5. Jede relevante Breite und gemeinsame Präfixe prüfen

Das neue öffentliche Modul overloads::validation baut ein Validated-Modell für
einen bestehenden Catalog. Für jede tatsächlich überladene Gruppe werden die
Breiten null bis maximum_declared geprüft. Zu jeder mehrdeutigen Breite sucht es
den kleinsten Index, an dem alle Kandidatenpaare unterscheidbar sind. Danach
prüft es die exakten Präfixtypen/Marker und die separate bigint/numeric-Regel.

Indistinguishable, PrefixType, PrefixOptionality und BigIntNumeric melden die
wirksame Argumentanzahl; die letzten drei nennen den nullbasierten Argumentindex.
Originalpositionen zeigen auf die betroffene spätere Signatur bzw. ihr Argument.
Arity-Limits und Budgeterschöpfung bleiben Hostfehler, keine semantischen Fehler.
Konstruktoren, Factories, static, Callbacks und Mixin-Vorlagen bleiben getrennt.

Für Breiten über maximum_declared kann nur die Teilmenge der variadischen
Signaturen übrig bleiben. Ein gültiger gemeinsamer Index bei der letzten
geprüften Breite unterscheidet auch jedes Paar dieser Teilmenge; die gemeinsamen
Präfixe verhindern einen neu entstehenden früheren Index. Weitere Positionen
wiederholen nur die variadischen Typen. Deshalb braucht der unendliche Tail keine
unendliche Prüftabelle. Einzelne Callables benötigen keine Breitentabelle.

## 6. Geprüfte Schemaauswahl und CLI anbieten

Validated::select_within bzw. select_filtered_within verbinden die vorhandene
Anzahlauswahl mit dem geprüften Index. Ein Binding aus einem anderen Katalog
liefert None. Sichtbarkeitsfilter entfernen nur vorhandene Callables; die
Anzahlauswahl berechnet Maximum/Variadizität danach neu. Bei mehreren verbleibenden
Kandidaten gilt der geprüfte gemeinsame Index weiterhin.

| Resolution | Aussage |
| --- | --- |
| NoMatch | keine Signatur für die wirksame Zahl |
| UniqueByArity | eine Signatur nach Anzahl, noch ohne JS-Konvertierung |
| DistinguishAt(i) | mehrere Signaturen, Wertprüfung muss an Position i fortfahren |

--overload-types aktiviert im CLI den Katalog und diese zusätzliche Typstufe.
--overloads behält seinen bisherigen ausdrücklichen Anzahlauswahlumfang;
--attributes/--exposure können kombiniert werden, -- schützt Dateinamen.
Das neue Teilbudget beträgt zehn Millionen Schritte. Index, Members, Types,
Katalog und zusätzliche Typprüfung benötigen gemeinsam 65 Millionen; mit
Exposure 75 Millionen und zusätzlich Attribut-Metadaten 80 Millionen Schritte.

```sh
cargo run --locked -p webidl-check -- --overload-types api.idl
cargo run --locked -p webidl-check -- --attributes --overload-types globals.idl api.idl
```

Die Aufrufer müssen reale Kontext-/Realm-Bedingungen und später JS-Werte prüfen.
Ein Validated-Modell ist kein Binding-Generator, keine Runtime-Freigabe und kein
Nachweis vollständiger WebIDL-Gültigkeit für unbekannte Erweiterungen.

## 7. Arbeit, Speicher, unabhängige Tests und eigene Seeds begrenzen

| Neue Typstufengrenze | Standard |
| --- | --- |
| Vorbereitete Typknoten | 200.000 |
| Interface-Intervalle | 200.000 |
| Graph-/Paarbesuche | 1.000.000 |
| Gespeicherte/vorgemerkte Vergleichspaare, beide Caches zusammen | 200.000 |
| Gespeicherte Breiten über alle überladenen Gruppen | 200.000 |

Die Kataloggrenzen für Callables, Originalargumente, Abfrageeinträge und Breite
bleiben zusätzlich wirksam. Leere/einzelne Gruppen brauchen keine Phantompaare.
Limits werden vor Wachstum geprüft; Visits/Steps/Cancelled sind getrennt. Zwei
Stresstests verarbeiten 2.000 verschachtelte Sequenzen bzw. Interface-Vorfahren
auf einem Faden mit 1 MiB Stack. Es gibt keine rekursive Auflösung über Eingabetiefe.

31 neue Bibliotheks- und zwei CLI-Tests decken den gemeinsamen Index, exakte und
annotierte Präfixe, alle Kategorienpaare, Legacy-/Nullable-/Nominalbedingungen,
bigint/numeric, optionale/variadische Breiten, Filter, Fremdkataloge, ursprüngliche
Quellpositionen, fünf Limits und exakte/um eins zu kleine Budgets ab. Eigene
Testfixtures beachten die normativen Argumentkontexte: undefined wird in der
binären Typbeziehung geprüft; bei leeren Dictionaries steht nötigenfalls ein
folgendes Pflichtargument. Der ursprüngliche positive Buffer-Union-Fall bleibt
positiv und nutzt die tatsächliche Typattributkorrektur aus A1.

Vier Fuzz-Modelltests materialisieren kleine Primitive-/Markerlisten unabhängig
vom kompakten Modell. Sie prüfen sieben Typen, drei Signaturen, optionale/variadische
Breiten, acht Argumentzahlen, alle Sichtbarkeitsmengen sowie Alias-/Annotationsfälle.
Die rohe Typstufe nutzt dieselbe verbleibende 75.000-Schritt-Quote und höchstens
1.024 Typen/Interfaces, 8.192 Besuche/Breiten sowie 4.096 Paare. Die kleinen
Modellaufbauten verwenden insgesamt 200.000 Schritte, die Typprüfung zusätzlich
100.000; Quellen bleiben auf 8 KiB/8.192 Syntaxknoten begrenzt.

fuzz/seed_webidl_overload_types.py erzeugt 20 eigene synthetische Seeds. Auf dem
integrierten Main bleiben alle 648 vorhandenen Seeds unverändert; zusammen
sind es 668 Seeds, davon 276 WebIDL. Sieben neue Temporal-Seeds kommen aus
Claudes Main-Merge und werden nicht als eigene Ergänzungen gezählt. Zweimalige
Erzeugung und ein frischer Zielordner müssen bytegleich sein; vorhandene Seeds
werden gegen den Abhängigkeitscommit geprüft. Rohlogs, mutierte Korpora und
Artifacts bleiben nach SECURITY.md privat. Die Test-/Seedzahlen werden nur aus
den tatsächlich abgeschlossenen Läufen berichtet.

## 8. Lokale Ergebnisse und Plattformgrenzen nachweisen

| Prüfung | Tatsächliches Ergebnis |
| --- | --- |
| Vollständiger Workspace vor dem neuen Temporal-Merge | 1921 Tests bestanden, darin 754 mb-js-Tests; 16 vorhandene mb-js-Tests regulär ignored |
| Darin WebIDL / CLI | 453 / 28 Tests bestanden |
| Vollständige Fuzz-Library auf integriertem Main | 180 Tests bestanden |
| Neue Tests | 31 Bibliotheks-, zwei CLI-, vier Fuzz-Modelltests |
| Linux-/Windows-Ziel-Clippy | jeweils mit -D warnings bestanden |
| Beide Formatprüfungen | bestanden |
| Tabellen / Abhängigkeiten / Testdaten | sechs Tabellen aktuell, keine externe Browser-Abhängigkeit; elf gepinnte Sammlungen geprüft |
| Python-Läufer | sieben Tests bestanden |
| M1 / Fenster | 398 Referenzen ohne einfarbige Flächen; alle zehn Messpunkte stimmen |
| Tatsächliche CLI-Fälle | sieben einschließlich PrefixType, BigIntNumeric, Kombination mit --attributes und literalem Optionsdateinamen bestanden |
| Geändertes WebIDL-ASAN-Ziel, Seed 1, 30 s | 349 Ausführungen, 428 MiB Spitzen-RSS; kein Fund in diesem begrenzten Lauf |

Die zusätzliche Fuzz-Clippy-Prüfung bleibt am unter Rust 1.100.1 auf unverändertem
Main reproduzierten needless_range_loop in fuzz/src/runtime/arrays.rs offen.
Matthias hat den vorbereiteten Minimalfix ausdrücklich auf einem separaten
Codex-Branch erlaubt. Dort bestehen strenges Fuzz-Clippy, alle 176 Fuzz-Library-
Tests und ein 30-Sekunden-ASAN-Lauf von js-runtime (853 Ausführungen). Dieser
separate Fix ist noch nicht Bestandteil der geprüften A2.1-Basis; hier bleibt
der Harness unverändert. Kein Lint wird unterdrückt.
Native Windows-/macOS-Läufe und PR-CI werden hier nicht als lokal bestanden ausgegeben.

Nachlauf auf integriertem Main: 756 mb-js- und 60 mb-temporal-Tests bestanden, 16 regulär ignorierte mb-js-Belastungstests; komplette Fuzz-Library 180 Tests. Linux-/Windows-Ziel-Clippy, beide Formatprüfungen, sechs Tabellen, Abhängigkeiten und elf Testdatensammlungen erneut bestanden. Die aktualisierten JS-/Temporal-Quellen sind unverändert aus Main übernommen.

Der erste Workspace-Lauf wurde für die Veröffentlichung verworfen: Ein gemeinsam
genutzter Build-Ordner hatte ältere WebIDL-Testprogramme geliefert. Der endgültige
vollständige Lauf baute die betroffenen Pakete erzwungen neu und führte tatsächlich
alle 453 WebIDL- und 28 CLI-Tests aus. Die Prüfsummen beider Testprogramme blieben
vom Neubau bis zum Abschluss unverändert. Andere Prüfstände verwenden getrennte
Build-Ordner; die Berichtszahlen stammen aus diesem korrigierten Gesamtlauf.

Der endgültige Veröffentlichungskommitt wurde mit core.autocrlf=true und
core.eol=crlf frisch ausgecheckt. Vier neue Rust-Dateien enthalten CRLF; alle sechs
generierten Tabellen bleiben LF. Tabellencheck, beide Formatprüfungen und alle
481 WebIDL-/CLI-Tests bestanden. Der Push erfolgt erst nach diesem echten Nachweis.

## 9. Übergabe: A2-Wertmodell und Konvertierungen folgen

Die strukturellen Overload-Typregeln sind eine notwendige Voraussetzung, kein
vollständiger Abschluss von A2. Als Nächstes fehlen konkrete JavaScript-Wert-
Kategorien und die Auswahl nach dem Standardalgorithmus, Konvertierungen in beide
Richtungen, missing/undefined/null, Vorgabewerte, Iteratorzugriffe, Objekt-/Buffer-
Marken und Ausnahme-/Abbruchreihenfolgen. Diese müssen ohne Eingriff in mb-js als
prüfbares Hostmodell entstehen. Danach folgen das A3-Binding-Modell und der
A4-Generator mit Test-Host/Golden Files und eigener Schnittstellenbeschreibung
für Claude. Bindings, Skripte im Dokument und tägliche DOM-WPT-Messung bleiben
M2-Abnahmevoraussetzungen; dieses Paket erklärt keinen Meilenstein für fertig.

Für die folgende Wertauswahl hat Matthias am 30.11.2026 ausdrücklich festgelegt:
Die ungeklärten Kombinationen getrennter ArrayBuffer-/SharedArrayBuffer-Kandidaten
und der symbol-Auswahl werden als nicht unterstützt gemeldet; die übrige
Wertauswahl folgt dem gelesenen Normalgorithmus. Es wird kein zusätzlicher
Auswahlzweig geraten. Diese Vorgabe betrifft die spätere Wert-/Hoststufe; die
normativen strukturellen Typregeln dieses Pakets bleiben unverändert.

## Zahlen- und UTF-16-Konvertierungskerne

Die [geprüften Kerne](m2-webidl-konvertierungskerne.md) ergänzen die Modelle nach
ToNumber/ToString; die [Laufzeitzuordnung](m2-bindings-schnittstelle.md) richtet
den späteren Generator an Claudes platform-Schnittstelle aus. JS-Wertauswahl,
Defaults und zusammengesetzte Konvertierungen bleiben Folgearbeit.
