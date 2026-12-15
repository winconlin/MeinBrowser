//! HTTP/1.1 für GET und HEAD (RFC 9110 und 9112). Der Aufrufer verwirft
//! die Verbindung und bereits gelieferte Daten nach einem Protokollfehler.
use mb_base::Budget;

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
const LINE: usize = 8192;
const HEADERS: usize = 65536;
const TRAILERS: usize = 8192;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Status,
    Header,
    Fixed(usize),
    Close,
    Size,
    Chunk(usize),
    Cr,
    Lf,
    Trailer,
    Done,
    Failed,
}

pub struct Response {
    state: State,
    line: Vec<u8>,
    header_bytes: usize,
    trailer_bytes: usize,
    status: u16,
    headers: Vec<(String, Vec<u8>)>,
    length: Option<usize>,
    chunked: bool,
    head: bool,
    input_left: usize,
    output_left: usize,
}

fn token(v: u8) -> bool {
    v.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&v)
}
fn number(s: &[u8], base: usize) -> Result<usize> {
    if s.is_empty() {
        return Err(Invalid);
    }
    s.iter().try_fold(0usize, |x, &b| {
        let digit = char::from(b).to_digit(base as u32).ok_or(Invalid)? as usize;
        x.checked_mul(base)
            .and_then(|v| v.checked_add(digit))
            .ok_or(Limit)
    })
}
fn visible(s: &[u8]) -> bool {
    s.iter().all(|&v| v == 9 || v >= 32 && v != 127)
}

// RFC 9112 §7.1.1. Erweiterungen sind hop-by-hop und werden nach
// vollständiger Syntaxprüfung verworfen. Die Zeilengrenze gilt mit.
fn chunk_size(line: &[u8]) -> Result<usize> {
    fn ws(mut s: &[u8]) -> &[u8] {
        while matches!(s.first(), Some(b' ' | b'\t')) {
            s = &s[1..];
        }
        s
    }
    fn skip_token(s: &[u8]) -> Result<&[u8]> {
        let n = s.iter().take_while(|&&v| token(v)).count();
        if n == 0 {
            return Err(Invalid);
        }
        Ok(&s[n..])
    }
    let digits = line.iter().take_while(|v| v.is_ascii_hexdigit()).count();
    let n = number(&line[..digits], 16)?;
    let mut rest = &line[digits..];
    while !rest.is_empty() {
        rest = skip_token(ws(ws(rest).strip_prefix(b";").ok_or(Invalid)?))?;
        if let Some(value) = ws(rest).strip_prefix(b"=") {
            rest = ws(value);
            if let Some(mut q) = rest.strip_prefix(b"\"") {
                loop {
                    let (&b, next) = q.split_first().ok_or(Invalid)?;
                    q = next;
                    match b {
                        b'"' => break,
                        b'\\' => {
                            let (byte, next) = q.split_first().ok_or(Invalid)?;
                            if !visible(std::slice::from_ref(byte)) {
                                return Err(Invalid);
                            }
                            q = next;
                        }
                        9 | 32..=126 | 128..=255 => {}
                        _ => return Err(Invalid),
                    }
                }
                rest = q;
            } else {
                rest = skip_token(rest)?;
            }
        }
    }
    Ok(n)
}

impl Response {
    pub fn new(head: bool, input_limit: usize, output_limit: usize) -> Self {
        Self {
            state: State::Status,
            line: Vec::new(),
            header_bytes: 0,
            trailer_bytes: 0,
            status: 0,
            headers: Vec::new(),
            length: None,
            chunked: false,
            head,
            input_left: input_limit,
            output_left: output_limit,
        }
    }
    pub fn status(&self) -> u16 {
        self.status
    }
    pub fn headers(&self) -> &[(String, Vec<u8>)] {
        &self.headers
    }
    pub fn done(&self) -> bool {
        self.state == State::Done
    }

    /// Zahl verbrauchter Bytes. Restbytes gehören zur folgenden Antwort.
    /// Bei Close-Framing markiert erst finish() das Nachrichtenende.
    pub fn feed(
        &mut self,
        bytes: &[u8],
        budget: &Budget,
        mut emit: impl FnMut(&[u8]),
    ) -> Result<usize> {
        let result = self.consume(bytes, budget, &mut emit);
        if result.is_err() {
            self.state = State::Failed;
        }
        result
    }

