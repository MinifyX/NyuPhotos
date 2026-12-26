// SPDX-License-Identifier: GPL-3.0-or-later
//! Das Verzeichnis: welche Fotos es gibt, was man ihnen angetan hat und in welchen Alben sie stecken. Die Bilder selbst bleiben in ihren
//! Ordnern. Fehlt eins, ist es nicht gelöscht: Der Eintrag bleibt samt Album, Favorit und Bearbeitung und gilt wieder, wenn es zurückkommt.
use crate::{head::Head, Moment, Path, Recipe};
use alloc::{collections::{BTreeMap, BTreeSet}, string::String, vec::Vec};
use ordner::names::{folded, inside, name, text};

/// So lange bleibt Gelöschtes.
pub const KEPT_DAYS: i64 = 30;

#[derive(Clone, PartialEq, Debug, Default)]
pub enum Where {
    #[default]
    Here,
    /// Die Datei ist nicht mehr da, wo sie war.
    Missing,
    /// Im Papierkorb: wo sie jetzt liegt und seit wann
    Bin(Path, Moment),
}
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Photo {
    pub id: u32,
    pub path: Path,
    pub size: u64,
    /// Zuletzt geändert, so wie es das Dateisystem nennt
    pub changed: u64,
    /// Aufgenommen, sonst zuletzt geändert
    pub taken: Moment,
    /// Aufrecht. 0 = noch nicht bekannt
    pub width: u32,
    pub height: u32,
    /// Der Anfang der Datei ist gelesen.
    pub known: bool,
    /// Ließ sich nicht entpacken. Das gilt nur für diesen Stand der Datei.
    pub broken: bool,
    pub favorite: bool,
    pub place: Where,
    pub recipe: Recipe,
    /// In welchem Ordner der Mediathek es liegt, siehe `Library::settle`. Steht nicht in der Datei.
    pub home: Option<usize>,
}
impl Photo {
    /// Wo die Datei gerade liegt
    pub fn file(&self) -> &Path {
        if let Where::Bin(now, _) = &self.place { now } else { &self.path }
    }
    pub fn name(&self) -> String {
        text(name(&self.path))
    }
    /// Maße nach der Bearbeitung
    pub fn shape(&self) -> (u32, u32) {
        if self.width == 0 || self.height == 0 { (3, 2) } else { self.recipe.size(self.width, self.height) }
    }
}
#[derive(Clone, PartialEq, Debug)]
pub struct Album {
    pub id: u32,
    pub name: String,
    pub photos: BTreeSet<u32>,
}
/// Eine Datei, die beim Durchsehen eines Ordners gefunden wurde
#[derive(Clone)]
pub struct Seen {
    pub path: Path,
    pub size: u64,
    pub changed: u64,
    /// Dasselbe in Ortszeit
    pub local: Moment,
}
#[derive(Clone, PartialEq, Debug)]
pub struct Library {
    /// Nach `id` geordnet
    pub photos: Vec<Photo>,
    pub albums: Vec<Album>,
    /// Ordner, deren Bilder dazugehören. Der erste ist „Bilder“.
    pub folders: Vec<Path>,
    /// Die nächste freie Nummer. Keine wird zweimal vergeben.
    pub next: u32,
}
impl Default for Library {
    fn default() -> Self {
        Library { photos: Vec::new(), albums: Vec::new(), folders: Vec::new(), next: 1 }
    }
}
impl Library {
    fn at(&self, id: u32) -> Option<usize> {
        self.photos.binary_search_by_key(&id, |photo| photo.id).ok()
    }
    pub fn get(&self, id: u32) -> Option<&Photo> {
        self.at(id).map(|at| &self.photos[at])
    }
    pub fn get_mut(&mut self, id: u32) -> Option<&mut Photo> {
        self.at(id).map(|at| &mut self.photos[at])
    }
    pub fn number(&mut self) -> u32 {
        self.next += 1;
        self.next - 1
    }
    pub fn album(&mut self, id: u32) -> Option<&mut Album> {
        self.albums.iter_mut().find(|album| album.id == id)
    }
    /// Zu welchem Ordner ein Foto gehört
    pub fn folder_of(&self, path: &[u16]) -> Option<usize> {
        self.folders.iter().position(|folder| inside(folder, path))
    }
    /// Merkt sich an jedem Foto seinen Ordner. Bei Zehntausenden dauert das zu lange, um es bei jedem Zeichnen zu tun.
    pub fn settle(&mut self) {
        let folders: Vec<Vec<char>> = self.folders.iter().map(|folder| folded(folder.strip_suffix(&[92]).unwrap_or(folder))).collect();
        for photo in &mut self.photos {
            let path = folded(&photo.path);
            photo.home = folders.iter().position(|folder| path.strip_prefix(folder.as_slice()).is_some_and(|rest| rest.first() == Some(&'\\')));
        }
    }
    /// Ordner dazunehmen. Liegt er schon in einem anderen, ändert sich nichts.
    pub fn add_folder(&mut self, path: Path) -> bool {
        let new = !path.is_empty() && self.folder_of(&path).is_none();
        if new {
            // Der erste Ordner bleibt der erste, auch wenn der neue ihn enthält.
            self.folders.push(path);
            self.settle();
        }
        new
    }
    /// Gleicht das Verzeichnis mit dem ab, was in `folder` liegt. `complete` = der ganze Ordner ließ sich lesen. Sonst fehlt nichts, was
    /// nicht zu sehen war: Der Stick kann abgezogen, die Festplatte abgemeldet sein. Liefert, ob sich etwas geändert hat.
    pub fn merge(&mut self, folder: &[u16], seen: Vec<Seen>, complete: bool) -> bool {
        let mut found: BTreeMap<Vec<char>, Seen> = seen.into_iter().map(|seen| (folded(&seen.path), seen)).collect();
        let (mut missing, mut changed) = (Vec::new(), false);
        for (at, photo) in self.photos.iter_mut().enumerate() {
            if matches!(photo.place, Where::Bin(..)) || !inside(folder, &photo.path) {
                continue;
            }
            match found.remove(&folded(&photo.path)) {
                Some(seen) => {
                    changed |= photo.place != Where::Here;
                    photo.place = Where::Here;
                    if (photo.size, photo.changed) != (seen.size, seen.changed) {
                        (photo.size, photo.changed, photo.taken) = (seen.size, seen.changed, seen.local);
                        (photo.width, photo.height, photo.known, photo.broken) = (0, 0, false, false);
                        changed = true;
                    }
                }
                None if complete => missing.push(at),
                None => {}
            }
        }
        // Verschoben oder umbenannt: gleiche Größe und Zeit, und nur eins kommt in Frage.
        let mut gone: BTreeMap<(u64, u64), Vec<usize>> = BTreeMap::new();
        for (at, photo) in self.photos.iter().enumerate() {
            if photo.place == Where::Missing || missing.contains_sorted(at) {
                gone.entry((photo.size, photo.changed)).or_default().push(at);
            }
        }
        let mut twins: BTreeMap<(u64, u64), u32> = BTreeMap::new();
        found.values().for_each(|seen| *twins.entry((seen.size, seen.changed)).or_default() += 1);
        for seen in found.into_values() {
            let key = (seen.size, seen.changed);
            changed = true;
            if let (Some([at]), Some(1)) = (gone.get(&key).map(Vec::as_slice), twins.get(&key)) {
                let photo = &mut self.photos[*at];
                (photo.path, photo.place) = (seen.path, Where::Here);
                missing.retain(|other| other != at);
                continue;
            }
            let id = self.number();
            self.photos.push(Photo { id, path: seen.path, size: seen.size, changed: seen.changed, taken: seen.local, ..Photo::default() });
        }
        for at in missing {
            changed |= self.photos[at].place != Where::Missing;
            self.photos[at].place = Where::Missing;
        }
        self.settle();
        changed
    }
    /// Was der Anfang der Datei über sie sagt. `changed` ist der Stand, der gelesen wurde.
    pub fn learn(&mut self, id: u32, changed: u64, head: Option<Head>) {
        let Some(photo) = self.get_mut(id).filter(|photo| photo.changed == changed) else { return };
        let head = head.unwrap_or_default();
        (photo.known, photo.taken) = (true, head.taken.unwrap_or(photo.taken));
        if head.width > 0 && head.height > 0 {
            (photo.width, photo.height) = (head.width, head.height);
        }
    }
    /// In den Papierkorb gelegt
    pub fn throw(&mut self, id: u32, now: Path, when: Moment) {
        if let Some(photo) = self.get_mut(id) {
            photo.place = Where::Bin(now, when);
        }
    }
    /// Diese liegen nicht mehr im Papierkorb. Hat sie jemand außerhalb von „Fotos“ zurückgeholt, findet `merge` sie an ihrer alten Stelle.
    pub fn left_bin(&mut self, ids: &[u32]) {
        for &id in ids {
            if let Some(photo) = self.get_mut(id).filter(|photo| matches!(photo.place, Where::Bin(..))) {
                photo.place = Where::Missing;
            }
        }
    }
    /// Nimmt ein Foto ganz aus dem Verzeichnis, wenn es endgültig weg ist.
    pub fn forget(&mut self, id: u32) {
        if let Some(at) = self.at(id) {
            self.photos.remove(at);
        }
        self.albums.iter_mut().for_each(|album| {
            album.photos.remove(&id);
        });
    }
    /// Alles im Papierkorb, das länger als 30 Tage dort liegt. Geht die Uhr falsch und liegt es in der Zukunft, bleibt es.
    pub fn expired(&self, now: Moment) -> Vec<u32> {
        self.photos.iter().filter(|photo| matches!(photo.place, Where::Bin(_, when) if now - when > KEPT_DAYS * crate::time::DAY)).map(|photo| photo.id).collect()
    }
}
trait Sorted {
    fn contains_sorted(&self, at: usize) -> bool;
}
impl Sorted for Vec<usize> {
    fn contains_sorted(&self, at: usize) -> bool {
        self.binary_search(&at).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use ordner::names::units;

    fn seen(path: &str, size: u64, changed: u64) -> Seen {
        Seen { path: units(path), size, changed, local: changed as i64 }
    }
    fn filled() -> Library {
        let mut library = Library::default();
        library.add_folder(units(r"C:\Bilder"));
        library.merge(&units(r"C:\Bilder"), vec![seen(r"C:\Bilder\a.jpg", 10, 1), seen(r"C:\Bilder\b.jpg", 20, 2), seen(r"C:\Bilder\Nordsee\c.jpg", 30, 3)], true);
        library
    }
    fn at(library: &Library, path: &str) -> Photo {
        library.photos.iter().find(|photo| ordner::names::same(&photo.path, &units(path))).unwrap().clone()
    }
    #[test]
    fn missing_is_not_deleted() {
        let mut library = filled();
        let id = at(&library, r"C:\Bilder\a.jpg").id;
        library.get_mut(id).unwrap().favorite = true;
        // Ein Ordner, der sich nicht lesen lässt, ändert nichts, auch nicht wenn er leer wirkt.
        assert!(!library.merge(&units(r"C:\Bilder"), vec![], false));
        assert!(library.photos.iter().all(|photo| photo.place == Where::Here));
        assert!(library.merge(&units(r"C:\Bilder"), vec![], true));
        assert!(library.photos.len() == 3 && library.photos.iter().all(|photo| photo.place == Where::Missing));
        // Zurück ist es wie vorher.
        library.merge(&units(r"C:\Bilder"), vec![seen(r"c:\bilder\A.jpg", 10, 1)], true);
        assert!(library.get(id).unwrap().favorite && library.get(id).unwrap().place == Where::Here && library.photos.len() == 3);
    }
    #[test]
    fn moving_keeps_everything() {
        let mut library = filled();
        let id = at(&library, r"C:\Bilder\b.jpg").id;
        library.get_mut(id).unwrap().recipe.tone[0] = 20;
        library.merge(&units(r"C:\Bilder"), vec![seen(r"C:\Bilder\a.jpg", 10, 1), seen(r"C:\Bilder\Garten\neu.jpg", 20, 2), seen(r"C:\Bilder\Nordsee\c.jpg", 30, 3)], true);
        let photo = library.get(id).unwrap();
        assert!(photo.path == units(r"C:\Bilder\Garten\neu.jpg") && photo.recipe.tone[0] == 20 && library.photos.len() == 3);
        // Kommen zwei in Frage, rät das Verzeichnis nicht.
        library.merge(&units(r"C:\Bilder"), vec![seen(r"C:\Bilder\x.jpg", 20, 2), seen(r"C:\Bilder\y.jpg", 20, 2)], true);
        assert!(library.get(id).unwrap().place == Where::Missing && library.photos.len() == 5);
    }
    #[test]
    fn changed_file_is_read_again() {
        let mut library = filled();
        let id = at(&library, r"C:\Bilder\a.jpg").id;
        library.learn(id, 1, Some(Head { width: 40, height: 30, taken: Some(500) }));
        assert!(library.get(id).unwrap().taken == 500);
        library.merge(&units(r"C:\Bilder"), vec![seen(r"C:\Bilder\a.jpg", 11, 9)], false);
        let photo = library.get(id).unwrap();
        assert!(!photo.known && photo.width == 0 && photo.taken == 9);
        // Eine Antwort zum alten Stand zählt nicht mehr.
        library.learn(id, 1, Some(Head { width: 40, height: 30, taken: Some(500) }));
        assert!(!library.get(id).unwrap().known);
    }
    #[test]
    fn bin_and_folders() {
        let mut library = filled();
        let id = at(&library, r"C:\Bilder\a.jpg").id;
        library.throw(id, units(r"C:\$Recycle.Bin\x"), 1000);
        library.merge(&units(r"C:\Bilder"), vec![seen(r"C:\Bilder\b.jpg", 20, 2)], true);
        assert!(library.get(id).unwrap().place == Where::Bin(units(r"C:\$Recycle.Bin\x"), 1000));
        let day = crate::time::DAY;
        assert!(library.expired(1000 + 30 * day).is_empty() && library.expired(0).is_empty() && library.expired(1001 + 30 * day) == [id]);
        // Unter demselben Namen liegt inzwischen ein anderes Bild: Das ist ein neues.
        library.merge(&units(r"C:\Bilder"), vec![seen(r"C:\Bilder\a.jpg", 99, 7)], false);
        assert!(library.photos.iter().filter(|photo| photo.path == units(r"C:\Bilder\a.jpg")).count() == 2);
        library.albums.push(Album { id: 9, name: "Garten".into(), photos: [id].into() });
        library.forget(id);
        assert!(library.get(id).is_none() && library.albums[0].photos.is_empty());
        assert!(!library.add_folder(units(r"c:\bilder\Nordsee")) && library.add_folder(units(r"D:\Fotos")) && library.folders.len() == 2);
    }
}
