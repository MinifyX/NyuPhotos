// SPDX-License-Identifier: GPL-3.0-or-later
//! SHA-1 nach FIPS 180-4. Immich nennt zu jedem Bild diese Summe. Daran erkennt „Fotos“ dasselbe Bild auf der Festplatte wieder.
//! Vor Fälschungen schützt sie nicht, dafür ist sie hier auch nicht da.

pub struct Sha1 {
    state: [u32; 5],
    block: [u8; 64],
    count: u64,
}
impl Default for Sha1 {
    fn default() -> Self {
        Sha1 { state: [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476, 0xc3d2_e1f0], block: [0; 64], count: 0 }
    }
}
impl Sha1 {
    pub fn add(&mut self, mut data: &[u8]) {
        while !data.is_empty() {
            let at = (self.count % 64) as usize;
            let (now, rest) = data.split_at(data.len().min(64 - at));
            self.block[at..at + now.len()].copy_from_slice(now);
            self.count += now.len() as u64;
            data = rest;
            if self.count % 64 == 0 {
                self.turn();
            }
        }
    }
    pub fn finish(mut self) -> [u8; 20] {
        let bits = self.count.wrapping_mul(8);
        self.add(&[0x80]);
        while self.count % 64 != 56 {
            self.add(&[0]);
        }
        self.add(&bits.to_be_bytes());
        let mut sum = [0; 20];
        sum.chunks_exact_mut(4).zip(self.state).for_each(|(four, word)| four.copy_from_slice(&word.to_be_bytes()));
        sum
    }
    fn turn(&mut self) {
        let mut words = [0u32; 80];
        for (word, four) in words.iter_mut().zip(self.block.chunks_exact(4)) {
            *word = u32::from_be_bytes([four[0], four[1], four[2], four[3]]);
        }
        for i in 16..80 {
            words[i] = (words[i - 3] ^ words[i - 8] ^ words[i - 14] ^ words[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = self.state;
        for (i, word) in words.into_iter().enumerate() {
            let (mixed, add) = match i / 20 {
                0 => (b & c | !b & d, 0x5a82_7999),
                1 => (b ^ c ^ d, 0x6ed9_eba1),
                2 => (b & c | b & d | c & d, 0x8f1b_bcdc),
                _ => (b ^ c ^ d, 0xca62_c1d6u32),
            };
            let new = a.rotate_left(5).wrapping_add(mixed).wrapping_add(e).wrapping_add(add).wrapping_add(word);
            (a, b, c, d, e) = (new, a, b.rotate_left(30), c, d);
        }
        self.state.iter_mut().zip([a, b, c, d, e]).for_each(|(state, value)| *state = state.wrapping_add(value));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::{format, string::String, vec};

    fn hex(data: &[u8], part: usize) -> String {
        let mut sum = Sha1::default();
        data.chunks(part).for_each(|part| sum.add(part));
        sum.finish().iter().map(|byte| format!("{byte:02x}")).collect()
    }
    /// Die Beispiele aus FIPS 180
    #[test]
    fn known_sums() {
        assert_eq!(hex(b"", 1), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        assert_eq!(hex(b"abc", 2), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq", 7), "84983e441c3bd26ebaae4aa1f95129e5e54670f1");
        let many = vec![b'a'; 1_000_000];
        assert!(hex(&many, 1 << 16) == "34aa973cd4c4daa4f61eeb2bdbad27316534016f" && hex(&many, 63) == hex(&many, 1 << 20));
    }
}
