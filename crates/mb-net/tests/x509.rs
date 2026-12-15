use mb_base::Budget;
use mb_crypto::Builtin;
use mb_net::{
    der::Error,
    x509::{Certificate, parse, verify_chain},
};

const NOW: u64 = 20261214000000;
const LEAF: &[u8] = include_bytes!("certs/leaf.der");
const CA: &[u8] = include_bytes!("certs/intermediate.der");
const ROOT: &[u8] = include_bytes!("certs/root.der");

fn cert(bytes: &[u8]) -> Certificate<'_> {
    parse(bytes, &Budget::new(10000)).unwrap()
}

#[test]
fn identity() {
    let leaf = cert(LEAF);
    for name in [
        "test.example",
        "TEST.example.",
        "a.sub.example",
        "192.0.2.1",
    ] {
        assert!(leaf.matches_name(name), "{name}");
    }
    for name in [
        "unused.example",
        "sub.example",
        "a.b.sub.example",
        "*.sub.example",
        "bad..sub.example",
        "192.0.2.2",
        "test.example\0",
        "-bad.sub.example",
    ] {
        assert!(!leaf.matches_name(name), "{name}");
    }
}

#[test]
fn path() {
    let check = |leaf: &[u8], ca: &[u8], root: &[u8], now, steps| {
        verify_chain(
            &[cert(leaf), cert(ca)],
            &[cert(root)],
            "test.example",
            now,
            &Builtin,
            &Budget::new(steps),
        )
    };
    assert_eq!(check(LEAF, CA, ROOT, NOW, 300000), Ok(true));
    assert_eq!(check(LEAF, CA, ROOT, NOW, 100000), Err(Error::Budget));
    for time in [20241231235959, 20300101000001] {
        assert_eq!(check(LEAF, CA, ROOT, time, 300000), Ok(false));
    }
    for root in [
        include_bytes!("certs/other.der").as_slice(),
        include_bytes!("certs/short.der"),
    ] {
        assert_eq!(check(LEAF, CA, root, NOW, 300000), Ok(false));
    }
    assert_eq!(
        check(LEAF, include_bytes!("certs/not-ca.der"), ROOT, NOW, 300000),
        Ok(false)
    );
    let mut bad = LEAF.to_vec();
    *bad.last_mut().unwrap() ^= 1;
    assert_eq!(check(&bad, CA, ROOT, NOW, 300000), Ok(false));
    assert_eq!(
        verify_chain(
            &[cert(LEAF), cert(CA), cert(ROOT)],
            &[],
            "test.example",
            NOW,
            &Builtin,
            &Budget::unlimited()
        ),
        Ok(false)
    );
}

#[test]
fn malformed() {
    assert!(matches!(
        parse(include_bytes!("certs/unknown.der"), &Budget::unlimited()),
        Err(Error::Unsupported)
    ));
    for i in 0..LEAF.len() {
        assert!(parse(&LEAF[..i], &Budget::unlimited()).is_err());
    }
}

#[test]
fn path_search() {
    use mb_net::x509::verify_path;
    let list = [
        cert(LEAF),
        cert(ROOT),
        cert(include_bytes!("certs/not-ca.der")),
        cert(CA),
        cert(CA),
    ];
    let check = |anchors: &[Certificate<'_>], steps| {
        verify_path(
            &list,
            anchors,
            "test.example",
            NOW,
            &Builtin,
            &Budget::new(steps),
        )
    };
    assert_eq!(check(&[cert(ROOT)], 300000), Ok(true));
    assert_eq!(check(&[cert(ROOT)], 50000), Err(Error::Budget));
    assert_eq!(check(&[], 500000), Ok(false));
    assert_eq!(
        check(&[cert(include_bytes!("certs/short.der"))], 500000),
        Ok(false)
    );
    let large: Vec<_> = (0..33).map(|_| cert(LEAF)).collect();
    assert_eq!(
        verify_path(
            &large,
            &[],
            "test.example",
            NOW,
            &Builtin,
            &Budget::unlimited()
        ),
        Err(Error::Limit)
    );
}

#[test]
fn issuer_algorithms() {
    macro_rules! pair {
        ($label:literal) => {
            (
                include_bytes!(concat!("certs/", $label, "-ca.der")).as_slice(),
                include_bytes!(concat!("certs/", $label, "-leaf.der")).as_slice(),
            )
        };
    }
    for (ca, leaf) in [pair!("p256"), pair!("p384"), pair!("rsa"), pair!("pss")] {
        let check = |bytes: &[u8]| {
            verify_chain(
                &[cert(bytes)],
                &[cert(ca)],
                "test.example",
                NOW,
                &Builtin,
                &Budget::new(200000),
            )
        };
        assert_eq!(check(leaf), Ok(true));
        let mut bad = leaf.to_vec();
        *bad.last_mut().unwrap() ^= 1;
        assert_eq!(check(&bad), Ok(false));
    }
}
