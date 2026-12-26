// SPDX-License-Identifier: GPL-3.0-or-later
//! Was aus fremden Bilddateien kommt, wertet nie das Fenster selbst aus, sondern ein eigener Prozess: `/entpacken SEITE` für ein Bild,
//! `/kopf` für Maße und Aufnahmezeit vieler Dateien nacheinander. Er bekommt nur zwei Handles, eines zum Lesen und eines für die Antwort.
//!
//! Sein Zugang darf nichts: Alle Gruppen und der Benutzer verbieten nur noch, und jeder Zugriff müsste zusätzlich „Niemand“ (S-1-0-0) erlaubt
//! sein. Damit öffnet er keine Datei, keinen Schlüssel der Registrierung, keine Verbindung ins Netz und keinen anderen Prozess. Weil so auch
//! keine Bibliothek zu laden wäre, trägt der erste Thread beim Start einen zweiten Zugang, der nur Sonderrechte und Stufe verliert. Den legt
//! er ab, bevor er das erste Byte liest, und prüft das. Erst danach meldet er sich bereit. Bleibt das aus, gibt es kein Bild.
//! Dazu begrenzt ein Job Speicher und Zeit, verbietet weitere Prozesse und hält ihn von Fenstern fern. Bricht ein kaputtes Bild ihn ab,
//! fehlt nur dieses Bild. Weil das Netz bei Windows weder nach Benutzer noch nach Einschränkungen fragt, stecken beide Zugänge außerdem in einem
//! AppContainer ohne jede Fähigkeit.
use alloc::{format, sync::Arc, vec, vec::Vec};
use client::{kernel32::*, ntdll::NtCreateLowBoxToken, Started, NO_HANDLE};
use core::{iter::once, mem::{size_of_val, take}, ptr::{null, null_mut}, sync::atomic::{AtomicU64, Ordering::SeqCst}};
use bilder::{tiff, webp};
use grafik::{jpeg, mix, png, png::Picture};
use mediathek::{avif, color, head::{self, Head}};
use papierkorb::ended;

/// So lange darf ein Bild dauern.
const PATIENCE: u64 = 60_000;
pub const MOST_BYTES: u64 = 256 << 20;
/// Größer wird kein Bild entpackt, weder breit noch hoch.
const MOST_SIDE: u32 = 16_384;
const MOST_MEMORY: u64 = 3 << 30;
/// So lange darf der Kopf einer Datei dauern, und so viel Speicher bekommt der Prozess dafür.
const HEAD_PATIENCE: u64 = 15_000;
const HEAD_MEMORY: u64 = 512 << 20;
/// Nach so vielen Dateien liest ein neuer Prozess weiter. Hat eine Datei ihn übernommen, sind höchstens so viele Angaben falsch.
const HEAD_TURNS: u32 = 50;
/// Das Erste, was der Prozess schreibt: Die Abschottung gilt.
const READY: &[u8; 8] = b"NyuZelle";

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetStdHandle(which: u32) -> u64;
    fn GetWindowsDirectoryW(buffer: *mut u16, size: u32) -> u32;
    fn InitializeProcThreadAttributeList(list: *mut nt::Word, count: u32, flags: u32, size: *mut u64) -> i32;
    fn UpdateProcThreadAttribute(list: *mut nt::Word, flags: u32, kind: u64, value: *const nt::Word, size: u64, old: u64, old_size: u64) -> i32;
    fn CreatePipe(read: *mut u64, write: *mut u64, security: *const [nt::Word; 3], size: u32) -> i32;
    fn SetHandleInformation(handle: u64, mask: u32, flags: u32) -> i32;
    fn CreateJobObjectW(security: u64, name: *const u16) -> u64;
    fn SetInformationJobObject(job: u64, class: u32, data: *const u8, size: u32) -> i32;
    fn TerminateJobObject(job: u64, code: u32) -> i32;
    fn ResumeThread(thread: u64) -> u32;
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
    fn DuplicateHandle(from: u64, handle: u64, to: u64, target: *mut u64, access: u32, inherit: i32, options: u32) -> i32;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn OpenProcessToken(process: u64, access: u32, token: *mut u64) -> i32;
    fn CreateRestrictedToken(token: u64, flags: u32, deny: u32, denied: *const [nt::Word; 2], drop: u32, dropped: u64, limit: u32,
        limiting: *const [nt::Word; 2], new: *mut u64) -> i32;
    fn GetTokenInformation(token: u64, class: u32, buffer: *mut u8, length: u32, needed: *mut u32) -> i32;
    fn DuplicateTokenEx(token: u64, access: u32, security: u64, level: u32, kind: u32, new: *mut u64) -> i32;
    fn SetThreadToken(thread: *const u64, token: u64) -> i32;
    fn RevertToSelf() -> i32;
    fn SetTokenInformation(token: u64, class: u32, buffer: *const u8, length: u32) -> i32;
    fn CreateProcessAsUserW(token: u64, name: *const u16, line: *mut u16, process: u64, thread: u64, inherit: i32, flags: u32, environment: u64,
        folder: *const u16, startup: *const u8, result: *mut Started) -> i32;
}
/// Hier kann der Start scheitern. Im Prüfbau merkt sich `probe`, welcher Schritt es zuerst war und was Windows dazu sagte. In der fertigen App
/// bleibt davon nur die Bedingung selbst.
#[cfg(not(feature = "pruefbau"))]
macro_rules! step {
    ($name:literal, $good:expr $(, $code:expr)?) => { $good };
}
#[cfg(feature = "pruefbau")]
macro_rules! step {
    ($name:literal, $good:expr) => { crate::probe::note($name, $good, None) };
    ($name:literal, $good:expr, $code:expr) => { crate::probe::note($name, $good, Some($code)) };
}
/// Damit endet ein Prozess, der zu lange brauchte. Im Prüfbau ist das WAIT_TIMEOUT, sonst sähe es aus wie ein gewöhnlicher Fehler.
const LATE: u32 = if cfg!(feature = "pruefbau") { 258 } else { 1 };

