// SPDX-License-Identifier: GPL-3.0-or-later
//! Eine Bearbeitung als Rezept. Es steht im Verzeichnis der Mediathek, die Bilddatei ändert sich nie.
use alloc::{string::String, vec::Vec};
use grafik::png::Picture;

/// Der Zuschnitt zählt in Zehntausendsteln des schon gedrehten Bilds.
pub const FULL: u16 = 10_000;
/// Schmaler als so viel davon wird ein Zuschnitt nie.
pub const LEAST: u16 = 500;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Recipe {
    /// Vierteldrehungen nach rechts
    pub turns: u8,
    /// Links, oben, rechts, unten
    pub crop: [u16; 4],
    /// Helligkeit, Kontrast und Farbe, je von -100 bis 100
    pub tone: [i8; 3],
}
impl Default for Recipe {
    fn default() -> Self {
        Recipe { turns: 0, crop: [0, 0, FULL, FULL], tone: [0; 3] }
    }
}
impl Recipe {
    pub fn is_plain(&self) -> bool {
        *self == Self::default()
    }
    /// Was aus einer Datei kam, gilt nur in seinen Grenzen.
    pub fn checked(self) -> Option<Self> {
        let [left, top, right, bottom] = self.crop;
        let good = self.turns < 4 && right <= FULL && bottom <= FULL && left.checked_add(LEAST)? <= right && top.checked_add(LEAST)? <= bottom
            && self.tone.iter().all(|value| (-100..=100).contains(value));
        good.then_some(self)
    }
    /// Dreht um ein Viertel nach rechts, der Zuschnitt dreht sich mit.
    pub fn turn(&mut self) {
        let [left, top, right, bottom] = self.crop;
        self.turns = (self.turns + 1) % 4;
        self.crop = [FULL - bottom, left, FULL - top, right];
    }
    /// So groß ist das Ergebnis.
    pub fn size(&self, width: u32, height: u32) -> (u32, u32) {
        let (width, height) = if self.turns % 2 == 1 { (height, width) } else { (width, height) };
        let part = |all: u32, from: u16, to: u16| (cut(all, to) - cut(all, from)).max(1);
        (part(width, self.crop[0], self.crop[2]), part(height, self.crop[1], self.crop[3]))
    }
    /// In Worten für die Infospalte
    pub fn words(&self) -> String {
        let pairs = [("Heller", "Dunkler"), ("Mehr Kontrast", "Weniger Kontrast"), ("Kräftigere Farben", "Blassere Farben")];
        let mut all: Vec<&str> = pairs.iter().zip(self.tone).filter(|(_, value)| *value != 0).map(|(pair, value)| if value > 0 { pair.0 } else { pair.1 }).collect();
        if self.tone[2] == -100 {
            *all.last_mut().unwrap() = "Schwarz-weiß";
        }
        if self.turns != 0 {
            all.push("gedreht");
        }
        if self.crop != Self::default().crop {
            all.push("zugeschnitten");
        }
        let mut text = String::new();
        for (i, word) in all.into_iter().enumerate() {
            let mut letters = word.chars();
            let first = letters.next().unwrap();
            if i > 0 {
                text.push_str(", ");
                text.extend(first.to_lowercase());
            } else {
                text.extend(first.to_uppercase());
            }
            text.push_str(letters.as_str());
        }
        text
    }
    /// Das fertige Bild. `cropped` = false lässt den Zuschnitt weg, dann sieht man beim Bearbeiten, was wegfällt.
    pub fn apply(&self, picture: &Picture, cropped: bool) -> Picture {
        let (width, height) = (picture.width as usize, picture.height as usize);
        let (wide, high) = if self.turns % 2 == 1 { (height, width) } else { (width, height) };
        let crop = if cropped { self.crop } else { Self::default().crop };
        let (left, top) = (cut(wide as u32, crop[0]) as usize, cut(high as u32, crop[1]) as usize);
        let (new_width, new_height) = Recipe { crop, ..*self }.size(picture.width as u32, picture.height as u32);
        let curve = self.curve();
        let (color, toned) = (i32::from(self.tone[2]) + 100, self.tone != [0; 3]);
        let mut pixels = Vec::with_capacity((new_width * new_height) as usize);
        for y in top..top + new_height as usize {
            pixels.extend((left..left + new_width as usize).map(|x| {
                let pixel = picture.pixels[match self.turns {
                    0 => y * width + x,
                    1 => (height - 1 - x) * width + y,
                    2 => (height - 1 - y) * width + width - 1 - x,
                    _ => x * width + width - 1 - y,
                }];
                if !toned {
                    return pixel;
                }
                let parts = [16, 8, 0].map(|shift| i32::from(curve[(pixel >> shift & 255) as usize]));
                let gray = (parts[0] * 77 + parts[1] * 151 + parts[2] * 28) >> 8;
                parts.iter().fold(pixel >> 24, |all, part| all << 8 | (gray + (part - gray) * color / 100).clamp(0, 255) as u32)
            }));
        }
        Picture { width: new_width as i32, height: new_height as i32, pixels }
    }
    /// Helligkeit und Kontrast. Schwarz und Weiß bleiben beim Aufhellen, wo sie sind.
    fn curve(&self) -> [u8; 256] {
        let [light, contrast, _] = self.tone.map(i32::from);
        core::array::from_fn(|i| {
            let value = i as i32;
            let value = value + light * value * (255 - value) / (255 * 100);
            (128 + (value - 128) * (100 + contrast * 7 / 10) / 100).clamp(0, 255) as u8
        })
    }
}
fn cut(all: u32, at: u16) -> u32 {
    (u64::from(all) * u64::from(at) / u64::from(FULL)) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Picture {
        Picture { width: 3, height: 2, pixels: (0..6).collect() }
    }
    #[test]
    fn turning() {
        let mut recipe = Recipe::default();
        let mut seen = Vec::new();
        for _ in 0..4 {
            let picture = recipe.apply(&sample(), true);
            assert!((picture.width as u32, picture.height as u32) == recipe.size(3, 2));
            seen.push(picture.pixels);
            recipe.turn();
        }
        assert!(recipe.is_plain());
        assert_eq!(seen, [[0, 1, 2, 3, 4, 5], [3, 0, 4, 1, 5, 2], [5, 4, 3, 2, 1, 0], [2, 5, 1, 4, 0, 3]]);
    }
    /// Derselbe Ausschnitt bleibt beim Drehen derselbe.
    #[test]
    fn crop_turns_along() {
        let picture = Picture { width: 20, height: 10, pixels: (0..200).collect() };
        let mut recipe = Recipe { crop: [1000, 2000, 5000, 9000], ..Recipe::default() };
        let mut first = recipe.apply(&picture, true).pixels;
        first.sort_unstable();
        for _ in 0..4 {
            recipe.turn();
            let mut now = recipe.apply(&picture, true).pixels;
            now.sort_unstable();
            assert!(now == first && recipe.checked().is_some(), "{recipe:?}");
        }
        assert!(recipe.apply(&picture, false).pixels.len() == 200);
    }
    #[test]
    fn tones() {
        let gray = Picture { width: 4, height: 1, pixels: alloc::vec![0, 0x808080, 0xffffff, 0x804020] };
        let bright = Recipe { tone: [60, 0, 0], ..Recipe::default() }.apply(&gray, true);
        assert!(bright.pixels[0] == 0 && bright.pixels[1] > 0x808080 && bright.pixels[2] == 0xffffff);
        let plain = Recipe { tone: [0, 0, -100], ..Recipe::default() }.apply(&gray, true).pixels[3];
        assert!(plain >> 16 == plain & 255 && plain >> 8 & 255 == plain & 255);
        for tone in [[100, 100, 100], [-100, -100, -100], [100, -100, 100]] {
            Recipe { tone, ..Recipe::default() }.apply(&gray, true);
        }
    }
    #[test]
    fn words_and_limits() {
        assert_eq!(Recipe { tone: [10, 0, 0], crop: [0, 0, 5000, FULL], turns: 0 }.words(), "Heller, zugeschnitten");
        assert_eq!(Recipe { tone: [0, -5, -100], turns: 1, ..Recipe::default() }.words(), "Weniger Kontrast, schwarz-weiß, gedreht");
        assert_eq!(Recipe { turns: 1, ..Recipe::default() }.words(), "Gedreht");
        assert!(Recipe { turns: 4, ..Recipe::default() }.checked().is_none() && Recipe { crop: [0, 0, 100, FULL], ..Recipe::default() }.checked().is_none());
        assert!(Recipe { crop: [u16::MAX, 0, FULL, FULL], ..Recipe::default() }.checked().is_none());
    }
}
