// SPDX-License-Identifier: GPL-3.0-or-later
//! Alles, was dauern kann, läuft in eigenen Threads und meldet sich mit einer Nachricht beim Fenster: Ordner durchsehen, Aufnahmedaten lesen,
//! Vorschaubilder, Importieren, Kopien.
use crate::{cell::{self, read_all, write_all, Error, Reader}, net::Line, remote};
use alloc::{boxed::Box, collections::{BTreeMap, BTreeSet}, format, string::String, sync::Arc, vec::Vec};
use client::{kernel32::*, last_error, Found, Mutex, NO_HANDLE};
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering::SeqCst};
use grafik::png::Picture;
use mediathek::{head::{self, Head, Kind}, immich, remote::FAR, state::{amount, long_side}, store, time, Library, Look, Moment, Path, Photo, Recipe, Seen};
use ordner::names::{folded, free, join, name, units};
use papierkorb::{ended, size_of};

/// Die Ordner sind durchgesehen (`Scan`).
pub const SCANNED: u32 = 0x8001;
/// Aufnahmedaten (`Vec<(u32, u64, Option<Head>)>`)
pub const HEADS: u32 = 0x8002;
/// Vorschaubilder sind fertig, siehe `collect`.
pub const SMALL: u32 = 0x8003;
/// Das geöffnete Foto (`Large`)
pub const LARGE: u32 = 0x8004;
/// Fertig, dazu ein Satz (`String`)
pub const DONE: u32 = 0x8005;

const LINK: u32 = 0x400;
/// Versteckt oder vom System
const QUIET: u32 = 6;
/// Vorschaubilder auf Vorrat passen in dieses Quadrat.
pub const SMALL_SIDE: u32 = 512;
/// So viele Bilder entstehen höchstens gleichzeitig, auch wenn es mehr Prozessorkerne gibt: Jedes braucht Speicher.
const MOST_WORKERS: usize = 8;
/// So viele Vorschaubilder kommen höchstens gleichzeitig von Immich. Sie belegen keine der Stellen für Bilder von diesem PC, damit ein
/// langsamer Server die nie aufhält.
const MOST_FETCHERS: usize = 4;
/// So viele Punkte haben alle zusammen, die gerade entstehen. Ein noch größeres Bild entsteht allein.
const MOST_POINTS: u64 = 200_000_000;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateThread(security: u64, stack: u64, entry: usize, argument: u64, flags: u32, id: u64) -> u64;
    pub fn GetCurrentThread() -> u64;
    pub fn SetThreadPriority(thread: u64, priority: i32) -> i32;
    fn FileTimeToSystemTime(time: *const u64, parts: *mut [u16; 8]) -> i32;
    fn SystemTimeToTzSpecificLocalTime(zone: u64, from: *const [u16; 8], to: *mut [u16; 8]) -> i32;
    fn GetLocalTime(parts: *mut [u16; 8]);
    fn FlushFileBuffers(file: u64) -> i32;
    fn GetSystemInfo(info: *mut SystemInfo);
    fn CreateEventW(security: u64, manual: i32, set: i32, name: *const u16) -> u64;
    fn SetEvent(event: u64) -> i32;
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
}
/// SYSTEM_INFO
#[repr(C)]
#[derive(Default)]
struct SystemInfo {
    start: [u32; 2],
    memory: [nt::Word; 3],
    processors: u32,
    rest: [u32; 3],
}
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
pub fn fill(window: u64, photos: Vec<Photo>) {
    let turn = TURN.fetch_add(1, SeqCst) + 1;
    spawn(move || unsafe {
        // THREAD_PRIORITY_BELOW_NORMAL: Das Fenster geht vor.
        SetThreadPriority(GetCurrentThread(), -1);
        // Das neueste zuerst, so wie sie im Fenster stehen
        let mut photos = photos;
        photos.sort_by_key(|photo| core::cmp::Reverse(photo.taken));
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
        photos.retain(|photo| !photo.broken);
        photos.reverse();
        let mut desk = DESK.lock();
        if TURN.load(SeqCst) == turn {
            desk.stock = photos;
            drop(desk);
            staff();
        }
    });
}

