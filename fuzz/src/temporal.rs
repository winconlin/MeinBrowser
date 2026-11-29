//! `Temporal.Duration` über JavaScript, verglichen mit der Rechnung in
//! `mb-temporal`.
//!
//! Das erste Byte wählt in Bit 0, ob die Dauer aus einem Text kommt
//! (`Temporal.Duration.from`) oder aus zehn Zahlen (der Konstruktor). Bei
//! Zahlen nimmt Bit 1 alle negativ, und Bit 2 nimmt die acht Bytes jeder
//! Zahl als Bits einer Gleitkommazahl, sonst als ganze Zahl in einer
//! Größenordnung, die das unterste Byte wählt. Das zweite Byte wählt
//! `smallestUnit` und `roundingMode`, das dritte `largestUnit` und
//! `roundingIncrement`, das vierte `fractionalSecondDigits`. Danach folgen
//! die zehn Zahlen zu je acht Bytes oder der Text in Latin-1.
//!
//! Rust sagt mit `mb_temporal` voraus, ob die Dauer gültig ist und welche
//! Felder sie hat (IsValidDuration und ParseTemporalDurationString), und
//! wie viele Nanosekunden sie dauert. Das Script prüft:
//!
//! - Konstruktor und `from` werfen genau für ungültige Dauern einen
//!   RangeError und haben sonst die vorhergesagten Felder.
//! - `sign` und `blank` passen zusammen, `negated` zweimal und `from` mit
//!   der Dauer ergeben dieselben Felder, `abs` die Beträge.
//! - `toString` hat die Form einer Dauer nach ISO 8601, `from` liest sie
//!   zurück, und derselbe Text entsteht wieder; `toJSON` und
//!   `toLocaleString` sind derselbe Text.
//! - Mit Jahren, Monaten oder Wochen werfen `add`, `total` und `compare`
//!   mit einer anderen Dauer einen RangeError (ohne `relativeTo`).
//! - Sonst ist `compare` mit dem zurückgelesenen Text 0, `subtract` mit
//!   sich selbst leer, `total('nanoseconds')` die vorhergesagte Zahl, und
//!   `round` mit `largestUnit` von Tagen bis Sekunden ändert die Länge
//!   nicht.
//! - `round` mit den Optionen der Eingabe rundet in die Richtung der
//!   Rundungsart, wenn alle Felder des Ergebnisses genau sind, und ändert
//!   ein zweites Mal nichts mehr.
//! - `toString` mit `fractionalSecondDigits` hat so viele Stellen und ist
//!   abgeschnitten nicht länger als die Dauer.
//!
//! Erlaubt sind ein bestandenes Script und das Ende einer Quote. Wie beim
//! Ziel `date` läuft jede achte Eingabe (nach der Summe ihrer Bytes)
//! außerdem im Belastungsmodus des Collectors, und beide Läufe müssen
//! dasselbe ergeben, außer wenn einer den Speicher erschöpft.

use std::rc::Rc;

use mb_js::agent::{Abrupt, Agent, Budget, Exception, Exhausted};
use mb_js::heap::Options;
use mb_js::script::ScriptError;
use mb_js::value::Kind;
use mb_temporal::Duration;
use mb_temporal::parse::parse_duration;

const SCRIPT_STEPS: u64 = 50_000;
const HEAP_BYTES: usize = 4 << 20;
/// Jede so vielte Eingabe läuft auch im Belastungsmodus.
const STRESS_EVERY: u32 = 8;
/// Steuerbyte, zwei Bytes für Optionen und eines für die Stellen.
const HEADER: usize = 4;
/// Die Schrittweiten, aus denen das dritte Byte wählt.
const INCREMENTS: [u32; 16] = [1, 2, 3, 4, 5, 6, 10, 12, 15, 20, 30, 100, 1000, 7, 24, 60];
const UNITS: [&str; 10] = [
    "year",
    "month",
    "week",
    "day",
    "hour",
    "minute",
    "second",
    "millisecond",
    "microsecond",
    "nanosecond",
];
const MODES: [&str; 9] = [
    "ceil",
    "floor",
    "expand",
    "trunc",
    "halfCeil",
    "halfFloor",
    "halfExpand",
    "halfTrunc",
    "halfEven",
];

const CHECKS: &str = r#"
function fail(what) { throw "Fehler: " + what; }
var NAMES = ["years", "months", "weeks", "days", "hours", "minutes", "seconds",
  "milliseconds", "microseconds", "nanoseconds"];
