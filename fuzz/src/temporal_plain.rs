//! `Temporal.PlainDate` und `Temporal.PlainTime` über JavaScript, verglichen
//! mit der Rechnung in `mb-temporal` und mit unabhängigen Rechnungen im
//! Script, dazu `Temporal.Duration` mit `relativeTo` für ein Datum.
//!
//! Bit 0 und 1 des ersten Bytes wählen die Art: ein Datum aus Zahlen, ein
//! Datum aus einem Text, eine Uhrzeit aus Zahlen oder eine Uhrzeit aus
//! einem Text. Bit 2 nimmt `overflow: "reject"` statt `"constrain"`, Bit 3
//! bei Zahlen ein Objekt mit Feldern für `from` statt des Konstruktors. Das
//! zweite Byte wählt `smallestUnit` und `roundingMode`, das dritte
//! `largestUnit` (ohne, `auto` oder eine Einheit) und `roundingIncrement`.
//!
//! Für ein Datum aus Zahlen folgen das Jahr (vier Bytes, das unterste wählt
//! die Größenordnung), Monat und Tag (je ein Byte, auch ungültig), der
//! Abstand des zweiten Datums in Tagen (vier Bytes wie das Jahr) und eine
//! Dauer aus Jahren, Monaten, Wochen (je ein Byte mit Vorzeichen) und
//! Tagen (zwei Bytes). Für eine Uhrzeit aus Zahlen folgen die sechs Felder
//! (drei Bytes und drei mal zwei, auch ungültig), die zweite Uhrzeit als
//! Nanosekunden des Tages (acht Bytes) und eine Dauer aus Stunden, Minuten,
//! Sekunden (je zwei Bytes mit Vorzeichen) und Nanosekunden (vier). Bei
//! einem Text ist der Rest der Text in Latin-1, und das zweite Datum, die
//! zweite Uhrzeit und die Dauer stehen fest.
//!
//! Rust sagt mit `mb_temporal` voraus, ob der erste Wert gültig ist und
//! welche Felder er hat, für ein Datum außerdem die Tage seit 1970, `add`,
//! `until` mit jeder größten Einheit und `until` mit den Optionen der
//! Eingabe. Das Script prüft:
//!
//! - Konstruktor und `from` werfen genau für ungültige Werte einen
//!   RangeError und haben sonst die vorhergesagten Felder.
//! - `toString` hat die erwartete Form, `from` liest es zurück, `toJSON`
//!   und `toLocaleString` sind derselbe Text; `compare` und `equals`
//!   passen zum Abstand.
//! - Ein Datum hat Wochentag, Tag im Jahr, Woche nach ISO 8601, Tage im
//!   Monat und im Jahr, wie sie `Date` im selben Bereich ergibt.
//! - Für ein Datum sind `add` und `until` wie vorhergesagt, `subtract` ist
//!   `add` mit der negierten Dauer, `since` die negierte Dauer von
//!   `until`, das erste Datum plus `until` ergibt das zweite, und `total`
//!   in Tagen mit `relativeTo` ist der Abstand. Gerundet ist `until` wie
//!   vorhergesagt, hat unter `smallestUnit` nur Nullen und liegt, mit
//!   `Temporal.Duration.compare` und `relativeTo` verglichen, auf der
//!   Seite der Rundungsart.
//! - Für eine Uhrzeit rechnet das Script mit BigInt nach: `add` geht
//!   modulo eines Tages, `subtract` macht es rückgängig, `until` dauert den
//!   Abstand und führt zur zweiten Uhrzeit, `since` ist negiert, und
//!   `until` und `round` mit den Optionen runden wie eine eigene Rundung im
//!   Script, oder sie werfen genau bei ungültigen Optionen einen
//!   RangeError.
//!
//! Erlaubt sind ein bestandenes Script und das Ende einer Quote. Wie beim
//! Ziel `temporal` läuft jede achte Eingabe außerdem im Belastungsmodus.

use mb_temporal::calendar::Calendar;
use mb_temporal::date::{self, DateTime, IsoDate};
use mb_temporal::duration::{DateDuration, from_internal};
use mb_temporal::parse::date_time::{Goal, parse_iso_date_time};
use mb_temporal::relative::{self, InternalDuration};
use mb_temporal::time::{self, Overflow, Time};
use mb_temporal::{RoundingMode, Unit};

use crate::temporal::{Outcome, literal, run};

