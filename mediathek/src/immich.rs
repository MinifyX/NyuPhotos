// SPDX-License-Identifier: GPL-3.0-or-later
//! Die Sprache von Immich, geprüft an der Beschreibung und am Quelltext der Fassung 4.0.0. „Fotos“ liest dort nur: Was es überhaupt fragen
//! kann, steht vollständig in `Way`, und einen anderen Weg zum Server gibt es nicht. Was zurückkommt, gilt als feindlich.
use crate::{json::{quoted, Json}, time, Moment};
use alloc::{format, string::{String, ToString}, vec::Vec};
use core::fmt;

/// Diese Rechte braucht der Schlüssel, mehr nicht.
pub const RIGHTS: [&str; 5] = ["asset.read", "asset.view", "asset.download", "album.read", "person.read"];
/// Seit dieser Fassung gibt es die Suche in der Form, die `Way::body` schickt.
const OLDEST: (u64, u64) = (3, 2);
/// So viele Bilder nennt der Server auf einmal, mehr lässt er nicht zu.
const PAGE: u32 = 1000;
/// So viele Treffer zeigt die Suche nach dem Inhalt. Sie kennt kein Ende, nur immer schlechtere Treffer.
const HITS: u32 = 100;

/// Nummer eines Bilds, eines Albums oder einer Person beim Server. Als Zahl, damit nie fremder Text in einen Weg gerät.
pub type Key = [u8; 16];

/// Warum es nicht ging
#[derive(Clone, PartialEq, Debug)]
pub enum Fail {
    /// Das ist keine Adresse.
    Address,
    Away,
    /// Er antwortet nur unverschlüsselt.
    Plain,
    Certificate,
    Moved,
    /// Da ist jemand, aber kein Immich.
    Strange,
    /// Seine Fassung
    Old(String),
    Key,
    /// Diese Rechte fehlen dem Schlüssel.
    Rights(Vec<&'static str>),
    Server(u32),
    /// Gibt es dort nicht, oder noch nicht
    Missing,
    /// Die Antwort war zu groß oder nicht zu verstehen.
    Answer,
    Stopped,
}
impl Fail {
    pub fn text(&self) -> String {
        match self {
            Fail::Address => "Das ist keine Adresse. Sie sieht zum Beispiel so aus: https://fotos.example.com".into(),
            Fail::Away => "Der Server ist nicht erreichbar. Stimmt die Adresse, und ist er eingeschaltet?".into(),
            Fail::Plain => "Dieser Server antwortet nur unverschlüsselt.".into(),
            Fail::Certificate => "Windows vertraut dem Zertifikat dieses Servers nicht. Deshalb wurde nichts übertragen.".into(),
            Fail::Moved => "Der Server leitet auf eine andere Adresse weiter. Trag die Adresse ein, unter der Immich direkt antwortet.".into(),
            Fail::Strange => "Unter dieser Adresse antwortet kein Immich.".into(),
            Fail::Old(version) => format!("Dort läuft Immich {version}. „Fotos“ braucht mindestens {}.{}.", OLDEST.0, OLDEST.1),
            Fail::Key => "Immich kennt diesen API-Schlüssel nicht. Vielleicht wurde er gelöscht oder nicht ganz kopiert.".into(),
            Fail::Rights(all) if all.is_empty() => "Dem API-Schlüssel fehlt ein Recht.".into(),
            Fail::Rights(all) if all.len() == 1 => format!("Dem API-Schlüssel fehlt das Recht {}.", all[0]),
            Fail::Rights(all) => format!("Dem API-Schlüssel fehlen die Rechte {}.", all.join(", ")),
            Fail::Server(status) => format!("Der Server meldet einen Fehler ({status}). Versuch es später noch einmal."),
            Fail::Missing => "Das gibt es bei Immich nicht.".into(),
            Fail::Answer => "Immich hat etwas geantwortet, das „Fotos“ nicht versteht.".into(),
            Fail::Stopped => "Abgebrochen.".into(),
        }
    }
    /// Hilft es, sich neu anzumelden, statt nur zu warten?
    pub fn needs_key(&self) -> bool {
        matches!(self, Fail::Key | Fail::Rights(_))
    }
    /// Was der Status einer Antwort heißt. `None` ist gut.
    pub fn of(status: u32) -> Option<Fail> {
        Some(match status {
            200 => return None,
            300..=399 => Fail::Moved,
            401 => Fail::Key,
            403 => Fail::Rights(Vec::new()),
            404 => Fail::Missing,
            400..=499 => Fail::Answer,
            _ => Fail::Server(status),
        })
    }
    /// Die ersten beiden Fragen beantwortet jedes Immich, auch ohne Schlüssel. Wer das nicht tut, ist keines.
    pub fn before_key(self) -> Fail {
        match self {
            Fail::Missing | Fail::Key | Fail::Rights(_) | Fail::Answer => Fail::Strange,
            other => other,
        }
    }
}

/// Der Schlüssel. Er steht nie in einer Meldung und verschwindet aus dem Speicher, sobald ihn niemand mehr braucht.
#[derive(Clone, PartialEq)]
pub struct Secret(Vec<u8>);
impl Secret {
    /// Nimmt nur, was in einer Kopfzeile stehen darf. Leerzeichen am Rand kommen vom Kopieren.
    pub fn new(text: &str) -> Option<Self> {
        let text = text.trim();
        ((1..=256).contains(&text.len()) && text.bytes().all(|c| c.is_ascii_graphic())).then(|| Secret(text.into()))
    }
    pub fn bytes(&self) -> &[u8] {
        &self.0
    }
}
impl Drop for Secret {
    fn drop(&mut self) {
        wipe(&mut self.0);
    }
}
impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("Secret")
    }
}
/// Überschreibt es so, dass der Übersetzer es nicht weglässt.
pub fn wipe<T: Copy + Default>(data: &mut [T]) {
    data.fill(T::default());
    core::hint::black_box(data);
}

