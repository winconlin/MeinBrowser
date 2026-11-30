# Vorbereiteter Minimalfix für Fuzz-Clippy

## Ausgangspunkt und Freigabe

Der zusätzliche strenge Fuzz-Clippy-Lauf unter Rust 1.100.1 meldete auf
unverändertem Main einen `needless_range_loop` in `fuzz/src/runtime/arrays.rs`.
Matthias hat am 30.11.2026 ausdrücklich den vorbereiteten Minimalpatch auf einem
eigenen Codex-Branch erlaubt; die sonstige JS-/Temporal-Zuständigkeit bleibt bei Claude.

## Änderung und Erhalt der Erwartungen

`Model::own` ist ein festes `[Option<Property>; KEYS]`. Die Schleife durchläuft
nun `model.own.iter().enumerate()` statt `0..KEYS` und bezieht den erwarteten
Eintrag direkt aus dem Iterator. Länge, Reihenfolge, Schlüssel und Prüfungen
bleiben identisch. Keine Assertion, kein erwarteter Wert, kein Seed und keine
JS-Laufzeitdatei wird geändert; es gibt keine Lint-Unterdrückung.

## Abnahme und Veröffentlichung

Lokal unter Rust 1.100.1 bestanden: strenges Fuzz-Clippy über alle Ziele mit
-D warnings; vollständige Fuzz-Library (169 Tests); beide Formatprüfungen;
sieben Python-Läufertests. Das unveränderte ASAN-Ziel js-runtime wurde neu gebaut,
__asan_init nachgewiesen und 30 Sekunden mit Seed 1 geprüft: 869 Ausführungen,
275 MiB Spitzen-RSS, kein Fund in diesem begrenzten Lauf. Der erste ASAN-Build
scheiterte an vollem Cloud-Speicher; nach Entfernen regenerierbarer
Inkrementaldateien bestanden Neubau und Lauf ohne Änderung der Prüfkonfiguration.
Native Workspace-Prüfungen, Plattform-CI und Veröffentlichung werden hier nicht
als erledigt ausgegeben. Der
betroffene Modus bleibt im bestehenden `js-runtime`-ASAN-Ziel und der gesamten
Fuzz-Library enthalten. Rohlogs und Artefakte bleiben gemäß SECURITY.md privat.
Der PR wartet gegebenenfalls auf einen freien Platz unter höchstens zwei offenen
Codex-PRs; Matthias mergt. Dies ändert keine Webfunktion und keine Test262-Quote.

## Für README und Stand

Reine Wartung des unabhängigen Array-Fuzzmodells: Iterator statt Indexschleife,
keine neue Funktion und keine geänderte Konformitätsaussage.
