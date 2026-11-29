//! Tests für %Temporal%, Temporal.Duration, Temporal.PlainTime,
//! Temporal.PlainDate (Schritte 16a und 16b), Temporal.PlainDateTime,
//! Temporal.PlainYearMonth und Temporal.PlainMonthDay (Schritt 16c), mit den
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

#[test]
fn plain_date_time() {
    check(&[
        (
            "Temporal.PlainDateTime.length + Temporal.PlainDateTime.name",
            "3PlainDateTime",
        ),
        (
            "new Temporal.PlainDateTime(1976, 11, 18, 15, 23, 30, 123, 456, 789).toString()",
            "1976-11-18T15:23:30.123456789",
        ),
        (
            "new Temporal.PlainDateTime(2020, 2, 29).toString()",
            "2020-02-29T00:00:00",
        ),
        (
            "try { new Temporal.PlainDateTime(2020, 1, 1, 24); } catch (e) { e.name }",
            "RangeError",
        ),
        (
            "try { Temporal.PlainDateTime(2020, 1, 1); } catch (e) { e.name }",
            "TypeError",
        ),
        (
            "try { new Temporal.PlainDateTime(-271821, 4, 19); } catch (e) { e.name }",
            "RangeError",
        ),
        (
            "new Temporal.PlainDateTime(-271821, 4, 19, 0, 0, 0, 0, 0, 1).toString()",
            "-271821-04-19T00:00:00.000000001",
        ),
        (
            "var d = Temporal.PlainDateTime.from('2021-01-01T12:34:56.5'); \
             [d.year, d.monthCode, d.day, d.hour, d.minute, d.second, d.millisecond, \
              d.dayOfWeek, d.weekOfYear, d.yearOfWeek, d.calendarId, d.era].join()",
            "2021,M01,1,12,34,56,500,5,53,2020,iso8601,",
        ),
        (
            "Temporal.PlainDateTime.from({ year: 2021, month: 2, day: 31, hour: 25 }).toString()",
            "2021-02-28T23:00:00",
        ),
        (
            "try { Temporal.PlainDateTime.from({ year: 2021, month: 2, day: 28, hour: 25 }, \
             { overflow: 'reject' }); } catch (e) { e.name }",
            "RangeError",
        ),
        (
            "Temporal.PlainDateTime.from(Temporal.PlainDate.from('2020-05-17')).toString()",
            "2020-05-17T00:00:00",
        ),
        (
            "try { Temporal.PlainDateTime.from('2020-05-17T12:00Z'); } catch (e) { e.name }",
            "RangeError",
        ),
        (
            "var d = Temporal.PlainDateTime.from('2020-01-31T23:30'); \
             [d.add({ months: 1, hours: 2 }), d.subtract({ days: 1, minutes: 31 })].join()",
            "2020-03-01T01:30:00,2020-01-30T22:59:00",
        ),
        (
            "try { Temporal.PlainDateTime.from('2020-01-31T23:30').add({ months: 1, hours: 2 }, \
             { overflow: 'reject' }); } catch (e) { e.name }",
            "RangeError",
        ),
        (
            "var d = Temporal.PlainDateTime.from('2020-01-31T23:30'); \
             [d.with({ month: 2, minute: 0 }), d.withPlainTime('08:15'), d.withPlainTime()].join()",
            "2020-02-29T23:00:00,2020-01-31T08:15:00,2020-01-31T00:00:00",
        ),
        (
            "try { Temporal.PlainDateTime.from('2020-01-31').with({ calendar: 'iso8601' }); } \
             catch (e) { e.name }",
            "TypeError",
        ),
        (
            "var a = Temporal.PlainDateTime.from('2019-01-08T08:22:36.123456789'); \
             var b = Temporal.PlainDateTime.from('2021-09-07T12:39:40.987654321'); \
             [a.until(b), a.until(b, { largestUnit: 'years' }), b.since(a, { smallestUnit: 'hours' }), \
              a.since(b, { largestUnit: 'months', smallestUnit: 'days', roundingMode: 'halfExpand' })].join()",
            "P973DT4H17M4.864197532S,P2Y7M30DT4H17M4.864197532S,P973DT4H,-P31M30D",
        ),
        (
            "try { Temporal.PlainDateTime.from('2020-01-01').until('2020-01-02', \
             { largestUnit: 'hours', smallestUnit: 'days' }); } catch (e) { e.name }",
            "RangeError",
        ),
        (
            "var d = Temporal.PlainDateTime.from('1999-12-31T23:59:59.999'); \
             [d.round('second'), d.round({ smallestUnit: 'day', roundingMode: 'floor' }), \
              d.round({ smallestUnit: 'minute', roundingIncrement: 30 })].join()",
            "2000-01-01T00:00:00,1999-12-31T00:00:00,2000-01-01T00:00:00",
        ),
        (
            "try { Temporal.PlainDateTime.from('2000-01-01').round({ smallestUnit: 'day', \
             roundingIncrement: 2 }); } catch (e) { e.name }",
            "RangeError",
        ),
        (
            "try { new Temporal.PlainDateTime(275760, 9, 13, 12).round('day'); } catch (e) { e.name }",
            "RangeError",
        ),
        (
            "var d = Temporal.PlainDateTime.from('1976-11-18T15:23:30.123456789'); \
             [d.toString({ smallestUnit: 'minute' }), d.toString({ fractionalSecondDigits: 2 }), \
              d.toString({ calendarName: 'critical', roundingMode: 'ceil', smallestUnit: 'second' }), \
              d.toJSON(), d.toLocaleString()].join()",
            "1976-11-18T15:23,1976-11-18T15:23:30.12,1976-11-18T15:23:31[!u-ca=iso8601],\
             1976-11-18T15:23:30.123456789,1976-11-18T15:23:30.123456789",
        ),
        (
            "try { Temporal.PlainDateTime.from('2000-01-01').toString({ smallestUnit: 'hour' }); } \
             catch (e) { e.name }",
            "RangeError",
        ),
        (
            "var d = Temporal.PlainDateTime.from('2020-05-17T12:00'); \
             [Temporal.PlainDateTime.compare(d, '2020-05-17T11:59:59.999999999'), \
              Temporal.PlainDateTime.compare('2020-05-17', d), d.equals('2020-05-17T12:00:00'), \
              d.toPlainDate(), d.toPlainTime(), d.withCalendar('iso8601').equals(d)].join()",
            "1,-1,true,2020-05-17,12:00:00,true",
        ),
        (
            "try { Temporal.PlainDateTime.from('2020-01-01') < 1; } catch (e) { e.name }",
            "TypeError",
        ),
        (
            "class D extends Temporal.PlainDateTime {}; var d = new D(2000, 1, 1); \
             [d instanceof D, d.add({ days: 1 }) instanceof D].join()",
            "true,false",
        ),
    ]);
}

