//! TLS 1.3, RFC 8446 §§5 und 7, TLS_AES_128_GCM_SHA256 ohne PSK.
use super::{Error::*, Result};
use mb_crypto::{HashAlgorithm::Sha256, Provider};

pub(super) fn clear(bytes: &mut [u8]) {
    bytes.fill(0);
    std::hint::black_box(bytes);
}

pub(super) struct Secret(pub [u8; 32]);
impl Drop for Secret {
    fn drop(&mut self) {
        clear(&mut self.0);
    }
}

impl Secret {
    fn extract(p: &dyn Provider, salt: &[u8], ikm: &[u8]) -> Result<Self> {
        let prk = p
            .hkdf_extract(Sha256, Some(salt), ikm)
            .map_err(|_| Crypto)?;
        Ok(Self(prk.as_bytes().try_into().map_err(|_| Crypto)?))
    }

    fn expand(&self, p: &dyn Provider, label: &[u8], context: &[u8], out: &mut [u8]) -> Result<()> {
        let mut info = Vec::new();
        info.extend_from_slice(&(out.len() as u16).to_be_bytes());
        info.push((6 + label.len()) as u8);
        info.extend_from_slice(b"tls13 ");
        info.extend_from_slice(label);
        info.push(context.len() as u8);
        info.extend_from_slice(context);
        p.hkdf_expand(Sha256, &self.0, &info, out)
            .map_err(|_| Crypto)
    }

    pub fn derive(&self, p: &dyn Provider, label: &[u8], digest: &[u8]) -> Result<Self> {
        let mut secret = Self([0; 32]);
        self.expand(p, label, digest, &mut secret.0)?;
        Ok(secret)
    }

    pub fn handshake(p: &dyn Provider, shared: &[u8]) -> Result<Self> {
        let early = Self::extract(p, &[0; 32], &[0; 32])?;
        early.next(p, shared)
    }

    pub fn next(&self, p: &dyn Provider, ikm: &[u8]) -> Result<Self> {
        let derived = self.derive(p, b"derived", p.digest(Sha256, &[]).as_bytes())?;
        Self::extract(p, &derived.0, ikm)
    }

    pub fn finished(&self, p: &dyn Provider, digest: &[u8]) -> Result<mb_crypto::HmacTag> {
        let key = self.derive(p, b"finished", &[])?;
        p.hmac(Sha256, &key.0, digest).ok_or(Crypto)
    }
}

pub(super) struct Traffic {
    key: [u8; 16],
    iv: [u8; 12],
    seq: u64,
}
impl Drop for Traffic {
    fn drop(&mut self) {
        clear(&mut self.key);
        clear(&mut self.iv);
    }
}

