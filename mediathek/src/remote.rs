// SPDX-License-Identifier: GPL-3.0-or-later
//! Was bei Immich liegt, soweit „Fotos“ es schon weiß. Das steht getrennt vom eigenen Verzeichnis und lässt sich jederzeit neu holen: Geht hier
//! etwas schief, trifft es nie Alben und Bearbeitungen der Fotos auf diesem PC. Als gelöscht gilt ein Bild erst, wenn der Server seine ganze
//! Zeitleiste genannt hat und es nicht dabei war.
use crate::{immich::*, library::{Library, Photo, Where}, state::LOOSE, store::{sum as check, Reader, Writer}, time::DAY, Moment, Path};
use alloc::{collections::{BTreeMap, BTreeSet}, string::String, vec::Vec};
use ordner::names::units;

/// Bilder, Alben und Personen von Immich haben Nummern ab hier, bis `LOOSE`.
pub const FAR: u32 = 0x8000_0000;
const MARK: &[u8; 8] = b"NyuImmic";
/// Passt sie nicht, wird alles neu geholt. Eine ältere Fassung zu lesen lohnt sich deshalb nicht.
const VERSION: u32 = 1;
/// Mehr Bilder nimmt „Fotos“ von keinem Server an.
const MOST: usize = 1_000_000;
/// So oft wird die ganze Zeitleiste geholt, auch wenn nichts darauf hindeutet, dass etwas fehlt.
const SWEEP: i64 = 7 * DAY;

/// Ein Bild bei Immich
#[derive(Clone, PartialEq, Debug)]
pub struct Far {
    /// Der Pfad ist nur sein Name, und `changed` steigt nicht, sondern ist bei jedem Aussehen ein anderes.
    pub photo: Photo,
    pub key: Key,
    pub sum: [u8; 20],
    /// Dauer in Millisekunden, wenn es ein Video ist. 0 = nicht bekannt
    pub video: Option<u32>,
    pub spot: String,
    /// Steht in der eigenen Zeitleiste. Sonst kommt es nur aus einem Album.
    pub shown: bool,
    /// Dieselben Bilder auf diesem PC, siehe `pair`. Steht nicht in der Datei.
    pub twins: Vec<u32>,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Album,
    Person,
}
#[derive(Clone, PartialEq, Debug)]
pub struct Group {
    pub id: u32,
    pub kind: Kind,
    pub key: Key,
    pub name: String,
    /// Der Stand des Albums, zu dem `members` gehört
    pub stamp: (i64, u32),
    pub members: BTreeSet<u32>,
}
#[derive(Clone, PartialEq, Debug)]
pub struct Remote {
    /// Nach `photo.id` geordnet
    pub photos: Vec<Far>,
    pub groups: Vec<Group>,
    next: u32,
    /// Bis zu dieser Änderung ist alles bekannt, in Millisekunden seit 1970.
    newest: i64,
    /// Wann zuletzt die ganze Zeitleiste kam. 0 = noch nie
    pub swept: Moment,
    /// Um so viele Bilder zählte der Server dabei anders. Ohne das käme bei jedem Mal wieder alles.
    odd: i64,
    /// SHA-1 der Dateien auf diesem PC und zu welchem Stand der Datei sie gehört
    pub sums: BTreeMap<u32, (u64, [u8; 20])>,
    /// Von einem Bild auf diesem PC zu demselben bei Immich
    mates: BTreeMap<u32, u32>,
    index: BTreeMap<Key, u32>,
}
impl Default for Remote {
    fn default() -> Self {
        Remote { photos: Vec::new(), groups: Vec::new(), next: FAR, newest: 0, swept: 0, odd: 0, sums: BTreeMap::new(), mates: BTreeMap::new(), index: BTreeMap::new() }
    }
}
/// Was ein Abgleich herausgefunden hat, der Reihe nach
#[derive(Clone, PartialEq, Debug)]
pub enum News {
    /// Alle Alben oder alle Personen, die es gibt
    Groups(Kind, Vec<Listed>),
    /// Diese Bilder gibt es. `true` = sie stehen in der Zeitleiste.
    Pictures(Vec<Entry>, bool),
    /// Genau diese Bilder gehören dazu.
    Members(Key, (i64, u32), Vec<Key>),
    /// Genau diese Bilder stehen in der Zeitleiste.
    Timeline(BTreeSet<Key>),
    /// Fertig: `newest`, `odd` und, wenn alles kam, die Zeit dafür
    Done(i64, i64, Option<Moment>),
}
/// Was ein Abgleich wissen muss, bevor er anfängt
pub struct Known {
    shown: BTreeSet<Key>,
    albums: BTreeMap<Key, (i64, u32)>,
    newest: i64,
    swept: Moment,
    odd: i64,
}

