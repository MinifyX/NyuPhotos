// SPDX-License-Identifier: GPL-3.0-or-later
//! AVIF: der Behälter (ISO 14496-12 und 23008-12) und der Weg von den Farbebenen zu Bildpunkten. AV1 selbst entpackt `fremd/heifer-av1-dec`.
//! HEIC sieht außen gleich aus und bleibt draußen, denn gelesen werden nur Teile mit AV1.
//! shortcut: Ohne ICC-Profil gelten die Farben als sRGB, HDR und weite Farbräume wirken dann blass. Dafür müsste `color` auch ohne ICC rechnen.
use alloc::{vec, vec::Vec};
use bilder::tiff;
use grafik::{jpeg::turned, png::Picture};
use heifer_av1_dec::{frames, Decoder, Picture as Planes};

type Part<'a> = (&'a [u8], &'a [u8]);

struct Read<'a>(&'a [u8]);
impl<'a> Read<'a> {
    fn take(&mut self, length: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;
        Some(taken)
    }
    fn number(&mut self, bytes: usize) -> Option<u64> {
        Some(self.take(bytes)?.iter().fold(0, |sum, &byte| sum << 8 | u64::from(byte)))
    }
    /// Kennungen und Zahlen von Einträgen sind je nach Fassung zwei oder vier Bytes lang.
    fn id(&mut self, long: bool) -> Option<u32> {
        self.number(if long { 4 } else { 2 }).map(|id| id as u32)
    }
    /// Fassung und Schalter am Anfang mancher Kästen
    fn version(&mut self) -> Option<(u64, u64)> {
        Some((self.number(1)?, self.number(3)?))
    }
}
/// Die Kästen hintereinander, Name und Inhalt, so weit sie ganz da sind
fn boxes(data: &[u8]) -> impl Iterator<Item = Part<'_>> {
    let mut read = Read(data);
    core::iter::from_fn(move || {
        let (size, name) = (read.number(4)?, read.take(4)?);
        let length = match size {
            0 => read.0.len() as u64,
            1 => read.number(8)?.checked_sub(16)?,
            _ => size.checked_sub(8)?,
        };
        Some((name, read.take(usize::try_from(length).ok()?)?))
    })
}
fn find<'a>(data: &'a [u8], wanted: &[u8]) -> Option<&'a [u8]> {
    boxes(data).find(|(name, _)| *name == wanted).map(|(_, body)| body)
}
pub fn is_avif(data: &[u8]) -> bool {
    data.get(4..8) == Some(b"ftyp") && find(data, b"ftyp").is_some_and(|brands| {
        brands.chunks_exact(4).enumerate().any(|(i, brand)| i != 1 && matches!(brand, b"avif" | b"avis"))
    })
}

