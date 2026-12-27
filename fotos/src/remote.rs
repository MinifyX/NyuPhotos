// SPDX-License-Identifier: GPL-3.0-or-later
//! Was „Fotos“ mit Immich tut, solange das Fenster offen ist: verbinden, abgleichen, suchen, Bilder holen und behalten. Alles davon läuft in
//! eigenen Threads und liest beim Server nur, dafür sorgt `mediathek::immich`. Hier liegt es im Ordner `Immich` neben der Mediathek, und
//! verschwindet mit dem Trennen.
use crate::{cell, net::{self, Line}, secret, work::{self, exists, load, open_quiet, save, send, spawn, try_spawn, Kept, Large, SMALL_SIDE}, App};
use alloc::{collections::BTreeSet, format, string::{String, ToString}, sync::Arc, vec::Vec};
use client::{kernel32::*, Found, Mutex, NO_HANDLE};
use core::{cell::Cell, sync::atomic::{AtomicU32, Ordering::SeqCst}};
use grafik::png::Picture;
use gui::{KillTimer, SetTimer};
use mediathek::{field::Field, immich::{hits, Address, Fail, Key, Net, Secret, Way, Which}, people, remote::{pages, sync, News, Remote, FAR}, sha1::Sha1, state::Link, Path, Photo};
use ordner::names::{join, units};
use papierkorb::{ended, size_of};

/// Eine Nachricht für `App::told`
pub const TOLD: u32 = 0x8006;
/// Zeit für den nächsten Abgleich
const SYNC: u64 = 3;
/// Kurz nach dem letzten Buchstaben fragt die Suche den Server.
const LOOK: u64 = 4;
/// So viele Millisekunden liegen zwischen zwei Abgleichen, und wenn der Server zuletzt nicht zu erreichen war
const PAUSE: u32 = 600_000;
const SHORT_PAUSE: u32 = 60_000;
/// So viel darf jeder der beiden Ordner mit Bildern auf der Platte belegen.
const MOST_KEPT: u64 = 500 << 20;
/// So viele große Bilder kommen höchstens gleichzeitig.
const MOST_LARGE: u32 = 3;
/// So viele Gesichter holt ein Thread, bevor er nachsieht, welche noch zu sehen sind.
const FACES: usize = 8;

/// Die wievielte Verbindung gerade gilt. Was zu einer früheren gehört, wird verworfen und nichts davon mehr geschrieben.
static TURN: AtomicU32 = AtomicU32::new(0);
/// Wer im Ordner etwas an seinen Platz legt oder alles löscht, hält das fest.
static FILES: Mutex<()> = Mutex::new(());
/// Die wievielte Fassung des Verzeichnisses auf die Platte soll. Eine ältere kommt nicht mehr an ihren Platz.
static INDEX: AtomicU32 = AtomicU32::new(0);
/// Die neueste Bitte um ein großes Bild, als Vorschau und als Original, und wie viele gerade kommen
static NEWEST: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
static LARGE: AtomicU32 = AtomicU32::new(0);

/// Was das Fenster über die Verbindung weiß
#[derive(Default)]
pub struct Session {
    line: Option<Arc<Line>>,
    /// Der wievielte Versuch im Dialog
    attempt: u32,
    /// Die gespeicherten Zugangsdaten werden noch entschlüsselt.
    opening: bool,
    syncing: bool,
    /// Für diesen PC und für Freigaben: Ein langsames NAS hält sonst alles auf.
    hashing: [bool; 2],
    /// Wann der letzte Abgleich endete und wann die Zeitleiste zuletzt neu geordnet wurde
    synced: u64,
    sorted: u64,
    look: String,
    /// Wessen Gesicht schon verlangt war
    faces: BTreeSet<u32>,
    facing: bool,
}
pub enum Told {
    Linked(u32, Address, Secret, Arc<Line>, bool),
    Refused(u32, Fail),
    /// Was gespeichert war. `None`: Es lässt sich nicht mehr lesen.
    Opened(Option<(Address, Result<Line, Fail>)>),
    CanLook(bool),
    News(News),
    Synced(Result<(), Fail>),
    Found(String, Result<Vec<Key>, Fail>),
    Person(Result<(), Fail>),
    Face(u32, Option<Picture>),
    Faced,
    /// `true` = das waren die letzten.
    Sums(Vec<(u32, u64, [u8; 20])>, Option<bool>),
    Unkept,
}

