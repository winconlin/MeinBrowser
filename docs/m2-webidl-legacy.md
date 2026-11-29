# M2-Arbeitsprotokoll: sieben Legacy-Attribute und Binding-Metadaten

Dieses Paket folgt auf [Exposed und Mixin-Host-Mengen](m2-webidl-exposure.md).
Die Typstufe prüft sechs argumentlose Legacy-Marker und LegacyNamespace samt
Namensraumziel. Sie hält ursprüngliche Marker und die ausdrückliche Unenumerable-
Vererbung als Metadaten für den späteren Binding-Generator fest. JavaScript-
Eigenschaften, Proxy-Verhalten, lockere this-/Callback-Konvertierungen und globale
Interface-Objekte werden dadurch noch nicht erzeugt oder verändert.

## 1. Merges, CI, Anleitungen und parallele Arbeit abgleichen

Basis ist `e9be736c743ee1a4d8d58c233549b6dcd58a6df0`, der bestätigte Merge
von PR #166. Temporal 16b samt README-Aktualisierung ist ebenfalls enthalten.
Der vorige PR war geschlossen und gemergt; seine geprüften GitHub-Checks hatten
keinen Misserfolg. Zu Beginn waren keine PRs offen. Main und offene PR-Dateien
werden vor Upload erneut geprüft; unveröffentlichte Arbeit ist nicht sichtbar.

Gelesen wurden README, SECURITY.md, M2–M5-Abnahmekriterien und die WebIDL-Protokolle.
Es gab keine zusätzliche AGENTS.md, CLAUDE.md oder CONTRIBUTING.md im Quellbaum.
Die Cloud-Umgebung wurde bis bereit abgewartet und ihr Status geprüft. Bei nicht
erreichbarem Client-Proxy nutzen GitHub-Zugriffe den vorgesehenen Tool-Freigabeweg
mit unveränderter Proxy-/TLS-Konfiguration.

Das Paket entsteht in einem sauberen Archivexport. Die ältere veränderte
Original-Arbeitskopie und deren echter Index bleiben erhalten; der Commit
verwendet einen separaten temporären Index. JS, Temporal, Unicode, RegExp, README,
gemeinsame Architektur-/Fuzzing-Dokumentation, Workflows, Rohdaten und Generatoren
werden nicht geändert. Der neue [Arbeitsweg zu M5](weg-zu-m5.md) verknüpft die
weiteren Pakete mit den bestehenden Abnahmekriterien.

## 2. Standardregeln und sieben Attribute abgrenzen

