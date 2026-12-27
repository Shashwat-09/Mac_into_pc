//! Where the icons of the desktop stand: ui/desktop/places.js, rule for rule, and as there without any drawing.
//! A spot is column from the right edge and row from the top. No two icons ever share one. Under a widget no icon stands: it steps aside
//! while its own place stays saved, and comes back when the widget goes.
use super::words::{self, sort_entries};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, HashSet};
use vt_files::folder::Entry;

pub fn key(path: &str) -> String { path.to_lowercase() }
/// The word in desktop.json and the words in the menu.
pub const SORTS: [(&str, &str); 6] = [("none", "None"), ("name", "Name"), ("kind", "Kind"), ("modified", "Date Modified"), ("created", "Date Created"), ("size", "Size")];
pub fn sort_label(by: &str) -> &'static str { SORTS.iter().find(|s| s.0 == by).map_or("None", |s| s.1) }

/// What shows on the desktop. `system`: "computer", "home", "network" or "trash" of Windows itself, "" for a file.
#[derive(Debug, Clone, PartialEq)]
pub struct Item { pub e: Entry, pub system: &'static str }
impl std::ops::Deref for Item { type Target = Entry; fn deref(&self) -> &Entry { &self.e } }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Spot { pub col: i32, pub row: i32 }
pub const fn spot(col: i32, row: i32) -> Spot { Spot { col, row } }
/// css px
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Area { pub x: f64, pub y: f64, pub w: f64, pub h: f64 }

/// Path -> spot, in the order in which they came: the first of several that are equally near counts.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Place { all: Vec<(String, Spot)>, at: HashMap<String, usize> }
impl Place {
    pub fn get(&self, p: &str) -> Option<Spot> { self.at.get(p).map(|i| self.all[*i].1) }
    pub fn has(&self, p: &str) -> bool { self.at.contains_key(p) }
    pub fn len(&self) -> usize { self.all.len() }
    pub fn is_empty(&self) -> bool { self.all.is_empty() }
    pub fn set(&mut self, p: &str, s: Spot) {
        match self.at.get(p) { Some(i) => self.all[*i].1 = s, None => { self.at.insert(p.into(), self.all.len()); self.all.push((p.into(), s)); } }
    }
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = (&str, Spot)> { self.all.iter().map(|(p, s)| (p.as_str(), *s)) }
    pub fn merge(&mut self, o: &Place) { for (p, s) in o.iter() { self.set(p, s); } }
}
impl<S: AsRef<str>> FromIterator<(S, Spot)> for Place { fn from_iter<I: IntoIterator<Item = (S, Spot)>>(all: I) -> Place { let mut p = Place::default(); for (k, s) in all { p.set(k.as_ref(), s); } p } }

/// Where each stands as saved, also those that this screen has no room for. The one put last is the last.
#[derive(Debug, Clone, Default)]
pub struct Spots { all: HashMap<String, (u64, String, Spot)>, turn: u64 }
impl Spots {
    /// Read from the file: the one that is named again keeps its turn, as in a Map.
    pub fn read(&mut self, path: &str, s: Spot) {
        let turn = match self.all.get(&key(path)) { Some(o) => o.0, None => { self.turn += 1; self.turn } };
        self.all.insert(key(path), (turn, path.into(), s));
    }
    pub fn put(&mut self, path: &str, s: Spot) { self.turn += 1; self.all.insert(key(path), (self.turn, path.into(), s)); }
    pub fn get(&self, path: &str) -> Option<Spot> { self.all.get(&key(path)).map(|o| o.2) }
    fn turn(&self, path: &str) -> u64 { self.all.get(&key(path)).map_or(0, |o| o.0) }
    pub fn forget(&mut self, path: &str) { self.all.remove(&key(path)); }
    pub fn iter(&self) -> impl Iterator<Item = (&str, Spot)> { let mut l: Vec<_> = self.all.values().collect(); l.sort_by_key(|o| o.0); l.into_iter().map(|o| (o.1.as_str(), o.2)) }
    /// What is saved: all that are there, and the last 300 that are not: they may come back with Undo.
    pub fn to_save(&self, items: &[Item]) -> Vec<(String, Spot)> {
        let here: HashSet<String> = items.iter().map(|e| key(&e.path)).collect();
        let (there, gone): (Vec<_>, Vec<_>) = self.iter().partition(|(p, _)| here.contains(&key(p)));
        gone[gone.len().saturating_sub(300)..].iter().chain(&there).map(|(p, s)| (p.to_string(), *s)).collect()
    }
}

// As on the Mac: with icons of 64 a place is 124 wide and 112 high.
const SIDE: f64 = 5.;
const HEAD: f64 = 5.;
const WIDE: i32 = 60;
const HIGH: i32 = 48;
const FLAT: i32 = 32;
const TWO_LINES: i32 = 44;
const LEAST: i32 = 32;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen { pub w: f64, pub h: f64, pub top: f64, pub bottom: f64 }
/// `cell` wide and `high`. `more`: even the smallest icons are not enough, and the last place belongs to the tile "N more".
/// `blocked`: the numbers of the places under widgets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Grid { pub icon: i32, pub cell: i32, pub high: i32, pub lines: i32, pub right: f64, pub top: f64, pub cols: i32, pub rows: i32, #[serde(default)] pub blocked: BTreeSet<i32>, pub more: bool }

/// The places on a screen. When some of `n` would find none, the icons get smaller, then smaller still with the name on one line.
pub fn grid(s: Screen, icon: i32, rects: &[Area], n: usize) -> Grid {
    let make = |icon: i32, lines: i32| {
        let (cell, high) = (icon + WIDE, icon + if lines > 1 { HIGH } else { FLAT });
        let count = |room: f64, one: i32| ((room / f64::from(one)).floor() as i32).max(1);
        let mut g = Grid { icon, cell, high, lines, right: s.w - SIDE, top: s.top + HEAD, cols: count(s.w - 2. * SIDE, cell), rows: count(s.h - s.top - s.bottom - HEAD, high), blocked: BTreeSet::new(), more: false };
        if !rects.is_empty() {
            g.blocked = (0..g.cols * g.rows).filter(|i| { let c = g.rect(g.spot(*i)); rects.iter().any(|r| c.x < r.x + r.w && r.x < c.x + c.w && c.y < r.y + r.h && r.y < c.y + c.h) }).collect();
        }
        g
    };
    let holds = |g: &Grid| g.cols * g.rows - g.blocked.len() as i32 >= n as i32;
    let mut g = make(icon, 2);
    let mut s = icon - 4;
    while !holds(&g) && s >= TWO_LINES { g = make(s, 2); s -= 4; }
    s = icon.min(TWO_LINES + 4);
    while !holds(&g) && s >= LEAST { g = make(s, 1); s -= 4; }
    g.more = !holds(&g);
    g
}
impl Grid {
    pub fn rect(&self, s: Spot) -> Area { Area { x: self.right - f64::from((s.col + 1) * self.cell), y: self.top + f64::from(s.row * self.high), w: self.cell.into(), h: self.high.into() } }
    fn number(&self, s: Spot) -> i32 { s.col * self.rows + s.row }
    fn spot(&self, i: i32) -> Spot { spot(i.div_euclid(self.rows), i % self.rows) }
    pub fn is_blocked(&self, s: Spot) -> bool { self.blocked.contains(&self.number(s)) }
    /// Where the tile "N more" stands: the last place that no widget covers.
    pub fn last_spot(&self) -> Spot { (0..self.cols * self.rows).rev().map(|i| self.spot(i)).find(|s| !self.is_blocked(*s)).unwrap_or(spot(self.cols - 1, self.rows - 1)) }
    fn inside(&self, s: Spot) -> bool { s.col >= 0 && s.row >= 0 && s.col < self.cols && s.row < self.rows }
    fn into(&self, s: Spot) -> Spot { spot(s.col.min(self.cols - 1).max(0), s.row.min(self.rows - 1).max(0)) }
    /// The place under a point of the screen, or the nearest one beside a widget that lies there.
    pub fn at(&self, x: f64, y: f64) -> Spot {
        let s = self.into(spot(((self.right - x) / f64::from(self.cell)).floor() as i32, ((y - self.top) / f64::from(self.high)).floor() as i32));
        if !self.is_blocked(s) { return s; }
        let mut n = Seats::new(self, false);
        if n.left() > 0 { n.near(s) } else { s }
    }
    fn room(&self) -> usize { Seats::new(self, self.more).left() }
    /// Whether one more finds a place.
    pub fn has_room(&self, place: &Place) -> bool { self.room() > place.len() }
    /// The same rows and columns; the widgets may be others.
    pub fn same_rows(&self, o: &Grid) -> bool { (self.cols, self.rows, self.cell, self.high, self.icon, self.lines, self.right, self.top) == (o.cols, o.rows, o.cell, o.high, o.icon, o.lines, o.right, o.top) }
}

/// Who sits where. Taken from the start: what lies under a widget, and the place of the tile.
struct Seats<'a> { g: &'a Grid, taken: Vec<bool> }
impl Seats<'_> {
    fn new(g: &Grid, tile: bool) -> Seats<'_> {
        let mut taken: Vec<bool> = (0..g.cols * g.rows).map(|i| g.blocked.contains(&i)).collect();
        if tile { taken[g.number(g.last_spot()) as usize] = true; }
        Seats { g, taken }
    }
    fn left(&self) -> usize { self.taken.iter().filter(|t| !**t).count() }
    fn take(&mut self, s: Spot) -> Spot { if let Some(t) = self.taken.get_mut(self.g.number(s) as usize) { *t = true; } s }
    fn free(&self, s: Spot) -> bool { self.g.inside(s) && !self.taken[self.g.number(s) as usize] }
    /// From the upper right corner downwards, then to the left.
    fn next(&mut self) -> Spot { let i = self.taken.iter().position(|t| !t).unwrap_or(0); let s = self.g.spot(i as i32); self.take(s) }
    fn near(&mut self, want: Spot) -> Spot {
        let w = self.g.into(want);
        let (mut best, mut far) = (0, i64::MAX);
        for (i, t) in self.taken.iter().enumerate() { if !t { let d = away(self.g.spot(i as i32), w); if d < far { (far, best) = (d, i); } } }
        let s = self.g.spot(best as i32);
        self.take(s)
    }
}
fn away(a: Spot, b: Spot) -> i64 { let (c, r) = (i64::from(a.col - b.col), i64::from(a.row - b.row)); c * c + r * r }

