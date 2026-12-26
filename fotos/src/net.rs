// SPDX-License-Identifier: GPL-3.0-or-later
//! Die einzige Stelle mit Netz. Gefragt wird nur, was `mediathek::immich::Way` kennt, und nur bei der eingetragenen Adresse. Verschlüsselung und
//! Zertifikate prüft Windows, ein schlechtes Zertifikat beendet die Anfrage. Weiterleitungen nimmt hier niemand mit: Der Schlüssel ginge mit.
use alloc::{format, vec::Vec};
use client::{kernel32::GetTickCount64, last_error};
use core::{ptr::{null, null_mut}, sync::atomic::{AtomicBool, Ordering::SeqCst}};
use gui::wide;
use mediathek::immich::{is_too_slow, wipe, Address, Fail, Net, Secret, Verb, Way};

#[bridge::import]
#[link(name = "winhttp", kind = "raw-dylib")]
extern "system" {
    fn WinHttpOpen(agent: *const u16, access: u32, proxy: *const u16, bypass: *const u16, flags: u32) -> u64;
    fn WinHttpConnect(session: u64, server: *const u16, port: u16, _: u32) -> u64;
    fn WinHttpOpenRequest(line: u64, verb: *const u16, path: *const u16, version: *const u16, from: *const u16, types: *const *const u16, flags: u32) -> u64;
    fn WinHttpSetOption(handle: u64, option: u32, value: *const u32, size: u32) -> i32;
    fn WinHttpSetTimeouts(handle: u64, find: i32, connect: i32, send: i32, receive: i32) -> i32;
    fn WinHttpSendRequest(request: u64, heads: *const u16, long: u32, body: *const u8, size: u32, whole: u32, context: usize) -> i32;
    fn WinHttpReceiveResponse(request: u64, _: u64) -> i32;
    fn WinHttpQueryHeaders(request: u64, what: u32, name: *const u16, value: *mut u32, size: *mut u32, index: *mut u32) -> i32;
    fn WinHttpQueryDataAvailable(request: u64, size: *mut u32) -> i32;
    fn WinHttpReadData(request: u64, data: *mut u8, size: u32, read: *mut u32) -> i32;
    fn WinHttpCloseHandle(handle: u64) -> i32;
}
struct Owned(u64);
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe { WinHttpCloseHandle(self.0) };
    }
}
/// Die Verbindung zu einem Server. Mehrere Threads dürfen sie zugleich benutzen, Windows hält die Leitungen dann offen.
pub struct Line {
    // Die Reihenfolge zählt: erst die Leitung schließen, dann die Sitzung.
    server: Owned,
    _session: Owned,
    address: Address,
    key: Option<Secret>,
    stopped: AtomicBool,
}
unsafe fn set(handle: u64, option: u32, value: u32) -> bool {
    WinHttpSetOption(handle, option, &value, 4) != 0
}
/// Was der letzte Fehler für den Nutzer bedeutet
fn failed() -> Fail {
    match last_error() {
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
            let session = ways.iter().map(|&access| WinHttpOpen(agent.as_ptr(), access, null(), null(), 0)).find(|&session| session != 0).ok_or_else(failed)?;
            let session = Owned(session);
            // Nur TLS 1.2 und 1.3. Ein Windows ohne 1.3 lehnt beides zusammen ab.
            if !set(session.0, 84, 0x2800) {
                set(session.0, 84, 0x800);
            }
            // Gepackte Antworten. Geht das nicht, kommen sie eben ungepackt.
            set(session.0, 118, 3);
            // Auch die Köpfe der Antwort müssen in dieser Zeit ganz da sein.
            set(session.0, 7, 30_000);
            if WinHttpSetTimeouts(session.0, 10_000, 10_000, 20_000, 30_000) == 0 {
                return Err(failed());
            }
            let server = WinHttpConnect(session.0, wide(&address.host).as_ptr(), address.port, 0);
            if server == 0 {
                return Err(Fail::Address);
            }
            Ok(Self { server: Owned(server), _session: session, address, key, stopped: AtomicBool::new(false) })
        }
    }
    /// Was noch läuft, endet beim nächsten Stück mit `Fail::Stopped`.
    // shortcut: mitten im Warten auf den Server greift das erst nach dessen Zeitgrenze (30 s), bei Bedarf hier die offenen Anfragen schließen.
    pub fn stop(&self) {
        self.stopped.store(true, SeqCst);
    }
    fn go_on(&self) -> Result<(), Fail> {
        if self.stopped.load(SeqCst) { Err(Fail::Stopped) } else { Ok(()) }
    }
    unsafe fn run(&self, way: &Way) -> Result<Vec<u8>, Fail> {
        self.go_on()?;
        let key = match &self.key {
            _ if !way.needs_key() => None,
            None => return Err(Fail::Key),
            key => key.as_ref(),
        };
        let (verb, path) = (wide(match way.verb() { Verb::Get => "GET", Verb::Search => "POST" }), wide(&format!("{}{}", self.address.path, way.path())));
        let request = WinHttpOpenRequest(self.server.0, verb.as_ptr(), path.as_ptr(), null(), null(), null(), if self.address.secure { 0x80_0000 } else { 0 });
        if request == 0 {
            return Err(failed());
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
        let body = way.body().unwrap_or_default();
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
        let size = body.len() as u32;
        let sent = WinHttpSendRequest(request.0, if heads.is_empty() { null() } else { heads.as_ptr() }, heads.len() as u32, body.as_ptr(), size, size, 0);
        let error = (sent == 0).then(failed);
        wipe(&mut heads);
        if let Some(error) = error {
            return Err(error);
        }
        if WinHttpReceiveResponse(request.0, 0) == 0 {
            return Err(failed());
        }
        let (mut status, mut size) = (0, 4);
        if WinHttpQueryHeaders(request.0, 19 | 0x2000_0000, null(), &mut status, &mut size, null_mut()) == 0 {
            return Err(Fail::Strange);
        }
        if let Some(fail) = Fail::of(status) {
            return Err(fail);
        }
        let mut data = Vec::new();
        let mut part = alloc::vec![0u8; 1 << 16];
        let start = GetTickCount64();
        loop {
            self.go_on()?;
            if is_too_slow(GetTickCount64() - start, data.len()) {
                return Err(Fail::Away);
            }
            let (mut ready, mut read) = (0, 0);
            // `WinHttpReadData` wartet sonst, bis der ganze Puffer voll ist. Ob es zu Ende ist, sagt erst das Lesen.
            if WinHttpQueryDataAvailable(request.0, &mut ready) == 0 || WinHttpReadData(request.0, part.as_mut_ptr(), ready.clamp(1, part.len() as u32), &mut read) == 0 {
                return Err(failed());
            }
            let Some(part) = part.get(..read as usize).filter(|part| !part.is_empty()) else { return Ok(data) };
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
        mediathek::immich::check_server(&net.ask(&Way::Ping)?, &net.ask(&Way::Version)?)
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
