//! Die Unterklassen von `Event`, `createEvent` und `window.event`
//! (Schritt 19c).

use super::{check, loaded};

#[test]
fn event_subclasses_construct_with_dictionaries() {
    let mut page = loaded(
        "<!DOCTYPE html><div id=d></div>\
         <script>function name(f) { try { f(); return 'nein' } catch (e) { return e.name } }</script>",
    );
    check(
        &mut page,
        &[
            (
                "var c = new CustomEvent('x', { detail: { a: 1 }, bubbles: true }); \
              c.detail.a + ',' + c.bubbles + ',' + (new CustomEvent('y').detail === null)",
                "1,true,true",
            ),
            (
                "var u = new UIEvent('u', { view: window, detail: 7, which: 3 }); \
              [u.view === window, u.detail, u.which, u instanceof Event].join()",
                "true,7,3,true",
            ),
            (
                "name(() => new UIEvent('u', { view: document }))",
                "TypeError",
            ),
            (
                "name(() => new FocusEvent('f', { relatedTarget: {} }))",
                "TypeError",
            ),
            (
                "var f = new FocusEvent('f', { relatedTarget: document.body }); \
              (f.relatedTarget === document.body) + ',' + (f.view === null)",
                "true,true",
            ),
            (
                "var m = new MouseEvent('m', { screenX: 1.5, clientX: 2, clientY: 3, button: 65537, \
              buttons: 2, ctrlKey: true, modifierCapsLock: true }); \
              [m.screenX, m.clientX, m.pageX, m.x, m.offsetY, m.button, m.buttons, m.ctrlKey, \
               m.shiftKey, m.getModifierState('CapsLock'), m.getModifierState('Control'), \
               m.getModifierState('capslock')].join()",
                "1.5,2,2,2,3,1,2,true,false,true,true,false",
            ),
            (
                "name(() => new MouseEvent('m', { clientX: NaN }))",
                "TypeError",
            ),
            (
                "var w = new WheelEvent('w', { deltaY: 3.1, deltaMode: WheelEvent.DOM_DELTA_LINE }); \
              [w.deltaY, w.deltaMode, w instanceof MouseEvent].join()",
                "3.1,1,true",
            ),
            (
                "var k = new KeyboardEvent('k', { key: 'a', code: 'KeyA', location: 1, repeat: true, \
              keyCode: 65, shiftKey: true }); \
              [k.key, k.code, k.location, k.repeat, k.isComposing, k.keyCode, k.charCode, \
               k.shiftKey, k.getModifierState('Shift'), KeyboardEvent.DOM_KEY_LOCATION_NUMPAD].join()",
                "a,KeyA,1,true,false,65,0,true,true,3",
            ),
            (
                "new CompositionEvent('c', { data: 'ä' }).data + new HashChangeEvent('h', \
              { oldURL: 'a', newURL: 'b' }).newURL",
                "äb",
            ),
            ("name(() => new TextEvent('t'))", "TypeError"),
            ("name(() => new BeforeUnloadEvent('b'))", "TypeError"),
            // Die Mitglieder kommen von der Basis aus, je Wörterbuch in
            // lexikographischer Reihenfolge.
            (
                "var log = []; var init = {}; ['bubbles', 'button', 'clientX', 'ctrlKey', 'detail', \
              'view', 'altKey'].forEach(k => Object.defineProperty(init, k, { get() { log.push(k) } })); \
              new MouseEvent('m', init); log.join()",
                "bubbles,detail,view,altKey,ctrlKey,button,clientX",
            ),
        ],
    );
}

