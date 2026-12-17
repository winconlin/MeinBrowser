//! Externe Testsammlungen (siehe `docs/architektur.md`, Abschnitte 10 und 11).
//!
//! Sie liegen nicht im Repository, sondern werden in genau der Version, die
//! [`SOURCES`] festlegt, mit `cargo run -p testdata` nach `target/testdata/`
//! geholt. Tests lesen sie mit [`read`].

#![forbid(unsafe_code)]

use std::path::PathBuf;

/// Eine Testsammlung: ein Git-Repository in einem festen Commit, davon nur
/// die genannten Pfade.
pub struct Source {
    /// Name des Ordners unter `target/testdata/`.
    pub name: &'static str,
    pub repository: &'static str,
    pub commit: &'static str,
    /// Muster für `git sparse-checkout` ohne Kegelmodus, mit `/` am Anfang;
    /// ein `*` steht höchstens einmal und nur im letzten Teil.
    pub paths: &'static [&'static str],
}

/// Alle Testsammlungen. Für einen neuen Stand den Commit ändern und
/// `cargo run -p testdata` ausführen.
pub const SOURCES: [Source; 11] = [
    Source {
        name: "wpt",
        repository: "https://github.com/web-platform-tests/wpt",
        commit: "c7902c0b13fb010a78126eb9d951e1f22c421013",
        // Die Tests für den HTML-Baumaufbau aus html5lib-tests werden seit
        // einiger Zeit in den WPT gepflegt.
        paths: &[
            "/html/syntax/parsing/resources/",
            "/dom/nodes/selectors.js",
            "/dom/nodes/ParentNode-querySelector-All-content.html",
            // Parsen und Serialisieren der Eigenschaften, siehe
            // `crates/mb-style/src/properties/wpt.rs`.
            "/css/css-backgrounds/parsing/",
            "/css/css-box/parsing/",
            "/css/css-cascade/parsing/",
            "/css/css-color/parsing/",
            "/css/css-display/parsing/",
            "/css/css-fonts/parsing/",
            "/css/css-inline/parsing/",
            "/css/css-lists/parsing/",
            "/css/css-logical/parsing/",
            "/css/css-sizing/parsing/",
            "/css/css-text/parsing/",
            "/css/css-text-decor/parsing/",
            "/css/css-ui/parsing/",
            "/css/css-writing-modes/parsing/",
            // `CSS.supports()`, siehe `crates/mb-style/src/supports/wpt.rs`.
            "/css/css-conditional/js/",
            // Schriften für die Tests des Schriftlesers in `mb-text`.
            "/fonts/",
            // Die Referenztests für M1 mit ihren Referenzen und Bildern,
            // siehe `tools/testrunner/m1-referenztests.txt`.
            "/css/CSS2/normal-flow/",
            "/css/CSS2/reference/",
            "/css/CSS2/support/",
            "/css/reference/",
            // Tests mit testharness.js in der Shell, siehe
            // `tools/testrunner/src/testharness.rs`.
            "/resources/testharness.js",
            "/common/gc.js",
            "/wasm/jsapi/",
            "/js/builtins/weakrefs/",
            "/import-maps/data-driven/resources/",
            // Tests mit testharness.js im Dokument, siehe
            // `tools/testrunner/src/testharness/document.rs`, und die
            // Dateien außerhalb dieser Bereiche, die sie laden.
            "/FileAPI/blob/",
            "/FileAPI/file/",
            "/custom-elements/",
            "/dom/events/",
            "/dom/nodes/",
            "/domparsing/",
            "/encoding/",
            "/html/browsers/",
            "/html/dom/reflection-*.html",
            "/html/semantics/embedded-content/the-iframe-element/",
            "/html/semantics/forms/",
            "/html/semantics/scripting-1/",
            "/html/semantics/selectors/pseudo-classes/",
            "/html/webappapis/dynamic-markup-insertion/",
            "/html/webappapis/scripting/",
            "/html/webappapis/timers/",
            "/shadow-dom/",
            "/url/",
            "/webidl/ecmascript-binding/",
            "/xhr/formdata/",
            "/FileAPI/support/Blob.js",
            "/FileAPI/support/send-file-form-helper.js",
            "/FileAPI/support/send-file-formdata-helper.js",
            "/common/blank.html",
            "/common/dispatcher/dispatcher.js",
            "/common/dummy.xhtml",
            "/common/dummy.xml",
            "/common/get-host-info.sub.js",
            "/common/media.js",
            "/common/object-association.js",
            "/common/PrefixedLocalStorage.js",
            "/common/PrefixedPostMessage.js",
            "/common/rendering-utils.js",
            "/common/sab.js",
            "/common/stringifiers.js",
            "/common/subset-tests.js",
            "/common/subset-tests-by-key.js",
            "/common/test-setting-immutable-prototype.js",
            "/common/text-plain.txt",
            "/common/utils.js",
            "/cors/support.js",
            "/css/support/parsing-testcommon.js",
            "/dom/common.js",
            "/dom/constants.js",
            "/fullscreen/trusted-click.js",
            "/html/dom/elements-*.js",
            "/html/dom/new-harness.js",
            "/html/dom/original-harness.js",
            "/html/dom/reflection.js",
            "/html/resources/common.js",
            "/html/semantics/embedded-content/resources/common.js",
            "/html/semantics/interestfor/resources/invoker-utils.js",
            "/resources/accesskey.js",
            "/resources/testdriver-actions.js",
            "/resources/testdriver-vendor.js",
            "/resources/testdriver.js",
            "/resources/webidl2/lib/webidl2.js",
            "/service-workers/service-worker/resources/test-helpers.sub.js",
            "/visual-viewport/viewport_support.js",
            "/wai-aria/scripts/aria-utils.js",
        ],
    },
    Source {
        name: "html5lib-tests",
        repository: "https://github.com/html5lib/html5lib-tests",
        commit: "c777c408b61078ea2eb4acefc2535f54dbc8b28a",
        // Die Kodierungstests prüft `crates/mb-html/src/encoding/tests.rs`.
        paths: &["/tokenizer/", "/encoding/"],
    },
    Source {
        name: "unicodetools",
        repository: "https://github.com/unicode-org/unicodetools",
        commit: "578f6c0516f5f268292ebda50b51848407a06478",
        paths: &[
            "/unicodetools/data/ucd/18.0.0/NormalizationTest.txt",
            "/unicodetools/data/ucd/18.0.0/auxiliary/LineBreakTest.txt",
            "/unicodetools/data/idna/18.0.0/IdnaTestV2.txt",
        ],
    },
    Source {
        name: "css-parsing-tests",
        repository: "https://github.com/SimonSapin/css-parsing-tests",
        commit: "203ce36bffd617db7f118c551e32794561fb273d",
        // Nur die Dateien, die zum aktuellen Entwurf von CSS Syntax passen,
        // siehe `crates/mb-css/src/tests.rs`.
        paths: &[
            "/component_value_list.json",
            "/one_component_value.json",
            "/stylesheet_bytes.json",
            "/An+B.json",
        ],
    },
    Source {
        name: "webref",
        repository: "https://github.com/w3c/webref",
        commit: "85e517c8fb6271560d09c1b550c40bcfc849f580",
        // CSS-Definitionen für mb-style und WebIDL-Fragmente für mb-webidl.
        paths: &["/ed/css/", "/ed/idl/"],
    },
    Source {
        name: "xml-conformance-suite",
        repository: "https://github.com/lddubeau/xml-conformance-suite",
        commit: "3fb4516daedd0ac736249a383733883b95fcdbb2",
        // Die XML-Testsuite des W3C mit einem flachen Katalog, siehe
        // `crates/mb-xml/src/conformance.rs`.
        paths: &["/packages/test-data/"],
    },
    Source {
        name: "go",
        repository: "https://github.com/golang/go",
        commit: "0d37007fda071631fbcb520b99c85a8e4c93108a",
        // Deflate-Daten aus Gos Kodierer, siehe `crates/mb-compress/src/tests.rs`.
        paths: &["/src/compress/flate/testdata/"],
    },
    Source {
        name: "image-png",
        repository: "https://github.com/image-rs/image-png",
        commit: "b2f10c6a7e3127d4aaf231f3eae731a33e6eb0bc",
        // PngSuite und weitere Bilder mit den Prüfsummen von image-png, siehe
        // `crates/mb-image/src/png/tests.rs`.
        paths: &[
            "/tests/pngsuite/",
            "/tests/pngsuite-extra/",
            "/tests/bugfixes/",
            "/tests/results.txt",
            "/tests/results_identity.txt",
        ],
    },
    Source {
        name: "test262",
        repository: "https://github.com/tc39/test262",
        commit: "91c70759363c46557b694792bf34a2551a7af5ba",
        // Syntax- und erste Ausführungstests in mb-js. Der Harness bleibt
        // externe Testdatei und wird nicht mit dem Browser ausgeliefert.
        paths: &[
            "/test/language/",
            "/test/annexB/language/",
            "/test/built-ins/AggregateError/",
            "/test/built-ins/Array/",
            "/test/built-ins/ArrayBuffer/",
            "/test/built-ins/ArrayIteratorPrototype/",
            "/test/built-ins/AsyncDisposableStack/",
            "/test/built-ins/AsyncFunction/",
            "/test/built-ins/AsyncGeneratorFunction/",
            "/test/built-ins/AsyncIteratorPrototype/",
            "/test/built-ins/Atomics/",
            "/test/built-ins/BigInt/",
            "/test/built-ins/Boolean/",
            "/test/built-ins/DataView/",
            "/test/built-ins/Date/",
            "/test/built-ins/DisposableStack/",
            "/test/built-ins/Error/",
            "/test/built-ins/FinalizationRegistry/",
            "/test/built-ins/Function/",
            "/test/built-ins/GeneratorFunction/",
            "/test/built-ins/Iterator/",
            "/test/built-ins/JSON/",
            "/test/built-ins/Map/",
            "/test/built-ins/MapIteratorPrototype/",
            "/test/built-ins/Math/",
            "/test/built-ins/NativeErrors/",
            "/test/built-ins/Number/",
            "/test/built-ins/Object/",
            "/test/built-ins/Promise/",
            "/test/built-ins/Proxy/",
            "/test/built-ins/Reflect/",
            "/test/built-ins/RegExp/",
            "/test/built-ins/RegExpStringIteratorPrototype/",
            "/test/built-ins/Set/",
            "/test/built-ins/SetIteratorPrototype/",
            "/test/built-ins/SharedArrayBuffer/",
            "/test/built-ins/String/",
            "/test/built-ins/StringIteratorPrototype/",
            "/test/built-ins/SuppressedError/",
            "/test/built-ins/Symbol/",
            "/test/built-ins/Temporal/",
            "/test/built-ins/TypedArray/",
            "/test/built-ins/TypedArrayConstructors/",
            "/test/built-ins/Uint8Array/",
            "/test/built-ins/WeakMap/",
            "/test/built-ins/WeakRef/",
            "/test/built-ins/WeakSet/",
            "/test/built-ins/decodeURI/",
            "/test/built-ins/decodeURIComponent/",
            "/test/built-ins/encodeURI/",
            "/test/built-ins/encodeURIComponent/",
            "/test/built-ins/eval/",
            "/test/built-ins/isFinite/",
            "/test/built-ins/isNaN/",
            "/test/built-ins/parseFloat/",
            "/test/built-ins/parseInt/",
            "/test/annexB/built-ins/Date/",
            "/test/annexB/built-ins/Function/",
            "/test/annexB/built-ins/Object/",
            "/test/annexB/built-ins/RegExp/",
            "/test/annexB/built-ins/String/",
            "/features.txt",
            "/harness/",
            "/INTERPRETING.md",
        ],
    },
    Source {
        name: "acvp-server",
        repository: "https://github.com/usnistgov/ACVP-Server",
        commit: "975de31eb83d87039ec88934fdc47d8c312b892d",
        // Testvektoren des NIST für die Kryptografie in `mb-crypto`, je
        // Verfahren Aufgaben und Antworten in einer Datei, siehe
        // `crates/mb-crypto/src/sha256/tests.rs`.
        paths: &[
            "/gen-val/json-files/SHA2-256-1.0/internalProjection.json",
            "/gen-val/json-files/SHA2-384-1.0/internalProjection.json",
            "/gen-val/json-files/SHA2-512-1.0/internalProjection.json",
            "/gen-val/json-files/HMAC-SHA2-256-1.0/internalProjection.json",
            "/gen-val/json-files/HMAC-SHA2-384-1.0/internalProjection.json",
            "/gen-val/json-files/HMAC-SHA2-512-1.0/internalProjection.json",
            "/gen-val/json-files/KDA-HKDF-Sp800-56Cr1/internalProjection.json",
            "/gen-val/json-files/ACVP-AES-ECB-1.0/internalProjection.json",
            "/gen-val/json-files/ACVP-AES-GCM-1.0/internalProjection.json",
            "/gen-val/json-files/XECDH-SSC-RFC7748/internalProjection.json",
            "/gen-val/json-files/XECDH-keyGen-RFC7748/internalProjection.json",
            "/gen-val/json-files/XECDH-keyVer-RFC7748/internalProjection.json",
            "/gen-val/json-files/ECDSA-SigVer-FIPS186-5/internalProjection.json",
        ],
    },
    Source {
        name: "pyca-cryptography",
        repository: "https://github.com/pyca/cryptography",
        commit: "c88018cf64d96aa0f6c8f2c8d710db5e5b5e9c8b",
        // Die älteren Testvektoren des NIST (CAVP) für `mb-crypto`, wie das
        // NIST sie als Antwortdateien veröffentlicht hat.
        paths: &[
            "/vectors/cryptography_vectors/hashes/SHA2/SHA256ShortMsg.rsp",
            "/vectors/cryptography_vectors/hashes/SHA2/SHA256LongMsg.rsp",
            "/vectors/cryptography_vectors/hashes/SHA2/SHA256Monte.rsp",
            "/vectors/cryptography_vectors/hashes/SHA2/SHA384ShortMsg.rsp",
            "/vectors/cryptography_vectors/hashes/SHA2/SHA384LongMsg.rsp",
            "/vectors/cryptography_vectors/hashes/SHA2/SHA384Monte.rsp",
            "/vectors/cryptography_vectors/hashes/SHA2/SHA512ShortMsg.rsp",
            "/vectors/cryptography_vectors/hashes/SHA2/SHA512LongMsg.rsp",
            "/vectors/cryptography_vectors/hashes/SHA2/SHA512Monte.rsp",
            "/vectors/cryptography_vectors/HMAC/rfc-4231-sha256.txt",
            "/vectors/cryptography_vectors/HMAC/rfc-4231-sha384.txt",
            "/vectors/cryptography_vectors/HMAC/rfc-4231-sha512.txt",
            "/vectors/cryptography_vectors/KDF/rfc-5869-HKDF-SHA256.txt",
            "/vectors/cryptography_vectors/KDF/hkdf-generated.txt",
            "/vectors/cryptography_vectors/ciphers/AES/ECB/ECBGFSbox128.rsp",
            "/vectors/cryptography_vectors/ciphers/AES/ECB/ECBKeySbox256.rsp",
            "/vectors/cryptography_vectors/ciphers/AES/GCM/gcmEncryptExtIV128.rsp",
            "/vectors/cryptography_vectors/ciphers/AES/GCM/gcmEncryptExtIV256.rsp",
            "/vectors/cryptography_vectors/ciphers/AES/GCM/gcmDecrypt128.rsp",
            "/vectors/cryptography_vectors/ciphers/AES/GCM/gcmDecrypt256.rsp",
            "/vectors/cryptography_vectors/asymmetric/X25519/rfc7748.txt",
            "/vectors/cryptography_vectors/asymmetric/ECDSA/FIPS_186-3/SigVer.rsp",
        ],
    },
];

