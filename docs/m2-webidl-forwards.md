# M2-Arbeitsprotokoll: PutForwards-Ziele und Weiterleitungsketten

Dieses Paket folgt auf [Objekt-/Setter-Memberattribute](m2-webidl-member-attributes.md).
Es prüft die Deklaration von PutForwards einschließlich Identifierform, Kontext,
Zielnamen und zyklischer Weiterleitungen. Native Setter und JavaScript-Property-
Operationen werden dadurch noch nicht erzeugt.

## 1. Aktuellen Hauptbranch und parallele Arbeit abgleichen

Basis ist `deb1f2e80eda53cbb203677c1b1c9245b209d362`, nach den gemergten
PRs #158/#159. Der vorherige PR #133 ist unter Merge-Commit
`370afc3672cd104e0fb4cac14658be8b6db0642c` enthalten. Zu Arbeitsbeginn waren
keine PRs offen. Der Nutzer nennt Claudes aktuelle Arbeit M2/16; dieses Paket
bleibt bei WebIDL, unabhängig von den neu hinzugekommenen JS-/Testinfrastruktur-
Änderungen. Main und offene PR-Dateien werden vor Veröffentlichung erneut geprüft.

Gelesen wurden README-Bauanleitung, SECURITY.md, die M2-Roadmap und die bisherigen
WebIDL-Protokolle. Keine zusätzliche AGENTS.md, CLAUDE.md oder CONTRIBUTING.md
war im geprüften Quellbaum vorhanden. Die Cloud-Umgebung wurde bis zur Bereitschaft
abgewartet. Normaler HTTP-Zugriff erreichte den konfigurierten Proxy nicht;
GitHub wurde erfolgreich über den vorgesehenen Tool-Freigabeweg mit normaler
Proxy-/TLS-Konfiguration abgeglichen.

Ein sauberer Archivexport der Basis enthält Umsetzung und Tests. Die ältere
veränderte Original-Arbeitskopie und ihr tatsächlicher Index bleiben erhalten;
der spätere Commit verwendet einen getrennten temporären Index. JavaScript-,
Unicode-/RegExp-Code, gemeinsame Architektur-/Fuzzing-Dokumentation, Workflows,
Rohdaten und Datengeneratoren liegen außerhalb des Pakets.

## 2. Normative Bedingungen und Grenzen lesen