var FORM = /^-?P(\d+Y)?(\d+M)?(\d+W)?(\d+D)?(T(\d+H)?(\d+M)?(\d+(\.\d{1,9})?S)?)?$/;
function fields(d) { return NAMES.map(function (name) { return d[name]; }); }
function same(a, b, what) {
  for (var i = 0; i < 10; i++) if (!Object.is(a[i], b[i])) fail(what + ": " + NAMES[i] + " " + a[i] + " statt " + b[i]);
}
function range(f, what) {
  try { f(); } catch (e) { if (e instanceof RangeError) return; throw e; }
  fail(what + " ohne RangeError");
}
function exact(d) { return fields(d).every(Number.isSafeInteger); }
function form(text) {
  if (!FORM.test(text) || text.slice(-1) === "P" || text.slice(-1) === "T") fail("Form: " + text);
}
function main() {
  var d;
  try {
    d = TEXT ? Temporal.Duration.from(S) : new Temporal.Duration(N[0], N[1], N[2], N[3], N[4], N[5], N[6], N[7], N[8], N[9]);
  } catch (e) {
    if (!(e instanceof RangeError)) throw e;
    if (F !== null) fail("RangeError für eine gültige Dauer");
    return true;
  }
  if (F === null) fail("ungültige Dauer angenommen: " + d);
  same(fields(d), F, "Felder");
  var f = fields(d), s = d.sign;
  if (d.blank !== (s === 0)) fail("blank");
  same(fields(d.negated().negated()), f, "negated");
  if (d.negated().sign !== -s || d.abs().sign !== Math.abs(s)) fail("sign");
  same(fields(d.abs()), f.map(Math.abs), "abs");
  same(fields(Temporal.Duration.from(d)), f, "from mit Dauer");
  same(fields(d.with({ years: d.years })), f, "with");
  var text = d.toString();
  form(text);
  var back = Temporal.Duration.from(text);
  if (back.toString() !== text) fail("toString zurück: " + text);
  if (d.toJSON() !== text || d.toLocaleString() !== text) fail("toJSON");
  if (Temporal.Duration.compare(d, d) !== 0) fail("compare mit sich");
  if (d.years !== 0 || d.months !== 0 || d.weeks !== 0) {
    range(function () { d.add(d); }, "add mit Kalender");
    range(function () { d.total("nanoseconds"); }, "total mit Kalender");
    range(function () { Temporal.Duration.compare(d, d.negated()); }, "compare mit Kalender");
    return true;
  }
  if (Temporal.Duration.compare(back, d) !== 0) fail("compare mit Text");
  if (!d.subtract(d).blank) fail("subtract");
  if (Temporal.Duration.compare(d, d.negated()) !== s) fail("compare negiert");
  if (!Object.is(d.total("nanoseconds"), NS)) fail("total: " + d.total("nanoseconds") + " statt " + NS);
  ["day", "hour", "minute", "second"].forEach(function (unit) {
    var b = d.round({ largestUnit: unit });
    if (Temporal.Duration.compare(b, d) !== 0) fail("round bis " + unit + ": " + b);
  });
  var options = { smallestUnit: SU, roundingMode: MODE, roundingIncrement: INC };
  if (LU !== undefined) options.largestUnit = LU;
  var r = null;
  try { r = d.round(options); } catch (e) { if (!(e instanceof RangeError)) throw e; }
  if (r !== null && exact(r)) {
    var c = Temporal.Duration.compare(r, d), a = Temporal.Duration.compare(r.abs(), d.abs());
    if ((MODE === "floor" && c > 0) || (MODE === "ceil" && c < 0) ||
        (MODE === "trunc" && a > 0) || (MODE === "expand" && a < 0)) fail("Richtung von " + MODE + ": " + r);
    same(fields(r.round(options)), fields(r), "round zweimal");
  }
  var t = d.toString({ fractionalSecondDigits: DIGITS });
  form(t);
  var digits = /(?:\.(\d+))?S$/.exec(t);
  if (DIGITS !== "auto" && (digits === null || (digits[1] || "").length !== DIGITS)) fail("Stellen: " + t);
  if (Temporal.Duration.compare(Temporal.Duration.from(t).abs(), d.abs()) > 0) fail("abgeschnitten länger: " + t);
  return true;
}
main();
"#;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    Passed,
    Exhausted(Exhausted),
    OutOfMemory,
}

/// Was eine Eingabe festlegt.
struct Input {
    /// Der Text für `from` oder `None` für die zehn Zahlen.
    text: Option<String>,
    numbers: [f64; 10],
    smallest: &'static str,
    mode: &'static str,
    /// `None` ohne `largestUnit`.
    largest: Option<&'static str>,
    increment: u32,
    /// `None` für `"auto"`.
    digits: Option<u8>,
}

