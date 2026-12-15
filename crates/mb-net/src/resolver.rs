//! DNS nach RFC 1035/3596 über verbundene UDP-Sockets mit TCP-Fallback.
//! Der Aufrufer setzt eine gemeinsame absolute Frist für die ganze Auflösung.
use crate::dns::{self, Data, Message, Name};
use mb_base::Budget;
use mb_platform::{secure_random, system_network, transport::Transport};
use std::{
    io,
    net::{IpAddr, SocketAddr},
    time::Instant,
};

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    Format(dns::Error),
    Invalid,
    Limit,
    NotFound,
    Server(u8),
}
impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}
impl From<dns::Error> for Error {
    fn from(e: dns::Error) -> Self {
        Self::Format(e)
    }
}
type Result<T> = std::result::Result<T, Error>;

pub struct Resolver {
    servers: Vec<SocketAddr>,
}
impl Resolver {
    /// Keine DNS-Anfragen, auch bei ungültigen Literalen.
    pub(crate) fn literals() -> Self {
        Self {
            servers: Vec::new(),
        }
    }
    pub fn system() -> Result<Self> {
        Self::new(system_network::nameservers()?)
    }
    pub fn new(servers: Vec<SocketAddr>) -> Result<Self> {
        if servers.is_empty() || servers.len() > 8 {
            return Err(Error::Limit);
        }
        Ok(Self { servers })
    }
    pub fn lookup(
        &self,
        host: &str,
        v6: bool,
        deadline: Instant,
        budget: &Budget,
    ) -> Result<Vec<IpAddr>> {
        if let Ok(ip) = host.parse::<IpAddr>() {
            return Ok(if ip.is_ipv6() == v6 { vec![ip] } else { vec![] });
        }
        let name = Name::ascii(host)?;
        let mut last = Error::NotFound;
        for (i, &server) in self.servers.iter().enumerate() {
            let now = Instant::now();
            let remaining = deadline
                .checked_duration_since(now)
                .ok_or(io::ErrorKind::TimedOut)
                .map_err(io::Error::from)?;
            let until = now + remaining / (self.servers.len() - i) as u32;
            match resolve(server, name.clone(), v6, until, budget) {
                Err(e @ (Error::Io(_) | Error::Server(_))) => last = e,
                result => return result,
            }
        }
        Err(last)
    }
}

