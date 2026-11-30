# M2-Arbeitsprotokoll: kompakte effektive Overloads und Anzahlauswahl

Dieses Paket setzt die [Factory-/Alias-Signaturen](m2-webidl-legacy-names.md)
fort. Es liefert die strukturelle Voraussetzung für den Binding-Generator:
Originalsignaturen, effektive Argumentlisten und eine Auswahl nach Argumentanzahl.
Es ist ausdrücklich weder ein vollständiger Overload-Validator noch eine
JavaScript-Aufrufimplementierung. Mehrere passende Signaturen bleiben offen.

## 1. Integrationsbasis und parallele Arbeit abgleichen

Bei Arbeitsbeginn war #168 gemergt; Main stand bei
`441721ea20e3964d4c5f65f1b50a0bbd3dda01f8`. #169 war noch in Prüfung und bereits
auf Main umgestellt. Die geprüfte Integrationsbasis dieses Pakets ist sein Head
`5239fbd991992ce5d61150f6f4ac3b3f4b6db8ad`. Bei noch offenem #169 richtet sich
der Folge-PR gegen codex/m2-webidl-factories-aliases; nach dessen Merge wird Main
mit den tatsächlich geprüften Dateien und offenen PR-Dateilisten abgeglichen.
Der Upload behauptet keinen Merge der Abhängigkeit vor diesem Abgleich.

README, SECURITY.md, Architektur mit M2-Abnahme, vorherige WebIDL-Protokolle und
[Arbeitsweg zu M5](weg-zu-m5.md) wurden berücksichtigt. Im Quellbaum gab es keine
zusätzliche AGENTS.md, CLAUDE.md oder CONTRIBUTING.md. Die Arbeit erfolgt in einem
sauberen Archivexport. Die ältere veränderte Arbeitskopie und ihr echter Git-Index
bleiben erhalten; der neue Commit wird über einen separaten temporären Index
gebaut. Vor Upload werden Originalstatus, Index-Prüfsumme und alle Commitbytes
gegen die getesteten Dateien geprüft.

Claudes JS-/Temporal-Code, Unicode, RegExp, gemeinsame Architektur-/Fuzzing-Doku,
README, Workflows, Rohdaten und Datengeneratoren werden nicht geändert. Es gibt
keine neue externe Abhängigkeit. Freigaben für GitHub-Zugriff verwenden die
vorgesehene Cloud-Konfiguration; Proxy-, TLS- und Zugangsdaten bleiben unverändert.

## 2. Normativen Algorithmus und seine Grenzen lesen

