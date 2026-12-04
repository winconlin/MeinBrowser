//! HMAC nach FIPS 198-1 (Juli 2008), Abschnitte 3 bis 5.
//!
//! Der innere und äußere Hash haben getrennte Zustände. Die Nachricht kann
//! in Stücken hineingegeben werden. Die Puffer sind durch die Block- und
//! Ausgabelänge des Hashverfahrens begrenzt.

use std::hint::black_box;

use crate::{
    Digest, HashAlgorithm,
    sha256::{self, Sha256},
    sha512::{self, Sha512},
    wipe,
};

/// Die Padbytes aus FIPS 198-1, Abschnitt 3.
const IPAD: u8 = 0x36;
const OPAD: u8 = 0x5c;

const MAX_BLOCK: usize = sha512::BLOCK;
const MAX_TAG: usize = Digest::MAX_OUTPUT_LEN;

/// Ein eigener temporärer Puffer mit Schlüsselmaterial.
struct Secret<const N: usize>([u8; N]);

impl<const N: usize> Drop for Secret<N> {
    fn drop(&mut self) {
        wipe(&mut self.0);
    }
}

/// Ein vollständiger HMAC-Tag mit seinem Hashverfahren.
pub struct HmacTag {
    algorithm: HashAlgorithm,
    bytes: Secret<MAX_TAG>,
}

impl HmacTag {
    /// Erstellt einen Tag aus den Bytes eines Anbieters. Die Länge muss
    /// der Ausgabelänge des Hashverfahrens entsprechen.
    pub fn from_bytes(algorithm: HashAlgorithm, bytes: &[u8]) -> Option<Self> {
        if bytes.len() != algorithm.output_len() {
            return None;
        }
        let mut tag = Self::empty(algorithm);
        tag.bytes.0.get_mut(..bytes.len())?.copy_from_slice(bytes);
        Some(tag)
    }

    fn empty(algorithm: HashAlgorithm) -> Self {
        Self {
            algorithm,
            bytes: Secret([0; MAX_TAG]),
        }
    }

    pub fn algorithm(&self) -> HashAlgorithm {
        self.algorithm
    }

    /// Die Bytes des Tags, etwa zur Übertragung.
    pub fn as_bytes(&self) -> &[u8] {
        self.bytes
            .0
            .get(..self.algorithm.output_len())
            .expect("Ausgabelänge des Hashverfahrens")
    }

    /// Vergleicht den vollständigen Tag. Die Länge der Eingabe ist
    /// öffentlich. Bei passender Länge fließt jedes Byte in das Ergebnis ein.
    pub fn verify(&self, received: &[u8]) -> bool {
        let expected = self.as_bytes();
        if received.len() != expected.len() {
            return false;
        }
        let mut difference = 0;
        for (&a, &b) in expected.iter().zip(received) {
            difference = black_box(difference | (a ^ b));
        }
        difference == 0
    }
}

/// Ein laufender HMAC für eine einzelne Nachricht.
pub trait HmacContext: Send {
    fn update(&mut self, data: &[u8]);

    fn finish(self: Box<Self>) -> HmacTag;
}

enum KeyedHash {
    Sha256(Sha256),
    Sha512(Sha512),
}

impl KeyedHash {
    fn new(algorithm: HashAlgorithm) -> Self {
        match algorithm {
            HashAlgorithm::Sha256 => Self::Sha256(Sha256::new()),
            HashAlgorithm::Sha384 => Self::Sha512(Sha512::new_384()),
            HashAlgorithm::Sha512 => Self::Sha512(Sha512::new_512()),
        }
    }

    fn update(&mut self, data: &[u8]) {
        match self {
            Self::Sha256(hash) => hash.update_inner::<true>(data),
            Self::Sha512(hash) => hash.update_inner::<true>(data),
        }
    }

    fn finalize_into(&mut self, result: &mut [u8]) {
        match self {
            Self::Sha256(hash) => hash.finalize_into::<true>(result),
            Self::Sha512(hash) => hash.finalize_into::<true>(result),
        }
    }
}

impl Drop for KeyedHash {
    fn drop(&mut self) {
        match self {
            Self::Sha256(hash) => hash.wipe(),
            Self::Sha512(hash) => hash.wipe(),
        }
    }
}

pub(crate) struct Hmac {
    algorithm: HashAlgorithm,
    inner: KeyedHash,
    outer: KeyedHash,
}

impl Hmac {
    pub(crate) fn begin(algorithm: HashAlgorithm, key: &[u8]) -> Box<Self> {
        let mut context = Box::new(Self::new(algorithm));
        context.set_key(key);
        context
    }

    pub(crate) fn digest(algorithm: HashAlgorithm, key: &[u8], data: &[u8]) -> HmacTag {
        let mut context = Self::new(algorithm);
        context.set_key(key);
        context.inner.update(data);
        context.tag()
    }

    fn new(algorithm: HashAlgorithm) -> Self {
        Self {
            algorithm,
            inner: KeyedHash::new(algorithm),
            outer: KeyedHash::new(algorithm),
        }
    }

    fn set_key(&mut self, key: &[u8]) {
        // Schritte 1 bis 6. Den gegebenenfalls gehashten Schlüssel auf einen
        // Block auffüllen und mit den beiden Padbytes verknüpfen.
        let block_len = match self.algorithm {
            HashAlgorithm::Sha256 => sha256::BLOCK,
            HashAlgorithm::Sha384 | HashAlgorithm::Sha512 => sha512::BLOCK,
        };
        let mut padded = Secret([0; MAX_BLOCK]);
        let block = padded.0.get_mut(..block_len).expect("Blocklänge");
        if key.len() > block_len {
            let mut key_hash = KeyedHash::new(self.algorithm);
            key_hash.update(key);
            key_hash.finalize_into(block);
        } else {
            block
                .get_mut(..key.len())
                .expect("Schlüssel passt in den Block")
                .copy_from_slice(key);
        }

        for byte in block.iter_mut() {
            *byte ^= IPAD;
        }
        self.inner.update(block);
        for byte in block.iter_mut() {
            *byte ^= IPAD ^ OPAD;
        }
        self.outer.update(block);
    }

    fn tag(&mut self) -> HmacTag {
        // Schritte 7 bis 9. Der äußere Hash bekommt genau die Ausgabe
        // des inneren Hashverfahrens.
        let mut inner = Secret([0; MAX_TAG]);
        self.inner.finalize_into(&mut inner.0);
        let bytes = inner
            .0
            .get(..self.algorithm.output_len())
            .expect("Ausgabelänge des inneren Hashs");
        self.outer.update(bytes);
        let mut tag = HmacTag::empty(self.algorithm);
        self.outer.finalize_into(&mut tag.bytes.0);
        tag
    }
}

impl HmacContext for Hmac {
    fn update(&mut self, data: &[u8]) {
        self.inner.update(data);
    }

    fn finish(mut self: Box<Self>) -> HmacTag {
        self.tag()
    }
}
