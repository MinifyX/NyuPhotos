// SPDX-License-Identifier: GPL-3.0-or-later
//! Die Seite „Alle Alben“: erst die eigenen, dann die von Immich, in derselben Reihenfolge wie in der Seitenleiste.
use crate::{paint::*, remote::Kind, state::*};
use alloc::{string::String, vec::Vec};
use grafik::{sign::sign, theme::*, Rect, NORMAL};

/// So breit ist ein Album mindestens. Was in der Reihe übrig bleibt, bekommen alle zu gleichen Teilen.
const WIDE: i32 = 156;
/// Name und Anzahl unter dem Titelbild
const WORDS: i32 = 50;

pub struct Shelf {
    pub place: Place,
    pub name: String,
    pub count: usize,
    /// Das neueste Bild darin
    pub cover: Option<u32>,
}
/// Die gesuchten Alben, wie sie auf der Seite stehen
pub fn list(state: &State) -> Vec<Shelf> {
    let text = state.search.text().trim().to_lowercase();
    let far = state.remote.groups.iter().filter(|group| group.kind == Kind::Album).map(|group| (Place::Group(group.id), &group.name));
    state.library.albums.iter().map(|album| (Place::Album(album.id), &album.name)).chain(far).filter(|(_, name)| name.to_lowercase().contains(&text)).map(|(place, name)| {
        let cover = state.there(place).into_iter().max_by_key(|photo| (!photo.broken, photo.taken)).map(|photo| photo.id);
        Shelf { place, name: name.clone(), count: state.count(place), cover }
    }).collect()
}
pub fn columns(state: &State) -> usize {
    ((state.frame().grid.width() - 2 * EDGE) / WIDE).max(1) as usize
}
/// Wo ein Album steht, von oben auf der Seite gemessen
pub fn cell(state: &State, at: usize) -> Rect {
    let columns = columns(state);
    let wide = ((state.frame().grid.width() - 2 * EDGE) / columns as i32).max(24);
    Rect::sized((at % columns) as i32 * wide, EDGE + (at / columns) as i32 * (wide + WORDS), wide - 4, wide + WORDS - 4)
}
fn cover(cell: &Rect) -> Rect {
    let side = cell.width() - 12;
    Rect::sized(cell.left + 6, cell.top + 6, side, side)
}
pub fn length(state: &State) -> i32 {
    state.shelf.len().checked_sub(1).map_or(0, |last| cell(state, last).bottom + EDGE)
}
/// Alben, die zwischen diesen Höhen der Seite liegen, wenigstens zum Teil
fn between(state: &State, top: i32, bottom: i32) -> impl Iterator<Item = (Rect, &Shelf)> + '_ {
    state.shelf.iter().enumerate().map(|(at, one)| (cell(state, at), one)).filter(move |(cell, _)| cell.bottom > top && cell.top < bottom)
}
/// Die Titelbilder dazwischen und wie groß sie sind
pub fn covers(state: &State, top: i32, bottom: i32) -> impl Iterator<Item = (u32, i32)> + '_ {
    between(state, top, bottom).filter_map(|(cell, one)| Some((one.cover?, cover(&cell).width())))
}
pub fn draw(state: &State, ui: &mut Ui) {
    let area = state.frame().grid;
    let mut canvas = ui.canvas.clipped(&area);
    for (cell, one) in between(state, state.scroll, state.scroll + area.height()) {
        let (cell, act) = (cell.moved(area.left + EDGE, area.top - state.scroll), Act::Shelf(one.place));
        if ui.hot == Some(act) || ui.focus == Some(act) {
            canvas.field(&cell, 12, if ui.focus == Some(act) { INK } else { ELEVATED }, ELEVATED);
        }
        let cover = cover(&cell);
        match one.cover.and_then(|id| state.thumbs.get(&id)) {
            Some(thumb) => {
                let part = middle(&canvas, &thumb.picture, &cover);
                picture(&mut canvas, &cover, 8, &thumb.picture, part);
            }
            None => {
                canvas.rounded(&cover, 8, HAIRLINE);
                ui.stamps.sign(&mut canvas, ALBUM, (cover.left + cover.right) / 2 - 16, (cover.top + cover.bottom) / 2 - 16, 32, FAINT);
            }
        }
        if let Place::Group(_) = one.place {
            let place = Rect::sized(cover.right - 30, cover.bottom - 30, 24, 24);
            canvas.pill(&place, DARK);
            sign(&mut canvas, CLOUD, place.left + 5, place.top + 5, 14, 0xffffff);
        }
        let below = if one.count == 0 { "Leer".into() } else { amount(one.count) };
        for (y, text, size, color) in [(6, &one.name, TEXT_SIZE, INK), (25, &below, 12, MUTED)] {
            canvas.text_within(ui.cache, &NORMAL, size, cover.left + 2, cover.bottom + y, cover.width() - 4, text, color);
        }
        ui.hits.push(Hit { area: cell.meet(&area), act, stop: true });
    }
}
