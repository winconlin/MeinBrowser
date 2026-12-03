# M2: Erste DOM-Bindings und Ereignisse (Schritt 17d)

Seit 17d sehen Skripte das Dokument: Knoten als Objekte, Änderungen am
Baum, lebende Sammlungen und Ereignisse, die der Browser selbst feuert.
Die Bindings stehen in `crates/mb-web/src/bindings/` (`event_target.rs`,
`event.rs`, `node.rs`, `document.rs`, `element.rs`, `character_data.rs`,
`document_fragment.rs`, `document_type.rs`, `collections.rs`,
`parent_node.rs`), die Algorithmen des DOM
Standard, die es im Kern noch nicht gab, in `crates/mb-dom/src/node_api.rs`.
Die Bindings sind von Hand geschrieben, in der Form, die
[m2-bindings-laufzeit.md](m2-bindings-laufzeit.md) für den Generator
beschreibt; sobald Codex' Generator sie ausgibt, ersetzt er sie.

## Was es gibt

| Schnittstelle | Mitglieder |
| --- | --- |
| `EventTarget` | Konstruktor, `addEventListener` (mit `capture`, `once`, `passive`), `removeEventListener`, `dispatchEvent` |
| `Event` | Konstruktor mit `EventInit`, alle Attribute und Konstanten, `composedPath`, `stopPropagation`, `stopImmediatePropagation`, `preventDefault`, `initEvent`, `isTrusted` mit [LegacyUnforgeable] |
| `ErrorEvent`, `PromiseRejectionEvent` | Konstruktoren und Attribute aus HTML |
| `Node` | Konstanten, `nodeType`, `nodeName`, `baseURI`, `isConnected`, `ownerDocument`, `parentNode`, `parentElement`, `childNodes`, `firstChild`, `lastChild`, `previousSibling`, `nextSibling`, `nodeValue`, `textContent`, `getRootNode`, `hasChildNodes`, `cloneNode`, `isSameNode`, `contains`, `insertBefore`, `appendChild`, `replaceChild`, `removeChild` |
| `Document` | `URL`, `documentURI`, `compatMode`, `characterSet`, `charset`, `inputEncoding`, `contentType`, `doctype`, `documentElement`, `readyState`, `title`, `body`, `head`, `currentScript`, `defaultView`, `getElementById`, `getElementsByTagName`, `getElementsByTagNameNS`, `getElementsByClassName`, `createElement`, `createDocumentFragment`, `createTextNode`, `createComment`, dazu aus `ParentNode` alles außer `moveBefore` |
| `DocumentType` | `name`, `publicId`, `systemId`, die Methoden aus `ChildNode` |
| `DocumentFragment` | Konstruktor, `getElementById`, aus `ParentNode` alles außer `moveBefore` |
| `Element`, `HTMLElement` | `namespaceURI`, `prefix`, `localName`, `tagName`, `closest`, `matches`, `webkitMatchesSelector`, `getElementsByTagName`, `getElementsByTagNameNS`, `getElementsByClassName`, aus `ParentNode` alles außer `moveBefore`, `previousElementSibling`, `nextElementSibling`, die Methoden aus `ChildNode` |
| `CharacterData` | `data`, `length`, `previousElementSibling`, `nextElementSibling`, die Methoden aus `ChildNode` |
| `Text`, `Comment` | Konstruktor |
| `CDATASection`, `ProcessingInstruction` | `target` bei `ProcessingInstruction` |
| `NodeList` | `length`, `item`, Indizes, `iterable<Node>`; lebend oder fest |
| `HTMLCollection` | `length`, `item`, `namedItem`, Indizes und Namen (nicht aufzählbar), @@iterator |
| `Window` | dazu `EventTarget` als Elternschnittstelle und `document` mit [LegacyUnforgeable] |

## Wrapper

- Jeder Knoten hat je Seite höchstens einen Wrapper. Das Fenster merkt
  sie sich nach der Nummer des Knotens, also ist `document.body ===
  document.body`. Die drei Plätze des Plattformobjekts tragen die Nummer
  des Knotens, die Liste der Listener und die Generation (§4.5 in
  [architektur.md](architektur.md)). Bis auf Weiteres lebt ein Wrapper so
  lange wie der Realm (Entscheidung vom 1.12.2026).
- Die Schnittstelle folgt der Art des Knotens. Ein Element im
  HTML-Namensraum ist ein `HTMLElement`, jedes andere ein `Element`; die
  einzelnen Schnittstellen wie `HTMLScriptElement` kommen später.
