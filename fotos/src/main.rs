// SPDX-License-Identifier: GPL-3.0-or-later
//! „Fotos“: alle Bilder dieses PCs als Zeitleiste, mit Alben, Favoriten und Bearbeiten, ohne das Original anzufassen. Was zu sehen ist und
//! was ein Klick bewirkt, steht in `mediathek`. Hier sind nur das Fenster und die Dateien. Aufgerufen wird nichts, was es nicht auch bei
//! Windows gibt, denn dort soll dasselbe Programm laufen.
#![no_std]
#![no_main]
#![allow(clippy::missing_safety_doc)]
extern crate alloc;

mod cell;
mod late;
mod net;
#[cfg(feature = "pruefbau")]
mod probe;
mod remote;
mod secret;
mod work;

use alloc::{boxed::Box, collections::{BTreeMap, BTreeSet}, format, string::String, vec::Vec};
use client::kernel32::*;
use core::ptr::null;
use grafik::{Point, Rect, Scale, Surface, TextCache};
use gui::{high, low, wide, *};
use mediathek::{immich, remote::FAR, state::{amount, Job, State, Thumb}, view, Library, Look, Path, Seen, Where};
use ordner::names::{join, text, units};
use papierkorb::ended;
use work::{Fetched, Heads, Large, Opening, Order, Scan, Small, Store};

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn GetMessageW(message: *mut [u64; 6], window: u64, from: u32, to: u32) -> i32;
    fn TranslateMessage(message: *const [u64; 6]) -> i32;
    fn DispatchMessageW(message: *const [u64; 6]) -> i64;
    fn PostQuitMessage(code: i32);
    fn FindWindowW(class: *const u16, title: *const u16) -> u64;
    fn SetForegroundWindow(window: u64) -> i32;
    fn GetDpiForWindow(window: u64) -> u32;
}
#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn SetDIBitsToDevice(dc: u64, x: i32, y: i32, width: u32, height: u32, from_x: i32, from_y: i32, start: u32, lines: u32, bits: *const u32,
        info: *const [u32; 10], usage: u32) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetCommandLineW() -> *const u16;
    fn ExitProcess(code: u32) -> !;
    fn GlobalLock(block: u64) -> *const u16;
    fn GlobalUnlock(block: u64) -> i32;
}
#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn SHGetFolderPathW(window: u64, number: i32, token: u64, flags: u32, path: *mut u16) -> i32;
    fn SHBrowseForFolderW(request: *const [u64; 8]) -> *mut u8;
    fn SHGetPathFromIDListW(list: *const u8, path: *mut u16) -> i32;
}
#[bridge::import]
#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn OleInitialize(reserved: u64) -> i32;
    fn CoTaskMemFree(block: *mut u8);
}
const CLASS: &str = "NyuFotos";
const NAME: &str = "Fotos";
/// Speichert, was sich geändert hat, kurz danach und nicht nach jedem Klick.
const SAVE: u64 = 1;
/// Kurz nach dem ersten neuen Vorschaubild zeichnen, damit mehrere auf einmal erscheinen.
const SHOW: u64 = 2;
/// So viele Millisekunden wartet ein Zeichnen höchstens auf Fertiges aus dem Vorrat, bevor es graue Flächen zeigt. Am Anfang ist das
/// Fenster noch gar nicht zu sehen, da darf es länger dauern.
const PATIENCE: u64 = 50;
const FIRST_PATIENCE: u64 = 200;
const PICTURES: i32 = 0x27;
const LOCAL: i32 = 0x1c;

