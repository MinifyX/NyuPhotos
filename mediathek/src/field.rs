// SPDX-License-Identifier: GPL-3.0-or-later
//! Eine Zeile zum Tippen: Suche und Name eines Albums
use alloc::{string::String, vec::Vec};

const MOST: usize = 80;

#[derive(Default, Clone)]
pub struct Field {
    text: Vec<char>,
    /// Davor blinkt die Marke.
    at: usize,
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
        let text: Vec<char> = text.chars().take(MOST).collect();
        Field { at: text.len(), text }
    }
    pub fn text(&self) -> String {
        self.text.iter().collect()
    }
    /// Was vor der Marke steht
    pub fn before(&self) -> String {
        self.text[..self.at].iter().collect()
    }
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }
    /// Steuerzeichen kommen nicht hinein, auch nicht aus der Zwischenablage.
    pub fn put(&mut self, c: char) {
        if !c.is_control() && self.text.len() < MOST {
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
}
