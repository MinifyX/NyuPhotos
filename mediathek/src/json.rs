// SPDX-License-Identifier: GPL-3.0-or-later
//! JSON aus fremder Hand lesen und Text dafür verpacken. Tiefe und Zahl der Werte sind begrenzt, denn der Absender kann alles schicken.
use alloc::{string::String, vec::Vec};

/// So tief darf es verschachtelt sein.
const DEEPEST: u32 = 32;
/// Mehr Werte liest niemand. Tausend Bilder mit allen Angaben haben etwa 70.000.
const MOST: u32 = 1 << 20;

#[derive(PartialEq, Debug)]
pub enum Json {
    Null,
    Bool(bool),
    Number(f64),
    Text(String),
    List(Vec<Json>),
    Map(Vec<(String, Json)>),
}
impl Json {
    pub fn read(data: &[u8]) -> Option<Json> {
        let mut reader = Reader { rest: core::str::from_utf8(data).ok()?, left: MOST };
        let value = reader.value(DEEPEST)?;
        reader.skip();
        reader.rest.is_empty().then_some(value)
    }
    /// Ein Feld. Was fehlt, ist `Null`.
    pub fn get(&self, name: &str) -> &Json {
        match self {
            Json::Map(all) => all.iter().find(|one| one.0 == name).map_or(&Json::Null, |one| &one.1),
            _ => &Json::Null,
        }
    }
    pub fn text(&self) -> Option<&str> {
        if let Json::Text(text) = self { Some(text) } else { None }
    }
    pub fn list(&self) -> Option<&[Json]> {
        if let Json::List(all) = self { Some(all) } else { None }
    }
    /// Eine ganze Zahl ab 0. Größere als 2^53 stellt JSON nicht genau dar.
    pub fn number(&self) -> Option<u64> {
        match *self {
            Json::Number(value) if (0.0..=9_007_199_254_740_992.0).contains(&value) => Some(value as u64),
            _ => None,
        }
    }
    pub fn is_true(&self) -> bool {
        *self == Json::Bool(true)
    }
}
struct Reader<'a> {
    rest: &'a str,
    left: u32,
}
impl Reader<'_> {
    fn skip(&mut self) {
        self.rest = self.rest.trim_start_matches([' ', '\t', '\r', '\n']);
    }
    /// Überliest Leerraum und nimmt dieses Zeichen, wenn es da steht.
    fn eat(&mut self, what: &str) -> bool {
        self.skip();
        let rest = self.rest.strip_prefix(what);
        self.rest = rest.unwrap_or(self.rest);
        rest.is_some()
    }
    fn value(&mut self, depth: u32) -> Option<Json> {
        self.left = self.left.checked_sub(1)?;
        self.skip();
        match self.rest.as_bytes().first()? {
            b'"' => self.text().map(Json::Text),
            b'[' => self.many(depth, "[", "]", |own, depth| own.value(depth)).map(Json::List),
            b'{' => self.many(depth, "{", "}", |own, depth| {
                own.skip();
                let name = own.text()?;
                own.eat(":").then(|| own.value(depth))?.map(|value| (name, value))
            }).map(Json::Map),
            b'-' | b'0'..=b'9' => {
                let end = self.rest.find(|c: char| !matches!(c, '0'..='9' | '-' | '+' | '.' | 'e' | 'E')).unwrap_or(self.rest.len());
                let (number, rest) = self.rest.split_at(end);
                self.rest = rest;
                number.parse().ok().map(Json::Number)
            }
            _ if self.eat("null") => Some(Json::Null),
            _ if self.eat("true") => Some(Json::Bool(true)),
            _ if self.eat("false") => Some(Json::Bool(false)),
            _ => None,
        }
    }
    fn many<T>(&mut self, depth: u32, open: &str, close: &str, mut one: impl FnMut(&mut Self, u32) -> Option<T>) -> Option<Vec<T>> {
        let (depth, mut all) = (depth.checked_sub(1)?, Vec::new());
        self.eat(open);
        if self.eat(close) {
            return Some(all);
        }
        loop {
            all.push(one(self, depth)?);
            if self.eat(close) {
                return Some(all);
            }
            if !self.eat(",") {
                return None;
            }
        }
    }
    fn text(&mut self) -> Option<String> {
        self.rest = self.rest.strip_prefix('"')?;
        let mut all = String::new();
        loop {
            let end = self.rest.find(|c| matches!(c, '"' | '\\' | '\0'..='\x1f'))?;
            all.push_str(&self.rest[..end]);
            let mark = self.rest.as_bytes()[end];
            self.rest = &self.rest[end + 1..];
            match mark {
                b'"' => return Some(all),
                b'\\' => {
                    let c = self.rest.chars().next()?;
                    self.rest = &self.rest[c.len_utf8()..];
                    all.push(match c {
                        '"' | '\\' | '/' => c,
                        'b' => '\x08',
                        'f' => '\x0c',
                        'n' => '\n',
                        'r' => '\r',
                        't' => '\t',
                        'u' => self.unit()?,
                        _ => return None,
                    });
                }
                _ => return None,
            }
        }
    }
    fn hex(&mut self) -> Option<u32> {
        let (four, rest) = self.rest.split_at_checked(4)?;
        self.rest = rest;
        four.bytes().all(|c| c.is_ascii_hexdigit()).then(|| u32::from_str_radix(four, 16).ok())?
    }
    /// Nach `\u`. Zeichen jenseits von U+FFFF kommen als zwei Hälften, eine einzelne Hälfte ist keins.
    fn unit(&mut self) -> Option<char> {
        let first = self.hex()?;
        if (0xd800..0xdc00).contains(&first) && self.rest.starts_with("\\u") {
            let before = self.rest;
            self.rest = &self.rest[2..];
            let second = self.hex()?;
            if (0xdc00..0xe000).contains(&second) {
                return char::from_u32(0x1_0000 + ((first - 0xd800) << 10) + (second - 0xdc00));
            }
            self.rest = before;
        }
        Some(char::from_u32(first).unwrap_or(char::REPLACEMENT_CHARACTER))
    }
}
/// Ein Text mit Anführungszeichen, so wie er in JSON steht
pub fn quoted(text: &str) -> String {
    let mut all = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '\\' => all.extend(['\\', c]),
            '\0'..='\x1f' => all.push_str(&alloc::format!("\\u{:04x}", c as u32)),
            _ => all.push(c),
        }
    }
    all.push('"');
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads() {
        let json = Json::read(br#" {"a": [1, -2.5e1, null, true], "b": {"c": "x\n\u00e4\ud83d\ude00\ud800!"}, "d": {}, "a": 7} "#).unwrap();
        assert!(json.get("a").list().unwrap() == [Json::Number(1.0), Json::Number(-25.0), Json::Null, Json::Bool(true)]);
        assert_eq!(json.get("b").get("c").text(), Some("x\nä😀\u{fffd}!"));
        assert!(json.get("nein").get("nie") == &Json::Null && json.get("d") == &Json::Map(Vec::new()));
        assert!(Json::Number(-1.0).number().is_none() && Json::Number(f64::MAX).number().is_none() && Json::Number(3.0).number() == Some(3));
    }
    #[test]
    fn nothing_breaks_it() {
        for bad in ["", "{", "[1,]", "[1 2]", "{\"a\"}", "{\"a\":}", "\"", "\"\\", "\"\\u12", "\"\\u+123\"", "\"\\ud800\\u12\"", "\"a\nb\"", "nul", "1 1", "--", "{1:2}", "\"\\uä\""] {
            assert!(Json::read(bad.as_bytes()).is_none(), "{bad}");
        }
        assert!(Json::read(&[b'"', 0xff, b'"']).is_none());
        let deep = |depth: usize| ["[".repeat(depth), "]".repeat(depth)].concat();
        assert!(Json::read(deep(32).as_bytes()).is_some() && Json::read(deep(33).as_bytes()).is_none() && Json::read("[".repeat(1 << 20).as_bytes()).is_none());
        assert!(Json::read(["[0", &",0".repeat(1 << 20), "]"].concat().as_bytes()).is_none());
        // Abgeschnitten und verfälscht darf es scheitern, aber nie abstürzen.
        let good = r#"{"a":["\ud83d\ude00ä",1.5e3,{"b":null}],"c":false}"#.as_bytes();
        for at in 0..good.len() {
            let _ = Json::read(&good[..at]);
            for byte in [0, b'"', b'\\', b'{', b'9', 0xc3] {
                let mut bad = good.to_vec();
                bad[at] = byte;
                let _ = Json::read(&bad);
            }
        }
    }
    #[test]
    fn there_and_back() {
        let text = "a\"b\\c\n\u{1}ä😀/";
        assert_eq!(Json::read(quoted(text).as_bytes()), Some(Json::Text(text.into())));
    }
}