Grundlage ist der tatsächlich gelesene WHATWG-WebIDL-Quellstand
[`296213a1d9c8293850295c6e77d3b13dce8681a9`](https://github.com/whatwg/webidl/blob/296213a1d9c8293850295c6e77d3b13dce8681a9/index.bs),
insbesondere [Legacy extended attributes](https://webidl.spec.whatwg.org/#js-legacy-extended-attributes),
die sieben unten genannten Abschnitte, die anwendbaren Attribute von Interfaces,
Partials und Membern sowie die Definition [Members](https://webidl.spec.whatwg.org/#idl-members).
Auch LegacyFactoryFunction und LegacyWindowAlias wurden für Abgrenzung und
Konflikte gelesen, aber nicht als vollständig implementiert ausgegeben.

| Attribut | Deklarationsregeln dieses Pakets |
| --- | --- |
| LegacyLenientThis | argumentlos; reguläres, nicht statisches Attribut; kein Namespace-Attribut |
| LegacyNoInterfaceObject | argumentlos; primäres gewöhnliches Interface; keine eigenen Konstruktoren oder statischen Operationen; Kind eines so markierten Interfaces muss selbst markiert sein |
| LegacyOverrideBuiltIns | argumentlos; Interface oder Partial; eigener benannter Getter erforderlich; ein markiertes Partial muss selbst dessen Deklarationsfragment sein |
| LegacyTreatNonObjectAsNull | argumentloser Callback-Funktionsmarker; vollständig auf Form und Anbringung geprüft, auch ohne Union-Verwendung |
| LegacyUnenumerableNamedProperties | argumentlos; primäres Interface mit eigenem benannten Getter; gilt für alle Nachfahren, darf dort nicht erneut angegeben werden |
| LegacyUnforgeable | argumentlos; reguläres Attribut oder nicht statische Operation; keine Namespace-Attribute; alle Operationen desselben Namens müssen gleich markiert sein; geerbte geschützte Namen dürfen nicht durch reguläre Attribute/Operationen überschrieben werden |
| LegacyNamespace | einzelner Identifier eines tatsächlich deklarierten Namespace; nur primäres gewöhnliches Interface; Konflikte mit NoInterfaceObject und WindowAlias-Anwesenheit |

Benannte Getter werden nach vorheriger Alias-/Spezialprüfung erkannt: als zulässige
Schlüssel verbleiben DOMString und unsigned long, die kanonische Kategorie genügt
hier zur Unterscheidung. Geerbte Getter gelten nicht als eigene Member; Partials
und Includes behalten ihre Herkunft. Die Global-/LegacyOverrideBuiltIns-Konflikte
wurden bereits im Global-Paket geprüft und behalten ihre Diagnosepriorität.

Der NoInterfaceObject-Text verbietet statische Operationen, nicht statische
Attribute. Entsprechend wird kein zusätzliches Verbot erfunden. Bei Unforgeable
nennt der Text alle Operationen desselben Identifiers, ohne Trennung nach static;
eine markierte reguläre Operation kollidiert deshalb mit einer unmarkierten
statischen gleichnamigen Operation. Dies unterscheidet sich bewusst von den
static/regular-Gruppen bei Exposed und Kontextmarkern.

Unforgeable verbietet ausdrücklich Namespace-Attribute, nicht Namespace-
Operationen. Die Formulierung nicht statische Operation erlaubt hier auch Callback-
Interface-Operationen und anonyme Spezialoperationen. Ohne Identifier entsteht
kein namensbezogener Vorfahrenvergleich. Diese wörtlichen Grenzfälle sind als
Reviewpunkte festgehalten; sie sind keine Freigabe zur Erzeugung einer bestimmten
Runtime-Property.

## 3. Echte Listen, Formen und Header zusammenführen

`types/legacy/syntax.rs` liest die bereits im Lowering vorgemerkten nichtleeren
ExtendedAttributeList-Produktionen. Ein iterativer Tokenbesuch erkennt die exakten
Namen nur am Attributanfang. Andere Attributargumente und Kommentare erzeugen
keine Marker. Sechs Marker müssen argumentlos sein; LegacyNamespace verlangt
genau =Identifier. Gleiche Wiederholungen sind idempotent, verschiedene Namespace-
Argumente ergeben LegacyNamespaceDuplicate.

Header werden über source/attributes-Node mit Fragmenten verbunden. Nur Override
ist auch am Partial erlaubt. Seine Markierung zählt zum gesamten Interface;
zusätzlich bleibt die konkrete Partial-ID für den Getter-Nachweis erhalten.
Callback-Funktionen dürfen nur TreatNonObjectAsNull am Kopf tragen. Reste auf
Argumenten, Typen, Includes oder unzulässigen Definitionen werden abgelehnt.

LegacyWindowAlias wird ausschließlich als exakter Attributname für die bereits
normativen Konflikte mit NoInterfaceObject bzw. Namespace erkannt. Seine Form,
Reserviertheit, Namenskollisionen, Einmaligkeit und Window-Exposure bleiben offen.
Ein alleinstehendes Alias wird hier nicht als vollständig geprüft ausgegeben.
LegacyFactoryFunction bleibt ebenfalls eine eigene nächste Aufgabe.

LegacyNamespace löst sein literales Argument gegen Index::find auf und verlangt
DefinitionKind::Namespace. Namespace-Definitionen dürfen später oder in einer
anderen Quelle stehen. Deklarationsnamen sind wie bisher unescaped; Argumente
werden hier nicht als Deklaration umgedeutet: namespace _NS bezeichnet NS und
LegacyNamespace=NS passt, LegacyNamespace=_NS nicht. Diese Literalsicht ist ein
weiterer Reviewpunkt. Der bisherige Index wird nicht zu einem vollständigen
Namensresolver für gleichnamige Interfaces in verschiedenen Legacy-Namensräumen.

## 4. Originalmetadaten für den Binding-Generator bereitstellen

`LegacyFlags` enthält sechs benannte Bitkonstanten und contains().
`Types::legacy_definition(id)` und `legacy_member(location)` liefern eigene
validierte Marker oder None. Membermetadaten beziehen sich auf ursprüngliche
Deklarationen, einschließlich Mixins; es gibt keine Kopie pro Include-Host.
`legacy_namespace(id)` liefert das geprüfte Namespace-Ziel.

`legacy_unenumerable_named_properties(id)` meldet den im Standard ausdrücklich
auf Nachfahren ausgedehnten Unenumerable-Marker. Die eigene Definition eines
Kindes bleibt dabei unmarkiert; eigene Annotation und vererbte Wirkung werden
nicht vermischt. Andere Runtime-Vererbungs-/Proxy-Regeln werden mit dieser API
nicht als vollständig zusammengefasst ausgegeben. IDs und Quellknoten gehören
weiterhin zum selben Index wie die übrigen Types-Daten.

Die Stufe läuft nach Global. Ohne diese sieben erkannten Attribute endet sie vor
Aufbau ihrer Header-/Member-/Vorfahrenmetadaten. Bei Fehler oder Hostabbruch wird
kein teilweise geprüftes Types-Ergebnis zurückgegeben. Die schon vorhandene Union-
Prüfung von TreatNonObjectAsNull behält ihren früheren InvalidCallbackAttribute-
Fehler, wenn sie zuerst erreicht wird; ohne Union liefert die neue Formprüfung
LegacyForm. Es wird kein älterer Test zugunsten der neuen Stufe abgeschwächt.

## 5. Unforgeable über Interfaces und Mixins ohne Expansion prüfen

Ein iterativer Waldbesuch erzeugt ein halboffenes Intervall je Interface. Er
propagiert gleichzeitig Unenumerable und erkennt unzulässige Wiederholung bei
Nachfahren. Es gibt keine Rust-Rekursion entlang der IDL-Tiefe.

Für geschützte Namen werden ursprüngliche Besitzer gesammelt: ein Interface oder
ein Mixin. Kandidaten gleichen Namens werden ebenfalls nach ursprünglichem
Besitzer zusammengefasst. Die Hostliste eines Mixins wird einmal nach den
Interface-Eintrittspositionen geordnet. Geschützte Interface-Besitzer decken ihre
strikten Nachfahren ab; geschützte Mixins die Vereinigung der strikten
Nachfahrenintervalle ihrer Hosts. Ein Include am selben Host ist keine Vererbung.

Ein Vergleich kann Interface→Interface, Interface→Mixin, Mixin→Interface oder
Mixin→Mixin sein. Die Beziehung eines Besitzerpaares ist unabhängig vom Namen und
wird deshalb einmal gespeichert. Das erfasst auch dasselbe Mixin an Vorfahr und
Nachfahr; dieses Paar darf nicht pauschal als Selbstvergleich übersprungen werden.
Unbenutzte Mixins und Geschwisterhosts erzeugen dagegen keine Vorfahrenbeziehung.

Neue Grenze: `types::Limits::legacy_pairs`, standardmäßig 200.000 verschiedene
Besitzerpaare, Fehler Limit::LegacyPairs. Vor dem Speichern wird die Grenze geprüft.
Viele gleichnamige Besitzer können weiterhin viele Paaranfragen erzeugen; Budget
und diese zusätzliche Quote begrenzen sie ausdrücklich. Ein großer gültiger
Deklarationssatz kann als Hostbedingung an der Quote abbrechen. Es wird keine
unbegrenzte quadratische Prüfung als linear bezeichnet.

Mixins werden nicht für jeden Host in Member kopiert. Vorfahrenabdeckungen werden
nur einmal pro geschütztem Besitzer aufgebaut, nicht pro Name. Der zusätzliche
Fall statische Hostoperation versus geschützte Mixin-Operation verwendet gezielte
Namensanfragen pro Include. Auch diese Besuche belasten das bestehende Restbudget.
Speicher bleibt durch Syntax-/Membergrenzen, Include-Datensätze und Paarquote
begrenzt; logische Quoten messen nicht exakt Prozess-RAM oder Wandzeit.

Alle bisherigen Quoten bleiben bestehen. Vollständige Limits-Literale der Fuzz-
Modelle erhalten zusätzlich legacy_pairs=4096. Alte Tests mit ..Limits::default()
brauchen keine Änderung. Es gibt keine neue Fremd-Crate, keinen generierten
Tabellenstand und keine künstlich erhöhte alte Testquote.

| Diagnose | Bedeutung / Quellposition |
| --- | --- |
| LegacyForm | unzulässige Form am erkannten Marker |
| LegacyPlacement | falsche Header-/Member-/Typ-/Argument-/Includes-Position |
| LegacyConstructor | eigener Konstruktor oder statische Operation unter NoInterfaceObject |
| LegacyGetter | erforderlicher eigener oder fragmentgenauer benannter Getter fehlt |
| LegacyInheritance | fehlender NoInterfaceObject-Marker am Kind oder erneut markierter Unenumerable-Nachfahr |
| LegacyOverload | verschiedene Unforgeable-Marker bei gleichnamigen Operationen |
| LegacyShadow | ursprünglicher überschreibender Member, auch in einem Mixin einer anderen Quelle |
| LegacyConflict | NoInterfaceObject/Namespace/WindowAlias-Konflikt am Header |
| LegacyNamespaceTarget / LegacyNamespaceDuplicate | falsches Namespace-Ziel bzw. verschiedene wiederholte Argumente |
| Limit(LegacyPairs) / Exhausted | Besitzerpaarquote, Arbeitsquote oder externes Cancel |

## 6. Regressionen, unabhängige Modelle und Seeds ergänzen

28 neue WebIDL-Tests prüfen alle sieben Formen/Anbringungsregeln, NoInterfaceObject,
Getter-Aliasse, Partials, Namespace-Ziele, Konflikte, Overloads, vier Arten von
Besitzerpaaren, dasselbe Mixin in Vorfahr/Nachfahr, Geschwister und unbenutzte Mixins.
Ein neuer CLI-Test prüft drei vollständige Dateipositionsdiagnosen über zwei Quellen.
Exakte Kosten, ein Schritt darunter, externes Cancel und die Paargrenze sind eigene
Hostprüfungen.

Zwei Stresstests mit 1 MiB Rust-Stack prüfen 1.000 geschützte Mixin-Member mit
2.000 unabhängigen Hosts unter einer einzigen zulässigen Paarbeziehung sowie die
Propagierung von Unenumerable über 5.000 Interfaces. Beide Typprüfungen passen in
1.500.000 Schritte. Der Mixin-Test hält 1.000 Originalmarker, keine zwei Millionen
synthetischen Host-Member.

Vier neue Fuzz-Orakeltests prüfen 1.024 Kombinationen aus vier kleinen Wäldern,
16 Schutzmasken und 16 Interface-/Mixin-Zuordnungen. Die Erwartung entsteht durch
einfache Elternläufe auf vier Knoten, unabhängig von den Intervallen des Prüfers.
Hinzu kommen vier NoInterfaceObject-Paare, 16 Unenumerable-/Getterkombinationen,
16 feste Regel-/Namespacefälle und 64 gemischte Bytefolgen. Erfolgreiche Typmodelle
prüfen auch die Art und Herkunft der neuen Originalmetadaten.

Pro Modell teilen Parser, Index, Member und Typen 140.000 Schritte. Grenzen:
2 Quellen, 8 KiB Text, 8.192 Syntaxknoten, 1.024 Datensätze, 4.096 Memberbesuche,
1.024 Typen, 2.048 Kanten, 16 Dictionary-Knoten, 512 Dictionary-Kanten, 8.192
Unionbesuche, 32 Unioninterfaces und je 4.096 Vergleichs-, Forward- und Legacy-
Besitzerpaare. Der Raw-Fuzzpfad behält seine bisherige 75.000-Schritt-Quote.

`python3 fuzz/seed_webidl_legacy.py` erzeugt 18 eigene synthetische Seeds.
Zwei Läufe und ein leerer Zielordner liefern dieselben Bytes. Alle 484 bestehenden
Seeds bleiben bytegleich; danach gibt es 502 insgesamt, davon 196 WebIDL. Die neue
Basis enthält 20 zusätzliche Temporal-Seeds. Laufende Korpora, Rohlogs und mögliche
Sicherheitsfunde bleiben nach [SECURITY.md](../SECURITY.md) privat.

## 7. Prüfungen und tatsächliche CLI-Aufrufe durchführen

```sh
cargo run --locked -p webidl-check -- api.idl dependencies.idl
cargo run --locked -p webidl-check -- --exposure complete.idl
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
| Workspace außerhalb mb-js | 1031 Tests bestanden |
| Darin WebIDL / CLI | 347 / 20 Tests bestanden |
| Neu gegenüber Basis | 28 WebIDL-Tests und 1 CLI-Test mit 3 Diagnosen |
| Fuzz-Library | 151 Tests bestanden, darunter 4 neue Modelltests |
| WebIDL-Fuzz-Modelltests | 52 bestanden |
| Python-Fuzz-Läufer | 7 bestanden |
| Linux-Clippy, Windows-Cross-Clippy, Fuzz-Clippy | jeweils mit -D warnings bestanden |
| Beide Formatprüfungen | bestanden |
| Generatoren / Abhängigkeitswächter | alle 6 Tabellen aktuell, keine neue externe Abhängigkeit |
| M1-Referenzen / Fenster-Selbsttest | 398/398, keine einfarbigen Flächen; alle 10 Messpunkte stimmen |
| ASAN/libFuzzer-Build | alle 27 Ziele gebaut; __asan_init im WebIDL-Binary geprüft |
| WebIDL, 30 s, Seed 1 | 1321 Ausführungen, 418 MiB Spitzen-RSS |
| WebIDL, 30 s, Seed 2 | 1406 Ausführungen, 434 MiB Spitzen-RSS |

Zusammen 2.727 Ausführungen ohne Fund in diesen beiden begrenzten Läufen.
Der tatsächliche CLI-Lauf mit zwei Dateien endet mit Exitcode 1 und der erwarteten
Diagnose `api.idl:1:2: LegacyNamespaceTarget`.

Lokale Unix-Sockets und LeakSanitizer-Prozessinspektion benötigen den vorgesehenen
Tool-Freigabeweg außerhalb der Cloud-Sandbox. Tests, Sanitizer und Kernel-Schutz
bleiben eingeschaltet. Vollständige lokale JS-/Test262- und native Windows-Läufe
werden nicht behauptet; sie bleiben CI. Cross-Clippy und CRLF unter Linux ersetzen
keinen nativen Windows-Test. Begrenzte Fuzzläufe beweisen keine Fehlerfreiheit.

## 8. Commit, Zeilenenden und Veröffentlichung kontrollieren

Der endgültige Commit wurde mit `core.autocrlf=true` und `core.eol=crlf`
frisch ausgecheckt. Neue Rust-Dateien enthalten dort CRLF; alle sechs generierten
Tabellen bleiben gemäß .gitattributes LF. Tabellencheck, beide Formatprüfungen
und alle 367 WebIDL-/CLI-Tests bestanden.

Geprüfter Export und Git-Blobs müssen für jede geänderte Datei bytegleich sein.
Originalstatus und echter Index bleiben erhalten. Main und offene PR-Dateien
werden vor Upload erneut auf Paralleländerungen geprüft. Remote-Branch und PR-Head
müssen exakt dem geprüften Commit entsprechen; private Laufdaten bleiben außerhalb.
Branch: `codex/m2-webidl-legacy-metadata`. Laufende CI wird als laufend angegeben;
kein ungeprüfter Merge wird behauptet.

## 9. Übergabe und nächste Pakete Richtung M5

Reviewpunkte sind die wörtlichen Anbringungsgrenzen bei Unforgeable, erlaubte
statische Attribute unter NoInterfaceObject, alle gleichnamigen Operationen statt
getrennter static/regular-Gruppen, die Literalsicht von Namespace-Argumenten,
fragmentgenaue Getter und die unabhängige Besitzerpaarquote. Die spezielle
Mixin-Selbstbeziehung an mehreren Hosts sollte zusätzlich gegen reale IDL-Blöcke
geprüft werden. Marker und Metadaten erzeugen noch keine Runtime-Eigenschaften.

Von den Legacy-Attributen fehlen weiterhin LegacyFactoryFunction samt typisierter
Argumentliste und LegacyWindowAlias samt reservierten Namen, Kollisionsauflösung
und Window-Exposure. Danach folgen übrige Attributmetadaten, effektive Overload-
Sets und Argumentauswahl, Konvertierung und Binding-Codegenerierung. Der
[Arbeitsweg zu M5](weg-zu-m5.md) benennt anschließend DOM-/GC-Anbindung,
Ereignisschleife, Skripte und Dokument-WPT als M2-Abnahme sowie die noch notwendigen
Netzwerk-, Layout- und M5-Pakete. Dieses Paket schließt weder M2 noch M5 ab.

Das Folgepaket [Factory-Signaturen und Window-Aliasse](m2-webidl-legacy-names.md)
ergänzt inzwischen deren statische Namens-/Form-/Argumentprüfung. Historische
Prüfergebnisse und der damalige Merge-Stand dieses Protokolls bleiben unverändert.
