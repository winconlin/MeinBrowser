//! Kryptografie hinter einer schmalen Anbieter-Schnittstelle.
//!
//! Siehe `docs/architektur.md`, Abschnitt 4.11. Wer Kryptografie braucht,
//! spricht nur mit einem [`Provider`]. Der eigene Anbieter ist [`Builtin`];
//! ein anderer lässt sich einsetzen, ohne die Aufrufer zu ändern.
//!
//! Die Hashverfahren SHA-256, SHA-384 und SHA-512 folgen FIPS 180-4.
//! HMAC verwendet diese Verfahren nach FIPS 198-1. HKDF baut nach
//! RFC 5869 darauf auf. AES-128 und AES-256 folgen FIPS 197.
//! AES-GCM folgt NIST SP 800-38D. X25519 folgt RFC 7748.
//!
//! # Konstante Laufzeit
//!
//! SHA-256 rechnet nur mit Addition modulo 2³², Rotation, Verschiebung und
//! bitweisen Operatoren auf 32-Bit-Wörtern. Es verzweigt und liest Tabellen
//! nur nach öffentlichen Größen, dem Rundenzähler und der Länge der Daten,
//! nie nach ihrem Inhalt. Die Laufzeit hängt darum nur von der Länge ab.
//!
//! SHA-384 und SHA-512 verwenden dieselbe Kompression auf 64-Bit-Wörtern.
//! Die 80 Runden nutzen modulare Additionen, feste Rotationen und bitweise
//! Operatoren. Verzweigungen und Speicheradressen hängen nur vom gewählten
//! Verfahren, der Datenlänge, der Aufteilung der Eingabe und den
//! Schleifenindizes ab. Das ist eine Eigenschaft des Quelltexts.
//!
//! Bei HMAC sind das gewählte Hashverfahren sowie Schlüssel-, Nachrichten-
//! und Taglänge öffentlich. Die Schlüsselbytes werden nur kopiert, mit
//! festen Padbytes verknüpft und gehasht. [`HmacTag::verify`] verarbeitet
//! bei passender Länge jedes Byte. Eigene Puffer mit Schlüsselmaterial
//! werden vor der Freigabe mit Nullen überschrieben. Die Schranke durch
//! `black_box` erschwert das Entfernen dieser Schreibvorgänge durch den
//! Compiler. Compilerkopien und Register sind davon nicht erfasst.
//!
//! Bei HKDF hängen Verzweigungen und Zugriffe des eigenen Anbieters
//! nur vom Hashverfahren sowie den Längen der Eingaben und Ausgabe ab.
//! Die Zahl der HMAC-Aufrufe und die Blockzähler folgen der Ausgabelänge.
//! Der Pseudoschlüssel und die Zwischenblöcke sind HMAC-Tags, deren
//! eigene Puffer beim Freigeben überschrieben werden.
//!
//! AES berechnet die Byte-Ersetzung und ihre Umkehr durch Feldarithmetik
//! auf 16 parallelen Bytes. Es gibt keine nach Schlüssel oder Zustand
//! indizierte Tabelle. Rundenzahl und Adressen im Schlüsselplan folgen
//! der öffentlichen Schlüssellänge und dem Rundenzähler. Der eigene
//! Schlüsselplan wird beim Freigeben überschrieben.
//!
//! Bei GCM bestimmt die öffentliche Eingabelänge die Zahl der Blöcke.
//! In GHASH wird in jeder der 128 Runden mit Bitmasken gerechnet. Der
//! Tagvergleich erfasst alle 16 Bytes. Die Authentifizierung muss
//! erfolgreich sein, bevor sich der Eingabepuffer beim Öffnen ändert.
//!
//! X25519 durchläuft 255 Schritte der Montgomery-Leiter. Die Bits des
//! Skalars steuern Bitmasken für den Austausch der Koordinaten. Die
//! Feldarithmetik und die Inversion haben feste Rechenfolgen. Erst nach
//! einem Vergleich aller Ergebnisbytes wird eine Nullausgabe abgelehnt.
//! Die eigene Skalarkopie, der Leiterzustand und die Puffer für das
//! gemeinsame Geheimnis werden mit der oben beschriebenen Schranke
//! überschrieben. Der Ausgabepuffer gehört dem Aufrufer.
//!
//! Ein Vergleich von [`Digest`] mit `==` hat keine konstante
//! Laufzeit; für geheime Werte wie MACs ist er nicht gedacht.

