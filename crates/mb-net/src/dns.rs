//! DNS-Nachrichten nach RFC 1035 und 3596. Keine Socket- oder Resolverlogik.
use mb_base::Budget;
use std::net::{Ipv4Addr, Ipv6Addr};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Invalid,
    Incomplete,
    Limit,
    Budget,
    Unsupported,
}
use Error::*;
type Result<T> = std::result::Result<T, Error>;
const MAX_ITEMS: usize = 512;
const MAX_POINTERS: usize = 32;

/// Vollständig expandierte Folge von Längen und Labelbytes mit abschließender Null.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Name(Vec<u8>);
impl Name {
    /// Bereits nach ASCII konvertierter Name, ohne Escape-Syntax.
    pub fn ascii(s: &str) -> Result<Self> {
        if s == "." {
            return Ok(Self(vec![0]));
        }
        if s.len() > 254 {
            return Err(Limit);
        }
        let mut bytes = Vec::new();
        for part in s.strip_suffix('.').unwrap_or(s).split('.') {
            if part.is_empty()
                || part.len() > 63
                || !part
                    .bytes()
                    .all(|v| v.is_ascii_alphanumeric() || v == 45 || v == 95)
            {
                return Err(Invalid);
            }
            bytes.push(part.len() as u8);
            bytes.extend_from_slice(part.as_bytes());
        }
        bytes.push(0);
        if bytes.len() > 255 {
            return Err(Limit);
        }
        Ok(Self(bytes))
    }
    pub fn wire(&self) -> &[u8] {
        &self.0
    }
    pub fn equivalent(&self, other: &Self) -> bool {
        self.0.eq_ignore_ascii_case(&other.0)
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub name: Name,
    pub kind: u16,
    pub class: u16,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Data {
    A(Ipv4Addr),
    Aaaa(Ipv6Addr),
    Cname(Name),
    Ns(Name),
    Ptr(Name),
    Other { kind: u16, bytes: Vec<u8> },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub name: Name,
    pub class: u16,
    pub ttl: u32,
    pub data: Data,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub id: u16,
    pub flags: u16,
    pub questions: Vec<Question>,
    pub answers: Vec<Record>,
    pub authorities: Vec<Record>,
    pub additional: Vec<Record>,
}

struct Reader<'a> {
    input: &'a [u8],
    pos: usize,
    budget: &'a Budget,
    labels: Vec<bool>,
}
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.pos.checked_add(n).ok_or(Limit)?;
        let part = self.input.get(self.pos..end).ok_or(Incomplete)?;
        self.pos = end;
        Ok(part)
    }
    fn word(&mut self) -> Result<u16> {
        Ok(u16::from_be_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn name(&mut self) -> Result<Name> {
        let mut out = Vec::new();
        let mut resume = None;
        let mut jumps = 0;
        // Ziele müssen bereits gelesene Labelgrenzen früherer Namen sein.
        let mut ceiling = self.pos;
        loop {
            if !self.budget.spend(1) {
                return Err(Budget);
            }
            let start = self.pos;
            let v = self.take(1)?[0];
            if start < self.labels.len() {
                self.labels[start] = true;
            }
            match v {
                0 => {
                    out.push(0);
                    break;
                }
                1..=63 => {
                    let n = usize::from(v);
                    if out.len() + n + 2 > 255 {
                        return Err(Limit);
                    }
                    if !self.budget.spend(n as u64) {
                        return Err(Budget);
                    }
                    out.push(v);
                    out.extend_from_slice(self.take(n)?);
                }
                192..=255 => {
                    jumps += 1;
                    if jumps > MAX_POINTERS {
                        return Err(Limit);
                    }
                    let dest = usize::from(v & 63) * 256 + usize::from(self.take(1)?[0]);
                    if dest >= ceiling || !self.labels[dest] {
                        return Err(Invalid);
                    }
                    resume.get_or_insert(self.pos);
                    ceiling = dest;
                    self.pos = dest;
                }
                _ => return Err(Invalid),
            }
        }
        if let Some(pos) = resume {
            self.pos = pos;
        }
        Ok(Name(out))
    }
    fn question(&mut self) -> Result<Question> {
        Ok(Question {
            name: self.name()?,
            kind: self.word()?,
            class: self.word()?,
        })
    }
    fn record(&mut self) -> Result<Record> {
        let name = self.name()?;
        let kind = self.word()?;
        let class = self.word()?;
        let ttl = u32::from_be_bytes(self.take(4)?.try_into().unwrap());
        let size = usize::from(self.word()?);
        let end = self.pos.checked_add(size).ok_or(Limit)?;
        if end > self.input.len() {
            return Err(Incomplete);
        }
        let data = match kind {
            1 if size == 4 => Data::A(Ipv4Addr::from(<[u8; 4]>::try_from(self.take(4)?).unwrap())),
            28 if size == 16 => Data::Aaaa(Ipv6Addr::from(
                <[u8; 16]>::try_from(self.take(16)?).unwrap(),
            )),
            1 | 28 => return Err(Invalid),
            2 => Data::Ns(self.name()?),
            5 => Data::Cname(self.name()?),
            12 => Data::Ptr(self.name()?),
            _ => Data::Other {
                kind,
                bytes: self.take(size)?.to_vec(),
            },
        };
        if self.pos != end {
            return Err(Invalid);
        }
        Ok(Record {
            name,
            class,
            ttl,
            data,
        })
    }
}

impl Message {
    pub fn query(id: u16, name: Name, ipv6: bool) -> Self {
        Self {
            id,
            flags: 0x100,
            questions: vec![Question {
                name,
                kind: if ipv6 { 28 } else { 1 },
                class: 1,
            }],
            answers: vec![],
            authorities: vec![],
            additional: vec![],
        }
    }

    pub fn parse(bytes: &[u8], budget: &Budget) -> Result<Self> {
        if bytes.len() > 65535 {
            return Err(Limit);
        }
        if !budget.spend(bytes.len() as u64) {
            return Err(Budget);
        }
        let mut r = Reader {
            input: bytes,
            pos: 0,
            budget,
            labels: vec![false; bytes.len().min(16384)],
        };
        let id = r.word()?;
        let flags = r.word()?;
        if flags & 0x40 != 0 {
            return Err(Invalid);
        }
        let counts = [r.word()?, r.word()?, r.word()?, r.word()?].map(usize::from);
        if counts.iter().sum::<usize>() > MAX_ITEMS {
            return Err(Limit);
        }
        let questions = (0..counts[0])
            .map(|_| r.question())
            .collect::<Result<_>>()?;
        let mut records = |count| (0..count).map(|_| r.record()).collect::<Result<Vec<_>>>();
        let m = Self {
            id,
            flags,
            questions,
            answers: records(counts[1])?,
            authorities: records(counts[2])?,
            additional: records(counts[3])?,
        };
        if r.pos != bytes.len() {
            return Err(Invalid);
        }
        Ok(m)
    }

    /// Schreibt unkomprimierte Namen. Unbekannte RDATA können Offsets auf
    /// die ursprüngliche Nachricht enthalten und werden daher abgelehnt.
    pub fn encode(&self, budget: &Budget) -> Result<Vec<u8>> {
        let sizes = [
            self.questions.len(),
            self.answers.len(),
            self.authorities.len(),
            self.additional.len(),
        ];
        if sizes.iter().any(|&v| v > MAX_ITEMS) || sizes.iter().sum::<usize>() > MAX_ITEMS {
            return Err(Limit);
        }
        if self.flags & 0x40 != 0 {
            return Err(Invalid);
        }
        let mut out = Vec::new();
        if !budget.spend(12) {
            return Err(Budget);
        }
        for word in [self.id, self.flags]
            .into_iter()
            .chain(sizes.map(|n| n as u16))
        {
            out.extend_from_slice(&word.to_be_bytes());
        }
        for q in &self.questions {
            check(out.len(), q.name.0.len() + 4, budget)?;
            out.extend_from_slice(q.name.wire());
            out.extend_from_slice(&q.kind.to_be_bytes());
            out.extend_from_slice(&q.class.to_be_bytes());
        }
        for r in self
            .answers
            .iter()
            .chain(&self.authorities)
            .chain(&self.additional)
        {
            let (kind, bytes): (u16, &[u8]) = match &r.data {
                Data::A(v) => (1, &v.octets()),
                Data::Aaaa(v) => (28, &v.octets()),
                Data::Cname(n) => (5, n.wire()),
                Data::Ns(n) => (2, n.wire()),
                Data::Ptr(n) => (12, n.wire()),
                Data::Other { .. } => return Err(Unsupported),
            };
            check(out.len(), r.name.0.len() + 10 + bytes.len(), budget)?;
            out.extend_from_slice(r.name.wire());
            out.extend_from_slice(&kind.to_be_bytes());
            out.extend_from_slice(&r.class.to_be_bytes());
            out.extend_from_slice(&r.ttl.to_be_bytes());
            out.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
            out.extend_from_slice(bytes);
        }
        Ok(out)
    }
}
fn check(before: usize, count: usize, budget: &Budget) -> Result<()> {
    if before + count > 65535 {
        return Err(Limit);
    }
    if !budget.spend(count as u64) {
        return Err(Budget);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compressed() {
        let b = Budget::unlimited();
        let raw=b"\x12\x34\x81\x80\0\x01\0\x01\0\0\0\0\x03www\x07example\0\0\x01\0\x01\xc0\x0c\0\x01\0\x01\0\0\0\x3c\0\x04\xc0\0\x02\x01";
        let mut m = Message::parse(raw, &b).unwrap();
        assert_eq!(m.answers[0].name, Name::ascii("www.example").unwrap());
        assert_eq!(m.answers[0].data, Data::A(Ipv4Addr::new(192, 0, 2, 1)));
        for i in 0..raw.len() {
            assert!(Message::parse(&raw[..i], &b).is_err());
        }
        for data in [
            Data::Aaaa(Ipv6Addr::LOCALHOST),
            Data::Cname(Name::ascii("alias.example").unwrap()),
        ] {
            m.answers[0].data = data;
            assert_eq!(Message::parse(&m.encode(&b).unwrap(), &b).unwrap(), m);
        }
    }
    #[test]
    fn boundaries() {
        let label = "a".repeat(63);
        let max = format!("{label}.{label}.{label}.{}", "b".repeat(61));
        assert_eq!(Name::ascii(&max).unwrap().wire().len(), 255);
        assert_eq!(Name::ascii(&(max + "b")), Err(Limit));
        assert!(Name::ascii(&"a".repeat(64)).is_err());
        let mut v = Message::query(1, Name::ascii("x").unwrap(), true)
            .encode(&Budget::unlimited())
            .unwrap();
        assert_eq!(
            Message::parse(&v, &Budget::new(v.len() as u64)),
            Err(Budget)
        );
        for offset in [0, 12, 13, 255] {
            v[12] = 192;
            v[13] = offset;
            assert_eq!(Message::parse(&v, &Budget::unlimited()), Err(Invalid));
        }
    }
}
