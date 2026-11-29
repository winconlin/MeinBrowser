# M2-Arbeitsprotokoll: Kontextbedingungen und Unscopable

Dieses Paket folgt auf [PutForwards](m2-webidl-forwards.md). Die Typstufe prüft
jetzt Deklarationsregeln von SecureContext, CrossOriginIsolated und Unscopable.
Es werden noch keine APIs pro Realm ein-/ausgeblendet, keine COOP-/COEP-Header
verarbeitet und keine Symbol.unscopables-Eigenschaften für DOM-Bindings erzeugt.

## 1. Merge, Anleitungen und parallele Arbeit abgleichen

Basis ist `bbe5226b03bcfb89735582d970ade35efa7683df`, der bestätigte Merge
von PR #160. Zu Arbeitsbeginn waren keine PRs offen; der sichtbare Claude-Branch
enthielt weiterhin den bereits gemergten JS-Stand. Unveröffentlichte M2/16-Arbeit
ist nicht sichtbar. Das Paket bleibt daher ein eigener WebIDL-PR; Main und
Dateien offener PRs werden vor Veröffentlichung erneut geprüft.

Gelesen wurden README-Bauanleitung, SECURITY.md, die M2-Roadmap und die bisherigen
WebIDL-Protokolle. Keine zusätzliche AGENTS.md, CLAUDE.md oder CONTRIBUTING.md
war im geprüften Quellbaum vorhanden. Die Cloud-Umgebung wurde bis bereit
abgewartet; aktueller Umgebungsstatus und tatsächlicher GitHub-Zugriff wurden
geprüft. Der normale Client erreichte den Proxy nicht; derselbe Zugriff nutzt
den vorgesehenen Tool-Freigabeweg mit unveränderter Proxy-/TLS-Konfiguration.

Umsetzung und Tests erfolgen in einem sauberen Archivexport. Die ältere
veränderte Original-Arbeitskopie und ihr echter Index bleiben erhalten; der
Commit verwendet einen separaten temporären Index. JS-/Unicode-/RegExp-Code,
andere Fuzz-Ziele, gemeinsame Architektur-/Fuzzing-Dokumentation, Workflows,
Rohdaten und Datengeneratoren bleiben unverändert.

## 2. Normative Regeln und Reichweite lesen

