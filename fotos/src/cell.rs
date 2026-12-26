// SPDX-License-Identifier: GPL-3.0-or-later
//! Fremde Bilder entpackt nie das Fenster selbst, sondern für jedes ein eigener Prozess: `Fotos /entpacken SEITE`. Er bekommt nur die
//! geöffnete Datei und eine Leitung für das Ergebnis. Dazu verliert er alle Sonderrechte, darf nirgends schreiben, wo es seine niedrige
//! Stufe verbietet, startet keine weiteren Programme und rührt keine Fenster an. Bricht ein kaputtes Bild ihn ab, fehlt nur dieses Bild.
use alloc::{vec, vec::Vec};
use client::{kernel32::*, Mutex, Started, NO_HANDLE};
use core::{mem::size_of_val, ptr::null};
use bilder::{tiff, webp};
use grafik::{jpeg, mix, png, png::Picture};
use mediathek::{avif, color, head};
use papierkorb::ended;

/// So lange darf ein Bild dauern.
const PATIENCE: u32 = 60_000;
const MOST_BYTES: u64 = 256 << 20;
/// Größer wird kein Bild entpackt, weder breit noch hoch.
const MOST_SIDE: u32 = 16_384;
const MOST_MEMORY: u64 = 3 << 30;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetStdHandle(which: u32) -> u64;
    fn CreatePipe(read: *mut u64, write: *mut u64, security: *const [nt::Word; 3], size: u32) -> i32;
    fn SetHandleInformation(handle: u64, mask: u32, flags: u32) -> i32;
    fn CreateJobObjectW(security: u64, name: *const u16) -> u64;
    fn SetInformationJobObject(job: u64, class: u32, data: *const u8, size: u32) -> i32;
    fn AssignProcessToJobObject(job: u64, process: u64) -> i32;
    fn TerminateJobObject(job: u64, code: u32) -> i32;
    fn TerminateProcess(process: u64, code: u32) -> i32;
    fn ResumeThread(thread: u64) -> u32;
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
    fn DuplicateHandle(from: u64, handle: u64, to: u64, target: *mut u64, access: u32, inherit: i32, options: u32) -> i32;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn OpenProcessToken(process: u64, access: u32, token: *mut u64) -> i32;
    fn CreateRestrictedToken(token: u64, flags: u32, deny: u32, denied: u64, drop: u32, dropped: u64, limit: u32, limiting: u64, new: *mut u64) -> i32;
    fn SetTokenInformation(token: u64, class: u32, buffer: *const u8, length: u32) -> i32;
    fn CreateProcessAsUserW(token: u64, name: *const u16, line: *mut u16, process: u64, thread: u64, inherit: i32, flags: u32, environment: u64,
        folder: *const u16, startup: *const u8, result: *mut Started) -> i32;
}
/// Ein entpacktes Bild und die Maße, die es in der Datei hat
pub struct Opened {
    pub picture: Picture,
    pub real: (u32, u32),
}
pub enum Error {
    /// Die Datei war nicht zu öffnen, zum Beispiel weil der Stick fehlt. Über das Bild sagt das nichts.
    Away,
    /// Der Prozess lief, fand aber kein Bild.
    Broken,
}
/// Vererbbare Handles sieht jeder Prozess, der gerade startet. Deshalb startet immer nur einer.
static ONE: Mutex<()> = Mutex::new(());

