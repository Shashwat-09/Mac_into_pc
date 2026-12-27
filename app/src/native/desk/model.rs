//! What ui/desktop.js does, without a window: it takes the mouse, the keys and the news of the files, and says in `out` what is to be done.
//! Times are milliseconds, places css px of the screen. Whoever holds it calls `tick` when `due` has come.
use super::{places::*, words::{last, typed}};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use vt_files::{folder::Entry, FileKind};

pub const TRASH: &str = "mac_into_pc:trash";
const KEPT: &str = "This belongs to Windows and stays here.";
const BUSY: &str = "This item is still being changed. Try again in a moment.";
const FAILED: &str = "That did not work. Try again.";
/// The desktop of Windows' own icons: kind, path and name, as in `desktop::System`.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, Default)]
pub struct Sys { pub kind: String, pub path: String, pub name: String }
/// As `desktop_state` and the event `desktop-changed` give it.
#[derive(Debug, Clone, PartialEq, Deserialize, Default)]
#[serde(default)]
pub struct Given { pub folders: Vec<String>, pub system: Vec<Sys>, pub hidden: bool, pub spots: Vec<Saved>, pub sort: String, pub icon: i32, pub top: f64, pub bottom: f64, pub icons: bool }
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Saved { pub path: String, pub col: i32, pub row: i32 }

/// What the model wants from the world.
#[derive(Debug, Clone, PartialEq)]
pub enum Do {
    /// Answer: `listed`.
    Read { folders: Vec<String>, hidden: bool },
    /// Work with files. Answer: `did`.
    Work { id: u64, what: &'static str, paths: Vec<String>, to: Option<String>, name: Option<String> },
    Save { spots: Vec<Saved>, sort: String, icon: i32 },
    /// Where the icons show now, for the next start.
    Shows(String),
    /// Tell when the mouse is over another window with the button still down. Answer: `out`.
    LookOut(u64),
    /// Goes on as a drag of Windows. Answer: `came_back`.
    Drag { id: u64, paths: Vec<String> },
    AskBin,
    /// One after the other: each builds on what the last one left.
    Tag { paths: Vec<String>, name: String, on: bool },
    QuickLook(String), Folder(String), Network, Info(Vec<String>), WallpaperPage, Picture(String), EditWidgets,
    Menu { x: f64, y: f64, title: String, rows: Vec<Row> },
    /// The box with the size and the order.
    Options(bool),
    /// The wallpaper is looked at again.
    Shade,
    /// The own files stand here now, or cannot be read yet.
    Ready, Unread,
    /// The icons have new places. `glide`: they move there; those in `still` were let go and stand at once.
    Placed { glide: bool, still: Vec<String> },
    /// This icon has another path now, and all that belongs to it goes on with it.
    Renamed(String, String),
    /// The mouse is no longer held.
    Free,
}

// ---------- menus ----------
#[derive(Debug, Clone, PartialEq)]
pub enum Row { Line, Item { label: String, sign: &'static str, off: bool, on: Option<bool>, dot: Option<String>, id: u32 }, Dots(Vec<(String, bool, u32)>), Sub { label: String, sign: &'static str, rows: Vec<Row> } }
#[derive(Debug, Clone)]
enum Act { Open(Vec<Item>), Work(&'static str, Vec<String>), Gather(Vec<String>), Info(Vec<String>), Rename(String), Look(Item), Tag(Vec<String>, String, bool), Picture(String), NewFolder, Wallpaper, Widgets, Sort(&'static str), Tidy, Options }
struct Menu<'a> { acts: &'a mut Vec<Act> }
impl Menu<'_> {
    fn id(&mut self, a: Act) -> u32 { self.acts.push(a); self.acts.len() as u32 }
    fn row(&mut self, label: impl Into<String>, a: Act) -> Row { let id = self.id(a); Row::Item { label: label.into(), sign: "", off: false, on: None, dot: None, id } }
    fn sort(&mut self, now: &str) -> Vec<Row> {
        SORTS.iter().flat_map(|(by, label)| {
            let id = self.id(Act::Sort(by));
            let row = Row::Item { label: (*label).into(), sign: "", off: false, on: Some(*by == now), dot: None, id };
            if *by == "none" { vec![row, Row::Line] } else { vec![row] }
        }).collect()
    }
}

// ---------- what is held ----------
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Mods { pub ctrl: bool, pub shift: bool, pub alt: bool }
/// Files over the desktop at a point; `force`: "copy", "move" or "" when the drives decide.
#[derive(Debug, Clone, Copy, PartialEq)]
struct At<'a> { x: f64, y: f64, force: &'a str }
struct Press { p: Option<String>, x: f64, y: f64, base: Vec<String>, mods: Mods, single: bool, rename: bool }
pub struct Lasso { x: f64, y: f64, base: Vec<String>, mods: Mods, k: Option<Vec<String>>, pub area: Area }
/// `cells`: the icons that follow the mouse, by `dx`, `dy`.
pub struct Carry { id: u64, x: f64, y: f64, files: Vec<String>, pub cells: Vec<String>, pub dx: f64, pub dy: f64 }
#[derive(Clone, PartialEq)]
struct From { id: u64, x: f64, y: f64, path: String }
/// How icons of the desktop itself move, all as far as the one that was held. With `spot`: none of them shows, they wait in "N more".
#[derive(Debug, Clone)]
struct Going { list: Vec<String>, held: String, cols: i32, rows: i32, spot: Option<Spot> }
/// The field for a new name. `from` to `to`: what is chosen in it, in bytes; the caret is at `to`.
#[derive(Debug, Clone, Default)]
pub struct Edit { pub path: String, pub before: String, pub text: String, pub from: usize, pub to: usize, pub(super) was: Vec<Text>, pub(super) undone: Vec<Text>, pub(super) typing: bool }
/// A state of the field: the text and what is chosen in it.
pub(super) type Text = (String, usize, usize);