/// Jede so vielte Eingabe läuft auch im Belastungsmodus.
const STRESS_EVERY: u32 = 8;
const HEADER: usize = 3;
const INCREMENTS: [u32; 16] = [1, 2, 3, 4, 5, 6, 10, 12, 15, 20, 30, 100, 1000, 7, 24, 60];
const DATE_UNITS: [Unit; 4] = [Unit::Year, Unit::Month, Unit::Week, Unit::Day];
const TIME_UNITS: [Unit; 6] = [
    Unit::Hour,
    Unit::Minute,
    Unit::Second,
    Unit::Millisecond,
    Unit::Microsecond,
    Unit::Nanosecond,
];
const MODES: [RoundingMode; 9] = [
    RoundingMode::Ceil,
    RoundingMode::Floor,
    RoundingMode::Expand,
    RoundingMode::Trunc,
    RoundingMode::HalfCeil,
    RoundingMode::HalfFloor,
    RoundingMode::HalfExpand,
    RoundingMode::HalfTrunc,
    RoundingMode::HalfEven,
];
/// Das zweite Datum, die zweite Uhrzeit und die Dauern bei einem Text.
const TEXT_DATE: IsoDate = IsoDate {
    year: 2000,
    month: 2,
    day: 29,
};
const TEXT_DATE_DURATION: [i32; 4] = [1, 1, 1, 1];
const TEXT_TIME_NANOSECONDS: u64 = 45_296_789_000_000;
const TEXT_TIME_DURATION: [i64; 4] = [25, 61, 3_601, 999_999_999];
const NS_PER_DAY: u64 = 86_400_000_000_000;

const PRELUDE: &str = r#"
function fail(what) { throw "Fehler: " + what; }
var NAMES = ["years", "months", "weeks", "days", "hours", "minutes", "seconds",
  "milliseconds", "microseconds", "nanoseconds"];
function fields(d) { return NAMES.map(function (name) { return d[name]; }); }
function same(a, b, what) {
  for (var i = 0; i < a.length; i++) if (!Object.is(a[i], b[i])) fail(what + ": " + i + " " + a[i] + " statt " + b[i]);
}
function attempt(f) {
  try { return f(); } catch (e) { if (e instanceof RangeError) return null; throw e; }
}
function made() {
  var value = attempt(MAKE);
  if (value === null) {
    if (F !== null) fail("RangeError für einen gültigen Wert");
    return null;
  }
  if (F === null) fail("ungültiger Wert angenommen: " + value);
  return value;
}
"#;