pub fn folder(store: &[u16]) -> Path {
    join(store, &units("Immich"))
}
fn index(store: &[u16]) -> Path {
    join(&folder(store), &units("Verzeichnis.nyu"))
}
fn login(store: &[u16]) -> Path {
    join(&folder(store), &units("Zugang.nyu"))
}
/// Die beiden Ordner mit Bildern, die es jederzeit wieder beim Server gibt
fn caches(store: &[u16]) -> [Path; 2] {
    ["Vorschau", "Bilder"].map(|name| join(&folder(store), &units(name)))
}
/// Dateinamen entstehen nur aus eigenen Nummern, nie aus dem, was der Server schickt.
fn picture_name(store: &[u16], name: &str) -> Path {
    join(&caches(store)[1], &units(name))
}
fn is_now(turn: u32) -> bool {
    TURN.load(SeqCst) == turn
}
unsafe fn prepare(store: &[u16]) {
    CreateDirectoryW(ended(&folder(store)).as_ptr(), 0);
    caches(store).iter().for_each(|path| _ = CreateDirectoryW(ended(path).as_ptr(), 0));
}
/// Schreibt eine Datei daneben und tauscht sie erst dann ein, wenn `counts` das noch will. Nach dem Trennen bleibt nichts liegen.
unsafe fn put_with(counts: impl Fn() -> bool, path: &[u16], write: impl FnOnce(&[u16]) -> bool) -> bool {
    let mut part = path.to_vec();
    part.extend(units(&format!(".{:x}.teil", GetCurrentThreadId())));
    let written = write(&part);
    let lock = FILES.lock();
    // 1 = ersetzt, was dort liegt.
    let good = written && counts() && MoveFileExW(ended(&part).as_ptr(), ended(path).as_ptr(), 1) != 0;
    drop(lock);
    if !good {
        DeleteFileW(ended(&part).as_ptr());
    }
    good
}
pub unsafe fn put(turn: u32, path: &[u16], data: &[u8]) -> bool {
    put_with(|| is_now(turn), path, |part| save(part, data, false))
}
/// Alle Dateien eines Ordners: Name, geschrieben, Größe
unsafe fn files(folder: &[u16]) -> Vec<(Path, u64, u64)> {
    let (mut all, mut found) = (Vec::new(), Found::EMPTY);
    let search = FindFirstFileW(ended(&join(folder, &[42])).as_ptr(), &mut found);
    if search == NO_HANDLE {
        return all;
    }
    loop {
        if !found.is_folder() {
            all.push((join(folder, found.name()), found.written(), size_of(&found)));
        }
        if FindNextFileW(search, &mut found) == 0 {
            break;
        }
    }
    FindClose(search);
    all
}
/// Löscht, was am längsten da ist, bis der Rest höchstens `most` belegt.
unsafe fn prune(store: &[u16], most: u64) {
    // Erst beide Listen: Was eine neue Verbindung währenddessen anlegt, steht nicht darin.
    for mut all in caches(store).map(|folder| files(&folder)) {
        let mut size: u64 = all.iter().map(|file| file.2).sum();
        all.sort_by_key(|file| file.1);
        for (path, _, own) in all {
            if size <= most {
                break;
            }
            DeleteFileW(ended(&path).as_ptr());
            size -= own;
        }
    }
}
/// Löscht, was neben den Bildern liegt, auch angefangene Dateien. Darin kann der verschlüsselte Schlüssel stehen.
unsafe fn clear(store: &[u16]) {
    files(&folder(store)).iter().for_each(|file| _ = DeleteFileW(ended(&file.0).as_ptr()));
}
/// Wartet `work` auf das Netz, läuft es nie im Thread des Fensters. Gibt es keinen anderen, gilt es als gescheitert.
unsafe fn off(window: u64, turn: u32, failed: Told, work: impl FnOnce() + 'static) {
    if try_spawn(work).is_err() {
        send(window, TOLD, (turn, failed));
    }
}
unsafe fn idle_thread() {
    // THREAD_PRIORITY_LOWEST
    work::SetThreadPriority(work::GetCurrentThread(), -2);
}

