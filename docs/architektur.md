# MeinBrowser – Architekturkonzept

Stand: Entwurf vom 24.10.2026, Ziele und Meilensteine am 11.11.2026 mit dem Repository abgeglichen · Status: zur Diskussion

Dieses Dokument beschreibt, wie MeinBrowser aufgebaut werden soll: welche Bausteine es gibt, wo wir bewusst andere Wege gehen als heutige Browser, wie die eigene JavaScript-Engine aussieht, wie Chrome- und Firefox-Erweiterungen laufen sollen und in welcher Reihenfolge wir bauen. Es ist ein Entwurf. Alles, was noch entschieden werden muss, steht gesammelt in [Abschnitt 14](#14-offene-entscheidungen). Wie weit die Umsetzung ist, zeigen [1.3](#13-stand-der-ziele) je Ziel und [12.1](#121-stand-der-meilensteine) je Meilenstein.

## Inhalt

1. [Ziele und Leitplanken](#1-ziele-und-leitplanken)
2. [Die Grundideen](#2-die-grundideen)
3. [Gesamtbild](#3-gesamtbild)
4. [Die Komponenten im Einzelnen](#4-die-komponenten-im-einzelnen)
5. [Erweiterungen für Chrome und Firefox](#5-erweiterungen-für-chrome-und-firefox)
6. [Modifizierbarkeit und Skins](#6-modifizierbarkeit-und-skins)
7. [Ressourcenschonung](#7-ressourcenschonung)
8. [Sicherheit](#8-sicherheit)
9. [Plattformen](#9-plattformen)
10. [Kompatibilität messen](#10-kompatibilität-messen)
11. [Aufbau des Repositorys](#11-aufbau-des-repositorys)
12. [Roadmap und Meilensteine](#12-roadmap-und-meilensteine)
13. [Der Aufwand, ehrlich betrachtet](#13-der-aufwand-ehrlich-betrachtet)
14. [Offene Entscheidungen](#14-offene-entscheidungen)
15. [Quellen](#15-quellen)

---

## 1. Ziele und Leitplanken

**Ziele**

- **Open Source** unter der MIT-Lizenz (wie im Repository festgelegt).
- **Extrem ressourcenschonend**: wenig Arbeitsspeicher, schneller Start, kaum Energieverbrauch im Leerlauf.
- **Maximal kompatibel**: gemessen an den offiziellen Testsammlungen des Webs (web-platform-tests, Test262 und weitere, siehe [Abschnitt 10](#10-kompatibilität-messen)) und an echten Webseiten.
- **Erweiterungen**: Chrome- und Firefox-Erweiterungen laufen ohne Anpassung.
- **Sicher**: Weder Webseiten noch Erweiterungen noch Angreifer im Netzwerk kommen an Daten anderer Seiten oder an den Rechner (siehe [Abschnitt 8](#8-sicherheit)).
- **Modifizierbar und skinbar**: Aussehen und Verhalten lassen sich ändern, ohne den Browser neu zu übersetzen.
- **Läuft auf jedem System**: Linux, Windows und macOS zuerst, danach Android, BSD und weitere.
- **Eigene Engine und eigener Browsercode**: eine von Grund auf neue Engine ohne fremde Browser-Engines. Als begrenzte Ausnahme kann der Nutzer ein proprietäres Widevine-Modul für DRM aktivieren ([4.13](#413-bilder-audio-und-video)).

Woran wir jedes Ziel messen und wo es heute steht, zeigt [1.3](#13-stand-der-ziele).

### 1.1 Was „komplett eigen“ hier bedeutet

Ganz ohne fremden Code kann kein Programm laufen: Um ein Fenster zu öffnen, ins Netz zu gehen oder die Grafikkarte zu nutzen, muss der Browser mit dem Betriebssystem sprechen. Entschieden am 24.10.2026: Erlaubt sind die Rust-Standardbibliothek sowie die Schnittstellen von Betriebssystem und Grafiktreibern. Den Browsercode darüber bauen wir selbst, auch TLS und Kryptografie. Ergänzend ist ein optionales Widevine-CDM als eng begrenzte Laufzeitausnahme erlaubt; die eigene Engine bleibt davon unabhängig. Im Einzelnen:

| Kategorie | Regel |
|---|---|
| Browserkern und Engine | Alles selbst geschrieben: Parser, DOM, CSS, Layout, Rendering, Schriften, JavaScript, WebAssembly, Netzwerk, TLS, Bilder, Medien, Erweiterungen, Oberfläche. |
| Optionales DRM-Modul | Ein externes, proprietäres Widevine Content Decryption Module (CDM) ist als begrenzte Ausnahme erlaubt. EME-Schnittstelle und CDM-Host schreiben wir selbst; das Modul läuft getrennt und wird nur nach Zustimmung bezogen und aktiviert. Es ist keine Cargo-Abhängigkeit des Browserkerns. Bezug und etwaige Weitergabe setzen entsprechende Rechte voraus; das CDM erhält durch die Browser-Lizenz keine MIT-Lizenz. |
| Rust-Sprache und Standardbibliothek | Erlaubt (`core`, `alloc`, `std`). |
| Schnittstellen des Betriebssystems | Erlaubt: Systemaufrufe, Fenster und Eingabe, Zwischenablage, Barrierefreiheit, Zertifikatsspeicher, Schlüsselbund. Die Anbindung (FFI-Deklarationen) schreiben wir selbst, also keine Crates wie `libc`, `windows-sys` oder `objc`. |
| Grafiktreiber-Schnittstellen | Erlaubt: Vulkan, Metal, Direct3D 12. |
| Werkzeuge, die nicht ausgeliefert werden | Annahme: erlaubt. Gemeint sind Compiler, Cargo, Git, Profiler und Fuzzing-Werkzeuge der Toolchain. Dazu kommt als einzige fremde Crate `libfuzzer-sys` im getrennten Fuzzing-Workspace `fuzz/` (entschieden am 30.10.2026, [14](#14-offene-entscheidungen)). |
| Testsammlungen | Annahme: erlaubt. web-platform-tests, Test262, html5lib-tests und andere sind Prüfmaßstab, kein Bestandteil des Browsers. Bisher holt `tools/testdata` neun Sammlungen in fester Version ([Abschnitt 10](#10-kompatibilität-messen)). |
| Datensätze, die man nicht erfinden kann | Annahme: erlaubt, eingelesen mit eigenen Generatoren. Dazu gehören die Unicode-Zeichendatenbank, CLDR, die IANA-Zeitzonendatenbank, die Public Suffix List, die Liste vertrauenswürdiger Wurzelzertifikate, die HSTS-Preload-Liste, Silbentrennmuster und die IDL-Blöcke aus den Spezifikationen. Die Lizenzen jedes Datensatzes dokumentieren wir im Repository. Bisher liegen unter `data/` fünf Datensätze, jeder mit Quelle, Version und Lizenz in einer `HERKUNFT.md`: die Unicode-Zeichendatenbank, die Daten des WHATWG Encoding Standard, die benannten Zeichenreferenzen und die CSS-Blöcke aus dem HTML Standard sowie die WebIDL-Grammatik. |

**Durchsetzung:** Eine CI-Prüfung (`tools/deps-guard`) lehnt jeden Pull Request ab, dessen `Cargo.lock` ein Paket mit externer Quelle enthält (also mit einem `source`-Eintrag). Weil Pfadabhängigkeiten keinen solchen Eintrag haben, prüft sie zusätzlich die Metadaten von Cargo mit allen Features: Jedes Paket im Abhängigkeitsgraphen, auch optionale Abhängigkeiten, muss ein Mitglied des Workspace sein, und sein Manifest muss nach dem Auflösen symbolischer Verweise im Workspace liegen. Im getrennten Fuzzing-Workspace prüft sie `fuzz/Cargo.lock`: Fremd darf dort nur sein, was `libfuzzer-sys` von crates.io mitbringt ([8.2](#82-schutzschichten), Punkt 14). So bleibt die Regel nicht nur ein Vorsatz. Ein separat geladenes CDM wird von dieser Cargo-Prüfung nicht erfasst und benötigt eine eigene Herkunfts-, Integritäts- und Updateprüfung nach [4.13](#413-bilder-audio-und-video). Die Widevine-Ausnahme erlaubt keine sonstigen fremden Bibliotheken im Browserkern.

### 1.2 Neu, wo es nützt, und exakt, wo das Web es verlangt

Webseiten sehen vom Browser nur sein Verhalten. Dieses Verhalten ist durch Spezifikationen festgelegt (WHATWG, W3C, TC39, Khronos, IETF) und in der Praxis zusätzlich durch das, was Chrome und Firefox tun. Hier dürfen wir nicht abweichen, sonst leidet die Kompatibilität.

Wie wir dieses Verhalten im Inneren herstellen, ist dagegen völlig frei. Dort setzen die Grundideen in [Abschnitt 2](#2-die-grundideen) an. Eine Einschränkung gilt trotzdem: Wo eine bekannte Technik nachweislich am besten funktioniert (zum Beispiel Inline-Caches für JavaScript-Eigenschaftszugriffe), bauen wir sie selbst nach, statt aus Prinzip eine schlechtere zu erfinden. Die Funktionalität soll unter dem Eigenbau nicht leiden.

### 1.3 Stand der Ziele

Stand 22.11.2026, nach PR #125. Die Tabelle nennt zu jedem Ziel den Maßstab und was das Repository davon heute zeigt. Den Stand je Meilenstein enthält [12.1](#121-stand-der-meilensteine).

| Ziel | Maßstab | Stand |
|---|---|---|
| Open Source | MIT-Lizenz | Erfüllt: `LICENSE` und alle Crates stehen unter MIT. Beitragsregeln fehlen noch ([14](#14-offene-entscheidungen), Punkt 6). |
| Extrem ressourcenschonend | Zielwerte in [Abschnitt 7](#7-ressourcenschonung) | Noch nicht messbar: Es gibt weder Tabs noch Speicherzähler oder Messläufe in der CI, gemessen ist nur die Programmgröße. Angelegt sind der Dokumentspeicher mit 32-Bit-Nummern, der JavaScript-Heap mit 32-Bit-Abständen und das Übersetzen von Funktionen erst beim ersten Aufruf. |
| Maximal kompatibel | Testsammlungen aus [Abschnitt 10](#10-kompatibilität-messen), echte Webseiten | Das Kriterium für M1 ist erfüllt ([12.1](#121-stand-der-meilensteine)). Von Test262 bestehen alle Syntaxläufe; ausgeführt bestehen gut 85 Prozent der Testdateien ohne Intl. Echte Webseiten lassen sich noch nicht laden: Es gibt kein Netzwerk, und Seiten führen keine Skripte aus. |
| Erweiterungen | Die Zielerweiterungen laufen ohne Änderung ([5.4](#54-kompatibilität-prüfen)) | Nicht begonnen, `mb-ext` ist leer. Voraussetzungen sind JavaScript mit DOM-Bindings (M2), Netzwerk (M3) sowie Speicherung und Oberfläche (M5). |
| Sicher | Schutzschichten aus [8.2](#82-schutzschichten) | Vorhanden: Abhängigkeitswächter, CI ohne fremde Actions, `SECURITY.md`, `#![forbid(unsafe_code)]` in allen Crates außer `mb-platform`, `mb-ipc` und `mb-js` (auch `mb-js` enthält bisher kein `unsafe`), 25 Fuzz-Ziele bei Pull Requests mit Codeänderungen und nachts, Arbeits- und Bytebudgets für Seiten und ein Schrittbudget für die Ausführung von JavaScript. Es fehlen Prozessisolation, Sandbox und TLS; bis M5 ist der Browser nur für Entwicklung und Tests gedacht ([8.3](#83-sicherheit-in-jedem-meilenstein)). |
| Modifizierbar und skinbar | Skins, Anordnung und Mods aus [Abschnitt 6](#6-modifizierbarkeit-und-skins) | Nicht begonnen, `mb-ui` ist leer. Das Programm zeigt bisher ein Fenster mit einer Seite, ohne Oberfläche. |
| Läuft auf jedem System | Stufen aus [Abschnitt 9](#9-plattformen) | Fenster, Eingabe und CPU-Bildausgabe laufen unter Linux (X11, unter Wayland über XWayland), Windows und macOS. Die CI baut und testet jeden Pull Request auf je einem Läufer dieser drei Systeme, die Referenztests nur unter Linux. Es fehlen der eigene Wayland-Client, die Ausgabe über die GPU und die Stufen 2 und 3. |
| Eigene Engine und eigener Browsercode | Abhängigkeitswächter ([1.1](#11-was-komplett-eigen-hier-bedeutet)) | Erfüllt: `Cargo.lock` enthält kein fremdes Paket, `fuzz/Cargo.lock` nur `libfuzzer-sys` mit dem, was es mitbringt. Die Widevine-Anbindung ist nicht umgesetzt. |

---

## 2. Die Grundideen

Acht Entscheidungen prägen die Architektur. Zu jeder steht, was sie bringt und wo das Risiko liegt.

| Bereich | Häufiger Weg | MeinBrowser |
|---|---|---|
| Dokumentmodell | Objektbaum, jeder Knoten ein eigenes Heap-Objekt mit Zeigern | Spaltenspeicher mit 32-Bit-Indizes |
| Änderungen verfolgen | viele einzelne „dirty“-Markierungen je Subsystem | ein gemeinsames Änderungsjournal für alle |
| Spezifikationstreue | Spezifikationsschritte als Kommentare von Hand | Spezifikation als Quelltext, generiert und rückverfolgbar |
| Speicherfreigabe | ein Garbage Collector pro Prozess | Speicherregionen pro Dokument, beim Schließen sofort frei |
| Start neuer Fenster und Frames | eingebaute Objekte werden je Realm neu erzeugt oder aus einem Snapshot geladen | geteiltes, unveränderliches Abbild, Objekte entstehen erst bei Bedarf |
| Hintergrund-Tabs | verwerfen und beim Zurückkehren neu laden | einfrieren und als Abbild auslagern, ohne Neuladen |
| Grafik | häufig getrennte Rasterwege für Text und übrige Grafik | eine Vektorpipeline für alles, GPU und CPU rechnen gleich |
| Erweiterungen | je Browser ein eigenes API-Modell | ein Kern, `chrome.*` und `browser.*` aus einer Beschreibung erzeugt |

### 2.1 Spaltenspeicher statt Objektbaum

Das Dokument (DOM) ist kein Geflecht aus Objekten, sondern eine Tabelle. Jeder Knoten ist eine Nummer (32 Bit, plus Generationszähler gegen veraltete Verweise). Seine Eigenschaften liegen in Spalten: Knotenart, Elternknoten, erstes Kind, nächstes Geschwister, Name, Attribute, Text, berechneter Stil, Layout-Ergebnis, Markierungen.

- **Vorteile:** Wenig Speicher (32-Bit-Indizes statt 64-Bit-Zeigern, keine Verwaltungsdaten pro Einzelobjekt). Durchläufe sind cachefreundlich und lassen sich leicht auf Threads verteilen. Rust kommt damit natürlich zurecht, ohne `Rc<RefCell<…>>`-Geflechte. Ein ganzes Dokument lässt sich am Stück kopieren, einfrieren oder auf die Festplatte schreiben.
- **Risiko:** Manche DOM-Operationen (große Teilbäume verschieben, Knoten adoptieren) brauchen sorgfältige Freilisten und Kompaktierung. Das klären wir früh mit Messungen.

### 2.2 Ein Änderungsjournal für alles

Jede Änderung am Dokument landet in einem Journal: Knoten eingefügt, Attribut geändert, Text geändert. Alle Interessenten lesen dasselbe Journal: Stil-Invalidierung, Layout, `MutationObserver`, der Barrierefreiheitsbaum, die Entwicklerwerkzeuge und Erweiterungen.

- **Vorteile:** Eine einzige, prüfbare Stelle für „was hat sich geändert“. Fehler durch vergessene Invalidierung, eine häufige Fehlerquelle in Browsern, werden seltener. Neue Interessenten kommen ohne Eingriffe in den Kern hinzu.
- **Risiko:** Das Journal darf bei massenhaften Änderungen nicht zum Flaschenhals werden. Deshalb fasst es Folgen gleichartiger Änderungen zusammen und wird pro Darstellungsschritt geleert.

### 2.3 Spezifikation als Quelltext

Die WHATWG-Standards sind als Algorithmen geschrieben, viele davon als Zustandsautomaten (HTML-Tokenizer, Baumaufbau, URL-Parser, CSS-Syntax). Diese Teile beschreiben wir in einer kleinen eigenen Beschreibungssprache, nah am Wortlaut der Spezifikation. Ein eigener Generator erzeugt daraus Rust-Code, und jeder erzeugte Schritt trägt einen Verweis auf den Abschnitt der Spezifikation.

- **Vorteile:** Hohe Treue zur Spezifikation. Ändert sich ein Standard (die WHATWG-Standards werden laufend fortgeschrieben), meldet ein Werkzeug, welche referenzierten Abschnitte sich geändert haben. Die Abdeckung wird messbar.
- **Risiko:** Nicht alles lässt sich generieren. Layout und Grafik schreiben wir von Hand. Der Generator ist selbst Code, der gepflegt werden muss, deshalb setzen wir ihn nur dort ein, wo die Spezifikation wirklich tabellarisch ist.

### 2.4 Speicherregionen pro Dokument

Der JavaScript-Speicher ist in Regionen aufgeteilt: eine pro Agent (eine Ereignisschleife im Sinne der HTML-Spezifikation) und darin eine Unterregion pro Dokument. Objekte verschiedener Agents können sich laut Spezifikation nicht gegenseitig referenzieren, sie tauschen nur Kopien aus (`postMessage`, strukturiertes Klonen). Innerhalb einer Region arbeitet ein Garbage Collector mit Generationen.

- **Vorteile:** Wird ein Tab geschlossen, wird seine Region auf einen Schlag freigegeben, ohne Garbage-Collection-Lauf. Gibt es keine Verweise zwischen Dokumenten (der Normalfall), gilt das auch beim Wegnavigieren. Regionen lassen sich einzeln messen, begrenzen und einfrieren.
- **Risiko:** Gleichherkunfts-Frames dürfen Objekte teilen. Solche Verweise erfasst eine Schreibbarriere, und die betroffene Unterregion wird dann normal vom Garbage Collector behandelt statt pauschal freigegeben.

### 2.5 Geteilte, unveränderliche Abbilder

Alles, was in jedem Prozess gleich ist, wird beim Übersetzen einmal vorberechnet und als schreibgeschütztes Abbild per Speicherabbildung (`mmap`) von allen Prozessen geteilt: die Vorlagen aller eingebauten JavaScript-Objekte und DOM-Schnittstellen, das vorübersetzte Standard-Stylesheet, die Unicode-Tabellen. Systemschriften werden ebenfalls nur abgebildet, nicht kopiert.

Ein neues Realm (Fenster, Frame, Worker, Erweiterungskontext) erzeugt seine eingebauten Objekte erst, wenn ein Skript sie tatsächlich anfasst. Jedes Realm bekommt dabei weiterhin eigene Objekte, wie die Spezifikation es verlangt (`Array` im Frame ist nicht `Array` im Hauptdokument). Die Vorlagen dafür, also Gestalt, Eigenschaftstabellen und Code, kommen aus dem geteilten Abbild.

- **Vorteile:** Neue Realms starten fast ohne Kosten. Von vielen hundert DOM-Schnittstellen benutzt eine typische Seite nur einen Bruchteil.
- **Risiko:** Die verzögerte Erzeugung muss für Skripte unsichtbar sein. Das prüfen Test262 und die WPT-Tests zu WebIDL.

### 2.6 Einfrieren statt Verwerfen

Weil Dokument (Spaltenspeicher) und JavaScript-Speicher (Regionen) zusammenhängende Blöcke sind, lässt sich ein Hintergrund-Tab komplett einfrieren: anhalten, komprimieren, auf die Festplatte schreiben. Beim Zurückkehren wird er in seinem genauen Zustand wiederhergestellt, inklusive Formulareingaben, Scrollposition und Skriptzustand, ohne Neuladen.

- **Vorteile:** Sehr viele offene Tabs bei geringem Speicherverbrauch, ohne dass Seiten ihren Zustand verlieren.
- **Risiko:** Seiten mit offenen Verbindungen (WebSocket, WebRTC), laufender Wiedergabe oder geteiltem Speicher mit Workern lassen sich nicht ohne Verlust einfrieren. Für sie gelten Regeln ähnlich denen des Back-Forward-Caches der HTML-Spezifikation: Sie bleiben aktiv oder werden gedrosselt.

### 2.7 Eine Grafikpipeline für alles

Seiteninhalt, Text, Oberfläche und Skins laufen durch dieselbe Pipeline: Das Layout erzeugt eine kompakte Szenenliste (Pfade, Bilder, Glyphen, Effekte), die ein eigener, auf Compute-Shadern basierender Vektor-Renderer auf der GPU zeichnet. Ein CPU-Renderer mit denselben Algorithmen ist Rückfallebene und zugleich Referenz.

- **Vorteile:** Ein Codepfad statt mehrerer. Glyphen sind einfach Pfade. Die CPU-Variante macht Tests deterministisch und läuft auf jedem Gerät, auch ohne brauchbaren Grafiktreiber.
- **Risiko:** GPU-Vektorrasterung mit Compute-Shadern ist ein aktives Forschungsgebiet und anspruchsvoll. Für alte GPUs ohne Compute-Unterstützung zeichnet die CPU und lädt nur fertige Kacheln hoch.

### 2.8 Ein Erweiterungskern, zwei Gesichter

Intern gibt es genau ein Modell für Erweiterungen, mit Fähigkeiten (Capabilities) statt verstreuter Berechtigungsprüfungen. Die APIs beschreiben wir einmal in einem eigenen Beschreibungsformat. Ein Generator erzeugt daraus `chrome.*` (Callbacks und Promises) und `browser.*` (Promises, Firefox-Stil), samt Argumentprüfung und Testgerüsten. Details stehen in [Abschnitt 5](#5-erweiterungen-für-chrome-und-firefox).

---

## 3. Gesamtbild

### 3.1 Prozesse und Zellen

Seit den Spectre-Angriffen gilt: Inhalte verschiedener Websites gehören in getrennte Betriebssystemprozesse, weil Seitenkanäle Speicher innerhalb eines Prozesses auslesen können. Wir nennen eine solche Isolationseinheit **Zelle**.

```mermaid
flowchart LR
  subgraph Steuerung [Steuerprozess]
    UI[Oberfläche]
    TABS[Tabs, Fenster, Profile]
    EXTK[Erweiterungskern]
  end
  subgraph Dienste [Dienstprozesse]
    NET[Netzwerk und TLS]
    GPU[GPU und Compositor]
    STO[Speicherdienst]
  end
  subgraph Inhalt [Inhaltszellen, eine pro Website]
    DOC[DOM, Stil, Layout, JavaScript]
  end
  subgraph Erw [Erweiterungszellen]
    BG[Hintergrundkontexte und Erweiterungsseiten]
  end
  UI --> TABS
  TABS <--> DOC
  EXTK <--> BG
  DOC -- Anfragen --> NET
  BG -- Anfragen --> NET
  DOC -- Szenenlisten --> GPU
  UI -- Szenenlisten --> GPU
  DOC <--> STO
  BG <--> STO
```

- **Steuerprozess:** Oberfläche, Tab- und Fensterverwaltung, Profile, Berechtigungen, Erweiterungskern. Er hat die meisten Rechte und führt kein Webseiten-JavaScript aus.
- **Dienstprozesse:** Netzwerk (inklusive TLS und Cookies), GPU und Compositor, Speicherdienst (IndexedDB, Cache, Verlauf). Auf Geräten mit wenig Speicher lassen sie sich zu einem einzigen Dienstprozess zusammenlegen.
- **Inhaltszellen:** eine pro Website (Schema plus registrierbare Domain laut Public Suffix List). Sie sind stark eingeschränkt (Sandbox) und kommen an Dateien, Netz und Grafik nur über Nachrichten an die anderen Prozesse.
- **Erweiterungszellen:** Hintergrundkontexte, Popups und Optionsseiten von Erweiterungen.
- **Prozesskommunikation (IPC):** eigene, typisierte Nachrichten über Ringpuffer in gemeinsamem Speicher. Die Nachrichtentypen werden aus einer Schnittstellenbeschreibung generiert, damit Absender und Empfänger nie auseinanderlaufen.

### 3.2 Der Weg einer Seite

```mermaid
flowchart LR
  A[Bytes aus dem Netz] --> B[Zeichenkodierung erkennen]
  B --> C[HTML-Tokenizer]
  C --> D[Baumaufbau]
  D --> E[(Dokumentspeicher)]
  E --> J[Änderungsjournal]
  J --> F[Stil]
  F --> G[Layout]
  G --> H[Szenenliste]
  H --> I[Compositor]
  I --> K[GPU- oder CPU-Renderer]
  S[JavaScript] <--> E
```

1. Der Netzwerkprozess liefert Bytes. Die Zeichenkodierung wird nach dem Encoding-Standard erkannt.
2. Tokenizer und Baumaufbau (generiert nach [2.3](#23-spezifikation-als-quelltext)) füllen den Dokumentspeicher. Skripte können den Parser laut Spezifikation anhalten und weiterschreiben (`document.write`). Seit Schritt 17c hält der Parser an jedem `script` an, damit es laufen kann (`mb_html::DocumentParser`), und seit 17f verarbeitet er, was ein Skript mit `document.write` an der Einfügestelle schreibt. Nach `document.open` nimmt ein Parser, den das Skript angelegt hat, das Geschriebene auf, bis `document.close` die Eingabe beendet.
3. Das Änderungsjournal sagt dem Stilsystem, welche Knoten neu zu berechnen sind.
4. Das Layout erzeugt einen unveränderlichen Fragmentbaum und daraus die Szenenliste.
5. Die Szenenliste geht über gemeinsamen Speicher an den Compositor. Er übernimmt Scrollen und einfache Animationen (Verschiebung, Transparenz) selbst, sodass Scrollen flüssig bleibt, auch wenn JavaScript gerade rechnet.

### 3.3 Threads und Planung

- Jede Inhaltszelle hat einen Hauptthread für die Ereignisschleife (wie es die HTML-Spezifikation vorgibt) und einen gemeinsamen Pool von Hilfsthreads für Stil, Layout, Bilddekodierung, Textformung und Garbage Collection.
- Ein eigener Planer verteilt Arbeit nach Priorität: Eingaben vor Animationsbildern, vor Darstellung, vor normalen Aufgaben, vor Leerlaufarbeit.
- Ein-/Ausgabe läuft über eine eigene Ereignisschicht auf den Mechanismen des Systems: `epoll` unter Linux, `kqueue` unter macOS und BSD, IOCP unter Windows.
- Leerlauf heißt Leerlauf: kein Abfragen in Schleifen, gebündelte Timer, keine Darstellung ohne Änderung.

---

## 4. Die Komponenten im Einzelnen

Dieser Abschnitt beschreibt das Ziel. Was davon schon umgesetzt ist, steht im Stand in [Abschnitt 11](#11-aufbau-des-repositorys).

### 4.1 Fundament

Gemeinsame Bausteine für alle anderen Teile: Arenen und typisierte Indizes, Interning von Zeichenketten (Atome für Tag- und Attributnamen), Bitmengen, kompakte Zeichenketten (Latin-1 oder UTF-16), Fehler- und Protokollierungstypen sowie ein Speicherzähler je Subsystem, damit jeder Bereich seinen Verbrauch kennt.

### 4.2 Plattformschicht

Die einzige Stelle, die mit dem Betriebssystem spricht. Sie bietet dem Rest eine kleine, einheitliche Schnittstelle: Fenster, Eingabeereignisse, Zwischenablage, GPU-Oberfläche, Ein-/Ausgabe-Ereignisse, Dateizugriff, Prozesse und Sandbox, Systemschriften, Zertifikatsspeicher, Schlüsselbund, Barrierefreiheit und Eingabemethoden.

| System | Fenster und Eingabe | Grafik |
|---|---|---|
| Linux | eigener Wayland-Client und eigener X11-Client (beides dokumentierte Protokolle über Sockets, ohne `libwayland` oder `libX11`); der X11-Client steht, unter Wayland läuft er bis zum eigenen Wayland-Client über XWayland | Vulkan, sonst CPU über gemeinsamen Speicher |
| Windows | Win32 | Direct3D 12, alternativ Vulkan, sonst CPU |
| macOS | AppKit über die Objective-C-Laufzeit | Metal, sonst CPU |
| Android | NDK-Schnittstellen (Native Activity) | Vulkan, sonst CPU |

Unter Linux sind viele „Systemfunktionen“ in Wirklichkeit Bibliotheken (fontconfig, libdbus, libwayland). Diese ersetzen wir durch eigene Implementierungen der zugrunde liegenden Protokolle und Dateiformate, zum Beispiel einen eigenen D-Bus-Client für Barrierefreiheit und Eingabemethoden.

### 4.3 Text und Unicode

- **Unicode-Tabellen** generieren wir aus der Unicode-Zeichendatenbank: Eigenschaften, Normalisierung (UAX #15), bidirektionaler Text (UAX #9), Zeilenumbruch (UAX #14), Segmentierung (UAX #29), internationalisierte Domainnamen (UTS #46).
- **Schriften:** eigener Leser für TrueType, OpenType (inklusive CFF und CFF2), variable Schriften, Farbschriften für Emoji (COLR, CBDT, sbix), WOFF und WOFF2 (mit eigenem Brotli-Dekoder). Für einige Systemschriften von macOS brauchen wir zusätzlich AAT-Tabellen.
- **Textformung (Shaping):** eigene Umsetzung von OpenType GSUB und GPOS, zuerst für lateinische, kyrillische und griechische Schrift, danach Arabisch, Hebräisch, indische Schriften, Thai und ostasiatische Schriften. Das ist einer der aufwendigsten Teile des ganzen Projekts.
- **Glyphen** sind Pfade und laufen durch die normale Grafikpipeline. Kleine Größen werden in einem Glyphenatlas zwischengespeichert.
- **Schriftauswahl und Ersatzschriften:** eigener Index der Systemschriften (Verzeichnisse und Systemschnittstellen), zwischengespeichert pro Profil.

### 4.4 Parser

| Parser | Grundlage | Hinweis |
|---|---|---|
| Zeichenkodierung | WHATWG Encoding | alle dort gelisteten Kodierungen, Tabellen aus den Daten des Standards generiert |
| URL | WHATWG URL | generierter Zustandsautomat, IDNA aus UTS #46 |
| HTML | WHATWG HTML | Tokenizer und Baumaufbau generiert, inklusive Fehlerbehandlung und Quirks-Modus |
| XML und XHTML, SVG | XML 1.0, Namespaces | eigener, nicht validierender Parser |
| CSS | CSS Syntax Level 3 | Tokenizer und Grundgrammatik generiert, Eigenschaftsgrammatiken aus einer Beschreibungsdatei |
| JSON | ECMA-404 | geteilt mit der JavaScript-Engine |
| JavaScript und WebAssembly | ECMA-262, WebAssembly | siehe [4.9](#49-javascript-und-webassembly) |

### 4.5 Dokumentspeicher (DOM)

- Spaltenspeicher wie in [2.1](#21-spaltenspeicher-statt-objektbaum), Änderungsjournal wie in [2.2](#22-ein-änderungsjournal-für-alles).
- JavaScript-Wrapper sind schlanke Verweise der Form (Realm, Knotennummer, Generation). Darum können mehrere Welten (Seite und Inhalts-Skripte von Erweiterungen) denselben Knoten mit getrennten Wrappern sehen, was die Erweiterungen in [Abschnitt 5](#5-erweiterungen-für-chrome-und-firefox) brauchen.
- Shadow DOM, Slots, Custom Elements, Ranges und Selection und `TreeWalker` setzen auf denselben Spalten auf.
- Darstellung und Skript sehen konsistente Versionen: Der Renderer liest einen Schnappschuss, während das Skript schon weiterarbeitet.

### 4.6 Stil

- Eigener Selektor-Abgleich mit Vorfiltern über die Vorfahrenkette, Kaskade mit Ebenen (`@layer`), Containerabfragen, `:has()` und Verschachtelung.
- **Stil-Interning:** Gleiche berechnete Stile werden nur einmal gespeichert. Die meisten Knoten einer Seite teilen sich wenige Stilvarianten.
- Berechnung parallel über Teilbäume, angestoßen durch das Änderungsjournal.
- Animationen und Übergänge (CSS Animations, Transitions, Web Animations) laufen über eine gemeinsame Zeitleiste. Was der Compositor allein kann, gibt die Zelle an ihn ab.

### 4.7 Layout

- **Layout als reine Funktion:** Eingabe sind ein Knoten und die Randbedingungen (verfügbare Breite und Höhe, Schreibrichtung), Ausgabe ein unveränderliches Fragment. Ergebnisse werden nach (Knoten, Randbedingungen, Stilversion) zwischengespeichert. Erneutes Layout berechnet nur, was sich wirklich geändert hat.
- **Formatierungskontexte** (Block, Inline, Flex, Grid, Tabelle, Mehrspaltig, Positionierung, Floats) sind getrennte Module mit gemeinsamer Schnittstelle. Unabhängige Kontexte werden parallel berechnet.
- **Inline-Layout:** Bidi, Zeilenumbruch, Silbentrennung, vertikale Schrift, Ruby.
- **Später:** Seitenlayout für den Druck (Paged Media).

### 4.8 Grafik

- **Szenenliste:** kompaktes Binärformat mit Pfaden, Bildern, Glyphenfolgen, Verläufen, Masken, Filtern und Mischmodi. Inhaltszellen und Oberfläche erzeugen beide Szenenlisten.
- **GPU-Renderer:** Compute-Shader zerlegen Pfade in Kacheln und rastern sie (siehe [2.7](#27-eine-grafikpipeline-für-alles)).
- **CPU-Renderer:** dieselben Algorithmen in Rust, für Tests, Rückfall und Geräte ohne geeignete GPU.
- **Eigener Shader-Übersetzer:** Wir brauchen ihn ohnehin für WebGL (GLSL ES) und WebGPU (WGSL). Er übersetzt sowohl diese Sprachen als auch unsere eigenen Shader nach SPIR-V (Vulkan), MSL (Metal) und HLSL (Direct3D). Ein Übersetzer, drei Nutzer.
- **Compositor:** Ebenen für Scrollbereiche, Videos, Canvas und Animationen. Auch Frames aus anderen Inhaltszellen werden hier zu einem Bild zusammengesetzt.
- **Canvas 2D, WebGL, WebGPU** bauen auf derselben GPU-Abstraktion auf.

### 4.9 JavaScript und WebAssembly

Ziel ist vollständiges ECMAScript in der jeweils aktuellen Ausgabe einschließlich der Internationalisierungs-API (ECMA-402), gemessen mit Test262.

**Ausführungsstufen**

1. **Parser:** erzeugt einen kompakten Syntaxbaum in einer Arena. Funktionskörper werden zunächst nur vorgeprüft und erst beim ersten Aufruf vollständig übersetzt. Die „early errors“, die die Spezifikation vorschreibt, werden trotzdem sofort gemeldet.
2. **Bytecode:** registerbasiert mit Akkumulator und kompakt. Übersetzter Bytecode wird pro Skript-Hash auf der Festplatte zwischengespeichert, sodass wiederholte Besuche ohne erneutes Parsen auskommen.
3. **Interpreter:** läuft überall und ist die Grundlage für alle Plattformen, auch für die, auf denen kein JIT erlaubt ist. Aufrufe zwischen JavaScript-Funktionen laufen über einen eigenen Stapel von Rahmen statt über den Rust-Stapel, und Aufrufe in Endposition sind echte Endaufrufe (ECMA-262, Abschnitt 15.10).
4. **Basis-JIT:** setzt vorgefertigte Maschinencode-Bausteine je Bytecode zusammen, zuerst für x86_64 und AArch64.
5. **Optimierender JIT (später):** eigene SSA-Zwischendarstellung, die JavaScript und WebAssembly gemeinsam nutzen. Ein Backend, zwei Sprachen.

Ein JIT-freier Modus bleibt immer verfügbar, als Sicherheitsoption und für eingeschränkte Plattformen.

Stand zu Stufe 1 (Schritt 12 in [12.2](#122-nächste-schritte)): Der Parser kann Funktionsrümpfe vorprüfen (`mb_js::parser::PreCheck`). Eine zweite Grammatik gibt es dafür nicht: Er liest jeden Rumpf wie bisher, mit allen frühen Fehlern, und verwirft danach seine Knoten. Es bleiben die Lage der öffnenden Klammer, der Kontext im Rumpf, die Parameter und eine Zusammenfassung dessen, was der Rumpf von den Funktionen außen braucht: Namen, `this`, `arguments`, `new.target`, `super` und direktes `eval`. Beim Nachlesen (`Ast::expand`) liest derselbe Parser nur den Rumpf noch einmal, hängt seine Knoten an denselben Baum an und ergänzt die Analyse für den Übersetzer; die Namen behalten ihre Nummern, weil der Baum sie beim Verwerfen nicht vergisst. Feldinitialisierer, `static`-Blöcke und Pfeilfunktionen mit einem Ausdruck als Rumpf bleiben immer ganz, ebenso Rümpfe unter einer einstellbaren Zahl von Knoten und solche, die tiefer verschachtelt sind als eine einstellbare Grenze. Ob das Ergebnis dasselbe ist, prüft `mb_js::pre_check::compare`: dieselben Fehler, dieselben Funktionen mit derselben Analyse und derselbe Bytecode für das Script oder Modul und jede Funktion darin, einmal wie zur Laufzeit mit Nachlesen erst vor dem Übersetzen und einmal mit allen Rümpfen vorher nachgelesen. Alle 48.517 Syntaxläufe von Test262 ergeben vorgeprüft dasselbe wie ganz gelesen, und das Fuzz-Ziel `js-pre-check` vergleicht beliebige Eingaben mit verschiedenen Grenzen.

Zur Laufzeit liest der Agent Scripts, Module und Code aus `eval` so (`Agent::set_pre_check`, Vorgabe `PreCheck::DEFAULT`). Erst der erste Aufruf einer Funktion liest ihren Rumpf nach, dann wird sie übersetzt. Code aus dem Konstruktor `Function` und Scripts, die in den Zwischenspeicher für Bytecode kommen, liest er ganz, denn dort wird ohnehin alles gleich übersetzt. Die Vorgabe prüft Rümpfe ab 32 Knoten vor, die höchstens 128 Ebenen tief verschachtelt sind, und behält Funktionsausdrücke direkt hinter `(` oder `!`, die meist sofort aufgerufen werden, wie `(function () { … })()`. Die Grenze für die Tiefe hält den Stapel klein: Mit ihr reicht im Debug-Build ein Faden mit 1 MiB Stapel für das Nachlesen in der tiefsten Verschachtelung, die das Stapelbudget erlaubt, noch bei einem Budget von 640 KiB; das ist mehr, als das Übersetzen eines Rumpfs braucht, den der Parser gerade noch annimmt. Ohne die Grenze reichte es nur bis 448 KiB. Gemessen im Release-Build an den größten Dateien aus `harness/` von Test262: Die Tabellen des Baums sind nach dem Lesen nur noch 8 bis 28 Prozent so groß, das Lesen dauert 3 bis 8 Prozent länger, und wer alle Funktionen aufruft, liest ihre Rümpfe ein zweites Mal; das kostet 80 bis 90 Prozent des ersten Lesens. Die Vorprüfung spart also Speicher für Funktionen, die nie laufen, und kostet Zeit für die, die laufen. Über alle Tests von Test262, die sich als Script lesen lassen, bleiben 93,5 Prozent der Bytes, denn dort steht der meiste Code außerhalb von Funktionen. Die Messung wiederholt `measure_pre_check` in `crates/mb-js/src/parser/lazy/measure.rs`.

Stand zu Stufe 2 (Schritt 11 in [12.2](#122-nächste-schritte)): Übersetzter Bytecode von Scripts lässt sich speichern und wieder laden (`mb_js::code_cache`), in einem Zwischenspeicher, den der Host dem Agent gibt: im Arbeitsspeicher oder auf der Platte. Der Speicher auf der Platte (`mb_storage::cache`) legt jeden Eintrag als eigene Datei in einen Ordner, ersetzt Dateien nur als Ganzes und hält eine Grenze für die Bytes aller Einträge; wird es mehr, entfernt er den Eintrag, der am längsten nicht gebraucht wurde, auch über einen Neustart hinweg. Die Dateien liest und schreibt `mb-platform`, `mb-js` selbst greift nicht auf Dateien zu. Der Schlüssel ist SHA-256 über eine Kennung, die Fassung des Formats, die Kennung des Baus der Engine und den Quelltext. Die Kennung des Baus ist SHA-256 über die Quellen von `mb-js` und den Crates, von denen es abhängt, und entsteht beim Bauen; eine geänderte Engine findet die Einträge einer anderen also nie. Beim Speichern werden alle Funktionen des Scripts gleich mit übersetzt, und neben ihrem Code steht, was die Laufzeit sonst aus dem Syntaxbaum liest; ein geladenes Script läuft darum ganz ohne Syntaxbaum. Weil ein Eintrag beschädigt oder untergeschoben sein kann, prüft das Laden ihn streng nach den Regeln, die der Übersetzer einhält, und der Interpreter begrenzt Register und Aufrufe zusätzlich auf den eigenen Rahmen. Module und Code aus `eval` und `Function` werden noch nicht gespeichert.

**Laufzeit**

- **Objektmodell:** Objektgestalten (Shapes) mit Inline-Caches, dichte und dünn besetzte Array-Elemente. Das ist bewährte Technik, die wir eigenständig umsetzen.
- **Werte:** 64-Bit-Darstellung mit eingebetteten Zahlen (NaN-Boxing, ganze Zahlen im Bereich von `i32` mit eigenem Kennzeichen). In Objekten gespeicherte Verweise sind innerhalb einer Region 32-Bit-Abstände (Regionen bis 4 GiB), das spart Speicher.
- **Speicher:** Regionen wie in [2.4](#24-speicherregionen-pro-dokument), präziser und verschiebender Garbage Collector mit Generationen. Er sammelt kopierend nach Cheney in zwei Generationen: Neue Zellen liegen in einer Kinderstube von 2 MiB, eine junge Sammlung kopiert ihre Überlebenden in alte Seiten, und eine Schreibbarriere merkt sich alte Zellen mit Verweisen auf junge. Wie der Interpreter kommt er ohne `unsafe` aus, das braucht erst der JIT. Verweise aus Rust-Code laufen über typisierte, bereichsgebundene Handles, sodass der Collector jeden Verweis kennt.
- **Zeichenketten:** Latin-1 oder UTF-16 je nach Inhalt, Ropes für zusammengesetzte Ketten, Interning für Eigenschaftsnamen.
- **Reguläre Ausdrücke:** eigene Engine mit der vollen JavaScript-Semantik (Rückverweise, Lookbehind, Unicode-Sets) und einem Automaten-Schnellpfad für einfache Muster.
- **Intl:** Daten aus CLDR und der IANA-Zeitzonendatenbank, mit eigenem Generator in kompakte Tabellen übersetzt.
- **Eingebaute Objekte** kommen aus dem geteilten Abbild ([2.5](#25-geteilte-unveränderliche-abbilder)).

**WebAssembly**

Eigener Validierer, Interpreter und Basis-Übersetzer. Später teilt es sich das optimierende Backend mit JavaScript. Zuerst kommt der Kernstandard, danach Erweiterungen wie Threads, SIMD, Ausnahmen und Garbage Collection.

### 4.10 Web-APIs und Bindings

- Die Schnittstellen der Webplattform sind in den Spezifikationen in WebIDL beschrieben. Ein eigenes Werkzeug zieht die IDL-Blöcke aus den Spezifikationen, und ein eigener Generator erzeugt daraus die Bindings: Typumwandlung, Argumentprüfung, Ausnahmen, Prototypen. Rust-Code implementiert nur noch die eigentliche Logik.
- **Bisher vorhanden:** ein eigener WebIDL-Tokenizer, ein iterativer LL(1)-Syntaxparser und ein quellenübergreifender Namensindex mit Arbeits-/Speichergrenzen. Der Index verbindet Partials, benannte Typverweise, Includes und Vererbung und erkennt Namenskollisionen sowie Vererbungs-/Typedef-Zyklen. Die Tabellen erzeugt der eigene `datagen` aus der normativen Grammatik; Corpus- und Fuzztests prüfen die Bausteine. Vollständige Typ-/Memberprüfung, Extended-Attribute-Auswertung und Binding-Generator folgen; API, Grenzen und Prüfpunkte stehen in [m2-webidl-index.md](m2-webidl-index.md) und [m2-webidl-parser.md](m2-webidl-parser.md).
- **Laufzeit für die Bindings (Schritt 17a):** `mb_js::platform` legt je Realm Schnittstellen- und Prototypobjekte nach WebIDL an, sobald sie gebraucht werden, prüft die Marke von Plattformobjekten, legt das globale Objekt mit [Global] über einen Hook des Hosts an und wandelt Werte in die Typen von WebIDL um. Ein Plattformobjekt trägt die Nummer seiner Schnittstelle und drei Plätze für den Host, etwa die Nummer eines Knotens. Seit 17d kann eine Schnittstelle Indizes und benannte Eigenschaften haben (*legacy platform objects*, etwa `NodeList` und `HTMLCollection`), `iterable` mit Werten sein und Mitglieder mit [Unscopable] haben. DOMException gehört zur Laufzeit. Was der Generator ausgeben soll, beschreibt [m2-bindings-laufzeit.md](m2-bindings-laufzeit.md); bis es ihn gibt, entstehen die ersten Bindings von Hand, seit Schritt 17d in `crates/mb-web/src/bindings/` mit den Algorithmen in `mb-dom` (`node_api.rs`, [m2-dom-bindings.md](m2-dom-bindings.md)).
- Die Ereignisschleife, Timer, Microtasks und `requestAnimationFrame` folgen exakt dem Verarbeitungsmodell der HTML-Spezifikation. **Bisher vorhanden (Schritte 17b und 17c):** Eine Seite, die Skripte ausführt, hat einen eigenen Agent mit einem Realm, dessen globales Objekt `Window` ist, eine Warteschlange für Tasks, Microtask-Checkpoints nach jedem Skript und jeder Task, Zeitgeber mit `setTimeout` und `setInterval`, `queueMicrotask`, `reportError`, eine austauschbare Uhr und eine Quote je Task. Der HTML-Parser hält an jedem `script` an; eingebettete und externe klassische Skripte laufen an ihrer Stelle, mit `defer` nach dem Parsen und mit `async` in einer eigenen Task, und das Dokument geht durch `loading`, `interactive` und `complete`. Modulskripte laden ihren Graphen über eine Modulkarte und Importmaps (auch mehrere, zusammengeführt), mit JSON-Modulen, `import.meta` und `import()`. `SharedArrayBuffer` fehlt im globalen Objekt, solange es keine Herkunftsisolation gibt ([m2-ereignisschleife.md](m2-ereignisschleife.md)). Seit 17d laufen auch Skripte, die ein Skript einfügt: eingebettete sofort im Aufruf, der sie einfügt, externe und Module in einer eigenen Task ([m2-dom-bindings.md](m2-dom-bindings.md)).
- **Worker, Service Worker und Worklets** sind eigene Agents mit eigener Region.

### 4.11 Netzwerk und Kryptografie

- **Protokolle:** HTTP/1.1 (RFC 9112), HTTP/2 (RFC 9113 mit HPACK), HTTP/3 (RFC 9114 über QUIC nach RFC 9000, mit QPACK), WebSocket, später WebTransport.
- **Fetch:** Der Fetch-Standard wird als ein einziger Zustandsautomat umgesetzt, den Seiten, Worker, Service Worker und Erweiterungen gemeinsam nutzen. Die Eingriffspunkte für Erweiterungen (`webRequest`, `declarativeNetRequest`) liegen an fest definierten Stellen dieses Automaten.
- **Weitere Bausteine:** HTTP-Cache, Cookies (inklusive Partitionierung), HSTS, CORS, CSP, gemischte Inhalte, Proxy-Unterstützung. PAC-Dateien sind JavaScript und laufen in unserer eigenen Engine.
- **DNS:** eigener Resolver, der die Systemkonfiguration liest, plus DNS über HTTPS (RFC 8484).
- **Kompression:** eigene Dekoder für gzip und Deflate, Brotli und zstd.
- **TLS:** eigene Umsetzung von TLS 1.3 (RFC 8446) und TLS 1.2 für ältere Server, Zertifikatsprüfung mit eigenem ASN.1-, DER- und X.509-Code. Die Wurzelzertifikate kommen aus dem Systemspeicher oder aus einer mitgelieferten Liste.
- **Kryptografie:** AES-GCM, ChaCha20-Poly1305, SHA-2, HMAC, HKDF, X25519, ECDSA P-256 und P-384, RSA, Ed25519 sowie die hybride Post-Quanten-Schlüsselvereinbarung X25519MLKEM768, die aktuelle Browser standardmäßig anbieten. Dieselben Bausteine bedienen die Web Crypto API.

**Wichtig zur Kryptografie:** Wir schreiben sie selbst (siehe [1.1](#11-was-komplett-eigen-hier-bedeutet)). Selbst geschriebene Kryptografie ist aber ein ernstes Sicherheitsrisiko. Schon kleine Fehler, etwa Laufzeiten, die von geheimen Daten abhängen, können Schlüssel verraten. Deshalb gilt:

- Die Kryptografie liegt hinter einer schmalen Anbieter-Schnittstelle, damit sie bei Bedarf austauschbar ist.
- Jede Primitive wird gegen offizielle Testvektoren geprüft (NIST, RFCs, Project Wycheproof), gefuzzt und auf konstante Laufzeit untersucht.
- Vor einer öffentlichen Version prüft ein externes Audit diesen Teil.

Stand: Umgesetzt ist bisher SHA-256 (Teil 11a der Schritte in [12.2](#122-nächste-schritte)), geprüft mit den Testvektoren des NIST und gefuzzt. Die konstante Laufzeit folgt dort aus dem Aufbau, denn SHA-256 verzweigt und liest Tabellen nur nach der Länge der Daten. Ein Werkzeug, das die Laufzeit misst, fehlt noch; für die Verfahren mit geheimen Schlüsseln wird es gebraucht.

SHA-384 und SHA-512 ergänzen den Anbieter nach FIPS 180-4. Beide nutzen dieselbe 64-Bit-Kompression, je einen Anfangswert und getrennte ACVP- und CAVP-Prüfungen. Zwei Fuzz-Ziele vergleichen die Hashwerte mit einem unabhängigen Modell. [FIPS 180-4, August 2015](https://doi.org/10.6028/NIST.FIPS.180-4)

HMAC ist für SHA-256, SHA-384 und SHA-512 hinter derselben Anbieter-Schnittstelle verfügbar. Nachrichten lassen sich stückweise verarbeiten. Der Anbieter liefert vollständige Tags und prüft bei gleicher Länge alle Bytes. Eigene Schlüssel- und Zwischenpuffer werden nach Gebrauch überschrieben. [FIPS 198-1, Juli 2008](https://doi.org/10.6028/NIST.FIPS.198-1)

HKDF ergänzt den Anbieter mit Extract und Expand über HMAC-SHA-256, HMAC-SHA-384 und HMAC-SHA-512. Expand schreibt direkt in den Ausgabepuffer und ist auf 255 Hashblöcke begrenzt. [RFC 5869, Mai 2010](https://www.rfc-editor.org/rfc/rfc5869)

AES-128 und AES-256 ergänzen den Anbieter als Blockchiffren. Die Byte-Ersetzung und ihre Umkehr nutzen Feldarithmetik mit festen Rechenfolgen. AES-GCM authentifiziert die Zusatzdaten und das Chiffrat mit einem vollständigen 128-Bit-Tag. Beim Öffnen wird der Tag vor der Entschlüsselung geprüft. [FIPS 197-upd1, Mai 2023](https://doi.org/10.6028/NIST.FIPS.197-upd1) [NIST SP 800-38D, November 2007](https://doi.org/10.6028/NIST.SP.800-38D)

X25519 ergänzt den Anbieter um die Schlüsselvereinbarung mit der Montgomery-Leiter. Die Leiter tauscht Feldglieder mit Bitmasken. Sie verarbeitet auch nichtkanonische Koordinaten und lehnt ein gemeinsames Geheimnis aus lauter Nullbytes ab. [RFC 7748, Januar 2016](https://www.rfc-editor.org/rfc/rfc7748)

ECDSA prüft Signaturen für P-256 und P-384 hinter der Anbieter-Schnittstelle. Der Anbieter prüft die Koordinaten des öffentlichen Schlüssels und die Wertebereiche der Signatur. Er verarbeitet vorab berechnete SHA-2-Hashwerte und rohe Signaturwerte fester Breite. [FIPS 186-5, Februar 2023](https://doi.org/10.6028/NIST.FIPS.186-5) [NIST SP 800-186, Februar 2023](https://doi.org/10.6028/NIST.SP.800-186)

### 4.12 Speicherung

Ein eigener, absturzsicherer Speicherkern (Schreib-Log plus B-Baum) trägt alles, was dauerhaft gespeichert wird: Cookies, `localStorage`, IndexedDB, Cache API, das Origin Private File System, Verlauf, Lesezeichen, Einstellungen und Erweiterungsspeicher. Passwörter werden zusätzlich mit dem Schlüsselbund des Systems verschlüsselt.

Stand (Schritt 11c in [12.2](#122-nächste-schritte)): In `mb-storage` gibt es bisher nur einen Zwischenspeicher auf der Platte, den für Bytecode ([4.9](#49-javascript-und-webassembly)). Er gehört nicht zum Speicherkern: Was er verliert, wird neu berechnet, darum genügen ihm Dateien, die als Ganzes ersetzt werden, ohne Schreib-Log.

### 4.13 Bilder, Audio und Video

- **Bilder:** PNG, APNG, JPEG (Baseline und progressiv), GIF, WebP (VP8 und VP8L), AVIF (AV1), BMP, ICO, SVG (über die eigene Engine). Bilder werden erst beim Zeichnen in der angezeigten Größe dekodiert und außerhalb des Sichtbereichs wieder verworfen.
- **Audio und Video:** HTML-Medienelemente, Media Source Extensions, Web Audio, später WebRTC. Lizenzfreie Codecs implementieren wir selbst: VP8, VP9, AV1, Opus, Vorbis, FLAC, MP3.
- **Patentbelastete Codecs** (H.264, AAC, HEVC) brauchen sehr viele Webseiten. Hier ist zu entscheiden, ob wir sie über die Medienschnittstellen des Betriebssystems nutzen, die zugleich Hardwaredekodierung bieten. Die Patentlage muss vor einer Veröffentlichung geklärt werden.
- **DRM:** Die EME-Schnittstelle (*Encrypted Media Extensions*), den CDM-Host und die Anbindung an das eigene Mediensystem entwickeln wir selbst. Zusätzlich ist die optionale Nutzung eines proprietären Widevine-CDM vorgesehen. Ein eigenes CDM wäre technisch möglich, benötigt für Inhalte fremder Anbieter aber deren Zusammenarbeit; es ersetzt Widevine bei bestehenden Diensten nicht automatisch.

**Festgelegte Grenzen für die optionale Widevine-Anbindung:**

- **Freiwillig und bedarfsweise:** Widevine ist standardmäßig deaktiviert. Bezug, Installation und Aktivierung erfolgen nur nach informierter Zustimmung. Der CDM-Prozess startet erst für erlaubte DRM-Nutzung; DRM-freie Wiedergabe benötigt ihn nicht. Modul und lokale DRM-Daten müssen entfernbar sein.
- **Eigene Sicherheitsgrenze:** Der selbst geschriebene CDM-Host lädt das Modul in einem eigenen eingeschränkten Prozess, mit schmaler, vollständig geprüfter IPC und Ressourcenlimits. Dateien, Netzwerk und gegebenenfalls geschützte Ausgabepfade werden nur über ausdrücklich freigegebene Schnittstellen vermittelt. Fehlt eine sichere Anbindung, bleibt diese Plattform-/CDM-Kombination nicht unterstützt.
- **Datenschutz:** Zugriffe werden pro Website freigegeben. Dauerhafte DRM-Sitzungen und unterscheidende Kennungen (*distinctive identifiers*) benötigen eine gesonderte Freigabe, soweit sie unterstützt werden. Lokale DRM-Daten werden nach Profil und Herkunft und, wo anwendbar, oberster Website getrennt und sind löschbar. Im Privatmodus wird kein dauerhafter DRM-Zustand angelegt. Verlangt ein Dienst darüber hinausgehende Rechte, kann seine Nutzung eingeschränkt sein.
- **Vertrauenswürdiger Bezug und Updates:** Nur ausdrücklich zugelassene CDM-Versionen aus berechtigten, geprüften Bezugswegen laden; Herkunft und Integrität auch bei Updates prüfen. Eine Website darf keine beliebige native Bibliothek als CDM vorgeben. Lizenzierung und eventuelle Weitergabe des Moduls sind gesondert zu klären.
- **Stand und Grenzen:** Die Anbindung ist noch nicht implementiert. Verfügbarkeit, Anbietervereinbarungen, Zertifizierungen, unterstützte Plattformen und CDM-Schnittstellen, Codecs sowie Ausgabeschutz sind gesondert zu prüfen. Unterstützung bestimmter Streamingdienste und HD-/4K-Wiedergabe sind damit nicht garantiert.

### 4.14 Sicherheit und Sandbox

Das Bedrohungsmodell und alle Schutzschichten im Überblick stehen in [Abschnitt 8](#8-sicherheit). Hier stehen die technischen Bausteine.

- **Rust schützt vor Speicherfehlern**, solange kein `unsafe` im Spiel ist. Darum steht in allen Crates außer wenigen ausgewiesenen (Plattformschicht, JIT, Garbage Collector, IPC) `#![forbid(unsafe_code)]`. Die Ausnahmen werden besonders geprüft und gefuzzt.
- **Sandbox je System:** unter Linux seccomp-bpf, Namespaces und Landlock, unter Windows AppContainer, eingeschränkte Tokens und Job-Objekte, unter macOS die Seatbelt-Sandbox.
- **Fähigkeiten statt Umgebungsrechten:** Eine Komponente bekommt nur Handles auf das, was sie braucht. Eine Inhaltszelle öffnet keine Dateien selbst, sie bekommt sie vom Steuerprozess, wenn der Nutzer sie ausgewählt hat.
- **JIT-Speicher** ist nie gleichzeitig beschreibbar und ausführbar (W^X).
- **Updates** sind signiert, und der Update-Mechanismus ist selbst geschrieben.

### 4.15 Barrierefreiheit und Eingabemethoden

- Der Barrierefreiheitsbaum entsteht aus Dokumentspeicher und Änderungsjournal und wird über die Systemschnittstellen bereitgestellt: UI Automation unter Windows, NSAccessibility unter macOS, AT-SPI über D-Bus unter Linux.
- Eingabemethoden für Chinesisch, Japanisch, Koreanisch und andere Sprachen laufen über TSF unter Windows, `NSTextInputClient` unter macOS sowie IBus oder Fcitx über D-Bus beziehungsweise das Wayland-Protokoll `text-input` unter Linux.
- Beides ist viel Arbeit, darf aber nicht bis zum Schluss warten. Ein Browser ohne Barrierefreiheit ist für viele Menschen nicht benutzbar.

### 4.16 Entwicklerwerkzeuge und Automatisierung

- Eigene Entwicklerwerkzeuge, gebaut mit der eigenen Engine.
- **Protokolle:** WebDriver (klassisch) und WebDriver BiDi, außerdem eine Teilmenge des Chrome DevTools Protocol. Damit lassen sich Werkzeuge wie Selenium und Puppeteer anbinden, und die vollständige Ausführung der web-platform-tests wird möglich.
- **Kopfloser Modus** (ohne Fenster) für Tests und Automatisierung.

---

## 5. Erweiterungen für Chrome und Firefox

### 5.1 Ziel

Erweiterungen aus dem Chrome Web Store und von addons.mozilla.org laufen ohne Änderung. Das betrifft Manifest V3 (Chrome und Firefox) und Manifest V2, das Firefox weiter unterstützt.

### 5.2 Aufbau

```mermaid
flowchart TB
  D[API-Beschreibungen] --> G[Generator]
  G --> C["chrome.* (Callbacks und Promises)"]
  G --> B["browser.* (Promises)"]
  C --> K[Erweiterungskern]
  B --> K
  K --> F[Fähigkeiten und Berechtigungen]
  K --> N[Fetch-Eingriffspunkte]
  K --> T[Tabs, Fenster, Oberfläche]
  K --> S[Speicherkern]
```

- **Ein internes Modell:** Eine Erweiterung besteht aus Manifest, Dateien, Fähigkeiten (aus `permissions` und `host_permissions`) und Kontexten: Hintergrund, Inhalts-Skripte, Erweiterungsseiten (Popup, Optionen, Seitenleiste) und Offscreen-Dokumente.
- **Eine Beschreibung pro API-Namensraum,** erstellt aus der öffentlichen Dokumentation von Chrome und MDN. Abweichungen zwischen den Browsern sind dort ausdrücklich markiert (nur Chrome, nur Firefox, unterschiedliches Verhalten). Der Generator erzeugt beide Gesichter, Argumentprüfung, Dokumentation und Testgerüste.
- **Hintergrund:** Chrome nutzt in Manifest V3 Service Worker, Firefox Hintergrundskripte und Event-Pages. Beides bilden wir auf denselben ereignisgesteuerten Kontext ab, der schlafen gelegt und bei Bedarf geweckt wird. Das spart Speicher.
- **Inhalts-Skripte** laufen in isolierten Welten: ein eigenes globales Objekt pro Erweiterung auf demselben DOM, möglich durch die schlanken Wrapper aus [4.5](#45-dokumentspeicher-dom). Firefox-Besonderheiten wie `wrappedJSObject`, `cloneInto` und `exportFunction` werden ebenfalls unterstützt.
- **Netzwerkeingriffe:** `declarativeNetRequest` wird in einen kompakten Regelautomaten übersetzt, schnell und speichersparend, was Werbeblockern zugutekommt. Blockierendes `webRequest` steht wie in Firefox in allen Manifest-Versionen zur Verfügung, auch für Chrome-Erweiterungen.
- **Pakete:** CRX3 (ZIP mit Protobuf-Kopf und Signaturen) und XPI (ZIP mit Signatur), gelesen mit eigenem ZIP-, Deflate- und Protobuf-Code.
- **Updates** über `update_url` (Chrome) beziehungsweise `browser_specific_settings.gecko.update_url` (Firefox).
- **Themes:** Chrome-Themes (`theme` im Manifest) und Firefox-Themes (`theme`-Schlüssel und Theme-API) werden auf die Design-Token aus [Abschnitt 6](#6-modifizierbarkeit-und-skins) abgebildet.
- **Native Messaging** startet das native Hilfsprogramm über die Prozessschnittstelle des Systems, wie in Chrome und Firefox.

### 5.3 Reihenfolge der APIs

1. `runtime`, `storage`, `i18n`, `permissions`, Inhalts-Skripte und `scripting`
2. `tabs`, `windows`, `action` und `browserAction`, `contextMenus`, `alarms`, `notifications`, `commands`
3. `declarativeNetRequest`, `webRequest`, `webNavigation`, `cookies`
4. `downloads`, `history`, `bookmarks`, `sidePanel` und `sidebarAction`, `offscreen`, `identity`
5. `devtools.*`, sobald die eigenen Entwicklerwerkzeuge stehen

### 5.4 Kompatibilität prüfen

Eine gemeinsame offizielle Testsammlung wie die WPT gibt es für Erweiterungs-APIs nach unserem Kenntnisstand nicht. Die W3C WebExtensions Community Group arbeitet an einer gemeinsamen Grundlage, der wir folgen. Wir bauen zusätzlich eigene API-Tests aus der Dokumentation und eine Liste realer Zielerweiterungen als Abnahmetest, zum Beispiel uBlock Origin, Dark Reader und Bitwarden.

Offen ist, wie die Installation direkt aus den Stores aussieht, denn beide Stores haben eigene Nutzungsbedingungen (siehe [Abschnitt 14](#14-offene-entscheidungen)).

---

## 6. Modifizierbarkeit und Skins

Der Browser soll sich auf vier Ebenen anpassen lassen, von einfach bis tief.

1. **Skins:** Die Oberfläche wird von der eigenen Engine gezeichnet, beschrieben in einer deklarativen Teilmenge von HTML und CSS. Ein Skin ist eine Datei mit Design-Token (Farben, Abstände, Schriften, Radien) plus beliebigem CSS für die Oberfläche. Skins lassen sich im laufenden Betrieb wechseln. Chrome- und Firefox-Themes werden automatisch übersetzt.
2. **Anordnung:** Leisten, Knöpfe und Seitenleisten sind frei anordenbar. Die Anordnung steht als Klartext in einer Datei und lässt sich teilen.
3. **Erweiterungen:** wie in [Abschnitt 5](#5-erweiterungen-für-chrome-und-firefox).
4. **Mods:** WebAssembly-Module mit einer eigenen Fähigkeiten-API für Oberfläche, Tabs, Tastenkürzel, eigene Panels und Netzwerk-Hooks. Mods sind abgeschottet, in jeder Sprache schreibbar, die nach WebAssembly übersetzt, und ohne Neustart nachladbar.

Darunter liegt der offene Quelltext mit klaren Crate-Grenzen. Feature-Schalter ermöglichen schlanke Varianten, etwa ohne WebGPU oder WebRTC für schwache Geräte.

Die Oberfläche selbst führt kein JavaScript aus. Ihre Logik ist in Rust geschrieben, eigene Logik kommt über Mods. Das spart einen ganzen JavaScript-Kontext im Steuerprozess. Popups und Optionsseiten von Erweiterungen sind dagegen normale Webseiten und laufen in Erweiterungszellen.

---

## 7. Ressourcenschonung

**Mechanismen**

1. Kompakte Datenstrukturen: 32-Bit-Indizes, Interning, Stil-Teilung ([2.1](#21-spaltenspeicher-statt-objektbaum), [4.6](#46-stil)).
2. Geteilte Abbilder für alles Unveränderliche ([2.5](#25-geteilte-unveränderliche-abbilder)).
3. Alles verzögert: Funktionskörper, eingebaute Objekte, Bilddekodierung, Schriftdaten.
4. Speicherbudgets mit Druckstufen: Unter Speicherdruck werden zuerst Caches geleert (Bilder, Glyphen, Bytecode), danach Hintergrund-Tabs eingefroren und ausgelagert ([2.6](#26-einfrieren-statt-verwerfen)).
5. Energie: keine Abfrageschleifen, gebündelte Timer, stark gedrosselte Hintergrund-Tabs, Darstellung nur bei Änderung, schlafender GPU-Prozess.
6. Zusammenlegbare Dienstprozesse auf schwachen Geräten ([3.1](#31-prozesse-und-zellen)).
7. Messen statt hoffen: Speicherzähler je Subsystem und Messläufe in der CI, damit Rückschritte sofort auffallen.

**Erste Zielwerte.** Das sind Ziele, keine Messungen. Wir überprüfen sie ab Meilenstein M5 an echter Hardware und passen sie an. Die Spalte „Stand“ zeigt, was sich am 11.11.2026 schon messen lässt.

| Kennzahl | Zielwert | Stand |
|---|---|---|
| Kaltstart bis bedienbares Fenster | unter 300 ms | noch nicht gemessen |
| Zusätzlicher Arbeitsspeicher für einen leeren Tab | unter 10 MB | noch nicht messbar, es gibt keine Tabs |
| Aufwachvorgänge eines Hintergrund-Tabs im Leerlauf | höchstens einer pro Minute | noch nicht messbar, es gibt keine Tabs |
| Größe des Programms | unter 40 MB | 3,9 MB unter Linux auf x86_64 (`cargo build --release -p meinbrowser`, rustc 1.97.0). Das Programm bindet JavaScript-Engine, Netzwerk und Oberfläche noch nicht ein, die Zahl sagt also wenig über den fertigen Browser. |

Von den Mechanismen fehlt der siebte noch ganz: Es gibt weder Speicherzähler je Subsystem noch Messläufe in der CI.

---

## 8. Sicherheit

Ein Browser führt ständig fremden Code aus und ist deshalb eines der wichtigsten Angriffsziele auf jedem Rechner. Viele Entscheidungen weiter oben sind darum zugleich Sicherheitsentscheidungen. Dieser Abschnitt bündelt sie, nennt das Bedrohungsmodell und ergänzt, was in den anderen Abschnitten fehlt.

### 8.1 Bedrohungsmodell

| Angreifer | Ziel | Wichtigster Schutz |
|---|---|---|
| Bösartige Webseite | Daten anderer Seiten lesen, aus der Sandbox ausbrechen, Code auf dem Rechner ausführen | Rust, Zellen pro Website, Sandbox, Fuzzing |
| Angreifer im Netzwerk | Verbindungen mitlesen oder verändern | TLS, Zertifikatsprüfung, HSTS, HTTPS zuerst |
| Bösartige oder übernommene Erweiterung | mehr Daten abgreifen, als ihre Berechtigungen erlauben | Fähigkeiten, Erweiterungszellen, Berechtigungsdialoge, Signaturen |
| Bösartiger Mod oder Skin | wie bei Erweiterungen | WebAssembly-Sandbox mit Fähigkeiten, Skins enthalten keinen Code |
| Täuschung des Nutzers | Phishing, gefälschte Adresszeile, gefälschte Dialoge | Regeln für die Oberfläche, Anzeige internationaler Domainnamen, Schutzlisten |
| Lieferkette | Schadcode über Abhängigkeiten, Build oder Updates | keine fremden Crates, abgesicherte CI, signierte Updates |

**Grundannahme:** Irgendwann wird eine Inhaltszelle trotz allem übernommen. Die Architektur muss dafür sorgen, dass eine übernommene Zelle nicht mehr kann als die Seite, die sie anzeigt. Sie darf weder an Daten anderer Websites noch an Dateien oder Netzwerkzugänge kommen, die der Steuerprozess ihr nicht gegeben hat.

### 8.2 Schutzschichten

Jede Schicht soll auch dann noch schützen, wenn die davor versagt hat.

1. **Speichersicherheit:** Rust, `unsafe` nur in drei Crates (`mb-platform`, `mb-ipc`, `mb-js`), jeder `unsafe`-Block mit Begründung. Die Workspace-Lints erzwingen das schon heute ([4.14](#414-sicherheit-und-sandbox)).
2. **Isolation:** eine Zelle pro Website, auch für Frames fremder Websites ([3.1](#31-prozesse-und-zellen)). Dazu kommen die Gegenmaßnahmen gegen Spectre, die die Webplattform vorsieht: Antworten fremder Herkunft, die eine Seite nicht lesen darf, gelangen gar nicht erst in deren Zelle (Opaque Response Blocking). `SharedArrayBuffer` und genaue Zeitmessung gibt es nur in herkunftsisolierten Seiten (COOP und COEP). Zeitstempel werden so vergröbert, wie es die High-Resolution-Time-Spezifikation vorsieht.
3. **Sandbox:** Die Mechanismen der Betriebssysteme aus [4.14](#414-sicherheit-und-sandbox). Eine Inhaltszelle hat keinen direkten Zugriff auf Dateien, Netz oder GPU.
4. **Misstrauische Prozessgrenzen:** Jede Nachricht aus einer Inhalts- oder Erweiterungszelle gilt als möglicherweise bösartig. Der Empfänger prüft sie vollständig, mit Prüfcode, der aus derselben Schnittstellenbeschreibung generiert wird wie die Nachrichten selbst. Die IPC ist der Hauptweg, um aus einer Sandbox auszubrechen, und wird deshalb besonders gefuzzt.
5. **GPU:** Grafiktreiber sind eine große Angriffsfläche. Darum laufen sie in einem eigenen Prozess, und Shader aus WebGL und WebGPU prüft unser Shader-Übersetzer vollständig, bevor ein Treiber sie sieht.
6. **JIT:** Fehler in JIT-Compilern sind in Browsern eine häufige Ursache schwerer Lücken. Gegenmaßnahmen: W^X, ein JIT-freier Modus als Einstellung, und differentielles Fuzzing, bei dem Interpreter und JIT dieselben Programme ausführen und gleiche Ergebnisse liefern müssen.
7. **Netzwerk:** TLS 1.3 bevorzugt, vollständige Zertifikatsprüfung, HSTS mit Preload-Liste, HTTPS zuerst (unverschlüsselte Verbindungen nur nach Warnung), Blockieren gemischter Inhalte, Prüfung von Certificate Transparency und von widerrufenen Zertifikaten (Verfahren noch offen, siehe [Abschnitt 14](#14-offene-entscheidungen)).
8. **Sicherheitsmechanismen der Webplattform,** exakt nach Spezifikation und mit den WPT getestet: Same-Origin-Policy, CORS, Content Security Policy, Trusted Types, Sandbox-Frames, Permissions Policy, Referrer Policy, SameSite-Cookies und sichere Kontexte für mächtige Funktionen.
9. **Berechtigungen:** Kamera, Mikrofon, Standort, Benachrichtigungen und Ähnliches nur mit Zustimmung, nur in sicheren Kontexten, pro Website widerrufbar.
10. **Oberfläche:** Die Adresszeile zeigt die Herkunft eindeutig. Internationale Domainnamen, die mit verwechselbaren Zeichen arbeiten, werden nach den Regeln von UTS #39 (Unicode Security Mechanisms) als Punycode angezeigt. Die Oberfläche des Browsers liegt immer außerhalb des Bereichs, in den eine Seite zeichnen kann. Vollbild und Mauszeigersperre werden deutlich angekündigt.
11. **Erweiterungen, Mods und Skins:** Berechtigungen werden vor der Installation angezeigt, Zugriff auf Websites lässt sich auch erst bei Bedarf erteilen. Erweiterungen laufen in eigenen Zellen, Inhalts-Skripte in isolierten Welten. Mods laufen in der WebAssembly-Sandbox und bekommen nur die Fähigkeiten, die der Nutzer freigibt. Skins sind reine Daten ohne Code und dürfen nur lokale Ressourcen laden, damit sie weder nachladen noch mitlesen können.
12. **Datenschutz:** Vorschlag: Speicher und Cookies werden standardmäßig nach der obersten Website getrennt (Partitionierung), damit eingebettete Inhalte Nutzer nicht über Websites hinweg verfolgen können.
13. **Lieferkette:** keine fremden Crates (der Abhängigkeitswächter läuft bereits in der CI; die Ausnahme für den Fuzzing-Workspace `fuzz/` steht in Punkt 14), keine fremden GitHub Actions (die CI holt den Quelltext selbst mit git; braucht es doch einmal eine Action, wird sie auf einen festen Commit-Hash festgelegt), reproduzierbare Builds als Ziel, Updates signiert mit einem Schlüssel, der nicht auf dem Build-Server liegt.
14. **Fehler finden, bevor andere es tun:** Fuzzing für jeden Parser ab dem ersten Tag (HTML, CSS, URL, JavaScript, Bilder, Schriften, Kompression, TLS, IPC-Nachrichten), nächtlich in der CI. Dafür gibt es `cargo-fuzz` mit libFuzzer in einem eigenen Cargo-Workspace unter `fuzz/`, mit eigenem Lockfile. `libfuzzer-sys` und die Crates, die es mitbringt, sind dort als einzige Ausnahme von „keine fremden Crates“ zugelassen; kein Crate des Browsers hängt von `fuzz/` ab, und weitere fremde Crates deckt die Ausnahme nicht; das prüft `tools/deps-guard` an `fuzz/Cargo.lock` ([Abschnitt 14](#14-offene-entscheidungen)). Elf Ziele prüfen HTML, CSS, URL, XML, PNG, GIF, Deflate/zlib, Schriften, JSON, Encoding und Unicode, das zwölfte (`page`) eine ganze Seite mit Stylesheets und Bildern durch Kaskade, Layout und Zeichnen, das dreizehnte (`js`) Lexer und Parser der JavaScript-Engine samt dem Parser für die Muster regulärer Ausdrücke und das vierzehnte (`js-runtime`) Operationsfolgen auf den vorhandenen Laufzeitbausteinen mit gewöhnlichen Objekten, Arrays, primitiven numerischen Umwandlungen, Umwandlungen in Text und Eigenschaftsschlüssel, Handles und Garbage Collection. Das Laufzeitziel vergleicht eigene Ausführungen bei unterschiedlichen Sammelzeitpunkten. Das fünfzehnte Ziel (`js-execute`) prüft die inzwischen vorhandene Bytecode-/Interpreterpipeline für Scripts und gewöhnliche Funktionen: Beliebige Quellen und erreichbare Funktionsrümpfe werden übersetzt und ihr Bytecode geprüft; bekannte Script- und Funktionsvorlagen besitzen unabhängige Erwartungen, auch für Closures, `arguments`-Objekte sowie Vorgabe- und Restparameter. Zusätzlich laufen beliebige Quellen unter einer kleinen Hostquote, jeweils mit normalen und erzwungenen GC-Zeitpunkten. Das sechzehnte Ziel (`webidl`) prüft WebIDL-Tokenizer, budgetierten Syntaxparser und Namensindex einschließlich Quelltextabdeckung, UTF-8-Grenzen, Fortschritt, Baumstruktur und quellenübergreifender Verknüpfung; ein eigenes Graphmodell liefert unabhängige Erwartungen für Partials, Typverweise, Includes und Vererbungszyklen. Das siebzehnte Ziel (`regexp`) prüft die Engine für reguläre Ausdrücke über `RegExp`, das achtzehnte (`bigint`) die Arithmetik der BigInts mit Gleichungen, die für alle ganzen Zahlen gelten, das neunzehnte (`date`) `Date` mit einem Host, dessen Uhr und Zeitzone aus der Eingabe kommen, das zwanzigste (`arraybuffer`) `ArrayBuffer`, `DataView` und die typisierten Arrays gegen ein Modell der Bytes, das einundzwanzigste (`weak`) `WeakMap`, `WeakSet`, `WeakRef` und `FinalizationRegistry` mit dem Collector gegen ein Modell der Erreichbarkeit, das zweiundzwanzigste (`atomics`) `SharedArrayBuffer` und `Atomics` gegen ein Modell der Bytes und der Warter, das dreiundzwanzigste (`sha256`) SHA-256 aus `mb-crypto` gegen ein unabhängiges Modell, das vierundzwanzigste (`code-cache`) den Zwischenspeicher für Bytecode: Ein Script endet aus dem Speicher wie frisch übersetzt, und ein veränderter Eintrag wird abgelehnt oder läuft ohne Schaden; das fünfundzwanzigste (`js-pre-check`) vergleicht vorgeprüfte Funktionsrümpfe nach dem Nachlesen mit ganz gelesenem Quelltext. Fünf weitere Ziele prüfen `Temporal`, und `page-scripts` lädt eine Seite mit Skripten auf der virtuellen Uhr, führt ihre Tasks, Zeitgeber und Mikroaufgaben mit einer Quote für die ganze Seite aus und zeichnet sie dann. TLS und IPC erhalten Ziele mit ihren Implementierungen, weitere Teile der JavaScript-Engine mit ihren Stufen. Dauerhafte private Aufbewahrung von CI-Rohprotokollen, Fehlerdateien und neuen Korpora ist noch einzurichten. Ziele, Grenzen und der Umgang mit Funden stehen in [docs/fuzzing.md](fuzzing.md).
15. **Begrenzte Arbeit:** Was eine Seite an Rechenarbeit auslöst, bezahlt sie aus einem Budget mit festen Messstellen; ist es verbraucht oder bricht die Oberfläche den Auftrag ab, endet er mit einem Fehler statt weiterzurechnen. Bisher gilt das für Kaskaden-Vorbereitung, Stil und Layout (`mb_base::Budget`) sowie für die Ausführung von JavaScript: Ohne Hostquote gelten 1.000.000 Schritte pro äußerem Aufruf, explizite Quoten und Abbruchsignale bleiben über direkte und native Wiedereintritte geteilt. Ein Hostabbruch ist keine JavaScript-Ausnahme. Parser, Compiler und native Einzeloperationen sind dadurch noch nicht vollständig begrenzt; API, Messstellen und Grenzen stehen in [m2-ausfuehrungsbudget.md](m2-ausfuehrungsbudget.md). Ebenso hat eine Seite ein Bytekontingent für Dokument, Stylesheets, Bilddateien und dekodierte Bilddaten (`mb_web::PAGE_BYTES`). Jeder Abruf erhält das Restbudget als Leselimit; bei null beginnt kein weiterer Abruf. Von lokalen Dateien liest sie nur normale Dateien, keine Geräte oder Pipes, mit der kleineren Grenze aus Restbudget und Dateilimit (`mb_web::read_file_within`). Das Kontingent ist keine Grenze für den gesamten RAM-Verbrauch: zusätzliche Parserdatenstrukturen und feste Tabellen der Dekoder sind davon nicht erfasst. Wiederholte Arbeit wie verschachtelte Selektoren wird innerhalb eines Auftrags gemerkt, damit das Budget nicht schon bei gewöhnlichen Seiten ausgeht.
16. **Umgang mit gemeldeten Lücken:** eine `SECURITY.md` mit vertraulichem Meldeweg (die private Schwachstellenmeldung von GitHub), Sicherheitshinweise zu jeder behobenen Lücke und schnelle Sicherheitsupdates. Vor Version 1.0 prüft ein externes Audit Kryptografie, Sandbox, IPC und JIT.

### 8.3 Sicherheit in jedem Meilenstein

| Meilenstein | Sicherheitsaufgaben |
|---|---|
| M0 | `SECURITY.md` und Meldeweg (erledigt), Abhängigkeitswächter (erledigt), keine fremden GitHub Actions (erledigt) |
| M1 | Arbeits- und Ladebudgets vorhanden; elf Parser-Fuzzing-Ziele, ein Ziel für die ganze Seitenpipeline und nächtlicher CI-Workflow eingerichtet. Dauerhafte private Aufbewahrung von CI-Funden noch offen. |
| M2 | Belastungstests für den Garbage Collector (nächtlich seit Schritt 10: Test262 und GC-lastige Programme im Belastungsmodus, `.github/workflows/belastung.yml`) und differentielle Tests der JavaScript-Engine; `js-runtime` prüft vorhandene Laufzeitbausteine bei unterschiedlichen Sammelzeitpunkten. `js-execute` prüft Bytecode, bekannte Script-/Funktionsvorlagen und beliebige Quellen unter einer kleinen Ausführungsquote, `code-cache` geladenen gegen frisch übersetzten Bytecode. Der Interpreter besitzt Standard- und Hostquoten mit externem Abbruchsignal; Parser-/Compiler- und native Einzelkosten bleiben weiter zu begrenzen. Die Vergleiche ersetzen keine Konformitätstests und schließen M2 nicht ab. |
| M3 | TLS gegen Testvektoren, HSTS-Preload, Certificate Transparency und Widerrufsprüfung |
| M5 | Zellen pro Website und Sandbox auf allen Stufe-1-Systemen, Prüfung aller IPC-Nachrichten, Berechtigungsdialoge, Regeln für die Adresszeile |
| M6 | Signaturprüfung und Berechtigungsanzeige für Erweiterungen |
| M8 | Härtung des JIT, differentielles Fuzzing Interpreter gegen JIT |
| M10 | externes Audit, signierte Updates, Ablauf für Sicherheitsupdates |

**Wichtig:** Vor M5 fehlen Isolation und Sandbox. Bis dahin ist der Browser ausdrücklich nur für Entwicklung und Tests gedacht, nicht für beliebige Websites.

Für M3 prüfen je ein Fuzz-Ziel und NIST-Vektoren SHA-384 und SHA-512 hinter der Anbieter-Schnittstelle.

HMAC wird mit RFC-4231- und NIST-ACVP-Vektoren sowie dem Fuzz-Ziel `hmac` geprüft.

HKDF wird mit RFC-5869- und NIST-ACVP-Vektoren sowie dem Fuzz-Ziel `hkdf` geprüft.

AES und AES-GCM werden mit NIST-CAVP- und ACVP-Vektoren sowie mit den Fuzz-Zielen `aes` und `aes-gcm` geprüft.

X25519 wird mit RFC-7748- und NIST-ACVP-Vektoren sowie mit dem Fuzz-Ziel `x25519` gegen ein unabhängiges Feldmodell geprüft.

ECDSA für P-256 und P-384 wird mit NIST-ACVP- und CAVP-Vektoren sowie mit dem Fuzz-Ziel `ecdsa` gegen algebraische Erwartungen geprüft.

### 8.4 Restrisiken, ehrlich benannt

- **Junge Codebasis:** Selbst Browser mit großen Sicherheitsteams schließen jedes Jahr viele Sicherheitslücken. Eine neue Engine wird anfangs mehr Fehler haben. Für Onlinebanking und vergleichbar heikle Dinge eignet sie sich erst nach dem externen Audit.
- **Eigene Kryptografie:** bewusst entschieden, mit den Gegenmaßnahmen aus [4.11](#411-netzwerk-und-kryptografie), aber ein bleibendes Risiko.
- **Optionales Widevine:** proprietärer Binärcode ist nicht im gleichen Umfang prüfbar wie der eigene Browsercode. Prozessisolation und beschränkte Rechte begrenzen seine Wirkung; seine interne Sicherheit und sein Umgang mit Daten bleiben ein zusätzliches Vertrauen in den Anbieter.
- **Außerhalb unserer Kontrolle:** Betriebssystem, Grafiktreiber und Hardware. Seitenkanäle wie Spectre lassen sich nur eindämmen, nicht ganz beseitigen.

---

## 9. Plattformen

| Stufe | Systeme | Bedeutung |
|---|---|---|
| 1 | Linux (Wayland und X11), Windows 10 und 11, macOS; jeweils x86_64 und AArch64 | Jeder Pull Request wird darauf gebaut und getestet. |
| 2 | Android, FreeBSD | Regelmäßige Builds, Fehler werden zeitnah behoben. |
| 3 | iOS und iPadOS, weitere BSDs, RISC-V | Best-Effort. |

Zu iOS: Apple erlaubt eigene Browser-Engines nur in einzelnen Regionen (in der EU seit iOS 17.4) und nur mit besonderer Berechtigung. Wo das nicht gilt, muss ein Browser auf iOS WebKit verwenden, was unserem Grundsatz widerspricht.

Auf Plattformen ohne JIT-Erlaubnis läuft JavaScript über den Interpreter. Die Engine funktioniert dort vollständig, nur langsamer.

---

## 10. Kompatibilität messen

| Testsammlung | Prüft | Ab |
|---|---|---|
| html5lib-tests | HTML-Tokenizer und Baumaufbau | M1 |
| URL-Testdaten der WPT (`url/`, als JSON ohne JavaScript ausführbar) | URL-Parser | M1 |
| Testdateien von Unicode (`NormalizationTest.txt`, `LineBreakTest.txt` und `IdnaTestV2.txt` aus unicodetools) | Normalisierung, Zeilenumbruch nach UAX #14, IDNA nach UTS #46 | M1 |
| css-parsing-tests (nur die Dateien, die zum aktuellen Entwurf von CSS Syntax passen) | CSS-Tokenizer, Komponentenwerte, Dekodieren von Stylesheets | M1 |
| einzelne Tests der WPT, ohne JavaScript nachgebaut oder in einem kleinen Interpreter nur für Tests: `querySelectorAll()` mit `selectors.js`, die Tests der CSS-Eigenschaften in `css/*/parsing/` | Selektoren, Parsen, Serialisieren und berechnete Werte von CSS-Eigenschaften | M1 |
| webref (aus den Editor's Drafts gelesene CSS-Definitionen) | Grammatik, Anfangswert, Vererbung und Langformen der CSS-Eigenschaften | M1 |
| XML-Testsuite des W3C (über xml-conformance-suite, nur XML 1.0 in der fünften Ausgabe) | XML-Parser | M1 |
| Deflate-Testdaten aus Go (`src/compress/flate/testdata`) und die Fälle aus zlibs `infcover.c` | Deflate | M1 |
| PngSuite und weitere Bilder aus image-png, mit dessen Prüfsummen | PNG-Dekoder | M1 |
| Referenztests der WPT aus `css/CSS2/normal-flow/` (Liste in `tools/testrunner/m1-referenztests.txt`) | Block- und Inline-Layout, Text und Zeichnen | M1 |
| übrige web-platform-tests (testharness.js und Referenztests) | DOM, HTML, CSS, Fetch und alle Web-APIs | M2 |
| Test262 | JavaScript | M2 |
| WebAssembly-Spezifikationstests | WebAssembly | M7 |
| Khronos WebGL Conformance Tests | WebGL | M7 |
| eigene API-Tests und Zielerweiterungen | Erweiterungen | M6 |
| Liste meistbesuchter Seiten | Alltagstauglichkeit | M5 |

- **Ein eigener Testläufer** führt die WPT-Dateien im kopflosen Modus direkt aus, schon bevor WebDriver fertig ist. Später kommt die Anbindung an den offiziellen Testläufer der WPT hinzu, damit die Ergebnisse auch auf wpt.fyi erscheinen. `tools/testrunner` führt die Referenztests für M1 aus und seit Schritt 14a Tests mit testharness.js in einer JavaScript-Shell, bisher die 78 Dateien unter `wasm/jsapi/` mit `global=jsshell` und die 9 unter `js/builtins/weakrefs/`, gegen eine Datei der erwarteten Ergebnisse ([m2-wpt-testharness.md](m2-wpt-testharness.md)). Seit Schritt 14b laufen nachts und für Pull Requests, die die Engine oder den Läufer ändern, alle 1.783 Dateien `*.any.js` der WPT in der Shell, mit Ergebnissen je Bereich in der Zusammenfassung des Laufs und gegen eine zweite Datei der erwarteten Ergebnisse (`.github/workflows/wpt.yml`). Seit Schritt 17e laufen Tests mit testharness.js auch im Dokument, in einer Seite von `mb-web` mit Skripten und virtueller Uhr: 1.369 Dateien aus `dom/events/`, `dom/nodes/`, `html/dom/reflection-*.html` (seit 19a), `html/semantics/scripting-1/`, `html/webappapis/dynamic-markup-insertion/` (seit 17f), `html/webappapis/scripting/`, `html/webappapis/timers/` und `webidl/ecmascript-binding/`, geprüft in jedem Pull Request gegen eine dritte Datei der erwarteten Ergebnisse und jede Nacht gemessen. Die übrigen Sammlungen aus M1 laufen mit `cargo test` in den Crates, die sie prüfen, etwa html5lib-tests in `mb-html`. Test262 läuft ebenso mit `cargo test` in `mb-js`. Neben den 48.517 Syntaxläufen führt eine feste Auswahl 215 Testdateien in 380 Sprachvarianten aus, jeweils mit normaler und erzwungener Garbage Collection (760 Ausführungen), und ein zweiter Lauf alle Dateien unter `test/language/` gegen eine Datei der erwarteten Fehlschläge; ein Rückschritt oder ein unerwarteter Erfolg lässt ihn scheitern. Dort bestehen bisher 43.431 von 43.794 Varianten. Zwei weitere Läufe nehmen ebenso die Teile von `test/built-ins/` und `test/annexB/built-ins/`, deren eingebaute Objekte es schon gibt (die Liste steht im Stand in [Abschnitt 11](#11-aufbau-des-repositorys)); dort bestehen 34.824 von 36.431 und 336 von 356 Varianten. Alle verwenden gemeinsame Arbeits- und logische Heapquoten; Grenzen und Anschlussarbeiten stehen in [m2-test262-ausfuehrung.md](m2-test262-ausfuehrung.md).
- **Jede Nacht** läuft die gesamte Sammlung, die Ergebnisse werden als Zeitreihe je Bereich festgehalten. Jeder Pull Request führt die betroffenen Bereiche aus. Rückschritte blockieren den Merge.
- **Referenztests** werden mit dem CPU-Renderer ausgeführt, damit die Ergebnisse unabhängig von Grafiktreibern sind.
- **Prioritäten** richten sich nach dem, was das Web tatsächlich nutzt. Dafür gibt es öffentliche Nutzungsstatistiken, etwa Chrome Platform Status und das HTTP Archive.
- **Kompatibilität im echten Web:** Quirks-Modus und der WHATWG Compatibility Standard werden umgesetzt. Viele Seiten werten den User-Agent aus, deshalb gibt es wählbare User-Agent-Profile. Seitenspezifische Korrekturen werden, wenn nötig, offen dokumentiert.

---

## 11. Aufbau des Repositorys

Ein Cargo-Workspace, ausschließlich mit eigenen Crates. Vorschlag:

```text
MeinBrowser/
├── Cargo.toml               Workspace
├── crates/
│   ├── mb-base/             Arenen, Indizes, Atome, Zeichenketten, Bitmengen, Speicherzähler
│   ├── mb-platform/         Fenster, Eingabe, Ein-/Ausgabe, GPU-Oberfläche, Sandbox (eigene FFI)
│   ├── mb-ipc/              Prozesskommunikation über gemeinsamen Speicher
│   ├── mb-unicode/          generierte Unicode-Tabellen und Algorithmen
│   ├── mb-encoding/         WHATWG Encoding
│   ├── mb-url/              WHATWG URL
│   ├── mb-html/             Tokenizer und Baumaufbau
│   ├── mb-xml/              XML, XHTML, SVG-Parser
│   ├── mb-json/             JSON-Zerleger, auch für JSON.parse und Manifeste
│   ├── mb-dom/              Dokumentspeicher und Änderungsjournal
│   ├── mb-css/              CSS-Parser und Eigenschaftsgrammatiken
│   ├── mb-style/            Selektoren, Kaskade, berechnete Stile
│   ├── mb-layout/           Formatierungskontexte, Fragmente
│   ├── mb-text/             Schriften, Textformung
│   ├── mb-scene/            Szenenliste
│   ├── mb-raster/           CPU-Renderer
│   ├── mb-gpu/              GPU-Abstraktion, GPU-Renderer, Compositor
│   ├── mb-shader/           Shader-Übersetzer (GLSL ES, WGSL, eigene Shader)
│   ├── mb-js/               JavaScript-Engine
│   ├── mb-temporal/         Rechnung von Temporal: Zeitdauern, Uhrzeiten, Daten mit und ohne Uhrzeit, exakte Zeitpunkte, Zeitzonen mit festem Abstand, Rundung, Texte nach ISO 8601 und RFC 9557
│   ├── mb-wasm/             WebAssembly
│   ├── mb-webidl/           IDL-Leser und Binding-Generator
│   ├── mb-web/              Laden und Darstellen von Seiten, Web-APIs, Ereignisschleife, Worker
│   ├── mb-compress/         Deflate, Brotli, zstd, ZIP
│   ├── mb-crypto/           Kryptografie hinter einer Anbieter-Schnittstelle
│   ├── mb-net/              DNS, HTTP/1.1/2/3, QUIC, TLS, Fetch, Cookies
│   ├── mb-storage/          Speicherkern
│   ├── mb-image/            Bildformate
│   ├── mb-media/            Audio, Video, Codecs
│   ├── mb-ext/              Erweiterungskern und generierte APIs
│   ├── mb-ui/               Browser-Oberfläche, Skins, Mods
│   ├── mb-devtools/         Entwicklerwerkzeuge, WebDriver, CDP
│   └── meinbrowser/         Programm
├── tools/
│   ├── codegen/             Generator für die Spezifikations-Beschreibungen
│   ├── datagen/             Generatoren für Unicode, CLDR, Zeitzonen und weitere Daten
│   ├── deps-guard/          CI-Prüfung: keine externen Abhängigkeiten
│   ├── testdata/            holt externe Testsammlungen in fester Version
│   └── testrunner/          WPT-Läufer (Test262 läuft in mb-js)
├── fuzz/                    Fuzzing mit cargo-fuzz, eigener Workspace
├── data/                    Rohdaten mit Lizenzhinweisen
├── docs/                    Dokumentation (dieses Dokument)
└── tests/                   eigene Tests
```

Große Testsammlungen wie die WPT werden nicht ins Repository kopiert, sondern in der CI in einer festgelegten Version geholt (`cargo run -p testdata`, nur die benötigten Pfade).

**Stand 22.11.2026:** Angelegt sind der Workspace, alle Crates unter `crates/`, `tools/deps-guard`, `tools/datagen`, `tools/testdata` (holt externe Testsammlungen in fester Version nach `target/testdata/`), `tools/testrunner` (die Liste der 398 Referenztests für M1 aus `css/CSS2/normal-flow/` der WPT und ein Läufer, der Test und Referenz mit den Schriften des Systems zeichnet und Pixel für Pixel vergleicht; alle 398 bestehen, die CI prüft das unter Linux; dazu seit Schritt 14a der Läufer für Tests mit testharness.js in einer JavaScript-Shell mit `setTimeout` auf einer virtuellen Uhr, seit 14b sein Lauf über alle Dateien `*.any.js` und seit 17e der Läufer im Dokument, siehe [m2-wpt-testharness.md](m2-wpt-testharness.md)), `data/` und die CI für Linux, Windows und macOS. Inhalt haben bisher `mb-platform` (Fenster mit Eingabe und CPU-Bildausgabe: eigener X11-Client, Win32, AppKit, jeweils mit der Skalierung des Systems für hohe Auflösungen; dazu die Verzeichnisse der Systemschriften und das sichere Lesen lokaler Dateien: nur normale Dateien, geprüft vor dem Öffnen und am offenen Handle, mit Grenze für die Bytes; Schriftdateien lesen `meinbrowser` und `tools/testrunner` beim Indexaufbau und beim Nachladen über `mb-platform::fonts::read_font`, nur aus normalen Dateien mit höchstens 64 MiB je Datei; dies ist keine Grenze für den gesamten Schriftcache oder den RAM-Verbrauch des Parsers; außerdem Ordner für Dateien, die das Programm selbst anlegt: auflisten ohne Verweisen zu folgen, Dateien als Ganzes ersetzen und entfernen, ihre Zeit setzen), `mb-raster` (Zeichenfläche mit Rechtecken auf ganzen Pixeln, geglätteten Kreisen und Pfaden aus Strecken und Bézierkurven mit Kantenglättung, dazu das Testbild und das Zeichnen einer Szene aus `mb-scene` mit einer festen Zahl Gerätepixel je CSS-Pixel), `meinbrowser` (zeigt das Testbild, mit Selbsttest in der CI, und mit `meinbrowser DATEI` eine lokale HTML- oder XHTML-Datei, mit der Skalierung des Systems und mit Scrollen über Mausrad, Touchpad und Tasten; gezeichnet wird auf einem eigenen Faden, das Fenster bleibt bedienbar und bricht überholte Aufträge ab, und zum Scrollen wird nur neu gezeichnet, nicht neu gesetzt), `mb-unicode` (allgemeine Kategorie, kanonische Kombinationsklasse, Bidi-Klasse, Joining-Type, Zeilenumbruchklasse, East Asian Width, Extended_Pictographic sowie ID_Start und ID_Continue für Bezeichner, die Namen der Werte von General_Category und Script und für `\p{…}` in regulären Ausdrücken Script, Script_Extensions, alle binären Eigenschaften aus ECMA-262 und die Emoji-Folgen aus UTS #51, von `tools/datagen` aus der Unicode-Zeichendatenbank 18.0.0 erzeugt, dazu die Normalisierung NFC, NFD, NFKC und NFKD, IDNA nach UTS #46 mit Punycode, Tabelle aus der IDNA-Mappingtabelle 18.0.0, der Zeilenumbruch nach UAX #14 ohne Wörterbücher für südostasiatische Schriften, gegen alle Fälle aus `LineBreakTest.txt` geprüft, die volle und die einfache Faltung der Groß- und Kleinschreibung aus `CaseFolding.txt` und die Umwandlung in Klein- und Großbuchstaben nach Abschnitt 3.13 des Unicode-Standards mit den vollständigen Abbildungen aus `SpecialCasing.txt`, ohne die Regeln für einzelne Sprachen), `mb-encoding` (alle 40 Kodierungen des WHATWG Encoding Standard, Tabellen ebenfalls von `tools/datagen`), `mb-json` (ein JSON-Zerleger ohne Rekursion auf UTF-16-Codeeinheiten, den auch `JSON.parse` in `mb-js` nutzt, und darauf ein Leser für Rohdaten und Testdaten), `mb-url` (URL-Parser nach dem WHATWG URL Standard mit den Gettern und Settern der Klasse `URL`, Hosts mit IDNA, Prozentkodierung und `application/x-www-form-urlencoded`; alle URL-Testdaten der WPT bestehen), `mb-base` (`DomString`, Zeichenketten aus UTF-16-Codeeinheiten wie im DOM, und Arbeitsbudgets mit Abbruch, aus denen Stil und Layout fremder Seiten ihre Arbeit bezahlen), `mb-dom` (Dokumentspeicher als Spaltenspeicher mit Änderungsjournal, Einfügen, Entfernen, Ersetzen und Klonen nach dem DOM Standard, dazu Auswahl und `selectedcontent` von `select` und `option` aus dem HTML Standard und für XML beliebige Namensräume und CDATA-Abschnitte), `mb-html` (Tokenizer und Baumaufbau nach dem WHATWG HTML Standard samt Fragment-Parsing und den benannten Zeichenreferenzen, Tabelle von `tools/datagen`; die Tokenizer-Tests aus html5lib-tests bestehen bis auf `xmlViolation.test`, das nur Werkzeuge betrifft, die aus HTML XML machen, die Baumaufbau-Tests aus den WPT bis auf vier Dateien, die laufende Skripte erwarten; dazu die Zeichenkodierung aus den Bytes mit dem Vorab-Lesen von `meta` und dem Wechsel der Kodierung beim Parsen, gegen die Kodierungstests aus html5lib-tests geprüft), `mb-css` (Dekodieren von Stylesheets, Tokenizer und Parser mit allen Einstiegen nach dem Entwurf von CSS Syntax Level 3, dazu die Mikrosyntax An+B; die Dateien aus css-parsing-tests, die zu diesem Entwurf passen, bestehen bis auf drei begründete Abweichungen), `mb-style` (Selektoren nach dem Entwurf von Selectors Level 4 mit Parser, Spezifität und Abgleich gegen den Dokumentspeicher; die Fälle des WPT-Tests zu `querySelectorAll()` bestehen bis auf zwei, die Elemente in fremden Namensräumen brauchen. Dazu die Werte und Eigenschaften der ersten Ausbaustufe einschließlich `background`, `outline` und ihrer Langformen mit Parsen und Serialisieren, deren Tabellen gegen webref geprüft werden, und Deklarationsblöcke nach CSSOM. Außerdem Stylesheets mit Verschachtelung nach CSS Nesting, `@layer`, `@namespace` und `@import`, `@media` mit Media Queries nach dem Entwurf von Media Queries 5 und `@supports` samt `CSS.supports()` nach CSS Conditional 3 bis 5, das Stylesheet der Benutzeragenten aus dem Abschnitt „Rendering“ des HTML Standard, Tabelle von `tools/datagen`, dazu `width` und `height` von Bildern und eingebetteten Inhalten und die Ränder von `body` aus seinen Attributen als *presentational hints*, die Kaskade nach CSS Cascade 5 mit `revert`, `revert-layer`, `revert-rule` und den logischen Eigenschaften und daraus die berechneten Werte und die Werte für `getComputedStyle()`. Von den 15149 WPT-Tests zum Parsen und zu den berechneten Werten dieser Eigenschaften bestehen 8873; 6230 brauchen noch fehlende Funktionen wie `calc()`, `color-mix()` und relative Farben, 35 das Layout, Skriptmittel oder ein nachgeladenes Stylesheet, die der Testläufer nicht hat, und elf weichen begründet ab; von den 57 WPT-Tests zu `CSS.supports()` bestehen 46, zehn brauchen noch Custom Properties, `@font-face` oder `::details-content`, einer lässt sich ohne Custom Properties nicht ausführen), `mb-text` (Leser für Schriftdateien im sfnt-Format, also TrueType und OpenType samt Sammlungen: Kopfdaten, Metriken, Namen, die Zuordnung von Zeichen zu Glyphen und die Umrisse aus `glyf`; Umrisse aus CFF, variable Schriften, Farbschriften und WOFF fehlen noch; dazu die Bibliothek der Systemschriften (ihr Index entsteht bei jedem Start neu, ein zwischengespeicherter fehlt noch) mit der Schriftauswahl nach CSS Fonts 4, den generischen Familien nach den Vorgaben von fontconfig und der Suche nach Ersatzschriften, und eine einfache Textformung mit Glyphen aus `cmap` und Vorschüben aus `hmtx`, noch ohne GSUB und GPOS, bei der die Schrift für ganze Cluster gewählt wird; hat eine Familie keinen kursiven oder schrägen Schnitt, wird der aufrechte künstlich schräg gestellt, die Eigenschaft `font-synthesis-style` fehlt noch), `mb-xml` (nicht validierender Parser nach XML 1.0 in der fünften Ausgabe und Namespaces in XML 1.0, für XHTML mit den Entitäten des HTML Standard; von den 1908 Fällen der XML-Testsuite des W3C, die für einen nicht validierenden Parser ohne externe Entitäten gelten, weicht einer begründet ab), `mb-compress` (Deflate nach RFC 1951 und das zlib-Format nach RFC 1950 mit CRC-32 und Adler-32, geprüft mit den Deflate-Testdaten aus Go und den Fällen aus zlibs `infcover.c`), `mb-crypto` (bisher SHA-256 nach FIPS 180-4 hinter der Anbieter-Schnittstelle aus [4.11](#411-netzwerk-und-kryptografie), geprüft mit den Testvektoren des NIST aus dem ACVP und den Antwortdateien des CAVP; die großen Nachrichten von 1 bis 8 GiB laufen nachts im Release-Build), `mb-image` (PNG nach der vierten Ausgabe der PNG Specification, ohne Animation und Farbmanagement; von den 195 Testbildern aus image-png ergeben 173 dessen Prüfsummen, die übrigen 22 sind fehlerhaft und werden wie erwartet abgelehnt; außerdem das erste Einzelbild von GIF87a und GIF89a mit globalen und lokalen Paletten, Transparenz und Interlacing, ohne Animationsablauf), `mb-storage` (bisher nur ein Zwischenspeicher auf der Platte für Einträge mit einem Schlüssel aus 32 Bytes, je eine Datei, mit einer Grenze für die Bytes aller Einträge; der Speicherkern aus [4.12](#412-speicherung) fehlt noch), `mb-scene` (Szene als Liste von Zeichenbefehlen: gefüllte Rechtecke und Vielecke, Glyphenfolgen und Bilder, auch gekachelt; das kompakte Binärformat fehlt noch), `mb-layout` (Kastenbaum aus Dokument und Stilen, Block- und Inline-Formatierungskontexte mit zusammenfallenden Außenabständen, Leerraum, Zeilenumbruch und senkrechter Ausrichtung, Inline-Blöcke, Bilder als ersetzte Elemente, der Bereich, über den der Viewport scrollt, nach CSS Overflow 3 und das Zeichnen des Fragmentbaums an einer Scrollposition, auch mit gepunkteten und gestrichelten Rahmen und Umrissen; Floats, Positionierung, die Eigenschaft `overflow`, Tabellen, Flex, Grid, Listen, generierter Inhalt, Bidi und senkrechte Schreibmodi fehlen noch, und die Rahmenstile `double`, `groove`, `ridge`, `inset` und `outset` werden noch durchgezogen gezeichnet), `mb-web` (bisher nur das Laden und Darstellen einer Seite ohne Skripte: Dokument aus dem HTML- oder XML-Parser, Stylesheets aus `<style>` und `<link rel=stylesheet>` mit dem Attribut `media` und aus `@import`, PNG-Bilder und das erste Einzelbild von GIF87a/GIF89a, jeweils nach Dateisignatur erkannt, Layout und Szene, mit den Regeln, deren Media Queries zum Viewport passen; eine lokale Seite lädt nur normale Dateien, Abrufe erhalten ihr verbleibendes Bytekontingent als Leselimit, und Eingaben sowie dekodierte Bilddaten teilen sich 256 MiB; dies ist keine Grenze für den gesamten RAM-Verbrauch; ohne Angabe der Kodierung gilt UTF-8, die Ersatzkodierung nach Sprache und Region fehlt noch), `mb-webidl` (WebIDL-Tokenizer mit unveränderten Tokens und Byte-Ranges sowie iterativer LL(1)-Syntaxparser mit flachem Arena-Baum und Hostquoten, Tabellen vom eigenen `datagen` aus der normativen Grammatik; Namens-/Typprüfung und Binding-Generator fehlen noch) und `mb-js` (bisher der Lexer nach dem Entwurf von ECMA-262 mit den HTML-ähnlichen Kommentaren aus Anhang B.1.1: Tokens für alle Ziele der lexikalischen Grammatik, Zahlen exakt gerundet, Zeichenketten und Templates mit ihren Werten, Altformen für den strikten Modus markiert; dazu der Parser für Scripts und Module mit dem Syntaxbaum in einer Arena, allen frühen Fehlern der Abschnitte 13 bis 16 und den Erweiterungen aus Anhang B.3 und einer Grenze für die Verschachtelung statt tiefer Rekursion, und der Parser für die Muster regulärer Ausdrücke nach Abschnitt 22.2.1 mit Anhang B.1.2, mit allen frühen Fehlern einschließlich doppelter Gruppennamen, Modifikatoren und der Klassen mit `v`, ohne Rekursion; aus seinem Baum übersetzt die Engine für reguläre Ausdrücke ihre Programme (siehe unten). Dazu kommen die Werte mit NaN-Boxing und der Heap: Seiten mit 32-Bit-Abständen, flache Zeichenketten und interne Felder, Handles in Bereichen und dauerhafte Handles, BigInts als Folgen von 64-Bit-Wörtern, ein kopierender Garbage Collector nach Cheney ohne Rekursion und ohne `unsafe`, mit schwachen Zellen und mit Ephemeronen, deren Ketten er in linearer Zeit nachführt, und mit zwei Generationen (junge Sammlungen nach je 2 MiB neuer Zellen, eine Schreibbarriere mit einer Menge gemerkter alter Zellen, volle Sammlungen über alle Seiten), sowie ein Belastungsmodus, der vor jeder Anforderung abwechselnd jung und voll sammelt, und ein Prüfmodus, der nach jeder Sammlung auch Barriere und Generationen prüft; nachts laufen Test262 und GC-lastige Programme in beiden Modi zusammen. Übersetzte Scripts lassen sich speichern und streng geprüft wieder laden (`code_cache`, mit einem Zwischenspeicher im Arbeitsspeicher oder auf der Platte, [4.9](#49-javascript-und-webassembly)); ein geladenes Script läuft ohne Syntaxbaum, und nachts läuft Test262 auch über diesen Weg. Darauf bauen der Agent mit der geworfenen Ausnahme, Atome als Eigenschaftsschlüssel, Symbole und die gewöhnlichen Objekte nach Abschnitt 10.1 auf: Gestalten als Ketten mit schwachen Übergangstabellen, die der Collector leert, sobald keine Gestalt mehr gebraucht wird, dazu dichte oder dünn besetzte Elemente und eine Prototypkette, die ohne Rekursion durchlaufen wird, außerdem Arrays nach Abschnitt 10.4.2, die bekannten Symbole, die Umwandlungen ToPrimitive, ToBoolean, ToNumeric, ToNumber mit StringToNumber, ToBigInt mit StringToBigInt, ToIntegerOrInfinity, ToIndex, ToInt32, ToUint32, ToString mit Number::toString und BigInt::toString und ToPropertyKey, die Vergleiche für `==`, `===` und `<` sowie die zweistelligen Rechen- und Bitoperatoren nach ApplyStringOrNumericBinaryOperator, auch für BigInts, und `typeof`. Scripts und Funktionen mit Closures laufen schon: Ein Realm mit %Object.prototype%, %Function.prototype%, den Prototypen für Arrays und die primitiven Werte, die selbst Wrapper-Objekte sind, und für die Fehler, und einem globalen Objekt mit den Werteigenschaften aus Abschnitt 19.1, den Funktionen `eval`, `isFinite`, `isNaN`, `parseFloat` und `parseInt`, den Konstruktoren `Object`, `Function`, `Array`, `String`, `Symbol`, `Boolean`, `Number`, `BigInt`, `Date`, `ArrayBuffer`, `SharedArrayBuffer`, `DataView`, den zwölf Konstruktoren der typisierten Arrays, `Error`, den sechs *NativeError*, `AggregateError`, `SuppressedError`, `Promise`, `Proxy`, `RegExp`, `Iterator`, `Map`, `Set`, `WeakMap`, `WeakSet`, `WeakRef`, `FinalizationRegistry`, `DisposableStack` und `AsyncDisposableStack`, mit `Atomics`, `Math`, `JSON`, `Reflect` und dem Namensraum `Temporal` mit `Temporal.Duration`, `Temporal.PlainTime`, `Temporal.PlainDate`, `Temporal.PlainDateTime`, `Temporal.PlainYearMonth`, `Temporal.PlainMonthDay`, `Temporal.Instant`, `Temporal.ZonedDateTime` und `Temporal.Now` und den Eigenschaften, die der Host über das Trait `Host` anlegt (dort bestimmt er auch Uhr und Zeitzone für `Date` und `Temporal.Now`), die globale Umgebung mit deklarativem Record und GlobalDeclarationInstantiation, ein Übersetzer in Bytecode für eine Registermaschine mit Akkumulator (Bindungen in Registern, nur die, deren Namen innere Funktionen nennen, in Kontexten im Heap; die TDZ-Prüfung entfällt, wo sie nicht nötig ist, Ketten zweistelliger Operatoren und Ketten von Zugriffen und Aufrufen ohne Rekursion) und ein Interpreter, dessen Register im Heap liegen und dem Collector als Wurzeln dienen; eine Ausnahme findet ihren Handler über eine Tabelle je Code und baut die Rahmen bis dorthin ohne Rekursion ab. Aufrufe zwischen JavaScript-Funktionen brauchen keinen Rust-Stapel; ruft die Engine eine Funktion auf, etwa einen Getter, schachtelt sich ein neuer Lauf, und diese Läufe begrenzt ein Budget für den Rust-Stapel. Ein Generator bewahrt seinen angehaltenen Rahmen als Kopie im Heap auf, und jedes `next` setzt ihn in einem solchen neuen Lauf fort. Ebenso hält eine async-Funktion bei `await` an; fortgesetzt wird sie von einem Promise-Job. Ein async-Generator verbindet beides: `yield` und `await` halten seinen Rahmen an, und seine Anfragen warten in einer Warteschlange, jede mit ihrem eigenen Promise. Übersetzt werden Ausdrücke mit Bezeichnern, allen Literalen einschließlich BigInt und regulären Ausdrücken, Objekt- und Array-Literalen mit Methoden und Accessoren und mit Ausbreitung, Templates ohne Tag, Eigenschaftszugriffen auch auf primitive Werte und in optionalen Ketten, Aufrufen auch optional, `new` und `new.target`, Aufrufe und `new` auch mit Ausbreitung, Funktionsausdrücken, Pfeilfunktionen und Funktionsdeklarationen, auch in Blöcken mit Anhang B.3.2 und B.3.3, Generatorfunktionen und Generator-Methoden mit `yield` und `yield*` nach Abschnitt 15.5, async-Funktionen, async-Methoden und async-Pfeilfunktionen mit `await` nach den Abschnitten 15.8 und 15.9, async-Generatoren und async-Generator-Methoden mit `yield`, `yield*` und `await` nach Abschnitt 15.6, Klassen nach Abschnitt 15.7 mit Konstruktor, Methoden, Accessoren und statischen Methoden, öffentlichen und privaten Feldern, privaten Methoden und Accessoren, `#x in` und `static`-Blöcken, mit `extends` und mit `super` in Konstruktoren, Methoden, Feldern und Objektliteralen (private Namen sind Symbole mit einem Kennzeichen, private Elemente liegen in der Gestalt des Objekts, und die Aufzählung der Schlüssel überspringt sie; die Felder einer Instanz legt eine Schleife im Bytecode des Konstruktors an; alle Teile einer Klasse laufen strikt, in nicht striktem Code über eine Tabelle strikter Bereiche im Bytecode), jeweils mit Parametern aus Bezeichnern und Mustern, auch mit Vorgabewerten und als Rest-Parameter, und mit dem arguments-Objekt nach Abschnitt 10.4.4, allen Operatoren, Zuweisungen auch mit Operator und mit Mustern (Destrukturierung nach Abschnitt 13.15.5, mit Rest in Arrays und Objekten und mit dem Schließen der Iteratoren), `++` und `--`, dazu `var`, `let`, `const` mit Bezeichnern und Mustern, Blöcke, `if`, `while`, `do`-`while`, `for` mit eigenen Bindungen für jeden Durchlauf, `for`-`of` mit dem Iteratorprotokoll aus Abschnitt 7.4, auch mit Mustern links, und `for await` in async-Funktionen und async-Generatoren, `for`-`in` nach EnumerateObjectProperties (Abschnitt 14.7.5.9), auch mit Initialisierer nach Anhang B.3.5, `switch`, Marken, `break`, `continue`, `return`, `throw` und `try` mit `catch` und `finally`, auch mit Mustern im Parameter von `catch` und mit Anhang B.3.4, dazu direktes `eval` nach Abschnitt 19.2.1 (eine Funktion mit einem direkten `eval` in sich legt alle Bindungen in Kontexte, und der Code des `eval` sieht sie über den Kontext am Aufruf, `this`, `new.target` und `super` wie eine Pfeilfunktion; ein nicht striktes `eval` legt seine Bindungen aus `var` und Funktionen in einem Objekt am var-Bereich der Funktion an, und nur Namen, deren Weg über einen solchen Bereich führt, löst der Interpreter zur Laufzeit auf; Konflikte mit lexikalischen Bindungen am Aufruf erkennt schon der Übersetzer), `with` mit @@unscopables (der Kontext der Anweisung hält das Objekt; Namen im Rumpf löst der Interpreter wie die eines `eval` zur Laufzeit auf, zuerst über das Objekt, und ruft eine Funktion, die er dort findet, mit dem Objekt als `this` auf; jede Erweiterung auf dem Weg eines Namens kostet zwei Arbeitsschritte), Module (ParseModule, Laden über einen Hook des Hosts, Link und Evaluate als Schleifen ohne Rekursion, Import-Bindungen als Verweise auf den Platz im Kontext des anderen Moduls, Namensraum-Objekte, `import.meta` und JSON-Module, dazu `await` auf oberster Ebene, bei dem der Code des Moduls wie der Rumpf einer async-Funktion läuft und die Module, die auf es warten, in der Reihenfolge ihres Beginns weiterlaufen, und `import()`, aus Scripts mit dem Realm als *referrer*), Templates mit Tag (ein Aufruf in der Kette wie `f(…)`; das Template-Objekt jeder Stelle entsteht bei ihrer ersten Auswertung und bleibt danach an ihrem Platz im Pool der Konstanten, der zu genau einer Stelle im Quelltext und einem Realm gehört und so [[TemplateMap]] ersetzt), Funktionsdeklarationen mit Marke nach Anhang B.3.1 (wie ohne Marke auf oberster Ebene var-, im Block lexikalisch, ohne die var-Bindung nach B.3.2) und außerhalb des strikten Modus Aufrufe als Ziel von Zuweisungen, `++`, `--` und `for`-`in`/`of`, die nach dem Aufruf einen ReferenceError werfen (Anhang B, Runtime Errors for Function Call Assignment Targets), `using` und `await using` (jede Ressource in zwei Registern für Methode und Wert; Block, Rumpf, Modul und Schleife mit `using` sind ein Bereich wie bei `finally`, an dessen Ende die Ressourcen in umgekehrter Reihenfolge frei werden, jeder Aufruf mit einem eigenen Handler, der Fehler mit `SuppressedError` verbindet; `await using` wartet auf jede Freigabe und nach *null* oder *undefined* einmal); alles andere meldet der Übersetzer als nicht unterstützt. In den Läufen von Test262 kommt das seit Schritt 13c nicht mehr vor; bekannt ist eine Funktionsdeklaration namens `arguments` in einem Block einer Pfeilfunktion außerhalb des strikten Modus, deren Bindung nach Anhang B.3.2.1 erst bei der Auswertung entstünde. Eine Funktion wird erst bei ihrem ersten Aufruf übersetzt; was der Übersetzer dort nicht kann, etwa `using` im Rumpf, beendet das Script dann, ebenso im Code aus `eval` oder `Function`. Funktionsobjekte haben `length`, `name` und `prototype`; `caller` und `arguments` erben sie von %Function.prototype%, wo beide werfen (%ThrowTypeError%), die Erweiterung aus Abschnitt 17.1 gibt es nicht. Gebundene Funktionen nach Abschnitt 10.4.1 lösen ihre Kette ohne Rekursion auf. Gewöhnliche Funktionen und Klassen haben [[Construct]] nach Abschnitt 10.2.2, Pfeilfunktionen, Methoden, Accessoren, Generatoren, async-Funktionen und async-Generatoren nicht; eine Klasse lässt sich nur mit `new` aufrufen, und ein Konstruktor einer abgeleiteten Klasse bekommt `this` erst von `super()`. Im strikten Modus sind Aufrufe in Endposition echte Endaufrufe nach Abschnitt 15.10, dabei wächst der Registerstapel nicht. Eingebaute Funktionen nach Abschnitt 10.3 laufen im Befehl des Aufrufs, ohne eigenen Rahmen; davon gibt es bisher `Object` mit allen Funktionen aus Abschnitt 20.1.2 und %Object.prototype% mit allen aus Abschnitt 20.1.3 und Anhang B.2.2, `Array` mit allen Funktionen aus Abschnitt 23.1.2 einschließlich `Array.fromAsync` und %Array.prototype% mit allen aus Abschnitt 23.1.3 (`sort` sortiert stabil durch Mischen), %Function.prototype% mit `apply`, `bind`, `call`, `toString` (mit dem Quelltext, den der Syntaxbaum dafür behält) und @@hasInstance, den Konstruktor `Function` und die Konstruktoren %GeneratorFunction%, %AsyncFunction% und %AsyncGeneratorFunction% mit CreateDynamicFunction (Abschnitt 20.2.1.1.1; Parameter und Rumpf werden einzeln und dann zusammen gelesen, die Funktion sieht nur die globale Umgebung), `Error` mit `Error.isError` und `Error.prototype.toString`, die sechs *NativeError*, `AggregateError` und `SuppressedError` nach Abschnitt 20.5, `Symbol` mit den bekannten Symbolen, `Symbol.for`, `Symbol.keyFor` und %Symbol.prototype% nach Abschnitt 20.4, `Boolean` nach Abschnitt 20.3, `Number` mit allen Eigenschaften aus Abschnitt 21.1 (`toFixed`, `toExponential` und `toPrecision` runden den genauen Dezimalwert, `toString` gibt zu anderen Basen so viele Stellen aus, wie die Zahl von ihren Nachbarn unterscheiden), `BigInt` mit `asIntN` und `asUintN` und %BigInt.prototype% nach Abschnitt 21.2 (ein BigInt hat höchstens 2³⁰ Bit, ein größeres Ergebnis ist ein RangeError; gerechnet wird nach der Schulmethode, dividiert nach Knuths Algorithmus D, jede Rechnung bezahlt ihre Arbeit aus den Arbeitsschritten und belegt höchstens den freien Teil der Heapquote; `toLocaleString` schreibt bis `Intl` kommt dieselben Ziffern wie `toString`), `Date` nach Abschnitt 21.4 mit `getYear`, `setYear` und `toGMTString` aus Anhang B.2.3 (Kalenderfelder aus der Zahl der Tage ohne Schleife über die Jahre; Zeitzonen sind bisher UTC oder ein fester Abstand, benannte Zeitzonen mit Sommerzeit kommen mit der IANA-Zeitzonendatenbank; `Date.parse` liest neben dem Date Time String Format die Texte von `toString` und `toUTCString` und weitere Formen, die Browser lesen; `toLocaleString`, `toLocaleDateString` und `toLocaleTimeString` schreiben bis `Intl` kommt die Form für en-US), `ArrayBuffer` nach Abschnitt 25.1 mit veränderlicher Größe, `transfer` und `transferToFixedLength` (die Bytes liegen in einer Zelle des Heaps, die der Collector nicht durchsucht; `resize` legt einen neuen Block an und kopiert, ein Maximum muss in die Heapquote passen, und Anlegen und Kopieren bezahlen 256 Bytes je Arbeitsschritt), `SharedArrayBuffer` nach Abschnitt 25.2 mit `grow` (die Bytes liegen außerhalb des Heaps in einem Block, den andere Agents mitbenutzen können; ein wachsender Buffer reserviert sein Maximum gleich, und die Bytes zählen zur Heapquote), `Atomics` nach Abschnitt 25.4 mit `wait`, `waitAsync`, `notify` und `pause` (gewartet wird bisher nur in einem Agent, denn es gibt noch keine Worker; ob ein Agent blockieren darf, bestimmt der Host), `DataView` nach Abschnitt 25.3 mit allen Methoden für die elf Arten von Elementen einschließlich binary16, die typisierten Arrays nach Abschnitt 23.2 mit %TypedArray%, den zwölf Konstruktoren und allen Methoden als exotische Objekte nach Abschnitt 10.4.5 (Schlüssel, die kanonische numerische Zeichenketten sind, erreichen nie den Prototyp; auf veränderlichen ArrayBuffern wachsen und schrumpfen Arrays mit Länge ~auto~ mit), dazu `Uint8Array` mit Base64 und Hex nach Abschnitt 23.3 und %ArrayIteratorPrototype%.next für typisierte Arrays, `Math` mit allen Funktionen aus Abschnitt 21.3 einschließlich `sumPrecise` (genaue Summe als Festkommazahl, einmal gerundet) und `f16round`, die globalen Funktionen `eval` (Quelltext aus `eval` und `Function` bezahlt sein Lesen und Übersetzen vorab aus den Arbeitsschritten, und verschachtelte `eval` zählen zum Budget für den Rust-Stapel), `isFinite`, `isNaN`, `parseFloat` und `parseInt`, `String` mit `fromCharCode`, `fromCodePoint` und `raw` und %String.prototype% mit allen Methoden aus Abschnitt 22.1.3 und Anhang B.2.2 (die Suche nach einer Zeichenkette läuft in linearer Zeit, Groß- und Kleinschreibung und `normalize` nutzen `mb-unicode`, `localeCompare` vergleicht bis `Intl` kommt die Codepunkte der NFD-Formen, und jede Methode prüft die Länge ihres Ergebnisses gegen 2³² − 1 Codeeinheiten und die Heapquote; `match`, `matchAll` und `search` legen für ein Muster ohne eigene Methode mit RegExpCreate einen regulären Ausdruck an), `RegExp` nach Abschnitt 22.2 mit `RegExp.escape`, allen Eigenschaften von %RegExp.prototype% einschließlich `compile` aus Anhang B.2.4 und %RegExpStringIteratorPrototype% (die Engine übersetzt ein Muster in ein Programm für eine Maschine mit Rückverfolgung, die ihren Stapel selbst hält; Übersetzen und Abgleich bezahlen ihre Arbeit aus den Arbeitsschritten und belegen höchstens den freien Teil der Heapquote; ein Agent hält die Programme außerhalb des Heaps, zusammen höchstens 16 MiB, und gleiche Muster mit gleichen Flags teilen sich eines; für `\p{…}` gibt es seit Schritt 15 alle Unicode-Eigenschaften aus ECMA-262, mit `v` auch die Eigenschaften von Zeichenketten, deren Folgen ein Präfixbaum abgleicht; der Schnellpfad über Automaten aus [4.9](#49-javascript-und-webassembly) fehlt noch), dazu Boolean-, Number-, BigInt-, String- und Symbol-Objekte mit ToObject, `Iterator` mit allen Eigenschaften aus Abschnitt 27.1.3, also `Iterator.from`, `concat`, `zip` und `zipKeyed` und an %Iterator.prototype% allen Helfern wie `map`, `flatMap`, `chunks` und `windows` und den Methoden wie `reduce` und `join`, dazu `includes` aus dem aktuellen Entwurf (ein Helfer hält den Zustand seiner Closure in einer internen Zelle, nicht als angehaltenen Rahmen), und `JSON` nach Abschnitt 25.5 mit `parse` samt *reviver* und dem Quelltext der Werte, `stringify`, `rawJSON` und `isRawJSON` (mit dem Zerleger aus `mb-json` und einer eigenen Serialisierung ohne Rekursion), `Map` und `Set` nach den Abschnitten 24.1 und 24.2 mit `Map.groupBy`, `getOrInsert`, `getOrInsertComputed` und den Methoden für Vereinigung, Schnitt und Differenz (eine Hashtabelle in Zellen des Heaps, die die Reihenfolge der Einträge hält; Objekte und Symbole bekommen ihren Hashwert aus ihrer Lage im Heap und nach einer Sammlung einen neuen, BigInts aus ihrem Wert), `WeakMap` und `WeakSet` nach den Abschnitten 24.3 und 24.4 und `WeakRef` und `FinalizationRegistry` nach Abschnitt 26 (die Einträge der schwachen Tabellen liegen in Ephemeron-Zellen, deren Werte der Collector nur hält, solange ihr Schlüssel anders erreichbar ist; die Ziele von WeakRefs und Registries liegen in schwachen Zellen, [[KeptAlive]] bleibt bis zu ClearKeptObjects eine Wurzel, und eine Registry, deren Ziel das Sammeln leert, wartet auf ihren Aufräum-Job), `Reflect` nach Abschnitt 28.1 und `Proxy` mit `Proxy.revocable` nach Abschnitt 28.2, dazu die Proxy-Objekte nach Abschnitt 10.5 mit allen internen Methoden und den Prüfungen ihrer Invarianten (eine Kette von Proxys ohne Trap durchläuft die Engine ohne Rekursion; jeder Schritt durch einen Proxy zählt wie ein neuer Lauf des Interpreters, kostet also einen Arbeitsschritt und darf den Rust-Stapel nur bis zum Budget belegen; neue Objekte für einen Trap, der Deskriptor für `defineProperty` und das Array der Argumente für `apply` und `construct`, entstehen im Realm des laufenden Codes, den der Agent dafür mitführt). Außerdem gibt es die Iteratoren für Arrays und Zeichenketten, dazu %GeneratorFunction.prototype% und %GeneratorPrototype% mit `next`, `return` und `throw`, %AsyncFunction.prototype%, %AsyncIteratorPrototype% mit @@asyncIterator und @@asyncDispose, %AsyncFromSyncIteratorPrototype% für `for await` über synchrone Iteratoren, %AsyncGeneratorFunction.prototype% und %AsyncGeneratorPrototype% mit `next`, `return` und `throw`, und `Promise` mit allen Eigenschaften nach Abschnitt 27.5 samt `AggregateError`; Jobs hält der Agent in einer Warteschlange, die der Host leert, wenn kein Script läuft; nach den Promise-Jobs folgen ClearKeptObjects und die Aufräum-Jobs der FinalizationRegistries, und der Host erfährt über einen Hook von abgelehnten Promises ohne Handler. Die übrigen eingebauten Objekte fehlen noch, und ein Fehler der Engine wird erst zum Fehlerobjekt, wenn `catch` ihn fängt oder er zu `SuppressedError` kommt. Alle 48517 Läufe der Syntaxtests aus Test262 bestehen, das sind `test/language`, `test/annexB/language`, `test/built-ins/RegExp` und `test/annexB/built-ins/RegExp` ohne Vorschläge; ausgeführt bestehen von `test/language` 43742 von 43794 Varianten, von den fertigen Teilen von `test/built-ins` (`AggregateError`, `Array`, `ArrayBuffer`, `ArrayIteratorPrototype`, `AsyncDisposableStack`, `AsyncFunction`, `AsyncGeneratorFunction`, `AsyncIteratorPrototype`, `Atomics`, `BigInt`, `Boolean`, `DataView`, `Date`, `DisposableStack`, `Error`, `FinalizationRegistry`, `Function`, `GeneratorFunction`, `Iterator`, `JSON`, `Map`, `MapIteratorPrototype`, `Math`, `NativeErrors`, `Number`, `Object`, `Promise`, `Proxy`, `Reflect`, `RegExp`, `RegExpStringIteratorPrototype`, `Set`, `SetIteratorPrototype`, `SharedArrayBuffer`, `String`, `StringIteratorPrototype`, `SuppressedError`, `Symbol`, `Temporal`, `TypedArray`, `TypedArrayConstructors`, `Uint8Array`, `WeakMap`, `WeakRef`, `WeakSet`, `eval`, `isFinite`, `isNaN`, `parseFloat`, `parseInt`) zusammen 44644 von 46085, von `test/annexB/built-ins/Date`, `Function`, `Object`, `RegExp` und `String` 336 von 356 und von `test/annexB/language` 863 von 895). `mb-temporal` rechnet für Temporal ohne JavaScript: Zeitdauern mit ihrer Prüfung, Rundung in allen neun Modi, Gesamtwerte exakt auf `f64` gerundet, Uhrzeiten, Daten, Daten mit Uhrzeit, Jahre mit Monat und Monate mit Tag im Kalender `iso8601`, exakte Zeitpunkte in Nanosekunden, Daten mit Uhrzeit und Zeitzone für UTC und feste Abstände, die Rechnung mit einem Ausgangspunkt mit oder ohne Zeitzone für `relativeTo` und die Texte für Dauern nach ISO 8601 und für Datum und Uhrzeit nach RFC 9557; die acht Typen von Temporal in `mb-js` nutzen es ([m2-temporal.md](m2-temporal.md)). M0 und M1 sind abgeschlossen, M2 hat begonnen. Die übrigen Crates sind noch leer. `tools/codegen` und `tests/` kommen mit den Meilensteinen, die sie brauchen.

---

## 12. Roadmap und Meilensteine

Die Meilensteine bauen aufeinander auf, viele Teile lassen sich aber parallel bearbeiten. Jeder Meilenstein hat ein prüfbares Abschlusskriterium. Bewusst stehen hier keine Termine, denn die hängen davon ab, wie viele Menschen mitarbeiten (siehe [Abschnitt 13](#13-der-aufwand-ehrlich-betrachtet)). Wie weit jeder Meilenstein ist, steht in [12.1](#121-stand-der-meilensteine), was als Nächstes kommt, in [12.2](#122-nächste-schritte).

| # | Meilenstein | Inhalt | Fertig, wenn |
|---|---|---|---|
| M0 | Fundament | Workspace, CI für Linux, Windows und macOS, Abhängigkeitswächter, Unicode-Generator, Plattformschicht mit Fenster, Eingabe und CPU-Bildausgabe | Ein Fenster zeigt auf allen drei Systemen ein selbst gezeichnetes Testbild, die CI ist grün. |
| M1 | Erstes Dokument | Encoding, URL, HTML-Parser, Dokumentspeicher, CSS-Grundlagen, Block- und Inline-Layout, einfache Textformung, Systemschriften, CPU-Renderer, dazu XML und XHTML sowie PNG mit Deflate, weil die Referenztests sie brauchen (entschieden am 25.10.2026) | html5lib-tests vollständig bestanden, die URL-Testdaten der WPT weitgehend bestanden, eine lokale HTML-Datei wird korrekt angezeigt (gemessen an den Referenztests in `tools/testrunner/m1-referenztests.txt`). |
| M2 | JavaScript | Parser, Bytecode, Interpreter, Garbage Collector, eingebaute Objekte (ohne Intl), WebIDL-Generator, DOM-Bindings, Ereignisschleife, eigener WPT-Läufer | Test262 ohne Intl zu mindestens 85 Prozent bestanden, testharness.js läuft, WPT-Ergebnisse für DOM-Bereiche werden täglich gemessen. |
| M3 | Netzwerk | DNS, HTTP/1.1, TLS 1.3 und 1.2, X.509, Kompression, Cookies, Fetch, HTTP-Cache, HSTS | Beliebige HTTPS-Seiten laden. WPT-Bereiche zu Fetch und Cookies werden gemessen. |
| M4 | Modernes Layout und GPU | Flex, Grid, Positionierung, Floats, Tabellen, Scrollen, Transformationen, Filter, Animationen, GPU-Renderer, Compositor | CSS-Bereiche der WPT erreichen ihre Zielquoten, CPU- und GPU-Renderer stimmen in den Referenztests überein. |
| M5 | Alltagstauglich | Formulare, Frames, Navigation und Verlauf, Prozessisolation und Sandbox, Speicherung, alle Bildformate, WOFF2, komplexe Schriften, Bidi, HTTP/2, Canvas 2D, SVG, Oberfläche mit Tabs, Lesezeichen und Downloads, Skins, WebDriver | Die Liste meistbesuchter Seiten ist bedienbar, die Entwickler nutzen den Browser im Alltag, Test262 ohne Intl besteht mindestens so gut wie bei der besten großen Engine auf test262.fyi (am 29.11.2026 JavaScriptCore mit 98,9 Prozent). |
| M6 | Erweiterungen | Manifest V2 und V3 von Chrome und Firefox, CRX3 und XPI, Inhalts-Skripte, die APIs aus [5.3](#53-reihenfolge-der-apis) Stufe 1 bis 3, Themes | Die Zielerweiterungen laufen ohne Änderung. |
| M7 | Medien und Grafik | Audio, Video, Media Source Extensions, eigene Codecs, Web Audio, WebGL 1 und 2, WebGPU, WebAssembly, Intl | Videoseiten ohne DRM spielen ab, Konformitätstests für WebGL und WebAssembly werden gemessen. |
| M8 | Leistung | Basis-JIT, Einfrieren von Tabs, paralleles Stil und Layout, HTTP/3 und QUIC, später optimierender JIT | Die Zielwerte aus [Abschnitt 7](#7-ressourcenschonung) sind erreicht, Speedometer und JetStream werden regelmäßig gemessen. |
| M9 | Breite | Android, weitere Architekturen, vollständige Barrierefreiheit und Eingabemethoden, Entwicklerwerkzeuge und CDP, WebRTC, Service Worker, Push | Stufe-2-Plattformen laufen, Screenreader-Tests auf allen Stufe-1-Systemen bestehen. |
| M10 | Version 1.0 | Externes Sicherheitsaudit (insbesondere Kryptografie, Sandbox, JIT), signierte Updates, Absturzberichte, Datenschutzprüfung, Doku für Skin- und Mod-Autoren | Das Audit ist abgeschlossen und alle kritischen Befunde sind behoben. |

Barrierefreiheit (M9) wird schon ab M5 mitgedacht und nicht erst am Ende angefangen. Die Sicherheitsaufgaben je Meilenstein stehen in [8.3](#83-sicherheit-in-jedem-meilenstein).

### 12.1 Stand der Meilensteine

Stand 20.12.2026, nach PR #292: M0 und M1 sind abgeschlossen, M2 läuft. Einige Teile späterer Meilensteine sind vorgezogen. Was der Code im Einzelnen kann, steht im Stand in [Abschnitt 11](#11-aufbau-des-repositorys).

| # | Stand | Erreicht | Bis zum Abschlusskriterium fehlt |
|---|---|---|---|
| M0 | abgeschlossen | Workspace, CI für Linux, Windows und macOS, Abhängigkeitswächter, `tools/datagen` für die Unicode-Tabellen, Fenster mit Eingabe und CPU-Bildausgabe über einen eigenen X11-Client, Win32 und AppKit. Die CI prüft das Testbild auf allen drei Systemen mit `meinbrowser --selbsttest`. | Nichts. Der eigene Wayland-Client aus [4.2](#42-plattformschicht) kommt später, bis dahin läuft der X11-Client über XWayland. |
| M1 | abgeschlossen am 26.10.2026 | Encoding, URL, HTML, XML, Dokumentspeicher, CSS bis zur Kaskade und den berechneten Werten, Block- und Inline-Layout, einfache Textformung, Systemschriften, PNG, CPU-Renderer und `meinbrowser DATEI`. Zum Kriterium: Die Tokenizer-Tests aus html5lib-tests bestehen bis auf `xmlViolation.test`, die Baumaufbau-Tests bis auf vier Dateien, die laufende Skripte erwarten. Alle URL-Testdaten der WPT und alle 398 Referenztests bestehen. Bis zum 30.10.2026 kamen Scrollen, hohe Auflösungen, `@media`, `@supports`, `@import` und das erste Einzelbild von GIF dazu. | Nichts. Die vier Baumaufbau-Dateien lassen sich erst mit Skripten im Dokument prüfen (M2). |
| M2 | läuft seit 30.10.2026 | JavaScript: Parser für Scripts, Module und die Muster regulärer Ausdrücke, Werte, Heap und kopierender Garbage Collector mit zwei Generationen und Schreibbarriere, Bytecode und Interpreter. Die Schritte 1 bis 10 aus [12.2](#122-nächste-schritte), Schritt 11, der Zwischenspeicher für Bytecode im Arbeitsspeicher und auf der Platte, und Schritt 12, die Vorprüfung der Funktionsrümpfe, sind umgesetzt, aus Schritt 13 die Templates mit Tag, Funktionsdeklarationen mit Marke und `using` mit `await using`, aus Schritt 16 der Namensraum `Temporal` mit `Temporal.Duration`, `Temporal.PlainTime`, `Temporal.PlainDate`, `Temporal.PlainDateTime`, `Temporal.PlainYearMonth`, `Temporal.PlainMonthDay`, `Temporal.Instant` und `Temporal.ZonedDateTime` mit `relativeTo` für ein Datum mit oder ohne Uhrzeit oder ein Datum mit Zeitzone, `Temporal.Now` und `Date.prototype.toTemporalInstant`, also die Sprache bis zu Klassen, Generatoren, `async` und `await` und `for`-`in`, dazu `Promise`, `Object`, `Array`, `Function.prototype` mit gebundenen Funktionen, die Fehlerobjekte, `Symbol`, `Boolean`, `Number`, `Math`, die globalen Funktionen für Zahlen, `Iterator` mit den Helfern, `JSON`, `Map` und `Set`, `Reflect` und `Proxy`, `String` und `RegExp` mit der Engine für reguläre Ausdrücke, BigInt, `Date`, `ArrayBuffer`, `DataView`, die typisierten Arrays, die schwachen Sammlungen mit `WeakRef` und `FinalizationRegistry`, `SharedArrayBuffer` und `Atomics`, dazu `eval` und die Konstruktoren `Function`, %GeneratorFunction%, %AsyncFunction% und %AsyncGeneratorFunction%, `with` mit @@unscopables und Module mit `import.meta`, JSON-Modulen, `import()` und `await` auf oberster Ebene. Aus Schritt 17 sind die Laufzeit für Plattformobjekte und Bindings (17a), `Window` mit der Ereignisschleife (17b), die Skripte des Parsers (17c) und von 17d der erste Umfang des DOM umgesetzt: Ereignisse, Knoten, Dokument und Elemente, lebende Sammlungen, Selektoren, die Methoden aus `ParentNode` und `ChildNode`, die übrigen Knoten-APIs und Skripte, die ein Skript einfügt, dazu die Attribute, und mit 17e laufen Tests mit testharness.js im Dokument, jede Nacht gemessen in sieben DOM- und HTML-Bereichen der WPT: 1.358 Dateien, Harness OK in 999, 2.690 von 10.053 Untertests bestanden (Stand 4.12.2026, [m2-wpt-testharness.md](m2-wpt-testharness.md#im-dokument-schritt-17e)). Mit dem ersten Teil von 17f schreibt `document.write` während des Parsens, mit Skripten im Geschriebenen; die sechs Bäume mit Skripten aus den Baumaufbau-Tests der WPT stimmen. Mit dem zweiten Teil gibt es `document.open` und `close`, und `document.write` nach dem Laden öffnet das Dokument neu; damit sind alle sechs Teile von Schritt 17 umgesetzt. Mit Schritt 18 gibt es die Ereignishandler wie `onload` und `onclick` als Eigenschaften an Fenster, Dokument und HTML-Elementen (18a) und als Inhaltsattribute wie `<body onload="…">`, die erst beim ersten Gebrauch übersetzt werden (18b). Mit Schritt 19 hat jedes HTML-Element seine eigene Schnittstelle wie `HTMLAnchorElement` mit den spiegelnden Attributen (19a), dazu kommen `Attr` und `NamedNodeMap`, `classList` und die anderen Listen mit `DOMTokenList`, `dataset` und die Sammlungen des Dokuments wie `document.forms` (19b), `innerHTML`, `outerHTML` und `insertAdjacentHTML`, Ereignisse wie `MouseEvent` und `KeyboardEvent`, `click()`, `focus()`, `blur()` und `location` (19c) und das Verhalten der Formularelemente mit Formularbesitzer, `value` und Auswahl im Text (19d). Mit Schritt 20 hat eine Seite mehrere Dokumente mit `document.implementation`, `DOMParser` und `XMLSerializer` (20a), benannte Elemente erscheinen am `window` (20b), jedes `iframe` hat ein eigenes Fenster mit eigenem Realm, dazu kommen `postMessage` und `structuredClone` (20c), und Fenster navigieren über `location`, Links mit `target` und `javascript:`-URLs, mit `History` ohne Rückkehr zu früheren Einträgen; Formulare senden ab, mit `FormData`, `Blob` und `File` (20d). Mit Schritt 21 kamen `URL` und `URLSearchParams` mit den Funktionen für URIs in der Engine (21a), `TextEncoder` und `TextDecoder` (21b), die Gültigkeit von Formularen mit `ValidityState`, Pseudoklassen wie `:invalid` und an `input` `valueAsNumber`, `valueAsDate`, `stepUp()` und `stepDown()` (21c) und XML-Dokumente in Frames mit Skripten in XHTML (21d) dazu; damit ist Schritt 21 fertig ([m2-dom-bindings.md](m2-dom-bindings.md)). Von Schritt 22 gibt es die Shadow Trees mit `attachShadow()`, dem Versand von Ereignissen über Shadow-Grenzen, Fokus mit `delegatesFocus` und `:host` (22a) sowie Slots mit `slotchange`, deklarative Shadow Roots, `getHTML()`, `setHTMLUnsafe()` und `Document.parseHTMLUnsafe()` (22b) und mit dem dritten Teil die Custom Elements mit Registry, Konstruktoren, Upgrades und [CEReactions] (22c-1), ihren Rückrufen bei gewöhnlichen Änderungen (22c-2a) und dem synchronen Anlegen im HTML-Parser (22c-2b) sowie aus dem vierten Teil `attachInternals()` mit `ElementInternals`, `CustomStateSet` und `:state()` (22d-1) und Custom Elements als Formularelemente (22d-2a). Die Tests im Dokument laufen inzwischen in 20 Bereichen der WPT, bei Pull Requests mit Codeänderungen und nachts: 3.559 Dateien, Harness OK in 3.091, 1.232.067 von 1.242.044 Untertests bestanden. Fast alle davon stammen aus den Reflexionstests (`html/dom/reflection-*.html`, 60.921 von 61.302) und aus `encoding/` (1.139.313 von 1.139.696); in den übrigen achtzehn Bereichen bestehen 31.833 von 41.046 Untertests, davon in `shadow-dom/` 9.166 von 9.724 und in `custom-elements/` 3.491 von 4.172 (nach 22d-2a, [m2-wpt-testharness.md](m2-wpt-testharness.md#stand-am-20122026)). Test262: Alle 48.517 Syntaxläufe bestehen, und vorgeprüft ergeben sie dasselbe wie ganz gelesen. Ausgeführt werden 47.676 der 48.882 Testdateien außerhalb von `intl402/` und `staging/`, nämlich `test/language/`, die fertigen Teile von `test/built-ins/` (siehe [Abschnitt 11](#11-aufbau-des-repositorys)) sowie `test/annexB/built-ins/Date/`, `Function/`, `Object/`, `RegExp/` und `String/` ohne Vorschläge und ganz `test/annexB/language/`; 46.833 davon bestehen, das sind knapp 96 Prozent der Sammlung ohne Intl. WebIDL: Tokenizer, Syntaxparser und Namensindex über mehrere Quellen, darauf Beschreibungen der Typen und Member mit ersten Prüfungen ([m2-webidl-index.md](m2-webidl-index.md)). | Die vollständige Prüfung der Typen und Member für WebIDL und der Binding-Generator; bis dahin sind die DOM-Bindings von Hand geschrieben. Vom DOM fehlen aus Schritt 22 noch die Gültigkeit der Custom Elements in Formularen (22d-2b) und Registries je Shadow Tree (22e), gezeichnet werden Shadow Trees erst mit dem Layout in M4; dazu kommen neue Fenster mit `window.open` und die Rückkehr im Verlauf mit `back()`, `forward()` und `go()` (Schritt 23) und Ranges, `Selection`, `MutationObserver` und `AbortSignal` (Schritt 24). Die Messung im Dokument soll über die 20 Bereiche hinaus wachsen, sobald `variant=` und die Ersetzungen des Servers da sind. |
| M3 | Vorarbeiten, parallel zu M2 | Deflate und zlib mit ihren Prüfsummen (`mb-compress`). SHA-256, SHA-384 und SHA-512, HMAC, HKDF, AES-GCM, X25519 und die Prüfung von Signaturen mit ECDSA über P-256 und P-384, mit den Testvektoren des NIST (`mb-crypto`). Seiten holen ihre Dateien über eine Abruffunktion mit Bytekontingent, bisher nur aus lokalen Dateien. Der Plan für M3 steht in [m3-netzwerk.md](m3-netzwerk.md). | Alles Übrige: DNS, HTTP/1.1, TLS, X.509, Cookies, Fetch, HTTP-Cache und HSTS, in `mb-crypto` unter anderem die Prüfung von Signaturen mit RSA und Ed25519, ChaCha20-Poly1305 und ML-KEM-768. `mb-net` ist leer. |
| M4 | Vorarbeiten | Scrollen des Viewports nach CSS Overflow 3, Skalierung für hohe Auflösungen. | Flex, Grid, Positionierung, Floats, Tabellen, die Eigenschaft `overflow`, Transformationen, Filter, Animationen, GPU-Renderer und Compositor. `mb-gpu` und `mb-shader` sind leer. |
| M5 | Vorarbeiten | PNG und das erste Einzelbild von GIF. | Alles Übrige. `mb-ipc` und `mb-ui` sind leer, `mb-storage` hat bisher nur den Zwischenspeicher für Bytecode auf der Platte. |
| M6 bis M10 | nicht begonnen | – | Alles. `mb-ext`, `mb-media`, `mb-wasm` und `mb-devtools` sind leer. |

### 12.2 Nächste Schritte

Für JavaScript folgt M2 dem am 31.10.2026 angenommenen Plan in zwölf Schritten. Umgesetzt sind die Schritte 1 bis 10: Werte und Heap, Objekte, Bytecode und Interpreter für Scripts, Funktionen, Realm, Host und Test262, dann Klassen, Destrukturierung, Ausbreitung, Iteratoren und Generatoren, `Promise`, Jobs, `async` und `await`, dann die eingebauten Objekte in Wellen, jede mit ihrem Teil von `test/built-ins/` (PR #102 bis PR #105, PR #107, PR #108, PR #109 mit PR #112, PR #115, PR #116, PR #117 mit PR #118, PR #119 und PR #121). Schritt 9 brachte direktes und indirektes `eval` und die Konstruktoren `Function`, %GeneratorFunction%, %AsyncFunction% und %AsyncGeneratorFunction% (PR #123), dann `with` mit @@unscopables (PR #124) und zuletzt Module, zuerst mit Laden über den Host, Link und Evaluate, Namensraum-Objekten, `import.meta` und JSON-Modulen (9c-1, PR #125), dann mit `import()` und `await` auf oberster Ebene (9c-2, PR #127). Schritt 10 brachte den Garbage Collector mit zwei Generationen: junge Sammlungen über eine Kinderstube von 2 MiB, die Überlebende sofort in alte Seiten befördern, eine Schreibbarriere in jedem Speichern eines Verweises und volle Sammlungen über alle Seiten (10a, PR #134), dazu nächtliche Belastungstests, die Test262 und GC-lastige Programme im Belastungsmodus ausführen (10b, `.github/workflows/belastung.yml`). Von den eingebauten Objekten fehlen unter anderem noch `Intl` und aus Anhang B `escape` und `unescape`; die Funktionen für URIs kamen mit 21a, `Temporal` mit Schritt 16. `SharedArrayBuffer` und `Atomics` arbeiten bisher in einem Agent; mehrere Agents kommen mit den Workern. Danach kamen:

11. Zwischenspeicher für Bytecode pro Skript-Hash, in drei Teilen umgesetzt: 11a, der eigene Hash SHA-256 in `mb-crypto`, 11b, Bytecode speichern und beim Laden streng prüfen, mit einem Zwischenspeicher im Arbeitsspeicher, und 11c, der Zwischenspeicher auf der Platte in `mb-storage` mit der Kennung des Baus der Engine und einer Größengrenze ([4.9](#49-javascript-und-webassembly)). Test262 besteht über beide Speicher mit denselben erwarteten Fehlschlägen; das prüft nachts `belastung.yml`, jede Variante einmal übersetzt und einmal geladen.
12. Vorprüfung der Funktionsrümpfe, wie Stufe 1 in [4.9](#49-javascript-und-webassembly) sie vorsieht, in zwei Teilen: 12a, das Vorprüfen und Nachlesen im Parser, geprüft gegen ganz gelesenen Quelltext mit Test262 und dem Fuzz-Ziel `js-pre-check`, und 12b, das Nachlesen beim ersten Aufruf zur Laufzeit mit Regeln dafür, welche Rümpfe vorgeprüft werden, und mit Messungen ([4.9](#49-javascript-und-webassembly)). Beide Teile sind umgesetzt.

Danach folgen die Lücken in der Sprache, die der Plan nicht nannte:

13. Lücken in der Sprache, in vier Teilen: 13a, Templates mit Tag mit den Template-Objekten aus GetTemplateObject, 13b, Funktionsdeklarationen mit Marke (Anhang B.3.1) mit `test/annexB/language/` im Lauf von Test262, 13c, `using` und `await using` mit `SuppressedError` und den dispose-Methoden der Iteratoren, und 13d, `DisposableStack` und `AsyncDisposableStack`. Umgesetzt sind alle vier Teile, Schritt 13 ist damit fertig; aus `annexB/language/` scheitern nur noch die 16 Dateien, die `$262.IsHTMLDDA` brauchen (Anhang B.3.6, siehe [m2-test262-ausfuehrung.md](m2-test262-ausfuehrung.md#annexblanguage-mit-erwarteten-ergebnissen)), und unter `language/` keine mehr, weil der Übersetzer etwas nicht kann.
14. WPT-Läufer für testharness.js ohne DOM, in zwei Teilen: 14a, der Läufer in der Shell-Umgebung von testharness.js mit `META`-Zeilen, einer kleinen Ereignisschleife und erwarteten Ergebnissen je Datei, und 14b, ein nächtlicher Lauf mit Ergebnissen je Bereich. Umgesetzt sind beide Teile, Schritt 14 ist damit fertig ([m2-wpt-testharness.md](m2-wpt-testharness.md)). Die Shell-Umgebung sehen die WPT nur für 78 Dateien unter `wasm/jsapi/` vor, die ohne WebAssembly scheitern; der Läufer nimmt darum für jeden Pull Request auch die 9 Dateien unter `js/builtins/weakrefs/` als eigene Variante. Der Lauf aus 14b nimmt alle 1.783 Dateien `*.any.js` so; beim festen Commit der WPT ist die Harness seit 21a in 1.199 OK, und 328 von 12.465 Untertests bestehen, weil die meisten Web-APIs in der Shell fehlen.
15. Unicode-Eigenschaften in regulären Ausdrücken: `tools/datagen` erzeugt aus sieben weiteren Dateien der Unicode-Zeichendatenbank 18.0.0 und den Emoji-Dateien 18.0 Script, Script_Extensions, die 50 binären Eigenschaften mit eigenen Daten und die Folgen der sieben Eigenschaften von Zeichenketten; `mb-unicode` gibt sie als Abschnitte und Folgen heraus, und die Engine baut daraus die Mengen für `\p{…}`. Folgen einer Klasse gleicht ein Präfixbaum ab, die längste zuerst. Unter `test/built-ins/` bestehen 80 Dateien mehr; die 441 Dateien unter `property-escapes/generated/` erschöpfen die Quote, ihre Mengen gleichen aber alle denen aus Unicode 18.0.0 ([m2-test262-ausfuehrung.md](m2-test262-ausfuehrung.md)). Umgesetzt.
16. Temporal nach dem Plan vom 29.11.2026 in fünf Teilen ([m2-temporal.md](m2-temporal.md)): 16a, die Crate `mb-temporal`, der Namensraum `Temporal` und `Temporal.Duration` ohne `relativeTo`, 16b, `PlainTime` und `PlainDate`, 16c, `PlainDateTime`, `PlainYearMonth` und `PlainMonthDay`, 16d, `Instant`, `Temporal.Now` und `Date.prototype.toTemporalInstant`, und 16e, `ZonedDateTime` und `relativeTo` mit Zeitzone. Nur der Kalender `iso8601` und die Zeitzonen UTC und feste Abstände kommen dabei; die Zonen der IANA folgen später als eigener Schritt mit einer eigenen Kopie der Datenbank unter `data/`, andere Kalender mit `Intl` in M5. Umgesetzt sind alle fünf Teile; 16e kam in zwei Teilen, 16e-1 mit `ZonedDateTime` ohne `until` und `since` und 16e-2 mit diesen beiden und `relativeTo` mit Zeitzone. Damit ist Schritt 16 fertig. Unter `test/built-ins/Temporal/` laufen alle 4.595 Dateien ohne Vorschläge mit, 4.586 bestehen, davon 539 der 540 unter `Duration/`, alle 467 unter `Instant/`, alle 66 unter `Now/`, 646 der 648 unter `PlainDate/`, 768 der 770 unter `PlainDateTime/`, alle 199 unter `PlainMonthDay/`, alle 493 unter `PlainTime/`, alle 509 unter `PlainYearMonth/` und 894 der 898 unter `ZonedDateTime/`; alle neun übrigen enden an der Quote von Schritten, weil sie hunderte Rechnungen in Schleifen machen. Die acht Dateien unter `Date/prototype/toTemporalInstant/` bestehen seit 16d.

Für die übrigen Teile von M2 stehen an:

- **WebIDL:** auf dem Namensindex eine geprüfte Beschreibung der Typen und Member aufbauen (Member-Namen, Dictionaries, Overloads, Extended Attributes), danach der Binding-Generator ([m2-webidl-index.md](m2-webidl-index.md)). Beschreibungen der Typen und Member mit ersten Prüfungen gibt es schon ([m2-webidl-members.md](m2-webidl-members.md), [m2-webidl-types.md](m2-webidl-types.md)), dazu ein Modell für die Konvertierung ([m2-webidl-konvertierungsmodell.md](m2-webidl-konvertierungsmodell.md)); es fehlen die vollständige Prüfung und der Generator.
- **Skripte im Dokument** (Schritt 17, Plan vom 30.11.2026 in sechs Teilen): 17a, die Laufzeit für Plattformobjekte und Bindings in `mb-js` mit DOMException ([m2-bindings-laufzeit.md](m2-bindings-laufzeit.md)), 17b, Realm mit `Window` und Ereignisschleife in `mb-web`, 17c, ein fortsetzbarer Parser und das Ausführen von `script`-Elementen, 17d, der erste Umfang des DOM mit Bindings von Hand, 17e, testharness.js im Dokument, und 17f, `document.write`. Umgesetzt sind 17a, 17b und 17c ([m2-ereignisschleife.md](m2-ereignisschleife.md)): Der Parser hält an jedem `script` an, klassische Skripte laufen an ihrer Stelle, mit `defer` und `async`, Modulskripte mit Importmaps nach dem Parsen oder mit `async`, und das Programm führt sie aus. Das Auflösen mit Importmaps besteht alle 264 Erwartungen aus den Datentests der WPT unter `import-maps/data-driven/`. Von 17d ist der erste Teil umgesetzt ([m2-dom-bindings.md](m2-dom-bindings.md)): `EventTarget` und `Event` mit dem Versand, die Ereignisse beim Laden, an `script` und für Fehler am Fenster, `document.currentScript`, die Grundlagen von `Node`, `Document`, `Element` und den Zeichenknoten, und eine Quote für die Arbeit am Baum mit einer Grenze für seinen Speicher. Vom zweiten Teil sind die lebenden Sammlungen `NodeList` und `HTMLCollection` da (`childNodes`, `children`, `getElementsByTagName`, `getElementsByTagNameNS`, `getElementsByClassName`), die Nachbarn unter den Elementen, `getElementById`, `querySelector`, `querySelectorAll`, `matches` und `closest` mit dem Selektorcode aus `mb-style` und die Methoden von `ParentNode` und `ChildNode` mit [Unscopable], dazu die Teile der Daten, `splitText`, `wholeText`, `normalize`, `isEqualNode`, `compareDocumentPosition`, `createElementNS` mit *validate and extract*, `createCDATASection`, `createProcessingInstruction`, `importNode` und `adoptNode`, dazu Skripte, die ein Skript einfügt, und `HTMLTemplateElement.content`. Danach kamen die Attribute an `Element` (`getAttribute`, `setAttribute` und Verwandte, `toggleAttribute`, `id`, `className`); damit ist 17d fertig. Mit 17e laufen Tests mit testharness.js im Dokument ([m2-wpt-testharness.md](m2-wpt-testharness.md#im-dokument-schritt-17e)), dafür hat `Window` die Verweise auf andere Fenster bekommen (`frames`, `length`, `top`, `opener`, `parent`, `frameElement`). Dazu kommt das Fuzz-Ziel `page-scripts` für Seiten mit Skripten, mit einer Quote für alle Tasks einer Seite zusammen (`Scripting::page_steps`), damit auch Ketten von Zeitgebern ein Ende finden ([fuzzing.md](fuzzing.md)). Von 17f ist der erste Teil umgesetzt ([m2-ereignisschleife.md](m2-ereignisschleife.md#documentwrite-17f)): Der Parser führt die Einfügestelle und das *script nesting level*, `document.write` und `writeln` schreiben während des Parsens, Skripte im Geschriebenen laufen gleich oder halten als *pending parsing-blocking script* den Rest auf, und der Tokenizer wartet an der Einfügestelle auch mitten in einem Token. Die WPT im Dokument messen dafür auch `html/webappapis/dynamic-markup-insertion/`. Mit dem zweiten Teil kamen `document.open` und `close` dazu ([m2-ereignisschleife.md](m2-ereignisschleife.md#documentopen-und-close-17f)): `open` nimmt dem Dokument seine Kinder und dem Baum und dem Fenster die Listener und legt einen Parser an, der nach `close` zum Ende kommt und `DOMContentLoaded` und `load` noch einmal auslöst; `document.write` nach dem Laden öffnet so implizit, außer aus einem externen Skript. Damit ist Schritt 17 fertig.
- **Ereignishandler** (Schritt 18, Plan vom 4.12.2026 in zwei Teilen): 18a, die Handler als IDL-Attribute aus GlobalEventHandlers und WindowEventHandlers an `Window`, `Document`, `HTMLElement`, `HTMLBodyElement` und `HTMLFrameSetElement`, mit dem Algorithmus zur Verarbeitung, `onerror` mit fünf Argumenten und den Handlern von `body` am Fenster ([m2-dom-bindings.md](m2-dom-bindings.md#ereignishandler-18a)), und 18b, die Handler als Inhaltsattribute, die erst beim ersten Gebrauch übersetzt werden, mit einer Schnittstelle in `mb-js` für Funktionsrümpfe in einer Kette von Objekten. Beide Teile sind umgesetzt; damit laufen in der Messung im Dokument 168 Dateien mehr zu Ende als nach Schritt 17 ([Handler aus Inhaltsattributen](m2-dom-bindings.md#handler-aus-inhaltsattributen-18b)). Damit ist Schritt 18 fertig.
- **HTML-Elemente** (Schritt 19, Plan vom 5.12.2026 in vier Teilen): 19a, eine eigene Schnittstelle für jedes HTML-Element mit den spiegelnden Attributen ([m2-dom-bindings.md](m2-dom-bindings.md#spiegelnde-attribute-19a)), 19b, `Attr`, `NamedNodeMap`, `DOMTokenList` mit `classList`, `dataset` und die Sammlungen des Dokuments, 19c, Markup mit `innerHTML` und Verwandten, weitere Ereignisarten, `click()`, Fokus und `location`, und 19d, das Verhalten der Formularelemente ([m2-dom-bindings.md](m2-dom-bindings.md#formulare-19d)). Alle vier Teile sind umgesetzt; damit ist Schritt 19 fertig.
- **Dokumente, Fenster und Navigation** (Schritt 20, Plan vom 8.12.2026 in vier Teilen): 20a, mehrere Dokumente einer Seite mit `document.implementation`, `DOMParser` und `XMLSerializer` ([m2-dom-bindings.md](m2-dom-bindings.md#mehrere-dokumente-20a)), 20b, benannte Elemente am `window`, 20c, ein eigenes Fenster mit eigenem Realm für jedes `iframe`, mit `postMessage` und `structuredClone` ([m2-dom-bindings.md](m2-dom-bindings.md#fenster-und-frames-20c)), und 20d, die Navigation über `location`, Links und `javascript:`-URLs mit `History` und das Absenden von Formularen mit `FormData`, `Blob` und `File` ([m2-dom-bindings.md](m2-dom-bindings.md#navigation-20d-1)). Alle vier Teile sind umgesetzt; damit ist Schritt 20 fertig.
- **URL, Encoding, Gültigkeit und XML-Dokumente** (Schritt 21, Plan vom 15.12.2026 in vier Teilen): 21a, `URL` und `URLSearchParams` auf `mb-url` und in der Engine die Funktionen für URIs ([m2-dom-bindings.md](m2-dom-bindings.md#url-und-urlsearchparams-21a)), 21b, `TextEncoder` und `TextDecoder` auf `mb-encoding`, 21c, die Gültigkeit von Formularen mit den Pseudoklassen in `mb-style` und an `input` `valueAsNumber`, `valueAsDate`, `stepUp()` und `stepDown()`, und 21d, XML-Dokumente in Frames und Skripte in XHTML ([m2-dom-bindings.md](m2-dom-bindings.md#xml-dokumente-21d)). Alle vier Teile sind umgesetzt; damit ist Schritt 21 fertig.
- **Shadow DOM und Custom Elements** (Schritt 22, Plan vom 16.12.2026 in fünf Teilen): 22a, Shadow Trees mit `attachShadow`, Einfügen und Entfernen über Shadow-Grenzen, angepasstem Ereignisziel, Fokus und `:host` für Selektoren, 22b, Slots mit `slotchange`, deklarative Shadow Roots, `setHTMLUnsafe()`, `parseHTMLUnsafe()` und `getHTML()`, 22c, Custom Elements mit Registry, Konstruktoren und Reaktionen, 22d, Custom Elements in Formularen mit `ElementInternals` und `:state()`, und 22e, Registries je Shadow Tree. Gezeichnet werden Shadow Trees erst mit dem Layout in M4. Umgesetzt sind 22a ([m2-dom-bindings.md](m2-dom-bindings.md#shadow-trees-22a)) und 22b in zwei Teilen, 22b-1 mit den Slots ([m2-dom-bindings.md](m2-dom-bindings.md#slots-22b)) und 22b-2 mit den deklarativen Shadow Roots, `getHTML()`, `setHTMLUnsafe()` und `Document.parseHTMLUnsafe()` ([m2-dom-bindings.md](m2-dom-bindings.md#deklarative-shadow-roots-22b)); in der Messung im Dokument kamen mit 22a `shadow-dom/` und `custom-elements/` dazu. Auch 22c ist umgesetzt, in drei Teilen: 22c-1 mit der Registry, den Konstruktoren, den Upgrades und [CEReactions], 22c-2a mit den Rückrufen bei gewöhnlichen Änderungen an Baum und Attributen, [CEReactions] an allen Bindings und `is` im XML-Parser und 22c-2b mit dem synchronen Anlegen im HTML-Parser ([m2-dom-bindings.md](m2-dom-bindings.md#custom-elements-22c)). Von 22d sind zwei Teile umgesetzt, 22d-1 mit `attachInternals()`, `ElementInternals` ohne die Teile für Formulare, `CustomStateSet` mit `:state()` und den ARIA-Attributen an `ElementInternals` ([m2-dom-bindings.md](m2-dom-bindings.md#elementinternals-22d-1)), und 22d-2a mit den formularzugeordneten Custom Elements: Formularbesitzer, die Rückrufe für Formulare, `setFormValue()`, `form` und `labels` ([m2-dom-bindings.md](m2-dom-bindings.md#formularzugeordnete-custom-elements-22d-2a)); 22d-2b bringt ihre Gültigkeit mit `setValidity()`.
- **Neue Fenster und Verlauf** (Schritt 23): `window.open` mit neuen Fenstern und die Rückkehr zu früheren Einträgen mit `back()`, `forward()` und `go()`.
- **Ranges, Selection, Mutation Observer und AbortSignal** (Schritt 24, Umfang festgelegt am 20.12.2026): Ranges, `Selection`, `MutationObserver` und `AbortSignal`.
- **Messung:** Nachts laufen das Fuzzing, die Belastungstests für den Garbage Collector, Test262 über den Zwischenspeicher für Bytecode, die großen Nachrichten für SHA-256, seit 14b alle Dateien `*.any.js` der WPT in der Shell und seit 17e die Tests im Dokument, inzwischen aus 20 Bereichen der WPT; bei Pull Requests mit Codeänderungen laufen sie in der CI mit, seit 21b als eigener Job. Als Nächstes sollte die Messung im Dokument über diese Bereiche hinaus wachsen, sobald `variant=` und die Ersetzungen des Servers da sind.

Seit dem 15.12.2026 steht fest, dass vor M3 oder M4 noch die Schritte 22, 23 und 24 kommen; erst danach geht es mit einem der beiden weiter. Seit dem 20.12.2026 steht auch der Umfang von Schritt 24 fest; vor M3 oder M4 stehen damit noch 22d-2b, 22e, Schritt 23 und Schritt 24 aus. Für Test262 gilt in M2 seit dem 28.11.2026 die Grenze von 85 Prozent der 48.882 Dateien außerhalb von `intl402/` und `staging/`; mit 46.833 bestandenen Dateien ist sie erreicht. Die Unicode-Eigenschaften der regulären Ausdrücke kamen mit Schritt 15; Temporal (4.605 Dateien unter `test/built-ins/Temporal/`) kam mit Schritt 16, der mit Teil 16e-2 fertig ist. Bis M5 soll die Engine mindestens so gut sein wie die beste der großen Engines V8, SpiderMonkey und JavaScriptCore auf test262.fyi, am 29.11.2026 JavaScriptCore mit 98,9 Prozent; so gezählt, also mit den Vorschlägen im Nenner, bestehen bei uns seit 21a 46.833 von 48.447 Dateien, rund 96,7 Prozent. Nach jedem Schritt steht der Vergleich im Pull Request.

---

## 13. Der Aufwand, ehrlich betrachtet

Ein Browser, der heutige Webseiten zuverlässig darstellt und die Webtests weitgehend besteht, gehört zu den größten Softwareprojekten überhaupt. Allein JavaScript-Engine, Textformung für alle Schriften, CSS-Layout oder ein Videocodec wie AV1 sind jeweils ein eigenes, jahrelanges Vorhaben.

Ein Vergleich: Ladybird, ein unabhängiger Browser mit eigener Engine, begann 2019 als HTML-Betrachter im Hobbyprojekt SerenityOS. Heute arbeitet ein kleines Vollzeit-Team daran. Die erste Alpha-Version ist für 2026 angekündigt, Beta und stabile Version sind laut Wikipedia für 2027 und 2028 geplant. Selbst Ladybird nutzt für Bild-, Audio- und Videoformate, Verschlüsselung und Grafik inzwischen fremde Bibliotheken. Unser Grundsatz, das alles selbst zu bauen, macht den Weg also noch länger.

Was daraus folgt:

- **Ein alltagstauglicher Stand (M5) ist eine Frage von Jahren, nicht von Monaten,** und das umso mehr, je weniger Menschen mitarbeiten.
- **Klare Prioritäten:** zuerst das, was die meisten Seiten brauchen. Messbarer Fortschritt über die WPT hält das Projekt ehrlich und motivierend.
- **Parallelisierbarkeit:** Die Crate-Grenzen sind so gezogen, dass viele Menschen gleichzeitig an getrennten Teilen arbeiten können. Das ist wichtig, um Mitwirkende zu gewinnen.
- **Früh sichtbare Ergebnisse:** M0 und M1 liefern schnell etwas Vorzeigbares. Das hilft, Mitstreiter zu finden.

---

## 14. Offene Entscheidungen

**Bereits entschieden**

- **Grenze des Eigenbaus:** Rust-Standardbibliothek sowie Betriebssystem- und Grafikschnittstellen sind erlaubt; Browserkern und Engine sind eigen. Die optionale Widevine-Anbindung und die getrennten Fuzzing-Werkzeuge bilden die begrenzten Ausnahmen aus [1.1](#11-was-komplett-eigen-hier-bedeutet).
- **Kryptografie und TLS:** selbst geschrieben, mit Testvektoren, Fuzzing und externem Audit ([4.11](#411-netzwerk-und-kryptografie)).
- **Fuzzing-Werkzeug (30.10.2026):** `cargo-fuzz` mit libFuzzer im getrennten Workspace `fuzz/`, mit `libfuzzer-sys` als einziger Ausnahme von „keine fremden Crates“ ([8.2](#82-schutzschichten), Punkt 14). Zuvor (PR #40) war ein eigener Fuzzer ohne Ausnahme vorgesehen.
- **JavaScript-Engine (31.10.2026):** Werte mit NaN-Boxing und Int32-Schnellweg, Bytecode für eine Registermaschine mit Akkumulator, echte Endaufrufe nach Abschnitt 15.10 von ECMA-262, Heap und Garbage Collector bis zum JIT ohne `unsafe`, Test262 mit `cargo test` in `mb-js`. Bereiche und Handles tragen die Nummer ihres Heaps, eine Verwechslung löst eine Panic aus; Werte tragen keine, eine Marke im Typ wird vor dem JIT erneut geprüft. Differentielle Tests vergleichen vorerst nur eigene Wege (normal, Belastungsmodus, Zwischenspeicher für Bytecode), keine fremde Engine ([4.9](#49-javascript-und-webassembly)).
- **DRM und Widevine:** eigene EME-Schnittstelle und eigener CDM-Host, mit optionalem externen Widevine-CDM; standardmäßig deaktiviert, nur nach Zustimmung und in einem eigenen eingeschränkten Prozess ([4.13](#413-bilder-audio-und-video)).
- **Rust-Edition:** Edition 2024 ist im Workspace eingestellt; die Mindestversion des Compilers bleibt offen.
- **Grenzen für Test262 (28.11.2026):** Gezählt werden alle Dateien unter `test/` außerhalb von `intl402/` und `staging/`, zurzeit 48.882. M2 verlangt, dass mindestens 85 Prozent davon bestehen. M5 verlangt seit dem 29.11.2026 (vorher 95 Prozent) mindestens den Anteil der besten großen Engine, also von V8, SpiderMonkey oder JavaScriptCore, auf test262.fyi, gezählt wie dort: je Datei, bestanden nur, wenn alle Läufe der Datei bestehen, mit den Vorschlägen im Nenner und ohne `intl402/`, `staging/` und `harness/`. Am 29.11.2026 war das JavaScriptCore mit 98,9 Prozent; nach 16e-2 sind es bei uns so gezählt 96,7 Prozent (nach 16e-1 96,2). 100 Prozent sind kein Ziel: Einige Dateien brauchen Worker oder `document.all`, und Test262 wächst ständig ([12.2](#122-nächste-schritte)).

**Noch offen**

1. **Werkzeuge, Testsammlungen und Datensätze:** Gelten sie als erlaubt, wie in [1.1](#11-was-komplett-eigen-hier-bedeutet) angenommen? Die getrennten Fuzzing-Werkzeuge sind bereits ausdrücklich erlaubt.
2. **Patentbelastete Codecs** (H.264, AAC, HEVC): über die Medienschnittstellen des Systems nutzen oder weglassen?
3. **Widevine-Einbindung:** Welche rechtmäßigen Bezugs- und Weitergabemöglichkeiten, Anbietervereinbarungen und gegebenenfalls Zertifizierungen stehen zur Verfügung? Welche Plattformen, CDM-Schnittstellen, Codecs und Streamingdienste lassen sich nachweislich unterstützen? Die optionale Anbindung als Grundsatz ist entschieden.
4. **Erweiterungen aus den Stores:** Wie sieht die Installation direkt aus dem Chrome Web Store und von addons.mozilla.org aus, mit Blick auf deren Nutzungsbedingungen? Prüfen wir die Signaturen der Stores?
5. **Rust-Version:** eine festgelegte Mindestversion des Compilers (MSRV).
6. **Mitwirkung:** Beitragsregeln (zum Beispiel Developer Certificate of Origin), Code-Review-Regeln, Umgang mit `unsafe`.
7. **Telemetrie:** keine, oder nur freiwillig?
8. **Schutzlisten gegen Phishing und Schadsoftware:** Google Safe Browsing hat eigene Nutzungsbedingungen. Welche Listen nutzen wir, und wie bleibt dabei die Privatsphäre gewahrt?
9. **Widerruf von Zertifikaten und Certificate Transparency:** eigenes Verfahren nach dem Vorbild von CRLite (Firefox) oder CRLSets (Chrome), oder Sperrlisten der Aussteller direkt? Woher kommt die Liste der CT-Logs?
10. **Partitionierung als Standard:** Speicher und Cookies standardmäßig nach oberster Website trennen ([8.2](#82-schutzschichten), Punkt 12)?

---

## 15. Quellen

**Spezifikationen und Testsammlungen**

- WHATWG HTML: <https://html.spec.whatwg.org/>
- WHATWG DOM: <https://dom.spec.whatwg.org/>
- WHATWG URL: <https://url.spec.whatwg.org/>
- WHATWG Encoding: <https://encoding.spec.whatwg.org/>
- WHATWG Fetch: <https://fetch.spec.whatwg.org/>
- WHATWG Web IDL: <https://webidl.spec.whatwg.org/>
- WHATWG Compatibility: <https://compat.spec.whatwg.org/>
- ECMAScript (ECMA-262): <https://tc39.es/ecma262/>
- ECMAScript Internationalization API (ECMA-402): <https://tc39.es/ecma402/>
- CSS-Spezifikationen des W3C: <https://www.w3.org/Style/CSS/>
- WebAssembly: <https://webassembly.github.io/spec/>
- web-platform-tests: <https://web-platform-tests.org/>, Ergebnisse: <https://wpt.fyi/>
- Test262: <https://github.com/tc39/test262>
- html5lib-tests: <https://github.com/html5lib/html5lib-tests>
- css-parsing-tests: <https://github.com/SimonSapin/css-parsing-tests>
- webref: <https://github.com/w3c/webref>
- W3C WebExtensions Community Group: <https://www.w3.org/community/webextensions/>
- Chrome-Erweiterungen: <https://developer.chrome.com/docs/extensions>
- Firefox-Erweiterungen (MDN): <https://developer.mozilla.org/docs/Mozilla/Add-ons/WebExtensions>

**Zum Vergleich mit Ladybird ([Abschnitt 13](#13-der-aufwand-ehrlich-betrachtet))**

- Ladybird, Startseite und FAQ (eigene Engine, kleines Vollzeit-Team, Fremdbibliotheken für Medienformate, Verschlüsselung und Grafik): <https://ladybird.org/>
- Ankündigung vom 1. Juli 2024 (Ursprung als HTML-Betrachter in SerenityOS): <https://ladybird.org/posts/announcement/>
- Wikipedia (geplant: Alpha 2026, Beta 2027, stabile Version 2028): <https://en.wikipedia.org/wiki/Ladybird_(web_browser)>
- Zeitleiste ab Juni 2019 (Dokumentationskopie eines Drittanbieters): <https://mintlify.wiki/LadybirdBrowser/ladybird/faq>