// ---------- work that goes on ----------
#[derive(Debug, Clone)]
enum Then { Nothing, Again, Gathered(Vec<String>), Dropped { made: String, mine: u64 } }
struct Job { what: &'static str, list: Vec<String>, held: bool, to: Option<String>, rename: bool, mine: u64, land: Option<u64>, then: Then }
struct Wish { paths: Vec<String>, rename: bool, chose: u64 }
/// Where new files go that were let go at a place. The answer may be minutes away: until then only files of these names go there, and not whatever
/// else turns up. Each stays until the folder was read after its command has ended.
struct Landing { id: u64, at: Spot, done: bool, made: Vec<String>, put: HashSet<String>, names: Vec<(String, String, String)>, all: bool }
struct Before { g: Grid, at: Vec<(String, Spot, Option<String>)> }
struct Reading { landed: Vec<u64>, waits: Vec<(Job, Option<Vec<String>>)> }

/// A name as it is laid out: `said` tells whether it is still the right one.
#[derive(Default, Clone, Debug)]
pub struct Named { pub(super) said: String, pub full: String, pub dots: Vec<String>, pub lines: Vec<String>, pub wide: Vec<f32>, pub cut: bool }

const HOLDS: [&str; 4] = ["trash", "rename", "drop", "open"];
/// Commands after which something on the disk is another one.
fn changes(what: &str) -> bool { !["open", "clip-copy", "clip-cut", "properties"].contains(&what) }
const MAKES: [&str; 6] = ["new-folder", "duplicate", "compress", "shortcut", "clip-paste", "undo"];

pub struct Model {
    pub st: Given, pub w: f64, pub h: f64,
    /// What the widgets cover, and whether there are any to edit.
    pub rects: Vec<Area>, pub widgets: bool,
    /// The old page is over ours.
    pub editing: bool,
    /// And it has the places now: nothing is saved here, or its newer ones would be lost.
    pub asleep: bool,
    pub spots: Spots, lists: HashMap<String, Vec<Entry>>, on_desk: HashMap<String, String>, pub items: Vec<Item>, pub g: Option<Grid>, pub place: Place, pub more: usize,
    /// `unlaid`: some may have to be laid out anew.
    pub names: HashMap<String, Named>, pub unlaid: bool,
    pub sel: Vec<String>, pub lead: Option<String>, anchor: Option<String>, chose: u64, wish: Option<Wish>,
    stood: Option<(Grid, Place)>, before: Option<Before>, said: Option<String>,
    reading: Option<Reading>, again: bool, first: bool, must: Vec<String>,
    busy: HashSet<String>, renaming: HashMap<String, String>, pub cut: HashSet<String>, landings: Vec<Landing>, twins: HashSet<(String, String)>, /** what Undo can take back, the newest last */ begun: Vec<u64>, jobs: HashMap<u64, Job>, turn: u64,
    tag_names: Vec<String>, tagged: HashMap<String, Vec<String>>,
    pub edit: Option<Edit>, pub over: Option<String>, dragged: Vec<String>, press: Option<Press>, pub lasso: Option<Lasso>, pub carry: Option<Carry>, from: Option<From>,
    /// The place where the held one will stand.
    pub land: Option<Area>,
    last: Option<(String, f64, bool)>, pub(super) held: u8, word: (String, f64),
    /// Chosen by the keys: the one in the lead has a ring.
    pub keys: bool,
    /// Another window has the keys.
    pub away: bool,
    awake: f64, acts: Vec<Act>,
    pub words: Option<String>,
    started: bool, tries: u32,
    // When what is to happen.
    slow: Option<(f64, String)>, saving: Option<f64>, words_end: f64, forget: Option<(f64, u64)>, retry: Option<f64>, before_end: Option<f64>,
    pub out: Vec<Do>,
}

fn real(e: &Item) -> bool { e.system.is_empty() || e.system == "home" }
fn paths(l: &[Item]) -> Vec<String> { l.iter().map(|e| e.path.clone()).collect() }
fn has(l: &[String], p: &str) -> bool { l.iter().any(|x| x == p) }
fn round(v: f64) -> i32 { (v + 0.5).floor() as i32 }
fn text_of(s: Spot) -> String { format!("{},{}", s.col, s.row) }
fn own(s: &Sys) -> Item {
    let system = match s.kind.as_str() { "computer" => "computer", "home" => "home", "network" => "network", _ => "trash" };
    let type_name = if system == "home" { "Folder".into() } else { s.name.clone() };
    Item { e: Entry { path: s.path.clone(), name: s.name.clone(), kind: FileKind::Folder, type_name, is_dir: true, size: None, modified: 0, created: 0, hidden: false, online_only: false, tags: vec![] }, system }
}

impl Landing {
    fn new(id: u64, list: &[String], at: Spot) -> Landing {
        let low = |p: &str| last(p).to_lowercase();
        let from: Vec<String> = if list.is_empty() { vec!["new folder".into()] } else { list.iter().map(|p| low(p)).collect() };
        let names = from.into_iter().map(|n| match n.rfind('.').filter(|d| *d > 0) { Some(d) => (n.clone(), n[..d].into(), n[d..].into()), None => (n.clone(), n, String::new()) }).collect();
        let all = list.iter().any(|p| p.to_lowercase().contains("\\$recycle.bin\\")); // the names in there are those of Windows
        Landing { id, at, done: false, made: vec![], put: HashSet::new(), names, all }
    }
    fn here(&self, p: &str, folders: &[String]) -> bool { folders.iter().any(|f| same(parent_of(p), f)) }
    fn named(&self, p: &str, folders: &[String]) -> bool { let n = last(p).to_lowercase(); self.here(p, folders) && self.names.iter().any(|w| w.0 == n) }
    fn takes(&self, p: &str, folders: &[String]) -> bool {
        let n = last(p).to_lowercase();
        self.made.iter().any(|m| same(m, p)) || self.here(p, folders) && (self.all || self.names.iter().any(|(whole, a, b)| n.starts_with(whole) || n.starts_with(a) && n.ends_with(b)))
    }
}
impl Before {
    /// As the page kept it in `desktop-shows`.
    fn read(text: &str) -> Option<Before> {
        #[derive(Deserialize)]
        struct Told { g: Grid, at: Vec<Vec<Value>> }
        let t: Told = serde_json::from_str(text).ok()?;
        let at = t.at.into_iter().filter_map(|a| {
            let s = spot(i32::try_from(a.get(1)?.get("col")?.as_i64()?).ok()?, i32::try_from(a.get(1)?.get("row")?.as_i64()?).ok()?);
            let own = a.get(2)?;
            Some((a[0].as_str()?.to_string(), s, own.as_str().map(String::from)))
        }).collect();
        Some(Before { g: t.g, at })
    }
}

impl Model {
    /// `before`: what `Do::Shows` said last, in the session before.
    pub fn new(st: Given, w: f64, h: f64, before: Option<&str>, now: f64) -> Model {
        let mut spots = Spots::default();
        for s in &st.spots { spots.read(&s.path, spot(s.col, s.row)); }
        Model {
            st, w, h, rects: vec![], widgets: false, editing: false, asleep: false, spots, lists: HashMap::new(), on_desk: HashMap::new(), items: vec![], g: None, place: Place::default(), more: 0, names: HashMap::new(), unlaid: true,
            sel: vec![], lead: None, anchor: None, chose: 0, wish: None, stood: None, before: before.and_then(Before::read), said: None, reading: None, again: false, first: true, must: vec![],
            busy: HashSet::new(), renaming: HashMap::new(), cut: HashSet::new(), landings: vec![], twins: HashSet::new(), jobs: HashMap::new(), begun: vec![], turn: 0,
            tag_names: ["Red", "Orange", "Yellow", "Green", "Blue", "Purple", "Gray"].map(String::from).into(), tagged: HashMap::new(),
            edit: None, over: None, dragged: vec![], press: None, lasso: None, carry: None, from: None, land: None, last: None, held: 0, word: (String::new(), 0.), keys: false, away: false, awake: f64::MIN, acts: vec![], words: None,
            started: false, tries: 0, slow: None, saving: None, words_end: 0., forget: None, retry: None, before_end: Some(now + 10000.), out: vec![],
        }
    }
    /// All begins anew with the places that the old page has saved. What is under way goes on: its numbers, the files it holds, where its files will lie,
    /// and a reading whose answer is still to come (then it is read once more).
    pub fn again(self, st: Given, before: Option<&str>, now: f64) -> Model {
        let new = Model::new(st, self.w, self.h, before, now);
        Model {
            widgets: self.widgets, away: self.away, turn: self.turn, chose: self.chose, jobs: self.jobs, begun: self.begun, busy: self.busy, landings: self.landings, reading: self.reading, twins: self.twins, cut: self.cut,
            tag_names: self.tag_names, tagged: self.tagged, words: self.words, words_end: self.words_end, ..new
        }
    }
    #[cfg(test)]
    pub fn running(&self) -> Vec<u64> { let mut l: Vec<u64> = self.jobs.keys().copied().collect(); l.sort_unstable(); l }
    /// The old page is on its way over ours: what was begun here ends as with a click elsewhere.
    pub fn page_comes(&mut self, now: f64) {
        self.lost();
        self.press = None;
        self.last = None;
        self.slow = None;
        self.word.0.clear();
        self.end_edit(true, now);
    }
    /// Reads the folders for the first time.
    pub fn start(&mut self) { self.reload(); }

    // ---------- what is there ----------
    fn home(&self) -> String { self.st.folders.first().cloned().unwrap_or_default() }
    pub fn entry(&self, p: &str) -> Option<&Item> { if self.place.has(p) { self.items.iter().find(|e| e.path == p) } else { None } }
    fn chosen(&self) -> Vec<Item> { in_order(&self.place).iter().filter(|p| has(&self.sel, p)).filter_map(|p| self.entry(p).cloned()).collect() }
    fn files(&self) -> Vec<Item> { self.chosen().into_iter().filter(|e| e.system.is_empty()).collect() }
    fn own_of(&self, p: &str) -> Option<String> { self.spots.get(p).map(text_of) }
    fn next(&mut self) -> u64 { self.turn += 1; self.turn }
    pub fn tags_of(&self, p: &str) -> &[String] { self.tagged.get(&key(p)).map_or(&[], Vec::as_slice) }

    // ---------- words ----------
    pub fn say(&mut self, text: &str, now: f64) { self.words = Some(text.into()); self.words_end = now + 6000.; }
    /// An empty error: the person said no in a question of Windows, and knows it.
    pub fn fail(&mut self, e: &str, now: f64) { if !e.is_empty() { self.say(e, now); } }

    // ---------- saving ----------
    fn save(&mut self, now: f64) { if !self.asleep { self.saving = Some(now + 250.); } }
    /// What waits is written now: the end of the program.
    pub fn flush(&mut self) {
        if self.saving.take().is_none() { return; }
        let spots = self.spots.to_save(&self.items).into_iter().map(|(path, s)| Saved { path, col: s.col, row: s.row }).collect();
        self.out.push(Do::Save { spots, sort: self.st.sort.clone(), icon: self.st.icon });
    }
    fn stand(&mut self, map: &Place) { for (p, s) in map.iter() { self.spots.put(p, s); } }