#[test]
fn plain_year_month_and_month_day() {
    check(&[
        (
            "[Temporal.PlainYearMonth.length, Temporal.PlainMonthDay.length, \
              typeof Temporal.PlainMonthDay.compare].join()",
            "2,2,undefined",
        ),
        (
            "var y = new Temporal.PlainYearMonth(2019, 11); \
             [y, y.toString({ calendarName: 'always' }), y.daysInMonth, y.daysInYear, \
              y.monthsInYear, y.inLeapYear, y.monthCode].join()",
            "2019-11,2019-11-01[u-ca=iso8601],30,365,12,false,M11",
        ),
        (
            "new Temporal.PlainYearMonth(2019, 11, 'iso8601', 30).toString({ calendarName: 'always' })",
            "2019-11-30[u-ca=iso8601]",
        ),
        (
            "Temporal.PlainYearMonth.from('2019-11-30').toString({ calendarName: 'always' })",
            "2019-11-01[u-ca=iso8601]",
        ),
        (
            "Temporal.PlainYearMonth.from({ year: 2019, month: 13 }).toString()",
            "2019-12",
        ),
        (
            "try { Temporal.PlainYearMonth.from({ year: 2019, month: 13 }, { overflow: 'reject' }); } \
             catch (e) { e.name }",
            "RangeError",
        ),
        (
            "try { Temporal.PlainYearMonth.from({ month: 1 }); } catch (e) { e.name }",
            "TypeError",
        ),
        (
            "[new Temporal.PlainYearMonth(-271821, 4), new Temporal.PlainYearMonth(275760, 9)].join()",
            "-271821-04,+275760-09",
        ),
        (
            "try { new Temporal.PlainYearMonth(-271821, 3); } catch (e) { e.name }",
            "RangeError",
        ),
        (
            "var y = Temporal.PlainYearMonth.from('2019-11'); \
             [y.add({ years: 1, months: 3 }), y.subtract({ months: 11 }), y.with({ month: 2 }), \
              y.until('2021-02'), y.until('2021-02', { largestUnit: 'months' }), \
              y.since('2021-02', { smallestUnit: 'years', roundingMode: 'floor' })].join()",
            "2021-02,2018-12,2019-02,P1Y3M,P15M,-P2Y",
        ),
        (
            "try { Temporal.PlainYearMonth.from('2019-11').add({ days: 1 }); } catch (e) { e.name }",
            "RangeError",
        ),
        (
            "try { Temporal.PlainYearMonth.from('2019-11').until('2020-01', { largestUnit: 'weeks' }); } \
             catch (e) { e.name }",
            "RangeError",
        ),
        (
            "try { new Temporal.PlainYearMonth(-271821, 4).add({ months: 1 }); } catch (e) { e.name }",
            "RangeError",
        ),
        (
            "var y = Temporal.PlainYearMonth.from('2020-02'); \
             [y.toPlainDate({ day: 31 }), Temporal.PlainYearMonth.compare(y, '2020-03'), \
              y.equals({ year: 2020, month: 2 })].join()",
            "2020-02-29,-1,true",
        ),
        (
            "try { Temporal.PlainYearMonth.from('2020-02').toPlainDate('2020-02-01'); } catch (e) { e.name }",
            "TypeError",
        ),
        (
            "var m = Temporal.PlainMonthDay.from({ month: 2, day: 29 }); \
             [m, m.toString({ calendarName: 'always' }), m.monthCode, m.day, \
              m.toPlainDate({ year: 2021 }), m.toPlainDate({ year: 2024 })].join()",
            "02-29,1972-02-29[u-ca=iso8601],M02,29,2021-02-28,2024-02-29",
        ),
        (
            "Temporal.PlainMonthDay.from({ year: 2021, month: 2, day: 29 }).toString()",
            "02-28",
        ),
        (
            "[2 ** 40, 2 ** 40 + 1, 2 ** 40 + 24, -(2 ** 40) - 176].map(function (year) { \
             return Temporal.PlainMonthDay.from({ year: year, month: 2, day: 29 }).day; }).join()",
            "29,28,28,29",
        ),
        (
            "try { Temporal.PlainMonthDay.from({ year: 2 ** 40 + 1, month: 2, day: 29 }, \
             { overflow: 'reject' }); } catch (e) { e.name }",
            "RangeError",
        ),
        (
            "Temporal.PlainMonthDay.from('02-29').with({ year: 2 ** 40 + 1 }).day",
            "28",
        ),
        (
            "try { Temporal.PlainMonthDay.from({ year: 2021, month: 2, day: 29 }, \
             { overflow: 'reject' }); } catch (e) { e.name }",
            "RangeError",
        ),
        (
            "try { Temporal.PlainMonthDay.from({ month: 12 }); } catch (e) { e.name }",
            "TypeError",
        ),
        (
            "[Temporal.PlainMonthDay.from('--12-25'), Temporal.PlainMonthDay.from('2001-12-25T10:00'), \
              new Temporal.PlainMonthDay(12, 25, 'iso8601', 2001).toString({ calendarName: 'always' })].join()",
            "12-25,12-25,2001-12-25[u-ca=iso8601]",
        ),
        (
            "var m = Temporal.PlainMonthDay.from('12-25'); \
             [m.with({ day: 31 }), m.with({ monthCode: 'M02', day: 30 }), m.equals('--12-25'), \
              m.equals(new Temporal.PlainMonthDay(12, 25, 'iso8601', 2001))].join()",
            "12-31,02-29,true,false",
        ),
        (
            "try { new Temporal.PlainMonthDay(1, 1, 'iso8601', -271821); } catch (e) { e.name }",
            "RangeError",
        ),
        (
            "try { Temporal.PlainMonthDay.from('12-25').toPlainDate({}); } catch (e) { e.name }",
            "TypeError",
        ),
    ]);
}

