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

16d braucht nur 16a. Vor jedem Teil wird neu entschieden. 16e ist am
30.11.2026 geteilt worden: 16e-1 bringt `ZonedDateTime` ohne `until` und
`since`, dazu `toZonedDateTime` an `PlainDate` und `PlainDateTime`,
`toZonedDateTimeISO` an `Instant` und `Temporal.Now.zonedDateTimeISO`;
16e-2 bringt `until`, `since` und `relativeTo` mit Zeitzone. Umgesetzt sind
alle Teile; mit 16e-2 ist Schritt 16 fertig.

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
  `relativeTo`. Seit 16e-2 nehmen ComputeNudgeWindow,
  NudgeToCalendarUnit, BubbleRelativeDuration, RoundRelativeDuration und
  TotalRelativeDuration eine Zeitzone oder keine; mit Zeitzone zählt `day`
  wie in der Spezifikation zu den Einheiten des Kalenders, und die
  Zeiteinheiten rundet das neue NudgeToZonedTime. Der Ausgangspunkt von
  `compare`, `round` und `total` ist der Typ `RelativeTo`, ein Datum oder
  ein `ZonedDateTime`.
- `time_zone` (16b): die Bezeichner, die es ohne die Datenbank der IANA
  gibt, also `UTC` und feste Abstände. Seit 16d dazu
  GetOffsetNanosecondsFor für diese Bezeichner,
  FormatDateTimeUTCOffsetRounded und SystemTimeZoneIdentifier. Seit 16e-1
  ist eine verfügbare Zeitzone der Typ `TimeZone` (UTC oder ein Abstand in
  ganzen Minuten von −1439 bis 1439) mit ToTemporalTimeZoneIdentifier für
  Zeichenketten, ParseTimeZoneIdentifier mit
  GetAvailableNamedTimeZoneIdentifier für den Konstruktor,
  FormatUTCOffsetNanoseconds und einer Zahl für den Heap; TimeZoneEquals
  ist die Gleichheit des Typs, also sind `UTC` und `+00:00` verschieden.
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
- `instant` (16d): [[EpochNanoseconds]] als `i128` mit
  IsValidEpochNanoseconds, AddInstant, AddDurationToInstant nach dem Lesen
  der Dauer, DifferenceInstant, RoundTemporalInstant, TemporalInstantToString,
  GetISODateTimeFor für einen festen Abstand und die Rechnung von
  ToTemporalInstant nach ParseISODateTime mit CheckISODaysRange. Gültige
  Werte liegen innerhalb von ±8,64 × 10²¹, gut 2⁷²; jede Summe mit einer
  Zeitdauer und jede Differenz zweier gültiger Werte passt in `i128`.
  Dazu kommen die Umwandlungen in zwei Numbers für den Heap und aus
  Millisekunden.
- `zoned` (16e-1): `ZonedDateTime` als Zeitpunkt, Zeitzone und Kalender,
  GetISODateTimeFor, GetPossibleEpochNanoseconds mit CheckISODaysRange für
  feste Abstände, GetEpochNanosecondsFor, GetStartOfDay,
  InterpretISODateTimeOffset mit den drei Arten des Abstands und den vier
  Werten der Option `offset`, AddZonedDateTime, die Rechnung von `round`
  und `hoursInDay` und TemporalZonedDateTimeToString. Ohne Übergänge gibt
  es zu jedem Datum mit Uhrzeit genau einen Zeitpunkt;
  DisambiguatePossibleEpochNanoseconds hat also nichts zu wählen, und
  jeder Tag beginnt um Mitternacht und hat 24 Stunden. Seit 16e-2 dazu
  DifferenceZonedDateTime mit der Korrektur um einen oder zwei Tage,
  DifferenceZonedDateTimeWithRounding, DifferenceZonedDateTimeWithTotal,
  die Rechnung von DifferenceTemporalZonedDateTime nach dem Lesen der
  Optionen und die von `round` und `total` einer `Duration` mit einem
  `ZonedDateTime` als `relativeTo`.

### In `mb-js`

