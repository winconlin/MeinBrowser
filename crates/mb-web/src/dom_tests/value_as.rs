//! Zahlen und Daten an `input` (Schritt 21c-2): `valueAsNumber`,
//! `valueAsDate`, `stepUp()` und `stepDown()`.

use super::{check, loaded};

const CONTROLS: &str = "<!DOCTYPE html><input id=n type=number value=2.5>\
     <input id=r type=range><input id=d type=date value=2026-12-16>\
     <input id=m type=month value=1970-03><input id=w type=week value=1970-W02>\
     <input id=t type=time value=01:02:03.5>\
     <input id=l type=datetime-local value=1970-01-02T00:00>\
     <input id=x value=5><input id=c type=checkbox>\
     <script>var $ = id => document.getElementById(id);\
     var fehler = f => { try { f(); return 'kein Fehler' } catch (e) { return e.name } };</script>";

#[test]
fn value_as_number_follows_the_state() {
    let mut page = loaded(CONTROLS);
    check(
        &mut page,
        &[
            ("$('n').valueAsNumber", "2.5"),
            ("$('r').valueAsNumber", "50"),
            ("$('d').valueAsNumber", "1797379200000"),
            // Monate seit Januar 1970, Wochen und Daten in Millisekunden.
            ("$('m').valueAsNumber", "2"),
            ("$('w').valueAsNumber", "345600000"),
            ("$('t').valueAsNumber", "3723500"),
            ("$('l').valueAsNumber", "86400000"),
            ("$('x').valueAsNumber", "NaN"),
            ("$('c').valueAsNumber", "NaN"),
            ("$('n').value = 'abc'; $('n').valueAsNumber", "NaN"),
            ("$('n').valueAsNumber = 1e21; $('n').value", "1e+21"),
            ("$('n').valueAsNumber = -0.5; $('n').value", "-0.5"),
            // Der Setter setzt die *dirty value flag* wie `value`.
            ("$('n').setAttribute('value', '9'); $('n').value", "-0.5"),
            ("$('n').valueAsNumber = NaN; $('n').value", ""),
            ("$('d').valueAsNumber = 0; $('d').value", "1970-01-01"),
            ("$('d').valueAsNumber = 8.64e15 + 864e5; $('d').value", ""),
            ("$('m').valueAsNumber = 13; $('m').value", "1971-02"),
            ("$('w').valueAsNumber = 0; $('w').value", "1970-W01"),
            // Eine Zeit läuft über den Tag hinaus herum.
            ("$('t').valueAsNumber = -3600000; $('t').value", "23:00"),
            (
                "$('t').valueAsNumber = 45296789; $('t').value",
                "12:34:56.789",
            ),
            (
                "$('l').valueAsNumber = 90061001; $('l').value",
                "1970-01-02T01:01:01.001",
            ),
            // ±∞ ist ein TypeError, noch vor dem Zustand.
            ("fehler(() => $('n').valueAsNumber = Infinity)", "TypeError"),
            (
                "fehler(() => $('c').valueAsNumber = -Infinity)",
                "TypeError",
            ),
            (
                "fehler(() => $('x').valueAsNumber = 1)",
                "InvalidStateError",
            ),
            (
                "fehler(() => $('c').valueAsNumber = NaN)",
                "InvalidStateError",
            ),
            ("$('x').value", "5"),
        ],
    );
}

