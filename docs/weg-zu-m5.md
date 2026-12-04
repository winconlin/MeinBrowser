# Arbeitsweg zu M5

Dieses Dokument ordnet die nächsten Pakete nach den bestehenden Abnahmekriterien
in [Architektur 12](architektur.md#12-roadmap-und-meilensteine). Es ersetzt weder diese Kriterien
noch die Sicherheitsaufgaben in [8.3](architektur.md#83-sicherheit-in-jedem-meilenstein).
M0 und M1 sind abgeschlossen. M2 und die Vorarbeiten für M3 laufen parallel.
Die Formate für M5 bilden eine eigene Spur mit Schnittstellen zu M3.

## M2 und M3 parallel

| Spur | Konkretes nächstes Ergebnis | Nachweis |
| --- | --- | --- |
| M2, Skripte und DOM | Ereignishandler und weitere Dokumentfunktionen | Dokumenttests, Test262 und täglich gemessene DOM- und HTML-WPT-Bereiche |
| M2, WebIDL | Erstes Binding-Modell und daraus erzeugte Rust-Bindings für den vereinbarten DOM-Umfang | Golden Files und Übersetzungsprobe gegen `mb_js::platform` |
| M3, Netzwerk | [M3-Pakete](m3-netzwerk.md) in Reihenfolge, zuerst Kryptografie, Protokollformate und TLS ohne Sockets | Testvektoren, unabhängiges Fuzzing, Offline-Transkripte, später HTTPS und Fetch-/Cookie-WPT |
| Formate für M5 | gzip, danach Brotli und zstd für M3. Darauf folgen Bilder und Schriften, darunter WOFF2 mit Brotli | Referenzdateien, Grenztests und Fuzz-Ziel je Dekoder |

`testharness.js` läuft bereits im Dokument. Die nächtliche WPT-Messung umfasst
sieben DOM- und HTML-Bereiche. Für den WebIDL-Generator geht es jetzt vom
vorhandenen Konvertierungsmodell direkt zum ersten erzeugten Code.

## Abnahme bis M5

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
Tests müssen nach dem Merge erneut stimmen. Die Pakete bleiben in den vereinbarten Dateien. Änderungen an der Laufzeit und
an der Seitenpipeline benötigen eine eigene Abstimmung.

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
