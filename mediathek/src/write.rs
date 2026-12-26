// SPDX-License-Identifier: GPL-3.0-or-later
//! Schreibt JPEG: Vorschaubilder auf Vorrat und die fertige Fassung einer Bearbeitung. Gewöhnliches Verfahren ohne verkleinerte Farben.
use crate::{time, Moment};
use alloc::{format, vec, vec::Vec};

const ZIGZAG: [u8; 64] = [0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29,
    22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63];
/// Die Beispieltabellen aus der Norm (ITU T.81, Anhang K), für Helligkeit und Farbe
const BRIGHT: [u8; 64] = [16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55, 14, 13, 16, 24, 40, 57, 69, 56, 14, 17, 22, 29, 51, 87, 80, 62, 18, 22, 37, 56, 68, 109, 103,
    77, 24, 35, 55, 64, 81, 104, 113, 92, 49, 64, 78, 87, 103, 121, 120, 101, 72, 92, 95, 98, 112, 100, 103, 99];
const COLORED: [u8; 64] = [17, 18, 24, 47, 99, 99, 99, 99, 18, 21, 26, 66, 99, 99, 99, 99, 24, 26, 56, 99, 99, 99, 99, 99, 47, 66, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99];
/// Wie viele Zeichen je Länge, dann die Zeichen. Eine Tabelle für beides, das kostet nur wenige Prozent.
const FIRST: ([u8; 16], &[u8]) = ([0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0], &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]);
const REST: ([u8; 16], &[u8]) = ([0, 2, 1, 3, 3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 0x7d], &[
    0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21, 0x31, 0x41, 0x06, 0x13, 0x51, 0x61, 0x07, 0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xa1, 0x08, 0x23, 0x42, 0xb1, 0xc1, 0x15, 0x52,
    0xd1, 0xf0, 0x24, 0x33, 0x62, 0x72, 0x82, 0x09, 0x0a, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x43, 0x44, 0x45,
    0x46, 0x47, 0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x83,
    0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6,
    0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe1, 0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8,
    0xe9, 0xea, 0xf1, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa]);
/// cos(k·π/16) mal 4096, das nullte mal √½
const WAVE: [i32; 8] = [2896, 4017, 3784, 3406, 2896, 2276, 1567, 799];

