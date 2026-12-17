//! Slots (Schritt 22b): Zuordnung, `HTMLSlotElement`, `assignedSlot`,
//! `slotchange`, der Ereignispfad durch Slots und der Fokus im flachen
//! Baum.

use super::{check, loaded};

#[test]
fn children_are_assigned_to_slots() {
    let mut page = loaded(
        "<!DOCTYPE html><div id=h><b id=x slot=s>x</b><i id=y>y</i>z</div><script>\
         var h = document.getElementById('h'); var x = h.firstChild; var y = x.nextSibling;\
         var z = y.nextSibling; var sr = h.attachShadow({mode: 'open'});\
         sr.innerHTML = '<p><slot id=d><u>fallback</u></slot></p><slot id=s name=s></slot>';\
         var d = sr.getElementById('d'); var s = sr.getElementById('s');\
         var nm = n => n === null ? 'null' : n.id || n.nodeName.toLowerCase();\
         var names = list => list.map(nm).join(' ');</script>",
    );
    check(
        &mut page,
        &[
            (
                "[names(d.assignedNodes()), names(d.assignedElements()), \
                 names(s.assignedNodes())].join()",
                "y #text,y,x",
            ),
            (
                "[nm(x.assignedSlot), nm(y.assignedSlot), nm(z.assignedSlot), \
                 nm(s.assignedSlot)].join()",
                "s,d,d,null",
            ),
            // Ein Slot außerhalb eines Shadow Tree bekommt nichts.
            (
                "var loose = document.createElement('slot'); h.appendChild(loose); \
                 [loose.assignedNodes().length, nm(loose.assignedSlot), \
                 names(d.assignedNodes())].join()",
                "0,d,y #text slot",
            ),
            (
                "x.slot = ''; [names(d.assignedNodes()), names(s.assignedNodes())].join()",
                "x y #text slot,",
            ),
            (
                "s.name = ''; d.name = 'other'; [names(d.assignedNodes()), \
                 names(s.assignedNodes())].join()",
                ",x y #text slot",
            ),
            // Ohne Knoten zählt der Ersatzinhalt, beim Abflachen auch.
            (
                "[names(d.assignedNodes({flatten: true})), names(s.assignedNodes({flatten: true}))].join()",
                "u,x y #text slot",
            ),
            (
                "try { d.assignedNodes(1); 'nein' } catch (e) { e.name }",
                "TypeError",
            ),
            (
                "[typeof HTMLSlotElement.prototype.assign, 'assignedSlot' in Text.prototype, \
                 'assignedSlot' in Comment.prototype, 'onslotchange' in ShadowRoot.prototype].join()",
                "function,true,false,true",
            ),
        ],
    );
}

#[test]
fn closed_trees_hide_the_slot_and_nested_slots_flatten() {
    let mut page = loaded(
        "<!DOCTYPE html><div id=h><span id=a>a</span></div><script>\
         var h = document.getElementById('h'); var a = h.firstChild;\
         var sr = h.attachShadow({mode: 'closed'}); sr.innerHTML = '<div id=inner><slot id=o></slot></div>';\
         var inner = sr.getElementById('inner'); var o = sr.getElementById('o');\
         var ir = inner.attachShadow({mode: 'open'}); ir.innerHTML = '<slot id=i></slot>';\
         var i = ir.getElementById('i');\
         var nm = n => n === null ? 'null' : n.id || n.nodeName.toLowerCase();\
         var names = list => list.map(nm).join(' ');</script>",
    );
    check(
        &mut page,
        &[
            ("[nm(a.assignedSlot), nm(o.assignedSlot)].join()", "null,i"),
            (
                "[names(i.assignedNodes()), names(i.assignedNodes({flatten: true})), \
                 names(o.assignedElements({flatten: true}))].join()",
                "o,a,a",
            ),
        ],
    );
}

#[test]
fn manual_assignment_follows_assign() {
    let mut page = loaded(
        "<!DOCTYPE html><div id=h><p id=a></p><p id=b></p></div><p id=c></p><script>\
         var h = document.getElementById('h'); var a = h.firstChild; var b = a.nextSibling;\
         var c = document.getElementById('c');\
         var sr = h.attachShadow({mode: 'open', slotAssignment: 'manual'});\
         sr.innerHTML = '<slot id=one></slot><slot id=two></slot>';\
         var one = sr.firstChild; var two = one.nextSibling;\
         var nm = n => n === null ? 'null' : n.id || n.nodeName.toLowerCase();\
         var names = list => list.map(nm).join(' ');</script>",
    );
    check(
        &mut page,
        &[
            (
                "[names(one.assignedNodes()), nm(a.assignedSlot)].join()",
                ",null",
            ),
            (
                "one.assign(b, c, a, b); [names(one.assignedNodes()), nm(a.assignedSlot), \
                 nm(c.assignedSlot)].join()",
                "b a,one,null",
            ),
            // Kommt `c` in den Host, gilt die Zuordnung.
            ("h.append(c); names(one.assignedNodes())", "b c a"),
            (
                "two.assign(c); [names(one.assignedNodes()), names(two.assignedNodes())].join()",
                "b a,c",
            ),
            (
                "one.remove(); [nm(a.assignedSlot), nm(b.assignedSlot)].join()",
                "null,null",
            ),
            (
                "sr.prepend(one); [names(one.assignedNodes()), nm(b.assignedSlot)].join()",
                "b a,one",
            ),
            (
                "try { one.assign(document.createComment('x')); 'nein' } catch (e) { e.name }",
                "TypeError",
            ),
            ("names(one.assignedNodes())", "b a"),
        ],
    );
}

