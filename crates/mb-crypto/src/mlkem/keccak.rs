//! FIPS 202, Keccak-f[1600]. Der Zustand wird in Little Endian absorbiert
//! und ausgegeben. Alle Indizes und Rundenzahlen sind öffentlich.
use crate::wipe;

fn permute(a: &mut [u64; 25]) {
    const ROT: [u32; 25] = [
        0, 1, 62, 28, 27, 36, 44, 6, 55, 20, 3, 10, 43, 25, 39, 41, 45, 15, 21, 8, 18, 2, 61, 56,
        14,
    ];
    let mut b = [0; 25];
    let mut c = [0; 5];
    let mut lfsr = 1u8;
    for _ in 0..24 {
        for x in 0..5 {
            c[x] = a[x] ^ a[x + 5] ^ a[x + 10] ^ a[x + 15] ^ a[x + 20];
        }
        for x in 0..5 {
            let d = c[(x + 4) % 5] ^ c[(x + 1) % 5].rotate_left(1);
            for y in 0..5 {
                let i = x + 5 * y;
                b[y + 5 * ((2 * x + 3 * y) % 5)] = (a[i] ^ d).rotate_left(ROT[i]);
            }
        }
        for y in (0..25).step_by(5) {
            for x in 0..5 {
                a[x + y] = b[x + y] ^ (!b[y + (x + 1) % 5] & b[y + (x + 2) % 5]);
            }
        }
        for j in 0..7 {
            a[0] ^= u64::from(lfsr & 1) << ((1 << j) - 1);
            lfsr = (lfsr << 1) ^ ((lfsr >> 7) * 0x71);
        }
    }
    wipe(&mut b);
    wipe(&mut c);
}

pub(super) struct Sponge {
    a: [u64; 25],
    rate: usize,
    pos: usize,
}
impl Drop for Sponge {
    fn drop(&mut self) {
        wipe(&mut self.a);
    }
}
impl Sponge {
    pub(super) fn new(rate: usize, suffix: u8, parts: &[&[u8]]) -> Self {
        let mut a = [0; 25];
        let mut i = 0;
        for part in parts {
            for &v in *part {
                a[i / 8] ^= u64::from(v) << (8 * (i % 8));
                i += 1;
                if i == rate {
                    permute(&mut a);
                    i = 0;
                }
            }
        }
        a[i / 8] ^= u64::from(suffix) << (8 * (i % 8));
        a[rate / 8 - 1] ^= 1 << 63;
        Self { a, rate, pos: rate }
    }
    pub(super) fn read<const N: usize>(&mut self) -> [u8; N] {
        std::array::from_fn(|_| {
            if self.pos == self.rate {
                permute(&mut self.a);
                self.pos = 0;
            }
            let i = self.pos;
            self.pos += 1;
            (self.a[i / 8] >> (8 * (i % 8))) as u8
        })
    }
}
pub(super) fn h(x: &[u8]) -> [u8; 32] {
    Sponge::new(136, 6, &[x]).read()
}
pub(super) fn g(x: &[u8], y: &[u8]) -> [u8; 64] {
    Sponge::new(72, 6, &[x, y]).read()
}
pub(super) fn shake<const N: usize>(x: &[u8], y: &[u8]) -> [u8; N] {
    Sponge::new(136, 31, &[x, y]).read()
}