- Die Seite und das Fenster teilen sich das Dokument. Ein Binding leiht es
  nur kurz und nie, während JavaScript läuft (RS-10).

## Ereignisse

- Der Versand folgt dem DOM Standard (Abschnitt 2.9): Pfad vom Ziel über
  die Vorfahren zum Dokument und zum Fenster, außer bei `load`, dann
  Erfassen, Ziel und Aufsteigen. Ein Listener ist eine Funktion oder ein
  Objekt mit `handleEvent`. `isTrusted` ist nur für Ereignisse des
  Browsers wahr.
- Ereignisse, die der Browser feuert:

  | Ereignis | Ziel | Wann |
  | --- | --- | --- |
  | `readystatechange` | Dokument | wenn das Dokument `interactive` und `complete` wird |
  | `DOMContentLoaded` | Dokument, steigt auf | in der Task nach den `defer`-Skripten |
  | `load` | Fenster, mit dem Dokument als Ziel | in der Task, die das Dokument `complete` macht |
  | `load` | `script` | nach einem externen klassischen Skript oder Modul |
  | `error` | `script` | wenn es sich nicht laden lässt, `src` leer oder keine URL ist, eine Importmap `src` hat oder der Modulgraph nicht lädt |
  | `error` (`ErrorEvent`) | Fenster | für jede Ausnahme, die kein Skript fing, und für `reportError` |
  | `unhandledrejection` (`PromiseRejectionEvent`) | Fenster | für ein abgelehntes Promise ohne Handler |

- `error` und `unhandledrejection` am Fenster sind abbrechbar. Bricht ein
  Listener sie ab, kommt nichts in den Bericht der Seite. Wirft ein
  Listener von `error` selbst, kommt diese Ausnahme nur in den Bericht
  (*error reporting mode*).
- Nach jedem Listener eines Ereignisses des Browsers kommt ein
  Microtask-Checkpoint (*clean up after running a callback*). Bei
  `dispatchEvent` aus einem Skript warten die Mikroaufgaben, bis das
  Skript fertig ist.
- `document.currentScript` ist während eines klassischen Skripts sein
  `script`, sonst *null*, auch während eines Moduls.

## Knoten und Baum

- `insertBefore`, `appendChild`, `replaceChild` und `removeChild` prüfen
  wie der DOM Standard (§4.2.3) und werfen `HierarchyRequestError` oder
  `NotFoundError`. `textContent` und `nodeValue` ersetzen Kinder oder
  Daten wie dort beschrieben.
- `createElement` prüft den Namen (`InvalidCharacterError`), schreibt ihn
  in einem HTML-Dokument klein und legt das Element im HTML-Namensraum an.
  Ein `template` bekommt seinen Inhalt gleich mit.
- `title` und `body` lassen sich setzen, wie HTML es sagt, auch der
  `title` eines SVG-Dokuments.
- `prepend`, `append`, `replaceChildren`, `before`, `after` und
  `replaceWith` nehmen Knoten und Zeichenketten; mehrere werden zu einem
  Fragment (*convert nodes into a node*, §4.2.6), dann gilt dieselbe
  Prüfung wie bei `insertBefore`. Ohne Elternknoten tun `before`, `after`,
  `replaceWith` und `remove` nichts. Die sechs Methoden und `remove`
  stehen in @@unscopables ihrer Prototypen ([Unscopable]), also findet
  `with (element) { append }` sie nicht.
- `getElementById` sucht in Baumreihenfolge unter `Document` und
  `DocumentFragment` das erste Element mit der ID, ohne Vorhalten.

## Selektoren

- `querySelector`, `querySelectorAll`, `matches` (auch als
  `webkitMatchesSelector`) und `closest` parsen mit dem Selektorparser aus
  `mb-style` und gleichen mit demselben Code ab wie die Stile der Seite
  (`bindings/selectors.rs`). Was sich nicht parsen lässt, auch ein Präfix
  für einen Namensraum, wirft `SyntaxError`.
- `:scope` ist der Knoten, an dem die Suche beginnt (*scoping root*), bei
  `matches` und `closest` das Element selbst.
- `querySelectorAll` gibt ein festes `NodeList`: Es zeigt den Baum, wie er
  beim Aufruf war, und jeder Aufruf gibt ein neues. Seine Knoten stehen
  in einer Zelle des Heaps von mb-js, also räumt der Garbage Collector es
  mit dem Wrapper ab.

