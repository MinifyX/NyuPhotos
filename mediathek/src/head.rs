// SPDX-License-Identifier: GPL-3.0-or-later
//! Der Anfang einer Bilddatei: Größe, Aufnahmezeit, Farbraum. Das Bild selbst wird dafür nicht entpackt. Die Datei kann von überall her
//! kommen, also gilt keine Länge darin ungeprüft.
use crate::{avif, time, Moment};
use alloc::{vec, vec::Vec};
use bilder::{tiff, webp};

/// So viel vom Anfang genügt fast immer. Steht die Größe weiter hinten, kommt sie später vom Entpacken.
pub const MOST: usize = 256 << 10;
/// TIFF, WebP und AVIF dürfen ihre Angaben ans Ende schreiben, bis zu dieser Größe wird dafür alles gelesen.
/// shortcut: In größeren mit Angaben am Ende fehlt die Aufnahmezeit, dann gilt die der Datei. Sonst müsste das Lesen in der Datei springen.
pub const MOST_WHOLE: usize = 64 << 20;
pub fn needs_whole(data: &[u8]) -> bool {
    tiff::is_tiff(data) || webp::is_webp(data) || avif::is_avif(data)
}

#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub struct Head {
    /// So, wie es aufrecht zu sehen ist. 0 = steht nicht im Anfang
    pub width: u32,
    pub height: u32,
    pub taken: Option<Moment>,
}
/// Was davon „Fotos“ zeigen kann, und was es nur kennt
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Shown,
    Known,
}
/// Nach der Endung, ob es ein Bild ist
pub fn kind(name: &[u16]) -> Option<Kind> {
    let at = name.iter().rposition(|&unit| unit == u16::from(b'.')).filter(|&at| at > 0)?;
    let ending = ordner::names::text(&name[at + 1..]).to_ascii_lowercase();
    match ending.as_str() {
        "jpg" | "jpeg" | "jpe" | "jfif" | "png" | "webp" | "avif" | "tif" | "tiff" => Some(Kind::Shown),
        "heic" | "heif" | "gif" | "bmp" | "jxl" | "dng" | "cr2" | "cr3" | "nef" | "arw" | "raf" | "orf" | "rw2" => Some(Kind::Known),
        _ => None,
    }
}
fn word(data: &[u8], at: usize) -> Option<usize> {
    data.get(at..at.checked_add(2)?).map(|two| usize::from(two[0]) << 8 | usize::from(two[1]))
}
fn long(data: &[u8], at: usize) -> Option<u32> {
    data.get(at..at.checked_add(4)?).map(|four| u32::from_be_bytes(four.try_into().unwrap()))
}
/// Die Abschnitte eines JPEG vor dem Bild selbst: Art und Inhalt, soweit er da ist
fn parts(data: &[u8]) -> impl Iterator<Item = (u8, &[u8])> {
    let mut at = 2usize;
    core::iter::from_fn(move || {
        // Vor einer Marke darf Füllung stehen.
        while data.get(at) == Some(&0xff) && data.get(at + 1) == Some(&0xff) {
            at += 1;
        }
        let kind = *data.get(at + 1).filter(|_| data[at] == 0xff)?;
        if matches!(kind, 0xda | 0xd9) {
            return None;
        }
        let size = word(data, at + 2)?.max(2);
        let start = at + 4;
        at += 2 + size;
        Some((kind, &data[start.min(data.len())..at.min(data.len())]))
    })
}
pub fn read(data: &[u8]) -> Option<Head> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some(Head { width: long(data, 16)?, height: long(data, 20)?, taken: None });
    }
    if tiff::is_tiff(data) {
        let (width, height) = tiff::size(data).unwrap_or_default();
        return Some(Head { width, height, taken: ordner::exif::taken(data).and_then(time::moment) });
    }
    if let Some((width, height)) = webp::size(data) {
        let exif = webp::exif(data).unwrap_or_default();
        let (width, height) = if tiff::orientation(exif) >= 5 { (height, width) } else { (width, height) };
        return Some(Head { width, height, taken: ordner::exif::taken(exif).and_then(time::moment) });
    }
    if avif::is_avif(data) {
        let (width, height) = avif::size(data).unwrap_or_default();
        return Some(Head { width, height, taken: avif::exif(data).and_then(|exif| ordner::exif::taken(&exif)).and_then(time::moment) });
    }
    if !grafik::jpeg::is_jpeg(data) {
        return None;
    }
    let mut head = Head { taken: ordner::exif::taken(data).and_then(time::moment), ..Head::default() };
    let mut sideways = false;
    for (kind, part) in parts(data) {
        match kind {
            // Liegt das Bild auf der Seite, sind Breite und Höhe vertauscht.
            0xe1 => sideways |= part.strip_prefix(b"Exif\0\0").is_some_and(|exif| tiff::orientation(exif) >= 5),
            0xc0..=0xc2 => {
                let (Some(height), Some(width)) = (word(part, 1), word(part, 3)) else { break };
                (head.width, head.height) = if sideways { (height as u32, width as u32) } else { (width as u32, height as u32) };
                break;
            }
            _ => {}
        }
    }
    Some(head)
}
/// Das Farbprofil. Im JPEG kann es auf mehrere Abschnitte verteilt sein.
pub fn profile(data: &[u8]) -> Option<Vec<u8>> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        let mut at = 8usize;
        loop {
            let (size, kind) = (long(data, at)? as usize, data.get(at + 4..at + 8)?);
            let part = data.get(at + 8..(at + 8).checked_add(size)?)?;
            match kind {
                // Name, eine 0, die Art der Packung, dann zlib mit zwei Bytes Kopf
                b"iCCP" => return unpack(part.get(part.iter().position(|&byte| byte == 0)? + 4..)?),
                b"IDAT" => return None,
                _ => at += 12 + size,
            }
        }
    }
    if let Some(profile) = tiff::profile(data).or_else(|| webp::profile(data)).or_else(|| avif::profile(data)) {
        return Some(profile.to_vec());
    }
    let mut all: Vec<(u8, &[u8])> = parts(data).filter(|part| part.0 == 0xe2).filter_map(|part| part.1.strip_prefix(b"ICC_PROFILE\0"))
        .filter_map(|part| Some((*part.first()?, part.get(2..)?))).collect();
    all.sort_by_key(|part| part.0);
    (!all.is_empty()).then(|| all.iter().flat_map(|part| part.1).copied().collect())
}
/// Höchstens 4 MB, mehr hat kein Profil.
fn unpack(packed: &[u8]) -> Option<Vec<u8>> {
    let (mut given, mut out) = (false, vec![]);
    let mut more = |target: &mut Vec<u8>| -> Result<(), ()> {
        if core::mem::replace(&mut given, true) {
            return Err(());
        }
        target.extend_from_slice(packed);
        Ok(())
    };
    let mut put = |part: &[u8]| if out.len() + part.len() > 4 << 20 { Err(()) } else { out.extend_from_slice(part); Ok(()) };
    ordner::deflate::inflate(&mut more, &mut put).ok()?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ordner::names::units;

    /// Ein JPEG nur mit Kopf: Ausrichtung und Größe
    fn sample(turn: u8) -> Vec<u8> {
        let mut tiff = b"MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0".to_vec();
        tiff.extend([turn, 0, 0, 0, 0, 0, 0]);
        let exif = [&b"Exif\0\0"[..], &tiff].concat();
        let mut data = vec![0xff, 0xd8, 0xff, 0xe1, 0, exif.len() as u8 + 2];
        data.extend(exif);
        data.extend([0xff, 0xff, 0xc0, 0, 11, 8, 0x0b, 0xd0, 0x0f, 0xc0, 1, 1, 0x11, 0, 0xff, 0xda]);
        data
    }
    #[test]
    fn sizes() {
        assert_eq!(read(&sample(1)), Some(Head { width: 4032, height: 3024, taken: None }));
        assert_eq!(read(&sample(6)), Some(Head { width: 3024, height: 4032, taken: None }));
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        assert!(read(&png).is_none());
        png.extend([0, 0, 1, 0, 0, 0, 0, 7]);
        assert_eq!(read(&png), Some(Head { width: 256, height: 7, taken: None }));
        // Ein WebP mit Kamera hochkant und Zeit am Ende, dann dieselben Angaben als TIFF
        let mut exif = b"II*\0\x08\0\0\0\x04\0".to_vec();
        for (tag, kind, count, value) in [(0x100u16, 3u16, 1u32, 40u32), (0x101, 3, 1, 24), (0x112, 3, 1, 6), (0x132, 2, 20, 62)] {
            exif.extend([&tag.to_le_bytes()[..], &kind.to_le_bytes(), &count.to_le_bytes(), &value.to_le_bytes()].concat());
        }
        exif.extend(b"\0\0\0\x002026:07:01 12:30:00\0");
        let mut webp = b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\x08\0\0\0\x27\0\0\x17\0\0EXIF".to_vec();
        webp.extend((exif.len() as u32).to_le_bytes());
        webp.extend(&exif);
        let taken = time::moment([2026, 7, 1, 12, 30, 0]);
        assert!(taken.is_some() && needs_whole(&webp) && needs_whole(&exif) && !needs_whole(&png));
        assert_eq!(read(&webp), Some(Head { width: 24, height: 40, taken }));
        assert_eq!(read(&webp[..40]), Some(Head { width: 40, height: 24, taken: None }));
        assert_eq!(read(&exif), Some(Head { width: 24, height: 40, taken }));
        assert_eq!(read(&exif[..8]), Some(Head::default()));
        assert!(read(b"nichts").is_none() && read(&[]).is_none());
    }
    #[test]
    fn nothing_breaks_it() {
        let good = sample(6);
        for end in 0..good.len() {
            read(&good[..end]);
            profile(&good[..end]);
        }
        let mut seed = 7u32;
        for _ in 0..20_000 {
            let mut data = good.clone();
            for _ in 0..3 {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let at = (seed >> 8) as usize % data.len();
                data[at] = seed as u8;
            }
            read(&data);
            profile(&data);
        }
    }
    #[test]
    fn endings() {
        assert!(kind(&units("a.JPG")) == Some(Kind::Shown) && kind(&units("a.b.heic")) == Some(Kind::Known));
        assert!(["a.webp", "a.TIF", "a.tiff", "a.avif"].iter().all(|name| kind(&units(name)) == Some(Kind::Shown)));
        assert!(kind(&units("a.txt")).is_none() && kind(&units(".png")).is_none() && kind(&units("jpg")).is_none());
    }
}
