//! `Temporal.ZonedDateTime` über JavaScript, dazu
//! `Temporal.Now.zonedDateTimeISO`, `Instant.prototype.toZonedDateTimeISO`,
//! die Methoden `toZonedDateTime` von `PlainDate` und `PlainDateTime` und
//! `Temporal.Duration` mit einem `ZonedDateTime` als `relativeTo`,
//! verglichen mit der Rechnung in `mb-temporal` und mit unabhängigen
//! Rechnungen im Script, mit BigInt, mit `Date` und mit
//! `Temporal.PlainDateTime`.
//!
//! Bit 0 und 1 des ersten Bytes wählen, wie das Datum mit Zeitzone
//! entsteht: mit dem Konstruktor aus einem BigInt, mit `from` aus einem
//! Text, mit `from` aus einem Objekt mit Feldern oder über
//! `Temporal.Instant.prototype.toZonedDateTimeISO`. Bit 2 und 3 wählen die
//! Option `offset` von `from` (`reject`, `prefer`, `use`, `ignore`), Bit 4
//! macht die Zeitzone zu UTC statt zu einem festen Abstand, Bit 5 gibt dem
//! Objekt ein Feld `offset`, Bit 6 macht die zweite Zeitzone zu UTC, und
//! Bit 7 lässt `smallestUnit` bei `toString` weg. Das zweite Byte wählt
//! `smallestUnit` (Tage bis Nanosekunden) und `roundingMode`, das dritte
//! `roundingIncrement` und die übrigen Optionen von `toString`
//! (`timeZoneName`, `offset`, `calendarName`).
//!
//! Danach folgen zehn Bytes für die Nanosekunden mit Vorzeichen und ein
//! Byte, das sie verkleinert oder an eine Grenze legt, wie beim Ziel
//! `temporal-instant`; zwei Bytes für den Abstand der Zeitzone in Minuten
//! und zwei für den der zweiten Zeitzone; vier Bytes für das Jahr des
//! Objekts, je ein Byte für Monat, Tag, Stunde, Minute und Sekunde, je
//! zwei für Milli-, Mikro- und Nanosekunden und zwei für die Sekunden, um
//! die das Feld `offset` vom Abstand der Zeitzone abweicht; zuletzt eine
//! Dauer aus Jahren, Monaten und Wochen zu je einem Byte, Tagen zu zwei,
//! Stunden zu vier, Minuten zu zwei, Sekunden und Nanosekunden zu je vier
//! Bytes und ein Byte, das die Zeitfelder verkleinert und den Datumsteil
//! weglassen kann. Das letzte Byte gilt den Differenzen: Bit 0 bis 3 wählen
//! `largestUnit` (keine oder Jahre bis Nanosekunden), Bit 4 legt das Ziel
//! in die zweite Zeitzone, Bit 5 nimmt `since` statt `until`, Bit 6 gibt
//! `smallestUnit`, `roundingIncrement` und `roundingMode` des zweiten und
//! dritten Bytes mit, und Bit 7 gibt `relativeTo` als Text. Bei einem Text
//! ist der Rest der Text in Latin-1, und das Übrige steht fest.
//!
//! Rust sagt mit `mb_temporal` voraus, ob das Datum mit Zeitzone gültig
//! ist, welchen Zeitpunkt und welche Zeitzone es hat, dazu die Felder der
//! Ortszeit, den Abstand, `toString` mit und ohne Optionen,
//! `withTimeZone`, `add`, `subtract`, `round` und `startOfDay`, dazu
//! `until` oder `since` zum Ergebnis von `add` und `round` und `total` der
//! Dauer mit dem Datum als `relativeTo`. Das Script prüft:
//!
//! - Konstruktor, `from` und `toZonedDateTimeISO` werfen genau für
//!   ungültige Eingaben einen RangeError und haben sonst den
//!   vorhergesagten Zeitpunkt und die vorhergesagte Zeitzone.
//! - Die Getter sind wie vorhergesagt; Jahr bis Millisekunden und der
//!   Wochentag passen zu einem `Date` mit dem Zeitpunkt plus dem Abstand,
//!   die Bruchteile darunter zur Rechnung mit BigInt.
//! - `toInstant`, der Konstruktor, `toPlainDateTime`, `toPlainDate`,
//!   `toPlainTime`, `PlainDateTime.prototype.toZonedDateTime` und die
//!   Operationen `from` der anderen Typen passen zueinander.
//! - `toString` ist wie vorhergesagt und `from` liest es zurück; mit den
//!   Optionen der Eingabe ist es wie vorhergesagt und liest sich als
//!   `round` auf die Stellen des Texts zurück. Steht ein Abstand im Text
//!   und liegt das Datum der Ortszeit außerhalb von CheckISODaysRange
//!   (am unteren Rand mit negativem Abstand), wirft `from` wie in der
//!   Spezifikation einen RangeError. `toJSON` und
//!   `toLocaleString` sind `toString()`.
//! - `withTimeZone` ist wie vorhergesagt, zeigt denselben Zeitpunkt, und
//!   `compare` und `equals` unterscheiden genau die Zeitzone.
//!   `getTimeZoneTransition` ist ohne Übergänge `null`.
//! - `add` und `subtract` sind wie vorhergesagt; ohne Jahre, Monate und
//!   Wochen ist `add` die Summe der Nanosekunden mit BigInt und
//!   `subtract` danach die Umkehrung, sonst ist die Ortszeit dieselbe wie
//!   bei `Temporal.PlainDateTime.prototype.add`.
//! - `round` ist wie vorhergesagt, in der Ortszeit ein Vielfaches der
//!   Schrittweite, weniger als eine Schrittweite entfernt, auf der Seite
//!   der Rundungsart und in der Ortszeit wie
//!   `Temporal.PlainDateTime.prototype.round`.
//! - `startOfDay` ist wie vorhergesagt, Mitternacht desselben Tags,
//!   höchstens einen Tag früher, und gleich `withPlainTime()` und
//!   `PlainDate.prototype.toZonedDateTime`; `hoursInDay` ist 24 oder am
//!   Rand, wo der nächste Tag nicht mehr beginnt, wie vorhergesagt ein
//!   RangeError.
//!   `withPlainTime` mit der eigenen Uhrzeit und `with` mit einem Tag
//!   passen zu den Wegen über `Temporal.PlainDateTime`.
//! - `Temporal.Now.zonedDateTimeISO` liegt zwischen zwei Aufrufen von
//!   `Date.now()` und hat die Zeitzone der Eingabe.
//! - `until` ohne Optionen ist die Differenz der Nanosekunden mit BigInt,
//!   `since` ohne Optionen ihre Umkehrung, und `add` führt mit ihr zum
//!   Ziel.
//! - `until` und `since` mit den Optionen der Eingabe sind wie
//!   vorhergesagt; `since` ist `until` mit der umgekehrten Rundungsart,
//!   umgekehrt. In derselben Zeitzone ist das Ergebnis das von
//!   `PlainDateTime.prototype.until` mit den Ortszeiten. Ohne Rundung wirft
//!   es nur mit Tagen oder größeren Einheiten bei verschiedenen Zeitzonen
//!   oder außerhalb von CheckISODaysRange, und bis zu Sekunden als größter
//!   Einheit führt `add` mit dem Ergebnis zum Ziel, und `Duration.compare`
//!   findet es gleich der genauen Differenz.
//! - `round` und `total` der Dauer mit dem Datum als `relativeTo` sind wie
//!   vorhergesagt, mit dem Text am unteren Rand ein RangeError; `compare`
//!   findet die Dauer gleich der genauen Differenz und unterscheidet sie in
//!   der richtigen Richtung von einer um eine Nanosekunde kürzeren. In
//!   derselben Zeitzone ist `round` wie `until` zum
//!   Ende der Dauer und `total` der Dauer wie `total` des Ergebnisses von
//!   `until`.
//!
//! Erlaubt sind ein bestandenes Script und das Ende einer Quote. Wie beim
//! Ziel `temporal` läuft jede achte Eingabe außerdem im Belastungsmodus.

