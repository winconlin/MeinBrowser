use mb_base::Budget;
use mb_crypto::Builtin;
use mb_net::{
    tls13::{Client, Error, Group},
    x509::parse,
};

fn records(group: Group) -> Vec<&'static [u8]> {
    let mut bytes = match group {
        Group::X25519 => include_bytes!("certs/classic.bin").as_slice(),
        Group::X25519MlKem768 => include_bytes!("certs/hybrid.bin").as_slice(),
    };
    let mut records = vec![];
    while !bytes.is_empty() {
        let len = u16::from_be_bytes(bytes[..2].try_into().unwrap()) as usize;
        records.push(&bytes[2..2 + len]);
        bytes = &bytes[2 + len..];
    }
    records
}

#[test]
fn handshake_and_application() {
    for group in [Group::X25519, Group::X25519MlKem768] {
        let r = records(group);
        let budget = Budget::new(1_000_000);
        let anchors = [parse(include_bytes!("certs/root.der"), &budget).unwrap()];
        let mut c = Client::new(
            &Builtin,
            &anchors,
            "test.example",
            20261214000000,
            group,
            &std::array::from_fn(|i| i as u8),
        )
        .unwrap();
        assert_eq!(c.receive(r[1], &budget), Ok(0));
        assert_eq!(c.take_output(), r[0]);
        assert_eq!(c.send(b"GET /"), Err(Error::Invalid));
        for v in r[1] {
            assert!(!c.ready());
            assert_eq!(c.receive(&[*v], &budget), Ok(1));
            assert!(c.take_plaintext().is_empty());
        }
        assert!(c.ready());
        assert_eq!(c.send(b"GET /"), Ok(0));
        assert_eq!(c.take_output(), r[2]);
        let request = mb_net::http::request("test.example", "/", false).unwrap();
        assert_eq!(c.send(&request), Ok(request.len()));
        assert_eq!(c.take_output(), r[3]);
        assert_eq!(c.receive(r[4], &budget), Ok(r[4].len()));
        assert_eq!(c.receive(r[5], &budget), Ok(0));
        assert_eq!(
            c.take_plaintext(),
            b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello"
        );
        assert_eq!(c.eof(), Err(Error::Incomplete));
        assert_eq!(c.receive(r[5], &budget), Ok(r[5].len()));
        assert_eq!(c.eof(), Ok(()));
    }
}

#[test]
fn reject_tampering() {
    for group in [Group::X25519, Group::X25519MlKem768] {
        let r = records(group);
        for case in 0..4 {
            let b = Budget::new(1_000_000);
            let root = parse(include_bytes!("certs/root.der"), &b).unwrap();
            let anchors = if case == 0 { vec![] } else { vec![root] };
            let mut c = Client::new(
                &Builtin,
                &anchors,
                "test.example",
                20261214000000,
                group,
                &std::array::from_fn(|i| i as u8),
            )
            .unwrap();
            c.take_output();
            let mut server = r[1].to_vec();
            let n = 5 + u16::from_be_bytes([server[3], server[4]]) as usize;
            if case == 1 {
                server[n - 1] ^= 1;
            }
            if case == 2 {
                *server.last_mut().unwrap() ^= 1;
            }
            if case == 3 {
                server.truncate(n);
                server.extend_from_slice(r[6]);
            }
            let mut rest = server.as_slice();
            loop {
                match c.receive(rest, &b) {
                    Ok(n) => {
                        assert!(n > 0);
                        rest = &rest[n..];
                    }
                    Err(Error::Authentication) => break,
                    other => panic!("{other:?}"),
                }
            }
            assert!(!c.ready());
            assert!(c.take_output().is_empty());
            assert_eq!(c.receive(&[], &b), Err(Error::Closed));
        }
    }
}

