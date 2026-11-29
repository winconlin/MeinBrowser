# M2-Arbeitsprotokoll: Global-Deklarationen und explizite globale Namen

Dieses Paket folgt auf [Kontextbedingungen und Unscopable](m2-webidl-context.md).
Die WebIDL-Typstufe prüft jetzt Global-Deklarationen und hält die ausdrücklich
angegebenen globalen Namen als Grundlage für die spätere Exposed-Auswertung fest.
Sie erzeugt keine globalen JavaScript-Objekte und gibt keine Bindings frei.

## 1. Merges, Anleitungen und parallele Arbeit prüfen

Basis ist `71d68b9b74db366ef0e013f237c94ce7a63bde0e`. Die Merges von PR #161
(Claudes Temporal-Arbeit) und #162 (WebIDL-Kontextattribute) wurden über GitHub
und den geholten Main-Stand geprüft. Zu Beginn war nur PR #163 mit der README-
Aktualisierung zu Temporal offen. Main und Dateien offener PRs werden vor dem
Upload erneut abgeglichen. Unveröffentlichte Arbeit ist nicht sichtbar.

Gelesen wurden README-Bauanleitung, SECURITY.md, M2-Roadmap und die bisherigen
WebIDL-Protokolle. Im Quellbaum gab es keine zusätzliche AGENTS.md, CLAUDE.md
oder CONTRIBUTING.md. Die Cloud-Umgebung war bereit; ihr Status wurde geprüft.
GitHub-Zugriffe nutzen bei nicht erreichbarem Client-Proxy den vorgesehenen
Tool-Freigabeweg mit unveränderter Proxy- und TLS-Konfiguration.

Das Paket entsteht in einem sauberen Archivexport. Die ältere veränderte
Arbeitskopie und ihr echter Git-Index bleiben erhalten. Für den Commit wird ein
getrennter temporärer Index verwendet. JS, Temporal, Unicode, RegExp, README,
gemeinsame Architektur-/Fuzzing-Dokumentation, Workflows und Datengeneratoren
werden nicht geändert. Neue öffentliche Seeds sind eigene synthetische
Konformitätsfälle. Rohlogs, mutierte Korpora und mögliche Sicherheitsfunde bleiben
nach [SECURITY.md](../SECURITY.md) privat.

## 2. Standardregeln und Grenzen festlegen

