// SPDX-License-Identifier: GPL-3.0-or-later
//! Was das Fenster gerade zeigt und was Maus und Tastatur daran ändern. Was nur das Betriebssystem kann, steht danach als Auftrag in `jobs`.
use crate::{albums::{self, Shelf}, field::{Field, Key}, head, immich::{self, Address, Fail, Secret}, library::*, line::{self, Content, Row, Span}, paint::Hit, people, recipe::*, remote::*, time, view, Moment, Path, Recipe};
use alloc::{collections::{BTreeMap, BTreeSet}, format, string::String, vec::Vec};
use grafik::{png::Picture, Rect, Scale};

/// Fotos, die nicht zur Mediathek gehören, aber von hier geöffnet wurden, haben Nummern ab hier.
pub const LOOSE: u32 = 0xf000_0000;
/// So stark lässt sich höchstens vergrößern, in Hundertsteln der Größe, die ins Fenster passt.
const MOST_ZOOM: i32 = 1600;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Place {
    All,
    Favorites,
    Deleted,
    Album(u32),
    Folder(usize),
    /// Alles, was in der Zeitleiste von Immich steht
    Immich,
    People,
    /// Die Übersicht aller Alben, von hier und von Immich
    Albums,
    /// Ein Album oder eine Person von Immich
    Group(u32),
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    Place(Place),
    /// Ein Album auf der Seite „Alle Alben“. In der Seitenleiste steht es oft auch, und jeder Knopf braucht seinen eigenen Namen.
    Shelf(Place),
    Span(Span),
    Search,
    Clear,
    Import,
    /// „Quelle verbinden“ und was dort zur Wahl steht
    Source,
    AddFolder,
    AddImmich,
    DropFolder(usize),
    DropImmich,
    /// Immich noch einmal versuchen oder neu anmelden
    Retry,
    NewAlbum,
    RenameAlbum,
    DropAlbum,
    /// Ein Foto in der Zeitleiste und der Kreis darauf
    Tile(u32),
    Pick(u32),
    Thumb,
    // Mit den gewählten Fotos
    Like,
    ToAlbum,
    FromAlbum,
    Delete,
    Restore,
    Unpick,
    // Im geöffneten Foto
    Back,
    Previous,
    Next,
    Picture,
    Zoom,
    Edit,
    Original,
    SaveCopy,
    Turn,
    Slider(usize),
    Crop(usize),
    Reset,
    Cancel,
    Done,
    // In einem Dialog
    Card,
    Name,
    Address,
    Secret,
    Album(u32),
    No,
    Yes,
}
/// Was das Programm erledigen soll
#[derive(Clone, PartialEq, Debug)]
pub enum Job {
    Save,
    Scan,
    Import,
    AddFolder,
    Throw(Vec<u32>),
    Restore(Vec<u32>),
    Destroy(Vec<u32>),
    /// Das Bild holen, so groß wie das Fenster oder mit jedem Punkt
    Load(u32, bool),
    /// Die bearbeitete Fassung als neue Datei daneben
    SaveCopy(u32),
    /// Mit Immich verbinden, so wie es im Dialog steht. `true` = auch unverschlüsselt
    Connect(bool),
    Disconnect,
    Sync,
    /// Bei Immich nach dem suchen, was auf den Bildern ist
    Look(String),
    /// Alle Bilder dieser Person holen
    Person(u32),
}
#[derive(Clone, PartialEq, Debug)]
pub enum Ask {
    Delete(Vec<u32>),
    Destroy(Vec<u32>),
    /// Album aussuchen oder neu anlegen
    ToAlbum(Vec<u32>),
    NewAlbum,
    RenameAlbum(u32),
    DropAlbum(u32),
    DropFolder(usize),
    Source,
    Immich,
    DropImmich,
}
/// Wie es um die Verbindung zu Immich steht
#[derive(Clone, PartialEq, Debug)]
pub enum Link {
    None,
    Busy,
    /// Um diese Zeit war alles abgeglichen.
    Good(Moment),
    Bad(Fail),
}
pub struct Viewer {
    pub id: u32,
    /// Wie es aus der Datei kam, und ob das jeder Punkt davon ist
    pub raw: Option<(Picture, bool)>,
    /// Mit dem Rezept, so wie es zu sehen ist
    pub shown: Option<Picture>,
    pub failed: bool,
    pub zoom: i32,
    /// Um so viele Punkte ist das vergrößerte Bild verschoben.
    pub pan: (i32, i32),
    pub original: bool,
    /// Der Entwurf beim Bearbeiten
    pub draft: Option<Recipe>,
}
/// Ein fertig verkleinertes Bild für die Zeitleiste und wozu es passt
pub struct Thumb {
    pub picture: Picture,
    pub changed: u64,
    pub recipe: Recipe,
}
/// Ein Vorschaubild, das fehlt oder nicht mehr passt, und wie viele Punkte des Bildschirms es füllt
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Wish {
    pub id: u32,
    pub width: i32,
    pub height: i32,
    /// An seiner Stelle ist gerade nur eine graue Fläche zu sehen.
    pub grey: bool,
}
/// Um eine Fläche ganz zu füllen, muss die längere Seite eines Bilds mit diesen Maßen mindestens so lang sein.
pub fn long_side(real: (u32, u32), width: i32, height: i32) -> u32 {
    let long = u64::from(real.0.max(real.1));
    let need = |side: i32, own: u32| (side.max(1) as u64 * long).div_ceil(own.max(1).into());
    // Beim Verkleinern ist gerundet worden.
    (need(width, real.0).max(need(height, real.1)) + 1).min(u32::MAX.into()) as u32
}
#[derive(Clone, Copy, PartialEq)]
enum Drag {
    Thumb(i32),
    Slider(usize),
    Crop(usize),
    Pan(i32, i32),
}
pub struct State {
    pub library: Library,
    pub loose: Vec<Photo>,
    pub now: Moment,
    /// Breite und Höhe des Fensters. Wie alles hier in den Punkten, in denen gezeichnet wird, nicht in denen des Bildschirms.
    pub size: (i32, i32),
    /// So viel feiner ist der Bildschirm.
    pub scale: Scale,
    pub place: Place,
    pub span: Span,
    pub search: Field,
    /// Wohin getippt wird: in die Suche. In einem Dialog immer in den Namen.
    pub typing: bool,
    pub name: Field,
    pub chosen: BTreeSet<u32>,
    /// Das Foto, auf dem die Tastatur steht
    pub cursor: Option<u32>,
    pub list: Vec<u32>,
    pub rows: Vec<Row>,
    counts: Vec<(Place, usize)>,
    /// Was auf der Seite „Alle Alben“ steht, sonst leer
    pub shelf: Vec<Shelf>,
    pub scroll: i32,
    /// So weit ist die Liste der Alben im Dialog gerollt.
    pub slide: i32,
    pub viewer: Option<Viewer>,
    pub ask: Option<Ask>,
    pub hot: Option<Act>,
    pub focus: Option<Act>,
    /// Der Fokus ist nur zu sehen, wenn jemand die Tastatur benutzt.
    pub keys: bool,
    pub hits: Vec<Hit>,
    pub jobs: Vec<Job>,
    pub thumbs: BTreeMap<u32, Thumb>,
    /// Es werden noch Ordner gelesen.
    pub busy: bool,
    /// Es werden noch Maße und Aufnahmezeiten gelesen. Solange fehlen Fotos, von denen beides noch kommt (`Photo::is_unread`): Sonst würden sie gleich
    /// wieder an eine andere Stelle springen.
    pub reading: bool,
    /// Ordner, die gerade nicht da sind, zum Beispiel auf einem abgezogenen Stick
    pub away: BTreeSet<usize>,
    /// Bilder in Formaten, die „Fotos“ noch nicht zeigen kann
    pub others: usize,
    pub notice: String,
    pub remote: Remote,
    pub link: Link,
    /// So heißt der Server an der Quelle.
    pub server: String,
    /// Der Server kann nach dem suchen, was auf den Bildern ist.
    pub can_look: bool,
    /// Was er zur Suche fand, die gerade dasteht
    pub found: BTreeSet<u32>,
    pub faces: BTreeMap<u32, Picture>,
    // Im Dialog für Immich
    pub address: Field,
    pub secret: Field,
    pub wrong: Option<Fail>,
    pub connecting: bool,
    held: Option<Drag>,
    pressed: Option<Act>,
}
/// Wohin gezeichnet wird
pub struct Frame {
    pub side: Rect,
    pub head: Rect,
    pub grid: Rect,
    pub foot: Rect,
}
pub const EDGE: i32 = 16;
/// Breite der Infospalte neben einem geöffneten Foto
pub const SIDE: i32 = 300;