/// Holt ein kleines Vorschaubild. Entpackt wird es wie jedes fremde Bild nur im abgeschotteten Prozess.
pub unsafe fn open_small(mut line: &Line, store: &[u16], photo: &Photo, key: Key) -> Result<Kept, cell::Error> {
    // Was hier schiefgeht, sagt nichts über das Bild: Vielleicht hat der Server die Vorschau noch gar nicht gemacht.
    let data = line.ask(&Way::Small(key)).map_err(|_| cell::Error::Away)?;
    let path = picture_name(store, &format!("{:08x}.{:x}.teil", photo.id, GetCurrentThreadId()));
    // Lässt es sich aber nicht entpacken, hilft auch kein zweites Holen.
    let opened = if save(&path, &data, false) { cell::open(&path, SMALL_SIDE) } else { Err(cell::Error::Away) };
    DeleteFileW(ended(&path).as_ptr());
    opened.map(|opened| (opened.picture, (photo.width, photo.height)))
}
/// Öffnet eine Datei aus dem Zwischenspeicher, und holt sie vorher, wenn sie fehlt oder sich nicht öffnen lässt.
unsafe fn open_kept(line: Option<&Line>, turn: u32, path: &[u16], way: &Way, side: u32, go_on: impl FnOnce() -> bool) -> Result<Picture, Fail> {
    if let Some(opened) = exists(path).then(|| cell::open(path, side).ok()).flatten() {
        return Ok(opened.picture);
    }
    if !go_on() {
        return Err(Fail::Stopped);
    }
    let mut line = line.ok_or(Fail::Away)?;
    let data = line.ask(way)?;
    if !put(turn, path, &data) {
        // Eine volle Platte zum Beispiel. Das Fenster soll es erfahren.
        return Err(if is_now(turn) { Fail::Answer } else { Fail::Stopped });
    }
    cell::open(path, side).map(|opened| opened.picture).map_err(|_| Fail::Answer)
}
/// Liegt eine Datei nur in der Cloud, bleibt sie dort. Dann ist das Bild eben zweimal zu sehen.
unsafe fn sum_of(path: &[u16], turn: u32) -> Option<[u8; 20]> {
    let file = open_quiet(path);
    if file == NO_HANDLE {
        return None;
    }
    let (mut sum, mut block, mut count) = (Sha1::default(), alloc::vec![0u8; 1 << 18], 0);
    let good = loop {
        if !is_now(turn) || ReadFile(file, block.as_mut_ptr(), block.len() as u32, &mut count, 0) == 0 {
            break false;
        }
        if count == 0 {
            break true;
        }
        sum.add(&block[..count as usize]);
    };
    CloseHandle(file);
    good.then(|| sum.finish())
}

