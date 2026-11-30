# M2-Arbeitsprotokoll: Exposed-Deklarationen und Mixin-Host-Mengen

Dieses Paket folgt auf [Global und globale Namen](m2-webidl-global.md).
`mb_webidl::exposure` prüft Exposed für vollständig angegebene Deklarationen.
Das Entwicklungswerkzeug aktiviert die Stufe ausdrücklich mit `--exposure`.
Die bisherigen kleinen Typfixtures bleiben ohne diesen Modus verwendbar.
Es gibt weiterhin keine Binding-Codegenerierung oder Realm-Freigabe.

## 1. Merge, Anleitungen und parallele Arbeit abgleichen

Basis ist `47861a00a302149847a67852b67c2a2e42dcfa68`, der bestätigte Merge
von PR #164. Der aktuelle Main-Stand wurde geholt; zu Beginn waren keine PRs
offen. Unveröffentlichte Arbeit ist nicht sichtbar. Main und Dateien offener PRs
werden vor Upload erneut abgeglichen. Das Paket berührt WebIDL und dessen
Prüfwerkzeug, Protokolle und Fuzz-Erweiterung; JS, Temporal, Unicode, RegExp,
README, gemeinsame Architektur-/Fuzzing-Dokumentation, Workflows und Generatoren
bleiben unverändert.

Gelesen wurden README-Bauanleitung, SECURITY.md, M2-Roadmap und bisherige WebIDL-
Protokolle. Im Quellbaum gab es keine zusätzliche AGENTS.md, CLAUDE.md oder
CONTRIBUTING.md. Die startende Cloud-Umgebung wurde abgewartet und ihr Status
geprüft. Bei nicht erreichbarem Client-Proxy nutzen GitHub-Zugriffe den
vorgesehenen Tool-Freigabeweg mit unveränderter Proxy-/TLS-Konfiguration.

Die Umsetzung erfolgt in einem sauberen Archivexport. Die ältere veränderte
Original-Arbeitskopie und ihr echter Git-Index bleiben erhalten; der Commit
verwendet einen temporären separaten Index. Öffentlich aufgenommen werden nur
eigene synthetische Konformitätsfälle. Rohlogs, mutierte Korpora und mögliche
Sicherheitsfunde bleiben gemäß [SECURITY.md](../SECURITY.md) privat.

## 2. Die normativen Regeln und die Modusgrenze lesen

