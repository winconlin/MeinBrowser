# Schnittstelle des Generators zur Binding-Laufzeit

## Geprüfter Laufzeitstand und Zuständigkeit

Gelesen am 1.12.2026: PR #184, Head
[`0caceecb9a2f6f83ebb9c7d04a63ffc747c09e9c`](https://github.com/winconlin/MeinBrowser/tree/0caceecb9a2f6f83ebb9c7d04a63ffc747c09e9c),
dort docs/m2-bindings-laufzeit.md, crates/mb-js/src/platform.rs und
crates/mb-js/src/platform/idl.rs. Solange der PR offen ist, bezeichnet diese Datei
jenen tatsächlich gelesenen Stand. Vor Generator-Code wird der dann aktuelle
Main-/Laufzeitstand erneut geprüft.

Claude pflegt mb_js::platform, die ersten Bindings von Hand und die für 17d
benannten DOM-Algorithmen. Codex erstellt das WebIDL-Modell und den Generator.
Der Ersatz der Bindings von Hand braucht den von Matthias verlangten eigenen PR
und eine vorherige Rückfrage; diese Datei nimmt den Ersatz nicht vorweg.

## Zahlen und Zeichenketten: Modell und späterer Aufruf

Die vorbereiteten Zahlen-/UTF-16-Konvertierungskerne werden als separates
Codepaket vorgelegt. Sie modellieren die Semantik nach bereits erfolgtem
ToNumber/ToString. Erzeugte
Behaviour-Funktionen rufen die vorhandenen Laufzeitkonverter auf; so bleiben
beobachtbare JS-Aufrufe, Ausnahmen und Wurzeln beim Agenten.

| Modell | Laufzeit in PR #184 | Vertrag |
| --- | --- | --- |
| IntegerMode::Normal | idl::Integer::Wrap | mathematisches Modulo, acht Zieltypen |
| IntegerMode::Clamp / EnforceRange | gleichnamige idl::Integer-Varianten | sichere 53-Bit-Grenzen bei 64 Bit, TypeError für EnforceRange |
| IntegerType | to_byte bis to_unsigned_long_long | Rust-Zieltyp nach IDL, i64/u64 erst beim JS-Rückweg runden |
| float / double | to_float / to_double | endlicher Bereich einschließlich Float-Rundungsüberlauf |
| unrestricted float / double | to_unrestricted_float / to_unrestricted_double | normativer NaN-/Null-Vertrag des Modells |
| DOMString / ByteString / USVString | to_dom_string / to_byte_string / to_usv_string | Heap-String-Handles erhalten, keine verlustbehaftete Rust-String-Brücke |
| LegacyNullToEmptyString | to_dom_string_null_empty | null vor ToString behandeln |

Die Modellausgabe DomString dient der unabhängigen Prüfung und späteren
Rust-DOM-Logik. Ein Generator darf Größen-/Arbeitsgrenzen beim Übergang vom
Heap-String in Rust-Speicher nicht verlieren. Die dokumentierten Funktionen
string_units und scalar_values liefern Vec-Daten ohne Host-Limitparameter;
vor zusätzlichem Ausgabewachstum braucht die spätere Brücke eine mit dem
Agenten abgestimmte Größen-/Abbruchprüfung. Die konkrete Anbindung wird mit
Claude anhand der dann benötigten Bindings beschrieben, ohne eine nicht
vorhandene Laufzeitfunktion als bereits verfügbar auszugeben.

## Bereits aufgelöste Iteratormethode bei Overloads

WebIDL §js-overloads löst bei einem Sequenzkandidaten die Iteratormethode auf,
um den Callable auszuwählen, und verwendet genau diese Methode anschließend
für die Konvertierung. Der gelesene Einstieg idl::to_sequence holt @@iterator
selbst. Ein Generator, der ihn nach der Overload-Auswahl aufruft, würde den
Getter ein zweites Mal ausführen; das verändert die vorgeschriebene Reihenfolge
und kann einen anderen Iterator oder eine zusätzliche Ausnahme erzeugen.

Benötigt wird deshalb ein Laufzeit-Einstieg, der den gerooteten Eingabewert,
die bereits gerootete Methode, Scope und Elementkonvertierung übernimmt und die
Sequenzkonvertierung ohne erneutes GetMethod ausführt. Ausnahmen, Elementreihenfolge
und Abbruch-/Größengrenzen bleiben erhalten. Asynchrone Sequenzen brauchen ihren
eigenen dokumentierten Vertrag; sie werden nicht über einen vermuteten synchronen
Einstieg ausgegeben. Der genaue neue Funktionsname wird von Claude festgelegt.

Diese Anforderung folgt aus dem tatsächlich gelesenen Normalgorithmus und dem
gepinnten WPT sequence-conversion.html: unter anderem URLSearchParams verlangt
bei der Auswahl zwischen sequence<sequence> und record genau einen @@iterator-
Getter-Aufruf. Der eigene Ablauf-/Test-Host muss einen solchen Methoden-Token
bis zur Konvertierung erhalten; er ersetzt keine reale JS-Implementierung.

## Tabellen und Funktionsform für A3/A4

Der Generator liefert static Interface-, Attribute-, Constant- und Builtin-
Tabellen sowie Behaviour-Funktionen. Namen, length, Getter-/Setter-Namen,
Vererbung und Property-Deskriptoren kommen aus dem geprüften Modell. Für
Operationen bleibt ein Eintrag pro Name; die Funktion führt die Overload-Auswahl
und Umwandlungen in Normreihenfolge aus. Die Reihenfolge darf nicht versehentlich
durch alphabetische BTreeMap-Iteration ersetzt werden: Schnittstellenmitglieder
folgen der gelesenen IDL-/Laufzeitregel, Dictionary-Mitglieder der normativen
lexikographischen Reihenfolge innerhalb ihrer Vererbungsstufe.

this_object prüft den Empfänger; Konstruktoren benutzen require_new_target und
create_platform_object_for. create_platform_object und create_global_object
verwenden Realm und Schnittstellentabelle. Fehler gehen über throw_type_error
bzw. throw_dom_exception; Werte über Scope/Local und die verfolgten Hostplätze.
Kein veränderbarer DOM-/Heap-Borrow darf einen beobachtbaren JS-Aufruf überleben.
Wrapper-Lebensdauer bis zum Realm-Ende ist im gelesenen Laufzeitdokument als
Entscheidung vom 1.12.2026 festgehalten; der Generator ändert diese Entscheidung
nicht. Übersetzungsprüfungen gegen platform folgen nach Merge von #184.

## Noch benötigte Fähigkeiten und klare Schranken

Der gelesene Laufzeitstand beschreibt fehlende Konverter für Unions, Promise,
record, Puffertypen und Enumerationen sowie fehlende Tabellen-/Objektunterstützung
für Callback-Schnittstellen, Namespaces, iterable/maplike/setlike, Legacy-
Factories/-Aliasse und Legacy-Plattformobjekte. A3 kann diese Unterschiede
modellieren; der Generator muss fehlende Fähigkeiten ausdrücklich melden.
Die bestehende Constant-Tabelle trägt f64-Zahlen. Für gültige boolean-Konstanten
braucht der allgemeine Generator eine passende Wertdarstellung; bool darf nicht
stillschweigend als 0.0/1.0 ausgegeben werden. Vor Anforderung einer Erweiterung
wird der konkrete DOM-/IDL-Umfang benannt.

Matthias hat am 30.11.2026 vorübergehend ausdrückliche Nicht-unterstützt-Meldungen
für ungeklärte symbol- und getrennte ArrayBuffer-/SharedArrayBuffer-Overload-
Auswahlfälle erlaubt. Das ändert keine strukturelle Unterscheidbarkeitsregel.
Unbekannte Extended Attributes und andere fehlende Fähigkeiten erhalten ebenso
keine Generatorfreigabe. Dieses Dokument behauptet keine fertigen Bindings,
keinen DOM-WPT-Lauf und keinen abgeschlossenen M2.