impl Traffic {
    pub fn new(p: &dyn Provider, secret: &Secret) -> Result<Self> {
        let mut t = Self {
            key: [0; 16],
            iv: [0; 12],
            seq: 0,
        };
        secret.expand(p, b"key", &[], &mut t.key)?;
        secret.expand(p, b"iv", &[], &mut t.iv)?;
        Ok(t)
    }
    fn nonce(&mut self) -> Result<[u8; 12]> {
        // Unter der AES-GCM-Grenze von 2^24.5 Records (RFC 8446 §5.5).
        if self.seq >= 1 << 24 {
            return Err(Limit);
        }
        let mut iv = self.iv;
        for (v, b) in iv[4..].iter_mut().zip(self.seq.to_be_bytes()) {
            *v ^= b;
        }
        self.seq += 1;
        Ok(iv)
    }
    pub fn seal(&mut self, p: &dyn Provider, kind: u8, msg: &[u8]) -> Result<Vec<u8>> {
        if msg.len() > 16384 {
            return Err(Limit);
        }
        let mut out = vec![23, 3, 3];
        out.extend_from_slice(&((msg.len() + 17) as u16).to_be_bytes());
        out.extend_from_slice(msg);
        out.push(kind);
        let nonce = self.nonce()?;
        let (header, data) = out.split_at_mut(5);
        let tag = p
            .aes_gcm_seal(&self.key, &nonce, header, data)
            .map_err(|_| Crypto)?;
        out.extend_from_slice(&tag);
        Ok(out)
    }
    pub fn open(
        &mut self,
        p: &dyn Provider,
        header: &[u8],
        mut data: Vec<u8>,
    ) -> Result<(u8, Vec<u8>)> {
        if data.len() < 17 {
            return Err(Invalid);
        }
        let nonce = self.nonce()?;
        let end = data.len() - 16;
        let (body, tag) = data.split_at_mut(end);
        p.aes_gcm_open(&self.key, &nonce, header, (&*tag).try_into().unwrap(), body)
            .map_err(|_| Authentication)?;
        data.truncate(data.len() - 16);
        while data.last() == Some(&0) {
            data.pop();
        }
        let kind = data.pop().ok_or(Invalid)?;
        if data.len() > 16384 {
            return Err(Limit);
        }
        Ok((kind, data))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mb_crypto::{Builtin, X25519_BASEPOINT};
    fn hex<const N: usize>(s: &str) -> [u8; N] {
        assert_eq!(s.len(), 2 * N);
        std::array::from_fn(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).unwrap())
    }
    #[test]
    fn rfc8448_section_3() {
        let p = &Builtin;
        let private = hex("49af42ba7f7994852d713ef2784bcbcaa7911de26adc5642cb634540e7ea5005");
        let peer = hex("c9828876112095fe66762bdbf7c672e156d6cc253b833df1dd69b1b04e751f0f");
        let mut shared = [0; 32];
        p.x25519(&private, &X25519_BASEPOINT, &mut shared).unwrap();
        assert_eq!(
            shared,
            hex("99381de560e4bd43d23d8e435a7dbafeb3c06e51c13cae4d5413691e529aaf2c")
        );
        p.x25519(&private, &peer, &mut shared).unwrap();
        let hs = Secret::handshake(p, &shared).unwrap();
        assert_eq!(
            hs.0,
            hex("1dc826e93606aa6fdc0aadc12f741b01046aa6b99f691ed221a9f0ca043fbeac")
        );
        let hash = hex::<32>("860c06edc07858ee8e78f0e7428c58edd6b43f2ca3e6e95f02ed063cf0e1cad8");
        let c = hs.derive(p, b"c hs traffic", &hash).unwrap();
        let s = hs.derive(p, b"s hs traffic", &hash).unwrap();
        assert_eq!(
            c.0,
            hex("b3eddb126e067f35a780b3abf45e2d8f3b1a950738f52e9600746a0e27a55a21")
        );
        assert_eq!(
            s.0,
            hex("b67b7d690cc16c4e75e54213cb2d37b4e9c912bcded9105d42befd59d391ad38")
        );
        let records = Traffic::new(p, &s).unwrap();
        assert_eq!(records.key, hex("3fce516009c21727d0f2e4e86ee403bc"));
        assert_eq!(records.iv, hex("5d313eb2671276ee13000b30"));
        let master = hs.next(p, &[0; 32]).unwrap();
        assert_eq!(
            master.0,
            hex("18df06843d13a08bf2a449844c5f8a478001bc4d4c627984d5a41da8d0402919")
        );
        let hash = hex::<32>("9608102a0f1ccc6db6250b7b7e417b1a000eaada3daae4777a7686c9ff83df13");
        assert_eq!(
            master.derive(p, b"c ap traffic", &hash).unwrap().0,
            hex("9e40646ce79a7f9dc05af8889bce6552875afa0b06df0087f792ebb7c17504a5")
        );
        assert_eq!(
            master.derive(p, b"s ap traffic", &hash).unwrap().0,
            hex("a11af9f05531f856ad47116b45a950328204b4f44bfb6b3a4b4f1f3fcb631643")
        );
    }
}