Grundlage ist der tatsächlich gelesene WHATWG-WebIDL-Quellstand
[`296213a1d9c8293850295c6e77d3b13dce8681a9`](https://github.com/whatwg/webidl/blob/296213a1d9c8293850295c6e77d3b13dce8681a9/index.bs),
insbesondere [Exposed](https://webidl.spec.whatwg.org/#Exposed), der Algorithmus
exposure set, exposure set intersection sowie die Exposed-Pflichten bei
[Interfaces](https://webidl.spec.whatwg.org/#idl-interfaces),
[Callback-Interfaces](https://webidl.spec.whatwg.org/#idl-callback-interfaces)
und [Namespaces](https://webidl.spec.whatwg.org/#idl-namespaces).

| Regel | Prüfung |
| --- | --- |
| Form | Identifier, nichtleere Identifierliste oder Wildcard * |
| Namen | jeder Identifier ist ein expliziter Global-Name; keine doppelten Listeneinträge |
| Pflicht | gewöhnliche Interfaces und Namespaces brauchen Exposed an der Primärdefinition |
| Callback-Interface | Exposed ist nur bei eigenen Konstanten Pflicht; ein reines Operations-Callback darf ohne bleiben |
| Platzierung | Interface/Mixin/Callback-Interface/Namespace am Kopf und zulässige Partials; individuelle Interface-/Mixin-/Namespace-Member |
| Partial plus Member | beide dürfen nicht gleichzeitig direkt Exposed tragen |
| Teilmengen | Partials und eigene Member passen zum Original; Mixin-Bedingungen gelten, wenn das Original selbst eine Annotation besitzt |
| Vererbung | Kindinterface-Menge ist Teilmenge der Menge seines direkten Elterninterfaces |
| Overloads | gleiche explizite Annotation einschließlich Anwesenheit, getrennt nach static/regular |
| Mixin-Host | relevante eigene Vorlage wird mit der Menge des tatsächlichen Include-Hosts geschnitten |

Die frühere Anschlussformulierung im Global-Protokoll nannte die Callback-
Interface-Pflicht zu allgemein. Der gelesene Absatz verlangt sie nur für Callback-
Interfaces mit Konstanten; dieser Punkt ist korrigiert und gezielt getestet.
Callback-Interface-Member dürfen nicht selbst Exposed tragen. Das Modell stellt
für sie keinen einzelnen Interface-Member-Exposure-Plan bereit; ihre Konstanten
sind über die eigene Annotation des Callback-Interfaces eingeordnet.

Ein Vollständigkeitsmodus ist nötig: Kleine Syntax-/Typfixtures enthalten häufig
nur interface I oder Exposed=Window ohne das globale Window-Interface. Eine
verpflichtende neue Namensauflösung in jedem bisherigen Types-Aufruf würde deren
Prüfauftrag verändern. `types::build` bleibt deshalb unverändert;
`exposure::build` ist ein ausdrücklich weiterer Schritt. Im neuen Modus sind
fehlende Pflichtannotation und fehlende globale Definitionen echte Fehler.
Das ist kein vollständiger WebIDL-Validierungsmodus: andere Attribute und
vollständige Overload-Unterscheidbarkeit bleiben weiter offen.

## 3. Formen aus echten Listen lesen und globale Namen auflösen

Die neue Stufe besucht die flachen Syntaxarenen einmal unter ihrem eigenen
Knotenlimit. Diese Suche findet nur im angeforderten Modus statt; das Types-
Ergebnis muss dafür keine zusätzlichen Listenmetadaten dauerhaft behalten.
`exposure/syntax.rs` liest echte ExtendedAttributeList-Produktionen iterativ.
Exposed wird nur als erster Attributname erkannt. Custom=(Exposed), Other=Exposed
und Kommentare erzeugen keine Annotation.

Der Namensraum stammt ausschließlich aus `Types::globals()`. Er enthält keine
fest eingebauten Window-/Worker-Namen. Globale Namen sind literal und groß-/
kleinschreibungssensitiv. Geteilte Global-Namen sind erlaubt; doppelte Einträge
innerhalb einer Exposed-Liste dagegen nicht. Eine endliche Menge wird als sortierte
Liste lokaler u32-Namens-IDs gespeichert. Wildcard besitzt einen gemeinsamen
Eintrag. Gleichlautende Mengen an verschiedenen Annotationen werden nicht global
interniert; Speicher bleibt durch tatsächliche Eingabereferenzen und Limits begrenzt.

Wiederholte Annotationen derselben Liste werden auf gleiche normalisierte Mengen
geprüft; abweichende Mengen sind ConflictingAttributes. Listenreihenfolge und die
Form Window gegenüber (Window) ändern die Menge nicht. Dieselbe Mengensicht wird
für identische Overload-Annotationen verwendet. Diese Interpretation mehrfacher
Annotationen und des Wortes identically ist als Reviewpunkt festgehalten.

## 4. Header, Partials, Member und Overloads verbinden

Headerlisten werden per source/attributes-Node ihrem Fragment zugeordnet.
Die Primärdefinition wird über partial == false bestimmt, nicht über ihren Platz
im Fragmentvektor. Ein Partial darf vor dem Original in einer anderen Quelle
stehen. Zuerst werden sämtliche Header verbunden und alle Pflichtannotationen
geprüft; erst danach folgen Teilmengen und direkte Elternkanten.

Für Member gilt die Reihenfolge eigene Annotation, eigener Fragmentkopf,
Primärkopf. Ein Member unter einem markierten Partial darf nicht zusätzlich
markiert sein. Auf einem primären Interface sind Header und Memberannotation
dagegen erlaubt, solange die Membermenge eine Teilmenge bleibt.

Der Standard bezeichnet Exposed am Partial ausdrücklich als Kurzform für die
Annotation jedes Members. Deshalb zählt eine Partial-Annotation beim Vergleich
expliziter Operations-Overloads mit. Eine Annotation am Primärkopf wird nicht so
umgeschrieben. Beispielsweise passt ein explizit auf Window beschränkter Namespace-
Overload zu einem Window-Partial-Overload ohne zusätzliche Memberannotation;
ein unmarkierter primärer Overload passt dort nicht. Die ursprüngliche allgemeine
Memberprüfung und deren Fehler behalten Vorrang, etwa bei bereits verbotenen
Interface-Overloads über Fragmentgrenzen.

Teilmengen vergleichen die im Standard definierten Identifiermengen. Globale
Aliasnamen werden dabei nicht stillschweigend gleichgesetzt, nur weil dasselbe
globale Interface beide Namen trägt. Wildcard ist die besondere Universalmenge;
eine endliche Menge passt unter *, umgekehrt nicht.

## 5. Kompakte Mixin-Vorlagen und Ressourcen sichern

`Exposure` hält eigene primäre Mengen, eine Auswahlvorlage je ursprünglichem
Interface-/Mixin-/Namespace-Member und die tatsächlichen Include-Verbindungen.
`own_definition(id)` liefert die eigene primäre Annotation, bei einem Mixin nur
die Vorlage. `member(location, host)` liefert die effektive Deklarationsmenge.
Normale Member verlangen host=None; ein Mixin-Member verlangt einen Host, der das
Mixin tatsächlich einschließt. Fehlende oder fremde Zuordnungen ergeben None.

Ein gültiger, aber disjunkter Mixin-/Host-Schnitt ergibt dagegen Some einer leeren
endlichen Menge. `View::names()` unterscheidet diese von Wildcard: None bedeutet *,
Some(iterator) eine endliche, möglicherweise leere Menge. Der Iterator liest die
kleinere endliche Seite und testet die andere per binärer Suche. Es wird keine
Schnittmenge alloziert. `contains_global_name` arbeitet nur auf bekannten Namen;
die Methode trifft keine Aussage über reale Settings Objects oder Realm-Sicherheit.

Modelle und IDs müssen wie bei Members und Types zum selben Index gehören.
Die API übernimmt keine fremden Index-IDs als universelle Identitäten. Callback-
Interface-Member erhalten bewusst keine gewöhnliche Membervorlage.

Die neue Stufe besitzt 10 Millionen Standardschritte. Ihre Speicherlimits sind
1.000.000 Syntaxknoten, 200.000 globale Namen, 200.000 Mengeneinträge einschließlich
des einen Wildcard-Eintrags, 400.000 syntaktische Namensreferenzen, 200.000
Membervorlagen und 200.000 Include-Verbindungen. Grenzen und Additionen werden
vor Wachstum geprüft; ein Limit ist ein eigener Hostfehler, kein IDL-Fehler.

Syntax-, Token-, Namensbyte-, Definitions-, Fragment-, Member-, Mengenvergleichs-,
Eltern- und Include-Besuche belasten das gemeinsame Budget. Auch gleiche erneut
geschriebene Mengen verbrauchen Eingabereferenzen. Die CLI teilt 55 Millionen
Schritte über Index, Member, Typen und Exposure; ohne Modus bleiben es 45 Millionen.
Elternkanten werden direkt geprüft, Member werden nicht für jeden Mixin-Host
kopiert und es gibt keine Rekursion entlang der IDL-Tiefe.

Nach Rückgabe sind View-Abfragen und deren Iteratoren gewöhnliche, vom Aufrufer
gesteuerte Lesezugriffe ohne neues Budget. Sie materialisieren keine Hostmatrix.
Logische Quoten ersetzen keine genaue Prozess-RAM-/Wandzeitmessung; einzelne
Allokationen oder kleine Tabellenoperationen besitzen keinen inneren Abbruchpunkt.
Bei Fehler oder Hostabbruch wird kein Exposure-Teilergebnis zurückgegeben.

| Diagnose | Bedeutung / Position |
| --- | --- |
| Form | unzulässige Argumentform an Exposed |
| UnknownGlobal / DuplicateName | unbekannter oder wiederholter globaler Identifier an der Annotation |
| ConflictingAttributes | verschiedene Exposed-Mengen in derselben Liste; spätere Annotation |
| Placement | unerlaubte Header-/Member-/Typ-/Argument-/Includes-Position |
| Missing | notwendige primäre Exposed-Annotation fehlt; Definitionsname |
| Redundant | Member und sein Partial tragen beide Exposed; Memberannotation |
| Subset / Inheritance | unzulässige Teilmenge; Annotation bzw. Kinddefinition |
| Overload | unterschiedliche explizite Operationsmengen; aktueller Operationsname |
| Limit / Exhausted | Speicherquote, Arbeitsquote oder externes Cancel |

## 6. Regressionen, Modelle und Seeds ergänzen

26 neue WebIDL-Tests prüfen Formen, Mengen, Headerpflicht, Callback-Grenzen,
Positionen, Partials vor dem Original, Vererbung, Aliasse, Overloads, Mixin-Vorlagen,
echte Hosts und leere Schnittmengen. Drei neue CLI-Tests prüfen Modusauswahl,
Optionsgrenzen einschließlich -- sowie drei vollständige Dateipositionsdiagnosen.
Alle sechs Speicherlimits, exakte Kosten, ein Schritt darunter und externes Cancel
werden separat geprüft. Bisherige Tests und Budgets werden nicht abgeschwächt.

Auf 1 MiB Rust-Stack prüfen zwei Stresstests 5.000 Elternschritte sowie 500 globale
Namen, 1.000 Mixin-Member und 2.000 Hosts. Der Mixin-Test hält nur 1.000 ursprüngliche
Membervorlagen, 2.000 Includes und 2.500 syntaktische Namensreferenzen, keine
2-Millionen-Membermatrix. Beide Exposure-Prüfungen passen in 1.500.000 Schritte.

Das bestehende Fuzz-Ziel prüft nun auch die Exposure-Stufe beliebiger erfolgreich
typgeprüfter Quellen unter dem Rest seiner bisherigen 75.000-Schritt-Quote.
Erfolgreiche Pläne besitzen bekannte Namen, geordnete endliche Mengen und passende
Memberzuordnungen; Hostabbruch muss zum tatsächlichen Budget passen.

Vier unabhängige zusätzliche Fuzz-Orakeltests prüfen je 16 Eltern-/Kindteilmengen,
Partial-Teilmengen und Mixin-Host-Schnitte, 16 wörtliche Regel-/Overloadfälle sowie
64 gemischte Bytefolgen. Erwartete Mengen entstehen durch Bitmengen vor dem Rendern,
Fehler durch feste Tabellen. Die fünf Stufen teilen je Modell 150.000 Schritte.
Modellgrenzen: 2 Quellen, 8 KiB Text, 8.192 Syntaxknoten, 1.024 Datensätze,
4.096 Memberbesuche, 1.024 Typen, 2.048 Typkanten, 16 Dictionary-Knoten,
512 Dictionary-Kanten, 8.192 Unionbesuche, 32 Unioninterfaces, je 4.096 Vergleichs-/
Forward-Einträge; Exposure zusätzlich 1.024 Namen, Mengen, Member und Includes
sowie 4.096 Namensreferenzen. Keine zusätzliche externe Abhängigkeit.

`python3 fuzz/seed_webidl_exposure.py` erzeugt 16 eigene synthetische Seeds.
Zwei Läufe und ein leerer Zielordner liefern dieselben Bytes. Alle 448 bestehenden
Seeds bleiben bytegleich; danach gibt es 464 insgesamt, davon 178 WebIDL. Gemeinsamer
Läufer und Zielliste bleiben unverändert. Private Laufdaten werden nicht publiziert.

## 7. Prüfungen und tatsächliche CLI-Aufrufe ausführen

```sh
cargo run --locked -p webidl-check -- --exposure globals.idl api.idl
cargo run --locked -p webidl-check -- partial-types.idl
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
| Workspace außerhalb mb-js | 981 Tests bestanden |
| Darin WebIDL / CLI | 319 / 19 Tests bestanden |
| Neu gegenüber Basis | 26 WebIDL-Tests und 3 CLI-Tests mit 3 Diagnosen und Optionsgrenzen |
| Fuzz-Library | 143 Tests bestanden, darunter 4 neue Modelltests |
| WebIDL-Fuzz-Modelltests | 48 bestanden |
| Python-Fuzz-Läufer | 7 bestanden |
| Linux-Clippy, Windows-Cross-Clippy, Fuzz-Clippy | jeweils mit -D warnings bestanden |
| Beide Formatprüfungen | bestanden |
| Generatoren / Abhängigkeitswächter | alle 6 Tabellen aktuell, keine neue externe Abhängigkeit |
| M1-Referenzen / Fenster-Selbsttest | 398/398, keine einfarbigen Flächen; alle 10 Messpunkte stimmen |
| ASAN/libFuzzer-Build | alle 26 Ziele gebaut; __asan_init im WebIDL-Binary geprüft |
| WebIDL, 30 s, Seed 1 | 1487 Ausführungen, 409 MiB Spitzen-RSS |
| WebIDL, 30 s, Seed 2 | 1410 Ausführungen, 430 MiB Spitzen-RSS |

Zusammen 2.897 Ausführungen ohne Fund in diesen beiden begrenzten Läufen.
Der tatsächliche CLI-Lauf mit zwei Dateien endet mit Exitcode 1 und der erwarteten
Diagnose `api.idl:1:2: UnknownGlobal`.

Lokale Unix-Sockets und LeakSanitizer-Prozessinspektion benötigen den vorgesehenen
Tool-Freigabeweg außerhalb der Cloud-Sandbox. Tests, Sanitizer und Kernel-Schutz
bleiben eingeschaltet. Ein vollständiger lokaler JS-/Test262-Lauf wird nicht
behauptet; er bleibt CI. Cross-Clippy und CRLF unter Linux ersetzen keinen nativen
Windows-Test. Begrenzte Fuzzläufe beweisen keine allgemeine Fehlerfreiheit.

## 8. Commit, Zeilenenden und Veröffentlichung kontrollieren

Der endgültige Commit wurde mit `core.autocrlf=true` und `core.eol=crlf`
frisch ausgecheckt. Neue Rust-Dateien enthalten dort CRLF; alle sechs generierten
Tabellen bleiben gemäß .gitattributes LF. Tabellencheck, beide Formatprüfungen
und alle 338 WebIDL-/CLI-Tests bestanden.

Alle geänderten Dateien müssen mit den getesteten Exportbytes und den Git-Blobs
übereinstimmen. Originalstatus und echter Index bleiben erhalten. Main und offene
PR-Dateien werden vor Upload erneut geprüft. Remote-Branch und PR-Head müssen
exakt dem geprüften Commit entsprechen. Private Rohdaten werden nicht aufgenommen.
Branch: `codex/m2-webidl-exposed-plan`. Laufende CI wird als laufend angegeben;
kein ungeprüfter Merge wird behauptet.

## 9. Übergabe und weitere M2-Aufgaben

Claude kann besonders die eingeschränkte Callback-Pflicht, Identifiermengen gegenüber
Global-Aliassen, die normalisierte Sicht auf identische Annotationen, Partial-
Kurzformen bei Overloads, die Trennung von Vorlagen und echten Host-Schnitten sowie
den ausdrücklichen Vollständigkeitsmodus prüfen. JavaScript-/Temporal-APIs werden
durch dieses Paket nicht verändert.

Die Realm-Prüfung exposed benötigt weiterhin reale globale Objekte, Settings Objects,
SecureContext-/CrossOriginIsolated-Zustände und die bedingte Sichtbarkeit. Das neue
Modell entscheidet nur die statischen Exposed-Deklarationen und Schnittmengen.
Unbekannte Attribute, übrige Legacy-Attribute, vollständige Attributmetadaten,
effektive Overload-Sets und deren Argumentauswahl sowie Konvertierung bleiben offen.
Danach folgen Binding-Codegenerierung mit Prototypen, Ausnahmen und GC-/Host-Anbindung,
DOM-Bindings, Ereignisschleife, Skripte im Dokument und dortige WPT/testharness.js-Läufe.
Dieses Paket schließt M2 nicht ab.

Aktueller Anschluss: [sieben Legacy-Prüfungen und Originalmetadaten](m2-webidl-legacy.md)
sind inzwischen ergänzt; der [Arbeitsweg zu M5](weg-zu-m5.md) ordnet die weiteren
Abnahmekriterien ein. Historische Prüfergebnisse dieses Protokolls bleiben unverändert.

Das Folgepaket [Factory-Signaturen und Window-Aliasse](m2-webidl-legacy-names.md)
ergänzt inzwischen deren statische Namens-/Form-/Argumentprüfung. Historische
Prüfergebnisse und der damalige Merge-Stand dieses Protokolls bleiben unverändert.

## Anschluss A1: deklarierte Attribut-Metadaten

Die [Attribut-Metadaten](m2-webidl-attributmetadaten.md) erhalten jetzt die
25 Standardnamen, strukturierte RHS-Werte und originale Listen-/Attributpositionen.
Der CLI-Modus --attributes kombiniert Typ-, Exposure- und Metadatenprüfung und
verweigert unbekannte Namen. Die Bibliotheksfunktion allein prüft keine Anbringung
oder Realm-Freigabe; das folgende Binding-Modell bleibt erforderlich.