/// Wo ein Server steht. `path` beginnt mit `/` oder ist leer und endet nie mit `/`.
#[derive(Clone, PartialEq, Debug)]
pub struct Address {
    pub secure: bool,
    pub host: String,
    pub port: u16,
    pub path: String,
}
impl Address {
    /// Nimmt auch, was jemand aus der Adresszeile kopiert. Ohne `http://` davor gilt die sichere Verbindung.
    pub fn read(text: &str) -> Option<Self> {
        let text = text.trim();
        let (secure, rest) = match text.split_once("://") {
            Some((kind, rest)) if kind.eq_ignore_ascii_case("https") => (true, rest),
            Some((kind, rest)) if kind.eq_ignore_ascii_case("http") => (false, rest),
            Some(_) => return None,
            None => (true, text),
        };
        let rest = rest.split(['?', '#']).next()?;
        let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
        // Der letzte Doppelpunkt trennt den Port ab, außer er gehört zu einer Adresse in eckigen Klammern.
        let (host, port) = match host.rsplit_once(':') {
            Some((host, port)) if !port.contains(']') => (host, port.parse().ok().filter(|&port| port != 0)?),
            _ => (host, if secure { 443 } else { 80 }),
        };
        let good = match host.strip_prefix('[') {
            Some(inner) => inner.strip_suffix(']')?.parse::<core::net::Ipv6Addr>().is_ok(),
            // shortcut: Umlaute im Namen gehen nur als xn--…, umwandeln erst, wenn jemand danach fragt
            None => host.len() <= 253 && host.split('.').all(|part| !part.is_empty() && part.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))),
        };
        let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
        if !good || path.len() > 200 || parts.iter().any(|part| matches!(*part, "." | "..") || !part.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_.~".contains(&c))) {
            return None;
        }
        // Vor `api` steht der Unterpfad, wie auch immer er heißt. Sonst endet er dort, wo eine bekannte Seite von Immich beginnt.
        const PAGES: [&str; 16] = ["admin", "albums", "archive", "auth", "explore", "favorites", "folders", "map", "memory", "people", "photos", "places", "search", "tags", "trash", "user-settings"];
        let end = parts.iter().position(|part| *part == "api").or_else(|| parts.iter().position(|part| PAGES.contains(part))).unwrap_or(parts.len());
        let path = parts[..end].iter().map(|part| format!("/{part}")).collect();
        Some(Address { secure, host: host.to_ascii_lowercase(), port, path })
    }
    /// Derselbe Server ohne Verschlüsselung
    pub fn plain(&self) -> Self {
        Address { secure: false, port: if self.port == 443 { 80 } else { self.port }, ..self.clone() }
    }
    /// Name und Port, so wie man ihn kennt
    pub fn server(&self) -> String {
        if self.port == if self.secure { 443 } else { 80 } { self.host.clone() } else { format!("{}:{}", self.host, self.port) }
    }
}
impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}://{}{}", if self.secure { "https" } else { "http" }, self.server(), self.path)
    }
}