use mb_temporal::calendar::{Calendar, Fields, ShowCalendar};
use mb_temporal::date::{self, DateTime, IsoDate};
use mb_temporal::date_time;
use mb_temporal::duration::{Duration, LargestUnit, Precision, RoundOptions, seconds_precision};
use mb_temporal::instant;
use mb_temporal::parse::date_time::{
    Goal, offset_has_seconds, parse_iso_date_time, parse_offset_nanoseconds,
};
use mb_temporal::relative::{self, RelativeTo};
use mb_temporal::time::Overflow;
use mb_temporal::time_zone::{TimeZone, format_utc_offset_nanoseconds};
use mb_temporal::unit::validate_rounding_increment;
use mb_temporal::zoned::{
    self, Disambiguation, OffsetBehaviour, OffsetOption, ShowOffset, ShowTimeZone, ToStringOptions,
    ZonedDateTime,
};
use mb_temporal::{RoundingMode, Unit};

use crate::temporal::{Outcome, literal, run};
use crate::temporal_instant::{
    INCREMENTS, MODES, array, bigint, byte, bytes, nanoseconds, optional, string_literal,
};

/// Jede so vielte Eingabe läuft auch im Belastungsmodus.
const STRESS_EVERY: u32 = 8;
const HEADER: usize = 3;
/// Die Einheiten, auf die `round` runden kann.
const UNITS: [Unit; 7] = [
    Unit::Day,
    Unit::Hour,
    Unit::Minute,
    Unit::Second,
    Unit::Millisecond,
    Unit::Microsecond,
    Unit::Nanosecond,
];
const OFFSET_OPTIONS: [(OffsetOption, &str); 4] = [
    (OffsetOption::Reject, "reject"),
    (OffsetOption::Prefer, "prefer"),
    (OffsetOption::Use, "use"),
    (OffsetOption::Ignore, "ignore"),
];
const TIME_ZONE_NAMES: [(ShowTimeZone, &str); 4] = [
    (ShowTimeZone::Auto, "auto"),
    (ShowTimeZone::Never, "never"),
    (ShowTimeZone::Critical, "critical"),
    (ShowTimeZone::Auto, "auto"),
];
/// Die Dauer bei einem Text: Jahre, Monate, Wochen, Tage, Stunden,
/// Minuten, Sekunden und Nanosekunden.
const TEXT_DURATION: [i64; 8] = [0, 1, 0, 1, 25, 1, 1, 1];
/// Die Option `largestUnit` von `until`, `since` und `round`; `None` lässt
/// sie weg.
const LARGEST_UNITS: [Option<Unit>; 11] = [
    None,
    Some(Unit::Year),
    Some(Unit::Month),
    Some(Unit::Week),
    Some(Unit::Day),
    Some(Unit::Hour),
    Some(Unit::Minute),
    Some(Unit::Second),
    Some(Unit::Millisecond),
    Some(Unit::Microsecond),
    Some(Unit::Nanosecond),
];
/// Das Byte für die Differenzen bei einem Text: Monate mit den
/// Rundungsoptionen.
const TEXT_DIFFERENCE: u8 = 0x42;

const PRELUDE: &str = r#"
function fail(what) { throw "Fehler: " + what; }
var DAY = 86400000000000n;
var LENGTHS = { day: DAY, hour: 3600000000000n, minute: 60000000000n, second: 1000000000n,
  millisecond: 1000000n, microsecond: 1000n, nanosecond: 1n };
var LOCAL_NAMES = ["year", "month", "day", "hour", "minute", "second", "millisecond",
  "microsecond", "nanosecond", "dayOfWeek", "dayOfYear", "weekOfYear", "yearOfWeek",
  "daysInMonth", "daysInYear", "inLeapYear"];
function same(a, b, what) {
  for (var i = 0; i < b.length; i++) if (!Object.is(a[i], b[i])) fail(what + ": " + i + " " + a[i] + " statt " + b[i]);
}
function attempt(f) {
  try { return f(); } catch (e) { if (e instanceof RangeError) return null; throw e; }
}
function ns(z) { return z === null ? null : z.epochNanoseconds; }
function sameNs(a, b, what) { if (a !== b) fail(what + ": " + a + " statt " + b); }
function floorDiv(a, b) {
  var q = a / b;
  return a % b !== 0n && (a < 0n) !== (b < 0n) ? q - 1n : q;
}
function mod(a, b) { var r = a % b; return r < 0n ? r + b : r; }
// Mit einem Abstand im Text und der Option reject prüft
// InterpretISODateTimeOffset das Datum der Ortszeit mit CheckISODaysRange.
// Am unteren Rand liegt es mit einem negativen Abstand einen Tag davor.
function readable(z) {
  var days = floorDiv(z.epochNanoseconds + BigInt(z.offsetNanoseconds), DAY);
  return days >= -100000000n && days <= 100000000n;
}
function readsBack(text, z, local) {
  var back = attempt(function () { return Temporal.ZonedDateTime.from(text); });
  return !local || readable(z) ? back !== null && back.equals(z) : back === null;
}
"#;