struct App {
    state: State,
    store: Store,
    cache: TextCache,
    /// Größe des Fensters in Punkten des Bildschirms
    real: (i32, i32),
    surface: Surface,
    frame: Vec<u32>,
    /// Vorschaubilder, die gerade nicht zu bekommen sind
    failed: BTreeSet<u32>,
    dirty: bool,
    /// Wann zuletzt durchgesehen wurde, und ob das gerade läuft
    looked: u64,
    scanning: bool,
    /// Danach noch einmal
    again: bool,
    /// Freigaben, die gerade jede für sich durchgesehen werden. Antwortet ein NAS nicht, kommt so nicht mit jedem Mal ein Thread dazu.
    far: BTreeSet<Path>,
    /// Ob noch Aufnahmedaten kommen, von diesem PC und von Freigaben
    reading: [bool; 2],
    /// Je Ordner: Bilder in Formaten, die „Fotos“ noch nicht zeigt
    others: BTreeMap<Path, usize>,
    /// Meldet Windows, wenn die Maus das Fenster verlässt.
    tracking: bool,
    immich: remote::Session,
}
unsafe fn app<'a>(window: u64) -> Option<&'a mut App> {
    (GetWindowLongPtrW(window, -21) as *mut App).as_mut()
}
unsafe fn tell(window: u64, text: &str) {
    MessageBoxW(window, wide(text).as_ptr(), wide(NAME).as_ptr(), 0x30);
}
/// So viel feiner ist der Bildschirm. NyuOS vergrößert selbst und nennt immer 96.
unsafe fn scale(window: u64) -> Scale {
    Scale::new(GetDpiForWindow(window) as i32 * 100 / 96)
}
/// Der Teil des Hauptbildschirms, den die Taskleiste frei lässt
unsafe fn work_area() -> Rect {
    let mut area = Rect::default();
    SystemParametersInfoW(0x30, 0, &mut area, 0);
    area
}
unsafe fn update(window: u64) {
    InvalidateRect(window, null(), 0);
}
unsafe fn known_folder(number: i32) -> Path {
    let mut path = [0u16; 264];
    if SHGetFolderPathW(0, number, 0, 0, path.as_mut_ptr()) != 0 {
        return Vec::new();
    }
    base::text::slice(path.as_ptr()).to_vec()
}
/// Fragt nach einem Ordner.
unsafe fn choose(window: u64, title: &str) -> Option<Path> {
    let title = wide(title);
    // BIF_RETURNONLYFSDIRS, BIF_NEWDIALOGSTYLE
    let list = SHBrowseForFolderW(&[window, 0, 0, title.as_ptr() as u64, 0x41, 0, 0, 0]);
    if list.is_null() {
        return None;
    }
    let mut path = [0u16; 264];
    let good = SHGetPathFromIDListW(list, path.as_mut_ptr()) != 0;
    CoTaskMemFree(list);
    good.then(|| base::text::slice(path.as_ptr()).to_vec()).filter(|path| !path.is_empty())
}
impl App {
    unsafe fn resize(&mut self, window: u64, width: i32, height: i32) {
        self.real = (width, height);
        self.state.resize(width, height, scale(window));
    }
    unsafe fn touch(&mut self, window: u64) {
        if !core::mem::replace(&mut self.dirty, true) {
            SetTimer(window, SAVE, 1500, 0);
        }
    }
    unsafe fn save(&mut self, window: u64) {
        KillTimer(window, SAVE);
        if core::mem::take(&mut self.dirty) && !self.store.save(&self.state.library) {
            self.state.notice = "Die Mediathek ließ sich nicht speichern. Ist noch Platz frei?".into();
            // Gleich noch einmal, nicht erst beim Schließen.
            self.dirty = true;
            SetTimer(window, SAVE, 15_000, 0);
        }
    }
    unsafe fn scan(&mut self, window: u64) {
        let (far, near): (Vec<_>, Vec<_>) = self.state.library.folders.iter().cloned().partition(|folder| work::is_far(folder));
        for folder in far {
            if self.far.insert(folder.clone()) {
                work::scan_far(window, folder);
            }
        }
        self.state.busy = true;
        if core::mem::replace(&mut self.scanning, true) {
            // Das laufende Durchsehen kann schon an dem vorbei sein, was sich gerade geändert hat.
            self.again = true;
            return;
        }
        work::scan(window, &self.state.library, near);
    }
    /// Sagt der Ansicht, ob noch etwas gelesen wird.
    fn progress(&mut self) {
        self.state.reading = self.reading.contains(&true);
        self.state.busy = self.scanning || !self.far.is_empty() || self.state.reading;
    }
    /// Erledigt, was die Ansicht verlangt hat.
    unsafe fn run(&mut self, window: u64) {
        // Ein Auftrag kann weitere nach sich ziehen: Nach dem Löschen öffnet sich das nächste Foto.
        while !self.state.jobs.is_empty() {
            let job = self.state.jobs.remove(0);
            match job {
                Job::Save => self.touch(window),
                Job::Scan => self.scan(window),
                Job::Import => {
                    let Some(from) = choose(window, "Aus welchem Ordner, Stick oder von welcher Kamera?") else { continue };
                    if self.state.library.folder_of(&from).is_some() {
                        self.state.notice = "Dieser Ordner gehört schon zu Fotos".into();
                    } else if ordner::names::inside(&from, &self.state.library.folders[0]) {
                        self.state.notice = "Dieser Ordner enthält die Mediathek selbst".into();
                    } else {
                        self.state.notice = "Fotos werden importiert".into();
                        work::import(window, from, &self.state.library);
                    }
                }
                Job::AddFolder => {
                    let Some(path) = choose(window, "Welcher Ordner soll dazu? Die Bilder bleiben, wo sie sind.") else { continue };
                    if self.state.library.add_folder(path) {
                        self.touch(window);
                        self.state.refresh();
                        self.scan(window);
                    } else {
                        self.state.notice = "Dieser Ordner gehört schon zu Fotos".into();
                    }
                }
                Job::Throw(ids) => self.throw(window, &ids),
                Job::Restore(ids) => self.restore(window, &ids),
                Job::Destroy(ids) => {
                    let bad = self.destroy(&ids);
                    self.state.notice = if bad == 0 { format!("{} endgültig gelöscht", amount(ids.len())) } else { format!("{} ließen sich nicht löschen", amount(bad)) };
                    self.touch(window);
                    self.state.moved();
                }
                Job::Load(id, full) if self.state.remote.get(id).is_some() => self.ask_far(window, id, full),
                Job::Load(id, full) => {
                    if let Some(photo) = self.state.photo(id) {
                        work::ask_large(window, photo, self.state.stage_side(), full);
                    }
                }
                Job::SaveCopy(id) => {
                    if let Some(photo) = self.state.photo(id) {
                        work::save_copy(window, photo);
                        self.state.notice = "Die Kopie wird gespeichert".into();
                    }
                }
                Job::Connect(plain) => self.connect(window, plain),
                Job::Disconnect => self.disconnect(window),
                Job::Sync => {
                    self.state.link = mediathek::state::Link::Busy;
                    self.sync(window);
                }
                Job::Look(text) => self.look_later(window, text),
                Job::Person(id) => self.person(window, id),
            }
        }
    }
    unsafe fn throw(&mut self, window: u64, ids: &[u32]) {
        let (now, mut good, mut error) = (work::now(), 0, 0);
        for &id in ids {
            let Some(photo) = self.state.library.get(id) else { continue };
            // Freigaben haben keinen Papierkorb. Das steht fest, ohne das NAS zu fragen.
            match if work::is_far(&photo.path) { Err(papierkorb::ALREADY_THERE) } else { papierkorb::throw(&photo.path) } {
                Ok(item) => {
                    self.state.library.throw(id, item.now, now);
                    good += 1;
                }
                Err(code) => error = code,
            }
        }
        self.state.notice = match error {
            0 => format!("{} gelöscht, 30 Tage lang wiederherstellbar", amount(good)),
            papierkorb::ALREADY_THERE => "Auf diesem Laufwerk gibt es keinen Papierkorb. Gelöscht wurde nichts.".into(),
            _ => format!("{} ließen sich nicht löschen", amount(ids.len() - good)),
        };
        // Das steht sofort fest, sonst wüsste nach einem Absturz niemand, was im Papierkorb zur Mediathek gehört.
        self.dirty = true;
        self.save(window);
        self.state.moved();
    }
    unsafe fn restore(&mut self, window: u64, ids: &[u32]) {
        let mut good = 0;
        for &id in ids {
            let Some(photo) = self.state.library.get_mut(id).filter(|photo| !work::is_far(&photo.path) && !work::is_far(photo.file())) else { continue };
            let Some(item) = papierkorb::find(photo.file()) else { continue };
            let mut target = photo.path.clone();
            if work::exists(&target) {
                // Dort liegt inzwischen ein anderes Bild.
                let Some(folder) = ordner::names::parent(&target) else { continue };
                let Some(name) = ordner::names::free(ordner::names::name(&target), false, false, |name| work::exists(&join(&folder, name))) else { continue };
                target = join(&folder, &name);
            }
            if item.restore(&target).is_ok() {
                (photo.path, photo.place) = (target, Where::Here);
                good += 1;
            }
        }
        self.state.notice = if good == ids.len() { format!("{} wiederhergestellt", amount(good)) } else { format!("{} ließen sich nicht wiederherstellen", amount(ids.len() - good)) };
        self.state.library.settle();
        self.dirty = true;
        self.save(window);
        self.state.moved();
    }
    /// Löscht endgültig. Liefert, bei wie vielen es nicht ging.
    unsafe fn destroy(&mut self, ids: &[u32]) -> usize {
        ids.iter().filter(|&&id| {
            let Some(photo) = self.state.library.get(id).filter(|photo| matches!(photo.place, Where::Bin(..))) else { return false };
            // Fehlt das Laufwerk, läge die Datei danach weiter in dessen Papierkorb, ohne dass jemand davon wüsste.
            let failed = work::is_far(photo.file()) || !work::has_drive(photo.file())
                || work::exists(photo.file()) && papierkorb::find(photo.file()).is_none_or(|item| item.destroy().is_err());
            if !failed {
                self.state.library.forget(id);
                self.state.thumbs.remove(&id);
                work::forget_small(&self.store.folder, id);
            }
            failed
        }).count()
    }
    unsafe fn scanned(&mut self, window: u64, scan: Scan) {
        self.state.now = work::now();
        if scan.far {
            scan.folders.iter().for_each(|(look, _)| _ = self.far.remove(&look.folder));
        } else {
            (self.scanning, self.looked) = (false, GetTickCount64());
        }
        let before = self.state.library.clone();
        self.state.library.left_bin(&scan.left);
        // Zwischendurch kann der Benutzer einen Ordner herausgenommen haben.
        let folders = &self.state.library.folders;
        self.state.away.retain(|folder| folders.contains(folder));
        let mut looks = Vec::new();
        for (look, others) in scan.folders.into_iter().filter(|(look, _)| folders.contains(&look.folder)) {
            _ = if look.here { self.state.away.remove(&look.folder) } else { self.state.away.insert(look.folder.clone()) };
            self.others.insert(look.folder.clone(), others);
            looks.push(look);
        }
        self.state.others = folders.iter().filter_map(|folder| self.others.get(folder)).sum();
        // Was anderswo gerade fehlt, kann hier unter einem anderen Buchstaben wieder da sein.
        let away: Vec<_> = self.state.away.iter().filter(|&folder| looks.iter().all(|look| look.folder != *folder)).cloned().collect();
        looks.extend(away.into_iter().map(|folder| Look { folder, seen: Vec::new(), complete: false, here: false }));
        self.state.library.merge_all(looks);
        // Weder im Papierkorb noch an seiner Stelle: Jemand hat ihn geleert.
        for id in scan.left {
            if self.state.library.get(id).is_some_and(|photo| photo.place == Where::Missing) {
                self.state.library.forget(id);
                work::forget_small(&self.store.folder, id);
            }
        }
        let old = self.state.library.expired(self.state.now);
        self.destroy(&old);
        if self.state.library != before {
            self.touch(window);
        }
        self.failed.clear();
        self.hash(window);
        // Was fehlt oder gerade noch durchgesehen wird, kommt danach dran. Es jetzt zu öffnen, hielte nur auf.
        let ready: Vec<bool> = self.state.library.folders.iter().map(|folder| work::is_far(folder) == scan.far && !(scan.far && (self.state.away.contains(folder) || self.far.contains(folder)))).collect();
        let photos: Vec<_> = self.state.library.photos.iter().filter(|photo| photo.place == Where::Here && photo.home.is_some_and(|at| ready[at])).cloned().collect();
        self.reading[usize::from(scan.far)] = photos.iter().any(|photo| photo.is_unread());
        self.progress();
        self.state.moved();
        work::fill(window, photos, scan.far);
        if core::mem::take(&mut self.again) {
            self.scan(window);
        }
    }
    /// Übernimmt alle fertigen Vorschaubilder. Liefert, ob davon etwas zu sehen ist.
    unsafe fn arrived(&mut self, window: u64) -> bool {
        let (mut seen, mut changed) = (false, false);
        for small in work::collect() {
            seen |= (small.picture.is_some() || small.broken) && self.state.is_seen(small.id);
            changed |= self.small(small);
        }
        self.state.tidy();
        // Kam eines von Immich nicht, sagt der nächste Abgleich, woran es liegt.
        if self.failed.last().is_some_and(|&id| id >= FAR) {
            self.sync_again(window);
        }
        if changed {
            self.touch(window);
            self.state.refresh();
        }
        seen || changed
    }
    /// Bestellt, was fehlt, und wartet kurz, wenn es gleich aus dem Vorrat kommt. So sind beim Rollen keine grauen Flächen zu sehen.
    unsafe fn settle(&mut self, window: u64, patience: u64) {
        self.arrived(window);
        let orders = self.state.wanted().into_iter().filter(|wish| !self.failed.contains(&wish.id))
            .filter_map(|wish| {
                let key = self.state.remote.get(wish.id).map(|far| far.key);
                let photo = self.state.photo(wish.id)?.clone();
                Some(Order { width: wish.width, height: wish.height, grey: wish.grey, far: key.is_none() && work::is_far(&photo.path), key, photo })
            }).collect();
        work::plan(orders);
        let end = GetTickCount64() + patience;
        while work::is_looking() {
            let now = GetTickCount64();
            if now >= end {
                break;
            }
            work::wait((end - now) as u32);
        }
        self.arrived(window);
    }
    /// Liefert, ob sich am Verzeichnis etwas geändert hat.
    fn small(&mut self, small: Small) -> bool {
        let is_far = small.id >= FAR;
        let photo = if is_far { self.state.remote.get_mut(small.id).map(|far| &mut far.photo) } else { self.state.library.get_mut(small.id) };
        let Some(photo) = photo.filter(|photo| photo.changed == small.changed) else { return false };
        let mut changed = false;
        // Was bei Immich liegt, hat die Maße, die Immich nennt.
        if let Some(real) = small.real.filter(|&real| !is_far && real != (photo.width, photo.height)) {
            (photo.width, photo.height, changed) = (real.0, real.1, true);
        }
        if small.broken && !photo.broken {
            (photo.broken, changed) = (true, !is_far);
        }
        if let Some(picture) = small.picture {
            self.state.thumbs.insert(small.id, Thumb { picture, changed: small.changed, recipe: small.recipe });
        } else if small.wanted && !small.broken {
            self.failed.insert(small.id);
        }
        changed
    }
    unsafe fn paint(&mut self, window: u64) {
        self.settle(window, PATIENCE);
        let mut paint = Paint::default();
        let dc = BeginPaint(window, &mut paint);
        let (width, height) = self.real;
        if self.surface.bounds() != Rect::new(0, 0, width, height) {
            self.surface = Surface::new(width, height, 0xffffff).unwrap_or_default();
        }
        self.surface.set_scale(self.state.scale);
        if width > 0 && height > 0 && !self.surface.bounds().is_empty() {
            view::draw(&mut self.state, &mut self.surface, &mut self.cache);
            self.frame.clear();
            (0..height).for_each(|y| self.frame.extend_from_slice(self.surface.read(y)));
            // BITMAPINFOHEADER, die Höhe negativ: von oben nach unten
            let info = [40, width as u32, -height as u32, 1 | 32 << 16, 0, 0, 0, 0, 0, 0];
            SetDIBitsToDevice(dc.into(), 0, 0, width as u32, height as u32, 0, 0, 0, height as u32, self.frame.as_ptr(), &info, 0);
        }
        EndPaint(window, &paint);
    }
    unsafe fn show_file(&mut self, window: u64, path: &str) {
        let path = path.trim().trim_matches('"');
        if !path.is_empty() {
            let path = full(&units(path));
            if work::is_far(&path) { work::ask_around(window, path) } else { self.state.show_file(&path, work::around(&path)) }
        }
    }
    unsafe fn paste(&mut self, window: u64) {
        if OpenClipboard(window) == 0 {
            return;
        }
        // CF_UNICODETEXT
        let block = GetClipboardData(13);
        let text = if block != 0 { GlobalLock(block) } else { null() };
        if !text.is_null() {
            // Das kann ein Schlüssel sein. Gleich groß genug, damit beim Wachsen keine Kopie davon liegen bleibt.
            let mut own = Vec::with_capacity(400);
            own.extend(char::decode_utf16(base::text::slice(text).iter().copied()).map(|c| c.unwrap_or('?')).take(400));
            self.state.letters(own.iter().copied());
            immich::wipe(&mut own);
            GlobalUnlock(block);
        }
        CloseClipboard();
    }
}
unsafe fn full(path: &[u16]) -> Path {
    let mut buffer = [0u16; 1024];
    let length = GetFullPathNameW(ended(path).as_ptr(), 1024, buffer.as_mut_ptr(), core::ptr::null_mut()) as usize;
    if (1..1024).contains(&length) { buffer[..length].to_vec() } else { path.to_vec() }
}
/// Stelle der Maus in den Punkten, in denen gezeichnet wird
fn point(app: &App, x: i32, y: i32) -> (i32, i32) {
    (app.state.scale.from(x), app.state.scale.from(y))
}
unsafe fn is_down(key: i32) -> bool {
    GetKeyState(key) < 0
}
unsafe fn take<T>(second: i64) -> T {
    *Box::from_raw(second as *mut T)
}

