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
    /// Der Inhalt liegt nur in der Cloud, etwa bei OneDrive: Stand vom letzten Durchsehen, siehe `remote::is_elsewhere`. Steht nicht in der Datei.
    pub away: bool,
}
impl Photo {
    /// Maße und Aufnahmezeit sind noch zu lesen. Was nur in der Cloud liegt, wartet darauf nicht: Es zu lesen hieße, es herunterzuladen.
    pub fn is_unread(&self) -> bool {
        !self.known && !self.away && self.place == Where::Here && self.home.is_some()
    }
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
    /// Der Inhalt liegt nur in der Cloud.
    pub away: bool,
}
/// Was in einem Ordner der Mediathek zu finden war
pub struct Look {
    pub folder: Path,
    pub seen: Vec<Seen>,
    /// Der ganze Ordner ließ sich lesen. Sonst fehlt nichts, was nicht zu sehen war.
    pub complete: bool,
    /// Es gibt ihn gerade. Sonst kann der Stick abgezogen sein oder jetzt einen anderen Buchstaben haben.
    pub here: bool,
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
        self.merge_all(Vec::from([Look { folder: folder.to_vec(), seen, complete, here: true }]))
    }
    /// Gleicht mehrere Ordner zusammen ab. Nur so fällt auf, dass ein Foto von einem in den anderen gewandert ist.
    pub fn merge_all(&mut self, looks: Vec<Look>) -> bool {
        let mut found: BTreeMap<Vec<char>, Seen> = BTreeMap::new();
        let mut folders = Vec::new();
        for look in looks {
            found.extend(look.seen.into_iter().map(|seen| (folded(&seen.path), seen)));
            folders.push((look.folder, look.complete, look.here));
        }
        let (mut missing, mut changed) = (Vec::new(), false);
        // Fotos auf Laufwerken, die gerade fehlen, nach dem Pfad ohne Buchstaben
        let mut unplugged: BTreeMap<Vec<char>, Vec<usize>> = BTreeMap::new();
        for (at, photo) in self.photos.iter_mut().enumerate() {
            let mut own = folders.iter().filter(|folder| inside(&folder.0, &photo.path)).peekable();
            if matches!(photo.place, Where::Bin(..)) || own.peek().is_none() {
                continue;
            }
            let (complete, here) = own.fold((false, false), |all, folder| (all.0 || folder.1, all.1 || folder.2));
            match found.remove(&folded(&photo.path)) {
                Some(seen) => {
                    changed |= photo.place != Where::Here;
                    (photo.place, photo.away) = (Where::Here, seen.away);
                    if (photo.size, photo.changed) != (seen.size, seen.changed) {
                        (photo.size, photo.changed, photo.taken) = (seen.size, seen.changed, seen.local);
                        (photo.width, photo.height, photo.known, photo.broken) = (0, 0, false, false);
                        changed = true;
                    }
                    // Ein abgebrochener Download sagt nichts über das Bild. Ist die Datei wieder da, zeigt es sich neu.
                    photo.broken &= !seen.away;
                }
                None if complete => missing.push(at),
                None if !here => {
                    if let Some(rest) = without_letter(&folded(&photo.path)) {
                        unplugged.entry(rest.to_vec()).or_default().push(at);
                    }
                }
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
        for (path, seen) in found {
            let key = (seen.size, seen.changed);
            changed = true;
            // Derselbe Stick unter einem anderen Buchstaben: gleicher Pfad, gleiche Größe und Zeit
            if let Some(rest) = without_letter(&path) {
                if let Some(&[at]) = unplugged.get(rest).map(Vec::as_slice).filter(|all| all.iter().all(|&at| (self.photos[at].size, self.photos[at].changed) == key)) {
                    // Jeden Eintrag nur einmal, auch wenn zwei neue Laufwerke dasselbe Bild haben.
                    unplugged.remove(rest);
                    (self.photos[at].path, self.photos[at].place, self.photos[at].away) = (seen.path, Where::Here, seen.away);
                    continue;
                }
            }
            if let (Some([at]), Some(1)) = (gone.get(&key).map(Vec::as_slice), twins.get(&key)) {
                let photo = &mut self.photos[*at];
                (photo.path, photo.place, photo.away) = (seen.path, Where::Here, seen.away);
                missing.retain(|other| other != at);
                continue;
            }
            let id = self.number();
            self.photos.push(Photo { id, path: seen.path, size: seen.size, changed: seen.changed, taken: seen.local, away: seen.away, ..Photo::default() });
        }
        let mut heirs = Vec::new();
        for at in missing {
            if self.photos[at].place != Where::Missing {
                (self.photos[at].place, changed) = (Where::Missing, true);
                heirs.extend(self.heir(at).map(|new| (self.photos[at].id, new)));
            }
        }
        for (old, new) in heirs {
            let Some((path, away)) = self.get(new).map(|photo| (photo.path.clone(), photo.away)) else { continue };
            self.forget(new);
            if let Some(photo) = self.get_mut(old) {
                (photo.path, photo.place, photo.away) = (path, Where::Here, away);
            }
        }
        self.settle();
        changed
    }
    /// Freigaben sieht „Fotos“ für sich durch. Was von dort auf den PC gewandert ist, steht deshalb oft schon als neues Foto da, bevor es
    /// an der alten Stelle fehlt. Mit dem alten Eintrag gingen Alben, Herz und Bearbeitung verloren.
    fn heir(&self, at: usize) -> Option<u32> {
        let old = &self.photos[at];
        let mut same = self.photos.iter().filter(|new| new.id > old.id && new.place == Where::Here && (new.size, new.changed) == (old.size, old.changed)
            && ordner::names::same(name(&new.path), name(&old.path)));
        let new = same.next().filter(|new| !new.favorite && new.recipe.is_plain() && !self.albums.iter().any(|album| album.photos.contains(&new.id)))?;
        same.next().is_none().then_some(new.id)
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
/// Liegt das auf einer Freigabe im Netz, etwa `\\nas\fotos`? Ein verbundenes Laufwerk mit Buchstaben ist daran nicht zu erkennen.
pub fn is_share(path: &[u16]) -> bool {
    path.starts_with(&[92, 92])
}
/// Wo das Laufwerk oder die Freigabe anfängt: `C:\` oder `\\nas\fotos\`
pub fn root(path: &[u16]) -> Option<Path> {
    if !is_share(path) {
        return path.get(..3).filter(|root| root[1..] == [58, 92]).map(<[u16]>::to_vec);
    }
    let mut parts = path[2..].split(|&c| c == 92);
    let (server, share) = (parts.next()?, parts.next()?);
    (!server.is_empty() && !share.is_empty()).then(|| [&[92, 92], server, &[92], share, &[92]].concat())
}
/// Der Pfad ohne den Buchstaben des Laufwerks
fn without_letter(path: &[char]) -> Option<&[char]> {
    path.get(1..).filter(|rest| rest.starts_with(&[':', '\\']))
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
        Seen { path: units(path), size, changed, local: changed as i64, away: false }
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
    fn shares_have_a_root() {
        let of = |path: &str| root(&units(path)).map(|root| ordner::names::text(&root));
        assert_eq!(of(r"C:\Bilder\a.jpg").as_deref(), Some(r"C:\"));
        assert_eq!(of(r"\\nas\fotos").as_deref(), Some(r"\\nas\fotos\"));
        assert_eq!(of(r"\\nas\fotos\2026\a.jpg").as_deref(), Some(r"\\nas\fotos\"));
        assert!([r"\\nas", r"\\nas\", "Bilder", ""].iter().all(|path| of(path).is_none()));
    }
    #[test]
    fn a_missing_share_deletes_nothing() {
        let mut library = filled();
        let share = units(r"\\nas\fotos");
        assert!(library.add_folder(share.clone()) && !library.add_folder(units(r"\\NAS\Fotos\2026")));
        library.merge(&share, vec![seen(r"\\nas\fotos\2026\d.jpg", 40, 4)], true);
        let id = at(&library, r"\\nas\fotos\2026\d.jpg").id;
        assert_eq!(library.get(id).unwrap().home, Some(1));
        library.merge_all(vec![Look { folder: share.clone(), seen: vec![], complete: false, here: false }]);
        // Der PC wird für sich durchgesehen. Auch das sagt nichts über die Freigabe.
        library.merge(&units(r"C:\Bilder"), vec![], true);
        assert!(library.get(id).unwrap().place == Where::Here && at(&library, r"C:\Bilder\a.jpg").place == Where::Missing);
    }
    #[test]
    fn moving_from_a_share_keeps_everything() {
        let mut library = filled();
        let share = units(r"\\nas\fotos");
        library.add_folder(share.clone());
        library.merge(&share, vec![seen(r"\\nas\fotos\d.jpg", 40, 4)], true);
        let id = at(&library, r"\\nas\fotos\d.jpg").id;
        library.get_mut(id).unwrap().favorite = true;
        // Erst ist es auf dem PC neu, danach fehlt es auf der Freigabe.
        library.merge(&units(r"C:\Bilder"), vec![seen(r"C:\Bilder\d.jpg", 40, 4)], false);
        assert_eq!(library.photos.len(), 5);
        library.merge(&share, vec![], true);
        let photo = at(&library, r"C:\Bilder\d.jpg");
        assert!(photo.id == id && photo.favorite && photo.place == Where::Here && photo.home == Some(0) && library.photos.len() == 4);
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
    fn moving_between_folders_keeps_everything() {
        // Beide Richtungen: in einen Ordner davor und in einen danach
        for (from, to) in [(r"D:\Fotos", r"C:\Bilder"), (r"C:\Bilder", r"D:\Fotos")] {
            let mut library = Library::default();
            [r"C:\Bilder", r"D:\Fotos"].iter().for_each(|folder| assert!(library.add_folder(units(folder))));
            let look = |folder: &str, seen: Vec<Seen>| Look { folder: units(folder), seen, complete: true, here: true };
            let looks = |at: &str| [r"C:\Bilder", r"D:\Fotos"].map(|folder| look(folder, if folder == at { vec![seen(&alloc::format!(r"{folder}\a.jpg"), 10, 1)] } else { vec![] }));
            library.merge_all(looks(from).into());
            let id = library.photos[0].id;
            library.get_mut(id).unwrap().favorite = true;
            library.merge_all(looks(to).into());
            let photo = library.get(id).unwrap();
            assert!(library.photos.len() == 1 && photo.favorite && photo.place == Where::Here && photo.path == units(&alloc::format!(r"{to}\a.jpg")));
        }
    }
    #[test]
    fn other_letter_is_the_same_stick() {
        let mut library = Library::default();
        let look = |folder: &str, seen: Vec<Seen>, here| Look { folder: units(folder), seen, complete: here, here };
        library.add_folder(units(r"E:\DCIM"));
        library.merge_all(vec![look(r"E:\DCIM", vec![seen(r"E:\DCIM\a.jpg", 10, 1), seen(r"E:\DCIM\b.jpg", 20, 2)], true)]);
        let (a, b) = (at(&library, r"E:\DCIM\a.jpg").id, at(&library, r"E:\DCIM\b.jpg").id);
        library.get_mut(a).unwrap().favorite = true;
        library.add_folder(units(r"F:\DCIM"));
        // b hat inzwischen einen anderen Inhalt, das ist ein neues Bild.
        library.merge_all(vec![look(r"E:\DCIM", vec![], false), look(r"F:\DCIM", vec![seen(r"F:\DCIM\a.jpg", 10, 1), seen(r"F:\DCIM\b.jpg", 21, 2)], true)]);
        assert!(library.photos.len() == 3 && library.get(a).unwrap().favorite && library.get(a).unwrap().path == units(r"F:\DCIM\a.jpg"));
        assert!(library.get(b).unwrap().path == units(r"E:\DCIM\b.jpg"));
        // Zwei neue Laufwerke mit demselben Bild: Eins übernimmt den Eintrag, das andere wird ein neues Bild.
        let mut two = library.clone();
        two.merge_all(vec![look(r"F:\DCIM", vec![], false), look(r"G:\DCIM", vec![seen(r"G:\DCIM\a.jpg", 10, 1)], true), look(r"H:\DCIM", vec![seen(r"H:\DCIM\a.jpg", 10, 1)], true)]);
        assert!(two.photos.len() == 4 && [r"G:\DCIM\a.jpg", r"H:\DCIM\a.jpg"].iter().all(|path| two.photos.iter().any(|photo| photo.path == units(path))));
        // Eine Kopie an anderer Stelle nimmt dem abgezogenen Stick nichts weg, und zwei Laufwerke zugleich sind zwei Sticks.
        library.merge_all(vec![look(r"E:\DCIM", vec![], false), look(r"F:\DCIM", vec![], false), look(r"C:\Bilder", vec![seen(r"C:\Bilder\a.jpg", 10, 1)], true)]);
        assert!(library.photos.len() == 4 && library.get(a).unwrap().path == units(r"F:\DCIM\a.jpg"));
        library.merge_all(vec![look(r"F:\DCIM", vec![seen(r"F:\DCIM\a.jpg", 10, 1)], true), look(r"G:\DCIM", vec![seen(r"G:\DCIM\a.jpg", 10, 1)], true)]);
        assert!(library.get(a).unwrap().path == units(r"F:\DCIM\a.jpg") && library.photos.iter().any(|photo| photo.path == units(r"G:\DCIM\a.jpg")));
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
    /// Was nur in der Cloud liegt, steht mit dem Datum der Datei da, gilt nie als kaputt und wird erst gelesen, wenn es hier ist.
    #[test]
    fn cloud_files_wait_for_nobody() {
        let mut library = filled();
        let look = |away| vec![Seen { away, ..seen(r"C:\Bilder\a.jpg", 10, 1) }];
        let id = at(&library, r"C:\Bilder\a.jpg").id;
        assert!(library.get(id).unwrap().is_unread());
        library.get_mut(id).unwrap().broken = true;
        library.merge(&units(r"C:\Bilder"), look(true), false);
        let photo = library.get(id).unwrap();
        assert!(photo.away && !photo.is_unread() && !photo.known && !photo.broken && photo.taken == 1 && photo.place == Where::Here);
        // Heruntergeladen ändert sich weder Größe noch Zeit. Ab jetzt wird sie gelesen wie jede andere.
        library.merge(&units(r"C:\Bilder"), look(false), false);
        assert!(library.get(id).unwrap().is_unread());
        library.learn(id, 1, Some(Head { width: 40, height: 30, taken: Some(500) }));
        // Gibt jemand den Platz wieder frei, bleibt bekannt, was schon gelesen ist.
        library.merge(&units(r"C:\Bilder"), look(true), false);
        let photo = library.get(id).unwrap();
        assert!(photo.away && photo.known && photo.taken == 500 && photo.width == 40);
        // Auch neu und verschoben
        let other = |path, away| vec![Seen { away, ..seen(path, 77, 7) }];
        library.merge(&units(r"C:\Bilder"), other(r"C:\Bilder\neu.jpg", true), false);
        assert!(at(&library, r"C:\Bilder\neu.jpg").away);
        library.merge(&units(r"C:\Bilder"), other(r"C:\Bilder\Garten\neu.jpg", false), true);
        assert!(at(&library, r"C:\Bilder\Garten\neu.jpg").is_unread());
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
