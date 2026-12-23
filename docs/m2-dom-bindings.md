# M2: Erste DOM-Bindings und Ereignisse (Schritt 17d)

Seit 17d sehen Skripte das Dokument: Knoten als Objekte, Änderungen am
Baum, lebende Sammlungen und Ereignisse, die der Browser selbst feuert.
Die Bindings stehen in `crates/mb-web/src/bindings/` (`event_target.rs`,
`event.rs`, `node.rs`, `document.rs`, `element.rs`, `character_data.rs`,
`document_fragment.rs`, `document_type.rs`, `collections.rs`,
`parent_node.rs`, `attributes.rs`, seit 18a `event_handlers.rs`, seit
19a `reflect.rs` und `html_element.rs`, seit 19b `attr.rs`,
`associated.rs`, `token_list.rs` und `dataset.rs`, seit 19c
`ui_events.rs`, `markup.rs`, `activation.rs`, `focus.rs` und
`location.rs`, seit 19d `forms.rs`, seit 20a `dom_implementation.rs`
und `dom_parsing.rs`, seit 20c `iframe.rs`, seit 20c-3 `messaging.rs`,
seit 20d-2b `file_api.rs` und `form_data.rs`, seit 21c
`validation.rs`),
die Algorithmen des DOM
Standard, die es im Kern noch nicht gab, in `crates/mb-dom/src/node_api.rs`
und `crates/mb-dom/src/attributes.rs`, seit 19b auch
`crates/mb-dom/src/token_list.rs` und `crates/mb-dom/src/dataset.rs`,
seit 19c `crates/mb-dom/src/serialize.rs` und
`crates/mb-dom/src/interaction.rs`, seit 19d `crates/mb-dom/src/forms.rs`
(Formularbesitzer) und `crates/mb-dom/src/input.rs` (Werte und Auswahl
im Text), seit 20a `crates/mb-dom/src/documents.rs` (mehrere Dokumente),
seit 21c `crates/mb-dom/src/validity.rs` (Prüfung von Formularen)
und die *XML serialization* in `crates/mb-xml/src/serialize.rs`.
Skripte, die ein Skript einfügt, führt `crates/mb-web/src/script/inserted.rs`
aus.
Die Bindings sind von Hand geschrieben, in der Form, die
[m2-bindings-laufzeit.md](m2-bindings-laufzeit.md) für den Generator
beschreibt; sobald Codex' Generator sie ausgibt, ersetzt er sie.

## Was es gibt