impl State {
    pub fn new(library: Library, now: Moment) -> Self {
        let mut library = library;
        library.settle();
        let mut state = State { library, loose: Vec::new(), now, size: (1080, 720), scale: Scale::ONE, place: Place::All, span: Span::Days, search: Field::default(), typing: false, name: Field::default(),
            chosen: BTreeSet::new(), cursor: None, list: Vec::new(), rows: Vec::new(), counts: Vec::new(), shelf: Vec::new(), scroll: 0, slide: 0, viewer: None, ask: None, hot: None, focus: None, keys: false, hits: Vec::new(),
            jobs: Vec::new(), thumbs: BTreeMap::new(), busy: true, reading: false, away: BTreeSet::new(), others: 0, notice: String::new(), remote: Remote::default(), link: Link::None, server: String::new(),
            can_look: false, found: BTreeSet::new(), faces: BTreeMap::new(), address: Field::default(), secret: Field::default(), wrong: None, connecting: false, held: None, pressed: None };
        state.refresh();
        state
    }
    pub fn frame(&self) -> Frame {
        let (width, height) = self.size;
        let top = 57 + if self.trouble().is_some() { 72 } else { 0 };
        Frame { side: Rect::new(0, 0, 214, height), head: Rect::new(214, 0, width, 56), grid: Rect::new(214, top, width, height - 34), foot: Rect::new(214, height - 34, width, height) }
    }
    /// Steht hier etwas von diesem PC und nicht nur, was Immich kennt?
    pub fn is_own(&self) -> bool {
        !matches!(self.place, Place::Immich | Place::People | Place::Group(_))
    }
    /// Was mit Immich nicht stimmt, wenn gerade etwas von dort zu sehen ist
    pub fn trouble(&self) -> Option<&Fail> {
        match (&self.link, self.place) {
            (Link::Bad(fail), Place::Immich | Place::People | Place::Group(_)) => Some(fail),
            _ => None,
        }
    }
    pub fn photo(&self, id: u32) -> Option<&Photo> {
        match id {
            LOOSE.. => self.loose.get((id - LOOSE) as usize),
            FAR.. => self.remote.get(id).map(|far| &far.photo),
            _ => self.library.get(id),
        }
    }
    /// Gehört es gerade dazu? Fehlende Dateien sind nicht zu sehen, ihr Eintrag bleibt aber.
    fn is_here(&self, photo: &Photo) -> bool {
        photo.place == Where::Here && photo.home.is_some()
    }
    fn belongs(&self, photo: &Photo, place: Place) -> bool {
        match place {
            Place::Deleted => matches!(photo.place, Where::Bin(..)),
            _ if !self.is_here(photo) || self.reading && photo.is_unread() => false,
            Place::All => true,
            Place::Favorites => self.is_liked(photo),
            Place::Folder(at) => photo.home == Some(at),
            Place::Album(_) | Place::Albums | Place::Immich | Place::People | Place::Group(_) => false,
        }
    }
    /// Ein Herz hat es auch, wenn dasselbe Bild bei Immich eins hat.
    pub fn is_liked(&self, photo: &Photo) -> bool {
        photo.favorite || self.remote.mate(photo.id).is_some_and(|far| far.photo.favorite)
    }
    /// Was an diesem Ort steht. Dasselbe Bild steht nur einmal da, und zwar das von diesem PC.
    pub(crate) fn there(&self, place: Place) -> Vec<&Photo> {
        let twin = |far: &Far| far.twins.iter().find_map(|&id| self.library.get(id).filter(|photo| self.belongs(photo, Place::All)));
        match place {
            Place::People | Place::Albums => Vec::new(),
            Place::Album(id) => {
                let ids = self.library.albums.iter().find(|album| album.id == id).into_iter().flat_map(|album| &album.photos);
                ids.filter_map(|&id| self.library.get(id)).filter(|photo| self.belongs(photo, Place::All)).collect()
            }
            Place::Immich | Place::Group(_) => {
                let mut seen = BTreeSet::new();
                let far: Vec<&Far> = match place {
                    Place::Group(id) => self.remote.group(id).into_iter().flat_map(|group| &group.members).filter_map(|&id| self.remote.get(id)).collect(),
                    _ => self.remote.photos.iter().filter(|far| far.shown).collect(),
                };
                far.into_iter().map(|far| twin(far).unwrap_or(&far.photo)).filter(|photo| seen.insert(photo.id)).collect()
            }
            _ => {
                let far = self.remote.photos.iter().filter(|far| far.shown && (place == Place::All || place == Place::Favorites && far.photo.favorite) && twin(far).is_none());
                self.library.photos.iter().filter(|photo| self.belongs(photo, place)).chain(far.map(|far| &far.photo)).collect()
            }
        }
    }
    /// So viele Fotos stehen dort, Stand vom letzten `refresh`.
    pub fn count(&self, place: Place) -> usize {
        self.counts.iter().find(|count| count.0 == place).map_or(0, |count| count.1)
    }
    /// Die Wörter der Suche, jedes mit den Fotos in Alben und von Personen, die so heißen
    fn words(&self) -> Vec<(String, BTreeSet<u32>)> {
        self.search.text().to_lowercase().split_whitespace().map(|word| {
            let albums = self.library.albums.iter().map(|album| (&album.name, &album.photos)).chain(self.remote.groups.iter().map(|group| (&group.name, &group.members)));
            (word.into(), albums.filter(|album| album.0.to_lowercase().contains(word)).flat_map(|album| album.1).copied().collect())
        }).collect()
    }
    /// Jedes Wort der Suche muss passen: auf Name, Ordner, Album, Person, Ort oder Datum. Oder Immich hat es auf dem Bild gefunden.
    fn matches(&self, photo: &Photo, words: &[(String, BTreeSet<u32>)]) -> bool {
        if words.is_empty() {
            return true;
        }
        let far = self.far(photo.id);
        let has = |ids: &BTreeSet<u32>| ids.contains(&photo.id) || far.is_some_and(|far| ids.contains(&far.photo.id));
        let spot = far.map_or(String::new(), |far| far.spot.to_lowercase());
        let path = ordner::names::text(&photo.path).to_lowercase();
        has(&self.found) || words.iter().all(|(word, ids)| path.contains(word.as_str()) || spot.contains(word.as_str()) || time::has_word(photo.taken, word)
            || self.is_liked(photo) && "favoriten".starts_with(word.as_str()) && word.len() > 3 || has(ids))
    }
    /// Stellt die Liste neu zusammen. Was im Bild steht, bleibt dabei an seiner Stelle, auch wenn darüber Fotos dazukommen.
    pub fn refresh(&mut self) {
        let anchor = self.rows.iter().find(|row| row.top + row.height > self.scroll && matches!(row.content, Content::Tiles(_))).and_then(|row| match &row.content {
            Content::Tiles(tiles) => tiles.first().map(|tile| (tile.id, row.top - self.scroll)),
            _ => None,
        }).filter(|_| self.scroll > 0);
        let places = [Place::All, Place::Favorites, Place::Deleted, Place::Immich].into_iter().chain(self.library.albums.iter().map(|album| Place::Album(album.id))).chain((0..self.library.folders.len()).map(Place::Folder));
        self.counts = places.map(|place| (place, self.there(place).len())).chain(self.remote.groups.iter().map(|group| (Place::Group(group.id), group.members.len()))).collect();
        self.counts.push((Place::Albums, self.library.albums.len() + self.remote.groups.iter().filter(|group| group.kind == Kind::Album).count()));
        self.shelf = if self.place == Place::Albums { albums::list(self) } else { Vec::new() };
        let words = self.words();
        let when = |photo: &Photo| match photo.place { Where::Bin(_, when) if self.place == Place::Deleted => when, _ => photo.taken };
        let mut found = self.there(self.place);
        found.retain(|photo| self.matches(photo, &words));
        found.sort_by(|a, b| when(b).cmp(&when(a)).then_with(|| ordner::names::order(&a.path, &b.path)));
        let all: Vec<_> = found.iter().map(|photo| (photo.id, when(photo), photo.shape())).collect();
        self.list = all.iter().map(|photo| photo.0).collect();
        let width = self.frame().grid.width() - 2 * EDGE;
        self.rows = line::rows(&all, Some(self.span), width, self.now);
        let known: BTreeSet<u32> = self.list.iter().copied().collect();
        self.chosen.retain(|id| known.contains(id));
        self.cursor = self.cursor.filter(|id| known.contains(id));
        if let Some((id, away)) = anchor {
            if let Some(row) = self.row_of(id) {
                self.scroll = self.rows[row].top - away;
            }
        }
        self.scroll_to(self.scroll);
    }
    fn row_of(&self, id: u32) -> Option<usize> {
        self.rows.iter().position(|row| matches!(&row.content, Content::Tiles(tiles) if tiles.iter().any(|tile| tile.id == id)))
    }
    /// Höhe von allem in der Zeitleiste
    pub fn length(&self) -> i32 {
        if self.place == Place::People {
            return people::length(self);
        }
        if self.place == Place::Albums {
            return albums::length(self);
        }
        self.rows.last().map_or(0, |row| row.top + row.height + EDGE)
    }
    fn scroll_to(&mut self, to: i32) {
        self.scroll = to.min(self.length() - self.frame().grid.height()).max(0);
    }
    fn slide_to(&mut self, to: i32) {
        self.slide = to.min(self.library.albums.len() as i32 * view::ROW - view::album_list(self).height()).max(0);
    }
    /// Was der Rollbalken bewegt: wo es liegt, wie lang es ist und wie weit es gerollt ist
    fn track(&self) -> (Rect, i32, i32) {
        if self.ask.is_some() {
            return (view::album_list(self), self.library.albums.len() as i32 * view::ROW, self.slide);
        }
        (self.frame().grid, self.length(), self.scroll)
    }
    /// Der Rollbalken der Seite, wenn nicht alles hineinpasst
    pub fn thumb(&self) -> Option<Rect> {
        Self::bar(self.frame().grid, self.length(), self.scroll)
    }
    pub fn bar(grid: Rect, length: i32, scroll: i32) -> Option<Rect> {
        if length <= grid.height() {
            return None;
        }
        let part = |value: i32| (i64::from(value) * i64::from(grid.height()) / i64::from(length)) as i32;
        let height = part(grid.height()).max(36);
        let top = i64::from(scroll) * i64::from(grid.height() - height) / i64::from(length - grid.height());
        Some(Rect::sized(grid.right - 11, grid.top + top as i32, 8, height))
    }
    /// Größe des Fensters in Punkten des Bildschirms
    pub fn resize(&mut self, width: i32, height: i32, scale: Scale) {
        let size = (scale.covering(width), scale.covering(height));
        if (self.size, self.scale) != (size, scale) {
            (self.size, self.scale) = (size, scale);
            self.refresh();
            if let Some(viewer) = &mut self.viewer {
                viewer.pan = (0, 0);
                let id = viewer.id;
                self.jobs.push(Job::Load(id, false));
            }
        }
    }