const CHECKS: &str = r#"
function main() {
  var before = Date.now(), now = Temporal.Now.zonedDateTimeISO(ZONE), after = Date.now();
  if (!(now instanceof Temporal.ZonedDateTime) || now.timeZoneId !== ZONE ||
      now.epochMilliseconds < before || now.epochMilliseconds > after) fail("Now");
  var a = attempt(MAKE);
  sameNs(ns(a), NS, "Erzeugen");
  if (a === null) return true;
  if (a.timeZoneId !== ZONE || a.calendarId !== "iso8601") fail("Zeitzone: " + a.timeZoneId);
  same(LOCAL_NAMES.map(function (name) { return a[name]; }), LOCAL, "Felder");
  if (a.offsetNanoseconds !== OFFSET_NS || a.offset !== OFFSET) fail("Abstand: " + a.offset);
  if (attempt(function () { return a.hoursInDay; }) !== HOURS) fail("hoursInDay");
  if (a.daysInWeek !== 7 || a.monthsInYear !== 12 || a.era !== undefined || a.eraYear !== undefined) fail("feste Getter");
  if (a.epochMilliseconds !== Number(floorDiv(NS, 1000000n))) fail("epochMilliseconds");
  var local = NS + BigInt(OFFSET_NS), ms = floorDiv(local, 1000000n);
  if (ms >= -8640000000000000n && ms <= 8640000000000000n) {
    var d = new Date(Number(ms));
    same([a.year, a.month, a.day, a.hour, a.minute, a.second, a.millisecond, a.dayOfWeek],
      [d.getUTCFullYear(), d.getUTCMonth() + 1, d.getUTCDate(), d.getUTCHours(),
       d.getUTCMinutes(), d.getUTCSeconds(), d.getUTCMilliseconds(), (d.getUTCDay() + 6) % 7 + 1], "Date");
  }
  if (BigInt(a.microsecond * 1000 + a.nanosecond) !== mod(local, 1000000n)) fail("Bruchteile");
  if (!a.toInstant().equals(Temporal.Instant.fromEpochNanoseconds(NS))) fail("toInstant");
  if (!Temporal.Instant.fromEpochNanoseconds(NS).toZonedDateTimeISO(ZONE).equals(a)) fail("toZonedDateTimeISO");
  if (!new Temporal.ZonedDateTime(NS, ZONE).equals(a)) fail("Konstruktor");
  if (!Temporal.ZonedDateTime.from(a, { offset: OPTION }).equals(a)) fail("from mit sich");
  var p = a.toPlainDateTime();
  if (!p.toPlainDate().equals(a.toPlainDate()) || !p.toPlainTime().equals(a.toPlainTime())) fail("toPlain");
  if (p.year !== a.year || p.day !== a.day || p.hour !== a.hour || p.nanosecond !== a.nanosecond) fail("PlainDateTime");
  if (!p.toZonedDateTime(ZONE).equals(a)) fail("PlainDateTime.prototype.toZonedDateTime");
  if (!Temporal.PlainDateTime.from(a).equals(p) || !Temporal.PlainDate.from(a).equals(a.toPlainDate()) ||
      !Temporal.PlainTime.from(a).equals(a.toPlainTime())) fail("from der anderen Typen");
  var text = a.toString();
  if (text !== TEXT) fail("toString: " + text);
  if (a.toJSON() !== text || a.toLocaleString() !== text) fail("toJSON");
  if (!readsBack(text, a, true)) fail("zurück: " + text);
  var options = { roundingMode: MODE, timeZoneName: TZ_NAME, offset: SHOW_OFFSET, calendarName: CALENDAR_NAME };
  if (STRING_UNIT !== undefined) options.smallestUnit = STRING_UNIT;
  var shown = attempt(function () { return a.toString(options); });
  if (shown !== STRING) fail("toString mit Optionen: " + shown + " statt " + STRING);
  if (shown !== null && TZ_NAME !== "never") {
    // Bis zur Minute ist die Rundung in der Ortszeit die des Zeitpunkts.
    var steps = { smallestUnit: STEP[0], roundingIncrement: STEP[1], roundingMode: MODE };
    var expected = new Temporal.ZonedDateTime(a.toInstant().round(steps).epochNanoseconds, ZONE);
    // round prüft das Datum der Ortszeit wie from mit CheckISODaysRange,
    // außer bei Nanosekunden in Schritten von 1.
    var exact = attempt(function () { return a.round(steps); });
    if (exact === null ? readable(expected) : !exact.equals(expected)) fail("round auf die Stellen: " + shown);
    if (!readsBack(shown, expected, SHOW_OFFSET !== "never")) fail("zurück mit Optionen: " + shown);
  }
  var b = a.withTimeZone(ZONE2);
  if (b.toString() !== WITH_ZONE) fail("withTimeZone: " + String(b));
  if (Temporal.ZonedDateTime.compare(a, b) !== 0 || a.equals(b) !== (ZONE === ZONE2) ||
      !b.toInstant().equals(a.toInstant())) fail("compare");
  var later = attempt(function () { return a.add({ nanoseconds: 1 }); });
  if (later !== null && (Temporal.ZonedDateTime.compare(a, later) !== -1 ||
      Temporal.ZonedDateTime.compare(later, b) !== 1 || later.equals(a))) fail("compare später");
  if (a.getTimeZoneTransition("next") !== null || a.getTimeZoneTransition({ direction: "previous" }) !== null) fail("Übergang");
  var duration = { years: DUR[0], months: DUR[1], weeks: DUR[2], days: DUR[3], hours: DUR[4],
    minutes: DUR[5], seconds: DUR[6], nanoseconds: DUR[7] };
  var added = attempt(function () { return a.add(duration); });
  sameNs(ns(added), ADD, "add");
  var subtracted = attempt(function () { return a.subtract(duration); });
  sameNs(ns(subtracted), SUB, "subtract");
  if (added !== null) {
    if (DUR[0] === 0 && DUR[1] === 0 && DUR[2] === 0) {
      var t = BigInt(DUR[3]) * DAY + BigInt(DUR[4]) * LENGTHS.hour + BigInt(DUR[5]) * LENGTHS.minute +
        BigInt(DUR[6]) * LENGTHS.second + BigInt(DUR[7]);
      if (added.epochNanoseconds !== NS + t) fail("add mit BigInt");
      var back = attempt(function () { return added.subtract(duration); });
      if (back === null || !back.equals(a)) fail("subtract nach add");
    }
    var plain = attempt(function () { return p.add(duration); });
    if (plain !== null && !added.toPlainDateTime().equals(plain)) fail("add wie PlainDateTime: " + String(plain));
  }
  var r = attempt(function () { return a.round({ smallestUnit: SU, roundingIncrement: INC, roundingMode: MODE }); });
  sameNs(ns(r), ROUND, "round");
  if (r !== null) {
    var step = LENGTHS[SU] * BigInt(INC), diff = r.epochNanoseconds - NS;
    if (mod(r.epochNanoseconds + BigInt(OFFSET_NS), step) !== 0n || diff >= step || -diff >= step) fail("Schritt von round: " + String(r));
    var up = MODE === "ceil" || MODE === "expand", down = MODE === "floor" || MODE === "trunc";
    if ((up && diff < 0n) || (down && diff > 0n)) fail("Richtung von round: " + String(r));
    if (MODE.indexOf("half") === 0 && (diff * 2n > step || -diff * 2n > step)) fail("halb bei round: " + String(r));
    var rounded = attempt(function () {
      return p.round({ smallestUnit: SU, roundingIncrement: INC, roundingMode: MODE });
    });
    if (rounded !== null && !r.toPlainDateTime().equals(rounded)) fail("round wie PlainDateTime: " + String(rounded));
  }
  var s = attempt(function () { return a.startOfDay(); });
  sameNs(ns(s), START, "startOfDay");
  if (s !== null) {
    if (s.hour !== 0 || s.minute !== 0 || s.second !== 0 || s.millisecond !== 0 || s.microsecond !== 0 ||
        s.nanosecond !== 0 || !s.toPlainDate().equals(a.toPlainDate())) fail("Anfang des Tags");
    if (s.epochNanoseconds > NS || NS - s.epochNanoseconds >= DAY) fail("Länge des Tags");
    if (!a.toPlainDate().toZonedDateTime(ZONE).equals(s) || !a.withPlainTime().equals(s)) fail("PlainDate.prototype.toZonedDateTime");
  }
  var w = attempt(function () { return a.withPlainTime(a.toPlainTime()); });
  if (w === null || !w.equals(a)) fail("withPlainTime");
  var x = attempt(function () { return a.with({ day: 1 }); });
  var y = attempt(function () { return p.with({ day: 1 }).toZonedDateTime(ZONE); });
  sameNs(ns(x), ns(y), "with");
  var other = added === null ? a : added;
  if (DIFF_ZONE) other = other.withTimeZone(ZONE2);
  var gap = other.epochNanoseconds - NS;
  var exact = a.until(other);
  if (exact.years !== 0 || exact.months !== 0 || exact.weeks !== 0 || exact.days !== 0 ||
      BigInt(exact.hours) * LENGTHS.hour + BigInt(exact.minutes) * LENGTHS.minute +
      BigInt(exact.seconds) * LENGTHS.second + BigInt(exact.milliseconds) * LENGTHS.millisecond +
      BigInt(exact.microseconds) * LENGTHS.microsecond + BigInt(exact.nanoseconds) !== gap) fail("until mit BigInt: " + exact);
  if (a.since(other).toString() !== exact.negated().toString() ||
      a.add(exact).epochNanoseconds !== other.epochNanoseconds) fail("since und add nach until: " + exact);
  var settings = {};
  if (LU !== undefined) settings.largestUnit = LU;
  if (ROUNDED) { settings.smallestUnit = SU; settings.roundingIncrement = INC; settings.roundingMode = MODE; }
  var v = attempt(function () { return SINCE ? a.since(other, settings) : a.until(other, settings); });
  if ((v === null ? null : v.toString()) !== UNTIL) fail("until oder since: " + String(v) + " statt " + UNTIL);
  if (v !== null && SINCE) {
    // since rechnet wie until mit der umgekehrten Rundungsart und kehrt
    // das Ergebnis um.
    var w = attempt(function () {
      return a.until(other, { largestUnit: LU, smallestUnit: settings.smallestUnit,
        roundingIncrement: settings.roundingIncrement, roundingMode: ROUNDED ? NEG_MODE : undefined });
    });
    if (w === null || w.negated().toString() !== v.toString()) fail("since als umgekehrtes until: " + String(w));
  }
  // Ohne Übergänge ist die Differenz in einer Zeitzone die der Ortszeiten.
  var sameZone = other.timeZoneId === ZONE;
  if (v !== null && LU !== undefined && sameZone) {
    var pv = attempt(function () {
      var o = other.toPlainDateTime();
      return SINCE ? p.since(o, settings) : p.until(o, settings);
    });
    if (pv !== null && pv.toString() !== v.toString()) fail("until wie PlainDateTime: " + pv);
  }
  // Ohne Rundung wirft until nur mit Tagen oder größeren Einheiten, bei
  // verschiedenen Zeitzonen oder außerhalb von CheckISODaysRange.
  if (v === null && !ROUNDED && (!DATE_UNIT || (sameZone && readable(a) && readable(other)))) fail("until wirft");
  // Ohne Rundung und mit Feldern, die die Zahl genau halten, führt das
  // Ergebnis von until zum Ziel.
  var direct = v !== null && !ROUNDED && !SINCE && EXACT_UNIT;
  if (direct && (a.add(v).epochNanoseconds !== other.epochNanoseconds ||
      Temporal.Duration.compare(v, exact, { relativeTo: a }) !== 0)) fail("add und compare nach until: " + v);
  var rel = REL_TEXT ? text : a, relOk = !REL_TEXT || readable(a);
  var dur = attempt(function () { return Temporal.Duration.from(duration); });
  if (dur !== null) {
    settings.relativeTo = rel;
    var q = attempt(function () { return dur.round(settings); });
    if ((q === null ? null : q.toString()) !== (relOk ? ROUND_REL : null)) fail("round mit relativeTo: " + String(q));
    var total = attempt(function () { return dur.total({ unit: TOTAL_UNIT, relativeTo: rel }); });
    if (!Object.is(total, relOk ? TOTAL_REL : null)) fail("total mit relativeTo: " + total);
    if (added !== null && attempt(function () {
      return Temporal.Duration.compare(dur, exact, { relativeTo: rel });
    }) !== (relOk ? 0 : null)) fail("compare mit relativeTo");
    // Eine Nanosekunde weniger weit liegt das Ende zwischen Start und Ziel.
    if (added !== null && gap !== 0n && attempt(function () {
      var shorter = exact.add({ nanoseconds: gap > 0n ? -1 : 1 });
      return Temporal.Duration.compare(dur, shorter, { relativeTo: rel });
    }) !== (relOk ? (gap > 0n ? 1 : -1) : null)) fail("compare mit kürzerer Dauer");
    // round mit relativeTo rechnet wie until zum Ende der Dauer.
    var sameEnd = !SINCE && !DIFF_ZONE && added !== null && gap !== 0n && LU !== undefined;
    if (sameEnd && q !== null && v !== null && q.toString() !== v.toString()) fail("round wie until: " + q);
    if (sameEnd && direct) {
      var tv = attempt(function () { return v.total({ unit: TOTAL_UNIT, relativeTo: rel }); });
      if (!Object.is(tv, total)) fail("total von until: " + tv);
    }
  }
  return true;
}
main();
"#;