Alle Objekte von Temporal sind eine Objektart, `ObjectClass::Temporal`
(Art 38 im Heap), mit elf internen Feldern. Das erste sagt, welches Objekt
es ist (0 `Duration`, 1 `PlainTime`, 2 `PlainDate`, 3 `PlainDateTime`,
4 `PlainYearMonth`, 5 `PlainMonthDay`, 6 `Instant`, 7 `ZonedDateTime`),
danach folgen bis zu zehn Zahlen:
bei einer Dauer [[Years]] bis [[Nanoseconds]], bei einer Uhrzeit Stunde bis
Nanosekunde, bei einem Datum Jahr, Monat, Tag und die Nummer des Kalenders
(0 für `iso8601`). Die Typen mit Datum fangen alle so an; ein
`PlainDateTime` hängt Stunde bis Nanosekunde an und braucht damit alle zehn
Zahlen, ein `PlainYearMonth` speichert den Tag des Bezugs, ein
`PlainMonthDay` das Bezugsjahr an der Stelle des Jahrs. Ein `Instant`
speichert [[EpochNanoseconds]] als zwei Numbers, die ganzen Sekunden
(abgerundet) und die Nanosekunden darin; beide sind ganz und kleiner als
2⁵³, also ist jeder Wert genau. Ein `ZonedDateTime` speichert den
Zeitpunkt ebenso und danach die Zeitzone als Zahl (der Abstand in Minuten,
UTC als 1440) und die Nummer des Kalenders. RequireInternalSlot prüft die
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

Mit 16d hat `builtins/temporal/instant.rs` den Konstruktor (Länge 1, ein
BigInt), `from`, `fromEpochMilliseconds`, `fromEpochNanoseconds`,
`compare`, die Getter `epochMilliseconds` und `epochNanoseconds` und die
Methoden `add`, `subtract`, `until`, `since`, `round`, `equals`,
`toString`, `toLocaleString`, `toJSON` und `valueOf`. BigInt und `i128`
werden über die Wörter des Betrags umgewandelt, ohne Rechnung in BigInt.
`builtins/temporal/now.rs` legt %Temporal.Now% als gewöhnliches Objekt mit
@@toStringTag `"Temporal.Now"` an, mit `timeZoneId`, `instant`,
`plainDateTimeISO`, `plainDateISO` und `plainTimeISO`.
`Date.prototype.toTemporalInstant` steht in `builtins/date.rs` nach
`toString`. Die Uhr ist der neue Haken
`Host::current_time_nanoseconds`, die Zeitzone der Umgebung der Haken
`Host::time_zone` aus Welle 8i.

Mit 16e-1 hat `builtins/temporal/zoned_date_time.rs` den Konstruktor
(Länge 2, ein BigInt, die Zeitzone und der Kalender), `from`, `compare`,
28 Getter (die 22 von `PlainDateTime` mit `timeZoneId`,
`epochMilliseconds`, `epochNanoseconds`, `hoursInDay`, `offsetNanoseconds`
und `offset`) und die Methoden `with`, `withPlainTime`, `withTimeZone`,
`withCalendar`, `add`, `subtract`, `round`, `equals`, `toString`,
`toLocaleString`, `toJSON`, `valueOf`, `startOfDay`,
`getTimeZoneTransition`, `toInstant`, `toPlainDate`, `toPlainTime` und
`toPlainDateTime`. ToTemporalTimeZoneIdentifier nimmt jetzt ein
`ZonedDateTime`, und ToTemporalTime, ToTemporalDate, ToTemporalDateTime und
ToTemporalInstant lesen seine Ortszeit oder seinen Zeitpunkt. `PlainDate`
und `PlainDateTime` haben `toZonedDateTime`, `Instant` hat
`toZonedDateTimeISO`, und %Temporal.Now% hat `zonedDateTimeISO`.

Mit 16e-2 hat `ZonedDateTime.prototype` auch `until` und `since` (Länge 1),
die über GetDifferenceSettings mit der Vorgabe `hour` lesen und dann
`mb-temporal` rechnen lassen. GetTemporalRelativeToOption in
`builtins/temporal.rs` gibt jetzt ein `RelativeTo` zurück: ein
`ZonedDateTime` unverändert, ein Objekt mit `timeZone` oder eine
Zeichenkette mit Zeitzone über InterpretISODateTimeOffset, alles andere wie
seit 16b als Datum.

## Festlegungen und Lesarten

