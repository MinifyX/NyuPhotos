// SPDX-License-Identifier: GPL-3.0-or-later
//! Die Seite „Personen“. Erkannt hat sie Immich, „Fotos“ zeigt sie nur.
use crate::{paint::*, remote::{Group, Kind}, state::*};
use alloc::{string::String, vec::Vec};
use grafik::{sign::*, theme::*, Rect, NORMAL};

const FACE: i32 = 64;
const WIDE: i32 = 112;
const HIGH: i32 = 122;

pub fn name(group: &Group) -> &str {
    if group.name.is_empty() { "Wer ist das?" } else { &group.name }
}
/// Die gesuchten Personen, wie sie auf der Seite stehen
pub fn list(state: &State) -> Vec<&Group> {
    let text = state.search.text().trim().to_lowercase();
    state.remote.groups.iter().filter(|group| group.kind == Kind::Person && group.name.to_lowercase().contains(&text)).collect()
}
fn columns(state: &State) -> i32 {
    ((state.frame().grid.width() - 2 * EDGE) / WIDE).max(1)
}
pub fn length(state: &State) -> i32 {
    let count = list(state).len() as i32;
    if count == 0 { 0 } else { EDGE + (count + columns(state) - 1) / columns(state) * HIGH + 40 }
}
/// Wessen Gesicht zu sehen ist
fn seen(state: &State) -> impl Iterator<Item = (Rect, &Group)> {
    let (area, columns) = (state.frame().grid, columns(state));
    (0..).zip(list(state)).map(move |(at, group)| (Rect::sized(area.left + EDGE + at % columns * WIDE, area.top + EDGE + at / columns * HIGH - state.scroll, WIDE - 8, HIGH - 8), group))
        .filter(move |(one, _)| one.bottom > area.top && one.top < area.bottom)
}
/// Welche Gesichter noch fehlen
pub fn wanted(state: &State) -> Vec<u32> {
    if state.place != Place::People || state.viewer.is_some() {
        return Vec::new();
    }
    seen(state).map(|(_, group)| group.id).filter(|id| !state.faces.contains_key(id)).collect()
}
pub fn draw(state: &State, ui: &mut Ui) {
    let area = state.frame().grid;
    let mut canvas = ui.canvas.clipped(&area);
    for (one, group) in seen(state) {
        let act = Act::Place(Place::Group(group.id));
        if ui.hot == Some(act) || ui.focus == Some(act) {
            canvas.field(&one, 12, if ui.focus == Some(act) { INK } else { ELEVATED }, ELEVATED);
        }
        let face = Rect::sized(one.left + (one.width() - FACE) / 2, one.top + 8, FACE, FACE);
        match state.faces.get(&group.id) {
            Some(found) => {
                // Das Gesicht steht in der Mitte, was übersteht, fällt weg.
                let (width, height) = (i64::from(found.width) * 256, i64::from(found.height) * 256);
                let side = width.min(height);
                picture(&mut canvas, &face, FACE / 2, found, [(width - side) / 2, (height - side) / 2, side, side]);
            }
            None => {
                canvas.pill(&face, HAIRLINE);
                sign(&mut canvas, PERSON, face.left + 18, face.top + 18, 28, FAINT);
            }
        }
        let count = match group.members.len() { 0 => String::new(), count => ordner::names::number(count as u64) };
        for (y, text, size, color) in [(76, name(group), TEXT_SIZE, INK), (94, count.as_str(), 12, MUTED)] {
            let wide = NORMAL.width(text, size).min(one.width() - 8);
            canvas.text_within(ui.cache, &NORMAL, size, one.left + (one.width() - wide) / 2, one.top + y, wide + 1, text, color);
        }
        ui.hits.push(Hit { area: one.meet(&area), act, stop: true });
    }
    let y = area.top + length(state) - 34 - state.scroll;
    canvas.text(ui.cache, &NORMAL, SMALL_SIZE, area.left + EDGE, y, "Von Immich erkannt. Namen gibst du dort.", MUTED);
}