/// Die Art der Eingabe aus Bit 0 und 1.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Nanoseconds,
    Text,
    Fields,
    Instant,
}

/// Was eine Eingabe festlegt.
struct Input {
    kind: Kind,
    control: u8,
    rounding: u8,
    options: u8,
    text: String,
    rest: Vec<u8>,
}

/// Die Felder des Objekts für `from`.
struct Bag {
    year: i64,
    month: u8,
    day: u8,
    hour: u8,
    minute: u8,
    second: u8,
    millisecond: u16,
    microsecond: u16,
    nanosecond: u16,
    /// Der Text im Feld `offset`, wenn es eines gibt.
    offset: Option<String>,
}

/// Was das Byte für die Differenzen festlegt.
struct Difference {
    /// Die Option `largestUnit`.
    largest: Option<Unit>,
    /// Das Ziel in der zweiten Zeitzone.
    other_zone: bool,
    /// `since` statt `until`.
    since: bool,
    /// Mit `smallestUnit`, `roundingIncrement` und `roundingMode`.
    rounded: bool,
    /// `relativeTo` als Text statt als Temporal.ZonedDateTime.
    text: bool,
}

pub fn temporal_zoned(data: &[u8]) {
    if data.len() > crate::MAX_INPUT {
        return;
    }
    let input = input(data);
    let source = script(&input);
    let normal = run(&source, false);
    let sum = data
        .iter()
        .fold(0u32, |sum, &byte| sum.wrapping_add(u32::from(byte)));
    if sum % STRESS_EVERY != 0 {
        return;
    }
    let stress = run(&source, true);
    if normal != Outcome::OutOfMemory && stress != Outcome::OutOfMemory {
        assert_eq!(normal, stress, "Ergebnis hängt vom Collector ab");
    }
}

fn input(data: &[u8]) -> Input {
    let [control, rounding, options] = bytes::<HEADER>(data, 0);
    let rest = data.get(HEADER..).unwrap_or(&[]).to_vec();
    let kind = match control & 3 {
        0 => Kind::Nanoseconds,
        1 => Kind::Text,
        2 => Kind::Fields,
        _ => Kind::Instant,
    };
    let text = match kind {
        Kind::Text => rest.iter().map(|&byte| char::from(byte)).collect(),
        _ => String::new(),
    };
    Input {
        kind,
        control,
        rounding,
        options,
        text,
        rest,
    }
}

/// Eine Zeitzone aus zwei Bytes mit dem Abstand in Minuten, dem Betrag
/// nach unter einem Tag, oder UTC.
fn zone_of(rest: &[u8], start: usize, utc: bool) -> TimeZone {
    if utc {
        return TimeZone::Utc;
    }
    TimeZone::Offset(i16::from_le_bytes(bytes(rest, start)) % 1440)
}

/// Die Felder des Objekts; Monat und Tag 0 sind ein RangeError, zu große
/// Werte werden mit `constrain` kleiner.
fn bag(input: &Input, time_zone: TimeZone) -> Bag {
    let rest = &input.rest;
    let small = |start| u16::from_le_bytes(bytes(rest, start)) % 1100;
    let offset = (input.control & 0x20 != 0).then(|| {
        let delta = i64::from(i16::from_le_bytes(bytes(rest, 30)));
        format_utc_offset_nanoseconds(time_zone.offset_nanoseconds() + delta * 1_000_000_000)
    });
    Bag {
        year: i64::from(i32::from_le_bytes(bytes(rest, 15)) % 300_000),
        month: byte(rest, 19) % 16,
        day: byte(rest, 20) % 40,
        hour: byte(rest, 21) % 30,
        minute: byte(rest, 22) % 64,
        second: byte(rest, 23) % 64,
        millisecond: small(24),
        microsecond: small(26),
        nanosecond: small(28),
        offset,
    }
}

