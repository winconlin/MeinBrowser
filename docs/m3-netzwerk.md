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

## B1 – ECDSA-Verifikation

`Provider::ecdsa_verify` prüft P-256 und P-384 mit SHA-256, SHA-384
oder SHA-512. Der Schlüssel ist ein unkomprimierter SEC1-Punkt, die Signatur
besteht aus r und s mit je 32 bzw. 48 Bytes in Netzwerkreihenfolge.
Die strenge DER-Dekodierung der beiden INTEGER folgt in B2a. Welche
Kombination ein Protokoll zulässt, muss dessen Aufrufer prüfen.

Die Implementierung prüft die Koordinaten vor der Feldrechnung und die
Kurvengleichung vor der Skalarmultiplikation. Beide Kurven haben Kofaktor
eins. Der Fernpunkt ist weder als Schlüssel noch als Ergebnis zulässig.
Die Laufzeit hängt von öffentlichen Werten ab, insbesondere bei Reduktionen,
Skalarbits und Sonderfällen der Punktaddition. Die Routinen bleiben privat
und sind für geheime Skalare ungeeignet.

`cargo run --locked -p testdata` lädt aus der unten genannten pyca-Revision
die CAVP-Datei `asymmetric/ECDSA/FIPS_186-3/SigVer.rsp`. Der Test
`cargo test --locked --release -p mb-crypto` prüft sechs Gruppen mit jeweils
drei gültigen und zwölf ungültigen Fällen sowie zusätzliche Grenzfälle.
Das Fuzz-Ziel `ecdsa` setzt ausschließlich im Test d und k auf eins.
Für beliebige Nachrichten bis 4096 Bytes ergibt sich dadurch Q = G,
r = G.x und s = (Hash + r) mod n. Das Orakel rechnet byteweise ohne die
Feld- und Punktoperationen des Anbieters. Der Hash kommt aus dem separat
geprüften Anbieter. Ein s von null muss stets scheitern.
Das externe Audit vor einer öffentlichen Freigabe steht aus.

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

## Arbeitsstand der Offline-Protokolle

Die neuen Module sind über `cargo run --locked -p testdata` und
`cargo test --locked --release -p mb-crypto -p mb-net` prüfbar.
Browser und Tests im Haupt-Workspace benötigen keine fremden Rust-Pakete.

### Weitere Verfahren aus B1

- RSA prüft öffentliche ungerade Moduli mit 2048 bis 8192 Bits und ungeraden
  Exponenten von 3 bis 2³²−1. PKCS#1 v1.5 erwartet das vollständige DER-DigestInfo.
  PSS verwendet MGF1 mit dem Nachrichtenhash und expliziter Salzlänge.
  Die beiden CAVP-Dateien SigVer15 und SigVerPSS aus pyca liefern für SHA-2
  zusammen 324 Fälle. Eigene Fälle prüfen auch die TLS-Salzlänge.
- Reines Ed25519 prüft S < L, die kanonische Kodierung, die Untergruppe
  des öffentlichen Schlüssels und die unskalierte Verifikationsgleichung.
  Die 1024 Fälle aus `Ed25519/sign.input` ergänzen Tests gegen kleine Ordnungen.
  RSA und Ed25519 verzweigen bei der Verifikation nach öffentlichen Werten.
  Sie eignen sich in dieser Form weder zum Signieren noch zur Entschlüsselung.
- ChaCha20-Poly1305 verwendet 96-Bit-Nonces und vollständige Tags.
  Der Aufrufer garantiert die Einmaligkeit der Nonce je Schlüssel.
  Die 66 Fälle aus `ChaCha20Poly1305/boringssl.txt` umfassen das RFC-Beispiel.
  Schleifen und Speicherzugriffe hängen von öffentlichen Größen ab.
  Beim Öffnen bleibt der Puffer bis zur erfolgreichen Tagprüfung unverändert.