    // Das geöffnete Foto
    /// Wo das Bild liegen darf
    pub fn stage(&self) -> Rect {
        Rect::new(64, 24, self.size.0 - SIDE - 64, self.size.1 - 84)
    }
    /// So groß muss das Bild dafür höchstens sein.
    pub fn stage_side(&self) -> u32 {
        self.scale.to(self.stage().width().max(self.stage().height())).clamp(64, 4096) as u32
    }
    pub fn open(&mut self, id: u32) {
        self.viewer = Some(Viewer { id, raw: None, shown: None, failed: false, zoom: 100, pan: (0, 0), original: false, draft: None });
        (self.cursor, self.typing, self.focus) = (Some(id), false, None);
        self.jobs.push(Job::Load(id, false));
    }
    /// Das Bild ist da. `real` sind die Maße der Datei. Ohne Bild ließ sie sich nicht lesen.
    pub fn loaded(&mut self, id: u32, picture: Option<Picture>, real: (u32, u32), full: bool) {
        if let Some(photo) = self.library.get_mut(id).filter(|_| picture.is_some()) {
            (photo.width, photo.height) = real;
        }
        if let Some(photo) = id.checked_sub(LOOSE).and_then(|at| self.loose.get_mut(at as usize)) {
            (photo.width, photo.height) = real;
        }
        let Some(viewer) = self.viewer.as_mut().filter(|viewer| viewer.id == id) else { return };
        match picture {
            // Das große bleibt, wenn das kleine später kommt.
            Some(_) if !full && matches!(viewer.raw, Some((_, true))) => {}
            Some(picture) => (viewer.raw, viewer.failed) = (Some((picture, full)), false),
            None => viewer.failed = viewer.raw.is_none(),
        }
        self.develop();
    }
    /// Wendet das Rezept auf das geöffnete Bild an.
    fn develop(&mut self) {
        let Some(id) = self.viewer.as_ref().map(|viewer| viewer.id) else { return };
        let saved = self.photo(id).map_or(Recipe::default(), |photo| photo.recipe);
        let viewer = self.viewer.as_mut().unwrap();
        let recipe = if viewer.original { Recipe::default() } else { viewer.draft.unwrap_or(saved) };
        viewer.shown = viewer.raw.as_ref().map(|raw| recipe.apply(&raw.0, viewer.draft.is_none()));
    }
    /// Wo das Bild gerade liegt, vergrößert auch über den Rand hinaus
    pub fn picture_area(&self) -> Option<Rect> {
        let viewer = self.viewer.as_ref()?;
        let (shown, stage, photo) = (viewer.shown.as_ref()?, self.stage(), self.photo(viewer.id)?);
        // Kleine Bilder bleiben klein.
        let (wide, high) = (i64::from(shown.width.max(1)), i64::from(shown.height.max(1)));
        let recipe = if viewer.original || viewer.draft.is_some() { Recipe { turns: viewer.draft.unwrap_or_default().turns, ..Recipe::default() } } else { photo.recipe };
        let real = if photo.width > 0 { recipe.size(photo.width, photo.height) } else { (shown.width as u32, shown.height as u32) };
        let width = i64::from(stage.width().max(1)).min(i64::from(stage.height().max(1)) * wide / high).min(i64::from(self.scale.from(real.0 as i32))).max(1);
        let width = width * i64::from(viewer.zoom) / 100;
        let (width, height) = (width as i32, (width * high / wide).max(1) as i32);
        Some(Rect::sized(stage.left + (stage.width() - width) / 2 + viewer.pan.0, stage.top + (stage.height() - height) / 2 + viewer.pan.1, width, height))
    }
    /// Vergrößert um die Stelle `at` herum.
    fn zoom(&mut self, zoom: i32, at: (i32, i32)) {
        let Some(old) = self.picture_area() else { return };
        let has_original = self.viewer.as_ref().is_some_and(|viewer| self.has_original(viewer.id));
        let viewer = self.viewer.as_mut().unwrap();
        if viewer.draft.is_some() {
            return;
        }
        let before = viewer.zoom;
        viewer.zoom = zoom.clamp(100, MOST_ZOOM);
        if viewer.zoom == before {
            return;
        }
        let place = |from: i32, at: i32| (i64::from(at - from) * i64::from(viewer.zoom) / i64::from(before)) as i32;
        let wanted = (at.0 - place(old.left, at.0), at.1 - place(old.top, at.1));
        let (id, needs) = (viewer.id, !matches!(viewer.raw, Some((_, true))) && has_original);
        let new = self.picture_area().unwrap();
        let viewer = self.viewer.as_mut().unwrap();
        viewer.pan = (viewer.pan.0 + wanted.0 - new.left, viewer.pan.1 + wanted.1 - new.top);
        self.keep_near();
        if needs && !self.jobs.contains(&Job::Load(id, true)) {
            self.jobs.push(Job::Load(id, true));
        }
    }
    /// Dieses Bild bei Immich: es selbst oder dasselbe wie das auf diesem PC
    pub fn far(&self, id: u32) -> Option<&Far> {
        if id >= FAR { self.remote.get(id) } else { self.remote.mate(id) }
    }
    /// Lässt sich die Datei selbst zeigen? Von Immich gibt es sonst nur die große Vorschau.
    pub fn has_original(&self, id: u32) -> bool {
        !(FAR..LOOSE).contains(&id) || self.remote.get(id).is_some_and(|far| far.video.is_none() && head::kind(&far.photo.path) == Some(head::Kind::Shown))
    }
    /// Das vergrößerte Bild lässt sich nicht aus dem Fenster schieben.
    fn keep_near(&mut self) {
        let (Some(area), stage) = (self.picture_area(), self.stage()) else { return };
        let viewer = self.viewer.as_mut().unwrap();
        let limit = |size: i32, room: i32| ((size - room) / 2).max(0);
        let (x, y) = (limit(area.width(), stage.width()), limit(area.height(), stage.height()));
        viewer.pan = (viewer.pan.0.clamp(-x, x), viewer.pan.1.clamp(-y, y));
    }
    fn step(&mut self, by: isize) {
        let Some(viewer) = self.viewer.as_ref().filter(|viewer| viewer.draft.is_none()) else { return };
        let ids: Vec<u32> = if viewer.id >= LOOSE { (LOOSE..LOOSE + self.loose.len() as u32).collect() } else { self.list.clone() };
        let next = ids.iter().position(|&id| id == viewer.id).and_then(|at| ids.get(at.checked_add_signed(by)?));
        if let Some(&id) = next {
            self.open(id);
        }
    }
    /// Gibt es davor oder danach noch eins?
    pub fn has_step(&self, by: isize) -> bool {
        let Some(viewer) = &self.viewer else { return false };
        if viewer.id >= LOOSE {
            return ((viewer.id - LOOSE) as usize).checked_add_signed(by).is_some_and(|at| at < self.loose.len());
        }
        self.list.iter().position(|&id| id == viewer.id).and_then(|at| at.checked_add_signed(by)).is_some_and(|at| at < self.list.len())
    }
    /// Zeigt das Rezept in diesem Augenblick, beim Ändern den Entwurf.
    fn redraft(&mut self, work: impl FnOnce(&mut Recipe)) {
        if let Some(draft) = self.viewer.as_mut().and_then(|viewer| viewer.draft.as_mut()) {
            work(draft);
            self.develop();
        }
    }