#![forbid(unsafe_code)]

mod aes;
mod chacha;
mod ecdsa;
mod ed25519;
mod gcm;
mod hkdf;
mod hmac;
mod mlkem;
mod rsa;
mod sha256;
mod sha512;
mod x25519;

#[cfg(test)]
mod tests;

use std::fmt;

pub use aes::AesError;
pub use chacha::ChaChaError;
pub use ecdsa::EcdsaCurve;
pub use hkdf::{HkdfError, HkdfPrk};
pub use hmac::{HmacContext, HmacTag};
pub use mlkem::{Ciphertext, DecapsulationKey, EncapsulationKey};
pub use rsa::{RsaKey, RsaPadding};
pub use x25519::{X25519_BASEPOINT, X25519Error};

/// Ein Hashverfahren.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum HashAlgorithm {
    /// SHA-256 nach FIPS 180-4, Abschnitt 6.2.
    Sha256,
    /// SHA-384 nach FIPS 180-4, Abschnitt 6.5.
    Sha384,
    /// SHA-512 nach FIPS 180-4, Abschnitt 6.4.
    Sha512,
}

impl HashAlgorithm {
    /// Die Länge des Hashwerts in Bytes.
    pub const fn output_len(self) -> usize {
        match self {
            HashAlgorithm::Sha256 => 32,
            HashAlgorithm::Sha384 => 48,
            HashAlgorithm::Sha512 => 64,
        }
    }
}

/// Ein Hashwert mit seinem Verfahren.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Digest {
    algorithm: HashAlgorithm,
    /// Die Bytes des Hashwerts, dahinter Nullen.
    bytes: [u8; Digest::MAX_OUTPUT_LEN],
}

impl Digest {
    /// Die Länge von SHA-256 in Bytes. Diese Konstante stammt aus der Zeit,
    /// als SHA-256 das einzige Verfahren war.
    pub const MAX_LEN: usize = 32;

    /// Die größte Länge eines Hashwerts aller unterstützten Verfahren in Bytes.
    pub const MAX_OUTPUT_LEN: usize = 64;

    fn new(algorithm: HashAlgorithm, bytes: [u8; Digest::MAX_OUTPUT_LEN]) -> Digest {
        Digest { algorithm, bytes }
    }

    /// Ein Hashwert aus seinen Bytes, etwa für einen anderen Anbieter, der
    /// selbst rechnet. `None`, wenn die Länge nicht zum Verfahren passt.
    pub fn from_bytes(algorithm: HashAlgorithm, bytes: &[u8]) -> Option<Digest> {
        if bytes.len() != algorithm.output_len() {
            return None;
        }
        let mut buffer = [0; Digest::MAX_OUTPUT_LEN];
        buffer.get_mut(..bytes.len())?.copy_from_slice(bytes);
        Some(Digest::new(algorithm, buffer))
    }

    pub fn algorithm(&self) -> HashAlgorithm {
        self.algorithm
    }

    /// Die Bytes des Hashwerts, so viele, wie das Verfahren liefert.
    pub fn as_bytes(&self) -> &[u8] {
        self.bytes
            .get(..self.algorithm.output_len())
            .unwrap_or(&self.bytes)
    }

    /// Der Hashwert als Hexziffern in Kleinbuchstaben.
    pub fn to_hex(&self) -> String {
        const DIGITS: &[u8; 16] = b"0123456789abcdef";
        let mut text = String::with_capacity(self.as_bytes().len() * 2);
        for &byte in self.as_bytes() {
            for nibble in [byte >> 4, byte & 0x0F] {
                let digit = DIGITS.get(usize::from(nibble)).copied().unwrap_or(b'0');
                text.push(char::from(digit));
            }
        }
        text
    }
}

impl fmt::Debug for Digest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Digest({:?}, {})", self.algorithm, self.to_hex())
    }
}

/// Ein laufender Hash: Daten in beliebigen Stücken hineingeben, dann
/// abschließen. Das Ergebnis hängt nicht davon ab, wie die Daten geteilt
/// sind.
pub trait HashContext: Send {
    fn update(&mut self, data: &[u8]);

    fn finish(self: Box<Self>) -> Digest;
}

/// Überschreibt einen eigenen Puffer und gibt dem Compiler einen
/// beobachtbaren Zugriff darauf. `black_box` ist eine Optimierungsschranke
/// nach bestem Bemühen und erfasst keine Kopien des Puffers.
fn wipe<T: Copy + Default>(buffer: &mut [T]) {
    buffer.fill(T::default());
    std::hint::black_box(buffer);
}