Grundlage ist der tatsächlich gelesene WHATWG-WebIDL-Quellstand
[`296213a1d9c8293850295c6e77d3b13dce8681a9`](https://github.com/whatwg/webidl/blob/296213a1d9c8293850295c6e77d3b13dce8681a9/index.bs),
insbesondere [SecureContext](https://webidl.spec.whatwg.org/#SecureContext),
[CrossOriginIsolated](https://webidl.spec.whatwg.org/#CrossOriginIsolated),
[Unscopable](https://webidl.spec.whatwg.org/#Unscopable) und der Algorithmus
[conditionally exposed](https://webidl.spec.whatwg.org/#dfn-conditionally-exposed).

| Marker | Deklarationsbedingungen |
| --- | --- |
| SecureContext | argumentlos; nur auf den gelisteten Definitions-/Memberarten; nicht doppelt auf Member und umgebender Definition; nicht explizit unter einer COI-Bedingung |
| CrossOriginIsolated | argumentlos; dieselben Definitions-/Memberarten; nicht doppelt auf Member und umgebender Definition |
| Beide Bedingungen | auf allen expliziten Operation-Overloads einheitlich; Kindinterface muss die Marker seines Elterninterfaces selbst tragen |
| Unscopable | argumentlos; nur reguläres Attribut oder reguläre Operation; keine statischen Member oder Namespace-Attribute |

Die beiden Bedingungen sind auf gewöhnlichen Interfaces, Mixins, Callback-
Interfaces und Namespaces samt zulässigen Partials erlaubt. Membermarker sind
auf Interface-, Mixin- und Namespace-Membern erlaubt. Callback-Interface-
Member sind im gelesenen Abschnitt keine zusätzlich freigegebene Memberart;
ihr Definitionskopf kann die Bedingungen dagegen tragen. Dictionary, Enum,
Typedef, Callback-Funktion, Argumente, Typannotationen und Includes sind keine
passenden Anbringungsorte.

Unscopable folgt der Definition regular operation: Eine benannte Spezialoperation
ist zugleich regulär, ein anonymer Getter nicht. Der Text verbietet Namespace-
Attribute ausdrücklich, Namespace-Operationen dagegen nicht. Callback-Interface-
Operationen sind reguläre Operationen und erhalten hier kein zusätzliches Verbot.
Unscopable verlangt keine einheitliche Markierung aller Overloads.

Ein bloßes Flag mit Kommentar oder identische Wiederholungen sind gültig;
`=Window`, `()` oder Listenargumente sind keine erlaubte Form dieser drei Marker.
Andere Attributnamen und ihre Inhalte bleiben opaque und ungeprüft, keine
Freigabe zur Binding-Codegenerierung.

## 3. Echte Attributlisten und Definitionsfragmente zuordnen

`types/context/syntax.rs` liest die bereits im Lowering vorgemerkten nichtleeren
ExtendedAttributeList-Produktionen. Ein iterativer Tokenbesuch erkennt die drei
exakten Namen und die argumentlose Form. `Custom=(SecureContext)` erzeugt keinen
Marker. Eine zweite Suche über den kompletten Syntaxbaum entfällt.

Eine temporäre Map hält eine Dreibitmaske und eine echte Quellposition je
relevanter Liste. Zunächst werden Definitions-/Fragmentlisten zugeordnet,
anschließend eigene Memberlisten. Reste an Argumenten, Typen oder Includes
ergeben eine Placement-Diagnose. Fragment-IDs halten die Herkunft fest;
es werden keine synthetischen Member an Hosts angelegt.

Die Primärdefinition wird über `partial == false` gefunden, nicht über die
Position im Fragmentvektor. Partials dürfen im Quelltext vor ihrer Grunddefinition
stehen. Ein Marker am Partial gilt für dessen Member, markiert aber nicht die
Grunddefinition oder alle anderen Partials um.

## 4. Bedingungen getrennt von direkten Annotationen auswerten

Für einen Member werden die Bedingungen seiner Grunddefinition und seines
konkreten Fragments kombiniert. Pro Marker entspricht dies dem Standardalgorithmus:
eine direkte Annotation gilt; sonst folgt der Member seinem Fragment und das
Partial gegebenenfalls der Grunddefinition. Eine wiederholte Headerannotation
am Partial wird nicht mit einer zusätzlich markierten Memberdeklaration verwechselt.

Nur explizite Memberannotation wird auf das Doppelverbot geprüft. Ein Member
mit eigenem SecureContext unter einer COI-Bedingung ist unzulässig. Umgekehrt
darf ein COI-Member eine sichere Definition weiter einschränken: Der Member
selbst trägt dort kein redundantes SecureContext. Interface-Vererbung prüft die
Primärdefinitionen direkt: Ein Marker nur an einem Partial des Kindes ersetzt
den fehlenden Marker des Kindinterfaces nicht. Jeder Elternschritt wird einmal
geprüft; eine wiederholte Vorfahrensuche ist nicht nötig.

Bei Operationen wird die explizite Secure-/COI-Maske pro Definition, normalisiertem
Namen und static/regular-Gruppe verglichen. Unterschiedliche statische und
reguläre Gruppen sind unabhängig. Namespace-Overloads über Partials werden
zusammen betrachtet. Reine Fragmentbedingungen werden nicht als explizite
Membermarker umgeschrieben. Effektive Overload-Sets, Argumentauswahl und die
spätere Auswahl exponierter Overloads sind weiter eigene Binding-Aufgaben.

## 5. Mixin-Hosts, Diagnosen und Ressourcen prüfen

Ein Mixin-Member mit eigenem SecureContext ist laut conditionally-exposed-
Algorithmus auch im Kontext seines Hosts zu betrachten. Ein direkt COI-markierter
Host erzeugt deshalb einen Konflikt an dieser Memberannotation. Dafür speichert
der Prüfer je Mixin nur die erste solche Annotation und besucht Includes einmal;
alle Mixin-Member werden nicht je Host kopiert oder erneut durchlaufen.

Ein SecureContext-Marker am Mixin-Kopf bleibt dagegen eine Vorlage für verschiedene
Hosts. Er wird nicht zu einer eigenen SecureContext-Annotation jedes einzelnen
Members umgedeutet. Ein sicherer Host erzeugt bei einem bereits sicheren Mixin-
Member auch kein zusätzlich erfundenes Member/Host-Doppelverbot: Der gelesene
Text nennt dort Member und dessen Mixin/Partial-Mixin. Diese Grenzfälle sind
explizit getestet und als Reviewpunkte für Claude festgehalten.

| Diagnose | Bedeutung / Quellposition |
| --- | --- |
| ContextAttributeForm | erkannter Name mit unzulässigen Argumenten; Annotation |
| ContextAttributePlacement | falsche Definitions-/Member-/Typ-/Argumentposition; Annotation |
| ContextAttributeConflict | eigenes SecureContext unter COI-Bedingung; ursprüngliche Annotation |
| ContextAttributeRedundant | Marker auf Member und umgebender Definition/Fragment; Memberannotation |
| ContextAttributeInheritance | fehlender Marker am Kindinterface; Kinddefinition |
| ContextAttributeOverload | unterschiedliche explizite Bedingungen einer Operationsgruppe; aktueller Operationsname |

Vorherige Typ-/Wert-/Member-/PutForwards-Diagnosen behalten Vorrang. Innerhalb
dieser Stufe folgen auf Form und Headerplatzierung Konflikte und Vererbung,
danach Memberkontext, Konflikte/Redundanz, explizite Overloads und Hostabgleich.
Auch bei spätem Fehler oder Hostabbruch wird kein Types-Teilergebnis zurückgegeben.

Listen-, Token-, Fragment-, Definitions-, Member-, Operationsnamen- und Include-
Besuche belasten das bestehende gemeinsame Restbudget. Vorhandene Syntaxknoten-/
Datensatzgrenzen begrenzen Maps und Gruppentabellen; es gibt keine neuen Limits-
Felder, Fremd-Crates, Rekursion oder Alias-/Vorfahren-/Host×Member-Expansionen.
Ohne erkannte Namen endet die Stufe vor Anlage der Kontext-/Overloadmetadaten.
Das öffentliche Types-Modell exportiert noch keinen vollständigen Exposure-Plan.

## 6. Regressionen, Modelle und Seeds ergänzen

24 neue WebIDL-Tests decken Kopf-/Memberarten, Partials vor der Grunddefinition,
Doppelmarker, Konflikte, Vererbung, Overloads, statische Gruppen, Mixins/Hosts,
Unscopable-Grenzen, Formen und Dateipositionen ab. Ein neuer CLI-Test prüft drei
vollständige Positionsdiagnosen. Exakte Budgetkosten, ein Schritt darunter und
externes Cancel bleiben Hostbedingungen.

Zwei Stresstests auf 1 MiB Stack prüfen 1.000 annotierte Mixin-Member mit 2.000
Hosts sowie 5.000 explizit markierte Elternschritte, jeweils unter 1.500.000
Typschritten. Kein alter Test oder bestehendes Budget wurde abgeschwächt.

Vier unabhängige Fuzz-Orakeltests ergänzen das vorhandene WebIDL-Ziel: 16 Eltern-/
Kindpaare, 64 Grund-/Partial-/Memberkombinationen, 18 Overload-/Static-Kombinationen
sowie 16 Anbringungs-/Formfälle und 64 gemischte Bytefolgen. Tabellen werden vor
dem Rendern der Quellen gewählt; sie lesen keine Marker aus dem geprüften
Types-Ergebnis. Je Modell teilen Parser, Index, Member und Typen 120.000 Schritte.
Grenzen: 2 Quellen, 8 KiB Text, 8.192 Syntaxknoten, 1.024 Datensätze, 4.096
Memberbesuche, 1.024 Typknoten, 2.048 Kanten, 16 Dictionary-Knoten, 512 Dictionary-
Kanten, 8.192 Unionbesuche, 32 Interfaces und je 4.096 Vergleichs-/Forward-Einträge.

Zwölf eigene synthetische Seeds entstehen mit `python3 fuzz/seed_webidl_context.py`.
Zwei Läufe und ein leerer Zielordner liefern dieselben Bytes. Alle 413 bisherigen
Seeds bleiben bytegleich; danach gibt es 425 insgesamt, davon 150 WebIDL.
Gemeinsame Fuzz-Zielliste und Läufer bleiben unverändert. Rohlogs, mutierte Korpora
und mögliche Sicherheitsfunde bleiben nach [SECURITY.md](../SECURITY.md) und
[fuzzing.md](fuzzing.md) privat.

## 7. Lokale Prüfungen ausführen

```sh
cargo run --locked -p testdata
cargo run --locked -p datagen -- --check
cargo run --locked -p deps-guard
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace --exclude mb-js
cargo clippy --locked --workspace --all-targets --target x86_64-pc-windows-gnu -- -D warnings
cargo fmt --manifest-path fuzz/Cargo.toml --all --check
cargo test --locked --manifest-path fuzz/Cargo.toml --lib
cargo clippy --locked --manifest-path fuzz/Cargo.toml --lib --bins -- -D warnings
python3 -m unittest discover -s fuzz -p 'test_*.py'
cargo run --locked --release -p testrunner
xvfb-run -a cargo run --locked -p meinbrowser -- --selbsttest
CARGO_NET_OFFLINE=true cargo +nightly-2026-10-27 fuzz build
python3 fuzz/run.py webidl --seconds 30 --seed 1
python3 fuzz/run.py webidl --seconds 30 --seed 2
```

| Prüfung | Lokales Ergebnis |
| --- | --- |
| Workspace außerhalb mb-js | 910 Tests bestanden |
| Darin WebIDL / CLI | 269 / 15 Tests bestanden |
| Neu gegenüber Basis | 24 WebIDL-Tests und 1 CLI-Test mit 3 Diagnosen |
| Fuzz-Library | 133 Tests bestanden, darunter 4 neue Modelltests |
| WebIDL-Fuzz-Modelltests | 40 bestanden |
| Python-Fuzz-Läufer | 7 bestanden |
| Linux-Clippy, Windows-Cross-Clippy, Fuzz-Clippy | jeweils mit -D warnings bestanden |
| Beide Formatprüfungen | bestanden |
| Generatoren / Abhängigkeitswächter | alle 6 Tabellen aktuell, keine neue externe Abhängigkeit |
| M1-Referenzen / Fenster-Selbsttest | 398/398, keine einfarbigen Flächen; alle 10 Messpunkte stimmen |
| ASAN/libFuzzer-Build | alle 25 Ziele gebaut; __asan_init im WebIDL-Binary geprüft |
| WebIDL, 30 s, Seed 1 | 1.736 Ausführungen, 299 MiB Spitzen-RSS |
| WebIDL, 30 s, Seed 2 | 1.896 Ausführungen, 426 MiB Spitzen-RSS |

Zusammen 3.632 Ausführungen ohne Fund in diesen beiden begrenzten Läufen,
ohne Zusage allgemeiner Fehlerfreiheit. Der tatsächliche CLI-Lauf mit den
oben genannten Dateien endet mit Exitcode 1 und der erwarteten Diagnose
`api.idl:1:24: ContextAttributeConflict`.

Offline-Workspace-/Fensterprüfungen nutzen den vorgesehenen Tool-Freigabeweg für
lokale Unix-Sockets außerhalb der Cloud-Sandbox-Sperre. Dasselbe gilt für ASAN
und die abschließende LeakSanitizer-Prozessinspektion. Keine Tests, Sanitizer oder
Kernel-Schutzfunktionen werden abgeschaltet. Vollständige native Plattform- und
JavaScript-/Test262-Prüfungen bleiben GitHub-CI; ein lokal bestandener JS-
Gesamtlauf wird nicht behauptet. Cross-Clippy und CRLF unter Linux ersetzen keinen
nativen Windows-Test.

## 8. Commit und Veröffentlichung kontrollieren

Der endgültige Commit wurde mit `core.autocrlf=true` und `core.eol=crlf`
frisch ausgecheckt. Neue Rust-Dateien enthalten dort CRLF; alle sechs generierten
Tabellen bleiben gemäß .gitattributes LF. Tabellencheck, beide Formatprüfungen
und alle 284 WebIDL-/CLI-Tests bestanden.

Geprüfter Export und Git-Blobs müssen für jede geänderte Datei bytegleich sein.
Vor Upload werden Main und offene PR-Dateien erneut auf Paralleländerungen
geprüft. Remote-Branch und PR-Head müssen dem getesteten Commit entsprechen.
Original-Arbeitskopie und echter Index bleiben erhalten; der Commit verwendet
einen separaten temporären Index. Private Fuzz-Daten werden nicht aufgenommen.

Branch: `codex/m2-webidl-context-attributes`. Laufende GitHub-Prüfungen werden als
laufend angegeben. Vor Abschluss der Remote-CI wird kein Merge behauptet.

## 9. Übergabe und weitere M2-Arbeit

Claude kann besonders explizite Marker gegenüber effektiven Bedingungen,
Primärdefinition versus Partial, statische Overloadgruppen, Callback-Interface-
Kopf versus Member sowie die beiden unterschiedlichen Mixin-Fälle prüfen.
Unveröffentlichte M2/16-Änderungen sind vor einer Integration abzugleichen.

Diese Deklarationsprüfung entscheidet nicht, ob ein Realm wirklich sicher oder
cross-origin isolated ist. Eine echte Exposure-Auswertung benötigt Exposed/Global-
Namen und Mengen, relevante Settings Objects, Header-/Realm-Sicherheitszustand
und Binding-Codegenerierung. Unscopable benötigt später die korrekten
Symbol.unscopables-Eigenschaften der Webplattform. Unbekannte Attribute bleiben
ungeprüft und dürfen keine Generatorfreigabe erteilen.

[Global-Deklarationen und Namen](m2-webidl-global.md) sind inzwischen ergänzt.
Der zusätzliche [Exposed-Modus](m2-webidl-exposure.md) ist ebenfalls ergänzt.
Weitere WebIDL-Aufgaben sind übrige Legacy-Attribute,
vollständige Attribut-Metadaten und effektive Overload-Sets. Danach folgen
Argumentauswahl, Konvertierung, Ausnahmen, Prototypen und GC-/Host-Anbindung.
DOM-Bindings, Ereignisschleife, Skripte im Dokument und WPT/testharness.js dort
bleiben weitere M2-Aufgaben; M2 wird durch dieses Paket nicht abgeschlossen.

Aktueller Anschluss: [sieben Legacy-Prüfungen und Originalmetadaten](m2-webidl-legacy.md)
sind inzwischen ergänzt; der [Arbeitsweg zu M5](weg-zu-m5.md) ordnet die weiteren
Abnahmekriterien ein. Historische Prüfergebnisse dieses Protokolls bleiben unverändert.
