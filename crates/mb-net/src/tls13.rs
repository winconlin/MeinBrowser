//! Offline-Client für einen vollständigen TLS-1.3-Handshake ohne PSK,
//! 0-RTT oder HelloRetryRequest. Noch nicht für öffentliche Verbindungen:
//! Das Zertifikatsprofil in x509 enthält weder CT noch Widerrufsprüfung.
mod keys;
use crate::x509::{self, Certificate};
use keys::{Secret, Traffic, clear};
use mb_base::Budget;
use mb_crypto::{DecapsulationKey, HashAlgorithm::Sha256, Provider, X25519_BASEPOINT};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Invalid,
    Authentication,
    Unsupported,
    Limit,
    Budget,
    Crypto,
    Closed,
    Incomplete,
}
use Error::*;
type Result<T> = std::result::Result<T, Error>;
impl From<crate::der::Error> for Error {
    fn from(e: crate::der::Error) -> Self {
        use crate::der::Error as D;
        match e {
            D::Budget => Budget,
            D::Limit => Limit,
            D::Unsupported => Unsupported,
            _ => Invalid,
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Group {
    X25519,
    X25519MlKem768,
}
impl Group {
    fn id(self) -> u16 {
        match self {
            Self::X25519 => 29,
            Self::X25519MlKem768 => 0x11ec,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Hello,
    Extensions,
    Certificate,
    Verify,
    Finished,
    Ready,
    Closed,
    Failed,
}

struct Ephemeral {
    scalar: Secret,
    dk: DecapsulationKey,
}
impl Drop for Ephemeral {
    fn drop(&mut self) {
        clear(&mut self.dk);
    }
}

fn field(input: &mut &[u8], width: usize) -> Result<usize> {
    let (a, b) = input.split_at_checked(width).ok_or(Invalid)?;
    *input = b;
    Ok(a.iter().fold(0, |x, &v| x * 256 + usize::from(v)))
}
fn vector<'a>(input: &mut &'a [u8], width: usize) -> Result<&'a [u8]> {
    let n = field(input, width)?;
    let (a, b) = input.split_at_checked(n).ok_or(Invalid)?;
    *input = b;
    Ok(a)
}
fn whole(input: &[u8], width: usize) -> Result<&[u8]> {
    let mut rest = input;
    let v = vector(&mut rest, width)?;
    if !rest.is_empty() {
        return Err(Invalid);
    }
    Ok(v)
}
fn prefixed(width: usize, bytes: &[u8]) -> Vec<u8> {
    let n = (bytes.len() as u32).to_be_bytes();
    [&n[4 - width..], bytes].concat()
}
fn ext(out: &mut Vec<u8>, kind: u16, bytes: &[u8]) {
    out.extend_from_slice(&kind.to_be_bytes());
    out.extend(prefixed(2, bytes));
}
fn hello(name: &str, random: &[u8], group: Group, key: &[u8]) -> Vec<u8> {
    let mut extensions = vec![];
    let sni = [&[0][..], &prefixed(2, name.as_bytes())].concat();
    ext(&mut extensions, 0, &prefixed(2, &sni));
    ext(&mut extensions, 43, &[2, 3, 4]);
    ext(&mut extensions, 10, &prefixed(2, &group.id().to_be_bytes()));
    ext(
        &mut extensions,
        13,
        &[0, 18, 8, 7, 4, 3, 5, 3, 8, 4, 8, 5, 8, 6, 4, 1, 5, 1, 6, 1],
    );
    let mut share = group.id().to_be_bytes().to_vec();
    share.extend(prefixed(2, key));
    ext(&mut extensions, 51, &prefixed(2, &share));
    let body = [
        &[3, 3][..],
        random,
        &[0, 0, 2, 19, 1, 1, 0],
        &prefixed(2, &extensions),
    ]
    .concat();
    [&[1][..], &prefixed(3, &body)].concat()
}

pub struct Client<'a> {
    provider: &'a dyn Provider,
    anchors: &'a [Certificate<'a>],
    name: &'a str,
    now: u64,
    group: Group,
    state: State,
    ephemeral: Option<Ephemeral>,
    incoming: Vec<u8>,
    handshake: Vec<u8>,
    transcript: Vec<u8>,
    leaf: Vec<u8>,
    traffic: Option<(Traffic, Traffic)>,
    secrets: Option<(Secret, Secret, Secret)>,
    output: Vec<u8>,
    plaintext: Vec<u8>,
}

impl<'a> Client<'a> {
    /// entropy enthält unabhängige frische Bytes für ClientRandom, X25519,
    /// d und z. Der Aufrufer löscht sie anschließend. Nur ASCII-DNS-Namen.
    pub fn new(
        provider: &'a dyn Provider,
        anchors: &'a [Certificate<'a>],
        name: &'a str,
        now: u64,
        group: Group,
        entropy: &[u8; 128],
    ) -> Result<Self> {
        if !super::x509::valid_dns(name) || name.parse::<std::net::IpAddr>().is_ok() {
            return Err(Invalid);
        }
        let [random, scalar, d, z] = entropy.as_chunks::<32>().0 else {
            unreachable!()
        };
        let mut ephemeral = Ephemeral {
            scalar: Secret(*scalar),
            dk: [0; 2400],
        };
        let mut share = vec![];
        if group == Group::X25519MlKem768 {
            let mut ek = [0; 1184];
            if !provider.mlkem768_keygen(d, z, &mut ek, &mut ephemeral.dk) {
                return Err(Crypto);
            }
            share.extend(ek);
        }
        let mut public = [0; 32];
        provider
            .x25519(scalar, &X25519_BASEPOINT, &mut public)
            .map_err(|_| Crypto)?;
        share.extend(public);
        let transcript = hello(name, random, group, &share);
        let output = [&[22, 3, 1][..], &prefixed(2, &transcript)].concat();
        Ok(Self {
            provider,
            anchors,
            name,
            now,
            group,
            state: State::Hello,
            ephemeral: Some(ephemeral),
            incoming: vec![],
            handshake: vec![],
            transcript,
            leaf: vec![],
            traffic: None,
            secrets: None,
            output,
            plaintext: vec![],
        })
    }
    pub fn ready(&self) -> bool {
        self.state == State::Ready
    }
    pub fn take_output(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.output)
    }
    pub fn take_plaintext(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.plaintext)
    }

    /// Bei Rückstau zuerst Ausgabe oder Klartext abholen. Ein Record pro Schritt.
    pub fn receive(&mut self, data: &[u8], budget: &Budget) -> Result<usize> {
        if matches!(self.state, State::Closed | State::Failed) {
            return Err(Closed);
        }
        if !self.output.is_empty() || !self.plaintext.is_empty() {
            return Ok(0);
        }
        let result = self.consume(data, budget);
        if result.is_err() {
            self.state = State::Failed;
            self.traffic = None;
            self.secrets = None;
            self.ephemeral = None;
            self.output.clear();
            self.plaintext.clear();
        }
        result
    }
    fn consume(&mut self, data: &[u8], budget: &Budget) -> Result<usize> {
        let mut used = 0;
        for &v in data {
            if !budget.spend(1) {
                return Err(Budget);
            }
            self.incoming.push(v);
            used += 1;
            if self.incoming.len() < 5 {
                continue;
            }
            let n = u16::from_be_bytes([self.incoming[3], self.incoming[4]]) as usize;
            if n > 16640 {
                return Err(Limit);
            }
            if self.incoming.len() == n + 5 {
                let mut record = std::mem::take(&mut self.incoming);
                let body = record.split_off(5);
                self.record(&record, body, budget)?;
                break;
            }
        }
        Ok(used)
    }

    fn record(&mut self, header: &[u8], body: Vec<u8>, budget: &Budget) -> Result<()> {
        if header[1..3] != [3, 3] {
            return Err(Invalid);
        }
        if header[0] == 20 && body == [1] && self.state != State::Ready {
            return Ok(());
        }
        let (kind, bytes) = if self.state == State::Hello {
            if header[0] != 22 || body.len() > 16384 {
                return Err(Invalid);
            }
            (22, body)
        } else {
            if header[0] != 23 {
                return Err(Invalid);
            }
            self.traffic
                .as_mut()
                .ok_or(Invalid)?
                .1
                .open(self.provider, header, body)?
        };
        match kind {
            23 if self.ready() && self.handshake.is_empty() => {
                self.plaintext = bytes;
                Ok(())
            }
            21 if self.ready() && bytes == [1, 0] && self.handshake.is_empty() => {
                self.state = State::Closed;
                self.traffic = None;
                Ok(())
            }
            22 if !bytes.is_empty() => {
                if self.handshake.len() + bytes.len() > 262144 + 16384 {
                    return Err(Limit);
                }
                self.handshake.extend(bytes);
                let mut offset = 0;
                let mut pending = std::mem::take(&mut self.handshake);
                while pending.len() - offset >= 4 {
                    let rest = &pending[offset..];
                    let n = field(&mut &rest[1..], 3)? + 4;
                    if n > 262144 {
                        return Err(Limit);
                    }
                    if rest.len() < n {
                        break;
                    }
                    if matches!(self.state, State::Hello | State::Finished) && rest.len() != n {
                        return Err(Invalid);
                    }
                    self.message(&rest[..n], budget)?;
                    offset += n;
                }
                // Bei Ein-Byte-Fragmenten keinen wachsenden Präfix kopieren.
                pending.drain(..offset);
                self.handshake = pending;
                Ok(())
            }
            _ => Err(Invalid),
        }
    }

    fn message(&mut self, msg: &[u8], budget: &Budget) -> Result<()> {
        let p = self.provider;
        let mut body = &msg[4..];
        if self.ready() && msg[0] == 4 {
            return Ok(());
        } // Keine Wiederaufnahme.
        if self.transcript.len() + msg.len() > 524288 {
            return Err(Limit);
        }
        if !budget.spend((self.transcript.len() + msg.len()) as u64) {
            return Err(Budget);
        }
        match (self.state, msg[0]) {
            (State::Hello, 2) => {
                self.transcript.extend_from_slice(msg);
                self.server_hello(body)?;
                self.state = State::Extensions;
                return Ok(());
            }
            (State::Extensions, 8) => {
                let mut exts = whole(body, 2)?;
                let mut sni = false;
                let mut groups = false;
                while !exts.is_empty() {
                    let id = field(&mut exts, 2)?;
                    let value = vector(&mut exts, 2)?;
                    match id {
                        0 if !sni && value.is_empty() => sni = true,
                        10 if !groups => {
                            let list = whole(value, 2)?;
                            if list.is_empty() || !list.len().is_multiple_of(2) {
                                return Err(Invalid);
                            }
                            groups = true;
                        }
                        _ => return Err(Unsupported),
                    }
                }
                self.state = State::Certificate;
            }
            (State::Certificate, 11) => {
                if !vector(&mut body, 1)?.is_empty() {
                    return Err(Invalid);
                }
                let mut list = whole(body, 3)?;
                let mut chain = Vec::new();
                while !list.is_empty() {
                    if chain.len() >= 8 {
                        return Err(Limit);
                    }
                    let raw = vector(&mut list, 3)?;
                    if !vector(&mut list, 2)?.is_empty() {
                        return Err(Unsupported);
                    }
                    chain.push(x509::parse(raw, budget)?);
                    if chain.len() == 1 {
                        self.leaf = raw.to_vec();
                    }
                }
                if !x509::verify_path(&chain, self.anchors, self.name, self.now, p, budget)? {
                    return Err(Authentication);
                }
                self.state = State::Verify;
            }
            (State::Verify, 15) => {
                let scheme = field(&mut body, 2)? as u16;
                let signature = whole(body, 2)?;
                let mut signed = vec![32; 64];
                signed.extend_from_slice(b"TLS 1.3, server CertificateVerify\0");
                signed.extend_from_slice(p.digest(Sha256, &self.transcript).as_bytes());
                if !x509::parse(&self.leaf, budget)?
                    .verify_tls(p, scheme, &signed, signature, budget)?
                {
                    return Err(Authentication);
                }
                self.state = State::Finished;
            }
            (State::Finished, 20) => {
                let (client, server, master) = self.secrets.take().ok_or(Invalid)?;
                if !server
                    .finished(p, p.digest(Sha256, &self.transcript).as_bytes())?
                    .verify(body)
                {
                    return Err(Authentication);
                }
                self.transcript.extend_from_slice(msg);
                let digest = p.digest(Sha256, &self.transcript);
                let hash = digest.as_bytes();
                let tag = client.finished(p, hash)?;
                let finished = [&[20, 0, 0, 32][..], tag.as_bytes()].concat();
                self.output = self
                    .traffic
                    .as_mut()
                    .ok_or(Invalid)?
                    .0
                    .seal(p, 22, &finished)?;
                self.traffic = Some((
                    Traffic::new(p, &master.derive(p, b"c ap traffic", hash)?)?,
                    Traffic::new(p, &master.derive(p, b"s ap traffic", hash)?)?,
                ));
                self.state = State::Ready;
                self.transcript.clear();
                return Ok(());
            }
            _ => return Err(Invalid),
        }
        self.transcript.extend_from_slice(msg);
        Ok(())
    }

    fn server_hello(&mut self, body: &[u8]) -> Result<()> {
        if body.get(..2) != Some(&[3, 3]) || body.get(34..38) != Some(&[0, 19, 1, 0]) {
            return Err(Invalid);
        }
        // Der spezielle Zufallswert kennzeichnet HelloRetryRequest (§4.1.3).
        const RETRY: [u8; 32] = [
            0xcf, 0x21, 0xad, 0x74, 0xe5, 0x9a, 0x61, 0x11, 0xbe, 0x1d, 0x8c, 0x02, 0x1e, 0x65,
            0xb8, 0x91, 0xc2, 0xa2, 0x11, 0x16, 0x7a, 0xbb, 0x8c, 0x5e, 0x07, 0x9e, 0x09, 0xe2,
            0xc8, 0xa8, 0x33, 0x9c,
        ];
        if body[2..34] == RETRY {
            return Err(Unsupported);
        }
        let mut exts = whole(&body[38..], 2)?;
        let mut share = None;
        let mut version = false;
        while !exts.is_empty() {
            let id = field(&mut exts, 2)?;
            let mut value = vector(&mut exts, 2)?;
            match id {
                43 if !version && value == [3, 4] => version = true,
                51 if share.is_none() && field(&mut value, 2)? == usize::from(self.group.id()) => {
                    share = Some(whole(value, 2)?)
                }
                _ => return Err(Unsupported),
            }
        }
        if !version {
            return Err(Invalid);
        }
        let p = self.provider;
        let ephemeral = self.ephemeral.take().ok_or(Invalid)?;
        let share = share.ok_or(Invalid)?;
        let offset = if self.group == Group::X25519 { 0 } else { 1088 };
        if share.len() != offset + 32 {
            return Err(Invalid);
        }
        let mut shared = [0; 64];
        let result = (|| {
            if offset > 0
                && !p.mlkem768_decaps(
                    &ephemeral.dk,
                    share[..offset].try_into().unwrap(),
                    (&mut shared[..32]).try_into().unwrap(),
                )
            {
                return Err(Crypto);
            }
            p.x25519(
                &ephemeral.scalar.0,
                share[offset..].try_into().unwrap(),
                (&mut shared[32..]).try_into().unwrap(),
            )
            .map_err(|_| Crypto)?;
            Secret::handshake(p, &shared[if offset > 0 { 0 } else { 32 }..])
        })();
        clear(&mut shared);
        let hs = result?;
        let digest = p.digest(Sha256, &self.transcript);
        let c = hs.derive(p, b"c hs traffic", digest.as_bytes())?;
        let s = hs.derive(p, b"s hs traffic", digest.as_bytes())?;
        self.traffic = Some((Traffic::new(p, &c)?, Traffic::new(p, &s)?));
        self.secrets = Some((c, s, hs.next(p, &[0; 32])?));
        Ok(())
    }

    pub fn send(&mut self, data: &[u8]) -> Result<usize> {
        if !self.ready() {
            return Err(Invalid);
        }
        if !self.output.is_empty() {
            return Ok(0);
        }
        if data.is_empty() {
            return Ok(0);
        }
        let n = data.len().min(16384);
        self.output =
            self.traffic
                .as_mut()
                .ok_or(Invalid)?
                .0
                .seal(self.provider, 23, &data[..n])?;
        Ok(n)
    }
    pub fn eof(&self) -> Result<()> {
        if self.state == State::Closed {
            Ok(())
        } else {
            Err(Incomplete)
        }
    }
}
