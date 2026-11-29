# M2-Arbeitsprotokoll: typisierte Factory-Signaturen und Window-Aliasse

Dieses Paket folgt auf [sieben Legacy-Attribute und Metadaten](m2-webidl-legacy.md).
LegacyFactoryFunction wird im Namensindex mit echten Argumenttypen gelesen.
LegacyWindowAlias erhält Form-, Namens-, Kollisions- und im ausdrücklichen
Exposure-Modus Window-Prüfungen. Die Signaturen und Aliasse erzeugen noch keine
JavaScript-Funktionen, Prototypen oder globalen Eigenschaften.

## 1. Abhängigkeit, CI und parallele Arbeit prüfen

Zu Beginn war PR #168 offen, ohne fehlgeschlagene abgeschlossene Checks; weitere
PRs waren nicht offen. Main stand bei `e9be736c743ee1a4d8d58c233549b6dcd58a6df0`.
Das Folgepaket baut ausdrücklich auf dessen geprüftem Head
`3bfc7f42aa6ca41b89796293b11492589ba3266f` auf. Solange #168 offen ist, richtet
sich der neue PR gegen codex/m2-webidl-legacy-metadata. Ist die Abhängigkeit vor
Veröffentlichung gemergt, wird ihre Integration in Main vor Wahl der PR-Basis
geprüft. Eine offene Abhängigkeit wird nicht als bereits gemergt ausgegeben.

Gelesen wurden README, SECURITY.md, WebIDL-Protokolle, M2-Kriterien und der
[Arbeitsweg zu M5](weg-zu-m5.md). Es gab keine zusätzliche AGENTS.md, CLAUDE.md
oder CONTRIBUTING.md im Quellbaum. Die Cloud-Umgebung wurde bis bereit abgewartet,
ihr Status und tatsächlicher GitHub-Zugriff geprüft. Bei nicht erreichbarem
Client-Proxy nutzen GitHub-Aufrufe den vorgesehenen Tool-Freigabeweg mit
unveränderter Proxy-/TLS-Konfiguration.

Die Arbeit erfolgt in einem sauberen Archivexport; ältere veränderte Arbeitskopie
und echter Index bleiben erhalten. Der Commit verwendet einen separaten temporären
Index. JS, Temporal, Unicode, RegExp, README, gemeinsame Architektur-/Fuzzing-
Dokumentation, Workflows, Rohdaten und Datengeneratoren werden nicht geändert.

## 2. Normative Formen, Namen und Reichweite lesen