/// Ein Vorschaubild, das das Fenster braucht, in genau dieser Größe
pub struct Order {
    pub photo: Photo,
    pub width: i32,
    pub height: i32,
    /// Bis dahin ist dort nur eine graue Fläche zu sehen.
    pub grey: bool,
    /// Gesetzt, wenn es bei Immich liegt
    pub key: Option<immich::Key>,
}
/// Was an Vorschaubildern zu tun ist. Drei Gruppen von Threads arbeiten daran: Die einen holen Fertiges aus dem Vorrat, das dauert nur
/// wenige Millisekunden. Die anderen lassen neue entstehen, die dritten holen neue von Immich. So muss Fertiges nie auf Neues warten und
/// nichts auf das Netz.
struct Desk {
    window: u64,
    store: Path,
    /// Was das Fenster gerade braucht, das dringendste zuerst. Jedes Zeichnen ersetzt es, deshalb hält Vorbeigerolltes nichts auf.
    plan: Vec<Order>,
    /// Davon liegt nichts im Vorrat.
    missing: BTreeSet<u32>,
    /// Daran arbeitet gerade jemand.
    active: BTreeSet<u32>,
    /// Alle Fotos, für den Vorrat, das nächste zuletzt
    stock: Vec<Photo>,
    /// Wie viele Threads gerade nachsehen, neue entstehen lassen, und wie viele davon nur für den Vorrat
    lookers: usize,
    makers: usize,
    stocking: usize,
    /// So viele Punkte haben die, die gerade entstehen.
    points: u64,
    /// Fertig, aber noch nicht abgeholt
    done: Vec<Small>,
    /// Die Verbindung zu Immich und ihre Nummer, solange der Server antwortet
    line: Option<(Arc<Line>, u32)>,
    fetchers: usize,
}
static DESK: Mutex<Desk> = Mutex::new(Desk { window: 0, store: Vec::new(), plan: Vec::new(), missing: BTreeSet::new(), active: BTreeSet::new(), stock: Vec::new(), lookers: 0, makers: 0,
    stocking: 0, points: 0, done: Vec::new(), line: None, fetchers: 0 });
/// Ereignis, das jedes fertige Vorschaubild meldet
static ARRIVED: AtomicU64 = AtomicU64::new(0);
static WORKERS: AtomicU32 = AtomicU32::new(2);

