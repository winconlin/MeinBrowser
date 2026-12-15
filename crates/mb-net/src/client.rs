//! Ein einzelner HTTP/1.1-Austausch auf dem I/O-Faden. Keine Weiterleitung,
//! Cookies oder Wiederverwendung einer Verbindung. Das TLS-Profil ist noch
//! experimentell und nicht an die Navigation des Browsers angeschlossen.
use crate::{
    http,
    resolver::{self, Resolver},
    tls13, x509,
};
use mb_base::Budget;
use mb_crypto::Provider;
use mb_platform::{secure_random, system_network, transport::Transport};
use std::{
    io,
    net::{IpAddr, SocketAddr},
    time::Instant,
};

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    Dns(resolver::Error),
    Tls(tls13::Error),
    Http(http::Error),
    NoTrustAnchors,
    InvalidName,
    Budget,
    Limit,
    Protocol,
}
impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}
impl From<resolver::Error> for Error {
    fn from(e: resolver::Error) -> Self {
        Self::Dns(e)
    }
}
impl From<tls13::Error> for Error {
    fn from(e: tls13::Error) -> Self {
        Self::Tls(e)
    }
}
impl From<http::Error> for Error {
    fn from(e: http::Error) -> Self {
        Self::Http(e)
    }
}
type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Debug)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, Vec<u8>)>,
    pub body: Vec<u8>,
}

pub struct Request<'a> {
    /// ASCII-Hostname ohne Port. Für HTTP auch IP-Literale ohne Klammern.
    pub host: &'a str,
    pub port: u16,
    pub path: &'a str,
    pub head: bool,
    /// None nur für explizites HTTP. Kein Rückfall bei TLS-Fehlern.
    pub tls: Option<tls13::Group>,
    pub max_body: usize,
    /// Zeitpunkt zur Zertifikatsprüfung in UTC, YYYYMMDDhhmmss.
    pub now: u64,
    pub deadline: Instant,
}

#[cfg(any(test, target_os = "linux"))]
fn decode_pem(text: &[u8]) -> Result<Vec<Vec<u8>>> {
    let mut result = Vec::new();
    let mut current: Option<Vec<u8>> = None;
    let mut bits = 0;
    let mut acc = 0u32;
    let mut padding = 0;
    for line in text.split(|&v| v == 10).map(<[u8]>::trim_ascii) {
        if line == b"-----BEGIN CERTIFICATE-----" {
            if current.is_some() {
                return Err(Error::NoTrustAnchors);
            }
            if result.len() >= 512 {
                return Err(Error::Limit);
            }
            current = Some(Vec::new());
            bits = 0;
            acc = 0;
            padding = 0;
        } else if line == b"-----END CERTIFICATE-----" {
            let der = current.take().ok_or(Error::NoTrustAnchors)?;
            if !matches!((bits, padding), (0, 0) | (2, 1) | (4, 2)) || acc != 0 || der.is_empty() {
                return Err(Error::NoTrustAnchors);
            }
            result.push(der);
        } else if let Some(der) = current.as_mut() {
            for &v in line {
                if v == 61 {
                    padding += 1;
                    continue;
                }
                if padding > 0 {
                    return Err(Error::NoTrustAnchors);
                }
                let n = match v {
                    b'A'..=b'Z' => v - b'A',
                    b'a'..=b'z' => v - b'a' + 26,
                    b'0'..=b'9' => v - b'0' + 52,
                    b'+' => 62,
                    b'/' => 63,
                    _ => return Err(Error::NoTrustAnchors),
                };
                acc = acc << 6 | u32::from(n);
                bits += 6;
                if bits >= 8 {
                    bits -= 8;
                    if der.len() >= 65536 {
                        return Err(Error::Limit);
                    }
                    der.push((acc >> bits) as u8);
                    acc &= (1 << bits) - 1;
                }
            }
        }
    }
    if current.is_some() || result.is_empty() {
        return Err(Error::NoTrustAnchors);
    }
    Ok(result)
}

/// Ausschließlich Systemanker. Einzelne vom engen X.509-Profil nicht
/// unterstützte Zertifikate verleihen kein Vertrauen.
pub struct SystemRoots(Vec<Vec<u8>>);
impl SystemRoots {
    #[cfg(any(windows, target_os = "macos"))]
    pub fn load(budget: &Budget) -> Result<Self> {
        let roots = system_network::tls_roots_der()?;
        if !budget.spend(roots.iter().map(|der| der.len() as u64).sum()) {
            return Err(Error::Budget);
        }
        Ok(Self(roots))
    }
    #[cfg(target_os = "linux")]
    pub fn load(budget: &Budget) -> Result<Self> {
        let pem = system_network::tls_roots_pem()?;
        if !budget.spend(pem.len() as u64) {
            return Err(Error::Budget);
        }
        Ok(Self(decode_pem(&pem)?))
    }
    pub fn supported<'a>(&'a self, budget: &Budget) -> Result<Vec<x509::Certificate<'a>>> {
        let mut anchors = Vec::new();
        for der in &self.0 {
            match x509::parse(der, budget) {
                Ok(root) => anchors.push(root),
                Err(crate::der::Error::Budget) => return Err(Error::Budget),
                Err(_) => {}
            }
        }
        if anchors.is_empty() {
            return Err(Error::NoTrustAnchors);
        }
        Ok(anchors)
    }
}