fn wave(row: usize, at: usize) -> i32 {
    // Der Winkel ist (2·at + 1)·row·π/16, nach 32 Schritten beginnt er von vorn.
    let step = (2 * at + 1) * row % 32;
    let step = step.min(32 - step); // Der Kosinus ist dort derselbe.
    match step {
        0 => WAVE[0],
        8 => 0,
        1..=7 => WAVE[step],
        _ => -WAVE[16 - step],
    }
}
struct Bits {
    out: Vec<u8>,
    held: u32,
    count: u32,
}
impl Bits {
    fn put(&mut self, value: u32, length: u32) {
        self.held = self.held << length | value;
        self.count += length;
        while self.count >= 8 {
            let byte = (self.held >> (self.count - 8)) as u8;
            self.out.push(byte);
            if byte == 0xff {
                self.out.push(0);
            }
            self.count -= 8;
            self.held &= (1 << self.count) - 1;
        }
    }
    fn number(&mut self, value: i32, length: u32) {
        if length > 0 {
            self.put((if value < 0 { value + (1 << length) - 1 } else { value }) as u32, length);
        }
    }
}
fn codes(table: &([u8; 16], &[u8])) -> [(u32, u32); 256] {
    let (mut all, mut code, mut at) = ([(0, 0); 256], 0, 0);
    for (length, &count) in (1..).zip(&table.0) {
        for _ in 0..count {
            all[usize::from(table.1[at])] = (code, length);
            (code, at) = (code + 1, at + 1);
        }
        code <<= 1;
    }
    all
}
/// `quality` von 1 bis 100. `None`, wenn die Maße nicht passen: JPEG endet bei 65535 Punkten.
pub fn jpeg(pixels: &[u32], width: i32, height: i32, quality: i32) -> Option<Vec<u8>> {
    if !(1..=65_535).contains(&width) || !(1..=65_535).contains(&height) || pixels.len() as i64 != i64::from(width) * i64::from(height) {
        return None;
    }
    let quality = quality.clamp(1, 100);
    let part = if quality < 50 { 5000 / quality } else { 200 - 2 * quality };
    let steps = [&BRIGHT, &COLORED].map(|table| table.map(|value| ((i32::from(value) * part + 50) / 100).clamp(1, 255)));
    let mut out = vec![0xff, 0xd8, 0xff, 0xe0, 0, 16, b'J', b'F', b'I', b'F', 0, 1, 1, 0, 0, 1, 0, 1, 0, 0];
    for (i, table) in steps.iter().enumerate() {
        out.extend([0xff, 0xdb, 0, 67, i as u8]);
        out.extend(ZIGZAG.iter().map(|&at| table[usize::from(at)] as u8));
    }
    let [h, w] = [height, width].map(|side| (side as u16).to_be_bytes());
    out.extend([0xff, 0xc0, 0, 17, 8, h[0], h[1], w[0], w[1], 3, 1, 0x11, 0, 2, 0x11, 1, 3, 0x11, 1]);
    for (kind, table) in [(0, &FIRST), (0x10, &REST)] {
        out.extend([0xff, 0xc4, 0, 19 + table.1.len() as u8, kind]);
        out.extend(table.0);
        out.extend(table.1);
    }
    out.extend([0xff, 0xda, 0, 12, 3, 1, 0, 2, 0, 3, 0, 0, 63, 0]);
    let waves: [[i32; 8]; 8] = core::array::from_fn(|row| core::array::from_fn(|at| wave(row, at)));
    let (first, rest) = (codes(&FIRST), codes(&REST));
    let mut bits = Bits { out, held: 0, count: 0 };
    let (mut last, mut blocks) = ([0; 3], [[0i32; 64]; 3]);
    for top in (0..height as usize).step_by(8) {
        for left in (0..width as usize).step_by(8) {
            for i in 0..64 {
                // Am Rand wiederholt sich der letzte Punkt.
                let (x, y) = ((left + i % 8).min(width as usize - 1), (top + i / 8).min(height as usize - 1));
                let color = pixels[y * width as usize + x];
                let [r, g, b] = [16, 8, 0].map(|shift| (color >> shift & 255) as i32);
                blocks[0][i] = ((19_595 * r + 38_470 * g + 7_471 * b + 32_768) >> 16) - 128;
                blocks[1][i] = (-11_056 * r - 21_712 * g + 32_768 * b + 32_768) >> 16;
                blocks[2][i] = (32_768 * r - 27_440 * g - 5_328 * b + 32_768) >> 16;
            }
            for (i, block) in blocks.iter().enumerate() {
                let (mut half, mut full) = ([0i32; 64], [0i32; 64]);
                for (y, row) in block.chunks_exact(8).enumerate() {
                    for (u, wave) in waves.iter().enumerate() {
                        half[8 * y + u] = (row.iter().zip(wave).map(|(a, b)| a * b).sum::<i32>() + 256) >> 9;
                    }
                }
                for (v, wave) in waves.iter().enumerate() {
                    for u in 0..8 {
                        full[8 * v + u] = (0..8).map(|y| half[8 * y + u] * wave[y]).sum();
                    }
                }
                // Jetzt 2^(12 + 3 + 2) mal zu groß: die Hälfte je Richtung gehört noch dazu.
                let table = &steps[usize::from(i > 0)];
                let level = |at: usize| {
                    let (value, step) = (full[at], table[at] << 17);
                    if value < 0 { -((step / 2 - value) / step) } else { (value + step / 2) / step }
                };
                let size = |value: i32| 32 - value.unsigned_abs().leading_zeros();
                let now = level(0);
                let step = now - core::mem::replace(&mut last[i], now);
                let (code, length) = first[size(step) as usize];
                bits.put(code, length);
                bits.number(step, size(step));
                let mut zeros = 0;
                for &at in &ZIGZAG[1..] {
                    let value = level(usize::from(at));
                    if value == 0 {
                        zeros += 1;
                        continue;
                    }
                    while zeros > 15 {
                        bits.put(rest[0xf0].0, rest[0xf0].1);
                        zeros -= 16;
                    }
                    let (code, length) = rest[zeros << 4 | size(value) as usize];
                    bits.put(code, length);
                    bits.number(value, size(value));
                    zeros = 0;
                }
                if zeros > 0 {
                    bits.put(rest[0].0, rest[0].1);
                }
            }
        }
    }
    bits.put(0x7f, 7);
    let mut out = bits.out;
    out.extend([0xff, 0xd9]);
    Some(out)
}