- **`relativeTo` seit 16b:** *undefined* zählt wie ohne Option. Ein
  `Temporal.PlainDate`, ein Objekt mit Feldern und eine Zeichenkette ohne
  Zeitzone sind ein Datum. Ein Ausgangspunkt mit Zeitzone, also ein Objekt
  mit `timeZone` oder eine Zeichenkette mit einer Anmerkung für die
  Zeitzone, ist ein `Temporal.ZonedDateTime`; bis 16e-2 warf er nach allen
  Prüfungen der Spezifikation einen RangeError, seit 16e-2 rechnen
  `compare`, `round` und `total` mit ihm. Andere Typen werfen wie in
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
- **`until` und `since` (16e-2):** Ohne `largestUnit` ist die größte
  Einheit `hour` (größer, wenn `smallestUnit` größer ist), die Rundungsart
  ohne Angabe `trunc`; `since` rechnet wie `until` mit der umgekehrten
  Rundungsart und kehrt das Ergebnis um. Mit Stunden oder kleineren
  Einheiten ist es die genaue Zeit zwischen den Zeitpunkten, auch bei
  verschiedenen Zeitzonen. Mit Tagen oder größeren Einheiten müssen die
  Zeitzonen gleich sein (sonst ein RangeError), und Tage zählen in der
  Ortszeit; ohne Übergänge ist das Ergebnis dann dasselbe wie bei
  `PlainDateTime.prototype.until` mit den Ortszeiten. Die Schrittweite muss
  wie bei `PlainDateTime` die nächstgrößere Einheit teilen, für Stunden
  also 24.
- **Korrektur um Tage (16e-2):** DifferenceZonedDateTime versucht vorwärts
  bis zu zwei, rückwärts bis zu einem Tag Korrektur. Mit festen Abständen
  passt immer schon die erste; der RangeError, den die Spezifikation für
  den Fall ohne Erfolg hat, ist ohne Übergänge nicht erreichbar.
- **`relativeTo` mit Zeitzone (16e-2):** Eine Zeichenkette mit `Z` nimmt
  den Zeitpunkt, eine mit Abstand vergleicht ihn wie `from` (ohne Sekunden
  auch mit dem auf Minuten gerundeten Abstand der Zeitzone) mit der Option
  `reject`, eine ohne Abstand nimmt die Ortszeit. Ein Objekt mit
  `timeZone` nimmt ein Feld `offset` genau, ebenfalls mit `reject`. Am
  unteren Rand mit negativem Abstand wirft der Text eines gültigen
  `ZonedDateTime` deshalb wie bei `from` einen RangeError.
  `Duration.compare` zählt beide Dauern ab dem Ausgangspunkt, sobald eine
  Tage oder größere Einheiten hat, sonst mit Tagen zu 24 Stunden. `round`
  gibt mit Tagen oder größeren Einheiten als `largestUnit` die Zeit in
  Stunden und kleineren Einheiten aus, wie TemporalDurationFromInternal mit
  `hour`.
- **Feste Abstände (16e-1):** Mit UTC und festen Abständen gibt es keine
  Übergänge. `getTimeZoneTransition` liest und prüft `direction` (ein
  String wird zu `{ direction }`, *undefined* ist ein TypeError) und gibt
  dann immer `null`. `disambiguation` wird gelesen und geprüft, ändert aber
  nichts. `hoursInDay` ist 24, nur am Rand ein RangeError, wenn der nächste
  Tag außerhalb der Grenzen beginnt, wie GetStartOfDay es verlangt.
- **Abstände in Texten (16e-1):** `from` mit einem Text vergleicht einen
  Abstand ohne Sekunden auch mit dem auf Minuten gerundeten Abstand der
  Zeitzone (~match-minutes~), einen mit Sekunden genau. `Z` nimmt den
  Zeitpunkt, ohne Abstand gilt die Ortszeit. Die Option `offset` hat für
  `from` die Vorgabe `reject`, für `with` die Vorgabe `prefer`; `with`
  rechnet mit dem Abstand des Objekts als Feld `offset`, wenn das Argument
  keinen nennt. Mit `prefer` und `reject` prüft InterpretISODateTimeOffset
  das Datum der Ortszeit mit CheckISODaysRange. Am unteren Rand mit einem
  negativen Abstand liegt es einen Tag vor dem Bereich; dann werfen `from`
  mit dem eigenen Text und `round` (außer auf eine Nanosekunde genau)
  einen RangeError, obwohl der Zeitpunkt gültig ist (Codex-Review zu
  16e-1).
