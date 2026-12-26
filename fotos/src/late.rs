// SPDX-License-Identifier: GPL-3.0-or-later
//! Bibliotheken, die erst geladen werden, wenn sie jemand braucht. Was fest eingebunden ist, lädt auch der abgeschottete Prozess beim Start. Er
//! darf aber keine Datei öffnen, und was Windows nicht schon für alle bereithält (`KnownDLLs`), findet er deshalb nicht: Er endet dann, bevor er
//! ein Bild gesehen hat. Ins Netz und an Schlüssel soll er ohnehin nicht.
use client::kernel32::GetProcAddress;
use core::sync::atomic::{AtomicU64, Ordering::SeqCst};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn LoadLibraryExW(name: *const u16, file: u64, flags: u32) -> u64;
}
/// Wo diese Funktion steht. 0, wenn es sie nicht gibt. `name` endet mit einer Null.
pub unsafe fn find(at: &AtomicU64, library: &str, name: &str) -> u64 {
    let known = at.load(SeqCst);
    if known != 0 {
        return known;
    }
    // LOAD_LIBRARY_SEARCH_SYSTEM32: nie eine gleichnamige Datei neben dem Programm
    let module = LoadLibraryExW(gui::wide(library).as_ptr(), 0, 0x800);
    let found = if module == 0 { 0 } else { GetProcAddress(module, name.as_ptr()) };
    at.store(found, SeqCst);
    found
}
/// Funktionen einer solchen Bibliothek. Fehlt eine, liefert ihr Aufruf 0, und das heißt bei allen hier „ging nicht“.
macro_rules! late {
    ($library:literal; $(fn $name:ident($($value:ident: $kind:ty),*) -> $answer:ty;)*) => { $(
        #[allow(non_snake_case, clippy::too_many_arguments)]
        unsafe fn $name($($value: $kind),*) -> $answer {
            static AT: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
            let at = crate::late::find(&AT, $library, concat!(stringify!($name), "\0"));
            if at == 0 {
                return 0;
            }
            bridge::call!(at; unsafe extern "system" fn($($kind),*) -> $answer; $($value),*)
        }
    )* };
}
pub(crate) use late;