/// Die Dauer für `add`: Jahre, Monate, Wochen, Tage, Stunden, Minuten,
/// Sekunden und Nanosekunden, alle mit dem Vorzeichen der Nanosekunden.
fn duration_fields(input: &Input) -> [i64; 8] {
    if input.kind == Kind::Text {
        return TEXT_DURATION;
    }
    let rest = &input.rest;
    let control = byte(rest, 51);
    let shift = u32::from(control & 0x0F) * 2;
    let date = control & 0x10 == 0;
    let fields = [
        if date {
            i64::from(byte(rest, 32) as i8)
        } else {
            0
        },
        if date {
            i64::from(byte(rest, 33) as i8)
        } else {
            0
        },
        if date {
            i64::from(byte(rest, 34) as i8)
        } else {
            0
        },
        i64::from(i16::from_le_bytes(bytes(rest, 35))),
        i64::from(i32::from_le_bytes(bytes(rest, 37)) >> shift),
        i64::from(i16::from_le_bytes(bytes(rest, 41))),
        i64::from(i32::from_le_bytes(bytes(rest, 43)) >> shift),
        i64::from(i32::from_le_bytes(bytes(rest, 47)) >> shift),
    ];
    let sign = if fields[7] < 0 { -1 } else { 1 };
    fields.map(|field| field.abs() * sign)
}

/// ToTemporalZonedDateTime für einen Text, wie `mb_temporal` ihn liest.
fn from_text(text: &str, option: OffsetOption) -> Option<ZonedDateTime> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let parse = parse_iso_date_time(&units, &[Goal::DateTime { zoned: true }]).ok()?;
    let annotation: Vec<u16> = parse
        .time_zone
        .annotation
        .as_ref()?
        .encode_utf16()
        .collect();
    let time_zone = TimeZone::from_string(&annotation).ok()?;
    let calendar = Calendar::canonicalize(parse.calendar.as_deref().unwrap_or("iso8601")).ok()?;
    let offset: Option<Vec<u16>> = parse
        .time_zone
        .offset
        .as_ref()
        .map(|offset| offset.encode_utf16().collect());
    let match_minutes = !offset.as_deref().is_some_and(offset_has_seconds);
    let date = IsoDate {
        year: parse.year.unwrap_or(0),
        month: parse.month,
        day: parse.day,
    };
    let (behaviour, offset) = if parse.time_zone.z {
        (OffsetBehaviour::Exact, 0)
    } else if let Some(offset) = &offset {
        (
            OffsetBehaviour::Option,
            parse_offset_nanoseconds(offset).ok()?,
        )
    } else {
        (OffsetBehaviour::Wall, 0)
    };
    let epoch_nanoseconds = zoned::interpret_offset(
        date,
        parse.time,
        behaviour,
        offset,
        time_zone,
        Disambiguation::Compatible,
        option,
        match_minutes,
    )
    .ok()?;
    Some(ZonedDateTime {
        epoch_nanoseconds,
        time_zone,
        calendar,
    })
}

/// ToTemporalZonedDateTime für das Objekt.
fn from_bag(bag: &Bag, time_zone: TimeZone, option: OffsetOption) -> Option<ZonedDateTime> {
    // ToPositiveIntegerWithTruncation für Monat und Tag.
    if bag.month == 0 || bag.day == 0 {
        return None;
    }
    let offset = match &bag.offset {
        Some(text) => {
            let units: Vec<u16> = text.encode_utf16().collect();
            Some(parse_offset_nanoseconds(&units).ok()?)
        }
        None => None,
    };
    let mut fields = Fields {
        year: Some(bag.year as f64),
        month: Some(f64::from(bag.month)),
        day: Some(f64::from(bag.day)),
        hour: Some(f64::from(bag.hour)),
        minute: Some(f64::from(bag.minute)),
        second: Some(f64::from(bag.second)),
        millisecond: Some(f64::from(bag.millisecond)),
        microsecond: Some(f64::from(bag.microsecond)),
        nanosecond: Some(f64::from(bag.nanosecond)),
        ..Fields::default()
    };
    let date_time =
        date_time::interpret_fields(Calendar::Iso8601, &mut fields, Overflow::Constrain).ok()?;
    let (behaviour, offset) = match offset {
        Some(offset) => (OffsetBehaviour::Option, offset),
        None => (OffsetBehaviour::Wall, 0),
    };
    let epoch_nanoseconds = zoned::interpret_offset(
        date_time.date,
        Some(date_time.time),
        behaviour,
        offset,
        time_zone,
        Disambiguation::Compatible,
        option,
        false,
    )
    .ok()?;
    Some(ZonedDateTime {
        epoch_nanoseconds,
        time_zone,
        calendar: Calendar::Iso8601,
    })
}

/// Das Datum mit Zeitzone als Ausdruck, die Zeitzone, die das Script
/// erwartet, und was `mb_temporal` darüber sagt.
fn first(input: &Input, option: (OffsetOption, &str)) -> (String, TimeZone, Option<ZonedDateTime>) {
    let time_zone = zone_of(&input.rest, 11, input.control & 0x10 != 0);
    let zone = string_literal(&time_zone.identifier());
    let valid = |value: i128| {
        instant::is_valid_epoch_nanoseconds(value).then_some(ZonedDateTime {
            epoch_nanoseconds: value,
            time_zone,
            calendar: Calendar::Iso8601,
        })
    };
    match input.kind {
        Kind::Nanoseconds => {
            let value = nanoseconds(&input.rest);
            (
                format!("new Temporal.ZonedDateTime({value}n, {zone})"),
                time_zone,
                valid(value),
            )
        }
        Kind::Instant => {
            let value = nanoseconds(&input.rest);
            (
                format!(
                    "Temporal.Instant.fromEpochNanoseconds({value}n).toZonedDateTimeISO({zone})"
                ),
                time_zone,
                valid(value),
            )
        }
        Kind::Text => {
            let expected = from_text(&input.text, option.0);
            (
                format!(
                    "Temporal.ZonedDateTime.from({}, {{ offset: \"{}\" }})",
                    string_literal(&input.text),
                    option.1
                ),
                expected.map_or(TimeZone::Utc, |zoned| zoned.time_zone),
                expected,
            )
        }
        Kind::Fields => {
            let bag = bag(input, time_zone);
            let offset = bag.offset.as_ref().map_or_else(String::new, |offset| {
                format!("offset: {}, ", string_literal(offset))
            });
            (
                format!(
                    "Temporal.ZonedDateTime.from({{ year: {}, month: {}, day: {}, hour: {}, \
                     minute: {}, second: {}, millisecond: {}, microsecond: {}, nanosecond: {}, \
                     {offset}timeZone: {zone} }}, {{ offset: \"{}\" }})",
                    bag.year,
                    bag.month,
                    bag.day,
                    bag.hour,
                    bag.minute,
                    bag.second,
                    bag.millisecond,
                    bag.microsecond,
                    bag.nanosecond,
                    option.1
                ),
                time_zone,
                from_bag(&bag, time_zone, option.0),
            )
        }
    }
}

/// Die Getter der Ortszeit in der Reihenfolge von `LOCAL_NAMES`.
fn local(zoned: ZonedDateTime) -> String {
    let DateTime { date, time } = zoned::date_time_for(zoned.time_zone, zoned.epoch_nanoseconds);
    let week = date::week_of_year(date);
    let mut values: Vec<String> = [date.year as f64, f64::from(date.month), f64::from(date.day)]
        .into_iter()
        .chain(time.fields())
        .chain([
            f64::from(date::day_of_week(date)),
            f64::from(date::day_of_year(date)),
            f64::from(week.week),
            week.year as f64,
            f64::from(date::days_in_month(date.year, date.month)),
            f64::from(date::days_in_year(date.year)),
        ])
        .map(literal)
        .collect();
    values.push(date::is_leap_year(date.year).to_string());
    format!("[{}]", values.join(", "))
}

