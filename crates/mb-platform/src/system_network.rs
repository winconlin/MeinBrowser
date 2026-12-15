//! Netzkonfiguration des Hosts. Keine mitgelieferten Wurzeln und kein
//! Ausweichen auf öffentliche DNS-Dienste bei fehlender Konfiguration.
use std::{io, net::SocketAddr};

#[cfg(unix)]
fn parse_servers(input: &str) -> Vec<SocketAddr> {
    let mut servers = Vec::new();
    for line in input.lines() {
        let mut words = line
            .split(['#', ';'])
            .next()
            .unwrap_or("")
            .split_ascii_whitespace();
        if words.next() != Some("nameserver") {
            continue;
        }
        if let Some(ip) = words.next().and_then(|s| s.parse().ok()) {
            let addr = SocketAddr::new(ip, 53);
            if !servers.contains(&addr) {
                servers.push(addr);
            }
        }
        if servers.len() == 8 {
            break;
        }
    }
    servers
}

#[cfg(unix)]
pub fn nameservers() -> io::Result<Vec<SocketAddr>> {
    let raw = crate::files::read_regular(std::path::Path::new("/etc/resolv.conf"), 65536)?;
    let servers = parse_servers(&String::from_utf8_lossy(&raw));
    if servers.is_empty() {
        return Err(io::ErrorKind::NotFound.into());
    }
    Ok(servers)
}

#[cfg(not(any(unix, windows)))]
pub fn nameservers() -> io::Result<Vec<SocketAddr>> {
    Err(io::ErrorKind::Unsupported.into())
}

/// PEM aus dem distributionsseitig gepflegten TLS-CA-Bündel. Ausschließlich
/// feste absolute Systempfade. Keine Umgebungsvariable, keine Ersatzliste.
#[cfg(target_os = "linux")]
pub fn tls_roots_pem() -> io::Result<Vec<u8>> {
    for path in [
        "/etc/ssl/certs/ca-certificates.crt",
        "/etc/pki/tls/certs/ca-bundle.crt",
        "/etc/ssl/ca-bundle.pem",
        "/etc/ssl/cert.pem",
    ] {
        match crate::files::read_regular(std::path::Path::new(path), 8 * 1024 * 1024) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            result => return result,
        }
    }
    Err(io::ErrorKind::NotFound.into())
}
#[cfg(not(target_os = "linux"))]
pub fn tls_roots_pem() -> io::Result<Vec<u8>> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(all(test, unix))]
#[test]
fn resolver_config() {
    let input = "# nameserver 1.1.1.1\n nameserver 192.0.2.1 ; ok\nnameserver 192.0.2.1\nnameserver bad\nnameserver 2001:db8::1\nsearch local";
    assert_eq!(
        parse_servers(input),
        vec![
            "192.0.2.1:53".parse::<SocketAddr>().unwrap(),
            "[2001:db8::1]:53".parse().unwrap()
        ]
    );
    assert!(parse_servers("").is_empty());
}

/// IPv4-Resolver aus IP Helper (FIXED_INFO und IP_ADDR_STRING).
#[cfg(windows)]
pub fn nameservers() -> io::Result<Vec<SocketAddr>> {
    use std::{ffi::c_void, net::Ipv4Addr};
    #[repr(C)]
    struct Address {
        next: *const Address,
        ip: [u8; 16],
        mask: [u8; 16],
        context: u32,
    }
    #[repr(C)]
    struct Prefix {
        host: [u8; 132],
        domain: [u8; 132],
        current: *const Address,
        first: Address,
    }
    #[link(name = "iphlpapi")]
    unsafe extern "system" {
        fn GetNetworkParams(info: *mut c_void, size: *mut u32) -> u32;
    }
    const OVERFLOW: u32 = 111;
    let mut size = 0;
    // SAFETY: Null mit Länge null fragt ausschließlich den Platzbedarf ab.
    let result = unsafe { GetNetworkParams(std::ptr::null_mut(), &mut size) };
    if result != OVERFLOW {
        return Err(io::Error::from_raw_os_error(result as i32));
    }
    if !(size_of::<Prefix>()..=65536).contains(&(size as usize)) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut storage = vec![0usize; (size as usize).div_ceil(size_of::<usize>())];
    let base = storage.as_mut_ptr();
    // SAFETY: Der Puffer ist wortausgerichtet und mindestens size Bytes groß.
    let result = unsafe { GetNetworkParams(base.cast(), &mut size) };
    if result != 0 {
        return Err(io::Error::from_raw_os_error(result as i32));
    }
    let bytes = storage.len() * size_of::<usize>();
    let mut offset = std::mem::offset_of!(Prefix, first);
    let mut servers = vec![];
    for _ in 0..8 {
        if offset > bytes - size_of::<Address>() || !offset.is_multiple_of(align_of::<Address>()) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        // SAFETY: Nur Adressen innerhalb des stabilen Ausgabepuffers, mit
        // geprüfter Größe und Ausrichtung. Alle Felder sind POD.
        let entry = unsafe { &*base.byte_add(offset).cast::<Address>() };
        let end = entry.ip.iter().position(|&b| b == 0).unwrap_or(16);
        if let Some(ip) = std::str::from_utf8(&entry.ip[..end])
            .ok()
            .and_then(|v| v.parse::<Ipv4Addr>().ok())
            && !ip.is_unspecified()
        {
            let server = SocketAddr::new(ip.into(), 53);
            if !servers.contains(&server) {
                servers.push(server);
            }
        }
        if entry.next.is_null() {
            break;
        }
        offset = entry
            .next
            .addr()
            .checked_sub(base.addr())
            .ok_or(io::ErrorKind::InvalidData)?;
    }
    if servers.is_empty() {
        return Err(io::ErrorKind::NotFound.into());
    }
    Ok(servers)
}

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::tls_roots_der;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::tls_roots_der;