/// `fresh`: paths that had no place, `more`: paths that find no room.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Arranged { pub place: Place, pub fresh: Vec<String>, pub more: Vec<String> }
/// `must`: paths that have to show even when the room is short, for what the person has just made or moved; the last one first.
/// `stay`: where they show now. When only the files have changed nobody else moves, also not one that stands away from its own place, and when
/// the room is short these go on showing.
/// `keep`: the same, when only the widgets are others: who can go home does, and who cannot stays where it is if nothing lies there now.
#[derive(Default)]
pub struct Rules<'a> { pub sort: &'a str, pub near: Option<Spot>, pub must: &'a [String], pub stay: Option<&'a Place>, pub keep: Option<&'a Place> }

struct Ref<'a>(&'a Item);
impl AsRef<Entry> for Ref<'_> { fn as_ref(&self) -> &Entry { &self.0.e } }
fn sorted<'a>(l: impl Iterator<Item = &'a Item>, by: &str, down: bool) -> Vec<&'a Item> { let mut l: Vec<Ref> = l.map(Ref).collect(); sort_entries(&mut l, by, down); l.into_iter().map(|r| r.0).collect() }

/// Gives the items their places. Those of Windows itself come first.
/// Sorted: one after the other. Else everything stands where it was; what lies outside of this screen or under a widget comes to the nearest
/// free place, and its old one stays saved until there is room again; new files get the next free place, or one near `near`.
pub fn arrange(items: &[Item], spots: &Spots, g: &Grid, r: &Rules) -> Arranged {
    let by_hand = r.sort == "none" || r.sort.is_empty();
    let old = |e: &Item| spots.get(&e.path);
    let (own, files): (Vec<&Item>, Vec<&Item>) = items.iter().partition(|e| !e.system.is_empty());
    let list: Vec<&Item> = if by_hand {
        // One place saved for two: the one that was put there last stands there.
        let mut there: Vec<(Spot, u64, &Item)> = files.iter().filter_map(|e| old(e).map(|s| (s, spots.turn(&e.path), *e))).collect();
        there.sort_by(|a, b| a.0.col.cmp(&b.0.col).then(a.0.row.cmp(&b.0.row)).then(b.1.cmp(&a.1)));
        there.into_iter().map(|t| t.2).chain(sorted(files.iter().copied().filter(|e| old(e).is_none()), "name", false)).collect()
    } else { sorted(files.iter().copied(), r.sort, ["modified", "created", "size"].contains(&r.sort)) };
    let by: HashMap<&str, &Item> = list.iter().map(|e| (e.path.as_str(), *e)).collect();
    let mut seen = HashSet::new();
    let all: Vec<&Item> = own.iter().copied().chain(r.must.iter().rev().filter_map(|p| by.get(p.as_str()).copied()))
        .chain(r.stay.filter(|_| by_hand).into_iter().flat_map(|s| list.iter().copied().filter(|e| s.has(&e.path)))).chain(list.iter().copied()).filter(|e| seen.insert(e.path.as_str())).collect();
    let mut s = Seats::new(g, g.more);
    let has = s.left().min(all.len());
    let shows: HashSet<&str> = all[..has].iter().map(|e| e.path.as_str()).collect();
    let mut out = Arranged { more: all[has..].iter().map(|e| e.path.clone()).collect(), ..Default::default() };
    let here: Vec<&Item> = own.into_iter().chain(list).filter(|e| shows.contains(e.path.as_str())).collect();
    if !by_hand { for e in here { out.place.set(&e.path, s.next()); } return out; }
    let (mut later, mut fresher) = (Vec::new(), Vec::new());
    if let Some(stay) = r.stay { for e in &here { if let Some(at) = stay.get(&e.path).filter(|at| old(e).is_some() && s.free(*at)) { out.place.set(&e.path, s.take(at)); } } }
    for e in &here {
        if out.place.has(&e.path) { continue; }
        match old(e) { None => fresher.push(*e), Some(o) if s.free(o) => out.place.set(&e.path, s.take(o)), Some(o) => later.push((*e, o)) }
    }
    later.retain(|(e, _)| match r.keep.and_then(|k| k.get(&e.path)) { Some(at) if s.free(at) => { out.place.set(&e.path, s.take(at)); false } _ => true });
    for (e, o) in later { out.place.set(&e.path, s.near(o)); }
    for e in fresher {
        let at = match r.near { Some(n) if e.system.is_empty() => s.near(n), _ => s.next() };
        out.place.set(&e.path, at);
        out.fresh.push(e.path.clone());
    }
    out
}

