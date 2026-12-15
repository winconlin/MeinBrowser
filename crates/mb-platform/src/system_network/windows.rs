//! Windows-Zertifikatsspeicher ROOT abzüglich explizit gesperrter
//! Zertifikate im logischen Speicher Disallowed.
use std::{ffi::c_void, io, ptr};
type Handle = *mut c_void;
#[repr(C)]
struct Context {
    encoding: u32,
    encoded: *const u8,
    size: u32,
    info: *const c_void,
    store: Handle,
}
#[link(name = "crypt32")]
unsafe extern "system" {
    fn CertOpenStore(
        provider: *const u8,
        encoding: u32,
        legacy: usize,
        flags: u32,
        parameters: *const c_void,
    ) -> Handle;
    fn CertEnumCertificatesInStore(store: Handle, previous: *const Context) -> *const Context;
    fn CertFreeCertificateContext(cert: *const Context) -> i32;
    fn CertCloseStore(store: Handle, flags: u32) -> i32;
}

struct Store(Handle);
impl Drop for Store {
    fn drop(&mut self) {
        // SAFETY: Das Handle wurde erfolgreich geöffnet und bleibt privat.
        unsafe {
            CertCloseStore(self.0, 0);
        }
    }
}
struct Entry(*const Context);
impl Drop for Entry {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Nicht an die nächste Enumeration weitergereichter Eintrag.
            unsafe {
                CertFreeCertificateContext(self.0);
            }
        }
    }
}

fn read(name: &str) -> io::Result<Vec<Vec<u8>>> {
    let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
    const CURRENT_USER: u32 = 0x10000;
    const EXISTING: u32 = 0x4000;
    const READ_ONLY: u32 = 0x8000;
    // SAFETY: CERT_STORE_PROV_SYSTEM_W ist die numerische Kennung 10.
    // Der Name bleibt als terminierter UTF-16-String bis zur Rückkehr gültig.
    let raw = unsafe {
        CertOpenStore(
            std::ptr::without_provenance(10),
            0,
            0,
            CURRENT_USER | EXISTING | READ_ONLY,
            name.as_ptr().cast(),
        )
    };
    if raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    let store = Store(raw);
    let mut entry = Entry(ptr::null());
    let mut result = Vec::new();
    let mut left = 8 * 1024 * 1024;
    loop {
        // SAFETY: Die API übernimmt den Vorgänger und liefert einen neuen
        // Kontext oder null. entry hält immer nur das aktuelle Ergebnis.
        entry.0 = unsafe { CertEnumCertificatesInStore(store.0, entry.0) };
        if entry.0.is_null() {
            let error = io::Error::last_os_error();
            if error.raw_os_error() == Some(0x80092004u32 as i32) {
                return Ok(result);
            }
            return Err(error);
        }
        // SAFETY: Der Kontext gehört bis zur nächsten Iteration uns.
        let cert = unsafe { &*entry.0 };
        if result.len() >= 512
            || cert.encoded.is_null()
            || !(1..=65536).contains(&cert.size)
            || cert.size > left
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        left -= cert.size;
        // SAFETY: pbCertEncoded bleibt für cbCertEncoded Bytes lesbar, bis
        // der aktuelle CERT_CONTEXT an die Enumeration zurückgegeben wird.
        result
            .push(unsafe { std::slice::from_raw_parts(cert.encoded, cert.size as usize) }.to_vec());
    }
}

pub fn tls_roots_der() -> io::Result<Vec<Vec<u8>>> {
    let rejected = read("Disallowed")?;
    let mut roots = read("ROOT")?;
    roots.retain(|der| !rejected.contains(der));
    if roots.is_empty() {
        return Err(io::ErrorKind::NotFound.into());
    }
    Ok(roots)
}