#[test]
fn create_event_and_legacy_initializers() {
    let mut page = loaded(
        "<!DOCTYPE html><div id=d></div>\
         <script>function name(f) { try { f(); return 'nein' } catch (e) { return e.name } }</script>",
    );
    check(
        &mut page,
        &[
            (
                "['Event', 'events', 'HTMLEvents', 'SVGEvents', 'customevent', 'UIEVENTS', \
              'MouseEvents', 'keyboardevent', 'FocusEvent', 'CompositionEvent', 'TextEvent', \
              'HashChangeEvent', 'BeforeUnloadEvent'].map(n => \
              Object.getPrototypeOf(document.createEvent(n)).constructor.name).join()",
                "Event,Event,Event,Event,CustomEvent,UIEvent,MouseEvent,KeyboardEvent,FocusEvent,\
                 CompositionEvent,TextEvent,HashChangeEvent,BeforeUnloadEvent",
            ),
            (
                "['foo', 'ErrorEvent', 'MouseEventss', 'U\\u0130Event', 'WheelEvent'].map(n => \
              name(() => document.createEvent(n))).join()",
                "NotSupportedError,NotSupportedError,NotSupportedError,NotSupportedError,\
                 NotSupportedError",
            ),
            (
                "var e = document.createEvent('MouseEvent'); \
              [e.type, e.bubbles, e.isTrusted, e.detail, e.view, e.relatedTarget, e.clientX].join()",
                ",false,false,0,,,0",
            ),
            // Nicht initialisiert: dispatchEvent wirft.
            (
                "name(() => document.body.dispatchEvent(document.createEvent('Event')))",
                "InvalidStateError",
            ),
            (
                "e.initMouseEvent('click', true, true, window, 2, 10, 20, 30, 40, true, false, true, \
              false, 1, document.body); \
              [e.type, e.bubbles, e.cancelable, e.view === window, e.detail, e.screenX, e.screenY, \
               e.clientX, e.clientY, e.ctrlKey, e.altKey, e.shiftKey, e.metaKey, e.button, \
               e.relatedTarget === document.body].join()",
                "click,true,true,true,2,10,20,30,40,true,false,true,false,1,true",
            ),
            (
                "var k = document.createEvent('KeyboardEvent'); \
              k.initKeyboardEvent('keydown', true, false, null, 'Enter', 3, false, true); \
              [k.type, k.key, k.location, k.altKey, k.ctrlKey].join()",
                "keydown,Enter,3,true,false",
            ),
            (
                "var c = document.createEvent('CustomEvent'); c.initCustomEvent('c', false, false, 5); \
              var t = document.createEvent('TextEvent'); t.initTextEvent('t'); \
              var u = document.createEvent('UIEvent'); u.initUIEvent('u', false, false, window, 4); \
              [c.detail, t.data, u.detail, u.view === window].join()",
                "5,undefined,4,true",
            ),
            (
                "name(() => document.createEvent('UIEvent').initUIEvent('u', 0, 0, {}))",
                "TypeError",
            ),
            // Während des Versands ändern die init…Event nichts.
            (
                "var seen; document.body.addEventListener('x', ev => { \
              ev.initCustomEvent('y', true, true, 9); seen = ev.type + ev.detail }, { once: true }); \
              var x = new CustomEvent('x', { detail: 1 }); document.body.dispatchEvent(x); seen",
                "x1",
            ),
            (
                "var b = document.createEvent('BeforeUnloadEvent'); b.returnValue = 'weg'; b.returnValue",
                "weg",
            ),
        ],
    );
}

#[test]
fn window_event_is_the_current_event() {
    let mut page = loaded(
        "<!DOCTYPE html><div id=d><span id=s></span></div>\
         <script>var log = []; var d = document.getElementById('d');\
         var s = document.getElementById('s');</script>",
    );
    check(
        &mut page,
        &[
            ("window.event", "undefined"),
            (
                "var outer = new Event('a', { bubbles: true }); var inner = new Event('b'); \
              d.addEventListener('a', e => { log.push(window.event === e); \
              s.dispatchEvent(inner); log.push(window.event === e) }); \
              s.addEventListener('b', e => log.push(window.event === inner)); \
              s.dispatchEvent(outer); log.push(window.event === undefined); log.join()",
                "true,true,true,true",
            ),
            (
                "var thrown; d.onclick = function (e) { thrown = window.event === e; throw 1 }; \
              d.dispatchEvent(new MouseEvent('click')); [thrown, window.event].join()",
                "true,",
            ),
            (
                "Object.getOwnPropertyDescriptor(window, 'event').get !== undefined",
                "true",
            ),
            (
                "window.event = 5; [window.event, Object.getOwnPropertyDescriptor(window, 'event').value].join()",
                "5,5",
            ),
        ],
    );
}