    fn consume(
        &mut self,
        bytes: &[u8],
        budget: &Budget,
        emit: &mut impl FnMut(&[u8]),
    ) -> Result<usize> {
        let mut i = 0;
        while i < bytes.len() && !self.done() {
            let count = match self.state {
                State::Fixed(n) | State::Chunk(n) => n.min(bytes.len() - i),
                State::Close => bytes.len() - i,
                _ => 1,
            };
            self.input_left = self.input_left.checked_sub(count).ok_or(Limit)?;
            if !budget.spend(count as u64) {
                return Err(Budget);
            }
            let b = bytes[i];
            match self.state {
                State::Fixed(_) | State::Chunk(_) | State::Close => {
                    self.output_left = self.output_left.checked_sub(count).ok_or(Limit)?;
                    emit(&bytes[i..i + count]);
                    self.state = match self.state {
                        State::Fixed(n) if n == count => State::Done,
                        State::Fixed(n) => State::Fixed(n - count),
                        State::Chunk(n) if n == count => State::Cr,
                        State::Chunk(n) => State::Chunk(n - count),
                        _ => State::Close,
                    };
                }
                State::Cr if b == 13 => self.state = State::Lf,
                State::Lf if b == 10 => self.state = State::Size,
                State::Status | State::Header | State::Size | State::Trailer => {
                    match self.state {
                        State::Status | State::Header => {
                            self.header_bytes += 1;
                            if self.header_bytes > HEADERS {
                                return Err(Limit);
                            }
                        }
                        State::Trailer => {
                            self.trailer_bytes += 1;
                            if self.trailer_bytes > TRAILERS {
                                return Err(Limit);
                            }
                        }
                        _ => {}
                    }
                    if b == 10 {
                        if self.line.pop() != Some(13) {
                            return Err(Invalid);
                        }
                        let mut line = std::mem::take(&mut self.line);
                        self.process(&line)?;
                        line.clear();
                        self.line = line;
                    } else {
                        if self.line.last() == Some(&13) {
                            return Err(Invalid);
                        }
                        if self.line.len() >= LINE {
                            return Err(Limit);
                        }
                        self.line.push(b);
                    }
                }
                _ => return Err(Invalid),
            }
            i += count;
        }
        Ok(i)
    }

    fn process(&mut self, line: &[u8]) -> Result<()> {
        match self.state {
            State::Status => {
                if !line.starts_with(b"HTTP/1.1 ") || line.get(12) != Some(&32) || !visible(line) {
                    return Err(Invalid);
                }
                self.status = number(&line[9..12], 10)? as u16;
                if !(100..600).contains(&self.status) {
                    return Err(Invalid);
                }
                if self.status == 101 {
                    return Err(Unsupported);
                }
                self.state = State::Header;
            }
            State::Header if line.is_empty() => {
                if self.chunked && self.length.is_some() {
                    return Err(Invalid);
                }
                if self.status < 200 || self.status == 204 {
                    if self.chunked || self.length.is_some() {
                        return Err(Invalid);
                    }
                    if self.status < 200 {
                        self.headers.clear();
                        self.state = State::Status;
                    } else {
                        self.state = State::Done;
                    }
                } else if self.head || self.status == 304 {
                    self.state = State::Done;
                } else if self.chunked {
                    self.state = State::Size;
                } else if let Some(n) = self.length {
                    if n > self.output_left {
                        return Err(Limit);
                    }
                    self.state = if n == 0 { State::Done } else { State::Fixed(n) };
                } else {
                    self.state = State::Close;
                }
            }
            State::Trailer if line.is_empty() => self.state = State::Done,
            State::Header | State::Trailer => {
                let colon = line.iter().position(|&b| b == 58).ok_or(Invalid)?;
                if colon == 0 || !line[..colon].iter().copied().all(token) || !visible(line) {
                    return Err(Invalid);
                }
                let name = std::str::from_utf8(&line[..colon])
                    .map_err(|_| Invalid)?
                    .to_ascii_lowercase();
                let value = line[colon + 1..].trim_ascii();
                if self.state == State::Trailer {
                    if matches!(
                        name.as_str(),
                        "content-length"
                            | "transfer-encoding"
                            | "content-encoding"
                            | "host"
                            | "trailer"
                    ) {
                        return Err(Invalid);
                    }
                    return Ok(());
                }
                if self.headers.len() >= 128 {
                    return Err(Limit);
                }
                match name.as_str() {
                    "content-length" => {
                        if self.length.replace(number(value, 10)?).is_some() {
                            return Err(Invalid);
                        }
                    }
                    "transfer-encoding" => {
                        if self.chunked {
                            return Err(Invalid);
                        }
                        if !value.eq_ignore_ascii_case(b"chunked") {
                            return Err(Unsupported);
                        }
                        self.chunked = true;
                    }
                    "content-encoding" if !value.eq_ignore_ascii_case(b"identity") => {
                        return Err(Unsupported);
                    }
                    _ => {}
                }
                self.headers.push((name, value.to_vec()));
            }
            State::Size => {
                let n = chunk_size(line)?;
                if n > self.output_left {
                    return Err(Limit);
                }
                self.state = if n == 0 {
                    State::Trailer
                } else {
                    State::Chunk(n)
                };
            }
            _ => return Err(Invalid),
        }
        Ok(())
    }

