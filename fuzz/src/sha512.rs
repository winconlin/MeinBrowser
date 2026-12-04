//! SHA-384 und SHA-512 im Vergleich mit einem unabhängigen Modell zu
//! FIPS 180-4. Das Modell füllt die Nachricht vorab auf und berechnet die
//! Konstanten mit genauer Ganzzahlarithmetik aus Primzahlen.

use std::sync::OnceLock;

use mb_crypto::{Builtin, HashAlgorithm, Provider};

pub fn sha384(data: &[u8]) {
    check(data, HashAlgorithm::Sha384, constants().h384, 6);
}

pub fn sha512(data: &[u8]) {
    check(data, HashAlgorithm::Sha512, constants().h512, 8);
}

fn check(data: &[u8], algorithm: HashAlgorithm, initial: [u64; 8], out_words: usize) {
    if data.len() > crate::MAX_INPUT {
        return;
    }
    let Some((&control, message)) = data.split_first() else {
        return;
    };
    let expected = model(message, initial, out_words);
    let whole = Builtin.digest(algorithm, message);
    assert_eq!(whole.algorithm(), algorithm);
    assert_eq!(whole.as_bytes(), expected);

    let width = usize::from(control) + 1;
    let mut context = Builtin.hash(algorithm);
    context.update(&[]);
    for piece in message.chunks(width) {
        context.update(piece);
        context.update(&[]);
    }
    assert_eq!(context.finish().as_bytes(), expected);
}

struct Constants {
    k: [u64; 80],
    h384: [u64; 8],
    h512: [u64; 8],
}

fn constants() -> &'static Constants {
    static CONSTANTS: OnceLock<Constants> = OnceLock::new();
    CONSTANTS.get_or_init(|| {
        let mut primes = [0_u32; 80];
        let mut candidate = 2_u32;
        for i in 0..primes.len() {
            while primes[..i].iter().any(|&p| candidate.is_multiple_of(p)) {
                candidate += 1;
            }
            primes[i] = candidate;
        }
        Constants {
            k: primes.map(|p| root_fraction(p, 3)),
            h512: std::array::from_fn(|i| root_fraction(primes[i], 2)),
            h384: std::array::from_fn(|i| root_fraction(primes[i + 8], 2)),
        }
    })
}

/// Die unteren 64 Bit von floor(ᵉ√(p × 2^(64e))). Die ersten 80 Primzahlen
/// sind kleiner als 512. Ihre Quadrat- und Kubikwurzeln brauchen vor dem
/// Komma höchstens fünf Bit.
fn root_fraction(prime: u32, exponent: usize) -> u64 {
    let mut scaled = [0_u32; 8];
    scaled[2 * exponent] = prime;
    let mut root = 0;
    for bit in (0..69).rev() {
        let trial = root | 1_u128 << bit;
        let mut power = [0_u32; 8];
        power[0] = 1;
        for _ in 0..exponent {
            let mut carry = 0;
            for digit in &mut power {
                let product = u128::from(*digit) * trial + carry;
                *digit = u32::try_from(product & u128::from(u32::MAX)).expect("32 Bit");
                carry = product >> 32;
            }
            assert_eq!(carry, 0);
        }
        if power.iter().rev().cmp(scaled.iter().rev()).is_le() {
            root = trial;
        }
    }
    u64::try_from(root & u128::from(u64::MAX)).expect("64 Bit")
}

#[allow(clippy::manual_rotate)]
fn rotr(word: u64, bits: u32) -> u64 {
    (word >> bits) | (word << (64 - bits))
}

fn model(message: &[u8], mut hash: [u64; 8], out_words: usize) -> Vec<u8> {
    let mut padded = message.to_vec();
    padded.push(0x80);
    while padded.len() % 128 != 112 {
        padded.push(0);
    }
    let bits = u128::try_from(message.len()).expect("begrenzte Nachricht") * 8;
    padded.extend_from_slice(&bits.to_be_bytes());
    for block in padded.chunks_exact(128) {
        let mut words = [0; 16];
        for (word, bytes) in words.iter_mut().zip(block.chunks_exact(8)) {
            *word = u64::from_be_bytes(bytes.try_into().expect("ein Wort"));
        }
        let mut work = hash;
        for (round, &constant) in constants().k.iter().enumerate() {
            let index = round % 16;
            if round >= 16 {
                let x = words[(index + 1) % 16];
                let y = words[(index + 14) % 16];
                let low = rotr(x, 8) ^ (x >> 7) ^ rotr(x, 1);
                let high = (y >> 6) ^ rotr(y, 19) ^ rotr(y, 61);
                words[index] = words[index]
                    .wrapping_add(low)
                    .wrapping_add(words[(index + 9) % 16])
                    .wrapping_add(high);
            }
            let [a, b, c, _, e, f, g, h] = work;
            let choose = (e & f) | (!e & g);
            let majority = (a & b) | (c & (a | b));
            let t1 = h
                .wrapping_add(choose)
                .wrapping_add(constant)
                .wrapping_add(words[index])
                .wrapping_add(rotr(e, 18) ^ rotr(e, 41) ^ rotr(e, 14));
            let t2 = majority.wrapping_add(rotr(a, 39) ^ rotr(a, 28) ^ rotr(a, 34));
            work.rotate_right(1);
            work[0] = t1.wrapping_add(t2);
            work[4] = work[4].wrapping_add(t1);
        }
        for (word, value) in hash.iter_mut().zip(work) {
            *word = word.wrapping_add(value);
        }
    }
    hash.into_iter()
        .take(out_words)
        .flat_map(u64::to_be_bytes)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_matches_cavp() {
        // CAVP SHA384ShortMsg.rsp und SHA512ShortMsg.rsp, jeweils „Len = 8“.
        let cases = [
            (
                0xc5,
                constants().h384,
                6,
                "b52b72da75d0666379e20f9b4a79c33a329a01f06a2fb7865c9062a28c1de860ba432edfd86b4cb1cb8a75b46076e3b1",
            ),
            (
                0x21,
                constants().h512,
                8,
                "3831a6a6155e509dee59a7f451eb35324d8f8f2df6e3708894740f98fdee23889f4de5adb0c5010dfb555cda77c8ab5dc902094c52de3278f35a75ebc25f093a",
            ),
        ];
        for (byte, initial, words, expected) in cases {
            let actual: String = model(&[byte], initial, words)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect();
            assert_eq!(actual, expected);
        }
    }

    #[test]
    fn seeds_reach_both_variants() {
        let seeds: [&[u8]; 6] = [
            include_bytes!("../seeds/sha384/leer"),
            include_bytes!("../seeds/sha384/polster-ein-block"),
            include_bytes!("../seeds/sha384/polster-zwei-bloecke"),
            include_bytes!("../seeds/sha384/block"),
            include_bytes!("../seeds/sha384/block-mit-rest"),
            include_bytes!("../seeds/sha384/mehrere-bloecke"),
        ];
        for seed in seeds {
            sha384(seed);
            sha512(seed);
        }
    }
}
