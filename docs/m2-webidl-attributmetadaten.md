# A1: deklarierte WebIDL-Attribut-Metadaten

Dieses Paket ergänzt die vorhandenen Form-/Anbringungsprüfungen um einen
begrenzten, deterministischen Metadatenleser. Er erhält die 25 Extended Attributes
des gelesenen WebIDL-Standards mit Originalpositionen und strukturierten Werten.
Unbekannte Namen bleiben opaque und können ausdrücklich abgelehnt werden.
Es entstehen keine Bindings, Realm-Freigaben oder JavaScript-Konvertierungen.

## 1. Auftrag, Integrationsbasis und Zuständigkeiten abgleichen

Die Arbeitsaufnahme folgt dem Plan von Matthias vom 30.11.2026: A0 aktualisiert
zunächst nur den [Arbeitsweg zu M5](weg-zu-m5.md); A1 ergänzt Attribut-Metadaten,
A2 danach Overload-Typregeln und Konvertierungen. Bereits vorbereitete A2-Dateien
bleiben getrennt und werden nicht in dieses Paket aufgenommen.

Basis ist Main `77dab6431c4dbef4d2dd3bd1ac22bc8f9f786f66`. Bei diesem Abgleich waren keine fremden PRs offen.
Vor Veröffentlichung werden Main und alle offenen PR-Dateilisten erneut geprüft.
Höchstens zwei eigene PRs bleiben gleichzeitig offen; Matthias mergt. Die Arbeit
verwendet einen sauberen Archivexport und einen separaten temporären Git-Index.
Ältere Änderungen der Originalarbeitskopie und ihr echter Index bleiben erhalten.

README, Architektur §4.10, Meilensteine und Entscheidungen, SECURITY.md sowie die
bisherigen WebIDL-Protokolle wurden gelesen. JS, Temporal, Renderer, die geteilten
Stand-Abschnitte, fremde Branches und JS-/Temporal-Fuzz-Harnesses werden nicht
geändert. Dieses Paket braucht keine neue Abhängigkeit und keinen neuen Datensatz.

## 2. Spezifikation und vorhandene Prüfungen inventarisieren

