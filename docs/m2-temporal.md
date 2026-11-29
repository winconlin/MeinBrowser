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

16d braucht nur 16a. Vor jedem Teil wird neu entschieden. Umgesetzt sind
16a bis 16c.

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
  rechts, ohne Rekursion, auf den Codeeinheiten der Engine. Seit 16b liest
  `parse::date_time` die Texte für Datum und Uhrzeit nach RFC 9557 und der
  Grammatik der Spezifikation (ParseISODateTime mit den Zielen für
  Datum mit Uhrzeit, mit und ohne Zeitzone, Instant, Uhrzeit, Monat mit Tag
  und Jahr mit Monat), dazu die Abstände von UTC, die Bezeichner von
  Zeitzonen und die Texte für Kalender. Auch das geht ohne Rekursion; nur
  die Anmerkung mit der Zeitzone braucht einen Schritt zurück, wenn sie
  doch keine ist.
- `time` (16b): die Uhrzeit als sechs kleine Felder, RegulateTime mit
  `constrain` und `reject`, BalanceTime, AddTime, DifferenceTime,
  RoundTime und FormatTimeString.
- `date` (16b): das Datum nach ISO 8601 mit dem Jahr als `i64`, die Tage
  seit 1970 in beide Richtungen in geschlossener Form, Wochentag, Tag im
  Jahr und Woche nach ISO 8601, die Grenzen ISODateWithinLimits und
  ISODateTimeWithinLimits, AddISODate und die Differenz in Jahren,
  Monaten, Wochen und Tagen.
- `calendar` (16b): der Kalender `iso8601`, Monatscodes, die Felder für
  PrepareCalendarFields in der Reihenfolge ihrer Namen, CalendarMergeFields,
  CalendarResolveFields, CalendarDateFromFields und die Ausgabe der
  Anmerkung `[u-ca=…]`.
- `relative` (16b): die Rechnung mit einem Ausgangspunkt, also
  DifferencePlainDateTimeWithRounding, DifferencePlainDateTimeWithTotal,
  ComputeNudgeWindow, NudgeToCalendarUnit, NudgeToDayOrTime,
  BubbleRelativeDuration, RoundRelativeDuration und TotalRelativeDuration,
  dazu `compare`, `round` und `total` von `Duration` mit einem Datum als
  `relativeTo`.
- `time_zone` (16b): die Bezeichner, die es ohne die Datenbank der IANA
  gibt, also `UTC` und feste Abstände.
- `date_time` (16c): `PlainDateTime` als Datum mit Uhrzeit und Kalender,
  InterpretTemporalDateTimeFields, RoundISODateTime, ISODateTimeToString und
  die Rechnung von AddDurationToDateTime und DifferenceTemporalPlainDateTime
  nach dem Lesen der Optionen. Die Differenz mit Uhrzeit kommt aus
  `relative`, das sie seit 16b für `relativeTo` hat.
- `year_month` (16c): die Rechnung von AddDurationToYearMonth und
  DifferenceTemporalPlainYearMonth, TemporalYearMonthToString und
  TemporalMonthDayToString. Dazu kamen in `calendar`
  CalendarYearMonthFromFields, CalendarMonthDayFromFields und
  ISODateToFields, in `date` ISOYearMonthWithinLimits und in `relative`
  AdjustDateDurationRecord als öffentliche Funktion.

### In `mb-js`

Alle Objekte von Temporal sind eine Objektart, `ObjectClass::Temporal`
(Art 38 im Heap), mit elf internen Feldern. Das erste sagt, welches Objekt
es ist (0 `Duration`, 1 `PlainTime`, 2 `PlainDate`, 3 `PlainDateTime`,
4 `PlainYearMonth`, 5 `PlainMonthDay`), danach folgen bis zu zehn Zahlen:
bei einer Dauer [[Years]] bis [[Nanoseconds]], bei einer Uhrzeit Stunde bis
Nanosekunde, bei einem Datum Jahr, Monat, Tag und die Nummer des Kalenders
(0 für `iso8601`). Die Typen mit Datum fangen alle so an; ein
`PlainDateTime` hängt Stunde bis Nanosekunde an und braucht damit alle zehn
Zahlen, ein `PlainYearMonth` speichert den Tag des Bezugs, ein
`PlainMonthDay` das Bezugsjahr an der Stelle des Jahrs. RequireInternalSlot prüft die
Nummer im ersten Feld. So brauchen die übrigen Typen bis 16e keine neue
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