Grundlage ist der tatsächlich gelesene WHATWG-WebIDL-Quellstand
[`296213a1d9c8293850295c6e77d3b13dce8681a9`](https://github.com/whatwg/webidl/blob/296213a1d9c8293850295c6e77d3b13dce8681a9/index.bs),
insbesondere [PutForwards](https://webidl.spec.whatwg.org/#PutForwards),
[Names](https://webidl.spec.whatwg.org/#idl-names), Interface-/Mixin-Regeln und
die Form ExtendedAttributeIdent: `identifier "=" identifier`.

| Bedingung | Geprüftes Verhalten |
| --- | --- |
| PutForwards nimmt einen Identifier | genau Name, Gleichheitszeichen und Identifier-Token |
| Quelle ist ein reguläres readonly-Attribut | Operationen, statische Attribute, Namespaces und andere Listenpositionen werden abgelehnt |
| Quelltyp ist ein Interface | gewöhnliches nicht-nullable Interface, nach Alias-/Annotationsauflösung |
| Zielname bezeichnet ein Attribut auf dem Zielinterface | lokale Member, Includes und Vorfahren werden berücksichtigt |
| Weiterleitungsketten sind azyklisch | Selbst-, gegenseitige, geerbte und Mixin-Zyklen werden abgelehnt |
| Kein Replaceable/LegacyLenientSetter und kein Promise-Attribut | die vorhandene Memberattribut-Stufe behält ihre spezifischen Diagnosen |

Identische wiederholte Identifierargumente sind idempotent; verschiedene
Argumente auf derselben Liste sind mehrdeutig und werden abgelehnt. Ein String,
Stern, Klammerliste, Aufruf oder Schlüsselwort ist kein Identifierargument.
Der Attributwert bleibt der wörtliche Identifier-Tokenwert; deklarierte Member-
Namen werden wie bisher nach der Namensregel unescaped. Namen in undurchsichtigen
Attributinhalten erzeugen keine Weiterleitung.

Das Ziel muss ein Attribut sein, keine Operation oder Konstante. Die Suche
verwendet den nächsten benannten Member: eigene Deklarationen und Includes vor
dem Vorfahren. Ein nicht-attributartiger lokaler Member verdeckt daher einen
namensgleichen geerbten Attributtreffer. Eigene/Mixin-Namenskonflikte prüft
bereits die vorherige Memberstufe.

Für ein terminales Ziel erfindet der Prüfer kein zusätzliches Verbot von readonly
oder static: Der gelesene PutForwards-Abschnitt verlangt ein Attribut B und
beschränkt diese Zieldeklaration dort nicht weiter. Ob die spätere tatsächliche
JavaScript-Zuweisung gelingt oder eine Ausnahme wirft, bleibt Laufzeitsemantik.
Insbesondere ist dies keine Zusage über erfolgreiche Schreibbarkeit.

## 3. Echte Listen parsen und Quelldeklarationen zuordnen

`types/forwards/syntax.rs` liest die im Lowering bereits vorgemerkten nichtleeren
ExtendedAttributeList-Produktionen. Es durchsucht nicht nochmals den vollständigen
Syntaxbaum. Ein iterativer Tokenbesuch erkennt den exakten Namen PutForwards
und höchstens drei Tokens der Identifierform; ein viertes Token ergibt ForwardForm.
Unbekannte Namen und ihre Inhalte bleiben opaque.

Eine temporäre Map ordnet jede erkannte Liste ihrem Argument und ihrer realen
Quellposition zu. Eigene Interface-/Mixin-Member entnehmen ihre Annotation aus
dieser Map. Reste an Typen, Argumenten, Definitionen oder Includes ergeben
ForwardPlacement. Mixins werden als Interface-Vorlagen geprüft, auch wenn eine
Vorlage noch keinen Host besitzt.

Die bisherige Typstufe liefert bereits Nullable-/Interface-Kategorien. Ein
separater, flacher Grundtypvektor löst nur Typedef- und Annotationskanten einmal
auf. Nullable-, Union- und Containerhüllen werden nicht fälschlich entfernt.
So bleibt ein nullable Interface ein unzulässiger Quelltyp; Callback-Interfaces
werden ebenfalls nicht zu gewöhnlichen Interfaces umgedeutet.

## 4. Namen mit begrenztem Memo auflösen

`forwards/resolve.rs` indiziert je Interface/Mixin dessen eigene benannte Member.
Mixin-Namen werden nicht für jeden Host kopiert. Eine Anfrage `(Interface, Name)`
prüft eigene Namen, Includes und danach iterativ die Eltern. Ergebnisse werden
für alle tatsächlich besuchten Vorfahren gespeichert; gemeinsame Suffixe werden
bei späteren Anfragen nicht erneut durchlaufen. Das Ergebnis enthält den echten
Member der Ursprungsquelle, keine erfundene Kopie am jeweiligen Host.

Neu ist `types::Limits::forward_lookups`, standardmäßig 200.000, mit
`Limit::ForwardLookups`. Die Quote zählt gespeicherte und bereits vorgemerkte
Anfragen gemeinsam, bevor ein weiterer Pfadeintrag angelegt wird. Sie gilt über
alle Forward-Deklarationen des Aufrufs. Ohne PutForwards wird sie nicht benötigt;
Null ist in solchen Quellen zulässig. Ein erschöpftes Limit ist ein Hostlimit,
kein fehlender Zielname. Vollständige Struct-Literale für Types-Limits erhalten
das neue Feld; vorhandene `..Limits::default()`-Nutzer bleiben unverändert.

Alle WebIDL-Fuzz-Modelle mit expliziten Limits erhalten `forward_lookups: 4096`.
Diese Änderung ist eine Quotenanpassung im WebIDL-Harness; JS-Code, Zielliste
und Läufer bleiben unverändert. Die zusätzliche mechanische Lintkorrektur im
bestehenden Code-Cache-Harness wird in Schritt 7 beschrieben.

## 5. Deklarationsgraph und Zyklen ohne Expansion prüfen

Jede Forward-Quelldeklaration wird genau einmal als Knoten geführt. Ihr Nachfolger
hängt ausschließlich von ihrem fest deklarierten Interface-Typ und Zielnamen ab,
nicht vom Host, der ein Mixin oder einen Vorfahren verwendet. Ein Treffer auf
einem weiteren Forward-Attribut ergibt eine Kante; ein sonstiges Zielattribut
beendet die Kette.

Damit ist ein deklarationsbasierter Zyklustest ausreichend: Wird dieselbe
Quelldeklaration erneut erreicht, ist auch ihr nächster konkreter Zielzugriff
identisch. Eine unendliche Wiederholung erreicht somit spätestens im nächsten
Schritt dasselbe Attribut auf demselben Zielinterface. Umgekehrt wiederholt
jede zyklische konkrete Kette auch eine Deklaration. Mixin-/Vererbungsbäume
müssen daher nicht in Host×Member-Knoten expandiert werden.

Der Test verwendet einen dichten Kantenvektor, Farben und einen flachen Pfad.
Bereits abgeschlossene gemeinsame Enden sind keine Zyklen. Keine Rust-Rekursion,
Aliasbaumkopien oder rekursiv besessenen Graphknoten entstehen; auch Drop bleibt
flach. Sämtliche Token-, Member-, Alias-, Such-, Eintrags- und Graphbesuche
belasten das bestehende gemeinsame Restbudget.

| Diagnose | Bedeutung und Position |
| --- | --- |
| ForwardForm | falsche Identifierform; Annotation |
| ForwardDuplicate | verschiedene Argumente auf derselben Liste; weitere Annotation |
| ForwardPlacement | falscher Kontext; Annotation |
| ForwardReadonly | Quelle ist nicht readonly; Attributname |
| ForwardType | Quelle hat keinen passenden Interface-Typ; tatsächliche Typverwendung |
| ForwardTarget | nächster benannter Treffer fehlt oder ist kein Attribut; Annotation |
| ForwardCycle | erneut betretene Weiterleitungsdeklaration; deren Ursprungsannotation |

Vorherige semantische Prüfungen behalten Vorrang. Insbesondere bleiben
MemberAttributeConflict und MemberAttributePromise aus der bestehenden Stufe
erhalten. Auch bei spätem Fehler, Quote oder Cancel wird kein Types-Teilergebnis
zurückgegeben. Das öffentliche Types-Modell wird noch nicht zum Binding-Generator;
die aufgelösten Prüfmemos werden nicht als vollständige Binding-Metadaten exportiert.

## 6. Regressionen, unabhängige Modelle und Seeds ergänzen

22 neue WebIDL-Tests prüfen Kontext-/Typ-/Formregeln, Partials, Aliasnamen,
Vererbung, Mixins, verdeckte Namen, Konflikte, fehlende und nicht-attributartige
Ziele, Selbst-/Mehrfachzyklen, gemeinsame Enden, Dateipositionen und Quoten.
Die alte Scope-Regression erwartet jetzt ForwardTarget beziehungsweise ForwardCycle
anstelle einer erfolgreichen unvollständigen Prüfung. Kein alter Test wird
entfernt oder in eine allgemeine Fehlerakzeptanz umgewandelt.

Ein Lookup-Quotentest prüft Null ohne Forward, Null/zu wenig mit Forward sowie
exakt zwei benötigte Anfragen. Der Budgettest besteht mit der gemessenen genauen
Quote und scheitert einen Schritt darunter; externes Cancel bleibt Hostabbruch.
Stresstests auf 1 MiB Stack prüfen 3.000 Weiterleitungsglieder unter 2.000.000
Typschritten und 2.000 Anfragen über gemeinsame Vorfahren unter derselben Quote.
Der zweite Fall besitzt exakt 2.000 Memo-Plätze und vermeidet quadratische Suche.
Ein neuer CLI-Test prüft drei vollständige Positionsdiagnosen.

Vier neue Fuzz-Orakeltests ergänzen das bestehende WebIDL-Ziel: 512 kleine
Graphparameter-Sätze mit unabhängig berechneter boolescher Matrix-Erreichbarkeit,
256 Vorfahren-/Mixin-/Namenskombinationen, 16 Deklarations-/Formfälle und 64
gemischte Bytefolgen. Die Implementierung verwendet stattdessen Nachfolgerkanten,
Farben und Suchmemos. Je Modell teilen Parser, Index, Member und Typen 120.000
Schritte; Grenzen sind 2 Quellen, 8 KiB Text, 8.192 Syntaxknoten, 1.024 Datensätze,
4.096 Memberbesuche, 1.024 Typknoten, 2.048 Kanten, 16 Dictionary-Knoten,
512 Dictionary-Kanten, 8.192 Unionbesuche, 32 Interfaces und je 4.096 Vergleichs-
beziehungsweise Forward-Lookup-Einträge.

Zwölf eigene synthetische Seeds entstehen mit `python3 fuzz/seed_webidl_forwards.py`.
Zwei Läufe und ein leerer Zielordner liefern dieselben Bytes. Alle 401 bisherigen
Seeds der aktuellen Basis bleiben bytegleich; anschließend gibt es 413 insgesamt,
davon 138 für WebIDL. Rohlogs, mutierte Korpora und mögliche Sicherheitsfunde
bleiben nach [SECURITY.md](../SECURITY.md) und [fuzzing.md](fuzzing.md) privat.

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

Der unveränderte Code-Cache-Harness der Basis enthielt `chunks_exact(3)`, das
die vorhandene Clippy-Version mit -D warnings ablehnt. Seine Bytegleichheit zur
Basis wurde vor der Korrektur geprüft. Die Iteration verwendet nun
`as_chunks::<3>().0.iter()`; unvollständige Reste und MAX_CHANGES werden wie zuvor
behandelt. Dies ist eine einzeilige Fuzz-Werkzeugkorrektur am abgeschlossenen
Code-Cache-Schritt, keine Änderung der Engine oder an Claudes M2/16-Code.
Die Code-Cache-Harness-Tests werden nach dieser Anpassung gezielt wiederholt.

| Prüfung | Lokales Ergebnis |
| --- | --- |
| Workspace außerhalb mb-js | 885 Tests bestanden |
| Darin WebIDL / CLI | 245 / 14 Tests bestanden |
| Neu gegenüber Basis | 22 WebIDL-Tests und 1 CLI-Test mit 3 Diagnosen |
| Fuzz-Library | 129 Tests bestanden, darunter 4 neue Modelltests |
| WebIDL-Fuzz-Modelltests | 36 bestanden |
| Code-Cache-Harness nach der mechanischen Lintkorrektur | 2 Tests bestanden |
| Python-Fuzz-Läufer | 7 bestanden |
| Linux-Clippy, Windows-Cross-Clippy, Fuzz-Clippy | jeweils mit -D warnings bestanden |
| Beide Formatprüfungen | bestanden |
| Generatoren / Abhängigkeitswächter | alle 6 Tabellen aktuell, keine neue externe Abhängigkeit |
| M1-Referenzen / Fenster-Selbsttest | 398/398, keine einfarbigen Flächen; alle 10 Messpunkte stimmen |
| ASAN/libFuzzer-Build | alle 25 Ziele gebaut; __asan_init im WebIDL-Binary geprüft |
| WebIDL, 30 s, Seed 1 | 1.877 Ausführungen, 268 MiB Spitzen-RSS |
| WebIDL, 30 s, Seed 2 | 1.943 Ausführungen, 429 MiB Spitzen-RSS |

Zusammen 3.820 Ausführungen ohne Fund in diesen beiden begrenzten Läufen,
ohne Zusage allgemeiner Fehlerfreiheit. Der tatsächliche CLI-Lauf mit den
oben genannten Dateien endet mit Exitcode 1 und der erwarteten Diagnose
`api.idl:1:16: ForwardTarget`.

Offline-Workspace-/Fensterprüfungen verwenden den vorgesehenen Tool-Freigabeweg
für lokale Unix-Sockets. Die ASAN-Läufe nutzen denselben Weg für die abschließende
LeakSanitizer-Prozessinspektion außerhalb der Sandbox-Sperre. Keine Tests,
Sanitizer oder Kernel-Schutzfunktionen werden abgeschaltet. Vollständige native
Plattform-/JavaScript-/Test262-Prüfungen bleiben GitHub-CI; lokal wird kein
bestandener JS-Gesamtlauf behauptet. Der shellbasierte testharness.js-Läufer ist
Claudes bestehende Arbeit und wird hier nicht als neu implementiert dargestellt.

## 8. Commit und Veröffentlichung kontrollieren

Der endgültige Commit wurde mit `core.autocrlf=true` und `core.eol=crlf`
frisch ausgecheckt. Neue Rust-Dateien enthalten dort CRLF; alle sechs generierten
Tabellen bleiben gemäß .gitattributes LF. Tabellencheck, beide Formatprüfungen
und alle 259 WebIDL-/CLI-Tests bestanden.

Geprüfter Export und Git-Blobs müssen für jede geänderte Datei bytegleich sein.
Vor Upload werden Main und offene PR-Dateien erneut auf Paralleländerungen
geprüft. Remote-Branch und PR-Head müssen auf den geprüften Commit zeigen.
Original-Arbeitskopie und echter Index bleiben unverändert. Ein separater
Git-Index dient dem Commit; private Fuzz-Daten werden nicht aufgenommen.

Branch: `codex/m2-webidl-forwards`. Laufende GitHub-Prüfungen werden als laufend
angegeben; vor Abschluss der Remote-CI wird kein Merge behauptet. Windows-GNU-
Cross-Clippy und CRLF-Checkout unter Linux ersetzen keinen nativen Windows-Test.

## 9. Übergabe und weitere M2-Aufgaben

Claude kann insbesondere Identifierform und wörtliche Argumentwerte, Namens-
verdeckung, terminale readonly-/static-Ziele, Vererbungs-/Mixin-Auflösung und
den Beweis der deklarationsbasierten Zyklusprüfung abgleichen. Die tatsächlichen
JavaScript-Get-/Set-/Ausnahmealgorithmen und deren Budgets bleiben Aufgaben der
Bindings; gültige Deklarationen garantieren keine erfolgreiche Zuweisung.

Die [Kontextattribute SecureContext/CrossOriginIsolated/Unscopable](m2-webidl-context.md)
werden inzwischen geprüft. [Global-Deklarationen und Namen](m2-webidl-global.md) sind inzwischen ergänzt.
Der zusätzliche [Exposed-Modus](m2-webidl-exposure.md) ist ebenfalls ergänzt.
Weitere offene WebIDL-Schritte sind die übrigen
Legacy-Attribute, vollständige Attribut-Metadaten und effektive Overload-Sets.
Danach benötigt der Binding-Generator Argumentauswahl, Konvertierung, Ausnahmen,
Prototypen und GC-/Host-Anbindung. DOM-Bindings, Ereignisschleife, Skripte im
Dokument und WPT/testharness.js dort bleiben weitere M2-Aufgaben. Dieses Paket ist abgegrenzte Vorarbeit für M2; unveröffentlichte M2/16-
Änderungen sind vor einer Integration abzugleichen. M2 bleibt offen.

Aktueller Anschluss: [sieben Legacy-Prüfungen und Originalmetadaten](m2-webidl-legacy.md)
sind inzwischen ergänzt; der [Arbeitsweg zu M5](weg-zu-m5.md) ordnet die weiteren
Abnahmekriterien ein. Historische Prüfergebnisse dieses Protokolls bleiben unverändert.
