// SPDX-License-Identifier: GPL-3.0-or-later
//! Alles, was dauern kann, läuft in eigenen Threads und meldet sich mit einer Nachricht beim Fenster: Ordner durchsehen, Aufnahmedaten lesen,
//! Vorschaubilder, Importieren, Kopien.
use crate::cell::{self, read_all, write_all, Error, Reader};
use alloc::{boxed::Box, collections::{BTreeMap, BTreeSet}, format, string::String, vec::Vec};
use client::{kernel32::*, last_error, Found, NO_HANDLE};
use core::sync::atomic::{AtomicU32, Ordering::SeqCst};
use grafik::png::Picture;
use mediathek::{head::{self, Head, Kind}, state::amount, store, time, Library, Look, Moment, Path, Photo, Recipe, Seen};
use ordner::names::{folded, free, join, name, units};
use papierkorb::{ended, size_of};

/// Die Ordner sind durchgesehen (`Scan`).
pub const SCANNED: u32 = 0x8001;
/// Aufnahmedaten (`Vec<(u32, u64, Option<Head>)>`)
pub const HEADS: u32 = 0x8002;
/// Ein Vorschaubild (`Small`)
pub const SMALL: u32 = 0x8003;
/// Das geöffnete Foto (`Large`)
pub const LARGE: u32 = 0x8004;
/// Fertig, dazu ein Satz (`String`)
pub const DONE: u32 = 0x8005;

const LINK: u32 = 0x400;
/// Versteckt oder vom System
const QUIET: u32 = 6;
/// Vorschaubilder auf Vorrat passen in dieses Quadrat.
const SMALL_SIDE: u32 = 512;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateThread(security: u64, stack: u64, entry: usize, argument: u64, flags: u32, id: u64) -> u64;
    fn GetCurrentThread() -> u64;
    fn SetThreadPriority(thread: u64, priority: i32) -> i32;
    fn FileTimeToSystemTime(time: *const u64, parts: *mut [u16; 8]) -> i32;
    fn SystemTimeToTzSpecificLocalTime(zone: u64, from: *const [u16; 8], to: *mut [u16; 8]) -> i32;
    fn GetLocalTime(parts: *mut [u16; 8]);
    fn FlushFileBuffers(file: u64) -> i32;
}
/// Wie viele sichtbare Vorschaubilder gerade entstehen. Der Vorrat wartet solange.
static BUSY: AtomicU32 = AtomicU32::new(0);
/// Steigt mit jedem Durchsehen. Ein älterer Vorrat hört dann auf.
static TURN: AtomicU32 = AtomicU32::new(0);

