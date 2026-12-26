// SPDX-License-Identifier: GPL-3.0-or-later
//! „Quelle verbinden“ und das Fenster für Adresse und Schlüssel, dazu der Hinweis, wenn mit Immich etwas nicht stimmt.
use crate::{immich::{Fail, RIGHTS}, paint::*, state::*};
use alloc::{format, string::String, vec::Vec};
use grafik::{sign::*, theme::*, Color, Rect, BOLD, NORMAL};

const BLUE: Color = 0x4f6bd8;
/// Eine Zeile mit farbigem Zeichen
const HIGH: i32 = 56;

/// Der Rahmen eines Dialogs mit seiner Überschrift. Liefert die Karte, der Inhalt beginnt 58 darunter.
pub fn card(state: &State, ui: &mut Ui, high: i32, head: &str) -> Rect {
    let (width, height) = state.size;
    let card = Rect::sized((width - 440) / 2, ((height - high) / 2).max(8), 440, high);
    ui.hits.push(Hit { area: Rect::new(0, 0, width, height), act: Act::Card, stop: false });
    ui.canvas.field(&card, WINDOW_RADIUS, BORDER, SURFACE);
    ui.text(&BOLD, 17, &Rect::sized(card.left + 24, card.top + 20, card.width() - 48, 26), head, INK);
    card
}
/// Die beiden Knöpfe unten rechts
pub fn buttons(ui: &mut Ui, card: &Rect, yes: &str, look: Look) {
    let wide = Ui::wide(yes, false);
    let row = Rect::sized(card.right - 24 - wide, card.bottom - 54, wide, 34);
    cancel(ui, row.left - 8, row.top);
    ui.button(row, None, yes, look, Act::Yes);
}
fn cancel(ui: &mut Ui, right: i32, top: i32) {
    let wide = Ui::wide("Abbrechen", false);
    ui.button(Rect::sized(right - wide, top, wide, 34), None, "Abbrechen", Look::Plain, Act::No);
}
fn tile(ui: &mut Ui, left: i32, top: i32, mark: &[Stroke], color: Color) {
    ui.canvas.rounded(&Rect::sized(left, top, 32, 32), 8, color);
    sign(ui.canvas, mark, left + 7, top + 7, 18, 0xffffff);
}
pub fn source(state: &State, ui: &mut Ui) {
    let card = card(state, ui, 58 + 2 * HIGH + 18 + 54, "Quelle verbinden");
    let (left, inner) = (card.left + 24, card.width() - 48);
    let list = Rect::sized(left, card.top + 58, inner, 2 * HIGH);
    ui.canvas.field(&list, 12, BORDER, SURFACE);
    let immich = if state.link == Link::None { "Mit der Adresse des Servers".into() } else { format!("Verbunden mit {}", state.server) };
    let rows: [(&[Stroke], Color, &str, &str, Act); 2] = [(PICTURE, BLUE, "Immich", &immich, Act::AddImmich), (FOLDER, 0x2f8fe0, "Ordner oder Laufwerk", "Auf diesem PC oder USB", Act::AddFolder)];
    for (at, (mark, color, name, more, act)) in (0..).zip(rows) {
        let row = Rect::sized(list.left, list.top + at * HIGH, inner, HIGH);
        if ui.hot == Some(act) || ui.focus == Some(act) {
            ui.canvas.field(&row.grown(-3), CONTROL_RADIUS, if ui.focus == Some(act) { INK } else { ELEVATED }, ELEVATED);
        }
        if at > 0 {
            ui.canvas.fill(&Rect::sized(row.left + 56, row.top, inner - 68, 1), HAIRLINE);
        }
        tile(ui, row.left + 12, row.top + 12, mark, color);
        let text = Rect::sized(row.left + 56, row.top + 10, inner - 100, 18);
        ui.text(&NORMAL, TEXT_SIZE, &text, name, INK);
        ui.text(&NORMAL, 12, &text.moved(0, 18), more, MUTED);
        sign(ui.canvas, FORWARD, row.right - 30, row.top + 19, 18, MUTED);
        ui.hit(row, act);
    }
    cancel(ui, card.right - 24, card.bottom - 54);
}
pub fn immich(state: &State, ui: &mut Ui) {
    let inner = 440 - 48;
    let help = format!("Den Schlüssel legst du in Immich in den Kontoeinstellungen unter „API-Schlüssel“ an. Er braucht nur diese Rechte: {}. Fotos sieht sich dort nur um und ändert nichts.", RIGHTS.join(", "));
    let wrong = match &state.wrong {
        Some(Fail::Plain) => "Diese Verbindung ist nicht verschlüsselt. Wer im selben Netz mitliest, sieht deine Bilder und den Schlüssel. Nimm sie nur im eigenen Netz.".into(),
        Some(fail) => fail.text(),
        None => String::new(),
    };
    let below = if wrong.is_empty() { 0 } else { Ui::tall(TEXT_SIZE, inner - 30, &wrong) + 12 };
    let card = card(state, ui, 58 + 2 * 72 + Ui::tall(SMALL_SIZE, inner, &help) + 16 + below + 58, "Immich verbinden");
    let left = card.left + 24;
    let mut y = card.top + 58;
    for (label, hint, field, act) in [("Adresse", "https://fotos.example.com", &state.address, Act::Address), ("API-Schlüssel", "", &state.secret, Act::Secret)] {
        ui.text(&NORMAL, SMALL_SIZE, &Rect::sized(left, y, inner, 20), label, MUTED);
        ui.field(Rect::sized(left, y + 22, inner, 38), None, hint, field, state.focus == Some(act) && !state.connecting, act);
        y += 72;
    }
    y = ui.lines(SMALL_SIZE, left, y, inner, &help, MUTED) + 12;
    if !wrong.is_empty() {
        sign(ui.canvas, WARNING, left, y, 18, DANGER);
        ui.lines(TEXT_SIZE, left + 30, y, inner - 30, &wrong, INK);
    }
    let yes = if state.connecting { "Wird verbunden …" } else if state.wrong == Some(Fail::Plain) { "Unverschlüsselt verbinden" } else { "Verbinden" };
    buttons(ui, &card, yes, if state.connecting { Look::Plain } else { Look::Main });
}
/// Kurz, für die Zeile an der Quelle
pub fn short(state: &State) -> String {
    match &state.link {
        Link::Bad(fail) if fail.needs_key() => "Neu anmelden".into(),
        Link::Bad(Fail::Away | Fail::Stopped) => "Nicht erreichbar".into(),
        Link::Bad(Fail::Certificate) => "Zertifikat ungültig".into(),
        Link::Bad(_) => "Abgleich ging nicht".into(),
        Link::Busy => "Wird abgeglichen".into(),
        _ => state.server.clone(),
    }
}
/// Über der Zeitleiste, wenn dort etwas von Immich steht und Immich fehlt
pub fn trouble(state: &State, ui: &mut Ui) {
    let Some(fail) = state.trouble() else { return };
    let grid = state.frame().grid;
    let area = Rect { top: grid.top - 72, bottom: grid.top, ..grid };
    ui.canvas.fill(&area, SURFACE);
    let bar = Rect::new(area.left + EDGE, area.top + 10, area.right - EDGE, area.bottom - 2);
    ui.canvas.field(&bar, 12, BORDER, CANVAS);
    tile(ui, bar.left + 12, bar.top + 14, PICTURE, BLUE);
    let yes = if fail.needs_key() { "Anmelden" } else { "Erneut versuchen" };
    let wide = Ui::wide(yes, false);
    let button = Rect::sized(bar.right - 12 - wide, bar.top + 13, wide, 34);
    ui.button(button, None, yes, Look::Plain, Act::Retry);
    let text = Rect { left: bar.left + 56, top: bar.top + 11, right: button.left - 12, bottom: bar.top + 30 };
    // Was fehlt, gilt nicht als gelöscht. Das steht dabei, weil man es sonst fürchtet.
    ui.text(&NORMAL, TEXT_SIZE, &text, &fail.text(), INK);
    ui.text(&NORMAL, 12, &text.moved(0, 19), "Was schon geladen ist, bleibt zu sehen. Nichts davon gilt als gelöscht.", MUTED);
}
/// `0:42`, `1:02:05`
pub fn length(ms: u32) -> String {
    let all = ms / 1000;
    let (hours, minutes, seconds) = (all / 3600, all / 60 % 60, all % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}
/// Namen der Alben oder Personen, in denen dieses Foto bei Immich steht
pub fn groups(state: &State, id: u32, kind: crate::remote::Kind) -> Vec<&str> {
    let Some(far) = state.far(id) else { return Vec::new() };
    state.remote.groups.iter().filter(|group| group.kind == kind && !group.name.is_empty() && group.members.contains(&far.photo.id)).map(|group| group.name.as_str()).collect()
}
