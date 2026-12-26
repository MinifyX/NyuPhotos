// SPDX-License-Identifier: GPL-3.0-or-later
//! Zeichnet das ganze Fenster.
use crate::{albums, connect, head, library::Where, line::{Content, Span}, paint::*, people, recipe::FULL, remote::{Kind, FAR}, state::*, time};
use alloc::{format, string::String, vec::Vec};
use grafik::{sign::*, theme::*, Canvas, Rect, Surface, TextCache, BOLD, NORMAL};

/// Eine Zeile der Seitenleiste
pub const ROW: i32 = 34;

/// Zeichnet alles neu und merkt sich, wo jetzt welcher Knopf liegt.
pub fn draw(state: &mut State, surface: &mut Surface, cache: &mut TextCache) {
    let mut canvas = Canvas::new(surface);
    let mut ui = Ui { canvas: &mut canvas, cache, hits: Vec::new(), hot: state.hot, focus: state.focus.filter(|_| state.keys), stamps: Stamps::default() };
    if state.viewer.is_some() {
        viewer(state, &mut ui);
    } else {
        side(state, &mut ui);
        grid(state, &mut ui);
        head(state, &mut ui);
        connect::trouble(state, &mut ui);
        foot(state, &mut ui);
    }
    if let Some(ask) = &state.ask {
        // Dahinter ist nichts mehr zu bedienen.
        ui.hits.clear();
        dialog(state, ask, &mut ui);
    }
    state.hits = ui.hits;
}
fn title(state: &State) -> String {
    match state.place {
        Place::All => "Alle Fotos".into(),
        Place::Favorites => "Favoriten".into(),
        Place::Deleted => "Zuletzt gelöscht".into(),
        Place::Album(id) => state.library.albums.iter().find(|album| album.id == id).map_or("Album".into(), |album| album.name.clone()),
        Place::Folder(at) => folder_name(state, at),
        Place::Immich => "Immich".into(),
        Place::People => "Personen".into(),
        Place::Albums => "Alle Alben".into(),
        Place::Group(id) => state.remote.group(id).map_or("Immich".into(), |group| people::name(group).into()),
    }
}
fn folder_name(state: &State, at: usize) -> String {
    state.library.folders.get(at).map_or(String::new(), |path| ordner::names::text(ordner::names::name(path)))
}
fn side(state: &State, ui: &mut Ui) {
    let area = state.frame().side;
    ui.canvas.fill(&area, CANVAS);
    ui.canvas.fill(&Rect { left: area.right - 1, ..area }, HAIRLINE);
    let mut y = 12;
    let row = |y: &mut i32| {
        *y += ROW;
        Rect::sized(8, *y - ROW, area.width() - 17, ROW - 2)
    };
    let number = |place| match state.count(place) { 0 => String::new(), count => ordner::names::number(count as u64) };
    let shown = state.shown_group();
    let has_people = state.remote.groups.iter().any(|group| group.kind == Kind::Person);
    for (mark, text, place) in [(PICTURE, "Alle Fotos", Place::All), (HEART, "Favoriten", Place::Favorites), (PERSON, "Personen", Place::People), (BIN, "Zuletzt gelöscht", Place::Deleted)] {
        if place == Place::People && !has_people {
            continue;
        }
        let on = state.place == place || place == Place::People && shown.is_some_and(|group| group.kind == Kind::Person);
        ui.row(row(&mut y), mark, text, &number(place), on, Act::Place(place));
    }
    let label = |ui: &mut Ui, y: &mut i32, text: &str| {
        ui.text(&NORMAL, SMALL_SIZE, &Rect::sized(18, *y + 8, 180, 22), text, MUTED);
        *y += 34;
    };
    label(ui, &mut y, "Alben");
    // Unten müssen die Quellen noch Platz haben.
    let folders = state.library.folders.len() as i32 + i32::from(state.link != Link::None);
    let room = ((area.height() - y - 4 * ROW - 34 - folders.min(4) * 46) / ROW).max(1) as usize;
    // Das offene Album ist immer dabei.
    let far = state.remote.groups.iter().filter(|group| group.kind == Kind::Album).map(|group| (CLOUD, &group.name, Place::Group(group.id)));
    let albums: Vec<(&[Stroke], &String, Place)> = state.library.albums.iter().map(|album| (ALBUM, &album.name, Place::Album(album.id))).chain(far).collect();
    let open = albums.iter().position(|album| state.place == album.2).unwrap_or(0);
    let from = (open + 1).saturating_sub(room);
    for &(mark, name, place) in albums.iter().skip(from).take(room) {
        ui.row(row(&mut y), mark, name, &number(place), state.place == place, Act::Place(place));
    }
    ui.row(row(&mut y), ALBUM, "Alle Alben", &number(Place::Albums), state.place == Place::Albums, Act::Place(Place::Albums));
    ui.row(row(&mut y), PLUS, "Neues Album", "", false, Act::NewAlbum);
    label(ui, &mut y, "Quellen");
    let immich = (state.link != Link::None).then_some(IMMICH);
    for at in (0..state.library.folders.len()).chain(immich) {
        if y + 46 + ROW > area.bottom {
            break;
        }
        let (place, drop) = if at == IMMICH { (Place::Immich, Act::DropImmich) } else { (Place::Folder(at), Act::DropFolder(at)) };
        let act = Act::Place(place);
        let one = Rect::sized(8, y, area.width() - 17, 44);
        y += 46;
        if state.place == place || ui.hot == Some(act) || ui.hot == Some(drop) {
            ui.canvas.rounded(&one, CONTROL_RADIUS, if state.place == place { HAIRLINE } else { ELEVATED });
        }
        if ui.focus == Some(act) {
            ui.canvas.field(&one, CONTROL_RADIUS, INK, ELEVATED);
        }
        sign(ui.canvas, match at { 0 => MONITOR, IMMICH => PICTURE, _ => FOLDER }, one.left + 10, one.top + 13, 18, INK);
        let path = state.library.folders.get(at).map_or(String::new(), |path| ordner::names::text(path));
        let (name, below) = match (at, state.away.contains(&at)) {
            (IMMICH, _) => ("Immich".into(), connect::short(state)),
            (_, true) => (folder_name(state, at), "Nicht angeschlossen".into()),
            (0, _) => ("Dieser PC".into(), folder_name(state, 0)),
            _ => (folder_name(state, at), path),
        };
        let text = Rect::sized(one.left + 38, one.top + 4, one.width() - 70, 18);
        ui.text(&NORMAL, TEXT_SIZE, &text, &name, INK);
        ui.text(&NORMAL, 12, &text.moved(0, 18), &below, MUTED);
        ui.hit(one, act);
        if at > 0 && matches!(ui.hot, Some(hot) if hot == act || hot == drop) {
            let cross = Rect::sized(one.right - 28, one.top + 11, 22, 22);
            if ui.hot == Some(drop) {
                ui.canvas.rounded(&cross, 6, BORDER);
            }
            sign(ui.canvas, CROSS, cross.left + 3, cross.top + 3, 16, MUTED);
            ui.hit(cross, drop);
        } else if at == IMMICH {
            let mark = match state.link { Link::Bad(_) => WARNING, Link::Busy => RESTART, _ => CHECK };
            sign(ui.canvas, mark, one.right - 26, one.top + 14, 16, MUTED);
        }
    }
    ui.row(row(&mut y), PLUS, "Quelle verbinden", "", false, Act::Source);
}
/// Immich steht in der Seitenleiste nach den Ordnern.
const IMMICH: usize = usize::MAX;
fn head(state: &State, ui: &mut Ui) {
    let area = state.frame().head;
    ui.canvas.fill(&area, SURFACE);
    ui.canvas.fill(&Rect { top: area.bottom, bottom: area.bottom + 1, ..area }, HAIRLINE);
    let (mut right, top) = (area.right - EDGE, area.top + 11);
    // Von rechts nach links
    let place = |right: &mut i32, width: i32| {
        *right -= width + 8;
        Rect::sized(*right + 8, top, width, 34)
    };
    let line = Rect { left: area.left + EDGE, right: area.right - EDGE, ..area };
    if !state.chosen.is_empty() {
        let mut buttons: Vec<(&[Stroke], &str, Look, Act)> = [(CROSS, "Aufheben", Look::Plain, Act::Unpick)].into();
        if state.place == Place::Deleted {
            buttons.extend([(BIN, "Endgültig löschen", Look::Danger, Act::Delete), (RESTART, "Wiederherstellen", Look::Plain, Act::Restore)]);
        } else {
            buttons.push((BIN, "Löschen", Look::Danger, Act::Delete));
            if matches!(state.place, Place::Album(_)) {
                buttons.push((ALBUM, "Aus Album", Look::Plain, Act::FromAlbum));
            }
            buttons.extend([(ALBUM, "Zum Album", Look::Plain, Act::ToAlbum), (HEART, "Favorit", Look::Plain, Act::Like)]);
        }
        for (mark, text, look, act) in buttons {
            ui.button(place(&mut right, Ui::wide(text, true)), Some(mark), text, look, act);
        }
        return ui.text(&BOLD, 17, &Rect { right: right - 4, ..line }, &format!("{} ausgewählt", ordner::names::number(state.chosen.len() as u64)), INK);
    }
    if let Place::Album(_) = state.place {
        ui.button(place(&mut right, Ui::wide("Entfernen", false)), None, "Entfernen", Look::Plain, Act::DropAlbum);
        ui.button(place(&mut right, Ui::wide("Umbenennen", false)), None, "Umbenennen", Look::Plain, Act::RenameAlbum);
    } else if state.is_own() && !matches!(state.place, Place::Deleted | Place::Albums) {
        ui.button(place(&mut right, Ui::wide("Importieren", true)), Some(PLUS), "Importieren", Look::Plain, Act::Import);
    }
    let name = title(state);
    let spans = [("Jahre", Span::Years), ("Monate", Span::Months), ("Tage", Span::Days)];
    let widths = spans.map(|span| NORMAL.width(span.0, TEXT_SIZE) + 26);
    let all = widths.iter().sum::<i32>() + 4;
    let free = right - line.left;
    let search = (free - all - 8 - BOLD.width(&name, 17).min(220) - 20).clamp(120, 300);
    ui.field(place(&mut right, search), Some(if state.search.is_empty() { SEARCH } else { CROSS }), "Suchen", &state.search, state.typing && state.ask.is_none(), Act::Search);
    if !state.search.is_empty() {
        let field = ui.hits.last().unwrap().area;
        ui.hit(Rect { left: field.right - 34, ..field }, Act::Clear);
    }
    if matches!(state.place, Place::People | Place::Albums) {
        return ui.text(&BOLD, 17, &Rect { right: right - 4, ..line }, &name, INK);
    }
    let switch = place(&mut right, all);
    ui.canvas.rounded(&switch, CONTROL_RADIUS, ELEVATED);
    let mut left = switch.left + 2;
    for ((text, span), width) in spans.into_iter().zip(widths) {
        let (one, on) = (Rect::sized(left, switch.top + 2, width, 30), state.span == span);
        left += width;
        if ui.focus == Some(Act::Span(span)) {
            ui.canvas.rounded(&one.grown(2), CONTROL_RADIUS, INK);
        }
        if on || ui.hot == Some(Act::Span(span)) || ui.focus == Some(Act::Span(span)) {
            ui.canvas.rounded(&one, CONTROL_RADIUS - 2, if on { ACCENT } else { HAIRLINE });
        }
        ui.text(&NORMAL, TEXT_SIZE, &Rect { left: one.left + 13, ..one }, text, if on { ON_ACCENT } else { INK });
        ui.hit(one, Act::Span(span));
    }
    ui.text(&BOLD, 17, &Rect { right: right - 4, ..line }, &name, INK);
}
fn grid(state: &State, ui: &mut Ui) {
    let area = state.frame().grid;
    ui.canvas.fill(&area, SURFACE);
    let is_people = state.place == Place::People && state.length() > 0;
    if state.list.is_empty() && !is_people && state.shelf.is_empty() {
        return empty(state, ui, &area);
    }
    let first = ui.hits.len();
    if is_people {
        people::draw(state, ui);
    }
    if !state.shelf.is_empty() {
        albums::draw(state, ui);
    }
    let mut canvas = ui.canvas.clipped(&area);
    for row in state.rows.iter().filter(|row| row.top + row.height > state.scroll && row.top < state.scroll + area.height()) {
        let y = area.top + row.top - state.scroll;
        match &row.content {
            Content::Title(text, count) => {
                let middle = y + 12;
                let end = canvas.text(ui.cache, &BOLD, 15, area.left + EDGE, middle, text, INK);
                canvas.text(ui.cache, &NORMAL, SMALL_SIZE, end + 10, middle + 2, &amount(*count), MUTED);
            }
            Content::Tiles(tiles) => for tile in tiles {
                let one = Rect::sized(area.left + EDGE + tile.x, y, tile.width, row.height);
                let Some(photo) = state.photo(tile.id) else { continue };
                let chosen = state.chosen.contains(&tile.id);
                if state.keys && state.cursor == Some(tile.id) {
                    canvas.rounded(&one.grown(3), 9, INK);
                    canvas.rounded(&one.grown(1), 7, SURFACE);
                }
                match state.thumbs.get(&tile.id) {
                    Some(thumb) => {
                        // Bis das passende da ist, kann es noch das quadratische von der Seite „Alle Alben“ sein.
                        let part = middle(&canvas, &thumb.picture, &one);
                        picture(&mut canvas, &one, 6, &thumb.picture, part);
                    }
                    None => {
                        canvas.rounded(&one, 6, ELEVATED);
                        ui.stamps.sign(&mut canvas, if photo.broken { WARNING } else { PICTURE }, (one.left + one.right) / 2 - 12, (one.top + one.bottom) / 2 - 12, 24, FAINT);
                        if photo.broken && one.width() > 110 {
                            canvas.text_within(ui.cache, &NORMAL, 12, one.left + 10, one.bottom - 24, one.width() - 20, &photo.name(), MUTED);
                        }
                    }
                }
                let hot = matches!(ui.hot, Some(Act::Tile(id) | Act::Pick(id)) if id == tile.id);
                ui.hits.push(Hit { area: one.meet(&area), act: Act::Tile(tile.id), stop: false });
                // Von rechts nach links: Herz, Wolke, Dauer
                let mut right = one.right - 6;
                let mut pill = |canvas: &mut Canvas, width: i32| {
                    right -= width + 4;
                    let place = Rect::sized(right + 4, one.bottom - 30, width, 24);
                    (place.left > one.left).then(|| canvas.pill(&place, DARK)).map(|()| place)
                };
                if state.is_liked(photo) && state.place != Place::Deleted {
                    if let Some(place) = pill(&mut canvas, 24) {
                        heart(&mut canvas, place.left + 5, place.top + 5, 14, 0xffffff);
                    }
                }
                if let Some(far) = state.remote.get(tile.id) {
                    if let Some(place) = pill(&mut canvas, 24) {
                        ui.stamps.sign(&mut canvas, CLOUD, place.left + 5, place.top + 5, 14, 0xffffff);
                    }
                    if let Some(ms) = far.video {
                        let text = if ms > 0 { connect::length(ms) } else { "Video".into() };
                        if let Some(place) = pill(&mut canvas, NORMAL.width(&text, 12) + 34) {
                            ui.stamps.sign(&mut canvas, FILM, place.left + 8, place.top + 5, 14, 0xffffff);
                            canvas.text(ui.cache, &NORMAL, 12, place.left + 26, place.top + 4, &text, 0xffffff);
                        }
                    }
                }
                if let Where::Bin(_, when) = &photo.place {
                    let left = (crate::library::KEPT_DAYS - (state.now - when) / time::DAY).max(0);
                    let text = if left == 1 { "Noch 1 Tag".into() } else { format!("Noch {left} Tage") };
                    let place = Rect::sized(one.left + 6, one.bottom - 28, NORMAL.width(&text, 12) + 16, 22);
                    if place.right < one.right {
                        canvas.pill(&place, DARK);
                        canvas.text(ui.cache, &NORMAL, 12, place.left + 8, place.top + 3, &text, 0xffffff);
                    }
                }
                if (hot || chosen || !state.chosen.is_empty()) && tile.id < FAR {
                    let place = Rect::sized(one.left + 8, one.top + 8, 24, 24);
                    canvas.pill(&place, 0xffffff);
                    canvas.pill(&place.grown(-2), if chosen { ACCENT } else { 0x9a99a1 });
                    if chosen {
                        sign(&mut canvas, CHECK, place.left + 4, place.top + 4, 16, 0xffffff);
                    } else {
                        canvas.pill(&place.grown(-3), if ui.hot == Some(Act::Pick(tile.id)) { HAIRLINE } else { 0xffffff });
                    }
                    ui.hits.push(Hit { area: place.grown(4).meet(&area), act: Act::Pick(tile.id), stop: false });
                }
            },
        }
    }
    ui.hits[first..].iter_mut().for_each(|hit| hit.area = hit.area.meet(&area));
    if let Some(thumb) = state.thumb() {
        ui.canvas.pill(&thumb, if ui.hot == Some(Act::Thumb) { CONTROL } else { BORDER });
        ui.hits.push(Hit { area: Rect { left: area.right - 14, ..area }, act: Act::Thumb, stop: false });
    }
}
fn empty(state: &State, ui: &mut Ui, area: &Rect) {
    let (head, text) = if !state.search.is_empty() {
        ("Nichts gefunden", if state.place == Place::Albums {
            "Gesucht wird hier in den Namen der Alben."
        } else if state.link == Link::None {
            "Gesucht wird in Namen, Ordnern, Alben und im Datum, zum Beispiel „Dezember 2026“."
        } else {
            "Gesucht wird in Namen, Ordnern, Alben, Personen, Orten und im Datum, zum Beispiel „Dezember 2026“."
        })
    } else {
        match state.place {
            _ if state.busy && state.place != Place::Deleted => ("Fotos werden gelesen", "Das dauert nur einen Augenblick."),
            Place::Deleted => ("Nichts gelöscht", "Gelöschte Fotos bleiben 30 Tage hier und lassen sich zurückholen."),
            Place::Favorites => ("Noch keine Favoriten", "Das Herz an einem Foto legt es hier ab."),
            _ if !state.is_own() && state.link == Link::Busy => ("Immich wird gelesen", "Beim ersten Mal dauert das bei vielen Bildern ein paar Minuten."),
            Place::Immich | Place::Group(_) | Place::People => ("Hier ist noch nichts", "Was bei Immich dazukommt, steht nach dem nächsten Abgleich hier."),
            Place::Albums => ("Noch keine Alben", "„Neues Album“ in der Seitenleiste legt eins an."),
            Place::Album(_) => ("Das Album ist leer", "Fotos auswählen und auf „Zum Album“ klicken."),
            Place::Folder(at) if state.away.contains(&at) => ("Nicht angeschlossen", "Die Fotos sind wieder da, sobald der Datenträger angeschlossen ist."),
            _ => ("Noch keine Fotos", "Lege Bilder in den Ordner „Bilder“ oder hole sie mit „Importieren“ von einem Stick oder einer Kamera."),
        }
    };
    let (middle, top) = ((area.left + area.right) / 2, (area.top + area.bottom) / 2 - 60);
    sign(ui.canvas, PICTURE, middle - 22, top, 44, FAINT);
    let center = |ui: &mut Ui, font: &'static grafik::Font, size, y, text: &str, color| {
        let width = font.width(text, size).min(area.width() - 2 * EDGE);
        ui.text(font, size, &Rect::sized(middle - width / 2, y, width + 1, 24), text, color);
    };
    center(ui, &BOLD, 17, top + 56, head, INK);
    // In zwei Zeilen, wenn es nicht passt
    let (mut line, mut y) = (String::new(), top + 84);
    for word in text.split(' ') {
        if !line.is_empty() && NORMAL.width(&line, TEXT_SIZE) + NORMAL.width(word, TEXT_SIZE) > 420 {
            center(ui, &NORMAL, TEXT_SIZE, y, &line, MUTED);
            (line, y) = (String::new(), y + 22);
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    center(ui, &NORMAL, TEXT_SIZE, y, &line, MUTED);
}
fn foot(state: &State, ui: &mut Ui) {
    let area = state.frame().foot;
    ui.canvas.fill(&area, CANVAS);
    ui.canvas.fill(&Rect { bottom: area.top + 1, ..area }, HAIRLINE);
    let line = Rect { left: area.left + EDGE, right: area.right - EDGE, ..area };
    let many = |count: usize, one: &str, more: &str| if count == 1 { one.into() } else { format!("{} {more}", ordner::names::number(count as u64)) };
    let mut count = match state.place {
        Place::People => many(people::list(state).len(), "1 Person", "Personen"),
        Place::Albums => many(state.shelf.len(), "1 Album", "Alben"),
        _ => amount(state.list.len()),
    };
    if state.others > 0 && state.place == Place::All {
        count += &format!(", {} in Formaten, die Fotos noch nicht zeigt", ordner::names::number(state.others as u64));
    }
    ui.right(&NORMAL, SMALL_SIZE, &line, &count, MUTED);
    let (mark, text) = if !state.notice.is_empty() {
        (INFO, state.notice.as_str())
    } else if state.busy {
        (RESTART, "Fotos werden gelesen")
    } else if let Link::Bad(_) = state.link {
        (WARNING, "Immich fehlt gerade. Nichts davon gilt als gelöscht.")
    } else if state.link == Link::Busy {
        (RESTART, "Immich wird abgeglichen")
    } else if state.place == Place::Deleted {
        (INFO, "Nach 30 Tagen endgültig weg")
    } else {
        (CHECK, "Auf dem neuesten Stand")
    };
    sign(ui.canvas, mark, line.left, line.top + 9, 16, MUTED);
    ui.text(&NORMAL, SMALL_SIZE, &Rect { left: line.left + 24, right: line.right - NORMAL.width(&count, SMALL_SIZE) - 20, ..line }, text, MUTED);
}
fn viewer(state: &State, ui: &mut Ui) {
    let ((width, height), Some(viewer)) = (state.size, &state.viewer) else { return };
    let ground = Rect::new(0, 0, width - crate::state::SIDE, height);
    ui.canvas.fill(&ground, NIGHT);
    ui.hits.push(Hit { area: ground, act: Act::Picture, stop: false });
    let stage = state.stage();
    match (&viewer.shown, state.picture_area()) {
        (Some(shown), Some(area)) => {
            let part = [0, 0, i64::from(shown.width) * 256, i64::from(shown.height) * 256];
            let radius = if viewer.zoom == 100 && viewer.draft.is_none() { 6 } else { 0 };
            picture(&mut ui.canvas.clipped(&ground), &area, radius, shown, part);
        }
        _ => {
            let (middle, y) = ((stage.left + stage.right) / 2, (stage.top + stage.bottom) / 2);
            sign(ui.canvas, if viewer.failed { WARNING } else { PICTURE }, middle - 20, y - 40, 40, CONTROL);
            let text = if viewer.failed && viewer.id >= FAR && matches!(state.link, Link::Bad(_)) { "Immich ist nicht da, und das Bild ist hier noch nicht geladen" } else if viewer.failed { "Dieses Bild lässt sich nicht öffnen" } else { "Wird geöffnet" };
            let wide = NORMAL.width(text, TEXT_SIZE);
            ui.text(&NORMAL, TEXT_SIZE, &Rect::sized(middle - wide / 2, y + 12, wide + 1, 22), text, FAINT);
        }
    }
    let middle = (stage.top + stage.bottom) / 2;
    let in_library = viewer.id < FAR;
    if let Some(draft) = &viewer.draft {
        crop(state, ui, draft.crop);
    } else {
        if state.has_step(-1) {
            ui.round(Rect::sized(14, middle - 20, 40, 40), BACK, false, Act::Previous);
        }
        if state.has_step(1) {
            ui.round(Rect::sized(ground.right - 54, middle - 20, 40, 40), FORWARD, false, Act::Next);
        }
        let mut buttons: Vec<(&[Stroke], Act)> = Vec::new();
        if in_library {
            buttons.extend([(HEART, Act::Like), (ALBUM, Act::ToAlbum), (SLIDERS, Act::Edit), (RESTART, Act::Turn)]);
        }
        buttons.push((ZOOM, Act::Zoom));
        if in_library {
            buttons.push((BIN, Act::Delete));
        }
        let wide = buttons.len() as i32 * 44 + 8;
        let bar = Rect::sized((ground.right - wide) / 2, height - 64, wide, 48);
        ui.canvas.rounded(&bar, 14, DARK);
        let favorite = state.photo(viewer.id).is_some_and(|photo| photo.favorite);
        for (i, (mark, act)) in (0..).zip(buttons) {
            ui.round(Rect::sized(bar.left + 6 + 44 * i, bar.top + 4, 40, 40), mark, act == Act::Like && favorite, act);
        }
        // Die Maus sagt nicht, was ein Zeichen bedeutet, also steht es darüber.
        let hint = match ui.hot.or(ui.focus) {
            Some(Act::Like) => if favorite { "Kein Favorit mehr" } else { "Favorit" },
            Some(Act::ToAlbum) => "Zum Album",
            Some(Act::Edit) => "Bearbeiten",
            Some(Act::Turn) => "Drehen",
            Some(Act::Zoom) => "Vergrößern",
            Some(Act::Delete) => "Löschen",
            _ => "",
        };
        if let Some(over) = ui.hits.iter().find(|hit| Some(hit.act) == ui.hot.or(ui.focus)).map(|hit| hit.area).filter(|_| !hint.is_empty()) {
            let wide = NORMAL.width(hint, SMALL_SIZE) + 20;
            let tip = Rect::sized((over.left + over.right - wide) / 2, bar.top - 36, wide, 28);
            ui.canvas.rounded(&tip, 8, DARK);
            ui.text(&NORMAL, SMALL_SIZE, &Rect { left: tip.left + 10, ..tip }, hint, 0xf2f1f6);
        }
        ui.round(Rect::sized(14, 14, 40, 40), CROSS, false, Act::Back);
    }
    info(state, ui, Rect::new(ground.right, 0, width, height));
}
/// Der Rahmen zum Zuschneiden. Was wegfällt, ist dunkel.
fn crop(state: &State, ui: &mut Ui, crop: [u16; 4]) {
    let Some(area) = state.picture_area() else { return };
    let to = |from: i32, all: i32, at: u16| from + (i64::from(all) * i64::from(at) / i64::from(FULL)) as i32;
    let inner = Rect::new(to(area.left, area.width(), crop[0]), to(area.top, area.height(), crop[1]), to(area.left, area.width(), crop[2]), to(area.top, area.height(), crop[3]));
    for part in [Rect { bottom: inner.top, ..area }, Rect { top: inner.bottom, ..area }, Rect { right: inner.left, ..Rect { top: inner.top, bottom: inner.bottom, ..area } },
        Rect { left: inner.right, top: inner.top, bottom: inner.bottom, ..area }] {
        if !part.is_empty() {
            ui.canvas.blend(&part, NIGHT, 170);
        }
    }
    for line in [Rect { bottom: inner.top + 1, ..inner }, Rect { top: inner.bottom - 1, ..inner }, Rect { right: inner.left + 1, ..inner }, Rect { left: inner.right - 1, ..inner }] {
        ui.canvas.fill(&line, 0xffffff);
    }
    for (corner, (x, y)) in [(inner.left, inner.top), (inner.right, inner.top), (inner.left, inner.bottom), (inner.right, inner.bottom)].into_iter().enumerate() {
        ui.canvas.dot((x * 256, y * 256), 8 * 256, 0xffffff, 255);
        ui.hits.push(Hit { area: Rect::sized(x - 14, y - 14, 28, 28), act: Act::Crop(corner), stop: false });
    }
}
fn info(state: &State, ui: &mut Ui, area: Rect) {
    ui.canvas.fill(&area, CANVAS);
    let (Some(viewer), left, width) = (&state.viewer, area.left + 20, area.width() - 40) else { return };
    let Some(photo) = state.photo(viewer.id) else { return };
    let mut y = 20;
    if let Some(draft) = &viewer.draft {
        ui.head(left, y, width, "Bearbeiten");
        y += 34;
        for (i, name) in ["Helligkeit", "Kontrast", "Farbe"].into_iter().enumerate() {
            let value = draft.tone[i];
            ui.text(&NORMAL, TEXT_SIZE, &Rect::sized(left, y, width, 22), name, INK);
            ui.right(&NORMAL, SMALL_SIZE, &Rect::sized(left, y, width, 22), &if value > 0 { format!("+{value}") } else { format!("{value}") }, MUTED);
            let track = Rect::sized(left, y + 24, width, 24);
            let place = track.left + 8 + (i32::from(value) + 100) * (width - 16) / 200;
            let middle = track.left + width / 2;
            ui.canvas.pill(&Rect::sized(track.left, track.top + 10, width, 4), BORDER);
            ui.canvas.fill(&Rect::new(place.min(middle), track.top + 10, place.max(middle), track.top + 14), ACCENT);
            ui.canvas.dot((place * 256, (track.top + 12) * 256), 8 * 256, ACCENT, 255);
            ui.canvas.dot((place * 256, (track.top + 12) * 256), 5 * 256, SURFACE, 255);
            ui.hits.push(Hit { area: track, act: Act::Slider(i), stop: false });
            y += 62;
        }
        ui.button(Rect::sized(left, y, Ui::wide("Drehen", true), 34), Some(RESTART), "Drehen", Look::Plain, Act::Turn);
        y = ui.lines(SMALL_SIZE, left, y + 48, width, "Zum Zuschneiden die Ecken im Bild ziehen. Das Original bleibt unverändert.", MUTED);
        ui.button(Rect::sized(left, y + 12, Ui::wide("Zurücksetzen", false), 34), None, "Zurücksetzen", Look::Plain, Act::Reset);
        let done = Ui::wide("Fertig", false);
        let row = Rect::sized(area.right - 20 - done, area.bottom - 54, done, 34);
        let cancel = Ui::wide("Abbrechen", false);
        ui.button(Rect::sized(row.left - 8 - cancel, row.top, cancel, 34), None, "Abbrechen", Look::Plain, Act::Cancel);
        return ui.button(row, None, "Fertig", Look::Main, Act::Done);
    }
    ui.head(left, y, width, "Aufnahme");
    y += 32;
    let row = |ui: &mut Ui, y: &mut i32, mark: &[Stroke], text: &str, more: &str| {
        sign(ui.canvas, mark, left, *y + 2, 18, INK);
        let room = NORMAL.width(more, SMALL_SIZE);
        ui.text(&NORMAL, TEXT_SIZE, &Rect::sized(left + 30, *y, width - 38 - room, 22), text, INK);
        ui.right(&NORMAL, SMALL_SIZE, &Rect::sized(left, *y, width, 22), more, MUTED);
        *y += 32;
    };
    row(ui, &mut y, PICTURE, &photo.name(), "");
    row(ui, &mut y, CLOCK, &time::full(photo.taken, state.now), "");
    let size = if photo.width > 0 { format!("{} × {}", photo.width, photo.height) } else { "Größe unbekannt".into() };
    let far = state.far(viewer.id);
    let ours = !(FAR..LOOSE).contains(&viewer.id);
    row(ui, &mut y, ZOOM, &size, &if photo.size > 0 { ordner::names::size(photo.size) } else { String::new() });
    if let Some(far) = far.filter(|far| !far.spot.is_empty()) {
        row(ui, &mut y, SPOT, &far.spot, "");
    }
    if let Some(ms) = far.and_then(|far| far.video) {
        row(ui, &mut y, FILM, "Video", &if ms > 0 { connect::length(ms) } else { String::new() });
    }
    if far.is_some_and(|far| far.photo.favorite) {
        row(ui, &mut y, HEART, "Favorit bei Immich", "");
    }
    y += 14;
    ui.head(left, y, width, "Liegt hier");
    y += 32;
    let folder = ordner::names::parent(&photo.path).map_or(String::new(), |path| ordner::names::text(&path));
    if ours {
        row(ui, &mut y, MONITOR, "Dieser PC", "Original");
        y = ui.lines(SMALL_SIZE, left + 30, y - 6, width - 30, &folder, MUTED) + 14;
    }
    if let Some(far) = far {
        row(ui, &mut y, PICTURE, "Immich", "Original");
        y = ui.lines(SMALL_SIZE, left + 30, y - 6, width - 30, &state.server, MUTED) + 14;
        let text = match (ours, far.video, head::kind(&photo.path)) {
            (true, ..) => "",
            (_, Some(_), _) => "Zu sehen ist das Standbild. Abspielen kann Fotos Videos noch nicht.",
            (.., Some(head::Kind::Shown)) => "Ansehen geht hier, ändern in Immich.",
            _ => "Dieses Format öffnet Fotos noch nicht. Zu sehen ist die große Vorschau von Immich.",
        };
        if !text.is_empty() {
            y = ui.lines(SMALL_SIZE, left, y, width, text, MUTED) + 16;
        }
        let people = connect::groups(state, viewer.id, Kind::Person);
        if !people.is_empty() {
            ui.head(left, y, width, "Personen");
            y = ui.lines(TEXT_SIZE, left, y + 28, width, &people.join(", "), INK) + 16;
        }
    }
    if viewer.id >= LOOSE {
        ui.lines(SMALL_SIZE, left, y, width, "Dieses Foto gehört nicht zur Mediathek. Bearbeiten geht, wenn sein Ordner dazugehört.", MUTED);
        return;
    }
    let mut albums: Vec<&str> = state.library.albums.iter().filter(|album| album.photos.contains(&photo.id)).map(|album| album.name.as_str()).collect();
    albums.extend(connect::groups(state, viewer.id, Kind::Album));
    if !albums.is_empty() {
        ui.head(left, y, width, "Alben");
        y = ui.lines(TEXT_SIZE, left, y + 28, width, &albums.join(", "), INK) + 16;
    }
    if !photo.recipe.is_plain() {
        ui.head(left, y, width, "Bearbeitung");
        y = ui.lines(TEXT_SIZE, left, y + 30, width, &format!("{}. Das Original bleibt unverändert.", photo.recipe.words()), MUTED) + 10;
        let text = if viewer.original { "Bearbeitung zeigen" } else { "Original zeigen" };
        ui.button(Rect::sized(left, y, Ui::wide(text, false), 34), None, text, Look::Plain, Act::Original);
        ui.button(Rect::sized(left, y + 42, Ui::wide("Als Kopie speichern", false), 34), None, "Als Kopie speichern", Look::Plain, Act::SaveCopy);
    }
    if !state.notice.is_empty() {
        ui.lines(SMALL_SIZE, left, area.bottom - 60, width, &state.notice, MUTED);
    }
}
/// Wo im Dialog „Zu einem Album“ die Alben stehen. Es sind höchstens acht zu sehen, die übrigen durch Rollen.
pub fn album_list(state: &State) -> Rect {
    let (width, height) = state.size;
    let list = state.library.albums.len().min(((height - 260) / ROW).clamp(1, 8) as usize) as i32 * ROW;
    Rect::sized((width - 440) / 2 + 16, ((height - list - 180) / 2).max(8) + 58, 408, list)
}
fn dialog(state: &State, ask: &Ask, ui: &mut Ui) {
    let (width, height) = state.size;
    ui.canvas.blend(&Rect::new(0, 0, width, height), 0x000000, 90);
    let name = |id: u32| state.library.albums.iter().find(|album| album.id == id).map_or("", |album| album.name.as_str());
    let (head, text, yes, look) = match ask {
        Ask::Delete(ids) => (format!("{} löschen?", amount(ids.len())), match ids.iter().filter(|&&id| state.remote.mate(id).is_some()).count() {
            0 => "Liegt nur auf diesem PC. 30 Tage lang lässt es sich unter „Zuletzt gelöscht“ zurückholen.",
            count if count == ids.len() => "Gelöscht wird nur auf diesem PC, bei Immich bleibt es. Zurückholen geht hier 30 Tage lang.",
            _ => "Gelöscht wird nur auf diesem PC. Einige liegen auch bei Immich und bleiben dort. Zurückholen geht 30 Tage lang.",
        }.into(), "Löschen", Look::Danger),
        Ask::Destroy(ids) => (format!("{} endgültig löschen?", amount(ids.len())), "Das lässt sich nicht rückgängig machen.".into(), "Endgültig löschen", Look::Danger),
        Ask::ToAlbum(ids) => (format!("{} zu einem Album", amount(ids.len())), String::new(), "Neues Album", Look::Main),
        Ask::NewAlbum => ("Neues Album".into(), String::new(), "Anlegen", Look::Main),
        Ask::RenameAlbum(_) => ("Album umbenennen".into(), String::new(), "Umbenennen", Look::Main),
        Ask::DropAlbum(id) => (format!("Album „{}“ entfernen?", name(*id)), "Die Fotos darin bleiben in der Mediathek.".into(), "Entfernen", Look::Main),
        Ask::DropFolder(at) => (format!("„{}“ aus Fotos nehmen?", folder_name(state, *at)), "Der Ordner und seine Bilder bleiben, wo sie sind.".into(), "Herausnehmen", Look::Main),
        Ask::DropImmich => ("Immich trennen?".into(), "Der Schlüssel und alles, was hier von Immich gespeichert ist, wird gelöscht. Auf dem Server ändert sich nichts.".into(), "Trennen", Look::Main),
        Ask::Source => return connect::source(state, ui),
        Ask::Immich => return connect::immich(state, ui),
    };
    let area = album_list(state);
    let list = if area.is_empty() || !matches!(ask, Ask::ToAlbum(_)) { 0 } else { area.height() + 14 };
    let field = if state.has_name() { 50 } else { 0 };
    let words = if text.is_empty() { 0 } else { 52 };
    let high = 24 + 34 + list + field + words + 58;
    let card = connect::card(state, ui, high, &head);
    let (left, inner) = (card.left + 24, card.width() - 48);
    let mut y = card.top + 58;
    if list > 0 {
        let (albums, shown) = (&state.library.albums, (area.height() / ROW) as usize);
        let bar = State::bar(area, albums.len() as i32 * ROW, state.slide);
        let wide = area.width() - if bar.is_some() { 16 } else { 0 };
        let from = ((state.slide / ROW) as usize).min(albums.len() - shown);
        for (row, album) in (0..).zip(&albums[from..from + shown]) {
            ui.row(Rect::sized(area.left, area.top + row * ROW, wide, ROW - 2), ALBUM, &album.name, &ordner::names::number(state.count(Place::Album(album.id)) as u64), false, Act::Album(album.id));
        }
        if let Some(bar) = bar {
            ui.canvas.pill(&bar, if ui.hot == Some(Act::Thumb) { CONTROL } else { BORDER });
            ui.hits.push(Hit { area: Rect { left: area.right - 14, ..area }, act: Act::Thumb, stop: false });
        }
        y += list;
    }
    if state.has_name() {
        ui.field(Rect::sized(left, y, inner, 36), None, "Name des Albums", &state.name, true, Act::Name);
    }
    if !text.is_empty() {
        ui.lines(TEXT_SIZE, left, y, inner, &text, MUTED);
    }
    connect::buttons(ui, &card, yes, look);
}