pub fn temporal(data: &[u8]) {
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
    let mut header = [0u8; HEADER];
    let length = data.len().min(HEADER);
    header[..length].copy_from_slice(&data[..length]);
    let rest = &data[length..];
    let [control, rounding, largest, digits] = header;
    let text = (control & 1 != 0).then(|| rest.iter().map(|&byte| char::from(byte)).collect());
    let mut numbers = [0.0; 10];
    for (index, number) in numbers.iter_mut().enumerate() {
        let mut bytes = [0u8; 8];
        if let Some(chunk) = rest.get(index * 8..) {
            let take = chunk.len().min(8);
            bytes[..take].copy_from_slice(&chunk[..take]);
        }
        *number = field(bytes, control & 4 != 0);
        if control & 2 != 0 {
            *number = -*number;
        }
    }
    let lowest = largest & 0x0F;
    Input {
        text,
        numbers,
        smallest: UNITS[usize::from(rounding & 0x0F) % UNITS.len()],
        mode: MODES[usize::from(rounding >> 4) % MODES.len()],
        largest: match lowest {
            0 => None,
            1 => Some("auto"),
            unit => Some(UNITS[usize::from(unit - 2) % UNITS.len()]),
        },
        increment: INCREMENTS[usize::from(largest >> 4)],
        digits: (digits % 11 < 10).then_some(digits % 11),
    }
}

/// Die Bits einer Gleitkommazahl oder eine ganze Zahl, deren Größe das
/// unterste Byte wählt: kleine Zahlen oft, große bis über die Grenzen von
/// IsValidDuration hinaus.
fn field(bytes: [u8; 8], raw: bool) -> f64 {
    let value = u64::from_le_bytes(bytes);
    if raw {
        return f64::from_bits(value);
    }
    let shift = u32::from(bytes[0] & 0x3F);
    ((value >> 8) >> shift.min(55)) as f64
}

/// Eine Zahl als Literal, das JavaScript zum selben Wert liest.
pub(crate) fn literal(value: f64) -> String {
    if value.is_nan() {
        "NaN".to_owned()
    } else if value.is_infinite() {
        if value > 0.0 { "Infinity" } else { "-Infinity" }.to_owned()
    } else {
        // Rust schreibt die kürzeste Ziffernfolge, die zum Wert zurückführt,
        // auch für -0.
        format!("{value}")
    }
}

/// Was `mb_temporal` über die Dauer der Eingabe sagt: ihre Felder oder
/// `None` für einen RangeError.
fn expected(input: &Input) -> Option<Duration> {
    match &input.text {
        Some(text) => {
            let units: Vec<u16> = text.encode_utf16().collect();
            parse_duration(&units).ok()
        }
        None => Duration::new(input.numbers).ok(),
    }
}

fn script(input: &Input) -> String {
    let expected = expected(input);
    let fields = match expected {
        Some(duration) => {
            let fields: Vec<String> = duration.fields().iter().map(|&f| literal(f)).collect();
            format!("[{}]", fields.join(", "))
        }
        None => "null".to_owned(),
    };
    let nanoseconds = expected.map_or(0.0, |duration| duration.time_with_days() as f64);
    let numbers: Vec<String> = input.numbers.iter().map(|&n| literal(n)).collect();
    let mut text = String::from("\"");
    for character in input.text.as_deref().unwrap_or("").chars() {
        if character.is_ascii_alphanumeric() || " :+-.,".contains(character) {
            text.push(character);
        } else {
            text.push_str(&format!("\\u{:04x}", u32::from(character)));
        }
    }
    text.push('"');
    let quoted = |value: &str| format!("\"{value}\"");
    format!(
        "var TEXT = {};\nvar S = {text};\nvar N = [{}];\nvar F = {fields};\nvar NS = {};\n\
         var SU = {};\nvar MODE = {};\nvar LU = {};\nvar INC = {};\nvar DIGITS = {};\n{CHECKS}",
        input.text.is_some(),
        numbers.join(", "),
        literal(nanoseconds),
        quoted(input.smallest),
        quoted(input.mode),
        input.largest.map_or("undefined".to_owned(), quoted),
        input.increment,
        input
            .digits
            .map_or_else(|| quoted("auto"), |digits| digits.to_string()),
    )
}