/// From the upper right downwards, then to the left.
pub fn in_order(place: &Place) -> Vec<String> { let mut l: Vec<(&str, Spot)> = place.iter().collect(); l.sort_by_key(|(_, s)| (s.col, s.row)); l.into_iter().map(|(p, _)| p.to_string()).collect() }

/// These go somewhere else: `to(spot, index)` says where to, the nearest free place counts.
/// `swap`: they get the very places they are dropped on, and who stood there takes the nearest one that they left; it is in the answer too.
pub fn moved(place: &Place, paths: &[String], g: &Grid, to: impl Fn(Spot, usize) -> Spot, swap: bool) -> Place {
    let mut s = Seats::new(g, g.more);
    let go: HashSet<&str> = paths.iter().map(String::as_str).collect();
    let mut out = Place::default();
    let others: Vec<(&str, Spot)> = place.iter().filter(|(p, _)| !go.contains(p)).map(|(p, at)| (p, g.into(at))).collect();
    let mine: Vec<(String, Spot)> = in_order(place).into_iter().filter(|p| go.contains(p.as_str())).map(|p| { let at = place.get(&p).unwrap_or(spot(0, 0)); (p, at) }).collect();
    // First those whose own new place is free: one that comes over a widget must not push the next one off.
    let land = |s: &mut Seats, out: &mut Place| {
        let mut rest = Vec::new();
        for (i, (p, at)) in mine.iter().enumerate() { let w = to(*at, i); if s.free(w) { out.set(p, s.take(w)); } else { rest.push((p, w)); } }
        for (p, w) in rest { out.set(p, s.near(w)); }
    };
    if !swap { for (_, at) in &others { s.take(*at); } land(&mut s, &mut out); return out; }
    land(&mut s, &mut out);
    let mut aside = Vec::new();
    for (p, at) in others { if s.free(at) { s.take(at); } else { aside.push((p, at)); } }
    let left: Vec<Spot> = mine.iter().map(|(_, at)| g.into(*at)).collect();
    for (p, at) in aside {
        let own = left.iter().copied().filter(|l| s.free(*l)).min_by_key(|l| away(*l, at));
        out.set(p, match own { Some(o) => s.take(o), None => s.near(at) });
    }
    out
}