#[test]
fn value_as_date_makes_and_takes_date_objects() {
    let mut page = loaded(CONTROLS);
    check(
        &mut page,
        &[
            ("$('d').valueAsDate instanceof Date", "true"),
            (
                "$('d').valueAsDate.toISOString()",
                "2026-12-16T00:00:00.000Z",
            ),
            ("$('d').valueAsDate === $('d').valueAsDate", "false"),
            (
                "$('m').valueAsDate.toISOString()",
                "1970-03-01T00:00:00.000Z",
            ),
            (
                "$('w').valueAsDate.toISOString()",
                "1970-01-05T00:00:00.000Z",
            ),
            (
                "$('t').valueAsDate.toISOString()",
                "1970-01-01T01:02:03.500Z",
            ),
            // Für `datetime-local` gilt `valueAsDate` nicht.
            ("$('l').valueAsDate", "null"),
            ("$('n').valueAsDate", "null"),
            ("$('d').value = 'kein Datum'; $('d').valueAsDate", "null"),
            (
                "$('d').valueAsDate = new Date(Date.UTC(2000, 1, 29)); $('d').value",
                "2000-02-29",
            ),
            (
                "$('w').valueAsDate = new Date(Date.UTC(2026, 11, 16)); $('w').value",
                "2026-W51",
            ),
            (
                "$('m').valueAsDate = new Date(Date.UTC(2020, 4, 31)); $('m').value",
                "2020-05",
            ),
            (
                "$('t').valueAsDate = new Date(Date.UTC(2020, 0, 1, 13, 45)); $('t').value",
                "13:45",
            ),
            (
                "class Tag extends Date {}; $('d').valueAsDate = new Tag(0); $('d').value",
                "1970-01-01",
            ),
            ("$('d').valueAsDate = new Date(NaN); $('d').value", ""),
            ("$('t').valueAsDate = null; $('t').value", ""),
            ("fehler(() => $('d').valueAsDate = {})", "TypeError"),
            ("fehler(() => $('d').valueAsDate = 5)", "TypeError"),
            (
                "fehler(() => $('d').valueAsDate = undefined)",
                "kein Fehler",
            ),
            (
                "fehler(() => $('n').valueAsDate = new Date())",
                "InvalidStateError",
            ),
            (
                "fehler(() => $('l').valueAsDate = new Date())",
                "InvalidStateError",
            ),
            (
                "fehler(() => $('x').valueAsDate = null)",
                "InvalidStateError",
            ),
        ],
    );
}

#[test]
fn step_up_and_down_align_and_clamp() {
    let mut page = loaded(
        "<!DOCTYPE html><input id=s type=number min=0 max=10 step=3 value=4>\
         <input id=e type=number min=7><input id=o type=number>\
         <input id=f type=number step=0.1 value=1.2>\
         <input id=v type=number min=5 max=1 value=3>\
         <input id=d type=date value=2026-12-31><input id=m type=month value=2026-12>\
         <input id=w type=week value=2026-W53><input id=t type=time value=10:00>\
         <input id=x value=1><input id=a type=number step=any value=1>\
         <script>var $ = id => document.getElementById(id), log = [];\
         var fehler = f => { try { f(); return 'kein Fehler' } catch (e) { return e.name } };\
         for (let type of ['input', 'change']) $('s').addEventListener(type, () => log.push(type));</script>",
    );
    check(
        &mut page,
        &[
            // 4 liegt neben den Schritten 0, 3, 6, 9: zum nächsten in der
            // Richtung, dann an die Grenzen.
            ("$('s').stepUp(); $('s').value", "6"),
            ("$('s').stepUp(2); $('s').value", "9"),
            ("$('s').stepDown(5); $('s').value", "0"),
            ("$('s').stepDown(); $('s').value", "0"),
            ("$('s').stepUp('2'); $('s').value", "6"),
            ("$('s').stepDown(2 ** 32 + 1); $('s').value", "3"),
            ("$('s').stepUp(undefined); $('s').value", "6"),
            // Ohne Ereignisse.
            ("log.join()", ""),
            // Ein leerer Wert zählt als 0; nach unten bleibt es beim
            // Minimum (WPT input-stepdown-02, Chrome).
            ("$('e').stepDown(); $('e').value", "7"),
            ("$('o').stepUp(); $('o').value", "1"),
            ("$('o').stepDown(3); $('o').value", "-2"),
            // Dezimal gerundet statt 0.8999999999999999.
            ("$('f').stepDown(3); $('f').value", "0.9"),
            ("$('v').stepUp(); $('v').value", "3"),
            ("$('d').stepUp(); $('d').value", "2027-01-01"),
            ("$('m').stepUp(); $('m').value", "2027-01"),
            ("$('w').stepUp(); $('w').value", "2027-W01"),
            ("$('t').stepDown(90); $('t').value", "08:30"),
            (
                "$('t').step = 1.5; $('t').stepUp(); $('t').value",
                "08:30:01.5",
            ),
            ("fehler(() => $('x').stepUp())", "InvalidStateError"),
            ("fehler(() => $('a').stepDown())", "InvalidStateError"),
            ("$('a').value", "1"),
        ],
    );
}
