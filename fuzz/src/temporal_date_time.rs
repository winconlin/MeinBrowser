//! `Temporal.PlainDateTime`, `Temporal.PlainYearMonth` und
//! `Temporal.PlainMonthDay` über JavaScript, verglichen mit der Rechnung in
//! `mb-temporal` und mit unabhängigen Rechnungen im Script.
//!
//! Bit 0 und 1 des ersten Bytes wählen die Art: ein Datum mit Uhrzeit aus
//! Zahlen, ein Datum mit Uhrzeit aus einem Text, ein Jahr mit Monat oder
//! ein Monat mit Tag. Bit 2 nimmt `overflow: "reject"` statt
//! `"constrain"`, Bit 3 bei Zahlen ein Objekt mit Feldern für `from` statt
//! des Konstruktors, Bit 4 bei Jahr mit Monat und Monat mit Tag einen Text.
//! Das zweite Byte wählt `smallestUnit` und `roundingMode`, das dritte
//! `largestUnit` (ohne, `auto` oder eine Einheit) und `roundingIncrement`.
//!
//! Für ein Datum mit Uhrzeit aus Zahlen folgen das Jahr (vier Bytes, das
//! unterste wählt die Größenordnung), Monat und Tag (je ein Byte), die
//! sechs Felder der Uhrzeit (drei Bytes und drei mal zwei, auch ungültig),
//! der Abstand des zweiten Werts in Tagen (vier Bytes wie das Jahr) und
//! Nanosekunden (acht Bytes) und eine Dauer aus Jahren, Monaten (je ein
//! Byte mit Vorzeichen), Tagen, Stunden (je zwei Bytes) und Nanosekunden
//! (vier). Für ein Jahr mit Monat folgen das Jahr, der Monat, der Tag des
//! Bezugs, der Abstand des zweiten in Monaten und eine Dauer aus Jahren
//! (ein Byte) und Monaten (zwei); für einen Monat mit Tag der Monat, der
//! Tag, das Bezugsjahr (Bit 4 des untersten Bytes nimmt es auch in die
//! Felder für `from`) und das Jahr für `toPlainDate`. Bei einem Text ist der
//! Rest der Text in Latin-1, und das Übrige steht fest.
//!
//! Rust sagt mit `mb_temporal` voraus, ob der erste Wert gültig ist und
//! welche Felder er hat, dazu `add`, `until` mit jeder größten Einheit,
//! `until` mit den Optionen der Eingabe, `round` und `toPlainDate`. Das
//! Script prüft:
//!
//! - Konstruktor und `from` werfen genau für ungültige Werte einen
//!   RangeError und haben sonst die vorhergesagten Felder.
//! - `toString` hat die erwartete Form, `from` liest es zurück, `toJSON`
//!   und `toLocaleString` sind derselbe Text; `compare` und `equals`
//!   passen zu einem Vergleich der Felder im Script.
//! - Ein Datum mit Uhrzeit setzt sich aus `toPlainDate` und `toPlainTime`
//!   zusammen, und `withPlainTime()` ist `toPlainDate().toPlainDateTime()`.
//! - `add` und `until` sind wie vorhergesagt, `subtract` ist `add` mit der
//!   negierten Dauer, `since` die negierte Dauer von `until`, und der erste
//!   Wert plus `until` ergibt den zweiten. Gerundet ist `until` wie
//!   vorhergesagt, hat unter `smallestUnit` nur Nullen und liegt, mit
//!   `Temporal.Duration.compare` und `relativeTo` verglichen, auf der Seite
//!   der Rundungsart.
//! - Ein Jahr mit Monat hat die Längen von Monat und Jahr, die das Script
//!   selbst rechnet; ein Monat mit Tag zeigt das Bezugsjahr wie das Script.
//!
//! Erlaubt sind ein bestandenes Script und das Ende einer Quote. Wie beim
//! Ziel `temporal` läuft jede achte Eingabe außerdem im Belastungsmodus.

use mb_temporal::calendar::{self, Calendar, Fields};
use mb_temporal::date::{self, DateTime, IsoDate};
use mb_temporal::date_time::{self, PlainDateTime};
use mb_temporal::duration::Duration;
use mb_temporal::parse::date_time::{Goal, parse_iso_date_time};
use mb_temporal::time::{self, Overflow, Time};
use mb_temporal::year_month;
use mb_temporal::{RoundingMode, Unit};

use crate::temporal::{Outcome, literal, run};