impl Remote {
    /// Leer, aber mit neuen Nummern. So passt nichts zu Dateien im Zwischenspeicher, die noch vom vorigen Server stammen.
    pub fn emptied(&self) -> Self {
        Remote { next: self.next, ..Remote::default() }
    }
    fn at(&self, id: u32) -> Option<usize> {
        self.photos.binary_search_by_key(&id, |far| far.photo.id).ok()
    }
    pub fn get(&self, id: u32) -> Option<&Far> {
        self.at(id).map(|at| &self.photos[at])
    }
    pub fn get_mut(&mut self, id: u32) -> Option<&mut Far> {
        self.at(id).map(|at| &mut self.photos[at])
    }
    pub fn find(&self, key: &Key) -> Option<u32> {
        self.index.get(key).copied()
    }
    pub fn group(&self, id: u32) -> Option<&Group> {
        self.groups.iter().find(|group| group.id == id)
    }
    /// Dasselbe Bild bei Immich
    pub fn mate(&self, local: u32) -> Option<&Far> {
        self.mates.get(&local).and_then(|&id| self.get(id))
    }
    pub fn known(&self) -> Known {
        let albums = self.groups.iter().filter(|group| group.kind == Kind::Album).map(|group| (group.key, group.stamp)).collect();
        Known { shown: self.photos.iter().filter(|far| far.shown).map(|far| far.key).collect(), albums, newest: self.newest, swept: self.swept, odd: self.odd }
    }
    fn number(&mut self) -> Option<u32> {
        (self.next < LOOSE).then(|| {
            self.next += 1;
            self.next - 1
        })
    }
    pub fn apply(&mut self, news: News) {
        match news {
            News::Groups(kind, all) => {
                let there: BTreeSet<Key> = all.iter().map(|one| one.key).collect();
                self.groups.retain(|group| group.kind != kind || there.contains(&group.key));
                let known: BTreeMap<Key, usize> = self.groups.iter().enumerate().filter(|group| group.1.kind == kind).map(|(at, group)| (group.key, at)).collect();
                let mut new = BTreeSet::new();
                for Listed { key, name, .. } in all {
                    if let Some(&at) = known.get(&key) {
                        self.groups[at].name = name;
                    } else if new.insert(key) {
                        let Some(id) = self.number() else { return };
                        self.groups.push(Group { id, kind, key, name, stamp: (0, 0), members: BTreeSet::new() });
                    }
                }
                // Alben nach dem Namen. Wen niemand benannt hat, steht unter den Personen hinten, sonst zählt, wer auf mehr Bildern ist.
                self.groups.sort_by_cached_key(|group| match group.kind {
                    Kind::Album => (0, false, 0, group.name.to_lowercase()),
                    Kind::Person => (1, group.name.is_empty(), usize::MAX - group.members.len(), String::new()),
                });
            }
            News::Pictures(all, shown) => self.learn(all, shown),
            News::Members(key, stamp, all) => {
                let members = all.iter().filter_map(|key| self.find(key)).collect();
                if let Some(group) = self.groups.iter_mut().find(|group| group.key == key) {
                    (group.stamp, group.members) = (stamp, members);
                }
            }
            News::Timeline(keys) => {
                self.photos.iter_mut().for_each(|far| far.shown = keys.contains(&far.key));
                let kept: BTreeSet<u32> = self.groups.iter().filter(|group| group.kind == Kind::Album).flat_map(|group| group.members.iter().copied()).collect();
                self.photos.retain(|far| far.shown || kept.contains(&far.photo.id));
                self.index = self.photos.iter().map(|far| (far.key, far.photo.id)).collect();
                for group in &mut self.groups {
                    group.members.retain(|&id| self.photos.binary_search_by_key(&id, |far| far.photo.id).is_ok());
                }
            }
            News::Done(newest, odd, swept) => (self.newest, self.odd, self.swept) = (newest, odd, swept.unwrap_or(self.swept)),
        }
    }
    fn learn(&mut self, all: Vec<Entry>, shown: bool) {
        let (mut seen, mut people) = (BTreeSet::new(), BTreeSet::new());
        for entry in all {
            let old = self.find(&entry.key);
            // Die Grenze gilt für Zeitleiste und Alben zusammen.
            let Some(id) = old.or_else(|| (self.photos.len() < MOST).then(|| self.number()).flatten()) else { continue };
            seen.insert(id);
            people.extend(entry.people.iter().map(|&key| (key, id)));
            let photo = Photo { id, path: units(&entry.name), size: entry.size, changed: entry.look, taken: entry.taken, width: entry.width, height: entry.height, known: true,
                favorite: entry.favorite, ..Photo::default() };
            let mut far = Far { photo, key: entry.key, sum: entry.sum, video: entry.video, spot: entry.spot, shown, twins: Vec::new() };
            if let Some(old) = old.and_then(|id| self.get_mut(id)) {
                far.shown |= old.shown;
                // Gilt nur bis zum Beenden: Vielleicht war nur die Übertragung schlecht.
                far.photo.broken = old.photo.broken && old.photo.changed == far.photo.changed;
                // Bis zum nächsten `pair` steht es sonst kurz zweimal da.
                if far.sum == old.sum {
                    far.twins = core::mem::take(&mut old.twins);
                }
                *old = far;
            } else {
                // Neue Nummern sind immer die höchsten, die Reihenfolge stimmt also.
                self.index.insert(entry.key, id);
                self.photos.push(far);
            }
        }
        for group in self.groups.iter_mut().filter(|group| group.kind == Kind::Person) {
            if !group.members.is_empty() {
                seen.iter().filter(|&&id| !people.contains(&(group.key, id))).for_each(|id| _ = group.members.remove(id));
            }
            group.members.extend(people.range((group.key, 0)..=(group.key, u32::MAX)).map(|one| one.1));
        }
    }
    /// Welche Dateien es noch zu berechnen gibt. Nur wenn eine genauso groß ist wie ein Bild bei Immich, kann sie dasselbe sein.
    pub fn unknown(&self, library: &Library) -> Vec<(u32, Path, u64)> {
        let sizes: BTreeSet<u64> = self.photos.iter().map(|far| far.photo.size).collect();
        let open = |photo: &&Photo| photo.place == Where::Here && sizes.contains(&photo.size) && self.sums.get(&photo.id).is_none_or(|sum| sum.0 != photo.changed);
        library.photos.iter().filter(open).map(|photo| (photo.id, photo.path.clone(), photo.changed)).collect()
    }
    /// Sucht zu jedem Bild dasselbe auf der anderen Seite.
    pub fn pair(&mut self, library: &Library) {
        self.sums.retain(|&id, _| library.get(id).is_some());
        let mut locals: BTreeMap<[u8; 20], Vec<u32>> = BTreeMap::new();
        for (&id, sum) in self.sums.iter().filter(|(id, sum)| library.get(**id).is_some_and(|photo| photo.changed == sum.0)) {
            locals.entry(sum.1).or_default().push(id);
        }
        self.mates.clear();
        for far in &mut self.photos {
            far.twins = locals.get(&far.sum).cloned().unwrap_or_default();
            // Liegt es dort zweimal, zählt das aus der eigenen Zeitleiste.
            for &id in &far.twins {
                if far.shown || !self.mates.contains_key(&id) {
                    self.mates.insert(id, far.photo.id);
                }
            }
        }
    }
    pub fn write(&self) -> Vec<u8> {
        let mut out = Writer(MARK.to_vec());
        let text = |out: &mut Writer, text: &str| {
            out.long(text.len() as u32);
            out.0.extend(text.bytes());
        };
        out.long(VERSION);
        out.long(self.next);
        [self.newest as u64, self.swept as u64, self.odd as u64].into_iter().for_each(|value| out.full(value));
        out.long(self.photos.len() as u32);
        for Far { photo, key, sum, video, spot, shown, .. } in &self.photos {
            out.long(photo.id);
            out.0.extend(key.iter().chain(sum));
            out.path(&photo.path);
            text(&mut out, spot);
            [photo.size, photo.changed, photo.taken as u64].into_iter().for_each(|value| out.full(value));
            [photo.width, photo.height, video.unwrap_or(0)].into_iter().for_each(|value| out.long(value));
            out.0.push(u8::from(photo.favorite) | u8::from(*shown) << 2 | u8::from(video.is_some()) << 3);
        }
        out.long(self.groups.len() as u32);
        for group in &self.groups {
            out.long(group.id);
            out.0.push(u8::from(group.kind == Kind::Person));
            out.0.extend(group.key);
            text(&mut out, &group.name);
            out.full(group.stamp.0 as u64);
            out.long(group.stamp.1);
            out.long(group.members.len() as u32);
            group.members.iter().for_each(|&id| out.long(id));
        }
        out.long(self.sums.len() as u32);
        for (&id, (changed, sum)) in &self.sums {
            out.long(id);
            out.full(*changed);
            out.0.extend(sum);
        }
        let all = check(&out.0);
        out.long(all);
        out.0
    }
    /// `None` heißt: neu holen.
    pub fn read(data: &[u8]) -> Option<Self> {
        let (body, sum) = data.split_last_chunk()?;
        if check(body) != u32::from_le_bytes(*sum) {
            return None;
        }
        let mut from = Reader(body.strip_prefix(MARK)?);
        if from.long()? != VERSION {
            return None;
        }
        let next = from.long()?;
        let [newest, swept, odd] = [from.full()? as i64, from.full()? as i64, from.full()? as i64];
        let photos = from.list(|from| {
            let (id, key, sum, path, spot) = (from.long()?, from.bytes()?, from.bytes()?, from.path()?, from.text()?);
            let (size, changed, taken) = (from.full()?, from.full()?, from.full()? as i64);
            let (width, height, video, [flags]) = (from.long()?, from.long()?, from.long()?, from.bytes()?);
            let photo = Photo { id, path, size, changed, taken, width, height, known: true, favorite: flags & 1 != 0, ..Photo::default() };
            Some(Far { photo, key, sum, video: (flags & 8 != 0).then_some(video), spot, shown: flags & 4 != 0, twins: Vec::new() })
        })?;
        let groups = from.list(|from| {
            let (id, [kind], key, name) = (from.long()?, from.bytes()?, from.bytes()?, from.text()?);
            let kind = if kind == 0 { Kind::Album } else { Kind::Person };
            Some(Group { id, kind, key, name, stamp: (from.full()? as i64, from.long()?), members: from.list(Reader::long)?.into_iter().collect() })
        })?;
        let sums = from.list(|from| Some((from.long()?, (from.full()?, from.bytes()?))))?.into_iter().collect();
        let ids = FAR..next;
        // Damit wird gerechnet. Zeiten passen in jedes Jahr, das ein Kalender kennt.
        let sane = |photo: &Photo| photo.taken.unsigned_abs() < 1 << 40 && photo.width.max(photo.height) <= 1 << 20;
        let good = photos.iter().all(|far| sane(&far.photo)) && (0..1 << 50).contains(&newest) && (0..1 << 40).contains(&swept) && odd.abs() < MOST_COUNT;
        let good = good && photos.len() <= MOST && next <= LOOSE && photos.windows(2).all(|two| two[0].photo.id < two[1].photo.id) && photos.iter().map(|far| far.photo.id).chain(groups.iter().map(|group| group.id)).all(|id| ids.contains(&id));
        let index = photos.iter().map(|far| (far.key, far.photo.id)).collect();
        good.then_some(Remote { photos, groups, next, newest, swept, odd, sums, mates: BTreeMap::new(), index })
    }
}

