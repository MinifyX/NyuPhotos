// SPDX-License-Identifier: GPL-3.0-or-later
//! Gleicht gegen einen Testserver ab und schreibt auf, was dabei herauskommt. Nur unverschlüsselt und nur für Tests gedacht:
//! `cargo run --locked -p mediathek --example abgleich -- http://localhost:2283 DATEI-MIT-SCHLÜSSEL [WÖRTER]`

use mediathek::immich::{self, Address, Fail, Net, Secret, Verb, Way};
use mediathek::remote::{self, Kind, Remote};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

struct Line(Address, Secret, usize);
impl Net for Line {
    fn ask(&mut self, way: &Way) -> Result<Vec<u8>, Fail> {
        self.2 += 1;
        let mut line = TcpStream::connect((self.0.host.as_str(), self.0.port)).map_err(|_| Fail::Away)?;
        line.set_read_timeout(Some(Duration::from_secs(30))).map_err(|_| Fail::Away)?;
        let body = way.body().unwrap_or_default();
        let verb = if way.verb() == Verb::Search { "POST" } else { "GET" };
        // Mit 1.0 kommt die Antwort am Stück und die Leitung geht danach zu.
        write!(line, "{verb} {}{} HTTP/1.0\r\nHost: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n", self.0.path, way.path(), self.0.host, body.len()).map_err(|_| Fail::Away)?;
        if way.needs_key() {
            line.write_all(&[b"x-api-key: ", self.1.bytes(), b"\r\n"].concat()).map_err(|_| Fail::Away)?;
        }
        write!(line, "\r\n{body}").map_err(|_| Fail::Away)?;
        let mut all = Vec::new();
        line.take(way.most() as u64 + 65536).read_to_end(&mut all).map_err(|_| Fail::Away)?;
        let head = all.windows(4).position(|four| four == b"\r\n\r\n").ok_or(Fail::Strange)?;
        let status = std::str::from_utf8(&all[..head]).ok().and_then(|head| head.split(' ').nth(1)?.parse().ok()).ok_or(Fail::Strange)?;
        match Fail::of(status) {
            Some(fail) => Err(fail),
            None => Ok(all.split_off(head + 4)),
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [address, key, words @ ..] = &args[..] else { panic!("Adresse und Datei mit dem Schlüssel fehlen") };
    let key = Secret::new(std::fs::read_to_string(key).expect("lesbar").trim()).expect("ein Schlüssel");
    let mut net = Line(Address::read(address).expect("eine Adresse"), key, 0);

    let hello = net.ask(&Way::Ping).and_then(|ping| immich::check_server(&ping, &net.ask(&Way::Version)?));
    println!("Server: {}", hello.as_ref().map_or_else(Fail::text, |_| "gut".into()));
    let rights = net.ask(&Way::Me).and_then(|me| immich::check_rights(&me));
    println!("Schlüssel: {}", rights.as_ref().map_or_else(Fail::text, |_| "gut".into()));
    println!("Suche nach dem Inhalt: {}", net.ask(&Way::Features).is_ok_and(|data| immich::can_look(&data)));

    let mut remote = Remote::default();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("nach 1970").as_secs() as i64;
    for run in ["erster", "zweiter"] {
        let (start, before) = (Instant::now(), net.2);
        let (mut slowest, mut inside) = (Duration::ZERO, Duration::ZERO);
        let known = remote.known();
        let result = remote::sync(&mut net, known, now, &mut |news| {
            let start = Instant::now();
            remote.apply(news);
            slowest = slowest.max(start.elapsed());
            inside += start.elapsed();
        });
        println!("{run} Abgleich: {}, {} Fragen in {:?}, davon eintragen {inside:?}, höchstens {slowest:?}", result.map_or_else(|fail| fail.text(), |_| "gut".into()), net.2 - before, start.elapsed());
    }
    let start = Instant::now();
    let data = remote.write();
    let wrote = start.elapsed();
    let same = Remote::read(&data).is_some_and(|read| read.write() == data);
    println!("Verzeichnis: {} Bytes, schreiben {wrote:?}, beides {:?}, gleich: {same}", data.len(), start.elapsed());
    for group in &remote.groups {
        println!("{}: „{}“ mit {}", if group.kind == Kind::Album { "Album" } else { "Person" }, group.name, group.members.len());
    }
    println!("{} Bilder", remote.photos.len());
    for far in remote.photos.iter().take(40) {
        let photo = &far.photo;
        let mut size = |way| net.ask(&way).map_or_else(|fail| fail.text(), |data| format!("{} ({:02x?})", data.len(), &data[..data.len().min(4)]));
        println!("{} {}x{} {} Bytes, Aufnahme {}, Dauer {:?}, Favorit {}, Ort „{}“, in der Zeitleiste {}", String::from_utf16_lossy(&photo.path), photo.width, photo.height, photo.size, photo.taken, far.video, photo.favorite, far.spot, far.shown);
        println!("    klein {}, groß {}, Original {}", size(Way::Small(far.key)), size(Way::Large(far.key)), size(Way::Original(far.key)));
    }
    if !words.is_empty() {
        println!("Gesucht: {:?}", net.ask(&Way::Look(words.join(" "))).map(|data| immich::hits(&data).map(|hits| hits.len())));
    }
}
