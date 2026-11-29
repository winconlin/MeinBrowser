//! Tests für %Temporal% und Temporal.Duration (Schritt 16a), mit den
//! Hilfen aus [`super::using_tests`]. Jeder Fall läuft einmal normal und
//! einmal im Belastungsmodus.

use super::using_tests::check_with;

fn check(cases: &[(&str, &str)]) {
    check_with(cases, false, false);
    check_with(cases, false, true);
}

#[test]
fn the_namespace_and_the_constructor() {
    check(&[
        ("typeof Temporal", "object"),
        (
            "Object.prototype.toString.call(Temporal)",
            "[object Temporal]",
        ),
        ("Object.keys(Temporal).length", "0"),
        (
            "var d = Object.getOwnPropertyDescriptor(globalThis, 'Temporal'); \
             [d.writable, d.enumerable, d.configurable].join()",
            "true,false,true",
        ),
        (
            "Object.getPrototypeOf(Temporal) === Object.prototype",
            "true",
        ),
        (
            "Temporal.Duration.length + Temporal.Duration.name",
            "0Duration",
        ),
        (
            "Object.prototype.toString.call(new Temporal.Duration())",
            "[object Temporal.Duration]",
        ),
        (
            "try { Temporal.Duration(); } catch (e) { e.name }",
            "TypeError",
        ),
        (
            "new Temporal.Duration(1, 2, 3, 4, 5, 6, 7, 8, 9, 10).toString()",
            "P1Y2M3W4DT5H6M7.00800901S",
        ),
        (
            "new Temporal.Duration(-1, undefined, -0).toString()",
            "-P1Y",
        ),
        ("Object.is(new Temporal.Duration(-0).years, 0)", "true"),
        (
            "try { new Temporal.Duration(1.5); } catch (e) { e.name }",
            "RangeError",
        ),
        (
            "try { new Temporal.Duration(1, -1); } catch (e) { e.name }",
            "RangeError",
        ),
        (
            "try { new Temporal.Duration(Infinity); } catch (e) { e.name }",
            "RangeError",
        ),
        (
            "try { new Temporal.Duration(2 ** 32); } catch (e) { e.name }",
            "RangeError",
        ),
        (
            "try { Temporal.Duration.from({ days: 2 ** 99 }); } catch (e) { e.name }",
            "RangeError",
        ),
        (
            "try { new Temporal.Duration(0, 0, 0, -3.938453320844195e24, 0, 0, 0, 0, 0, \
             -1.0280192988231768e22); } catch (e) { e.name }",
            "RangeError",
        ),
        (
            "class D extends Temporal.Duration {}; var d = new D(1); \
             [d instanceof D, d.years, D.prototype.toString.call(d)].join()",
            "true,1,P1Y",
        ),
    ]);
}

#[test]
fn fields_sign_and_blank() {
    check(&[
        (
            "var d = new Temporal.Duration(0, 0, 0, -1, -2); [d.days, d.hours, d.sign, d.blank].join()",
            "-1,-2,-1,false",
        ),
        ("new Temporal.Duration().blank", "true"),
        (
            "try { Object.getOwnPropertyDescriptor(Temporal.Duration.prototype, 'years').get.call({}); } \
             catch (e) { e.name }",
            "TypeError",
        ),
        (
            "try { new Temporal.Duration() < 1; } catch (e) { e.name }",
            "TypeError",
        ),
        (
            "JSON.stringify({ d: Temporal.Duration.from('PT1.5H') })",
            "{\"d\":\"PT1H30M\"}",
        ),
        ("new Temporal.Duration(1).toLocaleString()", "P1Y"),
    ]);
}

#[test]
fn from_with_and_arithmetic() {
    check(&[
        (
            "Temporal.Duration.from('p1y2m3w4dt5h6m7.008009010s').milliseconds",
            "8",
        ),
        (
            "Temporal.Duration.from({ hours: 1, minutes: 30 }).toString()",
            "PT1H30M",
        ),
        (
            "try { Temporal.Duration.from({}); } catch (e) { e.name }",
            "TypeError",
        ),
        (
            "try { Temporal.Duration.from(5); } catch (e) { e.name }",
            "TypeError",
        ),
        (
            "try { Temporal.Duration.from('P'); } catch (e) { e.name }",
            "RangeError",
        ),
        (
            "var log = []; var p = new Proxy({ days: 1 }, { get(t, k) { log.push(k); return t[k]; } }); \
             Temporal.Duration.from(p); log.join()",
            "days,hours,microseconds,milliseconds,minutes,months,nanoseconds,seconds,weeks,years",
        ),
        (
            "new Temporal.Duration(1, 2).with({ months: 5 }).toString()",
            "P1Y5M",
        ),
        (
            "Temporal.Duration.from('PT1H').add('PT59M60S').toString()",
            "PT2H",
        ),
        (
            "Temporal.Duration.from('P1D').subtract({ hours: 36 }).toString()",
            "-PT12H",
        ),
        (
            "try { Temporal.Duration.from('P1Y').add('P1D'); } catch (e) { e.name }",
            "RangeError",
        ),
        (
            "new Temporal.Duration(0, 0, 0, 1).negated().abs().toString()",
            "P1D",
        ),
    ]);
}