/// Trägt die Aufnahmezeit in ein JPEG von hier ein, damit eine Kopie in der Zeitleiste neben ihrem Original steht.
pub fn with_time(data: Vec<u8>, taken: Moment) -> Vec<u8> {
    const START: usize = 20; // hinter dem ersten Abschnitt
    let ((year, month, day), clock) = (time::date(taken), taken.rem_euclid(time::DAY));
    if data.len() < START || !(1000..=9999).contains(&year) {
        return data;
    }
    // Ein Verzeichnis, das nur auf das zweite zeigt. Darin steht nur die Zeit.
    let mut part = b"\xff\xe1\0\x48Exif\0\0II\x2a\0\x08\0\0\0".to_vec();
    part.extend(b"\x01\0\x69\x87\x04\0\x01\0\0\0\x1a\0\0\0\0\0\0\0");
    part.extend(b"\x01\0\x03\x90\x02\0\x14\0\0\0\x2c\0\0\0\0\0\0\0");
    part.extend(format!("{year:04}:{month:02}:{day:02} {:02}:{:02}:{:02}\0", clock / 3600, clock / 60 % 60, clock % 60).bytes());
    [&data[..START], &part, &data[START..]].concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Der eigene Leser muss dasselbe Bild wieder herausbekommen.
    #[test]
    fn there_and_back() {
        for (width, height) in [(1, 1), (8, 8), (17, 9), (320, 213)] {
            let pixels: Vec<u32> = (0..width * height).map(|i| {
                let (x, y) = (i % width, i / width);
                ((x * 255 / width) as u32) << 16 | ((y * 255 / height) as u32) << 8 | ((x + y) * 255 / (width + height)) as u32
            }).collect();
            let data = jpeg(&pixels, width, height, 90).unwrap();
            let back = grafik::jpeg::read_up_to(&data, 16_384).unwrap();
            assert!((back.width, back.height) == (width, height));
            let sum: u64 = pixels.iter().zip(&back.pixels).map(|(a, b)| [16, 8, 0].iter().map(|s| u64::from((a >> s & 255).abs_diff(b >> s & 255))).sum::<u64>()).sum();
            assert!(sum <= 3 * 3 * pixels.len() as u64, "{width}x{height}: im Mittel {} daneben", sum as f64 / 3.0 / pixels.len() as f64);
        }
        // Grellste Kanten: Da werden die Zahlen am größten.
        let hard: Vec<u32> = (0..4096).map(|i| if (i / 64 + i) % 2 == 0 { 0xffffff } else { 0 }).collect();
        for quality in [1, 50, 100] {
            let back = grafik::jpeg::read_up_to(&jpeg(&hard, 64, 64, quality).unwrap(), 100).unwrap();
            assert!(back.width == 64);
        }
        assert!(jpeg(&hard, 64, 63, 90).is_none() && jpeg(&[], 0, 0, 90).is_none());
    }
    #[test]
    fn time_is_kept() {
        let plain = jpeg(&[0x336699; 64], 8, 8, 90).unwrap();
        let taken = time::moment([2019, 7, 3, 4, 5, 6]).unwrap();
        let data = with_time(plain, taken);
        assert_eq!(crate::head::read(&data), Some(crate::head::Head { width: 8, height: 8, taken: Some(taken) }));
        assert!(grafik::jpeg::read_up_to(&data, 100).is_some());
    }
}