/// Vergleicht vollständige Tags. Die Länge ist öffentlich.
fn tags_equal(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut difference = 0;
    for (&a, &b) in left.iter().zip(right) {
        difference = std::hint::black_box(difference | (a ^ b));
    }
    difference == 0
}

/// Die Schnittstelle zu einem Anbieter der Kryptografie.
pub trait Provider: Send + Sync {
    /// FIPS 203. d und z müssen unabhängig und frisch aus einem CSPRNG stammen.
    fn mlkem768_keygen(
        &self,
        _d: &[u8; 32],
        _z: &[u8; 32],
        _ek: &mut EncapsulationKey,
        _dk: &mut DecapsulationKey,
    ) -> bool {
        false
    }
    /// m muss frisch aus einem CSPRNG stammen. None bei ungültigem Schlüssel oder fehlender Unterstützung.
    fn mlkem768_encaps(
        &self,
        _ek: &EncapsulationKey,
        _m: &[u8; 32],
        _secret: &mut [u8; 32],
    ) -> Option<Ciphertext> {
        None
    }
    /// Falscher Schlüsselhash oder fehlende Unterstützung ergibt false. Ungültige Chiffretexte liefern ein Ersatzgeheimnis.
    fn mlkem768_decaps(
        &self,
        _dk: &DecapsulationKey,
        _ct: &Ciphertext,
        _secret: &mut [u8; 32],
    ) -> bool {
        false
    }

    /// RFC 8439. Jede Nonce pro Schlüssel nur einmal zum Versiegeln verwenden.
    fn chacha20_poly1305_seal(
        &self,
        _key: &[u8; 32],
        _nonce: &[u8; 12],
        _aad: &[u8],
        _data: &mut [u8],
    ) -> Result<[u8; 16], ChaChaError> {
        Err(ChaChaError::Unsupported)
    }
    /// Erst nach erfolgreicher Authentifizierung wird data verändert.
    fn chacha20_poly1305_open(
        &self,
        _key: &[u8; 32],
        _nonce: &[u8; 12],
        _aad: &[u8],
        _tag: &[u8; 16],
        _data: &mut [u8],
    ) -> Result<(), ChaChaError> {
        Err(ChaChaError::Unsupported)
    }

    /// Reines Ed25519 nach RFC 8032, mit strenger Untergruppenprüfung.
    fn ed25519_verify(&self, _key: &[u8; 32], _message: &[u8], _signature: &[u8; 64]) -> bool {
        false
    }

    /// RSA-Signaturen nach RFC 8017. Nur öffentliche Eingaben.
    fn rsa_verify(
        &self,
        _key: RsaKey<'_>,
        _padding: RsaPadding,
        _hash: HashAlgorithm,
        _message: &[u8],
        _signature: &[u8],
    ) -> bool {
        false
    }

    /// ECDSA nach FIPS 186-5. Unkomprimierter SEC1-Schlüssel (04 || x || y),
    /// Signatur r || s in fester Breite, jeweils Big Endian. DER dekodiert
    /// der Aufrufer. Nur für öffentliche Daten. Ohne Unterstützung: false.
    fn ecdsa_verify(
        &self,
        _curve: EcdsaCurve,
        _hash: HashAlgorithm,
        _key: &[u8],
        _message: &[u8],
        _signature: &[u8],
    ) -> bool {
        false
    }

    /// Beginnt einen Hash mit dem Verfahren `algorithm`.
    fn hash(&self, algorithm: HashAlgorithm) -> Box<dyn HashContext>;

    /// Der Hash eines ganzen Stücks.
    fn digest(&self, algorithm: HashAlgorithm, data: &[u8]) -> Digest {
        let mut context = self.hash(algorithm);
        context.update(data);
        context.finish()
    }

    /// Beginnt HMAC mit dem gewählten Hashverfahren und Schlüssel.
    /// `None` bedeutet, dass der Anbieter dieses Verfahren nicht anbietet.
    fn hmac_begin(&self, _algorithm: HashAlgorithm, _key: &[u8]) -> Option<Box<dyn HmacContext>> {
        None
    }

