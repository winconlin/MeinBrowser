# M2: Temporal (Schritt 16)

Schritt 16 aus [12.2](architektur.md#122-nächste-schritte) bringt Temporal
nach dem Vorschlag von TC39 (Stand b038883), mit dem Kalender `iso8601` und
den Zeitzonen UTC und feste Abstände. Die Zonen der IANA kommen später als
eigener Schritt mit einer eigenen Kopie der Datenbank unter `data/`, andere
Kalender mit `Intl` in M5. Test262 hat unter `test/built-ins/Temporal/`
4.605 Dateien, dazu acht unter `Date/prototype/toTemporalInstant/`.

| Teil | Inhalt | Dateien in Test262 |
| --- | --- | ---: |
| 16a | Crate `mb-temporal`, Namensraum `Temporal`, `Temporal.Duration` ohne `relativeTo` | 545 |
| 16b | `PlainTime` und `PlainDate`, `relativeTo` mit einem Datum | 1.145 |
| 16c | `PlainDateTime`, `PlainYearMonth` und `PlainMonthDay` | 1.481 |
| 16d | `Instant`, `Temporal.Now` und `Date.prototype.toTemporalInstant` | 541 |
| 16e | `ZonedDateTime` und `relativeTo` mit Zeitzone | 901 |

16d braucht nur 16a. Vor jedem Teil wird neu entschieden. Umgesetzt ist
16a.

## Bauweise

### `mb-temporal`

Die Rechnung steht in einer eigenen Crate ohne JavaScript. Die Engine liest
Argumente und Optionen in der Reihenfolge der Spezifikation, wirft die
TypeErrors selbst und ruft dann `mb-temporal`; was die Crate tut, ist nur
durch ihr Ergebnis beobachtbar. Fehler der Crate sind immer ein
`RangeError`.

- `unit`: die zehn Einheiten in der Reihenfolge der Tabelle „Temporal
  units by descending magnitude“, ihre Namen in Einzahl und Mehrzahl, die
  Gruppen von ValidateTemporalUnitValue, die Längen in Nanosekunden,
  MaximumTemporalDurationRoundingIncrement und
  ValidateTemporalRoundingIncrement.
- `rounding`: die neun Rundungsarten mit GetUnsignedRoundingMode und
  ApplyUnsignedRoundingMode. Gerundet wird ein Bruch `n / d` geschlossen
  mit Quotient und Rest in `u128`, ohne Gleitkomma. Für TotalTimeDuration
  teilt `divide_to_f64` schriftlich, bis der Quotient mindestens 55 Bits
  hat, und merkt sich in einem Bit, ob ein Rest blieb; daraus entsteht die
  nächste Number genau, wie es der mathematische Wert verlangt.
- `duration`: die zehn Felder als `f64`, IsValidDuration, Zeitdauern als
  `i128` in Nanosekunden, TemporalDurationFromInternal und die Rechnungen
  von `add`, `compare`, `round`, `total` und `toString` ohne `relativeTo`.
  Jedes Feld einer gültigen Dauer ist kleiner als 2⁸⁴, und eine Zeitdauer
  ist höchstens 2⁵³ × 10⁹ − 1 Nanosekunden; `i128` fasst also jede Summe
  ohne Überlauf.
- `parse`: ParseTemporalDurationString in einem Durchgang von links nach
  rechts, ohne Rekursion, auf den Codeeinheiten der Engine.

### In `mb-js`

Alle Objekte von Temporal sind eine Objektart, `ObjectClass::Temporal`
(Art 38 im Heap), mit elf internen Feldern. Das erste sagt, welches Objekt
es ist (bisher nur `Duration`), danach folgen bis zu zehn Zahlen, bei einer
Dauer [[Years]] bis [[Nanoseconds]]. RequireInternalSlot prüft die Nummer im
ersten Feld. So brauchen die übrigen Typen aus 16b bis 16e keine neue
Objektart und keine Änderung am Collector, solange ihnen zehn Zahlen und
Werte reichen.

`builtins/temporal.rs` legt den Namensraum mit @@toStringTag `"Temporal"`
an und hat die Operationen, die alle Konstruktoren teilen:
GetOptionsObject, GetOption für Zeichenketten, GetTemporalUnitValuedOption,
ValidateTemporalUnitValue, GetRoundingModeOption,
GetRoundingIncrementOption, GetTemporalFractionalSecondDigitsOption,
GetTemporalRelativeToOption, ToIntegerIfIntegral und
ToIntegerWithTruncation. `builtins/temporal/duration.rs` hat den
Konstruktor (Länge 0), `from`, `compare`, die zwölf Getter und die Methoden
`with`, `negated`, `abs`, `add`, `subtract`, `round`, `total`, `toString`,
`toJSON`, `toLocaleString` und `valueOf`.

## Festlegungen und Lesarten

- **`relativeTo` in 16a:** *undefined* zählt wie ohne Option. Eine
  Zeichenkette oder ein Objekt wirft vorerst einen RangeError, weil
  `Temporal.PlainDate` und `Temporal.ZonedDateTime` fehlen; andere Typen
  werfen wie in der Spezifikation einen TypeError. Das kommt mit 16b
  (Datum) und 16e (Zeitzone).
- **CreateTemporalDuration** prüft vor OrdinaryCreateFromConstructor und
  speichert +0 statt −0.
- **TemporalDurationFromInternal** kann für die Einheiten unter einer
  Sekunde ein Feld ergeben, das eine Number nur gerundet darstellt; es wird
  wie ℝ(𝔽(x)) zur nächsten Number gerundet (`i128 as f64`), und danach
  prüft IsValidDuration das Ergebnis.
- **Texte:** `toString` schreibt jedes Feld dezimal und genau, ohne
  Exponent, auch über 2⁵³. Beim Lesen werden ganze Teile wie mit
  ToIntegerWithTruncation zur Number; ein Bruch an der letzten Zeiteinheit
  (bis neun Stellen, mit `.` oder `,`) geht genau in die kleineren Felder.
- **Kosten:** Die Methoden kosten keine eigenen Arbeitsschritte, wie
  ToNumber und `Date.parse`. Ihre Arbeit ist fest begrenzt, nur das Lesen
  eines Texts ist linear in seiner Länge.
- **Reihenfolge der Optionen:** `round` liest `largestUnit`, `relativeTo`,
  `roundingIncrement`, `roundingMode` (Vorgabe `halfExpand`) und
  `smallestUnit` und prüft erst danach; `total` liest `relativeTo` und dann
  `unit`, das Pflicht ist; `toString` liest `fractionalSecondDigits`,
  `roundingMode` (Vorgabe `trunc`) und `smallestUnit`, wobei `hour` und
  `minute` einen RangeError ergeben. Die Felder eines Objekts für
  `from`, `with`, `add` und die übrigen liest
  ToTemporalPartialDurationRecord in alphabetischer Reihenfolge.

## Test262

`tools/testdata` holt `test/built-ins/Temporal/`, und `language.rs` nimmt
`Temporal` in die Teile von `built-ins/`. Von 4.605 Dateien laufen 4.595;
die zehn mit `Intl.Era-monthcode` sind Vorschläge. Es bestehen 446, davon
398 der 540 unter `Duration/` und vier der fünf direkt unter `Temporal/`.
Von den 142, die unter `Duration/` scheitern, brauchen 141 `relativeTo` oder
einen anderen Typ von Temporal, und eine erschöpft die Arbeitsschritte; die
Zuordnung steht in
[m2-test262-ausfuehrung.md](m2-test262-ausfuehrung.md#temporal). Die
übrigen 44 bestandenen Dateien liegen unter Klassen, die es noch nicht
gibt, und bestehen nur, weil sie einen TypeError erwarten. Insgesamt bestehen damit 42.554 der 48.882
Dateien ohne `intl402/` und `staging/`, gut 87 Prozent.

## Fuzz-Ziel

Das Ziel `temporal` vergleicht `Temporal.Duration` über JavaScript mit der
Rechnung in `mb-temporal`; Eingabe und Prüfungen stehen in
[fuzzing.md](fuzzing.md#ziele-und-grenzen). Wie bei `date` läuft jede
achte Eingabe auch im Belastungsmodus des Collectors.

## Anschluss

1. 16b: `PlainTime` und `PlainDate` mit dem Kalender `iso8601`, den
   Texten für Datum und Uhrzeit aus RFC 9557 in `mb-temporal::parse` und
   `relativeTo` mit einem Datum für `Duration`. Die Lesart für `relativeTo`
   oben fällt dann für Daten weg.
2. Weitere Typen als Nummer im ersten Feld von `ObjectClass::Temporal`
   anlegen und ihre Rechnung in `mb-temporal`, nicht in `mb-js`.
3. Die erwarteten Fehlschläge in `erwartete-fehlschlaege-built-ins.txt`
   mit jedem Teil nachziehen; die 44 zufällig bestandenen Dateien müssen
   danach weiter bestehen.