pub fn spawn(work: impl FnOnce() + 'static) {
    // Ohne Thread dann eben hier, das Fenster steht solange.
    if let Err(work) = try_spawn(work) {
        work();
    }
}
/// Gibt die Arbeit zurück, wenn es keinen Thread mehr gibt.
pub fn try_spawn(work: impl FnOnce() + 'static) -> Result<(), Box<dyn FnOnce()>> {
    #[bridge::callback]
    unsafe extern "system" fn entry(argument: u64) -> u32 {
        Box::from_raw(argument as *mut Box<dyn FnOnce()>)();
        0
    }
    unsafe {
        let work: Box<Box<dyn FnOnce()>> = Box::new(Box::new(work));
        let work = Box::into_raw(work);
        let thread = CreateThread(0, 0, entry as *const () as usize, work as u64, 0, 0);
        if thread == 0 {
            return Err(*Box::from_raw(work));
        }
        CloseHandle(thread);
        Ok(())
    }
}
/// Gibt dem Fenster ein Ergebnis. Ist es schon zu, verschwindet es.
pub unsafe fn send<T>(window: u64, message: u32, value: T) {
    let value = Box::into_raw(Box::new(value));
    if gui::PostMessageW(window, message, 0, value as i64) == 0 {
        drop(Box::from_raw(value));
    }
}
fn from_parts(parts: [u16; 8]) -> Moment {
    let [year, month, _, day, hour, minute, second, _] = parts;
    time::moment([year, month, day, hour, minute, second]).unwrap_or(0)
}
pub fn now() -> Moment {
    let mut parts = [0; 8];
    unsafe { GetLocalTime(&mut parts) };
    from_parts(parts)
}
/// Eine Zeit aus dem Dateisystem in Ortszeit, mit der Sommerzeit, die damals galt
fn local(time: u64) -> Moment {
    let (mut parts, mut own) = ([0; 8], [0; 8]);
    unsafe {
        if FileTimeToSystemTime(&time, &mut parts) == 0 || SystemTimeToTzSpecificLocalTime(0, &parts, &mut own) == 0 {
            return from_parts(parts);
        }
    }
    from_parts(own)
}
pub unsafe fn exists(path: &[u16]) -> bool {
    GetFileAttributesW(ended(path).as_ptr()) != u32::MAX
}
/// Ist das Laufwerk da, auf dem das liegt?
pub unsafe fn has_drive(path: &[u16]) -> bool {
    path.get(..3).is_some_and(|root| exists(root))
}
/// Was unter einem Ordner liegt. `whole` wird falsch, sobald sich etwas nicht lesen lässt.
struct Walk {
    seen: Vec<Seen>,
    others: usize,
    whole: bool,
}
unsafe fn walk(folder: &[u16], deep: bool) -> Walk {
    let (mut walk, mut folders) = (Walk { seen: Vec::new(), others: 0, whole: true }, Vec::from([folder.to_vec()]));
    while let Some(folder) = folders.pop() {
        let mut found = Found::EMPTY;
        let search = FindFirstFileW(ended(&join(&folder, &[42])).as_ptr(), &mut found);
        let mut more = search != NO_HANDLE;
        while more {
            let own = found.name();
            if found.attributes & QUIET != 0 || matches!(own, [46] | [46, 46]) {
            } else if found.is_folder() {
                if deep && found.attributes & LINK == 0 {
                    folders.push(join(&folder, own));
                }
            } else {
                match head::kind(own) {
                    Some(Kind::Shown) => walk.seen.push(Seen { path: join(&folder, own), size: size_of(&found), changed: found.written(), local: local(found.written()) }),
                    Some(Kind::Known) => walk.others += 1,
                    None => {}
                }
            }
            more = FindNextFileW(search, &mut found) != 0;
        }
        // ERROR_FILE_NOT_FOUND und ERROR_NO_MORE_FILES heißen nur, dass nichts mehr kommt.
        walk.whole &= matches!(last_error(), 2 | 18);
        if search != NO_HANDLE {
            FindClose(search);
        }
    }
    walk
}
/// Alles neben dieser Datei
pub unsafe fn around(path: &[u16]) -> Vec<Seen> {
    ordner::names::parent(path).map_or(Vec::new(), |folder| walk(&folder, false).seen)
}
pub struct Scan {
    pub folders: Vec<Look>,
    /// Liegen nicht mehr im Papierkorb
    pub left: Vec<u32>,
    pub others: usize,
}
pub fn scan(window: u64, library: &Library) {
    let folders = library.folders.clone();
    let bin: Vec<(u32, Path)> = library.photos.iter().filter(|photo| photo.file() != &photo.path).map(|photo| (photo.id, photo.file().clone())).collect();
    spawn(move || unsafe {
        let mut others = 0;
        let folders = folders.into_iter().map(|folder| {
            let here = exists(&folder);
            let walk = walk(&folder, true);
            others += walk.others;
            Look { folder, seen: walk.seen, complete: walk.whole && here, here }
        }).collect();
        // Fehlt das ganze Laufwerk, sagt das nichts über den Papierkorb darauf.
        let left = bin.into_iter().filter(|(_, path)| !exists(path) && has_drive(path)).map(|one| one.0).collect();
        send(window, SCANNED, Scan { folders, left, others });
    });
}
/// Nur die Bytes. Was sie bedeuten, liest `cell::Reader`.
pub unsafe fn read_head(path: &[u16]) -> Option<Vec<u8>> {
    let file = CreateFileW(ended(path).as_ptr(), 0x8000_0000, 7, 0, 3, 0, 0);
    if file == NO_HANDLE {
        return None;
    }
    let mut size = 0;
    GetFileSizeEx(file, &mut size);
    let mut data = alloc::vec![0u8; size.min(head::MOST as u64) as usize];
    let mut good = read_all(file, &mut data);
    if good && size > head::MOST as u64 && size <= head::MOST_WHOLE as u64 && head::needs_whole(&data) {
        good = data.try_reserve_exact(size as usize - head::MOST).is_ok();
        if good {
            data.resize(size as usize, 0);
            good = read_all(file, &mut data[head::MOST..]);
        }
    }
    CloseHandle(file);
    good.then_some(data)
}
pub type Heads = Vec<(u32, u64, Option<Head>)>;
/// Liest die Aufnahmedaten aller neuen Fotos und legt danach fehlende Vorschaubilder an.
pub fn fill(window: u64, photos: Vec<Photo>, store: Path) {
    let turn = TURN.fetch_add(1, SeqCst) + 1;
    spawn(move || unsafe {
        // THREAD_PRIORITY_BELOW_NORMAL: Das Fenster geht vor.
        SetThreadPriority(GetCurrentThread(), -1);
        let new: Vec<&Photo> = photos.iter().filter(|photo| !photo.known).collect();
        let mut reader = Reader::default();
        for (at, part) in new.chunks(50).enumerate() {
            let (mut heads, mut good) = (Heads::new(), true);
            for photo in part {
                // Was sich gerade nicht öffnen lässt, kommt beim nächsten Durchsehen wieder dran.
                let Some(data) = read_head(&photo.path) else { continue };
                let Ok(head) = reader.read(&data) else {
                    good = false;
                    break;
                };
                heads.push((photo.id, photo.changed, head));
            }
            if TURN.load(SeqCst) != turn {
                return;
            }
            send(window, HEADS, (heads, good && 50 * (at + 1) < new.len()));
            // Ohne abgeschotteten Prozess liest auch niemand die übrigen.
            if !good {
                break;
            }
        }
        drop(reader);
        for photo in photos.iter().filter(|photo| !photo.broken) {
            while BUSY.load(SeqCst) > 0 {
                Sleep(50);
            }
            if TURN.load(SeqCst) != turn {
                return;
            }
            if !has_small(&store, photo) {
                let result = make(&store, photo);
                let (real, broken) = (result.as_ref().ok().map(|one| one.1), matches!(result, Err(Error::Broken)));
                send(window, SMALL, Small { id: photo.id, changed: photo.changed, recipe: photo.recipe, picture: None, real, broken, seen: false });
            }
        }
    });
}

