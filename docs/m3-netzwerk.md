# M3 – Netzwerk und Kryptografie

M3 läuft parallel zu M2. Die Abnahme aus [Architektur §12](architektur.md#12-roadmap-und-meilensteine) verlangt, dass der Browser beliebige HTTPS-Seiten lädt und WPT-Bereiche für Fetch und Cookies misst. Die ersten Pakete sind ohne Sockets und ohne Änderungen an der Seitenpipeline prüfbar.

## Reihenfolge

| Paket | Ort und Ergebnis | Prüfung |
| --- | --- | --- |
| B0 | Dieser Plan und die gemeinsame Reihenfolge bis M5 | Entscheidungen unten mit Matthias klären, während B1 beginnt |
| B1 | `mb-crypto`, je Verfahren ein PR hinter `Provider`. Zuerst SHA-384 und SHA-512 (FIPS 180-4), HMAC (FIPS 198-1), HKDF (RFC 5869), AES-128/256 (FIPS 197) mit GCM (SP 800-38D), X25519 (RFC 7748). Danach ECDSA-Verifikation mit P-256 und P-384 (FIPS 186-5), RSA-Verifikation mit PKCS#1 v1.5 und PSS (RFC 8017), ChaCha20-Poly1305 (RFC 8439), Ed25519-Verifikation (RFC 8032) und ML-KEM-768 (FIPS 203) | Offizielle Vektoren, Fuzzing gegen unabhängige Erwartungen und je Verfahren dokumentierte Untersuchung der konstanten Laufzeit |
| B2a | Zuerst in `mb-net` Module für DER (ITU-T X.690, 02/2021) und X.509 (RFC 5280), danach Zertifikatspfad und Prüfung des Dienstnamens (RFC 9525) | Gültige und ungültige Ketten mit vorgegebener Zeit und Vertrauensankern, Fälle für die Namensprüfung, getrennte Fuzz-Ziele für Parser |
| B2b | In `mb-net` HTTP/1.1 als Zustandsautomat (RFC 9112 und RFC 9110), einschließlich `chunked`, und Anschluss für Inhaltskodierungen. gzip, Brotli und zstd kommen aus Spur C. Solange ein Dekoder fehlt, meldet der Automat die Kodierung als nicht unterstützt | Geteilte Eingaben, Schreib-/Lese-Rundweg, Nachrichtenrahmen und begrenzte Dekodierung |
| B2c | In `mb-net` DNS-Nachrichten lesen und schreiben (RFC 1035, AAAA nach RFC 3596), einschließlich Kompressionszeigern | Rundweg, begrenzte Namensauflösung innerhalb einer Nachricht und unabhängige Fuzz-Prüfung |
| B3 | In `mb-net` ein TLS-1.3-Client (RFC 8446) als Zustandsautomat mit Eingabe- und Ausgabepuffern. X25519 und X25519MLKEM768 mit der zum Implementierungszeitpunkt festgelegten IETF-Fassung. Kryptografie und Zertifikatspfad aus B1 und B2a | Offline gegen RFC 8448, einschließlich Schlüsselableitung und Transkripten. Eigene Tests für die hybride Gruppe und Negativfälle |
| B4 | In `mb-platform` Sockets und Ereignisschicht nach Entscheidung 4 | Lokale Gegenstellen auf dynamisch zugeteilten Ports, Abbruch, Fristen, Leerlauf ohne Abfrageschleife und plattformspezifische Prüfungen |
| B5 | Nach Einzelabstimmung folgen Resolver mit Systemkonfiguration, HTTP-Client über TLS, Cookies (RFC 6265 und festgelegte Fassung von 6265bis), Cache (RFC 9111), HSTS (RFC 6797), gemeinsamer Fetch-Zustandsautomat. HTTPS-Seiten, Skript-`fetch()` und WPT folgen als getrennte Integrationen | Ende-zu-Ende mit lokalen Gegenstellen, danach die vereinbarten Fetch- und Cookie-WPT |

## Quellen für die Tests

`tools/testdata` bezieht die vorhandenen Sammlungen in festen Versionen. Die passenden Pfade werden je Paket geprüft und ergänzt.

- [NIST ACVP-Server](https://github.com/usnistgov/ACVP-Server/tree/975de31eb83d87039ec88934fdc47d8c312b892d/gen-val/json-files), Commit `975de31eb83d87039ec88934fdc47d8c312b892d`. Quelle für ACVP-Vektoren und erwartete Ergebnisse.
- [pyca/cryptography](https://github.com/pyca/cryptography/tree/c88018cf64d96aa0f6c8f2c8d710db5e5b5e9c8b/vectors), Commit `c88018cf64d96aa0f6c8f2c8d710db5e5b5e9c8b`. Darin liegen unter anderem die CAVP-Antwortdateien zur SHA-2-Familie.
- [Go](https://github.com/golang/go/tree/0d37007fda071631fbcb520b99c85a8e4c93108a/src/compress), Commit `0d37007fda071631fbcb520b99c85a8e4c93108a`. Die vorhandene Sammlung dient als erste Anlaufstelle für Kompressionsdateien, einschließlich gzip für C1.
- [Web Platform Tests](https://github.com/web-platform-tests/wpt/tree/c7902c0b13fb010a78126eb9d951e1f22c421013), Commit `c7902c0b13fb010a78126eb9d951e1f22c421013`. Dieser Stand ist die Ausgangsbasis für die spätere Auswahl der Fetch- und Cookie-Tests mit Claude.
- Die Beispiele aus den oben genannten Normen sind über deren Ausgabe oder RFC-Nummer festgelegt, insbesondere [RFC 8448](https://www.rfc-editor.org/rfc/rfc8448) für TLS 1.3. Für X.509-Pfade und HTTP-/DNS-Rahmen kommen kleine eigene Testfälle mit expliziten Erwartungen hinzu. Über eine neue externe Negativtest-Sammlung entscheidet Punkt 2.

## Grenzen

- Parser und Protokollautomaten berechnen Offsets und Längen geprüft und geben Formatfehler, unvollständige Eingaben und erschöpfte Budgets getrennt zurück. `mb_base::Budget` begrenzt Arbeit. Größen für Eingabe, Puffer und dekodierte Ausgabe sind getrennte Grenzen.
- DER begrenzt Tiefe, Länge und Anzahl der Elemente. Die Pfadsuche begrenzt Kettenlänge und Zahl der Kandidaten und führt teure Signaturprüfungen innerhalb eines Arbeitsbudgets aus. Zeit und Vertrauensanker sind explizite Eingaben.
- HTTP begrenzt Startzeile, Kopfzeilen, Trailer, gepufferte Bytes und Dekodierarbeit. Mittels `chunked` übertragene Körper werden stückweise ausgegeben. DNS begrenzt Nachricht, Einträge und Arbeit beim Folgen von Kompressionszeigern. RFC 1035 begrenzt Labels auf 63 und vollständig expandierte Namen auf 255 Oktette. [RFC 1035 §2.3.4](https://www.rfc-editor.org/rfc/rfc1035#section-2.3.4)
- TLS prüft die Record-Längen nach RFC 8446 und begrenzt zusätzlich die über Records zusammengesetzten Handshake-Nachrichten, Zertifikatsketten und Warteschlangen. Ein- und Ausgabe arbeiten mit Rückstau. Konkrete Budgets samt Grenztests werden beim jeweiligen Paket dokumentiert.
- In `mb-crypto` hängen Kontrollfluss und Speicherzugriffe bei Verfahren mit geheimen Daten nur von öffentlichen Größen ab. MACs und Tags werden in konstanter Zeit verglichen, geheime Puffer nach Gebrauch überschrieben. Das Audit aus [§4.11](architektur.md#411-netzwerk-und-kryptografie) bleibt Voraussetzung für eine öffentliche Version.

## Entscheidungen für Matthias

1. **Ort von DER und X.509.** Empfohlen sind Module in `mb-net` mit getrennten Schichten für DER, Zertifikate, Pfadprüfung und Dienstnamen. Ein eigenes Crate lohnt sich, sobald ein zweiter Nutzer eine unabhängige Schnittstelle braucht.
2. **Wycheproof als zusätzliche Testsammlung.** Empfohlen wird, die einschlägigen Dateien aus [C2SP/Wycheproof](https://github.com/C2SP/wycheproof/tree/c0cfeee0654850a5f407628a00381e6e685227cd), Commit `c0cfeee0654850a5f407628a00381e6e685227cd`, Apache-2.0, über `tools/testdata` zu beziehen. Mit den ersten Signatur- und AEAD-Negativfällen beginnen.
3. **Vertrauensanker.** Empfehlung ist, zuerst je System die vorgesehenen Systemanker über `mb-platform` zu lesen, damit lokale Vertrauensentscheidungen berücksichtigt werden. Für Systeme ohne geeignete Quelle eine gesondert freizugebende mitgelieferte Liste vorsehen, mit geklärter Herkunft, Lizenz und Aktualisierung.
4. **Sockets und Ereignisschicht.** Empfohlen sind FFI und Integrationen für `epoll`, `kqueue` und IOCP in `mb-platform`. Ein I/O-Faden im Netzwerkdienst besitzt die Sockets und setzt Fristen und Abbrüche um. Protokollzustände und Budgets liegen in `mb-net`. Die spätere Zusammenlegung von Diensten nach §3.1 bleibt damit möglich.
5. **TLS 1.2.** Empfohlen ist ein eigenes Folgepaket nach dem offline geprüften TLS-1.3-Client und vor der M3-Abnahme. Die angebotenen Verfahren und Regeln für die Versionsaushandlung vorab festlegen.
6. **Brotli-Wörterbuch für C2.** Empfohlen wird das normierte Wörterbuch aus RFC 7932, Anhang A als Datensatz unter `data/`, mit dokumentierter Herkunft, geklärter Lizenz und einem Prüfeintrag für den eigenen Generator. [RFC 7932, Anhang A](https://www.rfc-editor.org/rfc/rfc7932#appendix-A)
7. **Messung konstanter Laufzeit.** Empfohlen wird ein eigenes Rust-Werkzeug unter `tools/` mit festen und variierenden geheimen Eingaben und statistischem Vergleich gleicher Eingabelängen. Vor dem ersten Verfahren mit geheimen Schlüsseln einen Messablauf für optimierte Builds vereinbaren. Messung und Quelltextprüfung ergänzen einander.
8. **Public Suffix List und HSTS-Preload.** Empfohlen wird, beide als getrennte Datensätze mit fester Revision, Lizenz, Prüfsummen und eigenem Einlesen aufzunehmen. Updates einzeln prüfen. Für die PSL die ICANN- und PRIVATE-Bereiche erfassen, für HSTS die Herkunft der Browserliste und ihrer Metadaten vor der Übernahme klären.
9. **Zertifikatswiderruf und Certificate Transparency (§14).** Empfehlung ist, zuerst die Anforderungen an Widerruf, Ausfallverhalten und CT-Logliste samt Aktualisierung zu entscheiden. Die Schnittstelle der Pfadprüfung soll diese Prüfungen gezielt aufnehmen können.
10. **Cookie- und Cache-Partitionierung (§14).** Empfehlung ist, den Schlüssel für die oberste Website von Beginn an in den APIs vorzusehen und die Speicherung standardmäßig danach zu trennen. Details und Ausnahmen mit der Auswahl der Cookie-WPT abgleichen.
11. **Freigaben für B5.** Empfehlung ist, Resolver, HTTP-Client, Cookies, Cache, HSTS und Fetch nacheinander jeweils anhand der Schnittstelle freizugeben. Die kleine Integration in `mb-web` und `meinbrowser` und anschließend Skript-`fetch()` und die WPT-Messung mit Claude getrennt abstimmen.