fn resolve(
    server: SocketAddr,
    mut name: Name,
    v6: bool,
    deadline: Instant,
    budget: &Budget,
) -> Result<Vec<IpAddr>> {
    let mut seen: Vec<Name> = vec![];
    loop {
        let mut random = [0; 2];
        secure_random(&mut random)?;
        let query = Message::query(u16::from_be_bytes(random), name.clone(), v6);
        let wire = query.encode(budget)?;
        let mut udp = Transport::connect(server, deadline, true)?;
        udp.write_all(&wire)?;
        let mut buf = vec![0; 65535];
        let response = loop {
            let n = udp.read(&mut buf)?;
            if !budget.spend(n as u64 + 1) {
                return Err(Error::Format(dns::Error::Budget));
            }
            if n < 12 || buf[..2] != wire[..2] {
                continue;
            }
            if buf[2] & 2 != 0 {
                // Der abgeschnittene Rest muss nicht mehr dekodierbar sein.
                // Nur bei passender Frage mit derselben Gegenstelle fortfahren.
                if buf[2] & 0xf8 != 0x80
                    || buf[4..6] != [0, 1]
                    || buf[..n].get(12..wire.len()) != Some(&wire[12..])
                {
                    continue;
                }
                let mut tcp = Transport::connect(server, deadline, false)?;
                tcp.write_all(&(wire.len() as u16).to_be_bytes())?;
                tcp.write_all(&wire)?;
                let mut len = [0; 2];
                tcp.read_exact(&mut len)?;
                let part = &mut buf[..usize::from(u16::from_be_bytes(len))];
                tcp.read_exact(part)?;
                break Message::parse(part, budget)?;
            }
            break Message::parse(&buf[..n], budget)?;
        };
        let [question] = response.questions.as_slice() else {
            return Err(Error::Invalid);
        };
        if response.id != query.id
            || response.flags & 0xfa00 != 0x8000
            || !question.name.equivalent(&name)
            || question.kind != query.questions[0].kind
            || question.class != 1
        {
            return Err(Error::Invalid);
        }
        match (response.flags & 15) as u8 {
            0 => {}
            3 => return Err(Error::NotFound),
            code => return Err(Error::Server(code)),
        }
        let mut followed = false;
        loop {
            let mut next = None;
            let mut ips = Vec::new();
            for record in &response.answers {
                if !budget.spend(1 + record.name.wire().len() as u64) {
                    return Err(Error::Format(dns::Error::Budget));
                }
                if record.class != 1 || !record.name.equivalent(&name) {
                    continue;
                }
                let ip = match &record.data {
                    Data::A(ip) if !v6 => IpAddr::V4(*ip),
                    Data::Aaaa(ip) if v6 => IpAddr::V6(*ip),
                    Data::Cname(target) => {
                        if next.replace(target).is_some() {
                            return Err(Error::Invalid);
                        }
                        continue;
                    }
                    _ => continue,
                };
                if !ips.contains(&ip) {
                    ips.push(ip);
                }
                if ips.len() > 64 {
                    return Err(Error::Limit);
                }
            }
            let Some(target) = next else {
                if ips.is_empty() && followed {
                    break;
                }
                return Ok(ips);
            };
            if !ips.is_empty()
                || target.equivalent(&name)
                || seen.iter().any(|prior| prior.equivalent(target))
            {
                return Err(Error::Invalid);
            }
            if seen.len() >= 8 {
                return Err(Error::Limit);
            }
            seen.push(name);
            name = target.clone();
            followed = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dns::Record;
    use std::{
        io::{Read, Write},
        net::{Ipv4Addr, TcpListener, UdpSocket},
        time::Duration,
    };

    #[test]
    fn udp_and_tcp() {
        for truncate in [false, true] {
            let tcp = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = tcp.local_addr().unwrap();
            let udp = UdpSocket::bind(addr).unwrap();
            udp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let server = std::thread::spawn(move || {
                let mut buf = [0; 512];
                let (n, from) = udp.recv_from(&mut buf).unwrap();
                let b = Budget::unlimited();
                let mut m = Message::parse(&buf[..n], &b).unwrap();
                let q = m.questions[0].name.clone();
                m.flags = 0x8180;
                let alias = Name::ascii("alias.example").unwrap();
                for (name, data) in [
                    (
                        Name::ascii("other.example").unwrap(),
                        Data::A(Ipv4Addr::LOCALHOST),
                    ),
                    (q, Data::Cname(alias.clone())),
                    (alias, Data::A(Ipv4Addr::new(192, 0, 2, 1))),
                ] {
                    m.answers.push(Record {
                        name,
                        class: 1,
                        ttl: 60,
                        data,
                    });
                }
                let reply = m.encode(&b).unwrap();
                buf[0] ^= 1;
                udp.send_to(&buf[..n], from).unwrap();
                buf[0] ^= 1;
                if truncate {
                    buf[2] |= 0x82;
                    udp.send_to(&buf[..n], from).unwrap();
                    let (mut stream, _) = tcp.accept().unwrap();
                    let mut query = vec![0; n + 2];
                    stream.read_exact(&mut query).unwrap();
                    assert_eq!(&query[2..4], &buf[..2]);
                    stream
                        .write_all(&(reply.len() as u16).to_be_bytes())
                        .unwrap();
                    stream.write_all(&reply).unwrap();
                } else {
                    udp.send_to(&reply, from).unwrap();
                }
            });
            let r = Resolver::new(vec![addr]).unwrap();
            let ips = r
                .lookup(
                    "test.example",
                    false,
                    Instant::now() + Duration::from_secs(5),
                    &Budget::new(10000),
                )
                .unwrap();
            assert_eq!(ips, vec![IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1))]);
            server.join().unwrap();
        }
    }
}