    /// Berechnet einen vollständigen HMAC-Tag für `data`.
    fn hmac(&self, algorithm: HashAlgorithm, key: &[u8], data: &[u8]) -> Option<HmacTag> {
        let mut context = self.hmac_begin(algorithm, key)?;
        context.update(data);
        Some(context.finish())
    }

    /// Erzeugt einen Pseudoschlüssel nach RFC 5869 §2.2. Bei
    /// ausgelassenem Salz verwendet der Anbieter HashLen Nullbytes.
    fn hkdf_extract(
        &self,
        algorithm: HashAlgorithm,
        salt: Option<&[u8]>,
        ikm: &[u8],
    ) -> Result<HkdfPrk, HkdfError> {
        hkdf::extract(self, algorithm, salt, ikm)
    }

    /// Leitet nach RFC 5869 §2.3 `output.len()` Bytes in `output` ab.
    /// `prk` muss mindestens HashLen Bytes umfassen. `output` kann bis zu
    /// 255 × HashLen Bytes lang sein. Bei ungültigen Längen bleibt
    /// `output` unverändert. Kann der Anbieter HMAC während der
    /// Ableitung nicht liefern, wird der Ausgabepuffer auf null gesetzt.
    fn hkdf_expand(
        &self,
        algorithm: HashAlgorithm,
        prk: &[u8],
        info: &[u8],
        output: &mut [u8],
    ) -> Result<(), HkdfError> {
        hkdf::expand(self, algorithm, prk, info, output)
    }

    /// Verschlüsselt einen einzelnen AES-128- oder AES-256-Block.
    fn aes_encrypt_block(&self, _key: &[u8], _block: &mut [u8; 16]) -> Result<(), AesError> {
        Err(AesError::Unsupported)
    }

    /// Entschlüsselt einen einzelnen AES-128- oder AES-256-Block.
    fn aes_decrypt_block(&self, _key: &[u8], _block: &mut [u8; 16]) -> Result<(), AesError> {
        Err(AesError::Unsupported)
    }

    /// Verschlüsselt den Puffer und liefert den vollständigen GCM-Tag.
    /// Der Aufrufer muss pro Schlüssel eine einmalige, nicht leere
    /// Initialisierungsfolge (IV) wählen und die Schlüsselgrenzen aus
    /// NIST SP 800-38D §8 einhalten. Bei zufällig erzeugten IVs oder
    /// IVs mit anderer Länge als 96 Bit sind nach §8.3 über alle Geräte
    /// und IV-Längen hinweg höchstens 2³² Verschlüsselungen je Schlüssel zulässig.
    fn aes_gcm_seal(
        &self,
        _key: &[u8],
        _iv: &[u8],
        _aad: &[u8],
        _data: &mut [u8],
    ) -> Result<[u8; 16], AesError> {
        Err(AesError::Unsupported)
    }

    /// Entschlüsselt den Puffer nach erfolgreicher Prüfung des vollständigen GCM-Tags.
    /// Bei einem Fehler bleibt der Puffer unverändert.
    fn aes_gcm_open(
        &self,
        _key: &[u8],
        _iv: &[u8],
        _aad: &[u8],
        _tag: &[u8; 16],
        _data: &mut [u8],
    ) -> Result<(), AesError> {
        Err(AesError::Unsupported)
    }

    /// Multipliziert `peer` mit dem geheimen Skalar nach RFC 7748 §5.
    /// Mit [`X25519_BASEPOINT`] wird daraus der eigene öffentliche Schlüssel.
    /// Das oberste Bit von `peer` wird verworfen. Nichtkanonische Koordinaten
    /// werden modulo 2²⁵⁵ − 19 verarbeitet. Eine Nullausgabe wird gemäß der
    /// Prüfung in §6.1 abgelehnt. Bei Fehlern bleibt `output` unverändert.
    /// Für geheime Ausgaben verwaltet und überschreibt der Aufrufer `output`.
    fn x25519(
        &self,
        _private: &[u8; 32],
        _peer: &[u8; 32],
        _output: &mut [u8; 32],
    ) -> Result<(), X25519Error> {
        Err(X25519Error::Unsupported)
    }
}

/// Der eigene Anbieter mit den Verfahren dieses Crates.
#[derive(Clone, Copy, Debug, Default)]
pub struct Builtin;

