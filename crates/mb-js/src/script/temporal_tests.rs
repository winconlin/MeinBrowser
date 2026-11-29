//! Tests für %Temporal%, Temporal.Duration, Temporal.PlainTime und
//! Temporal.PlainDate (Schritte 16a und 16b), mit den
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
            "try { Temporal.Duration.compare('P1D', 'P1D', { relativeTo: '2020-01-01T00:00Z' }); } \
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

#[test]
fn plain_time() {
    check(&[
        (
            "new Temporal.PlainTime(1, 2, 3, 4, 5, 6).toString()",
            "01:02:03.004005006",
        ),
        ("new Temporal.PlainTime().toString()", "00:00:00"),
        (
            "try { new Temporal.PlainTime(24); } catch (e) { e.name }",
            "RangeError",
        ),
        ("Temporal.PlainTime.from('T12:34').minute", "34"),
        (
            "Temporal.PlainTime.from('2020-01-01T12:34:56.5').toString()",
            "12:34:56.5",
        ),
        (
            "try { Temporal.PlainTime.from('1214'); } catch (e) { e.name }",
            "RangeError",
        ),
        ("Temporal.PlainTime.from('1232').toString()", "12:32:00"),
        (
            "Temporal.PlainTime.from({ hour: 25, minute: 70 }).toString()",
            "23:59:00",
        ),
        (
            "try { Temporal.PlainTime.from({ hour: 25 }, { overflow: 'reject' }); } catch (e) { e.name }",
            "RangeError",
        ),
        (
            "Temporal.PlainTime.from('23:30').add({ hours: 1, minutes: 45 }).toString()",
            "01:15:00",
        ),
        (
            "Temporal.PlainTime.from('01:00').subtract('PT90M').toString()",
            "23:30:00",
        ),
        (
            "Temporal.PlainTime.from('10:00').with({ minute: 5 }).toString()",
            "10:05:00",
        ),
        (
            "Temporal.PlainTime.from('10:00').until('12:30:15').toString()",
            "PT2H30M15S",
        ),
        (
            "Temporal.PlainTime.from('10:00').since('12:30:15', { largestUnit: 'minute' }).toString()",
            "-PT150M15S",
        ),
        (
            "Temporal.PlainTime.from('10:00').until('12:30:15', { smallestUnit: 'hour', roundingMode: 'halfExpand' }).toString()",
            "PT3H",
        ),
        (
            "Temporal.PlainTime.from('12:34:56.789').round({ smallestUnit: 'second' }).toString()",
            "12:34:57",
        ),
        (
            "Temporal.PlainTime.from('12:34:56').round({ smallestUnit: 'minute', roundingIncrement: 15 }).toString()",
            "12:30:00",
        ),
        (
            "try { Temporal.PlainTime.from('12:00').round({ smallestUnit: 'minute', roundingIncrement: 7 }); } catch (e) { e.name }",
            "RangeError",
        ),
        (
            "Temporal.PlainTime.from('12:34:56.789').toString({ smallestUnit: 'minute' })",
            "12:34",
        ),
        (
            "Temporal.PlainTime.from('12:34:56.789').toString({ fractionalSecondDigits: 2, roundingMode: 'ceil' })",
            "12:34:56.79",
        ),
        (
            "Temporal.PlainTime.compare('10:00', '09:59:59.999999999')",
            "1",
        ),
        (
            "Temporal.PlainTime.from('10:00').equals({ hour: 10 })",
            "true",
        ),
        (
            "Object.prototype.toString.call(new Temporal.PlainTime())",
            "[object Temporal.PlainTime]",
        ),
    ]);
}

