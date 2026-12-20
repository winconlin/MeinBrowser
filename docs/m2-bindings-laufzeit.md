# M2: Laufzeit für Plattformobjekte und Bindings (Schritt 17a)

`mb_js::platform` ist die Laufzeit, auf der die Bindings des Browsers
sitzen: Schnittstellen- und Prototypobjekte nach WebIDL, Plattformobjekte
mit Plätzen für den Host, die Markenprüfung, das globale Objekt mit
[Global], DOMException und die Umwandlungen von JavaScript-Werten in
WebIDL-Typen. Sie ist der erste Teil von „Skripte im Dokument“
(Schritt 17). Die ersten Bindings schreibt Claude ab 17d von Hand in
`crates/mb-web/src/bindings/` ([m2-dom-bindings.md](m2-dom-bindings.md)); später erzeugt der Generator aus
`mb-webidl` dieselben Tabellen und Funktionen. Dieses Dokument beschreibt,
was ein Binding braucht, damit der Generator genau das ausgeben kann.

Grundlage ist WebIDL Abschnitt 3 („JavaScript binding“), derselbe
Quellstand wie beim [Parser](m2-webidl-parser.md).

## Bausteine

| Baustein | Wo | Zweck |
|---|---|---|
| `Interface` | `platform.rs` | Feste Tabelle einer Schnittstelle: Name, Eltern, Schnittstellenobjekt, Konstanten, Attribute, Operationen, statische Mitglieder, `unscopables`, `global`, `exception` |
| `Attribute`, `Constant` | `platform.rs` | Einträge der Tabelle |
| `Indexed`, `Named` | `platform.rs` | Getter für Indizes und Namen; ihre Objekte haben eigene interne Methoden (`object/legacy_platform.rs`, seit 17d) |
| `ObjectClass::Platform` | `heap/cells.rs` | Objektart mit vier internen Feldern: Nummer der Schnittstelle, dann `SLOTS` = 3 Plätze für den Host |
| `Host::create_global_object` | `host.rs` | Hook, mit dem der Host das globale Objekt eines neuen Realms selbst anlegt |
| `idl` | `platform/idl.rs` | Umwandlungen nach Abschnitt 3.2 |
| `DOM_EXCEPTION` | `platform/dom_exception.rs` | DOMException als gewöhnliche Schnittstelle der Laufzeit |
| `PairGetter`, Iteratoren | `platform.rs`, `platform/pair_iterator.rs` | `iterable<K, V>` mit seinen Iteratoren (seit 20d-2b) |
| `Setlike`, `create_set_entries` | `platform.rs`, `platform/setlike.rs` | `setlike<T>` und `readonly setlike<T>` mit den Einträgen als Set (seit 22d-1) |
| Puffer und Promises | `platform/buffer_source.rs` | `BufferSource` annehmen, `ArrayBuffer` und `Uint8Array` anlegen, Promises als Ergebnis (seit 20d-2b); `AllowSharedBufferSource` und `[AllowShared] Uint8Array` (seit 21b) |

Eine Schnittstelle ist eine `static`-Tabelle wie die eingebauten Funktionen
(`Builtin`). Der Agent nummeriert sie beim ersten Gebrauch nach ihrer
Adresse. Je Realm entstehen Schnittstellen- und Prototypobjekt beim ersten
Zugriff, die der Vorfahren mit; dabei läuft kein JavaScript, also merkt
kein Skript, wann es geschieht.

## Was der Generator je Schnittstelle ausgibt

Für

```webidl
[Exposed=Window]
interface Beispiel : Basis {
  constructor(DOMString text);
  const unsigned short EINS = 1;
  readonly attribute DOMString text;
  attribute long zahl;
  [LegacyUnforgeable] readonly attribute boolean echt;
  undefined tu(long wert);
  static Beispiel neu();
};
```

entsteht:

```rust
static OBJECT: Builtin = Builtin { name: "Beispiel", length: 1, constructor: true, behaviour: construct };
static TEXT: Builtin = Builtin { name: "get text", length: 0, constructor: false, behaviour: get_text };
static GET_ZAHL: Builtin = Builtin { name: "get zahl", length: 0, constructor: false, behaviour: get_zahl };
static SET_ZAHL: Builtin = Builtin { name: "set zahl", length: 1, constructor: false, behaviour: set_zahl };
static ECHT: Builtin = Builtin { name: "get echt", length: 0, constructor: false, behaviour: get_echt };

static ATTRIBUTES: [Attribute; 3] = [
    Attribute::readonly("text", &TEXT),
    Attribute::writable("zahl", &GET_ZAHL, &SET_ZAHL),
    Attribute { name: "echt", getter: &ECHT, setter: None, unforgeable: true },
];
static OPERATIONS: [Builtin; 1] = [Builtin { name: "tu", length: 1, constructor: false, behaviour: tu }];
static STATIC_OPERATIONS: [Builtin; 1] = [Builtin { name: "neu", length: 0, constructor: false, behaviour: neu }];
static CONSTANTS: [Constant; 1] = [Constant { name: "EINS", value: 1.0 }];

pub static BEISPIEL: Interface = Interface {
    parent: Some(&BASIS),
    constants: &CONSTANTS,
    attributes: &ATTRIBUTES,
    operations: &OPERATIONS,
    static_operations: &STATIC_OPERATIONS,
    ..Interface::new("Beispiel", &OBJECT)
};
```