/// Der Ordner `target/testdata/` im Workspace, unabhängig von
/// `CARGO_TARGET_DIR`.
pub fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("target")
        .join("testdata")
}

/// Die Namen der Dateien mit der Endung `extension` in einem Ordner einer
/// Testsammlung, sortiert, zum Beispiel
/// `files("html5lib-tests", "tokenizer", "test")`.
pub fn files(source: &str, directory: &str, extension: &str) -> Vec<String> {
    let path = root().join(source).join(directory);
    let entries = match std::fs::read_dir(&path) {
        Ok(entries) => entries,
        Err(error) => panic!(
            "Externe Testdaten fehlen ({}: {error}). Bitte `cargo run -p testdata` ausführen.",
            path.display()
        ),
    };
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|found| found == extension))
        .filter_map(|path| path.file_name()?.to_str().map(str::to_owned))
        .collect();
    names.sort();
    names
}

/// Liest eine Datei einer Testsammlung, zum Beispiel
/// `read("wpt", "url/resources/urltestdata.json")`. Fehlt sie, endet der
/// Test mit einem Hinweis, wie die Daten zu holen sind.
pub fn read(source: &str, path: &str) -> String {
    let file = root().join(source).join(path);
    match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(error) => panic!(
            "Externe Testdaten fehlen ({}: {error}). Bitte `cargo run -p testdata` ausführen.",
            file.display()
        ),
    }
}

/// Wie [`read`], für Dateien, die kein Text sind, etwa Schriften.
pub fn read_bytes(source: &str, path: &str) -> Vec<u8> {
    let file = root().join(source).join(path);
    match std::fs::read(&file) {
        Ok(bytes) => bytes,
        Err(error) => panic!(
            "Externe Testdaten fehlen ({}: {error}). Bitte `cargo run -p testdata` ausführen.",
            file.display()
        ),
    }
}