Mit 16b kamen in `builtins/temporal.rs` die geteilten Operationen für
Felder und Kalender dazu: GetTemporalOverflowOption,
GetTemporalShowCalendarNameOption, GetDifferenceSettings,
IsPartialTemporalObject, ToTemporalCalendarIdentifier,
GetTemporalCalendarIdentifierWithISODefault, PrepareCalendarFields mit den
Umwandlungen der Felder, ToTemporalTimeZoneIdentifier und
GetTemporalRelativeToOption für ein Datum. `builtins/temporal/plain_time.rs`
hat den Konstruktor (Länge 0), `from`, `compare`, die sechs Getter und die
Methoden `add`, `subtract`, `with`, `until`, `since`, `round`, `equals`,
`toString`, `toJSON`, `toLocaleString` und `valueOf`.
`builtins/temporal/plain_date.rs` hat den Konstruktor (Länge 3), `from`,
`compare`, 16 Getter (`calendarId`, `era`, `eraYear`, `year`, `month`,
`monthCode`, `day`, `dayOfWeek`, `dayOfYear`, `weekOfYear`, `yearOfWeek`,
`daysInWeek`, `daysInMonth`, `daysInYear`, `monthsInYear`, `inLeapYear`)
und die Methoden `add`, `subtract`, `with`, `withCalendar`, `until`,
`since`, `equals`, `toString`, `toJSON`, `toLocaleString` und `valueOf`.

Mit 16c bekam `PlainDate` die Methoden `toPlainDateTime`,
`toPlainYearMonth` und `toPlainMonthDay`, und ToTemporalTime,
ToTemporalDate und GetTemporalRelativeToOption nehmen ein `PlainDateTime`.
GetDifferenceSettings kennt jetzt verbotene Einheiten (für `PlainYearMonth`
Wochen und Tage). `builtins/temporal/plain_date_time.rs` hat den
Konstruktor (Länge 3, bis zu zehn Argumente mit dem Kalender zuletzt),
`from`, `compare`, 22 Getter (die 16 von `PlainDate` und die sechs der
Uhrzeit) und die Methoden `with`, `withPlainTime`, `withCalendar`, `add`,
`subtract`, `until`, `since`, `round`, `equals`, `toString`, `toJSON`,
`toLocaleString`, `valueOf`, `toPlainDate` und `toPlainTime`.
`builtins/temporal/plain_year_month.rs` hat den Konstruktor (Länge 2, mit
`referenceISODay`), `from`, `compare`, zehn Getter und die Methoden `with`,
`add`, `subtract`, `until`, `since`, `equals`, `toString`, `toJSON`,
`toLocaleString`, `valueOf` und `toPlainDate`.
`builtins/temporal/plain_month_day.rs` hat den Konstruktor (Länge 2, mit
`referenceISOYear`), `from`, die Getter `calendarId`, `monthCode` und `day`
und die Methoden `with`, `equals`, `toString`, `toJSON`, `toLocaleString`,
`valueOf` und `toPlainDate`. Die Getter der Typen mit Datum entstehen aus
einem Makro über die gespeicherten Felder.

## Festlegungen und Lesarten

- **`relativeTo` seit 16b:** *undefined* zählt wie ohne Option. Ein
  `Temporal.PlainDate`, ein Objekt mit Feldern und eine Zeichenkette ohne
  Zeitzone sind ein Datum. Ein Ausgangspunkt mit Zeitzone, also ein Objekt
  mit `timeZone` oder eine Zeichenkette mit einer Anmerkung für die
  Zeitzone, wäre ein `Temporal.ZonedDateTime`; bis 16e wirft er nach allen
  Prüfungen der Spezifikation einen RangeError. Andere Typen werfen wie in
  der Spezifikation einen TypeError. Von 16a fällt damit die Lesart weg,
  dass jede Zeichenkette und jedes Objekt ein RangeError ist.
