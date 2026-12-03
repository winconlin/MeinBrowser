// Meldet die Ergebnisse von testharness.js an den Läufer für Tests im
// Dokument (tools/testrunner, testharness/document.rs). Der Läufer liefert
// diese Datei für /resources/testharnessreport.js aus, wie wptrunner seine
// eigene: ohne Ausgabe im Dokument und ohne Zeitgrenze von testharness.js,
// denn die setzt der Läufer mit der virtuellen Uhr. Das Ergebnis liest er
// über `mbWptResult()` als Text: eine Zeile `mbwpt` mit `complete` oder
// `partial`, eine Zeile `H` mit dem Status der Harness und je Untertest
// eine Zeile `T`. Tabulatoren trennen die Felder; `\`, Tabulator und
// Zeilenwechsel stehen mit `\` davor, `\-` steht für *null*.
setup({ output: false, explicit_timeout: true });
(function () {
    var finished = [];
    var completed = null;
    function field(value) {
        if (value === null || value === undefined) {
            return "\\-";
        }
        return String(value)
            .replace(/\\/g, "\\\\")
            .replace(/\t/g, "\\t")
            .replace(/\n/g, "\\n")
            .replace(/\r/g, "\\r");
    }
    function line(test) {
        return "T\t" + test.status + "\t" + field(test.name) + "\t" + field(test.message);
    }
    add_result_callback(function (test) {
        finished.push(line(test));
    });
    add_completion_callback(function (tests, harness_status) {
        var lines = ["mbwpt\tcomplete",
                     "H\t" + harness_status.status + "\t" + field(harness_status.message)];
        for (var i = 0; i < tests.length; i++) {
            lines.push(line(tests[i]));
        }
        completed = lines.join("\n");
    });
    Object.defineProperty(self, "mbWptResult", {
        value: function () {
            return completed !== null ? completed : ["mbwpt\tpartial"].concat(finished).join("\n");
        }
    });
})();