const DATE_CHECKS: &str = r#"
var ORDER = ["year", "month", "week", "day"];
function utc(y, m, d) { var t = new Date(0); t.setUTCFullYear(y, m - 1, d); return t.getTime(); }
function pad(n) { return (n < 10 ? "0" : "") + n; }
function ymd(d) { return [d.year, d.month, d.day]; }
function calendarFields(a, y, m, d) {
  var leap = (y % 4 === 0 && y % 100 !== 0) || y % 400 === 0;
  if (a.calendarId !== "iso8601" || a.era !== undefined || a.eraYear !== undefined) fail("Kalender");
  if (a.monthCode !== "M" + pad(m) || a.inLeapYear !== leap || a.daysInYear !== (leap ? 366 : 365)) fail("Jahr");
  if (a.monthsInYear !== 12 || a.daysInWeek !== 7) fail("Längen");
  var t = utc(y, m, d);
  if (isNaN(t)) return;
  if (t / 864e5 !== EA) fail("Tage seit 1970: " + t / 864e5 + " statt " + EA);
  var weekday = new Date(t).getUTCDay() || 7;
  if (a.dayOfWeek !== weekday) fail("dayOfWeek");
  var jan1 = utc(y, 1, 1);
  if (!isNaN(jan1) && a.dayOfYear !== (t - jan1) / 864e5 + 1) fail("dayOfYear");
  var last = utc(y, m + 1, 0);
  if (!isNaN(last) && a.daysInMonth !== new Date(last).getUTCDate()) fail("daysInMonth");
  var thursday = t + (4 - weekday) * 864e5, start = utc(new Date(thursday).getUTCFullYear(), 1, 1);
  if (!isNaN(thursday) && !isNaN(start)) {
    if (a.yearOfWeek !== new Date(thursday).getUTCFullYear()) fail("yearOfWeek");
    if (a.weekOfYear !== Math.floor((thursday - start) / 864e5 / 7) + 1) fail("weekOfYear");
  }
}
function main() {
  var a = made();
  if (a === null) return true;
  same(ymd(a), F, "Felder");
  calendarFields(a, F[0], F[1], F[2]);
  var b = new Temporal.PlainDate(B[0], B[1], B[2]);
  var text = a.toString();
  if (!/^([+-]\d{6}|\d{4})-\d{2}-\d{2}$/.test(text) || text.slice(0, 7) === "-000000") fail("Form: " + text);
  if (!Temporal.PlainDate.from(text).equals(a)) fail("zurück: " + text);
  if (a.toJSON() !== text || a.toLocaleString() !== text) fail("toJSON");
  if (a.toString({ calendarName: "always" }) !== text + "[u-ca=iso8601]") fail("calendarName");
  if (Temporal.PlainDate.compare(a, b) !== Math.sign(EA - EB) || a.equals(b) !== (EA === EB)) fail("compare");
  var duration = { years: DUR[0], months: DUR[1], weeks: DUR[2], days: DUR[3] };
  var negated = { years: -DUR[0], months: -DUR[1], weeks: -DUR[2], days: -DUR[3] };
  var options = { overflow: OVERFLOW };
  var added = attempt(function () { return a.add(duration, options); });
  if ((added === null) !== (ADD === null)) fail("add " + (added === null ? "mit RangeError" : "angenommen"));
  if (added !== null) same(ymd(added), ADD, "add");
  var subtracted = attempt(function () { return a.subtract(negated, options); });
  if ((subtracted === null) !== (added === null) || (added !== null && !added.equals(subtracted))) fail("subtract");
  ORDER.forEach(function (unit, i) {
    var u = a.until(b, { largestUnit: unit });
    same(fields(u), UNTIL[i], "until bis " + unit);
    same(fields(a.since(b, { largestUnit: unit })), fields(u.negated()), "since bis " + unit);
    if (!a.add(u).equals(b)) fail("Datum plus until bis " + unit);
    var total = attempt(function () { return u.total({ unit: "day", relativeTo: a }); });
    if (TOTAL_OK ? total !== EB - EA : total !== null) fail("total in Tagen: " + total);
  });
  var rounding = { smallestUnit: SU, roundingMode: MODE, roundingIncrement: INC };
  if (LU !== undefined) rounding.largestUnit = LU;
  var r = attempt(function () { return a.until(b, rounding); });
  if ((r === null) !== (ROUNDED === null)) fail("Rundung " + (r === null ? "mit RangeError" : "angenommen"));
  if (r === null) return true;
  same(fields(r), ROUNDED, "Rundung");
  if (fields(r).slice(ORDER.indexOf(SU) + 1).some(function (x) { return x !== 0; })) fail("unter smallestUnit");
  var exact = a.until(b, { largestUnit: "year" });
  var c = attempt(function () { return Temporal.Duration.compare(r, exact, { relativeTo: a }); });
  var s = Math.sign(EB - EA);
  if (c !== null && ((MODE === "floor" && c > 0) || (MODE === "ceil" && c < 0) ||
      (MODE === "trunc" && c * s > 0) || (MODE === "expand" && c * s < 0))) fail("Richtung von " + MODE + ": " + r);
  return true;
}
main();
"#;

