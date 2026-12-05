//! AES-128 und AES-256 nach FIPS 197-upd1 (Mai 2023) §§4 und 5.

use std::fmt;

use crate::wipe;

/// Fehler beim Verschlüsseln, Entschlüsseln oder Authentifizieren mit AES.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum AesError {
    /// Der Anbieter bietet den Vorgang nicht an.
    Unsupported,
    /// Die AES-Schlüssellänge ist weder 16 noch 32 Bytes.
    KeyLength,
    /// Die GCM-Initialisierungsfolge ist leer.
    EmptyIv,
    /// Die Länge von IV, Zusatzdaten oder Nachricht überschreitet SP 800-38D.
    InputTooLong,
    /// Der GCM-Tag stimmt nicht mit IV, Zusatzdaten und Chiffrat überein.
    Authentication,
}

impl fmt::Display for AesError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Unsupported => "Der Anbieter bietet diesen AES-Vorgang nicht an.",
            Self::KeyLength => "AES erwartet einen Schlüssel mit 16 oder 32 Bytes.",
            Self::EmptyIv => "Die GCM-Initialisierungsfolge darf nicht leer sein.",
            Self::InputTooLong => "Die Eingabe überschreitet eine GCM-Längengrenze.",
            Self::Authentication => "Die GCM-Authentifizierung ist fehlgeschlagen.",
        })
    }
}

impl std::error::Error for AesError {}

const WORDS_PER_ROUND: usize = 4;
const MAX_ROUNDS: usize = 14;

/// Der Schlüsselplan aus §5.2. Jedes Wort steht in der Byte-Reihenfolge
/// der Spezifikation, der Rundenzustand wird dagegen als LE-Zahl gepackt.
pub(crate) struct Key {
    words: [u32; WORDS_PER_ROUND * (MAX_ROUNDS + 1)],
    rounds: usize,
}

impl Key {
    pub(crate) fn new(bytes: &[u8]) -> Result<Self, AesError> {
        let rounds = match bytes.len() {
            16 => 10,
            32 => MAX_ROUNDS,
            _ => return Err(AesError::KeyLength),
        };
        let mut key = Self {
            words: [0; WORDS_PER_ROUND * (MAX_ROUNDS + 1)],
            rounds,
        };
        let (words, _) = bytes.as_chunks::<4>();
        for (slot, word) in key.words.iter_mut().zip(words) {
            *slot = u32::from_be_bytes(*word);
        }
        let nk = words.len();
        // Rcon beginnt mit x⁰ (Tabelle 5) und wird mit x fortgeschaltet.
        let mut rcon = 1;
        for i in nk..WORDS_PER_ROUND * (rounds + 1) {
            let previous = key.words[i - 1];
            let transformed = if i.is_multiple_of(nk) {
                let rotated = sub_word(previous.rotate_left(8));
                let word = rotated ^ (u32::try_from(rcon).expect("Feldbyte") << 24);
                rcon = xtime(rcon);
                word
            } else if nk == 8 && i % nk == 4 {
                sub_word(previous)
            } else {
                previous
            };
            key.words[i] = key.words[i - nk] ^ transformed;
        }
        Ok(key)
    }

    fn round_key(&self, round: usize) -> u128 {
        let index = WORDS_PER_ROUND * round;
        let mut result = 0;
        for word in self.words[index..index + WORDS_PER_ROUND].iter().rev() {
            result = (result << 32) | u128::from(word.swap_bytes());
        }
        result
    }

    pub(crate) fn encrypt(&self, block: [u8; 16]) -> [u8; 16] {
        let mut state = u128::from_le_bytes(block) ^ self.round_key(0);
        for round in 1..self.rounds {
            state = mix_columns(shift_rows::<false>(sub_bytes(state))) ^ self.round_key(round);
        }
        (shift_rows::<false>(sub_bytes(state)) ^ self.round_key(self.rounds)).to_le_bytes()
    }

    pub(crate) fn decrypt(&self, block: [u8; 16]) -> [u8; 16] {
        let mut state = u128::from_le_bytes(block) ^ self.round_key(self.rounds);
        for round in (1..self.rounds).rev() {
            let added = inverse_sub_bytes(shift_rows::<true>(state)) ^ self.round_key(round);
            // Die inverse Matrix ergibt sich aus der Vorwärtsmatrix
            // und 04 × (aᵢ XOR aᵢ₊₂) je Zeile (Gleichung 5.15).
            state = mix_columns(added ^ xtime(xtime(added ^ rotate_columns::<16>(added))));
        }
        (inverse_sub_bytes(shift_rows::<true>(state)) ^ self.round_key(0)).to_le_bytes()
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        wipe(&mut self.words);
    }
}

