//! `Temporal.Instant`, `Temporal.Now` und `Date.prototype.toTemporalInstant`
//! über JavaScript, verglichen mit der Rechnung in `mb-temporal` und mit
//! unabhängigen Rechnungen im Script, mit BigInt und mit `Date`.
//!
//! Bit 0 und 1 des ersten Bytes wählen, wie der erste Zeitpunkt entsteht:
//! mit dem Konstruktor aus einem BigInt, mit `from` aus einem Text, mit
//! `fromEpochMilliseconds` oder über `new Date(…).toTemporalInstant()`.
//! Bit 2 gibt `toString` einen festen Abstand als `timeZone`, Bit 3 macht
//! die Millisekunden um eine halbe größer, also zu keiner ganzen Zahl. Das
//! zweite Byte wählt `smallestUnit` und `roundingMode`, das dritte
//! `largestUnit` (ohne, `auto` oder eine Einheit) und `roundingIncrement`.
//!
//! Danach folgen zehn Bytes für die Nanosekunden (mit Vorzeichen) und ein
//! Byte, das sie verkleinert oder an eine Grenze legt; acht Bytes für die
//! Millisekunden stehen am selben Platz. Es folgen acht Bytes und ein Byte
//! für den Abstand des zweiten Zeitpunkts, eine Dauer aus Tagen (ein
//! Byte), Stunden, Minuten, Sekunden, Milli-, Mikro- und Nanosekunden, der
//! Abstand für `timeZone` in Minuten (zwei Bytes) und ein Byte für
//! `fractionalSecondDigits` und die kleinste Einheit von `toString`. Bei
//! einem Text ist der Rest der Text in Latin-1, und das Übrige steht fest.
//!
//! Rust sagt mit `mb_temporal` voraus, ob der erste Zeitpunkt gültig ist
//! und welche Nanosekunden er hat, dazu `add`, `toString`, `round` und
//! `until` mit den Optionen der Eingabe. Das Script prüft:
//!
//! - Konstruktor, `from` und die Umwandlungen werfen genau für ungültige
//!   Werte einen RangeError und haben sonst die vorhergesagten
//!   Nanosekunden; `epochMilliseconds` ist das abgerundete Ergebnis einer
//!   Division mit BigInt im Script.
//! - `toString` ist wie vorhergesagt; mit Millisekunden und `floor` ist es
//!   `toISOString` eines Date mit `epochMilliseconds`, und `from` liest den
//!   Text zurück, nämlich als `round` auf die Stellen des Texts. `toJSON`
//!   und `toLocaleString` sind `toString()`.
//! - `compare` und `equals` passen zum Vergleich der BigInts.
//! - `add` ist wie vorhergesagt und die Summe der Nanosekunden, die das
//!   Script mit BigInt rechnet; `subtract` ist `add` mit der negierten
//!   Dauer, und mit Tagen werfen beide einen RangeError.
//! - `round` ist wie vorhergesagt, ein Vielfaches der Schrittweite, weniger
//!   als eine Schrittweite entfernt und auf der Seite der Rundungsart.
//! - `until` bis Stunden und bis Sekunden ergibt mit BigInt die Differenz,
//!   und der erste Zeitpunkt plus `until` ist der zweite; `since` ist die
//!   negierte Dauer. Mit den Optionen der Eingabe ist `until` wie
//!   vorhergesagt, `since` ebenso.
//! - `Temporal.Now.instant()` liegt zwischen zwei Aufrufen von `Date.now()`.
//!
//! Erlaubt sind ein bestandenes Script und das Ende einer Quote. Wie beim
//! Ziel `temporal` läuft jede achte Eingabe außerdem im Belastungsmodus.

use mb_temporal::date::NS_MAX_INSTANT;
use mb_temporal::duration::{Duration, Precision, seconds_precision};
use mb_temporal::instant;
use mb_temporal::parse::date_time::{Goal, parse_iso_date_time};
use mb_temporal::unit::validate_rounding_increment;
use mb_temporal::{RoundingMode, Unit};