- **Reihenfolge der Optionen (16e-1):** `from`, `with` und
  `toZonedDateTime` an `PlainDateTime` lesen `disambiguation`, `offset`
  und `overflow` (soweit sie sie haben) alphabetisch. `round` liest
  `roundingIncrement`, `roundingMode` (Vorgabe `halfExpand`) und
  `smallestUnit` (Pflicht); `day` erlaubt nur die Schrittweite 1, die
  Zeiteinheiten wie bei `PlainDateTime`. `toString` liest
  `calendarName`, `fractionalSecondDigits`, `offset`, `roundingMode`
  (Vorgabe `trunc`), `smallestUnit` und `timeZoneName` und prüft erst
  danach; `hour` ist ein RangeError.
- **Uhr (16d):** HostSystemUTCEpochNanoseconds ist der Haken
  `Host::current_time_nanoseconds`. Seine Vorgabe nimmt die Millisekunden
  von `Host::current_time` mal 10⁶, damit `Temporal.Now` und `Date.now()`
  zur selben Uhr gehören, auch mit einer festen Zeit und der streng
  steigenden Uhr des Test262-Hosts. Ohne Host liest die Engine die Uhr des
  Systems in Nanosekunden. Der Wert wird auf nsMinInstant bis nsMaxInstant
  begrenzt, wie die Spezifikation es verlangt.
- **Zeitzone der Umgebung (16d):** SystemTimeZoneIdentifier ist `UTC`, wenn
  `Host::time_zone` UTC liefert, sonst der feste Abstand auf ganze Minuten
  gerundet (`halfExpand`), etwa `+01:00`. Ab 23:59:30 ergäbe die Rundung
  `+24:00`, das kein gültiger Bezeichner ist; dann bleibt es bei `±23:59`.
  `plainDateTimeISO`, `plainDateISO` und `plainTimeISO` ohne Argument
  rechnen mit diesem Abstand.
- **Texte für `Instant` (16d):** Ein Text braucht `Z` oder einen Abstand;
  eine Sekunde 60 zählt als 59. Vor der Prüfung der Grenzen prüft
  CheckISODaysRange, dass das Datum höchstens 10⁸ Tage von 1970 entfernt
  ist. `toString` mit `timeZone` schreibt den Abstand auf Minuten gerundet.
- **IsPartialTemporalObject (16d):** Die Prüfung, ob ein Objekt schon ein
  Typ von Temporal mit Feldern ist, nimmt `Instant` wie `Duration` nicht
  aus; ein `Instant` als Argument von `with` ist also ein Objekt mit
  Feldern wie jedes andere, wie in der Spezifikation.
- **halfEven bei RoundNumberToIncrementAsIfPositive (16d):** Bei
  Gleichstand entscheidet jetzt die Parität des abgerundeten Quotienten,
  auch wenn er negativ ist. Vorher rundete die Funktion bei Gleichstand
  immer ab; das war nicht beobachtbar, weil sie vor 16d niemand aufrief.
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
  `minute` einen RangeError ergeben. `Instant` liest für `round`
  `roundingIncrement`, `roundingMode` (Vorgabe `halfExpand`) und
  `smallestUnit` (Pflicht) und für `toString` nach `smallestUnit` noch
  `timeZone`; dort ergibt nur `hour` einen RangeError. Die Felder eines Objekts für
  `from`, `with`, `add` und die übrigen liest
  ToTemporalPartialDurationRecord in alphabetischer Reihenfolge.

## Test262

`tools/testdata` holt `test/built-ins/Temporal/`, und `language.rs` nimmt
`Temporal` in die Teile von `built-ins/`. Von 4.605 Dateien laufen 4.595;
die zehn mit `Intl.Era-monthcode` sind Vorschläge. Nach 16e-2 bestehen
4.586, 241 mehr als nach 16e-1 und 1.125 mehr als nach 16d:

| Teil | Bestanden | Scheitern |
| --- | ---: | ---: |
| `Duration/` | 539 von 540 | 1 |
| `Instant/` | 467 von 467 | 0 |
| `Now/` | 66 von 66 | 0 |
| `PlainDate/` | 646 von 648 | 2 |
| `PlainDateTime/` | 768 von 770 | 2 |
| `PlainMonthDay/` | 199 von 199 | 0 |
| `PlainTime/` | 493 von 493 | 0 |
| `PlainYearMonth/` | 509 von 509 | 0 |
| direkt unter `Temporal/` | 5 von 5 | 0 |
| `ZonedDateTime/` | 894 von 898 | 4 |

