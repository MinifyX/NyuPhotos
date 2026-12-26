// SPDX-License-Identifier: GPL-3.0-or-later
//! Zeichnet das Symbol und legt es als Ressource bei, damit es im Startmenü und in der Taskleiste steht.
use grafik::{Canvas, Path, Rect, Surface};

const SIDES: [i32; 6] = [16, 20, 24, 32, 48, 128];

/// Farbe wie bei „Bilder“ in den Einstellungen
const GROUND: u32 = 0x8a5ce6;

/// Ein Foto mit Sonne und zwei Hügeln. `shape` = nur die Form, für die Durchsichtigkeit
fn draw(side: i32, shape: bool) -> Surface {
    let mut image = Surface::new(side, side, if shape { 0 } else { GROUND }).unwrap();
    let mut canvas = Canvas::new(&mut image);
    if shape {
        canvas.rounded(&Rect::new(0, 0, side, side), side * 9 / 40, 0xffffff);
        return image;
    }
    // In Hundertsteln der Seite. Der Rahmen liegt auf ganzen Punkten, sonst wäre er unscharf.
    let at = |value: i32| (value * side + 50) / 100;
    let frame = Rect::new(at(20), at(24), side - at(20), side - at(24));
    canvas.rounded(&frame, at(7), 0xffffff);
    let fine = |value: i32| value * side * 256 / 100;
    canvas.dot((fine(37), fine(40)), fine(6), GROUND, 255);
    let mut hills = Path::default();
    hills.polygon([(26, 69), (41, 54), (49, 62), (60, 48), (74, 65), (74, 69)].map(|(x, y)| (fine(x), fine(y))));
    canvas.path(hills, GROUND);
    image
}
/// BITMAPINFOHEADER, Punkte von unten nach oben, dahinter die leere Maske
fn bitmap(side: i32) -> Vec<u8> {
    let (colors, shape) = (draw(side, false), draw(side, true));
    let mut out = Vec::new();
    for value in [40, side as u32, 2 * side as u32, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
        out.extend(value.to_le_bytes());
    }
    for y in (0..side).rev() {
        for (color, cover) in colors.read(y).iter().zip(shape.read(y)) {
            out.extend((color & 0xff_ffff | cover << 24).to_le_bytes());
        }
    }
    out.resize(out.len() + ((side + 31) / 32 * 4 * side) as usize, 0);
    out
}
/// Ein Eintrag einer .res-Datei
fn entry(out: &mut Vec<u8>, kind: u16, number: u16, data: &[u8]) {
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(32u32.to_le_bytes());
    for word in [0xffff, kind, 0xffff, number, 0, 0, 0x1010, 0x407, 0, 0, 0, 0] {
        out.extend(word.to_le_bytes());
    }
    out.extend(data);
    out.resize(out.len().next_multiple_of(4), 0);
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let (mut out, mut group) = (Vec::new(), vec![0u8, 0, 1, 0, SIDES.len() as u8, 0]);
    entry(&mut out, 0, 0, &[]);
    for (i, side) in SIDES.into_iter().enumerate() {
        let (data, number) = (bitmap(side), i as u16 + 1);
        entry(&mut out, 3, number, &data);
        group.extend([side as u8, side as u8, 0, 0, 1, 0, 32, 0]);
        group.extend((data.len() as u32).to_le_bytes());
        group.extend(number.to_le_bytes());
    }
    entry(&mut out, 14, 1, &group);
    let path = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("symbol.res");
    std::fs::write(&path, out).unwrap();
    println!("cargo:rustc-link-arg={}", path.display());
    println!("cargo:rustc-link-arg=/ENTRY:start");
    println!("cargo:rustc-link-arg=/SUBSYSTEM:WINDOWS");
}