- ML-KEM-768 nutzt die interne Keccak-Permutation für SHA3 und SHAKE.
  Die ACVP-Dateien `ML-KEM-keyGen-FIPS203` und `ML-KEM-encapDecap-FIPS203`
  prüfen 80 Fälle einschließlich beider Schlüsselprüfungen. Der Aufrufer
  stellt unabhängige frische Zufallsbytes bereit und löscht eigene geheime
  Puffer. Das Sampling der öffentlichen Matrix hat variable Laufzeit.
  Die Auswahl des Ersatzgeheimnisses erfolgt byteweise mit einer Maske.
  Die Reduktionen verwenden konstante Divisoren. Das Verhalten des erzeugten
  Maschinencodes ist separat zu untersuchen.

Die Angaben zur Laufzeit beschreiben den Quelltext. Statistische Messungen,
Architekturprüfungen und das unabhängige Audit stehen aus.

### B2a bis B2c

DER begrenzt Eingaben auf 1 MiB, Tiefe auf 24 und Elemente auf 16.384.
Das Profil akzeptiert einoktettige Tags. Für Zertifikate gelten 64 KiB,
64 Erweiterungen, acht Kettenglieder, 32 Kandidaten und 512 explizite Anker.
Eine Signaturprüfung kostet 100.000 Budgetschritte. Zeit ist UTC als
YYYYMMDDhhmmss. Die geordnete Kette enthält den Anker nicht.
Alternativ sucht `verify_path` per Breitensuche ab dem ersten Zertifikat.
Dabei gelten alle weiteren übermittelten Zertifikate als unbestätigt.
Die Suche prüft Duplikate vor der Signatur und beendet Zyklen über
bereits erreichte Zertifikate. TLS begrenzt die übermittelte Liste
zusätzlich auf acht Einträge. Die Prüfung
vergleicht Ausstellernamen byteweise, prüft Gültigkeit, Basic Constraints,
Pfadlänge, Schlüsselverwendung, Server-EKU und SAN. DNS-Namen müssen als
ASCII-A-Labels vorliegen. Wildcards ersetzen genau das linke Label.
IP-Adressen werden binär verglichen. Unbekannte kritische Erweiterungen
und nicht unterstützte Namensbeschränkungen führen zur Ablehnung.
Als Zertifikatssignaturen werden Ed25519, ECDSA mit SHA-2, RSA mit
PKCS#1 v1.5 und RSA-PSS mit gleichartigem MGF1-Hash geprüft.
Es fehlen umfassende Namensnormalisierung, Zertifikatsrichtlinien,
Widerruf und CT.

HTTP/1.1 schreibt GET und HEAD und liest Antworten einschließlich 1xx,
Content-Length, Verbindungsende und chunked. Grenzen sind 8 KiB pro Zeile,
64 KiB für Kopfzeilen, 128 Felder pro Antwort und 8 KiB Trailer.
Der Aufrufer setzt Eingabe- und Ausgabelimit getrennt und verwirft nach
Fehlern bereits empfangene Teile. Chunk-Erweiterungen werden syntaktisch geprüft und verworfen. Inhaltskodierungen
außer identity werden derzeit abgelehnt.

DNS unterstützt A, AAAA, CNAME, NS und PTR. Es gelten 65.535 Bytes,
512 Einträge, 32 Zeigersprünge, 63 Bytes pro Label und 255 pro Name.
Nur bereits bekannte Labelgrenzen sind Zeigerziele. Der Schreiber erzeugt
unkomprimierte Namen und lehnt unbekannte RDATA wegen möglicher Offsets ab.

### B3

`tls13::Client` arbeitet ohne Sockets mit TLS_AES_128_GCM_SHA256 und
je einem angebotenen Schlüsselaustausch. Für X25519MLKEM768 (0x11ec)
steht der ML-KEM-Anteil vor dem X25519-Anteil, auch im gemeinsamen Geheimnis.
Die Grenzen umfassen 16 KiB Klartext, 16.640 Bytes verschlüsselten Record,
256 KiB pro Handshake-Nachricht und 512 KiB Transkript. Ausstehende Ausgabe
oder ungelesener Klartext stoppen die Eingabe. Vor dem Server-Finished
kann der Aufrufer keine Anwendungsdaten senden. Fehler beenden den Empfang.
HelloRetryRequest, Wiederaufnahme, Clientzertifikate, KeyUpdate und TLS 1.2
sind noch offen. Die Tests ersetzen keine Freigabe für öffentliche Server.