/// Kopf einer Datei im Vorrat: Zeit der Bilddatei, wahre Maße, Länge des JPEG dahinter
const SMALL_HEAD: usize = 20;
fn small_name(store: &[u16], id: u32) -> Path {
    join(&join(store, &units("Vorschau")), &units(&format!("{id:08x}.bild")))
}
pub unsafe fn load(path: &[u16], most: u64) -> Option<Vec<u8>> {
    let file = CreateFileW(ended(path).as_ptr(), 0x8000_0000, 7, 0, 3, 0, 0);
    if file == NO_HANDLE {
        return None;
    }
    let mut size = 0;
    let data = (GetFileSizeEx(file, &mut size) != 0 && size <= most).then(|| {
        let mut data = alloc::vec![0u8; size as usize];
        read_all(file, &mut data).then_some(data)
    }).flatten();
    CloseHandle(file);
    data
}
/// Schreibt eine Datei ganz und wartet, bis sie wirklich auf dem Datenträger ist. `new` = es darf sie noch nicht geben.
pub unsafe fn save(path: &[u16], data: &[u8], new: bool) -> bool {
    let file = CreateFileW(ended(path).as_ptr(), 0x4000_0000, 0, 0, if new { 1 } else { 2 }, 0x80, 0);
    if file == NO_HANDLE {
        return false;
    }
    let good = write_all(file, data) && FlushFileBuffers(file) != 0;
    CloseHandle(file);
    if !good && new {
        DeleteFileW(ended(path).as_ptr());
    }
    good
}
unsafe fn has_small(store: &[u16], photo: &Photo) -> bool {
    let file = CreateFileW(ended(&small_name(store, photo.id)).as_ptr(), 0x8000_0000, 7, 0, 3, 0, 0);
    if file == NO_HANDLE {
        return false;
    }
    let (mut head, mut size) = ([0u8; SMALL_HEAD], 0);
    let good = read_all(file, &mut head) && GetFileSizeEx(file, &mut size) != 0;
    CloseHandle(file);
    good && check_small(&head, photo.changed, size).is_some()
}
fn check_small(head: &[u8], changed: u64, size: u64) -> Option<(u32, u32)> {
    let long = |at: usize| u32::from_le_bytes(head[at..at + 4].try_into().unwrap());
    (head[..8] == changed.to_le_bytes() && u64::from(long(16)) + SMALL_HEAD as u64 == size).then(|| (long(8), long(12)))
}
type Kept = (Picture, (u32, u32));
/// Holt das Vorschaubild aus dem Vorrat. Darin liegt nur, was dieses Programm selbst geschrieben hat.
unsafe fn small(store: &[u16], photo: &Photo) -> Result<Kept, Error> {
    let known = load(&small_name(store, photo.id), 4 << 20).filter(|data| data.len() > SMALL_HEAD).and_then(|data| {
        let real = check_small(&data[..SMALL_HEAD], photo.changed, data.len() as u64)?;
        Some((grafik::jpeg::read_up_to(&data[SMALL_HEAD..], SMALL_SIDE)?, real))
    });
    match known {
        Some(known) => Ok(known),
        None => make(store, photo),
    }
}
unsafe fn make(store: &[u16], photo: &Photo) -> Result<Kept, Error> {
    let opened = cell::open(photo.file(), SMALL_SIDE)?;
    let picture = opened.picture;
    if let Some(data) = mediathek::write::jpeg(&picture.pixels, picture.width, picture.height, 85) {
        let mut all = photo.changed.to_le_bytes().to_vec();
        all.extend([opened.real.0, opened.real.1, data.len() as u32].into_iter().flat_map(u32::to_le_bytes));
        all.extend(data);
        save(&small_name(store, photo.id), &all, false);
    }
    Ok((picture, opened.real))
}
pub unsafe fn forget_small(store: &[u16], id: u32) {
    DeleteFileW(ended(&small_name(store, id)).as_ptr());
}
pub struct Small {
    pub id: u32,
    pub changed: u64,
    pub recipe: Recipe,
    pub picture: Option<Picture>,
    pub real: Option<(u32, u32)>,
    pub broken: bool,
    /// Es war im Fenster zu sehen, nicht nur für den Vorrat.
    pub seen: bool,
}
/// Ein Bild für die Zeitleiste in genau dieser Größe
pub fn ask_small(window: u64, photo: Photo, width: i32, height: i32, store: Path) {
    BUSY.fetch_add(1, SeqCst);
    spawn(move || unsafe {
        let result = small(&store, &photo);
        let broken = matches!(result, Err(Error::Broken));
        let (picture, real) = match result {
            Ok((picture, real)) => {
                let ready = if photo.recipe.is_plain() { picture } else { photo.recipe.apply(&picture, true) };
                (Some(Picture { width, height, pixels: grafik::cover(&ready, width, height) }), Some(real))
            }
            Err(_) => (None, None),
        };
        BUSY.fetch_sub(1, SeqCst);
        send(window, SMALL, Small { id: photo.id, changed: photo.changed, recipe: photo.recipe, picture, real, broken, seen: true });
    });
}
pub struct Large {
    pub id: u32,
    pub full: bool,
    pub picture: Option<Picture>,
    pub real: (u32, u32),
}
pub fn ask_large(window: u64, photo: &Photo, side: u32, full: bool) {
    let (id, path) = (photo.id, photo.file().clone());
    spawn(move || unsafe {
        let large = match cell::open(&path, if full { 0 } else { side }) {
            Ok(opened) => Large { id, full, picture: Some(opened.picture), real: opened.real },
            Err(_) => Large { id, full, picture: None, real: (0, 0) },
        };
        send(window, LARGE, large);
    });
}
/// Schreibt die bearbeitete Fassung in voller Größe als neue Datei.
pub fn save_copy(window: u64, photo: &Photo, target: Path) {
    let photo = photo.clone();
    spawn(move || unsafe {
        let ready = cell::open(photo.file(), 0).ok().map(|opened| photo.recipe.apply(&opened.picture, true));
        let data = ready.and_then(|ready| mediathek::write::jpeg(&ready.pixels, ready.width, ready.height, 92));
        let good = data.is_some_and(|data| save(&target, &mediathek::write::with_time(data, photo.taken), true));
        let own = ordner::names::text(name(&target));
        send(window, DONE, if good { format!("Gespeichert als „{own}“") } else { String::from("Die Kopie ließ sich nicht speichern") });
    });
}
/// Haben beide Dateien denselben Inhalt?
unsafe fn same_file(a: &[u16], b: &[u16]) -> bool {
    let open = |path: &[u16]| CreateFileW(ended(path).as_ptr(), 0x8000_0000, 7, 0, 3, 0, 0);
    let (first, second) = (open(a), open(b));
    let (mut one, mut two) = (alloc::vec![0u8; 1 << 16], alloc::vec![0u8; 1 << 16]);
    let mut same = first != NO_HANDLE && second != NO_HANDLE;
    while same {
        let mut size = (0, 0);
        same = ReadFile(first, one.as_mut_ptr(), 1 << 16, &mut size.0, 0) != 0 && ReadFile(second, two.as_mut_ptr(), 1 << 16, &mut size.1, 0) != 0
            && size.0 == size.1 && one[..size.0 as usize] == two[..size.1 as usize];
        if size.0 == 0 {
            break;
        }
    }
    [first, second].into_iter().filter(|&file| file != NO_HANDLE).for_each(|file| {
        CloseHandle(file);
    });
    same
}
/// Kopiert alle Bilder aus `from` in die Mediathek, nach Monaten geordnet. Was es dort schon gibt, bleibt aus.
pub fn import(window: u64, from: Path, library: &Library) {
    let target = library.folders[0].clone();
    let mut known: BTreeMap<u64, Vec<Path>> = BTreeMap::new();
    library.photos.iter().filter(|photo| photo.place == mediathek::Where::Here).for_each(|photo| known.entry(photo.size).or_default().push(photo.path.clone()));
    spawn(move || unsafe {
        let found = walk(&from, true);
        let (mut new, mut old, mut bad, mut folders, mut reader) = (0, 0, 0, BTreeSet::new(), Reader::default());
        for seen in &found.seen {
            if known.get(&seen.size).is_some_and(|all| all.iter().any(|path| same_file(path, &seen.path))) {
                old += 1;
                continue;
            }
            let taken = read_head(&seen.path).and_then(|data| reader.read(&data).ok()?).and_then(|head| head.taken).unwrap_or(seen.local);
            let folder = join(&target, &units(&time::folder(taken)));
            if folders.insert(folded(&folder)) {
                CreateDirectoryW(ended(&folder).as_ptr(), 0);
            }
            match copy(&seen.path, &folder) {
                Some(path) => {
                    known.entry(seen.size).or_default().push(path);
                    new += 1;
                }
                None => bad += 1,
            }
        }
        let mut text = if new == 0 && bad == 0 && old == 0 { String::from("Dort liegen keine Bilder") } else { format!("{} importiert", amount(new)) };
        if old > 0 {
            text += &format!(", {} schon da", ordner::names::number(old as u64));
        }
        if bad > 0 || !found.whole {
            text += &format!(", {} nicht lesbar", if bad > 0 { ordner::names::number(bad as u64) } else { "manches".into() });
        }
        send(window, DONE, text);
    });
}
/// Kopiert erst unter einem vorläufigen Namen. Zieht jemand den Stick mittendrin ab, bleibt kein halbes Bild zurück.
unsafe fn copy(from: &[u16], folder: &[u16]) -> Option<Path> {
    let part = join(folder, &units("import.teil"));
    if CopyFileW(ended(from).as_ptr(), ended(&part).as_ptr(), 0) == 0 {
        DeleteFileW(ended(&part).as_ptr());
        return None;
    }
    let mut own = name(from).to_vec();
    loop {
        let path = join(folder, &own);
        // Ohne MOVEFILE_REPLACE_EXISTING überschreibt das nie etwas.
        if MoveFileExW(ended(&part).as_ptr(), ended(&path).as_ptr(), 0) != 0 {
            return Some(path);
        }
        if !matches!(last_error(), 80 | 183) {
            DeleteFileW(ended(&part).as_ptr());
            return None;
        }
        own = free(name(from), false, false, |name| exists(&join(folder, name)))?;
    }
}