const BYTE_LOW: u128 = u128::from_le_bytes([1; 16]);
const BYTE_HIGH: u128 = u128::from_le_bytes([0x80; 16]);

/// Multiplikation mit x in GF(2⁸), für jedes der 16 Bytes getrennt.
/// 0x1B ist der niederwertige Teil des Moduls aus Gleichung 4.3.
const fn xtime(value: u128) -> u128 {
    let overflow = (value & BYTE_HIGH) >> 7;
    ((value & !BYTE_HIGH) << 1) ^ overflow ^ (overflow << 1) ^ (overflow << 3) ^ (overflow << 4)
}

/// Verbreitet das niederwertige Bit jedes Bytes über sein ganzes Byte.
fn broadcast(bits: u128) -> u128 {
    let twice = bits | (bits << 1);
    let four = twice | (twice << 2);
    four | (four << 4)
}

fn multiply(mut left: u128, mut right: u128) -> u128 {
    let mut result = 0;
    for _ in 0..8 {
        result ^= left & broadcast(right & BYTE_LOW);
        left = xtime(left);
        right = (right >> 1) & !BYTE_HIGH;
    }
    result
}

const SQUARE_BASIS: [u128; 8] = {
    let mut basis = [BYTE_LOW; 8];
    let mut index = 1;
    while index < basis.len() {
        basis[index] = xtime(xtime(basis[index - 1]));
        index += 1;
    }
    basis
};

// Das Quadrat eines Polynoms ist die XOR-Summe seiner quadrierten
// Basismonomiale. Der Index in der Basis hängt nur von der Bitposition ab.
fn square(value: u128) -> u128 {
    let mut result = 0;
    for (bit, basis) in SQUARE_BASIS.into_iter().enumerate() {
        result ^= broadcast((value >> bit) & BYTE_LOW) & basis;
    }
    result
}

/// Feldinverse durch Potenz 254. Die Null wird wieder zur Null (§5.1.1).
fn inverse(value: u128) -> u128 {
    let x2 = square(value);
    let x3 = multiply(x2, value);
    let x12 = square(square(x3));
    let x15 = multiply(x12, x3);
    let x240 = square(square(square(square(x15))));
    multiply(multiply(x240, x12), x2)
}

fn rotate_bytes<const BITS: u32>(value: u128) -> u128 {
    let low = u128::from_le_bytes([u8::MAX >> BITS; 16]);
    ((value & low) << BITS) | ((value & !low) >> (8 - BITS))
}

const AFFINE: u128 = u128::from_le_bytes([0x63; 16]);

fn sub_bytes(value: u128) -> u128 {
    let x = inverse(value);
    x ^ rotate_bytes::<1>(x)
        ^ rotate_bytes::<2>(x)
        ^ rotate_bytes::<3>(x)
        ^ rotate_bytes::<4>(x)
        ^ AFFINE
}

fn inverse_sub_bytes(value: u128) -> u128 {
    let x = value ^ AFFINE;
    // Die inverse lineare Abbildung aus Gleichung 5.3 besteht aus
    // den Rotationen 1, 3 und 6. Ihre Verkettung ist die Identität.
    inverse(rotate_bytes::<1>(x) ^ rotate_bytes::<3>(x) ^ rotate_bytes::<6>(x))
}

fn sub_word(word: u32) -> u32 {
    let replaced = sub_bytes(u128::from(word)) & u128::from(u32::MAX);
    u32::try_from(replaced).expect("ein Wort")
}

fn shift_rows<const INVERSE: bool>(value: u128) -> u128 {
    const ROW: u128 =
        u128::from_le_bytes([0xFF, 0, 0, 0, 0xFF, 0, 0, 0, 0xFF, 0, 0, 0, 0xFF, 0, 0, 0]);
    let first = if INVERSE { 96 } else { 32 };
    (value & ROW)
        | (value.rotate_right(first) & (ROW << 8))
        | (value.rotate_right(64) & (ROW << 16))
        | (value.rotate_left(first) & (ROW << 24))
}

/// Dreht jedes Spaltenwort nach rechts, ohne Bits zwischen den Spalten.
fn rotate_columns<const BITS: u32>(value: u128) -> u128 {
    let [a, b, c, d] = (u32::MAX >> BITS).to_le_bytes();
    let low = u128::from_le_bytes([a, b, c, d, a, b, c, d, a, b, c, d, a, b, c, d]);
    ((value >> BITS) & low) | ((value & !(low << BITS)) << (32 - BITS))
}

fn mix_columns(value: u128) -> u128 {
    let next = rotate_columns::<8>(value);
    let parity = value ^ next ^ rotate_columns::<16>(value) ^ rotate_columns::<24>(value);
    value ^ parity ^ xtime(value ^ next)
}