Die Schlüsselwerte aus RFC 8448 §3 wurden mit den RFC-Tests von
[s2n-tls](https://github.com/aws/s2n-tls/tree/0fc5c501efaa99055fcb31367a13009934f3474e/tests/unit)
abgeglichen. Die vollständigen Offline-Transkripte sind eigene Fälle.
Unter `crates/mb-net/tests/certs` erzeugt `generate.py` die lokale Testkette,
danach erzeugt `transcript.py` die Nachrichten mit Python cryptography 50.
Nur zur Neuerzeugung ist dieses Werkzeug nötig. Für reproduzierbare Ergebnisse
bleibt der zufällig erzeugte ML-KEM-Chiffretext in `encapsulation.bin`.
Die Tests prüfen beide Gruppen byteweise, den Wechsel der Verkehrsschlüssel,
Anwendungsdaten, close_notify, fehlende Anker und Manipulationen am ServerHello,
am Authentifizierungstag und am Finished innerhalb eines gültigen Records.

### B4 – lokale Sockets

`mb_platform::network::Reactor` verwaltet TCP- und UDP-Sockets mit
nicht blockierendem Verbindungsaufbau für TCP. Linux verwendet epoll,
macOS kqueue mit kevent64. Die Unix-Module sind für x86-64 und AArch64
eingeschaltet. BSD steht aus. Unter Windows meldet IOCP vollständige
oder teilweise abgeschlossene Aufträge für TCP und verbundenes UDP.
Bis zu 256 ausstehende Aufträge besitzen jeweils höchstens 64 KiB Daten.
Die Verbindung selbst wird unter Windows noch synchron mit einer Frist
aufgebaut. Die API dort arbeitet mit Aufträgen statt Bereitschaftsmeldungen.
Die macOS- und Windows-Varianten brauchen noch native Tests.

Unter Unix aktiviert nach einer Benachrichtigung der Aufrufer die gewünschte
Richtung mit `rearm`. Beim Verbindungsaufbau prüft er über `take_error`
den Abschluss. `wait` nimmt eine absolute Frist entgegen. Eine zweite
Ausführungseinheit kann die Schleife mit `Cancel` über ein lokales
Socketpaar wecken. Der Abbruch beendet die ganze Schleife.
Die Netzwerkprotokolle selbst brauchen keine FFI.

Die lokalen Tests nutzen Loopback mit dynamischen Ports. Der Test
`https_loopback` in `mb-net` spielt für beide Gruppen eine festgelegte
Serverfolge ab und prüft die verschlüsselte HTTP-Anfrage bytegenau.
Die Antwort geht durch den HTTP-Parser. Eine weitere Prüfung mit
OpenSSL 3.5.8 über Speicherpuffer lief lokal unter Linux. Diese Prüfung
ist von der reproduzierbaren Testfolge im Repository getrennt.

### B5 – Resolver und einzelner HTTP-Austausch

`Resolver::system` bezieht bis zu acht Nameserver aus der Unix-Konfiguration
bzw. unter Windows aus GetNetworkParams (nur IPv4-Server). Die Auflösung
nutzt zufällige Transaktionsnummern und verbundene UDP-Sockets. Bei gesetztem
TC-Bit und passender Frage wiederholt sie die Abfrage über TCP. Nur passende
IN-Antworten für den angefragten Namen und höchstens acht CNAME-Schritte
führen zu Adressen. Auf 64 Adressen pro Antwort begrenzt. Suchdomänen,
Split-DNS, DNSSEC, DoH und ein Resolvercache sind noch offen.

`client::execute` arbeitet auf einem I/O-Faden mit absoluter Frist und
gemeinsamem Budget. Es führt einen GET- oder HEAD-Austausch aus.
Die Adresse kommt aus dem Resolver. Der Hostname bleibt für Host, SNI
und Zertifikatsprüfung erhalten. HTTPS wird nie nach einem Fehler auf
HTTP zurückgestuft. TLS erwartet einen DNS-Namen. Für HTTP sind auch
IP-Literale möglich. Der Aufrufer setzt UTC-Zeit und Körperlimit.
Die Ausgabe wird bis zum vollständigen Empfang zurückgehalten.
Das ist noch keine Fetch- oder Navigationsschnittstelle.

Die einzige Ankerquelle ist das System. Linux liest das CA-Bündel der
Distribution, macOS verwendet SecTrustCopyAnchorCertificates und Windows
liest ROOT abzüglich der in Disallowed enthaltenen Zertifikate.
Kein eigenes Ersatzbündel. Nicht unterstützte Anker werden ausgelassen.
Wenn kein geeigneter Anker verfügbar ist, scheitert HTTPS. Der Import
allein bildet noch nicht sämtliche plattformspezifischen Vertrauensregeln,
Verwendungsbeschränkungen und Ausnahmen ab. Die Prüfung nativer
Vertrauensentscheidungen ist vor öffentlicher Navigation erforderlich.

Reproduzierbare lokale Prüfungen mit
`cargo test --locked -p mb-net -p mb-platform -p mb-crypto --release`
umfassen falsche DNS-IDs, UDP, TCP-Fallback, CNAME, DNS bis zur
HTTP-Antwort mit Chunk-Erweiterung sowie zwei verschlüsselte Austausche.
Der TLS-Test injiziert seine Anker nur im Testaufbau. Es werden weder
öffentliche Resolver kontaktiert noch Systemanker verändert.

### B5 – Partitionierung und lokale Testseiten

Die vier freigegebenen Bausteine verwenden als Schlüssel die oberste
Website mit Schema und registrierbarer Domain. Die eingefrorene
[Public Suffix List](../data/public-suffix/HERKUNFT.md) enthält auch
private Regeln. IP-Literale bleiben getrennt. Alle Speicher sind flüchtig.

- `cookies::Jar` verarbeitet einzelne Set-Cookie-Felder für Unterressourcen.
  Berücksichtigt werden unter anderem Domain, Pfad, Secure, HttpOnly,
  Max-Age und Expires. Im websiteübergreifenden Fall ist SameSite=None
  mit Secure erforderlich. Das Modell unterscheidet keine Navigation mit
  Lax-Ausnahme. Es gibt höchstens 180 Einträge pro Partition und 3000 insgesamt.
- Der lokale GET-Cache speichert bis zu 32 Antworten mit Status 200 und
  explizitem max-age, jeweils bis zu 1 MiB Nutzdaten. Age verkürzt die
  Frist. Anfragen mit Cookies umgehen den Cache. Antworten mit Set-Cookie,
  Vary, no-cache oder no-store werden nicht aufgenommen. Datumsbasierte
  Altersberechnung, Revalidierung und vollständiges RFC 9111 stehen aus.
- `policy::Hsts` behandelt max-age und includeSubDomains für Domainnamen.
  Der Aufrufer darf Einträge erst nach verifiziertem TLS übernehmen.
  Loopback-HTTP lernt keine HSTS-Regeln. Die Anbindung an HTTPS und eine
  Entscheidung zur Vorabliste stehen aus.
- `fetch::Local` erlaubt HTTP auf 127.0.0.1 oder [::1] mit festem Ursprung
  und ohne DNS. Maximal 20 Weiterleitungen teilen sich fünf Sekunden
  und ein Arbeitsbudget. Jeder Schritt prüft den Ursprung und ermittelt
  die Cookies erneut. `mb_web::local_http` stellt pro Testseite einen
  eigenen Abruf bereit. Die Seitenschnittstelle gibt nur Bytes zurück.
  Sie verwirft Ergebnisse mit geänderter Basis-URL. Die Browseroberfläche
  bleibt auf lokale Dateien beschränkt.

### Skripte auf lokalen HTTP-Seiten

`mb_web::load_local_with_scripts(url, bytes, scripting)` verbindet den
Abruf und das Dokument mit derselben flüchtigen Cookie-Verwaltung.
Jeder Aufruf erzeugt eine eigene Sitzung. Für `document.cookie` gilt die
URL des aktiven Dokuments unabhängig von `<base>`. Der Zugriff ist auf
den freigegebenen Loopback-Ursprung beschränkt. Ein Skript darf
HttpOnly-Cookies weder lesen noch anlegen, ersetzen oder löschen.
HTTP sendet passende HttpOnly-Cookies weiterhin an den Server.

Die reine Ladefunktion `mb_web::local_http` liefert nur Bytes. Bei
`Page::load_with_scripts` mit einem beliebigen Ladecallback und bei
Dokumenten ohne aktiven Browsing-Kontext liefert der Getter eine leere
Zeichenkette. Schreibversuche bleiben dort ohne Wirkung.

### Lokales JavaScript-Fetch

Auf den mit `load_local_with_scripts` geladenen Seiten löst `fetch(url)`
relative URLs gegen die Dokumentbasis auf. Nur ein GET zum selben
Loopback-Ursprung ist erlaubt. Die Prüfung umfasst auch Weiterleitungen.
Fremde Ursprünge, eingebettete Zugangsdaten, nicht unterstützte Optionen
und Netzwerkfehler führen zu einer Promise-Ablehnung mit TypeError.
HTTP-Fehler wie 404 liefern eine Response mit `ok === false`.

Die Response stellt `status`, `ok`, `url`, `redirected`, `bodyUsed`,
`text()` und `json()` bereit. Der Inhalt wird einmal als UTF-8 gelesen.
Die JSON-Auswertung verwendet den Parser der Engine. Skriptanfragen
teilen sich den Cookie-Speicher, den Cache und das Bytebudget der Seite.
Pro Skripthost sind 32 Anfragen mit jeweils bis zu 1 MiB Antwortinhalt
zugelassen. Die lokale I/O blockiert den aufrufenden Thread während
des Abrufs. Promise-Reaktionen laufen als Jobs. Asynchrone I/O,
Abbruchsignale, Request-Optionen, Header-API und Streams stehen aus.

Der Test `dom_tests::network::script_fetch` startet einen Loopback-Server
und prüft unter anderem die Reihenfolge der Promise-Reaktionen, relative
Weiterleitungen, Cookies, JSON, einmaliges Lesen, 404 und gesperrte Ziele.

### Lokale Messung

Nach `cargo run --locked -p testdata` führt
`cargo test --locked -p mb-web dom_tests::network` einen lokalen
HTTP-Test mit HTML, externem Skript und HttpOnly-Cookie sowie die
folgenden Tabellen aus dem gepinnten WPT-Bestand aus.

| Tabellen | Übereinstimmungen |
| --- | ---: |
| cookies/attributes (max-age, expires, invalid, path, secure.https), name/name und value/value | 131 von 132 |
| document.cookie über cookies/attributes/expires.html | 12 von 12 |
| document.cookie über cookies/attributes/attributes-ctl.sub.html | 429 von 429 |
| fetch/nosniff/resources/x-content-type-options.json | 15 von 15 |
| fetch/api/cors/resources/not-cors-safelisted.json | 11 von 11 |

Für die beiden DOM-Reihen führt mb-js die eingebetteten Skripte der
WPT-Dateien aus. Ein lokaler Testtreiber ersetzt die Serverfunktionen,
prüft das Ergebnis über `document.cookie` und löscht Cookies zwischen
den Fällen. Die Testzeit ist der 1. Januar 2026, weil die Daten 2027
als Zukunft voraussetzen. Die 429 Fälle prüfen 13 Attributvarianten
mit jeweils 33 Steuerzeichen.

Für die HTTP-Reihe wertet der Test die JavaScript-Arrays mit mb-js aus und übergibt die
Felder direkt an die Cookie-Verwaltung. Der Fall mit nacktem LF nach
`test=13` erwartet den Wert vor dem Zeilenumbruch. Der Parser verwirft
das Feld. Der Test prüft diese Abweichung ausdrücklich. Die Fetch-Tabellen
testen einzelne Headerregeln. Die Ergebnisse sind keine Messung des
vollständigen WPT-Harness oder der Fetch-API.

### Noch offen für die M3-Abnahme

Testzertifikate und Testzufallswerte dürfen nicht als Konfiguration für
externe Verbindungen dienen. Für Zufallsbytes steht
`mb_platform::secure_random` über getentropy bzw. BCryptGenRandom bereit.
Offen sind insbesondere Widerruf, CT, TLS 1.2, die Sicherheitsprüfung
vor öffentlicher Navigation, HTTPS-Seiten, vollständiges Skript-`fetch()`,
CORS und vollständige WPT-Läufe mit Server und testharness.js.
