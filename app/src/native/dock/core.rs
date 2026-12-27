//! What the dock does, without a window: ui/dock.js. Events go in, `out` says what has to be done, `frame` moves the icons. Times in ms.
use std::collections::HashMap;
use vt_draw::Image;
use vt_win::WindowInfo;

use super::{fan, geo::{Count, Geo, Wave, GROW}};
#[path = "names.rs"]
mod names;
use crate::{dock::DockItem, genie::Slot, mouse::CssRect, native::hud::moves::{curve, Move, USUAL}, settings::PinKind};

pub const APPS: &str = "all-apps";
pub const DATE: &str = "date";
pub const BIN: &str = "bin";
const HOVER_MS: f64 = 350.;
const NOTE_MS: f64 = 6000.;
const WAVE_MS: f64 = 100.;
const LAUNCH_MS: f64 = 8000.;
pub const HOP_MS: f64 = 640.;
const HOP: f64 = 22.;
pub const PUFF_MS: f64 = 340.;
/// A press on the dock can itself take the front away from an app.
const OWN_PRESS: f64 = 250.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind { App, Folder, Own }
/// DockItem, or one of the dock's own tiles.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry { pub id: String, pub name: String, pub target: String, pub kind: Kind, pub pinned: bool, pub windows: Vec<WindowInfo> }
impl From<DockItem> for Entry {
    fn from(d: DockItem) -> Entry { Entry { id: d.id, name: d.name, target: d.target, kind: if d.kind == PinKind::App { Kind::App } else { Kind::Folder }, pinned: d.pinned, windows: d.windows } }
}
fn own(id: &str, name: &str) -> Entry { Entry { id: id.into(), name: name.into(), target: String::new(), kind: Kind::Own, pinned: false, windows: vec![] } }

/// An icon that hops. `end`: when it comes down for good. `fall`: it did not start, so it comes down at once from there.
#[derive(Clone, Copy, Debug)]
pub struct Hop { from: f64, end: f64, fall: Option<(f64, f64)> }
impl Hop {
    /// How high, css px.
    pub fn at(&self, now: f64) -> f64 {
        if let Some((from, y)) = self.fall { return y * (1. - curve([0.42, 0., 1., 1.], ((now - from) / 90.) as f32) as f64); }
        if now >= self.end { return 0.; }
        let t = ((now - self.from).max(0.) / HOP_MS).fract() * 2.;
        HOP * if t < 1. { curve([0.2, 0.65, 0.45, 1.], t as f32) } else { 1. - curve([0.55, 0., 0.8, 0.35], t as f32 - 1.) } as f64
    }
    fn over(&self, now: f64) -> bool { self.fall.map_or(now >= self.end, |(from, _)| now >= from + 90.) }
}