#[bridge::callback]
unsafe extern "system" fn proc(window: u64, message: u32, first: u64, second: i64) -> i64 {
    let Some(app) = app(window) else { return DefWindowProcW(window, message, first, second) };
    match message {
        // WM_DESTROY
        2 => {
            app.save(window);
            PostQuitMessage(0);
            return 0;
        }
        // WM_SIZE, 1 = verkleinert
        5 => if first != 1 {
            app.resize(window, low(second), high(second));
        },
        // WM_ACTIVATE: Inzwischen kann ein anderes Programm Bilder hinzugefügt haben.
        6 => {
            if first & 0xffff != 0 && GetTickCount64() > app.looked + 5000 {
                app.scan(window);
            }
            if first & 0xffff != 0 {
                app.sync_again(window);
            }
            return DefWindowProcW(window, message, first, second);
        }
        // WM_PAINT und WM_ERASEBKGND
        0xf => {
            app.paint(window);
            return 0;
        }
        0x14 => return 1,
        // WM_GETMINMAXINFO: kleiner passt nicht alles hinein.
        0x24 => {
            let (smallest, scale, room) = ((second as *mut i32).add(6), scale(window), work_area());
            // Stark vergrößert wäre das sonst mehr, als auf den Bildschirm passt.
            smallest.write(scale.to(840).min(room.width()).max(840));
            smallest.add(1).write(scale.to(560).min(room.height()).max(560));
            return 0;
        }
        // WM_COPYDATA: Noch einmal gestartet, mit einer Datei
        0x4a => {
            let data = second as *const u64;
            let (size, from) = ((data.add(1).read() as u32) as usize, data.add(2).read() as *const u8);
            if size > 8192 || from.is_null() {
                return 0;
            }
            let bytes = core::slice::from_raw_parts(from, size);
            app.show_file(window, &String::from_utf16_lossy(&bytes.chunks_exact(2).map(|two| u16::from_le_bytes([two[0], two[1]])).collect::<Vec<_>>()));
        }
        // WM_KEYDOWN
        0x100 => {
            let ctrl = is_down(0x11);
            if ctrl && first == u64::from(b'V') && app.state.is_typing() {
                app.paste(window);
            } else if !app.state.key(first as u32, ctrl, is_down(0x10)) {
                return DefWindowProcW(window, message, first, second);
            }
        }
        // WM_CHAR
        0x102 => {
            let typing = app.state.is_typing();
            if let Some(c) = char::from_u32(first as u32).filter(|c| typing && !c.is_control()) {
                app.state.letter(c);
            }
        }
        // WM_TIMER
        0x113 if first == SHOW => {
            KillTimer(window, SHOW);
            if !app.arrived(window) {
                return 0;
            }
        }
        0x113 if app.timer(window, first) => {}
        0x113 => app.save(window),
        // WM_MOUSEMOVE
        0x200 => {
            if !core::mem::replace(&mut app.tracking, true) {
                TrackMouseEvent(&Track { size: size_of::<Track>() as u32, flags: 2, window, time: 0 });
            }
            let (x, y) = point(app, low(second), high(second));
            if !app.state.hover(x, y) {
                return 0;
            }
        }
        // WM_LBUTTONDOWN, WM_LBUTTONUP, WM_LBUTTONDBLCLK
        0x201 | 0x203 => {
            SetCapture(window);
            let (x, y) = point(app, low(second), high(second));
            if message == 0x203 { app.state.double(x, y) } else { app.state.press(x, y) }
        }
        0x202 => {
            ReleaseCapture();
            let (x, y) = point(app, low(second), high(second));
            app.state.release(x, y, is_down(0x11));
        }
        // WM_MOUSEWHEEL, die Stelle gilt für den Bildschirm
        0x20a => {
            let mut at = Point { x: low(second), y: high(second) };
            ScreenToClient(window, &mut at);
            let (x, y) = point(app, at.x, at.y);
            app.state.wheel(high(first as i64), x, y);
            app.state.hover(x, y);
        }
        // WM_DPICHANGED: auf einem anderen Bildschirm oder anders eingestellt. Windows schlägt vor, wo das Fenster dann liegt.
        0x2e0 => {
            let area = *(second as *const Rect);
            // SWP_NOZORDER, SWP_NOACTIVATE
            SetWindowPos(window, 0, area.left, area.top, area.width(), area.height(), 0x14);
            // WM_SIZE kommt nur, wenn sich die Größe dabei ändert. Verkleinert ist hier nichts zu messen.
            let client = size(window);
            if client.width() > 0 {
                app.resize(window, client.width(), client.height());
            }
        }
        // WM_MOUSELEAVE
        0x2a3 => (app.tracking, app.state.hot) = (false, None),
        work::SCANNED => app.scanned(window, take(second)),
        work::HEADS => {
            // Was sich nicht lesen ließ, kommt beim nächsten Durchsehen wieder dran. Bis dahin ist nichts mehr zu tun.
            let (heads, more, far) = take::<(Heads, bool, bool)>(second);
            for (id, changed, head) in heads {
                app.state.library.learn(id, changed, head);
            }
            app.reading[usize::from(far)] = more;
            app.progress();
            app.touch(window);
            app.state.refresh();
        }
        work::SMALL => {
            SetTimer(window, SHOW, 10, 0);
            return 0;
        }
        work::LARGE => {
            let large: Large = take(second);
            app.state.loaded(large.id, large.picture, large.real, large.full);
            if large.id < FAR && large.real.0 > 0 {
                app.touch(window);
            }
        }
        work::FETCHED => {
            let (id, changed, head): Fetched = take(second);
            if let Some(head) = head {
                app.state.library.learn(id, changed, head);
            }
            if let Some(photo) = app.state.library.get_mut(id) {
                photo.away = false;
            }
            app.failed.remove(&id);
            app.touch(window);
            app.state.refresh();
        }
        work::DONE => {
            app.state.notice = take(second);
            app.scan(window);
        }
        work::AROUND => {
            let (path, seen): (Path, Vec<Seen>) = take(second);
            app.state.show_file(&path, seen);
        }
        remote::TOLD => {
            let (turn, told) = take(second);
            app.told(window, turn, told);
        }
        _ => return DefWindowProcW(window, message, first, second),
    }
    app.run(window);
    app.ask_faces(window);
    update(window);
    0
}
/// Was hinter dem Namen des Programms steht
unsafe fn rest_of_line() -> String {
    let line = String::from_utf16_lossy(base::text::slice(GetCommandLineW()));
    match line.strip_prefix('"') {
        Some(rest) => rest.split_once('"').map_or("", |parts| parts.1).trim().into(),
        None => line.split_once(' ').map_or("", |parts| parts.1).trim().into(),
    }
}
/// `test` = andere Ordner statt „Bilder“ und dem für die Mediathek, nur im Prüfbau
unsafe fn open(wanted: &str, test: Option<[Path; 2]>) -> u32 {
    let (class, name) = (wide(if test.is_some() { "NyuFotosPruefung" } else { CLASS }), wide(NAME));
    let other = FindWindowW(class.as_ptr(), null());
    if other != 0 {
        let wanted = units(&if wanted.is_empty() { String::new() } else { text(&full(&units(wanted.trim_matches('"')))) });
        ShowWindow(other, 9);
        SetForegroundWindow(other);
        let data = [0u64, 2 * wanted.len() as u64, wanted.as_ptr() as u64];
        if !wanted.is_empty() {
            SendMessageW(other, 0x4a, 0, &raw const data as i64);
        }
        return 0;
    }
    OleInitialize(0);
    let [pictures, own] = test.unwrap_or_else(|| [known_folder(PICTURES), known_folder(LOCAL)]);
    if pictures.is_empty() || own.is_empty() {
        tell(0, "Der Ordner „Bilder“ ließ sich nicht finden.");
        return 1;
    }
    let (store, opening) = Store::open(join(&own, &units(r"NyuOS\Fotos")));
    let mut notice = String::new();
    let mut library = match opening {
        Opening::Good(library) => library,
        Opening::New => Library::default(),
        Opening::Broken => {
            notice = "Das alte Verzeichnis war unlesbar und wurde aufgehoben. Alle Fotos sind noch da.".into();
            Library::default()
        }
        Opening::Newer => {
            tell(0, "Diese Mediathek stammt von einer neueren Fassung von Fotos. Damit nichts verloren geht, öffnet diese hier sie nicht.");
            return 1;
        }
    };
    // „Bilder“ kann inzwischen auf ein anderes Laufwerk gezogen sein.
    match library.folders.first_mut() {
        Some(folder) => *folder = pictures,
        None => library.folders.push(pictures),
    }
    let module = GetModuleHandleW(null());
    let icon = |side: i32| LoadImageW(module, 1 as *const u16, 1, side, side, 0);
    let new = Class { size: size_of::<Class>() as u32, style: 8, proc, class_extra: 0, window_extra: 0, instance: module, icon: icon(32),
        cursor: LoadCursorW(0, 32512 as *const u16), background: 0, menu: null(), name: class.as_ptr(), small_icon: icon(16) };
    RegisterClassExW(&new);
    let place = |scale: Scale| {
        let area = work_area();
        let (width, height) = (scale.to(1160).min(area.width() - 24), scale.to(800).min(area.height() - 16));
        (area.left + (area.width() - width) / 2, area.top + (area.height() - height) / 2, width, height)
    };
    let (x, y, width, height) = place(Scale::ONE);
    // WS_OVERLAPPEDWINDOW
    let window = CreateWindowExW(0, class.as_ptr(), name.as_ptr(), 0xcf_0000, x, y, width, height, 0, 0, module, 0);
    if window == 0 {
        return 1;
    }
    // Wie fein der Bildschirm ist, weiß erst das Fenster.
    let scale = scale(window);
    if scale != Scale::ONE {
        let (x, y, width, height) = place(scale);
        SetWindowPos(window, 0, x, y, width, height, 0x14);
    }
    let mut state = State::new(library, work::now());
    state.notice = notice;
    // Was noch niemand gelesen hat, zeigt erst das Durchsehen.
    state.reading = true;
    state.refresh();
    let client = size(window);
    state.resize(client.width(), client.height(), scale);
    work::prepare(window, store.folder.clone());
    let app = Box::into_raw(Box::new(App { state, store, cache: TextCache::new(), real: (client.width(), client.height()), surface: Surface::default(), frame: Vec::new(), failed: BTreeSet::new(),
        dirty: false, looked: GetTickCount64(), scanning: false, again: false, far: BTreeSet::new(), reading: [true, false], others: BTreeMap::new(), tracking: false, immich: remote::Session::default() }));
    SetWindowLongPtrW(window, -21, app as i64);
    (*app).recall(window);
    (*app).scan(window);
    (*app).show_file(window, wanted);
    (*app).run(window);
    (*app).settle(window, FIRST_PATIENCE);
    ShowWindow(window, 5);
    let mut message = [0; 6];
    while GetMessageW(&mut message, 0, 0, 0) > 0 {
        TranslateMessage(&message);
        DispatchMessageW(&message);
    }
    0
}
#[bridge::export]
unsafe extern "system" fn start(_peb: u64) -> u32 {
    let line = rest_of_line();
    #[cfg(feature = "pruefbau")]
    if let Some(code) = probe::run(&line) {
        ExitProcess(code);
    }
    let code = cell::run(&line).unwrap_or_else(|| open(&line, None));
    // Threads, die noch rechnen, enden damit.
    ExitProcess(code)
}
