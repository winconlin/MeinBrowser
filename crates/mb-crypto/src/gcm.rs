//! GCM nach NIST SP 800-38D (November 2007) §§5–7.
//! Die API verwendet ganze Bytes und volle Tags von 128 Bit.

use crate::{
    aes::{AesError, Key},
    tags_equal, wipe,
};

/// 2³⁹ − 256 Bit nach §5.2.1.1.
const MAX_TEXT: u64 = (1 << 39) - 256;
/// Das Reduktionspolynom in der Bit-Reihenfolge von Algorithmus 1.
const REDUCTION: u128 = 0xE1 << 120;

struct Ghash {
    key: u128,
    state: u128,
}

impl Ghash {
    fn new(cipher: &Key) -> Self {
        let mut bytes = cipher.encrypt([0; 16]);
        let key = u128::from_be_bytes(bytes);
        wipe(&mut bytes);
        Self { key, state: 0 }
    }

    fn block(&mut self, data: u128) {
        // Algorithmus 1. In jeder Runde entscheidet das nächste Bit
        // über eine Maske, die entweder null oder alle Bits gesetzt hat.
        let mut bits = self.state ^ data;
        let mut v = self.key;
        let mut product = 0;
        for _ in 0..128 {
            product ^= v & 0_u128.wrapping_sub(bits >> 127);
            v = (v >> 1) ^ (REDUCTION & 0_u128.wrapping_sub(v & 1));
            bits <<= 1;
        }
        self.state = product;
    }

    fn absorb(&mut self, data: &[u8]) {
        let (blocks, rest) = data.as_chunks::<16>();
        for block in blocks {
            self.block(u128::from_be_bytes(*block));
        }
        if !rest.is_empty() {
            let mut last = [0; 16];
            last.get_mut(..rest.len())
                .expect("letzter Teilblock")
                .copy_from_slice(rest);
            self.block(u128::from_be_bytes(last));
        }
    }

    fn initial(&mut self, iv: &[u8], bits: u64) -> u128 {
        // Algorithmus 4, Schritt 2. Der schnelle Fall hat genau 96 Bits.
        if let Ok(iv) = <&[u8; 12]>::try_from(iv) {
            let mut result = [0; 16];
            let (prefix, suffix) = result.split_at_mut(12);
            prefix.copy_from_slice(iv);
            suffix.copy_from_slice(&1_u32.to_be_bytes());
            return u128::from_be_bytes(result);
        }
        self.absorb(iv);
        self.block(u128::from(bits));
        let result = self.state;
        self.state = 0;
        result
    }
}

impl Drop for Ghash {
    fn drop(&mut self) {
        wipe(std::slice::from_mut(&mut self.key));
        wipe(std::slice::from_mut(&mut self.state));
    }
}

struct Lengths {
    iv: u64,
    aad: u64,
    text: u64,
}

impl Lengths {
    fn checked(iv: usize, aad: usize, text: usize) -> Result<Self, AesError> {
        fn bits(bytes: usize) -> Result<u64, AesError> {
            u64::try_from(bytes)
                .ok()
                .and_then(|length| length.checked_mul(8))
                .ok_or(AesError::InputTooLong)
        }
        if iv == 0 {
            return Err(AesError::EmptyIv);
        }
        let text = bits(text)?;
        if text > MAX_TEXT {
            return Err(AesError::InputTooLong);
        }
        Ok(Self {
            iv: bits(iv)?,
            aad: bits(aad)?,
            text,
        })
    }
}

fn crypt(cipher: &Key, initial: u128, data: &mut [u8]) {
    // Algorithmus 3 mit inc32(J₀). Der linke Teil bleibt gleich.
    let prefix = initial & (u128::MAX << 32);
    let mut counter = u32::try_from(initial & u128::from(u32::MAX)).expect("Zählerwort");
    for block in data.chunks_mut(16) {
        counter = counter.wrapping_add(1);
        let mut mask = cipher.encrypt((prefix | u128::from(counter)).to_be_bytes());
        for (byte, key) in block.iter_mut().zip(&mask) {
            *byte ^= key;
        }
        wipe(&mut mask);
    }
}

fn tag(
    cipher: &Key,
    hash: &mut Ghash,
    initial: u128,
    aad: &[u8],
    data: &[u8],
    lengths: Lengths,
) -> [u8; 16] {
    hash.absorb(aad);
    hash.absorb(data);
    hash.block((u128::from(lengths.aad) << 64) | u128::from(lengths.text));
    let mut tag = cipher.encrypt(initial.to_be_bytes());
    let mut hashed = hash.state.to_be_bytes();
    for (byte, value) in tag.iter_mut().zip(&hashed) {
        *byte ^= value;
    }
    wipe(&mut hashed);
    tag
}

pub(crate) fn seal(
    key: &[u8],
    iv: &[u8],
    aad: &[u8],
    data: &mut [u8],
) -> Result<[u8; 16], AesError> {
    let lengths = Lengths::checked(iv.len(), aad.len(), data.len())?;
    let cipher = Key::new(key)?;
    let mut hash = Ghash::new(&cipher);
    let initial = hash.initial(iv, lengths.iv);
    crypt(&cipher, initial, data);
    Ok(tag(&cipher, &mut hash, initial, aad, data, lengths))
}

pub(crate) fn open(
    key: &[u8],
    iv: &[u8],
    aad: &[u8],
    expected: &[u8; 16],
    data: &mut [u8],
) -> Result<(), AesError> {
    let lengths = Lengths::checked(iv.len(), aad.len(), data.len())?;
    let cipher = Key::new(key)?;
    let mut hash = Ghash::new(&cipher);
    let initial = hash.initial(iv, lengths.iv);
    let mut calculated = tag(&cipher, &mut hash, initial, aad, data, lengths);
    let authenticated = tags_equal(&calculated, expected);
    wipe(&mut calculated);
    if !authenticated {
        return Err(AesError::Authentication);
    }
    crypt(&cipher, initial, data);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gcm_checks_lengths_before_use() {
        assert!(matches!(Lengths::checked(0, 0, 0), Err(AesError::EmptyIv)));
        let maximum = MAX_TEXT / 8;
        if let Ok(maximum) = usize::try_from(maximum) {
            assert!(Lengths::checked(12, 0, maximum).is_ok());
            assert!(matches!(
                Lengths::checked(12, 0, maximum + 1),
                Err(AesError::InputTooLong)
            ));
        }
        if let Ok(too_many_bits) = usize::try_from(u64::MAX / 8 + 1) {
            assert!(matches!(
                Lengths::checked(12, too_many_bits, 0),
                Err(AesError::InputTooLong)
            ));
            assert!(matches!(
                Lengths::checked(too_many_bits, 0, 0),
                Err(AesError::InputTooLong)
            ));
        }
    }
}