#[test]
fn conversions_between_the_types() {
    check(&[
        (
            "var d = Temporal.PlainDate.from('2020-05-17'); \
             [d.toPlainYearMonth(), d.toPlainYearMonth().toString({ calendarName: 'always' }), \
              d.toPlainMonthDay(), d.toPlainDateTime(), d.toPlainDateTime('12:30')].join()",
            "2020-05,2020-05-01[u-ca=iso8601],05-17,2020-05-17T00:00:00,2020-05-17T12:30:00",
        ),
        (
            "try { new Temporal.PlainDate(-271821, 4, 19).toPlainDateTime(); } catch (e) { e.name }",
            "RangeError",
        ),
        (
            "new Temporal.PlainDate(-271821, 4, 19).toPlainDateTime('00:00:00.000000001').toString()",
            "-271821-04-19T00:00:00.000000001",
        ),
        (
            "var dt = Temporal.PlainDateTime.from('2020-05-17T12:30'); \
             [Temporal.PlainTime.from(dt), Temporal.PlainDate.from(dt), \
              Temporal.PlainDate.compare(dt, '2020-05-17'), Temporal.PlainTime.compare(dt, '12:30')].join()",
            "12:30:00,2020-05-17,0,0",
        ),
        (
            "var dt = Temporal.PlainDateTime.from('2020-01-31T12:30'); \
             [Temporal.Duration.from({ months: 1 }).total({ unit: 'days', relativeTo: dt }), \
              Temporal.Duration.from({ hours: 25 }).round({ largestUnit: 'days', relativeTo: dt }), \
              Temporal.Duration.compare({ months: 1 }, { days: 29 }, { relativeTo: dt })].join()",
            "29,P1DT1H,0",
        ),
        (
            "Temporal.Duration.from({ days: 1 }).total({ unit: 'hours', \
             relativeTo: { year: 2020, month: 1, day: 1, hour: 12 } })",
            "24",
        ),
        (
            "var y = Temporal.PlainYearMonth.from('2020-05'); \
             try { y.with(Temporal.PlainDate.from('2020-01-01')); } catch (e) { e.name }",
            "TypeError",
        ),
        (
            "Temporal.PlainDate.from('2020-05-17').withCalendar(Temporal.PlainMonthDay.from('05-01')).calendarId",
            "iso8601",
        ),
    ]);
}