struct File<'a> {
    data: &'a [u8],
    meta: &'a [u8],
    primary: u32,
}
impl<'a> File<'a> {
    fn new(data: &'a [u8]) -> Option<File<'a>> {
        let meta = if is_avif(data) { find(data, b"meta")?.get(4..)? } else { return None };
        let mut read = Read(find(meta, b"pitm")?);
        let long = read.version()?.0 > 0;
        Some(File { data, meta, primary: read.id(long)? })
    }
    /// Alle Teile: Kennung und Art
    fn items(&self) -> impl Iterator<Item = (u32, &'a [u8])> {
        let body = find(self.meta, b"iinf").unwrap_or_default();
        let start = if body.first() == Some(&0) { 6 } else { 8 };
        boxes(body.get(start..).unwrap_or_default()).filter_map(|(_, body)| {
            let mut read = Read(body);
            let long = read.version()?.0 > 2;
            let id = read.id(long)?;
            read.number(2)?;
            Some((id, read.take(4)?))
        })
    }
    fn kind(&self, id: u32) -> Option<&'a [u8]> {
        self.items().find(|item| item.0 == id).map(|item| item.1)
    }
    /// Der Inhalt eines Teils, er darf in Stücken liegen. Zusammen ist er höchstens so lang wie die Datei.
    fn content(&self, id: u32) -> Option<Vec<u8>> {
        let mut read = Read(find(self.meta, b"iloc")?);
        let version = read.version()?.0;
        let sizes = read.number(2)?;
        let [offset, length, base, index] = [12, 8, 4, 0].map(|shift| (sizes >> shift & 15) as usize);
        let index = if version == 0 { 0 } else { index };
        if length == 0 {
            return None;
        }
        for _ in 0..read.id(version > 1)? {
            let found = read.id(version > 1)? == id;
            let from = match if version > 0 { read.number(2)? & 15 } else { 0 } {
                0 => self.data,
                1 => find(self.meta, b"idat").unwrap_or_default(),
                _ => &[],
            };
            read.number(2)?;
            let (base, mut all) = (read.number(base)?, vec![]);
            for _ in 0..read.number(2)? {
                read.number(index)?;
                let (at, length) = (base.checked_add(read.number(offset)?)?, read.number(length)?);
                if found {
                    let part = from.get(usize::try_from(at).ok()?..usize::try_from(at.checked_add(length)?).ok()?)?;
                    if all.len() + part.len() > self.data.len() {
                        return None;
                    }
                    all.try_reserve(part.len()).ok()?;
                    all.extend_from_slice(part);
                }
            }
            if found {
                return Some(all);
            }
        }
        None
    }
    /// Die Eigenschaften eines Teils. Ist eine unbekannte dabei, ohne die es falsch aussähe, zählt der ganze Teil als unlesbar.
    /// shortcut: Dazu gehören auch die für Bilder in mehreren Schichten (`a1op`, `lsel`), solche Dateien sind selten.
    fn properties(&self, id: u32) -> Option<Vec<Part<'a>>> {
        const KNOWN: [&[u8]; 9] = [b"av1C", b"ispe", b"pixi", b"pasp", b"colr", b"auxC", b"clap", b"irot", b"imir"];
        let body = find(self.meta, b"iprp")?;
        let (all, mut own): (Vec<Part>, _) = (boxes(find(body, b"ipco")?).collect(), vec![]);
        for (_, links) in boxes(body).filter(|part| part.0 == b"ipma") {
            let mut read = Read(links);
            let (version, flags) = read.version()?;
            let (bytes, top) = if flags & 1 == 1 { (2, 0x8000) } else { (1, 0x80) };
            for _ in 0..read.number(4)? {
                let found = read.id(version > 0)? == id;
                for _ in 0..read.number(1)? {
                    let link = read.number(bytes)?;
                    let at = (link & (top - 1)) as usize;
                    if !found || at == 0 {
                        continue;
                    }
                    let part = *all.get(at - 1)?;
                    if link & top != 0 && !KNOWN.contains(&part.0) {
                        return None;
                    }
                    own.push(part);
                }
            }
        }
        Some(own)
    }
    /// Verweise zwischen Teilen: Art, von, nach
    fn links(&self) -> impl Iterator<Item = (&'a [u8], u32, Vec<u32>)> {
        let body = find(self.meta, b"iref").unwrap_or_default();
        let long = body.first() != Some(&0);
        boxes(body.get(4..).unwrap_or_default()).filter_map(move |(name, body)| {
            let mut read = Read(body);
            let (from, count) = (read.id(long)?, read.number(2)?);
            Some((name, from, (0..count).map_while(|_| read.id(long)).collect()))
        })
    }
    /// Der Teil mit der Deckkraft
    /// shortcut: Nur für das ganze Bild. Hängt sie an den einzelnen Kacheln eines Rasters, bleibt es undurchsichtig.
    fn alpha(&self) -> Option<u32> {
        self.links().filter(|(name, _, to)| *name == b"auxl" && to.contains(&self.primary)).map(|link| link.1).find(|&id| {
            self.properties(id).and_then(|own| value(&own, b"auxC")?.get(4..)).is_some_and(|kind| {
                kind.starts_with(b"urn:mpeg:mpegB:cicp:systems:auxiliary:alpha\0") || kind.starts_with(b"urn:mpeg:hevc:2015:auxid:1\0")
            })
        })
    }
    fn layer(&self, id: u32, side: u32) -> Option<Layer> {
        match self.kind(id)? {
            b"av01" => self.single(id, side),
            b"grid" => self.grid(id, side),
            _ => None,
        }
    }
    fn single(&self, id: u32, side: u32) -> Option<Layer> {
        let (width, height) = extent(&self.properties(id)?).filter(|&(width, height)| width.max(height) <= side && width.min(height) > 0)?;
        let content = self.content(id)?;
        let mut decoder = Decoder::new().with_max_pixels(u64::from(width) * u64::from(height));
        let mut found = None;
        for frame in frames(&content, &[]).ok()? {
            let color = &frame.sequence.color;
            let color = Color { primaries: color.color_primaries.into(), matrix: color.matrix_coefficients.into(), full: color.full_range };
            if let Some(planes) = decoder.decode(&frame).ok()? {
                found = Some(Layer { planes, color });
            }
        }
        found.filter(|found| (found.planes.width, found.planes.height) == (width, height))
    }
    /// Ein Bild aus gleich großen Kacheln. Rechts und unten dürfen sie überstehen.
    fn grid(&self, id: u32, side: u32) -> Option<Layer> {
        let content = self.content(id)?;
        let mut read = Read(&content);
        let (version, flags) = (read.number(1)?, read.number(1)?);
        let (rows, columns) = (read.number(1)? as usize + 1, read.number(1)? as usize + 1);
        let (width, height) = (read.id(flags & 1 == 1)?, read.id(flags & 1 == 1)?);
        let tiles = self.links().find(|link| link.0 == b"dimg" && link.1 == id)?.2;
        if version != 0 || width.max(height) > side || width.min(height) == 0 || tiles.len() != rows * columns {
            return None;
        }
        let mut whole: Option<(Layer, (u32, u32))> = None;
        for (i, &tile) in tiles.iter().enumerate() {
            let Layer { mut planes, color } = self.single(tile, side)?;
            let (size, half) = ((planes.width, planes.height), (planes.subsampling_x, planes.subsampling_y));
            let (depth, parts) = (planes.bit_depth, core::mem::take(&mut planes.planes));
            if whole.is_none() {
                let fits = |tile: u32, count: usize, all: u32, half: bool| {
                    let (tile, before, all) = (u64::from(tile), count as u64 - 1, u64::from(all));
                    tile * before < all && tile * (before + 1) >= all && (before == 0 || !half || tile % 2 == 0)
                };
                if !fits(size.0, columns, width, half.0) || !fits(size.1, rows, height, half.1) {
                    return None;
                }
                for k in 0..parts.len() {
                    let (wide, high) = plane((width, height), half, k);
                    let mut empty = Vec::new();
                    empty.try_reserve_exact(wide * high).ok()?;
                    empty.resize(wide * high, 0);
                    planes.planes.push(empty);
                }
                (planes.width, planes.height) = (width, height);
                whole = Some((Layer { planes, color }, size));
            }
            let (all, first) = whole.as_mut()?;
            let same = (depth, half) == (all.planes.bit_depth, (all.planes.subsampling_x, all.planes.subsampling_y));
            if size != *first || color != all.color || !same || parts.len() != all.planes.planes.len() {
                return None;
            }
            for (k, part) in parts.iter().enumerate() {
                let ((wide, high), (across, down)) = (plane((width, height), half, k), plane(size, half, k));
                let (left, top) = (i % columns * across, i / columns * down);
                let length = across.min(wide - left);
                for (line, y) in part.chunks_exact(across).zip(top..high) {
                    all.planes.planes[k][y * wide + left..][..length].copy_from_slice(&line[..length]);
                }
            }
        }
        Some(whole?.0)
    }
}
/// Zahlen nach ITU-T H.273
#[derive(Clone, Copy, PartialEq)]
struct Color {
    primaries: u64,
    matrix: u64,
    full: bool,
}
struct Layer {
    planes: Planes,
    color: Color,
}
/// So groß ist die Ebene: 0 für die Helligkeit, sonst eine der Farben
fn plane((width, height): (u32, u32), half: (bool, bool), i: usize) -> (usize, usize) {
    let length = |length: u32, half: bool| (length as usize).div_ceil(if half && i > 0 { 2 } else { 1 });
    (length(width, half.0), length(height, half.1))
}
fn value<'a>(own: &[Part<'a>], wanted: &[u8]) -> Option<&'a [u8]> {
    own.iter().find(|part| part.0 == wanted).map(|part| part.1)
}
fn extent(own: &[Part]) -> Option<(u32, u32)> {
    let mut read = Read(value(own, b"ispe")?.get(4..)?);
    Some((read.id(true)?, read.id(true)?))
}
/// Der sichtbare Ausschnitt: links, oben, Breite, Höhe. Passt er nicht ins Bild, gilt das ganze.
fn crop(own: &[Part], (width, height): (u32, u32)) -> (u32, u32, u32, u32) {
    let inside = || {
        let mut read = Read(value(own, b"clap")?);
        let mut parts = [(0i64, 0i64); 4];
        for part in &mut parts {
            *part = (i64::from(read.id(true)? as i32), i64::from(read.id(true)? as i32));
        }
        // Die Verschiebung zählt von der Mitte aus.
        let along = |(size, by): (i64, i64), (offset, of): (i64, i64), all: u32| {
            let size = size.checked_div(by)?;
            let start = (2 * offset).checked_add(of.checked_mul(i64::from(all) - size)?)?.checked_div(2 * of)?;
            (size > 0 && start >= 0 && start + size <= i64::from(all)).then_some((start as u32, size as u32))
        };
        let ((left, wide), (top, high)) = (along(parts[0], parts[2], width)?, along(parts[1], parts[3], height)?);
        Some((left, top, wide, high))
    };
    inside().unwrap_or((0, 0, width, height))
}
/// Erst drehen, dann spiegeln, beides wie in EXIF
fn turns(own: &[Part]) -> [u16; 2] {
    let first = |name: &[u8]| value(own, name).and_then(|body| body.first()).map(|&byte| usize::from(byte));
    [first(b"irot").map_or(1, |angle| [1, 8, 3, 6][angle & 3]), first(b"imir").map_or(1, |axis| [4, 2][axis & 1])]
}
/// Breite und Höhe, wie es aufrecht zu sehen ist
pub fn size(data: &[u8]) -> Option<(u32, u32)> {
    let file = File::new(data)?;
    let own = file.properties(file.primary)?;
    let (_, _, width, height) = crop(&own, extent(&own)?);
    Some(if turns(&own)[0] >= 5 { (height, width) } else { (width, height) })
}
/// Das Farbprofil (ICC)
pub fn profile(data: &[u8]) -> Option<&[u8]> {
    let file = File::new(data)?;
    file.properties(file.primary)?.iter().filter(|part| part.0 == b"colr").find_map(|part| part.1.strip_prefix(b"prof").or(part.1.strip_prefix(b"rICC")))
}
/// Die Angaben der Kamera, aufgebaut wie ein TIFF. Ihre Ausrichtung gilt bei AVIF nicht.
pub fn exif(data: &[u8]) -> Option<Vec<u8>> {
    let file = File::new(data)?;
    let mut all = file.content(file.items().find(|item| item.1 == b"Exif")?.0)?;
    let start = usize::try_from(Read(&all).number(4)?).ok()?.checked_add(4)?;
    (start <= all.len()).then(|| all.split_off(start)).filter(|exif| tiff::is_tiff(exif))
}
/// Höchstens `side` breit und hoch
pub fn read_up_to(data: &[u8], side: u32) -> Option<Picture> {
    let file = File::new(data)?;
    let own = file.properties(file.primary)?;
    let mut layer = file.layer(file.primary, side)?;
    let (width, height) = extent(&own).filter(|&size| size == (layer.planes.width, layer.planes.height))?;
    // Die Angabe im Behälter gilt vor der im Bild.
    if let Some(color) = own.iter().filter(|part| part.0 == b"colr").find_map(|part| part.1.strip_prefix(b"nclx")) {
        let mut read = Read(color);
        let (primaries, _, matrix, full) = (read.number(2)?, read.number(2)?, read.number(2)?, read.number(1)? >> 7 == 1);
        layer.color = Color { primaries, matrix, full };
    }
    let alpha = file.alpha();
    // Die Farben können schon mit der Deckkraft malgenommen sein.
    let ready = file.links().any(|(name, from, to)| name == b"prem" && from == file.primary && alpha.is_some_and(|id| to.contains(&id)));
    let alpha = match alpha {
        Some(id) => Some(file.layer(id, side)?).filter(|alpha| (alpha.planes.width, alpha.planes.height) == (width, height)),
        None => None,
    };
    let mut pixels = paint(&layer, alpha.as_ref(), ready)?;
    drop((layer, alpha));
    let (left, top, wide, high) = crop(&own, (width, height));
    if (wide, high) != (width, height) {
        for y in 0..high as usize {
            let from = (top as usize + y) * width as usize + left as usize;
            pixels.copy_within(from..from + wide as usize, y * wide as usize);
        }
        pixels.truncate(wide as usize * high as usize);
    }
    let [turn, mirror] = turns(&own);
    turned(turned(Picture { width: wide as i32, height: high as i32, pixels }, turn)?, mirror)
}

