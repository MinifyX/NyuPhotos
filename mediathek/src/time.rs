// SPDX-License-Identifier: GPL-3.0-or-later
//! Kalender: vom Augenblick zum Tag und zu dem, was darüber steht
use crate::Moment;
use alloc::{format, string::String};

pub const DAY: i64 = 86_400;
const MONTHS: [&str; 12] = ["Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember"];
const WEEK: [&str; 7] = ["Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag", "Sonntag"];

/// Tage seit 1970
fn days(year: i64, month: i64, day: i64) -> i64 {
    // Das Jahr beginnt hier im März, dann steht der Schalttag am Ende.
    let (year, month) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let (era, rest) = (year.div_euclid(400), year.rem_euclid(400));
    era * 146_097 + rest * 365 + rest / 4 - rest / 100 + (153 * month + 2) / 5 + day - 1 - 719_468
}
/// Jahr, Monat und Tag
pub fn date(time: Moment) -> (i64, u32, u32) {
    let all = time.div_euclid(DAY) + 719_468;
    let (era, day) = (all.div_euclid(146_097), all.rem_euclid(146_097));
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let (day, month) = (day - (153 * month + 2) / 5 + 1, if month < 10 { month + 3 } else { month - 9 });
    (era * 400 + year + i64::from(month <= 2), month as u32, day as u32)
}
/// Aus Jahr, Monat, Tag, Stunde, Minute, Sekunde. Den 31. Februar einer verstellten Kamera gibt es nicht.
pub fn moment(parts: [u16; 6]) -> Option<Moment> {
    let [year, month, day, hour, minute, second] = parts.map(i64::from);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let time = days(year, month, day) * DAY + hour * 3600 + minute * 60 + second;
    (date(time) == (year, month as u32, day as u32)).then_some(time)
}
/// `Heute`, `Mittwoch, 23. Dezember` oder mit Jahr, wenn es nicht das laufende ist
pub fn day_title(time: Moment, now: Moment) -> String {
    let (year, month, day) = date(time);
    match now.div_euclid(DAY) - time.div_euclid(DAY) {
        0 => return "Heute".into(),
        1 => return "Gestern".into(),
        _ => {}
    }
    let name = MONTHS[month as usize - 1];
    if year == date(now).0 {
        // Der 1. Januar 1970 war ein Donnerstag.
        format!("{}, {day}. {name}", WEEK[(time.div_euclid(DAY) + 3).rem_euclid(7) as usize])
    } else {
        format!("{day}. {name} {year}")
    }
}
pub fn month_title(time: Moment, now: Moment) -> String {
    let (year, month, _) = date(time);
    let name = MONTHS[month as usize - 1];
    if year == date(now).0 { name.into() } else { format!("{name} {year}") }
}
/// `Heute, 11:20`
pub fn full(time: Moment, now: Moment) -> String {
    let minutes = time.rem_euclid(DAY) / 60;
    format!("{}, {}:{:02}", day_title(time, now), minutes / 60, minutes % 60)
}
/// Der Monat als Name eines Ordners: `2026-12`
pub fn folder(time: Moment) -> String {
    let (year, month, _) = date(time);
    format!("{year:04}-{month:02}")
}
/// Steht dieses Wort in seinem Datum? Klein geschrieben: `2026`, `dezember`, `mittwoch`
pub fn has_word(time: Moment, word: &str) -> bool {
    let (year, month, _) = date(time);
    let week = WEEK[(time.div_euclid(DAY) + 3).rem_euclid(7) as usize];
    format!("{year}") == word || word.chars().count() > 2 && [MONTHS[month as usize - 1], week].iter().any(|name| name.to_lowercase().starts_with(word))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar() {
        assert!(date(0) == (1970, 1, 1) && date(-1) == (1969, 12, 31));
        for parts in [[1800, 1, 1, 0, 0, 0], [2000, 2, 29, 1, 2, 3], [2024, 2, 29, 23, 59, 59], [2026, 12, 26, 11, 20, 0], [2100, 3, 1, 0, 0, 0]] {
            let time = moment(parts).unwrap();
            assert!(date(time) == (parts[0].into(), parts[1].into(), parts[2].into()), "{parts:?}");
        }
        assert!(moment([2025, 2, 29, 0, 0, 0]).is_none() && moment([2100, 2, 29, 0, 0, 0]).is_none() && moment([2026, 13, 1, 0, 0, 0]).is_none());
        let mut last = moment([1899, 12, 31, 0, 0, 0]).unwrap();
        for _ in 0..90_000 {
            let next = last + DAY;
            let (a, b) = (date(last), date(next));
            assert!(b.2 == a.2 + 1 || b.2 == 1 && a.2 >= 28, "{a:?} {b:?}");
            last = next;
        }
    }
    #[test]
    fn titles() {
        let now = moment([2026, 12, 26, 12, 0, 0]).unwrap();
        let at = |parts| moment(parts).unwrap();
        assert_eq!(day_title(at([2026, 12, 26, 0, 0, 0]), now), "Heute");
        assert_eq!(day_title(at([2026, 12, 25, 23, 59, 0]), now), "Gestern");
        assert_eq!(day_title(at([2026, 12, 23, 1, 0, 0]), now), "Mittwoch, 23. Dezember");
        assert_eq!(day_title(at([2025, 12, 23, 1, 0, 0]), now), "23. Dezember 2025");
        assert_eq!(month_title(at([2026, 11, 3, 1, 0, 0]), now), "November");
        assert_eq!(full(at([2026, 12, 26, 9, 5, 0]), now), "Heute, 9:05");
        assert_eq!(folder(at([2026, 3, 26, 9, 5, 0])), "2026-03");
        assert!(has_word(now, "2026") && has_word(now, "dez") && has_word(now, "samstag") && !has_word(now, "de") && !has_word(now, "mai"));
    }
}