pub struct Item {
    pub e: Entry,
    /// Where it is and where it goes; x is None before it has a place.
    pub x: Option<f64>, pub tx: f64, pub y: f64, pub ty: f64,
    /// An app without a window is starting.
    pub opening: bool, pub hop: Option<Hop>,
    /// Without motion the mark under it pulses, since then.
    pub pulse: Option<f64>,
    pub unread: usize,
    /// It is new in the row since then: it grows out of nothing.
    pub born: Option<f64>,
    pub dot: Move,
    /// Its folder is open: a tile with an arrow stands in its place.
    pub unfolded: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct View { pub pinned: Vec<String>, pub running: Vec<String>, pub folders: Vec<String> }
impl View {
    fn without(&self, id: &str) -> View { let f = |v: &[String]| v.iter().filter(|i| *i != id).cloned().collect(); View { pinned: f(&self.pinned), running: f(&self.running), folders: f(&self.folders) } }
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Group { Pinned, Running, Folders }
pub struct Drag { pub id: String, before: View, off: f64, y0: f64, group: Group, pub out: bool }
/// `was`: this press has closed something that belonged to the same icon.
pub struct Press { pub id: String, x: f64, y: f64, button: u8, was: bool }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What { Menu, Card, Windows, Stack, Fan, Note }
/// What is open above the dock: one at a time. rect: where it is, parts: where it takes the mouse.
pub struct Pop { pub what: What, pub id: String, pub x: f64, pub low: f64, pub held: bool, pub turn: u64, seen: Option<Vec<WindowInfo>>, pub rect: Option<CssRect>, pub parts: Vec<CssRect>, undo: Option<(Entry, Vec<String>)> }

/// The settings that count here.
#[derive(Clone, Debug, PartialEq)]
pub struct Set { pub size: f64, pub magnify: bool, pub still: bool, pub date: bool, pub bin: bool, pub finder: bool }
impl Default for Set { fn default() -> Set { Set { size: 54., magnify: true, still: false, date: true, bin: true, finder: true } } }

/// How a folder stands in the dock, and how it opens. The first of each is what counts without a choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice { Views, Shows }
impl Choice {
    /// The names in dock.json: those the page used.
    pub const fn key(self) -> &'static str { match self { Choice::Views => "stack-views", Choice::Shows => "stack-shows" } }
    pub const fn all(self) -> [&'static str; 2] { match self { Choice::Views => ["fan", "grid"], Choice::Shows => ["folder", "stack"] } }
}
pub type Choices = HashMap<String, HashMap<String, String>>;

/// Work for the rest of Mac_into_pc. What came of it comes back with `done`.
#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    Launch { id: String, target: String, name: String }, Finder { id: String }, OpenFile(String), Look(String),
    Window { hwnd: i64, action: &'static str }, Each { all: Vec<i64>, action: &'static str, text: &'static str },
    Pin { target: String, name: String, kind: Kind, x: f64 },
    /// Pinning adds at the end; the pin gets an id of its own then, and goes where `id` stands in `ids`.
    PinAt { e: Entry, ids: Vec<String> },
    Unpin { e: Entry, ids: Vec<String>, x: f64 }, Reorder(Vec<String>),
    Reveal { path: String, x: f64 }, Launchpad, Settings(&'static str), Today(f64),
    Files { files: Vec<String>, to: Drop },
}
/// Where dropped files go.
#[derive(Clone, Debug, PartialEq)]
pub enum Drop { Trash, With { target: String, name: String }, Into { path: String, copy: bool } }

#[derive(Clone, Debug, PartialEq)]
pub enum Order {
    /// The list of the dock, the bin, the notifications.
    Ask(u64), AskBin, AskNotes,
    /// All files of a folder, for the fan or the grid; the newest three, for its icon.
    Files { turn: u64, path: String }, Newest { id: String, path: String },
    /// The pictures of these windows; None: later.
    Peek(Vec<i64>),
    Slots(Vec<Slot>), Hot(Vec<CssRect>, CssRect), Do(Do),
    /// A menu opens; other lines for the one that is open; it closes.
    Menu(Vec<Line>), SetMenu(Vec<Line>), CloseMenu,
    /// Something opens above the dock, is filled anew, or closes. `swap`: another one takes its place at once.
    Open(u64), Fill(u64), Close { swap: bool },
    /// Remember how folders are shown.
    Save,
}
/// A line of a menu.
#[derive(Clone, Debug, PartialEq)]
pub enum Line { Rule, Head(&'static str), Row { text: String, mark: Mark, does: Pick }, Sub(&'static str, Vec<Line>) }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark { None, Room, Check, Low }
/// What was chosen in a menu or on a sheet.
#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    Do(Do), Show(Choice, &'static str), Unpin, Keep, AllWindows, List, Whole, Undo, Bin, Downloads,
    /// Close one window: from its picture, or from the list.
    Shut(i64), Finder,
}

/// What has to happen later. One of a kind waits at a time; Greet and Coming belong to a wish of the mouse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Job { Ask, AskBin, AskNotes, Slots, Greet, Prepare, Coming, Leave, Note, Landed, Midnight, Clock }

/// A window on the card: its picture, or why there is none.
#[derive(Clone)]
pub struct Win { pub w: WindowInfo, pub picture: Option<Image>, pub why: &'static str, pub busy: bool, pub answered: bool, pub failed: bool }

#[derive(Default)]
pub struct Dock {
    pub g: Geo, pub set: Set, pub items: Vec<Item>, pub view: View, pub finder: Option<String>, pub choices: Choices,
    list: Vec<Entry>, pub ready: bool, first: bool, stale: bool, grows: bool,
    pub now: f64, then: Option<f64>, framed: f64, runs: bool, q: f64, tk: f64, pub wave: Wave, pub l: f64, pub r: f64, pub cut: Option<f64>, tall: f64,
    pub hover: Option<String>, pub away: bool, pub drag: Option<Drag>, pub press: Option<Press>, pub tip: Option<(String, String)>,
    pub pop: Option<Pop>, turn: u64, greeted: Option<(String, bool)>, rising: bool, last: (f64, f64), shut: Option<(String, f64)>,
    pub wins: Vec<Win>, owner: String, shapes: HashMap<i64, f64>, coming: Option<(String, f64)>, stack: u64, stack_of: String, pub files: Vec<vt_files::Item>, pub files_ok: bool, pub note: String,
    notes: Vec<String>, pub bin: Option<u64>, looked: HashMap<String, f64>, jobs: Vec<(Job, f64)>, waits: HashMap<Job2, f64>, asked: f64, seq: u64, slots_at: f64, slots: Vec<Slot>, hot: Option<(Vec<CssRect>, CssRect)>,
    front: i64, down_at: f64, launches: Vec<(String, f64)>, pub puff: Option<(f64, f64, f64)>, pub dropping: Option<Option<String>>,
    pub out: Vec<Order>,
    /// The icons move, or something has to be drawn anew.
    pub kicked: bool,
}
type Job2 = &'static str;

pub fn is_explorer(target: &str) -> bool { let t = target.to_lowercase(); t == "explorer.exe" || t.ends_with("\\explorer.exe") || t.ends_with("/explorer.exe") || t.ends_with("microsoft.windows.explorer") }
fn is_downloads(e: &Entry) -> bool { let t = e.target.to_lowercase(); let t = t.strip_suffix(['\\', '/']).unwrap_or(&t); t.ends_with("\\downloads") || t.ends_with("/downloads") || e.name == "Downloads" }
/// A path of a file, which the Finder can show.
fn is_file(target: &str) -> bool { let b = target.as_bytes(); target.starts_with("\\\\") || (b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/')) }
fn name_of(target: &str) -> String { let t = target.to_lowercase(); t.strip_prefix("shell:appsfolder\\").map(String::from).unwrap_or(t) }
/// What the user is told: the words of Mac_into_pc when they are short enough.
pub fn why(e: &str, fallback: &str) -> String { let e = e.trim(); if !e.is_empty() && e.chars().count() <= 90 { e.into() } else { fallback.into() } }
fn has(r: &CssRect, x: f64, y: f64) -> bool { x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h }
/// "1,234"
pub fn figures(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() { if i > 0 && (s.len() - i).is_multiple_of(3) { out.push(','); } out.push(c); }
    out
}
pub fn badge(n: usize) -> String { if n > 99 { "99+".into() } else { n.to_string() } }

impl Dock {
    pub fn new() -> Dock { Dock { first: true, asked: -1e9, slots_at: -1e9, down_at: -1e9, framed: -1., ..Dock::default() } }
    pub fn item(&self, id: &str) -> Option<&Item> { self.items.iter().find(|i| i.e.id == id) }
    fn item_mut(&mut self, id: &str) -> Option<&mut Item> { self.items.iter_mut().find(|i| i.e.id == id) }
    pub fn grows(&self) -> bool { self.set.magnify && !self.set.still }
    fn tell(&mut self, o: Order) { self.out.push(o); }
    fn job(&mut self, j: Job, at: f64) { self.jobs.retain(|k| k.0 != j); self.jobs.push((j, at)); }
    fn waiting(&self, j: Job) -> bool { self.jobs.iter().any(|k| k.0 == j) }
    fn drop_job(&mut self, j: Job) { self.jobs.retain(|k| k.0 != j); }
    /// When `run` has to be called next.
    pub fn next(&self) -> Option<f64> { self.jobs.iter().map(|j| j.1).reduce(f64::min) }
    pub fn run(&mut self, now: f64) {
        self.now = now;
        let due: Vec<Job> = self.jobs.iter().filter(|j| j.1 <= now).map(|j| j.0).collect();
        self.jobs.retain(|j| j.1 > now);
        for j in due {
            match j {
                Job::Ask => self.ask(), Job::AskBin => self.tell(Order::AskBin), Job::AskNotes => self.tell(Order::AskNotes),
                Job::Slots => self.send_slots(),
                Job::Greet => if let Some((id, sure)) = self.greeted.take() { if self.hover.as_deref() == Some(&id) { self.greet(&id, sure); } },
                Job::Prepare => self.prepare(), Job::Coming => self.coming(),
                Job::Leave => if self.pop.as_ref().is_some_and(|p| p.what == What::Card && !p.held) { self.close(false); },
                Job::Note => if self.pop.as_ref().is_some_and(|p| p.what == What::Note) { self.close(false); },
                Job::Landed => self.over_time(), Job::Midnight => self.tick(),
                Job::Clock => { self.job(Job::Clock, now + 1000.); self.peek(); }
            }
        }
    }
    /// Commands that fail are tried again after 1, 2, 4 ... 30 s.
    fn later(&mut self, j: Job, key: Job2) {
        if self.waiting(j) { return; }
        let w = (self.waits.get(key).copied().unwrap_or(0.5) * 2.).min(30.);
        self.waits.insert(key, w);
        self.job(j, self.now + w * 1000.);
    }

    // ---------- the list ----------
    /// One question per 100 ms at most; an answer that a newer one or a drop has overtaken is ignored.
    pub fn refresh(&mut self) { if !self.waiting(Job::Ask) { self.job(Job::Ask, self.now.max(self.asked + 100.)); } }
    fn ask(&mut self) { self.drop_job(Job::Ask); self.asked = self.now; self.seq += 1; self.tell(Order::Ask(self.seq)); }
    pub fn heard(&mut self, turn: u64, got: Result<Vec<DockItem>, String>, now: f64) {
        self.now = now;
        let got = match got {
            Ok(l) => { self.waits.remove("items"); l.into_iter().map(Entry::from).collect() }
            Err(_) => {
                self.later(Job::Ask, "items");
                if turn != self.seq || self.ready { return; }
                // Nothing drawn yet: the Finder and the dock's own tiles stand there until it works.
                vec![Entry { id: "finder".into(), name: "Finder".into(), target: "C:\\Windows\\explorer.exe".into(), kind: Kind::App, pinned: true, windows: vec![] }]
            }
        };
        if turn != self.seq { return; }
        self.ready = true;
        if self.drag.is_some() { self.stale = true; return; }
        self.list = got;
        self.show();
    }
    /// Puts the list and the dock's own tiles on the dock.
    pub fn show(&mut self) {
        self.tick();
        let mut all = vec![own(APPS, "Apps")];
        if self.set.date { all.push(own(DATE, "Calendar")); }
        if self.set.bin { all.push(own(BIN, "Trash")); }
        let front = self.list.iter().position(|d| d.kind == Kind::App && is_explorer(&d.target));
        if let Some(i) = front { self.list[i].name = "Finder".into(); }
        self.finder = front.map(|i| self.list[i].id.clone());
        all.extend(self.list.iter().cloned());
        let gone: Vec<String> = self.items.iter().filter(|i| !all.iter().any(|e| e.id == i.e.id)).map(|i| i.e.id.clone()).collect();
        for id in gone { self.remove(&id); }
        let born = (!self.first).then_some(self.now).filter(|_| !self.set.still);
        for e in all {
            let runs = !e.windows.is_empty();
            let dot = Move::at(if runs { 1. } else { 0. });
            match self.item_mut(&e.id) { Some(i) => i.e = e.clone(), None => self.items.push(Item { e: e.clone(), x: None, tx: 0., y: 0., ty: 0., opening: false, hop: None, pulse: None, unread: 0, born, dot, unfolded: false }) }
            let now = self.now;
            let Some(i) = self.item_mut(&e.id) else { continue };
            i.dot.go(if runs { 1. } else { 0. }, now, 160., USUAL);
            if runs { self.landed(&e.id, false); }
        }
        if self.set.bin && self.bin.is_none() { self.tell(Order::AskBin); }
        let ids = |f: &dyn Fn(&Entry) -> bool| self.list.iter().filter(|d| Some(&d.id) != self.finder.as_ref() && f(d)).map(|d| d.id.clone()).collect();
        self.view = View { pinned: ids(&|d| d.pinned && d.kind != Kind::Folder), running: ids(&|d| !d.pinned), folders: ids(&|d| d.pinned && d.kind == Kind::Folder) };
        self.layout();
        self.badges();
        self.look_at_folders();
        self.repop();
    }
    fn remove(&mut self, id: &str) {
        if self.hover.as_deref() == Some(id) { self.hover = None; }
        if self.tip.as_ref().is_some_and(|t| t.0 == id) { self.tip = None; }
        self.items.retain(|i| i.e.id != id);
        self.looked.remove(id);
    }
    /// From left to right.
    pub fn line(&self) -> Vec<&Item> { self.ids().iter().filter_map(|id| self.item(id)).collect() }
    fn ids(&self) -> Vec<String> {
        let v = &self.view;
        let some = |id: &str| self.item(id).map(|_| id.to_string());
        self.finder.iter().filter_map(|f| some(f)).chain([APPS, DATE].iter().filter_map(|i| some(i)))
            .chain(v.pinned.iter().chain(&v.running).chain(&v.folders).filter_map(|i| some(i))).chain(some(BIN)).collect()
    }
    /// The pins as Mac_into_pc keeps them: Finder first.
    fn order(&self, v: &View) -> Vec<String> { self.finder.iter().chain(&v.pinned).chain(&v.folders).cloned().collect() }

    /// The room, or how large a css px is, has changed.
    pub fn place(&mut self, w: f64, h: f64, k: f64, now: f64) {
        self.now = now;
        if (self.g.w, self.g.h, self.g.k) == (w, h, k) { return; }
        if self.drag.is_some() { self.cancel(); }
        self.close(false);
        (self.g.w, self.g.h, self.g.k) = (w, h, k);
        self.layout();
    }
    pub fn layout(&mut self) {
        if self.g.w <= 0. || self.items.is_empty() { return; }
        let there = |v: &[String]| v.iter().filter(|i| self.item(i).is_some()).count();
        let one = |id: &str| usize::from(self.item(id).is_some());
        let n = Count { own: self.finder.as_deref().map_or(0, one) + one(APPS) + one(DATE), pinned: there(&self.view.pinned), running: there(&self.view.running), right: there(&self.view.folders) + one(BIN) };
        self.grows = self.grows();
        let places = self.g.lay(n, self.set.size, self.grows);
        let ids = self.ids();
        for (id, tx) in ids.iter().zip(places) { if let Some(i) = self.item_mut(id) { i.tx = tx; i.x.get_or_insert(tx); } }
        self.cut = self.g.cut.map(|c| self.cut.unwrap_or(c));
        if self.first { self.first = false; (self.l, self.r) = (self.g.tl, self.g.tr); }
        self.slots();
        self.kick();
    }
    // Where the windows of an app pour into: at most every 200 ms, and only when something is different.
    fn slots(&mut self) { if !self.waiting(Job::Slots) { self.job(Job::Slots, self.now.max(self.slots_at + 200.)); } }
    fn send_slots(&mut self) {
        self.slots_at = self.now;
        let g = &self.g;
        let all: Vec<Slot> = self.line().iter().filter(|i| i.e.kind == Kind::App).map(|i| Slot { hwnds: i.e.windows.iter().map(|w| w.hwnd).collect(), x: i.tx - g.s / 2., y: g.top, w: g.s, h: g.s }).collect();
        if all != self.slots { self.slots = all.clone(); self.tell(Order::Slots(all)); }
    }

    // ---------- the loop ----------
    pub fn kick(&mut self) { if !self.runs { self.then = None; } self.kicked = true; }
    /// Moves everything to where it is at `now`. True: something still moves. Twice with the same time: the same picture.
    pub fn frame(&mut self, now: f64) -> bool {
        if now == self.framed { return self.runs; }
        (self.now, self.framed, self.kicked) = (now, now, false);
        let ms = self.then.map_or(16., |t| (now - t).clamp(0., 50.));
        self.then = Some(now);
        let still = self.set.still;
        let f = if still { 1. } else { 1. - (-ms / 50.).exp() };
        let mut busy = false;
        let mut go = |a: f64, b: f64| if (b - a).abs() < 0.2 { b } else { busy = true; a + (b - a) * f };
        if self.q != self.tk {
            self.q = if still { self.tk } else { (self.q + (self.tk - self.q).signum() * ms / WAVE_MS).clamp(0., 1.) };
            self.wave.k = self.q * self.q * (3. - 2. * self.q);
        }
        self.l = go(self.l, self.g.tl); self.r = go(self.r, self.g.tr);
        let held = self.drag.as_ref().map(|d| d.id.clone());
        let mut tall: f64 = 1.;
        for i in &mut self.items {
            if held.as_ref() == Some(&i.e.id) { continue; }
            let x = go(i.x.unwrap_or(i.tx), i.tx);
            i.x = Some(x); i.y = go(i.y, i.ty);
            tall = tall.max(self.wave.scale(&self.g, x));
        }
        if let (Some(c), Some(to)) = (self.cut, self.g.cut) { self.cut = Some(go(c, to)); }
        busy |= self.q != self.tk;
        for i in &mut self.items {
            if i.hop.is_some_and(|h| h.over(now)) { i.hop = None; }
            if i.born.is_some_and(|b| now >= b + 260.) { i.born = None; }
            busy |= i.hop.is_some() || i.born.is_some() || i.dot.runs(now) || i.pulse.is_some();
        }
        if self.puff.is_some_and(|p| now >= p.2 + PUFF_MS) { self.puff = None; }
        self.runs = busy || self.puff.is_some();
        if !self.runs { self.then = None; }
        self.tell_hot(tall);
        self.runs
    }
    pub fn still(&self) -> bool { !self.runs && !self.kicked }
    /// The plate as it is drawn now.
    pub fn plate(&self) -> (f64, f64) { (self.g.snap(self.wave.shift(&self.g, self.l)), self.g.snap(self.wave.shift(&self.g, self.r))) }
    /// Where the mouse is taken. With it goes the plate at rest, also while the dock is away: a window behind it is looked for there.
    fn tell_hot(&mut self, tall: f64) {
        self.tall = tall;
        let (g, mut all) = (&self.g, vec![]);
        if g.w <= 0. || !self.ready { return; }
        if !self.away {
            all.push(g.hot(self.wave.shift(g, self.l), self.wave.shift(g, self.r), tall));
            if let Some(p) = &self.pop {
                all.extend_from_slice(&p.parts);
                if let (What::Card, Some(r)) = (p.what, &p.rect) { all.push(self.bridge(r)); }
                // A menu closes by itself; it counts so that the dock stays.
                if p.what == What::Menu && p.parts.is_empty() { all.push(CssRect { x: 0., y: -10., w: 1., h: 1. }); }
            }
            if self.drag.is_some() { all.push(CssRect { x: 0., y: 0., w: g.w, h: g.h }); }
        }
        let near = |a: &CssRect, b: &CssRect| (a.x - b.x).abs() <= 1. && (a.y - b.y).abs() <= 1. && (a.x + a.w - b.x - b.w).abs() <= 1. && (a.y + a.h - b.y - b.h).abs() <= 1.;
        let rest = g.plate_rect();
        if self.hot.as_ref().is_some_and(|(h, r)| *r == rest && h.len() == all.len() && h.iter().zip(&all).all(|(a, b)| near(a, b))) { return; }
        self.hot = Some((all.clone(), rest));
        self.tell(Order::Hot(all, rest));
    }
    /// The part of it that is the dock itself.
    pub fn hot_now(&self) -> CssRect { self.g.hot(self.wave.shift(&self.g, self.l), self.wave.shift(&self.g, self.r), self.tall.max(1.)) }
    /// The way from the dock up to the card that is open: the mouse is taken there too.
    pub fn way_up(&self) -> Option<CssRect> { self.pop.as_ref().filter(|p| p.what == What::Card).and_then(|p| p.rect).map(|r| self.bridge(&r)) }
    /// The way between window pictures and the dock.
    fn bridge(&self, r: &CssRect) -> CssRect { CssRect { x: r.x, y: r.y + r.h, w: r.w, h: (self.g.h - self.g.edge - self.g.plate - r.y - r.h).ceil() } }

    // ---------- the name above an icon ----------
    fn show_tip(&mut self, id: &str, text: Option<&str>) {
        let Some(name) = self.item(id).map(|i| text.unwrap_or(&i.e.name).to_string()) else { return };
        self.tip = Some((id.into(), name));
        self.kick();
    }
    fn hide_tip(&mut self) { if self.tip.take().is_some() { self.kick(); } }
    /// Its middle and its lower edge, for a name that is so wide.
    pub fn tip_at(&self, id: &str, wide: f64) -> Option<(f64, f64)> {
        let (i, g) = (self.item(id)?, &self.g);
        let held = self.drag.as_ref().is_some_and(|d| d.id == id);
        let x = i.x.unwrap_or(i.tx);
        let x = if held { x } else { self.wave.shift(g, x) }.clamp(wide / 2. + 8., (g.w - wide / 2. - 8.).max(wide / 2. + 8.));
        let y = g.h - g.edge - g.low - if held { g.s - i.y } else { (g.s + g.over).max(g.s * (1. + GROW * self.tk)) } - 8.;
        Some((x, y.max(32.)))
    }

    // ---------- the mouse ----------
    /// The point under the pointer never moves, so what is under it can be told from the rest places.
    pub fn under(&self, x: f64) -> Option<String> {
        self.line().iter().map(|i| ((i.tx - x).abs(), i)).filter(|(e, _)| *e < self.g.pitch / 2. + 3.).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, i)| i.e.id.clone())
    }
    pub fn on_shelf(&self, x: f64, y: f64) -> bool {
        let g = &self.g;
        !self.away && x >= self.wave.shift(g, self.l) && x <= self.wave.shift(g, self.r) && y <= g.h && y >= g.h - g.edge - g.low - (g.s + g.over).max(g.s * (1. + GROW * self.wave.k))
    }
    /// A note and window pictures that came by hovering leave the dock usable; menus and stacks do not.
    pub fn blocks(&self) -> bool { self.pop.as_ref().is_some_and(|p| p.what != What::Note && (p.what != What::Card || p.held)) }
    fn rest(&mut self) {
        self.tk = 0.; self.hover = None;
        self.unwish(); self.hide_tip(); self.kick();
    }
    /// The card the mouse was waiting for is not wanted any more.
    fn unwish(&mut self) { (self.greeted, self.coming) = (None, None); for j in [Job::Greet, Job::Prepare, Job::Coming] { self.drop_job(j); } }
    fn point(&mut self, x: f64, y: f64) {
        let inside = self.on_shelf(x, y) && !self.blocks() && self.drag.is_none();
        let it = if inside { self.under(x) } else { None };
        self.tk = if inside && self.grows() { 1. } else { 0. };
        if inside { if self.hover.is_none() { self.look_at_folders(); } self.wave.p = x; }
        let on_card = self.pop.as_ref().filter(|p| p.what == What::Card).and_then(|p| p.rect).is_some_and(|r| has(&r, x, y) || has(&self.bridge(&r), x, y));
        self.mind(inside || on_card);
        if it != self.hover {
            self.hover = it.clone();
            match it { Some(id) => self.greet(&id, false), None => { self.unwish(); self.hide_tip(); } }
        }
        if inside || self.wave.k != self.tk { self.kick(); }
    }
    pub fn leave(&mut self, now: f64) { self.now = now; if self.drag.is_none() { self.rest(); self.mind(false); } }
    /// buttons: the left one is down.
    pub fn moved(&mut self, x: f64, y: f64, now: f64) {
        self.now = now;
        if let Some(p) = &self.press {
            let free = self.item(&p.id).is_some_and(|i| i.e.kind != Kind::Own) && self.finder.as_ref() != Some(&p.id);
            if self.drag.is_none() && p.button == 0 && free && (x - p.x).hypot(y - p.y) >= 6. { self.lift(); }
        }
        if self.drag.is_some() { return self.pull(x, y); }
        self.rising = self.last.1 - y > (x - self.last.0).abs() * 0.12;
        self.last = (x, y);
        self.point(x, y);
    }
    /// A button went down on the dock itself.
    pub fn down(&mut self, x: f64, y: f64, button: u8, now: f64) {
        (self.now, self.down_at) = (now, now);
        // A menu may have closed itself for this very press.
        let mut was = self.shut.take().filter(|s| now - s.1 < OWN_PRESS).map(|s| s.0);
        if self.blocks() { was = self.pop.as_ref().map(|p| p.id.clone()); self.close(false); }
        if button > 1 || !self.on_shelf(x, y) { return; }
        self.point(x, y);
        let Some(id) = self.under(x) else { return };
        self.unwish();
        // Its name goes with the press: a menu or a sheet may come where it is.
        self.hide_tip();
        self.press = Some(Press { was: was.as_ref() == Some(&id), id, x, y, button });
        self.kick();
    }
    pub fn up(&mut self, x: f64, y: f64, button: u8, ctrl: bool, now: f64) {
        self.now = now;
        if button == 2 { return self.context(x, y); }
        if self.drag.is_some() { return self.land(); }
        let Some(p) = self.press.take() else { return };
        self.kick();
        if self.item(&p.id).is_none() || !self.on_shelf(x, y) || self.under(x).as_ref() != Some(&p.id) { return; }
        if p.was && button == 0 { return; } // the second click on an open sheet's icon only closes it
        self.act(&p.id, button == 1 || ctrl);
    }
    /// With the left button.
    pub fn holds(&self) -> bool { self.drag.is_some() || self.press.as_ref().is_some_and(|p| p.button == 0) }
    /// The mouse is held by somebody else now.
    pub fn lost(&mut self, now: f64) {
        self.now = now;
        if self.drag.is_some() { self.cancel(); }
        if self.press.take().is_some() { self.kick(); }
    }
    fn context(&mut self, x: f64, y: f64) {
        if self.drag.is_some() || !self.on_shelf(x, y) { return; }
        match self.under(x) { Some(id) if id != APPS && id != DATE => self.menu(&id), _ => self.plate_menu(x) } // beside the icons or on the line
    }

    // ---------- dragging ----------
    fn lift(&mut self) {
        let Some(p) = self.press.take() else { return };
        let Some(i) = self.item(&p.id) else { return };
        let x = i.x.unwrap_or(i.tx);
        let (s, seen) = (self.wave.scale(&self.g, x), self.wave.shift(&self.g, x));
        let group = if !i.e.pinned { Group::Running } else if i.e.kind == Kind::Folder { Group::Folders } else { Group::Pinned };
        self.close(false);
        self.drag = Some(Drag { id: p.id.clone(), before: self.view.clone(), off: (p.x - seen) / s, y0: p.y, group, out: false });
        self.rest();
        if let Some(i) = self.item_mut(&p.id) { i.x = Some(seen); i.hop = None; }
    }
    fn pull(&mut self, px: f64, py: f64) {
        let Some(d) = self.drag.take() else { return };
        let g = self.g.clone();
        let x = (px - d.off).clamp(g.s / 2., g.w - g.s / 2.);
        let pinned = self.item(&d.id).is_some_and(|i| i.e.pinned);
        if let Some(i) = self.item_mut(&d.id) { i.x = Some(x); i.y = (py - d.y0).min(6.); }
        let out = pinned && g.h - g.edge - g.plate - py > 90.;
        let others = d.before.without(&d.id);
        // The slots stand still while the others move, so this cannot flicker.
        let slot = |anchor: f64, ids: &[String]| { let i = super::geo::round((x - anchor) / g.pitch).clamp(0., ids.len() as f64) as usize; let mut v = ids.to_vec(); v.insert(i, d.id.clone()); v };
        let next = if out { others } else {
            match d.group {
                Group::Folders if !self.view.folders.is_empty() => { let at = self.item(&self.view.folders[0]).map_or(x, |i| i.tx); View { folders: slot(at, &others.folders), ..others } }
                Group::Pinned => View { pinned: slot(g.first, &others.pinned), ..others },
                Group::Running if x < g.zone => View { pinned: slot(g.first, &others.pinned), ..others },
                _ => d.before.clone(),
            }
        };
        if out { self.show_tip(&d.id, Some("Remove")); } else { self.hide_tip(); }
        self.drag = Some(Drag { out, ..d });
        if next != self.view { self.view = next; self.layout(); } else { self.kick(); }
    }
    fn settle(&mut self) -> Option<Drag> {
        let d = self.drag.take()?;
        if let Some(i) = self.item_mut(&d.id) { i.ty = 0.; }
        self.hide_tip(); self.kick();
        if std::mem::take(&mut self.stale) { self.refresh(); }
        Some(d)
    }
    pub fn cancel(&mut self) { if let Some(d) = self.settle() { self.view = d.before; self.layout(); } }
    fn land(&mut self) {
        let now = self.view.clone();
        let Some(d) = self.settle() else { return };
        let (ids, old) = (self.order(&now), self.order(&d.before));
        let Some(i) = self.item(&d.id) else { return };
        let (e, x, y) = (i.e.clone(), i.x.unwrap_or(i.tx), i.y);
        if d.out {
            self.seq += 1; // what was asked before counts no more
            if !self.set.still { self.puff = Some((x, self.g.h - self.g.edge - self.g.low - self.g.s / 2. + y, self.now)); }
            self.remove(&d.id);
            self.layout();
            return self.tell(Order::Do(Do::Unpin { e, ids: old, x }));
        }
        if !e.pinned {
            if !now.pinned.contains(&e.id) { return; }
            self.seq += 1;
            return self.tell(Order::Do(Do::PinAt { e, ids }));
        }
        if ids != old { self.seq += 1; self.tell(Order::Do(Do::Reorder(ids))); }
    }

    // ---------- files from outside ----------
    /// Files are held over the dock: the icon that would take them.
    pub fn over(&mut self, x: f64, y: f64, files: &[String], now: f64) -> bool {
        self.now = now;
        let id = if self.on_shelf(x, y) { self.under(x) } else { None }.filter(|id| self.goal(id, files, false).is_some());
        let takes = id.is_some();
        if self.dropping.as_ref() != Some(&id) {
            match &id { Some(i) => self.show_tip(&i.clone(), None), None => self.hide_tip() }
            self.dropping = Some(id);
            self.kick();
        }
        takes
    }
    pub fn over_end(&mut self, now: f64) { self.now = now; if self.dropping.take().is_some() { self.hide_tip(); self.kick(); } }
    /// Where files go that are let go over this icon. None: it takes none.
    pub fn goal(&self, id: &str, files: &[String], copy: bool) -> Option<Drop> {
        if files.is_empty() { return None; }
        if id == BIN { return (!copy).then_some(Drop::Trash); } // whoever only lets us copy keeps the file
        let e = &self.item(id)?.e;
        // Into itself, or where it lies already.
        let inside = |path: &str| { let p = path.trim_end_matches('\\').to_lowercase(); files.iter().any(|f| { let f = f.to_lowercase(); p == f || p.starts_with(&(f.clone() + "\\")) || std::path::Path::new(&f).parent().is_some_and(|d| d.to_string_lossy().trim_end_matches('\\') == p) }) };
        match e.kind {
            Kind::Folder => (!inside(&e.target)).then(|| Drop::Into { path: e.target.clone(), copy }),
            Kind::App if self.finder.as_deref() == Some(id) || e.target.is_empty() || !is_file(&e.target) => None,
            Kind::App => Some(Drop::With { target: e.target.clone(), name: e.name.clone() }),
            Kind::Own => None,
        }
    }
    pub fn dropped(&mut self, x: f64, y: f64, files: Vec<String>, copy: bool, now: f64) {
        self.over_end(now);
        let to = if self.on_shelf(x, y) { self.under(x) } else { None }.and_then(|id| self.goal(&id, &files, copy));
        if let Some(to) = to { self.tell(Order::Do(Do::Files { files, to })); }
    }

    // ---------- what a click does ----------
    fn act(&mut self, id: &str, fresh: bool) {
        let Some(e) = self.item(id).map(|i| i.e.clone()) else { return };
        let ours = self.finder.as_deref() == Some(id) && self.set.finder;
        let many = e.kind == Kind::App && !fresh && e.windows.len() > 1 && !ours;
        self.unwish();
        if self.pop.as_ref().is_some_and(|p| p.what != What::Note) && !many { self.close(false); }
        match id {
            APPS => return self.tell(Order::Do(Do::Launchpad)),
            DATE => {
                self.hide_tip();
                let x = super::geo::round((self.item(id).map_or(0., |i| i.tx) - 176.).clamp(8., (self.g.w - 360.).max(8.)));
                return self.tell(Order::Do(Do::Today(x)));
            }
            BIN => return self.launch(id, "shell:RecycleBinFolder"),
            _ => {}
        }
        if e.kind == Kind::Folder { return self.open_folder(id); }
        if ours { return self.finder_window(id, fresh); }
        if fresh || e.windows.is_empty() { return self.launch(id, &e.target); }
        if many { return self.open_card(id, true); } // which one? the card stays until something is chosen
        self.tell(Order::Do(Do::Window { hwnd: e.windows[0].hwnd, action: "toggle" }));
    }
    /// A click brings the Finder window that was used last, else it opens one. Windows of Explorer are in the list above the icon.
    fn finder_window(&mut self, id: &str, fresh: bool) {
        let w = self.item(id).and_then(|i| { let ours = || i.e.windows.iter().filter(|w| w.aumid == vt_win::FINDER_ID); ours().find(|w| !w.minimized).or_else(|| ours().next()).map(|w| w.hwnd) });
        if let Some(hwnd) = w.filter(|_| !fresh) { return self.tell(Order::Do(Do::Window { hwnd, action: "focus" })); }
        self.opening(id);
        self.tell(Order::Do(Do::Finder { id: id.into() }));
    }
    fn launch(&mut self, id: &str, target: &str) {
        let Some(e) = self.item(id).map(|i| i.e.clone()) else { return };
        if e.kind == Kind::App { self.opening(id); } // the icon answers at once, long before the program does
        self.tell(Order::Do(Do::Launch { id: id.into(), target: target.into(), name: e.name }));
    }
    /// An app without a window is starting: its icon hops until the first one is there, 8 s at most. A second click does not begin anew.
    fn opening(&mut self, id: &str) {
        self.hide_tip();
        let (now, still) = (self.now, self.set.still);
        let Some(i) = self.item_mut(id).filter(|i| !i.opening && i.e.windows.is_empty()) else { return };
        i.opening = true;
        if still { i.pulse = Some(now); } else { i.hop = Some(Hop { from: now, end: now + (LAUNCH_MS / HOP_MS).floor() * HOP_MS, fall: None }); }
        self.launches.retain(|l| l.0 != id);
        self.launches.push((id.into(), now + LAUNCH_MS));
        let first = self.launches.iter().map(|l| l.1).fold(f64::MAX, f64::min);
        self.job(Job::Landed, first);
        self.kick();
    }
    fn over_time(&mut self) {
        let now = self.now;
        for (id, _) in self.launches.iter().filter(|l| l.1 <= now).cloned().collect::<Vec<_>>() { self.landed(&id, false); }
        if let Some(first) = self.launches.iter().map(|l| l.1).reduce(f64::min) { self.job(Job::Landed, first); }
    }
    /// Its window is there, or the time is over: it comes down from the hop it is in, not in the middle of it. failed: down at once.
    fn landed(&mut self, id: &str, failed: bool) {
        let now = self.now;
        self.launches.retain(|l| l.0 != id);
        let Some(i) = self.item_mut(id).filter(|i| i.opening) else { return };
        i.opening = false; i.pulse = None;
        if let Some(h) = &mut i.hop {
            if failed { h.fall = Some((now, h.at(now))); } else { h.end = h.end.min(h.from + (((now - h.from) / HOP_MS).floor() + 1.) * HOP_MS); }
        }
        self.kick();
    }
    /// The user wants less motion, or more again, while something hops.
    pub fn still_changed(&mut self, now: f64) {
        self.now = now;
        let still = self.set.still;
        for i in self.items.iter_mut().filter(|i| i.opening) { (i.hop, i.pulse) = if still { (None, Some(now)) } else { (Some(Hop { from: now, end: now + 12. * HOP_MS, fall: None }), None) }; }
        self.layout();
    }
    /// What came of an order.
    pub fn done(&mut self, d: Do, r: Result<(), String>, now: f64) {
        self.now = now;
        let middle = self.g.w / 2.;
        match (d, r) {
            (Do::Launch { id, name, .. }, Err(e)) => { let x = self.item(&id).map_or(middle, |i| i.tx); self.landed(&id, true); self.say(&why(&e, &format!("{name} did not open.")), x, None); }
            (Do::Finder { id }, Err(e)) => { let x = self.item(&id).map_or(middle, |i| i.tx); self.landed(&id, true); self.say(&why(&e, "The Finder did not open."), x, None); }
            (Do::OpenFile(_), Err(e)) => self.say(&why(&e, "That file did not open."), middle, None),
            (Do::Reveal { x, .. }, Err(e)) => self.say(&why(&e, "That file is no longer there."), x, None),
            (Do::Files { to, .. }, Err(e)) if !e.is_empty() => { // empty: the user said no
                let text = match &to { Drop::Trash => "That did not go to the Trash.".into(), Drop::With { name, .. } => format!("{name} did not open that."), Drop::Into { .. } => "That did not go to the folder.".into() };
                self.say(&why(&e, &text), middle, None);
            }
            (Do::Each { text, .. }, r) => { if let Err(e) = r { self.say(&why(&e, text), middle, None); } self.refresh(); }
            (Do::Window { hwnd, action: "close" }, r) => match r { Ok(()) => self.refresh(), Err(_) => { if let Some(w) = self.wins.iter_mut().find(|w| w.w.hwnd == hwnd) { w.failed = true; } self.fill(); } },
            (Do::Pin { x, .. }, r) => { if let Err(e) = r { self.say(&why(&e, "It was not added to the Dock."), x, None); } self.refresh(); }
            (Do::PinAt { .. }, r) => { if let Err(e) = r { self.say(&why(&e, "It was not added to the Dock."), middle, None); } self.refresh(); }
            (Do::Unpin { x, .. }, Err(e)) => { self.refresh(); self.say(&why(&e, "It was not removed from the Dock."), x, None); }
            (Do::Unpin { e, ids, x }, Ok(())) => { self.refresh(); self.say("Removed from the Dock.", x, Some((e, ids))); }
            (Do::Reorder(_), _) => self.refresh(),
            _ => {}
        }
    }

    // ---------- what is open above ----------
    fn open(&mut self, what: What, id: &str, x: f64, low: f64, held: bool) {
        self.close(true);
        self.turn += 1;
        let seen = matches!(what, What::Menu | What::Card | What::Windows).then(|| self.item(id).map(|i| i.e.windows.clone())).flatten();
        self.pop = Some(Pop { what, id: id.into(), x, low, held, turn: self.turn, seen, rect: None, parts: vec![], undo: None });
        self.kick();
    }
    /// swap: another one opens at once in its place.
    pub fn close(&mut self, swap: bool) {
        let Some(p) = self.pop.take() else { return };
        for j in [Job::Note, Job::Clock, Job::Leave] { self.drop_job(j); }
        if let Some(i) = self.item_mut(&p.id) { i.unfolded = false; }
        self.tell(if p.what == What::Menu { Order::CloseMenu } else { Order::Close { swap } });
        if p.what == What::Card && !swap { self.wins.clear(); self.owner.clear(); }
        if matches!(p.what, What::Stack | What::Fan) { self.files = vec![]; }
        self.kick();
    }
    /// Where the sheet has come to stand, and where in it the mouse finds something.
    pub fn placed(&mut self, turn: u64, rect: CssRect, parts: Vec<CssRect>, now: f64) {
        self.now = now;
        if let Some(p) = self.pop.as_mut().filter(|p| p.turn == turn) { p.rect = Some(rect); p.parts = parts; let t = self.tall; self.tell_hot(t); }
    }
    /// A menu has closed by itself.
    pub fn menu_closed(&mut self, turn: u64, now: f64) {
        self.now = now;
        if let Some(p) = self.pop.take_if(|p| p.what == What::Menu && p.turn == turn) { self.shut = Some((p.id, now)); self.kick(); let t = self.tall; self.tell_hot(t); }
    }
    fn fill(&mut self) { if let Some(t) = self.pop.as_ref().filter(|p| p.what != What::Menu).map(|p| p.turn) { self.tell(Order::Fill(t)); } }
    /// One plain line above the dock for 6 s, with a way back when there is one.
    pub fn say(&mut self, text: &str, x: f64, undo: Option<(Entry, Vec<String>)>) {
        self.open(What::Note, "", x, self.g.above(self.grows()) + 34., false);
        self.note = text.into();
        if let Some(p) = &mut self.pop { p.undo = undo; }
        self.job(Job::Note, self.now + NOTE_MS);
        self.tell(Order::Open(self.turn));
    }
    pub fn can_undo(&self) -> bool { self.pop.as_ref().is_some_and(|p| p.undo.is_some()) }
    /// The windows changed while something about them was open.
    fn repop(&mut self) {
        let Some(p) = self.pop.as_ref().filter(|p| p.seen.is_some()) else { return };
        let (id, what) = (p.id.clone(), p.what);
        let Some(w) = self.item(&id).map(|i| (i.e.windows.clone(), i.tx)).filter(|w| what == What::Menu || !w.0.is_empty()) else { return self.close(false) };
        if p.seen.as_ref() == Some(&w.0) { return; }
        if let Some(p) = &mut self.pop { p.seen = Some(w.0); p.x = w.1; }
        match what {
            What::Menu => if let Some((_, lines)) = self.menu_lines(&id) { self.tell(Order::SetMenu(lines)); },
            What::Card => { self.take_wins(&id); self.peek(); self.fill(); }
            _ => self.fill(),
        }
    }

    // ---------- window pictures ----------
    /// The mouse came to an icon.
    fn greet(&mut self, id: &str, sure: bool) {
        self.unwish();
        let runs = self.item(id).is_some_and(|i| !i.e.windows.is_empty());
        if let Some(p) = self.pop.as_ref().filter(|p| p.what == What::Card) {
            if p.id == id { return; }
            // On its way up to the card the mouse crosses other icons: they wait a moment. Sideways the next app takes over at once.
            if !sure && (self.rising || !runs) { self.greeted = Some((id.into(), true)); return self.job(Job::Greet, self.now + 160.); }
            if runs { return self.open_card(id, false); }
            self.close(false);
        }
        self.show_tip(id, None);
        // The pictures are asked for a little earlier, so that the card opens with them.
        if runs && self.pop.is_none() { self.job(Job::Prepare, self.now + HOVER_MS - 100.); }
    }
    fn prepare(&mut self) {
        let Some(id) = self.hover.clone() else { return };
        self.take_wins(&id);
        self.peek();
        self.hide_tip(); // the card comes where it stands
        self.coming = Some((id, self.now));
        self.job(Job::Coming, self.now + 100.);
    }
    /// The card opens 100 ms after its pictures were asked for, or when they have come, 350 ms at the latest.
    fn coming(&mut self) {
        let Some((id, since)) = self.coming.clone() else { return };
        if self.now < since + 100. { return; }
        if self.now < since + 350. && !self.wins.iter().all(|w| w.answered || w.w.minimized) { return self.job(Job::Coming, since + 350.); }
        self.coming = None;
        let there = self.item(&id).is_some_and(|i| !i.e.windows.is_empty());
        if self.hover.as_ref() == Some(&id) && there && self.pop.is_none() && self.drag.is_none() && self.press.is_none() && !self.away { self.open_card(&id, false); }
    }
    fn open_card(&mut self, id: &str, held: bool) {
        self.unwish(); self.drop_job(Job::Leave); self.hide_tip();
        let x = self.item(id).map_or(0., |i| i.tx);
        self.open(What::Card, id, x, self.g.above(self.grows()), held);
        self.take_wins(id);
        self.peek();
        self.job(Job::Clock, self.now + 1000.);
        self.tell(Order::Open(self.turn));
    }
    /// How many window pictures have room beside each other.
    pub fn room(&self) -> usize { (((self.g.w - 90.) / 220.).floor() as i64).clamp(1, 4) as usize }
    /// Windows that stay keep their picture.
    fn take_wins(&mut self, id: &str) {
        let Some(all) = self.item(id).map(|i| i.e.windows.clone()) else { return };
        let room = self.room();
        if self.owner != id { self.owner = id.into(); self.wins.clear(); }
        let mut old = std::mem::take(&mut self.wins);
        self.wins = all.into_iter().take(room).map(|w| match old.iter().position(|o| o.w.hwnd == w.hwnd) {
            Some(i) => Win { w, ..old.swap_remove(i) },
            None => Win { why: if w.minimized { "Minimized" } else { "" }, w, picture: None, busy: false, answered: false, failed: false },
        }).collect();
    }
    fn peek(&mut self) {
        let mut ask = vec![];
        for w in &mut self.wins {
            if w.w.minimized { (w.picture, w.why) = (None, "Minimized"); } else if !w.busy { w.busy = true; ask.push(w.w.hwnd); }
        }
        if !ask.is_empty() { self.tell(Order::Peek(ask)); }
    }
    /// A window has been painted, or it could not.
    pub fn peeked(&mut self, hwnd: i64, picture: Option<Image>, now: f64) {
        self.now = now;
        let Some(w) = self.wins.iter_mut().find(|w| w.w.hwnd == hwnd) else { return };
        (w.busy, w.answered) = (false, true);
        if w.w.minimized { return; }
        w.why = if picture.is_some() { "" } else { "No picture right now" };
        if let Some(p) = &picture { self.shapes.insert(hwnd, p.w() as f64 / p.h().max(1) as f64); }
        w.picture = picture;
        self.coming();
        if self.pop.as_ref().is_some_and(|p| p.what == What::Card) { self.fill(); }
    }
    /// All pictures of a card are equally high: as high as the tallest needs.
    pub fn level(&self) -> f64 {
        self.wins.iter().filter_map(|w| self.shapes.get(&w.w.hwnd)).map(|r| 200. / r).reduce(f64::max).map_or(112., |h| super::geo::round(h.clamp(84., 150.)))
    }
    /// A card that came by hovering stays while the mouse is on it, on the dock or between the two.
    fn mind(&mut self, stay: bool) {
        if !self.pop.as_ref().is_some_and(|p| p.what == What::Card && !p.held) { return; }
        if stay { self.drop_job(Job::Leave); } else if !self.waiting(Job::Leave) { self.job(Job::Leave, self.now + 120.); }
    }
    /// The mouse is on the sheet above, or has left it.
    pub fn on_sheet(&mut self, on: bool, now: f64) { self.now = now; self.mind(on); if on && self.pop.as_ref().is_some_and(|p| p.what == What::Card) && self.hover.is_some() { self.rest(); } }

    // ---------- folders ----------
    pub fn choice(&self, c: Choice, target: &str) -> &'static str {
        let said = self.choices.get(c.key()).and_then(|m| m.get(&target.to_lowercase()));
        c.all().into_iter().find(|v| said.is_some_and(|s| s == v)).unwrap_or(c.all()[0])
    }
    /// The choices from before, where none was made here.
    pub fn take_over(&mut self, old: Choices, now: f64) {
        self.now = now;
        for (key, all) in old { let mine = self.choices.entry(key).or_default(); for (folder, v) in all { mine.entry(folder).or_insert(v); } }
        self.tell(Order::Save);
        self.look_at_folders();
        self.kick();
    }
    /// The newest files of the folders that are shown as a stack, looked up at most every 10 s.
    fn look_at_folders(&mut self) {
        for id in self.view.folders.clone() {
            let Some(path) = self.item(&id).map(|i| i.e.target.clone()) else { continue };
            if self.choice(Choice::Shows, &path) != "stack" || self.looked.get(&id).is_some_and(|at| self.now - at < 10000.) { continue; }
            self.looked.insert(id.clone(), self.now);
            self.tell(Order::Newest { id, path });
        }
    }
    /// The pictures of the stacks have to be made anew in another size.
    pub fn look_again(&mut self) { self.looked.clear(); self.look_at_folders(); }
    fn open_folder(&mut self, id: &str) {
        let Some(path) = self.item(id).map(|i| i.e.target.clone()) else { return };
        self.stack += 1;
        self.stack_of = id.into();
        self.tell(Order::Files { turn: self.stack, path });
    }
    /// All files of the folder that was clicked, the newest first.
    pub fn filled(&mut self, turn: u64, files: Result<Vec<vt_files::Item>, String>, now: f64) {
        self.now = now;
        let id = self.stack_of.clone();
        if turn != self.stack || self.away || self.drag.is_some() { return; }
        let Some((x, target)) = self.item(&id).map(|i| (i.tx, i.e.target.clone())) else { return };
        let fan = files.is_ok() && self.choice(Choice::Views, &target) == "fan";
        self.rest();
        let low = if fan { self.g.edge + self.g.plate } else { self.g.near() };
        self.open(if fan { What::Fan } else { What::Stack }, &id, x, low, false);
        self.files_ok = files.is_ok();
        self.files = files.unwrap_or_default();
        if let Some(i) = self.item_mut(&id) { i.unfolded = true; }
        self.tell(Order::Open(self.turn));
    }
    pub fn fan_plan(&self) -> Option<fan::Plan> {
        let p = self.pop.as_ref().filter(|p| p.what == What::Fan)?;
        Some(fan::plan(self.g.tile, self.g.h - self.g.edge - self.g.plate - 4., p.x, self.g.w, self.files.len()))
    }