    // ---------- where all stand ----------
    pub fn draw(&mut self, glide: bool, now: f64) { self.draw_with(glide, vec![], now); }
    fn draw_with(&mut self, glide: bool, still: Vec<String>, now: f64) {
        let list: Vec<Item> = if self.st.icons { self.items.clone() } else { vec![] }; // Windows shows no icons: only the widgets
        if !self.place.is_empty() { if let Some(g) = &self.g { self.stood = Some((g.clone(), std::mem::take(&mut self.place))); } }
        let g = grid(Screen { w: self.w, h: self.h, top: self.st.top, bottom: self.st.bottom }, self.st.icon, &self.rects, list.len());
        // While the grid is the same only those move that were moved. At the start the last time counts, once the widgets and the bars are there too.
        let then = self.stood.as_ref().filter(|s| s.0 == g).map(|s| &s.1);
        let old = self.before.as_ref().filter(|b| b.g == g).map(|b| self.as_before(b, then));
        let keep = self.stood.as_ref().filter(|s| s.0.same_rows(&g)).map(|s| &s.1);
        let mut a = arrange(&list, &self.spots, &g, &Rules { sort: &self.st.sort, near: None, must: &self.must, stay: old.as_ref().or(then), keep });
        for l in &mut self.landings {
            let mine: Vec<String> = a.fresh.iter().filter(|p| l.takes(p, &self.st.folders)).cloned().collect();
            if mine.is_empty() { continue; }
            for (p, s) in moved(&a.place, &mine, &g, |_, _| l.at, false).iter() { a.place.set(p, s); l.put.insert(key(p)); }
        }
        self.place = a.place;
        self.g = Some(g);
        self.more = a.more.len();
        if !a.fresh.is_empty() {
            let new: Place = a.fresh.iter().filter_map(|p| self.place.get(p).map(|s| (p.clone(), s))).collect();
            self.stand(&new);
            self.save(now);
        }
        if self.edit.as_ref().is_some_and(|e| !self.place.has(&e.path)) { self.end_edit(false, now); }
        let here = &self.place;
        self.names.retain(|p, _| here.has(p));
        self.sel.retain(|p| here.has(p));
        for l in [&mut self.lead, &mut self.anchor] { if l.as_ref().is_some_and(|p| !here.has(p)) { *l = None; } }
        if let Some(c) = &mut self.carry { c.cells.retain(|p| here.has(p)); }
        if !list.is_empty() && (self.before.is_none() || self.st.folders.iter().all(|f| self.lists.contains_key(f))) { self.shows(); }
        self.unlaid = true;
        self.out.push(Do::Placed { glide, still });
    }
    /// Each where it showed then, if its own place is still the same and nobody stands there or has got that place since. `then`: these stand already.
    fn as_before(&self, b: &Before, then: Option<&Place>) -> Place {
        let none = Place::default();
        let then = then.unwrap_or(&none);
        let same: Vec<_> = b.at.iter().filter(|(p, _, own)| *own == self.own_of(p)).collect();
        let old: HashSet<&str> = same.iter().map(|b| b.0.as_str()).collect();
        let taken: HashSet<String> = then.iter().map(|(_, s)| text_of(s)).chain(self.items.iter().filter(|e| !old.contains(e.path.as_str())).filter_map(|e| self.own_of(&e.path))).collect();
        let mut out: Place = same.iter().filter(|(p, s, _)| !then.has(p) && !taken.contains(&text_of(*s))).map(|(p, s, _)| (p.as_str(), *s)).collect();
        out.merge(then);
        out
    }
    fn shows(&mut self) {
        let at: Vec<Value> = self.place.iter().map(|(p, s)| serde_json::json!([p, s, self.own_of(p)])).collect();
        let now = serde_json::json!({ "g": self.g, "at": at }).to_string();
        if !self.asleep && self.said.as_ref() != Some(&now) { self.said = Some(now.clone()); self.out.push(Do::Shows(now)); }
    }
    /// Names that are new or have to be cut elsewhere. `measure`: css px of 12 px letters.
    pub fn lay_names(&mut self, measure: &dyn Fn(&str) -> f32) {
        let Some(g) = &self.g else { return };
        self.unlaid = false;
        for (p, _) in self.place.iter() {
            let Some(e) = self.items.iter().find(|e| e.path == p) else { continue };
            let name = self.renaming.get(p).cloned().unwrap_or_else(|| shown_name(e).to_string());
            let tags = self.tagged.get(&key(p)).map_or(&[][..], Vec::as_slice);
            let said = format!("{}/{}/{name}/{}", g.cell, g.lines, tags.join("/"));
            if self.names.get(p).is_some_and(|n| n.said == said) { continue; }
            let plain = super::words::one_space(&name);
            let dots = tags[tags.len().saturating_sub(3)..].to_vec();
            let room = g.cell as f32 - 10. - if dots.is_empty() { 0. } else { 9. + 6. * dots.len() as f32 };
            let lines = if g.lines > 1 { super::words::name_lines(&plain, room, measure) } else { vec![super::words::cut_middle(&plain, room, measure)] };
            let wide = lines.iter().map(|l| measure(l)).collect();
            let cut = lines.last().is_some_and(|l| l.contains('\u{2026}'));
            self.names.insert(p.into(), Named { said, full: name, dots, lines, wide, cut });
        }
    }
    fn choose(&mut self, set: Vec<String>, l: Option<String>, hand: bool) {
        if hand { self.chose += 1; }
        self.sel = set;
        self.lead = l;
        if self.sel.len() < 2 { self.anchor.clone_from(&self.lead); }
    }

    // ---------- reading the folders ----------
    fn want(&mut self, l: &[String]) { for p in l { self.must.retain(|m| m != p); self.must.push(p.clone()); } }
    /// What changes while it reads makes it read once more. While a name is written, or on its way, the icons stay. True: it reads now.
    pub fn reload(&mut self) -> bool {
        if self.reading.is_some() || self.edit.is_some() || !self.renaming.is_empty() { self.again = true; return false; }
        self.again = false;
        self.reading = Some(Reading { landed: self.landings.iter().filter(|l| l.done).map(|l| l.id).collect(), waits: vec![] });
        self.out.push(Do::Read { folders: self.st.folders.clone(), hidden: self.st.hidden });
        true
    }
    /// What the folders gave, each for itself.
    pub fn listed(&mut self, got: Vec<(String, Result<Vec<Entry>, String>)>, now: f64) {
        let Some(r) = self.reading.take() else { return };
        let mut bad = None;
        for (f, l) in got { match l { Ok(l) => { self.lists.insert(f, l); } Err(e) => bad = bad.or(Some(e)) } }
        if self.first { if let Some(e) = bad { self.fail(if e.is_empty() { FAILED } else { &e }, now); } } // one of the two cannot be read: the other still shows
        self.first = false;
        let all: Vec<Item> = self.st.system.iter().map(own).chain(self.st.folders.iter().filter_map(|f| self.lists.get(f)).flatten().map(|e| Item { e: e.clone(), system: "" })).collect();
        if !self.twins.is_empty() {
            let is: HashSet<String> = all.iter().map(|e| key(&e.path)).collect();
            let come: Vec<String> = all.iter().filter(|e| !self.on_desk.contains_key(&key(&e.path))).map(|e| e.path.clone()).collect();
            for e in self.items.clone() {
                let p = e.path.clone();
                if is.contains(&key(&p)) || !self.on_desk.contains_key(&key(&p)) { continue; }
                if let Some(n) = come.iter().find(|n| self.twins.contains(&(key(&p), key(n)))).cloned() { self.renamed(&p, &n, now); }
            }
        }
        self.items = all;
        for e in &self.items { // it comes where it was let go, not where one of that name stood before
            if !self.on_desk.contains_key(&key(&e.path)) && self.landings.iter().any(|l| l.named(&e.path, &self.st.folders)) { self.spots.forget(&e.path); }
        }
        self.on_desk = self.items.iter().map(|e| (key(&e.path), e.path.clone())).collect();
        self.draw(!self.place.is_empty(), now);
        self.landings.retain(|l| !r.landed.contains(&l.id));
        self.grant(now);
        self.out.push(Do::AskBin);
        for (job, made) in r.waits { self.finish(job, made, now); }
        if self.again { self.reload(); }
        if !self.started {
            if self.lists.contains_key(&self.home()) { self.started = true; self.out.push(Do::Ready); }
            else { self.out.push(Do::Unread); self.retry = Some(now + 1000. * f64::from(1u32 << self.tries.min(6)).min(60.)); self.tries += 1; }
        }
    }
    /// The result of a command is chosen once it is there, unless the person has done something else since.
    fn grant(&mut self, now: f64) {
        let Some(w) = self.wish.take() else { return };
        if w.chose != self.chose { return; }
        let is: Vec<String> = w.paths.iter().filter_map(|p| self.items.iter().find(|e| same(&e.path, p)).map(|e| e.path.clone())).collect();
        let Some(one) = is.first().cloned() else { self.wish = Some(w); return };
        self.choose(is, Some(one.clone()), false);
        if w.rename { self.start_rename(Some(&one), now); }
    }