const TIME_CHECKS: &str = r#"
var ORDER = ["hour", "minute", "second", "millisecond", "microsecond", "nanosecond"];
var LENGTH = [36e11, 6e10, 1e9, 1e6, 1e3, 1];
var MAXIMUM = [24, 60, 60, 1000, 1000, 1000];
var DAY = 864e11;
function hms(t) { return [t.hour, t.minute, t.second, t.millisecond, t.microsecond, t.nanosecond]; }
function ns(t) {
  var f = hms(t);
  return ((((f[0] * 60 + f[1]) * 60 + f[2]) * 1000 + f[3]) * 1000 + f[4]) * 1000 + f[5];
}
function roundTo(x, step, mode) {
  var q = Math.floor(x / step), low = q * step, rest = x - low;
  if (rest === 0) return x;
  var negative = x < 0, up;
  if (mode === "ceil") up = true;
  else if (mode === "floor") up = false;
  else if (mode === "trunc") up = negative;
  else if (mode === "expand") up = !negative;
  else if (2 * rest !== step) up = 2 * rest > step;
  else if (mode === "halfCeil") up = true;
  else if (mode === "halfFloor") up = false;
  else if (mode === "halfTrunc") up = negative;
  else if (mode === "halfExpand") up = !negative;
  else up = q % 2 !== 0;
  return up ? low + step : low;
}
function main() {
  var a = made();
  if (a === null) return true;
  same(hms(a), F, "Felder");
  var b = new Temporal.PlainTime(B[0], B[1], B[2], B[3], B[4], B[5]);
  var na = ns(a), nb = ns(b);
  var text = a.toString();
  if (!/^\d{2}:\d{2}:\d{2}(\.\d{0,8}[1-9])?$/.test(text)) fail("Form: " + text);
  if (!Temporal.PlainTime.from(text).equals(a)) fail("zurück: " + text);
  if (a.toJSON() !== text || a.toLocaleString() !== text) fail("toJSON");
  if (Temporal.PlainTime.compare(a, b) !== Math.sign(na - nb) || a.equals(b) !== (na === nb)) fail("compare");
  var duration = { hours: DUR[0], minutes: DUR[1], seconds: DUR[2], nanoseconds: DUR[3] };
  var length = BigInt(DUR[0]) * 3600000000000n + BigInt(DUR[1]) * 60000000000n +
    BigInt(DUR[2]) * 1000000000n + BigInt(DUR[3]);
  var day = BigInt(DAY), expected = Number(((BigInt(na) + length) % day + day) % day);
  var added = a.add(duration);
  if (ns(added) !== expected) fail("add: " + added);
  if (!added.subtract(duration).equals(a)) fail("subtract");
  var u = a.until(b);
  if (u.total("nanoseconds") !== nb - na || u.days !== 0 || Math.abs(u.hours) >= 24) fail("until: " + u);
  if (!a.add(u).equals(b)) fail("Uhrzeit plus until");
  same(fields(a.since(b)), fields(u.negated()), "since");
  var su = ORDER.indexOf(SU);
  var increment = INC < MAXIMUM[su] && MAXIMUM[su] % INC === 0;
  var order = LU === undefined || LU === "auto" || ORDER.indexOf(LU) <= su;
  var rounding = { smallestUnit: SU, roundingMode: MODE, roundingIncrement: INC };
  if (LU !== undefined) rounding.largestUnit = LU;
  var r = attempt(function () { return a.until(b, rounding); });
  if ((r === null) === (increment && order)) fail("until mit Optionen " + (r === null ? "mit RangeError" : "angenommen"));
  if (r !== null) {
    if (r.total("nanoseconds") !== roundTo(nb - na, INC * LENGTH[su], MODE)) fail("until gerundet: " + r);
    var lu = LU === undefined || LU === "auto" ? 0 : ORDER.indexOf(LU);
    if (fields(r).slice(0, 4 + lu).some(function (x) { return x !== 0; })) fail("über largestUnit: " + r);
  }
  var t = attempt(function () { return a.round({ smallestUnit: SU, roundingMode: MODE, roundingIncrement: INC }); });
  if ((t === null) === increment) fail("round " + (t === null ? "mit RangeError" : "angenommen"));
  if (t !== null && ns(t) !== roundTo(na, INC * LENGTH[su], MODE) % DAY) fail("round: " + t);
  if (!a.round(SU).equals(a.round({ smallestUnit: SU }))) fail("round mit Text");
  return true;
}
main();
"#;

/// Die Art der Eingabe aus Bit 0 und 1.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    DateNumbers,
    DateText,
    TimeNumbers,
    TimeText,
}

/// Was eine Eingabe festlegt.
struct Input {
    kind: Kind,
    reject: bool,
    bag: bool,
    smallest: Unit,
    mode: RoundingMode,
    /// `None` ohne `largestUnit`, `Some(None)` für `"auto"`.
    largest: Option<Option<Unit>>,
    increment: u32,
    text: String,
    /// Jahr, Monat und Tag oder die sechs Felder einer Uhrzeit.
    numbers: [f64; 6],
    /// Der Abstand des zweiten Datums in Tagen oder die Nanosekunden der
    /// zweiten Uhrzeit.
    other: i64,
    /// Die Dauer für `add`.
    duration: [i64; 4],
}

