// SPDX-License-Identifier: GPL-3.0-or-later
//! Das Verzeichnis als Datei. Es gibt zwei davon, geschrieben wird immer in die ältere. Bricht das mittendrin ab, passt deren Prüfsumme
//! nicht, und die andere gilt weiter.
use crate::{library::*, recipe::Recipe, Path};
use alloc::{string::String, vec::Vec};

const MARK: &[u8; 8] = b"NyuFotos";
/// Steigt, wenn eine ältere Fassung von „Fotos“ den Aufbau nicht mehr lesen kann.
const VERSION: u32 = 1;

/// Was in einer Datei stand
#[derive(PartialEq, Debug)]
pub enum Found {
    /// Der wievielte Stand es ist, und das Verzeichnis
    Good(u64, Library),
    /// Von einem neueren „Fotos“. Das darf dieses hier nicht überschreiben.
    Newer,
    Broken,
}

/// CRC-32 wie bei ZIP und PNG
pub(crate) fn sum(data: &[u8]) -> u32 {
    let table: [u32; 256] = core::array::from_fn(|i| (0..8).fold(i as u32, |value, _| if value & 1 != 0 { value >> 1 ^ 0xedb8_8320 } else { value >> 1 }));
    !data.iter().fold(!0, |all, &byte| table[(all as u8 ^ byte) as usize] ^ all >> 8)
}
pub(crate) struct Writer(pub Vec<u8>);
impl Writer {
    pub fn long(&mut self, value: u32) {
        self.0.extend(value.to_le_bytes());
    }
    pub fn full(&mut self, value: u64) {
        self.0.extend(value.to_le_bytes());
    }
    pub fn path(&mut self, path: &[u16]) {
        self.long(path.len() as u32);
        self.0.extend(path.iter().flat_map(|unit| unit.to_le_bytes()));
    }
}
pub(crate) struct Reader<'a>(pub &'a [u8]);
impl Reader<'_> {
    pub fn bytes<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (first, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(*first)
    }
    pub fn long(&mut self) -> Option<u32> {
        self.bytes().map(u32::from_le_bytes)
    }
    pub fn full(&mut self) -> Option<u64> {
        self.bytes().map(u64::from_le_bytes)
    }
    pub fn path(&mut self) -> Option<Path> {
        let size = 2 * self.long()? as usize;
        let (first, rest) = self.0.split_at_checked(size)?;
        self.0 = rest;
        Some(first.chunks_exact(2).map(|two| u16::from_le_bytes([two[0], two[1]])).collect())
    }
    pub fn text(&mut self) -> Option<String> {
        let size = self.long()? as usize;
        let (first, rest) = self.0.split_at_checked(size)?;
        self.0 = rest;
        String::from_utf8(first.to_vec()).ok()
    }
    /// So viele Einträge, wie dastehen. Platz gibt es erst, wenn sie wirklich kommen.
    pub fn list<T>(&mut self, mut one: impl FnMut(&mut Self) -> Option<T>) -> Option<Vec<T>> {
        (0..self.long()?).map(|_| one(self)).collect()
    }
}
pub fn write(library: &Library, turn: u64) -> Vec<u8> {
    let mut out = Writer(MARK.to_vec());
    out.long(VERSION);
    out.full(turn);
    out.long(library.next);
    out.long(library.folders.len() as u32);
    library.folders.iter().for_each(|folder| out.path(folder));
    out.long(library.albums.len() as u32);
    for album in &library.albums {
        out.long(album.id);
        out.path(&album.name.encode_utf16().collect::<Path>());
        out.long(album.photos.len() as u32);
        album.photos.iter().for_each(|&id| out.long(id));
    }
    out.long(library.photos.len() as u32);
    for photo in &library.photos {
        out.long(photo.id);
        out.path(&photo.path);
        [photo.size, photo.changed, photo.taken as u64].into_iter().for_each(|value| out.full(value));
        [photo.width, photo.height].into_iter().for_each(|value| out.long(value));
        let place = match photo.place { Where::Here => 0, Where::Missing => 1, Where::Bin(..) => 2 };
        out.0.extend([place, u8::from(photo.known) | u8::from(photo.broken) << 1 | u8::from(photo.favorite) << 2, photo.recipe.turns]);
        out.0.extend(photo.recipe.crop.iter().flat_map(|side| side.to_le_bytes()));
        out.0.extend(photo.recipe.tone.map(|value| value as u8));
        if let Where::Bin(now, when) = &photo.place {
            out.path(now);
            out.full(*when as u64);
        }
    }
    let check = sum(&out.0);
    out.long(check);
    out.0
}
pub fn read(data: &[u8]) -> Found {
    let Some((body, check)) = data.split_last_chunk() else { return Found::Broken };
    if !body.starts_with(MARK) || sum(body) != u32::from_le_bytes(*check) {
        return Found::Broken;
    }
    let mut from = Reader(&body[MARK.len()..]);
    match from.long() {
        Some(VERSION) => {}
        Some(version) if version > VERSION => return Found::Newer,
        _ => return Found::Broken,
    }
    let mut inner = || {
        let (turn, next) = (from.full()?, from.long()?);
        let folders = from.list(Reader::path)?;
        let albums = from.list(|from| Some(Album { id: from.long()?, name: String::from_utf16_lossy(&from.path()?), photos: from.list(Reader::long)?.into_iter().collect() }))?;
        let photos = from.list(|from| {
            let (id, path) = (from.long()?, from.path()?);
            let (size, changed, taken) = (from.full()?, from.full()?, from.full()? as i64);
            let (width, height) = (from.long()?, from.long()?);
            let [place, flags, turns] = from.bytes()?;
            let mut crop = [0; 4];
            for side in &mut crop {
                *side = u16::from_le_bytes(from.bytes()?);
            }
            let recipe = Recipe { turns, crop, tone: from.bytes::<3>()?.map(|value| value as i8) }.checked()?;
            let place = match place {
                0 => Where::Here,
                1 => Where::Missing,
                2 => Where::Bin(from.path()?, from.full()? as i64),
                _ => return None,
            };
            Some(Photo { id, path, size, changed, taken, width, height, known: flags & 1 != 0, broken: flags & 2 != 0, favorite: flags & 4 != 0, place, recipe, home: None, away: false })
        })?;
        let good = photos.windows(2).all(|two| two[0].id < two[1].id) && photos.last().is_none_or(|last| last.id < next) && albums.iter().all(|album| album.id < next);
        good.then_some(Found::Good(turn, Library { photos, albums, folders, next }))
    };
    inner().unwrap_or(Found::Broken)
}
/// Welche der beiden Dateien gilt, welche als nächstes beschrieben wird (0 oder 1) und der wievielte Stand das dann ist
pub fn choose(files: [Option<Found>; 2]) -> Result<(Option<Library>, usize, u64), Found> {
    if files.contains(&Some(Found::Newer)) {
        return Err(Found::Newer);
    }
    let some = files.iter().any(Option::is_some);
    let [first, second] = files.map(|file| if let Some(Found::Good(turn, library)) = file { Some((turn, library)) } else { None });
    let turn = |file: &Option<(u64, Library)>| file.as_ref().map(|file| file.0);
    let newer = usize::from(turn(&second) > turn(&first));
    match if newer == 1 { second } else { first } {
        Some((turn, library)) => Ok((Some(library), 1 - newer, turn + 1)),
        None if some => Err(Found::Broken),
        None => Ok((None, 0, 1)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use ordner::names::units;

    fn sample() -> Library {
        let photo = |id, place| Photo { id, path: units(r"C:\Bilder\ä.jpg"), size: 1 << 40, changed: 5, taken: -7, width: 4, height: 3, known: true, favorite: id == 2, place,
            recipe: Recipe { turns: 3, crop: [0, 100, 9000, 10_000], tone: [-100, 0, 7] }, ..Photo::default() };
        Library { photos: vec![photo(1, Where::Here), photo(2, Where::Missing), photo(5, Where::Bin(units("x"), -3))],
            albums: vec![Album { id: 3, name: "Nordsee 2026".into(), photos: [1, 5].into() }], folders: vec![units(r"C:\Bilder")], next: 6 }
    }
    #[test]
    fn there_and_back() {
        assert_eq!(read(&write(&sample(), 7)), Found::Good(7, sample()));
        assert_eq!(read(&write(&Library::default(), 0)), Found::Good(0, Library::default()));
    }
    /// Kein abgeschnittener und kein verfälschter Stand gilt.
    #[test]
    fn damage_is_noticed() {
        let good = write(&sample(), 7);
        assert!((0..good.len()).all(|end| read(&good[..end]) == Found::Broken));
        for at in 0..good.len() {
            let mut data = good.clone();
            data[at] ^= 0x10;
            assert!(read(&data) == Found::Broken, "{at}");
            // Auch mit passender Prüfsumme darf nichts abstürzen.
            let end = data.len() - 4;
            let check = sum(&data[..end]);
            data[end..].copy_from_slice(&check.to_le_bytes());
            read(&data);
        }
    }
    #[test]
    fn the_newest_good_one_counts() {
        let good = |turn| read(&write(&sample(), turn));
        let ok = |files| choose(files).ok().map(|(library, next, turn)| (library.is_some(), next, turn));
        assert_eq!(ok([None, None]), Some((false, 0, 1)));
        assert_eq!(ok([Some(good(4)), None]), Some((true, 1, 5)));
        assert_eq!(ok([Some(good(4)), Some(good(5))]), Some((true, 0, 6)));
        assert_eq!(ok([Some(Found::Broken), Some(good(5))]), Some((true, 0, 6)));
        assert_eq!(choose([Some(Found::Broken), None]).unwrap_err(), Found::Broken);
        assert_eq!(choose([Some(good(1)), Some(Found::Newer)]).unwrap_err(), Found::Newer);
        let mut newer = write(&sample(), 1);
        newer[8] = 2;
        let end = newer.len() - 4;
        let check = sum(&newer[..end]);
        newer[end..].copy_from_slice(&check.to_le_bytes());
        assert!(read(&newer) == Found::Newer);
    }
}