    // ---------- work with files ----------
    /// Has a new name: the icon, its place and what the person holds go on with it, before the folder is read again.
    fn renamed(&mut self, old: &str, new: &str, now: f64) {
        let (has, at) = (self.spots.get(old), self.place.get(old));
        // Its place may be one that another took over since; then the one where it shows counts.
        let by_hand = self.st.sort == "none";
        let lost = has.is_some_and(|h| by_hand && at.is_some() && self.place.iter().any(|(p, s)| p != old && s == h));
        let s = if has.is_some() && !lost { has } else if by_hand { at } else { has };
        self.spots.forget(old);
        if let Some(s) = s { self.spots.put(new, s); self.save(now); }
        let (a, b) = (key(old), key(new));
        self.twins.insert((a.clone(), b.clone()));
        self.twins.insert((b.clone(), a.clone()));
        if old == new { return; }
        let Some(e) = self.items.iter_mut().find(|e| e.path == old) else { return };
        let to = |e: &mut Entry| { e.path = new.into(); e.name = last(new).into(); };
        to(&mut e.e);
        for l in self.lists.values_mut() { for e in l.iter_mut().filter(|e| e.path == old) { to(e); } }
        self.on_desk.remove(&a);
        self.on_desk.insert(b, new.into());
        let name = |p: &mut String| if p == old { *p = new.into(); };
        self.place = self.place.iter().map(|(p, s)| (if p == old { new } else { p }, s)).collect();
        if let Some(n) = self.names.remove(old) { self.names.insert(new.into(), n); }
        self.unlaid = true;
        self.out.push(Do::Renamed(old.into(), new.into()));
        let held = self.carry.iter_mut().flat_map(|c| c.files.iter_mut().chain(&mut c.cells));
        self.sel.iter_mut().chain(&mut self.lead).chain(&mut self.anchor).chain(&mut self.over).chain(&mut self.dragged).chain(held)
            .chain(self.from.iter_mut().map(|f| &mut f.path)).chain(self.press.iter_mut().filter_map(|q| q.p.as_mut())).chain(self.last.iter_mut().map(|l| &mut l.0)).for_each(name);
    }
    fn unwrite(&mut self, list: &[String]) { self.unlaid = true; if let Some(p) = list.first() { self.renaming.remove(p); } }
    /// One command. What came back is chosen. When it does not work the sentence is shown.
    #[allow(clippy::too_many_arguments)]
    fn work(&mut self, what: &'static str, list: Vec<String>, to: Option<String>, name: Option<String>, at: Option<Spot>, rename: bool, then: Then, now: f64) {
        if list.iter().any(|p| self.busy.contains(p)) {
            if what != "open" { self.say(BUSY, now); }
            if what == "rename" { self.unwrite(&list); }
            return self.after(then, None, now);
        }
        let held = HOLDS.contains(&what);
        if held { self.busy.extend(list.iter().cloned()); }
        let land = at.map(|at| { let id = self.next(); self.landings.push(Landing::new(id, &list, at)); id });
        let id = self.next();
        if what == "undo" { self.begun.pop(); } else if changes(what) && what != "open-with" { self.begun.push(id); if self.begun.len() > 200 { self.begun.remove(0); } }
        // The name was seen with its ending.
        self.out.push(Do::Work { id, what: if what == "rename" { "rename-whole" } else { what }, paths: list.clone(), to: to.clone(), name });
        self.jobs.insert(id, Job { what, list, held, to, rename, mine: self.chose, land, then });
    }
    /// A step is written down when it has ended. While the newest one is still under way, Undo would take back an older one; and two at once might meet at
    /// the same file. A copy that takes long and began before the newest step is in nobody's way.
    fn undo_waits(&self) -> bool { self.begun.last().is_some_and(|id| self.jobs.contains_key(id)) || self.jobs.values().any(|j| j.what == "undo") }
    pub fn did(&mut self, id: u64, got: Result<Vec<String>, String>, now: f64) {
        let Some(job) = self.jobs.remove(&id) else { return };
        let changes = changes(job.what);
        match got {
            Ok(made) => {
                // The place of a file goes with its new name, before anybody reads the folder.
                if job.what == "rename" { self.unwrite(&job.list); if let Some(n) = made.first() { self.renamed(&job.list[0], n, now); } }
                let mine = MAKES.contains(&job.what) || job.what == "rename" || (job.what == "drop" && job.to.as_ref().is_some_and(|t| same(t, &self.home())));
                if mine && !made.is_empty() { self.want(&made); self.wish = Some(Wish { paths: made.clone(), rename: job.rename, chose: job.mine }); }
                match job.what { "clip-cut" => self.cut = job.list.iter().cloned().collect(), "clip-copy" | "clip-paste" => self.cut.clear(), _ => {} }
                if let Some(l) = self.landings.iter_mut().find(|l| Some(l.id) == job.land) {
                    l.done = true;
                    l.made.clone_from(&made);
                    for p in made.iter().filter(|p| !l.put.contains(&key(p))) { self.spots.forget(p); }
                }
                // Those that came meanwhile stand already, or the person has moved them.
                if changes && self.reload() { if let Some(r) = &mut self.reading { return r.waits.push((job, Some(made))); } }
                self.finish(job, Some(made), now);
            }
            Err(e) => { // a part may have been done before it was stopped
                self.begun.retain(|b| *b != id);
                if let Some(l) = self.landings.iter_mut().find(|l| Some(l.id) == job.land) { l.done = true; }
                self.fail(&e, now);
                self.unwrite(&job.list);
                if self.again || changes { self.reload(); }
                self.finish(job, None, now);
            }
        }
    }
    fn finish(&mut self, job: Job, made: Option<Vec<String>>, now: f64) {
        if job.held { for p in &job.list { self.busy.remove(p); } }
        self.after(job.then, made, now);
    }
    fn after(&mut self, then: Then, made: Option<Vec<String>>, now: f64) {
        match then {
            Then::Nothing => {}
            Then::Again => if self.again { self.reload(); },
            Then::Gathered(p) => if let Some(one) = made.and_then(|m| m.into_iter().next()) {
                let then = Then::Dropped { made: one.clone(), mine: self.chose };
                self.work("drop", p, Some(one), Some("move".into()), None, false, then, now);
            },
            Then::Dropped { made, mine } => if mine == self.chose && self.place.has(&made) { self.start_rename(Some(&made), now); },
        }
    }
    fn simply(&mut self, what: &'static str, list: Vec<String>, now: f64) { self.work(what, list, None, None, None, false, Then::Nothing, now); }
    fn preview(&mut self, e: Option<Item>) {
        let e = e.or_else(|| self.lead.as_ref().and_then(|l| self.entry(l).cloned())).or_else(|| self.chosen().into_iter().next());
        if let Some(e) = e.filter(real) { self.out.push(Do::QuickLook(e.path.clone())); }
    }
    fn open(&mut self, list: &[Item], now: f64) {
        for e in list.iter().filter(|e| e.is_dir) { self.out.push(if e.system == "network" { Do::Network } else { Do::Folder(e.path.clone()) }); }
        let rest: Vec<String> = list.iter().filter(|e| !e.is_dir).map(|e| e.path.clone()).collect();
        if !rest.is_empty() { self.simply("open", rest, now); }
    }
    /// At the next free place, not where the last one of that name stood.
    fn new_folder(&mut self, now: f64) {
        let p = self.home() + "\\New folder";
        if !self.on_desk.contains_key(&key(&p)) { self.spots.forget(&p); }
        let home = self.home();
        self.work("new-folder", vec![], Some(home), None, None, true, Then::Nothing, now);
    }
    fn info(&mut self, list: Vec<String>) { let l = if list.is_empty() { vec![self.home()] } else { list }; self.out.push(Do::Info(l)); }

    // ---------- tags ----------
    /// { colors, of: { path: [names] } }
    pub fn set_tags(&mut self, t: &Value) {
        let names = |v: &Value| v.as_array().into_iter().flatten().filter_map(|n| n.as_str().map(String::from)).collect::<Vec<_>>();
        let all = names(&t["colors"]);
        if !all.is_empty() { self.tag_names = all; }
        self.unlaid = true;
        self.tagged = t["of"].as_object().into_iter().flatten().map(|(p, n)| (key(p), names(n))).collect();
    }
    pub fn sort_by(&mut self, by: &str, now: f64) {
        self.before = None;
        if self.st.sort == "none" { let p = self.place.clone(); self.stand(&p); }
        self.st.sort = by.into();
        if by == "none" { let p = self.place.clone(); self.stand(&p); }
        self.draw(true, now);
        self.save(now);
    }
    fn tidy(&mut self, now: f64) {
        self.before = None;
        if self.st.sort == "none" { if let Some(g) = &self.g { self.place = clean_up(&self.place, g); let p = self.place.clone(); self.stand(&p); self.save(now); } }
        self.draw(true, now);
    }
    pub fn size(&mut self, icon: i32, now: f64) {
        self.before = None;
        self.st.icon = icon;
        self.draw(false, now);
        self.save(now);
    }

    // ---------- renaming ----------
    fn start_rename(&mut self, path: Option<&str>, now: f64) {
        let Some(path) = path.map(String::from).or_else(|| self.lead.clone()) else { return };
        if self.edit.as_ref().is_some_and(|e| e.path == path) { return; }
        let Some(e) = self.entry(&path).cloned() else { return };
        if !e.system.is_empty() { return self.say(KEPT, now); }
        if self.busy.contains(&path) { return self.say(BUSY, now); }
        self.chose += 1;
        self.end_edit(true, now);
        self.slow = None;
        if self.sel != [path.clone()] { self.choose(vec![path.clone()], Some(path.clone()), false); }
        let before = shown_name(&e).to_string();
        self.edit = Some(Edit { path, text: before.clone(), from: 0, to: stem(&e).len(), before, ..Edit::default() });
    }
    /// The field closes. `keep`: the name in it counts.
    pub fn end_edit(&mut self, keep: bool, now: f64) {
        let Some(m) = self.edit.take() else { return };
        let name = m.text.split(['\r', '\n']).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ").trim().to_string();
        let e = self.items.iter().find(|e| e.path == m.path).cloned();
        if let Some(e) = e.filter(|_| keep && !name.is_empty() && name != m.before) {
            let whole = whole_name(&e, &name);
            if whole != whole_name(&e, &m.before) {
                // Shown at once.
                let seen = Entry { path: whole.clone(), name: whole.clone(), ..e.e };
                self.renaming.insert(m.path.clone(), shown_name(&seen).into());
                self.unlaid = true;
                return self.work("rename", vec![m.path], None, Some(whole), None, false, Then::Again, now);
            }
        }
        if self.again { self.reload(); }
    }

    // ---------- mouse ----------
    /// The parts of an icon that can be hit, from the corner of its place: the picture, and each line of its name.
    pub fn hot(&self, p: &str) -> Vec<Area> {
        let (Some(g), Some(n)) = (&self.g, self.names.get(p)) else { return vec![] };
        let (cell, icon) = (f64::from(g.cell), f64::from(g.icon));
        let mut all = vec![Area { x: (cell - icon - 6.) / 2., y: 0., w: icon + 6., h: icon + 6. }];
        for (i, w) in n.wide.iter().enumerate() {
            let w = f64::from(*w) + 10. + if i == 0 && !n.dots.is_empty() { 9. + 6. * n.dots.len() as f64 } else { 0. };
            all.push(Area { x: (cell - w) / 2., y: icon + 10. + 16. * i as f64, w, h: 16. });
        }
        all
    }
    /// The icon under a point, and whether that is its name. Those in the hand are not in the way.
    pub fn hit(&self, x: f64, y: f64) -> Option<(String, bool)> {
        let g = self.g.as_ref()?;
        self.place.iter().filter(|(p, _)| !self.carry.as_ref().is_some_and(|c| has(&c.cells, p))).find_map(|(p, s)| {
            let r = g.rect(s);
            if x < r.x || y < r.y || x >= r.x + r.w || y >= r.y + r.h { return None; }
            let i = self.hot(p).iter().position(|h| x >= r.x + h.x && x < r.x + h.x + h.w && y >= r.y + h.y && y < r.y + h.y + h.h)?;
            Some((p.to_string(), i > 0))
        })
    }
    /// The place of the tile "N more".
    pub fn tile(&self) -> Option<Area> { self.g.as_ref().filter(|_| self.more > 0).map(|g| g.rect(g.last_spot())) }
    fn on_tile(&self, x: f64, y: f64) -> bool { self.tile().is_some_and(|r| x >= r.x && y >= r.y && x < r.x + r.w && y < r.y + r.h) }

    /// button: 0 left, 1 middle, 2 right.
    pub fn down(&mut self, x: f64, y: f64, button: u8, mods: Mods, now: f64) {
        let first = self.held == 0;
        self.held |= 1 << button;
        if first { self.pressed(x, y, button, mods, now); } else { self.mouse(x, y, mods, now); }
    }
    pub fn up(&mut self, x: f64, y: f64, button: u8, mods: Mods, now: f64) {
        self.held &= !(1 << button);
        // The left button up while the right one is held: it was let go where nobody meant it.
        if self.held == 0 { self.released(x, y, button, mods, now); } else { self.mouse(x, y, mods, now); }
        if button == 2 { self.context(x, y, now); }
    }
    /// `held`: the left button is down, as Windows says.
    pub fn moved(&mut self, x: f64, y: f64, held: bool, mods: Mods, now: f64) { if held { self.held |= 1 } else { self.held &= !1 } self.mouse(x, y, mods, now); }
    fn pressed(&mut self, x: f64, y: f64, button: u8, mods: Mods, now: f64) {
        if self.on_tile(x, y) && self.carry.is_none() && self.lasso.is_none() {
            if self.edit.is_some() { self.end_edit(true, now); }
            if button == 0 { self.press = None; self.last = Some(("\u{0}more".into(), now, self.last.as_ref().is_some_and(|l| l.0 == "\u{0}more" && now - l.1 < 500.))); }
            return;
        }
        if self.carry.is_some() || self.lasso.is_some() { self.let_go(); } // let go where nobody heard it
        self.keys = false;
        self.slow = None;
        self.word.0.clear();
        self.end_edit(true, now);
        let hit = self.hit(x, y);
        let on_name = hit.as_ref().is_some_and(|h| h.1);
        let p = hit.map(|h| h.0);
        let (had, more, was) = (p.as_ref().is_some_and(|p| has(&self.sel, p)), mods.ctrl || mods.shift, self.sel.clone());
        if button == 2 {
            match &p { None => self.choose(vec![], None, true), Some(p) if !had => self.choose(vec![p.clone()], Some(p.clone()), true), _ => {} }
            return;
        }
        if button != 0 { return; }
        let twice = p.is_some() && self.last.as_ref().is_some_and(|l| Some(&l.0) == p.as_ref() && now - l.1 < 500.);
        self.last = p.clone().map(|p| (p, now, twice));
        match &p {
            None => if !more { self.choose(vec![], None, true); },
            Some(p) if more => {
                let mut s = self.sel.clone();
                if had && !mods.shift { s.retain(|x| x != p); } else if !had { s.push(p.clone()); }
                self.choose(s, Some(p.clone()), true);
            }
            Some(p) if !had => self.choose(vec![p.clone()], Some(p.clone()), true),
            Some(p) => { self.lead = Some(p.clone()); self.chose += 1; }
        }
        let file = p.as_ref().and_then(|p| self.entry(p)).is_some_and(|e| e.system.is_empty());
        let rename = had && file && was.len() == 1 && !more && !twice && on_name && now - self.awake > 400.;
        self.press = Some(Press { p, x, y, base: if more { was } else { vec![] }, mods, single: had && !more, rename });
    }
    fn mouse(&mut self, x: f64, y: f64, mods: Mods, now: f64) {
        if self.held & 1 == 0 && (self.press.is_some() || self.lasso.is_some() || self.carry.is_some()) { return self.let_go(); } // the same
        if self.lasso.is_some() { return self.tug(x, y); }
        if self.carry.is_some() { return self.bring(x, y, mods); }
        if self.press.as_ref().is_none_or(|q| (x - q.x).hypot(y - q.y) < 4.) { return; }
        let Some(q) = self.press.take() else { return };
        if let Some(l) = &mut self.last { l.2 = false; } // dragged: not the second click of a double one
        let Some(p) = q.p else {
            self.lasso = Some(Lasso { x: q.x, y: q.y, base: q.base, mods: q.mods, k: None, area: Area::default() });
            return self.tug(x, y);
        };
        if !has(&self.sel, &p) || !self.place.has(&p) { return; }
        let id = self.next();
        self.from = Some(From { id, x: q.x, y: q.y, path: p });
        let l = paths(&self.files());
        // Within the desktop the icons are moved here: a drag of Windows would come back only by a long way round.
        self.carry = Some(Carry { id, x: q.x, y: q.y, files: l.clone(), cells: self.sel.iter().filter(|p| self.place.has(p)).cloned().collect(), dx: 0., dy: 0. });
        self.bring(x, y, mods);
        // Over another window it goes on as a drag of Windows, which every program understands. The icons of Windows itself stay here.
        if !l.is_empty() { self.out.push(Do::LookOut(id)); }
        let _ = now;
    }
    /// The mouse is over another window with the button down, or was let go before.
    pub fn went(&mut self, id: u64, out: bool) {
        if !out || self.carry.as_ref().is_none_or(|c| c.id != id) { return; }
        let Some(c) = self.put_down() else { return };
        self.held = 0;
        self.out.push(Do::Free);
        self.out.push(Do::Drag { id, paths: c.files });
    }
    /// The drag of Windows has ended. The news of a drop on the desktop itself may come after the answer, and the answer may come when the next one
    /// is in the hand.
    pub fn came_back(&mut self, id: u64, how: Result<String, String>, now: f64) {
        match how { Ok(h) => if h == "move" { self.reload(); }, Err(e) => self.fail(&e, now) }
        if self.from.as_ref().is_some_and(|f| f.id == id) { self.put_down(); self.forget = Some((now + 1000., id)); }
    }
    fn forced(m: Mods) -> &'static str { if m.ctrl { "copy" } else if m.shift { "move" } else { "" } }
    fn bring(&mut self, x: f64, y: f64, mods: Mods) {
        let Some(c) = &mut self.carry else { return };
        (c.dx, c.dy) = (x - c.x, y - c.y);
        self.dragged.clone_from(&c.files);
        self.show(At { x, y, force: Self::forced(mods) });
    }
    /// What would happen here: the folder that takes them is marked, or the place where the held one will stand.
    fn show(&mut self, d: At) {
        self.over = if self.dragged.is_empty() { None } else { self.aim(d) };
        self.land = None;
        let Some(g) = self.g.clone().filter(|_| self.over.is_none() && self.st.sort == "none") else { return };
        let at = if let Some(w) = self.way(d, &self.dragged) {
            w.spot.or_else(|| moved(&self.place, &w.list, &g, |s, _| spot(s.col + w.cols, s.row + w.rows), true).get(&w.held))
        } else if g.has_room(&self.place) {
            let (at, k) = (g.at(d.x, d.y), "?".to_string());
            let mut p = self.place.clone();
            p.set(&k, at);
            moved(&p, std::slice::from_ref(&k), &g, |_, _| at, false).get(&k)
        } else { None };
        self.land = at.map(|s| g.rect(s));
    }
    /// How icons of the desktop itself move. None: files from elsewhere, or copies.
    fn way(&self, d: At, files: &[String]) -> Option<Going> {
        let g = self.g.as_ref()?;
        let mine: Vec<Option<String>> = files.iter().map(|p| self.on_desk.get(&key(p)).cloned()).collect();
        let is = if self.carry.is_some() { mine.iter().any(Option::is_some) } else { mine.iter().all(Option::is_some) };
        if !files.is_empty() && (d.force == "copy" || !is) { return None; }
        let a = self.from.as_ref().filter(|f| self.carry.is_some() || mine.iter().flatten().any(|m| *m == f.path) || self.entry(&f.path).is_some_and(|e| !e.system.is_empty()));
        let mut l: Vec<String> = vec![];
        let system = if a.is_some() { self.chosen().into_iter().filter(|e| !e.system.is_empty()).map(|e| e.path.clone()).collect() } else { vec![] };
        for p in mine.iter().flatten().cloned().chain(system) { if self.place.has(&p) && !l.contains(&p) { l.push(p); } }
        if l.is_empty() {
            let list: Vec<String> = mine.into_iter().flatten().collect();
            return (!list.is_empty()).then(|| Going { held: list[0].clone(), list, cols: 0, rows: 0, spot: Some(g.at(d.x, d.y)) });
        }
        let (held, cols, rows) = if let Some(a) = a {
            (if self.place.has(&a.path) { a.path.clone() } else { l[0].clone() }, -round((d.x - a.x) / f64::from(g.cell)), round((d.y - a.y) / f64::from(g.high)))
        } else {
            let (s, one) = (g.at(d.x, d.y), self.place.get(&l[0])?);
            (l[0].clone(), s.col - one.col, s.row - one.row)
        };
        let (cols, rows) = reach(&self.place, &l, g, cols, rows);
        Some(Going { list: l, held, cols, rows, spot: None })
    }
    /// Out of the hand, and every mark of it gone. Where it began stays known: it may go on as a drag of Windows.
    fn put_down(&mut self) -> Option<Carry> { self.land = None; self.dragged.clear(); self.over = None; self.carry.take() }
    /// Nothing is held any more, and nothing happens. What is outside as a drag of Windows may still come back.
    pub fn let_go(&mut self) {
        self.press = None;
        self.lasso = None;
        if self.carry.is_some() { self.from = None; }
        self.put_down();
    }
    /// The buttons that are down, as Windows says with every message of the mouse. True: one of ours came up where nobody heard it, on the lock screen or
    /// in a question of Windows. As if nothing had been: else the icon would stay at the mouse, and the next click let it fall somewhere.
    pub fn buttons(&mut self, is: u8) -> bool {
        if self.held & !is == 0 { return false; }
        self.held &= is;
        self.let_go();
        true
    }
    /// Windows took the mouse away.
    pub fn lost(&mut self) { self.held = 0; if self.carry.is_some() || self.lasso.is_some() { self.let_go(); } }
    /// Icons of the desktop itself only stand somewhere else now. One that stood there changes places.
    fn shift(&mut self, w: &Going, still: Vec<String>, now: f64) {
        if w.spot.is_none() && w.cols == 0 && w.rows == 0 { return self.out.push(Do::Placed { glide: true, still }); }
        if self.st.sort != "none" {
            self.out.push(Do::Placed { glide: true, still: vec![] });
            return self.say(&format!("The icons are sorted by {}. To place them yourself, right-click the desktop and choose Sort By, None.", sort_label(&self.st.sort).to_lowercase()), now);
        }
        self.before = None;
        let Some(g) = self.g.clone() else { return };
        if let Some(s) = w.spot {
            self.want(&w.list);
            let new: Place = w.list.iter().map(|p| (p, s)).collect();
            self.stand(&new);
            self.place = self.place.iter().filter(|(_, at)| *at != s).collect();
        } else {
            let to = moved(&self.place, &w.list, &g, |s, _| spot(s.col + w.cols, s.row + w.rows), true);
            let l: Vec<String> = to.iter().rev().map(|(p, _)| p.to_string()).collect();
            self.want(&l);
            self.stand(&to);
            self.place.merge(&to);
        }
        self.draw_with(true, still, now);
        self.save(now);
    }
    fn tug(&mut self, x: f64, y: f64) {
        let (Some(q), Some(g)) = (&mut self.lasso, &self.g) else { return };
        let (l, t, r, b) = (q.x.min(x), q.y.min(y), q.x.max(x), q.y.max(y));
        q.area = Area { x: l, y: t, w: r - l, h: b - t };
        let is = touched(&self.place, g, l, t, r, b);
        if q.k.as_ref() == Some(&is) { return; }
        let set = lassoed(&q.base, &is, q.mods.ctrl, q.mods.shift);
        let lead = is.last().cloned();
        q.k = Some(is);
        self.choose(set, lead, true);
    }
    fn released(&mut self, x: f64, y: f64, button: u8, mods: Mods, now: f64) {
        if self.lasso.is_some() { self.lasso = None; return; }
        if self.carry.is_some() {
            // Where to is asked while they are still in the hand: at its old place one of them could take the others in.
            self.bring(x, y, mods);
            let d = At { x, y, force: Self::forced(mods) };
            let l: Vec<String> = self.carry.iter().flat_map(|c| &c.files).filter(|p| self.on_desk.contains_key(&key(p))).cloned().collect();
            let to = self.over.clone();
            let w = if to.is_some() { None } else { self.way(d, &l) };
            // Those in the hand stand at once where they were let go; who changes places with them glides.
            let still = self.put_down().map(|c| c.cells).unwrap_or_default();
            self.from = None;
            if !l.is_empty() || w.is_some() { self.fell(d, l, to, w, still, now); }
            return;
        }
        if button == 0 && self.last.as_ref().is_some_and(|l| l.0 == "\u{0}more") {
            // A double click opens it once.
            if self.on_tile(x, y) && self.last.as_ref().is_some_and(|l| !l.2) { let home = self.home(); self.out.push(Do::Folder(home)); }
            return;
        }
        let Some(q) = self.press.take().filter(|_| button == 0) else { return };
        let Some(p) = q.p else { return };
        if q.single && self.sel.len() > 1 { self.choose(vec![p.clone()], Some(p.clone()), true); }
        if q.rename { self.slow = Some((now + 520., p)); }
    }
    /// Windows says that this was the second click, right after `up`.
    pub fn double(&mut self, x: f64, y: f64, now: f64) {
        self.slow = None;
        let Some((p, _)) = self.hit(x, y) else { return };
        if !self.last.as_ref().is_some_and(|l| l.0 == p && l.2) { return; }
        let l = if has(&self.sel, &p) { self.chosen() } else { self.entry(&p).cloned().into_iter().collect() };
        self.open(&l, now);
    }

    // ---------- files dragged over the desktop ----------
    /// A folder under the pointer that may take these, else the ground.
    fn aim(&self, d: At) -> Option<String> {
        let (p, _) = self.hit(d.x, d.y)?;
        let e = self.entry(&p)?;
        if e.system == "trash" { return (!self.dragged.is_empty()).then_some(p); }
        (e.is_dir && real(e) && may_drop(&self.dragged, &p, d.force == "copy")).then_some(p)
    }
    pub fn drag_over(&mut self, files: Option<Vec<String>>, x: f64, y: f64, force: &str) {
        if self.editing || self.carry.is_some() { return; }
        if let Some(f) = files.filter(|f| !f.is_empty()) { self.dragged = f; }
        self.show(At { x, y, force });
    }
    pub fn drag_left(&mut self) { if !self.editing && self.carry.is_none() { self.put_down(); } }
    pub fn drag_fell(&mut self, files: Vec<String>, x: f64, y: f64, force: &str, now: f64) {
        if self.editing || self.carry.is_some() { return; }
        if !files.is_empty() { self.dragged = files; }
        if self.dragged.is_empty() || self.g.is_none() { self.put_down(); return; }
        let d = At { x, y, force };
        let list = self.dragged.clone();
        let to = self.aim(d);
        let w = if to.is_some() { None } else { self.way(d, &list) };
        self.put_down();
        self.from = None;
        self.fell(d, list, to, w, vec![], now);
    }
    /// Let go: into the folder `to`, to another place on the desktop (`w`), or here from elsewhere.
    fn fell(&mut self, d: At, list: Vec<String>, to: Option<String>, w: Option<Going>, still: Vec<String>, now: f64) {
        let name = Some(d.force.to_string());
        if to.as_deref() == Some(TRASH) { return self.simply("trash", list, now); }
        if let Some(to) = to { return self.work("drop", list, Some(to), name, None, false, Then::Nothing, now); }
        if let Some(w) = w { return self.shift(&w, still, now); }
        let Some(at) = self.g.as_ref().map(|g| g.at(d.x, d.y)) else { return };
        let mine: Vec<String> = list.iter().filter_map(|p| self.on_desk.get(&key(p)).cloned()).collect();
        if mine.len() == list.len() { return self.work("duplicate", mine, None, None, Some(at), false, Then::Nothing, now); }
        let home = self.home();
        self.work("drop", list, Some(home), name, Some(at), false, Then::Nothing, now);
    }

    // ---------- menus ----------
    fn context(&mut self, x: f64, y: f64, now: f64) {
        let _ = now;
        if self.carry.is_some() || self.lasso.is_some() { return self.let_go(); } // the right button in the middle of it: as if nothing was
        if self.on_tile(x, y) { return; }
        self.slow = None;
        self.press = None;
        self.menu(x, y);
    }
    /// In the order and with the few signs of the Mac. The keys are not told here; they work all the same.
    fn menu(&mut self, x: f64, y: f64) {
        self.acts.clear();
        let all = self.chosen();
        let mut acts = std::mem::take(&mut self.acts);
        let mut m = Menu { acts: &mut acts };
        let (title, rows) = if all.is_empty() { ("Desktop".to_string(), self.ground_menu(&mut m)) } else { self.item_menu(&all, &mut m) };
        self.acts = acts;
        self.out.push(Do::Menu { x, y, title, rows });
    }
    fn item_menu(&self, all: &[Item], m: &mut Menu) -> (String, Vec<Row>) {
        let list: Vec<Item> = all.iter().filter(|e| e.system.is_empty()).cloned().collect();
        let about: Vec<String> = all.iter().filter(|e| real(e)).map(|e| e.path.clone()).collect();
        let count = |n: usize| format!("{n} items");
        if list.is_empty() {
            let mut rows = vec![m.row("Open", Act::Open(all.to_vec()))];
            if !about.is_empty() { rows.extend([Row::Line, m.row("Get Info", Act::Info(about))]); }
            return (if all.len() == 1 { all[0].name.clone() } else { count(all.len()) }, rows);
        }
        let one = if list.len() == 1 { list.first() } else { None };
        let p = paths(&list);
        let mut rows = vec![];
        let work = |m: &mut Menu, label: &str, what: &'static str| m.row(label, Act::Work(what, p.clone()));
        if one.is_none() { rows.push(m.row(format!("New Folder with Selection ({} Items)", list.len()), Act::Gather(p.clone()))); }
        rows.push(m.row("Open", Act::Open(all.to_vec())));
        if one.is_some_and(|e| !e.is_dir) { rows.push(work(m, "Open With\u{2026}", "open-with")); }
        let bin = m.id(Act::Work("trash", p.clone()));
        rows.extend([Row::Line, Row::Item { label: "Move to Trash".into(), sign: "bin", off: false, on: None, dot: None, id: bin }, Row::Line, m.row("Get Info", Act::Info(about))]);
        if let Some(e) = one { rows.push(m.row("Rename\u{2026}", Act::Rename(e.path.clone()))); }
        rows.extend([work(m, "Compress", "compress"), work(m, "Duplicate", "duplicate"), work(m, "Make Shortcut", "shortcut")]);
        if let Some(e) = one { rows.push(m.row("Quick Look", Act::Look(e.clone()))); }
        rows.extend([work(m, "Copy", "clip-copy"), Row::Line]);
        let tags = |m: &mut Menu| self.tag_names.iter().map(|name| { let on = p.iter().all(|x| has(self.tags_of(x), name)); (name.clone(), on, m.id(Act::Tag(p.clone(), name.clone(), !on))) }).collect::<Vec<_>>();
        let dots = tags(m);
        let sub = tags(m).into_iter().map(|(name, on, id)| Row::Item { label: name.clone(), sign: "", off: false, on: Some(on), dot: Some(name), id }).collect();
        rows.extend([Row::Dots(dots), Row::Sub { label: "Tags\u{2026}".into(), sign: "tag", rows: sub }, Row::Line]);
        if let Some(e) = one.filter(|e| !e.online_only && matches!(e.kind, FileKind::Image | FileKind::Video)) { rows.push(m.row("Set Desktop Picture", Act::Picture(e.path.clone()))); }
        rows.push(work(m, "More from Windows\u{2026}", "properties"));
        (one.map_or_else(|| count(list.len()), |e| shown_name(e).to_string()), rows)
    }
    fn ground_menu(&self, m: &mut Menu) -> Vec<Row> {
        let mut rows = vec![m.row("New Folder", Act::NewFolder), Row::Line, m.row("Get Info", Act::Info(vec![])), m.row("Change Wallpaper\u{2026}", Act::Wallpaper)];
        if self.widgets { rows.push(m.row("Edit Widgets\u{2026}", Act::Widgets)); }
        let tidy = m.id(Act::Tidy);
        rows.extend([Row::Line, Row::Sub { label: "Sort By".into(), sign: "", rows: m.sort(&self.st.sort) },
            Row::Item { label: "Clean Up".into(), sign: "", off: self.items.is_empty(), on: None, dot: None, id: tidy }, m.row("Show View Options", Act::Options)]);
        rows
    }
    /// The rows under the box "Sort by" of the view options.
    pub fn sort_menu(&mut self) -> Vec<Row> { self.acts.clear(); let mut m = Menu { acts: &mut self.acts }; m.sort(&self.st.sort) }
    /// A row of the last menu was chosen.
    pub fn act(&mut self, id: u32, now: f64) {
        let Some(a) = (id as usize).checked_sub(1).and_then(|i| self.acts.get(i)).cloned() else { return };
        match a {
            Act::Open(l) => self.open(&l, now),
            Act::Work(what, p) => self.simply(what, p, now),
            Act::Gather(p) => {
                let (home, at) = (self.home(), self.place.get(&p[0]));
                self.work("new-folder", vec![], Some(home), None, at, false, Then::Gathered(p), now);
            }
            Act::Info(l) => self.info(l),
            Act::Rename(p) => self.start_rename(Some(&p), now),
            Act::Look(e) => self.preview(Some(e)),
            Act::Tag(paths, name, on) => self.out.push(Do::Tag { paths, name, on }),
            Act::Picture(p) => self.out.push(Do::Picture(p)),
            Act::NewFolder => self.new_folder(now),
            Act::Wallpaper => self.out.push(Do::WallpaperPage),
            Act::Widgets => self.out.push(Do::EditWidgets),
            Act::Sort(by) => self.sort_by(by, now),
            Act::Tidy => self.tidy(now),
            Act::Options => self.out.push(Do::Options(true)),
        }
    }

    // ---------- keys ----------
    fn some(&mut self, what: &'static str, now: f64) {
        let l = paths(&self.files());
        if !l.is_empty() { return self.simply(what, l, now); }
        if !self.sel.is_empty() { self.say(KEPT, now); }
    }
    fn asked(&mut self) {
        let l: Vec<String> = self.chosen().iter().filter(|e| real(e)).map(|e| e.path.clone()).collect();
        if !l.is_empty() || self.sel.is_empty() { self.info(l); }
    }
    /// The words of one key after the other make a name.
    fn writes(&self, now: f64) -> bool { !self.word.0.is_empty() && now - self.word.1 < 900. }
    /// A virtual key of Windows. True: it was for us, and no letter of it may come after it.
    pub fn key(&mut self, vk: u16, m: Mods, repeat: bool, now: f64) -> bool {
        const ENTER: u16 = 0x0d; const ESC: u16 = 0x1b; const SPACE: u16 = 0x20; const END: u16 = 0x23; const HOME: u16 = 0x24; const DOWN: u16 = 0x28; const DEL: u16 = 0x2e; const BACK: u16 = 0x08; const F2: u16 = 0x71; const F5: u16 = 0x74; const APPS: u16 = 0x5d; const F10: u16 = 0x79;
        let is = (m.ctrl, m.alt, m.shift);
        const NONE: (bool, bool, bool) = (false, false, false);
        const CTRL: (bool, bool, bool) = (true, false, false);
        let letter = u8::try_from(vk).ok().filter(u8::is_ascii_uppercase).map(char::from);
        enum K { Rename, Look, Trash, Again, Open, Folder, Twice, Info, Undo, Copy, Cut, Paste, All, Options }
        let k = match (is, vk, letter) {
            (NONE, ENTER | F2, _) => K::Rename,
            (NONE, SPACE, _) if !self.writes(now) => K::Look,
            (NONE | CTRL, DEL, _) | (CTRL, BACK, _) => K::Trash,
            (NONE, F5, _) => K::Again,
            (CTRL, DOWN, _) | (CTRL, _, Some('O')) => K::Open,
            ((true, false, true), _, Some('N')) => K::Folder,
            (CTRL, _, Some('D')) => K::Twice,
            (CTRL, _, Some('I')) | ((false, true, false), ENTER, _) => K::Info,
            (CTRL, _, Some('Z')) => K::Undo, (CTRL, _, Some('C')) => K::Copy, (CTRL, _, Some('X')) => K::Cut, (CTRL, _, Some('V')) => K::Paste,
            (CTRL, _, Some('A')) => K::All, (CTRL, _, Some('J')) => K::Options, (CTRL, _, Some('Y')) => K::Look,
            _ => return self.other_key(vk, m, now, [ESC, HOME, END, APPS, F10]),
        };
        self.keys = true;
        if repeat { return true; }
        match k {
            K::Rename => if let [one] = &self.sel[..] { let p = one.clone(); self.start_rename(Some(&p), now); },
            K::Look => self.preview(None),
            K::Trash => self.some("trash", now),
            K::Again => { self.out.push(Do::Shade); self.reload(); }
            K::Open => { let l = self.chosen(); self.open(&l, now); }
            K::Folder => self.new_folder(now),
            K::Twice => self.some("duplicate", now),
            K::Info => self.asked(),
            K::Undo => if self.undo_waits() { self.say(BUSY, now); } else { self.simply("undo", vec![], now); },
            K::Copy => self.some("clip-copy", now),
            K::Cut => self.some("clip-cut", now),
            K::Paste => { let home = self.home(); self.work("clip-paste", vec![], Some(home), None, None, false, Then::Nothing, now); }
            K::All => { let l = in_order(&self.place); let end = l.last().cloned(); self.choose(l, end, true); }
            K::Options => self.out.push(Do::Options(false)), // the other way round, see there
        }
        true
    }
    fn other_key(&mut self, vk: u16, m: Mods, now: f64, [esc, home, end, apps, f10]: [u16; 5]) -> bool {
        let way = match vk { 0x25 => Some(Way::Left), 0x26 => Some(Way::Up), 0x27 => Some(Way::Right), 0x28 => Some(Way::Down), _ => None };
        if let Some(way) = way.filter(|_| !m.alt && !m.ctrl) {
            self.keys = true;
            let from = if self.sel.is_empty() { None } else { self.lead.clone().or_else(|| self.anchor.clone()) };
            let Some(to) = step(&self.place, from.as_deref(), way) else { return true };
            let mut set = if m.shift { self.sel.clone() } else { vec![] };
            if !has(&set, &to) { set.push(to.clone()); }
            self.choose(set, Some(to), true);
            return true;
        }
        if vk == home || vk == end {
            let l = in_order(&self.place);
            if let Some(p) = if vk == home { l.first() } else { l.last() } { self.choose(vec![p.clone()], Some(p.clone()), true); }
            return true;
        }
        if vk == esc {
            if self.carry.is_some() { self.let_go(); return true; }
            self.lasso = None;
            self.choose(vec![], None, true);
            return true;
        }
        if vk == apps || (vk == f10 && m.shift && !m.ctrl && !m.alt) {
            // Over the icon in the lead, or in the middle of the screen.
            let (mut x, mut y) = (200f64.min(self.w / 2.), 200f64.min(self.h / 2.));
            if let (Some(g), Some(s)) = (&self.g, self.lead.as_ref().and_then(|l| self.place.get(l))) { let r = g.rect(s); (x, y) = (r.x + r.w / 2., r.y + f64::from(g.icon + 6) / 2.); }
            self.context(x, y, now);
            return true;
        }
        false
    }
    /// A letter: typing a name finds it.
    pub fn text(&mut self, c: char, now: f64) {
        if c.is_control() { return; }
        self.keys = true;
        if !self.writes(now) { self.word.0.clear(); }
        self.word.0.push(c);
        self.word.1 = now;
        let rows = in_order(&self.place);
        let names: Vec<String> = rows.iter().map(|p| self.entry(p).map_or(String::new(), |e| shown_name(e).to_string())).collect();
        if let Some(i) = typed(&names, &self.word.0) { self.choose(vec![rows[i].clone()], Some(rows[i].clone()), true); }
    }
    /// The desktop has the keys now, or another window.
    pub fn front(&mut self, on: bool, now: f64) { self.away = !on; if on { self.awake = now; self.out.push(Do::AskBin); } }

    // ---------- news ----------
    pub fn folder_changed(&mut self) { if self.g.is_some() { self.reload(); } }
    pub fn changed(&mut self, s: Given, now: f64) {
        if self.g.is_none() { return; }
        let other = (&s.folders, &s.system, s.hidden) != (&self.st.folders, &self.st.system, self.st.hidden);
        self.st = Given { spots: vec![], sort: self.st.sort.clone(), icon: self.st.icon, ..s };
        if other { self.reload(); } else { self.draw(true, now); }
    }
    /// The ground under the widgets is another one.
    pub fn cover(&mut self, rects: Vec<Area>, now: f64) { self.rects = rects; if self.g.is_some() { self.draw(true, now); } }
    pub fn resized(&mut self, w: f64, h: f64, now: f64) { (self.w, self.h) = (w, h); if self.g.is_some() { self.draw(false, now); } }

    // ---------- time ----------
    pub fn due(&self) -> Option<f64> {
        [self.slow.as_ref().map(|s| s.0), self.saving, self.words.as_ref().map(|_| self.words_end), self.forget.map(|f| f.0), self.retry, self.before_end].into_iter().flatten().min_by(f64::total_cmp)
    }
    pub fn tick(&mut self, now: f64) {
        if self.words.is_some() && self.words_end <= now { self.words = None; }
        if let Some((_, id)) = self.forget.take_if(|f| f.0 <= now) { if self.from.as_ref().is_some_and(|f| f.id == id) { self.from = None; } }
        if self.before_end.take_if(|t| *t <= now).is_some() { self.before = None; } // the bars and the widgets have come
        if self.retry.take_if(|t| *t <= now).is_some() { self.reload(); }
        if let Some((_, p)) = self.slow.take_if(|s| s.0 <= now) { if self.sel == [p.clone()] && !self.away { self.start_rename(Some(&p), now); } }
        if self.saving.is_some_and(|t| t <= now) { self.flush(); }
    }
}