/// Welche Bilder gemeint sind
#[derive(Clone, PartialEq, Debug)]
pub enum Which {
    /// Die eigene Zeitleiste
    Mine,
    /// Davon, was sich seit dieser Zeit geändert hat, in Millisekunden seit 1970
    Since(i64),
    Album(Key),
    Person(Key),
}
/// Alles, was „Fotos“ einen Server fragen kann. Jeder dieser Wege liest nur, das prüft der Test `only_reads`.
#[derive(Clone, PartialEq, Debug)]
pub enum Way {
    /// Antwortet auch ohne Schlüssel.
    Ping,
    Version,
    Features,
    /// Welche Rechte der Schlüssel hat
    Me,
    /// Wie viele Bilder die Zeitleiste hat
    Count,
    Albums,
    /// Personen, Seite ab 1
    People(u32),
    /// Bilder und, ab der zweiten Seite, die Marke von der davor
    Pictures(Which, Option<String>),
    /// Bilder nach ihrem Inhalt
    Look(String),
    Face(Key),
    Small(Key),
    Large(Key),
    Original(Key),
}
/// Wie ein Weg zum Server geht. Andere Arten kennt „Fotos“ nicht.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Verb {
    Get,
    /// POST. Nur die Suche braucht es, weil ihre Frage nicht in eine Adresse passt.
    Search,
}
impl Way {
    pub fn verb(&self) -> Verb {
        if self.body().is_some() { Verb::Search } else { Verb::Get }
    }
    /// Der Weg hinter der Adresse des Servers
    pub fn path(&self) -> String {
        match self {
            Way::Ping => "/api/server/ping".into(),
            Way::Version => "/api/server/version".into(),
            Way::Features => "/api/server/features".into(),
            Way::Me => "/api/api-keys/me".into(),
            Way::Count => "/api/timeline/buckets?visibility=timeline&withPartners=true".into(),
            Way::Albums => "/api/albums".into(),
            Way::People(page) => format!("/api/people?page={page}&size={PAGE}&withHidden=false"),
            Way::Pictures(..) => "/api/search/metadata".into(),
            Way::Look(_) => "/api/search/smart".into(),
            Way::Face(key) => format!("/api/people/{}/thumbnail", written(key)),
            // Wer in Immich zuschneidet oder dreht, will auch hier das Ergebnis sehen.
            Way::Small(key) => format!("/api/assets/{}/thumbnail?size=thumbnail&edited=true", written(key)),
            Way::Large(key) => format!("/api/assets/{}/thumbnail?size=preview&edited=true", written(key)),
            Way::Original(key) => format!("/api/assets/{}/original?edited=true", written(key)),
        }
    }
    pub fn body(&self) -> Option<String> {
        // Gelöschtes nennt der Server sonst mit.
        const REST: &str = r#""trashedAt":{"eq":null}"#;
        const LINE: &str = r#""visibility":{"eq":"timeline"}"#;
        match self {
            Way::Pictures(which, cursor) => {
                let filter = match which {
                    Which::Mine => LINE.into(),
                    Which::Since(time) => format!(r#"{LINE},"updatedAt":{{"gte":"{}"}}"#, stamp(*time)),
                    // Im Album stehen auch archivierte Bilder.
                    Which::Album(key) => format!(r#""visibility":{{"in":["timeline","archive"]}},"albumIds":{{"any":["{}"]}}"#, written(key)),
                    Which::Person(key) => format!(r#"{LINE},"personIds":{{"any":["{}"]}}"#, written(key)),
                };
                let cursor = cursor.as_ref().map(|cursor| format!(r#","cursor":{}"#, quoted(cursor))).unwrap_or_default();
                Some(format!(r#"{{"filter":{{{filter},{REST}}},"orderBy":{{"field":"fileCreatedAt","direction":"desc"}},"size":{PAGE},"withExif":true,"withPeople":true{cursor}}}"#))
            }
            Way::Look(words) => Some(format!(r#"{{"query":{},"language":"de","filter":{{{LINE},{REST}}},"size":{HITS}}}"#, quoted(words))),
            _ => None,
        }
    }
    /// Mehr Bytes darf die Antwort nicht haben.
    pub fn most(&self) -> usize {
        match self {
            Way::Ping | Way::Version | Way::Features | Way::Me => 64 << 10,
            Way::Count | Way::Face(_) | Way::Small(_) => 4 << 20,
            Way::Albums | Way::People(_) | Way::Pictures(..) | Way::Look(_) | Way::Large(_) => 32 << 20,
            // So viel nimmt auch der Entpacker höchstens an.
            Way::Original(_) => 256 << 20,
        }
    }
    /// Geht der Schlüssel mit? Nur dort, wo ihn der Server braucht.
    pub fn needs_key(&self) -> bool {
        !matches!(self, Way::Ping | Way::Version | Way::Features)
    }
}
/// Was Fragen beantwortet: unter Windows das Netz, in den Tests ein nachgebauter Server
pub trait Net {
    fn ask(&mut self, way: &Way) -> Result<Vec<u8>, Fail>;
}

/// Ein Bild oder Video, wie der Server es beschreibt
#[derive(Clone, PartialEq, Debug)]
pub struct Entry {
    pub key: Key,
    /// SHA-1 des Inhalts. Bei Bildern aus einer externen Bibliothek ist es die Summe ihres Pfads und passt deshalb zu keiner Datei.
    pub sum: [u8; 20],
    pub name: String,
    pub taken: Moment,
    /// Zuletzt geändert, in Millisekunden seit 1970
    pub updated: i64,
    pub size: u64,
    pub width: u32,
    pub height: u32,
    /// Bei einem Video die Dauer in Millisekunden, 0 = nicht bekannt
    pub video: Option<u32>,
    pub favorite: bool,
    /// `Husum, Schleswig-Holstein, Deutschland` oder leer
    pub spot: String,
    /// Ändert sich mit dem Aussehen des Bilds.
    pub look: u64,
    pub people: Vec<Key>,
}
/// Ein Album oder eine Person
#[derive(Clone, PartialEq, Debug)]
pub struct Listed {
    pub key: Key,
    /// Leer, wenn noch niemand weiß, wer das ist
    pub name: String,
    /// Steht hier etwas anderes als beim letzten Mal, hat sich das Album geändert.
    pub stamp: (i64, u32),
}
/// So viele Bilder hat kein Server.
pub const MOST_COUNT: i64 = 1 << 40;
/// Steht dort ein Immich, das „Fotos“ versteht?
pub fn check_server(ping: &[u8], version: &[u8]) -> Result<(), Fail> {
    if Json::read(ping).ok_or(Fail::Strange)?.get("res").text() != Some("pong") {
        return Err(Fail::Strange);
    }
    let version = Json::read(version).ok_or(Fail::Strange)?;
    let [major, minor, patch] = ["major", "minor", "patch"].map(|part| version.get(part).number());
    let (major, minor) = major.zip(minor).ok_or(Fail::Strange)?;
    if (major, minor) < OLDEST { Err(Fail::Old(format!("{major}.{minor}.{}", patch.unwrap_or(0)))) } else { Ok(()) }
}
pub fn check_rights(me: &[u8]) -> Result<(), Fail> {
    let me = Json::read(me).ok_or(Fail::Answer)?;
    let has = me.get("permissions").list().ok_or(Fail::Answer)?;
    let is = |name: &str| has.iter().any(|right| right.text() == Some(name));
    let missing: Vec<&str> = RIGHTS.into_iter().filter(|right| !is("all") && !is(right)).collect();
    if missing.is_empty() { Ok(()) } else { Err(Fail::Rights(missing)) }
}
/// Kann der Server nach dem Inhalt suchen?
pub fn can_look(features: &[u8]) -> bool {
    Json::read(features).is_some_and(|features| features.get("smartSearch").is_true())
}
/// Wie viele Bilder die Zeitleiste hat. Eine unsinnig große Zahl gilt nicht.
pub fn count(data: &[u8]) -> Option<i64> {
    let all = Json::read(data)?.list()?.iter().map(|bucket| bucket.get("count").number()).try_fold(0u64, |all, one| all.checked_add(one?))?;
    i64::try_from(all).ok().filter(|all| *all < MOST_COUNT)
}
/// Kommt die Antwort so langsam, dass sich das Warten nicht lohnt? `time` in Millisekunden. Nach einer halben Minute müssen es im Schnitt
/// 16 KB in der Sekunde sein, sonst hielte ein tröpfelnder Server eine Anfrage beliebig lange fest.
pub fn is_too_slow(time: u64, size: usize) -> bool {
    time > 30_000 + size as u64 / 16
}
/// Eine Seite Bilder und die Marke für die nächste. Ein Eintrag, der nicht zu verstehen ist, macht die ganze Seite ungültig: Sonst gälte er
/// als gelöscht.
pub fn pictures(data: &[u8]) -> Option<(Vec<Entry>, Option<String>)> {
    let answer = Json::read(data)?;
    let assets = answer.get("assets");
    let all = assets.get("items").list()?.iter().map(entry).collect::<Option<Vec<Entry>>>()?;
    // Nur `null` heißt, dass es die letzte war. Sonst gälte der Rest als gelöscht.
    let next = match assets.get("nextCursor") {
        Json::Null => None,
        next => Some(next.text().filter(|cursor| cursor.len() <= 4096)?.into()),
    };
    Some((all, next))
}
/// Nur die Nummern der Treffer, die besten zuerst
pub fn hits(data: &[u8]) -> Option<Vec<Key>> {
    Json::read(data)?.get("assets").get("items").list()?.iter().map(|item| key(item.get("id").text()?)).collect()
}
fn entry(item: &Json) -> Option<Entry> {
    let exif = item.get("exifInfo");
    let sum = sum(item.get("checksum").text()?)?;
    let side = |name| item.get(name).number().and_then(|side| u32::try_from(side).ok()).filter(|side| *side <= 1 << 20).unwrap_or(0);
    let spot: Vec<String> = ["city", "state", "country"].iter().filter_map(|part| exif.get(part).text()).map(clean).filter(|part| !part.is_empty()).collect();
    let look = sum.iter().copied().chain(item.get("thumbhash").text().unwrap_or("").bytes());
    Some(Entry {
        key: key(item.get("id").text()?)?,
        sum,
        name: clean(item.get("originalFileName").text()?),
        // Hinter der Zeit steht ein Z, gemeint ist aber die Uhr am Aufnahmeort.
        taken: instant(item.get("localDateTime").text()?)?.div_euclid(1000),
        updated: instant(item.get("updatedAt").text()?)?,
        size: exif.get("fileSizeInByte").number().unwrap_or(0),
        width: side("width"),
        height: side("height"),
        video: (item.get("type").text()? == "VIDEO").then(|| item.get("duration").number().map_or(0, |time| time.min(u32::MAX.into()) as u32)),
        favorite: item.get("isFavorite").is_true(),
        spot: spot.join(", "),
        // FNV-1a
        look: look.fold(0xcbf2_9ce4_8422_2325, |all, byte| (all ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3)),
        people: item.get("people").list().unwrap_or(&[]).iter().filter_map(|one| key(one.get("id").text()?)).collect(),
    })
}
pub fn albums(data: &[u8]) -> Option<Vec<Listed>> {
    Json::read(data)?.list()?.iter().map(|album| {
        let times = ["updatedAt", "lastModifiedAssetTimestamp"].map(|name| album.get(name).text().and_then(instant).unwrap_or(0));
        let count = album.get("assetCount").number()?.min(u32::MAX.into()) as u32;
        Some(Listed { key: key(album.get("id").text()?)?, name: clean(album.get("albumName").text()?), stamp: (times[0].max(times[1]), count) })
    }).collect()
}
/// Eine Seite Personen und ob noch eine kommt
pub fn people(data: &[u8]) -> Option<(Vec<Listed>, bool)> {
    let answer = Json::read(data)?;
    let all = answer.get("people").list()?.iter().filter(|one| !one.get("isHidden").is_true());
    let all = all.map(|one| Some(Listed { key: key(one.get("id").text()?)?, name: clean(one.get("name").text().unwrap_or("")), stamp: (0, 0) }));
    Some((all.collect::<Option<_>>()?, answer.get("hasNextPage").is_true()))
}

/// Fremder Text, wie er in die Ansicht darf: eine Zeile, nicht endlos, ohne Zeichen, die die Schreibrichtung umkehren. Ein `\` hieße hier Ordner.
fn clean(text: &str) -> String {
    let good = |c: &char| !c.is_control() && !matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}');
    text.chars().filter(good).map(|c| if matches!(c, '\\' | '/') { '_' } else { c }).take(200).collect::<String>().trim().to_string()
}
/// `0123abcd-…` als Zahl. Alles andere ist keine Nummer.
fn key(text: &str) -> Option<Key> {
    let bytes = text.as_bytes();
    if bytes.len() != 36 || [8, 13, 18, 23].iter().any(|&at| bytes[at] != b'-') {
        return None;
    }
    let mut digits = bytes.iter().filter(|c| **c != b'-').map(|&c| char::from(c).to_digit(16));
    let mut key = [0; 16];
    for byte in &mut key {
        *byte = (digits.next()?? << 4 | digits.next()??) as u8;
    }
    digits.next().is_none().then_some(key)
}
fn written(key: &Key) -> String {
    let hex = |part: &[u8]| part.iter().map(|byte| format!("{byte:02x}")).collect::<String>();
    [&key[..4], &key[4..6], &key[6..8], &key[8..10], &key[10..]].map(hex).join("-")
}
/// Zwanzig Bytes in Base64
fn sum(text: &str) -> Option<[u8; 20]> {
    let text = text.strip_suffix('=').filter(|text| text.len() == 27)?;
    let (mut sum, mut bits, mut at) = ([0; 20], 0u32, 0);
    for (i, c) in text.bytes().enumerate() {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = bits << 6 | u32::from(value);
        // Nach jedem Zeichen außer dem ersten von vieren ist ein Byte mehr voll.
        if i % 4 != 0 {
            sum[at] = (bits >> (6 - 2 * (i % 4))) as u8;
            at += 1;
        }
    }
    Some(sum)
}
/// `2026-12-26T11:20:00.123Z` in Millisekunden seit 1970. Statt Z darf auch `+01:00` stehen.
fn instant(text: &str) -> Option<i64> {
    let (day, clock) = text.split_once('T')?;
    let at = clock.find(['Z', '+', '-'])?;
    let (clock, zone) = clock.split_at(at);
    let (clock, part) = clock.split_once('.').unwrap_or((clock, ""));
    let mut parts = [0u16; 6];
    let mut words = day.split('-').chain(clock.split(':'));
    for part in &mut parts {
        *part = words.next()?.parse().ok()?;
    }
    if words.next().is_some() || !part.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let thousandths = part.bytes().chain(*b"000").take(3).fold(0, |all, c| 10 * all + i64::from(c - b'0'));
    let away = match zone.strip_prefix(['+', '-']) {
        Some(away) => {
            let (hours, minutes) = away.split_once(':')?;
            let away = 60 * i64::from(hours.parse::<u8>().ok()?) + i64::from(minutes.parse::<u8>().ok()?);
            if zone.starts_with('-') { -away } else { away }
        }
        None => (zone == "Z").then_some(0)?,
    };
    Some((time::moment(parts)? - 60 * away) * 1000 + thousandths)
}
fn stamp(milliseconds: i64) -> String {
    let (all, part) = (milliseconds.div_euclid(1000), milliseconds.rem_euclid(1000));
    let ((year, month, day), clock) = (time::date(all), all.rem_euclid(time::DAY));
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{part:03}Z", clock / 3600, clock / 60 % 60, clock % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    const ID: &str = "0123abcd-4567-89ab-cdef-0123456789ab";

    #[test]
    fn addresses() {
        let same = |text: &str, wanted: &str| assert_eq!(Address::read(text).map(|address| address.to_string()).as_deref(), Some(wanted), "{text}");
        same("fotos.example.com", "https://fotos.example.com");
        same("  HTTPS://Fotos.Example.com:443/ ", "https://fotos.example.com");
        same("http://192.0.2.7:2283/api", "http://192.0.2.7:2283");
        same("192.0.2.7:2283", "https://192.0.2.7:2283");
        same("https://example.com/bilder/immich/api/", "https://example.com/bilder/immich");
        same("https://example.com/photos/0123?a=b#c", "https://example.com");
        same("https://example.com/photos/api", "https://example.com/photos");
        same("https://example.com/immich/albums/1", "https://example.com/immich");
        same("http://[2001:db8::1]:2283", "http://[2001:db8::1]:2283");
        same("[2001:db8::1]", "https://[2001:db8::1]");
        assert_eq!(Address::read("fotos.example.com").unwrap().plain().to_string(), "http://fotos.example.com");
        for bad in ["", "https://", "ftp://example.com", "ich@example.com", "https://ich:du@example.com", "a b.example.com", "example.com:0", "example.com:99999", "example.com:x",
            "[2001:db8::1", "[x]", "example..com", "example.com/../x", "example.com/a b", "example.com/a%2fb", "example.com\r\nx: y", "ex\u{e4}mple.com"] {
            assert!(Address::read(bad).is_none(), "{bad}");
        }
    }
    /// Jeder Weg, den es gibt. Kommt einer dazu, passt der Abgleich nicht mehr, und jemand muss ihn hier von Hand eintragen.
    #[test]
    fn only_reads() {
        let id = key(ID).unwrap();
        let ways = [Way::Ping, Way::Version, Way::Features, Way::Me, Way::Count, Way::Albums, Way::People(1), Way::Pictures(Which::Mine, None), Way::Look("x".into()),
            Way::Face(id), Way::Small(id), Way::Large(id), Way::Original(id)];
        let allowed = ["GET /api/server/ping", "GET /api/server/version", "GET /api/server/features", "GET /api/api-keys/me", "GET /api/timeline/buckets", "GET /api/albums",
            "GET /api/people", "POST /api/search/metadata", "POST /api/search/smart", "GET /api/people/ID/thumbnail", "GET /api/assets/ID/thumbnail", "GET /api/assets/ID/thumbnail",
            "GET /api/assets/ID/original"];
        for (way, allowed) in ways.iter().zip(allowed) {
            // Ohne „_“: Ein neuer Weg lässt sich nicht übersetzen, bevor er oben steht.
            match way {
                Way::Ping | Way::Version | Way::Features | Way::Me | Way::Count | Way::Albums | Way::People(_) | Way::Pictures(..) | Way::Look(_) | Way::Face(_) | Way::Small(_)
                | Way::Large(_) | Way::Original(_) => {}
            }
            let verb = match way.verb() { Verb::Get => "GET", Verb::Search => "POST" };
            let path = way.path().replace(ID, "ID");
            assert_eq!(format!("{verb} {}", path.split('?').next().unwrap()), allowed);
        }
        assert_eq!(ways.len(), allowed.len());
        assert!(ways[10..].iter().all(|way| way.path().ends_with("edited=true")));
        // Und nirgends sonst entsteht eine Anfrage.
        let sources = [include_str!("../../fotos/src/main.rs"), include_str!("../../fotos/src/work.rs"), include_str!("../../fotos/src/cell.rs"), include_str!("../../fotos/src/net.rs"),
            include_str!("../../fotos/src/remote.rs"), include_str!("../../fotos/src/late.rs")];
        assert_eq!(sources.iter().map(|source| source.matches("WinHttpOpenRequest(").count()).sum::<usize>(), 2, "einmal eingebunden, einmal benutzt");
        for word in ["PUT", "PATCH", "DELETE", "multipart", "WinHttpAddRequestHeaders", "WinHttpWriteData"] {
            assert!(!sources.iter().any(|source| source.contains(word)), "{word}");
        }
    }
    /// Was fest eingebunden ist, lädt auch der abgeschottete Prozess. Er bekommt nur, was Windows für alle bereithält, sonst entsteht kein Bild.
    #[test]
    fn few_libraries() {
        let sources = [include_str!("../../fotos/src/main.rs"), include_str!("../../fotos/src/work.rs"), include_str!("../../fotos/src/cell.rs"), include_str!("../../fotos/src/net.rs"),
            include_str!("../../fotos/src/remote.rs"), include_str!("../../fotos/src/secret.rs"), include_str!("../../fotos/src/late.rs")];
        for name in sources.iter().flat_map(|source| source.split("#[link(name = \"").skip(1)).map(|rest| rest.split('"').next().unwrap()) {
            assert!(["kernel32", "user32", "gdi32", "shell32", "ole32", "advapi32"].contains(&name), "{name} gehört in late!");
        }
    }
    /// Fremder Text steht nur in Anführungszeichen, und die Frage bleibt JSON.
    #[test]
    fn questions() {
        let id = key(ID).unwrap();
        for (way, name) in [(Way::Pictures(Which::Mine, Some("a\"},{\"b".into())), "cursor"), (Way::Look("Hund \"Rex\"\\".into()), "query")] {
            let body = Json::read(way.body().unwrap().as_bytes()).unwrap();
            assert!(matches!(body.get(name).text(), Some("a\"},{\"b" | "Hund \"Rex\"\\")));
            assert!(body.get("filter").get("trashedAt").get("eq") == &Json::Null && body.get("filter").get("visibility").get("eq").text() == Some("timeline"));
        }
        let body = Way::Pictures(Which::Since(1_798_284_000_120), None).body().unwrap();
        assert!(body.contains(r#""updatedAt":{"gte":"2026-12-26T11:20:00.120Z"}"#), "{body}");
        for which in [Which::Album(id), Which::Person(id)] {
            assert!(Way::Pictures(which, None).body().unwrap().contains(ID));
        }
    }
    #[test]
    fn numbers_and_times() {
        assert!(written(&key(ID).unwrap()) == ID && key(&ID.to_uppercase()) == key(ID));
        for bad in ["", "0123abcd-4567-89ab-cdef-0123456789a", "0123abcd-4567-89ab-cdef-0123456789a/", "../../../../../../../../../../../..", "0123abcd4-567-89ab-cdef-0123456789ab", "0123abcd-4567-89ab-cdef-0123456789\u{e4}"] {
            assert!(key(bad).is_none(), "{bad}");
        }
        // SHA-1 von „abc“
        assert_eq!(sum("qZk+NkcGgWq6PiVxeFDCbJzQ2J0=").unwrap()[..4], [0xa9, 0x99, 0x3e, 0x36]);
        assert_eq!(sum("qZk+NkcGgWq6PiVxeFDCbJzQ2J0=").unwrap()[16..], [0x9c, 0xd0, 0xd8, 0x9d]);
        assert!(sum("").is_none() && sum("qZk+NkcGgWq6PiVxeFDCbJzQ2J-=").is_none() && sum("qZk+NkcGgWq6PiVxeFDCbJzQ2J0").is_none());
        assert_eq!(instant("2026-12-26T11:20:00.12Z"), Some(1_798_284_000_120));
        assert!(instant("2026-12-26T12:20:00+01:00") == Some(1_798_284_000_000) && instant("1969-12-31T23:59:59.999Z") == Some(-1));
        assert_eq!(stamp(-1), "1969-12-31T23:59:59.999Z");
        for bad in ["", "T", "2026-12-26", "2026-12-26T11:20:00", "2026-13-26T11:20:00Z", "2026-12-26T11:20:00:01Z", "2026-12-26T11:20:00.xZ", "2026-12-26T11:20:00+1Z", "99999-12-26T11:20:00Z"] {
            assert!(instant(bad).is_none(), "{bad}");
        }
    }
    fn page(change: impl Fn(String) -> String) -> Option<(Vec<Entry>, Option<String>)> {
        pictures(change(format!(r#"{{"assets":{{"count":1,"nextCursor":"weiter","items":[{{"id":"{ID}","checksum":"qZk+NkcGgWq6PiVxeFDCbJzQ2J0=","originalFileName":"IMG_1.JPG",
            "type":"IMAGE","localDateTime":"2026-12-26T11:20:00.000Z","updatedAt":"2026-12-26T10:21:00.000Z","duration":null,"isFavorite":true,"width":4000,"height":3000,"thumbhash":"abc",
            "exifInfo":{{"city":"Husum","state":null,"country":"Deutschland","fileSizeInByte":123}},"people":[{{"id":"{ID}","name":"x"}}]}}]}}}}"#)).as_bytes())
    }
    #[test]
    fn answers() {
        let (all, more) = page(|text| text).unwrap();
        let one = &all[0];
        assert!(more.as_deref() == Some("weiter") && one.name == "IMG_1.JPG" && one.spot == "Husum, Deutschland" && one.size == 123 && one.favorite && one.video.is_none());
        assert!((one.width, one.height, one.people.len()) == (4000, 3000, 1) && time::date(one.taken) == (2026, 12, 26));
        let video = page(|text| text.replace("IMAGE", "VIDEO").replace("\"duration\":null", "\"duration\":42000")).unwrap().0.remove(0);
        assert!(video.video == Some(42_000) && video.look == one.look);
        assert_ne!(page(|text| text.replace("\"abc\"", "\"abd\"")).unwrap().0[0].look, one.look);
        // Namen sind fremder Text.
        let name = |name: &str| page(|text| text.replace("IMG_1.JPG", name)).unwrap().0.remove(0).name;
        assert_eq!(name(r"..\\..\\\u202egpj.exe\u0000\n"), ".._.._gpj.exe");
        assert_eq!(name(&"ä".repeat(5000)).chars().count(), 200);
        // Fehlt etwas Wichtiges, gilt die ganze Seite nicht.
        for gone in ["\"checksum\"", "\"id\"", "\"localDateTime\"", "\"items\""] {
            assert!(page(|text| text.replace(gone, "\"x\"")).is_none(), "{gone}");
        }
        assert!(page(|text| text.replace("4000", "1e300").replace("Byte\":123", "Byte\":-1")).is_some());
        let (listed, more) = people(format!(r#"{{"people":[{{"id":"{ID}","name":null}},{{"id":"{ID}","name":"Weg","isHidden":true}}],"hasNextPage":true}}"#).as_bytes()).unwrap();
        assert!(more && listed.len() == 1 && listed[0].name.is_empty());
        let listed = albums(format!(r#"[{{"id":"{ID}","albumName":"Nordsee","assetCount":3,"updatedAt":"1970-01-01T00:00:01.000Z"}}]"#).as_bytes()).unwrap();
        assert!(listed[0].name == "Nordsee" && listed[0].stamp == (1000, 3));
        assert!(count(br#"[{"count":9007199254740991}]"#).is_none());
        let page = |next: &str| pictures(format!(r#"{{"assets":{{"items":[],"nextCursor":{next}}}}}"#).as_bytes()).map(|page| page.1);
        assert!(page("null") == Some(None) && page("\"2\"") == Some(Some("2".into())) && page("2").is_none() && page(&format!("\"{}\"", "x".repeat(4097))).is_none());
        assert!(!is_too_slow(30_000, 0) && is_too_slow(30_001, 0) && !is_too_slow(60_000, 480_000) && is_too_slow(60_001, 480_000));
        assert!(count(br#"[{"count":2},{"count":3}]"#) == Some(5) && count(br#"[{"count":"2"}]"#).is_none() && count(b"{}").is_none());
    }
    #[test]
    fn greeting() {
        let pong = br#"{"res":"pong"}"#;
        assert_eq!(check_server(pong, br#"{"major":4,"minor":0,"patch":0}"#), Ok(()));
        assert_eq!(check_server(pong, br#"{"major":3,"minor":1,"patch":2}"#), Err(Fail::Old("3.1.2".into())));
        assert_eq!(check_server(b"<html>", b""), Err(Fail::Strange));
        assert_eq!(check_rights(br#"{"permissions":["all"]}"#), Ok(()));
        assert_eq!(check_rights(br#"{"permissions":["asset.read","asset.view","album.read","asset.download"]}"#), Err(Fail::Rights(vec!["person.read"])));
        assert!(Fail::Rights(vec!["a", "b"]).text().contains("fehlen die Rechte a, b"));
        assert!(Fail::of(200).is_none() && Fail::of(302) == Some(Fail::Moved) && Fail::of(401) == Some(Fail::Key) && Fail::of(502) == Some(Fail::Server(502)));
        // Ein fremder Server
        assert!([401, 403, 404, 405].iter().all(|&status| Fail::of(status).unwrap().before_key() == Fail::Strange) && Fail::Certificate.before_key() == Fail::Certificate);
    }
    #[test]
    fn secrets() {
        let secret = Secret::new(" abc\n").unwrap();
        assert!(secret.bytes() == b"abc" && format!("{secret:?}") == "Secret");
        assert!(["", "a b", "a\r\nb", "\u{e4}"].iter().all(|bad| Secret::new(bad).is_none()) && Secret::new(&"a".repeat(257)).is_none());
    }
}