fn points(photo: &Photo) -> u64 {
    // Unbekannt zählt wie ein gewöhnliches Foto.
    if photo.width == 0 { 12_000_000 } else { u64::from(photo.width) * u64::from(photo.height) }
}
impl Desk {
    fn has_room(&self, photo: &Photo) -> bool {
        self.points == 0 || self.points + points(photo) <= MOST_POINTS
    }
    fn next_look(&self) -> Option<Photo> {
        self.plan.iter().map(|order| &order.photo).find(|photo| !self.missing.contains(&photo.id) && !self.active.contains(&photo.id)).cloned()
    }
    /// Das nächste neue und ob es nur für den Vorrat ist
    fn next_make(&mut self, workers: usize) -> Option<(Photo, bool)> {
        let open = self.plan.iter().filter(|order| order.key.is_none()).map(|order| &order.photo).find(|photo| self.missing.contains(&photo.id) && !self.active.contains(&photo.id));
        if let Some(photo) = open {
            // Auch ein riesiges Bild kommt dran, sobald die anderen fertig sind.
            return self.has_room(photo).then(|| (photo.clone(), false));
        }
        // Die Hälfte bleibt frei, falls gleich wieder etwas zu sehen sein soll.
        if self.stocking >= (workers / 2).max(1) {
            return None;
        }
        while let Some(photo) = self.stock.pop() {
            if !self.active.contains(&photo.id) {
                if self.has_room(&photo) {
                    return Some((photo, true));
                }
                self.stock.push(photo);
                break;
            }
        }
        None
    }
    /// Das nächste, das von Immich kommen muss. Nur was gerade im Plan steht: Was vorbeigerollt ist, holt niemand mehr.
    fn next_fetch(&self) -> Option<(Photo, immich::Key, Arc<Line>, u32)> {
        let (line, turn) = self.line.clone()?;
        self.plan.iter().filter(|order| self.missing.contains(&order.photo.id) && !self.active.contains(&order.photo.id)).find_map(|order| Some((order.photo.clone(), order.key?, line.clone(), turn)))
    }
}
/// Ab jetzt kommen Vorschaubilder von Immich über diese Verbindung, oder keine mehr. `forget` = auch, was von dort schon bekannt war
pub fn connect(line: Option<(Arc<Line>, u32)>, forget: bool) {
    let mut desk = DESK.lock();
    desk.line = line;
    if forget {
        desk.missing.retain(|&id| id < FAR);
        desk.plan.retain(|order| order.key.is_none());
    }
    drop(desk);
    staff();
}
/// Einmal am Anfang
pub unsafe fn prepare(window: u64, store: Path) {
    let mut info = SystemInfo::default();
    GetSystemInfo(&mut info);
    WORKERS.store(info.processors.clamp(2, MOST_WORKERS as u32), SeqCst);
    ARRIVED.store(CreateEventW(0, 0, 0, core::ptr::null()), SeqCst);
    let mut desk = DESK.lock();
    (desk.window, desk.store) = (window, store);
}
/// Das braucht das Fenster jetzt, und sonst nichts mehr.
pub fn plan(orders: Vec<Order>) {
    let mut desk = DESK.lock();
    let mut orders = orders;
    // Was schon bereitliegt, wird gleich abgeholt.
    orders.retain(|order| !desk.done.iter().any(|small| small.id == order.photo.id));
    desk.plan = orders;
    drop(desk);
    staff();
}
/// Holt ab, was fertig ist.
pub fn collect() -> Vec<Small> {
    core::mem::take(&mut DESK.lock().done)
}
/// Kommt für eine graue Fläche vielleicht gleich etwas aus dem Vorrat?
pub fn is_looking() -> bool {
    let desk = DESK.lock();
    desk.plan.iter().any(|order| order.grey && !desk.missing.contains(&order.photo.id))
}
/// Wartet auf das nächste fertige Vorschaubild, höchstens so viele Millisekunden.
pub unsafe fn wait(time: u32) {
    WaitForSingleObject(ARRIVED.load(SeqCst), time);
}
/// Startet so viele Threads, wie es gerade Arbeit gibt.
fn staff() {
    let workers = WORKERS.load(SeqCst) as usize;
    let (looks, makes, fetches) = {
        let mut desk = DESK.lock();
        let open = desk.plan.iter().filter(|order| !desk.active.contains(&order.photo.id));
        let (missing, unknown): (Vec<_>, Vec<_>) = open.partition(|order| desk.missing.contains(&order.photo.id));
        let far = missing.iter().filter(|order| order.key.is_some()).count();
        let fetches = if desk.line.is_some() { far.min(MOST_FETCHERS.saturating_sub(desk.fetchers)) } else { 0 };
        let looks = unknown.len().min(workers.saturating_sub(desk.lookers));
        let stock = desk.stock.len().min((workers / 2).max(1).saturating_sub(desk.stocking));
        let makes = (missing.len() - far + stock).min(workers.saturating_sub(desk.makers));
        desk.lookers += looks;
        desk.makers += makes;
        desk.fetchers += fetches;
        (looks, makes, fetches)
    };
    for number in 0..looks + makes + fetches {
        let (is_look, is_make) = (number < looks, (looks..looks + makes).contains(&number));
        let started = try_spawn(move || unsafe {
            // THREAD_PRIORITY_BELOW_NORMAL: Das Fenster geht vor.
            SetThreadPriority(GetCurrentThread(), -1);
            if is_look { look() } else if is_make { produce(workers) } else { fetch() }
        });
        if started.is_err() {
            // Beim nächsten Zeichnen noch einmal
            let mut desk = DESK.lock();
            *(if is_look { &mut desk.lookers } else if is_make { &mut desk.makers } else { &mut desk.fetchers }) -= 1;
        }
    }
}
/// Holt aus dem Vorrat, bis es nichts mehr nachzusehen gibt.
unsafe fn look() {
    loop {
        let (photo, store, size) = {
            let mut desk = DESK.lock();
            let Some(photo) = desk.next_look() else {
                desk.lookers -= 1;
                return;
            };
            desk.active.insert(photo.id);
            let size = desk.plan.iter().find(|order| order.photo.id == photo.id).map_or((0, 0), |order| (order.width, order.height));
            (photo, desk.store.clone(), size)
        };
        match small(&store, &photo, size) {
            Some(kept) => deliver(&photo, Ok(kept)),
            None => {
                let mut desk = DESK.lock();
                desk.active.remove(&photo.id);
                desk.missing.insert(photo.id);
                drop(desk);
                // Wer darauf gewartet hat, weiß jetzt, dass es länger dauert.
                SetEvent(ARRIVED.load(SeqCst));
                staff();
            }
        }
    }
}
/// Lässt neue entstehen, erst für das Fenster, dann für den Vorrat.
unsafe fn produce(workers: usize) {
    loop {
        let (photo, stocks, store) = {
            let mut desk = DESK.lock();
            let Some((photo, stocks)) = desk.next_make(workers) else {
                desk.makers -= 1;
                return;
            };
            desk.active.insert(photo.id);
            desk.points += points(&photo);
            desk.stocking += usize::from(stocks);
            (photo, stocks, desk.store.clone())
        };
        let has = stocks && has_small(&store, &photo);
        if !has {
            if stocks {
                DESK.lock().missing.insert(photo.id);
            }
            deliver(&photo, make(&store, &photo));
        }
        {
            let mut desk = DESK.lock();
            desk.active.remove(&photo.id);
            desk.points -= points(&photo);
            desk.stocking -= usize::from(stocks);
        }
        // Vielleicht ist jetzt Platz für mehrere oder für ein großes.
        if !has {
            staff();
        }
    }
}
/// Holt neue von Immich, solange das Fenster welche braucht.
unsafe fn fetch() {
    loop {
        let (photo, key, line, turn, store) = {
            let mut desk = DESK.lock();
            let Some((photo, key, line, turn)) = desk.next_fetch() else {
                desk.fetchers -= 1;
                return;
            };
            desk.active.insert(photo.id);
            (photo, key, line, turn, desk.store.clone())
        };
        let result = remote::open_small(&line, &store, &photo, key).map(|(picture, real)| {
            keep_small(&store, &photo, &picture, real, |path, data| remote::put(turn, path, data));
            (picture, real)
        });
        deliver(&photo, result);
    }
}
/// Bringt ein Vorschaubild auf die Größe, die das Fenster jetzt braucht, und legt es bereit.
unsafe fn deliver(photo: &Photo, result: Result<Kept, Error>) {
    let order = {
        let desk = DESK.lock();
        desk.plan.iter().find(|order| order.photo.id == photo.id && order.photo.changed == photo.changed).map(|order| (order.width, order.height, order.photo.recipe))
    };
    let (real, broken) = (result.as_ref().ok().map(|kept| kept.1), matches!(result, Err(Error::Broken)));
    let picture = match (&result, order) {
        (Ok((picture, _)), Some((width, height, recipe))) => {
            let ready = (!recipe.is_plain()).then(|| recipe.apply(picture, true));
            Some(Picture { width, height, pixels: grafik::cover(ready.as_ref().unwrap_or(picture), width, height) })
        }
        _ => None,
    };
    let mut desk = DESK.lock();
    desk.active.remove(&photo.id);
    if result.is_ok() {
        desk.missing.remove(&photo.id);
    }
    // Braucht das Fenster es inzwischen in anderer Größe, bleibt es im Plan und kommt gleich noch einmal aus dem Vorrat.
    desk.plan.retain(|other| other.photo.id != photo.id || result.is_ok() && order != Some((other.width, other.height, other.photo.recipe)));
    let first = desk.done.is_empty();
    desk.done.push(Small { id: photo.id, changed: photo.changed, recipe: order.map_or(photo.recipe, |order| order.2), picture, real, broken, wanted: order.is_some() });
    let window = desk.window;
    drop(desk);
    SetEvent(ARRIVED.load(SeqCst));
    // Eine Nachricht genügt, bis alles abgeholt ist.
    if first {
        gui::PostMessageW(window, SMALL, 0, 0);
    }
}