#[test]
fn framing_and_budget() {
    for (wire, steps, err) in [
        (vec![22, 3, 3, 0x41, 1], 100, Error::Limit),
        (vec![22, 3, 3, 0, 4, 2, 4, 0, 0], 100, Error::Limit),
        (vec![22, 3, 3, 0, 4, 2, 0, 0, 0], 3, Error::Budget),
        (vec![23, 3, 3, 0, 1, 1], 100, Error::Invalid),
    ] {
        let mut c = Client::new(
            &Builtin,
            &[],
            "test.example",
            20261214000000,
            Group::X25519,
            &[0; 128],
        )
        .unwrap();
        c.take_output();
        assert_eq!(c.receive(&wire, &Budget::new(steps)), Err(err));
        assert_eq!(c.receive(&[], &Budget::unlimited()), Err(Error::Closed));
        assert!(!c.ready());
    }
}

// Die Gegenstelle spielt die separat erzeugte Testfolge ab. Sie akzeptiert
// ausschließlich die vorgesehenen verschlüsselten Bytes auf dem Loopback.
#[cfg(all(
    any(target_os = "linux", target_os = "macos"),
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
#[test]
fn https_loopback() {
    use mb_platform::network::{Interest, Reactor, Ready, Socket};
    use std::{
        io::{ErrorKind, Read, Write},
        net::TcpListener,
        time::{Duration, Instant},
    };
    for group in [Group::X25519, Group::X25519MlKem768] {
        let r = records(group);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let mut reactor = Reactor::new().unwrap();
        let id = reactor.connect(addr).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        let peer = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            for index in [0, 2, 3] {
                let mut bytes = vec![0; r[index].len()];
                socket.read_exact(&mut bytes).unwrap();
                assert_eq!(bytes, r[index]);
                if index == 0 {
                    socket.write_all(r[1]).unwrap();
                }
            }
            socket.write_all(r[4]).unwrap();
            socket.write_all(r[5]).unwrap();
        });
        let budget = Budget::new(1_000_000);
        let anchors = [parse(include_bytes!("certs/root.der"), &budget).unwrap()];
        let mut tls = Client::new(
            &Builtin,
            &anchors,
            "test.example",
            20261214000000,
            group,
            &std::array::from_fn(|i| i as u8),
        )
        .unwrap();
        let mut response = mb_net::http::Response::new(false, 1024, 128);
        let mut body = Vec::new();
        let mut pending = tls.take_output();
        let mut sent = 0;
        let mut requested = false;
        while tls.eof().is_err() {
            let event = reactor.wait(deadline).unwrap();
            assert!(matches!(event,Ready::Socket{token,..} if token==id));
            let Socket::Tcp(socket) = reactor.get(id).unwrap() else {
                panic!()
            };
            assert!(socket.take_error().unwrap().is_none());
            let mut socket = socket;
            if sent < pending.len() {
                match socket.write(&pending[sent..]) {
                    Ok(0) => panic!("Schreibende"),
                    Ok(n) => sent += n,
                    Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                    Err(e) => panic!("{e}"),
                }
            } else {
                let mut chunk = [0; 73];
                match socket.read(&mut chunk) {
                    Ok(0) => panic!("Verbindungsende ohne close_notify"),
                    Ok(n) => {
                        let mut input = &chunk[..n];
                        while !input.is_empty() {
                            let used = tls.receive(input, &budget).unwrap();
                            assert!(used > 0);
                            input = &input[used..];
                            let plain = tls.take_plaintext();
                            assert_eq!(
                                response.feed(&plain, &budget, |part| body.extend_from_slice(part)),
                                Ok(plain.len())
                            );
                            pending.extend(tls.take_output());
                        }
                    }
                    Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                    Err(e) => panic!("{e}"),
                }
            }
            if tls.ready() && !requested {
                let req = mb_net::http::request("test.example", "/", false).unwrap();
                assert_eq!(tls.send(&req), Ok(req.len()));
                pending.extend(tls.take_output());
                requested = true;
            }
            reactor
                .rearm(
                    id,
                    if sent < pending.len() {
                        Interest::Write
                    } else {
                        Interest::Read
                    },
                )
                .unwrap();
        }
        reactor.remove(id).unwrap();
        peer.join().unwrap();
        response.finish().unwrap();
        assert_eq!(response.status(), 200);
        assert_eq!(body, b"hello");
    }
}