/// Holt alle Seiten von `which` und gibt jede weiter, sobald sie da ist.
pub fn pages(net: &mut impl Net, which: &Which, each: &mut impl FnMut(Vec<Entry>)) -> Result<(), Fail> {
    let (mut cursor, mut count) = (None, 0);
    loop {
        let (page, next) = pictures(&net.ask(&Way::Pictures(which.clone(), cursor))?).ok_or(Fail::Answer)?;
        count += page.len();
        let empty = page.is_empty();
        each(page);
        match next {
            None => return Ok(()),
            // So kommt auch ein Server nicht davon, der kein Ende findet.
            Some(_) if empty || count > MOST => return Err(Fail::Answer),
            next => cursor = next,
        }
    }
}
/// Bringt das Verzeichnis auf den neuesten Stand. Bricht es ab, gilt weiter, was `tell` schon bekam, und nichts als gelöscht.
pub fn sync(net: &mut impl Net, known: Known, now: Moment, tell: &mut impl FnMut(News)) -> Result<(), Fail> {
    let mut all = Vec::new();
    for page in 1.. {
        let (some, more) = people(&net.ask(&Way::People(page))?).ok_or(Fail::Answer)?;
        let more = more && !some.is_empty();
        all.extend(some);
        if !more {
            break;
        }
        if all.len() > MOST {
            return Err(Fail::Answer);
        }
    }
    tell(News::Groups(Kind::Person, all));
    let listed = albums(&net.ask(&Way::Albums)?).ok_or(Fail::Answer)?;
    tell(News::Groups(Kind::Album, listed.clone()));

    let (mut shown, mut newest) = (known.shown, known.newest);
    let mut whole = now - known.swept >= SWEEP || known.swept > now;
    let mut odd = known.odd;
    if !whole {
        // Ein paar Minuten doppelt: Was gleichzeitig hereinkam, kann eine etwas ältere Zeit tragen.
        pages(net, &Which::Since(known.newest - 300_000), &mut |page| {
            newest = page.iter().map(|entry| entry.updated).fold(newest, i64::max);
            shown.extend(page.iter().map(|entry| entry.key));
            tell(News::Pictures(page, true));
        })?;
        // Eine Zeit weit in der Zukunft würde sonst alles verdecken, was danach kommt. Ein Tag Abstand reicht für jede Zeitzone.
        newest = newest.min((now + DAY) * 1000);
        let there = count(&net.ask(&Way::Count)?).ok_or(Fail::Answer)?;
        whole = there - shown.len() as i64 != odd;
    }
    if whole {
        (shown, newest) = (BTreeSet::new(), 0);
        pages(net, &Which::Mine, &mut |page| {
            newest = page.iter().map(|entry| entry.updated).fold(newest, i64::max);
            shown.extend(page.iter().map(|entry| entry.key));
            tell(News::Pictures(page, true));
        })?;
        odd = count(&net.ask(&Way::Count)?).ok_or(Fail::Answer)? - shown.len() as i64;
        // Das dauert. Was in der Zeit dazukam, kann auf einer Seite stehen, die schon durch war: Beim nächsten Mal zählen die letzten Tage noch einmal.
        newest = newest.min((now - 2 * DAY) * 1000);
    }
    let mut all = 0;
    for album in listed.into_iter().filter(|album| known.albums.get(&album.key) != Some(&album.stamp)) {
        let mut members = Vec::new();
        pages(net, &Which::Album(album.key), &mut |page| {
            members.extend(page.iter().map(|entry| entry.key));
            tell(News::Pictures(page, false));
        })?;
        all += members.len();
        if all > 4 * MOST {
            return Err(Fail::Answer);
        }
        tell(News::Members(album.key, album.stamp, members));
    }
    // Erst jetzt, denn ein Bild, das nicht mehr in der Zeitleiste steht, kann noch in einem Album sein.
    if whole {
        tell(News::Timeline(shown));
    }
    tell(News::Done(newest, odd, whole.then_some(now)));
    Ok(())
}

