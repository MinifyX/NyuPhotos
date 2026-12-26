// SPDX-License-Identifier: GPL-3.0-or-later
//! Zeichnet das Symbol und legt es als Ressource bei, damit es im Startmenü und in der Taskleiste steht. Dazu kommen die Fassung und das
//! Manifest, an dem Windows erkennt, womit das Programm umgehen kann.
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

/// Ohne PerMonitorV2 vergrößert Windows das fertige Bild, und alles ist unscharf. Eine UTF-8-Codeseite steht mit Absicht nicht darin.
const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <!-- Windows 10 und 11 -->
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    </application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
    </windowsSettings>
  </application>
</assembly>
"#;

/// VS_VERSIONINFO, zu sehen in den Eigenschaften der Datei
fn version() -> Vec<u8> {
    fn units(text: &str) -> Vec<u8> {
        text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
    }
    // Ein Knoten: Länge, Länge des Werts, Art (1 = Text), Name, Wert, weitere Knoten. Alles liegt auf Vielfachen von vier.
    fn node(name: &str, kind: u16, count: usize, value: &[u8], children: &[Vec<u8>]) -> Vec<u8> {
        let mut out = vec![0, 0];
        out.extend((count as u16).to_le_bytes());
        out.extend(kind.to_le_bytes());
        out.extend(units(name));
        for part in std::iter::once(value).chain(children.iter().map(Vec::as_slice)).filter(|part| !part.is_empty()) {
            out.resize(out.len().next_multiple_of(4), 0);
            out.extend(part);
        }
        let length = out.len() as u16;
        out[..2].copy_from_slice(&length.to_le_bytes());
        out
    }
    let text = env!("CARGO_PKG_VERSION");
    let line = |name: &str, text: &str| node(name, 1, text.encode_utf16().count() + 1, &units(text), &[]);
    let lines = [line("CompanyName", "MinifyX"), line("FileDescription", "Fotos"), line("FileVersion", text), line("InternalName", "NyuPhotos"),
        line("LegalCopyright", "© MinifyX, GPL-3.0-or-later"), line("OriginalFilename", "NyuPhotos.exe"), line("ProductName", "NyuPhotos"), line("ProductVersion", text)];
    let part = |text: &str| text.parse::<u32>().unwrap();
    let (high, low) = (part(env!("CARGO_PKG_VERSION_MAJOR")) << 16 | part(env!("CARGO_PKG_VERSION_MINOR")), part(env!("CARGO_PKG_VERSION_PATCH")) << 16);
    // VS_FIXEDFILEINFO: Kennung, Aufbau, zweimal die Fassung, Merkmale, NT, Programm
    let fixed: Vec<u8> = [0xfeef_04bd, 0x1_0000, high, low, high, low, 0x3f, 0, 0x4_0004, 1, 0, 0, 0].into_iter().flat_map(u32::to_le_bytes).collect();
    let texts = node("StringFileInfo", 1, 0, &[], &[node("040704b0", 1, 0, &[], &lines)]);
    let languages = node("VarFileInfo", 1, 0, &[], &[node("Translation", 0, 4, &[7, 4, 0xb0, 4], &[])]);
    node("VS_VERSION_INFO", 0, fixed.len(), &fixed, &[texts, languages])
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
    entry(&mut out, 16, 1, &version());
    entry(&mut out, 24, 1, MANIFEST.as_bytes());
    let path = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("symbol.res");
    std::fs::write(&path, out).unwrap();
    println!("cargo:rustc-link-arg={}", path.display());
    println!("cargo:rustc-link-arg=/ENTRY:start");
    println!("cargo:rustc-link-arg=/SUBSYSTEM:WINDOWS");
}