#[test]
fn compare_round_and_total() {
    check(&[
        ("Temporal.Duration.compare('PT24H', 'P1D')", "0"),
        ("Temporal.Duration.compare({ hours: 25 }, 'P1D')", "1"),
        ("Temporal.Duration.compare('P1Y', 'P1Y')", "0"),
        (
            "try { Temporal.Duration.compare('P1Y', 'P1M'); } catch (e) { e.name }",
            "RangeError",
        ),
        (
            "try { Temporal.Duration.compare('P1D', 'P1D', { relativeTo: 1 }); } catch (e) { e.name }",
            "TypeError",
        ),
        (
            "try { Temporal.Duration.compare('P1D', 'P1D', { relativeTo: '2020-01-01' }); } \
             catch (e) { e.name }",
            "RangeError",
        ),
        (
            "Temporal.Duration.from('PT130M').round('hours').toString()",
            "PT2H",
        ),
        (
            "Temporal.Duration.from('PT130M').round({ largestUnit: 'hour' }).toString()",
            "PT2H10M",
        ),
        (
            "Temporal.Duration.from('PT1H30M').round({ smallestUnit: 'hour', roundingMode: 'halfEven' }).toString()",
            "PT2H",
        ),
        (
            "Temporal.Duration.from('PT36H').round({ smallestUnit: 'day', largestUnit: 'day' }).toString()",
            "P2D",
        ),
        (
            "Temporal.Duration.from('PT7M').round({ smallestUnit: 'minute', roundingIncrement: 5 }).toString()",
            "PT5M",
        ),
        (
            "try { Temporal.Duration.from('PT1H').round({}); } catch (e) { e.name }",
            "RangeError",
        ),
        (
            "try { Temporal.Duration.from('PT1H').round(); } catch (e) { e.name }",
            "TypeError",
        ),
        (
            "var log = []; var p = new Proxy({ smallestUnit: 'second' }, \
             { get(t, k) { log.push(k); return t[k]; } }); \
             Temporal.Duration.from('PT1S').round(p); log.join()",
            "largestUnit,relativeTo,roundingIncrement,roundingMode,smallestUnit",
        ),
        ("Temporal.Duration.from('P1DT12H').total('days')", "1.5"),
        (
            "Temporal.Duration.from('PT1S').total({ unit: 'millisecond' })",
            "1000",
        ),
        (
            "try { Temporal.Duration.from('PT1S').total({}); } catch (e) { e.name }",
            "RangeError",
        ),
        (
            "try { Temporal.Duration.from('P1W').total('day'); } catch (e) { e.name }",
            "RangeError",
        ),
    ]);
}

#[test]
fn strings_with_options() {
    check(&[
        (
            "Temporal.Duration.from('PT1.987654321S').toString({ fractionalSecondDigits: 3 })",
            "PT1.987S",
        ),
        (
            "Temporal.Duration.from('PT1.987654321S').toString({ smallestUnit: 'millisecond', roundingMode: 'ceil' })",
            "PT1.988S",
        ),
        (
            "Temporal.Duration.from('PT59.9S').toString({ fractionalSecondDigits: 0, roundingMode: 'halfExpand' })",
            "PT60S",
        ),
        (
            "Temporal.Duration.from('P1D').toString({ fractionalSecondDigits: 'auto' })",
            "P1D",
        ),
        (
            "try { Temporal.Duration.from('P1D').toString({ fractionalSecondDigits: 10 }); } catch (e) { e.name }",
            "RangeError",
        ),
        (
            "try { Temporal.Duration.from('P1D').toString({ smallestUnit: 'minute' }); } catch (e) { e.name }",
            "RangeError",
        ),
        (
            "try { Temporal.Duration.from('P1D').toString({ smallestUnit: 'day' }); } catch (e) { e.name }",
            "RangeError",
        ),
        (
            "try { Temporal.Duration.from('P1D').toString(1); } catch (e) { e.name }",
            "TypeError",
        ),
        (
            "new Temporal.Duration(0, 0, 0, 0, 0, 0, 0, 0, 0, 2 ** 80).toString()",
            "PT1208925819614629.174706176S",
        ),
    ]);
}