#[cfg(feature = "pruefbau")]
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetExitCodeProcess(process: u64, code: *mut u32) -> i32;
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
/// Ein Handle, das sich selbst schließt
struct Owned(u64);
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}
/// TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE, TOKEN_QUERY, TOKEN_ADJUST_DEFAULT
const TOKEN_ACCESS: u32 = 0x8b;
const TOKEN_USER: u32 = 1;
const TOKEN_GROUPS: u32 = 2;
const TOKEN_TYPE: u32 = 8;
const TOKEN_LIMITS: u32 = 11;
const TOKEN_LEVEL: u32 = 25;
const TOKEN_IS_CONTAINED: u32 = 29;
/// S-1-0-0, „Niemand“. Keine Zugriffsliste erlaubt ihm etwas.
const NOBODY: [u32; 3] = [0x101, 0, 0];
/// S-1-16-4096, die niedrige Stufe
const LOW: [u32; 3] = [0x101, 0x1000_0000, 0x1000];

/// S-1-15-2-…, der AppContainer. Die sieben Zahlen hinter der 2 sind beliebig: Es gibt kein Profil dazu, und niemand erlaubt ihm etwas.
const CONTAINER: [u32; 10] = [0x801, 0x0f00_0000, 2, 0x4675_794e, 0x6f74_6f66, 0x652f_2073, 0x6170_746e, 0x6e65_6b63, 0, 1];