impl Provider for Builtin {
    fn mlkem768_keygen(
        &self,
        d: &[u8; 32],
        z: &[u8; 32],
        ek: &mut EncapsulationKey,
        dk: &mut DecapsulationKey,
    ) -> bool {
        mlkem::keygen(d, z, ek, dk);
        true
    }
    fn mlkem768_encaps(
        &self,
        ek: &EncapsulationKey,
        m: &[u8; 32],
        secret: &mut [u8; 32],
    ) -> Option<Ciphertext> {
        mlkem::encaps(ek, m, secret)
    }
    fn mlkem768_decaps(
        &self,
        dk: &DecapsulationKey,
        ct: &Ciphertext,
        secret: &mut [u8; 32],
    ) -> bool {
        mlkem::decaps(dk, ct, secret)
    }

    fn ed25519_verify(&self, key: &[u8; 32], message: &[u8], signature: &[u8; 64]) -> bool {
        ed25519::verify(key, message, signature)
    }

    fn chacha20_poly1305_seal(
        &self,
        key: &[u8; 32],
        nonce: &[u8; 12],
        aad: &[u8],
        data: &mut [u8],
    ) -> Result<[u8; 16], ChaChaError> {
        chacha::seal(key, nonce, aad, data)
    }
    fn chacha20_poly1305_open(
        &self,
        key: &[u8; 32],
        nonce: &[u8; 12],
        aad: &[u8],
        tag: &[u8; 16],
        data: &mut [u8],
    ) -> Result<(), ChaChaError> {
        chacha::open(key, nonce, aad, tag, data)
    }

    fn rsa_verify(
        &self,
        key: RsaKey<'_>,
        padding: RsaPadding,
        hash: HashAlgorithm,
        message: &[u8],
        signature: &[u8],
    ) -> bool {
        rsa::verify(key, padding, hash, message, signature)
    }

    fn ecdsa_verify(
        &self,
        curve: EcdsaCurve,
        hash: HashAlgorithm,
        key: &[u8],
        message: &[u8],
        signature: &[u8],
    ) -> bool {
        ecdsa::verify(curve, self.digest(hash, message).as_bytes(), key, signature)
    }

    fn hash(&self, algorithm: HashAlgorithm) -> Box<dyn HashContext> {
        match algorithm {
            HashAlgorithm::Sha256 => Box::new(sha256::Sha256::new()),
            HashAlgorithm::Sha384 => Box::new(sha512::Sha512::new_384()),
            HashAlgorithm::Sha512 => Box::new(sha512::Sha512::new_512()),
        }
    }

    fn digest(&self, algorithm: HashAlgorithm, data: &[u8]) -> Digest {
        match algorithm {
            HashAlgorithm::Sha256 => {
                let mut context = sha256::Sha256::new();
                context.update(data);
                context.finalize()
            }
            HashAlgorithm::Sha384 => sha512::Sha512::new_384().digest(data),
            HashAlgorithm::Sha512 => sha512::Sha512::new_512().digest(data),
        }
    }

    fn hmac_begin(&self, algorithm: HashAlgorithm, key: &[u8]) -> Option<Box<dyn HmacContext>> {
        Some(hmac::Hmac::begin(algorithm, key))
    }

    fn hmac(&self, algorithm: HashAlgorithm, key: &[u8], data: &[u8]) -> Option<HmacTag> {
        Some(hmac::Hmac::digest(algorithm, key, data))
    }

    fn aes_encrypt_block(&self, key: &[u8], block: &mut [u8; 16]) -> Result<(), AesError> {
        *block = aes::Key::new(key)?.encrypt(*block);
        Ok(())
    }

    fn aes_decrypt_block(&self, key: &[u8], block: &mut [u8; 16]) -> Result<(), AesError> {
        *block = aes::Key::new(key)?.decrypt(*block);
        Ok(())
    }

    fn aes_gcm_seal(
        &self,
        key: &[u8],
        iv: &[u8],
        aad: &[u8],
        data: &mut [u8],
    ) -> Result<[u8; 16], AesError> {
        gcm::seal(key, iv, aad, data)
    }

    fn aes_gcm_open(
        &self,
        key: &[u8],
        iv: &[u8],
        aad: &[u8],
        tag: &[u8; 16],
        data: &mut [u8],
    ) -> Result<(), AesError> {
        gcm::open(key, iv, aad, tag, data)
    }

    fn x25519(
        &self,
        private: &[u8; 32],
        peer: &[u8; 32],
        output: &mut [u8; 32],
    ) -> Result<(), X25519Error> {
        x25519::exchange(private, peer, output)
    }
}