#[test]
fn plain_date() {
    check(&[
        (
            "new Temporal.PlainDate(2020, 2, 29).toString()",
            "2020-02-29",
        ),
        (
            "try { new Temporal.PlainDate(2021, 2, 29); } catch (e) { e.name }",
            "RangeError",
        ),
        (
            "try { new Temporal.PlainDate(2021, 2, 1, 'gregory'); } catch (e) { e.name }",
            "RangeError",
        ),
        (
            "new Temporal.PlainDate(2021, 2, 1, 'ISO8601').calendarId",
            "iso8601",
        ),
        (
            "new Temporal.PlainDate(-1, 1, 1).toString()",
            "-000001-01-01",
        ),
        (
            "var d = Temporal.PlainDate.from('2021-01-01'); \
             [d.dayOfWeek, d.dayOfYear, d.weekOfYear, d.yearOfWeek, d.daysInMonth, \
              d.daysInYear, d.monthCode, d.inLeapYear, d.era].join()",
            "5,1,53,2020,31,365,M01,false,",
        ),
        (
            "Temporal.PlainDate.from({ year: 2021, month: 2, day: 31 }).toString()",
            "2021-02-28",
        ),
        (
            "try { Temporal.PlainDate.from({ year: 2021, month: 2, day: 31 }, { overflow: 'reject' }); } \
             catch (e) { e.name }",
            "RangeError",
        ),
        (
            "Temporal.PlainDate.from({ year: 2021, monthCode: 'M03', day: 1 }).month",
            "3",
        ),
        (
            "try { Temporal.PlainDate.from({ year: 2021, day: 1 }); } catch (e) { e.name }",
            "TypeError",
        ),
        (
            "Temporal.PlainDate.from('2020-01-31').add({ months: 1 }).toString()",
            "2020-02-29",
        ),
        (
            "Temporal.PlainDate.from('2020-01-31').subtract({ hours: 48 }).toString()",
            "2020-01-29",
        ),
        (
            "Temporal.PlainDate.from('2020-01-31').with({ month: 4 }).toString()",
            "2020-04-30",
        ),
        (
            "Temporal.PlainDate.from('2020-01-31').until('2021-03-01', { largestUnit: 'year' }).toString()",
            "P1Y1M1D",
        ),
        (
            "Temporal.PlainDate.from('2020-01-31').since('2020-03-01').toString()",
            "-P30D",
        ),
        (
            "Temporal.PlainDate.from('2020-01-01').until('2020-02-16', { smallestUnit: 'month', roundingMode: 'halfExpand' }).toString()",
            "P2M",
        ),
        (
            "Temporal.PlainDate.from('2020-01-01').until('2020-03-15', { largestUnit: 'week' }).toString()",
            "P10W4D",
        ),
        (
            "Temporal.PlainDate.from('2012-01-01').until('2012-02-01', \
             { smallestUnit: 'weeks', largestUnit: 'months', roundingMode: 'ceil' }).toString()",
            "P1M",
        ),
        (
            "Temporal.PlainDate.from('2012-01-01').until('2011-01-01', \
             { smallestUnit: 'months', largestUnit: 'years', roundingMode: 'expand' }).toString()",
            "-P1Y",
        ),
        (
            "Temporal.PlainDate.from('2020-01-01').toString({ calendarName: 'always' })",
            "2020-01-01[u-ca=iso8601]",
        ),
        (
            "Temporal.PlainDate.compare('2020-01-01', '2019-12-31')",
            "1",
        ),
        (
            "Temporal.PlainDate.from('2020-01-01[u-ca=iso8601]').equals('2020-01-01')",
            "true",
        ),
        (
            "try { Temporal.PlainDate.from('2020-01-01[!u-ca=iso8601][!foo=bar]'); } catch (e) { e.name }",
            "RangeError",
        ),
        (
            "try { new Temporal.PlainDate(275760, 9, 14); } catch (e) { e.name }",
            "RangeError",
        ),
        (
            "Object.prototype.toString.call(Temporal.PlainDate.from('2020-01-01'))",
            "[object Temporal.PlainDate]",
        ),
    ]);
}

#[test]
fn durations_relative_to_a_date() {
    check(&[
        (
            "Temporal.Duration.from({ months: 1 }).total({ unit: 'day', relativeTo: '2020-02-01' })",
            "29",
        ),
        (
            "Temporal.Duration.from({ days: 45 }).round({ largestUnit: 'month', relativeTo: '2020-01-01' }).toString()",
            "P1M14D",
        ),
        (
            "Temporal.Duration.compare({ months: 1 }, { days: 30 }, { relativeTo: { year: 2020, month: 4, day: 1 } })",
            "0",
        ),
        (
            "Temporal.Duration.compare({ months: 1 }, { days: 30 }, { relativeTo: Temporal.PlainDate.from('2020-02-01') })",
            "-1",
        ),
        (
            "try { Temporal.Duration.compare({ months: 1 }, { days: 30 }, { relativeTo: '2020-02-01[UTC]' }); } \
             catch (e) { e.name }",
            "RangeError",
        ),
        (
            "try { Temporal.Duration.from('P1D').total({ unit: 'day', relativeTo: { year: 2020, month: 1 } }); } \
             catch (e) { e.name }",
            "TypeError",
        ),
        (
            "Temporal.Duration.from('P1Y').total({ unit: 'month', relativeTo: '2020-01-01' })",
            "12",
        ),
    ]);
}