pub fn temporal_plain(data: &[u8]) {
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

/// Ein Byte an der Stelle `index` oder 0.
fn byte(data: &[u8], index: usize) -> u8 {
    data.get(index).copied().unwrap_or(0)
}

fn bytes<const N: usize>(data: &[u8], start: usize) -> [u8; N] {
    std::array::from_fn(|index| byte(data, start + index))
}

/// Eine ganze Zahl mit Vorzeichen aus vier Bytes, deren Größe das unterste
/// Byte wählt: kleine Zahlen oft, große bis über die Grenzen hinaus.
fn scaled(data: &[u8], start: usize) -> i64 {
    let value = i32::from_le_bytes(bytes(data, start));
    i64::from((value >> 8) >> u32::from(byte(data, start) & 0x0F).min(23))
}

/// Die Beträge mit dem Vorzeichen des letzten Felds, denn eine Dauer mit
/// verschiedenen Vorzeichen ist ungültig.
fn same_sign(fields: [i64; 4]) -> [i64; 4] {
    let sign = if fields[3] < 0 { -1 } else { 1 };
    fields.map(|field| field.abs() * sign)
}

fn input(data: &[u8]) -> Input {
    let [control, rounding, largest] = bytes::<HEADER>(data, 0);
    let rest = data.get(HEADER..).unwrap_or(&[]);
    let kind = match control & 3 {
        0 => Kind::DateNumbers,
        1 => Kind::DateText,
        2 => Kind::TimeNumbers,
        _ => Kind::TimeText,
    };
    let date = matches!(kind, Kind::DateNumbers | Kind::DateText);
    let units: &[Unit] = if date { &DATE_UNITS } else { &TIME_UNITS };
    let (numbers, other, duration) = match kind {
        Kind::DateNumbers => (
            [
                scaled(rest, 0) as f64,
                f64::from(byte(rest, 4) % 16),
                f64::from(byte(rest, 5) % 40),
                0.0,
                0.0,
                0.0,
            ],
            scaled(rest, 6),
            same_sign([
                i64::from(byte(rest, 10) as i8),
                i64::from(byte(rest, 11) as i8),
                i64::from(byte(rest, 12) as i8),
                i64::from(i16::from_le_bytes(bytes(rest, 13))),
            ]),
        ),
        Kind::TimeNumbers => (
            [
                f64::from(byte(rest, 0) % 32),
                f64::from(byte(rest, 1) % 64),
                f64::from(byte(rest, 2) % 64),
                f64::from(u16::from_le_bytes(bytes(rest, 3)) % 1024),
                f64::from(u16::from_le_bytes(bytes(rest, 5)) % 1024),
                f64::from(u16::from_le_bytes(bytes(rest, 7)) % 1024),
            ],
            (u64::from_le_bytes(bytes(rest, 9)) % NS_PER_DAY) as i64,
            same_sign([
                i64::from(i16::from_le_bytes(bytes(rest, 17))),
                i64::from(i16::from_le_bytes(bytes(rest, 19))),
                i64::from(i16::from_le_bytes(bytes(rest, 21))),
                i64::from(i32::from_le_bytes(bytes(rest, 23))),
            ]),
        ),
        Kind::DateText => ([0.0; 6], 0, TEXT_DATE_DURATION.map(i64::from)),
        Kind::TimeText => ([0.0; 6], TEXT_TIME_NANOSECONDS as i64, TEXT_TIME_DURATION),
    };
    let text = match kind {
        Kind::DateText | Kind::TimeText => rest.iter().map(|&byte| char::from(byte)).collect(),
        _ => String::new(),
    };
    Input {
        kind,
        reject: control & 4 != 0,
        bag: control & 8 != 0,
        smallest: units[usize::from(rounding & 0x0F) % units.len()],
        mode: MODES[usize::from(rounding >> 4) % MODES.len()],
        largest: match largest & 0x0F {
            0 => None,
            1 => Some(None),
            unit => Some(Some(units[usize::from(unit - 2) % units.len()])),
        },
        increment: INCREMENTS[usize::from(largest >> 4)],
        text,
        numbers,
        other,
        duration,
    }
}

/// Ein Text als Literal einer Zeichenkette in JavaScript.
fn string_literal(text: &str) -> String {
    let mut literal = String::from("\"");
    for character in text.chars() {
        if character.is_ascii_alphanumeric() || " :+-.,[]=!_/".contains(character) {
            literal.push(character);
        } else {
            literal.push_str(&format!("\\u{:04x}", u32::from(character)));
        }
    }
    literal.push('"');
    literal
}

fn array(values: impl IntoIterator<Item = f64>) -> String {
    // Temporal kennt keine -0; `+ 0.0` macht aus -0 eine 0.
    let values: Vec<String> = values
        .into_iter()
        .map(|value| literal(value + 0.0))
        .collect();
    format!("[{}]", values.join(", "))
}

fn date_fields(date: IsoDate) -> String {
    array([date.year as f64, f64::from(date.month), f64::from(date.day)])
}

fn optional(value: Option<String>) -> String {
    value.unwrap_or_else(|| "null".to_owned())
}

fn overflow(input: &Input) -> Overflow {
    if input.reject {
        Overflow::Reject
    } else {
        Overflow::Constrain
    }
}

fn overflow_name(input: &Input) -> &'static str {
    if input.reject { "reject" } else { "constrain" }
}

