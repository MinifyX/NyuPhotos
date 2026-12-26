// SPDX-License-Identifier: GPL-3.0-or-later
//! Eine Zeile zum Tippen: Suche, Name eines Albums, Adresse und Schlüssel
use crate::immich::wipe;
use alloc::{string::String, vec::Vec};

const MOST: usize = 80;

#[derive(Default, Clone)]
pub struct Field {
    text: Vec<char>,
    /// Davor blinkt die Marke.
    at: usize,
    /// So viele Zeichen passen hinein. 0 = so viele wie in einen Namen
    most: usize,
    /// Zeigt nur Punkte.
    hidden: bool,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Key {
    Left,
    Right,
    Home,
    End,
    Back,
    Delete,
}
impl Field {
    pub fn new(text: &str) -> Self {
        Field::wide(text, MOST, false)
    }
    /// Der Platz ist von Anfang an da: Sonst zöge der Text beim Wachsen um, und `wipe` träfe nur die letzte Stelle.
    pub fn wide(text: &str, most: usize, hidden: bool) -> Self {
        let mut own = Vec::with_capacity(most);
        own.extend(text.chars().take(most));
        Field { at: own.len(), text: own, most, hidden }
    }
    fn show(&self, part: &[char]) -> String {
        part.iter().map(|&c| if self.hidden { '•' } else { c }).collect()
    }
    /// Was zu sehen ist
    pub fn text(&self) -> String {
        self.show(&self.text)
    }
    /// Was zu sehen ist und vor der Marke steht
    pub fn before(&self) -> String {
        self.show(&self.text[..self.at])
    }
    /// Was wirklich darin steht
    pub fn value(&self) -> String {
        self.text.iter().collect()
    }
    /// Überschreibt alles, auch was schon gelöscht war.
    pub fn wipe(&mut self) {
        self.text.resize(self.text.capacity(), '\0');
        wipe(&mut self.text);
        self.text.clear();
        self.at = 0;
    }
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }
    /// Steuerzeichen kommen nicht hinein, auch nicht aus der Zwischenablage.
    pub fn put(&mut self, c: char) {
        if !c.is_control() && self.text.len() < if self.most == 0 { MOST } else { self.most } {
            self.text.insert(self.at, c);
            self.at += 1;
        }
    }
    pub fn press(&mut self, key: Key) {
        match key {
            Key::Left => self.at = self.at.saturating_sub(1),
            Key::Right => self.at = (self.at + 1).min(self.text.len()),
            Key::Home => self.at = 0,
            Key::End => self.at = self.text.len(),
            Key::Back if self.at > 0 => {
                self.at -= 1;
                self.text.remove(self.at);
            }
            Key::Delete if self.at < self.text.len() => drop(self.text.remove(self.at)),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing() {
        let mut field = Field::new("Nrdsee");
        [Key::Home, Key::Left, Key::Right].into_iter().for_each(|key| field.press(key));
        "o\n".chars().for_each(|c| field.put(c));
        assert!(field.text() == "Nordsee" && field.before() == "No");
        [Key::Delete, Key::Back, Key::End, Key::Delete, Key::Back].into_iter().for_each(|key| field.press(key));
        assert_eq!(field.text(), "Ndse");
        (0..200).for_each(|_| field.put('ä'));
        assert!(field.text().chars().count() == MOST);
    }
    #[test]
    fn hidden() {
        let mut field = Field::wide("ab", 300, true);
        assert!(field.text() == "••" && field.before() == "••" && field.value() == "ab");
        (0..400).for_each(|_| field.put('c'));
        assert!(field.value().len() == 300);
        field.wipe();
        assert!(field.is_empty() && field.before().is_empty());
    }
}