fn connect(resolver: &Resolver, request: &Request<'_>, budget: &Budget) -> Result<Transport> {
    let mut last = None;
    for v6 in [false, true] {
        let now = Instant::now();
        let remaining = request
            .deadline
            .checked_duration_since(now)
            .ok_or_else(|| io::Error::from(io::ErrorKind::TimedOut))?;
        let deadline = if v6 {
            request.deadline
        } else {
            now + remaining / 2
        };
        let addresses = match resolver.lookup(request.host, v6, deadline, budget) {
            Ok(ips) => ips,
            Err(e @ (resolver::Error::Io(_) | resolver::Error::Server(_))) => {
                last = Some(Error::Dns(e));
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        for (i, &ip) in addresses.iter().enumerate() {
            let now = Instant::now();
            let Some(left) = deadline.checked_duration_since(now) else {
                break;
            };
            let until = now + left / (addresses.len() - i) as u32;
            match Transport::connect(SocketAddr::new(ip, request.port), until, false) {
                Ok(mut connection) => {
                    connection.set_deadline(request.deadline);
                    return Ok(connection);
                }
                Err(e) => last = Some(Error::Io(e)),
            }
        }
    }
    Err(last.unwrap_or(Error::Dns(resolver::Error::NotFound)))
}

fn request_bytes(request: &Request<'_>) -> Result<Vec<u8>> {
    let ip = request.host.parse::<IpAddr>().ok();
    if request.port == 0
        || ip.is_some() && request.tls.is_some()
        || ip.is_none() && !x509::valid_dns(request.host)
    {
        return Err(Error::InvalidName);
    }
    let mut host = if matches!(ip, Some(IpAddr::V6(_))) {
        format!("[{}]", request.host)
    } else {
        request.host.to_owned()
    };
    let default = if request.tls.is_some() { 443 } else { 80 };
    if request.port != default {
        host.push(':');
        host.push_str(&request.port.to_string());
    }
    Ok(http::request(&host, request.path, request.head)?)
}

pub fn execute(
    provider: &dyn Provider,
    resolver: &Resolver,
    request: &Request<'_>,
    budget: &Budget,
) -> Result<Response> {
    with_cookie(provider, resolver, request, budget, "")
}

pub(crate) fn with_cookie(
    provider: &dyn Provider,
    resolver: &Resolver,
    request: &Request<'_>,
    budget: &Budget,
    cookie: &str,
) -> Result<Response> {
    let mut wire = request_bytes(request)?;
    if !cookie.is_empty() {
        if cookie.len() > 8000 || cookie.bytes().any(|b| b.is_ascii_control() && b != 9) {
            return Err(Error::Limit);
        }
        wire.truncate(wire.len() - 2);
        wire.extend_from_slice(b"Cookie: ");
        wire.extend_from_slice(cookie.as_bytes());
        wire.extend_from_slice(b"\r\n\r\n");
    }
    let roots = if request.tls.is_some() {
        Some(SystemRoots::load(budget)?)
    } else {
        None
    };
    let anchors = roots
        .as_ref()
        .map(|r| r.supported(budget))
        .transpose()?
        .unwrap_or_default();
    let tls = if let Some(group) = request.tls {
        let mut entropy = [0; 128];
        secure_random(&mut entropy)?;
        let result = tls13::Client::new(
            provider,
            &anchors,
            request.host,
            request.now,
            group,
            &entropy,
        );
        entropy.fill(0);
        std::hint::black_box(&mut entropy);
        Some(result?)
    } else {
        None
    };
    let mut transport = connect(resolver, request, budget)?;
    exchange(&mut transport, tls, request, &wire, budget)
}

fn exchange(
    transport: &mut Transport,
    mut tls: Option<tls13::Client<'_>>,
    request: &Request<'_>,
    wire: &[u8],
    budget: &Budget,
) -> Result<Response> {
    let input = request
        .max_body
        .checked_add(1024 * 1024)
        .ok_or(Error::Limit)?;
    let mut parser = http::Response::new(request.head, input, request.max_body);
    let mut body = Vec::new();
    let mut sent = false;
    if let Some(c) = &mut tls {
        transport.write_all(&c.take_output())?;
    } else {
        transport.write_all(wire)?;
    }
    let mut buf = [0; 16384];
    while !parser.done() {
        let n = transport.read(&mut buf)?;
        if n == 0 {
            if let Some(c) = &tls {
                c.eof()?;
            }
            parser.finish()?;
            break;
        }
        let mut rest = &buf[..n];
        while !rest.is_empty() {
            let plaintext;
            let data = if let Some(c) = &mut tls {
                let used = c.receive(rest, budget)?;
                if used == 0 {
                    return Err(Error::Protocol);
                }
                rest = &rest[used..];
                transport.write_all(&c.take_output())?;
                if !sent && c.ready() {
                    if c.send(wire)? != wire.len() {
                        return Err(Error::Protocol);
                    }
                    transport.write_all(&c.take_output())?;
                    sent = true;
                }
                plaintext = c.take_plaintext();
                if c.eof().is_ok() {
                    parser.finish()?;
                    break;
                }
                &plaintext[..]
            } else {
                let part = rest;
                rest = &[];
                part
            };
            let consumed = parser.feed(data, budget, |v| body.extend_from_slice(v))?;
            if consumed != data.len() {
                return Err(Error::Protocol);
            }
            if parser.done() {
                break;
            }
        }
    }
    Ok(Response {
        status: parser.status(),
        headers: parser.headers().to_vec(),
        body,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mb_crypto::Builtin;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        time::Duration,
    };

    #[test]
    fn pem_blocks() {
        let input = b"-----BEGIN CERTIFICATE-----\r\nAQIDBA==\r\n-----END CERTIFICATE-----\n";
        assert_eq!(decode_pem(input).unwrap(), [vec![1, 2, 3, 4]]);
        assert!(decode_pem(b"").is_err());
        assert!(
            decode_pem(b"-----BEGIN CERTIFICATE-----\nAQ=E\n-----END CERTIFICATE-----").is_err()
        );
        assert!(
            decode_pem(b"-----BEGIN CERTIFICATE-----\nAB==\n-----END CERTIFICATE-----").is_err()
        );
    }

    #[test]
    fn http_loopback() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let dns = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        dns.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let resolver = Resolver::new(vec![dns.local_addr().unwrap()]).unwrap();
        let server = std::thread::spawn(move || {
            let mut query = [0; 512];
            let (n, from) = dns.recv_from(&mut query).unwrap();
            assert_eq!(&query[12..n], b"\x04test\x07example\0\0\x01\0\x01");
            let mut answer = query[..n].to_vec();
            answer[2..4].copy_from_slice(&0x8180u16.to_be_bytes());
            answer[7] = 1;
            answer.extend_from_slice(&[192, 12, 0, 1, 0, 1, 0, 0, 0, 30, 0, 4, 127, 0, 0, 1]);
            dns.send_to(&answer, from).unwrap();
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let expected = format!(
                "GET /doc HTTP/1.1\r\nHost: test.example:{}\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n",
                addr.port()
            );
            let mut input = vec![0; expected.len()];
            socket.read_exact(&mut input).unwrap();
            assert_eq!(input, expected.as_bytes());
            socket.write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5;v=1\r\nhello\r\n0\r\n\r\n").unwrap();
        });
        let options = Request {
            host: "test.example",
            port: addr.port(),
            path: "/doc",
            tls: None,
            head: false,
            now: 0,
            max_body: 5,
            deadline: Instant::now() + Duration::from_secs(5),
        };

        let response = execute(&Builtin, &resolver, &options, &Budget::new(1_000_000)).unwrap();
        assert_eq!(response.status, 200);
        assert_eq!(response.body, b"hello");
        server.join().unwrap();
    }

    #[test]
    fn encrypted_exchange() {
        for group in [tls13::Group::X25519, tls13::Group::X25519MlKem768] {
            let mut wire = if group == tls13::Group::X25519 {
                include_bytes!("../tests/certs/classic.bin").as_slice()
            } else {
                include_bytes!("../tests/certs/hybrid.bin").as_slice()
            };
            let mut records = vec![];
            while !wire.is_empty() {
                let size = usize::from(u16::from_be_bytes(wire[..2].try_into().unwrap()));
                records.push(&wire[2..2 + size]);
                wire = &wire[2 + size..];
            }
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let server = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                for index in [0, 2, 3] {
                    let mut received = vec![0; records[index].len()];
                    stream.read_exact(&mut received).unwrap();
                    assert_eq!(received, records[index]);
                    if index == 0 {
                        stream.write_all(records[1]).unwrap();
                    }
                }
                stream.write_all(records[4]).unwrap();
            });
            let request = Request {
                host: "test.example",
                port: 443,
                path: "/",
                tls: Some(group),
                head: false,
                now: 20261214000000,
                max_body: 5,
                deadline: Instant::now() + Duration::from_secs(5),
            };
            let budget = Budget::new(1_000_000);
            let anchors =
                [x509::parse(include_bytes!("../tests/certs/root.der"), &budget).unwrap()];
            let c = tls13::Client::new(
                &Builtin,
                &anchors,
                request.host,
                request.now,
                group,
                &std::array::from_fn(|i| i as u8),
            )
            .unwrap();
            let mut transport = Transport::connect(addr, request.deadline, false).unwrap();
            let response = exchange(
                &mut transport,
                Some(c),
                &request,
                &request_bytes(&request).unwrap(),
                &budget,
            )
            .unwrap();
            assert_eq!(response.status, 200);
            assert_eq!(response.body, b"hello");
            server.join().unwrap();
        }
    }
}