/// Der Ausdruck für den ersten Wert und was `mb_temporal` über ihn sagt.
fn first_date(input: &Input) -> (String, Option<IsoDate>) {
    let [year, month, day, ..] = input.numbers;
    if input.kind == Kind::DateText {
        let units: Vec<u16> = input.text.encode_utf16().collect();
        let expected = parse_iso_date_time(&units, &[Goal::DateTime { zoned: false }])
            .ok()
            .and_then(|result| {
                Calendar::canonicalize(result.calendar.as_deref().unwrap_or("iso8601")).ok()?;
                let date = IsoDate {
                    year: result.year?,
                    month: result.month,
                    day: result.day,
                };
                date::within_limits(date).then_some(date)
            });
        let source = format!("Temporal.PlainDate.from({})", string_literal(&input.text));
        return (source, expected);
    }
    let (source, expected) = if input.bag {
        let expected = (month >= 1.0 && day >= 1.0)
            .then(|| date::regulate(year, month, day, overflow(input)).ok())
            .flatten();
        (
            format!(
                "Temporal.PlainDate.from({{ year: {}, month: {}, day: {} }}, {{ overflow: \"{}\" }})",
                literal(year),
                literal(month),
                literal(day),
                overflow_name(input)
            ),
            expected,
        )
    } else {
        let expected = date::is_valid(year, month, day).then_some(IsoDate {
            year: year as i64,
            month: month as u8,
            day: day as u8,
        });
        (
            format!(
                "new Temporal.PlainDate({}, {}, {})",
                literal(year),
                literal(month),
                literal(day)
            ),
            expected,
        )
    };
    (source, expected.filter(|&date| date::within_limits(date)))
}

/// Die Felder einer Dauer, die `mb_temporal` aus einer internen Dauer bis
/// zu Tagen macht.
fn duration_fields(internal: InternalDuration) -> Option<String> {
    from_internal(internal.date, internal.time, Unit::Day)
        .ok()
        .map(|duration| array(duration.fields()))
}

fn midnight(date: IsoDate) -> DateTime {
    DateTime {
        date,
        time: Time::MIDNIGHT,
    }
}

/// `until` mit den Optionen der Eingabe, wie in der Engine: ein RangeError
/// für eine größte Einheit unter der kleinsten, sonst die Differenz und,
/// außer bei Tagen in Schritten von 1, RoundRelativeDuration.
fn rounded_until(input: &Input, one: IsoDate, two: IsoDate) -> Option<String> {
    let smallest = input.smallest;
    let largest = match input.largest {
        Some(Some(unit)) => unit,
        _ => Unit::Day.larger(smallest),
    };
    if largest > smallest {
        return None;
    }
    if one == two {
        return duration_fields(InternalDuration::default());
    }
    let mut internal = InternalDuration {
        date: relative::date_until(Calendar::Iso8601, one, two, largest),
        time: 0,
    };
    let increment = i128::from(input.increment);
    if smallest != Unit::Day || increment != 1 {
        let (start, end) = (midnight(one), midnight(two));
        internal = relative::round_relative(
            internal,
            date::utc_epoch_nanoseconds(start),
            date::utc_epoch_nanoseconds(end),
            start,
            Calendar::Iso8601,
            largest,
            increment,
            smallest,
            input.mode,
        )
        .ok()?;
    }
    duration_fields(internal)
}

fn date_script(input: &Input) -> String {
    let (make, first) = first_date(input);
    let second = match (input.kind, first) {
        (Kind::DateText, _) => TEXT_DATE,
        (_, first) => {
            let base = first.map_or(0, date::epoch_days);
            date::from_epoch_days((base + input.other).clamp(-100_000_001, 100_000_000))
        }
    };
    let [years, months, weeks, days] = input.duration.map(|value| value as f64);
    let added = first.and_then(|date| {
        let duration = DateDuration {
            years,
            months,
            weeks,
            days,
        };
        date::add_duration(date, &duration, overflow(input)).ok()
    });
    let untils: Vec<String> = DATE_UNITS
        .iter()
        .map(|&unit| {
            let difference = first.map_or_else(DateDuration::default, |date| {
                relative::date_until(Calendar::Iso8601, date, second, unit)
            });
            optional(duration_fields(InternalDuration {
                date: difference,
                time: 0,
            }))
        })
        .collect();
    let total_ok = first.is_some_and(|date| {
        date == second
            || (date::date_time_within_limits(midnight(date))
                && date::date_time_within_limits(midnight(second)))
    });
    format!(
        "var MAKE = function () {{ return {make}; }};\nvar F = {};\nvar B = {};\n\
         var EA = {};\nvar EB = {};\nvar DUR = {};\nvar OVERFLOW = \"{}\";\nvar ADD = {};\n\
         var UNTIL = [{}];\nvar TOTAL_OK = {total_ok};\nvar ROUNDED = {};\n{}{PRELUDE}{DATE_CHECKS}",
        optional(first.map(date_fields)),
        date_fields(second),
        first.map_or(0, date::epoch_days),
        date::epoch_days(second),
        array([years, months, weeks, days]),
        overflow_name(input),
        optional(added.map(date_fields)),
        untils.join(", "),
        optional(first.and_then(|date| rounded_until(input, date, second))),
        options(input),
    )
}