/// Kopf einer Datei im Vorrat: Zeit der Bilddatei, wahre Maße, Länge des JPEG dahinter
const SMALL_HEAD: usize = 20;
fn small_name(store: &[u16], id: u32) -> Path {
    let store = if id < FAR { store.to_vec() } else { remote::folder(store) };
    join(&join(&store, &units("Vorschau")), &units(&format!("{id:08x}.bild")))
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
pub type Kept = (Picture, (u32, u32));
/// Holt das Vorschaubild aus dem Vorrat, groß genug für diese Fläche. Darin liegt nur, was dieses Programm selbst geschrieben hat.
unsafe fn small(store: &[u16], photo: &Photo, (width, height): (i32, i32)) -> Option<Kept> {
    let data = load(&small_name(store, photo.id), 4 << 20).filter(|data| data.len() > SMALL_HEAD)?;
    let real = check_small(&data[..SMALL_HEAD], photo.changed, data.len() as u64)?;
    // Ein Zuschnitt braucht mehr als das, was danach zu sehen ist.
    let least = if photo.recipe.is_plain() { long_side(real, width, height) } else { SMALL_SIDE };
    Some((grafik::jpeg::read_at_least(&data[SMALL_HEAD..], SMALL_SIDE, least)?.0, real))
}
unsafe fn make(store: &[u16], photo: &Photo) -> Result<Kept, Error> {
    let opened = cell::open(photo.file(), SMALL_SIDE)?;
    keep_small(store, photo, &opened.picture, opened.real, |path, data| save(path, data, false));
    Ok((opened.picture, opened.real))
}
/// Legt ein neues Vorschaubild in den Vorrat.
unsafe fn keep_small(store: &[u16], photo: &Photo, picture: &Picture, real: (u32, u32), save: impl FnOnce(&[u16], &[u8]) -> bool) {
    if let Some(data) = mediathek::write::jpeg(&picture.pixels, picture.width, picture.height, 85) {
        let mut all = photo.changed.to_le_bytes().to_vec();
        all.extend([real.0, real.1, data.len() as u32].into_iter().flat_map(u32::to_le_bytes));
        all.extend(data);
        save(&small_name(store, photo.id), &all);
    }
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
    /// Das Fenster hat darum gebeten, es entstand nicht nur für den Vorrat.
    pub wanted: bool,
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
