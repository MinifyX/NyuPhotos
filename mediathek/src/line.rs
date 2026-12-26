// SPDX-License-Identifier: GPL-3.0-or-later
//! Die Zeitleiste: Gruppen nach Tag, Monat oder Jahr und darin Reihen, die genau so breit sind wie das Fenster
use crate::{time, Moment};
use alloc::{string::String, vec::Vec};

/// Zwischen zwei Bildern
pub const GAP: i32 = 6;
pub const TITLE: i32 = 40;
/// So weit zurück steht jeder Tag für sich, davor nur noch der Monat.
const FRESH: i64 = 31;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Span {
    Years,
    Months,
    Days,
}
impl Span {
    /// So hoch ist eine Reihe ungefähr.
    pub fn height(self) -> i32 {
        match self {
            Span::Years => 84,
            Span::Months => 116,
            Span::Days => 160,
        }
    }
    fn title(self, time: Moment, now: Moment) -> String {
        match self {
            Span::Years => alloc::format!("{}", time::date(time).0),
            Span::Days if now - time < FRESH * time::DAY && time - now < time::DAY => time::day_title(time, now),
            _ => time::month_title(time, now),
        }
    }
}
/// Ein Foto in einer Reihe
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Tile {
    pub id: u32,
    pub x: i32,
    pub width: i32,
}
#[derive(Clone, PartialEq, Debug)]
pub enum Content {
    /// Überschrift und wie viele Fotos darunter stehen
    Title(String, usize),
    Tiles(Vec<Tile>),
}
#[derive(Clone, PartialEq, Debug)]
pub struct Row {
    pub top: i32,
    pub height: i32,
    pub content: Content,
}
/// Reihen aus Fotos, das neueste zuerst. Zu jedem gehören Nummer, Zeit und Maße. Ohne `span` gibt es keine Überschriften.
pub fn rows(photos: &[(u32, Moment, (u32, u32))], span: Option<Span>, width: i32, now: Moment) -> Vec<Row> {
    let (mut all, mut top, mut at) = (Vec::new(), 0, 0);
    let width = width.max(120);
    while at < photos.len() {
        let mut end = photos.len();
        if let Some(span) = span {
            let title = span.title(photos[at].1, now);
            end = at + photos[at..].iter().position(|photo| span.title(photo.1, now) != title).unwrap_or(photos.len() - at);
            all.push(Row { top, height: TITLE, content: Content::Title(title, end - at) });
            top += TITLE;
        }
        fill(&photos[at..end], span.unwrap_or(Span::Days).height(), width, &mut top, &mut all);
        at = end;
    }
    all
}
fn fill(photos: &[(u32, Moment, (u32, u32))], wanted: i32, width: i32, top: &mut i32, all: &mut Vec<Row>) {
    let mut at = 0;
    while at < photos.len() {
        // Breite im Verhältnis zur Höhe, in Tausendsteln. Panoramen und Streifen zeigt die Reihe angeschnitten.
        let ratio = |photo: &(u32, Moment, (u32, u32))| (u64::from(photo.2.0) * 1000 / u64::from(photo.2.1.max(1))).clamp(500, 2600) as i32;
        let (mut sum, mut count) = (0, 0);
        let height = |sum: i32, count: i32| ((width - GAP * (count - 1)).max(1) * 1000 / sum.max(1)).max(1);
        // So viele, dass die Höhe der gewünschten am nächsten kommt
        let full = loop {
            let Some(photo) = photos.get(at + count) else { break false };
            let before = if count > 0 { height(sum, count as i32) } else { i32::MAX };
            sum += ratio(photo);
            count += 1;
            let after = height(sum, count as i32);
            if after <= wanted {
                if before != i32::MAX && before - wanted < wanted - after {
                    sum -= ratio(photo);
                    count -= 1;
                }
                break true;
            }
        };
        let (high, mut x) = (if full { height(sum, count as i32) } else { wanted }, 0);
        let tiles = photos[at..at + count].iter().enumerate().map(|(i, photo)| {
            let last = full && i + 1 == count;
            let tile = Tile { id: photo.0, x, width: if last { width - x } else { (ratio(photo) * high / 1000).min(width - x) } };
            x += tile.width + GAP;
            tile
        }).collect();
        all.push(Row { top: *top, height: high, content: Content::Tiles(tiles) });
        *top += high + GAP;
        at += count;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(year: u16, month: u16, day: u16) -> Moment {
        time::moment([year, month, day, 12, 0, 0]).unwrap()
    }
    #[test]
    fn groups() {
        let now = at(2026, 12, 26);
        let photos: Vec<_> = [now, at(2026, 12, 23), at(2026, 12, 23), at(2026, 11, 20), at(2026, 11, 2), at(2025, 5, 5)].iter().enumerate().map(|(i, &time)| (i as u32, time, (3, 2))).collect();
        let titles = |span| rows(&photos, Some(span), 1000, now).into_iter().filter_map(|row| if let Content::Title(text, count) = row.content { Some(alloc::format!("{text} {count}")) } else { None }).collect::<Vec<_>>();
        assert_eq!(titles(Span::Days), ["Heute 1", "Mittwoch, 23. Dezember 2", "November 2", "Mai 2025 1"]);
        assert_eq!(titles(Span::Months), ["Dezember 3", "November 2", "Mai 2025 1"]);
        assert_eq!(titles(Span::Years), ["2026 5", "2025 1"]);
    }
    /// Jede volle Reihe reicht genau bis zum Rand, keine steht über, jedes Foto kommt genau einmal vor.
    #[test]
    fn rows_fit() {
        let mut seed = 5u32;
        let mut next = |most: u32| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) % most
        };
        for width in [120, 400, 866, 1900] {
            let photos: Vec<_> = (0..500).map(|id| (id, 0, (next(6000), next(6000)))).collect();
            let all = rows(&photos, None, width, 0);
            let mut ids = Vec::new();
            for (i, row) in all.iter().enumerate() {
                let Content::Tiles(tiles) = &row.content else { panic!() };
                assert!(tiles.windows(2).all(|two| two[1].x == two[0].x + two[0].width + GAP) && tiles.iter().all(|tile| tile.width > 0));
                let end = tiles.last().unwrap().x + tiles.last().unwrap().width;
                assert!(if i + 1 < all.len() { end == width } else { end <= width }, "{width}: {end}");
                assert!(i == 0 || row.top == all[i - 1].top + all[i - 1].height + GAP);
                ids.extend(tiles.iter().map(|tile| tile.id));
            }
            assert!(ids.iter().copied().eq(0..500));
        }
    }
}