    // ---------- menus ----------
    fn open_menu(&mut self, id: &str, x: f64, lines: Vec<Line>) {
        self.rest();
        self.open(What::Menu, id, x, self.g.near(), false);
        self.tell(Order::Menu(lines));
    }
    /// A tick for the window in front, a diamond for a minimized one.
    fn window_line(w: &WindowInfo, name: &str) -> Line {
        Line::Row { text: if w.title.is_empty() { name.into() } else { w.title.clone() }, mark: if w.focused { Mark::Check } else if w.minimized { Mark::Low } else { Mark::Room }, does: Pick::Do(Do::Window { hwnd: w.hwnd, action: "focus" }) }
    }
    /// Windows, a new one, Options, and what goes for all its windows: the order and the words of the Mac.
    fn menu(&mut self, id: &str) { if let Some((x, lines)) = self.menu_lines(id) { self.open_menu(id, x, lines); } }
    pub fn menu_lines(&self, id: &str) -> Option<(f64, Vec<Line>)> {
        let (e, x) = self.item(id).map(|i| (i.e.clone(), i.tx))?;
        let row = |text: &str, does: Pick| Line::Row { text: text.into(), mark: Mark::None, does };
        if id == BIN { return Some((x, vec![row("Open", Pick::Bin)])); }
        let mine = self.finder.as_deref() != Some(id);
        let mut out: Vec<Line> = e.windows.iter().map(|w| Self::window_line(w, &e.name)).collect();
        if !out.is_empty() { out.push(Line::Rule); }
        let keep = || if e.pinned { row("Remove from Dock", Pick::Unpin) } else { row("Keep in Dock", Pick::Keep) };
        let show = || row("Show in Finder", Pick::Do(Do::Reveal { path: e.target.clone(), x }));
        if e.kind == Kind::Folder {
            for (head, c, names) in [("Display as", Choice::Shows, ["Folder", "Stack"]), ("View content as", Choice::Views, ["Fan", "Grid"])] {
                let now = self.choice(c, &e.target);
                out.push(Line::Head(head));
                for (v, text) in c.all().into_iter().zip(names) { out.push(Line::Row { text: text.into(), mark: if v == now { Mark::Check } else { Mark::Room }, does: Pick::Show(c, v) }); }
                out.push(Line::Rule);
            }
            out.extend([keep(), show(), Line::Rule, row(&format!("Open \u{201c}{}\u{201d}", e.name), Pick::Whole)]);
            return Some((x, out));
        }
        let some = !e.windows.is_empty();
        if !e.target.is_empty() {
            let open = if mine || !self.set.finder { Pick::Do(Do::Launch { id: id.into(), target: e.target.clone(), name: e.name.clone() }) } else { Pick::Finder };
            let open = row(if !mine { "New Finder Window" } else if some { "New Window" } else { "Open" }, open);
            let face = row("Change Icon\u{2026}", Pick::Do(Do::Settings("Icons")));
            let more = if mine { Line::Sub("Options", std::iter::once(keep()).chain(is_file(&e.target).then(show)).chain([face]).collect()) } else { face };
            if some || !mine { out.extend([open, Line::Rule, more]); } else { out.extend([more, Line::Rule, open]); }
        }
        if some {
            if !e.target.is_empty() { out.push(Line::Rule); }
            out.push(row("Show All Windows", Pick::AllWindows));
            let all: Vec<i64> = e.windows.iter().map(|w| w.hwnd).collect();
            // The front window last, so that it ends in front.
            out.push(if e.windows.iter().all(|w| w.minimized) { row("Show", Pick::Do(Do::Each { all: all.iter().rev().copied().collect(), action: "focus", text: "That window did not come back." })) }
                else { row("Hide", Pick::Do(Do::Each { all: e.windows.iter().filter(|w| !w.minimized).map(|w| w.hwnd).collect(), action: "minimize", text: "That window could not be hidden." })) });
            if mine { out.push(row("Quit", Pick::Do(Do::Each { all, action: "close", text: "That window did not close." }))); }
        }
        Some((x, out))
    }
    fn plate_menu(&mut self, x: f64) {
        let row = |text: &str, does: Pick| Line::Row { text: text.into(), mark: Mark::None, does };
        let mut out = vec![];
        // A folder that was taken off the dock comes back from here.
        if !self.items.iter().any(|i| i.e.kind == Kind::Folder && is_downloads(&i.e)) { out.extend([row("Add Downloads", Pick::Downloads), Line::Rule]); }
        out.push(row("Dock Settings\u{2026}", Pick::Do(Do::Settings("Desktop & Dock"))));
        self.open_menu("", x, out);
    }
    /// Something was chosen in the menu or on the sheet of this icon.
    pub fn pick(&mut self, id: &str, p: Pick, now: f64) {
        self.now = now;
        let e = self.item(id).map(|i| (i.e.clone(), i.tx));
        if !matches!(p, Pick::Shut(_)) && !matches!(p, Pick::Do(Do::Look(_))) {
            let undo = self.pop.as_mut().and_then(|p| p.undo.take());
            self.close(false);
            if p == Pick::Undo { if let Some((e, ids)) = undo { self.tell(Order::Do(Do::PinAt { e, ids })); } return; }
        }
        match (p, e) {
            (Pick::Shut(hwnd), _) => {
                let card = self.pop.as_ref().is_some_and(|p| p.what == What::Card);
                self.tell(Order::Do(if card { Do::Window { hwnd, action: "close" } } else { Do::Each { all: vec![hwnd], action: "close", text: "That window did not close." } }));
            }
            (Pick::Do(Do::Launch { target, .. }), Some(_)) => self.launch(id, &target),
            (Pick::Do(d), _) => self.tell(Order::Do(d)),
            (Pick::Finder, Some(_)) => self.finder_window(id, true),
            (Pick::Bin, _) => self.launch(BIN, "shell:RecycleBinFolder"),
            (Pick::Whole, Some((e, _))) => self.launch(id, &e.target),
            (Pick::AllWindows, Some((e, _))) if !e.windows.is_empty() => self.open_card(id, true),
            (Pick::List, Some((e, x))) if !e.windows.is_empty() => { self.rest(); self.open(What::Windows, id, x, self.g.near(), false); self.tell(Order::Open(self.turn)); }
            (Pick::Unpin, Some((e, x))) => { let ids = self.order(&self.view.clone()); self.tell(Order::Do(Do::Unpin { e, ids, x })); }
            (Pick::Keep, Some((e, x))) => self.tell(Order::Do(Do::Pin { target: e.target, name: e.name, kind: e.kind, x })),
            (Pick::Downloads, _) => { let x = self.g.w / 2.; self.tell(Order::Do(Do::Pin { target: "shell:Downloads".into(), name: "Downloads".into(), kind: Kind::Folder, x })); }
            (Pick::Show(c, v), Some((e, _))) => {
                self.choices.entry(c.key().into()).or_default().insert(e.target.to_lowercase(), v.into());
                self.tell(Order::Save);
                if c == Choice::Shows { self.looked.remove(id); self.look_at_folders(); self.kick(); }
            }
            _ => {}
        }
    }