Grundlage ist der tatsächlich gelesene WHATWG-WebIDL-Quellstand
[`296213a1d9c8293850295c6e77d3b13dce8681a9`](https://github.com/whatwg/webidl/blob/296213a1d9c8293850295c6e77d3b13dce8681a9/index.bs),
insbesondere [Global](https://webidl.spec.whatwg.org/#Global),
[Members](https://webidl.spec.whatwg.org/#idl-members), Interface-Vererbung und
die Formen von Extended Attributes. Der Anschlussabschnitt
[Exposed](https://webidl.spec.whatwg.org/#Exposed) wurde ebenfalls gelesen.

| Bedingung | Umsetzung |
| --- | --- |
| Global nimmt einen Identifier oder eine nichtleere Identifierliste | exakte Tokenform, keine Wildcard, Strings, Aufrufe oder leere Liste |
| Global gehört auf ein gewöhnliches Interface | Primärdefinition oder Partial; andere Definitions-/Member-/Typ-/Argumentpositionen werden abgelehnt |
| Global am Partial | genau dieses Fragment muss den benannten Property-Getter deklarieren |
| Verbotene eigene Member | Konstruktor, benannter Setter, indizierter Getter und indizierter Setter |
| LegacyOverrideBuiltIns | darf weder am globalen Interface noch an einem seiner Vorfahren stehen |
| Vererbung | ein globales Interface darf selbst kein Elterninterface eines anderen Interfaces sein |
| Eindeutige Member | keine gleichen Namen, auch bei Overloads oder static/regular; Mixins zählen dazu |
| Stringifier/Collections | vorhandene Spezial-/Collection-Prüfungen behalten ihre bisherigen Eindeutigkeitsregeln und Diagnosepriorität |

Ein gemeinsamer Name wie Worker darf mehrere unterschiedliche globale Interfaces
bezeichnen. Es gibt keine fest eingebaute Window-/Worker-Liste und keinen aus dem
Interface-Namen automatisch abgeleiteten globalen Namen.

Die Members-Definition zählt eingeschlossene Mixin-Member als Member des Hosts,
geerbte Member ausdrücklich nicht. Deshalb darf ein globales Kind die Methode
seines nicht globalen Elterninterfaces überschreiben; ein geerbter Konstruktor
wird nicht zum eigenen Konstruktor des Kindes. Das LegacyOverrideBuiltIns-Verbot
umfasst dagegen ausdrücklich auch Vorfahren.

Der gelesene Global-Abschnitt verlangt im Gegensatz zu Exposed keine eindeutigen
Namen innerhalb seiner Identifierliste. Wiederholungen werden idempotent
zusammengefasst. Mehrere Global-Annotationen auf demselben Interface, auch über
zulässige Partials, tragen ihre expliziten Namen zur Vereinigungsmenge bei. Dafür
wird kein zusätzliches, im Text nicht formuliertes Konfliktverbot erfunden. Diese
mehrfachen Annotationen sind ein besonderer Reviewpunkt für Claude.

Die Regel, dass pro Realm höchstens ein Objekt dieses Interfaces vorkommen darf,
lässt sich aus Deklarationen allein nicht beweisen. Sie bleibt eine spätere Host-/
Binding-Invariante. Realm-Erzeugung, named properties objects, Prototypen,
Property-Platzierung und Sichtbarkeit von APIs sind ebenfalls nicht umgesetzt.

## 3. Echte Attributlisten lesen und Fragmente verbinden

`types/global/syntax.rs` besucht die bereits im Lowering vorgemerkten echten
ExtendedAttributeList-Produktionen. Ein iterativer Tokenbesuch erkennt Global
nur als ersten Attributnamen; Custom=(Global) oder Other=Global sind opaque.
Kommentare erzeugen keine zusätzlichen Token. Formfehler nennen die Annotation.

Temporäre Einträge halten je Liste eine Menge geliehener Namen und deren
Quellposition. Interface-Header werden über source und attributes-Node verbunden.
Fragment-IDs halten Partials auseinander, unabhängig von ihrer Reihenfolge vor
oder nach der Primärdefinition. Nicht zugeordnete Global-Listen ergeben einen
Placement-Fehler, auch an Includes, Argumenten oder Typannotationen.

LegacyOverrideBuiltIns wird hier nur als exakter Attributname an Interface-Köpfen
erfasst, weil Global seine Anwesenheit verbietet. Seine vollständigen Formen,
Anbringungsregeln und Laufzeitwirkungen werden damit nicht validiert. Ein fremdes
Attribut, dessen Argument LegacyOverrideBuiltIns enthält, setzt kein solches Flag.

## 4. Namen als unabhängige Metadaten bereitstellen

Nach erfolgreicher Prüfung hält Types eine geordnete Map eigener Strings auf
sortierte, deduplizierte DefinitionIds des zugehörigen Index. `globals()` liefert
Namen und Interface-Slices, `global_interfaces(name)` das passende Slice oder
None. Mehrere Namen dürfen dasselbe Interface und ein Name mehrere Interfaces
bezeichnen. Die Tokens bleiben literal und groß-/kleinschreibungssensitiv;
_Worker, Worker und worker werden nicht stillschweigend gleichgesetzt.

Alle Maps entstehen unter dem gemeinsamen Restbudget. Ohne Global endet die
Stufe vor Aufbau der Interface-/Mixin-/Registry-Metadaten. Erst nach den Prüfungen
werden Namen in die eigene Ergebnis-Map kopiert. Bei jedem Fehler oder Hostabbruch
wird wie bisher kein teilweise geprüftes Types-Ergebnis zurückgegeben.

Das ist kein Exposure-Plan: Exposed und unbekannte Attribute bleiben in diesem
Paket ungeprüft. Insbesondere wird die allgemeine Exposed-Pflicht für Interfaces,
Callback-Interfaces mit Konstanten und Namespaces noch nicht durchgesetzt. Dafür müssen künftig
ein vollständiger Eingabemodus, globale Namensauflösung und Mengenregeln gemeinsam
eingeführt werden; bestehende kleine Parser-/Typfixtures behaupten keine
vollständige Webplattform-Deklaration zu sein.

## 5. Member, Vererbung und Ressourcen begrenzen

Die Typstufe läuft nach den bisherigen Kontextprüfungen. Zuerst folgen Formen
und Headerzuordnung, dann das Elternverbot, LegacyOverrideBuiltIns-Vorfahren,
eigene Member, Partial-Getter und eingeschlossene Mixins. Frühere Member-/Typ-/
Wert-/Stringifier-/Collection-Diagnosen behalten Vorrang.

Die bereits abgeschlossene Spezialprüfung lässt als Getter-Schlüssel nur
DOMString oder unsigned long nach Alias-/Annotationsauflösung zu. Global kann
daher anhand der kanonischen Kategorie benannte und indizierte Getter unterscheiden,
ohne erneut alle Aliasformen aufzuklappen. Setter sind in beiden Formen verboten.

LegacyOverrideBuiltIns wird iterativ entlang der Elternkanten zusammengefasst.
Gemeinsame Vorfahren werden einmal gespeichert, nicht für jedes globale Blatt
nochmals besucht. Ein direkter Elterncheck reicht für das Verbot, von einem
globalen Interface abzuleiten. Rekursive Rust-Aufrufe entstehen nicht.

Nur von globalen Hosts eingeschlossene Mixins erhalten einmal eine Namenmenge und
gegebenenfalls die erste eigene Namenskollision. Diese wird je Include mit einem
konstanten Zugriff geprüft. Die Memberstufe verbietet bereits reguläre und
sonstige Namenskollisionen über Fragmentgrenzen. Der zusätzlich erlaubte Fall
static am Host versus regulär im Mixin wird hier durch gezielte Namensanfragen
abgedeckt. Dafür werden eigene static-Namen pro Include geprüft; diese Anfragen
belasten ausdrücklich das gemeinsame Budget. Mixin-Member werden nicht pro Host
kopiert oder vollständig erneut durchlaufen.

Listen-, Token-, Namensbyte-, Fragment-, Definitions-, Member-, Include-,
Vorfahren- und Registry-Besuche verbrauchen das bestehende Restbudget. Syntaxknoten-
und Member-Datensatzgrenzen begrenzen gespeicherte Namen und Referenzen. Es gibt
keine neuen Fremd-Crates oder Limits-Felder. Logische Budgets sind keine exakte
Prozess-RAM-/Wandzeitmessung; einzelne Allokationen bleiben ohne inneren Abbruchpunkt.

| Diagnose | Position |
| --- | --- |
| GlobalForm | erkannte Annotation mit unzulässigen Argumenten |
| GlobalPlacement | Global an einer ungeeigneten Liste |
| GlobalPartialGetter | Global-Annotation am Partial ohne eigenen benannten Getter |
| GlobalMember | verbotene eigene Memberdeklaration |
| GlobalInheritance | Kinddefinition eines globalen Interfaces |
| GlobalLegacyOverride | Global-Annotation bei LegacyOverrideBuiltIns auf sich oder einem Vorfahren |
| GlobalDuplicateMember | zweiter eigener Name, ursprünglicher Mixin-Name oder kollidierender static-Name am Host |

## 6. Regressionen, unabhängige Modelle und Seeds ergänzen

24 neue WebIDL-Tests prüfen Registry, geteilte und literale Namen, Formen,
Positionen, Partials, Getter-Aliasse, Konstruktoren und Spezialoperationen,
Vorfahren, Overloads und Mixins. Ein neuer CLI-Test prüft drei vollständige
Positionsdiagnosen über zwei Quellen. Der erste lokale Testlauf zeigte einen
ungeeigneten Testfall: Konstruktoren sind schon grammatisch in Partials verboten.
Er wurde durch einen gültig parsebaren Fall ersetzt, in dem die Primärdefinition
den Konstruktor enthält und erst das Partial Global trägt. Keine Implementierungs-
oder Budgetregel wurde zum Bestehen eines Tests abgeschwächt.

Exakte Kosten, ein Schritt darunter und externes Cancel bleiben Hostbedingungen.
Zwei Stresstests mit 1 MiB Rust-Stack prüfen 1.000 Mixin-Member mit 2.000 globalen
Hosts samt jeweils einer static-Operation sowie 5.000 nicht globale Elternschritte
mit 1.000 globalen Blättern; beide passen in je 1.500.000 Typschritte.

Vier zusätzliche Fuzz-Orakeltests verwenden 64 Kombinationen zweier globaler
Namensmengen über zwei Quellen, 16 Form-/Platzierungs-/Memberfälle, acht Partial-
und acht Kollisionsfälle sowie 64 gemischte Bytefolgen. Erwartete Mengen und
Diagnosen stammen aus Bitmengen bzw. festen Tabellen vor dem Rendern der Quellen;
sie werden nicht aus dem Typprüfer-Ergebnis abgeleitet. Die Modelle teilen je
120.000 Schritte über Parser, Index, Member und Typen. Grenzen: 2 Quellen, 8 KiB
Text, 8.192 Syntaxknoten, 1.024 Datensätze, 4.096 Memberbesuche, 1.024 Typknoten,
2.048 Kanten, 16 Dictionary-Knoten, 512 Dictionary-Kanten, 8.192 Unionbesuche,
32 Unioninterfaces und je 4.096 Vergleichs-/Forward-Einträge.

`python3 fuzz/seed_webidl_global.py` erzeugt zwölf eigene synthetische Seeds.
Zwei Läufe und ein leerer Zielordner ergeben dieselben Bytes. Alle 436 bisherigen
Seeds bleiben bytegleich; danach gibt es 448 insgesamt, davon 162 WebIDL. Elf
Temporal-Seeds kamen mit der neuen Basis hinzu. Der gemeinsame Läufer und die
Fuzz-Zielliste bleiben unverändert; private Laufdaten werden nicht veröffentlicht.

## 7. Lokale Prüfungen durchführen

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
| Workspace außerhalb mb-js | 952 Tests bestanden |
| Darin WebIDL / CLI | 293 / 16 Tests bestanden |
| Neu gegenüber Basis | 24 WebIDL-Tests und 1 CLI-Test mit 3 Diagnosen |
| Fuzz-Library | 139 Tests bestanden, darunter 4 neue Modelltests |
| WebIDL-Fuzz-Modelltests | 44 bestanden |
| Python-Fuzz-Läufer | 7 bestanden |
| Linux-Clippy, Windows-Cross-Clippy, Fuzz-Clippy | jeweils mit -D warnings bestanden |
| Beide Formatprüfungen | bestanden |
| Generatoren / Abhängigkeitswächter | alle 6 Tabellen aktuell, keine neue externe Abhängigkeit |
| M1-Referenzen / Fenster-Selbsttest | 398/398, keine einfarbigen Flächen; alle 10 Messpunkte stimmen |
| ASAN/libFuzzer-Build | alle 26 Ziele gebaut; __asan_init im WebIDL-Binary geprüft |
| WebIDL. 30 s. Seed 1 | 1.543 Ausführungen. 337 MiB Spitzen-RSS |
| WebIDL. 30 s. Seed 2 | 1.635 Ausführungen. 429 MiB Spitzen-RSS |

Zusammen 3.178 Ausführungen ohne Fund in diesen beiden begrenzten Läufen.
Der tatsächliche CLI-Lauf mit zwei Dateien endet mit Exitcode 1 und der erwarteten
Diagnose `api.idl:1:2: GlobalPartialGetter`.

Lokale Unix-Sockets und LeakSanitizer-Prozessinspektion benötigen den vorgesehenen
Tool-Freigabeweg außerhalb der Cloud-Sandbox. Tests, Sanitizer und Kernel-Schutz
bleiben eingeschaltet. Ein vollständiger lokaler JS-/Test262-Lauf wird nicht
behauptet; diese Prüfungen bleiben CI. Cross-Clippy und CRLF unter Linux ersetzen
keinen nativen Windows-Test. Begrenzte Fuzzläufe beweisen keine Fehlerfreiheit.

## 8. Commit, Zeilenenden und Veröffentlichung kontrollieren

Der endgültige Commit wurde mit `core.autocrlf=true` und `core.eol=crlf`
frisch ausgecheckt. Neue Rust-Dateien enthalten dort CRLF; alle sechs generierten
Tabellen bleiben gemäß .gitattributes LF. Tabellencheck, beide Formatprüfungen
und alle 309 WebIDL-/CLI-Tests bestanden.

Alle geänderten Dateien werden mit den getesteten Exportbytes und den Git-Blobs
verglichen. Originalstatus und echter Index müssen unverändert sein. Main und
offene PR-Dateien werden vor Upload erneut geprüft. Der Remote-Branch und der
PR-Head müssen exakt auf den geprüften Commit zeigen; private Fuzzlogs bleiben
außerhalb des Commits. Branch: `codex/m2-webidl-global-names`.
Laufende CI wird als laufend angegeben; kein ungeprüfter Merge wird behauptet.

## 9. Übergabe an Claude und nächster M2-Schritt

Besonders zu prüfen sind die Members-Definition für Mixins gegenüber Vererbung,
Global am Partial mit genau dessen benanntem Getter, die Literalsicht der Namen,
gemeinsame globale Namen, mehrfache Global-Annotationen, die Abhängigkeit von der
vorgelagerten Member-/Spezialprüfung und die Budgetierung gezielter static-Anfragen.
Temporal und JavaScript-APIs wurden nicht geändert.

Der zusätzliche [Exposed-Modus](m2-webidl-exposure.md) prüft inzwischen bekannte
globale Namen, eindeutige Listen/Wildcard,
Mengen und Teilmengen für Partials, Member und Kindinterfaces sowie konsistente
Overloads. Der Modus unterscheidet vollständige Eingaben von den bisherigen kleinen
Typfixtures. Danach fehlen übrige Legacy-Attribute,
vollständige Attribut-Metadaten, effektive Overload-Sets, Argumentauswahl und
Konvertierung sowie Binding-Codegenerierung mit Prototypen, Ausnahmen und
GC-/Host-Anbindung. DOM-Bindings, Ereignisschleife, Skripte im Dokument und deren
WPT/testharness.js-Läufe bleiben weitere M2-Arbeit. Dieses Paket schließt M2 nicht ab.

Aktueller Anschluss: [sieben Legacy-Prüfungen und Originalmetadaten](m2-webidl-legacy.md)
sind inzwischen ergänzt; der [Arbeitsweg zu M5](weg-zu-m5.md) ordnet die weiteren
Abnahmekriterien ein. Historische Prüfergebnisse dieses Protokolls bleiben unverändert.