pub(crate) fn run(source: &str, stress: bool) -> Outcome {
    let source: Vec<u16> = source.encode_utf16().collect();
    let mut agent = Agent::with_options(Options {
        limit: HEAP_BYTES,
        stress,
        verify: true,
    })
    .expect("Agent für Temporal");
    let realm = agent.create_realm().expect("Realm für Temporal");
    let budget = Rc::new(Budget::new(SCRIPT_STEPS));
    let outcome = agent.scope(|agent, scope| {
        let result = agent.evaluate_script_within(scope, realm, &source, Rc::clone(&budget));
        let outcome = match result {
            Ok(value) => match agent.heap().get(value).kind() {
                Kind::Boolean(true) => Outcome::Passed,
                kind => panic!("unerwartetes Ergebnis: {kind:?}"),
            },
            Err(ScriptError::Abrupt(Abrupt::Exhausted(reason))) => {
                assert_eq!(budget.exhausted(), Some(reason), "Quote des Hosts");
                Outcome::Exhausted(reason)
            }
            Err(ScriptError::Abrupt(Abrupt::OutOfMemory)) => Outcome::OutOfMemory,
            Err(ScriptError::Abrupt(Abrupt::Throw)) => match agent.take_exception(scope) {
                Some(Exception::Value(value)) => match agent.heap().get(value).kind() {
                    Kind::String(string) => panic!(
                        "{}",
                        String::from_utf16_lossy(&agent.heap().string_units(string))
                    ),
                    kind => panic!("geworfen: {kind:?}"),
                },
                Some(Exception::Error(kind)) => panic!("Fehler der Engine: {kind:?}"),
                None => panic!("geworfen ohne Ausnahme"),
            },
            Err(error) => panic!("das Script selbst ist gültig: {error:?}"),
        };
        assert!(agent.take_exception(scope).is_none(), "keine alte Ausnahme");
        outcome
    });
    agent.heap_mut().collect();
    agent.heap().verify().expect("gültiger Heap");
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outcome(data: &[u8]) -> Outcome {
        let input = input(data);
        let source = script(&input);
        let normal = run(&source, false);
        assert_eq!(run(&source, true), normal);
        normal
    }

    fn text(options: [u8; 3], text: &str) -> Vec<u8> {
        let mut data = vec![1, options[0], options[1], options[2]];
        data.extend_from_slice(text.as_bytes());
        data
    }

    fn numbers(control: u8, options: [u8; 3], fields: [u64; 10]) -> Vec<u8> {
        let mut data = vec![control, options[0], options[1], options[2]];
        for field in fields {
            data.extend_from_slice(&field.to_le_bytes());
        }
        data
    }

    #[test]
    fn texts_reach_the_engine_and_its_checks() {
        assert_eq!(outcome(&[]), Outcome::Passed);
        for (options, value) in [
            ([0x66, 0x00, 10], "P1Y2M3W4DT5H6M7.008009010S"),
            ([0x16, 0x12, 3], "-PT36H"),
            ([0x63, 0x45, 0], "pt1,5h"),
            ([0x84, 0x52, 9], "PT46H66M71.50040904S"),
            ([0x39, 0x03, 4], "P1D"),
            ([0x07, 0xC9, 2], "PT9007199254740991.999999999S"),
            ([0x00, 0x00, 0], "P"),
            ([0x00, 0x00, 0], "PT9007199254740992S"),
            ([0x00, 0x00, 0], "\u{00e9}"),
        ] {
            assert_eq!(outcome(&text(options, value)), Outcome::Passed, "{value}");
        }
    }

    #[test]
    fn numbers_reach_the_engine_and_its_checks() {
        // Das unterste Byte jedes Felds wählt die Verschiebung; mit 0 bleibt
        // der Rest, wie er ist.
        let small = |value: u64| value << 8;
        for (control, options, fields) in [
            (
                0,
                [0x66, 0x00, 10],
                [0, 0, 0, small(1), small(25), 0, 0, 0, 0, small(1)],
            ),
            (
                2,
                [0x13, 0x22, 3],
                [
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    small(59),
                    small(999),
                    small(999),
                    small(999),
                ],
            ),
            (
                0,
                [0x80, 0x07, 0],
                [small(1), 0, small(3), 0, 0, 0, 0, 0, 0, 0],
            ),
            (0, [0x09, 0x0B, 9], [0, 0, 0, 0, 0, 0, 0, 0, 0, !0xFF]),
            (
                2,
                [0x48, 0x31, 1],
                [0, 0, 0, 0, 0, 0, 0, small(1 << 53), 0, 0],
            ),
            (0, [0x00, 0x00, 0], [small(1), 0, 0, 0, 0, 0, 0, 0, 0, 0]),
        ] {
            let data = numbers(control, options, fields);
            assert_eq!(outcome(&data), Outcome::Passed, "{fields:?}");
        }
        for bits in [f64::NAN, 0.5, -0.0, 1e300, f64::INFINITY].map(f64::to_bits) {
            let data = numbers(4, [0, 0, 0], [0, 0, 0, 0, 0, 0, 0, 0, 0, bits]);
            assert_eq!(outcome(&data), Outcome::Passed, "{bits:x}");
        }
        let source = script(&input(&numbers(4, [0, 0, 0], [0; 10])));
        assert!(
            source.contains("var F = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0];"),
            "{source}"
        );
    }
}