unsafe fn ask(token: u64, class: u32) -> Option<Vec<u64>> {
    let mut size = 0;
    GetTokenInformation(token, class, null_mut(), 0, &mut size);
    let mut data = vec![0u64; (size as usize).div_ceil(8)];
    step!("GetTokenInformation", size > 0 && GetTokenInformation(token, class, data.as_mut_ptr().cast(), size, &mut size) != 0).then_some(data)
}
/// Ohne Sonderrechte, auf der niedrigen Stufe und mit diesen Einschränkungen
unsafe fn weaker(own: u64, denied: &[[nt::Word; 2]], limits: &[[nt::Word; 2]]) -> Option<Owned> {
    const NO_PRIVILEGES: u32 = 1;
    let mut new = 0;
    if !step!("CreateRestrictedToken", CreateRestrictedToken(own, NO_PRIVILEGES, denied.len() as u32, denied.as_ptr(), 0, 0, limits.len() as u32, limits.as_ptr(), &mut new) != 0) {
        return None;
    }
    let new = Owned(new);
    // TOKEN_MANDATORY_LABEL
    let label = [LOW.as_ptr() as u64, 0x20];
    step!("SetTokenInformation, niedrige Stufe", SetTokenInformation(new.0, TOKEN_LEVEL, label.as_ptr().cast(), 16) != 0).then_some(new)
}
/// Derselbe Zugang in einem AppContainer ohne jede Fähigkeit. Das Netz fragt bei Windows nicht nach Benutzer und Einschränkungen, nur danach.
unsafe fn contained(token: Owned) -> Option<Owned> {
    let mut new = 0;
    let status = NtCreateLowBoxToken(&mut new, token.0, TOKEN_ACCESS, &nt::Attributes::unnamed(false), CONTAINER.as_ptr().cast(), 0, null(), 0, null());
    step!("NtCreateLowBoxToken", status == nt::Status::SUCCESS, status.0).then(|| Owned(new))
}
/// Der Zugang des Prozesses, der nichts darf, und der, mit dem sein erster Thread die Bibliotheken lädt
unsafe fn tokens() -> Option<(Owned, Owned)> {
    let mut own = 0;
    if !step!("OpenProcessToken", OpenProcessToken(u64::MAX, TOKEN_ACCESS, &mut own) != 0) {
        return None;
    }
    let own = Owned(own);
    let (user, groups) = (ask(own.0, TOKEN_USER)?, ask(own.0, TOKEN_GROUPS)?);
    // Die Stufe steht auch unter den Gruppen, ist aber keine. Was schon jetzt nur verbietet, kann nichts erlauben.
    const LEVEL: u64 = 0x20;
    const DENY_ONLY: u64 = 0x10;
    const LOGON: u64 = 0xc000_0000;
    let list = |without: u64, logon: bool| -> Vec<[nt::Word; 2]> {
        let groups = groups[1..].chunks_exact(2).take(groups[0] as u32 as usize);
        once(user[0]).chain(groups.filter(|group| group[1] & without == 0 && (logon || group[1] & LOGON != LOGON)).map(|group| group[0])).map(|sid| [sid, 0]).collect()
    };
    let main = weaker(own.0, &list(LEVEL, false), &[[NOBODY.as_ptr() as nt::Word, 0]]).and_then(|token| contained(token))?;
    // Einen Zugang ohne Einschränkungen lässt Windows einen eingeschränkten Prozess nicht tragen. Diese hier nennen genau das, was er
    // ohnehin ist, und nehmen ihm deshalb nichts.
    let first = weaker(own.0, &[], &list(LEVEL | DENY_ONLY, true)).and_then(|token| contained(token))?;
    let mut mask = 0;
    // TOKEN_IMPERSONATE und TOKEN_QUERY, SecurityImpersonation, TokenImpersonation
    step!("DuplicateTokenEx", DuplicateTokenEx(first.0, 0xc, 0, 2, 2, &mut mask) != 0).then(|| (main, Owned(mask)))
}
/// Legt den Zugang vom Start ab und sieht nach, ob ab jetzt wirklich der gilt, der nichts darf.
unsafe fn lock() -> bool {
    // Der Zugang, der für diesen Thread gerade zählt. Öffnen darf er ihn nicht mehr.
    const EFFECTIVE: u64 = -6i64 as u64;
    const PRIMARY: u32 = 1;
    let is = |sid: u64, wanted: [u32; 3]| sid != 0 && (sid as *const [u32; 3]).read_unaligned() == wanted;
    step!("RevertToSelf", RevertToSelf() != 0)
        && step!("Umschalten: Zugang des Prozesses gilt", ask(EFFECTIVE, TOKEN_TYPE).is_some_and(|kind| kind[0] as u32 == PRIMARY))
        && step!("Umschalten: nur „Niemand“ erlaubt", ask(EFFECTIVE, TOKEN_LIMITS).is_some_and(|limits| limits[0] as u32 == 1 && is(limits[1], NOBODY)))
        && step!("Umschalten: im AppContainer", ask(EFFECTIVE, TOKEN_IS_CONTAINED).is_some_and(|contained| contained[0] as u32 == 1))
        && step!("Umschalten: niedrige Stufe", ask(EFFECTIVE, TOKEN_LEVEL).is_some_and(|level| is(level[0], LOW)))
}
unsafe fn job(memory: u64) -> Option<Owned> {
    let job = CreateJobObjectW(0, null());
    let mut limits = [0u64; 18];
    // Ein Prozess, begrenzter Speicher, kein Fenster beim Absturz, endet mit dem Job
    (limits[2], limits[5], limits[14]) = (0x8 | 0x100 | 0x400 | 0x2000, 1, memory);
    let screen = 0xffu32;
    if !step!("CreateJobObjectW", job != 0) {
        return None;
    }
    let job = Owned(job);
    (step!("SetInformationJobObject, Grenzen", SetInformationJobObject(job.0, 9, limits.as_ptr().cast(), size_of_val(&limits) as u32) != 0)
        && step!("SetInformationJobObject, Fenster", SetInformationJobObject(job.0, 4, (&raw const screen).cast(), 4) != 0)).then_some(job)
}
/// Beendet den Prozess, wenn er `patience` Millisekunden zu lange braucht. Damit enden auch Lesen und Schreiben hier. Das Ergebnis sagt,
/// seit wann auf ihn gewartet wird, 0 = gerade nicht. Lässt sich die Grenze nicht setzen, darf niemand auf eine Antwort warten.
unsafe fn limit(cell: &Cell, patience: u64) -> Option<Arc<AtomicU64>> {
    let copy = |handle: &Owned| {
        let mut new = 0;
        step!("DuplicateHandle für die Zeitgrenze", DuplicateHandle(u64::MAX, handle.0, u64::MAX, &mut new, 0, 0, 2) != 0).then(|| Owned(new))
    };
    let (job, process, since) = (copy(&cell.job)?, copy(&cell.process)?, Arc::new(AtomicU64::new(GetTickCount64())));
    let seen = since.clone();
    let started = crate::work::try_spawn(move || {
        // Ganz herein damit: Sonst kommen nur die beiden Zahlen mit, und die Handles sind schon zu.
        let (job, process) = (job, process);
        // WAIT_TIMEOUT
        while WaitForSingleObject(process.0, 500) == 258 {
            let since = seen.load(SeqCst);
            if since != 0 && GetTickCount64() > since + patience {
                break;
            }
        }
        // Ist er schon zu Ende, trifft das niemanden mehr.
        TerminateJobObject(job.0, LATE);
    });
    step!("CreateThread für die Zeitgrenze", started.is_ok()).then_some(since)
}
/// Ein abgeschotteter Prozess. Er endet spätestens, wenn niemand mehr mit ihm spricht.
struct Cell {
    job: Owned,
    process: Owned,
}
impl Drop for Cell {
    fn drop(&mut self) {
        unsafe { TerminateJobObject(self.job.0, 1) };
    }
}
/// Eine Leitung: hier kommt heraus, was dort hineingeht.
unsafe fn pipe() -> Option<(Owned, Owned)> {
    let (mut read, mut write) = (0, 0);
    step!("CreatePipe", CreatePipe(&mut read, &mut write, null(), 1 << 16) != 0).then(|| (Owned(read), Owned(write)))
}
/// Startet dieses Programm abgeschottet mit `order`. Von hier bekommt es nur diese beiden Handles. Ob die Abschottung gilt, sagt erst `is_ready`.
unsafe fn start(order: &str, input: &Owned, output: &Owned, memory: u64) -> Option<Cell> {
    let (mut program, mut folder) = ([0u16; 1024], [0u16; 264]);
    GetModuleFileNameW(0, program.as_mut_ptr(), 1023);
    // Sein Arbeitsordner bleibt offen, solange er läuft. Der von „Fotos“ selbst kann auf einem Stick liegen.
    GetWindowsDirectoryW(folder.as_mut_ptr(), 260);
    let ((main, mask), job) = (tokens()?, job(memory)?);
    let (handles, jobs) = ([input.0, output.0], [job.0]);
    let (mut list, mut size) = ([0 as nt::Word; 32], 256);
    // PROC_THREAD_ATTRIBUTE_HANDLE_LIST und PROC_THREAD_ATTRIBUTE_JOB_LIST: Er entsteht gleich im Job. Endet „Fotos“ genau jetzt, endet er mit.
    if !step!("InitializeProcThreadAttributeList", InitializeProcThreadAttributeList(list.as_mut_ptr(), 2, 0, &mut size) != 0)
        || !step!("UpdateProcThreadAttribute, Handles", UpdateProcThreadAttribute(list.as_mut_ptr(), 0, 0x2_0002, handles.as_ptr(), size_of_val(&handles) as u64, 0, 0) != 0)
        || !step!("UpdateProcThreadAttribute, Job", UpdateProcThreadAttribute(list.as_mut_ptr(), 0, 0x2_000d, jobs.as_ptr(), size_of_val(&jobs) as u64, 0, 0) != 0)
        || !step!("SetHandleInformation", handles.iter().all(|&handle| SetHandleInformation(handle, 1, 1) != 0)) {
        return None;
    }
    let mut line = gui::wide(&format!("Fotos {order}"));
    // STARTUPINFOEXW mit STARTF_USESTDHANDLES
    let (mut info, mut result) = ([0u64; 14], Started::default());
    (info[0], info[7], info[10], info[11], info[13]) = (112, 0x100 << 32, input.0, output.0, list.as_ptr() as u64);
    // CREATE_SUSPENDED, BELOW_NORMAL_PRIORITY_CLASS, EXTENDED_STARTUPINFO_PRESENT, CREATE_NO_WINDOW: Er läuft erst, wenn die Grenzen gelten.
    if !step!("CreateProcessAsUserW", CreateProcessAsUserW(main.0, program.as_ptr(), line.as_mut_ptr(), 0, 0, 1, 0x0808_4004, 0, folder.as_ptr(), info.as_ptr().cast(), &mut result) != 0) {
        return None;
    }
    let (cell, thread) = (Cell { job, process: Owned(result.process) }, Owned(result.thread));
    (step!("SetThreadToken", SetThreadToken(&thread.0, mask.0) != 0) && step!("ResumeThread", ResumeThread(thread.0) != u32::MAX)).then_some(cell)
}
/// Wartet, bis der andere Prozess sich abgeschottet hat. Endet er vorher, war es nichts.
unsafe fn is_ready(read: &Owned) -> bool {
    let mut mark = [0u8; READY.len()];
    read_all(read.0, &mut mark) && mark == *READY
}
/// Entpackt ein Bild so klein, dass es in dieses Quadrat passt, mit 0 in voller Größe.
pub unsafe fn open(path: &[u16], side: u32) -> Result<Opened, Error> {
    decode(CreateFileW(ended(path).as_ptr(), 0x8000_0000, 7, 0, 3, 0, 0), side)
}
/// Dasselbe mit einer schon offenen Datei, die danach zu ist
pub unsafe fn decode(file: u64, side: u32) -> Result<Opened, Error> {
    if file == NO_HANDLE {
        return Err(Error::Away);
    }
    let file = Owned(file);
    let (read, write) = pipe().ok_or(Error::Away)?;
    let cell = start(&format!("/entpacken {side}"), &file, &write, MOST_MEMORY).ok_or(Error::Away)?;
    // Sonst endet das Lesen nicht, wenn der andere Prozess endet.
    drop((file, write));
    // Ohne Grenze und Abschottung kein Bild. Über die Datei sagt das nichts.
    if limit(&cell, PATIENCE).is_none() || !is_ready(&read) {
        return Err(Error::Away);
    }
    receive(read.0, if side == 0 { MOST_SIDE } else { side }).ok_or(Error::Broken)
}

