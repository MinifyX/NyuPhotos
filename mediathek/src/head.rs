// SPDX-License-Identifier: GPL-3.0-or-later
//! Der Anfang einer Bilddatei: Größe, Aufnahmezeit, Farbraum. Das Bild selbst wird dafür nicht entpackt. Die Datei kann von überall her
//! kommen, also gilt keine Länge darin ungeprüft.
use crate::{time, Moment};
use alloc::{vec, vec::Vec};

/// So viel vom Anfang genügt fast immer. Steht die Größe weiter hinten, kommt sie später vom Entpacken.
pub const MOST: usize = 256 << 10;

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
        "jpg" | "jpeg" | "jpe" | "jfif" | "png" => Some(Kind::Shown),
        "webp" | "heic" | "heif" | "avif" | "tif" | "tiff" | "gif" | "bmp" | "jxl" | "dng" | "cr2" | "cr3" | "nef" | "arw" | "raf" | "orf" | "rw2" => Some(Kind::Known),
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
/// Steht das Bild auf der Seite? Dann sind Breite und Höhe vertauscht.
fn is_sideways(exif: &[u8]) -> bool {
    let Some(tiff) = exif.strip_prefix(b"Exif\0\0") else { return false };
    let big = tiff.starts_with(b"MM");
    let number = |at: usize, count: usize| -> Option<usize> {
        let part = tiff.get(at..at.checked_add(count)?)?;
        let add = |sum: usize, &byte: &u8| sum << 8 | usize::from(byte);
        Some(if big { part.iter().fold(0, add) } else { part.iter().rev().fold(0, add) })
    };
    let find = || {
        let folder = number(4, 4)?;
        (0..number(folder, 2)?).map_while(|i| folder.checked_add(2 + 12 * i)).find(|&at| number(at, 2) == Some(0x112)).and_then(|at| number(at + 8, 2))
    };
    matches!(find(), Some(5..=8))
}
pub fn read(data: &[u8]) -> Option<Head> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some(Head { width: long(data, 16)?, height: long(data, 20)?, taken: None });
    }
    if !grafik::jpeg::is_jpeg(data) {
        return None;
    }
    let mut head = Head { taken: ordner::exif::taken(data).and_then(time::moment), ..Head::default() };
    let mut sideways = false;
    for (kind, part) in parts(data) {
        match kind {
            0xe1 => sideways |= is_sideways(part),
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
/// Das Farbprofil in einem JPEG oder PNG. Im JPEG kann es auf mehrere Abschnitte verteilt sein.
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
        assert!(kind(&units("a.txt")).is_none() && kind(&units(".png")).is_none() && kind(&units("jpg")).is_none());
    }
}
