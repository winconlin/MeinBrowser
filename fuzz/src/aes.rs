//! AES gegen ein skalares Modell nach FIPS 197. Im Testmodell entsteht die
//! Byte-Ersetzung durch Polynomdivision und eine Suche nach Feldinversen.

use std::sync::OnceLock;

use mb_crypto::{Builtin, Provider};

pub fn aes(data: &[u8]) {
    if data.len() > crate::MAX_INPUT {
        return;
    }
    let Some((&choice, data)) = data.split_first() else {
        return;
    };
    let key_len = if choice & 1 == 0 { 16 } else { 32 };
    let Some((key, data)) = data.split_at_checked(key_len) else {
        return;
    };
    let Some(&block) = data.first_chunk::<16>() else {
        return;
    };
    let expected = model(key, block);
    let mut actual = block;
    Builtin.aes_encrypt_block(key, &mut actual).expect("AES");
    assert_eq!(actual, expected);
    Builtin
        .aes_decrypt_block(key, &mut actual)
        .expect("AES invers");
    assert_eq!(actual, block);
}

fn multiply(x: u8, y: u8) -> u8 {
    let mut polynomial = 0;
    for bit in 0..8 {
        if (y >> bit) & 1 != 0 {
            polynomial ^= u16::from(x) << bit;
        }
    }
    for bit in (8..15).rev() {
        if (polynomial >> bit) & 1 != 0 {
            polynomial ^= 0x11B << (bit - 8);
        }
    }
    u8::try_from(polynomial).expect("Restgrad kleiner als acht")
}

fn substitutions() -> &'static [u8; 256] {
    static TABLE: OnceLock<[u8; 256]> = OnceLock::new();
    TABLE.get_or_init(|| {
        std::array::from_fn(|value| {
            let value = u8::try_from(value).expect("Byte");
            let inverse = (1..=u8::MAX)
                .find(|&candidate| multiply(value, candidate) == 1)
                .unwrap_or(0);
            let mut result = 0x63;
            for bit in 0..8 {
                let mut sum = 0;
                for offset in [0, 4, 5, 6, 7] {
                    sum ^= (inverse >> ((bit + offset) % 8)) & 1;
                }
                result ^= sum << bit;
            }
            result
        })
    })
}

fn model(key: &[u8], mut block: [u8; 16]) -> [u8; 16] {
    let table = substitutions();
    let rounds = if key.len() == 16 { 10 } else { 14 };
    let mut schedule = key.to_vec();
    let mut round_constant = 1;
    while schedule.len() < (rounds + 1) * 16 {
        let start = schedule.len();
        let position = start % key.len();
        let mut word: [u8; 4] = schedule[start - 4..start].try_into().expect("ein Wort");
        if position == 0 {
            word.rotate_left(1);
        }
        if position == 0 || (key.len() == 32 && position == 16) {
            word = word.map(|byte| table[usize::from(byte)]);
        }
        if position == 0 {
            word[0] ^= round_constant;
            round_constant = multiply(round_constant, 2);
        }
        let next: [u8; 4] = std::array::from_fn(|i| word[i] ^ schedule[start - key.len() + i]);
        schedule.extend(next);
    }
    for (round, key) in schedule.chunks_exact(16).enumerate() {
        if round != 0 {
            let input = block;
            for row in 0..4 {
                for column in 0..4 {
                    let source = input[(column + row) % 4 * 4 + row];
                    block[column * 4 + row] = table[usize::from(source)];
                }
            }
            if round != rounds {
                for column in block.chunks_exact_mut(4) {
                    let input: [u8; 4] = column.try_into().expect("eine Spalte");
                    for (row, value) in column.iter_mut().enumerate() {
                        *value = multiply(input[row], 2)
                            ^ multiply(input[(row + 1) % 4], 3)
                            ^ input[(row + 2) % 4]
                            ^ input[(row + 3) % 4];
                    }
                }
            }
        }
        for (byte, key) in block.iter_mut().zip(key) {
            *byte ^= key;
        }
    }
    block
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startdateien_und_leere_eingabe() {
        aes(&[]);
        aes(include_bytes!("../seeds/aes/aes128"));
        aes(include_bytes!("../seeds/aes/aes256"));
    }
}