/// Liest Maße und Aufnahmezeit vieler Dateien nacheinander, ohne für jede einen Prozess zu starten.
#[derive(Default)]
pub struct Reader(Option<Line>);
/// Der Prozess dazu, mit einer Leitung hin und einer zurück
struct Line {
    _cell: Cell,
    to: Owned,
    from: Owned,
    count: u32,
    /// Seit wann auf ihn gewartet wird, 0 = gerade nicht
    since: Arc<AtomicU64>,
}
impl Reader {
    /// `data` ist die Datei oder ihr Anfang. `Error::Away`, wenn es gerade keinen abgeschotteten Prozess gibt: Über die Datei sagt das nichts.
    pub unsafe fn read(&mut self, data: &[u8]) -> Result<Option<Head>, Error> {
        let mut line = match take(&mut self.0).filter(|line| line.count < HEAD_TURNS) {
            Some(line) => line,
            None => Line::start().ok_or(Error::Away)?,
        };
        // Stürzt er ab oder braucht zu lange, gilt das nur für diese Datei. Die nächste bekommt einen neuen.
        let Some(head) = line.read(data) else { return Ok(None) };
        self.0 = Some(line);
        Ok(head)
    }
}
impl Line {
    unsafe fn start() -> Option<Self> {
        let ((input, to), (from, output)) = (pipe()?, pipe()?);
        let cell = start("/kopf", &input, &output, HEAD_MEMORY)?;
        drop((input, output));
        let since = limit(&cell, HEAD_PATIENCE)?;
        let good = is_ready(&from);
        since.store(0, SeqCst);
        good.then_some(Line { _cell: cell, to, from, count: 0, since })
    }
    /// `None`, wenn mit dem Prozess nichts mehr anzufangen ist
    unsafe fn read(&mut self, data: &[u8]) -> Option<Option<Head>> {
        self.count += 1;
        let order: Vec<u8> = [self.count, data.len() as u32].into_iter().flat_map(u32::to_le_bytes).collect();
        let mut answer = [0u8; head::ANSWER];
        self.since.store(GetTickCount64(), SeqCst);
        let good = write_all(self.to.0, &order) && write_all(self.to.0, data) && read_all(self.from.0, &mut answer);
        self.since.store(0, SeqCst);
        if good { head::check(&answer, self.count) } else { None }
    }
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
/// Für `probe`: startet `order` abgeschottet mit dieser Datei. Liefert, was der Prozess vor und nach dem Umschalten schreibt, oder an welchem
/// Schritt es scheiterte, mit dem Fehler von Windows und dem Endcode.
#[cfg(feature = "pruefbau")]
pub unsafe fn listen(order: &str, path: &str) -> alloc::string::String {
    use alloc::string::String;
    let begin = GetTickCount64();
    let launch = || {
        let file = CreateFileW(gui::wide(path).as_ptr(), 0x8000_0000, 7, 0, 3, 0, 0);
        if !step!("Datei für den Prozess öffnen", file != NO_HANDLE) {
            return None;
        }
        let (file, (read, write)) = (Owned(file), pipe()?);
        let cell = start(order, &file, &write, MOST_MEMORY)?;
        drop((file, write));
        limit(&cell, PATIENCE)?;
        Some((cell, read))
    };
    let Some((cell, read)) = launch() else { return format!("Start misslungen\n{}\n", crate::probe::noted()) };
    let (mut all, mut byte) = (Vec::new(), [0]);
    while read_all(read.0, &mut byte) {
        all.push(byte[0]);
    }
    let mut code = 0;
    // Die Leitung ist zu, also endet er gerade.
    WaitForSingleObject(cell.process.0, 5000);
    GetExitCodeProcess(cell.process.0, &mut code);
    let text = |part: &[u8]| String::from_utf8_lossy(part).into_owned();
    let mark = all.windows(READY.len()).position(|part| part == READY);
    let (before, after) = mark.map_or((&all[..], None), |at| (&all[..at], Some(&all[at + READY.len()..])));
    let mut report = text(before);
    if let Some(after) = after {
        report += &format!("\nNach dem Umschalten\n{}", text(after));
    }
    let why = match code {
        0 if after.is_some() => return report,
        LATE => format!("Zeitgrenze von {} s, von außen beendet", PATIENCE / 1000),
        // STILL_ACTIVE
        259 => "läuft noch".into(),
        0xc000_0000.. => "Absturz oder beim Laden gescheitert, NTSTATUS".into(),
        _ => "selbst beendet".into(),
    };
    let at = if after.is_some() { "nach dem Umschalten" } else if all.is_empty() { "vor der ersten eigenen Zeile, also beim Laden" } else { "vor dem Umschalten, beim letzten Schritt oben" };
    report + &format!("\nPrüfung misslungen: {at}\nEndcode {code:#x} ({why}) nach {} ms\n", GetTickCount64() - begin)
}
/// Für `probe`: Der abgeschottete Prozess schreibt das sofort, damit auch zu sehen ist, wo er stehen blieb.
#[cfg(feature = "pruefbau")]
pub unsafe fn tell(text: &str) {
    write_all(GetStdHandle(-11i32 as u32), text.as_bytes());
}
/// Für `probe`: schottet diesen Prozess ab wie `run` und macht dann `work`.
#[cfg(feature = "pruefbau")]
pub unsafe fn enter(work: impl FnOnce()) -> Option<()> {
    if !lock() {
        tell(&format!("Umschalten misslungen\n{}\n", crate::probe::noted()));
        return None;
    }
    write_all(GetStdHandle(-11i32 as u32), READY).then(work)
}
/// Der andere Prozess, wenn diese Befehlszeile ihn meint. Liefert, womit er endet.
pub unsafe fn run(line: &str) -> Option<u32> {
    let side = line.strip_prefix("/entpacken ").map(|side| side.trim().parse().unwrap_or(256));
    if side.is_none() && line != "/kopf" {
        return None;
    }
    let (from, to) = (GetStdHandle(-10i32 as u32), GetStdHandle(-11i32 as u32));
    if !lock() || !write_all(to, READY) {
        return Some(1);
    }
    Some(match side {
        Some(side) => unpack(from, to, side),
        None => heads(from, to),
    })
}
/// Bekommt je Datei Nummer, Länge und Inhalt und antwortet jedes Mal gleich lang.
unsafe fn heads(from: u64, to: u64) -> u32 {
    let mut data = Vec::new();
    loop {
        let mut order = [0u8; 8];
        if !read_all(from, &mut order) {
            return 0; // Es kommt nichts mehr.
        }
        let [number, size] = [0, 4].map(|at| u32::from_le_bytes([order[at], order[at + 1], order[at + 2], order[at + 3]]));
        data.clear();
        if size as usize > head::MOST_WHOLE || data.try_reserve_exact(size as usize).is_err() {
            return 1;
        }
        data.resize(size as usize, 0);
        if !read_all(from, &mut data) {
            return 1;
        }
        #[cfg(feature = "pruefbau")]
        crate::probe::misbehave(&data, to);
        if !write_all(to, &head::answer(number, head::read(&data))) {
            return 1;
        }
    }
}
/// Liest ein Bild und schreibt es entpackt in die Antwort.
unsafe fn unpack(file: u64, target: u64, side: u32) -> u32 {
    let mut size = 0;
    if GetFileSizeEx(file, &mut size) == 0 || size > MOST_BYTES {
        return 1;
    }
    let mut data = vec![0u8; size as usize];
    if !read_all(file, &mut data) {
        return 1;
    }
    let mut real = None;
    let found = match () {
        // Kleiner entpackt es viel schneller. Die wahre Größe kommt dann extra.
        _ if jpeg::is_jpeg(&data) => jpeg::read_at_least(&data, MOST_SIDE, if side == 0 { MOST_SIDE } else { side }).map(|(found, size)| {
            real = Some(size);
            found
        }),
        _ if webp::is_webp(&data) => webp::read_up_to(&data, MOST_SIDE),
        _ if avif::is_avif(&data) => avif::read_up_to(&data, MOST_SIDE),
        _ if tiff::is_tiff(&data) => tiff::read_up_to(&data, MOST_SIDE),
        _ => png::read_up_to(&data, MOST_SIDE),
    };
    let Some(found) = found.filter(|found| found.width > 0 && found.height > 0) else { return 1 };
    let table = head::profile(&data).and_then(|profile| color::Table::new(&profile));
    drop(data);
    let real = real.unwrap_or((found.width as u32, found.height as u32));
    let (wide, high, side) = (i64::from(real.0), i64::from(real.1), i64::from(side));
    let fit = |length: i64| if side == 0 { length } else { (length * side.min(wide.max(high)) / wide.max(high)).max(1) } as i32;
    let (width, height) = (fit(wide), fit(high));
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
    let head: Vec<u8> = [width as u32, height as u32, real.0, real.1].into_iter().flat_map(u32::to_le_bytes).collect();
    if !write_all(target, &head) {
        return 1;
    }
    let good = pixels.chunks(1 << 16).all(|part| write_all(target, &part.iter().flat_map(|pixel| pixel.to_le_bytes()).collect::<Vec<u8>>()));
    u32::from(!good)
}