/// Jede so vielte Eingabe läuft auch im Belastungsmodus.
const STRESS_EVERY: u32 = 8;
const HEADER: usize = 3;
const INCREMENTS: [u32; 16] = [1, 2, 3, 4, 5, 6, 10, 12, 15, 20, 30, 100, 1000, 7, 24, 60];
const YEAR_MONTH_UNITS: [Unit; 2] = [Unit::Year, Unit::Month];
/// Die größten Einheiten, mit denen das Script `until` ohne Rundung prüft;
/// in Sekunden bleiben die Felder unter 2^53 und damit genau.
const UNTIL_UNITS: [Unit; 6] = [
    Unit::Year,
    Unit::Month,
    Unit::Week,
    Unit::Day,
    Unit::Hour,
    Unit::Second,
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
const NS_PER_DAY: u64 = 86_400_000_000_000;
/// Der zweite Wert, wenn der erste ungültig ist oder ein Text war.
const SECOND: DateTime = DateTime {
    date: IsoDate {
        year: 2000,
        month: 2,
        day: 29,
    },
    time: Time::NOON,
};
/// Die Dauer bei einem Text: Jahre, Monate, Tage, Stunden, Nanosekunden.
const TEXT_DURATION: [i64; 5] = [1, 1, 1, 25, 999_999_999];

const PRELUDE: &str = r#"
function fail(what) { throw "Fehler: " + what; }
var NAMES = ["years", "months", "weeks", "days", "hours", "minutes", "seconds",
  "milliseconds", "microseconds", "nanoseconds"];
var ORDER = ["year", "month", "week", "day", "hour", "minute", "second", "millisecond",
  "microsecond", "nanosecond"];
function fields(d) { return NAMES.map(function (name) { return d[name]; }); }
function same(a, b, what) {
  if (a === null || b === null) { if (a !== b) fail(what + ": " + a + " statt " + b); return; }
  for (var i = 0; i < b.length; i++) if (!Object.is(a[i], b[i])) fail(what + ": " + i + " " + a[i] + " statt " + b[i]);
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
function order(a, b) {
  for (var i = 0; i < a.length; i++) if (a[i] !== b[i]) return a[i] < b[i] ? -1 : 1;
  return 0;
}
function pad(n, width) { var s = String(n); while (s.length < width) s = "0" + s; return s; }
function padYear(y) { return y >= 0 && y <= 9999 ? pad(y, 4) : (y < 0 ? "-" : "+") + pad(Math.abs(y), 6); }
function leap(y) { return (y % 4 === 0 && y % 100 !== 0) || y % 400 === 0; }
function monthLength(y, m) { return m === 2 ? (leap(y) ? 29 : 28) : [31, 0, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][m - 1]; }
function mapped(value, f) { return value === null ? null : f(value); }
function rounded(a, b, exact, relativeTo, sign) {
  var rounding = { smallestUnit: SU, roundingMode: MODE, roundingIncrement: INC };
  if (LU !== undefined) rounding.largestUnit = LU;
  var r = attempt(function () { return a.until(b, rounding); });
  same(mapped(r, fields), ROUNDED, "until mit Optionen");
  if (r === null) return;
  if (fields(r).slice(ORDER.indexOf(SU) + 1).some(function (x) { return x !== 0; })) fail("unter smallestUnit: " + r);
  // Über 2^53 sind die Felder nicht mehr genau; dann sagt der Vergleich nichts.
  if (exact === null || !fields(r).every(Number.isSafeInteger)) return;
  var c = attempt(function () { return Temporal.Duration.compare(r, exact, { relativeTo: relativeTo }); });
  if (c !== null && ((MODE === "floor" && c > 0) || (MODE === "ceil" && c < 0) ||
      (MODE === "trunc" && c * sign > 0) || (MODE === "expand" && c * sign < 0))) fail("Richtung von " + MODE + ": " + r);
}
function arithmetic(a, b, duration, negated, untilOptions) {
  var options = { overflow: OVERFLOW };
  var added = attempt(function () { return a.add(duration, options); });
  same(mapped(added, VALUE), ADD, "add");
  var subtracted = attempt(function () { return a.subtract(negated, options); });
  if ((subtracted === null) !== (added === null) || (added !== null && !added.equals(subtracted))) fail("subtract");
  UNTIL.forEach(function (expected, i) {
    var largest = untilOptions[i];
    var u = attempt(function () { return a.until(b, { largestUnit: largest }); });
    same(mapped(u, fields), expected, "until bis " + largest);
    var s = attempt(function () { return a.since(b, { largestUnit: largest }); });
    same(mapped(s, fields), mapped(u, function (u) { return fields(u.negated()); }), "since bis " + largest);
    if (u !== null && !a.add(u).equals(b)) fail("plus until bis " + largest);
  });
}
"#;

const DATE_TIME_CHECKS: &str = r#"
function VALUE(d) {
  return [d.year, d.month, d.day, d.hour, d.minute, d.second, d.millisecond, d.microsecond, d.nanosecond];
}
function main() {
  var a = made();
  if (a === null) return true;
  same(VALUE(a), F, "Felder");
  var b = new Temporal.PlainDateTime(B[0], B[1], B[2], B[3], B[4], B[5], B[6], B[7], B[8]);
  var text = a.toString();
  if (!/^([+-]\d{6}|\d{4})-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d{0,8}[1-9])?$/.test(text) ||
      text.slice(0, 7) === "-000000") fail("Form: " + text);
  if (text.indexOf(padYear(F[0]) + "-" + pad(F[1], 2) + "-" + pad(F[2], 2) + "T") !== 0) fail("Datum: " + text);
  if (!Temporal.PlainDateTime.from(text).equals(a)) fail("zurück: " + text);
  if (a.toJSON() !== text || a.toLocaleString() !== text) fail("toJSON");
  if (a.toString({ calendarName: "always" }) !== text + "[u-ca=iso8601]") fail("calendarName");
  if (a.toPlainDate().toString() + "T" + a.toPlainTime().toString() !== text) fail("toPlainDate und toPlainTime");
  var cmp = order(F, B);
  if (Temporal.PlainDateTime.compare(a, b) !== cmp || a.equals(b) !== (cmp === 0)) fail("compare");
  var w = attempt(function () { return a.withPlainTime(); });
  var v = attempt(function () { return a.toPlainDate().toPlainDateTime(); });
  if ((w === null) !== (v === null) || (w !== null && !w.equals(v))) fail("withPlainTime");
  var duration = { years: DUR[0], months: DUR[1], days: DUR[2], hours: DUR[3], nanoseconds: DUR[4] };
  var negated = { years: -DUR[0], months: -DUR[1], days: -DUR[2], hours: -DUR[3], nanoseconds: -DUR[4] };
  arithmetic(a, b, duration, negated, ["year", "month", "week", "day", "hour", "second"]);
  rounded(a, b, a.until(b, { largestUnit: "year" }), a, -cmp);
  var t = attempt(function () { return a.round({ smallestUnit: SU, roundingMode: MODE, roundingIncrement: INC }); });
  same(mapped(t, VALUE), ROUND, "round");
  return true;
}
main();
"#;

const YEAR_MONTH_CHECKS: &str = r#"
function VALUE(d) { return [d.year, d.month]; }
function main() {
  var a = made();
  if (a === null) return true;
  same(VALUE(a), F.slice(0, 2), "Felder");
  var y = F[0], m = F[1];
  if (a.monthCode !== "M" + pad(m, 2) || a.calendarId !== "iso8601" || a.era !== undefined) fail("Kalender");
  if (a.daysInMonth !== monthLength(y, m) || a.inLeapYear !== leap(y) ||
      a.daysInYear !== (leap(y) ? 366 : 365) || a.monthsInYear !== 12) fail("Längen");
  var b = new Temporal.PlainYearMonth(B[0], B[1]);
  var text = a.toString();
  if (text !== padYear(y) + "-" + pad(m, 2)) fail("Form: " + text);
  if (a.toString({ calendarName: "always" }) !== text + "-" + pad(F[2], 2) + "[u-ca=iso8601]") fail("calendarName");
  if (Temporal.PlainYearMonth.from(text).equals(a) !== (F[2] === 1)) fail("zurück: " + text);
  if (a.toJSON() !== text || a.toLocaleString() !== text) fail("toJSON");
  var cmp = order(F, [B[0], B[1], 1]);
  if (Temporal.PlainYearMonth.compare(a, b) !== cmp || a.equals(b) !== (cmp === 0)) fail("compare");
  var duration = { years: DUR[0], months: DUR[1] };
  arithmetic(a, b, duration, { years: -DUR[0], months: -DUR[1] }, ["year", "month"]);
  var start = attempt(function () { return a.toPlainDate({ day: 1 }); });
  var exact = attempt(function () { return a.until(b, { largestUnit: "year" }); });
  rounded(a, b, start === null ? null : exact, start, -cmp);
  var date = attempt(function () { return a.toPlainDate({ day: DAY }); });
  same(mapped(date, function (d) { return [d.year, d.month, d.day]; }), PLAIN_DATE, "toPlainDate");
  return true;
}
main();
"#;

const MONTH_DAY_CHECKS: &str = r#"
function main() {
  var a = made();
  if (a === null) return true;
  same([a.monthCode, a.day], ["M" + pad(F[1], 2), F[2]], "Felder");
  if (a.calendarId !== "iso8601" || a.month !== undefined || a.year !== undefined) fail("Kalender");
  var text = a.toString();
  if (text !== pad(F[1], 2) + "-" + pad(F[2], 2)) fail("Form: " + text);
  var always = padYear(F[0]) + "-" + text + "[u-ca=iso8601]";
  if (a.toString({ calendarName: "always" }) !== always) fail("calendarName: " + a.toString({ calendarName: "always" }));
  if (Temporal.PlainMonthDay.from(text).equals(a) !== (F[0] === 1972)) fail("zurück: " + text);
  if (Temporal.PlainMonthDay.from(always).equals(a) !== (F[0] === 1972)) fail("zurück mit Jahr: " + always);
  if (a.toJSON() !== text || a.toLocaleString() !== text) fail("toJSON");
  var date = attempt(function () { return a.toPlainDate({ year: YEAR }); });
  same(mapped(date, function (d) { return [d.year, d.month, d.day]; }), PLAIN_DATE, "toPlainDate");
  if (date !== null && !date.toPlainMonthDay().equals(Temporal.PlainMonthDay.from({ monthCode: a.monthCode, day: date.day }))) fail("zurück aus toPlainDate");
  var later = a.with({ day: 31 });
  if (later.day !== monthLength(1972, F[1])) fail("with: " + later);
  return true;
}
main();
"#;

/// Die Art der Eingabe aus Bit 0 und 1.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    DateTimeNumbers,
    DateTimeText,
    YearMonth,
    MonthDay,
}