Tatsächlich gelesen wurde WHATWG-WebIDL am Quellstand
[`296213a1d9c8293850295c6e77d3b13dce8681a9`](https://github.com/whatwg/webidl/blob/296213a1d9c8293850295c6e77d3b13dce8681a9/index.bs),
insbesondere [Overloading](https://webidl.spec.whatwg.org/#idl-overloading),
[effektive Overload-Sets](https://webidl.spec.whatwg.org/#dfn-effective-overload-set),
[Overload-Auflösung](https://webidl.spec.whatwg.org/#dfn-overload-resolution-algorithm),
optionale/variadische Argumente und die JavaScript-Methodenregeln einschließlich
function.length. Die Abschnitte über Unterscheidbarkeit und gleiche Präfixe wurden
mitgelesen, um die noch fehlenden Voraussetzungen nicht als erfüllt auszugeben.

| Regel | Umsetzung dieses Pakets |
| --- | --- |
| Getrennte Gruppen | reguläre Operation, static, Konstruktor, benannte Factory und Callback |
| Reihenfolge | je Callable Originaltupel, variadische Erweiterungen, danach absteigend gekürzte optionale Präfixe gemäß Algorithmus |
| maxarg | größte deklarierte Breite; die variadische Position zählt einmal |
| Effektives Maximum | bei Variadisch max(maxarg, N); sonst müssen Extraargumente keine breiteren Tupel erzeugen |
| Kürzung | nur optionale/variadische Endpositionen entfernen; optional vor required senkt das Minimum nicht |
| Anzahlauswahl | Länge min(maximale effektive Breite, N); nichtvariadische Gruppen ignorieren somit überzählige Argumente |
| Sichtbarkeit | erst Callables filtern, dann Maximum und Variadizität neu berechnen |
| Promise-Rückgabe | alle Operationen derselben Gruppe müssen Promise liefern oder alle keines; Typedef/Annotationen bleiben transparent |
| Nullargumente | mehr als ein effektives leeres Tupel ist nachweislich mehrdeutig und wird abgelehnt |

Die effektive Menge ist keine Liste bereits konvertierter JavaScript-Argumente.
Variadische Wiederholungen behalten den Marker Variadic; optionale Präfixe behalten
ihre Originalmarker. Ein zusätzliches Argument ist bei einer nichtvariadischen
Funktion nicht automatisch ein Fehler. Eine einzelne Signatur nach Anzahl beweist
weder Typkonvertierbarkeit noch Berechtigung für den aktuellen Realm.

## 3. Originalsignaturen kompakt katalogisieren

Das neue öffentliche Modul mb_webidl::overloads baut einen Catalog aus
zusammengehörigem Index, Members und Types. Jeder Original-Callable und jedes
Originalargument wird einmal gespeichert. Namen bleiben aus den Originalquellen
geliehen. CallableId und TypeId sind lokale IDs; Modelle unterschiedlicher Builds
dürfen nicht vermischt werden. Defaults bleiben Original-NodeIds zusammen mit
der Quellnummer in der Argumentposition; es entstehen keine synthetischen Quellen.

Der Katalog führt getrennte Gruppen nach Besitzer, Art und Name. Anonyme
Spezialoperationen erhalten keine reguläre Namensgruppe; benannte Getter dagegen
schon. Callback-Funktionen besitzen eine eigene einzelne Signatur. Namespaces und
Callback-Interfaces behalten ihre vorhandenen Members-Regeln. Die bisherigen
Verbote für Overloads über Interface-/Partial-/Mixin-Grenzen bleiben wirksam.

PromiseReturn und ZeroArityAmbiguity melden die tatsächlich konfliktverursachende
spätere Callable-Position. GroupCollision ist zusätzlich ein defensiver Fehler bei
mehreren unterschiedlichen Mixin-Gruppen desselben Namens; reguläre Eingaben
scheitern bereits an den vorgelagerten Member-Kollisionsregeln.

## 4. Mixin-Hosts und geerbte Methoden ohne Expansion zuordnen

Ein Mixin speichert seine Gruppen als Vorlagen. Der Catalog speichert jede
Includes-Kante einmal und sucht einen regulären Namen erst für den konkreten
Host mit lookup_within. Binding::target bezeichnet dabei den Host,
Binding::declaring das ursprüngliche Mixin. Statische Operationen werden getrennt
nachgeschlagen. Es entsteht keine Tabelle mit Hostzahl mal Memberzahl.

Geerbte Prototypmethoden werden nicht mit Kindmethoden gleichen Namens vermischt:
Ihre Signaturen gehören weiterhin zum deklarierenden Target. Die spätere
Prototyp-/Binding-Stufe muss die vererbte Eigenschaft dort suchen. Der Katalog ist
kein Ersatz für diese Laufzeitauflösung und erteilt Mixins keine eigene JS-Freigabe.

Ein Stresstest kombiniert 1.000 Mixin-Operationen mit 2.000 Hosts. Der neue Katalog
enthält weiterhin 1.000 Gruppen, Callables und Argumente sowie 2.000 Includes-
Kanten. Die Prüfung verwendet 200.000 Katalogschritte; die vorgelagerte
Memberprüfung erhält für ihre bisherigen Hostbesuche ein eigenes größeres Budget.

## 5. Effektive Tupel und Kandidaten getrennt abfragen

Binding::effective_within liefert einen exakten, nach Ende stabil leeren Iterator.
Ein Tupel enthält nur CallableId und Breite. argument(position) verweist bei
variadischen Zusatzpositionen auf das letzte Originalargument. Selbst eine Breite
von 65.536 benötigt daher keine 65.536 Argumentkopien. function_length liefert die
kleinste effektive Breite bei N=0; maximum_declared und has_variadic beschreiben
die ursprüngliche ungekürzte Gruppe. Diese Metadaten sind nicht nach Realm oder
Sichtbarkeit gefiltert; die spätere Binding-Stufe muss die dort gültigen
Funktionsmetadaten selbst bestimmen.

candidates_within und candidates_filtered_within berechnen nur die Zeilen der
relevanten Argumentanzahl. Der Filter wird genau einmal pro ursprünglichem Callable
aufgerufen; auch direkt danach wird Abbruch geprüft. Ein ausgeblendetes Variadic
darf das Abschneiden übriger Argumente nicht beeinflussen. Die Filterfunktion ist
ein Host-Hook und führt selbst keine Exposed-, SecureContext-, Realm- oder
Berechtigungsprüfung durch. Die bestehende Exposure-Stufe bleibt separat.

| Ergebnis | Aussage |
| --- | --- |
| NoMatch | keine Signatur für die wirksame Argumentzahl |
| UniqueByArity(id) | eine Signatur nach Anzahl; Konvertierung und Kontextprüfung folgen |
| NeedsTypeResolution | mehrere Kandidaten; kein automatisches Raten oder Auswählen des ersten |

Auch long gegen double darf hier NeedsTypeResolution liefern. Das bedeutet nicht,
dass diese Overload-Deklaration nach vollständiger WebIDL-Prüfung zulässig wäre.
Fehlerhafte nichtleere Typkombinationen werden in dieser Stufe noch nicht abgelehnt.

## 6. Budget, Speichergrenzen und CLI festlegen

Alle aufbauenden und abfragenden Operationen nutzen das gemeinsame Budget-Modell
mit getrennten Exhausted(Steps/Cancelled)- und Limit-Fehlern. Grenzen werden vor
Vektorzuwachs oder Breitenarithmetik geprüft; Überläufe bei virtuellen Zeilenzahlen
werden abgelehnt. Leere Eingabe benötigt auch bei allen Grenzen null keine
Phantomgruppe oder Platzhalterquelle.

| Kataloggrenze | Standard |
| --- | --- |
| Definitionen | 200.000 |
| Gruppen | 200.000 |
| Callables | 200.000, zusätzlich u32-ID-Grenze |
| Originalargumente | 400.000 |
| Includes-Kanten | 200.000 |
| Effektive Zeilen bzw. aktive IDs/Kandidaten je Abfrage | jeweils 200.000 |
| Benötigte Tupelbreite | 65.536 |
| Neues Stufenbudget | 10.000.000 Schritte |

Aktive IDs und Ergebniszeilen sind getrennte begrenzte Vektoren, gemeinsam also
höchstens zweimal Entries. Entries=0 kann bereits beim ersten sichtbaren Callable
scheitern, auch wenn später keine Signatur nach Anzahl passen würde. Die Arity-
Grenze gilt für die wirklich benötigte Breite; sinnlose Extraargumente einer
nichtvariadischen Gruppe lösen sie nicht aus. Originalargumente sind separat begrenzt.

Der effektive Iterator prüft und belastet alle virtuellen Zeilen im Voraus. Nach
seiner erfolgreichen Rückgabe sind next und unveränderliche Lesezugriffe keine
neuen abbrechbaren Hostoperationen. Wer Typen jeder Position untersucht, muss die
eigene Arbeit ebenfalls begrenzen; vorab bezahlte Zeilen sind keine unbegrenzte
Freigabe für weitere Binding-/Konvertierungsarbeit.

webidl-check erhält den ausdrücklichen Modus --overloads. Er baut den Katalog,
prüft Promise-/Nullargumentregeln und meldet die Originalzahlen; die normale
Teildefinitionsprüfung bleibt ohne diese Zusatzstufe. --exposure kann kombiniert
werden, -- schützt weiterhin Dateinamen. Das geteilte CLI-Budget beträgt regulär
45 Millionen Schritte, mit einer Zusatzstufe 55 Millionen und mit beiden 65 Millionen.
Hilfe und Ausgabe benennen die fehlende Typauflösung/JS-Konvertierung.

Beispiel:

```sh
cargo run --locked -p webidl-check -- --overloads api.idl
cargo run --locked -p webidl-check -- --exposure --overloads globals.idl api.idl
```

## 7. Unabhängige Tests, Fuzz-Orakel und synthetische Seeds ergänzen

29 neue Bibliothekstests prüfen die normative Vier-Signatur-Folge, Typ-/Marker-
Erhaltung, optionale Präfixe, required-Enden, Variadic, function.length,
überschüssige Argumente, statische Trennung, Konstruktoren, Factories, Callbacks,
Namespaces, Spezialoperationen, Includes, Vererbung, Defaults und Originalpositionen.
Sie prüfen außerdem alle sieben Grenzen, exakte und um eins zu kleine Budgets,
Abbruch einschließlich Abbruch im Filter, usize-Überlauf, stabilen Iterator und
den Mixin-Stressfall. Zwei CLI-Tests ergänzen Optionen und zwei positionierte Fehler.

Das WebIDL-Fuzz-Ziel erhält vier unabhängige Modelltests. Das Orakel baut kleine
Typ-/Optionalitätslisten vollständig auf und führt den gelesenen Algorithmus mit
Kopien aus. Die Produktion arbeitet dagegen mit kompakten IDs/Breiten. Verglichen
werden Reihenfolge, Callable-Identität, Typklassen, Marker, function.length,
Kandidatenzahl, wirksame Argumentzahl und Entscheidungszustand. Systematische Fälle
kombinieren vier Breiten, 16 Marker-/Variadic-Konfigurationen, acht Argumentzahlen
sowie alle acht Sichtbarkeitsmengen dreier Callables. Separate Tabellen prüfen
Promise-Rückgaben, Nullargumentkonflikte und gemeinsam verwendete Mixin-Gruppen.

Erfolgreich typisierte rohe Fuzz-Eingaben erreichen den Katalog mit der verbleibenden
75.000-Schritt-Quote. Neue Kataloggrenzen dort: 1.024 Definitionen/Gruppen/Callables/
Includes, 2.048 Originalargumente, 8.192 Abfrageeinträge, Breite 64. Modellfälle
verwenden insgesamt 200.000 Schritte, höchstens 8 KiB Quellen, 8.192 Syntaxknoten,
1.024 Typen und 2.048 Kanten. Fehlermeldungen müssen gültige Originalspannen tragen;
Hosterschöpfung muss mit dem Budgetstatus übereinstimmen.

fuzz/seed_webidl_overloads.py erzeugt 20 neue eigene synthetische Seeds. Zweimalige
Erzeugung und Erzeugung in einem frischen Verzeichnis werden bytegenau verglichen;
alle vorhandenen 522 Seeds bleiben unverändert. Insgesamt liegen dann 542 Seeds vor,
davon 236 für WebIDL. Es werden keine fremden Webinhalte oder Fund-Reproducer
veröffentlicht. SECURITY.md gilt unverändert: rohe Fuzz-Logs, mutierte Korpora und
Artifacts bleiben privat. Veröffentlichte Laufdaten enthalten nur erlaubte Zähler.

## 8. Lokale Prüfung und Windows-Zeilenenden nachweisen

| Prüfung | Lokales Ergebnis |
| --- | --- |
| Workspace außerhalb mb-js | 1092 Tests bestanden |
| Darin WebIDL / CLI | 404 / 24 Tests bestanden |
| Neu gegenüber Basis | 29 Bibliotheks-, 2 CLI-Tests; 4 unabhängige Fuzz-Modelltests |
| Fuzz-Library / WebIDL-Modelltests | 159 / 60 Tests bestanden |
| Python-Fuzz-Läufer | 7 Tests bestanden |
| Linux-Clippy, Windows-Cross-Clippy, Fuzz-Clippy | jeweils mit -D warnings bestanden |
| Beide Formatprüfungen | bestanden |
| Generatoren / Abhängigkeitswächter | alle 6 Tabellen aktuell; keine externe Abhängigkeit |
| M1-Referenzen / Fenster-Selbsttest | 398/398 ohne einfarbige Flächen; alle 10 Messpunkte stimmen |
| ASAN/libFuzzer-Build | alle 27 Ziele gebaut; __asan_init im WebIDL-Binary geprüft |
| Tatsächliche CLI-Aufrufe | fünf Fälle mit Erfolg, Zusatzmodi und beiden positionierten Fehlern bestanden; Hilfe geprüft |
| WebIDL, 30 s, Seed 1 | 1032 Ausführungen, 426 MiB Spitzen-RSS |
| WebIDL, 30 s, Seed 2 | 1107 Ausführungen, 431 MiB Spitzen-RSS |

Zusammen 2139 Ausführungen ohne Fund in diesen beiden begrenzten Läufen.
Die tatsächlichen CLI-Fehler mit Originalquellen lauten
`api.idl:1:30: PromiseReturn` und `api.idl:1:32: ZeroArityAmbiguity`, jeweils Exitcode 1.

Im Entwicklungsdurchlauf wurde ein Fehler im neuen Fuzz-Orakel korrigiert:
Mixin-Namen benötigen die getrennte find_mixin-Suche. Danach wurden alle
159 Fuzz-Library-Tests und der abschließende ASAN-Build erneut erfolgreich ausgeführt.

Der endgültige Commit wurde mit core.autocrlf=true und core.eol=crlf frisch
ausgecheckt. Alle fünf neuen Rust-Dateien enthalten dort CRLF; alle sechs
generierten Tabellen bleiben gemäß .gitattributes LF. Tabellencheck, beide
Formatprüfungen und alle 428 WebIDL-/CLI-Tests bestanden.

Vollständige lokale mb-js-/Test262-Läufe und native Windows-/macOS-Ausführung werden
nicht behauptet. Die vollständige Plattform-CI bleibt abzuwarten. Windows-Cross-
Clippy kompiliert die Zielkonfiguration, führt aber keine Windows-Tests aus. Zwei
kurze Fuzz-Läufe beweisen keine Fehlerfreiheit und ersetzen keine längeren Läufe.
Lokale IPC-/Socket-Tests sowie ASAN-Prozessprüfung laufen über den vorgesehenen
Freigabeweg außerhalb der engen Sandbox; keine Tests oder Sanitizer werden abgeschaltet.

## 9. Übergabe und nächste Voraussetzung für M2

Der neue Katalog ist eine geprüfte strukturelle Grundlage. Vor Freigabe eines
Binding-Generators fehlen mindestens:

1. Unterscheidungsindex jeder nichtleeren Overload-Gruppe und die davon abhängigen
   Regeln für gleiche Typen/Optionalität vor diesem Index; keine Gleichsetzung mit
   dem schon vorhandenen Union-Test.
2. Weitere Overload-Verbote wie bigint zusammen mit numerischen Typen an derselben
   Argumentposition und die vollständige Prüfung der effektiven Mengen.
3. JavaScript-Wertauswahl gemäß Overload-Algorithmus, Konvertierungen, undefined/
   null, Defaults, Sequenzen/Iteratoren, Rückgaben und Ausnahmen.
4. Kontext-/Exposure-Freigabe, Prototypen, Property-Deskriptoren, Host-/GC-Wurzeln
   und reproduzierbare Codeerzeugung für einen benannten ersten DOM-Umfang.
5. Skripte und testharness.js im Dokument sowie tägliche DOM-WPT-Messung gemäß
   M2-Kriterien; anschließend die M3-/M4-/M5-Aufgaben im Arbeitsweg.

Ein UniqueByArity ist keine Generator- oder Aufruferlaubnis. Die 85-Prozent-Grenze
für JavaScript allein schließt M2 weiterhin nicht ab. Dieses Paket greift nicht in
Claudes laufende Temporal-Arbeit ein und erklärt keinen Meilenstein für fertig.

## Anschluss A2.1: strukturelle Overload-Typregeln

Die [Overload-Typstufe](m2-webidl-overload-typen.md) prüft jetzt den kleinsten
gemeinsamen Unterscheidungsindex, exakte Typ-/Optionalitätspräfixe und bigint/numeric.
--overload-types aktiviert diese zusätzliche Stufe. Konkrete JS-Wertauswahl,
Konvertierungen und Runtime-Freigaben bleiben Folgearbeit.
