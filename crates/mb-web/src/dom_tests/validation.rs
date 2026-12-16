//! Die Prüfung von Formularen (Schritt 21c): `ValidityState`,
//! `willValidate`, `validationMessage`, `checkValidity()`,
//! `reportValidity()`, `setCustomValidity()`, das Ereignis `invalid`, die
//! Prüfung vor dem Absenden und die Pseudoklassen dazu.

use super::{check, loaded, reports};

#[test]
fn validity_states_follow_the_controls() {
    let mut page = loaded(
        "<!DOCTYPE html><form id=f>\
         <input id=t required><input id=mail type=email value=abc>\
         <input id=mails type=email multiple value='a@b.de, c@d'>\
         <input id=url type=url value='http://x.test/'><input id=muster pattern='[a-z]+' value=abc1>\
         <input id=zahl type=number min=1 max=5 step=2 value=4>\
         <input id=zeit type=time min=22:00 max=02:00 value=12:00>\
         <input id=box type=checkbox required><input id=datei type=file required>\
         <input type=radio name=r id=r1 required><input type=radio name=r id=r2>\
         <select id=s required><option value=''>Bitte wählen<option>a</select>\
         <textarea id=ta required></textarea><output id=o></output>\
         </form><script>var $ = id => document.getElementById(id);</script>",
    );
    let flags = "var flags = e => ['valueMissing', 'typeMismatch', 'patternMismatch', 'tooLong',\
                 'tooShort', 'rangeUnderflow', 'rangeOverflow', 'stepMismatch', 'badInput',\
                 'customError'].filter(name => e.validity[name]).join(' ') || 'valid';";
    check(&mut page, &[(flags, "undefined")]);
    check(
        &mut page,
        &[
            ("$('t').validity === $('t').validity", "true"),
            (
                "Object.getPrototypeOf($('t').validity) === ValidityState.prototype",
                "true",
            ),
            (
                "try { new ValidityState(); 'nein' } catch (e) { e.name }",
                "TypeError",
            ),
            ("flags($('t'))", "valueMissing"),
            ("$('t').value = 'x'; flags($('t'))", "valid"),
            ("flags($('mail'))", "typeMismatch"),
            ("$('mail').value = 'a@b'; flags($('mail'))", "valid"),
            ("flags($('mails'))", "valid"),
            (
                "$('mails').value = 'a@b,,c@d'; flags($('mails'))",
                "typeMismatch",
            ),
            // Leer bleibt ein optionales Feld gültig, auch mit `multiple`.
            ("$('mails').value = ''; flags($('mails'))", "valid"),
            ("flags($('url'))", "valid"),
            (
                "$('url').value = 'kein url'; flags($('url'))",
                "typeMismatch",
            ),
            ("flags($('muster'))", "patternMismatch"),
            ("$('muster').pattern = '('; flags($('muster'))", "valid"),
            ("flags($('zahl'))", "stepMismatch"),
            ("$('zahl').value = '7'; flags($('zahl'))", "rangeOverflow"),
            ("$('zahl').value = '-1'; flags($('zahl'))", "rangeUnderflow"),
            (
                "$('zahl').step = 'any'; $('zahl').value = '2.5'; flags($('zahl'))",
                "valid",
            ),
            // Ein umgekehrter Bereich bei `time`: zwischen 02:00 und 22:00
            // läuft der Wert über und unter.
            ("flags($('zeit'))", "rangeUnderflow rangeOverflow"),
            ("$('zeit').value = '23:00'; flags($('zeit'))", "valid"),
            ("flags($('box'))", "valueMissing"),
            ("$('box').checked = true; flags($('box'))", "valid"),
            ("flags($('datei'))", "valueMissing"),
            ("flags($('r2'))", "valueMissing"),
            ("$('r2').checked = true; flags($('r1'))", "valid"),
            // Die erste Option mit leerem Wert ist die *placeholder label
            // option*.
            ("flags($('s'))", "valueMissing"),
            ("$('s').value = 'a'; flags($('s'))", "valid"),
            ("flags($('ta'))", "valueMissing"),
            // Ohne Änderung durch den Nutzer ist nichts zu lang.
            (
                "$('ta').maxLength = 2; $('ta').value = 'lang'; flags($('ta'))",
                "valid",
            ),
            (
                "$('o').setCustomValidity('nein'); flags($('o'))",
                "customError",
            ),
        ],
    );
    assert!(reports(&page).is_empty());
}

#[test]
fn candidates_and_messages() {
    let mut page = loaded(
        "<!DOCTYPE html><form id=f><input id=t required>\
         <input id=ro required readonly><input id=h type=hidden>\
         <button id=b></button><button id=bb type=button></button>\
         <fieldset id=fs disabled><input id=innen required></fieldset>\
         <datalist><input id=dl required></datalist><output id=o></output>\
         </form><script>var $ = id => document.getElementById(id);</script>",
    );
    check(
        &mut page,
        &[
            (
                "['t', 'ro', 'h', 'b', 'bb', 'innen', 'dl', 'o', 'fs']\
                 .map(id => $(id).willValidate).join()",
                "true,false,false,true,false,false,false,false,false",
            ),
            (
                "$('t').validationMessage",
                "Bitte füllen Sie dieses Feld aus.",
            ),
            // Nicht geprüft: keine Meldung, auch wenn ein Zustand zutrifft.
            ("$('ro').validity.valueMissing", "false"),
            (
                "$('innen').validity.valueMissing + $('innen').validationMessage",
                "false",
            ),
            (
                "$('dl').validity.valueMissing + $('dl').validationMessage",
                "true",
            ),
            (
                "$('t').setCustomValidity('Eigene Meldung'); \
                 $('t').validationMessage + '|' + $('t').validity.customError",
                "Eigene Meldung|true",
            ),
            (
                "$('t').setCustomValidity(''); $('t').value = 'x'; \
                 JSON.stringify($('t').validationMessage)",
                "\"\"",
            ),
            (
                "try { $('t').setCustomValidity(); 'nein' } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "try { HTMLInputElement.prototype.checkValidity.call($('b')); 'nein' }\
                 catch (e) { e.name }",
                "TypeError",
            ),
            (
                "Object.getOwnPropertyDescriptor(HTMLButtonElement.prototype, 'validity')\
                 .get.call($('b')) === $('b').validity",
                "true",
            ),
        ],
    );
    assert!(reports(&page).is_empty());
}