    pub fn finish(&mut self) -> Result<()> {
        match self.state {
            State::Close | State::Done => {
                self.state = State::Done;
                Ok(())
            }
            State::Failed => Err(Invalid),
            _ => {
                self.state = State::Failed;
                Err(Incomplete)
            }
        }
    }
}

/// Nur Origin-Form, keine vom Aufrufer frei eingesetzten Kopfzeilen.
pub fn request(host: &str, path: &str, head: bool) -> Result<Vec<u8>> {
    if host.is_empty()
        || host.len() > 260
        || !host
            .bytes()
            .all(|v| v.is_ascii_alphanumeric() || b".-:[]".contains(&v))
        || !path.starts_with('/')
        || path.contains('#')
        || !path.bytes().all(|v| v.is_ascii_graphic())
    {
        return Err(Invalid);
    }
    if path.len() > LINE - 17 {
        return Err(Limit);
    }
    let method = if head { "HEAD" } else { "GET" };
    Ok(format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n").into_bytes())
}

pub fn write_chunk(bytes: &[u8], out: &mut Vec<u8>) {
    out.extend_from_slice(format!("{:x}\r\n", bytes.len()).as_bytes());
    out.extend_from_slice(bytes);
    out.extend_from_slice(b"\r\n");
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn splits() {
        let mut raw=b"HTTP/1.1 103 Early Hints\r\nX: y\r\n\r\nHTTP/1.1 200 OK\r\nTransfer-Encoding: Chunked\r\n\r\n".to_vec();
        write_chunk(b"hello", &mut raw);
        write_chunk(b" world", &mut raw);
        write_chunk(b"", &mut raw);
        for i in 0..=raw.len() {
            let mut r = Response::new(false, raw.len(), 11);
            let b = Budget::new(raw.len() as u64);
            let mut body = vec![];
            for part in [&raw[..i], &raw[i..]] {
                assert_eq!(
                    r.feed(part, &b, |x| body.extend_from_slice(x)),
                    Ok(part.len())
                );
            }
            r.finish().unwrap();
            assert_eq!(r.status(), 200);
            assert_eq!(r.headers().len(), 1);
            assert_eq!(body, b"hello world");
        }
    }
    #[test]
    fn frames() {
        let budget = Budget::unlimited();
        let data = b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabcNEXT";
        for head in [true, false] {
            let mut r = Response::new(head, 200, 3);
            assert_eq!(
                r.feed(data, &budget, |_| {}),
                Ok(data.len() - if head { 7 } else { 4 })
            );
            assert!(r.done());
        }
        let mut r = Response::new(false, 200, 3);
        r.feed(b"HTTP/1.1 200 OK\r\n\r\nabc", &budget, |_| {})
            .unwrap();
        assert!(!r.done());
        r.finish().unwrap();
        assert!(request("example.org", "/a\r\nX: y", false).is_err());
        assert!(request("a\nb", "/", true).is_err());
    }
    #[test]
    fn failures() {
        let parse = |s: &str, b: &Budget| {
            let mut r = Response::new(false, 200, 4);
            r.feed(format!("HTTP/1.1 200 OK\r\n{s}").as_bytes(), b, |_| {})?;
            r.finish()
        };
        let b = Budget::unlimited();
        for bad in [
            "Content-Length: 0\r\nContent-Length: 0\r\n\r\n",
            "Transfer-Encoding: chunked\r\nContent-Length: 0\r\n\r\n",
            "X : v\r\n",
            "\n",
            "Transfer-Encoding: chunked\r\n\r\n1\r\naX",
            "Transfer-Encoding: chunked\r\n\r\n0\r\nContent-Length: 1\r\n\r\n",
        ] {
            assert_eq!(parse(bad, &b), Err(Invalid));
        }
        assert_eq!(
            parse("Content-Encoding: gzip\r\n\r\n", &b),
            Err(Unsupported)
        );
        assert_eq!(parse("Content-Length: 5\r\n\r\n", &b), Err(Limit));
        assert_eq!(parse("Content-Length: 4\r\n\r\nabc", &b), Err(Incomplete));
        assert_eq!(parse("\r\n", &Budget::new(1)), Err(Budget));
    }
}

#[test]
fn extensions() {
    assert_eq!(chunk_size(br#"ab ;a = "a;\"b";b; c=val"#), Ok(171));
    for v in [
        b"0;".as_slice(),
        b"3;a=",
        b"0;a=\"bad",
        b"1;=a",
        b"1;foo=bad val",
        b"0 ",
    ] {
        assert_eq!(chunk_size(v), Err(Invalid));
    }
}