use crate::temporal::{Outcome, literal, run};

/// Jede so vielte Eingabe läuft auch im Belastungsmodus.
const STRESS_EVERY: u32 = 8;
const HEADER: usize = 3;
pub(crate) const INCREMENTS: [u32; 16] =
    [1, 2, 3, 4, 5, 6, 10, 12, 15, 20, 30, 100, 1000, 7, 24, 60];
/// Die Einheiten eines Zeitpunkts.
const UNITS: [Unit; 6] = [
    Unit::Hour,
    Unit::Minute,
    Unit::Second,
    Unit::Millisecond,
    Unit::Microsecond,
    Unit::Nanosecond,
];
pub(crate) const MODES: [RoundingMode; 9] = [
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
const NS_PER_DAY: i128 = 86_400_000_000_000;
/// Der Abstand des zweiten Zeitpunkts bei einem Text: ein Tag und eine
/// Nanosekunde.
const TEXT_OFFSET: i128 = NS_PER_DAY + 1;
/// Die Dauer bei einem Text: Stunden, Minuten, Sekunden, Milli-, Mikro-
/// und Nanosekunden.
const TEXT_DURATION: [i64; 6] = [25, 1, 1, 1, 1, 1];

const PRELUDE: &str = r#"
function fail(what) { throw "Fehler: " + what; }
var NAMES = ["years", "months", "weeks", "days", "hours", "minutes", "seconds",
  "milliseconds", "microseconds", "nanoseconds"];
var LENGTHS = { hour: 3600000000000n, minute: 60000000000n, second: 1000000000n,
  millisecond: 1000000n, microsecond: 1000n, nanosecond: 1n };
var TIME = ["hour", "minute", "second", "millisecond", "microsecond", "nanosecond"];
function fields(d) { return NAMES.map(function (name) { return d[name]; }); }
function same(a, b, what) {
  if (a === null || b === null) { if (a !== b) fail(what + ": " + a + " statt " + b); return; }
  for (var i = 0; i < b.length; i++) if (!Object.is(a[i], b[i])) fail(what + ": " + i + " " + a[i] + " statt " + b[i]);
}
function attempt(f) {
  try { return f(); } catch (e) { if (e instanceof RangeError) return null; throw e; }
}
function ns(i) { return i === null ? null : i.epochNanoseconds; }
function sameNs(a, b, what) { if (a !== b) fail(what + ": " + a + " statt " + b); }
function floorDiv(a, b) {
  var q = a / b;
  return a % b !== 0n && (a < 0n) !== (b < 0n) ? q - 1n : q;
}
// Die Nanosekunden der Zeitfelder einer Dauer ohne Tage, mit BigInt.
function total(d) {
  var t = 0n;
  TIME.forEach(function (unit, k) { t += BigInt(d[NAMES[4 + k]]) * LENGTHS[unit]; });
  return t;
}
function cmp(a, b) { return a < b ? -1 : a > b ? 1 : 0; }
"#;

const CHECKS: &str = r#"
function main() {
  var before = Date.now(), now = Temporal.Now.instant(), after = Date.now();
  if (!(now instanceof Temporal.Instant) || now.epochMilliseconds < before || now.epochMilliseconds > after) fail("Now");
  var a = attempt(MAKE);
  sameNs(ns(a), NS, "Erzeugen");
  var b = attempt(function () { return Temporal.Instant.fromEpochNanoseconds(NS2); });
  sameNs(ns(b), VALID2 ? NS2 : null, "zweiter Zeitpunkt");
  if (a === null) return true;
  var ms = Number(floorDiv(NS, 1000000n));
  if (!Object.is(a.epochMilliseconds, ms)) fail("epochMilliseconds: " + a.epochMilliseconds);
  var text = a.toString();
  if (text !== TEXT) fail("toString: " + text);
  if (a.toJSON() !== text || a.toLocaleString() !== text) fail("toJSON");
  if (!Temporal.Instant.from(text).equals(a)) fail("zurück: " + text);
  var iso = new Date(ms).toISOString();
  if (a.toString({ smallestUnit: "millisecond", roundingMode: "floor" }) !== iso) fail("toISOString: " + iso);
  if (!new Date(ms).toTemporalInstant().equals(Temporal.Instant.fromEpochMilliseconds(ms))) fail("Date");
  var options = { roundingMode: MODE };
  if (DIGITS !== undefined) options.fractionalSecondDigits = DIGITS;
  if (STRING_UNIT !== undefined) options.smallestUnit = STRING_UNIT;
  if (ZONE !== undefined) options.timeZone = ZONE;
  var shown = attempt(function () { return a.toString(options); });
  if (shown !== STRING) fail("toString mit Optionen: " + shown + " statt " + STRING);
  if (shown !== null) {
    var exact = attempt(function () {
      return a.round({ smallestUnit: STEP[0], roundingIncrement: STEP[1], roundingMode: MODE });
    });
    if (exact === null || !Temporal.Instant.from(shown).equals(exact)) fail("zurück mit Optionen: " + shown);
  }
  if (b !== null) {
    var c = cmp(NS, NS2);
    if (Temporal.Instant.compare(a, b) !== c || a.equals(b) !== (c === 0) || Temporal.Instant.compare(b, a) !== -c) fail("compare");
  }
  var duration = { days: DUR[0], hours: DUR[1], minutes: DUR[2], seconds: DUR[3],
    milliseconds: DUR[4], microseconds: DUR[5], nanoseconds: DUR[6] };
  var added = attempt(function () { return a.add(duration); });
  sameNs(ns(added), ADD, "add");
  if (added !== null && added.epochNanoseconds !== NS + total(Temporal.Duration.from(duration))) fail("add mit BigInt");
  var subtracted = attempt(function () { return a.subtract(Temporal.Duration.from(duration).negated()); });
  sameNs(ns(subtracted), ns(added), "subtract");
  var r = attempt(function () { return a.round({ smallestUnit: SU, roundingIncrement: INC, roundingMode: MODE }); });
  sameNs(ns(r), ROUND, "round");
  if (r !== null) {
    var step = LENGTHS[SU] * BigInt(INC), d = r.epochNanoseconds - NS;
    if (r.epochNanoseconds % step !== 0n || d >= step || -d >= step) fail("Schritt von round: " + r);
    var up = MODE === "ceil" || MODE === "expand", down = MODE === "floor" || MODE === "trunc";
    if ((up && d < 0n) || (down && d > 0n)) fail("Richtung von round: " + r);
    if (MODE.indexOf("half") === 0 && (d * 2n > step || -d * 2n > step)) fail("halb bei round: " + r);
  }
  if (b === null) return true;
  ["hour", "second"].forEach(function (largest) {
    var u = a.until(b, { largestUnit: largest });
    if (total(u) !== NS2 - NS) fail("until bis " + largest + ": " + u);
    if (!a.add(u).equals(b)) fail("plus until bis " + largest);
    same(fields(a.since(b, { largestUnit: largest })), fields(u.negated()), "since bis " + largest);
  });
  var rounding = { smallestUnit: SU, roundingMode: MODE, roundingIncrement: INC };
  if (LU !== undefined) rounding.largestUnit = LU;
  var u = attempt(function () { return a.until(b, rounding); });
  same(u === null ? null : fields(u), UNTIL, "until mit Optionen");
  var s = attempt(function () { return a.since(b, rounding); });
  same(s === null ? null : fields(s), SINCE, "since mit Optionen");
  return true;
}
main();
"#;

/// Die Art der Eingabe aus Bit 0 und 1.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Nanoseconds,
    Text,
    Milliseconds,
    Date,
}