#[test]
fn checking_fires_invalid_in_tree_order() {
    let mut page = loaded(
        "<!DOCTYPE html><form id=f><input id=a required>\
         <fieldset id=fs><input id=b type=email value=x></fieldset>\
         <input id=c value=gut><output id=o></output></form>\
         <input id=d form=f required>\
         <script>var $ = id => document.getElementById(id); var log = [];\
         document.addEventListener('invalid', e => log.push('dokument'), true);\
         for (const e of $('f').elements) e.addEventListener('invalid', e =>\
           log.push(e.target.id + ':' + e.cancelable + ':' + e.bubbles + ':' + e.isTrusted));\
         </script>",
    );
    check(
        &mut page,
        &[
            ("$('c').checkValidity() + ',' + log.join()", "true,"),
            (
                "$('a').checkValidity() + ',' + log.join()",
                "false,dokument,a:true:false:true",
            ),
            (
                "log = []; $('f').checkValidity() + ',' + log.join()",
                "false,dokument,a:true:false:true,dokument,b:true:false:true,\
                 dokument,d:true:false:true",
            ),
            (
                "log = []; $('f').reportValidity() + ',' + log.length",
                "false,6",
            ),
            // `fieldset` und `output` werden nicht geprüft und sind immer
            // gültig, auch mit eigener Meldung.
            (
                "log = []; $('o').setCustomValidity('x'); \
                 [$('fs').checkValidity(), $('o').reportValidity(), log.length].join()",
                "true,true,0",
            ),
            (
                "$('a').value = 'x'; $('b').value = 'a@b'; $('d').value = 'x'; \
                 log = []; $('f').checkValidity() + ',' + log.length",
                "true,0",
            ),
        ],
    );
    assert!(reports(&page).is_empty());
}

#[test]
fn submitting_validates_unless_switched_off() {
    let mut page = loaded(
        "<!DOCTYPE html><form id=f><input id=t required>\
         <button id=sub>Senden</button><button id=ohne formnovalidate>Ohne Prüfung</button>\
         </form><script>var $ = id => document.getElementById(id); var log = [];\
         $('f').addEventListener('submit', e => { log.push('submit'); e.preventDefault(); });\
         $('t').addEventListener('invalid', e => log.push('invalid'));</script>",
    );
    check(
        &mut page,
        &[
            ("$('f').requestSubmit(); log.join()", "invalid"),
            ("log = []; $('sub').click(); log.join()", "invalid"),
            ("log = []; $('ohne').click(); log.join()", "submit"),
            (
                "log = []; $('f').requestSubmit($('ohne')); log.join()",
                "submit",
            ),
            // `submit()` prüft nicht und feuert nichts.
            ("log = []; $('f').submit(); log.join()", ""),
            (
                "$('f').noValidate = true; log = []; $('f').requestSubmit(); log.join()",
                "submit",
            ),
            (
                "$('f').noValidate = false; $('t').value = 'x'; log = []; \
                 $('f').requestSubmit(); log.join()",
                "submit",
            ),
            // Ein Listener für `invalid` kann das Formular entfernen; dann
            // kommt kein `submit`.
            (
                "$('t').value = ''; $('t').addEventListener('invalid', () => $('f').remove());\
                 log = []; $('f').requestSubmit(); log.join()",
                "invalid",
            ),
        ],
    );
    assert!(reports(&page).is_empty());
}

#[test]
fn pseudo_classes_follow_validity() {
    let mut page = loaded(
        "<!DOCTYPE html><form id=f1><input id=gut value=x required></form>\
         <form id=f2><fieldset id=fs><input id=leer required></fieldset></form>\
         <input id=zahl type=number min=1 max=3 value=5><input id=bereich type=range>\
         <input id=text min=1 max=3 value=5><input id=aus type=number min=1 disabled value=0>\
         <input id=box type=checkbox required><input id=farbe type=color required>\
         <select id=s></select><textarea id=ta required></textarea>\
         <input id=zurueck pattern='(\\d+)*$' value='12345678901234567890123456789123456789z'>\
         <script>var $ = id => document.getElementById(id);\
         var ids = sel => Array.from(document.querySelectorAll(sel), e => e.id).join();</script>",
    );
    check(
        &mut page,
        &[
            ("ids(':valid')", "f1,gut,bereich,text,farbe,s"),
            ("ids(':invalid')", "f2,fs,leer,zahl,box,ta,zurueck"),
            ("ids(':in-range')", "bereich"),
            ("ids(':out-of-range')", "zahl"),
            ("ids(':required')", "gut,leer,box,ta"),
            ("ids(':optional')", "zahl,bereich,text,aus,farbe,s,zurueck"),
            (
                "$('leer').value = 'x'; [$('f2').matches(':valid'), $('fs').matches(':valid')].join()",
                "true,true",
            ),
            (
                "$('zahl').value = '2'; $('zahl').matches(':in-range')",
                "true",
            ),
        ],
    );
    assert!(reports(&page).is_empty());
}
