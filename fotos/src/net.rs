// SPDX-License-Identifier: GPL-3.0-or-later
//! Die einzige Stelle mit Netz. Gefragt wird nur, was `mediathek::immich::Way` kennt, und nur bei der eingetragenen Adresse. Verschlüsselung und
//! Zertifikate prüft Windows, ein schlechtes Zertifikat beendet die Anfrage. Weiterleitungen nimmt hier niemand mit: Der Schlüssel ginge mit.
use alloc::{format, sync::Arc, vec::Vec};
use crate::late::late;
use client::{kernel32::{CloseHandle, GetTickCount64}, last_error};
use core::{cell::UnsafeCell, ptr::{null, null_mut}, sync::atomic::{AtomicU32, Ordering::SeqCst}};
use gui::wide;
use mediathek::immich::{is_too_slow, wipe, Address, Fail, Net, Secret, Verb, Way};

late! { "winhttp.dll";
    fn WinHttpOpen(agent: *const u16, access: u32, proxy: *const u16, bypass: *const u16, flags: u32) -> u64;
    fn WinHttpConnect(session: u64, server: *const u16, port: u16, none: u32) -> u64;
    fn WinHttpOpenRequest(line: u64, verb: *const u16, path: *const u16, version: *const u16, from: *const u16, types: *const *const u16, flags: u32) -> u64;
    fn WinHttpSetOption(handle: u64, option: u32, value: *const u32, size: u32) -> i32;
    fn WinHttpSetStatusCallback(session: u64, told: usize, which: u32, none: usize) -> usize;
    fn WinHttpSetTimeouts(handle: u64, find: i32, connect: i32, send: i32, receive: i32) -> i32;
    fn WinHttpSendRequest(request: u64, heads: *const u16, long: u32, body: *const u8, size: u32, whole: u32, context: usize) -> i32;
    fn WinHttpReceiveResponse(request: u64, none: u64) -> i32;
    fn WinHttpQueryHeaders(request: u64, what: u32, name: *const u16, value: *mut u32, size: *mut u32, index: *mut u32) -> i32;
    fn WinHttpQueryDataAvailable(request: u64, size: *mut u32) -> i32;
    fn WinHttpReadData(request: u64, data: *mut u8, size: u32, read: *mut u32) -> i32;
    fn WinHttpCloseHandle(handle: u64) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateEventW(security: u64, manual: i32, set: i32, name: *const u16) -> u64;
    fn SetEvent(event: u64) -> i32;
    fn WaitForMultipleObjects(count: u32, all: *const nt::Word, every: i32, time: u32) -> u32;
}
/// Länger wartet niemand auf einen einzelnen Schritt, auch wenn sich Windows nie meldet. Seine eigenen Zeitgrenzen sind kürzer.
const PATIENCE: u32 = 120_000;
struct Owned(u64);
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe { WinHttpCloseHandle(self.0) };
    }
}
struct Event(u64);
impl Event {
    /// `stays` = einmal gesetzt, bleibt es gesetzt.
    fn new(stays: bool) -> Result<Self, Fail> {
        let event = unsafe { CreateEventW(0, i32::from(stays), 0, null()) };
        if event == 0 { Err(Fail::Away) } else { Ok(Self(event)) }
    }
}
impl Drop for Event {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}
/// Eine laufende Anfrage. Windows liest und schreibt hier noch, nachdem sie abgebrochen ist. Deshalb gehört sie auch ihm, bis es meldet, dass
/// der Handle geschlossen ist.
struct Asked {
    /// Der letzte Schritt ist fertig, mit diesem Fehler (0 = gut) und so vielen Bytes.
    done: Event,
    error: AtomicU32,
    size: AtomicU32,
    heads: Vec<u16>,
    body: Vec<u8>,
    part: UnsafeCell<Vec<u8>>,
}
impl Drop for Asked {
    fn drop(&mut self) {
        wipe(&mut self.heads);
    }
}
/// WINHTTP_STATUS_CALLBACK. Läuft in Threads von Windows.
#[bridge::callback]
unsafe extern "system" fn told(_: u64, context: u64, what: u32, info: u64, size: u32) {
    let asked = context as *const Asked;
    if asked.is_null() {
        return;
    }
    let (error, size) = match what {
        // HANDLE_CLOSING: Danach kommt nichts mehr.
        0x800 => return drop(Arc::from_raw(asked)),
        // REQUEST_ERROR mit WINHTTP_ASYNC_RESULT, der Fehler steht hinter einem Zeiger
        0x20_0000 => ((info as *const usize).add(1).cast::<u32>().read(), 0),
        // DATA_AVAILABLE
        0x4_0000 => (0, (info as *const u32).read()),
        // SENDREQUEST_COMPLETE, HEADERS_AVAILABLE und READ_COMPLETE
        0x40_0000 | 0x2_0000 | 0x8_0000 => (0, size),
        _ => return,
    };
    (*asked).error.store(error, SeqCst);
    (*asked).size.store(size, SeqCst);
    SetEvent((*asked).done.0);
}
/// Die Verbindung zu einem Server. Mehrere Threads dürfen sie zugleich benutzen, Windows hält die Leitungen dann offen.
pub struct Line {
    // Die Reihenfolge zählt: erst die Leitung schließen, dann die Sitzung.
    server: Owned,
    _session: Owned,
    address: Address,
    key: Option<Secret>,
    stopped: Event,
}
unsafe fn set(handle: u64, option: u32, value: u32) -> bool {
    WinHttpSetOption(handle, option, &value, 4) != 0
}
/// Was ein Fehler von Windows für den Nutzer bedeutet
fn failed(error: u32) -> Fail {
    match error {
        // Das Zertifikat passt nicht, oder der Server will selbst eines sehen.
        12175 | 12044 | 12037 | 12038 | 12045 | 12169 | 12170 => Fail::Certificate,
        12152 => Fail::Strange,
        12005 | 12006 => Fail::Address,
        12017 => Fail::Stopped,
        _ => Fail::Away,
    }
}
impl Line {
    /// Ohne Schlüssel geht nur, was keinen braucht.
    pub fn new(address: Address, key: Option<Secret>) -> Result<Self, Fail> {
        unsafe {
            let agent = wide("NyuPhotos");
            // 4 = der Weg ins Netz, den Windows selbst findet. Das kennt es erst seit 8.1. Unverschlüsselt geht es nur geradewegs zum Server (1),
            // sonst läse ein Proxy den Schlüssel mit.
            let ways: &[u32] = if address.secure { &[4, 0] } else { &[1] };
            let session = ways.iter().map(|&access| WinHttpOpen(agent.as_ptr(), access, null(), null(), 0x1000_0000)).find(|&session| session != 0).ok_or_else(|| failed(last_error()))?;
            let session = Owned(session);
            // Von jeder Anfrage: jeder fertige Schritt (0x7e0000) und das Schließen (0xc00). -1 heißt, dass sich nie etwas melden würde.
            if WinHttpSetStatusCallback(session.0, told as *const () as usize, 0x7e_0c00, 0) == usize::MAX {
                return Err(Fail::Away);
            }
            // Nur TLS 1.2 und 1.3. Ein Windows ohne 1.3 lehnt beides zusammen ab.
            if !set(session.0, 84, 0x2800) {
                set(session.0, 84, 0x800);
            }
            // Gepackte Antworten. Geht das nicht, kommen sie eben ungepackt.
            set(session.0, 118, 3);
            // Auch die Köpfe der Antwort müssen in dieser Zeit ganz da sein.
            set(session.0, 7, 30_000);
            if WinHttpSetTimeouts(session.0, 10_000, 10_000, 20_000, 30_000) == 0 {
                return Err(failed(last_error()));
            }
            let server = WinHttpConnect(session.0, wide(&address.host).as_ptr(), address.port, 0);
            if server == 0 {
                return Err(Fail::Address);
            }
            Ok(Self { server: Owned(server), _session: session, address, key, stopped: Event::new(true)? })
        }
    }
    /// Was noch läuft, endet sofort mit `Fail::Stopped`, auch mitten im Warten auf den Server.
    pub fn stop(&self) {
        unsafe { SetEvent(self.stopped.0) };
    }
    /// Wartet, bis der angefangene Schritt fertig ist, und liefert, wie viele Bytes er brachte.
    unsafe fn wait(&self, asked: &Asked, started: i32) -> Result<u32, Fail> {
        if started == 0 {
            return Err(failed(last_error()));
        }
        // Ist beides so weit, gilt das erste.
        match WaitForMultipleObjects(2, [self.stopped.0 as nt::Word, asked.done.0 as nt::Word].as_ptr(), 0, PATIENCE) {
            0 => Err(Fail::Stopped),
            1 => match asked.error.load(SeqCst) {
                0 => Ok(asked.size.load(SeqCst)),
                error => Err(failed(error)),
            },
            _ => Err(Fail::Away),
        }
    }
    unsafe fn run(&self, way: &Way) -> Result<Vec<u8>, Fail> {
        if WaitForMultipleObjects(1, &(self.stopped.0 as nt::Word), 0, 0) == 0 {
            return Err(Fail::Stopped);
        }
        let key = match &self.key {
            _ if !way.needs_key() => None,
            None => return Err(Fail::Key),
            key => key.as_ref(),
        };
        let (verb, path) = (wide(match way.verb() { Verb::Get => "GET", Verb::Search => "POST" }), wide(&format!("{}{}", self.address.path, way.path())));
        let request = WinHttpOpenRequest(self.server.0, verb.as_ptr(), path.as_ptr(), null(), null(), null(), if self.address.secure { 0x80_0000 } else { 0 });
        if request == 0 {
            return Err(failed(last_error()));
        }
        let request = Owned(request);
        // Weiterleitungen aus. Ohne das geht keine Anfrage hinaus.
        if !set(request.0, 88, 0) {
            return Err(Fail::Away);
        }
        // Keine Cookies, keine Weiterleitungen, keine Anmeldung mit dem Windows-Konto
        if !set(request.0, 63, 7) {
            return Err(Fail::Away);
        }
        // Fragt der Server nach einem Zertifikat des Nutzers, bekommt er keines.
        WinHttpSetOption(request.0, 47, null(), 0);
        let body: Vec<u8> = way.body().unwrap_or_default().into();
        // Gleich groß genug, damit beim Wachsen keine Kopie des Schlüssels liegen bleibt
        let mut heads: Vec<u16> = Vec::with_capacity(512);
        if !body.is_empty() {
            heads.extend("Content-Type: application/json\r\n".encode_utf16());
        }
        if let Some(key) = key {
            heads.extend("x-api-key: ".encode_utf16());
            heads.extend(key.bytes().iter().map(|&byte| u16::from(byte)));
            heads.extend("\r\n".encode_utf16());
        }
        let asked = Arc::new(Asked { done: Event::new(false)?, error: AtomicU32::new(0), size: AtomicU32::new(0), heads, body, part: UnsafeCell::new(alloc::vec![0; 1 << 16]) });
        // Ab hier hält auch Windows die Anfrage fest, bis `told` vom Schließen erfährt.
        let context = Arc::into_raw(asked.clone()) as usize;
        if WinHttpSetOption(request.0, 45, (&raw const context).cast(), size_of::<usize>() as u32) == 0 {
            drop(Arc::from_raw(context as *const Asked));
            return Err(Fail::Away);
        }
        let (heads, size) = (&asked.heads, asked.body.len() as u32);
        self.wait(&asked, WinHttpSendRequest(request.0, if heads.is_empty() { null() } else { heads.as_ptr() }, heads.len() as u32, asked.body.as_ptr(), size, size, context))?;
        self.wait(&asked, WinHttpReceiveResponse(request.0, 0))?;
        let (mut status, mut size) = (0, 4);
        if WinHttpQueryHeaders(request.0, 19 | 0x2000_0000, null(), &mut status, &mut size, null_mut()) == 0 {
            return Err(Fail::Strange);
        }
        if let Some(fail) = Fail::of(status) {
            return Err(fail);
        }
        let mut data = Vec::new();
        let start = GetTickCount64();
        loop {
            if is_too_slow(GetTickCount64() - start, data.len()) {
                return Err(Fail::Away);
            }
            // Ein Lesen wartet sonst, bis der ganze Puffer voll ist. Ob es zu Ende ist, sagt erst das Lesen.
            let part = (*asked.part.get()).as_mut_ptr();
            let ready = self.wait(&asked, WinHttpQueryDataAvailable(request.0, null_mut()))?;
            let read = self.wait(&asked, WinHttpReadData(request.0, part, ready.clamp(1, 1 << 16), null_mut()))?;
            // Bis zum nächsten Lesen schreibt Windows hier nicht mehr hinein.
            let part = core::slice::from_raw_parts(part, read as usize);
            if part.is_empty() {
                return Ok(data);
            }
            if data.len() + part.len() > way.most() || data.try_reserve(part.len()).is_err() {
                return Err(Fail::Answer);
            }
            data.extend_from_slice(part);
        }
    }
}
impl Net for &Line {
    fn ask(&mut self, way: &Way) -> Result<Vec<u8>, Fail> {
        unsafe { self.run(way) }
    }
}
/// Prüft Adresse, Fassung und Schlüssel. `Fail::Plain`: Dort antwortet Immich, aber nur unverschlüsselt. Der Schlüssel ging dann nicht hinaus.
pub fn connect(address: &Address, key: &Secret) -> Result<Line, Fail> {
    let hello = |line: &Line| {
        let mut net = line;
        let mut ask = |way| net.ask(&way).map_err(Fail::before_key);
        mediathek::immich::check_server(&ask(Way::Ping)?, &ask(Way::Version)?)
    };
    let line = Line::new(address.clone(), Some(key.clone()))?;
    if let Err(fail) = hello(&line) {
        let open = address.plain();
        // Ein schlechtes Zertifikat bleibt eines, dafür wird nichts Unverschlüsseltes angeboten. Antwortet Immich aber auf demselben Anschluss
        // ohne Verschlüsselung, dann gab es dort nie ein Zertifikat. Welchen Fehler Windows dann meldet, ist nicht festgelegt.
        let ask = address.secure && match fail {
            Fail::Away | Fail::Strange | Fail::Answer | Fail::Missing => true,
            Fail::Certificate => open.port == address.port,
            _ => false,
        };
        let plain = ask && Line::new(open, None).is_ok_and(|line| hello(&line).is_ok());
        return Err(if plain { Fail::Plain } else { fail });
    }
    mediathek::immich::check_rights(&(&line).ask(&Way::Me)?)?;
    Ok(line)
}
/// Findet dieser Server Bilder nach dem Inhalt?
pub fn can_look(line: &Line) -> bool {
    let mut net = line;
    net.ask(&Way::Features).is_ok_and(|data| mediathek::immich::can_look(&data))
}