- **Differenz in Monaten und Jahren:** CalendarDateUntil rechnet für
  `iso8601` geschlossen wie die Referenz der TC39 (Polyfill): Jahre und
  Monate als Kandidat aus den Feldern, um eins zurück, wenn das Datum
  sonst über das Ziel ginge, dann Tage und Wochen aus den Tagen seit 1970.
  Die Schleifen der Spezifikation über ISODateSurpasses kämen mit ihrem
  Schritt „If months = 0, return false“ für Wochen und Tage nie zum Ende.
  Ein Test vergleicht die geschlossene Form mit Schleifen über viele Paare.
- **ComputeNudgeWindow:** Die Abkürzung, die als Anfang des Fensters den
  Ursprung nimmt, gilt nur, wenn auch alle größeren Einheiten null sind.
  So steht es seit dem Konsens vom 19. Mai 2026 (proposal-temporal #3319,
  Test262 `exact-multiple-of-larger-unit.js`); vorher genügte r1 = 0, und
  `ceil` ergab etwa von 2012-01-01 bis 2012-02-01 in Wochen `P1M1W`.
- **Kalender:** Ohne ECMA-402 kennt AvailableCalendars nur `iso8601`, auch
  in Großbuchstaben. `era` und `eraYear` sind *undefined*.
- **Zeitzonen:** Bis zum Schritt mit der Datenbank der IANA ist `UTC`
  (ohne Rücksicht auf Groß- und Kleinschreibung) der einzige Name; feste
  Abstände wie `+01:00` gehen alle.
- **Jahre aus JavaScript** werden vor der Rechnung auf ±2⁴⁰ begrenzt. Das
  ist nicht beobachtbar, weil jedes Datum danach gegen die viel engeren
  Grenzen von ±271.821 Jahren geprüft wird. Nur bei einem Monat mit Tag
  fällt das Jahr danach weg; dort zählt statt des begrenzten Jahrs sein
  Rest modulo 400, der dieselben Schaltjahre hat, damit etwa
  `{ year: 2 ** 40 + 1, month: 2, day: 29 }` den 28. Februar ergibt.
- **Noch nicht in 16c:** `toZonedDateTime` an `PlainDate` und
  `PlainDateTime` fehlt bis 16e. ToTemporalTime, ToTemporalDate und
  ToTemporalDateTime kennen `ZonedDateTime` noch nicht, weil es den Typ
  noch nicht gibt.
- **Jahr mit Monat (16c):** Ein `PlainYearMonth` aus `from` hat für
  `iso8601` immer den ersten Tag des Monats als Bezug, auch aus einem Text
  mit Tag; nur der Konstruktor nimmt einen anderen `referenceISODay`. `add`,
  `subtract`, `until` und `since` rechnen nach der Spezifikation vom ersten
  Tag des Monats aus, über CalendarDateFromFields mit `constrain`. Deshalb
  ist der April −271821 ein gültiges `PlainYearMonth` (die Grenze ist
  ISOYearMonthWithinLimits), aber `add` und `until` werfen dort einen
  RangeError, weil der 1. April −271821 vor den Grenzen von
  ISODateWithinLimits liegt.
- **Monat mit Tag (16c):** Das Bezugsjahr ist 1972. Ein Jahr in den Feldern
  von `from` zählt nur für `overflow`, also dafür, ob es den Tag in diesem
  Jahr gibt; ein Text mit Jahr wird für `iso8601` ebenfalls auf 1972
  gesetzt, ohne Prüfung gegen die Grenzen. Nur der Konstruktor nimmt einen
  anderen `referenceISOYear` und prüft dann ISODateWithinLimits.
- **Grenzen von `PlainDateTime` (16c):** Der Konstruktor, `from` und
  `toPlainDateTime` prüfen ISODateTimeWithinLimits, also ist
  −271821-04-19T00:00 kein gültiges Datum mit Uhrzeit, eine Nanosekunde
  danach schon. `round` und `toString` prüfen das gerundete Ergebnis noch
  einmal.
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
die zehn mit `Intl.Era-monthcode` sind Vorschläge. Nach 16c bestehen 2.969,
1.448 mehr als nach 16b:

| Teil | Bestanden | Scheitern |
| --- | ---: | ---: |
| `Duration/` | 473 von 540 | 67 |
| `PlainDate/` | 583 von 648 | 65 |
| `PlainDateTime/` | 718 von 770 | 52 |
| `PlainMonthDay/` | 196 von 199 | 3 |
| `PlainTime/` | 480 von 493 | 13 |
| `PlainYearMonth/` | 503 von 509 | 6 |
| direkt unter `Temporal/` | 4 von 5 | 1 |
| übrige Klassen und `Now/` | 12 von 1.431 | 1.419 |

Von den 206 Dateien, die unter den sechs Klassen scheitern, brauchen 194
einen späteren Teil: `toZonedDateTime` an `PlainDate` und `PlainDateTime`
(72), ein `ZonedDateTime` oder einen anderen Typ von Temporal im Test oder
über `temporalHelpers.js` (97) oder `relativeTo` mit Zeitzone (25). Sieben
kommen in `checkPluralUnitsAccepted` an `instanceof Temporal.Instant`, und
fünf erschöpfen die Arbeitsschritte, neu die zwei Dateien
`roundingmode-half-boundary.js` unter `PlainDateTime/prototype/since/` und
`until/`, die jede Rundungsart für jede Einheit an der Grenze von genau
einem halben Schritt prüfen. Die Zuordnung steht in
[m2-test262-ausfuehrung.md](m2-test262-ausfuehrung.md#temporal). Die zwölf
bestandenen Dateien unter den übrigen Klassen bestehen nur, weil sie einen
TypeError erwarten; von den 33 dieser Art nach 16b gehören 21 jetzt zu
`PlainDateTime/`, `PlainMonthDay/` und `PlainYearMonth/` und bestehen dort
weiter. Außerhalb von `Temporal/` besteht keine Datei neu, und keine
scheitert neu. Insgesamt bestehen damit 45.077 der 48.882 Dateien ohne
`intl402/` und `staging/`, gut 92 Prozent.

## Fuzz-Ziele

Das Ziel `temporal` vergleicht `Temporal.Duration` über JavaScript mit der
Rechnung in `mb-temporal`. Seit 16b prüft `temporal-plain`
`Temporal.PlainDate` und `Temporal.PlainTime` aus Zahlen, Objekten mit
Feldern und Texten: Gültigkeit und Felder wie von `mb-temporal`
vorhergesagt, Kalenderfelder wie mit `Date`, `add`, `until` und die
Rundung mit Optionen, für Daten mit `relativeTo` verglichen, für Uhrzeiten
mit BigInt im Script nachgerechnet. Seit 16c prüft `temporal-date-time`
`Temporal.PlainDateTime`, `Temporal.PlainYearMonth` und
`Temporal.PlainMonthDay` auf dieselbe Art: Gültigkeit und Felder, `add`,
`until`, die Rundung mit Optionen und `round` wie von `mb-temporal`
vorhergesagt, dazu Texte, Vergleiche, die Längen von Monat und Jahr und
die Bezugsjahre, wie sie das Script selbst rechnet. Eingabe und Prüfungen
stehen in [fuzzing.md](fuzzing.md#ziele-und-grenzen). Wie bei `date` läuft
jede achte Eingabe auch im Belastungsmodus des Collectors.

## Anschluss

1. 16d: `Instant`, `Temporal.Now` und `Date.prototype.toTemporalInstant`;
   danach 16e mit `ZonedDateTime`, `toZonedDateTime` und `relativeTo` mit
   Zeitzone. Vor jedem Teil wird neu entschieden.
2. Weitere Typen als Nummer im ersten Feld von `ObjectClass::Temporal`
   anlegen und ihre Rechnung in `mb-temporal`, nicht in `mb-js`.
3. Die erwarteten Fehlschläge in `erwartete-fehlschlaege-built-ins.txt`
   mit jedem Teil nachziehen; die zwölf zufällig bestandenen Dateien müssen
   danach weiter bestehen.