#[test]
fn slotchange_fires_in_a_microtask() {
    let mut page = loaded(
        "<!DOCTYPE html><div id=h></div><script>var log = [];\
         var h = document.getElementById('h'); var sr = h.attachShadow({mode: 'open'});\
         sr.innerHTML = '<slot id=d></slot><slot id=s name=s></slot>';\
         var d = sr.getElementById('d'); var s = sr.getElementById('s');\
         sr.addEventListener('slotchange', ev => log.push('sr:' + ev.target.id + ':' + ev.bubbles + ':' + ev.composed));\
         h.addEventListener('slotchange', ev => log.push('h'));\
         sr.onslotchange = ev => log.push('handler:' + ev.target.id);</script>",
    );
    // Erst nach dem Skript, einmal je Slot, in der Reihenfolge der
    // Meldung und vor dem Promise, das das Skript danach einreiht; das
    // Ereignis verlässt den Shadow Tree nicht.
    let steps = [
        (
            "var x = document.createElement('b'); x.slot = 's'; h.append(x, 'text'); \
             Promise.resolve().then(() => log.push('promise')); log.length",
            "0",
            "sr:s:true:false handler:s sr:d:true:false handler:d promise",
        ),
        (
            "x.slot = 'nichts'; log.length",
            "0",
            "sr:s:true:false handler:s",
        ),
        // Ein leerer Slot meldet, wenn sich sein Ersatzinhalt ändert.
        (
            "s.append('f'); s.firstChild.remove(); log.length",
            "0",
            "sr:s:true:false handler:s",
        ),
        // Ändert sich nichts, kommt nichts.
        (
            "h.lastChild.data = 'neu'; x.title = 't'; log.length",
            "0",
            "",
        ),
    ];
    for (source, now, later) in steps {
        check(&mut page, &[("log = []; ''", ""), (source, now)]);
        assert_eq!(page.run_until_idle(f64::INFINITY), None);
        check(&mut page, &[("log.join(' ')", later)]);
    }
}

#[test]
fn events_travel_through_slots() {
    let mut page = loaded(
        "<!DOCTYPE html><div id=h><span id=a>a</span></div><script>\
         var h = document.getElementById('h'); var a = h.firstChild;\
         var sr = h.attachShadow({mode: 'closed'}); sr.innerHTML = '<p id=p><slot id=s></slot></p>';\
         var p = sr.getElementById('p'); var s = sr.getElementById('s');\
         var nm = n => n === window ? 'window' : n.id || n.nodeName.toLowerCase();\
         var path = []; var seen = [];\
         p.addEventListener('ping', ev => { path = ev.composedPath().map(nm); \
         seen.push('p:' + nm(ev.target)); });\
         document.addEventListener('ping', ev => { seen.push('doc:' + nm(ev.target) + ':' + \
         ev.composedPath().map(nm).join(' ')); });</script>",
    );
    check(
        &mut page,
        &[(
            "a.dispatchEvent(new Event('ping', {bubbles: true})); \
                 [path.join(' '), seen.join(' | ')].join(' || ')",
            "a s p #document-fragment h body html #document window || p:a | \
                 doc:a:a h body html #document window",
        )],
    );
}

#[test]
fn only_slotted_children_of_a_host_can_take_focus() {
    let mut page = loaded(
        "<!DOCTYPE html><div id=h><input id=a slot=s><input id=b></div><script>\
         var h = document.getElementById('h'); var a = h.firstChild; var b = a.nextSibling;\
         var sr = h.attachShadow({mode: 'open'});\
         sr.innerHTML = '<slot name=s></slot><slot id=f name=f><input id=c></slot>';\
         var f = sr.getElementById('f'); var c = sr.getElementById('c');\
         var nm = n => n === null ? 'null' : n.id || n.nodeName.toLowerCase();</script>",
    );
    check(
        &mut page,
        &[
            ("a.focus(); nm(document.activeElement)", "a"),
            ("b.focus(); nm(document.activeElement)", "a"),
            (
                "c.focus(); [nm(document.activeElement), nm(sr.activeElement)].join()",
                "h,c",
            ),
            // Hat der Slot Knoten, wird der Ersatzinhalt nicht gerendert.
            (
                "a.focus(); b.slot = 'f'; b.focus(); nm(document.activeElement)",
                "b",
            ),
            ("c.focus(); nm(document.activeElement)", "b"),
        ],
    );
}

#[test]
fn slots_filled_by_the_parser_signal_after_the_next_script() {
    let mut page = loaded(
        "<!DOCTYPE html><div id=h><script>var log = [];\
         var sr = document.getElementById('h').attachShadow({mode: 'open'});\
         sr.innerHTML = '<slot></slot>';\
         sr.addEventListener('slotchange', () => log.push('change'));</script><b>x</b></div>\
         <script>log.push('script2');</script>",
    );
    check(&mut page, &[("log.join()", "change,script2,change")]);
}
