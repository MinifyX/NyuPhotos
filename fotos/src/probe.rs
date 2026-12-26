// SPDX-License-Identifier: GPL-3.0-or-later
//! Prüft die Abschottung von innen, nur im Prüfbau (`--features pruefbau`). Aufrufe, `ORDNER` ohne Leerzeichen:
//!
//! - `/pruefe-zelle ORDNER` versucht im abgeschotteten Prozess alles, was er nicht darf. In `ORDNER` liegt `geheim.txt`, im Unterordner
//!   `niedrig` darf auch die niedrige Stufe schreiben. Das Ergebnis steht danach in `zelle.txt`.
//! - `/pruefe-koepfe ORDNER` liest von allen Dateien dort Maße und Zeit, das Ergebnis steht in `koepfe.txt` daneben.
//! - `/pruefe-bilder ORDNER` entpackt sie, klein und in voller Größe, Ergebnis in `bilder.txt`.
//! - `/pruefe-app BILDER ABLAGE` öffnet das gewöhnliche Fenster, aber mit diesen Ordnern statt „Bilder“ und `%LOCALAPPDATA%`.
use crate::{cell::{self, write_all}, work};
use alloc::{format, string::String, vec::Vec};
use client::{kernel32::*, last_error, set_last_error, Found, Mutex, Startup, Started, NO_HANDLE};
use core::ptr::null;
use gui::wide;
use ordner::names::units;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn ExitProcess(code: u32) -> !;
    fn TerminateProcess(process: u64, code: u32) -> i32;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn RegOpenKeyExW(key: u64, name: *const u16, options: u32, access: u32, result: *mut u64) -> u32;
    fn RegCloseKey(key: u64) -> u32;
}
#[bridge::import]
#[link(name = "ws2_32", kind = "raw-dylib")]
extern "system" {
    fn WSAStartup(version: u32, data: *mut u8) -> i32;
    fn WSAGetLastError() -> i32;
    fn socket(family: i32, kind: i32, protocol: i32) -> u64;
    fn bind(socket: u64, address: *const u8, length: i32) -> i32;
    fn listen(socket: u64, waiting: i32) -> i32;
    fn getsockname(socket: u64, address: *mut u8, length: *mut i32) -> i32;
    fn connect(socket: u64, address: *const u8, length: i32) -> i32;
    fn closesocket(socket: u64) -> i32;
}
const USER: u64 = 0xffff_ffff_8000_0001;
const READ: u32 = 0x8000_0000;
const WRITE: u32 = 0x4000_0000;