/// Die beiden Dateien mit dem Verzeichnis
pub struct Store {
    pub folder: Path,
    next: usize,
    turn: u64,
}
fn file_name(folder: &[u16], number: usize) -> Path {
    join(folder, &units(&format!("Mediathek {}.nyu", number + 1)))
}
pub enum Opening {
    Good(Library),
    New,
    /// Beide Dateien waren unlesbar und liegen jetzt daneben.
    Broken,
    /// Von einer neueren Fassung
    Newer,
}
impl Store {
    /// Öffnet das Verzeichnis in diesem Ordner.
    pub unsafe fn open(folder: Path) -> (Self, Opening) {
        for end in (3..folder.len()).filter(|&at| folder[at] == 92).chain([folder.len()]) {
            CreateDirectoryW(ended(&folder[..end]).as_ptr(), 0);
        }
        CreateDirectoryW(ended(&join(&folder, &units("Vorschau"))).as_ptr(), 0);
        let files = [0, 1].map(|number| {
            let path = file_name(&folder, number);
            // Gibt es die Datei, lässt sie sich aber nicht lesen, darf sie auch niemand überschreiben.
            exists(&path).then(|| load(&path, 1 << 30).map_or(store::Found::Broken, |data| store::read(&data)))
        });
        match store::choose(files) {
            Ok((library, next, turn)) => (Store { folder, next, turn }, library.map_or(Opening::New, Opening::Good)),
            Err(store::Found::Newer) => (Store { folder, next: 0, turn: 0 }, Opening::Newer),
            Err(_) => {
                for number in [0, 1] {
                    let path = file_name(&folder, number);
                    let aside = [&path[..], &units(&format!(" {}.kaputt", now()))].concat();
                    MoveFileExW(ended(&path).as_ptr(), ended(&aside).as_ptr(), 0);
                }
                (Store { folder, next: 0, turn: 1 }, Opening::Broken)
            }
        }
    }
    pub unsafe fn save(&mut self, library: &Library) -> bool {
        let good = save(&file_name(&self.folder, self.next), &store::write(library, self.turn), false);
        if good {
            (self.next, self.turn) = (1 - self.next, self.turn + 1);
        }
        good
    }
}
