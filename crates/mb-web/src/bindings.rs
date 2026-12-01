//! Die Bindings der Schnittstellen, die eine Seite Skripten zeigt, auf der
//! Laufzeit `mb_js::platform` (`docs/m2-bindings-laufzeit.md`). Sie sind
//! von Hand geschrieben, bis der Generator aus `mb-webidl` sie erzeugt;
//! jede Datei nennt ihre IDL.

#![forbid(unsafe_code)]

pub(crate) mod window;