Alle neun Dateien, die noch scheitern, erschöpfen die Quote von 100.000
Arbeitsschritten, weil sie hunderte Rechnungen in Schleifen machen: die
fünf aus 16c (`total/precision-exact-mathematical-values-7.js` unter
`Duration/`, je zwei unter `PlainDate/` und `PlainDateTime/`) und vier
unter `ZonedDateTime/`, `roundingmode-half-boundary.js` und
`same-epoch-nanoseconds.js` je unter `prototype/until/` und
`prototype/since/`. Die Quote bleibt. Die Zuordnung steht in
[m2-test262-ausfuehrung.md](m2-test262-ausfuehrung.md#temporal).
Außerhalb von `Temporal/` besteht keine Datei neu, und keine scheitert neu.
Insgesamt bestehen damit 46.702 der 48.882 Dateien ohne `intl402/` und
`staging/`, gut 95 Prozent (nach 16e-1 46.461). Gezählt wie auf
test262.fyi, also über 48.274 Dateien, sind es 96,7 Prozent (nach 16e-1
96,2); die beste große Engine dort, JavaScriptCore, hat 98,9 Prozent (Stand
29. November 2026, siehe [architektur.md §14](architektur.md#14-offene-entscheidungen)).
Bis dahin fehlen rund 1.040 Dateien, alle außerhalb von Temporal bis auf
die neun oben.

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
die Bezugsjahre, wie sie das Script selbst rechnet. Seit 16d prüft
`temporal-instant` `Temporal.Instant` aus einem BigInt, einem Text,
Millisekunden und einem `Date`: Gültigkeit, Nanosekunden, `toString`,
`add`, `round` und `until` wie von `mb-temporal` vorhergesagt, dazu
`epochMilliseconds`, die Summen und Differenzen mit BigInt im Script
nachgerechnet, `toString` gegen `toISOString` und `Temporal.Now.instant()`
zwischen zwei Aufrufen von `Date.now()`. Seit 16e-1 prüft
`temporal-zoned` `Temporal.ZonedDateTime` aus einem BigInt, einem Text,
einem Objekt mit Feldern und über `toZonedDateTimeISO`: Gültigkeit,
Zeitpunkt, Zeitzone, Ortszeit, `toString`, `withTimeZone`, `add`,
`subtract`, `round` und `startOfDay` wie von `mb-temporal` vorhergesagt,
dazu die Ortszeit gegen `Date` und BigInt, die Summen mit BigInt, `add`
und `round` in der Ortszeit gegen `PlainDateTime`, die Umwandlungen
zwischen den Typen und `Temporal.Now.zonedDateTimeISO`. Seit 16e-2 prüft
es auch `until` und `since` mit den Optionen der Eingabe und `round`,
`total` und `compare` einer `Duration` mit dem Datum als `relativeTo`, als
Objekt oder als Text: wie von `mb-temporal` vorhergesagt, dazu die genaue
Differenz mit BigInt, `since` als umgekehrtes `until`, `until` gegen
`PlainDateTime.prototype.until` mit den Ortszeiten, `add` mit dem Ergebnis
zurück zum Ziel und `round` mit `relativeTo` wie `until` zum Ende der
Dauer. Eingabe und
Prüfungen stehen in [fuzzing.md](fuzzing.md#ziele-und-grenzen). Wie bei `date` läuft
jede achte Eingabe auch im Belastungsmodus des Collectors.

## Anschluss

1. Die Zeitzonen der IANA als eigener Schritt mit einer Kopie der
   Datenbank unter `data/`. Erst dann gibt es Übergänge, und
   DisambiguatePossibleEpochNanoseconds, `getTimeZoneTransition`,
   `hoursInDay` außer 24 und die Korrektur um zwei Tage in
   DifferenceZonedDateTime werden beobachtbar.
2. Weitere Typen als Nummer im ersten Feld von `ObjectClass::Temporal`
   anlegen und ihre Rechnung in `mb-temporal`, nicht in `mb-js`.
3. Die erwarteten Fehlschläge in `erwartete-fehlschlaege-built-ins.txt`
   mit jedem Teil nachziehen.