/// Die Variablen für die Optionen der Rundung.
fn options(input: &Input) -> String {
    let largest = match input.largest {
        None => "undefined".to_owned(),
        Some(None) => "\"auto\"".to_owned(),
        Some(Some(unit)) => format!("\"{}\"", unit.singular()),
    };
    format!(
        "var SU = \"{}\";\nvar MODE = \"{}\";\nvar LU = {largest};\nvar INC = {};\n",
        input.smallest.singular(),
        input.mode.name(),
        input.increment
    )
}

fn time_fields(time: Time) -> String {
    array(time.fields())
}

fn time_script(input: &Input) -> String {
    let (make, first) = if input.kind == Kind::TimeText {
        let units: Vec<u16> = input.text.encode_utf16().collect();
        let expected = parse_iso_date_time(&units, &[Goal::Time])
            .ok()
            .map(|result| result.time.unwrap_or(Time::MIDNIGHT));
        (
            format!("Temporal.PlainTime.from({})", string_literal(&input.text)),
            expected,
        )
    } else {
        let numbers: Vec<String> = input.numbers.iter().map(|&n| literal(n)).collect();
        if input.bag {
            let names = [
                "hour",
                "minute",
                "second",
                "millisecond",
                "microsecond",
                "nanosecond",
            ];
            let fields: Vec<String> = names
                .iter()
                .zip(&numbers)
                .map(|(name, value)| format!("{name}: {value}"))
                .collect();
            (
                format!(
                    "Temporal.PlainTime.from({{ {} }}, {{ overflow: \"{}\" }})",
                    fields.join(", "),
                    overflow_name(input)
                ),
                time::regulate(input.numbers, overflow(input)).ok(),
            )
        } else {
            (
                format!("new Temporal.PlainTime({})", numbers.join(", ")),
                time::is_valid(input.numbers).then(|| Time::from_fields(input.numbers)),
            )
        }
    };
    let (_, second) = time::balance(i128::from(input.other));
    format!(
        "var MAKE = function () {{ return {make}; }};\nvar F = {};\nvar B = {};\nvar DUR = [{}];\n{}{PRELUDE}{TIME_CHECKS}",
        optional(first.map(time_fields)),
        time_fields(second),
        input.duration.map(|value| value.to_string()).join(", "),
        options(input),
    )
}

