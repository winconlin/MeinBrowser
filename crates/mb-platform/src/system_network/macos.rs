//! Anker aus dem macOS-Sicherheitssystem ohne zusätzliche Datei.
use std::{ffi::c_void, io, ptr};
type Ref = *const c_void;
#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    fn SecTrustCopyAnchorCertificates(anchors: *mut Ref) -> i32;
    fn SecCertificateCopyData(cert: Ref) -> Ref;
}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(value: Ref);
    fn CFArrayGetCount(array: Ref) -> isize;
    fn CFArrayGetValueAtIndex(array: Ref, index: isize) -> Ref;
    fn CFDataGetLength(data: Ref) -> isize;
    fn CFDataGetBytePtr(data: Ref) -> *const u8;
}
struct Copied(Ref);
impl Drop for Copied {
    fn drop(&mut self) {
        // SAFETY: Copied übernimmt nur nichtleere Ergebnisse von Copy-Funktionen.
        unsafe {
            CFRelease(self.0);
        }
    }
}

pub fn tls_roots_der() -> io::Result<Vec<Vec<u8>>> {
    let mut list = ptr::null();
    // SAFETY: Die Ausgabe ist ein beschreibbarer CFArrayRef.
    let status = unsafe { SecTrustCopyAnchorCertificates(&mut list) };
    if status != 0 || list.is_null() {
        return Err(io::Error::other(format!(
            "SecTrustCopyAnchorCertificates: {status}"
        )));
    }
    let list = Copied(list);
    // SAFETY: Der Copy-Aufruf lieferte eine gültige CFArray-Referenz.
    let n = unsafe { CFArrayGetCount(list.0) };
    if !(1..=512).contains(&n) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut out = Vec::new();
    let mut left = 8 * 1024 * 1024;
    for i in 0..n {
        // SAFETY: i liegt im Array, dessen Besitz bis Schleifenende besteht.
        let cert = unsafe { CFArrayGetValueAtIndex(list.0, i) };
        if cert.is_null() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        // SAFETY: Das Anker-Array enthält SecCertificateRef-Einträge.
        let data = unsafe { SecCertificateCopyData(cert) };
        if data.is_null() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let data = Copied(data);
        // SAFETY: data hält die von der Security-API kopierten DER-Bytes.
        let (size, bytes) = unsafe { (CFDataGetLength(data.0), CFDataGetBytePtr(data.0)) };
        if bytes.is_null() || !(1..=65536).contains(&size) || size > left {
            return Err(io::ErrorKind::InvalidData.into());
        }
        left -= size;
        // SAFETY: CFData garantiert size zusammenhängende Bytes bis zum
        // Freigeben von data. Die Kopie erfolgt vor dem Ende der Iteration.
        out.push(unsafe { std::slice::from_raw_parts(bytes, size as usize) }.to_vec());
    }
    Ok(out)
}