## Sammlungen

- `childNodes` ist ein `NodeList` mit allen Kindern, `children` und die
  Suchen `getElementsByTagName`, `getElementsByTagNameNS` und
  `getElementsByClassName` sind `HTMLCollection`s. Alle leben: Sie zeigen
  immer den Baum, wie er gerade ist.
- Eine Sammlung ist eine Wurzel und ein Filter. Das Fenster hält zu jedem
  Paar genau einen Wrapper, so lange wie die der Knoten. Also ist
  `a.childNodes === a.childNodes`, und dieselbe Suche am selben Knoten
  gibt dieselbe Sammlung, wie in den großen Browsern. Bei
  `getElementsByTagNameNS` ist der leere Namensraum *null*.
- Die Namen einer `HTMLCollection` sind die IDs ihrer Elemente und, im
  HTML-Namensraum, ihre Attribute `name`. Sie sind nicht aufzählbar und
  verdeckt, wo der Prototyp dasselbe Wort hat; `length` bleibt also die
  Zahl, auch wenn ein Element die ID `length` trägt.
- Die Elemente rechnet die Seite aus, wenn ein Skript sie liest, und hält
  die letzten acht Listen vor, solange sich weder Baum noch Attribute
  ändern (`Document::tree_version` in `mb-dom`). Eine Schleife über
  `length` und Indizes geht so nur einmal durch den Baum.
- Was eine Sammlung enthält, rechnet `mb-dom` aus (`filter_elements`,
  `named_items` in `node_api.rs`), auch den Vergleich der Namen im
  HTML-Dokument und die Klassen ohne Groß- und Kleinschreibung im
  Quirks-Modus.

## Schutz vor Seiten

Arbeit am Baum kostet Quote, auch wenn sie in Rust läuft. Sonst könnte ein
Skript mit wenigen Aufrufen an einem tiefen oder breiten Baum die Seite
festhalten oder den Speicher füllen.

- `mb-dom` zählt die Knoten, die ein Algorithmus besuchen wird, in
  Portionen zu 64 und meldet sie dem Binding. Das bezahlt einen
  Arbeitsschritt je 16 Knoten und je 256 kopierte Codeeinheiten. Ist die
  Quote verbraucht, endet die Zählung, bevor der Algorithmus läuft.
- Vor einer Änderung am Baum zählt das Binding die Vorfahren des
  Elternknotens und den Teilbaum des Knotens. Enthält er `option` oder
  `selectedcontent`, kommen die Arbeit der Algorithmen von `select`
  ungefähr dazu.
- Listenerlisten kosten nach der Zahl der Listener und der Länge ihrer
  Arten, ein Versand nach der Länge des Pfads.
- Eine Sammlung auszurechnen kostet wie jeder Durchlauf durch den Baum,
  verglichene Namen und Attribute `class` dazu nach ihrer Länge, ebenso
  die Namen einer `HTMLCollection`. Klassen schlägt die Suche einzeln
  nach, also wächst die Arbeit nicht mit dem Produkt aus gesuchten und
  vorhandenen Klassen. Was vorgehalten ist, kostet nichts.
  Jede neue Sammlung zählt mit 128 Bytes und 2 Bytes je Codeeinheit ihres
  Filters gegen `Scripting::dom_bytes`, denn sie bleibt so lange wie die
  Seite.
- Eine Suche mit Selektoren bezahlt den Weg durch den Baum wie jeder
  Durchlauf, dazu die Arbeit des Abgleichs aus einem eigenen
  `mb_base::Budget`, das so groß ist wie der Rest der Quote
  (`Agent::host_steps_remaining`). Was er verbraucht, zahlt danach die
  Quote; reicht es nicht, ist auch die Quote erschöpft. Der Selektor
  selbst kostet nach seiner Länge.
- Die Methoden aus `ParentNode` und `ChildNode` bezahlen wie
  `appendChild` je eingefügten Knoten; `replaceChildren` zählt dazu den
  Teilbaum des Knotens, `replaceWith` und `remove` den des Knotens, der
  geht.