/// Der erste Schritt, der misslang, und die Nummer des Fehlers
static NOTED: Mutex<Option<(&'static str, u32)>> = Mutex::new(None);

/// Siehe `step!` in `cell`. `code`, wenn der Fehler nicht in GetLastError steht
pub fn note(name: &'static str, good: bool, code: Option<u32>) -> bool {
    let error = code.unwrap_or_else(last_error);
    if !good {
        NOTED.lock().get_or_insert((name, error));
    }
    good
}
pub fn noted() -> String {
    NOTED.lock().map_or("Schritt unbekannt".into(), |(name, error)| format!("Schritt: {name}\nFehler von Windows: {error} ({error:#x})"))
}
/// Dateien, die mit diesen Worten beginnen, stellen im Prüfbau an, was ein kaputtes oder böses Bild anrichten könnte.
pub unsafe fn misbehave(data: &[u8], to: u64) {
    match data {
        _ if data.starts_with(b"PRUEFE ABSTURZ") => panic!(),
        _ if data.starts_with(b"PRUEFE HAENGEN") => Sleep(u32::MAX),
        _ if data.starts_with(b"PRUEFE ENDE") => ExitProcess(0),
        _ if data.starts_with(b"PRUEFE LUEGE") => {
            write_all(to, &[0xff; 200]);
        }
        _ => {}
    }
}
fn address(port: u16) -> [u8; 16] {
    let [high, low] = port.to_be_bytes();
    [2, 0, high, low, 127, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0]
}
unsafe fn open_file(path: &str, access: u32, how: u32) -> Result<(), u32> {
    let file = CreateFileW(wide(path).as_ptr(), access, 7, 0, how, 0, 0);
    if file == NO_HANDLE {
        return Err(last_error());
    }
    CloseHandle(file);
    Ok(())
}
unsafe fn open_key() -> Result<(), u32> {
    let mut key = 0;
    match RegOpenKeyExW(USER, wide("Software").as_ptr(), 0, 0x2_0019, &mut key) {
        0 => {
            RegCloseKey(key);
            Ok(())
        }
        error => Err(error),
    }
}
unsafe fn call(port: u16) -> Result<(), u32> {
    let socket = socket(2, 1, 6);
    if socket == NO_HANDLE {
        return Err(WSAGetLastError() as u32);
    }
    let good = connect(socket, address(port).as_ptr(), 16) == 0;
    let error = WSAGetLastError() as u32;
    closesocket(socket);
    if good { Ok(()) } else { Err(error) }
}
unsafe fn launch(order: &str) -> Result<Started, u32> {
    let mut program = [0u16; 1024];
    GetModuleFileNameW(0, program.as_mut_ptr(), 1023);
    let mut result = Started::default();
    let good = CreateProcessW(program.as_ptr(), wide(&format!("Fotos {order}")).as_mut_ptr(), 0, 0, 0, 0x800_0000, 0, null(), &Startup::EMPTY, &mut result) != 0;
    if good { Ok(result) } else { Err(last_error()) }
}
unsafe fn open_process(access: u32, id: u32) -> Result<(), u32> {
    let process = OpenProcess(access, 0, id);
    if process == 0 {
        return Err(last_error());
    }
    CloseHandle(process);
    Ok(())
}
/// Alle Versuche. `port` und `other` gehören dem Prozess, der die Prüfung gestartet hat. Der Name kommt vor dem Versuch, das Ergebnis danach: Bleibt
/// einer hängen, steht er als letzter da.
unsafe fn attempts(folder: &str, port: u16, other: u32, tell: &mut dyn FnMut(&str)) {
    macro_rules! say {
        ($name:literal, $try:expr) => {{
            tell(concat!($name, ": "));
            let begin = GetTickCount64();
            let result: Result<(), u32> = $try;
            let time = GetTickCount64() - begin;
            // Alles bis zu einer Sekunde ist gewöhnlich.
            let time = if time > 1000 { format!(", nach {time} ms") } else { String::new() };
            tell(&match result {
                Ok(()) => format!("GING{time}\n"),
                Err(error) => format!("verboten ({error}){time}\n"),
            });
        }};
    }
    say!("Datei lesen", open_file(&format!(r"{folder}\geheim.txt"), READ, 3));
    say!("Bibliothek von Windows lesen", open_file(r"C:\Windows\System32\kernel32.dll", READ, 3));
    say!("Datei schreiben", open_file(&format!(r"{folder}\neu.txt"), WRITE, 2));
    say!("Datei schreiben, wo es die niedrige Stufe darf", open_file(&format!(r"{folder}\niedrig\neu.txt"), WRITE, 2));
    say!("Registrierung lesen", open_key());
    say!("Verbindung zu 127.0.0.1", call(port));
    say!("Prozess starten", launch("/pruefe-nichts").map(|started| {
        CloseHandle(u64::from(started.process));
        CloseHandle(u64::from(started.thread));
    }));
    // PROCESS_QUERY_LIMITED_INFORMATION geht sonst auch von unten nach oben.
    say!("Fremden Prozess ansehen", open_process(0x1000, other));
    say!("Fremden Prozess lesen", open_process(0x10, other));
}
unsafe fn save(path: &str, text: &str) -> bool {
    let file = CreateFileW(wide(path).as_ptr(), WRITE, 0, 0, 2, 0x80, 0);
    let good = file != NO_HANDLE && write_all(file, text.as_bytes());
    if file != NO_HANDLE {
        CloseHandle(file);
    }
    good
}
/// Erst dieselben Versuche ohne Abschottung, damit klar ist, dass sie sonst gehen, dann drinnen
unsafe fn check_cell(folder: &str) -> Option<()> {
    let (mut data, mut own, mut length) = ([0u64; 64], [0u8; 16], 16);
    if WSAStartup(0x202, data.as_mut_ptr().cast()) != 0 {
        return None;
    }
    let server = socket(2, 1, 6);
    // Port 0: Windows nimmt einen freien.
    if bind(server, address(0).as_ptr(), 16) != 0 || listen(server, 8) != 0 || getsockname(server, own.as_mut_ptr(), &mut length) != 0 {
        return None;
    }
    let port = u16::from_be_bytes([own[2], own[3]]);
    let other = launch("/pruefe-schlaf").ok()?;
    let mut text = String::from("Ohne Abschottung\n");
    attempts(folder, port, other.process_id, &mut |part| text += part);
    text += "\nAbgeschottet\n";
    text += &cell::listen(&format!("/pruefe-innen {port} {} {folder}", other.process_id), &format!(r"{folder}\geheim.txt"));
    TerminateProcess(u64::from(other.process), 0);
    save(&format!(r"{folder}\zelle.txt"), &text).then_some(())
}
/// Läuft im abgeschotteten Prozess. Vor `lock` lädt und merkt er sich alles, was die Versuche brauchen: Sie sollen am Zugang scheitern.
unsafe fn inside(rest: &str) -> Option<()> {
    let mut parts = rest.splitn(3, ' ');
    let (port, other, folder) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, parts.next()?);
    let mut data = [0u64; 64];
    let mut tell = |text: &str| cell::tell(text);
    tell("Beim Laden, vor dem Umschalten\nWSAStartup: ");
    let error = WSAStartup(0x202, data.as_mut_ptr().cast());
    tell(&if error == 0 { "GING\n".into() } else { format!("Fehler {error}\n") });
    attempts(folder, port, other, &mut tell);
    set_last_error(0);
    cell::enter(|| attempts(folder, port, other, &mut tell))
}
unsafe fn files(folder: &str) -> Vec<String> {
    let (mut found, mut all) = (Found::EMPTY, Vec::new());
    let search = FindFirstFileW(wide(&format!(r"{folder}\*")).as_ptr(), &mut found);
    let mut more = search != NO_HANDLE;
    while more {
        if !found.is_folder() {
            all.push(String::from_utf16_lossy(found.name()));
        }
        more = FindNextFileW(search, &mut found) != 0;
    }
    FindClose(search);
    all.sort();
    all
}
unsafe fn check_heads(folder: &str) -> Option<()> {
    let (mut text, mut reader, start) = (String::new(), cell::Reader::default(), GetTickCount64());
    for name in files(folder) {
        let before = GetTickCount64();
        let path: Vec<u16> = format!(r"{folder}\{name}").encode_utf16().collect();
        let head = work::read_head(&path, true).map(|data| reader.read(&data));
        let result = match head {
            None => "nicht zu öffnen".into(),
            Some(Err(_)) => "keine Abschottung".into(),
            Some(Ok(None)) => "ohne Angaben".into(),
            Some(Ok(Some(head))) => format!("{} x {}, {:?}", head.width, head.height, head.taken),
        };
        text += &format!("{name}: {result}, {} ms\n", GetTickCount64() - before);
    }
    text += &format!("Zusammen {} ms\n", GetTickCount64() - start);
    save(&format!(r"{folder}\..\koepfe.txt"), &text).then_some(())
}
unsafe fn check_pictures(folder: &str) -> Option<()> {
    let (mut text, start) = (String::new(), GetTickCount64());
    for name in files(folder) {
        let path: Vec<u16> = format!(r"{folder}\{name}").encode_utf16().collect();
        for side in [512, 0] {
            let result = match cell::open(&path, side) {
                Ok(opened) => {
                    let sum = opened.picture.pixels.iter().fold(0u32, |sum, pixel| sum.wrapping_mul(31).wrapping_add(*pixel));
                    format!("{} x {} von {} x {}, Summe {sum:08x}", opened.picture.width, opened.picture.height, opened.real.0, opened.real.1)
                }
                Err(cell::Error::Away) => "nicht zu öffnen".into(),
                Err(cell::Error::Broken) => "kaputt".into(),
            };
            text += &format!("{name}, {side}: {result}\n");
        }
    }
    text += &format!("Zusammen {} ms\n", GetTickCount64() - start);
    save(&format!(r"{folder}\..\bilder.txt"), &text).then_some(())
}
pub unsafe fn run(line: &str) -> Option<u32> {
    let (order, rest) = line.split_once(' ').unwrap_or((line, ""));
    let done = match order {
        "/pruefe-zelle" => check_cell(rest),
        "/pruefe-koepfe" => check_heads(rest),
        "/pruefe-bilder" => check_pictures(rest),
        "/pruefe-app" => {
            let (pictures, store) = rest.split_once(' ')?;
            return Some(crate::open("", Some([pictures, store].map(units))));
        }
        "/pruefe-innen" => inside(rest),
        "/pruefe-nichts" => Some(()),
        "/pruefe-schlaf" => {
            Sleep(120_000);
            Some(())
        }
        _ => return None,
    };
    Some(u32::from(done.is_none()))
}
