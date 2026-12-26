// SPDX-License-Identifier: GPL-3.0-or-later
//! Misst, was das Fenster mit vielen Bildern zu tun hat. Der Server ist nachgebaut und antwortet sofort, denn auf ihn wartet das Fenster nie:
//! `cargo run --release --locked -p mediathek --example viele -- [BILDER BEI IMMICH] [FOTOS AUF DEM PC]`

use grafik::{png::Picture, Scale, Surface, TextCache};
use mediathek::immich::{Fail, Net, Way, Which};
use mediathek::remote::{self, News, Remote};
use mediathek::state::*;
use mediathek::*;
use std::time::Instant;

const FIRST: i64 = 1_300_000_000;
struct Server(usize);
impl Server {
    fn item(i: usize) -> String {
        let at = FIRST + i as i64 * 9000;
        let ((year, month, day), rest) = (time::date(at), at.rem_euclid(time::DAY));
        let (hour, minute, second) = (rest / 3600, rest / 60 % 60, rest % 60);
        let when = format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.000Z");
        let people = if i % 3 == 0 { format!(r#"[{{"id":"{:08x}-0000-4000-8000-000000000001","name":"","isHidden":false}}]"#, i % 40) } else { "[]".into() };
        // Die ersten sind dieselben wie auf dem PC.
        let mut sum = [0; 20];
        sum[..8].copy_from_slice(&(i as u64).to_le_bytes());
        format!(r#"{{"id":"{i:08x}-0000-4000-8000-000000000000","checksum":"{}","originalFileName":"IMG_{i:05}.jpg","localDateTime":"{when}","updatedAt":"{when}","fileCreatedAt":"{when}","type":"IMAGE","isFavorite":{},"width":4000,"height":{},"duration":null,"thumbhash":"3OcRJYB4d3h/iIeHeEh3eIhw+j2w","exifInfo":{{"city":"Husum","state":"Schleswig-Holstein","country":"Deutschland","fileSizeInByte":{}}},"people":{people}}}"#,
            base64(&sum), i % 50 == 0, 2000 + i % 5 * 500, 1_000_000 + i)
    }
}
fn base64(data: &[u8]) -> String {
    const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    data.chunks(3).flat_map(|three| {
        let all = (0..3).fold(0u32, |all, i| all << 8 | u32::from(*three.get(i).unwrap_or(&0)));
        (0..4).map(move |i| if i <= three.len() { SIGNS[(all >> (18 - 6 * i) & 63) as usize] as char } else { '=' })
    }).collect()
}
impl Net for Server {
    fn ask(&mut self, way: &Way) -> Result<Vec<u8>, Fail> {
        let page = |all: Vec<usize>, cursor: &Option<String>| {
            let from: usize = cursor.as_ref().map_or(0, |cursor| cursor.parse().expect("eine Zahl"));
            let items: Vec<String> = all.iter().skip(from).take(1000).map(|&i| Self::item(i)).collect();
            let next = if from + 1000 < all.len() { format!(r#""{}""#, from + 1000) } else { "null".into() };
            format!(r#"{{"assets":{{"items":[{}],"nextCursor":{next}}}}}"#, items.join(","))
        };
        Ok(match way {
            Way::People(_) => format!(r#"{{"people":[{}],"hasNextPage":false}}"#, (0..40).map(|i| format!(r#"{{"id":"{i:08x}-0000-4000-8000-000000000001","name":"Person {i}","isHidden":false}}"#)).collect::<Vec<_>>().join(",")),
            Way::Albums => format!("[{}]", (0..100).map(|i| format!(r#"{{"id":"{i:08x}-0000-4000-8000-000000000002","albumName":"Album {i}","assetCount":500,"updatedAt":"2026-01-01T00:00:00.000Z"}}"#)).collect::<Vec<_>>().join(",")),
            Way::Count => format!(r#"[{{"timeBucket":"2026-01-01","count":{}}}]"#, self.0),
            Way::Pictures(Which::Album(key), cursor) => page((0..500).map(|i| (i * 7 + usize::from(key[3]) * 400) % self.0).collect(), cursor),
            Way::Pictures(Which::Since(_), cursor) => page(Vec::new(), cursor),
            Way::Pictures(_, cursor) => page((0..self.0).rev().collect(), cursor),
            _ => return Err(Fail::Missing),
        }.into_bytes())
    }
}

fn timed<T>(name: &str, work: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let result = work();
    println!("{name}: {:.1} ms", start.elapsed().as_secs_f64() * 1000.0);
    result
}
fn main() {
    let args: Vec<usize> = std::env::args().skip(1).map(|arg| arg.parse().expect("eine Zahl")).collect();
    let (far, local) = (args.first().copied().unwrap_or(50_000), args.get(1).copied().unwrap_or(10_000));
    let units = ordner::names::units;
    let now = FIRST + (far as i64 + 100) * 9000;
    let mut library = Library::default();
    library.add_folder(units(r"C:\Bilder"));
    let seen = (0..local).map(|i| Seen { path: units(&format!(r"C:\Bilder\IMG_{i:05}.jpg")), size: 1_000_000 + i as u64, changed: i as u64, local: FIRST + i as i64 * 9000, away: false }).collect();
    library.merge(&units(r"C:\Bilder"), seen, true);
    for photo in &mut library.photos {
        (photo.width, photo.height, photo.known) = (4000, 3000, true);
    }
    let mut state = State::new(library, now);
    state.resize(1120, 760, Scale::ONE);
    let (mut surface, mut cache) = (Surface::new(1120, 760, 0).expect("eine Fläche"), TextCache::new());
    let mut scroll = |state: &mut State, name: &str| {
        let (mut all, mut wishes, steps) = (Vec::new(), 0, 300);
        for step in 0..steps {
            let start = Instant::now();
            state.wheel(if step < steps / 2 { -240 } else { 240 }, 600, 400);
            let wanted = state.wanted();
            wishes += wanted.len();
            for Wish { id, width, height, .. } in wanted {
                let changed = state.photo(id).expect("da").changed;
                state.thumbs.insert(id, Thumb { picture: Picture { width, height, pixels: vec![0x80_8080; (width * height) as usize] }, changed, recipe: Recipe::default() });
            }
            state.tidy();
            view::draw(state, &mut surface, &mut cache);
            all.push(start.elapsed().as_secs_f64() * 1000.0);
        }
        all.sort_by(f64::total_cmp);
        println!("{name}: Mitte {:.1} ms, 99 % unter {:.1} ms, höchstens {:.1} ms, {wishes} Vorschaubilder", all[steps / 2], all[steps * 99 / 100], all[steps - 1]);
    };
    timed("Zeitleiste ordnen, nur dieser PC", || state.refresh());
    scroll(&mut state, "Rollen, nur dieser PC");

    let (mut news, known) = (Vec::new(), state.remote.known());
    timed("Abgleich im Hintergrund", || remote::sync(&mut Server(far), known, now, &mut |one| news.push(one))).expect("gut");
    let (mut slowest, mut all) = (0f64, 0f64);
    for one in news {
        let what = if matches!(one, News::Timeline(_)) { "Zeitleiste" } else { "" };
        let start = Instant::now();
        state.remote.apply(one);
        let took = start.elapsed().as_secs_f64() * 1000.0;
        if !what.is_empty() {
            println!("Eintragen, {what}: {took:.1} ms");
        }
        (slowest, all) = (slowest.max(took), all + took);
    }
    println!("Eintragen: zusammen {all:.1} ms, höchstens {slowest:.1} ms am Stück");
    let sums = |i: usize| (0..8).fold([0; 20], |mut sum: [u8; 20], at| { sum[at] = (i as u64).to_le_bytes()[at]; sum });
    let open = timed("Welche Dateien berechnen", || state.remote.unknown(&state.library));
    assert_eq!(open.len(), local.min(far));
    state.remote.sums = open.into_iter().map(|(id, _, changed)| (id, (changed, sums(changed as usize)))).collect();
    timed("Paare suchen", || state.remote.pair(&state.library));
    timed("Zeitleiste ordnen", || state.refresh());
    assert_eq!(state.count(Place::All), far.max(local));
    timed("Was ein Abgleich vorher wissen muss", || state.remote.known());
    let data = timed("Verzeichnis schreiben", || state.remote.write());
    println!("Verzeichnis: {:.1} MB", data.len() as f64 / 1e6);
    timed("Verzeichnis lesen", || Remote::read(&data)).expect("lesbar");
    scroll(&mut state, "Rollen mit Immich");
    for i in 0..500 {
        let id = state.library.number();
        let photos = state.library.photos.iter().map(|photo| photo.id).skip(i * 17 % local.max(1)).take(200).collect();
        state.library.albums.push(Album { id, name: format!("Mein Album {i}"), photos });
    }
    timed("Zeitleiste ordnen mit 500 Alben mehr", || state.refresh());
    timed("„Alle Alben“ öffnen", || state.act(Act::Place(Place::Albums), false));
    scroll(&mut state, "Rollen in „Alle Alben“");
    state.act(Act::Place(Place::All), false);
    state.typing = true;
    timed("Ein Buchstabe in der Suche", || state.letter('h'));
}
