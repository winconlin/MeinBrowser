# Array-Fuzzmodell: Iterator statt Indexschleife

## Ausgangspunkt und ausdrückliche Freigabe

Rust 1.100.1 meldete auf unverändertem Main needless_range_loop in
fuzz/src/runtime/arrays.rs. Matthias hat am 30.11.2026 den vorbereiteten
Minimalpatch ausdrücklich auf einem eigenen Codex-Branch erlaubt. Die sonstige
JS-/Temporal-Zuständigkeit bleibt bei Claude.

## Änderung und Erhalt der Erwartungen

Model::own ist ein festes [Option<Property>; KEYS]. Die Schleife durchläuft
model.own.iter().enumerate() statt 0..KEYS und verwendet den gebundenen erwarteten
Eintrag. Länge, Reihenfolge, Schlüssel, Assertions und erwartete Werte bleiben
identisch. Keine Lint-Unterdrückung, keine neuen Seeds oder Abhängigkeiten,
keine Änderung an mb-js, mb-temporal oder Ergebnislisten.

## Integration und tatsächliche lokale Abnahme

Aktuelle Main-Basis: 50d90199a1a7a4bb9a417e049b6eff98a14ecd52. Sie wurde mit einem
echten Merge übernommen; der vorherige eigene Branch wurde nicht umgeschrieben.
Claudes unveränderte JS-/Temporal-Quellen sind bytegleich mit Main. Dessen
Temporal-PR #179 hat 34 erfolgreiche CI-Checks; das ist die CI der übernommenen
Basis und keine Behauptung über die noch nicht gestartete CI dieses PRs.

Auf integrierter Basis bestanden: strenges Fuzz-Clippy über alle Ziele mit
-D warnings; vollständige Fuzz-Library mit 176 Tests. Neu gebautes js-runtime-
ASAN-Ziel mit __asan_init-Nachweis, Seed 1 und 30 Sekunden: 853 Ausführungen,
297 MiB Spitzen-RSS, kein Fund in diesem begrenzten Lauf. Zuvor waren auf der
ursprünglichen Basis alle 169 Fuzz-Tests, beide Formatprüfungen, sieben Python-
Tests und der dortige ASAN-Lauf bestanden. Der anfänglich volle Cloud-Speicher
wurde ausschließlich durch Entfernen regenerierbarer Inkrementalcaches behoben;
keine Prüfung und kein Sanitizer wurde deaktiviert.

Die geänderte Datei liegt im getrennten Fuzz-Workspace; nativer Browsercode
bleibt unverändert. Der gemeinsame lokale JS-/Temporal-Integrationsnachlauf
wird mit der Overload-Stufe dokumentiert. Der Veröffentlichungskommitt erhält
zusätzlich einen frischen CRLF-Checkout mit beiden Formatprüfungen, sechs LF-
Tabellen und den betroffenen Array-Modelltests; veröffentlicht wird erst nach
diesem Nachweis. Rohlogs und Artefakte bleiben nach SECURITY.md privat.

## Für README und Stand

Reine Wartung des unabhängigen Array-Fuzzmodells für Rust 1.100.1. Keine neue
Webfunktion, keine geänderte Test262-Quote und kein Meilensteinabschluss.
