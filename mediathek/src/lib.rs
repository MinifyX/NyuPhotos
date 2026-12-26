// SPDX-License-Identifier: GPL-3.0-or-later
//! Alles an „Fotos“, was kein Betriebssystem braucht: das Verzeichnis der Mediathek, die Zeitleiste, das Rezept einer Bearbeitung und die
//! ganze Ansicht. `fotos` gibt nur Dateien, Zeit und Eingaben herein und zeigt das fertige Bild. Dadurch sieht es unter NyuOS und
//! unter Windows gleich aus, und alles lässt sich ohne Fenster prüfen.
#![no_std]
extern crate alloc;

pub mod albums;
pub mod avif;
pub mod color;
pub mod connect;
pub mod field;
pub mod head;
pub mod immich;
pub mod json;
pub mod library;
pub mod line;
pub mod paint;
pub mod people;
pub mod recipe;
pub mod remote;
pub mod sha1;
pub mod state;
pub mod store;
pub mod time;
pub mod view;
pub mod write;

pub use library::{Album, Library, Look, Photo, Seen, Where};
pub use recipe::Recipe;
/// Ein Pfad in UTF-16, ohne 0 am Ende
pub type Path = alloc::vec::Vec<u16>;
/// Sekunden seit 1970 in Ortszeit. Ein Foto gehört zu dem Tag, den die Uhr am Aufnahmeort zeigte.
pub type Moment = i64;