Grundlage ist der tatsächlich gelesene WHATWG-WebIDL-Stand
[`296213a1d9c8293850295c6e77d3b13dce8681a9`](https://github.com/whatwg/webidl/blob/296213a1d9c8293850295c6e77d3b13dce8681a9/index.bs),
insbesondere Extended attributes, JavaScript extended attributes und die dort
aufgeführten 25 Abschnitte von AllowResizable bis LegacyWindowAlias.
Die vorhandenen Typ-, Member-, Kontext-, Legacy-, JSON- und Exposure-Prüfungen
bleiben maßgeblich für Anbringung, Konflikte und Bedeutung.

| Gruppe | Verfügbare Metadaten |
| --- | --- |
| 19 argumentlose Marker | AllowResizable, AllowShared, Clamp, CrossOriginIsolated, Default, EnforceRange, NewObject, Replaceable, SameObject, SecureContext, Unscopable, LegacyLenientSetter, LegacyLenientThis, LegacyNoInterfaceObject, LegacyNullToEmptyString, LegacyOverrideBuiltIns, LegacyTreatNonObjectAsNull, LegacyUnenumerableNamedProperties, LegacyUnforgeable |
| Identifier oder Identifierliste | Exposed, Global, LegacyWindowAlias |
| Zusätzlicher Wildcard | nur Exposed=* |
| Einzelner RHS-Identifier | PutForwards, LegacyNamespace |
| Benannte Factory | LegacyFactoryFunction mit Exportnamen und Originalposition; typisierte Signatur weiterhin in Members |

Das Inventar erweitert keine Norm um fremde Attribute. CEReactions, Reflect und
HTMLConstructor sind beispielsweise keine hier unterstützten WebIDL-Attribute.
Sie benötigen vor einer späteren Generatorfreigabe ihre eigenen Regeln aus der
jeweiligen Spezifikation. Alte alternative Schreibweisen wie NamedConstructor
werden nicht stillschweigend in LegacyFactoryFunction umbenannt.

## 3. Originale Attributlisten einmal und ohne Hostkopien erfassen

Das neue öffentliche Modul mb_webidl::metadata liest echte, nichtleere
ExtendedAttributeList-Produktionen des Namensindex. Eine geordnete Map verwendet
(source, NodeId) als Schlüssel. Members und Types enthalten bereits die originalen
Attributlisten-IDs; Metadata::at kann diese ohne neue synthetische Member verbinden.
Factory-Argumente behalten dieselbe Quelle und dieselben Syntaxknoten.

Listen, Attribute und Payloads erhalten ihre Originalspannen. Namen und RHS-Identifier
bleiben aus den Quelltexten geliehen. Es gibt keine Stringkopie je Marker oder Host,
keine HashMap-Reihenfolge und keine Expansion eines Mixins für jedes Include.
Ein Stresstest mit 2.000 Hosts behält genau zwei deklarierte Listen/Attribute.

Die Metadaten beschreiben die einzelne Deklaration. Vererbung, Mixin-Host-Kontext,
Typedef-Assoziationen und Property-Deskriptoren sind Aufgaben des folgenden
Binding-Modells. Die vorhandenen Legacy-/Exposure-APIs und typisierten Factories
bleiben erhalten und müssen dort zusammen mit diesen Listen ausgewertet werden.

## 4. Bekannte Werte strukturieren und unbekannte Inhalte opaque halten

Attribute enthalten einen exakten Namen, Known oder unbekannt, einen Value und
eine Location. Value unterscheidet Marker, Identifier, Identifierliste, Wildcard,
Factory-Exportname und Opaque. Bekannte falsche Formen ergeben Form; sie werden
nicht als vermeintlich unbekannt weitergereicht. RHS-Namen bleiben literal,
einschließlich eines vorhandenen führenden Unterstrichs.

Der Leser erhält Reihenfolge und Wiederholungen. Er verdeckt keine Dublette durch
Sortieren oder Entfernen; die semantischen Prüfungen beurteilen diese weiterhin.
Bei einer Factory liest er nur den Exportnamen und verknüpft über ihre Location
die bereits im Index streng gelesene NamedArgList mit Members::factories. Er
parst oder kopiert die Argumentliste nicht erneut.

Bei Custom=(Clamp,Exposed=*,Nested=(NewObject)) entsteht genau ein unbekanntes,
opaques Attribut. Wörter innerhalb dieses Inhalts aktivieren keine Marker.
require_known liefert am ersten unbekannten Attribut UnknownAttribute; dessen
Position wird beim Sammeln gespeichert, die Prüfung benötigt daher konstante Zeit.
Auch eine vollständig bekannte Liste ist keine allgemeine Generatorfreigabe.

Die Normprüfung fand außerdem eine vorhandene Abweichung: Das frühere
Typfaktum gab jeder Union die Zielmaske null. Damit scheiterte das tatsächliche
Standardbeispiel AllowSharedBufferSource mit [AllowShared] ArrayBufferView.
Die Maske ist jetzt die Schnittmenge aller Gliedmasken. Das ändert nicht die
Kategorie Union; gemischte unpassende Glieder und Container bleiben abgelehnt.
Die Abschnitte ArrayBufferView, BufferSource und AllowSharedBufferSource am
angegebenen Spezifikationsstand wurden dafür tatsächlich gelesen. Zwei neue
Regressionstests verwenden den normativen Typedef und positive/negative
Gliedkombinationen; keine bestehende Erwartung wird geändert. Die bisherige
pauschale Aussage im Typattribut-Protokoll ist entsprechend korrigiert.

## 5. Grenzen, Abbruch und Eigentümerschaft festlegen

| Grenze | Standard |
| --- | --- |
| Gelesene Syntaxknoten aller Quellen | 1.000.000 |
| Gespeicherte nichtleere Listen | 200.000 |
| Gespeicherte Attribute | 400.000 |
| Gespeicherte RHS-Namensreferenzen | 400.000 |
| Zusätzliches Stufenbudget | 5.000.000 Schritte |

Alle Grenzen werden vor Wachstum geprüft. Namen sind Referenzen auf Quellen,
keine zusätzlichen Kopien ihrer Bytes. Der vorgelagerte Index begrenzt weiterhin
Quellbytes und Arena-Größe. Der Leser verwendet einen expliziten Knotenstapel;
Verschachtelung wächst nicht auf dem Rust-Aufrufstapel. Quellknoten und Tokenbesuche
belasten das gemeinsame Budget. Steps, Cancelled, Limit und Form bleiben getrennt.

IDs sind lokal zu ihrem Index; sie dürfen nicht mit einem separat geparsten
Dokument verwechselt werden. Die geborgten Strings benötigen die Originalquellen.
Unveränderliche Leseiteratoren führen nach dem erfolgreichen Sammeln keine neue
Hostarbeit aus; spätere Binding-/Konvertierungsarbeit braucht eigene Budgets.
Ein leerer Index benötigt selbst bei allen Grenzen null keine Phantomliste.

## 6. Ausdrücklichen CLI-Prüfpfad ergänzen

webidl-check erhält --attributes. Die Option aktiviert --exposure und führt nach
Index, Members, Types und Exposure die Metadatenprüfung samt require_known aus.
So akzeptiert der CLI-Pfad weder bloß wohlgeformte, falsch angebrachte Marker noch
ungeprüfte Exposure-Namen. Die normale Teildefinitionsprüfung bleibt möglich.
--overloads kann kombiniert werden; -- schützt weiterhin literale Dateinamen.

```sh
cargo run --locked -p webidl-check -- --attributes globals.idl api.idl
cargo run --locked -p webidl-check -- --attributes --overloads globals.idl api.idl
```

Die Bibliotheksfunktion collect ist bewusst nur ein Formen-/Metadatenleser. Sie
allein prüft keine Anbringung und kein Exposure. Ihr erfolgreicher Namenscheck ist
keine Binding- oder Aufruferlaubnis. Der CLI-Pfad verbindet die vorhandenen Prüfungen;
sein gemeinsames Budget beträgt mit --attributes 60 Millionen Schritte und mit
zusätzlichem --overloads 70 Millionen Schritte.

## 7. Unabhängige Prüfungen und eigene Seeds ergänzen

18 neue Bibliothekstests decken alle 25 Namen und Formen, Original-IDs, Factory-
Verknüpfung, geliehene RHS-Namen, Unicode-/Quellspannen, opake Inhalte, bekannte
Fehlformen, vier Limits, exakte Grenzen und Budgets, Abbruch und leere Eingabe ab.
Ein Test verarbeitet 1.500-fach geschachtelte Factory-/Attributinhalte auf einem
Faden mit 1 MiB Stapel. Zwei CLI-Tests prüfen Optionen und eine quellenübergreifende
UnknownAttribute-Diagnose mit Unicode vor der Attributliste.

Ein neuer eigener Test verwendete zunächst fälschlich object als NewObject-
Rückgabetyp. Er wurde anhand des gelesenen Abschnitts NewObject korrigiert, der
wörtlich interface type oder promise type verlangt; der Test verwendet jetzt das
deklarierte Interface Result. Bestehende Tests und Erwartungslisten wurden nicht
geändert. Diese Korrektur wird auch im PR genannt.

Sechs Fuzz-Modelltests vergleichen eine unabhängig ausgeschriebene Tabelle von
25 Standardfällen und zwei unbekannten Fällen, gemischte und wiederholte Listen,
Fehlformen und eingebettete Marker. Ein zusätzliches unabhängiges Orakel prüft
Buffer-Union-Ziele anhand einer Fünf-Typen-Tabelle; der neue Buffer-Seed erreicht
außerdem den vollständigen WebIDL-Harness. Erfolgreich typisierte rohe Fuzz-Eingaben
nutzen für Metadaten dieselbe verbleibende 75.000-Schritt-Quote. Dort gelten
8.192 Syntaxknoten, 1.024 Listen sowie je 2.048 Attribute und Namensreferenzen.
Der kleine Modellpfad verwendet insgesamt 100.000 Schritte und höchstens 8 KiB
Quelltext. Es werden keine JS-/Temporal-Harnesses verändert.

fuzz/seed_webidl_metadata.py erzeugt 20 eigene synthetische Seeds. Zweimalige
Erzeugung und Erzeugung in einem frischen Verzeichnis ergeben dieselben Bytes;
alle 621 vorhandenen Seeds bleiben unverändert. Insgesamt liegen 641 Seeds vor,
davon 256 für WebIDL. Rohlogs, mutierte Korpora und Artifacts bleiben gemäß
SECURITY.md privat; veröffentlicht werden nur erlaubte Laufzähler.

## 8. Tatsächliche lokale Prüfungen und Grenzen berichten

| Prüfung | Tatsächliches lokales Ergebnis |
| --- | --- |
| Vollständiger Workspace einschließlich mb-js | 1888 Tests bestanden; darin 754 bestandene mb-js-Tests (16 vorhandene Tests sind als ignored markiert) einschließlich der drei Test262-Läufe |
| Nach der abschließenden Union-Korrektur | alle 422 WebIDL- und 26 CLI-Tests erneut bestanden |
| Vollständige Fuzz-Library vor der Union-Korrektur | 173 Tests bestanden |
| Betroffene WebIDL-Fuzz-Tests nach der Korrektur | alle 66 bestanden, darunter sechs neue Metadaten-/Uniontests |
| Linux-/Windows-Ziel-Clippy | jeweils mit -D warnings bestanden |
| Beide Formatprüfungen | bestanden |
| Generatoren / Abhängigkeiten | alle sechs Tabellen aktuell, keine externe Browser-Abhängigkeit |
| Externe Testdaten | alle elf fest gepinnten Sammlungen geprüft |
| Python-Läufer | sieben Tests bestanden |
| M1 / Fenster | 398 Referenzen, keine einfarbigen Flächen; alle zehn Messpunkte stimmen |
| Tatsächliche CLI-Aufrufe | sieben Fälle einschließlich unbekanntem Namen und normativer View-Union bestanden |
| Geändertes WebIDL-Fuzz-Ziel | ASAN-Build; __asan_init im Binary geprüft |
| Abschließender ASAN-Lauf, Seed 1, 30 Sekunden | 417 Ausführungen, 426 MiB Spitzen-RSS; kein Fund in diesem begrenzten Lauf |

Der ursprüngliche ASAN-Lauf vor der Union-Korrektur war ebenfalls erfolgreich;
für die endgültige Typkorrektur wurde gezielt das betroffene WebIDL-Ziel erneut
gebaut und geprüft. Der aktualisierte Buffer-Seed bestand außerdem einen
direkten ASAN-Einzellauf. Renderer und JS-Code wurden dabei nicht geändert.

Die zusätzliche Fuzz-Clippy-Prüfung mit Rust 1.100.1 scheitert am bereits auf
unverändertem Main `77dab6431c4dbef4d2dd3bd1ac22bc8f9f786f66` reproduzierten needless_range_loop in
fuzz/src/runtime/arrays.rs. Dieser JS-Harness gehört zum Tabu-Bereich des neuen
Arbeitsplans. Ein separater Minimalpatch ist vorbereitet, aber ohne ausdrückliche
Ausnahme nicht angewendet; kein Lint wurde unterdrückt. Die reguläre Workspace-
Clippy-Prüfung ist grün. Diese offene Zusatzprüfung wird im PR genannt.

Die stabile Toolchain wurde gemäß Arbeitsplan auf Rust 1.100.1 aktualisiert.
Der vollständige Testlauf einschließlich mb-js wurde bis zu seinem erfolgreichen
Abschluss abgewartet. Die unveränderten, fest gepinnten externen
Testdaten wurden mit tools/testdata geprüft. Native Windows-/macOS-Läufe bleiben CI;
der lokale Windows-Zielbuild ist keine native Windows-Ausführung.

Ein frischer Checkout des Veröffentlichungskommitts mit core.autocrlf=true
und core.eol=crlf wurde geprüft: neue Rust-Dateien sind CRLF, alle sechs generierten
Tabellen LF; Tabellencheck, beide Formatprüfungen und alle 448 WebIDL-/CLI-Tests
bestanden. Der Push erfolgt erst nach diesen tatsächlichen Prüfungen.

## 9. Übergabe und nächstes Paket

A1 liefert deklarierte, quellenbezogene Metadaten und eine ausdrückliche Schranke
gegen unbekannte Namen. Es ersetzt keine fehlende Regel für einen unbekannten
Marker durch einen Kommentar oder ein scheinbar freigebendes Flag. A2 ergänzt als
Nächstes die vorbereitete vollständige strukturelle Overload-Typprüfung und danach
JavaScript-Wertauswahl, Konvertierungen und Defaults. A3 muss die einzelnen
Deklarationen, Assoziationen, Exposure- und Legacy-Metadaten zu einem deterministischen
Binding-Modell verbinden. A4 braucht den vorgeschlagenen DOM-Umfang, Golden Files,
Test-Host und die getrennte Schnittstellenbeschreibung für Claude.

M2 bleibt bis zu Bindings, Skripten im Dokument und der vereinbarten DOM-WPT-Messung
offen. Die spätere M5-Abnahme folgt dem beschlossenen Vergleich mit der besten
großen Engine auf test262.fyi; dieses Paket behauptet keine neue Test262-Quote.