    // Eingaben
    fn at(&self, x: i32, y: i32) -> Option<Act> {
        self.hits.iter().rev().find(|hit| hit.area.contains(x, y)).map(|hit| hit.act)
    }
    fn area(&self, act: Act) -> Option<Rect> {
        self.hits.iter().rev().find(|hit| hit.act == act).map(|hit| hit.area)
    }
    /// Die Maus ist hier. Liefert, ob sich dadurch etwas ändert.
    pub fn hover(&mut self, x: i32, y: i32) -> bool {
        if self.held.is_some() {
            self.drag(x, y);
            return true;
        }
        let new = self.at(x, y);
        core::mem::replace(&mut self.hot, new) != new
    }
    pub fn press(&mut self, x: i32, y: i32) {
        (self.keys, self.pressed) = (false, self.at(x, y));
        self.typing = self.pressed == Some(Act::Search) && self.ask.is_none();
        self.held = match self.pressed {
            Some(Act::Thumb) => { let (area, length, scroll) = self.track(); Self::bar(area, length, scroll) }.map(|thumb| Drag::Thumb(if thumb.contains(thumb.left, y) { y - thumb.top } else { thumb.height() / 2 })),
            Some(Act::Slider(at)) => Some(Drag::Slider(at)),
            Some(Act::Crop(at)) => Some(Drag::Crop(at)),
            Some(Act::Picture) => self.viewer.as_ref().filter(|viewer| viewer.zoom > 100).map(|viewer| Drag::Pan(x - viewer.pan.0, y - viewer.pan.1)),
            _ => None,
        };
        if matches!(self.held, Some(Drag::Thumb(_) | Drag::Slider(_))) {
            self.drag(x, y);
        }
    }
    fn drag(&mut self, x: i32, y: i32) {
        match self.held {
            Some(Drag::Thumb(under)) => {
                let (grid, length, scroll) = self.track();
                let Some(thumb) = Self::bar(grid, length, scroll) else { return };
                let room = i64::from((grid.height() - thumb.height()).max(1));
                let to = (i64::from(y - under - grid.top) * i64::from(length - grid.height()) / room) as i32;
                if self.ask.is_some() { self.slide_to(to) } else { self.scroll_to(to) }
            }
            Some(Drag::Slider(at)) => {
                let Some(area) = self.area(Act::Slider(at)) else { return };
                let value = (200 * (x - area.left - 8) / (area.width() - 16).max(1) - 100).clamp(-100, 100);
                // In der Mitte rastet er ein.
                self.redraft(|draft| draft.tone[at] = if value.abs() < 4 { 0 } else { value as i8 });
            }
            Some(Drag::Crop(corner)) => {
                let Some(area) = self.picture_area() else { return };
                let to = |at: i32, from: i32, all: i32| (i64::from(at - from) * i64::from(FULL) / i64::from(all.max(1))).clamp(0, FULL.into()) as u16;
                let (x, y) = (to(x, area.left, area.width()), to(y, area.top, area.height()));
                self.redraft(|draft| {
                    let [left, top, right, bottom] = &mut draft.crop;
                    if corner % 2 == 0 { *left = x.min(*right - LEAST) } else { *right = x.max(*left + LEAST) }
                    if corner < 2 { *top = y.min(*bottom - LEAST) } else { *bottom = y.max(*top + LEAST) }
                });
            }
            Some(Drag::Pan(from_x, from_y)) => {
                if let Some(viewer) = &mut self.viewer {
                    viewer.pan = (x - from_x, y - from_y);
                }
                self.keep_near();
            }
            None => {}
        }
    }
    /// Losgelassen. Es zählt nur, was auch gedrückt wurde.
    pub fn release(&mut self, x: i32, y: i32, more: bool) {
        let (held, pressed) = (self.held.take(), self.pressed.take());
        if held.is_none() && pressed.is_some() && pressed == self.at(x, y) {
            self.act(pressed.unwrap(), more);
        }
    }
    /// Zweimal schnell geklickt
    pub fn double(&mut self, x: i32, y: i32) {
        if self.at(x, y) == Some(Act::Picture) {
            let zoom = self.viewer.as_ref().map_or(100, |viewer| viewer.zoom);
            self.zoom(if zoom > 100 { 100 } else { 250 }, (x, y));
        } else {
            self.press(x, y);
        }
    }
    /// `steps` in Hundertzwanzigsteln einer Raste, nach oben positiv
    pub fn wheel(&mut self, steps: i32, x: i32, y: i32) {
        if self.ask.is_some() {
            self.slide_to(self.slide - steps);
        } else if let Some(viewer) = &self.viewer {
            let zoom = viewer.zoom;
            self.zoom(if steps > 0 { zoom * 5 / 4 } else { zoom * 4 / 5 }, (x, y));
        } else {
            self.scroll_to(self.scroll - steps); // 120 Punkte je Raste
        }
    }
    pub fn letter(&mut self, c: char) {
        self.letters([c]);
    }
    /// Mehrere auf einmal, gesucht wird danach nur einmal.
    pub fn letters(&mut self, all: impl IntoIterator<Item = char>) {
        let search = self.is_search();
        if let Some(field) = self.line() {
            all.into_iter().for_each(|c| field.put(c));
            if self.has_name() {
                // Wer tippt, meint danach mit Eingabe den Namen und nicht mehr das Album oder den Knopf von vorher.
                self.focus = Some(Act::Name);
            }
            if search {
                self.searched();
            }
        }
    }
    /// Die Zeile, in die gerade getippt wird
    fn line(&mut self) -> Option<&mut Field> {
        if self.has_name() {
            return Some(&mut self.name);
        }
        if self.is_login() {
            self.wrong = None;
            return Some(if self.focus == Some(Act::Secret) { &mut self.secret } else { &mut self.address });
        }
        self.is_search().then_some(&mut self.search)
    }
    fn is_search(&self) -> bool {
        self.typing && self.ask.is_none() && self.viewer.is_none()
    }
    pub fn is_login(&self) -> bool {
        self.ask == Some(Ask::Immich) && !self.connecting && matches!(self.focus, Some(Act::Address | Act::Secret))
    }
    fn searched(&mut self) {
        self.scroll = 0;
        self.found.clear();
        let text = self.search.text();
        if self.can_look && self.place != Place::Albums && text.trim().chars().count() > 2 {
            self.jobs.push(Job::Look(text));
        }
        self.refresh();
    }
    /// Das fand Immich. Eine Antwort auf eine ältere Suche zählt nicht mehr.
    pub fn looked(&mut self, text: &str, keys: &[immich::Key]) {
        if self.search.text() == text {
            self.found = keys.iter().filter_map(|key| self.remote.find(key)).collect();
            self.refresh();
        }
    }
    /// Wird gerade ein Name getippt?
    pub fn has_name(&self) -> bool {
        matches!(self.ask, Some(Ask::ToAlbum(_) | Ask::NewAlbum | Ask::RenameAlbum(_)))
    }
    pub fn is_typing(&self) -> bool {
        self.has_name() || self.is_login() || self.is_search()
    }
    /// Eine Taste mit ihrer Nummer aus Windows. Liefert, ob sie etwas getan hat.
    pub fn key(&mut self, key: u32, ctrl: bool, shift: bool) -> bool {
        const TAB: u32 = 9;
        const ENTER: u32 = 13;
        const ESCAPE: u32 = 27;
        const SPACE: u32 = 32;
        if self.is_typing() {
            let edit = match key { 37 => Some(Key::Left), 39 => Some(Key::Right), 36 => Some(Key::Home), 35 => Some(Key::End), 8 => Some(Key::Back), 46 => Some(Key::Delete), _ => None };
            if let Some(edit) = edit {
                let search = self.is_search();
                if let Some(field) = self.line() {
                    field.press(edit);
                }
                if search && matches!(edit, Key::Back | Key::Delete) {
                    self.searched();
                }
                return true;
            }
        }
        match key {
            TAB => {
                self.keys = true;
                let stops: Vec<Act> = self.hits.iter().filter(|hit| hit.stop).map(|hit| hit.act).collect();
                if stops.is_empty() {
                    return false;
                }
                let at = self.focus.and_then(|focus| stops.iter().position(|&act| act == focus));
                let next = match (at, shift) {
                    (Some(at), false) => (at + 1) % stops.len(),
                    (Some(at), true) => (at + stops.len() - 1) % stops.len(),
                    (None, false) => 0,
                    (None, true) => stops.len() - 1,
                };
                self.focus = Some(stops[next]);
                self.typing = self.focus == Some(Act::Search);
            }
            ENTER if self.is_login() => self.act(Act::Yes, false),
            ENTER if self.has_name() && !matches!(self.focus, Some(Act::No | Act::Album(_)) if self.keys) => self.act(Act::Yes, false),
            ENTER | SPACE if self.keys && self.focus.is_some() && !(key == SPACE && self.is_typing()) => self.act(self.focus.unwrap(), false),
            ESCAPE if self.ask.is_some() => self.act(Act::No, false),
            33 | 34 | 38 | 40 if matches!(self.ask, Some(Ask::ToAlbum(_))) => self.pick_album(key),
            _ if self.ask.is_some() => return false,
            ESCAPE if self.viewer.as_ref().is_some_and(|viewer| viewer.draft.is_some()) => self.act(Act::Cancel, false),
            ESCAPE if self.viewer.is_some() => self.act(Act::Back, false),
            _ if self.viewer.is_some() => return self.viewer_key(key),
            ESCAPE if self.typing || !self.search.is_empty() => {
                self.typing = false;
                self.act(Act::Clear, false);
            }
            ESCAPE => self.act(Act::Unpick, false),
            70 if ctrl => (self.typing, self.focus) = (true, Some(Act::Search)),
            65 if ctrl && !self.typing => self.chosen = self.list.iter().copied().filter(|&id| id < FAR).collect(),
            116 => {
                self.jobs.push(Job::Scan);
                if self.link != Link::None {
                    self.jobs.push(Job::Sync);
                }
            }
            // Aus der Suche führt der Pfeil nach unten in das, was gefunden ist.
            35..=40 if !self.shelf.is_empty() && (key == 40 || !self.typing) => self.browse(key),
            _ if self.typing => return false,
            46 if self.cursor.is_some() || !self.chosen.is_empty() => self.act(Act::Delete, false),
            ENTER => {
                if let Some(id) = self.cursor {
                    self.open(id);
                }
            }
            SPACE => {
                if let Some(id) = self.cursor {
                    self.act(Act::Pick(id), false);
                }
            }
            33 => self.scroll_to(self.scroll - self.frame().grid.height()),
            34 => self.scroll_to(self.scroll + self.frame().grid.height()),
            36 => self.move_to(self.list.first().copied()),
            35 => self.move_to(self.list.last().copied()),
            37..=40 => self.arrow(key),
            _ => return false,
        }
        true
    }
    fn viewer_key(&mut self, key: u32) -> bool {
        let middle = { let stage = self.stage(); ((stage.left + stage.right) / 2, (stage.top + stage.bottom) / 2) };
        let zoom = self.viewer.as_ref().map_or(100, |viewer| viewer.zoom);
        let is_edited = self.viewer.as_ref().is_some_and(|viewer| viewer.draft.is_some());
        match key {
            37 | 33 => self.step(-1),
            39 | 34 | 32 => self.step(1),
            107 | 187 => self.zoom(zoom * 5 / 4, middle),
            109 | 189 => self.zoom(zoom * 4 / 5, middle),
            46 if !is_edited => self.act(Act::Delete, false),
            70 if !is_edited => self.act(Act::Like, false),
            82 => self.act(Act::Turn, false),
            _ => return false,
        }
        true
    }
    fn move_to(&mut self, id: Option<u32>) {
        let Some(row) = id.and_then(|id| self.row_of(id)) else { return };
        (self.cursor, self.keys, self.focus) = (id, true, None);
        let (top, height, room) = (self.rows[row].top, self.rows[row].height, self.frame().grid.height());
        // Die Überschrift darüber soll mit zu sehen sein.
        self.scroll_to(self.scroll.min(top - line::TITLE).max(top + height + EDGE - room));
    }
    fn arrow(&mut self, key: u32) {
        let Some(id) = self.cursor else { return self.move_to(self.list.first().copied()) };
        let Some(at) = self.list.iter().position(|&other| other == id) else { return };
        if key == 37 || key == 39 {
            return self.move_to(self.list.get(if key == 37 { at.wrapping_sub(1) } else { at + 1 }).copied());
        }
        let Some(row) = self.row_of(id) else { return };
        let tiles = |row: &Row| if let Content::Tiles(tiles) = &row.content { Some(tiles.clone()) } else { None };
        let middle = tiles(&self.rows[row]).and_then(|all| all.into_iter().find(|tile| tile.id == id)).map_or(0, |tile| tile.x + tile.width / 2);
        let next = if key == 38 { self.rows[..row].iter().rev().find_map(tiles) } else { self.rows[row + 1..].iter().find_map(tiles) };
        self.move_to(next.and_then(|all| all.into_iter().min_by_key(|tile| (tile.x + tile.width / 2 - middle).abs())).map(|tile| tile.id));
    }
    /// Geht auf der Seite „Alle Alben“ zum nächsten.
    fn browse(&mut self, key: u32) {
        let (last, columns) = (self.shelf.len() - 1, albums::columns(self));
        let old = self.shelf.iter().position(|one| self.focus == Some(Act::Shelf(one.place)));
        let at = match (old, key) {
            (_, 35) => last,
            (None, _) | (_, 36) => 0,
            (Some(at), 37) => at.saturating_sub(1),
            (Some(at), 38) => at.checked_sub(columns).unwrap_or(at),
            (Some(at), 39) => (at + 1).min(last),
            // Ist die letzte Reihe kürzer, geht es dort an ihr Ende.
            (Some(at), _) => if at / columns < last / columns { (at + columns).min(last) } else { at },
        };
        (self.focus, self.keys, self.typing) = (Some(Act::Shelf(self.shelf[at].place)), true, false);
        let (cell, room) = (albums::cell(self, at), self.frame().grid.height());
        self.scroll_to(self.scroll.max(cell.bottom + EDGE - room).min(cell.top - EDGE));
    }
    /// Geht im Dialog „Zu einem Album“ durch die Liste.
    fn pick_album(&mut self, key: u32) {
        let Some(last) = self.library.albums.len().checked_sub(1) else { return };
        let (old, room) = (self.library.albums.iter().position(|album| self.focus == Some(Act::Album(album.id))), view::album_list(self).height());
        let page = (room / view::ROW) as usize;
        let at = match (old, key) {
            (None, _) => (self.slide / view::ROW) as usize,
            (Some(at), 33) => at.saturating_sub(page),
            (Some(at), 34) => at + page,
            (Some(at), 38) => at.saturating_sub(1),
            (Some(at), _) => at + 1,
        }.min(last);
        (self.focus, self.keys) = (Some(Act::Album(self.library.albums[at].id)), true);
        let top = at as i32 * view::ROW;
        self.slide_to(self.slide.max(top + view::ROW - room).min(top));
    }
    /// Womit die Knöpfe gerade arbeiten: das geöffnete Foto, die gewählten oder das unter der Tastatur
    fn meant(&self) -> Vec<u32> {
        match &self.viewer {
            Some(viewer) => [viewer.id].into_iter().filter(|&id| is_own(id)).collect(),
            None if self.chosen.is_empty() => self.cursor.into_iter().filter(|&id| is_own(id)).collect(),
            None => self.list.iter().copied().filter(|id| self.chosen.contains(id)).collect(),
        }
    }
    fn begin(&mut self, ask: Ask, name: &str) {
        (self.name, self.focus) = (Field::new(name), Some(Act::No));
        (self.ask, self.slide) = (Some(ask), 0);
    }
    pub fn act(&mut self, act: Act, more: bool) {
        self.notice.clear();
        let in_library = self.viewer.as_ref().is_none_or(|viewer| viewer.id < FAR);
        match act {
            Act::Place(place) => {
                (self.place, self.scroll, self.cursor) = (place, 0, None);
                self.chosen.clear();
                self.search = Field::default();
                self.found.clear();
                self.refresh();
                if let Some(group) = self.shown_group().filter(|group| group.kind == Kind::Person) {
                    self.jobs.push(Job::Person(group.id));
                }
            }
            Act::Shelf(place) => {
                self.act(Act::Place(place), false);
                self.focus = Some(Act::Place(place));
            }
            Act::Span(span) => {
                self.span = span;
                self.refresh();
            }
            Act::Search => self.typing = true,
            Act::Clear => {
                self.search = Field::default();
                self.searched();
            }
            Act::Import => self.jobs.push(Job::Import),
            Act::Source => self.begin(Ask::Source, ""),
            Act::AddFolder => {
                (self.ask, self.focus) = (None, None);
                self.jobs.push(Job::AddFolder);
            }
            // Mehr als ein Immich gibt es nicht.
            Act::AddImmich if self.link != Link::None => {
                (self.ask, self.focus) = (None, None);
                self.act(Act::Place(Place::Immich), false);
            }
            Act::AddImmich => self.login(""),
            Act::DropImmich => self.begin(Ask::DropImmich, ""),
            Act::Retry => match &self.link {
                Link::Bad(fail) if fail.needs_key() => self.login(&self.address.value()),
                Link::Bad(_) => self.jobs.push(Job::Sync),
                _ => {}
            },
            Act::Address | Act::Secret => self.focus = Some(act),
            Act::DropFolder(at) => self.begin(Ask::DropFolder(at), ""),
            Act::NewAlbum => self.begin(Ask::NewAlbum, ""),
            Act::RenameAlbum | Act::DropAlbum => {
                let Place::Album(id) = self.place else { return };
                let name = self.library.album(id).map_or(String::new(), |album| album.name.clone());
                self.begin(if act == Act::DropAlbum { Ask::DropAlbum(id) } else { Ask::RenameAlbum(id) }, &name);
            }
            Act::Tile(id) if self.chosen.is_empty() && !more && self.place != Place::Deleted => self.open(id),
            Act::Tile(id) | Act::Pick(id) if id >= FAR => {
                self.cursor = Some(id);
                self.notice = "Bilder von Immich lassen sich hier nur ansehen.".into();
            }
            Act::Tile(id) | Act::Pick(id) => {
                self.cursor = Some(id);
                if !self.chosen.remove(&id) {
                    self.chosen.insert(id);
                }
            }
            Act::Unpick => self.chosen.clear(),
            Act::Like if in_library && self.place != Place::Deleted => {
                let ids = self.meant();
                // Sind schon alle Favoriten, ist danach keins mehr eins.
                let on = !ids.iter().all(|&id| self.library.get(id).is_some_and(|photo| photo.favorite));
                for id in ids {
                    if let Some(photo) = self.library.get_mut(id) {
                        photo.favorite = on;
                    }
                }
                self.jobs.push(Job::Save);
                // Im geöffneten Foto bleibt die Reihenfolge, bis man zurückgeht.
                if self.viewer.is_none() {
                    self.refresh();
                }
            }
            Act::ToAlbum if in_library && self.place != Place::Deleted && !self.meant().is_empty() => self.begin(Ask::ToAlbum(self.meant()), ""),
            Act::FromAlbum => {
                let (ids, Place::Album(id)) = (self.meant(), self.place) else { return };
                if let Some(album) = self.library.album(id) {
                    album.photos.retain(|photo| !ids.contains(photo));
                }
                self.jobs.push(Job::Save);
                self.refresh();
            }
            Act::Delete if in_library && !self.meant().is_empty() => {
                let ids = self.meant();
                self.begin(if self.place == Place::Deleted { Ask::Destroy(ids) } else { Ask::Delete(ids) }, "");
            }
            Act::Restore => self.jobs.push(Job::Restore(self.meant())),
            Act::Back => {
                self.viewer = None;
                self.loose.clear();
                self.refresh();
                if let Some(id) = self.cursor {
                    let keys = self.keys;
                    self.move_to(Some(id));
                    self.keys = keys;
                }
            }
            Act::Previous => self.step(-1),
            Act::Next => self.step(1),
            Act::Zoom => {
                let (zoom, stage) = (self.viewer.as_ref().map_or(100, |viewer| viewer.zoom), self.stage());
                self.zoom(if zoom >= 800 { 100 } else { zoom * 2 }, ((stage.left + stage.right) / 2, (stage.top + stage.bottom) / 2));
            }
            Act::Edit if in_library => {
                let Some(viewer) = self.viewer.as_mut().filter(|viewer| viewer.raw.is_some()) else { return };
                let recipe = self.library.get(viewer.id).map_or(Recipe::default(), |photo| photo.recipe);
                (viewer.draft, viewer.original, viewer.zoom, viewer.pan) = (Some(recipe), false, 100, (0, 0));
                self.develop();
            }
            Act::Original => {
                if let Some(viewer) = &mut self.viewer {
                    (viewer.original, viewer.zoom, viewer.pan) = (!viewer.original, 100, (0, 0));
                }
                self.develop();
            }
            Act::SaveCopy => {
                if let Some(viewer) = &self.viewer {
                    self.jobs.push(Job::SaveCopy(viewer.id));
                }
            }
            Act::Turn if in_library => {
                if self.viewer.as_ref().is_some_and(|viewer| viewer.draft.is_some()) {
                    return self.redraft(Recipe::turn);
                }
                let Some(viewer) = &mut self.viewer else { return };
                (viewer.original, viewer.zoom, viewer.pan) = (false, 100, (0, 0));
                let id = viewer.id;
                if let Some(photo) = self.library.get_mut(id) {
                    photo.recipe.turn();
                }
                self.jobs.push(Job::Save);
                self.develop();
            }
            Act::Reset => self.redraft(|draft| *draft = Recipe::default()),
            Act::Cancel | Act::Done => {
                let Some(viewer) = &mut self.viewer else { return };
                let (id, draft) = (viewer.id, viewer.draft.take());
                if let (Act::Done, Some(draft), Some(photo)) = (act, draft, self.library.get_mut(id)) {
                    photo.recipe = draft;
                    self.jobs.push(Job::Save);
                }
                self.develop();
            }
            Act::Album(id) => {
                if let Some(Ask::ToAlbum(ids)) = self.ask.take() {
                    self.put_into(id, ids);
                }
            }
            Act::No => {
                (self.ask, self.focus, self.wrong, self.connecting) = (None, None, None, false);
                self.secret.wipe();
            }
            Act::Yes => self.agree(),
            _ => {}
        }
    }
    fn put_into(&mut self, id: u32, ids: Vec<u32>) {
        let Some(album) = self.library.album(id) else { return };
        let before = album.photos.len();
        album.photos.extend(ids);
        let new = album.photos.len() - before;
        self.notice = format!("{} zu „{}“ hinzugefügt", amount(new), album.name);
        self.chosen.clear();
        self.focus = None;
        self.jobs.push(Job::Save);
        self.refresh();
    }
    /// Die Person oder das Album von Immich, das gerade zu sehen ist
    pub fn shown_group(&self) -> Option<&Group> {
        if let Place::Group(id) = self.place { self.remote.group(id) } else { None }
    }
    fn login(&mut self, address: &str) {
        self.begin(Ask::Immich, "");
        (self.address, self.secret, self.wrong) = (Field::wide(address, 300, false), Field::wide("", 256, true), None);
        self.focus = Some(if address.is_empty() { Act::Address } else { Act::Secret });
    }
    /// Was im Dialog steht. `plain` = auch unverschlüsselt
    pub fn entered(&self, plain: bool) -> Result<(Address, Secret), Fail> {
        let address = Address::read(&self.address.value()).ok_or(Fail::Address)?;
        let mut value = self.secret.value().into_bytes();
        let secret = core::str::from_utf8(&value).ok().and_then(Secret::new).ok_or(Fail::Key);
        immich::wipe(&mut value);
        Ok((if plain && address.secure { address.plain() } else { address }, secret?))
    }
    fn connect(&mut self) {
        let warned = self.wrong == Some(Fail::Plain);
        self.wrong = match self.entered(false) {
            _ if self.connecting => return,
            Err(Fail::Key) if self.secret.is_empty() => None,
            Err(fail) => Some(fail),
            // Ohne Verschlüsselung erst, wenn der Hinweis zu lesen war
            Ok((address, _)) if !address.secure && !warned => Some(Fail::Plain),
            Ok(_) => {
                self.connecting = true;
                return self.jobs.push(Job::Connect(warned));
            }
        };
        if self.wrong != Some(Fail::Plain) {
            self.focus = Some(if self.wrong == Some(Fail::Address) { Act::Address } else { Act::Secret });
        }
    }
    /// Die Anmeldung ist geglückt.
    pub fn connected(&mut self, address: &Address, can_look: bool) {
        self.act(Act::No, false);
        (self.server, self.can_look, self.link) = (address.server(), can_look, Link::Busy);
        self.address = Field::wide(&format!("{address}"), 300, false);
        // Der Schlüssel kann zu jemand anderem gehören. Darum kommt die ganze Zeitleiste neu.
        self.remote.swept = 0;
        self.notice = "Mit Immich verbunden".into();
        self.jobs.push(Job::Sync);
    }
    pub fn refused(&mut self, fail: Fail) {
        if core::mem::take(&mut self.connecting) {
            self.focus = Some(match fail { Fail::Plain => Act::No, Fail::Key | Fail::Rights(_) => Act::Secret, _ => Act::Address });
            self.wrong = Some(fail);
        }
    }
    /// Hier ist danach nichts mehr von Immich, dort ändert sich nichts.
    pub fn disconnect(&mut self) {
        (self.remote, self.link, self.can_look) = (self.remote.emptied(), Link::None, false);
        self.server.clear();
        self.found.clear();
        self.faces.clear();
        self.thumbs.retain(|&id, _| id < FAR);
        if matches!(self.place, Place::Immich | Place::People | Place::Group(_)) {
            self.place = Place::All;
        }
        self.remote_changed();
    }
    /// Das Verzeichnis von Immich oder die Prüfsummen haben sich geändert.
    pub fn remote_changed(&mut self) {
        self.remote.pair(&self.library);
        if matches!(self.place, Place::Group(id) if self.remote.group(id).is_none()) {
            self.place = Place::Immich;
        }
        if self.viewer.as_ref().is_some_and(|viewer| self.photo(viewer.id).is_none()) {
            self.viewer = None;
        }
        self.refresh();
    }
    fn agree(&mut self) {
        if self.ask == Some(Ask::Immich) {
            return self.connect();
        }
        let name = String::from(self.name.text().trim());
        // Ohne Namen gibt es kein Album, der Dialog bleibt offen.
        if self.has_name() && name.is_empty() {
            return;
        }
        let Some(ask) = self.ask.take() else { return };
        self.focus = None;
        match ask {
            Ask::Delete(ids) => self.jobs.push(Job::Throw(ids)),
            Ask::Destroy(ids) => self.jobs.push(Job::Destroy(ids)),
            Ask::ToAlbum(_) | Ask::NewAlbum => {
                let known = self.library.albums.iter().find(|album| album.name.to_lowercase() == name.to_lowercase()).map(|album| album.id);
                let id = known.unwrap_or_else(|| {
                    let id = self.library.number();
                    self.library.albums.push(Album { id, name, photos: BTreeSet::new() });
                    self.library.albums.sort_by_key(|album| album.name.to_lowercase());
                    id
                });
                if let Ask::ToAlbum(ids) = ask {
                    return self.put_into(id, ids);
                }
                self.jobs.push(Job::Save);
                self.act(Act::Place(Place::Album(id)), false);
            }
            Ask::RenameAlbum(id) => {
                if let Some(album) = self.library.album(id) {
                    album.name = name;
                }
                self.library.albums.sort_by_key(|album| album.name.to_lowercase());
                self.jobs.push(Job::Save);
            }
            Ask::DropAlbum(id) => {
                self.library.albums.retain(|album| album.id != id);
                self.jobs.push(Job::Save);
                self.act(Act::Place(Place::All), false);
            }
            Ask::DropFolder(at) if at > 0 && at < self.library.folders.len() => {
                self.library.folders.remove(at);
                self.library.settle();
                self.away.clear();
                self.jobs.extend([Job::Save, Job::Scan]);
                self.act(Act::Place(Place::All), false);
            }
            Ask::DropImmich => {
                self.disconnect();
                self.jobs.push(Job::Disconnect);
            }
            Ask::DropFolder(_) | Ask::Source | Ask::Immich => {}
        }
    }
    /// Diese Fotos sind gelöscht oder wieder da. Ist eins davon geöffnet, kommt das nächste.
    pub fn moved(&mut self) {
        let old = self.viewer.as_ref().and_then(|viewer| self.list.iter().position(|&id| id == viewer.id));
        self.chosen.clear();
        self.refresh();
        let Some(viewer) = self.viewer.as_ref().filter(|viewer| viewer.id < FAR) else { return };
        // Ein Favorit, der keiner mehr ist, bleibt offen, bis man weitergeht.
        if self.photo(viewer.id).is_some_and(|photo| photo.place == Where::Here) {
            return;
        }
        match old.and_then(|at| self.list.get(at).or(self.list.last())).copied() {
            Some(id) => self.open(id),
            None => self.viewer = None,
        }
    }
    /// Zeigt eine Datei, die von außen kam. Gehört sie zur Mediathek, öffnet sie sich dort, sonst zusammen mit den anderen im selben Ordner.
    pub fn show_file(&mut self, path: &[u16], around: Vec<Seen>) {
        // Schließt auch „Immich verbinden“ und überschreibt den Schlüssel im Feld.
        self.act(Act::No, false);
        let known = self.library.photos.iter().find(|photo| self.is_here(photo) && ordner::names::same(&photo.path, path)).map(|photo| photo.id);
        if let Some(id) = known {
            self.act(Act::Place(Place::All), false);
            return self.open(id);
        }
        let mut around = around;
        around.retain(|seen| head::kind(&seen.path) == Some(head::Kind::Shown));
        around.sort_by(|a, b| ordner::names::order(&a.path, &b.path));
        let Some(at) = around.iter().position(|seen| ordner::names::same(&seen.path, path)) else {
            self.notice = format!("„{}“ kann Fotos nicht öffnen", ordner::names::text(ordner::names::name(path)));
            return;
        };
        self.loose = (LOOSE..).zip(around).map(|(id, seen)| Photo { id, path: seen.path, size: seen.size, changed: seen.changed, taken: seen.local, away: seen.away, ..Photo::default() }).collect();
        self.open(LOOSE + at as u32);
    }
    /// Reihen mit Fotos, die zwischen diesen Höhen der Zeitleiste liegen, wenigstens zum Teil
    fn between(&self, top: i32, bottom: i32) -> impl DoubleEndedIterator<Item = (&Row, &[line::Tile])> {
        self.rows.iter().filter(move |row| row.top + row.height > top && row.top < bottom)
            .filter_map(|row| if let Content::Tiles(tiles) = &row.content { Some((row, &tiles[..])) } else { None })
    }
    /// Vorschaubilder, die fehlen oder nicht mehr passen, das dringendste zuerst: was zu sehen ist, von oben nach unten, dann je eine Seite
    /// darunter und darüber. So ist beim Rollen meist schon alles da.
    pub fn wanted(&self) -> Vec<Wish> {
        let (from, room) = (self.scroll, self.frame().grid.height());
        if self.viewer.is_some() {
            return Vec::new();
        }
        let to = from + room;
        let seen = self.between(from, to).map(|row| (row, true));
        // Was am Rand halb zu sehen ist, kam schon dran.
        let below = self.between(to, to + room).filter(|(row, _)| row.top >= to);
        let above = self.between(from - room, from).filter(|(row, _)| row.top + row.height <= from).rev();
        let tiles = seen.chain(below.chain(above).map(|row| (row, false))).flat_map(|((row, tiles), seen)| tiles.iter().map(move |tile| (tile.id, tile.width, row.height, seen)));
        // Ein Bild kann das neueste in mehreren Alben sein.
        let mut known = BTreeSet::new();
        let covers = [(from, to, true), (to, to + room, false), (from - room, from, false)].into_iter().flat_map(|(top, bottom, seen)| albums::covers(self, top, bottom).map(move |(id, side)| (id, side, side, seen)));
        tiles.chain(covers.filter(|cover| known.insert(cover.0))).filter_map(|(id, width, height, seen)| {
            let (width, height) = (self.scale.to(width), self.scale.to(height));
            let photo = self.photo(id).filter(|photo| !photo.broken)?;
            let old = self.thumbs.get(&id);
            let good = old.is_some_and(|thumb| (thumb.picture.width, thumb.picture.height) == (width, height) && thumb.changed == photo.changed && thumb.recipe == photo.recipe);
            (!good).then_some(Wish { id, width, height, grey: seen && old.is_none() })
        }).collect()
    }
    /// Ist dieses Foto gerade zu sehen, in der Zeitleiste oder als Titelbild?
    pub fn is_seen(&self, id: u32) -> bool {
        let (from, to) = (self.scroll, self.scroll + self.frame().grid.height());
        self.viewer.is_none() && (self.between(from, to).any(|(_, tiles)| tiles.iter().any(|tile| tile.id == id)) || albums::covers(self, from, to).any(|cover| cover.0 == id))
    }
    /// Wirft Vorschaubilder weg, die gerade nicht zu sehen sind, sobald es viele werden.
    pub fn tidy(&mut self) {
        if self.thumbs.len() <= 400 {
            return;
        }
        let room = self.frame().grid.height();
        let (from, to) = (self.scroll - 2 * room, self.scroll + 3 * room);
        let near: BTreeSet<u32> = self.between(from, to).flat_map(|(_, tiles)| tiles).map(|tile| tile.id).chain(albums::covers(self, from, to).map(|cover| cover.0)).collect();
        self.thumbs.retain(|id, _| near.contains(id));
    }
    /// Der Pfad für die fertige Fassung einer Bearbeitung: `Leuchtturm - bearbeitet.jpg`
    pub fn copy_name(&self, id: u32, taken: impl FnMut(&[u16]) -> bool) -> Option<Path> {
        use ordner::names::*;
        let photo = self.photo(id)?;
        let own = name(&photo.path);
        let new = [&own[..ending(own, false)], &units(" - bearbeitet.jpg")].concat();
        let folder = parent(&photo.path)?;
        let mut taken = taken;
        let mut full = |name: &[u16]| taken(&join(&folder, name));
        let new = if full(&new) { free(&new, false, false, full)? } else { new };
        Some(join(&folder, &new))
    }
}
/// Nur mit Fotos auf diesem PC lässt sich etwas machen.
fn is_own(id: u32) -> bool {
    !(FAR..LOOSE).contains(&id)
}
/// `1 Foto`, `1.234 Fotos`
pub fn amount(count: usize) -> String {
    if count == 1 { "1 Foto".into() } else { format!("{} Fotos", ordner::names::number(count as u64)) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use grafik::{Surface, TextCache};
    use ordner::names::units;

    struct Window(State, Surface, TextCache);
    impl Window {
        /// 40 Fotos, jeden Tag eins, das älteste mit der kleinsten Nummer
        fn new() -> Self {
            let now = time::moment([2026, 12, 26, 12, 0, 0]).unwrap();
            let mut library = Library::default();
            library.add_folder(units(r"C:\Bilder"));
            let seen = (0..40u64).map(|i| Seen { path: units(&format!(r"C:\Bilder\Bild {i:02}.jpg")), size: 100 + i, changed: i, local: now - (39 - i as i64) * time::DAY, away: false }).collect();
            library.merge(&units(r"C:\Bilder"), seen, true);
            let mut window = Window(State::new(library, now), Surface::new(1000, 700, 0).unwrap(), TextCache::new());
            window.0.resize(1000, 700, Scale::ONE);
            window.draw();
            window
        }
        fn draw(&mut self) {
            view::draw(&mut self.0, &mut self.1, &mut self.2);
        }
        fn click(&mut self, act: Act) {
            self.draw();
            let area = self.0.area(act).unwrap_or_else(|| panic!("{act:?} ist nicht zu sehen"));
            let (x, y) = ((area.left + area.right) / 2, (area.top + area.bottom) / 2);
            self.0.hover(x, y);
            self.0.press(x, y);
            self.0.release(x, y, false);
            self.draw();
        }
        fn jobs(&mut self) -> Vec<Job> {
            core::mem::take(&mut self.0.jobs)
        }
        fn load(&mut self, id: u32) {
            self.0.loaded(id, Some(Picture { width: 400, height: 200, pixels: vec![0x808080; 80_000] }), (4000, 2000), false);
            self.jobs();
        }
    }
    #[test]
    fn choosing_and_deleting() {
        let mut window = Window::new();
        let ids = window.0.list.clone();
        assert!(ids[0] > ids[1] && window.0.count(Place::All) == 40);
        window.0.act(Act::Pick(ids[0]), false);
        window.click(Act::Tile(ids[1]));
        assert!(window.0.viewer.is_none() && window.0.chosen.len() == 2);
        window.click(Act::Delete);
        // Der Dialog fragt erst, und Eingabe heißt dort nicht „Löschen“.
        assert!(window.jobs().is_empty() && window.0.ask.is_some());
        window.0.keys = true;
        window.0.key(13, false, false);
        assert!(window.jobs().is_empty() && window.0.ask.is_none());
        window.click(Act::Delete);
        window.click(Act::Yes);
        assert_eq!(window.jobs(), [Job::Throw(vec![ids[0], ids[1]])]);
        window.0.library.throw(ids[0], units("x"), window.0.now);
        window.0.moved();
        assert!(window.0.count(Place::Deleted) == 1 && window.0.list[0] == ids[1]);
        window.click(Act::Place(Place::Deleted));
        // Aus dem Papierkorb öffnet sich nichts, ein Klick wählt aus.
        window.click(Act::Tile(ids[0]));
        window.click(Act::Restore);
        assert_eq!(window.jobs(), [Job::Restore(vec![ids[0]])]);
    }
    #[test]
    fn dialog_hides_everything_behind() {
        let mut window = Window::new();
        window.click(Act::NewAlbum);
        for (x, y) in [(5, 5), (400, 30), (700, 400), (995, 300)] {
            assert!(matches!(window.0.at(x, y), Some(Act::Card | Act::Name | Act::No | Act::Yes)));
        }
        // Ohne Namen entsteht nichts.
        window.click(Act::Yes);
        assert!(window.0.library.albums.is_empty() && window.0.ask.is_some());
        " Garten ".chars().for_each(|c| window.0.letter(c));
        window.0.key(13, false, false);
        assert!(window.0.library.albums[0].name == "Garten" && window.0.place == Place::Album(window.0.library.albums[0].id));
        window.click(Act::Place(Place::All));
        let id = window.0.list[3];
        window.0.act(Act::Pick(id), false);
        window.click(Act::ToAlbum);
        "garten".chars().for_each(|c| window.0.letter(c));
        window.click(Act::Yes);
        // Denselben Namen gibt es schon, also kommt es dort hinein.
        assert!(window.0.library.albums.len() == 1 && window.0.library.albums[0].photos == [id].into());
        "garten".chars().for_each(|c| {
            window.0.typing = true;
            window.0.letter(c);
        });
        assert_eq!(window.0.list, [id]);
    }
    /// Vier Bilder bei Immich: Das erste ist dasselbe wie das älteste hier, das letzte ist ein Video.
    fn with_immich() -> Window {
        use crate::{immich::{Entry, Listed}, remote::{Kind, News}};
        let mut window = Window::new();
        let now = window.0.now;
        let all: Vec<_> = (0..4u8).map(|i| Entry { key: [i; 16], sum: [i; 20], name: format!("IMG {i}.heic"), taken: now - i64::from(i) * time::DAY, updated: 1, size: 100, width: 40, height: 30,
            video: (i == 3).then_some(42_000), favorite: i == 1, spot: "Husum".into(), look: 1, people: vec![] }).collect();
        window.0.connected(&Address::read("immich.example.com").unwrap(), true);
        let album = Listed { key: [9; 16], name: "Nordsee".into(), stamp: (1, 2) };
        let first = window.0.library.photos[0].clone();
        window.0.remote.sums.insert(first.id, (first.changed, [0; 20]));
        for news in [News::Groups(Kind::Album, vec![album]), News::Pictures(all, true), News::Members([9; 16], (1, 2), vec![[0; 16], [2; 16]])] {
            window.0.remote.apply(news);
        }
        window.0.remote_changed();
        window.jobs();
        window
    }
    /// Mit dem Album „Nordsee“ von Immich und so vielen von hier, jedes mit zwei Fotos
    fn with_albums(count: usize) -> Window {
        let mut window = with_immich();
        let ids: Vec<u32> = window.0.library.photos.iter().map(|photo| photo.id).collect();
        for i in 0..count {
            let id = window.0.library.number();
            window.0.library.albums.push(Album { id, name: format!("Album {i:03}"), photos: [ids[i % 40], ids[(i + 1) % 40]].into() });
        }
        window.0.refresh();
        window
    }
    /// Legt die gewünschten Vorschaubilder hin, wie es das Fenster tut.
    fn fill(window: &mut Window) -> Vec<Wish> {
        let wanted = window.0.wanted();
        for wish in &wanted {
            let photo = window.0.photo(wish.id).unwrap();
            let thumb = Thumb { picture: Picture { width: wish.width, height: wish.height, pixels: vec![0x808080; (wish.width * wish.height) as usize] }, changed: photo.changed, recipe: photo.recipe };
            window.0.thumbs.insert(wish.id, thumb);
        }
        wanted
    }
    #[test]
    fn all_albums() {
        let mut window = with_albums(500);
        window.click(Act::Place(Place::Albums));
        assert!(window.0.shelf.len() == 501 && window.0.count(Place::Albums) == 501 && window.0.list.is_empty());
        // Titelbild ist das neueste, das von Immich stammt aus seinem eigenen Album.
        let photos = &window.0.library.photos;
        assert_eq!((window.0.shelf[0].cover, window.0.shelf[0].count), (Some(photos[1].id), 2));
        assert!(window.0.shelf[500].name == "Nordsee" && window.0.shelf[500].cover.is_some_and(|id| id >= FAR));
        // Erst was zu sehen ist, jedes Bild nur einmal, und was da ist, wird nicht noch einmal verlangt.
        let wanted = fill(&mut window);
        let seen = wanted.iter().take_while(|wish| window.0.is_seen(wish.id)).count();
        assert!(seen >= 8 && wanted[seen..].iter().all(|wish| !window.0.is_seen(wish.id)));
        assert_eq!(wanted.iter().map(|wish| wish.id).collect::<BTreeSet<_>>().len(), wanted.len());
        window.0.tidy();
        assert!(window.0.wanted().is_empty());
        window.draw();
        // Ganz unten liegt das von Immich, weiter geht es nicht.
        window.0.wheel(-1_000_000, 600, 400);
        assert_eq!(window.0.scroll, window.0.length() - window.0.frame().grid.height());
        let far = window.0.shelf[500].place;
        window.click(Act::Shelf(far));
        assert!(window.0.place == far && window.0.list.len() == 2 && window.0.shelf.is_empty());
        // Das offene Album steht auch dann in der Seitenleiste, wenn es dort sonst keinen Platz hätte.
        window.click(Act::Place(Place::Albums));
        window.0.wheel(-20_000, 600, 400);
        window.draw();
        let Some(Act::Shelf(place)) = window.0.hits.iter().map(|hit| hit.act).find(|act| matches!(act, Act::Shelf(_))) else { panic!() };
        window.click(Act::Shelf(place));
        assert!(window.0.place == place && window.0.area(Act::Place(place)).is_some() && window.0.list.len() == 2);
    }
    #[test]
    fn albums_by_keyboard() {
        let mut window = with_albums(30);
        window.click(Act::Place(Place::Albums));
        let columns = albums::columns(&window.0);
        let at = |window: &Window| window.0.shelf.iter().position(|one| window.0.focus == Some(Act::Shelf(one.place)));
        for (key, to) in [(40, 0), (39, 1), (40, 1 + columns), (38, 1), (38, 1), (37, 0), (37, 0), (35, 30), (39, 30), (40, 30), (36, 0)] {
            assert!(window.0.key(key, false, false));
            assert_eq!(at(&window), Some(to), "Taste {key}");
            window.draw();
            let (area, grid) = (window.0.area(Act::Shelf(window.0.shelf[to].place)).unwrap(), window.0.frame().grid);
            assert!(area.top >= grid.top && area.bottom <= grid.bottom && area.height() == albums::cell(&window.0, to).height());
        }
        // Mit Tab kommt man aus der Seitenleiste zu den Alben und wieder zurück, obwohl manche an beiden Orten stehen.
        window.0.focus = None;
        let mut passed = Vec::new();
        for _ in 0..window.0.hits.iter().filter(|hit| hit.stop).count() {
            window.0.key(9, false, false);
            passed.push(window.0.focus.unwrap());
            window.draw();
        }
        assert!(passed.contains(&Act::Shelf(window.0.shelf[0].place)) && passed.contains(&Act::Place(window.0.shelf[0].place)));
        window.0.typing = false;
        window.0.key(36, false, false);
        window.0.key(13, false, false);
        assert_eq!(window.0.place, Place::Album(window.0.library.albums[0].id));
    }
    #[test]
    fn searching_albums() {
        let mut window = with_albums(30);
        window.0.can_look = true;
        window.click(Act::Place(Place::Albums));
        window.click(Act::Search);
        window.0.letters("NORD".chars());
        assert!(window.0.shelf.len() == 1 && window.0.shelf[0].name == "Nordsee");
        // Namen von Alben kennt die App selbst, dafür geht nichts an den Server.
        assert!(window.jobs().is_empty());
        window.draw();
        window.0.key(40, false, false);
        window.0.key(13, false, false);
        assert!(matches!(window.0.place, Place::Group(_)) && window.0.search.is_empty());
        window.click(Act::Place(Place::Albums));
        window.click(Act::Search);
        window.0.letters("gibt es nicht".chars());
        window.draw();
        assert!(window.0.shelf.is_empty() && window.0.length() == 0);
    }
    #[test]
    fn choosing_one_of_many_albums() {
        let mut window = with_albums(500);
        let (photo, last) = (window.0.library.photos[20].id, window.0.library.albums[499].id);
        let begin = |window: &mut Window| {
            window.0.act(Act::Pick(photo), false);
            window.click(Act::ToAlbum);
            assert!(window.0.area(Act::Album(last)).is_none());
        };
        let has = |window: &Window, at: usize| window.0.library.albums[at].photos.contains(&photo);
        // Mit dem Rad. Die Zeitleiste dahinter bleibt stehen.
        begin(&mut window);
        window.0.wheel(-1_000_000, 500, 300);
        assert_eq!(window.0.scroll, 0);
        window.click(Act::Album(last));
        assert!(has(&window, 499) && window.0.ask.is_none());
        // Mit den Pfeilen, und jedes Mal fängt die Liste oben an.
        begin(&mut window);
        for key in [40, 40, 34, 38] {
            window.0.key(key, false, false);
            window.draw();
            assert!(window.0.area(window.0.focus.unwrap()).is_some());
        }
        assert_eq!(window.0.focus, Some(Act::Album(window.0.library.albums[8].id)));
        window.0.key(13, false, false);
        assert!(has(&window, 8) && window.0.ask.is_none());
        // Wer danach tippt, meint den Namen.
        begin(&mut window);
        window.0.key(40, false, false);
        window.0.letters("Neu".chars());
        window.0.key(13, false, false);
        assert!(window.0.library.albums.iter().any(|album| album.name == "Neu" && album.photos.contains(&photo)) && !has(&window, 0));
        // Am Balken gezogen
        begin(&mut window);
        let bar = window.0.area(Act::Thumb).unwrap();
        window.0.press(bar.right - 3, bar.top + 2);
        window.0.hover(bar.right - 3, 690);
        window.0.release(bar.right - 3, 690, false);
        window.draw();
        assert!(window.0.ask.is_some() && window.0.area(Act::Album(window.0.library.albums.last().unwrap().id)).is_some());
    }
    #[test]
    fn connecting() {
        let mut window = Window::new();
        window.click(Act::Source);
        window.click(Act::AddImmich);
        let write = |window: &mut Window, text: &str| text.chars().for_each(|c| window.0.letter(c));
        write(&mut window, "kein server");
        window.click(Act::Secret);
        write(&mut window, "nurzumtesten");
        window.click(Act::Yes);
        assert!(window.0.wrong == Some(Fail::Address) && window.0.focus == Some(Act::Address) && window.jobs().is_empty());
        window.0.address = Field::wide("http://immich.example.com", 300, false);
        window.click(Act::Yes);
        // Ohne Verschlüsselung geht nichts hinaus, bevor der Hinweis zu lesen war.
        assert!(window.0.wrong == Some(Fail::Plain) && window.jobs().is_empty());
        // Eine andere Adresse braucht einen neuen Hinweis.
        window.0.focus = Some(Act::Address);
        write(&mut window, "/fotos");
        window.click(Act::Yes);
        assert!(window.0.wrong == Some(Fail::Plain) && window.jobs().is_empty());
        window.click(Act::Yes);
        assert_eq!(window.jobs(), [Job::Connect(true)]);
        window.0.refused(Fail::Key);
        assert!(window.0.focus == Some(Act::Secret) && !window.0.secret.is_empty());
        window.click(Act::No);
        assert!(window.0.secret.is_empty() && !window.0.connecting && window.0.wrong.is_none());
        // Kommt die Absage erst nach dem Abbrechen, stört sie nicht mehr.
        window.0.refused(Fail::Away);
        assert!(window.0.wrong.is_none() && window.0.ask.is_none());
        // Auch eine Datei aus dem Explorer schließt das Fenster samt Schlüssel.
        window.0.login("");
        window.click(Act::Secret);
        write(&mut window, "nurzumtesten");
        window.0.show_file(&[], Vec::new());
        assert!(window.0.ask.is_none() && window.0.secret.is_empty());
    }
    #[test]
    fn immich_is_only_shown() {
        let mut window = with_immich();
        assert!(window.0.list.len() == 43 && window.0.count(Place::Immich) == 4);
        let far: Vec<u32> = window.0.list.iter().copied().filter(|&id| id >= FAR).collect();
        assert_eq!(far.len(), 3);
        assert!(window.0.far(window.0.library.photos[0].id).is_some());
        window.0.act(Act::Pick(far[0]), false);
        window.0.key(u32::from(b'A'), true, false);
        assert!(window.0.chosen.iter().all(|&id| id < FAR));
        window.0.act(Act::Unpick, false);
        window.0.open(far[0]);
        window.jobs();
        for act in [Act::Delete, Act::Like, Act::Edit, Act::ToAlbum] {
            window.draw();
            assert!(window.0.area(act).is_none(), "{act:?} ist zu sehen");
            window.0.act(act, false);
        }
        for key in [46, u32::from(b'F'), u32::from(b'E')] {
            window.0.key(key, false, false);
        }
        assert!(window.0.ask.is_none() && window.0.viewer.as_ref().unwrap().draft.is_none() && window.jobs().iter().all(|job| matches!(job, Job::Load(..))));
        window.0.act(Act::Back, false);
        // Im Album stehen sein eigenes Bild und die Datei hier, die dasselbe Bild ist.
        let album = window.0.remote.groups[0].id;
        window.click(Act::Place(Place::Group(album)));
        assert!(window.0.list.len() == 2 && window.0.list.iter().filter(|&&id| id < FAR).count() == 1);
    }
    #[test]
    fn immich_goes_away() {
        let mut window = with_immich();
        window.0.link = Link::Bad(Fail::Away);
        window.0.refresh();
        // Nichts gilt als gelöscht.
        assert_eq!(window.0.list.len(), 43);
        window.click(Act::Place(Place::Immich));
        assert!(window.0.list.len() == 4 && window.0.trouble() == Some(&Fail::Away));
        window.click(Act::Retry);
        assert_eq!(window.jobs(), [Job::Sync]);
        window.0.act(Act::DropImmich, false);
        window.click(Act::Yes);
        assert!(window.jobs().contains(&Job::Disconnect));
        assert!(window.0.place == Place::All && window.0.list.len() == 40 && window.0.remote.photos.is_empty() && window.0.server.is_empty());
    }
    #[test]
    fn searching_with_immich() {
        let mut window = with_immich();
        window.0.typing = true;
        "husum".chars().for_each(|c| window.0.letter(c));
        assert_eq!(window.0.list.len(), 4);
        assert_eq!(window.jobs().last(), Some(&Job::Look("husum".into())));
        window.0.act(Act::Clear, false);
        window.0.typing = true;
        "boot".chars().for_each(|c| window.0.letter(c));
        assert!(window.0.list.is_empty());
        // Die Antwort auf eine frühere Frage zählt nicht.
        window.0.looked("boo", &[[2; 16]]);
        assert!(window.0.list.is_empty());
        window.0.looked("boot", &[[2; 16], [77; 16]]);
        assert_eq!(window.0.list.len(), 1);
    }
    #[test]
    fn editing_is_only_a_draft() {
        let mut window = Window::new();
        let id = window.0.list[1];
        window.click(Act::Tile(id));
        assert_eq!(window.jobs(), [Job::Load(id, false)]);
        window.load(id);
        window.click(Act::Edit);
        let area = window.0.area(Act::Slider(0)).unwrap();
        window.0.press(area.right - 8, area.top + 10);
        window.0.hover(area.right + 500, area.top);
        window.0.release(area.right + 500, area.top, false);
        assert!(window.0.viewer.as_ref().unwrap().draft.unwrap().tone[0] == 100 && window.0.library.get(id).unwrap().recipe.is_plain());
        window.0.key(27, false, false);
        assert!(window.jobs().is_empty() && window.0.library.get(id).unwrap().recipe.is_plain());
        window.click(Act::Edit);
        window.click(Act::Turn);
        // Eine Ecke bis über die andere hinaus: Es bleibt etwas übrig.
        let corner = window.0.area(Act::Crop(0)).unwrap();
        window.0.press(corner.left + 14, corner.top + 14);
        window.0.hover(5000, 5000);
        window.0.release(5000, 5000, false);
        window.click(Act::Done);
        let recipe = window.0.library.get(id).unwrap().recipe;
        assert!(recipe.turns == 1 && recipe.checked().is_some() && recipe.crop[0] == FULL - LEAST && window.jobs() == [Job::Save]);
    }
    #[test]
    fn walking_and_zooming() {
        let mut window = Window::new();
        let ids = window.0.list.clone();
        window.0.open(ids[0]);
        window.load(ids[0]);
        assert!(!window.0.has_step(-1));
        window.0.key(39, false, false);
        window.0.key(37, false, false);
        window.0.key(37, false, false);
        assert!(window.0.viewer.as_ref().unwrap().id == ids[0]);
        window.load(ids[0]);
        // Die Stelle unter der Maus bleibt beim Vergrößern, wo sie ist.
        let before = window.0.picture_area().unwrap();
        let at = (before.left + before.width() / 4, before.top + before.height() / 2);
        (0..6).for_each(|_| window.0.wheel(120, at.0, at.1));
        let after = window.0.picture_area().unwrap();
        assert!(after.width() > 3 * before.width() && ((at.0 - after.left) * 100 / after.width() - 25).abs() <= 1, "{before:?} {after:?}");
        assert_eq!(window.jobs(), [Job::Load(ids[0], true)]);
        (0..99).for_each(|_| window.0.wheel(120, at.0, at.1));
        window.draw();
        (0..99).for_each(|_| window.0.wheel(-120, at.0, at.1));
        assert!(window.0.picture_area().unwrap() == before);
        // Beim Löschen kommt das nächste.
        window.0.library.throw(ids[0], units("x"), window.0.now);
        window.0.moved();
        assert!(window.0.viewer.as_ref().unwrap().id == ids[1]);
        window.0.key(27, false, false);
        assert!(window.0.viewer.is_none() && window.0.cursor == Some(ids[1]));
    }
    #[test]
    fn scrolling() {
        let mut window = Window::new();
        window.0.wheel(1000, 0, 0);
        assert!(window.0.scroll == 0);
        window.0.key(35, false, false);
        assert!(window.0.scroll == window.0.length() - window.0.frame().grid.height() && window.0.cursor == window.0.list.last().copied());
        window.0.key(36, false, false);
        assert!(window.0.scroll == 0);
        (0..5).for_each(|_| assert!(window.0.key(40, false, false)));
        (0..5).for_each(|_| assert!(window.0.key(38, false, false)));
        assert!(window.0.cursor == window.0.list.first().copied());
        // Kommt oben etwas dazu, bleibt das Bild stehen.
        window.0.wheel(-600, 0, 0);
        window.draw();
        let first = |state: &State| state.wanted()[0].id;
        let id = first(&window.0);
        let new = Seen { path: units(r"C:\Bilder\neu.jpg"), size: 1, changed: 99, local: window.0.now, away: false };
        window.0.library.merge(&units(r"C:\Bilder"), vec![new], false);
        window.0.refresh();
        assert!(first(&window.0) == id);
    }
    #[test]
    fn nearest_pictures_come_first() {
        let mut window = Window::new();
        window.0.act(Act::Span(Span::Days), false);
        window.0.wheel(-1500, 0, 0);
        let (from, room) = (window.0.scroll, window.0.frame().grid.height());
        assert!(from > room, "Darüber muss eine ganze Seite Platz haben.");
        let top = |state: &State, id| state.rows[state.row_of(id).unwrap()].top;
        let wanted = window.0.wanted();
        let seen: Vec<_> = wanted.iter().take_while(|wish| wish.grey).map(|wish| wish.id).collect();
        let rest: Vec<_> = wanted[seen.len()..].iter().map(|wish| top(&window.0, wish.id)).collect();
        assert!(!seen.is_empty() && seen.iter().all(|&id| window.0.is_seen(id)) && seen.windows(2).all(|two| top(&window.0, two[0]) <= top(&window.0, two[1])));
        // Danach erst abwärts, dann aufwärts, höchstens eine Seite weit und nichts doppelt
        let below = rest.iter().take_while(|&&top| top >= from + room).count();
        assert!(below > 0 && below < rest.len() && rest[..below].is_sorted() && rest[below..].iter().rev().is_sorted());
        assert!(rest[..below].iter().all(|&top| top < from + 2 * room) && rest[below..].iter().all(|&top| top < from && top > from - 2 * room));
        assert!(wanted.iter().map(|wish| wish.id).collect::<BTreeSet<_>>().len() == wanted.len());
        // Ein Bild in anderer Größe bleibt stehen, bis das passende da ist.
        let wish = wanted[0];
        let photo = window.0.photo(wish.id).unwrap().clone();
        let mut put = |width| {
            window.0.thumbs.insert(wish.id, Thumb { picture: Picture { width, height: wish.height, pixels: vec![0; (width * wish.height) as usize] }, changed: photo.changed, recipe: photo.recipe });
            window.0.wanted().first().copied()
        };
        assert_eq!(put(wish.width + 1), Some(Wish { grey: false, ..wish }));
        assert_ne!(put(wish.width).unwrap().id, wish.id);
    }
    /// Kommen Maße und Zeiten nach und nach, neueste zuerst, verrutscht nichts, was schon zu sehen ist.
    #[test]
    fn nothing_jumps_while_reading() {
        let mut window = Window::new();
        window.0.reading = true;
        window.0.refresh();
        assert!(window.0.list.is_empty());
        let ids: Vec<u32> = window.0.library.photos.iter().rev().map(|photo| photo.id).collect();
        let mut before: Vec<u32> = Vec::new();
        for part in ids.chunks(10) {
            for &id in part {
                let changed = window.0.photo(id).unwrap().changed;
                window.0.library.learn(id, changed, Some(head::Head { width: 3000 + 100 * id, height: 3000, taken: None }));
            }
            window.0.refresh();
            assert!(window.0.list.starts_with(&before) && window.0.list.len() == before.len() + part.len());
            before = window.0.list.clone();
        }
        // Was nur in der Cloud liegt, ist auch solange zu sehen: Darauf wartet niemand.
        let photo = window.0.library.get_mut(ids[5]).unwrap();
        (photo.known, photo.away) = (false, true);
        window.0.refresh();
        assert!(window.0.list.len() == 40);
        // Was sich nicht lesen ließ, kommt am Ende trotzdem.
        window.0.library.get_mut(ids[3]).unwrap().known = false;
        window.0.reading = false;
        window.0.refresh();
        assert!(window.0.list.len() == 40);
    }
    #[test]
    fn long_enough_to_fill() {
        for real in [(4000, 3000), (3000, 4000), (4001, 2999), (6000, 900), (1, 5000), (0, 0)] {
            for (width, height) in [(1, 1), (240, 160), (84, 84), (416, 160)] {
                let long = long_side(real, width, height);
                let (wide, high, most) = (u64::from(real.0), u64::from(real.1), u64::from(real.0.max(real.1)).max(1));
                assert!(real.0 == 0 || wide * u64::from(long) / most >= width as u64 && high * u64::from(long) / most >= height as u64, "{real:?} {width} x {height}: {long}");
            }
        }
    }
    #[test]
    fn files_from_outside() {
        let mut window = Window::new();
        window.0.show_file(&units(r"c:\bilder\bild 07.JPG"), vec![]);
        assert!(window.0.viewer.as_ref().unwrap().id < LOOSE);
        let seen = |name: &str| Seen { path: units(&format!(r"E:\{name}")), size: 1, changed: 1, local: 0, away: false };
        window.0.show_file(&units(r"E:\b.png"), vec![seen("c.jpg"), seen("b.png"), seen("a.jpg"), seen("d.heic")]);
        window.jobs();
        assert!(window.0.loose.len() == 3 && window.0.viewer.as_ref().unwrap().id == LOOSE + 1);
        window.draw();
        // Fremdes lässt sich nur ansehen.
        for act in [Act::Delete, Act::Like, Act::Turn, Act::Edit, Act::ToAlbum] {
            assert!(window.0.area(act).is_none());
            window.0.act(act, false);
        }
        assert!(window.jobs().is_empty() && window.0.ask.is_none());
        window.0.act(Act::Back, false);
        window.0.show_file(&units(r"E:\weg.jpg"), vec![]);
        assert!(window.0.viewer.is_none() && window.0.notice.contains("weg.jpg"));
    }
    #[test]
    fn tab_reaches_every_button() {
        let mut window = Window::new();
        let stops = window.0.hits.iter().filter(|hit| hit.stop).count();
        let mut seen = Vec::new();
        for _ in 0..stops {
            window.0.key(9, false, false);
            window.draw();
            seen.push(window.0.focus.unwrap());
        }
        assert!(seen.contains(&Act::Import) && seen.contains(&Act::Span(Span::Years)) && seen.contains(&Act::Source) && seen.contains(&Act::Search));
        // Winzig und leer darf es auch sein.
        for (width, height) in [(1, 1), (300, 90), (820, 400)] {
            window.0.resize(width, height, Scale::ONE);
            window.1 = Surface::new(width, height, 0).unwrap();
            window.draw();
            window.0.act(Act::NewAlbum, false);
            window.draw();
            window.0.act(Act::No, false);
        }
    }
    #[test]
    fn fine_screens() {
        let mut window = Window::new();
        for percent in [100, 125, 150, 200] {
            let scale = Scale::new(percent);
            window.0.resize(scale.to(1000), scale.to(700), scale);
            assert_eq!(window.0.size, (1000, 700));
            // Jedes Vorschaubild passt danach genau, sonst würde es immer wieder verlangt.
            let wanted = window.0.wanted();
            assert!(!wanted.is_empty());
            for Wish { id, width, height, .. } in wanted {
                let photo = window.0.photo(id).unwrap();
                let thumb = Thumb { picture: Picture { width, height, pixels: vec![0; (width * height) as usize] }, changed: photo.changed, recipe: photo.recipe };
                window.0.thumbs.insert(id, thumb);
            }
            assert!(window.0.wanted().is_empty());
        }
        let id = window.0.list[0];
        window.0.open(id);
        window.jobs();
        assert_eq!(window.0.stage_side(), 2 * 592);
        // Ein kleines Bild bleibt Punkt für Punkt, wie es ist.
        window.0.loaded(id, Some(Picture { width: 300, height: 200, pixels: vec![0; 60_000] }), (300, 200), false);
        let area = window.0.picture_area().unwrap();
        assert_eq!((area.width(), area.height()), (150, 100));
        // Auch bei gleicher Größe braucht ein anderer Bildschirm ein anderes Bild.
        window.jobs();
        window.0.resize(1000, 700, Scale::ONE);
        assert_eq!((window.0.size, window.jobs()), ((1000, 700), vec![Job::Load(id, false)]));
    }
    #[test]
    fn copies_get_a_free_name() {
        let window = Window::new();
        let id = window.0.list[0];
        let name = |taken: &[&str]| ordner::names::text(&window.0.copy_name(id, |path| taken.iter().any(|name| units(name) == path)).unwrap());
        assert_eq!(name(&[]), r"C:\Bilder\Bild 39 - bearbeitet.jpg");
        assert_eq!(name(&[r"C:\Bilder\Bild 39 - bearbeitet.jpg"]), r"C:\Bilder\Bild 39 - bearbeitet (2).jpg");
    }
}