/// Was eine Eingabe festlegt.
struct Input {
    kind: Kind,
    zone: bool,
    half: bool,
    rounding: u8,
    largest: u8,
    text: String,
    rest: Vec<u8>,
}

pub fn temporal_instant(data: &[u8]) {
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
pub(crate) fn byte(data: &[u8], index: usize) -> u8 {
    data.get(index).copied().unwrap_or(0)
}

pub(crate) fn bytes<const N: usize>(data: &[u8], start: usize) -> [u8; N] {
    std::array::from_fn(|index| byte(data, start + index))
}

fn input(data: &[u8]) -> Input {
    let [control, rounding, largest] = bytes::<HEADER>(data, 0);
    let rest = data.get(HEADER..).unwrap_or(&[]).to_vec();
    let kind = match control & 3 {
        0 => Kind::Nanoseconds,
        1 => Kind::Text,
        2 => Kind::Milliseconds,
        _ => Kind::Date,
    };
    let text = match kind {
        Kind::Text => rest.iter().map(|&byte| char::from(byte)).collect(),
        _ => String::new(),
    };
    Input {
        kind,
        zone: control & 4 != 0,
        half: control & 8 != 0,
        rounding,
        largest,
        text,
        rest,
    }
}

/// Die Nanosekunden aus zehn Bytes mit Vorzeichen und einem Byte danach:
/// Bit 0 bis 3 schieben sie um je fünf Bits nach rechts, Bit 4 und 5 legen
/// sie an die obere oder untere Grenze oder auf ein Vielfaches eines Tags,
/// jeweils mit den untersten 24 Bits als Abstand.
pub(crate) fn nanoseconds(rest: &[u8]) -> i128 {
    // Die zehn Bytes nach oben schieben und mit Vorzeichen zurück.
    let value = (i128::from_le_bytes(pad16(bytes(rest, 0))) << 48) >> 48;
    let control = byte(rest, 10);
    let shifted = value >> (u32::from(control & 0x0F) * 5);
    let small = value.rem_euclid(1 << 24) - (1 << 23);
    match (control >> 4) & 3 {
        0 => shifted,
        1 => NS_MAX_INSTANT + small,
        2 => -NS_MAX_INSTANT + small,
        _ => (shifted >> 20) * NS_PER_DAY + small,
    }
}

/// Zehn Bytes in den unteren Teil von sechzehn.
fn pad16(raw: [u8; 10]) -> [u8; 16] {
    let mut wide = [0u8; 16];
    wide[..10].copy_from_slice(&raw);
    wide
}

/// Millisekunden aus acht Bytes, verkleinert wie [`nanoseconds`], mit Bit 3
/// des ersten Bytes um eine halbe vergrößert.
fn milliseconds(input: &Input) -> f64 {
    let raw = i64::from_le_bytes(bytes(&input.rest, 0));
    let control = byte(&input.rest, 10);
    let value = match (control >> 4) & 3 {
        0 => (raw >> (u32::from(control & 0x0F) * 4)) as f64,
        1 => 8.64e15 + (raw.rem_euclid(64) - 32) as f64,
        2 => -8.64e15 + (raw.rem_euclid(64) - 32) as f64,
        _ => ((raw >> 40) * 86_400_000) as f64,
    };
    if input.half { value + 0.5 } else { value }
}

/// Der Abstand des zweiten Zeitpunkts aus acht Bytes und einem Byte, das
/// ihn um je vier Bits verkleinert.
fn offset(rest: &[u8]) -> i128 {
    let raw = i64::from_le_bytes(bytes(rest, 11));
    i128::from(raw >> (u32::from(byte(rest, 19) & 0x0F) * 4))
}

/// Die Dauer: Tage, Stunden, Minuten, Sekunden, Milli-, Mikro- und
/// Nanosekunden, alle mit dem Vorzeichen der Nanosekunden.
fn duration_fields(input: &Input) -> [i64; 7] {
    if input.kind == Kind::Text {
        let [h, m, s, ms, us, ns] = TEXT_DURATION;
        return [0, h, m, s, ms, us, ns];
    }
    let rest = &input.rest;
    let fields = [
        i64::from(byte(rest, 20) as i8),
        i64::from(i32::from_le_bytes(bytes(rest, 21))),
        i64::from(i16::from_le_bytes(bytes(rest, 25))),
        i64::from(i32::from_le_bytes(bytes(rest, 27))),
        i64::from(i16::from_le_bytes(bytes(rest, 31))),
        i64::from(i16::from_le_bytes(bytes(rest, 33))),
        i64::from(i32::from_le_bytes(bytes(rest, 35))),
    ];
    let sign = if fields[6] < 0 { -1 } else { 1 };
    fields.map(|field| field.abs() * sign)
}

/// Der Abstand für `timeZone` in Minuten, dem Betrag nach unter einem Tag.
fn zone_minutes(input: &Input) -> i16 {
    if input.kind == Kind::Text {
        return -330;
    }
    i16::from_le_bytes(bytes(&input.rest, 39)) % 1440
}

/// `fractionalSecondDigits` (`None` ohne, `Some(None)` für `"auto"`) und
/// die kleinste Einheit von `toString` (`None` ohne).
fn string_options(input: &Input) -> (Option<Option<u8>>, Option<Unit>) {
    let control = if input.kind == Kind::Text {
        0x0B
    } else {
        byte(&input.rest, 41)
    };
    let digits = match control & 0x0F {
        digits @ 0..=9 => Some(Some(digits)),
        10 => Some(None),
        _ => None,
    };
    let unit = match control >> 4 {
        1..=6 => Some(UNITS[usize::from(control >> 4) - 1]),
        _ => None,
    };
    (digits, unit)
}

/// Die Optionen der Rundung aus dem zweiten und dritten Byte.
struct Rounding {
    smallest: Unit,
    mode: RoundingMode,
    /// `None` ohne `largestUnit`, `Some(None)` für `"auto"`.
    largest: Option<Option<Unit>>,
    increment: u32,
}

fn rounding(input: &Input) -> Rounding {
    Rounding {
        smallest: UNITS[usize::from(input.rounding & 0x0F) % UNITS.len()],
        mode: MODES[usize::from(input.rounding >> 4) % MODES.len()],
        largest: match input.largest & 0x0F {
            0 => None,
            1 => Some(None),
            unit => Some(Some(UNITS[usize::from(unit - 2) % UNITS.len()])),
        },
        increment: INCREMENTS[usize::from(input.largest >> 4)],
    }
}

/// Der erste Zeitpunkt als Ausdruck und was `mb_temporal` über ihn sagt.
fn first(input: &Input) -> (String, Option<i128>) {
    match input.kind {
        Kind::Nanoseconds => {
            let value = nanoseconds(&input.rest);
            let valid = instant::is_valid_epoch_nanoseconds(value).then_some(value);
            (format!("new Temporal.Instant({value}n)"), valid)
        }
        Kind::Text => {
            let units: Vec<u16> = input.text.encode_utf16().collect();
            let valid = parse_iso_date_time(&units, &[Goal::Instant])
                .ok()
                .and_then(|parse| instant::from_parse(&parse).ok());
            (
                format!("Temporal.Instant.from({})", string_literal(&input.text)),
                valid,
            )
        }
        Kind::Milliseconds => {
            let value = milliseconds(input);
            let valid = instant::from_epoch_milliseconds(value).and_then(Result::ok);
            (
                format!("Temporal.Instant.fromEpochMilliseconds({})", literal(value)),
                valid,
            )
        }
        Kind::Date => {
            let value = milliseconds(input);
            // TimeClip: NaN über 8,64 × 10¹⁵, sonst abgeschnitten.
            let valid = (value.abs() <= 8.64e15)
                .then(|| instant::from_epoch_milliseconds(value.trunc() + 0.0))
                .flatten()
                .and_then(Result::ok);
            (
                format!("new Date({}).toTemporalInstant()", literal(value)),
                valid,
            )
        }
    }
}

/// Ein Text als Literal einer Zeichenkette in JavaScript.
pub(crate) fn string_literal(text: &str) -> String {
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

pub(crate) fn optional(value: Option<String>) -> String {
    value.unwrap_or_else(|| "null".to_owned())
}

pub(crate) fn bigint(value: Option<i128>) -> String {
    optional(value.map(|value| format!("{value}n")))
}

pub(crate) fn array(values: impl IntoIterator<Item = f64>) -> String {
    // Temporal kennt keine -0; `+ 0.0` macht aus -0 eine 0.
    let values: Vec<String> = values
        .into_iter()
        .map(|value| literal(value + 0.0))
        .collect();
    format!("[{}]", values.join(", "))
}

fn unit_name(unit: Option<Unit>) -> String {
    unit.map_or_else(
        || "undefined".to_owned(),
        |unit| format!("\"{}\"", unit.singular()),
    )
}

/// `toString` mit den Optionen der Eingabe und die Rundung, die `from` aus
/// dem Text zurückliest (Einheit und Schrittweite für `round`); `None`
/// für einen RangeError.
fn shown(
    first: i128,
    mode: RoundingMode,
    zone: Option<i16>,
    digits: Option<Option<u8>>,
    unit: Option<Unit>,
) -> Option<(String, Unit, i128)> {
    if unit == Some(Unit::Hour) {
        return None;
    }
    let precision = seconds_precision(unit, digits.flatten());
    let rounded = instant::round(first, precision.increment, precision.unit, mode);
    let offset = zone.map(|minutes| i64::from(minutes) * 60_000_000_000);
    let text = instant::to_iso_string(rounded, offset, precision.precision);
    // Ohne feste Stellen zeigt der Text alle Nanosekunden.
    let (step_unit, step) = match precision.precision {
        Precision::Auto => (Unit::Nanosecond, 1),
        _ => (precision.unit, precision.increment),
    };
    Some((text, step_unit, step))
}

/// GetDifferenceSettings für einen Zeitpunkt: die größte Einheit oder
/// `None` für einen RangeError.
fn difference_settings(rounding: &Rounding) -> Option<Unit> {
    let smallest = rounding.smallest;
    let largest = match rounding.largest {
        Some(Some(unit)) => unit,
        _ => Unit::Second.larger(smallest),
    };
    if largest > smallest {
        return None;
    }
    let maximum = smallest.maximum_increment()?;
    validate_rounding_increment(i128::from(rounding.increment), maximum, false).ok()?;
    Some(largest)
}

fn script(input: &Input) -> String {
    let rounding = rounding(input);
    let (make, first) = first(input);
    let offset = if input.kind == Kind::Text {
        TEXT_OFFSET
    } else {
        offset(&input.rest)
    };
    let second = first.unwrap_or(0) + offset;
    let fields = duration_fields(input);
    let duration = Duration::new([
        0.0,
        0.0,
        0.0,
        fields[0] as f64,
        fields[1] as f64,
        fields[2] as f64,
        fields[3] as f64,
        fields[4] as f64,
        fields[5] as f64,
        fields[6] as f64,
    ])
    .ok();
    let zone = input.zone.then(|| zone_minutes(input));
    let (digits, string_unit) = string_options(input);
    let mode = rounding.mode;
    let add = first
        .zip(duration)
        .and_then(|(first, duration)| instant::add_duration(first, &duration).ok());
    let shown = first.and_then(|first| shown(first, mode, zone, digits, string_unit));
    let round = first.and_then(|first| {
        let increment = i128::from(rounding.increment);
        let maximum = instant::maximum_round_increment(rounding.smallest);
        validate_rounding_increment(increment, maximum, true).ok()?;
        Some(instant::round(first, increment, rounding.smallest, mode))
    });
    let largest = difference_settings(&rounding);
    let difference = |since: bool| {
        let first = first?;
        let largest = largest?;
        if !instant::is_valid_epoch_nanoseconds(second) {
            return None;
        }
        let mode = if since { mode.negate() } else { mode };
        let result = instant::difference(
            first,
            second,
            i128::from(rounding.increment),
            rounding.smallest,
            mode,
            largest,
        )
        .ok()?;
        Some(array(
            if since { result.negated() } else { result }.fields(),
        ))
    };
    let largest_name = match rounding.largest {
        None => "undefined".to_owned(),
        Some(None) => "\"auto\"".to_owned(),
        Some(Some(unit)) => format!("\"{}\"", unit.singular()),
    };
    let digits_value = match digits {
        None => "undefined".to_owned(),
        Some(None) => "\"auto\"".to_owned(),
        Some(Some(digits)) => digits.to_string(),
    };
    let zone_value = zone.map_or_else(
        || "undefined".to_owned(),
        |minutes| string_literal(&mb_temporal::time_zone::format_offset_identifier(minutes)),
    );
    let (string, step) = match &shown {
        Some((text, unit, step)) => (
            string_literal(text),
            format!("[\"{}\", {step}]", unit.singular()),
        ),
        None => ("null".to_owned(), "null".to_owned()),
    };
    let text = first.map(|first| instant::to_iso_string(first, None, Precision::Auto));
    format!(
        "var MAKE = function () {{ return {make}; }};\nvar NS = {};\nvar NS2 = {second}n;\n\
         var VALID2 = {};\nvar TEXT = {};\nvar DUR = {};\nvar ADD = {};\nvar SU = \"{}\";\n\
         var MODE = \"{}\";\nvar LU = {largest_name};\nvar INC = {};\nvar ROUND = {};\n\
         var DIGITS = {digits_value};\nvar STRING_UNIT = {};\nvar ZONE = {zone_value};\n\
         var STRING = {string};\nvar STEP = {step};\nvar UNTIL = {};\nvar SINCE = {};\n\
         {PRELUDE}{CHECKS}",
        bigint(first),
        instant::is_valid_epoch_nanoseconds(second),
        optional(text.map(|text| string_literal(&text))),
        array(fields.map(|field| field as f64)),
        bigint(add),
        rounding.smallest.singular(),
        mode.name(),
        rounding.increment,
        bigint(round),
        unit_name(string_unit),
        optional(difference(false)),
        optional(difference(true)),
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

    /// Eine Eingabe aus Zahlen: Nanosekunden (oder Millisekunden in den
    /// unteren acht Bytes) mit ihrem Steuerbyte, der Abstand des zweiten
    /// Zeitpunkts mit seinem, die Dauer, der Abstand für `timeZone` und das
    /// Byte für `toString`.
    fn numbers(
        header: [u8; 3],
        value: i128,
        control: u8,
        offset: i64,
        duration: [i64; 7],
        zone: i16,
        string: u8,
    ) -> Vec<u8> {
        let mut data = header.to_vec();
        data.extend_from_slice(&value.to_le_bytes()[..10]);
        data.push(control);
        data.extend_from_slice(&offset.to_le_bytes());
        data.push(0);
        data.push(duration[0] as i8 as u8);
        data.extend_from_slice(&(duration[1] as i32).to_le_bytes());
        data.extend_from_slice(&(duration[2] as i16).to_le_bytes());
        data.extend_from_slice(&(duration[3] as i32).to_le_bytes());
        data.extend_from_slice(&(duration[4] as i16).to_le_bytes());
        data.extend_from_slice(&(duration[5] as i16).to_le_bytes());
        data.extend_from_slice(&(duration[6] as i32).to_le_bytes());
        data.extend_from_slice(&zone.to_le_bytes());
        data.push(string);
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
            numbers(
                [0, 0x00, 0x00],
                1_000_000_123_987_500,
                0,
                90_061_001_001_001,
                [0, 1, 2, 3, 4, 5, 6],
                60,
                0x03,
            ),
            numbers(
                [4, 0x83, 0x22],
                -1_000_000_123_987_500,
                0,
                -1,
                [0, -25, 0, 0, 0, 0, -1],
                -330,
                0x2A,
            ),
            numbers([4, 0x61, 0x13], 0, 0x10, -5, [0; 7], 1439, 0x10),
            numbers(
                [0, 0x50, 0x64],
                0,
                0x20,
                3_600_000_000_000,
                [1, 0, 0, 0, 0, 0, 1],
                -1439,
                0x60,
            ),
            numbers([0, 0x75, 0xF3], 0, 0x30, NS_PER_DAY as i64, [0; 7], 0, 0x50),
            numbers(
                [0, 0x84, 0x07],
                0,
                0x15,
                -NS_PER_DAY as i64,
                [0, 0, 0, 0, 0, 0, -999],
                15,
                0x09,
            ),
            numbers([2, 0x00, 0x00], 1_700_000_000_123, 0, 1, [0; 7], 0, 0x0B),
            numbers([10, 0x00, 0x00], -1_700_000_000_123, 0, 1, [0; 7], 0, 0x0B),
            numbers([2, 0x00, 0x00], 0, 0x10, 0, [0; 7], 0, 0x0B),
            numbers([3, 0x22, 0x31], -1, 0x20, 1_000_000, [0; 7], 0, 0x0B),
            numbers([11, 0x00, 0x00], 1_700_000_000_123, 0, 1, [0; 7], 0, 0x0B),
        ] {
            assert_eq!(outcome(&data), Outcome::Passed, "{data:?}");
        }
    }

    #[test]
    fn texts_reach_the_engine_and_its_checks() {
        for data in [
            text([1, 0x00, 0x00], "1970-01-01T00:00Z"),
            text(
                [5, 0x61, 0x22],
                "2016-12-31T23:59:60.5+01:00[Europe/Berlin]",
            ),
            text([1, 0x00, 0x00], "+275760-09-13T00:00Z"),
            text([1, 0x00, 0x00], "-271821-04-19T23:00-01:00"),
            text([1, 0x00, 0x00], "+275760-09-13T00:00:00.000000001Z"),
            text([1, 0x00, 0x00], "1970-01-01T00:00"),
            text(
                [1, 0x00, 0x00],
                "1976-11-18T15:23:30.1234567+01:30[u-ca=hebrew]",
            ),
        ] {
            assert_eq!(outcome(&data), Outcome::Passed, "{data:?}");
        }
    }

    #[test]
    fn the_scripts_carry_the_predictions() {
        let source = script(&input(&numbers([0, 0, 0], 0, 0x10, 0, [0; 7], 0, 0)));
        assert!(
            source.contains("var NS = 8639999999999991611392n;"),
            "{source}"
        );
        let source = script(&input(&numbers(
            [0, 0, 0],
            (1 << 23) + 1,
            0x10,
            0,
            [0; 7],
            0,
            0,
        )));
        assert!(source.contains("var NS = null;"), "{source}");
        let source = script(&input(&numbers([0, 0, 0], 1 << 23, 0x10, 0, [0; 7], 0, 0)));
        assert!(
            source.contains("var NS = 8640000000000000000000n;"),
            "{source}"
        );
        let source = script(&input(&text([1, 0, 0], "1970-01-01T01:00+01:00")));
        assert!(source.contains("var NS = 0n;"), "{source}");
        assert!(source.contains("var NS2 = 86400000000001n;"), "{source}");
        let source = script(&input(&numbers([10, 0, 0], 5, 0, 0, [0; 7], 0, 0)));
        assert!(source.contains("var NS = null;"), "{source}");
        let source = script(&input(&numbers([11, 0, 0], 5, 0, 0, [0; 7], 0, 0)));
        assert!(source.contains("var NS = 5000000n;"), "{source}");
    }
}