impl App {
    fn tell(window: u64, turn: u32, told: Told) {
        unsafe { send(window, TOLD, (turn, told)) };
    }
    /// Liest am Anfang, was beim letzten Mal bekannt war. Es ist sofort zu sehen, auch ohne Server.
    pub unsafe fn recall(&mut self, window: u64) {
        let store = self.store.folder.clone();
        if !exists(&login(&store)) {
            // Reste, falls das Trennen nicht zu Ende kam
            if exists(&folder(&store)) {
                clear(&store);
                prune(&store, 0);
            }
            return;
        }
        if let Some(remote) = load(&index(&store), 1 << 28).and_then(|data| Remote::read(&data)) {
            self.state.remote = remote;
            self.state.remote_changed();
        }
        prepare(&store);
        // Angefangenes von einem Absturz
        let parts = files(&folder(&store)).into_iter().filter(|file| file.0.ends_with(&units(".teil")));
        parts.for_each(|file| _ = DeleteFileW(ended(&file.0).as_ptr()));
        (self.state.link, self.immich.opening) = (Link::Busy, true);
        let turn = TURN.load(SeqCst);
        spawn(move || unsafe {
            let found = secret::find(&login(&store)).map(|(address, key)| (address.clone(), Line::new(address, Some(key))));
            Self::tell(window, turn, Told::Opened(found));
        });
    }
    pub unsafe fn connect(&mut self, window: u64, plain: bool) {
        self.immich.attempt += 1;
        let (attempt, turn) = (self.immich.attempt, TURN.load(SeqCst));
        let (address, key) = match self.state.entered(plain) {
            Ok(both) => both,
            Err(fail) => return self.state.refused(fail),
        };
        off(window, turn, Told::Refused(attempt, Fail::Away), move || {
            let told = match net::connect(&address, &key) {
                Ok(line) => {
                    let can_look = net::can_look(&line);
                    Told::Linked(attempt, address, key, Arc::new(line), can_look)
                }
                Err(fail) => Told::Refused(attempt, fail),
            };
            Self::tell(window, turn, told);
        });
    }
    /// Vergisst die Verbindung und alles, was von dort kam. Der Server erfährt davon nichts.
    pub unsafe fn disconnect(&mut self, window: u64) {
        TURN.fetch_add(1, SeqCst);
        if let Some(line) = &self.immich.line {
            line.stop();
        }
        work::connect(None, true);
        KillTimer(window, SYNC);
        KillTimer(window, LOOK);
        let store = self.store.folder.clone();
        let lock = FILES.lock();
        // Zuerst der Schlüssel. Ohne ihn räumt auch der nächste Start den Rest weg.
        let gone = [login(&store), index(&store)].iter().all(|path| DeleteFileW(ended(path).as_ptr()) != 0 || !exists(path));
        clear(&store);
        drop(lock);
        spawn(move || unsafe { prune(&store, 0) });
        self.immich = Session { attempt: self.immich.attempt, ..Session::default() };
        self.failed.retain(|&id| id < FAR);
        self.state.notice = if gone { "Immich ist getrennt" } else { "Der Schlüssel ließ sich hier nicht löschen. Lösche ihn in Immich unter „API-Schlüssel“." }.into();
    }
    pub unsafe fn sync(&mut self, window: u64) {
        let Some(line) = self.immich.line.clone() else {
            if !self.immich.opening && self.state.link != Link::None {
                self.state.link = Link::Bad(Fail::Key);
            }
            return;
        };
        if core::mem::replace(&mut self.immich.syncing, true) {
            return;
        }
        KillTimer(window, SYNC);
        let (turn, known, now) = (TURN.load(SeqCst), self.state.remote.known(), work::now());
        off(window, turn, Told::Synced(Err(Fail::Away)), move || {
            let done = sync(&mut &*line, known, now, &mut |news| Self::tell(window, turn, Told::News(news)));
            if done.is_ok() {
                Self::tell(window, turn, Told::CanLook(net::can_look(&line)));
            }
            Self::tell(window, turn, Told::Synced(done));
        });
    }
    /// Das Fenster ist wieder vorn.
    pub unsafe fn sync_again(&mut self, window: u64) {
        if self.immich.line.is_some() && GetTickCount64() - self.immich.synced > u64::from(SHORT_PAUSE) {
            self.sync(window);
        }
    }
    pub unsafe fn timer(&mut self, window: u64, id: u64) -> bool {
        match id {
            SYNC => self.sync(window),
            LOOK => {
                KillTimer(window, LOOK);
                let (Some(line), text, turn) = (self.immich.line.clone(), self.immich.look.clone(), TURN.load(SeqCst)) else { return true };
                off(window, turn, Told::Found(text.clone(), Err(Fail::Away)), move || {
                    let found = (&*line).ask(&Way::Look(text.clone())).and_then(|data| hits(&data).ok_or(Fail::Answer));
                    Self::tell(window, turn, Told::Found(text, found));
                });
            }
            _ => return false,
        }
        true
    }
    pub unsafe fn look_later(&mut self, window: u64, text: String) {
        self.immich.look = text;
        SetTimer(window, LOOK, 600, 0);
    }
    /// Holt alle Bilder einer Person.
    pub unsafe fn person(&mut self, window: u64, id: u32) {
        let (Some(line), Some(group), turn) = (self.immich.line.clone(), self.state.remote.group(id), TURN.load(SeqCst)) else { return };
        let (key, stamp) = (group.key, group.stamp);
        off(window, turn, Told::Person(Err(Fail::Away)), move || {
            let mut members = Vec::new();
            let done = pages(&mut &*line, &Which::Person(key), &mut |page| {
                members.extend(page.iter().map(|entry| entry.key));
                Self::tell(window, turn, Told::News(News::Pictures(page, false)));
            });
            if done.is_ok() {
                Self::tell(window, turn, Told::News(News::Members(key, stamp, members)));
            }
            Self::tell(window, turn, Told::Person(done));
        });
    }
    /// Ein großes Bild von Immich. Wer schnell weiterblättert, lädt nicht jedes davon.
    pub unsafe fn ask_far(&mut self, window: u64, id: u32, full: bool) {
        let Some(far) = self.state.remote.get(id) else { return };
        let (key, photo, has_original) = (far.key, far.photo.clone(), self.state.has_original(id));
        let (line, store, side, turn) = (self.immich.line.clone(), self.store.folder.clone(), self.state.stage_side(), TURN.load(SeqCst));
        let newest = &NEWEST[usize::from(full)];
        let own = newest.fetch_add(1, SeqCst) + 1;
        let real = (photo.width, photo.height);
        let started = try_spawn(move || unsafe {
            let is_newest = || newest.load(SeqCst) == own;
            let name = |end: char| picture_name(&store, &format!("{id:08x}-{:016x}.{end}", photo.changed));
            let line = line.as_deref();
            let counted = Cell::new(false);
            let wait = || {
                Sleep(80);
                while is_newest() && LARGE.load(SeqCst) >= MOST_LARGE {
                    Sleep(50);
                }
                if is_newest() {
                    LARGE.fetch_add(1, SeqCst);
                    counted.set(true);
                }
                counted.get()
            };
            let original = |side, go_on: &dyn Fn() -> bool| open_kept(line, turn, &name('o'), &Way::Original(key), side, go_on);
            let result = if full {
                original(0, &wait)
            } else {
                match open_kept(line, turn, &name('g'), &Way::Large(key), side, wait) {
                    // Die Vorschau gibt es noch nicht.
                    Err(Fail::Missing) if has_original => original(side, &is_newest),
                    other => other,
                }
            };
            if counted.get() {
                LARGE.fetch_sub(1, SeqCst);
            }
            if matches!(result, Err(Fail::Stopped)) {
                return;
            }
            send(window, work::LARGE, Large { id, full, picture: result.ok(), real });
            if full {
                prune(&store, MOST_KEPT);
            }
        });
        if started.is_err() {
            send(window, work::LARGE, Large { id, full, picture: None, real });
        }
    }
    /// Gesichter für die Seite „Personen“, soweit sie zu sehen sind
    pub unsafe fn ask_faces(&mut self, window: u64) {
        if self.immich.facing {
            return;
        }
        let ids: Vec<_> = people::wanted(&self.state).into_iter().filter(|id| !self.immich.faces.contains(id)).take(FACES)
            .filter_map(|id| Some((id, self.state.remote.group(id)?.key))).collect();
        if ids.is_empty() {
            return;
        }
        self.immich.facing = true;
        self.immich.faces.extend(ids.iter().map(|one| one.0));
        let (line, store, turn) = (self.immich.line.clone(), self.store.folder.clone(), TURN.load(SeqCst));
        off(window, turn, Told::Faced, move || unsafe {
            for (id, key) in ids {
                // shortcut: Ein neues Gesicht in Immich erscheint erst, wenn das alte hier verdrängt ist. Stört das, den Stand der Person in den Namen nehmen.
                let face = open_kept(line.as_deref(), turn, &picture_name(&store, &format!("{id:08x}.p")), &Way::Face(key), 256, || true);
                Self::tell(window, turn, Told::Face(id, face.ok()));
            }
            Self::tell(window, turn, Told::Faced);
        });
    }
    /// Rechnet die Prüfsummen der Dateien aus, die dasselbe sein können wie ein Bild bei Immich.
    pub unsafe fn hash(&mut self, window: u64) {
        if self.immich.hashing == [true; 2] || self.state.link == Link::None {
            return;
        }
        let (far, near) = self.state.remote.unknown(&self.state.library).into_iter().partition(|one| work::is_far(&one.1));
        self.hash_group(window, near, false);
        self.hash_group(window, far, true);
    }
    unsafe fn hash_group(&mut self, window: u64, open: Vec<(u32, Path, u64)>, far: bool) {
        if open.is_empty() || core::mem::replace(&mut self.immich.hashing[usize::from(far)], true) {
            return;
        }
        let turn = TURN.load(SeqCst);
        spawn(move || unsafe {
            idle_thread();
            let (mut sums, mut last) = (Vec::new(), GetTickCount64());
            for (id, path, changed) in open {
                if !is_now(turn) {
                    return;
                }
                sums.extend(sum_of(&path, turn).map(|sum| (id, changed, sum)));
                if GetTickCount64() - last > 2000 {
                    last = GetTickCount64();
                    Self::tell(window, turn, Told::Sums(core::mem::take(&mut sums), None));
                }
            }
            Self::tell(window, turn, Told::Sums(sums, Some(far)));
        });
    }
    unsafe fn keep_index(&self) {
        let (data, path, turn) = (self.state.remote.write(), index(&self.store.folder), TURN.load(SeqCst));
        let own = INDEX.fetch_add(1, SeqCst) + 1;
        spawn(move || unsafe {
            if load(&path, 1 << 28).as_ref() != Some(&data) {
                put_with(|| is_now(turn) && INDEX.load(SeqCst) == own, &path, |part| save(part, &data, false));
            }
        });
    }
    pub unsafe fn told(&mut self, window: u64, turn: u32, told: Told) {
        if !is_now(turn) {
            return;
        }
        match told {
            Told::Linked(attempt, _, _, line, _) if attempt != self.immich.attempt || !self.state.connecting => line.stop(),
            Told::Linked(_, address, key, line, can_look) => self.linked(window, address, key, line, can_look),
            Told::Refused(attempt, fail) if attempt == self.immich.attempt => self.state.refused(fail),
            Told::Refused(..) => {}
            Told::Opened(found) => {
                self.immich.opening = false;
                match found {
                    Some((address, line)) => {
                        self.state.server = address.server();
                        if !self.state.is_login() {
                            self.state.address = Field::wide(&address.to_string(), 300, false);
                        }
                        match line {
                            Ok(line) => {
                                let line = Arc::new(line);
                                self.immich.line = Some(line.clone());
                                work::connect(Some((line, turn)), false);
                                self.sync(window);
                            }
                            Err(fail) => self.state.link = Link::Bad(fail),
                        }
                    }
                    None => self.state.link = Link::Bad(Fail::Key),
                }
            }
            Told::CanLook(can_look) => self.state.can_look = can_look,
            Told::News(news) => {
                let some = matches!(news, News::Pictures(..) | News::Members(..));
                self.state.remote.apply(news);
                // Beim ersten Mal kommen viele Seiten schnell nacheinander.
                if !some || GetTickCount64() - self.immich.sorted > 500 {
                    self.state.remote_changed();
                    self.immich.sorted = GetTickCount64();
                }
            }
            Told::Synced(done) => {
                (self.immich.syncing, self.immich.synced) = (false, GetTickCount64());
                self.state.remote_changed();
                self.keep_index();
                SetTimer(window, SYNC, if done == Err(Fail::Away) { SHORT_PAUSE } else { PAUSE }, 0);
                let line = self.immich.line.clone().filter(|_| done.is_ok()).map(|line| (line, turn));
                // Solange der Server nicht antwortet, wartet auch kein Vorschaubild auf ihn.
                work::connect(line, false);
                match done {
                    Ok(()) => {
                        self.state.link = Link::Good(work::now());
                        self.failed.retain(|&id| id < FAR);
                        self.immich.faces.clear();
                        self.hash(window);
                        let store = self.store.folder.clone();
                        spawn(move || unsafe {
                            idle_thread();
                            prune(&store, MOST_KEPT);
                        });
                    }
                    Err(fail) => self.state.link = Link::Bad(fail),
                }
            }
            Told::Found(text, Ok(keys)) => self.state.looked(&text, &keys),
            Told::Found(text, Err(fail)) => {
                if self.state.search.text() == text {
                    self.state.notice = format!("Immich konnte nicht nach dem Inhalt suchen. {}", fail.text());
                }
            }
            Told::Person(done) => {
                self.state.remote_changed();
                if let Err(fail) = done {
                    self.state.notice = format!("Es fehlen vielleicht Bilder dieser Person. {}", fail.text());
                }
            }
            Told::Face(id, face) => {
                if let Some(face) = face {
                    self.state.faces.insert(id, face);
                }
            }
            Told::Faced => self.immich.facing = false,
            Told::Sums(sums, last) => {
                self.state.remote.sums.extend(sums.into_iter().map(|(id, changed, sum)| (id, (changed, sum))));
                self.state.remote_changed();
                if let Some(far) = last {
                    self.immich.hashing[usize::from(far)] = false;
                    self.keep_index();
                }
            }
            Told::Unkept => self.state.notice = "Die Zugangsdaten ließen sich nicht speichern. Beim nächsten Start fragt Fotos noch einmal danach.".into(),
        }
    }
    unsafe fn linked(&mut self, window: u64, address: Address, key: Secret, line: Arc<Line>, can_look: bool) {
        let turn = TURN.fetch_add(1, SeqCst) + 1;
        if let Some(old) = &self.immich.line {
            old.stop();
        }
        if !self.state.server.is_empty() && self.state.server != address.server() {
            // Ein anderer Server. Was vom alten bekannt war, gilt dort nicht.
            let (remote, sums) = (self.state.remote.emptied(), core::mem::take(&mut self.state.remote.sums));
            self.state.remote = remote;
            self.state.remote.sums = sums;
            self.state.faces.clear();
            self.state.thumbs.retain(|&id, _| id < FAR);
        }
        self.immich = Session { line: Some(line.clone()), attempt: self.immich.attempt, ..Session::default() };
        self.failed.retain(|&id| id < FAR);
        work::connect(Some((line, turn)), true);
        self.state.connected(&address, can_look);
        self.state.remote_changed();
        prepare(&self.store.folder);
        let path = login(&self.store.folder);
        spawn(move || unsafe {
            if !put_with(|| is_now(turn), &path, |part| secret::keep(part, &address, &key)) {
                Self::tell(window, turn, Told::Unkept);
            }
        });
    }
}