/// How far these can go together before the first of them meets the edge: a group keeps its shape.
pub fn reach(place: &Place, paths: &[String], g: &Grid, cols: i32, rows: i32) -> (i32, i32) {
    let all: Vec<Spot> = paths.iter().filter_map(|p| place.get(p)).collect();
    let hold = |n: i32, l: Vec<i32>, end: i32| match (l.iter().min(), l.iter().max()) { (Some(a), Some(b)) => n.min(end - 1 - b).max(-a), _ => 0 };
    if all.is_empty() { return (0, 0); }
    (hold(cols, all.iter().map(|s| s.col).collect(), g.cols), hold(rows, all.iter().map(|s| s.row).collect(), g.rows))
}
/// No gaps any more, in the order they stand.
pub fn clean_up(place: &Place, g: &Grid) -> Place { let mut s = Seats::new(g, g.more); in_order(place).into_iter().map(|p| (p, s.next())).collect() }

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Way { Left, Right, Up, Down }
/// The neighbour in a direction: straight ahead counts more than aside.
pub fn step(place: &Place, from: Option<&str>, dir: Way) -> Option<String> {
    let Some(a) = from.and_then(|f| place.get(f)) else { return in_order(place).into_iter().next() };
    let (mut best, mut far) = (None, i32::MAX);
    for (p, b) in place.iter() {
        let (x, y) = (a.col - b.col, b.row - a.row);
        let (ahead, aside) = match dir { Way::Left => (-x, y), Way::Right => (x, y), Way::Up => (-y, x), Way::Down => (y, x) };
        if ahead > 0 && ahead + 3 * aside.abs() < far { far = ahead + 3 * aside.abs(); best = Some(p.to_string()); }
    }
    best
}
/// All whose icon or name a box touches.
pub fn touched(place: &Place, g: &Grid, x1: f64, y1: f64, x2: f64, y2: f64) -> Vec<String> {
    let i = f64::from(g.cell - g.icon) / 2.;
    place.iter().filter(|(_, s)| { let r = g.rect(*s); r.x + i < x2 && r.x + r.w - i > x1 && r.y + 2. < y2 && r.y + r.h - if g.lines > 1 { 14. } else { 2. } > y1 }).map(|(p, _)| p.to_string()).collect()
}
/// What a lasso chooses: Shift adds, Ctrl turns over, else only what it touches.
pub fn lassoed(base: &[String], touched: &[String], ctrl: bool, shift: bool) -> Vec<String> {
    if !ctrl && !shift { return touched.to_vec(); }
    let mut set = base.to_vec();
    for k in touched { if ctrl && base.contains(k) { set.retain(|x| x != k); } else if !set.contains(k) { set.push(k.clone()); } }
    set
}
pub use words::{may_drop, parent_of, same, shown_name, stem, whole_name};