Grundlage ist der tatsächlich gelesene WHATWG-WebIDL-Quellstand
[`296213a1d9c8293850295c6e77d3b13dce8681a9`](https://github.com/whatwg/webidl/blob/296213a1d9c8293850295c6e77d3b13dce8681a9/index.bs),
insbesondere [LegacyFactoryFunction](https://webidl.spec.whatwg.org/#LegacyFactoryFunction),
[LegacyWindowAlias](https://webidl.spec.whatwg.org/#LegacyWindowAlias),
[Identifiers](https://webidl.spec.whatwg.org/#idl-names), ExtendedAttributeNamedArgList,
ArgumentList, [JavaScript interfaces](https://webidl.spec.whatwg.org/#js-interfaces)
und [Exposed](https://webidl.spec.whatwg.org/#Exposed).

| Merkmal | Prüfung |
| --- | --- |
| Factory-Form | LegacyFactoryFunction=Identifier(ArgumentList) |
| Factory-Platzierung | nur gewöhnliches primäres Interface; keine Partials, Mixins, Callback-Interfaces, Member, Argumente, Typen oder Includes |
| Factory-Signatur | echte Typreferenzen, Argumentnamen, optional/variadisch, Defaults und bestehende Typ-/Wert-/Array-/Annotationsregeln |
| Mehrere Factories | gleicher Name am selben Interface ist als strukturelle Overload-Deklaration erlaubt; andere Interfaces dürfen ihn nicht wiederverwenden |
| Global | Factory und Global dürfen nicht auf demselben Interface zusammenkommen, auch wenn Global am zulässigen Partial steht |
| Alias-Form | einzelner Identifier oder nichtleere Identifierliste; höchstens eine Alias-Annotation je Interface |
| Alias-Platzierung | nur gewöhnliches primäres Interface |
| Gemeinsame Namensregeln | keine reservierten Namen; keine Alias-/Factory-Kollisionen oder Kollision mit dem Identifier eines gewöhnlichen Interfaces mit Interface-Objekt |
| Alias-Konflikte | NoInterfaceObject und LegacyNamespace bleiben unvereinbar; die vorige Stufe behält ihre Diagnosen |
| Alias-Exposure | im vollständigen Exposure-Modus muss Window als bekannter globaler Name in der eigenen Menge enthalten sein |

Die Registry setzt gezielt diese Factory-/Alias-Regeln um. Sie ist kein vollständiger
Plan für alle JavaScript-Global-Eigenschaften oder qualifizierte Namespace-Exporte.
NoInterfaceObject-Interfaces reservieren ihren Identifier hier nicht als Interface-
Objektname. Eine Factory ist keine constructor operation: Ein NoInterfaceObject-
Interface darf eine Factory besitzen, auch mit dem eigenen Identifier als Namen.

RHS-Namen sind literal; führende Unterstriche werden nicht zu einem vermeintlichen
Escape umgedeutet. Namen, die mit _ beginnen, und toString/constructor sind reserviert.
Manche Schreibweisen scheitern bereits an der Identifier-Grammatik. Gleichnamige
Factory-Signaturen am selben Interface sind noch kein Beweis ihrer Unterscheidbarkeit;
die [Overload-Stufe](m2-webidl-overloads.md) liefert dafür jetzt effektive Mengen
und Anzahlauswahl; vollständige Typauflösung bleibt offen.

## 3. Bekannte Factory-Argumentlisten ohne synthetische Quellen lesen

Der öffentliche parser::parse/parse_within bleibt attributagnostisch und nimmt
weiter die generische Extended-Attribute-Grammatik. Index::build verwendet einen
internen Lesemodus: Wenn eine echte ExtendedAttribute-Produktion mit dem exakten
Namen LegacyFactoryFunction beginnt, verwendet sie die bereits generierte RHS
von ExtendedAttributeNamedArgList. Keine Grammatikdatei oder Tabelle wird geändert.

Die Argumentliste entsteht im selben flachen Arena-Dokument, mit denselben
Original-Quellbytes und echten Tokenpositionen. Es gibt keine erzeugte Callback-
Quelldatei, keine Präfixverschiebung, keine zweite Parserquelle und keine nachträglichen
verwaisten Knoten. Eltern-/Kind-IDs behalten die vorwärts gerichtete Arena-Invariante.
IDs eines separat geparsten Syntaxdokuments dürfen wie bisher nicht mit IDs des
Namensindex vermischt werden; Factory-Dokumente haben jetzt ausdrücklich andere
Struktur als der generische Syntaxbaum.

Malformed Factories werden beim Indexlesen als Parser(Syntax) abgelehnt. Andere
Attributinhalte bleiben opaque: Custom=(LegacyFactoryFunction=Make(Missing x))
erzeugt weder Factory noch Typreferenz. Eine bekannte Factory an einem falschen Ort
wird als Index::FactoryPlacement abgelehnt, bevor ihre Argumenttypen ins Lowering
kommen. Das gilt auch für Includes und eine verschachtelte Factory am Factory-
Argument. So entstehen keine typisierten Named-Knoten ohne zugehörige Indexreferenz.

Zulässige Headerargumentlisten werden mit demselben Fragment wie das Interface
registriert. Ihre benannten Typen können in späteren Quellen definiert sein.
Factory-Exportnamen sind keine neuen IDL-Typdefinitionen.

## 4. Signaturen im vorhandenen Member-/Typmodell prüfen

Members::factories(id) liefert die ursprünglichen Factory-Datensätze in Fragment-/
Quellreihenfolge. Ein Datensatz hält Fragment, Location, literalen Identifier und
Signature. Die Signatur hat kein Rückgabe-Typnode; ihre Argumente liegen im selben
flachen Argumentpool wie normale Signaturen. factory_count() zählt sie separat.
Members::len() bleibt die Zahl gewöhnlicher Member.

Definition, Factory-Datensatz und Argumente verbrauchen die bestehende Member-
Datensatzquote. Wiederverwendet werden Argumentnamensnormalisierung, doppelte
Argumentnamen und VariadicNotLast. Factories werden nicht als Konstruktoroperationen
in die Memberliste eingefügt.

Typaufbau und Namensauflösung sehen die echten Factory-Argumenttypen. Die bestehenden
Argumentprüfungen für nullable Dictionaries, Defaultwerte, Dictionary-Endargumente,
undefined, Array-Verwendungen und Typattribute werden auch auf Factory-Signaturen
angewendet. Der erste gezielte Testlauf zeigte eine Integrationslücke bei [Clamp]
am Factory-Argument; die gemeinsame Typattribut-Assoziation wurde ergänzt.
Optionale und variadische Positionen folgen nun denselben Regeln wie normale
Operationen. Kein bestehender Test oder Grenzwert wurde abgeschwächt.

## 5. Registry, Alias-Metadaten und Window-Bedingung aufbauen

Nach den bisherigen Legacy-Regeln liest types/legacy_names/syntax.rs echte
LegacyWindowAlias-Listen. Sie bewahrt Reihenfolge und Originalposition jedes
RHS-Identifiers. Wiederholte Attribute sind auch bei identischem Inhalt unzulässig;
doppelte Listennamen werden durch dieselbe Kollisionsregistry erkannt.

Die Registry reserviert zunächst gewöhnliche Interface-Objektnamen, dann Factory-
Namen und Aliasse. Eine wiederholte Factory desselben Interfaces ist erlaubt;
alle anderen hier genannten Kollisionen werden abgelehnt. Dabei werden keine
Exposed-Mengen als Begründung verwendet, doppelte Namen doch zuzulassen.
Die globalen Interface-IDs werden einmal zusammengefasst; ein Factory-Check
multipliziert nicht alle Factory-Namen mit allen globalen Namen.

Types::legacy_window_aliases(id) liefert eigene Strings und echte Quellpositionen.
Es ist eine statische Namensbeschreibung. Im ausdrücklichen exposure::build bzw.
CLI-Modus --exposure wird zusätzlich Window-Mitgliedschaft geprüft. * ist dabei
nur ausreichend, wenn der vollständige Eingabesatz den globalen Namen Window
überhaupt deklariert. Ohne den Modus bleiben kleine Teildefinitionen wie bisher
möglich; die Alias-Exposure gilt dann nicht als geprüft.

Die Bedingung verwendet den globalen Namen Window der vorhandenen Exposed-Mengen.
Sie erzeugt kein echtes HTML-Window-Objekt und prüft weder Settings Objects noch
SecureContext-/COI-Laufzeitbedingungen. Die tatsächlich globale Property-Platzierung,
Prototypen und die Factory-Aufrufsemantik bleiben beim Binding-Generator.

| Diagnose | Bedeutung / Position |
| --- | --- |
| Index::Parser(Syntax) | ungültige Factory-Grammatik; ursprüngliches Token |
| Index::FactoryPlacement | Factory außerhalb des primären Interface-Headers |
| Index::UnknownType / Members-Fehler | unbekannter Argumenttyp oder doppelte/fehlplatzierte Argumente |
| Bestehende Typ-/Wertfehler | ursprünglicher Factory-Argumenttyp oder Defaultwert |
| LegacyAliasForm / LegacyAliasPlacement | ungültige Alias-Form oder Anbringung |
| LegacyAliasDuplicate | zweite Alias-Annotation |
| LegacyNameReserved / LegacyNameCollision | ursprünglicher Factory-/Alias-Identifier |
| LegacyFactoryGlobal | Factory-Annotation am globalen Interface |
| Exposure::WindowAlias | erster Alias-Identifier bei fehlender Window-Mitgliedschaft |

## 6. Ressourcen, Regressionen, Modelle und Seeds sichern

Parseraktionen, Lexerbytes, Arena-/Pending-Grenzen und die gemeinsam verbrauchte
Indexquote gelten auch für die spezielle Factory-Form. Neue Factories und deren
Argumente sind Member-Datensätze. Namensbytes, Definitionen, Fragmente, Signaturen,
Registryeinträge und Globallistenbesuche verbrauchen das vorhandene Restbudget.
Syntaxknoten- und Datensatzgrenzen begrenzen die gespeicherten Metadaten. Es gibt
keine neue Fremd-Crate, keine Rekursion entlang der IDL-Tiefe und keine neue
Limits-Struktur mit stillschweigend höherer alter Quote. Einzelne Allokationen und
Tabellenoperationen sind wie bisher keine exakte Prozess-RAM-/Wandzeitmessung.

28 neue WebIDL-Tests prüfen die zwei Lesemodi, alle Anbringungsorte, echte Typreferenzen,
Argument-/Default-/Array-/Annotationsfehler, Registryregeln, eigene Aliaspositionen,
NoInterfaceObject, Global und Window-Exposure. Zwei neue CLI-Tests prüfen drei
vollständige Positionsdiagnosen über zwei Quellen. Ein anfangs als Typfehler gedachter
Doppelunterstrich-Name wird bereits von der Index-Grammatik abgelehnt; der reservierte
Namensfall verwendet deshalb gültig tokenisierbare Identifier.

Exakte Typquotenkosten, ein Schritt darunter, externes Cancel und Member-Datensatzgrenzen
bleiben Hostprüfungen. Zwei Stresstests auf 1 MiB Rust-Stack prüfen 2.000 geschachtelte
Sequenztypen in einer Factory und 2.000 Interfaces mit je einer Factory und einem
Alias unter 1.500.000 Typschritten. Es entstehen keine zusätzlichen Quellen.

Das vorhandene Fuzz-Ziel berücksichtigt Factory-Signaturen jetzt bei Argument- und
Typzuordnungsinvarianten. Vier zusätzliche Orakeltests prüfen 16 Kombinationen aus
Factory-/Alias-Rollen, gleichen/verschiedenen Namen und Besitzern; acht Signaturfälle
mit acht verschachtelten Aliasformen; acht Window-/Exposure-Kombinationen und
64 gemischte Bytefolgen. Erwartungen werden vor dem Rendern aus Rollen bzw. festen
Regelzeilen bestimmt, nicht aus dem Prüferergebnis abgeleitet.

Die fünf Stufen teilen je erzeugtem Modell 200.000 Schritte. Grenzen: 2 Quellen,
8 KiB Text, 8.192 Syntaxknoten, 1.024 Datensätze, 4.096 Memberbesuche, 1.024 Typen,
2.048 Kanten, 16 Dictionary-Knoten, 512 Dictionary-Kanten, 8.192 Unionbesuche,
32 Unioninterfaces und je 4.096 Vergleichs-, Forward- und Legacy-Besitzerpaare.
Exposure zusätzlich: 1.024 Namen, Mengen, Member und Includes, 4.096 Namensreferenzen.
Der Raw-Pfad behält seine bisherige 75.000-Schritt-Quote.

python3 fuzz/seed_webidl_legacy_names.py erzeugt 20 eigene synthetische Seeds.
Zwei Läufe und ein leerer Zielordner ergeben dieselben Bytes. Alle 502 bisherigen
Seeds bleiben bytegleich; danach gibt es 522 insgesamt, davon 216 WebIDL.
Rohlogs, mutierte Korpora und mögliche Sicherheitsfunde bleiben gemäß
[SECURITY.md](../SECURITY.md) privat.

## 7. Lokale Prüfungen und echte CLI-Aufrufe ausführen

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
| Workspace außerhalb mb-js | 1061 Tests bestanden |
| Darin WebIDL / CLI | 375 / 22 Tests bestanden |
| Neu gegenüber Basis | 28 WebIDL-Tests und 2 CLI-Tests mit 3 Diagnosen |
| Fuzz-Library | 155 Tests bestanden, darunter 4 neue Modelltests |
| WebIDL-Fuzz-Modelltests | 56 bestanden |
| Python-Fuzz-Läufer | 7 bestanden |
| Linux-Clippy, Windows-Cross-Clippy, Fuzz-Clippy | jeweils mit -D warnings bestanden |
| Beide Formatprüfungen | bestanden |
| Generatoren / Abhängigkeitswächter | alle 6 Tabellen aktuell, keine neue externe Abhängigkeit |
| M1-Referenzen / Fenster-Selbsttest | 398/398, keine einfarbigen Flächen; alle 10 Messpunkte stimmen |
| ASAN/libFuzzer-Build | alle 27 Ziele gebaut; __asan_init im WebIDL-Binary geprüft |
| WebIDL, 30 s, Seed 1 | 1224 Ausführungen, 424 MiB Spitzen-RSS |
| WebIDL, 30 s, Seed 2 | 1311 Ausführungen, 429 MiB Spitzen-RSS |

Zusammen 2.535 Ausführungen ohne Fund in diesen beiden begrenzten Läufen.
Der tatsächliche CLI-Lauf mit zwei Dateien endet mit Exitcode 1 und der erwarteten
Diagnose `api.idl:1:24: LegacyNameCollision`.

Lokale Unix-Sockets und LeakSanitizer-Prozessinspektion benötigen den vorgesehenen
Tool-Freigabeweg außerhalb der Cloud-Sandbox. Tests, Sanitizer und Kernel-Schutz
bleiben eingeschaltet. Vollständige lokale JS-/Test262- und native Windows-Läufe
werden nicht behauptet; sie bleiben CI. Lokale Ergebnisse beziehen sich auf den
oben angegebenen Abhängigkeitsstand. Cross-Clippy und CRLF unter Linux ersetzen
keinen nativen Windows-Test; begrenzte Fuzzläufe beweisen keine Fehlerfreiheit.

## 8. Commit, Zeilenenden und PR-Basis kontrollieren

Der endgültige Commit wurde mit `core.autocrlf=true` und `core.eol=crlf`
frisch ausgecheckt. Neue Rust-Dateien enthalten dort CRLF; alle sechs generierten
Tabellen bleiben gemäß .gitattributes LF. Tabellencheck, beide Formatprüfungen
und alle 397 WebIDL-/CLI-Tests bestanden.

Geprüfter Export und Git-Blobs müssen bytegleich sein. Originalstatus und echter
Index bleiben erhalten. Vor Upload wird die Abhängigkeit nochmals über GitHub
geprüft: Ein offener #168 muss weiterhin den gepinnten Head haben. Neue Parallel-
PRs werden auf Dateiüberschneidungen geprüft; nur die ausdrücklich dokumentierte
eigene Abhängigkeit ist davon ausgenommen. Nach deren Merge wird die Integration
in Main geprüft, bevor Main als PR-Basis gewählt wird. Die tatsächliche Basis
steht im PR-Kopf und in seiner Beschreibung. Ein gestapelter PR behauptet keine
lokale Gesamtprüfung späterer fremder Main-Änderungen.

Remote-Branch und PR-Head müssen exakt dem geprüften Commit entsprechen. Private
Laufdaten werden nicht aufgenommen. Branch: codex/m2-webidl-factories-aliases.
Laufende CI wird als laufend angegeben; kein ungeprüfter Merge wird behauptet.

## 9. Übergabe und nächster Schritt zum Binding-Generator

Reviewpunkte sind der attributagnostische öffentliche Parser gegenüber dem
strengeren Indexmodus, Ausschluss unzulässiger typisierter Subbäume vor dem
Lowering, alle wiederverwendeten Factory-Argumentprüfungen, literale RHS-Namen,
NoInterfaceObject-Ausnahme, die erlaubte gleichnamige Factory am selben Interface
und die zusätzliche Window-Bedingung im Exposure-Modus.

Die Legacy-Namens-/Form-/Argumentbeschreibung ist damit breiter geprüft. Die
[Overload-Stufe](m2-webidl-overloads.md) ergänzt effektive Mengen und Anzahlauswahl.
Vollständige Unterscheidbarkeit gleichnamiger Factories, JavaScript-Wertauswahl und
ECMAScript-Konvertierung fehlen weiterhin. Ebenso fehlen Runtime-Factoryfunktion,
Prototypen/Deskriptoren, globale Property-Platzierung und GC-/Host-Verknüpfung.
Unbekannte Attribute erteilen keine Binding-Freigabe. Der [Arbeitsweg zu M5](weg-zu-m5.md)
priorisiert danach den Binding-Generator, DOM-Anbindung, Ereignisschleife, Skripte
und Dokument-WPT vor Netzwerk, modernem Layout und den M5-Aufgaben. Weder M2 noch
M5 werden durch dieses Paket als abgeschlossen erklärt.

## Ergänzung: kompakte Overload-Mengen

Die [Overload-Stufe](m2-webidl-overloads.md) katalogisiert jetzt Originalsignaturen,
optionale/variadische effektive Tupel und die Auswahl nach Argumentanzahl.
Promise-Konsistenz und Mehrdeutigkeit bei null Argumenten werden im ausdrücklichen
CLI-Modus --overloads geprüft. Vollständige Unterscheidbarkeit, JavaScript-
Wertauswahl, Konvertierung und Bindings bleiben offen.