fn script(input: &Input) -> String {
    match input.kind {
        Kind::DateNumbers | Kind::DateText => date_script(input),
        Kind::TimeNumbers | Kind::TimeText => time_script(input),
    }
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

    fn date(
        header: [u8; 3],
        year: i32,
        month: u8,
        day: u8,
        offset: i32,
        duration: [i16; 4],
    ) -> Vec<u8> {
        // Das unterste Byte wählt die Größenordnung; mit 0 bleibt die Zahl.
        let mut data = header.to_vec();
        data.extend_from_slice(&(year << 8).to_le_bytes());
        data.extend_from_slice(&[month, day]);
        data.extend_from_slice(&(offset << 8).to_le_bytes());
        data.extend(duration[..3].iter().map(|&value| value as i8 as u8));
        data.extend_from_slice(&duration[3].to_le_bytes());
        data
    }

    fn time(header: [u8; 3], fields: [u16; 6], other: u64, duration: [i32; 4]) -> Vec<u8> {
        let mut data = header.to_vec();
        data.extend(fields[..3].iter().map(|&value| value as u8));
        for field in &fields[3..] {
            data.extend_from_slice(&field.to_le_bytes());
        }
        data.extend_from_slice(&other.to_le_bytes());
        for value in &duration[..3] {
            data.extend_from_slice(&(*value as i16).to_le_bytes());
        }
        data.extend_from_slice(&duration[3].to_le_bytes());
        data
    }

    fn text(header: [u8; 3], text: &str) -> Vec<u8> {
        let mut data = header.to_vec();
        data.extend(text.chars().map(|character| character as u8));
        data
    }

    #[test]
    fn dates_reach_the_engine_and_its_checks() {
        assert_eq!(outcome(&[]), Outcome::Passed);
        for data in [
            date([0, 0x13, 0x22], 2020, 1, 31, 400, [0, 1, 0, 0]),
            date([4, 0x61, 0x52], 2021, 2, 29, -40, [1, 0, 0, 0]),
            date([8, 0x20, 0x13], 2021, 13, 32, 3_000, [0, -13, 2, -5]),
            date([12, 0x00, 0x02], 2020, 2, 29, 366, [1, 0, 0, 0]),
            date([0, 0x92, 0x34], 275_760, 9, 13, -1, [0, 0, 0, 1]),
            date([0, 0x41, 0x73], -271_821, 4, 19, 30, [0, 0, 0, -1]),
            date([0, 0x10, 0x23], 2012, 1, 1, 31, [0, 0, 0, 0]),
            date([0, 0x01, 0x03], 2012, 1, 1, 366, [0, 0, 0, 0]),
            date([0, 0x03, 0x05], 1970, 0, 1, 0, [0, 0, 0, 0]),
        ] {
            assert_eq!(outcome(&data), Outcome::Passed, "{data:?}");
        }
    }

    #[test]
    fn times_reach_the_engine_and_its_checks() {
        for data in [
            time(
                [2, 0x16, 0x23],
                [12, 34, 56, 789, 0, 1],
                3_600_000_000_000,
                [25, -61, 3_601, 999_999_999],
            ),
            time(
                [6, 0x81, 0xD2],
                [23, 59, 59, 999, 999, 999],
                0,
                [0, 0, 0, 1],
            ),
            time([2, 0x50, 0x74], [24, 0, 0, 0, 0, 0], 1, [0, 0, 0, 0]),
            time(
                [10, 0x31, 0x45],
                [31, 63, 63, 1023, 1023, 1023],
                86_399_999_999_999,
                [-32_768, 32_767, -1, i32::MIN],
            ),
            time(
                [14, 0x31, 0x45],
                [31, 63, 63, 1023, 1023, 1023],
                5,
                [0, 0, 0, 0],
            ),
            time([2, 0x08, 0x13], [1, 2, 3, 4, 5, 6], 7, [0, 0, 0, 0]),
            time(
                [2, 0x62, 0x84],
                [0, 0, 7, 500, 0, 0],
                86_399_000_000_000,
                [-1, -2, -3, -4],
            ),
        ] {
            assert_eq!(outcome(&data), Outcome::Passed, "{data:?}");
        }
    }

    #[test]
    fn texts_reach_the_engine_and_its_checks() {
        for data in [
            text([1, 0x12, 0x22], "2020-01-31"),
            text([1, 0x00, 0x00], "+002020-01-31T12:00[u-ca=iso8601]"),
            text([1, 0x00, 0x00], "2020-01-31[!u-ca=gregory]"),
            text([1, 0x00, 0x00], "-000000-01-01"),
            text([1, 0x00, 0x00], "20200131T23:59:60Z"),
            text([3, 0x31, 0x45], "T12:34:56.123456789"),
            text([3, 0x00, 0x00], "12:34:56,5[u-ca=x]"),
            text([3, 0x00, 0x00], "2020-01-01T24:00"),
            text([3, 0x00, 0x00], "1214"),
            text([3, 0x00, 0x00], "\u{00e9}"),
        ] {
            assert_eq!(outcome(&data), Outcome::Passed, "{data:?}");
        }
    }

    #[test]
    fn the_scripts_carry_the_predictions() {
        let source = script(&input(&date([0, 0, 0], 2020, 2, 30, 0, [0; 4])));
        assert!(source.contains("var F = null;"), "{source}");
        let source = script(&input(&date([8, 0, 0], 2020, 2, 30, 0, [0; 4])));
        assert!(source.contains("var F = [2020, 2, 29];"), "{source}");
        let source = script(&input(&time([2, 0, 0], [1, 2, 3, 4, 5, 6], 0, [0; 4])));
        assert!(source.contains("var F = [1, 2, 3, 4, 5, 6];"), "{source}");
    }
}