/// Nachkommastellen beim Umrechnen. Die Farben kommen als Sechzehntel.
const SHIFT: u32 = 24;
/// Schwarz und die Spanne bis Weiß, erst für die Helligkeit, dann für die Farben. Bei ihnen ist es die Mitte.
fn levels(depth: u8, full: bool) -> [(i64, i64); 2] {
    let step = 1i64 << (depth - 8);
    let most = 256 * step - 1;
    if full { [(0, most), (128 * step, most)] } else { [(16 * step, 219 * step), (128 * step, 224 * step)] }
}
/// Was Helligkeit und beide Farben zu Rot, Grün und Blau beitragen, in Zehntausendsteln
fn matrix(color: Color) -> Option<[[i64; 3]; 3]> {
    const ONE: i64 = 10_000;
    let (red, blue) = match (color.matrix, color.primaries) {
        (0, _) => return Some([[0, 0, ONE], [ONE, 0, 0], [0, ONE, 0]]),
        (8, _) => return Some([[ONE, -ONE, ONE], [ONE, ONE, 0], [ONE, -ONE, -ONE]]),
        (9, _) | (12, 9) => (2627, 593),
        (12, 12) => (2290, 793),
        (1 | 12, _) => (2126, 722),
        (2 | 5 | 6, _) => (2990, 1140),
        (4, _) => (3000, 1100),
        (7, _) => (2120, 870),
        _ => return None,
    };
    let green = ONE - red - blue;
    Some([[ONE, 0, 2 * (ONE - red)], [ONE, -2 * blue * (ONE - blue) / green, -2 * red * (ONE - red) / green], [ONE, 2 * (ONE - blue), 0]])
}
fn paint(layer: &Layer, alpha: Option<&Layer>, ready: bool) -> Option<Vec<u32>> {
    let (planes, unit) = (&layer.planes, |part: i64, range: i64| (part * 255 << SHIFT) / (10_000 * 16 * range));
    let half = (planes.subsampling_x, planes.subsampling_y);
    let [(wide, high), (across, down)] = [0, 1].map(|i| plane((planes.width, planes.height), half, i));
    let gray = planes.planes.len() < 3;
    let [light, mut tint] = levels(planes.bit_depth, layer.color.full);
    let mut parts = if gray { [[10_000, 0, 0]; 3] } else { matrix(layer.color)? };
    if layer.color.matrix == 0 && !gray {
        // Die Ebenen sind schon Grün, Blau und Rot.
        if across != wide || down != high {
            return None;
        }
        tint = light;
    }
    for row in &mut parts {
        *row = [unit(row[0], light.1), unit(row[1], tint.1), unit(row[2], tint.1)];
    }
    // Zwischen zwei Farbwerten zählt der nähere dreifach.
    let near = |at: usize, half: bool, count: usize| {
        if half { (at / 2, if at % 2 == 1 { (at / 2 + 1).min(count - 1) } else { (at / 2).saturating_sub(1) }) } else { (at, at) }
    };
    let cover = alpha.map(|alpha| {
        let [(black, range), _] = levels(alpha.planes.bit_depth, alpha.color.full);
        (&alpha.planes.planes[0], black, range)
    });
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(wide * high).ok()?;
    let mut lines = [vec![4 * tint.0; across], vec![4 * tint.0; across]];
    for (y, row) in planes.planes[0].chunks_exact(wide).enumerate() {
        for (line, plane) in lines.iter_mut().zip(&planes.planes[1..]) {
            let (one, other) = near(y, half.1, down);
            for ((to, &one), &other) in line.iter_mut().zip(&plane[one * across..]).zip(&plane[other * across..]) {
                *to = 3 * i64::from(one) + i64::from(other);
            }
        }
        for (x, &bright) in row.iter().enumerate() {
            let (one, other) = near(x, half.0, across);
            let bright = 16 * (i64::from(bright) - light.0);
            let [first, second] = [0, 1].map(|i| 3 * lines[i][one] + lines[i][other] - 16 * tint.0);
            let mut color = parts.map(|row| ((row[0] * bright + row[1] * first + row[2] * second + (1 << (SHIFT - 1))) >> SHIFT).clamp(0, 255));
            let cover = cover.map_or(255, |(plane, black, range)| (((i64::from(plane[y * wide + x]) - black) * 255 + range / 2) / range).clamp(0, 255));
            if ready && cover > 0 {
                color = color.map(|part| ((part * 255 + cover / 2) / cover).min(255));
            }
            pixels.push([cover, color[0], color[1], color[2]].into_iter().fold(0, |all, part| all << 8 | part as u32));
        }
    }
    Some(pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 16 mal 8, links rot, rechts blau, die untere Hälfte halb durchsichtig, dann nach links gedreht
    const SMALL: &[u8] = include_bytes!("../pruefbilder/klein.avif");

    fn with(from: &[u8], to: &[u8]) -> Vec<u8> {
        let mut data = SMALL.to_vec();
        while let Some(at) = data.windows(from.len()).position(|part| part == from) {
            data[at..at + to.len()].copy_from_slice(to);
        }
        data
    }
    #[test]
    fn a_small_one() {
        let picture = read_up_to(SMALL, 16).unwrap();
        assert_eq!((size(SMALL), (picture.width, picture.height)), (Some((8, 16)), (8, 16)));
        // Blau liegt jetzt oben, das Halbdurchsichtige rechts.
        for (i, &pixel) in picture.pixels.iter().enumerate() {
            let wanted = [0xff_0000ff, 0x80_0000ff, 0xff_ff0000, 0x80_ff0000][i / 64 * 2 + i % 8 / 4];
            assert_eq!(pixel, wanted, "{i}");
        }
        assert!(read_up_to(SMALL, 15).is_none() && profile(SMALL).is_none() && exif(SMALL).is_none());
    }
    #[test]
    fn heic_stays_closed() {
        assert!(!is_avif(&with(b"avif", b"heic")));
        assert!(read_up_to(&with(b"av01", b"hvc1"), 16).is_none());
    }
    /// Drehen und Spiegeln zusammen ergeben die Ausrichtungen 5 und 7 der Kamera.
    #[test]
    fn turning() {
        let all = |own: &[Part]| {
            let [turn, mirror] = turns(own);
            let picture = Picture { width: 3, height: 2, pixels: (0..6).collect() };
            turned(turned(picture, turn).unwrap(), mirror).unwrap().pixels
        };
        let camera = |how| turned(Picture { width: 3, height: 2, pixels: (0..6).collect() }, how).unwrap().pixels;
        assert_eq!(all(&[(b"irot", &[1]), (b"imir", &[0])]), camera(5));
        assert_eq!(all(&[(b"irot", &[3]), (b"imir", &[0])]), camera(7));
        assert_eq!(all(&[(b"imir", &[1])]), camera(2));
    }
    #[test]
    fn crops() {
        let clap = |parts: [i32; 8]| parts.into_iter().flat_map(i32::to_be_bytes).collect::<Vec<u8>>();
        let inside = |parts| crop(&[(b"clap", &clap(parts))], (130, 98));
        // Ausschnitt 60 mal 40 ab 10, 20
        assert_eq!(inside([60, 1, 40, 1, -25, 1, -9, 1]), (10, 20, 60, 40));
        for broken in [[131, 1, 40, 1, 0, 1, 0, 1], [60, 0, 40, 1, 0, 1, 0, 1], [60, 1, 40, 1, i32::MIN, 1, 0, i32::MIN], [60, 1, 40, 1, 0, 0, 0, 1]] {
            assert_eq!(inside(broken), (0, 0, 130, 98));
        }
    }
    #[test]
    fn nothing_breaks_it() {
        let all = |data: &[u8]| {
            let _ = (size(data), profile(data), exif(data), read_up_to(data, 64));
        };
        (0..SMALL.len()).for_each(|end| all(&SMALL[..end]));
        let mut seed = 7u32;
        for _ in 0..20_000 {
            let mut data = SMALL.to_vec();
            for _ in 0..3 {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                data[(seed >> 8) as usize % SMALL.len()] = seed as u8;
            }
            all(&data);
        }
    }
}
