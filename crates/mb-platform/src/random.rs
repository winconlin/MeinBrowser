//! Zufallsbytes aus dem Systemgenerator. Kein Rückfall auf Uhrzeit,
//! einen Prozesszähler oder einen deterministischen Generator.
use std::io;

/// Füllt den gesamten Puffer oder löscht ihn bei einem Systemfehler.
/// Der Aufrufer löscht nach Gebrauch seine eigenen Kopien.
pub fn secure_random(bytes: &mut [u8]) -> io::Result<()> {
    for part in bytes.chunks_mut(256) {
        if let Err(error) = fill(part) {
            bytes.fill(0);
            std::hint::black_box(bytes);
            return Err(error);
        }
    }
    Ok(())
}

#[cfg(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "freebsd",
    target_os = "openbsd"
))]
fn fill(part: &mut [u8]) -> io::Result<()> {
    use std::ffi::{c_int, c_void};
    unsafe extern "C" {
        fn getentropy(buf: *mut c_void, len: usize) -> c_int;
    }
    // SAFETY: part ist für seine ganze Länge (höchstens 256 Bytes)
    // exklusiv beschreibbar. getentropy behält keinen Zeiger.
    if unsafe { getentropy(part.as_mut_ptr().cast(), part.len()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(windows)]
fn fill(part: &mut [u8]) -> io::Result<()> {
    use std::ffi::c_void;
    #[link(name = "bcrypt")]
    unsafe extern "system" {
        fn BCryptGenRandom(algorithm: *mut c_void, buffer: *mut u8, len: u32, flags: u32) -> i32;
    }
    const USE_SYSTEM_PREFERRED_RNG: u32 = 2;
    // SAFETY: Bei USE_SYSTEM_PREFERRED_RNG bleibt das Handle null. Der
    // Puffer ist für len Bytes gültig und die Länge passt in ein ULONG.
    let status = unsafe {
        BCryptGenRandom(
            std::ptr::null_mut(),
            part.as_mut_ptr(),
            part.len() as u32,
            USE_SYSTEM_PREFERRED_RNG,
        )
    };
    if status < 0 {
        return Err(io::Error::other(format!(
            "BCryptGenRandom: NTSTATUS {status:#x}"
        )));
    }
    Ok(())
}

#[cfg(not(any(
    windows,
    target_os = "linux",
    target_os = "macos",
    target_os = "freebsd",
    target_os = "openbsd"
)))]
fn fill(_: &mut [u8]) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(all(
    test,
    any(
        windows,
        target_os = "linux",
        target_os = "macos",
        target_os = "freebsd",
        target_os = "openbsd"
    )
))]
#[test]
fn fills_multiple_blocks() {
    secure_random(&mut []).unwrap();
    let mut a = [0u8; 640];
    let mut b = [0u8; 640];
    secure_random(&mut a).unwrap();
    secure_random(&mut b).unwrap();
    for (x, y) in a.chunks(256).zip(b.chunks(256)) {
        assert!(x != y && x.iter().any(|&v| v != 0) && y.iter().any(|&v| v != 0));
    }
}
