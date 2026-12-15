//! DNS, HTTP/1.1, HTTP/2, HTTP/3, QUIC, TLS, Fetch und Cookies.
//!
//! Siehe `docs/architektur.md`, Abschnitt 4.11.

#![forbid(unsafe_code)]

pub mod der;
pub mod dns;
pub mod http;
pub mod tls13;
pub mod x509;

#[cfg(any(
    windows,
    all(
        any(target_os = "linux", target_os = "macos"),
        any(target_arch = "x86_64", target_arch = "aarch64")
    )
))]
pub mod client;
#[cfg(any(
    windows,
    all(
        any(target_os = "linux", target_os = "macos"),
        any(target_arch = "x86_64", target_arch = "aarch64")
    )
))]
pub mod resolver;

pub mod cookies;
#[cfg(any(
    windows,
    all(
        any(target_os = "linux", target_os = "macos"),
        any(target_arch = "x86_64", target_arch = "aarch64")
    )
))]
pub mod fetch;
pub mod policy;
pub mod site;