Regeln für die Tabelle:

- `object.name` ist der Name der Schnittstelle und `object.constructor` ist
  immer `true`, auch ohne Konstruktor. `length` ist die kürzeste Liste von
  Argumenten des Konstruktors, ohne Konstruktor 0. Eine Schnittstelle ohne
  Konstruktor nimmt `behaviour: illegal_constructor`.
- Getter heißen `get name`, Setter `set name` mit `length` 1, wie
  `Function.prototype.toString` und `name` es verlangen.
- `length` einer Operation ist die kürzeste Liste ihrer Argumente
  (Abschnitt 3.7.7). Overloads gibt es in der Tabelle nicht: Eine
  Operation mit Overloads ist ein Eintrag, dessen Funktion selbst nach der
  Zahl und den Typen der Argumente wählt (*overload resolution algorithm*).
- Die Reihenfolge der Einträge ist die der IDL-Datei. Die Laufzeit
  definiert in der Reihenfolge Attribute, Operationen, Konstanten,
  `constructor`, `@@toStringTag`.
- `mixin_attributes` (seit 18a) sind die Attribute aus Mixins, je Mixin
  eine Tabelle, in der Reihenfolge der `includes`. Sie kommen nach den
  eigenen Attributen, beim [Global] ebenso an das globale Objekt. Eine
  Tabelle wie die von GlobalEventHandlers gehört zu genau einer
  Schnittstelle, weil ihre Funktionen deren Marke prüfen; Schnittstellen
  mit demselben Mixin haben also je eine eigene Tabelle.
- Konstanten sind Zahlen (`f64`); `boolean`-Konstanten gibt es in der
  Plattform nicht.
- `compile_event_handler` (seit 18b) übersetzt den Rumpf eines
  Ereignishandlers aus einem Inhaltsattribut zu einer Funktion: Quelltext
  `function NAME(PARAMETER) {` mit Rumpf, gelesen wie bei
  CreateDynamicFunction erst allein, nicht strikt ohne `"use strict"`, mit
  den Arbeitsschritten von `Function`. Der Bereich ist die globale
  Umgebung und darum je ein Kontext wie bei `with` für die übergebenen
  Objekte, von außen nach innen; der Übersetzer löst freie Namen darüber
  dynamisch auf, mit @@unscopables. Ein Rumpf, der sich nicht lesen lässt,
  wirft einen SyntaxError, den der Host meldet.
- `global: true` bei [Global], `exception: true` nur bei DOMException und
  Schnittstellen, die von ihr erben, ohne eigene Elternschnittstelle.
- `unscopables` sind die Namen der Mitglieder mit [Unscopable] in der
  Reihenfolge der IDL-Datei, auch die aus Mixins wie `ParentNode` (seit
  17d). Ist die Liste nicht leer, bekommt der Prototyp @@unscopables: ein
  Objekt ohne Prototyp mit jedem Namen auf *true*, selbst nicht
  schreibbar, nicht aufzählbar und konfigurierbar (Abschnitt 3.7.3).

## Die Funktionen eines Bindings

Jede Funktion hat die Form von `Behaviour`:

```rust
fn tu<'s>(agent: &mut Agent, scope: &'s Scope, call: &BuiltinCall<'_, '_>) -> Completion<Local<'s>> {
    let this = this_object(agent, scope, call, &BEISPIEL)?;           // 1. Markenprüfung
    let wert = call.argument(agent, scope, 0);
    let wert = idl::to_long(agent, scope, wert, idl::Integer::Wrap)?;  // 2. Argumente der Reihe nach
    let knoten = slot(agent, scope, this, 0);                          // 3. Arbeit mit den Plätzen
    // … Algorithmus der Spezifikation …
    Ok(idl::undefined(agent, scope))                                   // 4. Ergebnis
}
```

- **Markenprüfung:** `this_object(agent, scope, call, &SCHNITTSTELLE)`
  nimmt bei *null* und *undefined* das globale Objekt des Realms der
  Funktion (`call.realm`) und wirft TypeError, wenn das Objekt die
  Schnittstelle nicht implementiert. Statische Mitglieder prüfen `this`
  nicht.
- **Argumente:** `call.argument(agent, scope, i)` gibt *undefined* für
  fehlende Argumente. Ein fehlendes Pflichtargument wirft TypeError, bevor
  irgendein Argument umgewandelt wird (Abschnitt 3.7.7, Schritt 2 der
  *overload resolution*). Optionale Argumente mit Vorgabewert prüfen
  *undefined* selbst.