- Neue Knoten zählen gegen `Scripting::dom_bytes` (`DOM_BYTES` = 256 MiB):
  128 Bytes je Knoten und 2 Bytes je Codeeinheit. Das Dokument gibt keinen
  Knoten frei, also rechnet die Seite nach jedem Algorithmus, der Knoten
  anlegen kann, und nach den Mikroaufgaben des Dokuments ab, was seitdem
  neu ist (`WindowHost::charge_growth`), auch Kopien, die nebenbei
  entstehen, etwa für `selectedcontent`. Was der Parser anlegt, zählt
  nicht; er hat seine eigene Grenze. `cloneNode` prüft vorher, ob die
  Kopie passt. Neue Daten eines Zeichenknotens zählen nur mit dem
  Unterschied zu den alten. Wird es mehr, gibt es `OutOfMemory`, und die
  Seite hält an wie bei einem vollen Heap.

## Was noch fehlt

Mit dem Rest von 17d:

- die Operationen auf Teilen der Daten, `splitText`, `wholeText`,
  `normalize`, `isEqualNode` und `compareDocumentPosition`
- `createElementNS`, `createCDATASection`,
  `createProcessingInstruction`, `importNode` und `adoptNode`
- Skripte, die ein Skript einfügt

Später oder auf anderen Spuren:

- Attribute (`getAttribute`, `setAttribute`, `id`, `className`); wer die
  Algorithmen dafür schreibt, entscheidet Matthias noch
- `moveBefore` aus `ParentNode`, das Knoten verschiebt, ohne sie zu
  entfernen und wieder einzufügen
- Ranges, Traversal, Mutation Observer, `AbortSignal` (Codex). Bis es
  `AbortSignal` gibt, wirft die Option `signal` einen TypeError.
- `rejectionhandled`, das eine schwache Menge der gemeldeten Promises
  braucht
- `new Document()` wirft `NotSupportedError`, bis es mehrere Dokumente je
  Seite gibt; von `ElementCreationOptions` liest `createElement` nur `is`
- Handler als Attribute (`onload`, `onerror` und die übrigen)
- die einzelnen Schnittstellen der HTML-Elemente, Shadow Trees (also
  ändert `composed` noch nichts) und Custom Elements
- Mikroaufgaben des Dokuments selbst (aus `mb-dom`) laufen erst im
  Checkpoint nach der Task, nicht nach jedem Listener
- Die Seite zeichnet nach einer Änderung am Baum noch nicht neu

## Prüfung

- `cargo test -p mb-web dom_tests` prüft mit Seiten aus Skripten: die
  Schnittstellen und ihre Prototypen, einen Wrapper je Knoten, Art, Name
  und Text der Knoten, Daten ändern, Knoten anlegen und verschieben, die
  Fehler bei Änderungen am Baum, `cloneNode`, die Angaben des Dokuments,
  `body` ersetzen, `currentScript`, Listener beim Erfassen und Aufsteigen,
  Anhalten und Entfernen, den Zustand eines Ereignisses, die Ereignisse
  beim Laden und an `script`-Elementen, `error` und `unhandledrejection`
  am Fenster, Fehler beim Melden, Mikroaufgaben zwischen Listenern, die
  Quote an einem tiefen Baum und die Grenze für den Speicher des
  Dokuments, auch mit Kopien für `selectedcontent` und mit ersetzten
  Daten. Dazu die Sammlungen: Indizes, Namen und ihre Deskriptoren,
  Schreiben und Löschen, Iteration, dass sie leben, die Nachbarn unter den
  Elementen, die Suchen nach Namen, Namensraum und Klassen (auch im
  Quirks-Modus), dass das Vorhalten Quote spart und dass neue Sammlungen
  Quote und Speicher kosten. Dazu `getElementById`, Selektoren mit
  `:scope`, festes `NodeList`, `SyntaxError`, `matches` und `closest`,
  die Methoden aus `ParentNode` und `ChildNode` mit Text, Umzug und
  `HierarchyRequestError`, @@unscopables, und dass Suchen Quote kosten.
- `cargo test -p mb-dom node_api` prüft die Algorithmen: Namen von
  Elementen, Textinhalt, `head`, `body` und `title`, den Titel setzen,
  Einfügen, Ersetzen und Entfernen mit ihren Fehlern, das Zusammenfassen
  von Leerraum, die Nummern der Knoten, das Zählen in Portionen, das
  Zählen neuer Knoten, die Filter der Sammlungen, ihre Namen, den
  Zähler für Änderungen, `getElementById` und die Methoden aus
  `ParentNode` und `ChildNode`.
- `cargo test -p mb-js platform` prüft Indizes und Namen in der Laufzeit
  mit einer Testschnittstelle ([m2-bindings-laufzeit.md](m2-bindings-laufzeit.md)).