/// Die Optionen von `toString` aus der Eingabe.
struct StringOptions {
    unit: Option<Unit>,
    time_zone: (ShowTimeZone, &'static str),
    show_offset: bool,
    calendar: bool,
}

fn string_options(input: &Input, smallest: Unit) -> StringOptions {
    let high = input.options >> 4;
    StringOptions {
        unit: (input.control & 0x80 == 0).then_some(smallest),
        time_zone: TIME_ZONE_NAMES[usize::from(high & 3)],
        show_offset: high & 4 == 0,
        calendar: high & 8 != 0,
    }
}

/// `toString` mit den Optionen der Eingabe und die Rundung, die `from` aus
/// dem Text zurückliest (Einheit und Schrittweite für `round`); `None`
/// für einen RangeError.
fn shown(
    zoned: ZonedDateTime,
    mode: RoundingMode,
    options: &StringOptions,
) -> Option<(String, Unit, i128)> {
    if matches!(options.unit, Some(Unit::Day | Unit::Hour)) {
        return None;
    }
    let precision = seconds_precision(options.unit, None);
    let text = zoned::to_iso_string(
        zoned,
        ToStringOptions {
            precision: precision.precision,
            show_calendar: if options.calendar {
                ShowCalendar::Always
            } else {
                ShowCalendar::Auto
            },
            show_time_zone: options.time_zone.0,
            show_offset: if options.show_offset {
                ShowOffset::Auto
            } else {
                ShowOffset::Never
            },
            increment: precision.increment,
            unit: precision.unit,
            mode,
        },
    );
    // Ohne feste Stellen zeigt der Text alle Nanosekunden.
    let (step_unit, step) = match precision.precision {
        Precision::Auto => (Unit::Nanosecond, 1),
        _ => (precision.unit, precision.increment),
    };
    Some((text, step_unit, step))
}

/// Temporal.ZonedDateTime.prototype.round nach `mb_temporal`: `None` für
/// einen RangeError.
fn round(zoned: ZonedDateTime, increment: i128, unit: Unit, mode: RoundingMode) -> Option<i128> {
    let (maximum, inclusive) = if unit == Unit::Day {
        (1, true)
    } else {
        (unit.maximum_increment()?, false)
    };
    validate_rounding_increment(increment, maximum, inclusive).ok()?;
    if unit == Unit::Nanosecond && increment == 1 {
        return Some(zoned.epoch_nanoseconds);
    }
    zoned::round(zoned, increment, unit, mode).ok()
}

fn difference(input: &Input) -> Difference {
    let control = if input.kind == Kind::Text {
        TEXT_DIFFERENCE
    } else {
        byte(&input.rest, 52)
    };
    Difference {
        largest: LARGEST_UNITS[usize::from(control & 0x0F) % LARGEST_UNITS.len()],
        other_zone: control & 0x10 != 0,
        since: control & 0x20 != 0,
        rounded: control & 0x40 != 0,
        text: control & 0x80 != 0,
    }
}

/// GetDifferenceSettings mit den Optionen der Eingabe: größte Einheit,
/// Schrittweite, kleinste Einheit und Rundungsart; `None` für einen
/// RangeError.
fn difference_settings(
    largest: Option<Unit>,
    rounded: Option<(Unit, i128, RoundingMode)>,
    since: bool,
) -> Option<(Unit, i128, Unit, RoundingMode)> {
    let (smallest, increment, mode) = rounded.unwrap_or((Unit::Nanosecond, 1, RoundingMode::Trunc));
    let mode = if since { mode.negate() } else { mode };
    let largest = largest.unwrap_or(Unit::Hour.larger(smallest));
    if largest.larger(smallest) != largest {
        return None;
    }
    if let Some(maximum) = smallest.maximum_increment() {
        validate_rounding_increment(increment, maximum, false).ok()?;
    }
    Some((largest, increment, smallest, mode))
}

fn duration_text(duration: Duration) -> String {
    string_literal(&duration.to_iso_string(Precision::Auto))
}

fn script(input: &Input) -> String {
    let smallest = UNITS[usize::from(input.rounding & 0x0F) % UNITS.len()];
    let mode = MODES[usize::from(input.rounding >> 4) % MODES.len()];
    let increment = INCREMENTS[usize::from(input.options & 0x0F)];
    let option = OFFSET_OPTIONS[usize::from((input.control >> 2) & 3)];
    let (make, time_zone, first) = first(input, option);
    let second_zone = if input.kind == Kind::Text {
        TimeZone::Offset(-330)
    } else {
        zone_of(&input.rest, 13, input.control & 0x40 != 0)
    };
    let fields = duration_fields(input);
    let duration = Duration::new([
        fields[0] as f64,
        fields[1] as f64,
        fields[2] as f64,
        fields[3] as f64,
        fields[4] as f64,
        fields[5] as f64,
        fields[6] as f64,
        0.0,
        0.0,
        fields[7] as f64,
    ])
    .ok();
    let options = string_options(input, smallest);
    let add = |negate: bool| {
        let zoned = first?;
        let duration = duration?;
        let duration = if negate { duration.negated() } else { duration };
        zoned::add(zoned, &duration, Overflow::Constrain).ok()
    };
    let shown = first.and_then(|zoned| shown(zoned, mode, &options));
    let (string, step) = match &shown {
        Some((text, unit, step)) => (
            string_literal(text),
            format!("[\"{}\", {step}]", unit.singular()),
        ),
        None => ("null".to_owned(), "null".to_owned()),
    };
    let text =
        first.map(|zoned| string_literal(&zoned::to_iso_string(zoned, ToStringOptions::AUTO)));
    let with_zone = first.map(|zoned| {
        let moved = ZonedDateTime {
            time_zone: second_zone,
            ..zoned
        };
        string_literal(&zoned::to_iso_string(moved, ToStringOptions::AUTO))
    });
    let start = first.and_then(|zoned| {
        let date = zoned::date_time_for(zoned.time_zone, zoned.epoch_nanoseconds).date;
        zoned::start_of_day(zoned.time_zone, date).ok()
    });
    let rounded = first.and_then(|zoned| round(zoned, i128::from(increment), smallest, mode));
    // Am Rand fehlt der Anfang des nächsten Tags; dann ist es ein RangeError.
    let hours = first.and_then(|zoned| zoned::hours_in_day(zoned).ok());
    let difference = difference(input);
    let rounding = difference
        .rounded
        .then_some((smallest, i128::from(increment), mode));
    let settings = difference_settings(difference.largest, rounding, difference.since);
    // Das Ziel ist das Ergebnis von `add` oder ohne es das Datum selbst.
    let other = first.map(|zoned| ZonedDateTime {
        epoch_nanoseconds: add(false).unwrap_or(zoned.epoch_nanoseconds),
        time_zone: if difference.other_zone {
            second_zone
        } else {
            zoned.time_zone
        },
        ..zoned
    });
    let until = first.zip(other).and_then(|(one, two)| {
        let (largest, increment, smallest, mode) = settings?;
        let result = zoned::until(one, two, largest, increment, smallest, mode).ok()?;
        Some(if difference.since {
            result.negated()
        } else {
            result
        })
    });
    let round_options = RoundOptions {
        largest_unit: difference
            .largest
            .map_or(LargestUnit::Unset, LargestUnit::Unit),
        smallest_unit: rounding.map(|(unit, _, _)| unit),
        increment: rounding.map_or(1, |(_, increment, _)| increment),
        mode: rounding.map_or(RoundingMode::HalfExpand, |(_, _, mode)| mode),
    };
    let round_relative = first.and_then(|zoned| {
        relative::round(&duration?, round_options, Some(RelativeTo::Zoned(zoned))).ok()
    });
    let total_unit = difference.largest.unwrap_or(smallest);
    let total_relative = first.and_then(|zoned| {
        relative::total(&duration?, total_unit, Some(RelativeTo::Zoned(zoned))).ok()
    });
    // Bis zu Sekunden halten die Felder des Ergebnisses die Zahl genau.
    let exact_unit = difference
        .largest
        .is_none_or(|unit| unit.larger(Unit::Second) == unit);
    let date_unit = difference.largest.is_some_and(Unit::is_date);
    let largest_unit = difference.largest.map_or_else(
        || "undefined".to_owned(),
        |unit| format!("\"{}\"", unit.singular()),
    );
    let string_unit = options.unit.map_or_else(
        || "undefined".to_owned(),
        |unit| format!("\"{}\"", unit.singular()),
    );
    format!(
        "var MAKE = function () {{ return {make}; }};\nvar NS = {};\nvar ZONE = {};\n\
         var ZONE2 = {};\nvar OPTION = \"{}\";\nvar LOCAL = {};\nvar OFFSET_NS = {};\n\
         var OFFSET = {};\nvar TEXT = {};\nvar MODE = \"{}\";\nvar TZ_NAME = \"{}\";\n\
         var SHOW_OFFSET = \"{}\";\nvar CALENDAR_NAME = \"{}\";\nvar STRING_UNIT = {string_unit};\n\
         var STRING = {string};\nvar STEP = {step};\nvar WITH_ZONE = {};\nvar DUR = {};\n\
         var ADD = {};\nvar SUB = {};\nvar SU = \"{}\";\nvar INC = {increment};\n\
         var ROUND = {};\nvar START = {};\nvar HOURS = {};\nvar LU = {largest_unit};\n\
         var DIFF_ZONE = {};\nvar SINCE = {};\nvar ROUNDED = {};\nvar REL_TEXT = {};\n\
         var NEG_MODE = \"{}\";\nvar EXACT_UNIT = {exact_unit};\nvar DATE_UNIT = {date_unit};\nvar UNTIL = {};\n\
         var ROUND_REL = {};\nvar TOTAL_UNIT = \"{}\";\nvar TOTAL_REL = {};\n{PRELUDE}{CHECKS}",
        bigint(first.map(|zoned| zoned.epoch_nanoseconds)),
        string_literal(&time_zone.identifier()),
        string_literal(&second_zone.identifier()),
        option.1,
        optional(first.map(local)),
        time_zone.offset_nanoseconds(),
        string_literal(&format_utc_offset_nanoseconds(
            time_zone.offset_nanoseconds()
        )),
        optional(text),
        mode.name(),
        options.time_zone.1,
        if options.show_offset { "auto" } else { "never" },
        if options.calendar { "always" } else { "auto" },
        optional(with_zone),
        array(fields.map(|field| field as f64)),
        bigint(add(false)),
        bigint(add(true)),
        smallest.singular(),
        bigint(rounded),
        bigint(start),
        optional(hours.map(literal)),
        difference.other_zone,
        difference.since,
        difference.rounded,
        difference.text,
        mode.negate().name(),
        optional(until.map(duration_text)),
        optional(round_relative.map(duration_text)),
        total_unit.singular(),
        optional(total_relative.map(literal)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outcome(data: &[u8]) -> Outcome {
        let input = input(data);
        let source = script(&input);
        let normal = run(&source, false);
        assert_eq!(run(&source, true), normal, "{source}");
        normal
    }

    /// Die Felder des Objekts für [`numbers`].
    struct Values {
        nanoseconds: i128,
        control: u8,
        zone: i16,
        second_zone: i16,
        date: (i32, u8, u8),
        time: [u8; 3],
        fractions: [u16; 3],
        delta: i16,
        duration: [i64; 8],
        duration_control: u8,
        difference: u8,
    }

    const DEFAULT: Values = Values {
        nanoseconds: 1_000_000_123_987_500,
        control: 0,
        zone: 60,
        second_zone: -330,
        date: (2020, 2, 29),
        time: [13, 45, 30],
        fractions: [123, 456, 789],
        delta: 0,
        duration: [0, 1, 0, 1, 25, 1, 1, 1],
        duration_control: 0,
        difference: 0,
    };

    fn numbers(header: [u8; 3], values: &Values) -> Vec<u8> {
        let mut data = header.to_vec();
        data.extend_from_slice(&values.nanoseconds.to_le_bytes()[..10]);
        data.push(values.control);
        data.extend_from_slice(&values.zone.to_le_bytes());
        data.extend_from_slice(&values.second_zone.to_le_bytes());
        data.extend_from_slice(&values.date.0.to_le_bytes());
        data.extend_from_slice(&[values.date.1, values.date.2]);
        data.extend_from_slice(&values.time);
        for fraction in values.fractions {
            data.extend_from_slice(&fraction.to_le_bytes());
        }
        data.extend_from_slice(&values.delta.to_le_bytes());
        let d = values.duration;
        data.extend_from_slice(&[d[0] as i8 as u8, d[1] as i8 as u8, d[2] as i8 as u8]);
        data.extend_from_slice(&(d[3] as i16).to_le_bytes());
        data.extend_from_slice(&(d[4] as i32).to_le_bytes());
        data.extend_from_slice(&(d[5] as i16).to_le_bytes());
        data.extend_from_slice(&(d[6] as i32).to_le_bytes());
        data.extend_from_slice(&(d[7] as i32).to_le_bytes());
        data.push(values.duration_control);
        data.push(values.difference);
        data
    }

    fn text(header: [u8; 3], text: &str) -> Vec<u8> {
        let mut data = header.to_vec();
        data.extend(text.chars().map(|character| character as u8));
        data
    }

    #[test]
    fn values_reach_the_engine_and_its_checks() {
        assert_eq!(outcome(&[]), Outcome::Passed);
        for data in [
            numbers([0x00, 0x00, 0x00], &DEFAULT),
            numbers([0x13, 0x61, 0x12], &DEFAULT),
            numbers(
                [0x40, 0x83, 0x26],
                &Values {
                    nanoseconds: -1_000_000_123_987_500,
                    zone: -1439,
                    duration: [-1, -13, -2, -40, -25, -1, -1, -1],
                    ..DEFAULT
                },
            ),
            numbers(
                [0x00, 0x40, 0x10],
                &Values {
                    control: 0x10,
                    zone: 1439,
                    ..DEFAULT
                },
            ),
            numbers(
                [0x80, 0x50, 0x52],
                &Values {
                    control: 0x20,
                    zone: -1439,
                    ..DEFAULT
                },
            ),
            numbers(
                [0x03, 0x22, 0xA3],
                &Values {
                    control: 0x30,
                    duration_control: 0x10,
                    ..DEFAULT
                },
            ),
            numbers([0x02, 0x00, 0x00], &DEFAULT),
            numbers(
                [0x22, 0x31, 0x00],
                &Values {
                    delta: 0,
                    ..DEFAULT
                },
            ),
            numbers(
                [0x22, 0x31, 0x00],
                &Values {
                    delta: 1800,
                    ..DEFAULT
                },
            ),
            numbers(
                [0x26, 0x31, 0x00],
                &Values {
                    delta: 1800,
                    ..DEFAULT
                },
            ),
            numbers(
                [0x2A, 0x31, 0x00],
                &Values {
                    delta: 1800,
                    ..DEFAULT
                },
            ),
            numbers(
                [0x2E, 0x31, 0x00],
                &Values {
                    delta: -30,
                    ..DEFAULT
                },
            ),
            numbers(
                [0x02, 0x00, 0x00],
                &Values {
                    date: (2021, 15, 39),
                    time: [29, 63, 63],
                    fractions: [1099, 1099, 1099],
                    ..DEFAULT
                },
            ),
            numbers(
                [0x02, 0x00, 0x00],
                &Values {
                    date: (275_760, 9, 13),
                    time: [0, 0, 0],
                    fractions: [0, 0, 0],
                    zone: 0,
                    ..DEFAULT
                },
            ),
            numbers(
                [0x02, 0x00, 0x00],
                &Values {
                    date: (2021, 0, 1),
                    ..DEFAULT
                },
            ),
            // Am unteren Rand liegt das Datum der Ortszeit vor dem Bereich
            // von CheckISODaysRange; `from` mit dem Text wirft dann.
            numbers(
                [0x00, 0x00, 0x00],
                &Values {
                    nanoseconds: -8_640_000_000_000_000_000_000,
                    zone: -60,
                    ..DEFAULT
                },
            ),
            numbers(
                [0x00, 0x15, 0x00],
                &Values {
                    nanoseconds: -8_640_000_000_000_000_000_000,
                    zone: -60,
                    ..DEFAULT
                },
            ),
        ] {
            assert_eq!(outcome(&data), Outcome::Passed, "{data:?}");
        }
    }

    #[test]
    fn differences_reach_the_engine_and_its_checks() {
        let with = |header, difference, values: &Values| {
            numbers(
                header,
                &Values {
                    difference,
                    ..*values
                },
            )
        };
        let negative = Values {
            nanoseconds: -1_000_000_123_987_500,
            zone: -1439,
            duration: [-1, -13, -2, -40, -25, -1, -1, -1],
            ..DEFAULT
        };
        let lower = Values {
            nanoseconds: -8_640_000_000_000_000_000_000,
            zone: -60,
            ..DEFAULT
        };
        for data in [
            with([0x00, 0x00, 0x00], 0x02, &DEFAULT),
            with([0x00, 0x00, 0x00], 0x14, &DEFAULT),
            with([0x00, 0x00, 0x00], 0x15, &DEFAULT),
            with([0x00, 0x61, 0x12], 0x64, &DEFAULT),
            with([0x00, 0x30, 0x0E], 0x44, &DEFAULT),
            with([0x00, 0x00, 0x00], 0x81, &DEFAULT),
            with([0x00, 0x26, 0x13], 0xC5, &DEFAULT),
            with([0x00, 0x00, 0x00], 0x0A, &DEFAULT),
            with([0x00, 0x83, 0x26], 0x23, &negative),
            with([0x00, 0x83, 0x26], 0x61, &negative),
            with([0x00, 0x00, 0x00], 0x87, &lower),
            with([0x00, 0x15, 0x00], 0xC1, &lower),
            with([0x00, 0x00, 0x00], 0x41, &DEFAULT),
            with([0x00, 0x02, 0x00], 0x62, &DEFAULT),
            with([0x00, 0x10, 0x00], 0x64, &DEFAULT),
            with([0x00, 0x00, 0x00], 0x46, &DEFAULT),
            // Auf Stunden gerundet geht die Zeit über den Tag hinaus.
            with(
                [0x00, 0x61, 0x00],
                0x44,
                &Values {
                    duration: [0, 0, 0, 1, 23, 45, 0, 0],
                    ..DEFAULT
                },
            ),
            // Die Uhrzeit des Ziels liegt vor der des Starts (vorwärts) und
            // danach (rückwärts): ein Tag weniger.
            with(
                [0x00, 0x00, 0x00],
                0x04,
                &Values {
                    duration: [0, 0, 0, 1, 20, 0, 0, 0],
                    ..DEFAULT
                },
            ),
            with(
                [0x00, 0x00, 0x00],
                0x04,
                &Values {
                    duration: [0, 0, 0, -1, -20, 0, 0, -1],
                    ..DEFAULT
                },
            ),
            with(
                [0x03, 0x22, 0xA3],
                0x44,
                &Values {
                    control: 0x30,
                    duration_control: 0x10,
                    ..DEFAULT
                },
            ),
            with(
                [0x00, 0x40, 0x10],
                0x83,
                &Values {
                    control: 0x10,
                    zone: 1439,
                    ..DEFAULT
                },
            ),
        ] {
            assert_eq!(outcome(&data), Outcome::Passed, "{data:?}");
        }
    }

    #[test]
    fn texts_reach_the_engine_and_its_checks() {
        for data in [
            text([0x01, 0x00, 0x00], "1970-01-01T00:00Z[UTC]"),
            text([0x01, 0x61, 0x12], "2020-01-01T12:00+01:00[+01:00]"),
            text([0x01, 0x30, 0x00], "2020-01-01T00:00+01:00[+02:00]"),
            text([0x05, 0x30, 0x00], "2020-01-01T00:00+01:00[+02:00]"),
            text([0x09, 0x30, 0x00], "2020-01-01T00:00+01:00[+02:00]"),
            text([0x0D, 0x30, 0x00], "2020-01-01T00:00+01:00[+02:00]"),
            text([0x01, 0x00, 0x00], "2020-01-01T00:00+01:00:00[+01:00]"),
            text([0x01, 0x00, 0x00], "2020-01-01T00:00+00:59:30[+01:00]"),
            text([0x01, 0x00, 0x00], "2020-01-01[-05:00]"),
            text([0x01, 0x00, 0x00], "+275760-09-13T00:00Z[UTC]"),
            text([0x01, 0x00, 0x00], "+275760-09-13T00:00:00.000000001Z[UTC]"),
            text([0x01, 0x00, 0x00], "-271821-04-19T23:00-01:00[-01:00]"),
            text(
                [0x01, 0x46, 0xF5],
                "2016-12-31T23:59:60.5+00:00[!utc][u-ca=iso8601]",
            ),
            text([0x01, 0x00, 0x00], "2020-01-01T00:00[Europe/Berlin]"),
        ] {
            assert_eq!(outcome(&data), Outcome::Passed, "{data:?}");
        }
    }

    #[test]
    fn the_scripts_carry_the_predictions() {
        let source = script(&input(&numbers([0x00, 0x00, 0x00], &DEFAULT)));
        assert!(source.contains("var NS = 1000000123987500n;"), "{source}");
        assert!(source.contains("var ZONE = \"+01:00\";"), "{source}");
        assert!(
            source.contains("var LOCAL = [1970, 1, 12, 14, 46, 40, 123, 987, 500,"),
            "{source}"
        );
        let source = script(&input(&text(
            [0x01, 0x00, 0x00],
            "2020-01-01T00:00+01:00[+02:00]",
        )));
        assert!(source.contains("var NS = null;"), "{source}");
        let source = script(&input(&text(
            [0x09, 0x00, 0x00],
            "2020-01-01T00:00+01:00[+02:00]",
        )));
        assert!(
            source.contains("var NS = 1577833200000000000n;"),
            "{source}"
        );
        assert!(source.contains("var ZONE = \"+02:00\";"), "{source}");
        let source = script(&input(&numbers(
            [0x02, 0x00, 0x00],
            &Values {
                date: (2021, 0, 1),
                ..DEFAULT
            },
        )));
        assert!(source.contains("var NS = null;"), "{source}");
    }
}