- **Plätze:** `slot` und `set_slot` lesen und schreiben die drei Plätze.
  Was in welchem Platz steht, legt der Host fest; mb-web legt dort etwa die
  Nummer eines Knotens ab. Die Plätze sind Werte des Heaps, der Garbage
  Collector verfolgt sie.
- **Fehler:** TypeError mit `throw_type_error(agent)`, DOMException mit
  `throw_dom_exception(agent, scope, call.realm, "NotFoundError",
  "Meldung")`. Der Realm ist der aktuelle, also der der Funktion.
- **Konstruktor:** `require_new_target(agent, call)?` zuerst, dann die
  Argumente umwandeln, dann `create_platform_object_for(agent, scope, call,
  &SCHNITTSTELLE, &[plätze])`. Das holt den Prototyp aus new.target, mit
  dem Prototyp der Schnittstelle im Realm von new.target als Rückfall
  (Abschnitt 3.7.1, *internally create a new object implementing the
  interface*). Unterklassen in JavaScript funktionieren damit.
- **Objekte des Hosts:** `create_platform_object(agent, scope, realm,
  &SCHNITTSTELLE, &[plätze])` legt ein Objekt mit dem Prototyp der
  Schnittstelle in `realm` an, etwa den Wrapper eines Knotens.
- **Arbeit in Rust:** `agent.spend_host_steps(n)?` bezahlt Arbeit des
  Hosts aus der Quote der Task, etwa einen Durchlauf durch einen großen
  Baum. `agent.host_steps_remaining()` sagt, wie viel noch geht; so kann
  ein Binding einem Algorithmus mit eigenem Budget (etwa dem Abgleich von
  Selektoren) genau den Rest geben und danach bezahlen, was er verbraucht
  hat.
- **Folgen:** Eine `sequence<T>` als Ergebnis wird mit
  `mb_js::operations::create_array_from_list` zum Array im aktuellen
  Realm (Abschnitt 3.2.27).

## Umwandlungen (`platform::idl`)

| WebIDL | Funktion | Bemerkung |
|---|---|---|
| `byte` … `unsigned long long` | `to_byte`, `to_octet`, `to_short`, `to_unsigned_short`, `to_long`, `to_unsigned_long`, `to_long_long`, `to_unsigned_long_long` | `Integer::Wrap`, `Integer::EnforceRange`, `Integer::Clamp` für die erweiterten Attribute; `convert_to_int` ist ConvertToInt aus 3.2.4.9 |
| `boolean` | `to_boolean` | |
| `double`, `unrestricted double` | `to_double`, `to_unrestricted_double` | `double` wirft TypeError bei NaN und ±∞ |
| `float`, `unrestricted float` | `to_float`, `to_unrestricted_float` | runden auf `f32` wie IEEE 754 |
| `DOMString` | `to_dom_string`, `to_dom_string_null_empty` | Letzteres für [LegacyNullToEmptyString] |
| `USVString` | `to_usv_string` | einzelne Surrogate werden U+FFFD (`scalar_values`) |
| `ByteString` | `to_byte_string` | TypeError bei Einheiten über 0xFF |
| `object` | `to_object_value` | TypeError, wenn kein Objekt |
| Callback-Funktion | `to_callback_function` | mit [LegacyTreatNonObjectAsNull] |
| `sequence<T>` | `to_sequence(agent, scope, wert, umwandlung)` | über `@@iterator`; die Umwandlung je Element gibt der Aufrufer |
| `sequence<T>` nach einer Auswahl | `to_sequence_from_method(agent, scope, wert, methode, umwandlung)` | mit der Methode für `@@iterator`, die Overloads oder eine Union schon geholt haben, damit der Getter nur einmal läuft (seit 17d) |
| `record<K, V>` | `to_record(agent, scope, wert, schlüssel, umwandlung)` | seit 21a; `K` ist ein Zeichenkettentyp: die eigenen aufzählbaren Eigenschaften in der Reihenfolge von [[OwnPropertyKeys]], erst der Schlüssel, dann Get und der Wert umgewandelt; ein Symbol als Schlüssel wirft, ein Schlüssel, der nach der Umwandlung schon vorkommt, ersetzt den Wert an der alten Stelle |
| Dictionary | `dictionary`, `dictionary_member` | erst prüfen, dann die Mitglieder in lexikographischer Reihenfolge lesen, wie 3.2.17 es vorschreibt; die Reihenfolge erzeugt der Generator |
| `undefined` | `undefined` | |

Zeichenketten aus dem Heap kopiert ein Binding mit
`string_units_charged(agent, wert)`: Es bezahlt zuerst einen
Arbeitsschritt des Hosts je angefangene `UNITS_PER_HOST_STEP` (256)
Codeeinheiten und kopiert erst dann (seit 17d). `string_units` kopiert
ohne zu bezahlen und bleibt für Texte, deren Größe kein Skript bestimmt.
Was in Rust aus der Kopie wächst, begrenzt der Host selbst, in mb-web etwa
`DOM_BYTES`.

