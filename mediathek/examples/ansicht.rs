// SPDX-License-Identifier: GPL-3.0-or-later
//! Zeichnet die Ansichten von „Fotos“ ohne NyuOS, zum Ansehen: `cargo run -p mediathek --example ansicht -- BILDER ZIEL [PROZENT]`. In
//! BILDER liegen ein paar JPEG, in ZIEL entstehen Bilder im einfachen Format PPM. PROZENT ist die Vergrößerung des Bildschirms.
use grafik::{png::Picture, Scale, Surface, TextCache};
use mediathek::{state::*, *};
use std::fs;

fn main() {
    let all: Vec<String> = std::env::args().collect();
    let [_, from, to, percent @ ..] = &all[..] else { panic!("Aufruf: ansicht BILDER ZIEL [PROZENT]") };
    let scale = Scale::new(percent.first().map_or(100, |percent| percent.parse().unwrap()));
    let mut files: Vec<_> = fs::read_dir(from).unwrap().map(|file| file.unwrap().path()).collect();
    files.sort();
    let pictures: Vec<Picture> = files.iter().map(|file| grafik::jpeg::read_up_to(&fs::read(file).unwrap(), 16_384).unwrap()).collect();
    let units = ordner::names::units;
    let now = time::moment([2026, 12, 26, 14, 5, 0]).unwrap();
    let mut library = Library::default();
    library.add_folder(units(r"C:\Benutzer\Nutzer\Bilder"));
    library.add_folder(units(r"E:\Kamera"));
    let names = ["Leuchtturm", "Segelboote", "Strand", "Ballons", "Düne", "Berge", "Stadt", "Polarlicht", "Zelt", "Bergsee", "Herbst", "Wald", "Haus am See", "Mohn"];
    let ago = [0, 0, 0, 0, 0, 0, 0, 3, 3, 3, 40, 41, 42, 44, 45, 46, 47];
    let seen = (0..pictures.len() * 3).map(|i| {
        let place = i % pictures.len();
        let folder = if i % 5 == 4 { r"E:\Kamera" } else { r"C:\Benutzer\Nutzer\Bilder" };
        let local = now - (ago[place] + (i / pictures.len()) as i64 * 60) * time::DAY - i as i64 * 600;
        Seen { path: units(&format!(r"{folder}\{} {i}.jpg", names[place % names.len()])), size: 2_100_000 + i as u64 * 7000, changed: i as u64, local }
    }).collect::<Vec<_>>();
    for folder in library.folders.clone() {
        library.merge(&folder, seen.iter().filter(|seen| ordner::names::inside(&folder, &seen.path)).cloned().collect(), true);
    }
    let picture = |photo: &Photo| &pictures[photo.changed as usize % pictures.len()];
    for photo in &mut library.photos {
        let picture = picture(photo);
        (photo.width, photo.height, photo.known) = (picture.width as u32 * 2, picture.height as u32 * 2, true);
        photo.favorite = photo.changed % 7 == 0;
    }
    for (name, part) in [("Garten", 4), ("Nordsee 2026", 3)] {
        let id = library.number();
        library.albums.push(Album { id, name: name.into(), photos: library.photos.iter().map(|photo| photo.id).filter(|id| id % part == 0).collect() });
    }
    let mut state = State::new(library, now);
    (state.busy, state.others) = (false, 3);
    let mut cache = TextCache::new();
    let mut shot = |state: &mut State, name: &str| {
        for Wish { id, width, height, .. } in state.wanted() {
            let photo = state.photo(id).unwrap().clone();
            let ready = photo.recipe.apply(picture(&photo), true);
            let thumb = Picture { width, height, pixels: grafik::cover(&ready, width, height) };
            state.thumbs.insert(id, Thumb { picture: thumb, changed: photo.changed, recipe: photo.recipe });
        }
        for job in std::mem::take(&mut state.jobs) {
            if let Job::Load(id, full) = job {
                let picture = picture(state.photo(id).unwrap());
                let copy = Picture { width: picture.width, height: picture.height, pixels: picture.pixels.clone() };
                state.loaded(id, Some(copy), (picture.width as u32 * 2, picture.height as u32 * 2), full);
            }
        }
        let mut surface = Surface::scaled(state.size.0, state.size.1, scale, 0).unwrap();
        let (width, height) = (surface.bounds().width(), surface.bounds().height());
        view::draw(state, &mut surface, &mut cache);
        let begun = std::time::Instant::now();
        view::draw(state, &mut surface, &mut cache);
        println!("{name}: {:.1} ms", begun.elapsed().as_secs_f64() * 1000.0);
        let mut out = format!("P6 {width} {height} 255\n").into_bytes();
        (0..height).for_each(|y| out.extend(surface.read(y).iter().flat_map(|color| [16, 8, 0].map(|shift| (color >> shift) as u8))));
        fs::write(std::path::Path::new(to).join(format!("{name}.ppm")), out).unwrap();
    };
    state.resize(scale.to(1120), scale.to(760), scale);
    shot(&mut state, "1-tage");
    let ids = state.list.clone();
    state.hot = Some(Act::Tile(ids[2]));
    state.act(Act::Pick(ids[0]), true);
    state.act(Act::Pick(ids[3]), true);
    shot(&mut state, "2-gewählt");
    state.act(Act::ToAlbum, false);
    "Urlaub".chars().for_each(|c| state.letter(c));
    shot(&mut state, "3-album");
    state.act(Act::No, false);
    state.act(Act::Unpick, false);
    state.act(Act::Span(line::Span::Years), false);
    shot(&mut state, "4-jahre");
    state.act(Act::Span(line::Span::Days), false);
    state.library.get_mut(ids[0]).unwrap().recipe = Recipe { tone: [25, 0, 0], crop: [500, 0, 9500, 10_000], turns: 0 };
    state.open(ids[0]);
    state.hot = Some(Act::Edit);
    shot(&mut state, "5-foto");
    state.act(Act::Edit, false);
    state.act(Act::Turn, false);
    shot(&mut state, "6-bearbeiten");
    state.act(Act::Cancel, false);
    state.act(Act::Delete, false);
    shot(&mut state, "7-löschen");
    state.act(Act::No, false);
    state.act(Act::Back, false);
    for (i, id) in ids[..4].iter().enumerate() {
        state.library.throw(*id, units("x"), now - i as i64 * 9 * time::DAY);
    }
    state.moved();
    state.act(Act::Place(Place::Deleted), false);
    shot(&mut state, "8-gelöscht");
    state.act(Act::Place(Place::All), false);
    "gibt es nicht".chars().for_each(|c| {
        state.typing = true;
        state.letter(c);
    });
    state.resize(scale.to(820), scale.to(520), scale);
    shot(&mut state, "9-schmal");
}
