use mb_base::Budget;
use mb_net::{
    der as asn,
    dns::{Message, Name},
    http::Response,
    x509 as cert,
};

pub fn der(data: &[u8]) {
    let budget = Budget::new(200000);
    if let Ok(e) = asn::parse(data, &budget) {
        assert_eq!(e.encoded, data);
        assert!(data.ends_with(e.content));
        let n = e.content.len();
        let header = if n < 128 {
            2
        } else if n <= 255 {
            3
        } else if n <= 65535 {
            4
        } else {
            5
        };
        assert_eq!(data.len(), header + n);
        assert!(asn::parse(&data[..data.len() - 1], &Budget::unlimited()).is_err());
    }
    let _ = asn::ecdsa_signature(data, 32, &budget);
}

pub fn x509(data: &[u8]) {
    if let Ok(c) = cert::parse(data, &Budget::new(300000)) {
        assert!(!c.matches_name("bad\0name"));
        assert!(!c.matches_name("*.example"));
        assert_eq!(
            mb_net::x509::verify_chain(
                &[c],
                &[],
                "test.example",
                20261214000000,
                &mb_crypto::Builtin,
                &Budget::new(100000)
            ),
            Ok(false)
        );
    }
}

pub fn dns(data: &[u8]) {
    if let Ok(m) = Message::parse(data, &Budget::new(300000))
        && let Ok(v) = m.encode(&Budget::unlimited())
    {
        assert_eq!(Message::parse(&v, &Budget::unlimited()).unwrap(), m);
    }
    // Unabhängige Konstruktion einer AAAA-Frage mit einem Label.
    let label: Vec<_> = data.iter().take(63).map(|v| b'a' + v % 26).collect();
    if label.is_empty() {
        return;
    }
    let mut raw = vec![0, 7, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0, label.len() as u8];
    raw.extend_from_slice(&label);
    raw.extend_from_slice(&[0, 0, 28, 0, 1]);
    let q = Message::query(
        7,
        Name::ascii(std::str::from_utf8(&label).unwrap()).unwrap(),
        true,
    );
    assert_eq!(q.encode(&Budget::unlimited()).unwrap(), raw);
    assert_eq!(Message::parse(&raw, &Budget::unlimited()).unwrap(), q);
}

pub fn http(data: &[u8]) {
    let data = &data[..data.len().min(32768)];
    let run = |width| {
        let mut r = Response::new(false, 32768, 32768);
        let mut body = Vec::new();
        let budget = Budget::new(32768);
        let mut consumed = 0;
        for chunk in data.chunks(width) {
            consumed += r.feed(chunk, &budget, |part| body.extend_from_slice(part))?;
            if r.done() {
                break;
            }
        }
        r.finish()?;
        Ok::<_, mb_net::http::Error>((consumed, r.status(), r.headers().to_vec(), body))
    };
    assert_eq!(run(32768), run(1));
}

#[test]
fn parser_seeds() {
    der(include_bytes!("../seeds/der/paar"));
    x509(include_bytes!("../seeds/x509/leaf"));
    dns(include_bytes!("../seeds/dns/frage"));
    http(include_bytes!("../seeds/http/chunked"));
}