| Schnittstelle | Mitglieder |
| --- | --- |
| `EventTarget` | Konstruktor, `addEventListener` (mit `capture`, `once`, `passive`), `removeEventListener`, `dispatchEvent` |
| `Event` | Konstruktor mit `EventInit`, alle Attribute und Konstanten, `composedPath`, `stopPropagation`, `stopImmediatePropagation`, `preventDefault`, `initEvent`, `isTrusted` mit [LegacyUnforgeable] |
| `ErrorEvent`, `PromiseRejectionEvent` | Konstruktoren und Attribute aus HTML |
| `CustomEvent`, `UIEvent`, `FocusEvent`, `MouseEvent`, `WheelEvent`, `KeyboardEvent`, `CompositionEvent`, `TextEvent`, `HashChangeEvent`, `BeforeUnloadEvent` | seit 19c alle Mitglieder mit den alten `init…Event`, Konstruktoren außer bei `TextEvent` und `BeforeUnloadEvent` ([Markup, Ereignisse und Interaktion](#markup-ereignisse-und-interaktion-19c)) |
| `Location` | seit 19c alle Mitglieder außer `ancestorOrigins`, seit 20d-1 mit Navigation ([Navigation](#navigation-20d-1)) |
| `History`, `PageTransitionEvent` | seit 20d-1 alle Mitglieder; `go`, `back` und `forward` kehren nicht zurück ([Navigation](#navigation-20d-1)) |
| `Node` | Konstanten, `nodeType`, `nodeName`, `baseURI`, `isConnected`, `ownerDocument`, `parentNode`, `parentElement`, `childNodes`, `firstChild`, `lastChild`, `previousSibling`, `nextSibling`, `nodeValue`, `textContent`, `getRootNode`, `hasChildNodes`, `normalize`, `cloneNode`, `isEqualNode`, `isSameNode`, `compareDocumentPosition`, `contains`, `insertBefore`, `appendChild`, `replaceChild`, `removeChild`, seit 20a `lookupPrefix`, `lookupNamespaceURI` und `isDefaultNamespace`; seit 22a `getRootNode({composed})` über Shadow Roots hinweg |
| `Document` | seit 20a der Konstruktor und `implementation` ([Mehrere Dokumente](#mehrere-dokumente-20a)); seit 19a `dir`, `fgColor`, `linkColor`, `vlinkColor`, `alinkColor`, `bgColor` ([Spiegelnde Attribute](#spiegelnde-attribute-19a)); `URL`, `documentURI`, `compatMode`, `characterSet`, `charset`, `inputEncoding`, `contentType`, `doctype`, `documentElement`, `readyState`, `title`, `body`, `head`, `currentScript`, `defaultView`, `getElementById`, `getElementsByTagName`, `getElementsByTagNameNS`, `getElementsByClassName`, `createElement`, `createElementNS`, `createDocumentFragment`, `createTextNode`, `createCDATASection`, `createComment`, `createProcessingInstruction`, `importNode`, `adoptNode`, seit 20a `rootElement` aus SVG 2, seit 19c `createEvent`, `location`, `activeElement` und `hasFocus`, seit 19b `createAttribute`, `createAttributeNS`, `images`, `embeds`, `plugins`, `links`, `forms`, `scripts`, `anchors`, `applets` und `getElementsByName`, seit 17f `write`, `writeln`, `open` und `close` ([m2-ereignisschleife.md](m2-ereignisschleife.md#documentwrite-17f), [`open` und `close`](m2-ereignisschleife.md#documentopen-und-close-17f)), dazu aus `ParentNode` alles außer `moveBefore`; seit 22b die statische Methode `parseHTMLUnsafe()` ([Deklarative Shadow Roots](#deklarative-shadow-roots-22b)) |
| `DOMImplementation`, `XMLDocument` | seit 20a alle Mitglieder |
| `DOMParser`, `XMLSerializer` | seit 20a alle Mitglieder ([DOMParser und XMLSerializer](#domparser-und-xmlserializer-20a)) |
| `DocumentType` | `name`, `publicId`, `systemId`, die Methoden aus `ChildNode` |
| `DocumentFragment` | Konstruktor, `getElementById`, aus `ParentNode` alles außer `moveBefore` |
| `ShadowRoot` | seit 22a `mode`, `delegatesFocus`, `slotAssignment`, `clonable`, `serializable`, `host`, `innerHTML`, `activeElement`; `attachShadow()` und `shadowRoot` an `Element` ([Shadow Trees](#shadow-trees-22a)); seit 22b `onslotchange`, `getHTML()` und `setHTMLUnsafe()` ([Deklarative Shadow Roots](#deklarative-shadow-roots-22b)) |
| `HTMLSlotElement` | seit 19a `name`, seit 22b `assignedNodes`, `assignedElements` und `assign` ([Slots](#slots-22b)) |
| `Element`, `HTMLElement` | `namespaceURI`, `prefix`, `localName`, `tagName`, `id`, `className`, seit 19a `slot`, seit 19c `innerHTML`, `outerHTML`, `insertAdjacentHTML`, `insertAdjacentElement` und `insertAdjacentText`, seit 19b `classList`, `attributes`, `getAttributeNode`, `getAttributeNodeNS`, `setAttributeNode`, `setAttributeNodeNS`, `removeAttributeNode`, `hasAttributes`, `getAttributeNames`, `getAttribute`, `getAttributeNS`, `setAttribute`, `setAttributeNS`, `removeAttribute`, `removeAttributeNS`, `toggleAttribute`, `hasAttribute`, `hasAttributeNS`, `closest`, `matches`, `webkitMatchesSelector`, `getElementsByTagName`, `getElementsByTagNameNS`, `getElementsByClassName`, aus `ParentNode` alles außer `moveBefore`, `previousElementSibling`, `nextElementSibling`, die Methoden aus `ChildNode`, seit 22a `attachShadow()` und `shadowRoot`, seit 22b `assignedSlot`, `getHTML()` und `setHTMLUnsafe()` |
| `HTMLElement` | seit 19a `title`, `lang`, `translate`, `dir`, `hidden`, `inert`, `accessKey`, `popover`, `enterKeyHint`, `inputMode`, `autofocus`, `tabIndex`, seit 19b `dataset`, seit 19c `click`, `focus` und `blur` |
| 67 weitere Schnittstellen der HTML-Elemente | seit 19a von `HTMLAnchorElement` bis `HTMLVideoElement` mit ihren spiegelnden Attributen, dazu `text` an `a`, `title` und `script`, `async` und `HTMLScriptElement.supports()`, `href` an `base`, HTMLHyperlinkElementUtils an `a` und `area` ([Spiegelnde Attribute](#spiegelnde-attribute-19a)); seit 19b `relList` an `a`, `area`, `form` und `link`, `sizes` an `link`, `blocking` an `link`, `script` und `style`, `sandbox` an `iframe` und `htmlFor` an `output`; seit 19c `checked` und `indeterminate` an `input` |
| `Attr`, `NamedNodeMap` | seit 19b alle Mitglieder ([Attr, DOMTokenList und dataset](#attr-domtokenlist-und-dataset-19b)) |
| `DOMTokenList`, `DOMStringMap` | seit 19b alle Mitglieder |
| `HTMLTemplateElement` | `content`, seit 19a die Attribute für deklarative Shadow Roots, seit 22b auch `shadowRootSlotAssignment` |
| `HTMLBodyElement`, `HTMLFrameSetElement` | seit 18a die Handler aus WindowEventHandlers, seit 19a die veralteten Attribute |
| `Window`, `Document`, `HTMLElement` | seit 18a die Handler aus GlobalEventHandlers, am Fenster auch WindowEventHandlers, am Dokument `onreadystatechange` und `onvisibilitychange` ([Ereignishandler](#ereignishandler-18a)) |
| `CharacterData` | `data`, `length`, `substringData`, `appendData`, `insertData`, `deleteData`, `replaceData`, `previousElementSibling`, `nextElementSibling`, die Methoden aus `ChildNode` |
| `Text` | Konstruktor, `splitText`, `wholeText`, seit 22b `assignedSlot` |
| `Comment` | Konstruktor |
| `CDATASection`, `ProcessingInstruction` | `target` bei `ProcessingInstruction` |
| `NodeList` | `length`, `item`, Indizes, `iterable<Node>`; lebend oder fest |
| `HTMLCollection` | `length`, `item`, `namedItem`, Indizes und Namen (nicht aufzählbar), @@iterator |
| `HTMLFormElement`, `HTMLInputElement`, `HTMLButtonElement`, `HTMLSelectElement`, `HTMLOptionElement`, `HTMLTextAreaElement`, `HTMLOutputElement`, `HTMLFieldSetElement`, `HTMLLegendElement`, `HTMLLabelElement`, `HTMLObjectElement`, `HTMLProgressElement`, `HTMLMeterElement` | seit 19d die Mitglieder mit eigenem Verhalten bis auf `files`, `list` und `showPicker()`; der Konstruktor `Option` ([Formulare](#formulare-19d)); seit 21c `willValidate`, `validity`, `validationMessage`, `checkValidity()`, `reportValidity()` und `setCustomValidity()` ([Prüfung von Formularen](#prüfung-von-formularen-21c)); seit 21c-2 `valueAsNumber`, `valueAsDate`, `stepUp()` und `stepDown()` ([Zahlen und Daten an `input`](#zahlen-und-daten-an-input-21c-2)) |
| `HTMLFormControlsCollection`, `RadioNodeList`, `HTMLOptionsCollection`, `SubmitEvent` | seit 19d alle Mitglieder bis auf den Setter für Indizes an `HTMLOptionsCollection` |
| `Window` | dazu `EventTarget` als Elternschnittstelle und `document` mit [LegacyUnforgeable], seit 19c `event` und `location`, seit 20a `HTMLDocument` als anderer Name für `Document` ([LegacyWindowAlias]), seit 20b die benannten Elemente ([Benannte Elemente am `window`](#benannte-elemente-am-window-20b)), seit 20c `frames`, `length`, `top`, `parent` und `frameElement` ([Fenster und Frames](#fenster-und-frames-20c)), seit 20d-1 `history` |
| `HTMLIFrameElement` | seit 20c `contentDocument`, `contentWindow` und `getSVGDocument()` |
| `Blob`, `File`, `FormData`, `FormDataEvent` | seit 20d-2b alle Mitglieder außer `Blob.stream()` ([FormData, Blob und File](#formdata-blob-und-file-20d-2b)) |
| `URL`, `URLSearchParams` | seit 21a alle Mitglieder außer `createObjectURL` und `revokeObjectURL`, `webkitURL` als anderer Name für `URL` ([URL und URLSearchParams](#url-und-urlsearchparams-21a)) |
| `TextEncoder`, `TextDecoder` | seit 21b alle Mitglieder ([TextEncoder und TextDecoder](#textencoder-und-textdecoder-21b)) |
| `ValidityState` | seit 21c alle Mitglieder ([Prüfung von Formularen](#prüfung-von-formularen-21c)) |
| `ElementInternals`, `CustomStateSet` | seit 22d-1 `shadowRoot`, `states` und ARIAMixin ohne die vorläufigen Attribute, `CustomStateSet` mit `setlike<DOMString>`; `attachInternals()` an `HTMLElement` ([ElementInternals](#elementinternals-22d-1)); seit 22d-2a `setFormValue()`, `form` und `labels` ([Formularzugeordnete Custom Elements](#formularzugeordnete-custom-elements-22d-2a)); seit 22d-2b `setValidity()`, `willValidate`, `validity`, `validationMessage`, `checkValidity()` und `reportValidity()` ([Gültigkeit](#gültigkeit-formularzugeordneter-custom-elements-22d-2b)) |

## Wrapper

- Jeder Knoten hat je Seite höchstens einen Wrapper. Das Fenster merkt
  sie sich nach der Nummer des Knotens, also ist `document.body ===
  document.body`. Die drei Plätze des Plattformobjekts tragen die Nummer
  des Knotens, die Liste der Listener und die Generation (§4.5 in
  [architektur.md](architektur.md)). Bis auf Weiteres lebt ein Wrapper so
  lange wie der Realm (Entscheidung vom 1.12.2026).
- Objekte, die zu einem Element gehören und immer dieselben sind
  ([SameObject]: `attributes`, jede `DOMTokenList`, `dataset`), hält das
  Fenster seit 19b je Element und Art einmal (`bindings/associated.rs`),
  wie die Wrapper der Knoten so lange wie den Realm. Ihr erster Platz ist
  der Wrapper des Elements. Jedes neue zählt mit 128 Bytes gegen
  `Scripting::dom_bytes`.
- Die Schnittstelle folgt der Art des Knotens. Seit 19a hat jedes Element
  im HTML-Namensraum die Schnittstelle aus dem Index der Elemente in HTML
  (*element interface*, `html_element::html_interface`): `h1` bis `h6`
  `HTMLHeadingElement`, `listing` und `xmp` `HTMLPreElement`, die
  veralteten aus HTML §16.3 `HTMLElement` oder `HTMLUnknownElement`, ein
  gültiger Name eines Custom Elements `HTMLElement` und jeder andere
  unbekannte Name `HTMLUnknownElement`. Jedes übrige Element ist ein
  `Element`.
- Die Seite und das Fenster teilen sich das Dokument. Ein Binding leiht es
  nur kurz und nie, während JavaScript läuft (RS-10).

## Ereignisse

- Der Versand folgt dem DOM Standard (Abschnitt 2.9): Pfad vom Ziel über
  die Vorfahren zum Dokument und zum Fenster, außer bei `load`, dann
  Erfassen, Ziel und Aufsteigen. Ein Listener ist eine Funktion oder ein
  Objekt mit `handleEvent`. `isTrusted` ist nur für Ereignisse des
  Browsers wahr. Seit 22a geht der Pfad von einem Shadow Root zu seinem
  Host, wenn das Ereignis *composed* ist, mit *retarget* für Ziel und
  `relatedTarget` ([Shadow Trees](#shadow-trees-22a)), seit 22b von einem
  zugeordneten Knoten zuerst zu seinem Slot ([Slots](#slots-22b)).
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
  | `input`, `change` | Checkbox oder Radio, steigen auf | seit 19c nach einem `click`, das sie umschaltet, wenn das Element im Dokument ist |
  | `blur`, `focusout`, `focus`, `focusin` (`FocusEvent`) | altes und neues Element; `focusout` und `focusin` steigen auf | seit 19c, wenn `focus()` oder `blur()` den Fokus wechselt |
  | `hashchange` (`HashChangeEvent`) | Fenster | seit 19c in einer Task nach dem Sprung zu einem anderen Fragment |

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

## Ereignishandler (18a)

Seit Schritt 18a gibt es die Ereignishandler als IDL-Attribute (HTML,
Abschnitt 8.1.8.1), in `bindings/event_handlers.rs`, seit 18b auch als
Inhaltsattribute wie `<body onload="…">`
([unten](#handler-aus-inhaltsattributen-18b)).

- Die Namen stehen wie in `html.idl` aus webref: 97 in GlobalEventHandlers
  (mit den Erweiterungen aus CSS Animations, CSS Transitions, Pointer
  Events und der Selection API) an `Window`, `Document` und
  `HTMLElement`, 18 in WindowEventHandlers an `Window`, `HTMLBodyElement`
  und `HTMLFrameSetElement`, dazu `onreadystatechange` mit
  [LegacyLenientThis] und `onvisibilitychange` am Dokument. Die Handler
  für Berührungen und Gamepads fehlen, wie auf dem Desktop.
- Die Attribute kommen über `Interface::mixin_attributes` aus mb-js. Jede
  Schnittstelle hat ihre eigene Tabelle eines Mixins, deren Getter und
  Setter generisch über Ort und Index des Namens sind; sie prüfen die
  Marke ihrer Schnittstelle.
- Ein Handler ist ein Listener in der Liste seines Ziels mit dem Flag
  `HANDLER`; am Platz des Callbacks steht sein Wert. Der erste Wert hängt
  den Listener an (passiv nach *default passive value*), ein neuer Wert
  behält seine Stelle, *null* oder ein Wert, der kein Objekt ist, nimmt
  ihn heraus. `removeEventListener` erreicht ihn nicht, und derselbe
  Callback darf zusätzlich ein Listener sein. `document.open()` löscht
  Handler mit den übrigen Listenern.
- An `body` und `frameset` gehören WindowEventHandlers und `onblur`,
  `onerror`, `onfocus`, `onload`, `onresize` und `onscroll` dem Fenster
  (*determine the target of an event handler*), auch an einem `body`,
  der nicht im Dokument steht. Seit 20a gilt das nur im Dokument des
  Fensters: In einem Dokument ohne Browsing-Kontext haben diese Handler
  kein Ziel, der Getter gibt *null*, und der Setter tut nichts.
- Beim Versand ruft der Handler seinen Wert mit dem Ziel als `this` und dem
  Ereignis auf (*event handler processing algorithm*). Ein Objekt, das
  sich nicht aufrufen lässt, tut nichts ([LegacyTreatNonObjectAsNull]).
  *false* als Ergebnis bricht ein abbrechbares Ereignis ab. Ein
  `ErrorEvent` namens `error` am Fenster bekommt `onerror` mit fünf
  Argumenten (`message`, `filename`, `lineno`, `colno`, `error`), und dort
  bricht *true* ab; dann kommt nichts in den Bericht. `beforeunload` gibt
  es noch nicht.

### Handler aus Inhaltsattributen (18b)

- Ein Attribut ohne Namensraum an einem HTML-Element, dessen Name ein
  Handler aus GlobalEventHandlers ist, an `body` und `frameset` auch aus
  WindowEventHandlers, setzt den Wert des Handlers auf einen rohen Handler
  (*internal raw uncompiled handler*) und aktiviert ihn; entfernt, wird
  der Handler deaktiviert. Das Ziel bestimmt sich wie beim IDL-Attribut,
  `<body onload>` gehört also dem Fenster.
- Wann das geschieht: Setzt, ändert oder entfernt ein Skript das Attribut
  (`setAttribute`, `setAttributeNS`, `removeAttribute`,
  `toggleAttribute` und Verwandte), sofort. Steht es schon da, wenn das
  Element seinen ersten Wrapper bekommt (Parser, `document.write()`,
  `cloneNode()`), dann; vorher konnte niemand einen Listener anhängen, die
  Reihenfolge ist also dieselbe wie beim Setzen. Was der Parser an `body`
  und `frameset` für das Fenster setzt oder bei einem zweiten `<html>`
  oder `<body>` hinzufügt, gilt, bevor nach dem Parser wieder JavaScript
  läuft. Welche Handler aus Attributen von `html`, `body` und `frameset`
  schon gelten, hält der Host fest; `document.open()` vergisst es. Hat
  ein Element mit solchen Attributen beim Löschen durch `document.open()`
  noch keinen Wrapper, merkt sich der Host das Element: Mit dem ersten
  Wrapper gelten seine Attribute dann nicht wieder, nur eines, das danach
  gesetzt wird.
- Übersetzt wird erst, wenn jemand den Wert braucht: der Getter oder der
  Versand, wenn der Handler an der Reihe ist (*getting the current value
  of the event handler*). mb-js liefert dafür `compile_event_handler`
  ([Laufzeit](m2-bindings-laufzeit.md)): Der Quelltext ist `function
  onclick(event) {`, Zeilenumbruch, Rumpf, Zeilenumbruch, `}`, bei
  `onerror` am Fenster mit fünf Parametern (`event`, `source`, `lineno`,
  `colno`, `error`). Der Rumpf wird erst allein gelesen und kann nicht aus
  der Funktion hinausreichen. Strikt ist sie nur mit `"use strict"`.
- Der Bereich eines Handlers an einem Element ist wie mit `with`:
  innen das Element, dann sein Formularbesitzer, dann das Dokument, dann
  die globale Umgebung; @@unscopables zählt. Der Formularbesitzer ist bei
  `button`, `fieldset`, `img`, `input`, `object`, `output`, `select` und
  `textarea` mit Attribut `form` das erste Element mit dieser ID, wenn es
  ein `form` ist, sonst das nächste `form` darüber (ohne den Zeiger des
  Parsers auf das offene Formular). Ein Handler des Fensters, etwa
  `<body onload>`, sieht nur die globale Umgebung.
- Lässt sich der Rumpf nicht lesen, wird der Wert *null*, der Listener
  behält seine Stelle, und ein SyntaxError wird gemeldet, im `ErrorEvent`
  mit der URL des Dokuments als `filename`, Zeile und Spalte 0. Das
  geschieht nur einmal; danach ist der Wert einfach *null*.
- Abweichungen: Die Funktion hat den Namen des Handlers als `name`, wie in
  Chrome und Firefox; die Spezifikation setzt keinen. Handler an SVG- und
  MathML-Elementen fehlen noch, ebenso die Zeile des Attributs. Eine Seite
  ohne `script` bekommt JavaScript, wenn `body` Handler des Fensters hat.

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
- `createElementNS` teilt den Namen mit *validate and extract* (§1.6) am
  ersten „:“ und prüft Präfix, lokalen Namen und Namensraum
  (`InvalidCharacterError`, `NamespaceError`). Ein Namensraum außerhalb
  von Infra bekommt im Dokument eine Nummer.
- `createCDATASection` wirft in einem HTML-Dokument `NotSupportedError`,
  `createProcessingInstruction` prüft das Ziel gegen `Name` aus XML
  (`mb_xml::is_name`) und beide die Folge, die den Knoten beenden würde.
- `importNode` kopiert wie `cloneNode` in das Dokument, mit `true`, `{}`
  oder *null* samt Teilbaum, mit `{ selfOnly: true }` ohne. `adoptNode`
  löst den Knoten aus seinem Elternknoten und gibt ihn samt Teilbaum dem
  Dokument (seit 20a); den Inhalt eines `template` gibt es unverändert
  zurück. Ein Dokument wirft bei beiden `NotSupportedError`.
- `substringData`, `appendData`, `insertData`, `deleteData` und
  `replaceData` gehen über *replace data* (§4.10) und werfen hinter dem
  Ende `IndexSizeError`. `splitText` setzt den Rest in einen neuen
  Textknoten dahinter, `wholeText` liest die Textknoten daneben mit,
  `normalize` entfernt leere und legt benachbarte Textknoten zusammen.
- `isEqualNode` vergleicht beide Bäume (*equals*, §4.4), die Attribute
  unabhängig von ihrer Reihenfolge. `compareDocumentPosition` gibt für
  getrennte Bäume *disconnected* und *implementation specific* mit einer
  Richtung nach der Nummer der Knoten, die sich nicht ändert.

## Eingefügte Skripte

Ein `script`, das ein Skript ins Dokument bringt, läuft wie in HTML
(Abschnitt 4.12.1.1). Das Dokument hält dafür je `script` die Merkmale
*already started*, *parser-inserted* und *force async*
(`mb_dom::ScriptFlags`); der HTML-Parser setzt sie an jedem `script`, das
er anlegt, beim Fragment-Parsen als schon gestartet, und der XML-Parser
ebenso.

- Die *post-connection steps* eines `script`, das kein Parser gerade
  einfügt, und seine *children changed steps*, wenn es im Dokument ist,
  merkt sich das Dokument nur (`Document::take_scripts_to_prepare`), denn
  `mb-dom` kann kein JavaScript ausführen. Jedes Binding, das den Baum
  oder Daten ändert, bereitet die gemerkten Skripte gleich danach vor
  (`finish_mutation` in `bindings/node.rs`), noch bevor es zurückkehrt.
  Ein `src`, das `setAttribute` an einem `script` im Dokument setzt,
  bringt dieselben Schritte; ein neues `async` macht *force async*
  falsch.
- Ein eingebettetes klassisches Skript läuft sofort, mitten im Aufruf,
  der es einfügte, mit dem Element als `document.currentScript`. Fügt es
  selbst Skripte ein, laufen die in seinem Aufruf, vor den übrigen aus
  dem äußeren. Eine Ausnahme darin kommt als `error` an das Fenster und
  endet nur dieses Skript; eine verbrauchte Quote und voller Speicher
  enden auch das Skript außen. Danach kommt kein Microtask-Checkpoint,
  denn es läuft noch JavaScript.
- Externe Skripte und Module laufen in einer eigenen Task, die das
  Ereignis `load` aufhält; ein externes bekommt danach `load` am Element.
  Weil Dateien sofort geladen sind, ist die Reihenfolge der Warteschlange
  auch die der *list of scripts that will execute in order as soon as
  possible*. Eine Importmap gilt sofort, ein leeres oder falsches `src`
  bringt `error` in einer eigenen Task.
- Was gestartet ist, läuft nicht noch einmal, auch nicht nach Entfernen
  und Einfügen; eine Kopie übernimmt *already started*. Ein `script` in
  einem `template` hat der Parser vorbereitet, als es außerhalb des
  Dokuments war, also läuft es, wenn es oder eine Kopie ins Dokument
  kommt (`template.content`).
- Das Beispiel des Standards gilt: Entfernt das erste von zwei zugleich
  eingefügten Skripten das zweite, läuft das zweite nicht.
- Kopien, die die Mikroaufgaben des Dokuments einfügen (`selectedcontent`),
  bereitet die Ereignisschleife nach ihnen vor, ohne eigenen Checkpoint;
  ihre Mikroaufgaben warten auf den nächsten. An den Pausen des Parsers
  tut das die Seite. Die *post-connection steps* von `option` und
  `selectedcontent` laufen weiter gleich in `mb-dom`, also vor Skripten,
  die derselbe Aufruf einfügt, auch wenn sie im Baum später stehen.

## Attribute

Die Methoden für Attribute an `Element` (DOM §4.9) setzen sich aus den
Algorithmen in `mb-dom/src/attributes.rs` zusammen, die Bindings stehen in
`bindings/attributes.rs`.

- *get an attribute by name* sucht in einem HTML-Dokument an einem
  Element aus HTML nach dem Namen in ASCII-Kleinbuchstaben
  (`Document::attribute_lookup_name`); so legen auch `setAttribute` und
  `toggleAttribute` neue Attribute an. Beide prüfen den Namen wie einen
  lokalen Namen und werfen sonst `InvalidCharacterError`;
  `setAttributeNS` nimmt *validate and extract* aus `node_api.rs`.
- *get an attribute by namespace and local name* vergleicht die URL des
  Namensraums, ohne einen neuen anzulegen; der leere Namensraum ist
  keiner. Erst ein neues Attribut mit Namensraum legt ihn an und zahlt
  dafür wie `createElementNS`.
- *change*, *append* und *remove an attribute* führen *handle attribute
  changes* aus: einen Eintrag im Journal (aufeinanderfolgende Änderungen
  desselben Elements ergeben einen), eine neue Version des Baums, damit
  Sammlungen neu rechnen, und die *attribute change steps* aus HTML für
  Attribute ohne Namensraum (`option` mit `selected` und `disabled`,
  `script` mit `async` und `src`). An einem *custom* Element meldet es
  die Änderung für `attributeChangedCallback` (22c-2). Mutation Records
  gibt es noch nicht.
- `id` und `className` spiegeln `id` und `class` (*reflect*).
- `toggleAttribute` mit `undefined` als `force` verhält sich wie ohne
  (WebIDL, fehlendes optionales Argument).

### Spiegelnde Attribute (19a)

Die meisten IDL-Attribute der HTML-Elemente spiegeln ein Inhaltsattribut
ohne Namensraum (HTML §2.6.1, *reflect*). `bindings/reflect.rs` hat dafür
eine Mechanik: Je Schnittstelle steht in `html_element.rs` eine Tabelle aus
IDL-Name, Inhaltsattribut und Art, in der Reihenfolge der IDL. Das Makro
`reflect!` macht daraus Getter und Setter, die erst die Marke der
Schnittstelle prüfen und dann `reflect::get` und `reflect::set` rufen.
Die Tabellen sind von Hand geschrieben (Entscheidung vom 5.12.2026); der
Generator aus `mb-webidl` kann sie später aus `[Reflect]` erzeugen.

- `DOMString` gibt den Wert oder die leere Zeichenkette,
  `[LegacyNullToEmptyString]` schreibt für *null* die leere.
- Ein `USVString`, der eine URL spiegelt (`src`, `href`, `cite` …), löst
  gegen die Basis des Dokuments in seiner Kodierung auf; lässt sich der
  Wert nicht lesen, kommt er selbst zurück. `action` und `formAction`
  geben ohne Wert die URL des Dokuments.
- `boolean` sagt, ob es das Attribut gibt.
- `long` und `unsigned long` lesen nach den Regeln für ganze Zahlen (HTML
  §2.3.4.1) mit Vorgabewert, auch *limited to only non-negative numbers*
  (negativ wirft `IndexSizeError`, Vorgabe −1), *only positive numbers*
  (0 wirft), *with fallback* und *clamped to the range* (`colSpan`,
  `rowSpan`, `span`). Werte über 2^31 − 1 schreiben den Vorgabewert.
- Aufgezählte Attribute geben das kanonische Schlüsselwort ihres
  Zustands, mit Vorgaben für ein fehlendes, ungültiges und leeres Attribut
  (*limited to only known values*); `crossOrigin` und `popover` sind
  `DOMString?`, *null* entfernt dort das Attribut.

Eigenes Verhalten haben `hidden` (`"until-found"`, sonst wie
`(boolean or unrestricted double or DOMString)?`), `translate` (geerbt
vom Elternelement), `tabIndex` (ohne Wert 0 für `a`, `area`, `button`,
`frame`, `iframe`, `input`, `object`, `select`, `textarea` und das erste
`summary` eines `details`, sonst −1), `text` an `title` und `script`
(*child text content*) und an `a` (*descendant text content*), `async`
mit *force async*, die statische Operation `HTMLScriptElement.supports()`
(`classic`, `module`, `importmap`), `href` an `base` (gegen die URL des
Dokuments) und HTMLHyperlinkElementUtils an `a` und `area`: Die Teile
der URL ändern sie mit den Settern aus `mb-url` und schreiben sie nach
`href` zurück, außer wenn HTML vorher abbricht (`username`, `password`
und `port`, wenn die URL sie nicht haben kann, etwa bei `file:`; `host`,
`hostname` und `pathname` bei undurchsichtigem Pfad): Dann bleibt das
Attribut, wie es ist, auch relativ. `toString()` gibt `href`. Am Dokument spiegeln `dir` das
`html`-Element und `fgColor`, `linkColor`, `vlinkColor`, `alinkColor`
und `bgColor` das `body`-Element; ohne sie ist der Wert leer, und Setzen
tut nichts.

Was die Elemente außer ihren Attributen tun, kommt mit späteren
Teilen: `value`, `checked` und Formulare (19d), Laden von Bildern und
Medien, Maße aus dem Layout (`width` an `img` und `input`), `meter` und
`progress` mit Zahlen vom Typ `double`, `nonce` mit seinem internen Feld,
`autocomplete`, `loading` an Medien und `type` und `hreflang` an `area`,
die WPT prüft, HTML aber nicht kennt.

### Attr, DOMTokenList und dataset (19b)

- **`Attr`** ist ein Knoten (`NodeKind::Attribute`), aber die Attribute
  eines Elements bleiben in dessen Liste. Ein `Attr` entsteht erst, wenn
  ein Skript es verlangt (`attributes`, `getAttributeNode`), und hängt
  über eine Tabelle (Element, Namensraum, lokaler Name) an seinem
  Attribut; danach ist es immer dasselbe. Angehängt liest es den Wert des
  Elements, und `value`, `nodeValue` und `textContent` ändern das Attribut
  wie `setAttribute`. Beim Entfernen oder Ersetzen löst es sich und
  behält den letzten Wert. `setAttributeNode` wirft
  `InUseAttributeError` für ein `Attr` an einem anderen Element und tritt
  bei gleichem Namen an die Stelle des alten. `compareDocumentPosition`
  ordnet `Attr` am selben Element nach der Liste und eines am Vorfahren
  vor dessen Nachkommen; Kopie und *equals* vergleichen Namensraum, Namen
  und Wert. `createAttribute` schreibt in HTML-Dokumenten klein.
- **`NamedNodeMap`** rechnet bei jedem Zugriff mit der Liste, wie sie
  gerade ist. Ihre Namen sind die *qualified names* ohne doppelte, an
  einem HTML-Element ohne die mit großen ASCII-Buchstaben, die
  `getNamedItem` nie fände; sie sind nicht aufzählbar.
- **`DOMTokenList`** hat keine eigene Kopie der Wörter: Jeder Zugriff
  zerlegt den Wert des Attributs neu (*ordered set parser*), und jede
  Änderung schreibt ihn mit Leerzeichen verbunden zurück (*update
  steps*), außer ohne Attribut und ohne Wörter. `add`, `remove`,
  `toggle` und `replace` wandeln erst alle Argumente um und prüfen dann
  (`SyntaxError` für leer, `InvalidCharacterError` für Leerraum; bei
  `replace` erst beide auf leer). `supports()` kennt an `a`, `area` und
  `form` `noopener`, `noreferrer` und `opener` (dieser Browser öffnet
  keine weiteren Fenster), an `link` nur `alternate` und `stylesheet`,
  die die Seite verarbeitet, bei `blocking` `render` und bei `sandbox`
  die Schlüsselwörter aus HTML; `classList`, `sizes` und `htmlFor` haben
  keine und werfen einen TypeError. Die Setter mit [PutForwards=value]
  lesen die Liste mit [[Get]] und setzen `value` mit [[Set]], so dass
  überschriebene Eigenschaften wirken (WebIDL §3.7.6).
- **`dataset`** steht an `HTMLElement` (SVG- und MathML-Elemente haben
  hier noch keine eigene Schnittstelle). Seine Namen sind die Attribute
  ohne Namensraum, die mit `data-` beginnen und keine großen
  ASCII-Buchstaben haben; `-x` wird `X`. `DOMStringMap` hat dafür den
  benannten Setter und Löscher, den die Laufzeit seit 19b kennt
  ([m2-bindings-laufzeit.md](m2-bindings-laufzeit.md)), und
  [LegacyOverrideBuiltIns]: Ein Attribut `data-to-string` verdeckt
  `toString`. Der Setter wandelt den Wert um und wirft dann `SyntaxError`
  für `-` vor einem kleinen Buchstaben und `InvalidCharacterError` für
  einen ungültigen Namen.

### Markup, Ereignisse und Interaktion (19c)

- **Markup lesen.** `innerHTML` und `outerHTML` serialisieren mit dem
  *HTML fragment serialization algorithm* (`mb_dom::serialize`) ohne
  Rekursion. Skripte gelten als aktiviert, der Text in `noscript` kommt
  also roh heraus.
- **Markup schreiben.** Die Setter und `insertAdjacentHTML` parsen mit
  dem Fragment-Parser aus `mb-html` (`FragmentParser`) im Kontext des
  Elements, bei `outerHTML`, `beforebegin` und `afterend` im Kontext des
  Elternknotens; ist der kein Element oder `html` in einem HTML-Dokument,
  ist der Kontext ein neues `body`. Skripte im geparsten Markup gelten als
  schon gestartet und laufen nie. `innerHTML` an einem `template` ersetzt
  die Kinder seines Inhalts. `outerHTML` tut ohne Elternknoten nichts und
  wirft unter dem Dokument `NoModificationAllowedError`;
  `insertAdjacentHTML` wirft das für eine Stelle außerhalb, wenn der
  Elternknoten fehlt oder das Dokument ist. Eine unbekannte Stelle wirft
  `SyntaxError`, auch bei `insertAdjacentElement` und
  `insertAdjacentText`, die ohne Elternknoten nichts einfügen. In
  XML-Dokumenten werfen die Getter und Setter `NotSupportedError`, denn es
  fehlen *XML serialization* und der Fragment-Parser für XML.
- **Ereignisse aus Skripten.** `CustomEvent`, die Ereignisse aus UI Events
  und CSSOM View, `HashChangeEvent` und seit 20c-3 `MessageEvent` haben
  Konstruktoren mit ihren Wörterbüchern und die alten `init…Event`, die
  während des Versands nichts ändern. Ihre Felder liegen in derselben
  Zelle wie die von `Event`.
  Ohne Layout ist `pageX` gleich `clientX`, `offsetX` ebenso.
  `document.createEvent()` kennt die Namen aus dem DOM Standard ohne
  Rücksicht auf Groß- und Kleinschreibung bis auf die Schnittstellen, die
  es noch nicht gibt (`DeviceMotionEvent`, `DeviceOrientationEvent`,
  `DragEvent`, `StorageEvent`, `TouchEvent`); für sie wirft es
  `NotSupportedError` wie für unbekannte Namen. `window.event`
  ist das Ereignis, das gerade ein Listener bekommt (*current event*),
  sonst *undefined*.
- **`click()` und Aktivierung.** `click()` schickt ein `MouseEvent`
  `click` mit `detail` 1, das aufsteigt, abbrechbar und *composed* ist,
  aber nicht *trusted*; an einem deaktivierten Formularelement tut es
  nichts, und während es läuft, tut ein weiteres `click()` am selben
  Element nichts. Jedes `click` als `MouseEvent`, auch aus
  `dispatchEvent`, aktiviert das Ziel oder, wenn es aufsteigt, den
  ersten Vorfahren mit Aktivierungsverhalten (DOM §2.9). Vor den
  Listenern schaltet eine Checkbox um und verliert `indeterminate`, ein
  Radio wird gewählt und die anderen seiner Gruppe abgewählt. Danach
  kommen `input` und `change`; wurde das Ereignis abgebrochen, kommt der
  alte Zustand zurück. Ein Link `a` oder `area` springt zu einem Fragment
  desselben Dokuments, wenn sein `target` leer, `_self`, `_parent` oder
  `_top` ist; jedes andere Ziel tut noch nichts. Schaltflächen haben ein
  Aktivierungsverhalten, das nichts tut, damit ein Link um sie herum
  nicht folgt.
- **`checked`.** Ein `input` merkt sich `checked`, ob es *dirty* ist und
  `indeterminate` (`mb_dom::html::State::Input`). Solange ein Skript oder
  ein Klick `checked` nicht gesetzt hat, folgt es dem Attribut; eine
  Kopie übernimmt beides. Die Gruppe eines Radios sind die anderen Radios
  mit demselben nicht leeren `name` im selben Baum und mit demselben
  Formular, das hier ungefähr bestimmt wird: über das Attribut `form`,
  wenn das Element im Dokument ist, sonst das nächste `form` darüber.
- **Fokus.** `focus()` wechselt zu einem fokussierbaren Element
  (`mb_dom::Document::is_focusable_area`): im Dokument, nicht unter einem
  Vorfahren mit `inert` oder `hidden`, nicht deaktiviert und kein
  verstecktes `input`, mit gültigem `tabindex` oder von seiner Art her
  (`a` und `area` mit `href`, Formularelemente, `iframe`, das `summary`
  seines `details`, `audio` und `video` mit `controls`, bearbeitbare
  Wurzeln, SVG-`a` mit `href`). Der Wechsel schickt `blur` und
  `focusout` an das alte Element und `focus` und `focusin` an das neue,
  jeweils mit dem anderen als `relatedTarget` und dem Fenster als
  `view`. Während `blur` und `focusout` ist wie in den Browsern schon der
  Viewport fokussiert, ein `blur()` dort tut also nichts. Während der Wechsel zu einem Element läuft, tut ein weiteres
  `focus()` daran nichts. `blur()` gibt den Fokus an den Viewport.
  Wird das fokussierte Element entfernt, deaktiviert oder versteckt, ist
  ohne Ereignisse wieder der Viewport fokussiert. `activeElement` ist das
  fokussierte Element, sonst `body` oder das Wurzelelement. `FocusOptions`
  werden gelesen, wirken aber ohne Layout nicht.
- **`location`.** Fenster und Dokument geben dasselbe `Location`, das
  jedes Mal die URL des Dokuments liest. Setzen von `location`, `href`,
  `assign()`, `replace()` und den Teilen navigiert, aber bisher nur zu
  einem Fragment desselben Dokuments: Die URL des Dokuments ändert sich,
  `document.URL` und `baseURI` folgen, und hat sich das Fragment
  geändert, kommt in einer eigenen Task `hashchange` mit alter und neuer
  URL. Eine URL, die sich nicht lesen lässt, und ein ungültiges Schema
  werfen `SyntaxError`. Seit 20d-1 navigieren sie auch zu anderen
  Dokumenten ([Navigation](#navigation-20d-1)); bis dahin warf das
  `NotSupportedError`.

### Formulare (19d)

- **Formularbesitzer.** `mb-dom` merkt sich nur, was der Parser
  zuordnet (*parser inserted flag*, der Zeiger auf das offene `form`);
  alle anderen Besitzer folgen beim Lesen aus dem Baum: über das
  Attribut `form`, wenn das Element im Dokument ist, sonst das nächste
  `form` darüber (`Document::form_owner`). Ein Attribut `form` hebt die
  Zuordnung des Parsers auf. `form` an den Elementen, `label.control`
  und `labels` (ein lebendes `NodeList`, an einem versteckten `input`
  *null*) lesen ihn so.
- **`form.elements`** ist eine `HTMLFormControlsCollection` der
  *listed* Elemente ohne Bildschaltflächen; Namen mit mehreren Elementen
  geben eine lebende `RadioNodeList`, deren `value` das gewählte Radio
  liest und wählt. Am `form` selbst gehen Indizes und Namen über
  dieselbe Liste, Namen ohne Treffer dann über die `img` des Formulars
  und zuletzt über die *past names map*, die einen alten Namen eines
  Elements festhält. Wechselt das Element seinen Besitzer beim Einfügen,
  Entfernen oder über das Attribut `form`, fällt es dort sofort heraus,
  und diese Schritte gehen dann wie die Regel der Radiogruppe durch den
  ganzen Baum; wechselt er nur, weil sich die ID ändert, auf die `form`
  zeigt, merkt das erst das nächste Nachschlagen. `fieldset.elements`
  ist eine `HTMLCollection`.
- **Zurücksetzen und Absenden.** `reset()` und Schaltflächen vom Typ
  `reset` feuern `reset` und setzen jedes Element zurück, solange nicht
  schon ein Zurücksetzen läuft. `requestSubmit()` und Schaltflächen zum
  Absenden feuern `submit` als `SubmitEvent` mit `submitter`; seit
  20d-2a senden sie danach ab, `submit()` ohne Ereignis
  ([Absenden von Formularen](#absenden-von-formularen-20d-2a)). Der Typ
  einer Schaltfläche gilt, wie er bei der Aktivierung ist, nicht beim
  Klick davor; ohne gültiges `type` ist ein `button` mit `command` oder
  `commandfor` oder in einem `select` vom Typ `button`.
- **Werte.** `input` hat die vier Arten von `value` (*value*,
  *default*, *default/on*, *filename*) mit Bereinigung je Typ: Text ohne
  Zeilenumbrüche, URL und E-Mail ohne Leerraum am Rand, Zahlen,
  Datum, Monat, Woche, Zeit und lokale Zeit nach ihrer Syntax, `range`
  in seinen Grenzen und auf seinem Raster, Farben als `#rrggbb`. Ein
  Typwechsel nimmt den Wert mit, gibt ihn ans Attribut oder holt ihn
  von dort; ohne *dirty value flag* holt er ihn wie die Browser immer
  vom Attribut. Eine Zahl über `f64` hinaus ist wie in den Browsern
  leer. `textarea` hat einen Rohwert aus seinen Kindern, `value` mit
  normalisierten Zeilenumbrüchen und `textLength`; `output` hat
  `value` und `defaultValue` mit dem *default value override*. Kopien
  übernehmen Wert, Wahl und `indeterminate`.
- **Auswahl im Text.** `select()`, `selectionStart`, `selectionEnd`,
  `selectionDirection`, `setSelectionRange()` und `setRangeText()` an
  `input` (nur Text, Suche, URL, Telefon, Passwort) und `textarea`. Eine
  geänderte Auswahl feuert `select` in einer Task; je Element wartet
  höchstens eine. Wird der Wert kürzer, etwa über `defaultValue`, die
  Bereinigung, das Zurücksetzen oder den Text eines `textarea` ohne
  *dirty value flag*, rückt die Auswahl an sein Ende und bleibt dort,
  auch wenn er wieder länger wird.
- **`select` und `option`.** `options` (eine
  `HTMLOptionsCollection` mit `length`, `selectedIndex`, `add()` und
  `remove()`), `selectedOptions`, `selectedIndex`, `value`, `type`,
  `length`, `item()`, `namedItem()`, `add()`, `remove()` und Indizes;
  an `option` `selected`, `value`, `label`, `text` (ohne Skripte, Leerraum
  zusammengefasst), `index` und `form`. Wird eine Option gewählt, gibt
  sie ohne `multiple` die anderen frei; kommen mehrere gewählte zugleich
  dazu, etwa in einer `optgroup`, gewinnt wie beim Parsen die letzte.
  Eine `optgroup`, die `disabled` verliert, lässt das `select` neu
  wählen.
- **Radiogruppen.** Ein gewähltes Radio nimmt den übrigen seiner Gruppe
  die Wahl, wenn es ins Dokument kommt oder einen Formularbesitzer
  bekommt, wenn sich `name`, `form` oder sein Typ ändern, wenn das
  Attribut `checked` es wählt und beim Zurücksetzen; beim Parsen gewinnt
  so das letzte gewählte.
- **`progress` und `meter`** lesen ihre Zahlen nach den *rules for
  parsing floating-point number values* und beschneiden sie wie HTML;
  die Setter schreiben das Attribut, `max` an `progress` nur über 0.

## Mehrere Dokumente (20a)

Seit 20a hat eine Seite beliebig viele Dokumente. Sie stehen alle in dem
einen Speicher der Seite (`Document` in mb-dom, `documents.rs`); das
Dokument des Fensters ist der erste Knoten (`root()`), jedes weitere ist
ein Knoten der Art `Document` mit eigenen Angaben.

- **Dokument je Knoten.** Jeder Knoten kennt sein Dokument (*node
  document*), `ownerDocument` liest es. Ein neuer Knoten gehört zu dem
  Dokument, in dem er entsteht: `createElement` und die übrigen
  `create…` am jeweiligen Dokument, die Parser für das Dokument, in das
  sie schreiben, `cloneNode` zum Dokument des Originals und `importNode`
  zum Dokument, das importiert. Ob ein Dokument HTML oder XML ist, sein
  Quirks-Modus und sein *content type* stehen je Dokument; danach richten
  sich Namen in `createElement`, `getElementsByTagName`, Attributen und
  Selektoren.
- **Übernehmen.** Einfügen in ein anderes Dokument übernimmt den Knoten
  samt Teilbaum und `Attr`-Knoten (*adopt*, §4.2.4), auch ein `Attr`,
  das `setAttributeNode` umhängt. `adoptNode` löst den Knoten vorher aus
  seinem Elternknoten.
- **Template-Inhalte.** Der Inhalt eines `template` gehört zu einem
  trägen Dokument ohne Browsing-Kontext (*appropriate template contents
  owner document*), das jedes Dokument beim ersten `template` einmal
  anlegt; ein träges Dokument nimmt sich selbst. Zieht ein `template` in
  ein anderes Dokument, zieht sein Inhalt in dessen träges Dokument mit.
- **Neue Dokumente.** `document.implementation` ist je Dokument immer
  dasselbe `DOMImplementation`. `createHTMLDocument()` baut Doctype,
  `html`, `head`, `title` (nur mit Argument) und `body`;
  `createDocument()` ein `XMLDocument` mit Doctype und Element, dessen
  *content type* aus dem Namensraum folgt (`application/xhtml+xml`,
  `image/svg+xml`, sonst `application/xml`); `createDocumentType()`
  prüft den Namen (*valid doctype name*). `new Document()` gibt ein
  leeres XML-Dokument mit der Schnittstelle `Document`. Neue Dokumente
  haben die URL `about:blank`, eine Kopie eines Dokuments behält URL,
  Art, Modus und *content type* des Originals. Am Fenster ist
  `HTMLDocument` ein anderer Name für `Document`.
- **Ohne Browsing-Kontext.** Nur das Dokument des Fensters hat einen
  Browsing-Kontext, seit 20c auch die Dokumente von Frames
  ([Fenster und Frames](#fenster-und-frames-20c)). In den anderen ist
  Scripting abgeschaltet: Ein
  `script` wird beim Einfügen gestartet (*already started*), läuft aber
  nicht, auch nicht, wenn es später in das Dokument des Fensters kommt;
  Handler aus Attributen haben keinen Wert und werden nicht übersetzt.
  Ereignisse steigen bis zum Dokument auf, nicht bis zum Fenster.
  `defaultView` und `location` sind *null* (der Setter von `location`
  wirft einen TypeError), `readyState` ist „complete“, `characterSet`
  UTF-8, `hasFocus()` falsch, und `activeElement` ist `body` oder das
  Wurzelelement. URLs lösen gegen die URL des Dokuments auf, in UTF-8.
- **Grenzen.** Alle Dokumente teilen sich die Quote und die Grenze für
  den Speicher der Seite; ein neues Dokument bezahlt seine Knoten wie
  jeder andere Knoten. Der Speicher gibt Dokumente so wenig frei wie
  andere Knoten.
- **Links und Formulare** in einem Dokument ohne Browsing-Kontext
  *cannot navigate*: `click()` an einem Link ändert das Fenster nicht,
  und ein Formular schickt dort kein `submit`.
- Abweichungen: `open`, `write` und `close` werfen an einem
  HTML-Dokument ohne Browsing-Kontext `NotSupportedError`; ein `base`
  zählt in diesen Dokumenten noch nicht.

## DOMParser und XMLSerializer (20a)

Seit 20a-2 (`bindings/dom_parsing.rs`, *XML serialization* in
`crates/mb-xml/src/serialize.rs`):

- **`DOMParser.parseFromString()`** legt ein neues Dokument im Speicher
  der Seite an, mit dem *content type* aus dem zweiten Argument und der
  URL des Fensters; ein anderer Typ wirft einen TypeError. HTML parst der
  Dokumentparser mit abgeschalteten Skripten in Stücken zu 4096 Zeichen
  oder Knoten, die er nach jedem Stück bezahlt; `noscript` ist dort also
  gewöhnliches Markup, und ohne Doctype ist der Modus „BackCompat“. XML
  liest mb-xml am Stück; danach bezahlt die Seite die Knoten und die
  Zeichen, die Entitäten eingesetzt haben. Ein Fehler im XML lässt nur
  ein Element `parsererror` im Namensraum von Mozilla mit der Meldung als
  Text übrig. Jedes `script` im neuen Dokument gilt als gestartet und
  läuft auch im Dokument des Fensters nicht. Das Dokument hat die
  Schnittstelle `Document`, nicht `XMLDocument`, wie die WPT es erwarten.
- **`XMLSerializer.serializeToString()`** gibt die *XML serialization*
  ohne *require well-formed*; ein `Attr` gibt die leere Zeichenkette.
  Seit 21d stehen beide Bezeichner eines Doctype immer in `"`, auch wenn
  `"` darin vorkommt, wie im Standard, in Chrome und in
  `xml-serialization.xhtml` (vorher `'`, wie Firefox).
- **Markup in XML-Dokumenten.** Die Getter von `innerHTML` und
  `outerHTML` serialisieren dort als XML mit *require well-formed*; was
  kein wohlgeformtes XML ergäbe, wirft `InvalidStateError`. Die Setter
  und `insertAdjacentHTML` parsen mit dem *XML fragment parsing
  algorithm*: Das Markup kommt zwischen Start- und End-Tag des Kontexts,
  der jedes Präfix und den Standardnamensraum deklariert, die dort
  gelten, in ein neues Dokument; ein Fehler wirft `SyntaxError`, und die
  Kinder des Wurzelelements ziehen in ein `DocumentFragment`. Skripte
  darin gelten als gestartet.
- **Namensräume an `Node`.** `lookupPrefix`, `lookupNamespaceURI` und
  `isDefaultNamespace` folgen *locate a namespace* und *locate a
  namespace prefix* (mb-dom `node_api.rs`) und bezahlen jedes Element auf
  dem Weg nach oben.
- **`Document.rootElement`** (SVG 2) ist das Dokumentelement, wenn es ein
  `svg` aus SVG ist, sonst *null*.
- **Grenzen.** Der Serialisierer kommt ohne Rekursion aus; er bezahlt
  jeden Knoten, jedes Attribut und je 16 Codeeinheiten der Ausgabe einen
  Schritt. Geschwister teilen sich die Tabelle der Präfixe, bis eins sie
  ändert; erst die Kopie kostet.
- Abweichungen wie in Browsern (WPT
  `XMLSerializer-serializeToString.html`): Ein Attribut ohne Namensraum
  mit dem Namen `xmlns` gilt wie eine Deklaration des
  Standardnamensraums, und ein Attribut behält sein Präfix nur, wenn es
  dort noch für keinen Namensraum gilt. Zwei Fälle dieser Datei bleiben
  offen, weil sie anderen Fällen derselben Datei oder dem Standard
  widersprechen (ein ungenutztes Präfix soll trotzdem ersetzt werden;
  `xmlns=""` soll an einem Element ohne Namensraum bleiben).
- Mit *require well-formed*, also in `innerHTML` und `outerHTML`, weicht
  der Serialisierer vom Standard ab, wo dieser kein gültiges oder ein
  anderes XML ergäbe: Ein erzeugtes Präfix überspringt Präfixe, die dort
  schon gebunden sind, ein verdecktes Präfix steht nicht mehr für seinen
  alten Namensraum, und `xmlns=""` ist erlaubt (nur ein Präfix lässt sich
  nicht aufheben). `XMLSerializer` folgt in den ersten beiden Fällen dem
  Standard, wie die WPT es festhalten (DOM Parsing Issues 44 und 45).

## Benannte Elemente am `window` (20b)

Seit 20b (`bindings/window.rs`, `named_value`; die Suche in
`bindings/collections.rs` und `mb-dom` `node_api.rs`; das Objekt der
benannten Eigenschaften in mb-js, siehe
[m2-bindings-laufzeit.md](m2-bindings-laufzeit.md#das-globale-objekt)):

- **Namen.** Ein Element mit einer ID in einem beliebigen Namensraum und
  ein `embed`, `form`, `img` oder `object` aus HTML mit einem Attribut
  `name` im Dokument des Fensters erscheinen unter diesem Namen am
  `window` (HTML, *named access on the Window object*). Elemente anderer
  Dokumente, auch aus `document.implementation`, `DOMParser` oder dem
  Inhalt eines `template`, zählen nicht; ein adoptiertes Element zählt,
  sobald es im Dokument des Fensters steht. Der leere Name ist nie einer.
- **Wert.** Gibt es genau ein Element, ist es der Wert; bei mehreren ist
  es eine lebende `HTMLCollection` am Dokument mit genau diesen Elementen
  in Baumreihenfolge, für denselben Namen immer dieselbe.
- **Vorrang.** Die Namen stehen am Objekt der benannten Eigenschaften
  (`WindowProperties`) zwischen `Window.prototype` und
  `EventTarget.prototype`, nicht aufzählbar. Eigene Eigenschaften des
  Fensters, auch Variablen und Funktionen aus Skripten, und alles an
  `Window.prototype` gehen vor; ebenso, was an `EventTarget.prototype`
  oder `Object.prototype` steht, also bleibt `addEventListener` die
  Methode, auch wenn ein Element diese ID trägt. Eine Zuweisung wie
  `name = 1` legt eine eigene Eigenschaft am Fenster an.
- **Kosten.** Jeder Zugriff, der beim Objekt der benannten Eigenschaften
  ankommt, sucht im ganzen Dokument und bezahlt das wie eine Sammlung.
  Ein Name im Skript fragt oft mehrmals hintereinander (HasBinding, dann
  GetBindingValue); darum hält die Seite die letzten acht Antworten vor,
  solange sich weder Baum noch Attribute ändern.
- **Frames.** Seit 20c gehen Frames mit diesem Namen den Elementen vor
  (*document-tree child navigable target name property set*): Der Wert ist
  der `WindowProxy` des ersten in Baumreihenfolge. Der Name eines Frames
  ist bisher das Attribut `name` seines `iframe`, auch wenn es sich
  später ändert; `window.name` gibt es noch nicht. Ein `iframe` mit ID
  bleibt unter der ID das Element.

## Fenster und Frames (20c)

Seit 20c hat jedes `iframe` in einem Dokument mit Browsing-Kontext ein
eigenes Fenster mit eigenem Realm (`script/windows.rs`,
`script/frames.rs`, `bindings/iframe.rs`; den `WindowProxy` beschreibt
[m2-bindings-laufzeit.md](m2-bindings-laufzeit.md#der-windowproxy-seit-20c)).

- **Fenster der Seite.** Die Seite führt eine Tabelle ihrer Fenster:
  Realm, Dokument, `iframe`, Elternfenster, URL, Basis-URL, Kodierung,
  `readyState`, ob es noch einen Browsing-Kontext hat und seine Kinder in
  Baumreihenfolge. Das oberste Fenster hat die Nummer 0; das `Window`
  trägt seine Nummer im ersten Platz. Skripte sehen jedes Fenster nur
  als seinen `WindowProxy`: `window`, `self`, `frames`, `top`, `parent`,
  `contentWindow`, `defaultView`, `this` und `globalThis`.
- **Neue Frames.** Kommt ein `iframe` in ein Dokument mit
  Browsing-Kontext, auch durch den Parser (der dafür gleich nach dem
  `iframe` anhält), bekommt es ein Fenster mit
  einem leeren Dokument `about:blank` (`html`, `head`, `body`, *quirks
  mode*, `readyState` „complete“) und neuem Realm (*create a new child
  navigable*). Dessen Basis-URL ist die des Dokuments, in dem das
  `iframe` steckt (*about base URL*). Hat das `iframe` kein `srcdoc` und
  fehlt `src`, ist leer oder *matches about:blank*, kommt `load` sofort
  beim Einfügen an das `iframe`; sonst navigiert der Frame.
- **Navigation (20c-2).** Mit `srcdoc` navigiert der Frame zu
  `about:srcdoc` mit dessen Inhalt, sonst zu der URL aus `src`, relativ
  zum Dokument des `iframe`; ebenso, wenn sich eins der beiden Attribute
  später ändert (`src` nur ohne `srcdoc`). Die Navigation läuft in einer
  eigenen Task (`script/event_loop/navigation.rs`); eine neuere verdrängt
  eine, die noch wartet. Bis das neue Dokument geladen ist, wartet `load`
  im Elternfenster (*delay the load event*); danach kommt `load` an das
  Fenster des Frames und dann an das `iframe`. Ein Dokument aus `srcdoc`
  ist nie im *quirks mode* und löst gegen die Basis-URL des Dokuments mit
  dem `iframe` auf; ein geladenes hat die Kodierung des Elternfensters
  als Rückfall. Zeigt der Frame noch sein erstes `about:blank`, bekommt
  dessen `Window` das neue Dokument, und Frames im alten verlieren ihren
  Browsing-Kontext; sonst entsteht ein neues `Window` in neuem Realm, der
  `WindowProxy` bleibt und zeigt darauf, und das alte verliert seinen
  Browsing-Kontext. Handler des Fensters am `body` eines Frames gelten
  für dessen Fenster. Geladen wird nur, was dieselbe
  Herkunft wie die Seite hat, bei lokalen Dateien jede lokale Datei; eine
  Datei, die fehlt, gibt ein leeres Dokument und einen Bericht. Zeigt das
  Fenster mit dem `iframe` oder einer seiner Vorfahren schon die URL aus
  `src` (ohne Fragment), navigiert der Frame nicht; `about:`-URLs nimmt
  das wie Chromium aus, also bekommt auch ein `iframe` in einem Frame mit
  `about:blank` sein `load`, wie die WPT es erwarten.
- **Dokumente in Frames (20c-2).** Jedes Fenster hat seinen eigenen
  Lebenszyklus: Parser, `defer`- und `async`-Skripte, `DOMContentLoaded`
  und `load` (`script/windows.rs`). `document.open()`, `write()` und
  `close()` gehen auch an Dokumente von Frames; `open` gibt dem Dokument
  dann die URL des Dokuments, mit dessen Skript JavaScript betreten wurde
  (*entry document*, ohne Fragment), beendet eine Navigation, die noch
  wartet, und kam es während `load` am `iframe`, entfällt dessen nächstes
  `load` (*mute iframe load flag*). Module und Importmaps gehören zur
  Modulkarte des Fensters: Ein Modul entsteht in jedem Fenster, das es
  lädt, einmal.
- **Namen (20c-2).** `window.name` ist der Name des Browsing-Kontexts:
  beim Anlegen das Attribut `name` des `iframe`, danach folgt er dessen
  Änderungen und bleibt bei einer Navigation. Ein Fenster ohne
  Browsing-Kontext hat den Namen „“, und Setzen wirkt dort nicht.
- **Unbehandelte Ablehnungen (20c-2).** `unhandledrejection` kommt an das
  Fenster des Realms, der bei der Ablehnung lief (die Browser nehmen den
  Realm des Promise, was meist derselbe ist), und an ein Fenster ohne
  Browsing-Kontext gar nicht.
- **Entfernte Frames.** Verlässt ein `iframe` das Dokument, verliert sein
  Fenster den Browsing-Kontext, mit allen Fenstern darin (*destroy a
  child navigable*): `contentWindow` und `contentDocument` werden *null*,
  `parent`, `top` und `frameElement` des alten Fensters *null*, sein
  Dokument hat kein `defaultView` mehr, seine Zeitgeber enden, und Tasks
  seiner Elemente laufen nicht mehr. Fügt ein Skript das `iframe` wieder
  ein, bekommt es ein neues Fenster.
- **Skripte, die umziehen.** Ein Skript merkt sich beim Vorbereiten sein
  Dokument (*preparation-time document*). Zieht es danach in ein anderes,
  etwa ein externes vor seiner Task in einen Frame, läuft es nicht, weder
  im alten noch im neuen Fenster.
- **Realms.** Ein Knoten gehört dem Realm des Dokuments, in dem er
  entstand, auch wenn er später in ein anderes Dokument zieht; sein
  Wrapper entsteht dort, mit den Prototypen dieses Realms. Ein Skript
  läuft im Realm des Fensters seines Dokuments, ein Zeitgeber in dem des
  Fensters, an dem er gestellt wurde. Eine Ausnahme kommt als `error` an
  das Fenster des Realms, in dem das Skript oder der Zeitgeber lief.
  Ereignisse, die der Browser feuert, entstehen im Realm ihres Ziels
  (*relevant realm*); `window.event` setzt das Fenster aus dem Realm des
  Listeners (*function realm*, bei Handlern der Realm ihres Ziels).
- **Ereignisse.** Ereignisse in einem Frame steigen bis zu dessen
  Dokument und Fenster auf, nicht über das `iframe` hinaus.
- **Attribute.** `length` ist die Zahl der Frames im Dokument des
  Fensters, die Indizes am `WindowProxy` nennen ihre Fenster in
  Baumreihenfolge. `top` ist das oberste Fenster, `parent` das, in dessen
  Dokument das `iframe` steckt, im obersten Fenster es selbst;
  `frameElement` ist das `iframe`, im obersten Fenster *null*. Unter dem
  Namen ihres Browsing-Kontexts stehen Frames auch am `window`
  ([Benannte Elemente](#benannte-elemente-am-window-20b)).
  `getSVGDocument()` gibt *null*, denn SVG-Dokumente lädt kein Frame.
- **Nachrichten (20c-3).** `postMessage` am `Window` serialisiert die
  Nachricht mit den übertragenen ArrayBuffern sofort und stellt sie in
  einer eigenen Task zu (*posted message task source*,
  `bindings/messaging.rs`, `script/messaging.rs`): als `MessageEvent`
  `message` am Fenster, mit dem Klon im Realm des Empfängers, der
  serialisierten Herkunft des Absenders als `origin` und seinem
  `WindowProxy` als `source`. Absender (*incumbent*) ist das Fenster des
  Skripts, das `postMessage` rief, auch über eingebaute Funktionen wie
  `call` aus einem anderen Realm. `targetOrigin` ist `*`,
  `/` für die Herkunft des Absenders oder eine URL, sonst kommt
  `SyntaxError`; passt die Herkunft des Empfängers bei der Zustellung
  nicht, oder hat er keinen Browsing-Kontext mehr, kommt nichts an. Die
  Herkunft eines Fensters folgt aus der URL seines Dokuments;
  `about:blank` und `about:srcdoc` erben die des Elternfensters, und alle
  lokalen Dateien haben eine gemeinsame, die wie jede opake als `null`
  serialisiert. Lässt sich eine Nachricht beim Empfänger nicht
  deserialisieren, kommt `messageerror`. `structuredClone` klont im Realm
  des Fensters. Was sich klonen lässt, steht in
  [m2-bindings-laufzeit.md](m2-bindings-laufzeit.md#strukturiertes-klonen-seit-20c-3).
  Wartende Nachrichten belegen höchstens 64 MiB außerhalb des Heaps
  (`MAX_MESSAGE_BYTES`); darüber wirft `postMessage` `DataCloneError`, wie
  Chromium bei zu wenig Speicher. `MessagePort`, `MessageChannel` und
  `BroadcastChannel` fehlen; `ports` ist immer leer.
- **Grenzen.** Eine Seite legt höchstens 256 Fenster an, das oberste
  mitgezählt (`MAX_FRAMES`), und Frames stecken höchstens 10 tief
  (`MAX_FRAME_DEPTH`, wie Gecko). Darüber bleibt ein `iframe` ohne
  Fenster. Es zählt jedes Fenster, das je entstand, denn der Speicher gibt
  weder Knoten noch Realms frei; ein Realm belegt gemessen etwa 350 KB im
  Heap, ohne Grenze wäre der Heap nach rund 750 Frames voll. Ein neuer
  Realm kostet 20.000 Arbeitsschritte (`REALM_STEPS`), gemessen etwa so
  lange wie ebenso viele Schritte eines Skripts, und sein Dokument seine
  Knoten.
- Abweichungen: Frames anderer Herkunft (auch `data:`) laden bis M3
  nicht; der Frame bleibt beim ersten `about:blank`, und der Bericht sagt
  es. Damit gibt es auch keine Prüfung der Herkunft beim Zugriff auf
  andere Fenster. `javascript:`-URLs laufen seit 20d-1, ebenso springt
  ein `src`, das sich nur im Fragment unterscheidet, seitdem zum Fragment,
  statt das Dokument neu zu laden ([Navigation](#navigation-20d-1)).
  Den *entry realm* nähert der Realm des äußersten Rahmens auf dem
  Stapel: Ein Listener, den ein Skript mit `dispatchEvent` aufruft,
  ändert ihn nicht. `loading="lazy"` gibt es ohne Layout nicht; jeder
  Frame lädt sofort.

## Navigation (20d-1)

Seit 20d-1 navigieren `location`, Links, `iframe` und `javascript:`-URLs
ein Fenster nach *navigate* (`script/navigate.rs`,
`script/event_loop/navigation.rs`, `bindings/location.rs`,
`bindings/activation.rs`, `bindings/history.rs`).

- **Wer navigiert.** Die Setter von `location` und seinen Teilen,
  `assign()`, `replace()` und `reload()` navigieren das Fenster ihres
  Dokuments; die Navigation geht vom Fenster des Skripts aus, das sie
  verlangt (*incumbent*). Ein Link (`a`, `area`, auch `xlink:href` an
  SVG) navigiert das Fenster aus seinem `target` oder dem des ersten
  `base` mit `target` (*get an element's target*): `""` und `_self` das
  eigene, `_parent` und `_top` das Eltern- und das oberste Fenster, sonst
  wie Chromium das erste aktive Fenster mit diesem Namen unter dem
  eigenen und seinen Frames, dann in der ganzen Seite. `_blank` und
  unbekannte Namen verlangen ein neues Fenster; das gibt es noch nicht,
  und der Bericht sagt es. `src` und `srcdoc` eines `iframe` navigieren
  wie seit 20c-2.
- **Ablauf.** Unterscheidet sich die URL von der des Dokuments nur im
  Fragment, springt das Fenster sofort dorthin (*navigate to a
  fragment*), wie bisher; der neue Eintrag hat keinen Zustand, also wird
  `history.state` *null*. Eine `javascript:`-URL läuft, wenn das Fenster,
  von dem die Navigation ausgeht, dieselbe Herkunft hat, in einer eigenen
  Task als klassisches Skript im Realm des Ziels; ergibt sie einen
  String, wird er als UTF-8 das neue Dokument mit der URL und der *about
  base URL* des alten (ein `srcdoc` löst so weiter gegen die Basis-URL
  auf, in der es entstand), sonst bleibt alles, wie es ist, und ein
  gerade eingefügtes `iframe`
  mit seinem ersten `about:blank` bekommt `load`. Jede andere Navigation
  fragt erst, ob das Entladen abgebrochen wird: `beforeunload` kommt
  sofort an das Fenster und alle Fenster darin, in Baumreihenfolge, wie
  in den Browsern; ohne Aktivierung durch den Benutzer fragt der Browser
  nicht nach, also bricht nichts ab. Dann holt eine Task das Dokument wie
  seit 20c-2. Bevor es das alte ersetzt, bekommen die Dokumente der
  Frames darin und dann das alte selbst `pagehide` (nur, wenn es sich
  zeigt) und `unload`, beide mit dem Dokument als Ziel. Nach `load`
  bekommt das Fenster `pageshow`. Eine neuere Navigation verdrängt eine,
  deren Task noch wartet. `about:blank` holt nichts und ist leer. Ein
  Ziel mit Tabulator oder Zeilenumbruch und `<` gilt als `_blank`, ein
  `area` außerhalb des Dokuments navigiert nicht.
- **Oberstes Fenster.** Ein anderes Dokument im obersten Fenster würde
  Stylesheets und Darstellung der Seite ersetzen; das lädt der
  Einbetter als neue Seite. `Page::requested_navigation` gibt die URL der
  letzten solchen Navigation, die Seite bleibt, wie sie ist, und der
  Bericht sagt es. `javascript:`-URLs laufen auch dort; nur ein String
  als Ergebnis wird so gemeldet.
- **Entladen.** Solange `beforeunload`, `pagehide` oder `unload` läuft,
  navigiert das Fenster nicht, und `document.open()` und ein `write()`,
  das öffnen müsste, tun nichts (*unload counter*). Gibt
  `onbeforeunload` etwas anderes als *null* oder *undefined* zurück, wird
  es zum String (OnBeforeUnloadEventHandler), bricht ein
  `BeforeUnloadEvent` ab und wird dessen `returnValue`, wenn der leer
  war; an anderen Ereignissen namens `beforeunload` bricht es nichts ab.
  `PageTransitionEvent` hat einen Konstruktor und `persisted`, das immer
  *false* ist, denn es gibt keinen Cache für Seiten.
- **Verlauf.** Der Verlauf ist ein Zähler der Seite (`history.length`).
  Eine Navigation fügt einen Eintrag hinzu (*push*) oder ersetzt den
  aktuellen (*replace*): Ersetzt wird beim ersten `about:blank` eines
  Frames, bei `javascript:`-URLs, bei derselben URL von derselben
  Herkunft, mit `location.replace()` und bei `location` und `iframe`,
  solange das Dokument noch nicht fertig geladen ist; `reload()` lässt
  ihn, wie er ist. Ein hinzugefügter Eintrag zählt, sobald sein Dokument
  kommt, ein Fragment sofort.
- **`History`.** Jedes Dokument hat sein `History`-Objekt im Realm seines
  Fensters. `pushState` und `replaceState` klonen `data` (*structured
  clone*, Fehler als `DataCloneError`), lösen die URL gegen die
  Basis-URL des Dokuments auf und ändern die URL des Dokuments ohne
  `hashchange`; `state` ist der Klon im Realm des Fensters. Die neue URL
  darf sich bei HTTP(S) in Pfad, Anfrage und Fragment unterscheiden, bei
  `file:` in Anfrage und Fragment, sonst nur im Fragment, sonst wirft
  das wie eine URL, die sich nicht lesen lässt, `SecurityError`; das
  erste `about:blank` löst gegen die Basis-URL des Elternfensters auf und
  kann so nur `pushState` ohne URL. `pushState` zählt einen Eintrag mehr,
  außer im ersten `about:blank`. `scrollRestoration` gehört zum
  aktuellen Eintrag, ein neues Dokument beginnt mit `auto`, andere Werte
  als `auto` und `manual` ändern nichts. Zeigt das Fenster das Dokument
  nicht mehr, wirft jedes Mitglied `SecurityError`.
- Abweichungen: Es gibt keine Einträge, zu denen `go()`, `back()` und
  `forward()` zurückkehren, also auch kein `popstate`. Weil es nie
  zurückgeht, gibt es nie Einträge voraus: `forward()` tut zu Recht
  nichts, `back()` nur, solange es keinen früheren gibt, sonst meldet es
  das; `go(0)` lädt neu. Das erste `about:blank` eines Frames bekommt
  weder `beforeunload` noch `pagehide` und `unload`. `beforeunload` hat
  nach der Spezifikation das Fenster als Ziel; die Browser nehmen das
  Dokument. Eine neuere Navigation verdrängt auch eine `javascript:`-URL,
  deren Task noch wartet; nach der Spezifikation liefe sie trotzdem. Ein
  entferntes `iframe` bekommt kein `unload`. `visibilitychange` beim Entladen und die Navigation API
  fehlen. Formulare senden seit 20d-2a ab
  ([Absenden von Formularen](#absenden-von-formularen-20d-2a)).

## Absenden von Formularen (20d-2a)

Seit 20d-2a senden Formulare ab (*form submission*, `bindings/forms.rs`,
`script/submission.rs`, die Eintragsliste in `mb-dom` unter
`entry_list.rs` und die Richtung in `directionality.rs`).

- **Wann.** `requestSubmit()` und die Aktivierung einer Schaltfläche zum
  Absenden feuern erst `submit`; bricht ein Listener das ab, bleibt es
  dabei. `submit()` feuert nichts. Ein Formular, das nicht im Dokument
  eines Fensters steht, sendet nicht ab, auch nicht, wenn es ein
  Listener von `submit` entfernt. Während `submit` läuft, feuert ein
  zweites `requestSubmit()` desselben Formulars nicht noch einmal.
- **Eintragsliste.** Sie hat die Felder, deren Besitzer das Formular
  ist, in Baumreihenfolge, ohne Felder in `datalist`, deaktivierte
  Felder, Schaltflächen außer der absendenden, nicht gewählte Checkboxen
  und Radios und Felder ohne Namen. Ein Bild als absendende Schaltfläche
  gibt `name.x` und `name.y` (ohne Namen `x` und `y`), beide `0`, denn
  es gibt keine Koordinaten. `select` gibt jede gewählte, nicht
  deaktivierte Option, `textarea` seit 20d-2b seinen Wert mit LF (die
  Kodierungen machen daraus CRLF), ein
  verstecktes Feld namens `_charset_` den Namen der Kodierung und ein
  Feld für Dateien eine leere Datei ohne Dateinamen vom Typ
  `application/octet-stream`, denn es gibt noch keine Auswahl. `dirname` an Text und `textarea` gibt
  dazu `ltr` oder `rtl`: die Richtung des Elements nach `dir`, bei
  `auto` nach dem ersten starken Zeichen seines Werts.
- **Methode, Ziel und Adresse.** `formmethod`, `formaction`,
  `formenctype` und `formtarget` der absendenden Schaltfläche gehen vor
  denen des Formulars. Ohne `action` geht es an die URL des Dokuments,
  sonst an die URL, die sich gegen dessen Basis-URL auflöst, mit der
  Kodierung des Dokuments für die Anfrage. Das
  Fenster kommt aus `target` wie bei Links (*get an element's target*).
- **Kodierung.** `accept-charset` nimmt das erste Label, das eine
  Kodierung kennt, sonst UTF-8; ohne Attribut gilt die Kodierung des
  Dokuments. Zeichen, die sie nicht hat, werden zu `&#NNNN;`.
- **Formen.** GET ersetzt die Anfrage der URL durch die Einträge nach
  `application/x-www-form-urlencoded`. POST schickt einen Körper nach
  `enctype`: URL-kodiert, `multipart/form-data` mit Grenze und
  `Content-Disposition` (Zeilenumbrüche und `"` in Namen als `%0A`,
  `%0D` und `%22`) oder `text/plain`. `mailto:` bekommt die Einträge in
  die Anfrage (GET, Leerzeichen als `%20`) oder als `body=` (POST);
  `data:` mit POST und `javascript:` navigieren zur URL selbst.
- **Geplante Navigation.** Die Navigation beginnt in eigener Task
  (*planned navigation*); ein neues Absenden desselben Formulars ersetzt
  sie. Sie gehört zum Dokument des Formulars: Zeigt dessen Fenster
  inzwischen ein anderes, läuft sie nicht; zieht nur das Formular um,
  läuft sie trotzdem. Navigiert das Formular sein eigenes Fenster,
  solange sein Dokument noch lädt, ersetzt die Navigation den Eintrag im
  Verlauf. Die Antwort
  auf POST lädt wie GET aus der Datei, denn Fetch kommt mit M3; im
  obersten Fenster meldet die Seite URL und Körper dem Einbetter
  (`Page::requested_navigation`, `Page::requested_body`).
- **Grenzen.** Namen und Werte einer Eintragsliste dürfen zusammen
  höchstens 4 Mi Code-Einheiten haben, jeder Eintrag zählt dazu 16 für
  die Zeilen um ihn; jede Kopie eines Namens, die ein `select` für eine
  gewählte Option anlegt, zählt mit und kostet Arbeit. URLs und Körper
  aller geplanten Absendungen dürfen zusammen höchstens 64 MiB belegen;
  eine neue Absendung desselben Formulars gibt die alte Anfrage frei.
  Reicht eine Grenze nicht, ist der Speicher der Seite erschöpft wie bei
  vollem Heap.
- Abweichungen: Eine andere Navigation desselben Fensters, etwa aus
  `location` oder einem Link, verdrängt eine geplante, die noch wartet,
  wie in den Browsern; nach der Spezifikation liefe sie danach. Die
  Grenze für `multipart/form-data` ist fest, nicht zufällig, und nur so
  gewählt, dass sie in keinem Teil vorkommt. `method=dialog` schließt
  noch keinen Dialog und meldet das. Neue Fenster (`_blank`) fehlen
  noch. Seit 20d-2b feuert die Eintragsliste `formdata`, und Dateien
  gehen mit ihren Bytes in `multipart/form-data`
  ([FormData, Blob und File](#formdata-blob-und-file-20d-2b)).

## FormData, Blob und File (20d-2b)

Seit 20d-2b gibt es `Blob` und `File` aus der File API
(`bindings/file_api.rs`), `FormData` aus XHR und `FormDataEvent` aus HTML
(`bindings/form_data.rs`). Die Iteratoren von `FormData` und die
Umwandlung von `BufferSource` stellt die Laufzeit
([m2-bindings-laufzeit.md](m2-bindings-laufzeit.md#paar-iteratoren-und-bytes-seit-20d-2b)).

- **Blob.** Der Konstruktor nimmt eine Folge von Teilen: andere Blobs,
  `ArrayBuffer` und ihre Sichten und alles andere als `USVString` in
  UTF-8. Ein `SharedArrayBuffer` ist kein `BufferSource` und wird zum
  String; ein `ArrayBuffer`, der wachsen kann, und Sichten auf ihn oder
  auf geteilten Speicher geben einen TypeError. `endings: "native"`
  macht aus CR, LF und CR LF in Strings das Zeilenende der Plattform. Ein
  `type` mit Zeichen außerhalb von U+0020 bis U+007E wird leer, sonst
  klein geschrieben. `slice()` nimmt relative Positionen wie
  `Array.prototype.slice` und einen neuen Typ; `text()` dekodiert UTF-8
  und entfernt eine BOM am Anfang, `arrayBuffer()` und `bytes()` geben eine Kopie.
- **Speicher.** Die Bytes liegen in einem `ArrayBuffer`, den kein Skript
  sieht; ein Ausschnitt teilt ihn und merkt sich Anfang und Länge. So
  zählen sie zum Heap der Seite und verschwinden mit dem letzten Blob, der
  sie nennt. Was nicht in einen `ArrayBuffer` passt, gibt einen
  RangeError, schon während die Teile gesammelt werden; Kopieren kostet
  Arbeit wie bei `ArrayBuffer`.
- **File.** Dazu `name` und `lastModified`, ohne Angabe die Zeit des
  Fensters in ganzen Millisekunden. Die Optionen liest der Konstruktor
  in der Reihenfolge `endings`, `type`, `lastModified`.
- **FormData.** `append`, `set`, `delete`, `get`, `getAll` und `has`
  mit beiden Overloads: Ein Blob wird ein `File` namens `blob`, mit
  Dateinamen ein neues `File` mit denselben Bytes und dem Namen; ein
  `File` ohne Dateinamen bleibt dasselbe Objekt. `set` ersetzt den ersten
  Eintrag des Namens und entfernt die anderen. Dazu `entries`, `keys`,
  `values`, `forEach` und @@iterator aus `iterable<USVString,
  FormDataEntryValue>`; die Iteratoren sehen Änderungen, denn sie zählen
  nur einen Index.
- **Aus einem Formular.** `new FormData(form, submitter)` baut die
  Eintragsliste des Formulars mit `submitter` als absendender
  Schaltfläche; eine Schaltfläche, die nicht absendet, gibt einen
  TypeError, eine eines anderen Formulars `NotFoundError`.
- **Das Ereignis `formdata`.** Jede Eintragsliste, ob für `new
  FormData(form)` oder das Absenden, geht als `FormData` im Realm des
  Formulars mit einem vertrauenswürdigen `FormDataEvent` an das Formular
  (steigt auf, nicht abbrechbar). Was die Listener daran ändern, gilt:
  Der Konstruktor kopiert danach die Einträge, das Absenden liest sie
  zurück, Dateien mit ihren Bytes nur für `multipart/form-data` (mit
  Dateinamen und `Content-Type`), sonst nur ihren Namen. Solange die
  Liste eines Formulars entsteht, wirft `new FormData(form)`
  `InvalidStateError`, und `submit()` oder `requestSubmit()` tun nichts.
  `FormDataEvent` hat einen Konstruktor, der `formData` verlangt.
- **Grenzen.** Die Einträge, die ein Listener anfügt, zählen beim
  Absenden zu den 4 Mi Code-Einheiten der Eintragsliste, die Bytes aller
  Dateien darin zusammen höchstens 64 MiB wie eine geplante Anfrage;
  sonst ist der Speicher der Seite erschöpft. Ohne die Grenze ergäbe eine
  große Datei, oft angefügt, beliebig viele Kopien.
- Abweichungen: `stream()` fehlt, denn es gibt noch keine Streams;
  `text()`, `arrayBuffer()` und `bytes()` geben ein Promise, das schon
  erfüllt ist, statt die Bytes in Tasks zu lesen. Blob und File lassen
  sich noch nicht klonen (`structuredClone`, `postMessage`), es gibt keine
  Blob-URLs, keinen `FileReader` und keine Auswahl von Dateien an `input
  type=file`. Ein Zeilenende für `native` ist unter Windows CR LF, sonst
  LF.

## URL und URLSearchParams (21a)

Seit 21a gibt es `URL` und `URLSearchParams` aus dem URL Standard
(`bindings/url.rs`) auf dem Parser aus `mb-url`, dazu am `window`
`webkitURL` als anderen Namen für `URL` ([LegacyWindowAlias]). Die Liste
von `URLSearchParams` hält dieselbe Liste von Paaren wie `FormData`
(`bindings/pair_list.rs`); `record<K, V>` für den Konstruktor kommt aus
der Laufzeit ([m2-bindings-laufzeit.md](m2-bindings-laufzeit.md)).

- **URL.** Der Konstruktor und `URL.parse()` nehmen eine Basis als
  Zeichenkette; lässt sich eines nicht parsen, wirft der Konstruktor einen
  TypeError, `parse()` gibt *null* und `canParse()` *false*. Alle Teile
  sind Attribute mit Settern wie in `mb-url`; `href` wirft beim Setzen
  einen TypeError, wenn der Wert keine absolute URL ist. `toJSON()` und
  `toString()` geben `href`.
- **Speicher.** Ein `URL` hält nur die Serialisierung seiner URL; jeder
  Getter und Setter außer `href` parst sie neu. Das ergibt dieselbe URL,
  denn Parser, Serialisierer und Setter sind zusammen idempotent; die
  Tests von `mb-url` prüfen das für alle URL-Testdaten der WPT, auch nach
  jedem Setter. So bleibt die URL im Heap, und kein Verzeichnis des Hosts
  muss wissen, wann der Collector ein `URL` freigibt.
- **searchParams.** Jedes `URL` hat von Anfang an sein `URLSearchParams`
  ([SameObject]). Nach `href` und `search` kommt dessen Liste aus der
  neuen Query; ändert eine Methode die Liste, wird ihre Serialisierung die
  Query, eine leere keine Query. Wie die WPT
  (`url-setters-stripping.any.js`) verlangen, zeigt die Liste nach
  `search` die Query, aus der Tab und Zeilenumbrüche schon entfernt sind.
- **URLSearchParams.** Der Konstruktor nimmt eine Zeichenkette (ohne `?`
  am Anfang), eine Folge von Paaren, deren Elemente genau zwei Werte haben
  müssen, oder ein Objekt als `record`: seine eigenen aufzählbaren
  Eigenschaften in ihrer Reihenfolge, zwei Schlüssel, die als `USVString`
  gleich werden, an der Stelle des ersten mit dem Wert des letzten. Ein
  Objekt mit @@iterator ist eine Folge; die Auswahl holt @@iterator genau
  einmal. Dazu `size`, `append`, `delete` und `has` mit optionalem Wert,
  `get`, `getAll`, `set`, `sort` (stabil nach Code-Einheiten der Namen),
  `toString` und die Iteratoren aus `iterable<USVString, USVString>`, die
  wie bei `FormData` Änderungen sehen.
- **Grenzen.** Die Serialisierung einer Liste darf nicht länger werden als
  die längste Zeichenkette, die in den Heap der Seite passt, sonst ist der
  Speicher erschöpft, bevor Rust dafür mehr als den halben Heap belegt.
  Kopien zwischen Heap und Rust und das Sortieren kosten Arbeit nach ihrer
  Größe.
- Abweichungen: `createObjectURL` und `revokeObjectURL` fehlen, denn es
  gibt keine Blob-URLs. `URL` und `URLSearchParams` lassen sich wie in
  den Browsern nicht klonen.

Mit 21a bekam `mb-js` auch die vier globalen Funktionen für URIs,
`encodeURI`, `encodeURIComponent`, `decodeURI` und `decodeURIComponent`
(ECMAScript, Abschnitt 19.2.6), mit `URIError` als Fehler der Engine; viele
Tests der WPT bauen damit ihre Adressen.

## TextEncoder und TextDecoder (21b)

Seit 21b gibt es `TextEncoder` und `TextDecoder` aus dem Encoding
Standard (`bindings/encoding.rs`) auf den Kodierungen aus `mb-encoding`.

- **TextEncoder.** `encode()` gibt die Bytes von UTF-8 in einem neuen
  `Uint8Array`; einzelne Surrogate werden bei der Umwandlung in
  `USVString` zu U+FFFD. `encodeInto()` schreibt so viele ganze Zeichen,
  wie in das `Uint8Array` passen, auch eines über einem
  `SharedArrayBuffer`, und gibt ein neues Objekt mit `read` (gelesene
  Code-Units) und `written` (geschriebene Bytes). Ein Puffer, der wachsen
  kann, gibt wie bei jedem Typ ohne [AllowResizable] einen TypeError.
- **TextDecoder.** Der Konstruktor nimmt jedes Label aus dem Standard
  außer denen von *replacement*, sonst wirft er einen RangeError;
  `encoding` gibt den Namen der Kodierung in Kleinbuchstaben. `decode()`
  nimmt `ArrayBuffer`, `SharedArrayBuffer` und Sichten auf beide. Mit
  `fatal` wirft ein Fehler in den Bytes einen TypeError, sonst wird er zu
  U+FFFD. Ohne `ignoreBOM` fällt bei UTF-8, UTF-16BE und UTF-16LE eine
  Byte-Order-Mark am Anfang weg, auch wenn sie erst mit einem späteren
  Stück kommt.
- **stream.** Mit `stream: true` hebt `decode()` den Dekodierer für den
  nächsten Aufruf auf. Sein Zustand samt zurückgelegter Bytes kommt als
  Bytes aus `mb-encoding` (`Decoder::state`) und steht als Zeichenkette
  aus Code-Units unter 256 in einem Platz des Objekts; der nächste Aufruf
  baut daraus den Dekodierer wieder (`Decoder::from_state`), der Zustände
  ablehnt, die es nicht geben kann. So bleibt alles im Heap, und kein
  Verzeichnis des Hosts muss wissen, wann der Collector einen
  `TextDecoder` freigibt. Die Tests von `mb-encoding` prüfen für alle
  Kodierungen, dass ein Dekodierer nach einem Abbild nach jedem Byte
  dasselbe ausgibt wie ohne.
- **Grenzen.** Kopien zwischen Heap und Rust kosten Arbeit nach ihrer
  Größe, wie bei `ArrayBuffer`.
- Abweichungen: `TextDecoderStream` und `TextEncoderStream` fehlen, denn
  es gibt noch keine Streams.

## Prüfung von Formularen (21c)

Seit 21c prüfen Formulare ihre Elemente (*constraint validation*). Die
Regeln stehen in `crates/mb-dom/src/validity.rs`, die Bindings in
`bindings/validation.rs`, den Abgleich mit `pattern` macht
`crates/mb-web/src/pattern.rs` über die regulären Ausdrücke von mb-js.

- **Wer geprüft wird.** `willValidate` ist wahr für `button` vom Typ
  `submit`, `input`, `select` und `textarea`, außer `input` in den
  Zuständen *Hidden*, *Reset* und *Button*, Elemente mit `readonly`
  (bei `input` in jedem Zustand, wie die WPT-Tests es wollen),
  abgeschaltete Elemente und Elemente in einer `datalist`. `fieldset`,
  `output` und `object` werden nie geprüft, haben aber alle Mitglieder.
- **Die Zustände.** `validity` ist je Element immer derselbe
  `ValidityState` und liest bei jedem Zugriff neu. `valueMissing`
  (Text und Zahlen nur, wenn das Element änderbar ist; Checkboxen,
  Radiogruppen mit einem `required`, `file` mit `required` immer, denn
  es gibt keine gewählten Dateien; `select` ohne Wahl oder nur mit der
  *placeholder label option*; `textarea`), `typeMismatch` (`email` nach
  dem Ausdruck aus HTML, mit `multiple` je Adresse; `url`, wenn sich der
  Wert ohne Basis nicht als URL lesen lässt), `patternMismatch` (das
  Muster als `^(?:…)$` mit dem Flag `v`; ein ungültiges Muster gilt
  nicht; bei `email multiple` je Adresse), `rangeUnderflow` und
  `rangeOverflow` (mit dem umgekehrten Bereich bei `time`),
  `stepMismatch` (Schrittbasis aus `min`, sonst `value`, sonst der
  Vorgabe des Typs) und `customError`. `tooLong`, `tooShort` und
  `badInput` sind immer falsch, denn sie verlangen Eingaben des Nutzers.
  Die Umwandlung von Datum, Monat, Woche, Zeit und lokaler Zeit in Zahlen
  (*convert a string to a number*) steht in `mb_dom::input`.
- **Meldungen.** `setCustomValidity()` setzt die eigene Meldung, eine
  leere löscht sie; ihr Platz zählt gegen den Speicher des Dokuments.
  `validationMessage` ist leer, wenn das Element nicht geprüft wird oder
  gültig ist, sonst die eigene Meldung oder ein deutscher Satz zum ersten
  Zustand.
- **Prüfen.** `checkValidity()` und `reportValidity()` feuern an einem
  ungültigen Element `invalid` (absagbar, ohne Aufsteigen) und geben
  *false*; an `form` feuern sie es an jedem ungültigen Element, das das
  Formular besitzt, in Baumreihenfolge (*statically validate the
  constraints*). `reportValidity()` zeigt nichts und fokussiert nichts,
  denn eine Oberfläche für Formulare gibt es noch nicht.
- **Vor dem Absenden.** `requestSubmit()`, Schaltflächen und das
  implizite Absenden prüfen das Formular vor `submit`, außer `novalidate`
  am Formular oder `formnovalidate` an der Schaltfläche schaltet das ab;
  scheitert die Prüfung, kommt kein `submit`. `submit()` prüft nicht.
- **Pseudoklassen.** `mb-style` kennt seit 21c `:valid` und `:invalid`
  (auch an `form` und `fieldset` nach ihren Elementen), `:in-range` und
  `:out-of-range` (geprüfte Elemente mit `min` oder `max`, `range`
  immer) und `:required` und `:optional` (bei `input` nur in den
  Zuständen, für die `required` gilt). Sie gelten in Selektoren der
  Skripte und in den Stilen der Seite.
- **Muster.** Ein Abgleich mit `pattern` darf eine Million Befehle der
  Maschine brauchen; dauert er länger, etwa weil das Muster ohne Ende
  zurückverfolgt, passt der Wert nicht, wie in den Browsern. Übersetzen
  und Abgleich zahlen aus dem Budget des Aufrufers, auch beim Abgleich
  der Selektoren.
- **Grenzen.** Die Wege durch den Baum (Vorfahren, die Elemente eines
  Formulars, die Optionen eines `select`) zählen wie die anderen Wege
  in Knoten.
- Abweichungen: Ein Radio ohne Namen fehlt nie, wie in den WPT-Tests und
  den Browsern. Bei *Date*, *Month* und *Week* rundet `step` auf ganze
  Einheiten (mindestens 1), bei `range` ist das Maximum nie kleiner als
  das Minimum, beides wie in Chrome und Firefox. Die *placeholder label
  option* darf wie im anpassbaren `select` in einem anderen Element
  stehen, nur nicht in einer `optgroup` (whatwg/html#12892).

## Zahlen und Daten an `input` (21c-2)

Seit 21c-2 hat `input` die Mitglieder `valueAsNumber`, `valueAsDate`,
`stepUp()` und `stepDown()`. Die Umwandlungen je Typ (*convert a number
to a string*, *convert a string to a Date object*, *convert a Date object
to a string*) stehen in `crates/mb-dom/src/input.rs`, das Schreiten in
`crates/mb-dom/src/validity.rs`, die Bindings in `bindings/forms.rs`.
Date-Objekte baut und liest das Binding über `create_date` und
`date_value` aus `mb_js::platform`.

- **`valueAsNumber`** gilt für *Date*, *Month*, *Week*, *Time*, *Local
  Date and Time*, *Number* und *Range*: Datum, Woche und lokale Zeit in
  Millisekunden seit 1970, Monate seit Januar 1970, Zeiten in
  Millisekunden seit Mitternacht. Sonst und bei einem Wert ohne Zahl ist
  es NaN. Der Setter wirft für ±∞ einen TypeError, noch bevor er den
  Zustand ansieht, sonst einen InvalidStateError, wenn es nicht gilt;
  NaN und Zahlen ohne gültigen Text (vor dem Jahr 1, jenseits der Zeiten
  eines Date-Objekts) leeren den Wert. Eine Zeit läuft über den Tag
  hinaus herum (−1 Stunde ist `23:00`), wie die WPT-Tests es wollen.
- **`valueAsDate`** gilt für *Date*, *Month*, *Week* und *Time*, nicht
  für *Local Date and Time*. Der Getter gibt jedes Mal ein neues
  Date-Objekt oder *null*. Der Setter nimmt *null*, `undefined` und
  Date-Objekte, auch aus Unterklassen; andere Werte sind ein TypeError,
  ein Zustand ohne `valueAsDate` ein InvalidStateError, und eine
  ungültige Zeit leert den Wert.
- **`stepUp(n)` und `stepDown(n)`** werfen einen InvalidStateError, wenn
  es keinen erlaubten Schritt gibt (andere Typen, `step=any`). Ein
  umgekehrter Bereich und ein Bereich ohne Wert auf einem Schritt lassen
  den Wert, wie er ist. Ein Wert neben den Schritten geht zum nächsten
  Schritt in der Richtung, sonst um `n` Schritte; danach hält ihn das
  Minimum oder Maximum, jeweils auf einem Schritt. Ein leerer Wert zählt
  als 0. Die Setter und das Schreiten setzen den Wert wie `value` (mit
  *dirty value flag*, ohne Ereignisse).
- **Grenzen.** Getter, Setter und das Schreiten zahlen die Länge des
  Werts aus dem Budget des Aufrufers; die Umwandlungen arbeiten in fester
  Zeit, das Runden höchstens mit 340 Nachkommastellen.
- Abweichungen: Nach `stepDown()` auf einem leeren Wert bleibt der Wert
  auf dem Minimum, auch wenn er so größer wird; das verlangt
  `input-stepdown-02.html` wie Chrome, der Standard bricht ab. Das
  Ergebnis rundet dezimal auf die Stellen von Basis, Schritt und
  altem Wert, damit 1,2 minus 3 × 0,1 `0.9` ergibt
  (`input-step-float.html`). Eine Zeit läuft auch beim Schreiten über
  Mitternacht herum; die WPT-Tests prüfen das nicht.

## XML-Dokumente (21d)

Seit 21d liest der XML-Parser Dateien mit einer XML-Endung als Seite und
in Frames (*page load processing model for XML files*); vorher wurde
eine solche Datei in einem Frame ein HTML-Dokument. Bis M3 MIME-Typen
bringt, entscheidet die Endung (`page::xml_content_type`), wie beim
Server der WPT. Der Parser (`mb_xml::DocumentParser`) liest in
Abschnitten und hält an Skripten und Frames an wie der HTML-Parser
([m2-ereignisschleife.md](m2-ereignisschleife.md#skripte-im-dokument)).

- **Das Dokument.** `.xml` wird `application/xml`, `.xhtml` und `.xht`
  `application/xhtml+xml`, `.svg` `image/svg+xml`. Es hat *type* „xml“,
  den Modus „no-quirks“ (`compatMode` ist `CSS1Compat`) und die
  Schnittstelle `Document`, nicht `XMLDocument`, wie es der Standard für
  geladene Dokumente sagt (*create and initialize a Document object*).
  In XHTML legt `createElement` HTML-Elemente an, sonst Elemente ohne
  Namensraum. Die Kodierung kommt aus BOM und XML-Deklaration, sonst
  UTF-8; `characterSet` nennt sie.
- **Skripte.** Ein HTML-`script` läuft, wenn der Parser sein End-Tag
  gelesen hat oder es als `<script/>` dastand, nach einem
  Microtask-Checkpoint, mit denselben Regeln wie in HTML: eingebettet
  sofort, extern ohne `defer` und `async` vor dem weiteren Parsen, sonst
  später. `document.write()`, `writeln()` und `open()` werfen dort
  `InvalidStateError` (schon seit 17f). Ein `script` von SVG läuft noch
  nicht.
- **Fehler.** Nach dem ersten fatalen Fehler, auch einem Text, der sich
  nicht dekodieren lässt, endet das Parsen. Skripte bis dahin sind
  gelaufen; dann ersetzt ein Element `parsererror` im Namensraum von
  Mozilla mit der Meldung alle Kinder des Dokuments, wie in Firefox und
  wie bei `DOMParser` (`dom_parsing::show_parse_error`), und *the end*
  kommt wie nach dem Dateiende, mit `DOMContentLoaded` und `load`. Chrome
  ließe den Baum stehen und fügte die Meldung ein. So bestehen auch die
  vier XML-Fälle in `encoding/utf-32.html` und
  `utf-32-from-win1252.html`, die ein Wurzelelement erwarten.
- **Grenzen.** Die Knoten des Parsers zählen gegen dieselbe Grenze wie
  beim HTML-Parser ([`PARSER_BYTES`](#schutz-vor-seiten)); darüber endet
  das Lesen mit einem fatalen Fehler. Entitäten dürfen dann auch nur so
  viel Text einsetzen, wie in die Grenze passt. Was Skripte zwischen zwei
  Abschnitten anlegen, zählt nicht dazu. Nehmen Skripte offene Elemente
  aus dem Baum, baut der Parser in ihnen weiter, wie die Browser.

## Shadow Trees (22a)

Seit 22a gibt es Shadow Trees (DOM Standard, Abschnitte 4.2.2 und 4.8).
Ein Shadow Root ist in mb-dom ein `DocumentFragment` mit Host und den
Daten aus `ShadowRoot` (`crates/mb-dom/src/shadow.rs`); das Element
verweist auf ihn wie ein `template` auf seinen Inhalt. Die Bindings
stehen in `bindings/shadow_root.rs`. Gezeichnet werden Shadow Trees erst
mit dem Layout in M4.

- **Anlegen.** `attachShadow(init)` liest `ShadowRootInit` in
  lexikographischer Reihenfolge; `mode` ist Pflicht, ein Wert für
  `customElementRegistry` außer *null* wirft einen TypeError, bis es
  eigene Registries gibt (22e). Nur HTML-Elemente mit einem der 18 Namen aus dem
  Standard (*valid shadow host name*) oder einem gültigen Namen für ein
  Custom Element bekommen einen, und nur einmal; sonst
  `NotSupportedError`. Ein deklarativer Shadow Root mit demselben Modus
  verliert seine Kinder und wird zurückgegeben (der Parser legt solche
  seit 22b an, siehe [Deklarative Shadow Roots](#deklarative-shadow-roots-22b)).
  `shadowRoot` ist bei `closed` *null*.
- **Bäume.** Ein Shadow Root hat keinen Elternknoten. *Connected*,
  `getRootNode({composed: true})` und *retarget* gehen von ihm zu seinem
  Host weiter. Einfügen, Entfernen, Übernehmen und Zählen gehen in
  *shadow-including tree order* durch (`following_shadow_including`):
  Skripte und Frames in einem Shadow Tree starten, wenn ihr Host ins
  Dokument kommt, ein entfernter Host nimmt den Fokus aus seinem Shadow
  Tree mit. `document.currentScript` bleibt für ein Skript in einem
  Shadow Tree *null*. Suche, Sammlungen, `textContent` und `innerHTML`
  des Host sehen den Shadow Tree nicht. `cloneNode()` und `importNode()`
  kopieren einen Shadow Root mit `clonable` samt Inhalt, auch ohne
  `deep`; einen Shadow Root selbst kopieren sie nicht
  (`NotSupportedError`), `adoptNode()` wirft für ihn
  `HierarchyRequestError`. Als Fragment gibt er beim Einfügen seine
  Kinder ab, nur nicht in seinen eigenen Baum. Das Attribut `form` sucht
  seine ID im Baum des Elements, also im Shadow Tree, wenn dessen Host im
  Dokument liegt.
- **Markup.** `innerHTML` am Shadow Root serialisiert seine Kinder und
  parst mit dem Host als Kontext, in XML-Dokumenten als XML.
- **Ereignisse.** Der Versand folgt dem ganzen Algorithmus aus DOM 2.9:
  Ein Ereignis, das nicht *composed* ist, endet am Shadow Root des ersten
  Ziels; sonst geht es zum Host. Ziel und `relatedTarget` werden für
  jeden Eintrag des Pfads *retarget*, so dass draußen der Host als Ziel
  erscheint; wird das `relatedTarget` zum Ziel selbst, läuft nichts, und
  wird es zum Elternziel, endet der Pfad dort (darum erfährt ein Host
  nichts von Fokuswechseln in seinem Shadow Tree). Liegen Ziel oder
  `relatedTarget` am Ende noch in einem Shadow Tree, sind sie nach dem
  Versand *null* (*clearTargets*). `composedPath()` verbirgt Knoten in
  geschlossenen Shadow Trees vor Listenern außerhalb, und für Listener in
  einem Shadow Tree bleibt `window.event` unverändert. Der Pfad entsteht
  aus den Wurzeln über Ziel und `relatedTarget`, die einmal gesammelt
  werden; er kostet so viele Schritte, wie er Einträge haben kann, und
  wächst nicht mit dem Quadrat der Tiefe.
- **Fokus.** Ein Element in einem Shadow Tree ist fokussierbar wie eins
  im Dokument; `hidden` und `inert` wirken über Hosts hinweg. Ein Host
  mit `delegatesFocus` ist selbst nie fokussierbar und gibt den Fokus an
  seinen *focus delegate*: das erste Element mit `autofocus`, sonst das
  erste fokussierbare oder weitergebende in seinem Shadow Tree; liegt
  der Fokus schon darin, bleibt er; `blur()` am Host nimmt ihn aus dem
  Shadow Tree (*unfocusing steps*). Die Suche geht ohne Rekursion über
  einen Stapel und merkt sich das Ergebnis je Host. `activeElement` an
  Dokument und Shadow Root ist das fokussierte Element, *retarget* gegen
  den eigenen Baum, oder *null*, wenn es nicht darin liegt. Seit 22b
  zählt der flache Baum ([Slots](#slots-22b)).
- **Selektoren.** `:host` und `:host(⟨compound-selector⟩)` (CSS Scoping)
  treffen den Host aus seinem Shadow Tree heraus, als Elternknoten des
  Shadow Root und ohne Merkmale: `shadowRoot.querySelector(':host > p')`
  findet ein `p` direkt im Shadow Root, `div > p` nicht. Als Subjekt
  trifft `:host` noch nie, denn Stile je Shadow Tree kommen mit M4.
  `:host-context()` gibt es nicht, wie in Firefox und Safari.

## Slots (22b)

Seit 22b ordnen Slots die Kinder ihres Host zu (DOM Standard, Abschnitte
4.2.2.1 bis 4.2.2.5; HTML, Abschnitt 4.12.4). Die Zuordnung steht in
`crates/mb-dom/src/slots.rs`, die Bindings in `bindings/slots.rs`.

- **Zuordnung.** Ein Slot ist ein HTML-`slot`, ein Slottable ein Element
  oder Textknoten. Je Slot merkt sich das Dokument seine *assigned
  nodes*, je Slottable seinen *assigned slot*, und hält beides bei jedem
  Einfügen, Entfernen und bei `slot` und `name` aktuell. Statt Slot für
  Slot rechnet es einen Baum in einem Durchlauf: Jedes Kind des Host
  gehört zum ersten Slot seines Namens. Einfügen ordnet nur neu zu, wenn
  es ein Kind eines Host oder einen Slot bringt; ein entferntes Kind
  verlässt nur seinen Slot, und sein Eintrag gilt nicht mehr, bis die
  Liste neu entsteht oder zur Hälfte aus solchen Einträgen besteht. So
  kostet das Leeren eines Host mit vielen Kindern nicht das Quadrat ihrer
  Zahl. Verliert ein Slot ein Kind, ist es danach nicht mehr *assigned*,
  wie in den Browsern; der Standard ließe den alten Slot stehen. Was die
  Zuordnung besucht, bezahlt das Skript nach der Änderung; der Parser
  zählt es zu seiner Arbeitsgrenze.
- **`assign()`.** Mit `slotAssignment: "manual"` zählen Namen nicht,
  sondern die Knoten aus `assign()`, jeder in höchstens einem Slot. Ein
  Knoten, der erst danach in den Host kommt, wird zugeordnet, wie in den
  Browsern und den Web Platform Tests; der Standard tut das beim
  Einfügen nur für Namen. Verliert ein anderer Slot dabei Knoten, ordnet
  `assign()` auch ihn neu zu, wie Browser und Web Platform Tests; der
  Standard ließe ihn stehen, wenn er in einem anderen Baum liegt. Die
  Zuordnung bleibt, wenn Knoten oder Slot den Baum oder das Dokument
  wechseln, und gilt wieder, wenn beide zurück sind.
- **Lesen.** `assignedNodes()` und `assignedElements()` geben die
  *assigned nodes*, mit `flatten` die *flattened slottables*: Slots
  darunter durch ihre eigenen Knoten ersetzt, ohne Knoten ihr
  Ersatzinhalt, ohne Rekursion. `assignedSlot` ist *find a slot* mit
  *open*, in einem geschlossenen Shadow Tree also *null*.
- **`slotchange`.** Ändern sich die Knoten eines Slots oder der
  Ersatzinhalt eines Slots ohne Knoten, merkt sich das Dokument den Slot
  (*signal a slot change*), und die Mikroaufgabe der Mutation Observer
  kommt in die Warteschlange, wenn sie noch nicht ansteht. Sie feuert
  `slotchange` mit `bubbles` an jedem gemeldeten Slot, einmal je Slot und
  in der Reihenfolge der Meldung. Mutation Observer selbst gibt es noch
  nicht; die Mikroaufgabe steht als *undefined* in der Warteschlange des
  Agents, einem Wert, den `queueMicrotask` nie einreiht. Abweichung:
  Meldet der Parser einen Slot ohne Skript, kommt die Mikroaufgabe erst
  im Checkpoint nach dem nächsten Skript in die Warteschlange; der
  Standard verlangt einen Checkpoint vor dem Skript (*tree
  construction*, „text“, `</script>`).
- **Ereignisse.** Ein zugeordneter Knoten hat seinen Slot als
  Elternziel (*get the parent*). Der Pfad geht also durch den Shadow
  Tree des Host, ohne Ziel und `relatedTarget` zu ändern; liegt der Slot
  in einem geschlossenen Baum, verbirgt `composedPath()` ihn vor
  Listenern außerhalb (*slot-in-closed-tree*). Jeder Sprung zu einem
  Slot bezahlt die Einträge, die der Pfad von dort haben kann.
- **Fokus.** Ohne Layout heißt gerendert: im flachen Baum. Ein Kind eines
  Host ohne Slot und der Ersatzinhalt eines Slots mit Knoten sind nicht
  fokussierbar, und `hidden` und `inert` wirken über die Vorfahren im
  flachen Baum, also auch über den Slot.

## Deklarative Shadow Roots (22b)

Seit 22b legt der HTML-Parser Shadow Roots aus `<template
shadowrootmode>` an (HTML, Abschnitte 4.12.3 und 13.2.6.4.4), und Markup
kann Shadow Roots lesen und schreiben (HTML, Abschnitt 8.5). Der Parser
steht in `crates/mb-html/src/tree_builder/modes.rs`, die Serialisierung
in `crates/mb-dom/src/serialize.rs`, die Bindings in `bindings/markup.rs`
und `bindings/dom_parsing.rs`.

- **Parser.** Ein `template`, dessen `shadowrootmode` `open` oder
  `closed` ist (ohne Unterschied der Groß- und Kleinschreibung), hängt
  einen Shadow Root an den aktuellen Knoten, mit `delegatesFocus`,
  `serializable` und `clonable` aus den gleichnamigen Attributen
  (`shadowroot…`) und `slotAssignment: "manual"` aus
  `shadowrootslotassignment=manual`. Der Shadow Root ist *declarative*
  und *available to element internals*, wird zum Inhalt des `template`,
  und das `template` kommt nie in den Baum. Ein gewöhnliches `template`
  bleibt es, wenn das Dokument keine deklarativen Shadow Roots erlaubt,
  der aktuelle Knoten das oberste Element ist (beim Fragment-Parsing nie
  der Kontext), schon ein Host ist oder keinen bekommen kann. Erlaubt
  sind sie im Dokument der Seite, nach jeder Navigation, im ersten
  Dokument eines Frames und mit `document.write()` dort, mit
  `setHTMLUnsafe()` und in `Document.parseHTMLUnsafe()`; nicht mit
  `innerHTML`, `outerHTML`, `insertAdjacentHTML()`, im `DOMParser` und in
  Dokumenten aus `createHTMLDocument()` oder `new Document()`. Eine Kopie
  eines Dokuments übernimmt die Einstellung.
- **`getHTML()`** an Element und Shadow Root serialisiert die Kinder
  immer als HTML, auch in XML-Dokumenten. Mit `serializableShadowRoots`
  kommt jeder Shadow Root mit *serializable* heraus, dazu jeder aus
  `shadowRoots`, auch geschlossene; jeder als `template` mit
  `shadowrootmode` und den übrigen Attributen in der Reihenfolge des
  Standards vor den Kindern seines Host. `GetHTMLOptions` wird in
  lexikographischer Reihenfolge gelesen, bevor die Serialisierung das
  Dokument leiht. `shadowrootcustomelementregistry` fehlt, bis es
  Registries gibt (22e).
- **`setHTMLUnsafe()`** an Element und Shadow Root parst immer mit dem
  HTML-Parser, auch in XML-Dokumenten, und ersetzt die Kinder (bei einem
  `template` die seines Inhalts) wie `innerHTML`. Von
  `SetHTMLUnsafeOptions` liest es nur `runScripts`; ein Wert, der kein
  Dictionary sein kann, wirft einen TypeError. Ohne `runScripts` laufen
  Skripte im Markup nie. Mit `runScripts` haben sie keinen Parser und
  laufen, sobald das Fragment eingefügt und im Dokument ist, in
  Baumreihenfolge, auch in deklarativen Shadow Roots. Sie sehen also
  schon das ganze Markup, und eines kann ein späteres entfernen, bevor
  es läuft. Ein `script` ohne End-Tag gilt am Dateiende als gestartet
  und läuft nie. Einen Sanitizer gibt es nicht; `sanitizer` bleibt
  ungelesen, auch wenn er Skripte entfernen sollte.
- **`Document.parseHTMLUnsafe()`** legt ein HTML-Dokument ohne
  Browsing-Kontext an, das deklarative Shadow Roots erlaubt, und parst
  wie der `DOMParser` mit abgeschalteten Skripten; die URL bleibt
  `about:blank`, die Kodierung UTF-8. Von `ParseHTMLUnsafeOptions` liest
  es keine Mitglieder, denn dort gibt es nur `sanitizer`.
- **`template`.** `shadowRootSlotAssignment` spiegelt
  `shadowrootslotassignment` mit `named` für fehlende und ungültige
  Werte; die Attribute stehen in der Reihenfolge der IDL.

## Custom Elements (22c)

Seit 22c-1 gibt es Custom Elements (HTML, Abschnitt 4.13):
`customElements` am Fenster mit `define()`, `get()`, `getName()`,
`whenDefined()` und `upgrade()`, die Konstruktoren der HTML-Elemente
([HTMLConstructor]), *create an element* in `createElement()` und
`createElementNS()`, das Upgrade und die Reaktionen mit [CEReactions].
Seit 22c-2 kommen die Rückrufe beim Einfügen, Entfernen, Übernehmen und
Ändern von Attributen dazu, [CEReactions] an allen Bindings, die es hier
gibt, und `is` im XML-Parser; seit 22c-2b legt der HTML-Parser Custom
Elements synchron mit ihrem Konstruktor an.
Den Zustand eines Elements (*custom element state*, *is value*, seine
Definition) hält mb-dom (`crates/mb-dom/src/custom.rs`), alles mit Werten
aus JavaScript der Host (`bindings/custom_elements.rs`).

- **Registries.** Jedes Fenster hat eine, am Knoten seines Dokuments.
  Die Registry eines Elements ist die seines Dokuments; Dokumente ohne
  Fenster haben keine, ihre Elemente werden nie aufgewertet. Eigene
  Registries kommen mit 22e. Gültige Namen prüft mb-dom nach dem
  aktuellen Standard (*valid element local name*), also auch mit
  Zeichen wie `×` oder U+3000, die *PCENChar* nicht erlaubte; dasselbe
  gilt für die Schnittstelle `HTMLElement` unbekannter Namen.
- **`define()`** prüft Konstruktor, Name, `extends` und ob gerade eine
  Definition liest, und liest dann `prototype`, die Rückrufe,
  `observedAttributes` (nur mit `attributeChangedCallback`),
  `disabledFeatures` und `formAssociated` mit den vier Rückrufen für
  Formulare, in der Reihenfolge des Standards. `connectedMoveCallback`
  liest es wie die WPT erst, wenn es `moveBefore()` gibt. Danach reiht es
  ein Upgrade für jedes passende Element im Dokument ein, auch in Shadow
  Trees, und erfüllt das Versprechen aus `whenDefined()`.
- **Konstruktoren.** `new` an einer Unterklasse eines HTML-Elements legt
  ein Element an, wenn der Konstruktor für diese Schnittstelle definiert
  ist, und gibt sonst einen TypeError. Während eines Upgrades gibt der
  Konstruktor das Element zurück, das aufgewertet wird; ein zweiter
  Aufruf für dasselbe Element gibt einen TypeError. `HTMLMediaElement` und `HTMLUnknownElement` bleiben
  ohne Konstruktor.
- **`createElement()`.** Ein autonomes Custom Element entsteht
  synchron durch seinen Konstruktor, der ein leeres Element ohne Eltern
  im richtigen Dokument mit dem richtigen Namen liefern muss, sonst gibt
  es einen `NotSupportedError`. Wirft der Konstruktor oder eine dieser
  Prüfungen, wird der Fehler gemeldet, und `createElement()` gibt ein
  `HTMLUnknownElement` im Zustand *failed* zurück. Ein angepasstes
  eingebautes Element (`is`) wird sofort aufgewertet.
- **Upgrade.** Ein Element im Zustand *undefined* oder *uncustomized*
  bekommt seine Definition, reiht `attributeChangedCallback` für jedes
  beobachtete Attribut und `connectedCallback` ein, wenn es im Dokument
  ist, und ruft den Konstruktor. Wirft er, bleibt das Element *failed*,
  seine Reaktionen fallen weg, und der Fehler geht an das Fenster des
  Konstruktors. *try to upgrade* beim Einfügen ins Dokument und für
  Kopien merkt sich mb-dom; mb-web schlägt die Definition gleich danach
  nach, bevor eingefügte Skripte laufen. Elemente des Parsers ohne
  Konstruktor (siehe unten) kommen an seiner nächsten Pause dran.
  `:defined` passt auf Elemente in den Zuständen *uncustomized* und
  *custom*.
- **HTML-Parser** (*create an element for a token*). Hat die Registry
  des Dokuments an der Einfügestelle eine Definition für ein Start-Tag,
  legt mb-html einen Platzhalter an und hält nach dem Token an (mb-dom
  spiegelt dafür die Namen der Definitionen je Registry). Dann zählt
  mb-web den *throw-on-dynamic-markup-insertion counter* hoch, sodass
  `document.write()`, `open()` und `close()` einen `InvalidStateError`
  werfen, macht ohne laufendes Skript einen Microtask-Checkpoint, legt
  das Element wie `createElement()` mit dem Konstruktor an, hängt die
  Attribute des Tokens an (mit `attributeChangedCallback`) und gibt es
  dem Parser zurück. Der setzt es an die Stelle des Platzhalters, fügt es
  am neu bestimmten Ort ein (mit `connectedCallback`) und gibt ihm, was
  im selben Token schon im Platzhalter entstand, etwa Text nach dem
  Wiederherstellen der Formatierungselemente. Beim Fragment-Parsing
  (`innerHTML` und Verwandte) läuft kein Konstruktor; jedes neue Element
  wird gleich beim Anlegen ein Kandidat für ein Upgrade, wie die WPT es
  auch außerhalb des Dokuments erwarten (`reactions/ShadowRoot.html`,
  `registries/Element-innerHTML.html`). Abweichung: `html`, `script`,
  `template` und die Elemente, die der *adoption agency algorithm* neu
  anlegt, entstehen ohne Konstruktor und werden erst beim Einfügen ins
  Dokument aufgewertet; der XML-Parser legt Custom Elements noch nicht
  synchron an.
- **Rückrufe.** mb-dom meldet mitten in *insert*, *remove*, *adopt* und
  *handle attribute changes*, was für *custom* Elemente zu tun ist, in
  der Reihenfolge des Standards und zusammen mit den Kandidaten für *try
  to upgrade*: `connectedCallback` für jedes, das ins Dokument kommt, auch
  in Shadow Trees, `disconnectedCallback` für jedes, das es verlässt,
  `adoptedCallback` mit altem und neuem Dokument und
  `attributeChangedCallback` mit Name, altem und neuem Wert und
  Namensraum. mb-web reiht das gleich danach ein und spätestens am Ende
  eines Bindings mit [CEReactions]; ob die Definition den Rückruf hat und
  das Attribut beobachtet, prüft es dabei. Wie die WPT
  (`connected-callbacks.html`) kommt `connectedCallback` auch in
  Dokumenten ohne Fenster; der neue Standard verlangt dafür eine Registry
  am Element, die solche Dokumente beim Übernehmen nicht vergeben.
- **Reaktionen.** Jedes Binding mit [CEReactions] in der IDL läuft mit
  einer eigenen *element queue* und ruft ihre Reaktionen danach auf, auch
  wenn es warf: die Methoden, die Knoten einfügen, entfernen, kopieren
  oder anlegen, die für Attribute an `Element`, `NamedNodeMap` und
  `Attr`, `DOMTokenList`, `dataset`, alle spiegelnden Attribute und die
  übrigen Setter aus HTML (etwa `textContent`, `nodeValue`, `title`,
  `body`, `hidden`, die Teile einer URL an `a` und `area`, `value` und
  `selectedIndex` an Formularelementen, `form.reset()`). Ohne solche
  Queue kommt ein Element in die *backup element queue*, die eine
  Mikroaufgabe abarbeitet.
- **XML-Parser.** Das Attribut `is` ohne Präfix wird der *is value* des
  Elements, wie im HTML-Parser.
- **`attachShadow()`** wirft `NotSupportedError`, wenn die Definition
  des Elements `"shadow"` in `disabledFeatures` hat.
- **Kosten.** Eine Definition zählt mit 256 Bytes und 2 Bytes je
  Codeeinheit ihrer beobachteten Attribute und zweimal ihrer Namen (mit
  dem Spiegel in mb-dom) gegen
  `Scripting::dom_bytes`, ein wartendes Versprechen aus `whenDefined()`
  ebenso. Die Suche nach einem Konstruktor bezahlt jede Definition wie
  einen Knoten, `define()` und `upgrade()` den Weg durch den Baum, das
  Upgrade die Argumente für `attributeChangedCallback` nach ihrer Länge.

## ElementInternals (22d-1)

Seit 22d-1 gibt es `attachInternals()` an `HTMLElement` mit
`ElementInternals` und `CustomStateSet` (HTML, Abschnitte *Element
internals* und *Custom state pseudo-class*), zunächst ohne die Mitglieder
für Formulare (`bindings/element_internals.rs`); die kamen mit 22d-2a
und 22d-2b, siehe die nächsten Abschnitte.

- **`attachInternals()`** wirft `NotSupportedError` für ein Element mit
  *is value*, ohne Definition in der Registry seines Dokuments, mit
  `"internals"` in `disabledFeatures`, mit schon vorhandenem
  `ElementInternals` und vor dem Konstruktor (Zustand weder
  *precustomized* noch *custom*), in dieser Reihenfolge. Das Objekt
  gehört zum Element wie `dataset`.
- **`shadowRoot`** gibt den Shadow Root des Elements, auch einen
  geschlossenen, wenn er *available to element internals* ist. Das setzt
  mb-dom in *attach a shadow root*, wenn das Element *precustomized* oder
  *custom* ist, und der HTML-Parser für jeden deklarativen; ein Shadow
  Root, den ein Element vor seinem Upgrade bekam, bleibt verborgen.
- **`states`** ist immer dasselbe `CustomStateSet`, ein
  `setlike<DOMString>` (siehe `m2-bindings-laufzeit.md`); jeder Text ist
  erlaubt. mb-dom spiegelt die Einträge je Element, und `:state(<ident>)`
  in mb-style passt auf Elemente, deren Einträge den Namen genau so
  enthalten. Die Einträge bleiben beim Element, auch in einem anderen
  Dokument.
- **ARIAMixin** an `ElementInternals`: `role` und 40 Attribute `aria…`
  als `DOMString?`, `ariaActiveDescendantElement` als `Element?` und die
  sieben Listen von `ariaControlsElements` bis `ariaOwnsElements` als
  `FrozenArray<Element>?`. Die Texte stehen in der *internal content
  attribute map*, die der Host hält, nicht in den Attributen des
  Elements. Die Getter der Referenzen zeigen nur Elemente, die Nachfahren
  eines *shadow-including ancestor* des Elements sind, also keine aus dem
  eigenen Shadow Tree, aus anderen Dokumenten oder entfernte; eine Liste
  gibt dasselbe eingefrorene Array, solange dieselben Elemente darin
  wären. Abweichung wie die WPT
  (`element-internals-aria-element-reflection.html`): Ein Getter, der
  noch nie ein Objekt gab, gibt für eine leere Liste `[]` statt *null*.
  Die vorläufigen `ariaColIndexText`, `ariaDescription` und
  `ariaRowIndexText` fehlen, ebenso ARIAMixin an `Element`.
- **Deklarative Shadow Roots.** Hat die Definition des Hosts `"shadow"`
  in `disabledFeatures`, legt der HTML-Parser keinen Shadow Root an und
  lässt das `template` stehen; mb-dom spiegelt dafür *disable shadow*
  mit den Namen der Definitionen.
- **Kosten.** Die Texte der ARIA-Attribute und die Einträge von `states`
  zählen mit 2 Bytes je Codeeinheit gegen `Scripting::dom_bytes`, jede
  Element-Referenz mit 8 Bytes, auch in den zuletzt gezeigten Listen; was
  ersetzt oder gelöscht wird, gibt seinen Teil zurück. Die Getter der
  Referenzen bezahlen den Weg nach oben für das Element und jede
  Referenz.

## Formularzugeordnete Custom Elements (22d-2a)

Seit 22d-2a gibt es *form-associated custom elements* (HTML, Abschnitte
4.13.1 und *Element internals*): Ein autonomes Custom Element, dessen
Definition `static formAssociated = true` hat, ist ein Formularelement,
sobald es *custom* ist (mb-dom `form_associated.rs`, mb-web
`bindings/custom_elements.rs` und `bindings/element_internals.rs`). Ein
*customized built-in element* bleibt auch mit `formAssociated` das
eingebaute Element.

- **Kategorien.** Es ist *listed*, *labelable*, *submittable* und
  *resettable*: Es steht in `form.elements` mit benanntem Zugriff, in
  `fieldset.elements`, ein `label` beschriftet es (`control`), `:enabled`
  und `:disabled` passen, und abgeschaltet ist es nicht fokussierbar. Im
  Konstruktor eines Upgrades gehört es noch nicht dazu
  (`fieldset-elements-during-construction.html`).
- **Formularbesitzer.** Er folgt wie bei den anderen Elementen aus dem
  Baum und dem Attribut `form`; der Zeiger des HTML-Parsers auf das offene
  `form` gilt für diese Elemente nicht. Ändert er sich, kommt
  `formAssociatedCallback` mit dem Formular oder *null*: beim Einfügen und
  Entfernen, wenn sich `form` am Element ändert und wenn ein Element mit
  ID kommt, geht oder seine ID ändert. Nach dem Upgrade kommt er, wenn es
  einen Besitzer hat.
- **Abschaltung.** `formDisabledCallback` kommt, wenn sich die
  Abschaltung ändert: `disabled` am Element, `disabled` an einem
  `fieldset` darüber, das erste `legend` eines `fieldset`, Einfügen und
  Entfernen, auch außerhalb des Dokuments. Nach dem Upgrade kommt er mit
  *true*, wenn es abgeschaltet ist.
- **Zurücksetzen.** Der *reset algorithm* reiht `formResetCallback` ein:
  Nach `form.reset()` läuft er am Ende, nach den eingebauten Elementen,
  nach einer Schaltfläche in einer Mikroaufgabe.
- **`ElementInternals`.** `setFormValue(value, state)` setzt den Wert für
  das Absenden: *null*, einen Text (USVString), ein `File` oder die
  Einträge eines `FormData` als Kopie. Den Zustand wandelt es nur um.
  Eine Datei behält Name, Typ, Bytes und `lastModified`; abweichend vom
  Standard gibt `new FormData(form)` aber ein neues `File` statt
  desselben Objekts.
  `form` gibt den Formularbesitzer, `labels` die `label` als lebendes
  `NodeList`, immer dasselbe. Alle drei werfen `NotSupportedError`, wenn
  das Element kein formularzugeordnetes Custom Element ist. Abweichung wie
  die WPT und die Browser: Im Konstruktor eines Upgrades gehen sie schon
  (`form-disabled-callback.html` ruft dort `setFormValue()`).
- **Absenden.** In der Eintragsliste gibt das Element die Einträge seines
  `FormData` ohne Rücksicht auf `name`, sonst mit nicht leerem `name`
  einen Eintrag mit dem Text oder der Datei; abgeschaltet oder ohne Wert
  keinen. `new FormData(form)` und das Absenden sehen dasselbe.
- **Kosten.** Der Wert zählt gegen `Scripting::dom_bytes`: Texte mit 2
  Bytes je Codeeinheit, die Bytes einer Datei einmal, dazu Namen und
  Typen; ein ersetzter Wert gibt seinen Teil zurück. Eine Datei darf wie
  beim Absenden höchstens 64 MiB haben. Was mb-dom beim Nachrechnen von
  Besitzer und Abschaltung besucht, bezahlt das Skript nach der Änderung.

## Gültigkeit formularzugeordneter Custom Elements (22d-2b)

Seit 22d-2b prüfen Formulare auch formularzugeordnete Custom Elements
(HTML, Abschnitte *Element internals* und 4.10.20 *Constraints*; mb-dom
`form_associated.rs` und `validity.rs`, mb-web
`bindings/element_internals.rs` und `bindings/validation.rs`).

- **`setValidity(flags, message, anchor)`** wandelt erst die Argumente
  um (die Mitglieder von `ValidityStateFlags` in lexikographischer
  Reihenfolge, ein Anker, der kein `HTMLElement` ist, gibt TypeError) und
  wirft dann `NotSupportedError` für ein Element, das nicht
  formularzugeordnet ist. Gilt eine Flagge ohne Meldung, wirft es
  TypeError. Sonst setzt es die Flaggen und die Meldung mit
  normalisierten Zeilenumbrüchen, leer, wenn keine Flagge gilt; mit
  *customError* ist sie auch die eigene Meldung. Erst danach wirft ein
  Anker außerhalb des Elements und seiner Shadow Trees
  `NotFoundError`, wie im Standard. Den Anker hält es nicht, denn ohne
  Oberfläche zeigt niemand eine Meldung an ihm.
- **Prüfen.** Ein formularzugeordnetes Custom Element wird geprüft,
  außer mit `readonly`, abgeschaltet oder in einer `datalist`.
  `willValidate`, `validity` (derselbe lebende `ValidityState`),
  `checkValidity()` und `reportValidity()` gehen wie an den eingebauten
  Elementen; `reportValidity()` zeigt nichts. `validationMessage` gibt die
  Meldung aus `setValidity()`, auch wenn das Element nicht geprüft wird.
  Alle werfen `NotSupportedError` wie die übrigen Formularmitglieder und
  gehen schon im Konstruktor eines Upgrades.
- **Formular.** `form.checkValidity()`, `reportValidity()`, das Absenden
  mit Prüfung und `:valid`/`:invalid` an Element, `form` und `fieldset`
  sehen die Flaggen.
- **Kosten.** Die Meldung zählt gegen `Scripting::dom_bytes`, mit
  *customError* doppelt; eine ersetzte gibt ihren Teil zurück.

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
  noch die Auswahl einer `option` ändern (`Document::tree_version` in
  `mb-dom`). Eine Schleife über
  `length` und Indizes geht so nur einmal durch den Baum.
- Seit 19b gibt es die Sammlungen des Dokuments als `HTMLCollection` mit
  dem Dokument als Wurzel: `images`, `embeds` (dieselbe wie `plugins`),
  `links` (`a` und `area` mit `href`), `forms`, `scripts`, `anchors` (`a`
  mit `name`) und das immer leere `applets`, alle nur im HTML-Namensraum.
  `getElementsByName` gibt ein lebendes `NodeList` der HTML-Elemente,
  deren Attribut `name` genau der Text ist, für denselben Namen dasselbe.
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
- Die Getter spiegelnder Attribute bezahlen die Kopie des Werts nach
  seiner Länge, bevor sie ihn als Zahl, Schlüsselwort oder URL lesen;
  eine Schleife, die ein langes Attribut immer wieder liest, erschöpft
  also die Quote.
- Eine `DOMTokenList` bezahlt bei jedem Zugriff den Wert nach seiner
  Länge und jedes Wort wie einen Knoten, denn jedes geht durch die Menge
  der schon gesehenen; die Wörter sind dabei Ausschnitte des Werts, keine
  Kopien. Argumente bezahlen nach ihrer Länge, der neue Wert ebenso.
  `NamedNodeMap` und `dataset` bezahlen ihre Namen nach der Zahl der
  Attribute und der Länge der Namen. Neue `Attr` zählen wie andere Knoten
  gegen `Scripting::dom_bytes`. Behält ein `Attr` den Wert, wenn sein
  Attribut entfernt oder ersetzt wird, bleibt der Wert bezahlt; geht ein
  `Attr` ohne Element an ein Element, wandert sein schon bezahlter Wert
  mit und zählt nicht doppelt. Die Sammlungen des Dokuments und
  `getElementsByName` bezahlen je Element seine Attribute wie Knoten,
  denn sie suchen darin nach `href` und `name`.
- Teile der Daten zu ändern kopiert die Daten, also kostet jede Änderung
  nach alter und neuer Länge; eine Schleife mit `appendData` an einem
  wachsenden Text erschöpft die Quote. `substringData` kostet nach der
  Länge der Daten, `wholeText` nach den Textknoten daneben, `normalize`
  nach dem Teilbaum mit seinen Daten, `splitText` nach den Daten und den
  Vorfahren.
- `isEqualNode` kostet wie ein Durchlauf durch beide Bäume mit den
  verglichenen Namen, Attributen und Daten; die Attribute schlägt es
  nach, statt jedes mit jedem zu vergleichen. `compareDocumentPosition`
  kostet nach den Vorfahren beider Knoten und den Geschwistern, die es
  vom Knoten `other` aus durchsucht.
- Das Dokument merkt sich jeden Namensraum, den `createElementNS` sieht.
  Ein neuer zählt mit 64 Bytes und 2 Bytes je Byte seiner URL gegen
  `Scripting::dom_bytes`, und nachgeschlagen wird in einer `BTreeMap`,
  damit viele Namensräume nicht jede Suche langsamer machen.
- Eine Suche nach einem Attribut kostet wie ein Durchlauf über so viele
  Knoten, wie das Element Attribute hat, gleich lange Namen dazu nach
  ihrer Länge. Ein neues Attribut zählt gegen `Scripting::dom_bytes` mit
  2 Bytes je Codeeinheit von Präfix, Namen und Wert und dazu 64 Bytes
  (`mb_dom::ATTRIBUTE_UNITS`, 32 Codeeinheiten), damit viele kurze
  Attribute nicht fast nichts kosten; so zählen auch Attribute in Kopien
  und neuen Knoten. Ein geänderter Wert zählt mit dem Unterschied, ein
  entferntes Attribut gibt frei, was es belegte.
- Jede Zeichenkette aus einem Argument kopiert ein Binding erst, nachdem
  es die Kopie bezahlt hat (`idl::string_units_charged` in `mb-js`).
- Ein eingefügtes Skript vorzubereiten kostet einen Schritt und seinen
  Quelltext nach Länge, ein externes dazu die geladene Datei; laufen tut
  es mit der Quote der Task. Tief verschachtelte Skripte hält die Grenze
  für den Stapel von `mb-js` auf (`STACK_BUDGET`): Das innerste wirft einen
  RangeError, die äußeren laufen zu Ende. Externe Dateien zahlen aus dem
  Budget der Seite für Dateien wie Stylesheets und Bilder.
- `innerHTML` und `outerHTML` zu lesen bezahlt den Weg durch den
  Teilbaum und die Ausgabe nach ihrer Länge. Markup zu schreiben bezahlt
  die Eingabe nach ihrer Länge; dann parst der Fragment-Parser in
  Stücken zu 4.096 Zeichen und hält auch nach dem Token an, mit dem die
  neuen Knoten eines Stücks so viel Speicher belegen wie 4.096 Knoten
  ohne Text, nach derselben Rechnung wie unten (`mb_dom::NODE_BYTES`),
  also samt kopierten Attributen. Nach jedem Stück bezahlt das Binding die neuen
  Knoten wie `document.write`, bevor das nächste beginnt. So kann ein
  kurzes Markup, das viele Knoten anlegt, etwa durch wieder aufgebaute
  Formatierungselemente, die Grenze für den Speicher nicht weit
  überschreiten.
- Ein Wechsel des Fokus und die Gruppe eines Radios bezahlen die Vorfahren
  und den Baum, den sie durchsuchen. Seit 19d bezahlt auch eine Änderung
  von `checked`, `name`, `type` oder `form` an einem `input`, die die
  Regel der Radiogruppe anwenden kann
  (`Document::may_settle_radio_group`), vorher den ganzen Baum, ebenso
  das Zurücksetzen eines Radios mit `checked`; beim Einfügen zählen
  gewählte `input` wie `option`.
- Formularelemente bezahlen ihren Besitzer wie einen Weg zu den
  Vorfahren, `form.elements` und die Namen am `form` wie eine
  Sammlung. Neue Werte von `input`, `textarea` und `output` zählen wie
  Daten mit dem Unterschied gegen `Scripting::dom_bytes`; `select()` und
  die Auswahl bezahlen den Text des `textarea`, das sie messen. Der
  Setter von `length` an `select` legt höchstens 100.000 Optionen auf
  einmal an, wie HTML es verlangt, und bezahlt sie wie neue Knoten.
- Neue Knoten zählen gegen `Scripting::dom_bytes` (`DOM_BYTES` = 256 MiB):
  128 Bytes je Knoten und 2 Bytes je Codeeinheit, bei Elementen und
  Attributen auch der Präfixe. Das Dokument gibt keinen
  Knoten frei, also rechnet die Seite nach jedem Algorithmus, der Knoten
  anlegen kann, und nach den Mikroaufgaben des Dokuments ab, was seitdem
  neu ist (`WindowHost::charge_growth`), auch Kopien, die nebenbei
  entstehen, etwa für `selectedcontent`. Was der Parser der Seite
  anlegt, zählt nicht, außer es kommt aus Geschriebenem; er hat seine
  eigene Grenze, `Scripting::parser_bytes` (`PARSER_BYTES` = 256 MiB,
  dieselbe Rechnung). Darüber verwirft er den Rest der Eingabe und endet
  wie am Dateiende, ohne Bericht; Skripte danach laufen nicht mehr.
  Seiten ohne Skripte haben dieselbe Grenze (`mb_html::MAX_PARSED_BYTES`).
  Doppelte Attribute eines Tags findet der Parser über eine Menge ihrer
  Namen. Ein `<html>` oder `<body>` im Modus „in body“ prüft gegen die
  gemerkten Namen der Attribute, die das Element schon hat; sie gelten,
  bis sich seine Attribute anders als durch den Parser ändern
  (`Document::attribute_version`). So wächst die Arbeit nicht mit dem
  Quadrat der Zahl der Attribute.
  Der Parser zählt außerdem, welche Elemente im Stapel offener Elemente
  stehen; ob ein Element eines Namens offen oder im Bereich ist, sagt das
  ohne Suche, wenn keins offen ist. Neue Knoten ohne Kinder fügt
  `mb-dom` ohne Weg zu den Vorfahren ein. Was trotzdem sucht, zählt gegen
  eine Arbeitsgrenze von 16 Mio. Schritten und 16 je gelesenes Zeichen:
  Schritte durch den Stapel und die Liste aktiver Formatierungselemente
  und die Knoten, die Wege durch den Baum beim Einfügen und Verschieben
  besuchen (`Document::visits`). Darüber endet der Parser wie an seiner
  Speichergrenze. Die Seiten der WPT brauchen im Schnitt 0,03 Schritte je
  Zeichen, keine mehr als einen.
  Für die Auswahl eines `select` führt `mb-dom` je `select` die gewählten
  Optionen seiner Liste und merkt sich Listen, in denen jede Option
  abgeschaltet ist. Eine neue, gewählte oder entfernte Option geht so
  nicht mehr alle Optionen durch; gesucht wird nur, wenn mehrere gewählt
  sind oder die erste mögliche zu wählen ist, und das zählt in
  `Document::visits`.
  `cloneNode` prüft vorher, ob die
  Kopie passt. Neue Daten eines Zeichenknotens zählen nur mit dem
  Unterschied zu den alten; `splitText` schreibt erst gut, was der alte
  Knoten abgibt, und bezahlt dann den neuen. Wird es mehr, gibt es `OutOfMemory`, und die
  Seite hält an wie bei einem vollen Heap.

## Was noch fehlt

Später oder auf anderen Spuren:

- `dataset` an SVG- und MathML-Elementen, `part` mit `DOMTokenList`
  (Shadow DOM), `document.all`
- `moveBefore` aus `ParentNode`, das Knoten verschiebt, ohne sie zu
  entfernen und wieder einzufügen
- der Konstruktor von `ProcessingInstruction` und ihre Pseudo-Attribute,
  die der DOM Standard erst seit Kurzem hat
- Die Tabelle der Namensräume hält URLs als UTF-8; ein Namensraum mit
  einzelnen Surrogaten kommt mit U+FFFD zurück
- Ranges, Traversal, Mutation Observer, `AbortSignal` (Codex). Bis es
  `AbortSignal` gibt, wirft die Option `signal` einen TypeError.
- `rejectionhandled`, das eine schwache Menge der gemeldeten Promises
  braucht
- Von `ElementCreationOptions` lesen `createElement` und
  `createElementNS` nur `is`, und `customElementRegistry` in
  `ImportNodeOptions` wirft einen TypeError
- Handler aus Attributen an SVG- und MathML-Elementen, die Zeile
  eines Attributs in Fehlerberichten
- `window.open`, also `document.open()` mit drei Argumenten
- was die HTML-Elemente über ihre Attribute hinaus tun (siehe
  [Spiegelnde Attribute](#spiegelnde-attribute-19a))
- das `script` von SVG und `<?xml-stylesheet?>`
- Mikroaufgaben des Dokuments selbst (aus `mb-dom`) laufen erst im
  Checkpoint nach der Task, nicht nach jedem Listener
- Die Seite zeichnet nach einer Änderung am Baum noch nicht neu
- Aus 19c: `PointerEvent` (`click()` schickt ein `MouseEvent`),
  `target` für neue Fenster und `download`; `valueOf`, `@@toPrimitive` und die
  Operationen von `Location` als [LegacyUnforgeable] am Objekt (die
  Laufzeit kennt das nur für Attribute) und `ancestorOrigins` (es gibt
  noch kein `DOMStringList`); `label` und `summary` als Aktivierung; Fokus nach CSS über
  `hidden` hinaus, Reihenfolge mit
  `Tab`, `autofocus`, `focus()` an SVG- und MathML-Elementen;
  `hasFocus()` ist immer wahr, denn das Fenster hat immer den
  Systemfokus
- Aus 19d: `files`, `list`,
  `showPicker()`, Farben nach CSS an `input type=color` (bisher nur
  `#rrggbb` und `#rgb`), der Setter für Indizes an `select` und
  `HTMLOptionsCollection`, die Wiederherstellung von Formularen und die
  Eingabe über Tastatur und Maus
- Aus 20a: `open`, `write` und `close` an HTML-Dokumenten ohne
  Browsing-Kontext, `base` in anderen Dokumenten als dem des
  Fensters, ein Speicher, der Dokumente und Knoten wieder freigibt,
  Trusted Types in `parseFromString`, `createContextualFragment` (Ranges,
  Codex) und die anderen neuen Methoden für Markup (seit 22b gibt es
  `setHTMLUnsafe()` und `parseHTMLUnsafe()`)
- Aus 20b: die benannten Eigenschaften von `Document`
  (`document.formName`, [LegacyOverrideBuiltIns])
- Aus 20c: Frames anderer Herkunft (M3); ein Speicher, der Realms
  entfernter Frames freigibt; `MessagePort`, `MessageChannel` und
  `BroadcastChannel`
- Aus 20d-1: neue Fenster (`_blank`, `window.open`), die Traversierung
  des Verlaufs mit `popstate`, ein anderes Dokument im obersten Fenster
  innerhalb der Seite, `unload` beim Entfernen eines `iframe`,
  `visibilitychange` und die Navigation API
- Aus 20d-2a: der
  Körper von POST beim Laden (Fetch, M3), `method=dialog` und `wrap=hard`
- Aus 20d-2b: `Blob.stream()` (Streams), `FileReader`, Blob-URLs,
  Blob und File in `structuredClone` und `postMessage`, die Auswahl von
  Dateien
- Aus 21a: `fetch` (die Tests unter `url/`, die ihre Daten damit laden,
  scheitern daran), `Request` und `Response`, `URL.createObjectURL` und
  `revokeObjectURL`
- Aus 21b: `TextDecoderStream` und `TextEncoderStream` (Streams)
- Aus 22a (zum Teil in 22e): `customElementRegistry`, Stile
  je Shadow Tree und das
  Zeichnen (M4), `adoptedStyleSheets`, `:host-context()`, Fokus in
  Frames, `elementFromPoint()` und die anderen Teile von
  DocumentOrShadowRoot, die Layout brauchen
- Aus 22b: der Sanitizer (`setHTML()`, `parseHTML()` und die Option
  `sanitizer`), Trusted Types, `appendHTMLUnsafe()`,
  `prependHTMLUnsafe()`, die Methoden für Streams und für Nachbarn
  (`beforeHTML()` und Verwandte), `shadowrootcustomelementregistry`
  und das Patchen mit `<template for>`
- Aus 22c (zum Teil in 22e): `connectedMoveCallback` mit
  `moveBefore()`, das synchrone Anlegen im XML-Parser und für `html`,
  `script`, `template` und die Elemente der *adoption agency* im
  HTML-Parser, eigene Registries;
  [CEReactions] an Bindings, die es noch nicht gibt (die Setter für
  Indizes an `select` und `options`, die Methoden von `table`, `width`
  und `height` an `img`, `Range`, `innerText`, `draggable`,
  `spellcheck`, `contentEditable`, ARIA an `Element`, `style`)
- Aus 22d-1: ARIAMixin an `Element` mit den Inhaltsattributen `role`
  und `aria-*`, die vorläufigen ARIA-Attribute und `:state()` in
  Stylesheets, solange es noch kein Layout gibt
- Aus 22d-2a: `formStateRestoreCallback` und der Zustand aus
  `setFormValue()`, denn Formulare werden nicht wiederhergestellt
- Aus 22d-2b: der *validation anchor*, solange keine Oberfläche Meldungen
  zeigt
- Aus 21c: *user validity* mit `:user-valid` und `:user-invalid`,
  `:read-only`, `:read-write`, `:default`, `:indeterminate` und
  `:placeholder-shown`, eine sichtbare Meldung und der Fokus bei
  `reportValidity()` und vor dem Absenden, `tooLong`, `tooShort` und
  `badInput` (Eingaben des Nutzers)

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
  Dazu die Teile der Daten mit `IndexSizeError`, `splitText`,
  `wholeText`, `normalize`, `isEqualNode`, `compareDocumentPosition` auch
  über getrennte Bäume, `createElementNS` mit allen Fehlern,
  `createCDATASection`, `createProcessingInstruction`, `importNode` mit
  allen Formen der Optionen und der Reihenfolge ihrer Getter,
  `adoptNode`, und dass Vergleiche und wachsende Daten Quote kosten.
  Dazu eingefügte Skripte: sofort mit `currentScript`, nur einmal, erst
  im Dokument, über neue Kinder und geänderte Daten, das Beispiel des
  Standards, die Reihenfolge verschachtelter Skripte, Ausnahmen und
  frühe Fehler, kein Checkpoint dazwischen; aus `template.content` als
  Kopie, Import und Original, externe in ihrer Reihenfolge mit `load`,
  Module, Importmaps, Datenblöcke, `nomodule`, Kopien gestarteter
  Skripte, leeres und fehlendes `src`, `load` des Fensters nach Skripten
  aus `DOMContentLoaded`; Verschachtelung bis zum RangeError und
  endloses Einfügen bis zur verbrauchten Quote; `load` erst nach Skripten,
  die Mikroaufgaben aus `DOMContentLoaded`, `readystatechange` und einem
  Modul einfügen. Dazu die Attribute: Namen in HTML und außerhalb,
  ungültige Namen, `toggleAttribute` mit und ohne `force`, `id` und
  `className`, `setAttributeNS` mit allen Fehlern aus *validate and
  extract*, Präfixe beim Ändern, leerer und unbekannter Namensraum, dass
  Sammlungen, Selektoren und `getElementById` Änderungen sehen, dass ein
  gesetztes `src` ein Skript startet, und dass Attribute Quote und
  Speicher kosten und Speicher wieder freigeben. Seit 18a
  (`dom_tests/handlers.rs`) die Ereignishandler: wo sie stehen, ihre
  Deskriptoren und Marken, [LegacyLenientThis], ihre Stelle unter den
  Listenern, Werte, die keine Objekte sind oder sich nicht aufrufen
  lassen, `this`, Abbrechen mit *false*, Ausnahmen, `body` und `frameset`
  mit dem Fenster, `onload` und `onreadystatechange` beim Laden,
  `document.open()`, `onerror` mit fünf Argumenten und *true* und
  `onunhandledrejection`. Seit 18b (`dom_tests/handler_attributes.rs`)
  die Handler aus Attributen: spätes Übersetzen, `toString`, Element,
  Formular und Dokument im Bereich, Abbrechen mit `return false`, Setzen,
  Ändern, Entfernen und Kopieren, Stellen unter den Listenern, Rümpfe, die
  sich nicht übersetzen lassen, `body` mit dem Fenster, eine Seite ohne
  `script`, Attribute aus einem zweiten `<body>`, `document.write()` und
  `document.open()`, auch für Elemente, die erst danach einen Wrapper
  bekommen. Seit 19a (`dom_tests/html_elements.rs`) die Schnittstellen
  der HTML-Elemente mit veralteten, unbekannten und Custom Elements,
  Konstruktoren und Marken, die Arten spiegelnder Attribute mit
  Zeichenketten, URLs, Wahrheitswerten, Zahlen mit allen Grenzen und
  aufgezählten Werten, `hidden`, `translate`, `tabIndex`, `text`,
  `async`, `supports()`, `href` an `base`, die Teile der URL an `a` und
  `area` und `dir` und die Farben am Dokument. Seit 19b
  (`dom_tests/attr_nodes.rs`, `token_lists.rs`, `dataset.rs`,
  `document_collections.rs`) `attributes` als lebende `NamedNodeMap` mit
  Indizes und Namen, `Attr` mit Wert in beide Richtungen, Anlegen,
  Umhängen und Entfernen mit allen Fehlern, Namensräume, Position,
  Kopie und Gleichheit, versteckte Namen mit Großbuchstaben und dass
  `Attr` Speicher kosten; `classList` mit allen Methoden, Fehlern und
  Reihenfolge der Umwandlung, [PutForwards] mit überschriebenem Getter,
  die Listen an den HTML-Elementen mit `supports()` und dass lange
  Listen Quote kosten; `dataset` mit Namen, Lesen, Setzen, Löschen,
  [LegacyOverrideBuiltIns] und Fehlern und dass viele Attribute Quote
  kosten; die Sammlungen des Dokuments und `getElementsByName`, lebend
  und mit Quote. Seit 19c (`dom_tests/ui_events.rs`, `markup.rs`,
  `interaction.rs`) die Unterklassen von `Event` mit ihren
  Wörterbüchern, Vorgaben und Umwandlungen, `createEvent` mit allen
  Namen und die alten `init…Event` auch während des Versands,
  `window.event` in verschachtelten Listenern und nach Ausnahmen;
  `innerHTML` und `outerHTML` lesen und schreiben mit Kontext,
  `template`, Tabellen, Skripten, die nicht laufen, und allen Fehlern, die
  `insertAdjacent…()` mit allen Stellen und Fehlern und dass langes
  Markup mit vielen Knoten in Stücken bezahlt wird und an der Grenze für
  den Speicher anhält; `click()` an Checkboxen und Radios mit `input`,
  `change`, Abbruch, Gruppen und Formularen, deaktiviert, ohne Dokument
  und an einem Kind, `checked` gegen das Attribut, Links zu Fragmenten
  mit `hashchange`, `location` mit allen Teilen, Sprüngen und Fehlern
  und `focus()`, `blur()` und `activeElement` mit den vier Ereignissen,
  nicht fokussierbaren Elementen und dem Fokus nach Entfernen und
  Deaktivieren. Seit 19d (`dom_tests/forms.rs`) Formularbesitzer mit
  Attribut `form`, `form.elements` und `fieldset.elements`, benannter
  Zugriff mit `RadioNodeList`, Bildern und *past names map*, `labels`
  und `control`; `reset()`, `requestSubmit()`, Schaltflächen und
  `SubmitEvent` mit allen Fehlern und dem Typ bei der Aktivierung; die
  Werte je Art und Typ mit Typwechseln, `checked`, `defaultChecked` und
  Kopien; die Auswahl im Text mit allen Arten von `setRangeText()`, dem
  Ereignis `select` und dem Text des `textarea`; `select` und `option`
  mit `options`, `selectedOptions`, `add()`, `remove()`, `length` und
  dem Konstruktor `Option`; `output`, `fieldset` und `legend`;
  Radiogruppen beim Parsen, Einfügen, Umbenennen, Typwechsel und
  Zurücksetzen; `progress` und `meter`; und dass die Regel der
  Radiogruppe ihren Weg durch den Baum bezahlt. Seit 20a
  (`dom_tests/documents.rs`) `DOMImplementation` mit allen drei
  Methoden und ihren Fehlern, `new Document()`, `XMLDocument` und
  `HTMLDocument`, die Angaben neuer Dokumente, Einfügen über Dokumente
  hinweg samt `Attr`, `adoptNode` und `importNode`, die Kopie eines
  Dokuments, Template-Inhalte in ihrem trägen Dokument, URLs in UTF-8
  gegen `about:blank` und was einem Dokument ohne Browsing-Kontext fehlt:
  Skripte, Handler aus Attributen, Handler des Fensters, Fokus, das
  Fenster als Ziel von Ereignissen und `document.write()`. Seit 20c-3
  (`dom_tests/messaging.rs`) Nachrichten zwischen Fenstern: die
  Zustellung in eigener Task mit `origin`, `source` und Klon im Realm des
  Empfängers in beide Richtungen, der Absender hinter `call`, `apply`
  und `Reflect.apply` eines anderen Realms, jede Form von
  `targetOrigin` und die Auflösung der Overloads mit allen Fehlern und
  der Reihenfolge der Getter, gemeinsame Herkunft lokaler Dateien, Frames, die vor der
  Zustellung gehen oder navigieren, übertragene ArrayBuffer mit Sichten
  und alle Fehler beim Übertragen, `structuredClone` mit den Werten des
  Standards, Fehlern, `DOMException`, was sich nicht klonen lässt, und
  der Reihenfolge der Getter, `MessageEvent` mit Konstruktor,
  `initMessageEvent` und `createEvent`, Handler mit `message` und die
  Grenze für wartende Nachrichten. Seit 20d-1 (`dom_tests/navigation.rs`)
  die Navigation: `location` in einem Frame mit `beforeunload` vor und
  `pagehide` und `unload` nach dem Laden, `pageshow`, neues `Window` und
  Verlauf, `replace()`, `reload()` und dieselbe URL ohne neuen Eintrag,
  Links mit Namen, `_self`, `<base target=_parent>`, `_top`, `_blank` und
  unbekannten Namen, `javascript:`-URLs aus `src`, `location` und Links
  mit und ohne Dokument, der *unload counter* für Navigation, `open` und
  `write`, die Rückgabe von `onbeforeunload`, `PageTransitionEvent`,
  `pushState` und `replaceState` mit Klon, URL und allen Fehlern,
  `scrollRestoration`, das `History` jedes Dokuments und `SecurityError`
  für ein Dokument, das nicht mehr gezeigt wird. Seit 20d-2a
  (`dom_tests/submission.rs`) das Absenden: GET mit allen Arten von
  Feldern, die geplante Navigation, die ein zweites Absenden ersetzt und
  `location` verdrängt, ein Formular, das vorher umzieht, Ziel, Methode
  und Adresse von der Schaltfläche, POST in allen drei Formen,
  `mailto:`, `accept-charset` und `_charset_`, `dirname`, das
  Ersetzen des Eintrags, solange das Dokument lädt, und die Grenzen für
  Eintragsliste und geplante Anfragen. Seit 20d-2b
  (`dom_tests/form_data.rs`) Blobs aus allen Arten von Teilen mit Typ,
  `endings`, `slice()` und den drei Promises, Files mit Name und Zeit,
  `FormData` mit allen Methoden, Overloads und Iteratoren, `formdata` mit
  Listener und Handler, `InvalidStateError` und `FormDataEvent`, das
  Absenden mit Einträgen und Dateien aus `formdata` und die Grenze für die
  Bytes der Dateien. Seit 21b (`dom_tests/encodings.rs`) `TextEncoder`
  mit einzelnen Surrogaten, `encodeInto()` in zu kleine, abgelöste und
  verschobene Sichten, `TextDecoder` mit Labels, Namen und allen Fehlern
  der Argumente, `fatal`, Byte-Order-Marks mit und ohne `ignoreBOM` und
  das Dekodieren in Stücken, auch Byte für Byte. Seit 21c
  (`dom_tests/validation.rs`) jeder Zustand von `ValidityState` an den
  passenden Elementen samt umgekehrtem Bereich, Radiogruppe und
  *placeholder label option*, wer geprüft wird, Meldungen und
  `setCustomValidity()`, `invalid` an Elementen und Formularen in
  Baumreihenfolge, die Prüfung vor dem Absenden mit `novalidate` und
  `formnovalidate`, die sechs Pseudoklassen und ein Muster, das ohne Ende
  zurückverfolgt. Seit 21c-2 (`dom_tests/value_as.rs`) `valueAsNumber`
  und `valueAsDate` je Typ in beide Richtungen mit ihren Fehlern, die
  *dirty value flag*, Unterklassen von `Date`, und `stepUp()` und
  `stepDown()` mit Ausrichtung, Grenzen, leeren Werten, dezimalem Runden
  und Datum, Monat, Woche und Zeit über die Grenze von Jahr und Tag. Seit
  21d (`dom_tests/xml_documents.rs`) Frames aus `.xhtml`, `.xml`, `.svg`
  und `.html` mit Typ, Modus, Kodierung und Namensraum, die Reihenfolge
  der Skripte in XHTML (eingebettet, extern, `defer`, `async`,
  `<script/>`, ein `iframe` davor) mit `document.write()` und `open()`,
  eine Seite aus `.xhtml` und ein Frame, dessen XML mittendrin endet und
  danach `parsererror` zeigt. Seit 22a (`dom_tests/shadow_trees.rs`)
  `attachShadow()` mit seinen Fehlern und der Reihenfolge von
  `ShadowRootInit`, Knoten in Shadow Trees mit `isConnected`,
  `getRootNode()`, `innerHTML`, Suche und `:host`, Kopien mit
  `clonable`, Ereignisse mit *retarget*, `composedPath()` an offenen und
  geschlossenen Shadow Roots, `relatedTarget`, `window.event`, Fokus mit
  `activeElement` und `delegatesFocus`, Skripte und Frames in Shadow
  Trees und die Kosten von 1500 verschachtelten Shadow Trees. Seit 22b
  (`dom_tests/declarative_shadow.rs`) deklarative Shadow Roots aus dem
  Parser der Seite, aus `document.write()` und in einem Frame, aber nicht
  aus `innerHTML` und dem `DOMParser`, `attachShadow()` an einem
  deklarativen Shadow Root, `getHTML()` mit seinen Optionen, deren
  Reihenfolge und Fehlern, `setHTMLUnsafe()` an Element, `template`,
  Shadow Root und in XML-Dokumenten, auch mit `runScripts`,
  `Document.parseHTMLUnsafe()` und `shadowRootSlotAssignment`. `cargo
  test -p mb-html tree_builder` prüft die Regeln des Parsers für
  `shadowrootmode` im Dokument, ohne Erlaubnis und beim
  Fragment-Parsing, dazu die Merkmale der `script` beim Fragment-Parsing
  mit und ohne `runScripts` und am Dateiende, `cargo test -p mb-dom serialize`
  die Shadow Roots in der Serialisierung und `cargo test -p mb-dom
  documents` die Erlaubnis je Dokument.
  Seit 22c-1 (`dom_tests/custom_elements.rs`) `define()`, `get()`,
  `getName()` und `whenDefined()` mit ihren Fehlern, die Reihenfolge, in
  der `define()` liest, Konstruktoren der HTML-Elemente, `createElement()`
  mit autonomen und angepassten Elementen und einem Konstruktor, der
  wirft, Upgrades im Dokument, ein Upgrade, das sich selbst wieder
  auslöst, gemeldete Fehler beim Upgrade und Upgrades von Kopien und von
  Elementen des Parsers. Seit 22c-2 dort auch die Rückrufe beim Einfügen,
  Entfernen und Übernehmen, auch in Shadow Trees und in Dokumenten ohne
  Fenster, ihre Reihenfolge mit Upgrades, `attributeChangedCallback` über
  alle Wege zu Attributen, ein Fehler im Rückruf und `is` aus dem
  XML-Parser. Seit 22c-2b dort auch das synchrone Anlegen im HTML-Parser:
  Konstruktor vor Attributen, Einfügen und Kindern, `document.write()`,
  `open()` und `close()` im Konstruktor, ein Konstruktor, der wirft, der
  Microtask-Checkpoint davor, Geschriebenes und beim Wiederherstellen neu
  angelegte Elemente; `cargo test -p mb-html tree_builder` prüft die
  Platzhalter, das Einsetzen und die Kandidaten beim Fragment-Parsing. `cargo test -p mb-dom custom` prüft Zustand, Kandidaten,
  Upgrades in Shadow Trees und die Meldungen für die Rückrufe, `cargo test
  -p mb-html tree_builder` und `cargo test -p mb-xml` das Attribut `is`
  und `cargo test -p mb-style selectors` `:defined`.
  `cargo test -p mb-dom shadow` prüft die Regeln von *attach a shadow
  root*, deklarative Shadow Roots, die Wege durch Shadow Trees,
  *retarget*, Kopien, das Übernehmen, den *focus delegate* auch
  verschachtelt und den Fokus beim Entfernen eines Host;
  `cargo test -p mb-style selectors` `:host` und `:host()`.
- `cargo test -p mb-dom node_api` prüft die Algorithmen: Namen von
  Elementen, Textinhalt, `head`, `body` und `title`, den Titel setzen,
  Einfügen, Ersetzen und Entfernen mit ihren Fehlern, das Zusammenfassen
  von Leerraum, die Nummern der Knoten, das Zählen in Portionen, das
  Zählen neuer Knoten, die Filter der Sammlungen, ihre Namen, den
  Zähler für Änderungen, `getElementById` und die Methoden aus
  `ParentNode` und `ChildNode`, die Teile der Daten, `splitText`,
  `wholeText`, `normalize`, *equals*, `compareDocumentPosition`, *adopt*,
  *validate and extract* und die Tabelle der Namensräume.
  `cargo test -p mb-dom token_list` und `cargo test -p mb-dom dataset`
  prüfen seit 19b die Wörter einer `DOMTokenList` und die Namen von
  `dataset`, `cargo test -p mb-dom serialize` seit 19c das Serialisieren
  mit Maskieren, Namensräumen, `template` und tiefen Bäumen und
  `cargo test -p mb-dom interaction` Zahlen nach HTML, `checked` gegen
  das Attribut, die Gruppen der Radios und was fokussierbar ist, seit
  19d auch die Regel der Radiogruppe; `cargo test -p mb-dom input`
  prüft Zahlen, die Bereinigung je Typ und Typwechsel, seit 21c auch die
  Umwandlung von Datum und Zeit in Zahlen, seit 21c-2 die Umwandlung von
  Zahlen und Date-Objekten in Text bis an das Jahr 1 und das Ende der
  Zeiten eines Date-Objekts, `cargo test -p mb-dom
  validity` seit 21c E-Mail-Adressen und den Rest bei Schritten, seit
  21c-2 das Zählen der Schritte und die Nachkommastellen beim Runden,
  `cargo test -p mb-dom html` den Setter von `selected`, `optgroup` und Optionen, die
  zugleich kommen. `cargo test -p mb-dom documents` prüft seit 20a das
  Dokument neuer Knoten, das Übernehmen samt Attributen, Template-Inhalte
  in ihrem trägen Dokument, auch tief verschachtelte, die Kopie eines
  Dokuments und das Gerüst von `createHTMLDocument`. `cargo test -p
  mb-xml serialize` prüft seit 20a-2 die *XML serialization*: Namensräume
  und Maskieren hin und zurück, Präfixe, leere HTML-Elemente,
  *require well-formed*, Template-Inhalte, die Arbeit und tiefe Bäume;
  `cargo test -p mb-web dom_parsing` `DOMParser`, `XMLSerializer`, die
  Suche nach Namensräumen und Markup in XML-Dokumenten.
  `cargo test -p mb-html fragment_parser` prüft, dass der Fragment-Parser
  in Stücken denselben Baum baut wie am Stück und nach der verlangten
  Menge neuer Knoten anhält, auch wenn sie lange Attribute tragen;
  `cargo test -p mb-html tree_builder` prüft außerdem, dass Geschriebenes
  ebenso in Stücken kommt und denselben Baum ergibt, dass der Parser
  eines Dokuments an seiner Grenze endet und dass ein `<body>` Attribute
  sieht, die sich zwischen zwei Durchläufen geändert haben.
  `cargo test -p mb-html tokenizer` prüft auch ein Tag mit 50.000
  Attributen und zwei doppelten.
  `cargo test -p mb-dom attributes` prüft die Suche nach Namen und nach
  Namensraum, Ändern und Entfernen mit Journal und Version und dass die
  Suche ihre Arbeit meldet, seit 19b auch die `Attr`-Knoten zu ihren
  Attributen und ihre Position.
- `cargo test -p mb-dom html` prüft dazu die Merkmale von `script` und
  welche Skripte das Dokument zum Vorbereiten meldet, `cargo test -p
  mb-xml`, dass der XML-Parser seine Skripte markiert, und seit 21d den
  Parser in Abschnitten: Pausen nach HTML-`script` (nicht nach denen von
  SVG oder anderen Namensräumen), ein `script` als Wurzelelement,
  Skripte, die zwischen zwei Abschnitten das Wurzelelement ersetzen,
  Pausen nach einem `iframe`, ein Dokumentknoten in einem anderen
  Dokument, derselbe Baum wie am Stück, Text, der sich nicht dekodieren
  lässt, und die Grenze für Speicher und Entitäten.
- `cargo test -p mb-js platform` prüft Indizes und Namen in der Laufzeit,
  seit 19b auch benannte Setter und Löscher, mit Testschnittstellen ([m2-bindings-laufzeit.md](m2-bindings-laufzeit.md)).