/// Liegt der Inhalt dieser Datei nur in der Cloud, etwa bei OneDrive? Wer sie liest, lädt sie herunter. Das zeigen drei Merkmale: OFFLINE,
/// RECALL_ON_OPEN und RECALL_ON_DATA_ACCESS.
pub fn is_elsewhere(attributes: u32) -> bool {
    attributes & (0x1000 | 0x4_0000 | 0x40_0000) != 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::{format, string::ToString, vec};

    #[test]
    fn cloud_files() {
        // Gewöhnlich, schreibgeschützt, immer auf diesem Gerät behalten (PINNED)
        assert!([0x20, 0x21, 0x8_0020].iter().all(|&here| !is_elsewhere(here)));
        // So zeigt OneDrive eine Datei, die nur online liegt.
        assert!([0x1020, 0x4_0020, 0x40_0020, 0x50_1620].iter().all(|&away| is_elsewhere(away)));
    }
    /// Ein nachgebauter Server: Nummer des Bilds, zuletzt geändert, in der Zeitleiste
    struct Server { pictures: Vec<(u8, i64, bool)>, album: Vec<u8>, asked: Vec<Way>, fails_after: usize }
    fn id(number: u8) -> String {
        format!("000000{number:02x}-0000-0000-0000-000000000000")
    }
    impl Net for Server {
        fn ask(&mut self, way: &Way) -> Result<Vec<u8>, Fail> {
            if self.asked.len() >= self.fails_after {
                return Err(Fail::Away);
            }
            self.asked.push(way.clone());
            let item = |&(number, updated, _): &(u8, i64, bool)| format!(r#"{{"id":"{}","checksum":"{}AAAAAAAAAAAAAAAAAAAAAAAAAA=","originalFileName":"{number}.jpg","type":"IMAGE",
                "localDateTime":"2026-01-01T00:00:00Z","updatedAt":"1970-01-01T00:00:{updated:02}Z","people":[{{"id":"{}"}}]}}"#, id(number), char::from(b'A' + number), id(100 + number % 2));
            Ok(match way {
                Way::People(_) => format!(r#"{{"people":[{{"id":"{}","name":"Ada"}},{{"id":"{}","name":null}}],"hasNextPage":false}}"#, id(100), id(101)),
                Way::Albums => format!(r#"[{{"id":"{}","albumName":"Nordsee","assetCount":{},"updatedAt":"1970-01-01T00:00:01Z"}}]"#, id(200), self.album.len()),
                Way::Count => format!(r#"[{{"count":{}}}]"#, self.pictures.iter().filter(|one| one.2).count()),
                Way::Pictures(which, cursor) => {
                    let all: Vec<_> = self.pictures.iter().filter(|one| match which {
                        Which::Mine => one.2,
                        Which::Since(time) => one.2 && one.1 * 1000 >= *time + 300_000,
                        Which::Album(_) => self.album.contains(&one.0),
                        Which::Person(_) => false,
                    }).collect();
                    // Zwei je Seite
                    let from: usize = cursor.as_ref().map_or(0, |cursor| cursor.parse().unwrap());
                    let next = if from + 2 < all.len() { format!("\"{}\"", from + 2) } else { "null".into() };
                    let items: Vec<String> = all.into_iter().skip(from).take(2).map(item).collect();
                    format!(r#"{{"assets":{{"items":[{}],"nextCursor":{next}}}}}"#, items.join(","))
                }
                _ => unreachable!(),
            }.into_bytes())
        }
    }
    fn server(pictures: &[(u8, i64, bool)], album: &[u8]) -> Server {
        Server { pictures: pictures.to_vec(), album: album.to_vec(), asked: Vec::new(), fails_after: usize::MAX }
    }
    const NOW: Moment = 100 * DAY;
    fn run(server: &mut Server, remote: &mut Remote, now: Moment) -> Result<(), Fail> {
        let mut news = Vec::new();
        server.asked.clear();
        let done = sync(server, remote.known(), now, &mut |one| news.push(one));
        news.into_iter().for_each(|one| remote.apply(one));
        done
    }
    fn names(remote: &Remote) -> Vec<String> {
        remote.photos.iter().map(|far| far.photo.name()).collect()
    }

    #[test]
    fn learns_and_forgets() {
        let (mut far, mut remote) = (server(&[(1, 10, true), (2, 11, true), (3, 12, true), (4, 13, false)], &[3, 4]), Remote::default());
        run(&mut far, &mut remote, NOW).unwrap();
        assert_eq!(names(&remote), ["1.jpg", "2.jpg", "3.jpg", "4.jpg"]);
        assert!(!remote.photos[3].shown && remote.photos[2].shown, "archiviert, aber im Album");
        let members = |remote: &Remote, name: &str| remote.groups.iter().find(|group| group.name == name).unwrap().members.len();
        assert_eq!((members(&remote, "Nordsee"), members(&remote, "Ada"), members(&remote, "")), (2, 2, 2));
        let ids: Vec<u32> = remote.photos.iter().map(|far| far.photo.id).collect();
        // Beim zweiten Mal kommt nur, was neu ist, und das Album bleibt.
        far.pictures.push((5, 20, true));
        run(&mut far, &mut remote, NOW + 60).unwrap();
        assert!(!far.asked.iter().any(|way| matches!(way, Way::Pictures(Which::Mine | Which::Album(_), _))));
        assert!(names(&remote).len() == 5 && remote.photos[..4].iter().map(|far| far.photo.id).eq(ids));
        // Dort gelöscht: Die Zahl stimmt nicht mehr, also kommt alles noch einmal.
        far.pictures.remove(0);
        run(&mut far, &mut remote, NOW + 120).unwrap();
        assert_eq!(names(&remote), ["2.jpg", "3.jpg", "4.jpg", "5.jpg"]);
        assert_eq!(members(&remote, ""), 2);
        // Aus dem Album genommen
        far.album = vec![3];
        far.pictures.push((6, 21, true));
        run(&mut far, &mut remote, NOW + 8 * DAY).unwrap();
        assert_eq!(names(&remote), ["2.jpg", "3.jpg", "5.jpg", "6.jpg"]);
    }
    /// Wo auch immer es abbricht: Nichts verschwindet, und beim nächsten Mal stimmt wieder alles.
    #[test]
    fn a_broken_sync_forgets_nothing() {
        let (mut far, mut remote) = (server(&[(1, 10, true), (2, 11, true), (3, 12, true)], &[1]), Remote::default());
        run(&mut far, &mut remote, NOW).unwrap();
        far.pictures.remove(1);
        far.pictures.push((4, 13, true));
        far.pictures.push((5, 13, true));
        for after in 0.. {
            let mut copy = remote.clone();
            far.fails_after = after;
            if run(&mut far, &mut copy, NOW + 60).is_ok() {
                assert!(after > 5);
                break;
            }
            assert!(["1.jpg", "2.jpg", "3.jpg"].iter().all(|name| names(&copy).contains(&name.to_string())), "{after}");
            far.fails_after = usize::MAX;
            run(&mut far, &mut copy, NOW + 60).unwrap();
            assert_eq!(names(&copy), ["1.jpg", "3.jpg", "4.jpg", "5.jpg"], "{after}");
        }
    }
    /// Ein Server, der anders zählt, als er nennt, löst nicht jedes Mal alles aus. Einer ohne Ende wird abgebrochen.
    #[test]
    fn strange_servers() {
        struct Odd(Server, bool);
        impl Net for Odd {
            fn ask(&mut self, way: &Way) -> Result<Vec<u8>, Fail> {
                let answer = self.0.ask(way)?;
                Ok(match way {
                    Way::Count => br#"[{"count":9}]"#.to_vec(),
                    Way::Pictures(..) if self.1 => br#"{"assets":{"items":[],"nextCursor":"x"}}"#.to_vec(),
                    _ => answer,
                })
            }
        }
        let (mut far, mut remote) = (Odd(server(&[(1, 10, true)], &[]), false), Remote::default());
        for _ in 0..2 {
            let mut news = Vec::new();
            far.0.asked.clear();
            sync(&mut far, remote.known(), NOW, &mut |one| news.push(one)).unwrap();
            news.into_iter().for_each(|one| remote.apply(one));
        }
        assert!(!far.0.asked.contains(&Way::Pictures(Which::Mine, None)));
        far.1 = true;
        assert_eq!(sync(&mut far, remote.known(), NOW, &mut |_| {}), Err(Fail::Answer));
    }
    /// Ein Bild, das angeblich erst in Jahren geändert wird, verdeckt nicht, was bis dahin dazukommt.
    #[test]
    fn a_time_in_the_future() {
        let (mut far, mut remote) = (server(&[(1, 10, true)], &[]), Remote::default());
        run(&mut far, &mut remote, NOW).unwrap();
        remote.newest = i64::MAX / 4;
        run(&mut far, &mut remote, NOW + 60).unwrap();
        assert_eq!(remote.newest, (NOW + 60 + DAY) * 1000);
        let wrong: [fn(&mut Remote); 5] =
            [|far| far.newest = i64::MAX, |far| far.odd = i64::MIN + 1, |far| far.swept = -1, |far| far.photos[0].photo.taken = i64::MIN, |far| far.photos[0].photo.width = u32::MAX];
        for change in wrong {
            let mut copy = remote.clone();
            change(&mut copy);
            assert!(Remote::read(&copy.write()).is_none());
        }
    }
    #[test]
    fn the_same_picture_twice() {
        let (mut far, mut remote) = (server(&[(1, 10, true), (2, 11, true)], &[]), Remote::default());
        run(&mut far, &mut remote, NOW).unwrap();
        remote.photos.iter_mut().for_each(|far| far.photo.size = 7);
        let photo = |id, size| Photo { id, size, changed: 5, path: units("x"), ..Photo::default() };
        let mut library = Library { photos: vec![photo(1, 7), photo(2, 8), photo(3, 7)], next: 4, ..Library::default() };
        assert_eq!(remote.unknown(&library).iter().map(|one| one.0).collect::<Vec<_>>(), [1, 3]);
        let sum = remote.photos[1].sum;
        remote.sums.extend([(1, (5, sum)), (3, (5, [9; 20]))]);
        remote.pair(&library);
        assert!(remote.unknown(&library).is_empty() && remote.mate(1).unwrap().sum == sum && remote.mate(3).is_none() && remote.photos[1].twins == [1]);
        // Die Datei ist jetzt eine andere.
        library.photos[0].changed = 6;
        remote.pair(&library);
        assert!(remote.unknown(&library).len() == 1 && remote.mate(1).is_none() && remote.photos[1].twins.is_empty());
    }
    #[test]
    fn there_and_back() {
        let (mut far, mut remote) = (server(&[(1, 10, true), (2, 11, true), (4, 13, false)], &[4]), Remote::default());
        run(&mut far, &mut remote, NOW).unwrap();
        remote.photos[0].video = Some(42_000);
        remote.photos[1].spot = "Köln".into();
        remote.sums.insert(3, (5, [9; 20]));
        let good = remote.write();
        assert_eq!(Remote::read(&good), Some(remote));
        assert!((0..good.len()).all(|end| Remote::read(&good[..end]).is_none()));
        for at in 0..good.len() - 4 {
            let mut data = good.clone();
            data[at] ^= 0x10;
            assert!(Remote::read(&data).is_none());
            // Auch mit passender Prüfsumme darf nichts abstürzen.
            let end = data.len() - 4;
            let sum = check(&data[..end]);
            data[end..].copy_from_slice(&sum.to_le_bytes());
            Remote::read(&data);
        }
    }
}