Nullable Typen (`T?`) prüft das Binding mit `is_nullish` vor der
Umwandlung. Unions wandelt bisher jedes Binding selbst nach Abschnitt
3.2.24 um (etwa `(boolean or ImportNodeOptions)` in `importNode`).
Puffertypen und `Promise<T>` als Ergebnis gibt es seit 20d-2b
([Paar-Iteratoren und Bytes](#paar-iteratoren-und-bytes-seit-20d-2b));
seit 21a auch `record<K, V>`, seit 21b `AllowSharedBufferSource` und
`[AllowShared] Uint8Array`. Enumerationen prüft jedes Binding selbst
(etwa `endings` an `Blob`). Sie kommen in die Laufzeit, wenn das nächste
Binding sie braucht.

## Indizes, Namen und Iteration (seit 17d)

Eine Schnittstelle mit `getter` für Indizes oder Namen (Abschnitt 3.9,
*legacy platform objects*) trägt in der Tabelle `indexed` oder `named`:

```rust
static INDEXED: Indexed = Indexed { length: anzahl, getter: an_index };
static NAMED: Named = Named { names: namen, getter: mit_namen, unenumerable: true, override_builtins: false };

pub static SAMMLUNG: Interface = Interface {
    indexed: Some(&INDEXED),
    named: Some(&NAMED),
    ..Interface::new("Sammlung", &OBJECT)
};
```

- `length` sagt, wie viele Indizes es gibt (0 bis `length` − 1, wie bei
  allen Sammlungen der Plattform), `getter` liefert den Wert an einem Index
  darunter. `names` liefert die unterstützten Namen in ihrer Reihenfolge,
  `getter` den Wert zu einem Namen oder `None`. Die Funktionen bekommen das
  Objekt, kein `this` aus einem Aufruf, und dürfen kein JavaScript
  ausführen; sie laufen mitten in [[Get]] und den übrigen internen
  Methoden.
- `unenumerable` ist [LegacyUnenumerableNamedProperties],
  `override_builtins` ist [LegacyOverrideBuiltIns].
- Die Objekte haben die internen Methoden aus Abschnitt 3.9: Indizes und
  sichtbare Namen sind eigene Eigenschaften, nur lesbar und
  konfigurierbar. Solange ein Index oder Name unterstützt ist, lässt er
  sich weder definieren noch löschen, und [[PreventExtensions]] gibt immer
  *false*. Ein Name ist sichtbar, wenn ihn weder eine eigene Eigenschaft
  noch die Prototypkette verdeckt (*named property visibility algorithm*).
  So bleibt `length` einer `HTMLCollection` eine Zahl, auch wenn ein
  Element die ID `length` hat.
- `value_iterable: true` ist `iterable<V>` mit Indizes (*value
  iterator*): `entries`, `keys`, `values`, `forEach` und @@iterator sind
  die Funktionen von %Array.prototype%. Eine Schnittstelle mit Indizes und
  einem Attribut `length` bekommt auch ohne `iterable` @@iterator als
  %Array.prototype.values% (Abschnitt 3.7.10.1), etwa `HTMLCollection`;
  seit 20d-2b zählt dazu auch ein `length` aus einem Mixin, etwa an
  `HTMLSelectElement`.
- `pair_iterable: Some(paare)` ist `iterable<K, V>` (seit 20d-2b, siehe
  unten).
- `setlike: Some(&einträge)` ist `setlike<T>` (seit 22d-1, siehe
  unten).
- Woher die Werte kommen, entscheidet der Host über die Plätze. mb-web
  legt für ein lebendes `NodeList` Wurzel und Filter ab, für ein festes
  (`querySelectorAll`) eine interne Zelle des Heaps mit den Nummern der
  Knoten; die verfolgt der Garbage Collector wie jeden Platz.

## Paar-Iteratoren und Bytes (seit 20d-2b)

Eine Schnittstelle mit `iterable<K, V>` (Abschnitt 3.7.9) nennt in
`pair_iterable` eine Funktion vom Typ `PairGetter`: Sie bekommt das
Objekt und einen Index und gibt das Paar an dieser Stelle als Schlüssel
und Wert, schon in JavaScript-Werte umgewandelt, oder `None` dahinter.
Daraus macht die Laufzeit (`platform/pair_iterator.rs`):

- `entries`, `keys`, `values` und `forEach` am Prototyp, @@iterator als
  dieselbe Funktion wie `entries`. Die Funktionen sind Closures, die die
  Nummer der Schnittstelle einfangen, und prüfen damit die Marke von
  `this`. `forEach` ruft den Callback mit Wert, Schlüssel und Objekt und
  bezahlt jeden Schritt.
- je Realm ein Prototyp der Iteratoren mit `next` und @@toStringTag
  „*Name* Iterator“ über %IteratorPrototype% (*iterator prototype
  object*, Abschnitt 3.7.10.2). Er hängt am Realm, nicht am Prototyp der
  Schnittstelle.
- die Iteratoren (*default iterator objects*): Plattformobjekte, deren
  internes Feld statt einer Nummer die Marke `-1 - MARKER_SPAN -
  Nummer` hält; die Objekte der benannten Eigenschaften haben `-1 -
  Nummer`, also nummeriert der Agent höchstens `MARKER_SPAN` = 2²⁹
  Schnittstellen. Ihre Plätze sind Ziel, Art und Index. Jeder Schritt
  fragt die Paare neu, also sieht ein Iterator, was sich am Ziel ändert.

`platform/buffer_source.rs` hat die Bausteine für Bindings mit Bytes:

- `is_buffer_source` entscheidet, ob ein Wert ein `BufferSource` ist
  (Abschnitt 3.2.26): `ArrayBuffer` und Sichten ja, `SharedArrayBuffer`
  nein; ein `ArrayBuffer`, der wachsen kann, und Sichten auf ihn oder auf
  geteilten Speicher geben einen TypeError, denn ohne [AllowResizable]
  und [AllowShared] sind sie verboten.
- `is_allow_shared_buffer_source` tut dasselbe für
  `AllowSharedBufferSource` (seit 21b): `SharedArrayBuffer` und Sichten
  auf ihn gelten dort auch, ein Puffer, der wachsen kann, wirft weiter.
- `uint8_array_length` und `write_uint8_array` sind für ein Argument vom
  Typ `[AllowShared] Uint8Array` (seit 21b): Das Erste gibt die Länge
  eines `Uint8Array` über beiden Arten von Puffer, *None* für jeden
  anderen Wert, 0 für einen abgelösten Puffer oder eine Sicht außerhalb
  ihres Puffers und einen TypeError für einen Puffer, der wachsen kann;
  das Zweite schreibt Bytes ab dem Anfang der Sicht, aber
  nur, wenn alle hineinpassen, und bezahlt sie wie `ArrayBuffer`.
- `buffer_source_bytes` kopiert die Bytes (*get a copy of the bytes held
  by the buffer source*), `array_buffer_bytes` einen Bereich eines
  `ArrayBuffer`, den nur der Host kennt. Beide bezahlen die Arbeit wie
  `ArrayBuffer` selbst; ein abgelöster Puffer gibt keine Bytes.
- `bytes_fit` sagt, ob so viele Bytes überhaupt in einen `ArrayBuffer`
  passen, damit ein Binding nicht weiter sammelt, was es dann doch nicht
  anlegen kann; `create_array_buffer` und `create_uint8_array` legen
  einen mit einer Kopie an.
- `promise_resolved_with`, `promise_rejected_with` und
  `promise_from_result` machen ein Promise im Realm des Aufrufs (Abschnitt
  3.2.24, *a promise resolved with*); das Letzte wandelt eine Ausnahme in
  ein abgelehntes Promise, wie es eine Operation mit `Promise<T>`
  verlangt.

## Setlike (seit 22d-1)

Eine Schnittstelle mit `setlike<T>` (Abschnitt 3.7.12) nennt in
`setlike` eine feste Tabelle `Setlike`: den Platz, der die Einträge hält
(*set entries*), ob sie beschreibbar ist (ohne `readonly`), die
Umwandlung eines Werts nach `T` (`SetConvert`, etwa
`idl::to_dom_string`) und wahlweise eine Meldung `changed`
(`SetChanged`). Daraus macht die Laufzeit (`platform/setlike.rs`):

- `size` als Accessor, `entries`, `values`, `forEach` und `has` am
  Prototyp, `keys` und @@iterator als dieselbe Funktion wie `values`;
  beschreibbar dazu `add`, `delete` und `clear`, außer die Schnittstelle
  hat schon eine eigene Operation dieses Namens. Die Funktionen sind
  Closures, die die Nummer der Schnittstelle einfangen, wie bei den
  Paar-Iteratoren.
- Die Einträge sind ein gewöhnliches Set von ECMAScript in einem Platz
  des Objekts; der Host legt es mit `create_set_entries` an, wenn er das
  Objekt erzeugt. So kommen die Iteratoren von %SetIteratorPrototype%
  und sehen Änderungen während des Laufs wie bei einem Set, was die WPT
  erwarten (`ElementInternals-states.html`). `forEach` ruft den Callback
  mit Wert, Wert und Objekt und bezahlt jeden Schritt.
- `changed` kommt nach jeder echten Änderung mit `SetChange::Added`,
  `Deleted` oder `Cleared`; damit spiegelt mb-web die Einträge von
  `CustomStateSet` in mb-dom. Scheitert die Meldung nach `add`, nimmt die
  Laufzeit den Wert wieder heraus und gibt den Fehler weiter.

## Das globale Objekt

Der Host legt das globale Objekt in `Host::create_global_object` an, nach
den Intrinsics und vor `define_global_properties`. Mit
`create_global_object(agent, scope, realm, &WINDOW, &[plätze])` wird es ein
Plattformobjekt der Schnittstelle mit [Global]:

- Die regulären Attribute und Operationen stehen am Objekt selbst, nicht
  am Prototyp (Abschnitt 3.7.6 und 3.7.7 für [Global]).
- Das Objekt und alle Prototypen der Schnittstelle und ihrer Vorfahren
  haben einen unveränderlichen Prototyp (*immutable prototype exotic
  objects*, Abschnitt 3.7.4).
- Getter und Operationen nehmen bei *null* und *undefined* das globale
  Objekt (Abschnitt 3.7.6, Schritt 1.1.2.1), Aufrufe wie `hello()` oder
  `(0, setInterval)(…)` gehen also.

Hat die Schnittstelle mit [Global] benannte Eigenschaften (`named`, seit
20b `Window`), steht zwischen ihrem Prototyp und dem ihrer
Elternschnittstelle ihr Objekt der benannten Eigenschaften (*named
properties object*, Abschnitt 3.7.4), für `Window` also `WindowProperties`
zwischen `Window.prototype` und `EventTarget.prototype`. Das globale
Objekt selbst hat dann gewöhnliche interne Methoden:

- Es entsteht mit dem Prototyp der Schnittstelle
  (`create_named_properties_object`), implementiert keine Schnittstelle
  (die Markenprüfung scheitert) und hat einen unveränderlichen Prototyp.
  Seine einzige eigene Eigenschaft ist @@toStringTag mit der *class
  string*, etwa `WindowProperties`.
- [[GetOwnProperty]] fragt für jeden Schlüssel außer Symbolen den Getter
  aus `named` mit dem globalen Objekt seines Realms. Ein Name ist
  sichtbar, wenn ihn keine Eigenschaft weiter oben in der Kette verdeckt,
  also an `EventTarget.prototype` oder `Object.prototype`; er ist dann
  eine Dateneigenschaft {w: true, e: !`unenumerable`, c: true}. Eigene
  Eigenschaften des globalen Objekts und solche an `Window.prototype`
  findet jede Suche über das globale Objekt ohnehin vorher; dass sie den
  Namen am Objekt selbst nicht verdecken, wie es der *named property
  visibility algorithm* mit dem globalen Objekt verlangen würde, hält
  `named-access-on-the-window-object/prototype.html` der WPT fest, wie
  Gecko es tut.
- [[DefineOwnProperty]], [[Delete]] und [[PreventExtensions]] geben
  *false*; [[OwnPropertyKeys]] ist gewöhnlich, nennt also keinen Namen,
  und [[Set]] ist OrdinarySet mit diesem [[GetOwnProperty]]. Eine
  Zuweisung an einen Namen über das globale Objekt legt dort eine eigene
  Eigenschaft an, die ihn von da an verdeckt.
- In mb-js ist es ein Plattformobjekt, dessen internes Feld statt der
  Nummer der Schnittstelle `-1 - Nummer` hält und dessen erster Platz die
  Nummer des Realms; es nimmt dieselben Wege wie die *legacy platform
  objects* (`object/legacy_platform.rs`).

Welche Schnittstellen ein Realm als globale Eigenschaft sieht, bestimmt
der Host in `define_global_properties` mit `define_interface(agent, scope,
realm, &SCHNITTSTELLE)` ({w: true, e: false, c: true}). Für [Exposed]
ruft der Host das nur für die Schnittstellen seiner Art von Realm auf. Die
Shell des WPT-Läufers zeigt so DOMException. Eine [LegacyFactoryFunction]
wie `Option` legt `define_legacy_factory_function` an (seit 19d), einen
[LegacyWindowAlias] wie `HTMLDocument` für `Document`
`define_legacy_window_alias` (seit 20a).

### Der `WindowProxy` (seit 20c)

Ein Browser zeigt Skripten nie das `Window` selbst, sondern seinen
`WindowProxy` (HTML, Abschnitt 7.2.3). Der Host gibt ihn mit dem Hook
`Host::create_global_this_value` als [[GlobalThisValue]] des Realms
(`platform::create_window_proxy`); mb-js nimmt ihn dann für `this` auf
oberster Ebene, in nicht strikten Funktionen ohne `this`, im indirekten
`eval` und als `globalThis` (`Agent::global_this`). Das globale Objekt
bleibt [[GlobalObject]], seine Variablen also am `Window`.

- In mb-js ist der `WindowProxy` ein Proxy ohne [[Call]] und
  [[Construct]], der statt eines Handlers eine Marke trägt
  (`object/proxy.rs`). Jede interne Methode prüft die Marke zuerst und
  folgt den Schritten aus HTML für ein `Window` desselben Ursprungs, denn
  andere Ursprünge gibt es noch nicht. Keine Falle führt JavaScript aus,
  also sieht kein Skript ihn als Proxy.
- Array-Indizes nennen die Fenster der Frames im Dokument (*document-tree
  child navigables*). Wie viele es sind und welches unter einem Index
  steht, fragt mb-js den Host (`Host::window_proxy_length`,
  `Host::window_proxy_child`). Ein solcher Index ist eine Eigenschaft
  {w: false, e: true, c: true}, die sich weder setzen noch definieren
  noch löschen lässt; [[OwnPropertyKeys]] nennt die Indizes zuerst. Ein
  Index ohne Fenster ist nicht da und lässt sich ebenso wenig setzen.
- [[GetPrototypeOf]], [[Get]], [[Set]] und die übrigen Methoden gehen an
  das `Window`; [[SetPrototypeOf]] ist das des `Window` mit seinem
  unveränderlichen Prototyp, [[PreventExtensions]] gibt *false*,
  [[IsExtensible]] *true*.
- WebIDL nimmt den `WindowProxy` überall wie sein `Window`: als `this`
  einer Operation oder eines Getters, bei der Markenprüfung, für die
  Plätze und für die Schnittstelle (`platform::window_proxy_window`).
- HostEnsureCanAddPrivateElement: Ein privates Feld oder eine private
  Methode an einem `WindowProxy` wirft einen TypeError
  (`operations.rs`), wie HTML es verlangt.
- *function realm*: `operations::function_realm` gibt den Realm einer
  Funktion, auch durch gebundene Funktionen und Proxys hindurch; damit
  findet ein Binding etwa den Realm, in dem ein Ereignis entsteht.
- Neues `Window` (seit 20c-2): Navigiert ein Frame weg von seinem ersten
  `about:blank`, entsteht ein neuer Realm, aber der `WindowProxy` bleibt.
  Der Host gibt ihn dann aus `create_global_this_value` zurück und hängt
  ihn mit `platform::set_window_proxy_window` an das neue `Window`; wer
  ihn hält, sieht danach das neue.
- Realms für den Host (seit 20c-2): `platform::current_realm` ist der
  aktuelle Realm, `platform::entry_realm` der des äußersten Rahmens, der
  gerade läuft, also des Skripts, Moduls oder Callbacks, mit dem der Host
  JavaScript betrat. Der zweite nähert den *entry realm* von HTML, etwa
  für die URL nach `document.open()`; anders als dort ändert ihn ein
  Callback nicht, den eine Plattformmethode mitten in einem Skript
  aufruft.
- Der Realm des Aufrufers (seit 20c-3): `BuiltinCall::caller_realm` ist
  der Realm des Skripts oder der Funktion mit ECMAScript-Code, die zuletzt
  einen Befehl ausführte (`Agent::script_realm`, gesetzt von jedem Schritt
  eines Rahmens, gesichert und wiederhergestellt wie der aktuelle Realm).
  Eingebaute Funktionen dazwischen wie `call`, `apply`, `Reflect.apply`
  oder `map` zählen nicht, wie Ausführungskontexte ohne ScriptOrModule in
  HTML. Läuft kein Rahmen, ist es der aktuelle Realm vor dem Aufruf,
  `None`, wenn der Host selbst aufrief. Er nähert den *incumbent realm* von
  HTML, etwa für Absender, Herkunft und `source` einer Nachricht aus
  `postMessage`; anders als dort gilt für einen Callback, den der Host
  ruft, nicht der Realm, in dem er übergeben wurde (*callback context*).

### Strukturiertes Klonen (seit 20c-3)

`platform::structured_serialize` und `platform::structured_deserialize`
sind StructuredSerializeWithTransfer und StructuredDeserializeWithTransfer
aus HTML (`builtins/structured_clone.rs`), für `postMessage` und
`structuredClone`. Ein serialisierter Wert (`platform::Serialized`)
gehört keinem Realm: eine Liste von Datensätzen, einer je Objekt, auf die
die Einträge mit ihrer Nummer verweisen wie auf die *memory* des
Standards. Primitive Werte, Schlüssel und die Blöcke der ArrayBuffer hält
er als dauerhafte Handles; ein Block wird beim Klonen einmal kopiert und
beim Übertragen gar nicht. So zählt der Inhalt gegen die Grenze des
Heaps, und Sammlungen dazwischen schaden nicht. Deserialisieren gibt die
Handles frei, ein Wert, der nie ankommt, gibt sie mit
`Serialized::release` frei; `Serialized::size` schätzt, was er außerhalb
des Heaps belegt.

- Klonen lassen sich die primitiven Werte außer Symbolen, Boolean-,
  Number-, BigInt- und String-Objekte, Date, RegExp (mit `lastIndex` 0),
  ArrayBuffer auch mit `maxByteLength`, DataView und typisierte Arrays mit
  ihrem ArrayBuffer, Map und Set, Fehler, Arrays mit ihrer Länge,
  gewöhnliche Objekte mit ihren aufzählbaren eigenen Eigenschaften und
  DOMException. Ein Fehler behält seinen Prototyp, wenn sein Name einer
  der sieben aus dem Standard ist, sonst wird er `Error`, und seine
  Nachricht nur als eigene Dateneigenschaft; den Stapel nimmt der Klon
  nicht mit. Prototypen anderer Objekte gehen verloren.
- Einen DataCloneError aus dem aktuellen Realm geben Symbole, Funktionen,
  Proxys (auch ein `WindowProxy`), andere Plattformobjekte, WeakMap und
  WeakSet, Objekte mit anderen internen Feldern (etwa Promise, Generatoren
  und `arguments`), Sichten außerhalb ihres ArrayBuffer, abgelöste
  ArrayBuffer und SharedArrayBuffer, denn kein Agent ist *cross-origin
  isolated*.
- Übertragen lassen sich nur ArrayBuffer; einer, der zweimal in der Liste
  steht, geteilt oder abgelöst ist, gibt einen DataCloneError. Erst nach
  dem Serialisieren lösen sich die übertragenen ab.
- Beim Serialisieren laufen Getter; ein Stapel statt Rekursion arbeitet
  die Objekte in der Reihenfolge des Standards ab, auch bei einer Map den
  Schlüssel mit allem daran vor dem Wert. Beim Deserialisieren läuft kein
  JavaScript: erst alle Objekte, dann die Sichten, dann Eigenschaften und
  Einträge. Jeder Eintrag kostet in beide Richtungen einen
  Arbeitsschritt.

Das erste Binding von Hand ist `Window` in
`crates/mb-web/src/bindings/window.rs` (Schritt 17b,
[m2-ereignisschleife.md](m2-ereignisschleife.md)). Eine Operation, die den
Host braucht, holt ihn über `Agent::host` und wandelt ihn mit `Rc<dyn Any>`
in seinen Typ um. Eine Mikroaufgabe stellt sie mit
`Agent::enqueue_host_job` in die Warteschlange der Promise-Jobs, und der
Host führt sie in `Host::run_job` aus.

## DOMException

DOMException ist eine Schnittstelle der Laufzeit selbst (`DOM_EXCEPTION`),
denn jeder Host mit WebIDL braucht sie, auch die Shell. Ihr Prototyp erbt
von `%Error.prototype%`, ihre Objekte haben [[ErrorData]], also gibt
`Error.isError` für sie *true*. `code` kommt aus der Tabelle der Namen
(Abschnitt 2.8.1). Seit 20c-3 ist sie [Serializable]: Ein Klon behält
Name und Nachricht. Es fehlt die Eigenschaft `stack` aus dem Vorschlag
„Error.prototype.stack“, den mb-js noch nicht hat.

## Was noch fehlt

- [LegacyNoInterfaceObject]
- Operationen mit [LegacyUnforgeable] (nur Attribute gehen; `Location`
  hat ihre Operationen deshalb seit 19c am Prototyp)
- Overloads in der Tabelle (siehe oben)
- `async iterable` und `maplike`
- Setter und Deleter für Indizes (für Namen gibt es sie seit 19b, siehe
  `Named::setter` und `Named::deleter`) und `document.all`
- Ein Realm, dessen globale Prototypkette veränderlich ist (*is global
  prototype chain mutable*, etwa für ShadowRealm)
- Callback-Schnittstellen in der Laufzeit: `EventListener` mit
  `handleEvent` behandelt das Binding von `EventTarget` bisher selbst
- Namespaces (etwa `console`, `CSS`)
- Wrapper freigeben: Bis auf Weiteres lebt ein Wrapper so lange wie der
  Realm (Entscheidung vom 1.12.2026)

## Prüfung

- `cargo test -p mb-js platform` prüft die Laufzeit mit einer kleinen
  Testplattform: Deskriptoren, Reihenfolge der Schlüssel, Konstruktoren mit
  und ohne new.target, Unterklassen, Markenprüfung, [LegacyUnforgeable],
  das globale Objekt mit [Global] und das Objekt seiner benannten
  Eigenschaften mit allen internen Methoden, seit 20c den `WindowProxy`
  mit Indizes und privaten Feldern, DOMException, Plätze über Sammlungen
  des Garbage Collectors (auch im Belastungsmodus), Indizes und Namen mit
  ihren internen Methoden, auch hinter einem Proxy, und die Umwandlungen;
  seit 20d-2b Paar-Iteratoren mit Deskriptoren, Marken, `forEach`,
  Änderungen während der Iteration und Iteratoren, die eine Sammlung
  überleben, und die Puffer mit allen Arten von Sichten, abgelösten,
  wachsenden und geteilten Puffern und Promises, seit 21b auch
  `AllowSharedBufferSource` und das Schreiben in ein `Uint8Array` über
  geteiltem Speicher, das nur ganz oder gar nicht geschieht.
- `cargo test -p mb-js structured_clone` prüft seit 20c-3 das Klonen
  zwischen zwei Realms mit einer Sammlung bei jeder Anlage im Heap: einen
  Graphen mit allen Arten von Werten und einem Kreis, Sammlungen zwischen
  Serialisieren und Deserialisieren, übertragene und freigegebene Werte
  und die DataCloneError, auch für SharedArrayBuffer.
- `cargo test -p mb-js the_caller_realm_skips_built_in_functions` prüft
  `caller_realm` zwischen zwei Realms: über `call`, `apply`,
  `Reflect.apply` und `map` des anderen Realms bleibt es der des Skripts,
  ein Callback zählt mit seinem eigenen.
- Der nächtliche WPT-Lauf zählt `webidl/ecmascript-binding/es-exceptions`
  in der Shell (`tools/testrunner/testharness-alle-erwartet.txt`).