/// Was eine Eingabe festlegt.
struct Input {
    kind: Kind,
    reject: bool,
    bag: bool,
    /// Ein Text statt Zahlen bei Jahr mit Monat und Monat mit Tag; bei einem
    /// Monat mit Tag aus Zahlen das Jahr in den Feldern.
    text_or_year: bool,
    rounding: u8,
    largest: u8,
    text: String,
    rest: Vec<u8>,
}

pub fn temporal_date_time(data: &[u8]) {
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
/// Byte wählt: kleine Zahlen oft, große bis über die Grenzen hinaus. Bit 4
/// bis 7 des untersten Bytes bleiben frei.
fn scaled(data: &[u8], start: usize) -> i64 {
    let value = i32::from_le_bytes(bytes(data, start));
    i64::from((value >> 8) >> u32::from(byte(data, start) & 0x0F).min(23))
}

/// Die Beträge mit dem Vorzeichen des letzten Felds, denn eine Dauer mit
/// verschiedenen Vorzeichen ist ungültig.
fn same_sign<const N: usize>(fields: [i64; N]) -> [i64; N] {
    let sign = if fields[N - 1] < 0 { -1 } else { 1 };
    fields.map(|field| field.abs() * sign)
}

fn input(data: &[u8]) -> Input {
    let [control, rounding, largest] = bytes::<HEADER>(data, 0);
    let rest = data.get(HEADER..).unwrap_or(&[]).to_vec();
    let kind = match control & 3 {
        0 => Kind::DateTimeNumbers,
        1 => Kind::DateTimeText,
        2 => Kind::YearMonth,
        _ => Kind::MonthDay,
    };
    let text_or_year = control & 0x10 != 0;
    let text = match kind {
        Kind::DateTimeText => rest.iter().map(|&byte| char::from(byte)).collect(),
        Kind::YearMonth | Kind::MonthDay if text_or_year => {
            rest.iter().map(|&byte| char::from(byte)).collect()
        }
        _ => String::new(),
    };
    Input {
        kind,
        reject: control & 4 != 0,
        bag: control & 8 != 0,
        text_or_year,
        rounding,
        largest,
        text,
        rest,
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

fn date_time_fields(value: DateTime) -> String {
    let date = [
        value.date.year as f64,
        f64::from(value.date.month),
        f64::from(value.date.day),
    ];
    array(date.into_iter().chain(value.time.fields()))
}

fn date_fields(date: IsoDate) -> String {
    array([date.year as f64, f64::from(date.month), f64::from(date.day)])
}

fn duration_fields(duration: Duration) -> String {
    array(duration.fields())
}

/// Die Optionen der Rundung aus dem zweiten und dritten Byte, mit den
/// Einheiten in `units`.
struct Rounding {
    smallest: Unit,
    mode: RoundingMode,
    /// `None` ohne `largestUnit`, `Some(None)` für `"auto"`.
    largest: Option<Option<Unit>>,
    increment: u32,
}

fn rounding(input: &Input, units: &[Unit]) -> Rounding {
    Rounding {
        smallest: units[usize::from(input.rounding & 0x0F) % units.len()],
        mode: MODES[usize::from(input.rounding >> 4) % MODES.len()],
        largest: match input.largest & 0x0F {
            0 => None,
            1 => Some(None),
            unit => Some(Some(units[usize::from(unit - 2) % units.len()])),
        },
        increment: INCREMENTS[usize::from(input.largest >> 4)],
    }
}

/// Die Variablen für die Optionen der Rundung.
fn options(rounding: &Rounding) -> String {
    let largest = match rounding.largest {
        None => "undefined".to_owned(),
        Some(None) => "\"auto\"".to_owned(),
        Some(Some(unit)) => format!("\"{}\"", unit.singular()),
    };
    format!(
        "var SU = \"{}\";\nvar MODE = \"{}\";\nvar LU = {largest};\nvar INC = {};\n",
        rounding.smallest.singular(),
        rounding.mode.name(),
        rounding.increment
    )
}

/// Die größte Einheit von `until` mit den Optionen und ob die Schrittweite
/// passt, wie GetDifferenceSettings; `None` für einen RangeError.
fn difference_settings(rounding: &Rounding, default_largest: Unit) -> Option<Unit> {
    let smallest = rounding.smallest;
    let largest = match rounding.largest {
        Some(Some(unit)) => unit,
        _ => default_largest.larger(smallest),
    };
    if largest > smallest {
        return None;
    }
    if let Some(maximum) = smallest.maximum_increment() {
        let increment = i128::from(rounding.increment);
        if increment >= maximum || maximum % increment != 0 {
            return None;
        }
    }
    Some(largest)
}

/// Der erste Wert aus Zahlen und was `mb_temporal` über ihn sagt.
fn first_date_time(input: &Input) -> (String, Option<DateTime>) {
    let rest = &input.rest;
    if input.kind == Kind::DateTimeText {
        let units: Vec<u16> = input.text.encode_utf16().collect();
        let expected = parse_iso_date_time(&units, &[Goal::DateTime { zoned: false }])
            .ok()
            .and_then(|result| {
                Calendar::canonicalize(result.calendar.as_deref().unwrap_or("iso8601")).ok()?;
                Some(DateTime {
                    date: IsoDate {
                        year: result.year?,
                        month: result.month,
                        day: result.day,
                    },
                    time: result.time.unwrap_or(Time::MIDNIGHT),
                })
            });
        let source = format!(
            "Temporal.PlainDateTime.from({})",
            string_literal(&input.text)
        );
        return (
            source,
            expected.filter(|&value| date::date_time_within_limits(value)),
        );
    }
    let date = [
        scaled(rest, 0) as f64,
        f64::from(byte(rest, 4) % 16),
        f64::from(byte(rest, 5) % 40),
    ];
    let time = [
        f64::from(byte(rest, 6) % 32),
        f64::from(byte(rest, 7) % 64),
        f64::from(byte(rest, 8) % 64),
        f64::from(u16::from_le_bytes(bytes(rest, 9)) % 1024),
        f64::from(u16::from_le_bytes(bytes(rest, 11)) % 1024),
        f64::from(u16::from_le_bytes(bytes(rest, 13)) % 1024),
    ];
    let numbers: Vec<String> = date.iter().chain(&time).map(|&n| literal(n)).collect();
    let (source, expected) = if input.bag {
        let names = [
            "year",
            "month",
            "day",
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
        let mut record = Fields {
            year: Some(date[0]),
            month: Some(date[1]),
            day: Some(date[2]),
            ..Fields::default()
        };
        [
            &mut record.hour,
            &mut record.minute,
            &mut record.second,
            &mut record.millisecond,
            &mut record.microsecond,
            &mut record.nanosecond,
        ]
        .into_iter()
        .zip(time)
        .for_each(|(field, value)| *field = Some(value));
        let expected = (date[1] >= 1.0 && date[2] >= 1.0)
            .then(|| {
                date_time::interpret_fields(Calendar::Iso8601, &mut record, overflow(input)).ok()
            })
            .flatten();
        (
            format!(
                "Temporal.PlainDateTime.from({{ {} }}, {{ overflow: \"{}\" }})",
                fields.join(", "),
                overflow_name(input)
            ),
            expected,
        )
    } else {
        let expected =
            (date::is_valid(date[0], date[1], date[2]) && time::is_valid(time)).then(|| DateTime {
                date: IsoDate {
                    year: date[0] as i64,
                    month: date[1] as u8,
                    day: date[2] as u8,
                },
                time: Time::from_fields(time),
            });
        (
            format!("new Temporal.PlainDateTime({})", numbers.join(", ")),
            expected,
        )
    };
    (
        source,
        expected.filter(|&value| date::date_time_within_limits(value)),
    )
}

fn date_time_script(input: &Input) -> String {
    let rest = &input.rest;
    let (make, first) = first_date_time(input);
    let numbers = input.kind == Kind::DateTimeNumbers;
    let second = match first {
        Some(first) if numbers => {
            let days = date::epoch_days(first.date) + scaled(rest, 15).clamp(-1_000_000, 1_000_000);
            let (_, time) =
                time::balance(i128::from(u64::from_le_bytes(bytes(rest, 19)) % NS_PER_DAY));
            Some(DateTime {
                date: date::from_epoch_days(days),
                time,
            })
            .filter(|&value| date::date_time_within_limits(value))
            .unwrap_or(SECOND)
        }
        _ => SECOND,
    };
    let duration = if numbers {
        same_sign([
            i64::from(byte(rest, 27) as i8),
            i64::from(byte(rest, 28) as i8),
            i64::from(i16::from_le_bytes(bytes(rest, 29))),
            i64::from(i16::from_le_bytes(bytes(rest, 31))),
            i64::from(i32::from_le_bytes(bytes(rest, 33))),
        ])
    } else {
        TEXT_DURATION
    };
    let [years, months, days, hours, nanoseconds] = duration.map(|value| value as f64);
    let duration_value = Duration::new([
        years,
        months,
        0.0,
        days,
        hours,
        0.0,
        0.0,
        0.0,
        0.0,
        nanoseconds,
    ])
    .expect("kleine Dauer mit einem Vorzeichen");
    let plain = first.map(|date_time| PlainDateTime {
        date_time,
        calendar: Calendar::Iso8601,
    });
    let added = plain
        .and_then(|plain| date_time::add_duration(plain, &duration_value, overflow(input)).ok());
    let difference = |largest, increment, smallest, mode| {
        let first = first?;
        date_time::difference(
            first,
            second,
            Calendar::Iso8601,
            largest,
            increment,
            smallest,
            mode,
        )
        .ok()
    };
    let untils: Vec<String> = UNTIL_UNITS
        .iter()
        .map(|&unit| {
            optional(
                difference(unit, 1, Unit::Nanosecond, RoundingMode::Trunc).map(duration_fields),
            )
        })
        .collect();
    let options_until = rounding(input, &Unit::ALL);
    let rounded = difference_settings(&options_until, Unit::Day).and_then(|largest| {
        difference(
            largest,
            i128::from(options_until.increment),
            options_until.smallest,
            options_until.mode,
        )
    });
    let round = first.and_then(|first| {
        let unit = options_until.smallest;
        let increment = i128::from(options_until.increment);
        let valid = match unit {
            Unit::Day => increment == 1,
            Unit::Year | Unit::Month | Unit::Week => false,
            _ => unit
                .maximum_increment()
                .is_some_and(|maximum| increment < maximum && maximum % increment == 0),
        };
        if !valid {
            return None;
        }
        let result = date_time::round(first, increment, unit, options_until.mode);
        date::date_time_within_limits(result).then_some(result)
    });
    format!(
        "var MAKE = function () {{ return {make}; }};\nvar F = {};\nvar B = {};\nvar DUR = {};\n\
         var OVERFLOW = \"{}\";\nvar ADD = {};\nvar UNTIL = [{}];\nvar ROUNDED = {};\nvar ROUND = {};\n\
         {}{PRELUDE}{DATE_TIME_CHECKS}",
        optional(first.map(date_time_fields)),
        date_time_fields(second),
        array([years, months, days, hours, nanoseconds]),
        overflow_name(input),
        optional(added.map(date_time_fields)),
        untils.join(", "),
        optional(rounded.map(duration_fields)),
        optional(round.map(date_time_fields)),
        options(&options_until),
    )
}

/// Ein Text für `from` von Jahr mit Monat oder Monat mit Tag und das
/// Datum, das `mb_temporal` daraus liest.
fn parsed(input: &Input, goal: Goal) -> Option<(Option<i64>, u8, u8)> {
    let units: Vec<u16> = input.text.encode_utf16().collect();
    let result = parse_iso_date_time(&units, &[goal]).ok()?;
    Calendar::canonicalize(result.calendar.as_deref().unwrap_or("iso8601")).ok()?;
    Some((result.year, result.month, result.day))
}

fn year_month_script(input: &Input) -> String {
    let rest = &input.rest;
    let (make, first) = if input.text_or_year {
        let expected = parsed(input, Goal::YearMonth).and_then(|(year, month, day)| {
            let date = IsoDate {
                year: year?,
                month,
                day,
            };
            date::year_month_within_limits(date).then_some(IsoDate { day: 1, ..date })
        });
        (
            format!(
                "Temporal.PlainYearMonth.from({})",
                string_literal(&input.text)
            ),
            expected,
        )
    } else {
        let [year, month, day] = [
            scaled(rest, 0) as f64,
            f64::from(byte(rest, 4) % 16),
            f64::from(byte(rest, 5) % 40),
        ];
        let (source, expected) = if input.bag {
            let mut record = Fields {
                year: Some(year),
                month: Some(month),
                ..Fields::default()
            };
            let expected = (month >= 1.0)
                .then(|| {
                    calendar::year_month_from_fields(
                        Calendar::Iso8601,
                        &mut record,
                        overflow(input),
                    )
                    .ok()
                })
                .flatten();
            (
                format!(
                    "Temporal.PlainYearMonth.from({{ year: {}, month: {} }}, {{ overflow: \"{}\" }})",
                    literal(year),
                    literal(month),
                    overflow_name(input)
                ),
                expected,
            )
        } else {
            let expected = date::is_valid(year, month, day)
                .then_some(IsoDate {
                    year: year as i64,
                    month: month as u8,
                    day: day as u8,
                })
                .filter(|&date| date::year_month_within_limits(date));
            (
                format!(
                    "new Temporal.PlainYearMonth({}, {}, undefined, {})",
                    literal(year),
                    literal(month),
                    literal(day)
                ),
                expected,
            )
        };
        (source, expected)
    };
    let (second, duration, day) = if input.text_or_year {
        (
            IsoDate {
                year: 2001,
                month: 2,
                day: 1,
            },
            [1, 13],
            31.0,
        )
    } else {
        let base = first.unwrap_or(IsoDate {
            year: 2000,
            month: 1,
            day: 1,
        });
        let (year, month) = date::balance_year_month(
            base.year,
            i64::from(base.month) + scaled(rest, 6).clamp(-10_000_000, 10_000_000),
        );
        let second = IsoDate {
            year,
            month,
            day: 1,
        };
        let second = if date::year_month_within_limits(second) {
            second
        } else {
            IsoDate {
                year: 2000,
                month: 1,
                day: 1,
            }
        };
        let duration = same_sign([
            i64::from(byte(rest, 10) as i8),
            i64::from(i16::from_le_bytes(bytes(rest, 11))),
        ]);
        (second, duration, f64::from(byte(rest, 5) % 40))
    };
    let [years, months] = duration.map(|value| value as f64);
    let duration_value = Duration::new([years, months, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0])
        .expect("kleine Dauer mit einem Vorzeichen");
    let added = first.and_then(|date| {
        year_month::add_duration(Calendar::Iso8601, date, &duration_value, overflow(input)).ok()
    });
    let difference = |largest, increment, smallest, mode| {
        year_month::difference(
            Calendar::Iso8601,
            first?,
            second,
            largest,
            increment,
            smallest,
            mode,
        )
        .ok()
    };
    let untils: Vec<String> = YEAR_MONTH_UNITS
        .iter()
        .map(|&unit| {
            optional(difference(unit, 1, Unit::Month, RoundingMode::Trunc).map(duration_fields))
        })
        .collect();
    let options_until = rounding(input, &YEAR_MONTH_UNITS);
    let rounded = difference_settings(&options_until, Unit::Year).and_then(|largest| {
        difference(
            largest,
            i128::from(options_until.increment),
            options_until.smallest,
            options_until.mode,
        )
    });
    let plain_date = first.and_then(|date| {
        (day >= 1.0)
            .then(|| {
                date::regulate(
                    date.year as f64,
                    f64::from(date.month),
                    day,
                    Overflow::Constrain,
                )
                .ok()
            })
            .flatten()
            .filter(|&date| date::within_limits(date))
    });
    let fields =
        |date: IsoDate| array([date.year as f64, f64::from(date.month), f64::from(date.day)]);
    let pair = |date: IsoDate| array([date.year as f64, f64::from(date.month)]);
    format!(
        "var MAKE = function () {{ return {make}; }};\nvar F = {};\nvar B = {};\nvar DUR = {};\n\
         var OVERFLOW = \"{}\";\nvar ADD = {};\nvar UNTIL = [{}];\nvar ROUNDED = {};\nvar DAY = {};\n\
         var PLAIN_DATE = {};\n{}{PRELUDE}{YEAR_MONTH_CHECKS}",
        optional(first.map(fields)),
        pair(second),
        array([years, months]),
        overflow_name(input),
        optional(added.map(pair)),
        untils.join(", "),
        optional(rounded.map(duration_fields)),
        literal(day),
        optional(plain_date.map(date_fields)),
        options(&options_until),
    )
}

fn month_day_script(input: &Input) -> String {
    let rest = &input.rest;
    let reference = calendar::MONTH_DAY_REFERENCE_YEAR;
    let (make, first, year) = if input.text_or_year {
        let expected = parsed(input, Goal::MonthDay).map(|(_, month, day)| IsoDate {
            year: reference,
            month,
            day,
        });
        (
            format!(
                "Temporal.PlainMonthDay.from({})",
                string_literal(&input.text)
            ),
            expected,
            2001.0,
        )
    } else {
        let [month, day] = [f64::from(byte(rest, 0) % 16), f64::from(byte(rest, 1) % 40)];
        let year = scaled(rest, 2) as f64;
        let with_year = byte(rest, 2) & 0x10 != 0;
        let (source, expected) = if input.bag {
            let mut record = Fields {
                year: with_year.then_some(year),
                month: Some(month),
                day: Some(day),
                ..Fields::default()
            };
            let expected = (month >= 1.0 && day >= 1.0)
                .then(|| {
                    calendar::month_day_from_fields(Calendar::Iso8601, &mut record, overflow(input))
                        .ok()
                })
                .flatten();
            let year_field = if with_year {
                format!("year: {}, ", literal(year))
            } else {
                String::new()
            };
            (
                format!(
                    "Temporal.PlainMonthDay.from({{ {year_field}month: {}, day: {} }}, {{ overflow: \"{}\" }})",
                    literal(month),
                    literal(day),
                    overflow_name(input)
                ),
                expected,
            )
        } else {
            let expected = date::is_valid(year, month, day)
                .then_some(IsoDate {
                    year: year as i64,
                    month: month as u8,
                    day: day as u8,
                })
                .filter(|&date| date::within_limits(date));
            (
                format!(
                    "new Temporal.PlainMonthDay({}, {}, undefined, {})",
                    literal(month),
                    literal(day),
                    literal(year)
                ),
                expected,
            )
        };
        (source, expected, scaled(rest, 6) as f64)
    };
    let plain_date = first.and_then(|date| {
        date::regulate(
            year,
            f64::from(date.month),
            f64::from(date.day),
            Overflow::Constrain,
        )
        .ok()
        .filter(|&date| date::within_limits(date))
    });
    format!(
        "var MAKE = function () {{ return {make}; }};\nvar F = {};\nvar YEAR = {};\n\
         var PLAIN_DATE = {};\n{PRELUDE}{MONTH_DAY_CHECKS}",
        optional(first.map(date_fields)),
        literal(year),
        optional(plain_date.map(date_fields)),
    )
}

fn script(input: &Input) -> String {
    match input.kind {
        Kind::DateTimeNumbers | Kind::DateTimeText => date_time_script(input),
        Kind::YearMonth => year_month_script(input),
        Kind::MonthDay => month_day_script(input),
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

    /// Eine Zahl für [`scaled`]: mit dem untersten Byte 0 bleibt sie.
    fn wide(value: i32, low: u8) -> [u8; 4] {
        let mut bytes = (value << 8).to_le_bytes();
        bytes[0] = low;
        bytes
    }

    #[allow(clippy::too_many_arguments)]
    fn date_time(
        header: [u8; 3],
        year: i32,
        month: u8,
        day: u8,
        time: [u16; 6],
        days: i32,
        nanoseconds: u64,
        duration: [i32; 5],
    ) -> Vec<u8> {
        let mut data = header.to_vec();
        data.extend_from_slice(&wide(year, 0));
        data.extend_from_slice(&[month, day]);
        data.extend(time[..3].iter().map(|&value| value as u8));
        for field in &time[3..] {
            data.extend_from_slice(&field.to_le_bytes());
        }
        data.extend_from_slice(&wide(days, 0));
        data.extend_from_slice(&nanoseconds.to_le_bytes());
        data.extend(duration[..2].iter().map(|&value| value as i8 as u8));
        for value in &duration[2..4] {
            data.extend_from_slice(&(*value as i16).to_le_bytes());
        }
        data.extend_from_slice(&duration[4].to_le_bytes());
        data
    }

    fn year_month(
        header: [u8; 3],
        year: i32,
        month: u8,
        day: u8,
        offset: i32,
        duration: [i16; 2],
    ) -> Vec<u8> {
        let mut data = header.to_vec();
        data.extend_from_slice(&wide(year, 0));
        data.extend_from_slice(&[month, day]);
        data.extend_from_slice(&wide(offset, 0));
        data.push(duration[0] as i8 as u8);
        data.extend_from_slice(&duration[1].to_le_bytes());
        data
    }

    fn month_day(
        header: [u8; 3],
        month: u8,
        day: u8,
        year: i32,
        with_year: bool,
        to_year: i32,
    ) -> Vec<u8> {
        let mut data = header.to_vec();
        data.extend_from_slice(&[month, day]);
        data.extend_from_slice(&wide(year, if with_year { 0x10 } else { 0 }));
        data.extend_from_slice(&wide(to_year, 0));
        data
    }

    fn text(header: [u8; 3], text: &str) -> Vec<u8> {
        let mut data = header.to_vec();
        data.extend(text.chars().map(|character| character as u8));
        data
    }

    #[test]
    fn date_times_reach_the_engine_and_its_checks() {
        assert_eq!(outcome(&[]), Outcome::Passed);
        for data in [
            date_time(
                [0, 0x13, 0x22],
                2020,
                1,
                31,
                [23, 30, 0, 0, 0, 0],
                400,
                3_600_000_000_000,
                [0, 1, 0, 2, 0],
            ),
            date_time(
                [4, 0x61, 0x52],
                2021,
                2,
                28,
                [12, 0, 0, 500, 0, 1],
                -40,
                0,
                [1, 0, 1, -25, -1],
            ),
            date_time(
                [8, 0x24, 0x13],
                2021,
                13,
                32,
                [25, 61, 61, 1000, 1000, 1000],
                3_000,
                86_399_999_999_999,
                [0, -13, -2, -5, -6],
            ),
            date_time(
                [0, 0x07, 0x34],
                275_760,
                9,
                13,
                [0, 0, 0, 0, 0, 0],
                -1,
                1,
                [0, 0, 0, 0, 1],
            ),
            date_time(
                [0, 0x48, 0x09],
                -271_821,
                4,
                19,
                [0, 0, 0, 0, 0, 1],
                30,
                0,
                [0, 0, 0, 0, -1],
            ),
            date_time(
                [0, 0x09, 0x23],
                -271_821,
                4,
                19,
                [0, 0, 0, 0, 0, 0],
                0,
                0,
                [0; 5],
            ),
            date_time(
                [0, 0x83, 0xB0],
                1999,
                12,
                31,
                [23, 59, 59, 999, 999, 999],
                0,
                1,
                [0; 5],
            ),
        ] {
            assert_eq!(outcome(&data), Outcome::Passed, "{data:?}");
        }
    }

    #[test]
    fn year_months_and_month_days_reach_the_engine_and_its_checks() {
        for data in [
            year_month([2, 0x01, 0x22], 2019, 11, 30, 15, [1, 3]),
            year_month([6, 0x60, 0x03], 2019, 13, 1, -11, [0, -11]),
            year_month([10, 0x10, 0x52], 2019, 13, 0, 1, [-1, -1]),
            year_month([2, 0x00, 0x00], -271_821, 4, 19, 5, [0, 1]),
            year_month([2, 0x00, 0x00], -271_821, 3, 31, 5, [0, 1]),
            year_month([2, 0x21, 0x33], 275_760, 9, 1, -100, [0, 1]),
            month_day([3, 0, 0], 2, 29, 1972, false, 2021),
            month_day([3, 0, 0], 2, 29, 2021, false, 2024),
            month_day([11, 0, 0], 2, 29, 2021, true, 2021),
            month_day([15, 0, 0], 2, 29, 2021, true, 2021),
            month_day([11, 0, 0], 12, 31, 0, false, 275_760),
            month_day([3, 0, 0], 4, 19, -271_821, false, -271_821),
            month_day([3, 0, 0], 4, 18, -271_821, false, 0),
        ] {
            assert_eq!(outcome(&data), Outcome::Passed, "{data:?}");
        }
    }

    #[test]
    fn texts_reach_the_engine_and_its_checks() {
        for data in [
            text([1, 0x15, 0x22], "2020-01-31T12:34:56.123456789"),
            text([1, 0x00, 0x00], "+002020-01-31[u-ca=iso8601]"),
            text([1, 0x00, 0x00], "2020-01-31T12:00Z"),
            text([1, 0x00, 0x00], "-271821-04-19T00:00:00.000000001"),
            text([1, 0x00, 0x00], "-271821-04-19"),
            text([18, 0x00, 0x00], "2019-11"),
            text([18, 0x00, 0x00], "2019-11-30T12:00[u-ca=iso8601]"),
            text([18, 0x00, 0x00], "-271821-04"),
            text([18, 0x00, 0x00], "-271821-03-31"),
            text([19, 0x00, 0x00], "--12-25"),
            text([19, 0x00, 0x00], "2021-02-29"),
            text([19, 0x00, 0x00], "1214"),
            text([19, 0x00, 0x00], "\u{00e9}"),
        ] {
            assert_eq!(outcome(&data), Outcome::Passed, "{data:?}");
        }
    }

    #[test]
    fn the_scripts_carry_the_predictions() {
        let data = date_time([0, 0, 0], 2020, 2, 30, [0; 6], 0, 0, [0; 5]);
        let source = script(&input(&data));
        assert!(source.contains("var F = null;"), "{source}");
        let data = date_time([8, 0, 0], 2020, 2, 30, [24, 0, 0, 0, 0, 0], 0, 0, [0; 5]);
        let source = script(&input(&data));
        assert!(
            source.contains("var F = [2020, 2, 29, 23, 0, 0, 0, 0, 0];"),
            "{source}"
        );
        let source = script(&input(&year_month([10, 0, 0], 2019, 13, 0, 0, [0; 2])));
        assert!(source.contains("var F = [2019, 12, 1];"), "{source}");
        let source = script(&input(&month_day([11, 0, 0], 2, 29, 2021, true, 0)));
        assert!(source.contains("var F = [1972, 2, 28];"), "{source}");
    }
}
