//! HKDF nach RFC 5869 (Mai 2010), Abschnitte 2.2 und 2.3.

use std::fmt;

use crate::{Digest, HashAlgorithm, HmacTag, Provider, wipe};

/// Fehler bei der Ableitung nach RFC 5869.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum HkdfError {
    /// Der Anbieter konnte keinen vollständigen HMAC-Tag des gewählten
    /// Hashverfahrens liefern.
    HmacUnavailable,
    /// Der Pseudoschlüssel ist kürzer als der Hashwert.
    ShortPrk,
    /// Die gewünschte Ausgabe ist länger als 255 Hashwerte.
    OutputTooLong,
}

impl fmt::Display for HkdfError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::HmacUnavailable => "Der Anbieter konnte keinen passenden HMAC liefern.",
            Self::ShortPrk => "Der HKDF-Pseudoschlüssel ist zu kurz.",
            Self::OutputTooLong => "Die HKDF-Ausgabe ist zu lang.",
        })
    }
}

impl std::error::Error for HkdfError {}

/// Der Pseudoschlüssel aus HKDF-Extract. Sein eigener Speicher wird
/// beim Freigeben überschrieben.
pub struct HkdfPrk(HmacTag);

impl HkdfPrk {
    pub fn algorithm(&self) -> HashAlgorithm {
        self.0.algorithm()
    }

    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_bytes()
    }
}

pub(crate) fn extract(
    provider: &(impl Provider + ?Sized),
    algorithm: HashAlgorithm,
    salt: Option<&[u8]>,
    ikm: &[u8],
) -> Result<HkdfPrk, HkdfError> {
    let zeros = [0; Digest::MAX_OUTPUT_LEN];
    let default_salt = zeros.get(..algorithm.output_len()).expect("Hashlänge");
    provider
        .hmac(algorithm, salt.unwrap_or(default_salt), ikm)
        .filter(|tag| tag.algorithm() == algorithm)
        .map(HkdfPrk)
        .ok_or(HkdfError::HmacUnavailable)
}

pub(crate) fn expand(
    provider: &(impl Provider + ?Sized),
    algorithm: HashAlgorithm,
    prk: &[u8],
    info: &[u8],
    output: &mut [u8],
) -> Result<(), HkdfError> {
    let hash_len = algorithm.output_len();
    if prk.len() < hash_len {
        return Err(HkdfError::ShortPrk);
    }
    if output.len() > usize::from(u8::MAX) * hash_len {
        return Err(HkdfError::OutputTooLong);
    }

    let result = expand_blocks(provider, algorithm, prk, info, output);
    if result.is_err() {
        wipe(output);
    }
    result
}

fn expand_blocks(
    provider: &(impl Provider + ?Sized),
    algorithm: HashAlgorithm,
    prk: &[u8],
    info: &[u8],
    output: &mut [u8],
) -> Result<(), HkdfError> {
    // T(0) ist leer. Für jeden weiteren Block nimmt der HMAC den
    // vorherigen vollständigen Tag, den Kontext und ein Zählerbyte.
    let mut previous: Option<HmacTag> = None;
    for (index, chunk) in output.chunks_mut(algorithm.output_len()).enumerate() {
        let block = u8::try_from(index + 1).expect("höchstens 255 Blöcke");
        let mut context = provider
            .hmac_begin(algorithm, prk)
            .ok_or(HkdfError::HmacUnavailable)?;
        if let Some(tag) = &previous {
            context.update(tag.as_bytes());
        }
        context.update(info);
        context.update(&[block]);
        let tag = context.finish();
        if tag.algorithm() != algorithm {
            return Err(HkdfError::HmacUnavailable);
        }
        let bytes = tag
            .as_bytes()
            .get(..chunk.len())
            .ok_or(HkdfError::HmacUnavailable)?;
        chunk.copy_from_slice(bytes);
        previous = Some(tag);
    }
    Ok(())
}
