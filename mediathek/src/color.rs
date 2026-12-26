// SPDX-License-Identifier: GPL-3.0-or-later
//! Farbraum: Handys speichern oft in Display P3, manche Kameras in Adobe RGB. Ohne Umrechnung sähen die Farben auf einem gewöhnlichen
//! Bildschirm blass aus. Gelesen werden Profile aus drei Grundfarben und Kurven. Alles andere bleibt, wie es ist.
use alloc::{boxed::Box, vec::Vec};

/// 1,0 bei Helligkeiten und in der Matrix
const ONE: i64 = 1 << 16;
/// Von XYZ (D50) zu sRGB ohne Kurve
const FROM_XYZ: [[i64; 3]; 3] = [[205_380, -105_963, -32_153], [-64_145, 125_576, 2_192], [4_715, -15_007, 92_094]];

/// `base` hoch `power`, beide mit 16 Stellen hinter dem Komma, `base` höchstens 1
fn raise(base: i64, power: i64) -> i64 {
    if base <= 0 {
        return 0;
    }
    if base >= ONE {
        return ONE;
    }
    // Logarithmus zur Basis 2: erst die ganzen Stellen, dann bei jedem Quadrat eine weitere
    let whole = i64::from(base.leading_zeros()) - 47;
    let (mut left, mut log) = ((base as u64) << (14 + whole), 0i64);
    for bit in (0..16).rev() {
        left = left * left >> 30;
        if left >= 2 << 30 {
            left >>= 1;
            log |= 1 << bit;
        }
    }
    // Negativ, denn `base` ist kleiner als 1.
    let result = (log - whole * ONE) * power >> 16;
    let (whole, part) = (result >> 16, result & 0xffff);
    // 2 hoch 1/2, 1/4, 1/8 …
    let (mut value, mut root) = (1u64 << 30, 2u64 << 30);
    for bit in (0..16).rev() {
        root = (root << 30).isqrt();
        if part >> bit & 1 != 0 {
            value = value * root >> 30;
        }
    }
    if whole < -40 { 0 } else { (value >> (14 - whole)) as i64 }
}
/// Die Kurve von sRGB
fn srgb(value: i64) -> i64 {
    if value <= 2651 { value * 100 / 1292 } else { raise((value * 1000 + 55 * ONE) / 1055, 157_286) }
}
struct Profile<'a>(&'a [u8]);
impl Profile<'_> {
    fn long(&self, at: usize) -> Option<i64> {
        self.0.get(at..at.checked_add(4)?).map(|four| i32::from_be_bytes(four.try_into().unwrap()).into())
    }
    fn word(&self, at: usize) -> Option<i64> {
        self.0.get(at..at.checked_add(2)?).map(|two| u16::from_be_bytes(two.try_into().unwrap()).into())
    }
    fn find(&self, name: &[u8; 4]) -> Option<usize> {
        let at = (0..self.long(128)?.clamp(0, 200) as usize).map(|i| 132 + 12 * i).find(|&at| self.0.get(at..at + 4) == Some(name))?;
        usize::try_from(self.long(at + 4)?).ok()
    }
    /// Helligkeit zu jedem der 256 Werte
    fn curve(&self, name: &[u8; 4]) -> Option<Vec<i64>> {
        let at = self.find(name)?;
        let number = |i: usize| self.long(at + 12 + 4 * i);
        let steps = (0..256).map(|i| (i * ONE + 127) / 255);
        Some(match self.0.get(at..at + 4)? {
            b"curv" => match self.long(at + 8)? {
                0 => steps.collect(),
                1 => {
                    let power = self.word(at + 12)? << 8;
                    steps.map(|value| raise(value, power)).collect()
                }
                count @ 2..=65_536 => (0..256).map(|i| {
                    let place = i * (count - 1);
                    let (a, b) = (self.word(at + 12 + 2 * (place / 255) as usize)?, self.word(at + 12 + 2 * (place / 255 + 1).min(count - 1) as usize)?);
                    Some((a * (255 - place % 255) + b * (place % 255)) / 255 * ONE / 65_535)
                }).collect::<Option<_>>()?,
                _ => return None,
            },
            b"para" => {
                // Unter `d` eine Gerade, darüber (a·x + b) hoch g
                let g = number(0)?;
                let [a, b, c, d, e, f] = match self.word(at + 8)? {
                    0 => [ONE, 0, 0, 0, 0, 0],
                    3 => [number(1)?, number(2)?, number(3)?, number(4)?, 0, 0],
                    4 => [number(1)?, number(2)?, number(3)?, number(4)?, number(5)?, number(6)?],
                    _ => return None,
                };
                if !(0..=10 * ONE).contains(&g) || [a, b, c, d, e, f].iter().any(|value| value.abs() > 10 * ONE) {
                    return None;
                }
                steps.map(|x| if x < d { (c * x >> 16) + f } else { raise((a * x >> 16) + b, g) + e }.clamp(0, ONE)).collect()
            }
            _ => return None,
        })
    }
}
/// Rechnet Farben eines Profils in sRGB um.
pub struct Table {
    curves: [Vec<i64>; 3],
    matrix: [[i64; 3]; 3],
    /// Von 4096 Helligkeiten zurück zu 256 Werten
    back: Box<[u8; 4097]>,
}
impl Table {
    /// `None`, wenn das Profil nichts ändert oder keins mit drei Grundfarben ist
    pub fn new(profile: &[u8]) -> Option<Self> {
        if profile.get(16..24)? != b"RGB XYZ " {
            return None;
        }
        let profile = Profile(profile);
        let mut colors = [[0; 3]; 3];
        for (color, name) in colors.iter_mut().zip([b"rXYZ", b"gXYZ", b"bXYZ"]) {
            let at = profile.find(name)?;
            for (i, value) in color.iter_mut().enumerate() {
                *value = profile.long(at + 8 + 4 * i).filter(|value| value.abs() <= 4 * ONE)?;
            }
        }
        let curves = [profile.curve(b"rTRC")?, profile.curve(b"gTRC")?, profile.curve(b"bTRC")?];
        let matrix = FROM_XYZ.map(|row| [0, 1, 2].map(|i| (0..3).map(|k| row[k] * colors[i][k]).sum::<i64>() >> 16));
        let plain: Vec<i64> = (0..256).map(|i| srgb((i * ONE + 127) / 255)).collect();
        let is_near = |a: i64, b: i64, most: i64| (a - b).abs() <= most;
        if (0..3).all(|i| (0..3).all(|k| is_near(matrix[i][k], if i == k { ONE } else { 0 }, 700)))
            && curves.iter().all(|curve| curve.iter().zip(&plain).all(|(&a, &b)| is_near(a, b, 500))) {
            return None;
        }
        let mut back = Box::new([255u8; 4097]);
        let (mut value, mut limit) = (0u8, srgb((ONE + 127) / 510));
        for (i, target) in back.iter_mut().enumerate() {
            while value < 255 && i as i64 * 16 > limit {
                value += 1;
                limit = if value == 255 { i64::MAX } else { srgb((i64::from(value) * 2 + 1) * ONE / 510) };
            }
            *target = value;
        }
        Some(Table { curves, matrix, back })
    }
    /// Farbe in 0xRRGGBB, was darüber steht, bleibt.
    pub fn apply(&self, pixels: &mut [u32]) {
        let mut last = (0, 0);
        for (i, pixel) in pixels.iter_mut().enumerate() {
            let color = *pixel & 0xff_ffff;
            if i == 0 || color != last.0 {
                let parts = [16, 8, 0].map(|shift| (color >> shift & 255) as usize);
                let light = [0, 1, 2].map(|i| self.curves[i][parts[i]]);
                let new = self.matrix.iter().fold(0, |all, row| {
                    let sum = (row[0] * light[0] + row[1] * light[1] + row[2] * light[2]) >> 16;
                    all << 8 | u32::from(self.back[(sum.clamp(0, ONE) as usize + 8) >> 4])
                });
                last = (color, new);
            }
            *pixel = *pixel & 0xff00_0000 | last.1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    /// Ein Profil aus Grundfarben (mal 65536) und einer Kurve
    fn build(colors: [[i32; 3]; 3], curve: &[u8]) -> Vec<u8> {
        let mut data = vec![0u8; 128];
        data[16..24].copy_from_slice(b"RGB XYZ ");
        data.extend(6u32.to_be_bytes());
        let first = 132 + 6 * 12;
        for (i, name) in [b"rXYZ", b"gXYZ", b"bXYZ"].iter().enumerate() {
            data.extend(*name);
            data.extend([(first + 20 * i) as u32, 20].map(u32::to_be_bytes).concat());
        }
        for name in [b"rTRC", b"gTRC", b"bTRC"] {
            data.extend(name);
            data.extend([first as u32 + 60, curve.len() as u32].map(u32::to_be_bytes).concat());
        }
        for color in colors {
            data.extend(b"XYZ \0\0\0\0");
            data.extend(color.map(i32::to_be_bytes).concat());
        }
        data.extend(curve);
        data
    }
    fn para() -> Vec<u8> {
        let mut curve = b"para\0\0\0\0\0\x03\0\0".to_vec();
        curve.extend([157_286i32, 62_119, 3_417, 5_072, 2_651].map(i32::to_be_bytes).concat());
        curve
    }
    const P3: [[i32; 3]; 3] = [[33_759, 15_806, -69], [19_140, 45_369, 2_745], [10_295, 4_363, 51_385]];
    const SRGB: [[i32; 3]; 3] = [[28_575, 14_581, 912], [25_237, 46_981, 6_362], [9_380, 3_974, 46_789]];

    #[test]
    fn powers() {
        // Gegen gewöhnliche Rechnung
        for (base, power) in [(0.5f64, 2.4f64), (0.01, 2.2), (0.9, 1.8), (0.2, 1.0), (0.99, 0.45), (0.0001, 1.0)] {
            let (got, want) = (raise((base * 65_536.0) as i64, (power * 65_536.0) as i64) as f64 / 65_536.0, base.powf(power));
            assert!((got - want).abs() < 0.0002, "{base} hoch {power}: {got} statt {want}");
        }
    }
    #[test]
    fn plain_profile_changes_nothing() {
        assert!(Table::new(&build(SRGB, &para())).is_none());
    }
    #[test]
    fn wide_colors() {
        let table = Table::new(&build(P3, &para())).unwrap();
        // Grau bleibt grau, dieselbe Zahl heißt in P3 ein kräftigeres Rot.
        let mut pixels = vec![0xff00_0000, 0xff80_8080, 0xffff_ffff, 0xffc8_3c32];
        table.apply(&mut pixels);
        let near = |a: u32, b: u32, most: u32| [16, 8, 0].iter().all(|shift| (a >> shift & 255).abs_diff(b >> shift & 255) <= most);
        assert!(near(pixels[0], 0, 1) && near(pixels[1], 0x808080, 2) && near(pixels[2], 0xffffff, 2), "{pixels:x?}");
        let red = pixels[3];
        assert!(red >> 24 == 255 && (red >> 16 & 255) > 0xd0 && (red >> 8 & 255) < 0x3c, "{red:x}");
    }
    #[test]
    fn broken_profiles() {
        let good = build(P3, &para());
        for end in 0..good.len() {
            Table::new(&good[..end]);
        }
        for at in 0..good.len() {
            for value in [0, 0x7f, 0xff] {
                let mut data = good.clone();
                data[at] = value;
                if let Some(table) = Table::new(&data) {
                    table.apply(&mut [0xffffff, 0x123456, 0]);
                }
            }
        }
        let gamma = build(P3, b"curv\0\0\0\0\0\0\0\x01\x02\x33");
        assert!(Table::new(&gamma).is_some());
        let table = build(P3, b"curv\0\0\0\0\0\0\0\x03\0\0\x40\0\xff\xff");
        assert!(Table::new(&table).is_some());
    }
}