    // ---------- what the others say ----------
    /// The apps behind the notifications that are waiting.
    pub fn noted(&mut self, apps: Option<Vec<String>>, now: f64) {
        self.now = now;
        match apps { Some(a) => { self.waits.remove("notes"); self.notes = a.iter().map(|a| name_of(a)).filter(|a| !a.is_empty()).collect(); self.badges(); } None => self.later(Job::AskNotes, "notes") }
    }
    fn badges(&mut self) {
        let mut other = false;
        for i in self.items.iter_mut().filter(|i| i.e.kind == Kind::App) {
            let mut mine: Vec<String> = i.e.windows.iter().map(|w| name_of(&w.aumid)).chain([name_of(&i.e.target)]).filter(|n| !n.is_empty()).collect();
            mine.sort_unstable(); mine.dedup();
            let n = self.notes.iter().filter(|n| mine.contains(n)).count();
            other |= std::mem::replace(&mut i.unread, n) != n;
        }
        if other { self.kick(); }
    }
    pub fn binned(&mut self, items: Option<u64>, now: f64) {
        self.now = now;
        match items { Some(n) => { self.waits.remove("bin"); if self.bin.replace(n) != Some(n) { self.kick(); } } None => if self.item(BIN).is_some() { self.later(Job::AskBin, "bin"); } }
    }
    pub fn dismiss(&mut self, now: f64) {
        self.now = now;
        if self.drag.is_some() { return self.cancel(); }
        // A note keeps its six seconds, a menu closes by itself.
        if self.pop.as_ref().is_some_and(|p| !matches!(p.what, What::Note | What::Menu)) { self.close(false); }
    }
    pub fn fronted(&mut self, w: Option<WindowInfo>, now: f64) {
        self.now = now;
        let hwnd = w.as_ref().map_or(0, |w| w.hwnd);
        if let Some(w) = w.as_ref().filter(|w| w.hwnd == self.front) { // the same window with a new title: nothing to ask for, nothing to close
            for i in &mut self.items { for x in i.e.windows.iter_mut().filter(|x| x.hwnd == w.hwnd) { x.title = w.title.clone(); } }
            return self.repop();
        }
        self.front = hwnd;
        // Pressing the mouse on the dock can itself take the front away from an app; that must not close what the press just opened.
        if w.is_some() || now - self.down_at > OWN_PRESS { self.dismiss(now); if self.pop.as_ref().is_some_and(|p| p.what == What::Menu) { self.close(false); } }
        self.refresh();
    }
    /// The dock slides away, or comes back.
    pub fn slide(&mut self, up: bool, now: f64) {
        self.now = now;
        self.away = !up;
        if self.away {
            if self.drag.is_some() { self.cancel(); }
            self.press = None; self.close(false); self.stack += 1; self.leave(now);
        } else { self.refresh(); }
        self.hot = None;
        self.tell_hot(self.tall);
        self.kick();
    }
    /// The settings, or how much motion is wanted.
    pub fn set(&mut self, s: Set, now: f64) {
        self.now = now;
        let still = s.still != self.set.still;
        self.set = s;
        if still { self.still_changed(now); }
        if self.drag.is_none() && self.ready { self.show(); }
        self.refresh();
    }
    pub fn sheet_turn(&self) -> u64 { self.turn }
    fn tick(&mut self) { self.job(Job::Midnight, self.now + to_midnight() + 500.); }
}
/// The new id may be one that a pin in `ids` had before it went.
pub fn with_new_id(ids: &[String], old: &str, new: &str) -> Vec<String> { ids.iter().filter(|i| *i == old || *i != new).map(|i| if i == old { new.into() } else { i.clone() }).collect() }
fn to_midnight() -> f64 {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    (24. * 3600. - t.wHour as f64 * 3600. - t.wMinute as f64 * 60. - t.wSecond as f64) * 1000. - t.wMilliseconds as f64
}