/// Ein Zugang ohne Sonderrechte auf der niedrigen Stufe
unsafe fn token() -> Option<u64> {
    let (mut own, mut new) = (0, 0);
    // TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE, TOKEN_QUERY, TOKEN_ADJUST_DEFAULT
    if OpenProcessToken(u64::MAX, 0x8b, &mut own) == 0 {
        return None;
    }
    const NO_PRIVILEGES: u32 = 1;
    let good = CreateRestrictedToken(own, NO_PRIVILEGES, 0, 0, 0, 0, 0, 0, &mut new) != 0;
    CloseHandle(own);
    if !good {
        return None;
    }
    // S-1-16-4096 als TOKEN_MANDATORY_LABEL
    let low: [u8; 12] = [1, 1, 0, 0, 0, 0, 0, 16, 0, 16, 0, 0];
    let label = [low.as_ptr() as u64, 0x20];
    if SetTokenInformation(new, 25, label.as_ptr().cast(), 16) == 0 {
        CloseHandle(new);
        return None;
    }
    Some(new)
}
unsafe fn job() -> Option<u64> {
    let job = CreateJobObjectW(0, null());
    let mut limits = [0u64; 18];
    // Ein Prozess, begrenzter Speicher, kein Fenster beim Absturz, endet mit dem Job
    (limits[2], limits[5], limits[14]) = (0x8 | 0x100 | 0x400 | 0x2000, 1, MOST_MEMORY);
    let screen = 0xffu32;
    let good = job != 0 && SetInformationJobObject(job, 9, limits.as_ptr().cast(), size_of_val(&limits) as u32) != 0
        && SetInformationJobObject(job, 4, (&raw const screen).cast(), 4) != 0;
    if !good && job != 0 {
        CloseHandle(job);
    }
    good.then_some(job)
}
/// Beendet den Prozess, wenn er zu lange braucht. Dann endet auch das Lesen seiner Antwort. Lässt sich die Grenze nicht setzen, liefert
/// das falsch, und niemand darf auf die Antwort warten.
unsafe fn limit(job: u64, process: u64) -> bool {
    let (mut own_job, mut own) = (0, 0);
    let good = DuplicateHandle(u64::MAX, job, u64::MAX, &mut own_job, 0, 0, 2) != 0 && DuplicateHandle(u64::MAX, process, u64::MAX, &mut own, 0, 0, 2) != 0;
    if good {
        crate::work::spawn(move || {
            if WaitForSingleObject(own, PATIENCE) != 0 {
                TerminateJobObject(own_job, 1);
            }
            CloseHandle(own);
            CloseHandle(own_job);
        });
    } else if own_job != 0 {
        CloseHandle(own_job);
    }
    good
}
/// Entpackt ein Bild so klein, dass es in dieses Quadrat passt, mit 0 in voller Größe.
pub unsafe fn open(path: &[u16], side: u32) -> Result<Opened, Error> {
    let mut program = [0u16; 1024];
    GetModuleFileNameW(0, program.as_mut_ptr(), 1023);
    let (mut read, mut write, inherit) = (0, 0, [24 as nt::Word, 0, 1]);
    let started = {
        let _one = ONE.lock();
        let file = CreateFileW(ended(path).as_ptr(), 0x8000_0000, 7, inherit.as_ptr() as u64, 3, 0, 0);
        if file == NO_HANDLE {
            return Err(Error::Away);
        }
        if CreatePipe(&mut read, &mut write, &inherit, 0) == 0 {
            CloseHandle(file);
            return Err(Error::Away);
        }
        SetHandleInformation(read, 1, 0);
        let result = start(&program, side, file, write);
        CloseHandle(file);
        CloseHandle(write);
        result
    };
    let Some((job, process)) = started else {
        CloseHandle(read);
        return Err(Error::Away);
    };
    let limited = limit(job, process);
    let answer = if limited { receive(read, if side == 0 { MOST_SIDE } else { side }) } else { None };
    CloseHandle(process);
    // Schließt den Job und beendet damit alles, was noch läuft.
    TerminateJobObject(job, 1);
    CloseHandle(job);
    CloseHandle(read);
    // Ohne Grenze wurde nichts gelesen, das sagt nichts über das Bild.
    answer.ok_or(if limited { Error::Broken } else { Error::Away })
}
unsafe fn start(program: &[u16], side: u32, file: u64, write: u64) -> Option<(u64, u64)> {
    let mut line = gui::wide(&alloc::format!("Fotos /entpacken {side}"));
    // STARTUPINFOW mit STARTF_USESTDHANDLES
    let (mut info, mut result) = ([0u64; 13], Started::default());
    (info[0], info[7], info[10], info[11]) = (104, 0x100 << 32, file, write);
    let (token, Some(job)) = (token()?, job()) else { return None };
    // CREATE_SUSPENDED, BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW: Er läuft erst, wenn die Grenzen gelten.
    let done = CreateProcessAsUserW(token, program.as_ptr(), line.as_mut_ptr(), 0, 0, 1, 0x0800_4004, 0, null(), info.as_ptr().cast(), &mut result) != 0;
    CloseHandle(token);
    if !done {
        CloseHandle(job);
        return None;
    }
    let (process, thread) = (u64::from(result.process), u64::from(result.thread));
    let good = AssignProcessToJobObject(job, process) != 0;
    if good {
        ResumeThread(thread);
    } else {
        TerminateProcess(process, 1);
        CloseHandle(process);
        CloseHandle(job);
    }
    CloseHandle(thread);
    good.then_some((job, process))
}
pub unsafe fn read_all(file: u64, target: &mut [u8]) -> bool {
    let mut at = 0;
    while at < target.len() {
        let mut count = 0;
        if ReadFile(file, target[at..].as_mut_ptr(), (target.len() - at).min(1 << 20) as u32, &mut count, 0) == 0 || count == 0 {
            return false;
        }
        at += count as usize;
    }
    true
}
pub unsafe fn write_all(file: u64, data: &[u8]) -> bool {
    data.chunks(1 << 20).all(|part| {
        let (mut at, mut count) = (0, 0);
        while at < part.len() {
            if WriteFile(file, part[at..].as_ptr(), (part.len() - at) as u32, &mut count, 0) == 0 || count == 0 {
                return false;
            }
            at += count as usize;
        }
        true
    })
}
/// Der andere Prozess hat fremde Daten gelesen, also gilt auch seine Antwort nur, wenn sie passt.
unsafe fn receive(read: u64, most: u32) -> Option<Opened> {
    let mut head = [0u8; 16];
    if !read_all(read, &mut head) {
        return None;
    }
    let [width, height, real_width, real_height] = core::array::from_fn(|i| u32::from_le_bytes([head[4 * i], head[4 * i + 1], head[4 * i + 2], head[4 * i + 3]]));
    let fits = |side: u32, most: u32| (1..=most).contains(&side);
    if !fits(width, most) || !fits(height, most) || !fits(real_width, MOST_SIDE) || !fits(real_height, MOST_SIDE) {
        return None;
    }
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(width as usize * height as usize).ok()?;
    let mut line = vec![0u8; 4 * width as usize];
    for _ in 0..height {
        if !read_all(read, &mut line) {
            return None;
        }
        // Das Durchsichtige ist drüben schon weiß geworden, hier deckt jeder Punkt.
        pixels.extend(line.chunks_exact(4).map(|four| u32::from_le_bytes([four[0], four[1], four[2], 255])));
    }
    Some(Opened { picture: Picture { width: width as i32, height: height as i32, pixels }, real: (real_width, real_height) })
}
/// Der andere Prozess: liest die Datei von der Eingabe und schreibt das Bild in die Ausgabe.
pub unsafe fn serve(side: u32) -> u32 {
    let (file, target, mut size) = (GetStdHandle(-10i32 as u32), GetStdHandle(-11i32 as u32), 0);
    if GetFileSizeEx(file, &mut size) == 0 || size > MOST_BYTES {
        return 1;
    }
    let mut data = vec![0u8; size as usize];
    if !read_all(file, &mut data) {
        return 1;
    }
    let found = match () {
        _ if jpeg::is_jpeg(&data) => jpeg::read_up_to(&data, MOST_SIDE),
        _ if webp::is_webp(&data) => webp::read_up_to(&data, MOST_SIDE),
        _ if avif::is_avif(&data) => avif::read_up_to(&data, MOST_SIDE),
        _ if tiff::is_tiff(&data) => tiff::read_up_to(&data, MOST_SIDE),
        _ => png::read_up_to(&data, MOST_SIDE),
    };
    let Some(found) = found.filter(|found| found.width > 0 && found.height > 0) else { return 1 };
    let table = head::profile(&data).and_then(|profile| color::Table::new(&profile));
    drop(data);
    let (wide, high, side) = (i64::from(found.width), i64::from(found.height), i64::from(side));
    let fit = |length: i64| if side == 0 { length } else { (length * side.min(wide.max(high)) / wide.max(high)).max(1) } as i32;
    let (width, height) = (fit(wide), fit(high));
    let real = [found.width as u32, found.height as u32];
    let mut pixels = if (width, height) == (found.width, found.height) {
        let mut pixels = found.pixels;
        // Durchsichtiges wird weiß, wie beim Verkleinern.
        pixels.iter_mut().for_each(|pixel| *pixel = mix(0xffffff, *pixel & 0xff_ffff, *pixel >> 24));
        pixels
    } else {
        grafik::cover(&found, width, height)
    };
    if let Some(table) = table {
        table.apply(&mut pixels);
    }
    let head: Vec<u8> = [width as u32, height as u32, real[0], real[1]].into_iter().flat_map(u32::to_le_bytes).collect();
    if !write_all(target, &head) {
        return 1;
    }
    let good = pixels.chunks(1 << 16).all(|part| write_all(target, &part.iter().flat_map(|pixel| pixel.to_le_bytes()).collect::<Vec<u8>>()));
    u32::from(!good)
}
