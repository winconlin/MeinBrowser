# Arbeitsweg zu M5

Dieses Dokument ordnet die nächsten Pakete nach den bestehenden Abnahmekriterien
in [Architektur 12](architektur.md#12-meilensteine). Es ersetzt weder diese Kriterien
noch die Sicherheitsaufgaben in [8.3](architektur.md#83-sicherheit-in-jedem-meilenstein).
Dokumentationsabgleich vom 30.11.2026 anhand von Main `77dab6431c4dbef4d2dd3bd1ac22bc8f9f786f66`:
M0 und M1 sind abgeschlossen, M2 läuft. Der WebIDL-Katalog mit effektiven
Overload-Mengen und Anzahlauswahl ist gemergt; weitere Typ- und Binding-Stufen folgen.

## Zuerst M2 schließen

| Reihenfolge | Konkretes nächstes Ergebnis | Nachweis |
| --- | --- | --- |
| WebIDL-Deklarationen vervollständigen | die [sieben Legacy-Prüfungen](m2-webidl-legacy.md) aus diesem Paket; das [Factory-/Alias-Folgepaket](m2-webidl-legacy-names.md); anschließend übrige unterstützte Attribute und ihre Metadaten | Normative Formen, Anbringung, Konflikte, Quellpositionen, Budget-/Speichergrenzen; unbekannte Attribute erteilen keine Generatorfreigabe |
| Effektive Overloads und Binding-Modell | [kompakte effektive Mengen und Anzahlauswahl](m2-webidl-overloads.md) sind vorbereitet; danach vollständige Unterscheidbarkeit, Typkonvertierungen, Defaults und JS-Wertauswahl | unabhängige Entscheidungsfälle, Fehlerpfade und WPT-/WebIDL-Tests; keine pauschale Wiederverwendung der Union-Unterscheidbarkeit als Overload-Beweis |
| Eigener Binding-Generator | aus dem geprüften Modell erzeugte, reproduzierbare Bindings für einen klar benannten ersten DOM-Umfang | Generatorprüfung, erzeugter Code, Host-/GC-Wurzeln, korrekte Prototypen, Ausnahmen und Property-Deskriptoren |
| DOM und Skripte im Dokument | DOM-Objekte an mb-js anbinden, script-Elemente ausführen, Ereignisschleife mit Task-/Microtask-Reihenfolge verbinden | Dokumenttests, Script-Reihenfolge, Ereignisse und die bisher ausgesparten HTML-Baumaufbau-Fälle |
| M2-Abnahme | testharness.js im Dokument und täglich gemessene DOM-WPT-Bereiche | zusätzlich zur vorhandenen Shell-Messung echte Dokumentläufe; Test262 ohne Intl mindestens 85 Prozent gemäß Repo-Kriterium |

Die JavaScript-85-Prozent-Grenze ist laut bestehender Architektur bereits erreicht.
Das allein schließt M2 nicht ab: DOM im Dokument und dessen tägliche WPT-Messung
fehlen weiterhin. Claudes Temporal-Arbeit läuft auf einem getrennten Bereich und
hilft außerdem dem M5-Vergleich mit der besten großen Engine auf test262.fyi. Der aktuelle Temporal-Plan
steht in [m2-temporal.md](m2-temporal.md).

## Danach Netzwerk und Darstellung

| Meilenstein | Noch notwendige Arbeit | Abnahmekriterium aus dem Repo |
| --- | --- | --- |
| M3 | DNS, HTTP/1.1, eigene TLS-1.3-/TLS-1.2- und X.509-Implementierung, Cookies, Fetch, HTTP-Cache und HSTS; vorhandenes Deflate/zlib und SHA-256 sind Vorarbeiten | HTTPS-Seiten laden; Fetch-/Cookie-WPT werden gemessen |
| M4 | Flex, Grid, Positionierung, Floats, Tabellen, Overflow, Transformationen, Filter, Animationen, eigener GPU-Renderer und Compositor | vereinbarte CSS-WPT-Quoten und übereinstimmende CPU-/GPU-Referenzbilder |
| M5 | Formulare, Frames, Navigation/Verlauf, Prozessisolation und Sandbox, Speicherung, weitere Bild-/Schriftformate, komplexe Schriften/Bidi, HTTP/2, Canvas 2D, SVG, Tabs/Oberfläche, Lesezeichen/Downloads, Skins und WebDriver | Zielseiten sind bedienbar, Entwickler verwenden den Browser im Alltag, Test262 ohne Intl mindestens so gut wie die beste große Engine (V8, SpiderMonkey oder JavaScriptCore) auf test262.fyi, gezählt wie dort und in Architektur §14 |

Sinnvolle Vorarbeiten dürfen parallel erfolgen, wenn Dateiumfang und Schnittstellen
abgestimmt sind. Abnahmekriterien werden dabei nicht übersprungen. Für M3 sind
Parsergrenzen, Zertifikatsprüfung und vertrauliche Fehlermeldung konkrete Aufgaben;
für M5 gehören Prozessgrenzen und Sandbox zur Abnahme. Datenschutz und geringe
Hardwareanforderungen bleiben Querschnittsanforderungen, etwa bei Bytekontingenten,
Speichergrenzen, Cache-Partitionierung und Tests gegen Ressourcenüberschreitung.

## Pakete ohne unnötige Merge-Wartezeiten vorbereiten

Ein Paket soll möglichst eine vollständige, zusammenhängende Voraussetzung liefern:
Implementierung, unabhängige Tests/Fuzz-Orakel, reproduzierbare Daten und ausführliches
Arbeitsprotokoll. Vor Upload werden Main und offene PR-Dateien abgeglichen. Ein
abhängiges Folgepaket kann separat vorbereitet werden; seine Integrationsbasis und
Tests müssen nach dem Merge erneut stimmen. Claudes JavaScript-/Temporal-Dateien
werden bei den aktuellen WebIDL-Paketen nicht mitgeändert.

Nach jedem Paket wird zwischen lokal geprüft, CI noch laufend und tatsächlich
gemergt unterschieden. Native Plattformläufe, vollständige JS-/Test262-Ergebnisse
und tägliche WPT-Messung werden nur behauptet, wenn sie tatsächlich vorliegen.
Ein einzelnes erfolgreiches Parser-, Metadata- oder Fuzz-Paket erklärt weder M2
noch M5 für abgeschlossen. Fortschritt bis M5 wird anhand der Tabelle nachgewiesen,
mit Schwerpunkt auf den Bindings als nächster Verbindung zum vorhandenen Renderer.

## Abgleich des M5-Kriteriums am 30.11.2026

Maßgeblich sind die M5-Zeile in [Architektur §12](architektur.md#12-roadmap-und-meilensteine)
und die von Matthias beschlossene Zählweise in [§14](architektur.md#14-offene-entscheidungen):
je Testdatei, bestanden nur bei Erfolg aller Läufe, Vorschläge im Nenner, ohne
intl402/, staging/ und harness/. Die frühere feste 95-Prozent-Grenze gilt seit
29.11.2026 nicht mehr. Dieser Abgleich ändert kein Abnahmekriterium und behauptet
keine neue eigene Test262-Messung.
