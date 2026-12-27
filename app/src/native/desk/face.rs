//! The window of the desktop: it passes the mouse, the keys and the news to the model, does what the model wants on other threads, and draws only what
//! has changed. Its sheet of pixels is as large as the screen, so the kit gives it back two seconds after the last picture.
use super::{Why, clip, ground::{self, Light}, look::{self, Look, Marks, View}, model::{Do, Given, Mods, Model, Row, Saved}, pictures::{self, Got, Shelf, Signs, Want}, places::{Area, Item, Screen}, sheets::{self, Options, Paper, Part}, slips::{self, Held, Kind}};
use crate::{commands, desktop, finder, native::{held, hud::{asked::{self, Forced}, glass, moves::{curve, EASE}, spoken}, pics}, peek, settings::Skin, small, state::{lock, log, AppState}, tags, widgets, windows_ui};
use serde_json::{json, Value};
use std::{collections::HashMap, hash::{DefaultHasher, Hash, Hasher}, ops::Range, path::Path, sync::{atomic::{AtomicU64, Ordering::SeqCst}, mpsc}};
use tauri::{async_runtime::block_on, AppHandle, Manager};
use vt_draw::{menu::{self, Anchor}, now, render, Act, Align, Canvas, Colour, Cursor, Face, Font, Image, Input, Name, Role, Sheet, R};
use vt_files::folder::Entry;
use vt_win::Rect;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetCapture, GetKeyState, ReleaseCapture, VK_CONTROL, VK_MENU, VK_RMENU, VK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::*;

#[path = "names.rs"]
mod names;

pub type Read = Vec<(String, Result<Vec<Entry>, String>)>;
/// What other threads tell the desktop.
pub enum Msg {
    Listed(Read), Did(u64, Result<Vec<String>, String>), Out(u64, bool), Back(u64, Result<String, String>),
    Pic(String, Box<Want>, Got), Bin(bool), Tags(Value), Given(Box<Given>), Folder, Widgets(Vec<(String, i32, i32)>, Vec<Area>), Dress, Wall(bool), Light(u64, Option<Light>), Signs(Signs),
    /// Files held over the desktop, in css px of the screen, and the word of `drops::word`.
    Over(Option<Vec<String>>, f64, f64, &'static str), Left, Fell(Vec<String>, f64, f64, &'static str),
    Opened(u64, menu::Menu), Chose(u64, Option<u32>), Paper(Option<Image>), Slip(Kind, Input),
    Say(String), Tick, Hint(u64), Painted,
    /// The screen: its place in pixels, and the scale.
    Fit(Rect, f64), Show(mpsc::Sender<()>),
    /// It did not come in time: out of sight again, or there would be two of every icon.
    Away,
    /// The widgets have their windows by now.
    Lend,
    /// The folders are read for the first time, whatever is known by now.
    Begin,
    /// Is anybody there?
    Ping,
    /// What waits to be saved is saved now; the answer comes when it is on the disk.
    Settle(mpsc::Sender<()>),
    /// The old page is on its way, for this or, with None, as before; it does not come after all.
    Coming(Option<Why>), Stays,
    /// It is over ours: gives what was typed for it. And it has gone: then all begins anew with the places it has saved.
    Hide(mpsc::Sender<String>), Anew(Box<Given>, Option<String>),
    #[cfg(test)]
    Try(Box<dyn FnOnce(&mut Desk) + Send>),
}
/// Whose rows the open menu has.
#[derive(Clone, Copy, PartialEq)]
enum For { Items, Sort, Field }

/// The old page is on its way. Until it is there, or `until`, no icon hears a key or a click: the person means the widget, and has perhaps begun to write.
struct Coming { why: Option<Why>, until: f64, typed: String }
/// Longer than the page may take (`COMES` in app/src/desktop.rs); each new attempt counts from its own beginning.
const PATIENCE: f64 = 25_000.;

struct Glide { from: (f32, f32), to: (f32, f32), since: f64 }
const GLIDE: f64 = 220.;
impl Glide {
    fn at(&self, now: f64, k: f32) -> (f32, f32) {
        let t = curve(EASE, ((now - self.since) / GLIDE) as f32);
        let one = |a: f32, b: f32| look::whole((a + (b - a) * t).into(), k);
        (one(self.from.0, self.to.0), one(self.from.1, self.to.1))
    }
}
/// How an icon stands in the window now: only what differs is drawn again.
#[derive(Clone, Copy, PartialEq)]
struct Seen { x: f32, y: f32, look: u64 }
/// The rest of the picture.
#[derive(Clone, PartialEq, Default)]
struct Rest { land: Option<Area>, lasso: Option<Area>, tile: Option<(Area, usize, bool, bool)>, field: Option<(R, String, usize, usize, bool)>, dress: u64 }

pub struct Desk {
    app: AppHandle, s: Sheet<Msg>, pub m: Model, v: View, shelf: Shelf, look: Look, solid: bool, signs: Signs, full: bool, turn: u32,
    light: Option<Light>, light_turn: u64, wall: u32, at: Rect, k: f32,
    seen: HashMap<String, Seen>, rest: Rest, glides: HashMap<String, Glide>, pic_turn: HashMap<String, u32>, glide: Option<(bool, Vec<String>)>, dress: u64,
    hand: Held, hand_key: u64, hand_from: R, said: Held, opts: Held, tile: Held, hint: Held, words: Option<String>, paper: Option<Image>, paper_asked: bool,
    options: Option<Options>, options_drag: bool,
    menu: Option<(menu::Menu, For)>, menu_for: For,
    field: Option<(R, Vec<Range<usize>>)>, field_drag: bool, caret: f64, mouse: (f32, f32), inside: bool, double: bool, eat: bool, half: u16,
    cards: (Vec<(String, i32, i32)>, Vec<Area>), timer: f64, ready: Option<f64>, waits: Vec<mpsc::Sender<()>>, hints: u64,
    opts_key: u64, tile_key: u64, drops: crate::drops::Ours,
    /// Before the first reading: the widgets are known, the wallpaper is.
    waits_for: Option<(bool, bool)>,
    coming: Option<Coming>, in_field: u8,
    /// It was told to show, and its picture is on the way.
    comes: bool,
    /// The icons on the sheet of pixels: every part that is drawn takes away what was there.
    #[cfg(test)]
    on_sheet: HashMap<String, (f32, f32)>,
    #[cfg(test)]
    told: usize,
}
/// A menu that was asked for before the newest one does not open any more: its glass takes a moment.
static MENUS: AtomicU64 = AtomicU64::new(0);
#[cfg(test)]
pub fn menus() -> u64 { MENUS.load(SeqCst) }

fn down(vk: u16) -> bool { unsafe { GetKeyState(i32::from(vk)) < 0 } }
fn mods() -> Mods { Mods { ctrl: down(VK_CONTROL.0), shift: down(VK_SHIFT.0), alt: down(VK_MENU.0) } }
/// On a thread of its own: copying may take hours, a dead drive a minute.
/// False: Windows gave no thread, and nothing of it happens.
pub fn away(work: impl FnOnce() + Send + 'static) -> bool { crate::background::aside(work) }
/// Said when there was none.
pub const NO_THREAD: &str = "The PC is too busy right now. Try again in a moment.";
/// One after the other, in their order: what is saved, and tags.
fn in_turn(work: impl FnOnce() + Send + 'static) {
    type Work = Box<dyn FnOnce() + Send>;
    static OUT: std::sync::LazyLock<std::sync::Mutex<mpsc::Sender<Work>>> = std::sync::LazyLock::new(|| {
        let (tx, rx) = mpsc::channel::<Work>();
        let _ = std::thread::Builder::new().name("mac_into_pc desktop saves".into()).stack_size(256 << 10).spawn(move || for w in rx { crate::background::guard(w); });
        std::sync::Mutex::new(tx)
    });
    let _ = lock(&OUT).send(Box::new(work));
}

fn read(app: &AppHandle, folder: &str, hidden: bool) -> Result<Vec<Entry>, String> {
    let mut l = block_on(finder::folder_list(app.clone(), folder.into(), hidden))?.items;
    l.retain(|e| !e.path.to_lowercase().ends_with("\\desktop.ini"));
    let h: Vec<String> = l.iter().filter(|e| e.hidden).map(|e| e.path.clone()).collect();
    if !h.is_empty() { let may = desktop::faint(h); l.retain(|e| !e.hidden || may.contains(&e.path)); }
    Ok(l)
}

impl Desk {
    pub fn new(app: AppHandle, s: Sheet<Msg>, given: Given, before: Option<&str>, at: Rect, k: f64) -> Desk {
        let mut m = Model::new(given, f64::from(at.w) / k, f64::from(at.h) / k, before, now());
        m.away = true;
        let look = Look { lit: Colour::hex(0x306ee2), tint: Colour::hex(0x3478f6), dark: true, forced: None };
        let drops = desktop::takes_files(&app, s.hwnd());
        Desk {
            app, s, m, v: View::default(), shelf: Shelf::default(), look, solid: false, signs: Signs::new(), full: false, turn: 0, light: None, light_turn: 0, wall: u32::MAX, at, k: k as f32,
            seen: HashMap::new(), rest: Rest::default(), glides: HashMap::new(), pic_turn: HashMap::new(), glide: None, dress: 0,
            hand: Held::new(Kind::Hand), hand_key: 0, hand_from: R::default(), said: Held::new(Kind::Say), opts: Held::new(Kind::Options), tile: Held::new(Kind::Tile), hint: Held::new(Kind::Hint), words: None, paper: None, paper_asked: false,
            options: None, options_drag: false, menu: None, menu_for: For::Items, field: None, field_drag: false, caret: 0., mouse: (0., 0.), inside: false, double: false, eat: false, half: 0,
            cards: (vec![], vec![]), timer: f64::INFINITY, ready: None, waits: vec![], hints: 0, drops, opts_key: 0, tile_key: 0, waits_for: Some((false, false)), coming: None, in_field: 0, comes: false,
            #[cfg(test)]
            on_sheet: HashMap::new(),
            #[cfg(test)]
            told: 0,
        }
    }
    /// The first questions. The folders are read when it is known where the widgets stand and how bright the wallpaper is, or after 900 ms: icons that come
    /// under a widget would move away again.
    pub fn begin(&mut self) {
        self.dressed();
        let (app, s) = (self.app.clone(), self.s.clone());
        away(move || {
            if let Ok(w) = block_on(widgets::widgets_get(app.clone())) { s.send(super::list(&json!({ "items": w.items, "others": w.others }))); }
            if let Ok(t) = block_on(tags::tags_get(app)) { s.send(Msg::Tags(t)); }
            if let Ok(p) = block_on(finder::folder_places()) { s.send(Msg::Signs(pictures::learn(&p))); }
        });
        self.ask_bin();
        self.s.after(900., Msg::Begin);
    }
    fn read_first(&mut self, now: bool) { if self.waits_for.is_some_and(|w| now || w == (true, true)) { self.waits_for = None; self.m.start(); } }

    // ---------- how it looks ----------
    fn dressed(&mut self) {
        let [r, g, b] = glass::accent(&self.app);
        let st = self.app.state::<AppState>();
        let s = lock(&st.settings).clone();
        let (dark, number) = { let l = lock(&st.look); (l.dark, l.wallpaper) };
        let dark = match s.theme { crate::settings::Theme::Auto => dark, crate::settings::Theme::Dark => true, crate::settings::Theme::Light => false };
        self.look = Look { lit: glass::lit(&self.app), tint: Colour::rgb(r, g, b), dark, forced: Forced::now().map(|f| (f.canvas, f.text, f.highlight)) };
        self.solid = s.skin == Skin::Solid || asked::opaque() || self.look.forced.is_some();
        menu::set_amount(if s.skin == Skin::Smoke { 0.82 } else { s.glass_amount as f32 / 100. });
        // Icons have another picture with another style, pack or accent.
        let mut h = DefaultHasher::new();
        json!([s.icon_style, s.icon_pack, s.icon_tiles, s.icon_custom, [r, g, b]]).to_string().hash(&mut h);
        self.turn = h.finish() as u32;
        self.m.widgets = s.widgets;
        self.dress += 1;
        if number != self.wall { self.wall = number; self.lit(true); }
        self.covers();
    }
    /// Reads the wallpaper again, or only looks where the names stand now.
    fn lit(&mut self, read: bool) {
        if read {
            self.light_turn += 1;
            let (app, s, turn, w, h) = (self.app.clone(), self.s.clone(), self.light_turn, self.m.w, self.m.h);
            away(move || { let l = pics::wallpaper(&app, false).and_then(|b| Image::decode(&b)).and_then(|i| Light::new(&i, w, h)); s.send(Msg::Light(turn, l)); });
            return;
        }
        let Some(g) = &self.m.g else { return };
        self.v.halo = self.m.place.iter().map(|(p, at)| (p.to_string(), ground::halo(self.light.as_ref(), ground::words(g.rect(at), g.icon, g.lines)))).collect();
        self.v.halo.insert(String::new(), ground::halo(self.light.as_ref(), ground::words(g.rect(g.last_spot()), g.icon, 1)));
    }
    fn covers(&mut self) {
        let screen = Screen { w: self.m.w, h: self.m.h, top: self.m.st.top, bottom: self.m.st.bottom };
        let items: Vec<(&str, i32, i32)> = if self.m.widgets { self.cards.0.iter().map(|i| (i.0.as_str(), i.1, i.2)).collect() } else { vec![] };
        self.m.cover(ground::covers(&items, screen, &self.cards.1), now());
    }
    fn pictures(&mut self) {
        let Some(g) = &self.m.g else { return };
        let want = self.m.place.iter().filter_map(|(p, _)| self.m.items.iter().find(|e| e.path == p)).map(|e: &Item| (e.path.clone(), pictures::want(e, g.icon, self.k, &self.signs, self.full, self.turn))).collect();
        let place = &self.m.place;
        self.v.pics.retain(|p, _| place.has(p));
        self.pic_turn.retain(|p, _| place.has(p));
        for (p, w) in self.shelf.look(want) { self.fetch(p, w); }
    }
    fn fetch(&self, p: String, w: Want) { let s = self.s.clone(); pictures::fetch(&self.app, w.clone(), move |g| s.send(Msg::Pic(p, Box::new(w), g))); }
    fn ask_bin(&self) {
        if !self.m.st.system.iter().any(|s| s.kind == "trash") { return; }
        let s = self.s.clone();
        away(move || if let Ok(b) = block_on(peek::bin_state()) { s.send(Msg::Bin(b.items > 0)); });
    }

    // ---------- what the model wants ----------
    fn does(&mut self, d: Do, now: f64) {
        let (app, s) = (self.app.clone(), self.s.clone());
        type Try = Box<dyn FnOnce(&AppHandle) -> Result<(), String> + Send>;
        let try_ = move |f: Try| { away(move || if let Err(e) = f(&app) { s.send(Msg::Say(e)); }); };
        let (app, s) = (self.app.clone(), self.s.clone());
        match d {
            Do::Read { folders, hidden } => { let on = away(move || {
                // Each for itself: one of them may lie on a drive that does not answer.
                let all: Vec<_> = folders.into_iter().map(|f| { let (a, g) = (app.clone(), f.clone()); (f, std::thread::Builder::new().spawn(move || read(&a, &g, hidden))) }).collect();
                s.send(Msg::Listed(all.into_iter().map(|(f, t)| { let l = match t { Ok(t) => t.join().unwrap_or_else(|_| Err(String::new())), Err(_) => read(&app, &f, hidden) }; (f, l) }).collect()));
            }); if !on { self.s.send(Msg::Listed(vec![])); } }
            // Without an answer the files would be busy for ever.
            Do::Work { id, what, paths, to, name } => if !away(move || s.send(Msg::Did(id, desktop::work_on(&app, what, paths, to, name)))) { self.s.send(Msg::Did(id, Err(NO_THREAD.into()))); },
            Do::Save { spots, sort, icon } => in_turn(move || { let spots = spots.into_iter().map(|p: Saved| desktop::Spot { path: p.path, col: p.col.max(0) as u32, row: p.row.max(0) as u32 }).collect(); if let Err(e) = desktop::save(&app, spots, sort, icon.max(0) as u32) { s.send(Msg::Say(e)); } }),
            Do::Shows(text) => in_turn(move || super::keep_shows(&app.state::<AppState>().dir, &text)),
            Do::LookOut(id) => { away(move || s.send(Msg::Out(id, desktop::goes_out()))); }
            Do::Drag { id, paths } => {
                let (h, k) = (s.hwnd(), self.k);
                let icons: Vec<Image> = paths.iter().filter_map(|p| self.v.pics.get(p)?.image.clone()).take(held::MOST).collect();
                if !away(move || s.send(Msg::Back(id, desktop::drag_ours(&app, h, &paths, held::picture(&icons, paths.len(), k))))) { self.s.send(Msg::Back(id, Err(NO_THREAD.into()))); } }
            Do::AskBin => self.ask_bin(),
            Do::Tag { paths, name, on } => in_turn(move || for p in paths {
                let mut now = tags::of(&app, &p).tags;
                if now.contains(&name) == on { continue; }
                if on { now.push(name.clone()); } else { now.retain(|t| *t != name); }
                if let Err(e) = block_on(tags::tags_set(app.clone(), vec![p], now)) { s.send(Msg::Say(e)); }
            }),
            Do::QuickLook(p) => try_(Box::new(move |a| windows_ui::open_quicklook(a, Path::new(&p)))),
            Do::Folder(p) => try_(Box::new(move |a| finder::open(a, Some(&p)))),
            Do::Network => try_(Box::new(|a| commands::open_target(a, "shell:NetworkPlacesFolder", None))),
            Do::Info(paths) => try_(Box::new(move |a| small::open(a, "info", json!({ "paths": paths })))),
            Do::WallpaperPage => try_(Box::new(|a| commands::open_settings(a, Some("Wallpaper".into())))),
            Do::Picture(p) => try_(Box::new(move |a| block_on(commands::set_settings(a.clone(), json!({ "wallpaper": p }))).map(|_| ()))),
            Do::EditWidgets => super::edit(&self.app, super::Why::Widgets),
            Do::Menu { x, y, title, rows } => self.open_menu(x as f32, y as f32, title, rows, For::Items),
            Do::Options(on) => { if on || self.options.is_none() { self.open_options(); } else { self.close_options(); } }
            Do::Shade => self.lit(true),
            Do::Ready => self.ready = Some(now + 1500.),
            Do::Unread => desktop::unread(),
            Do::Placed { glide, still } => { self.glide = Some((glide && !asked::still(), still)); self.lit(false); self.pictures(); }
            Do::Renamed(old, new) => {
                self.shelf.renamed(&old, &new);
                if let Some(p) = self.v.pics.remove(&old) { self.v.pics.insert(new.clone(), p); }
                if let Some(h) = self.v.halo.remove(&old) { self.v.halo.insert(new.clone(), h); }
                if let Some(t) = self.pic_turn.remove(&old) { self.pic_turn.insert(new.clone(), t); }
                if let Some(e) = self.seen.remove(&old) { self.seen.insert(new.clone(), e); }
                if let Some(g) = self.glides.remove(&old) { self.glides.insert(new, g); }
            }
            Do::Free => s.capture(false),
        }
    }

    // ---------- menus ----------
    /// `title`: for a screen reader.
    fn open_menu(&mut self, x: f32, y: f32, title: String, rows: Vec<Row>, for_: For) {
        if let Some((m, _)) = self.menu.take() { m.close(); }
        self.menu_for = for_;
        let turn = MENUS.fetch_add(1, SeqCst) + 1;
        let (px, py) = (self.at.x + (x * self.k).round() as i32, self.at.y + (y * self.k).round() as i32);
        let (app, s, k) = (self.app.clone(), self.s.clone(), self.k);
        away(move || {
            let style = glass::menu_style(&app, Rect { x: px, y: py, w: (240. * k) as i32, h: (300. * k) as i32 });
            if MENUS.load(SeqCst) != turn { return; }
            let done = s.clone();
            s.send(Msg::Opened(turn, menu::open((px, py), Anchor::Point, rows.into_iter().map(item).collect(), style, move |id| done.send(Msg::Chose(turn, id))).named(title)));
        });
    }
    fn menu_open(&self) -> bool { self.menu.as_ref().is_some_and(|m| m.0.is_open()) }
    fn chose(&mut self, id: Option<u32>, now: f64) {
        let for_ = self.menu.take().map_or(self.menu_for, |m| m.1);
        let Some(id) = id else { return };
        if for_ != For::Field { return self.m.act(id, now); }
        match id { 1 => self.field_do(|e, _| e.undo()), 2 => self.cut_text(true), 3 => self.cut_text(false), 4 => self.paste(), _ => self.field_do(|e, _| e.all()) }
    }

    // ---------- the name field ----------
    fn field_do(&mut self, f: impl FnOnce(&mut super::model::Edit, &[Range<usize>])) {
        let lines = self.field.as_ref().map(|f| f.1.clone()).unwrap_or_default();
        if let Some(e) = &mut self.m.edit { f(e, &lines); }
        self.caret = now();
    }
    fn cut_text(&mut self, away: bool) {
        let Some(e) = &mut self.m.edit else { return };
        let c = e.chosen();
        if c.is_empty() { return; }
        clip::write(self.s.hwnd(), &e.text[c]);
        if away { self.field_do(|e, _| e.delete(false)); }
    }
    fn paste(&mut self) { if let Some(t) = clip::read(self.s.hwnd()) { let t = t.replace("\r\n", "\n"); self.field_do(|e, _| e.put(&t)); } }
    fn field_key(&mut self, vk: u16, m: Mods, now: f64) -> bool {
        const ENTER: u16 = 0x0d; const TAB: u16 = 9; const ESC: u16 = 0x1b;
        let letter = u8::try_from(vk).ok().filter(u8::is_ascii_uppercase).map(char::from);
        match (vk, letter) {
            (ENTER | TAB, _) => self.m.end_edit(true, now),
            (ESC, _) => self.m.end_edit(false, now),
            (0x08, _) => self.field_do(|e, _| e.back(m.ctrl)),
            (0x2e, _) if m.shift => self.cut_text(true),
            (0x2e, _) => self.field_do(|e, _| e.delete(m.ctrl)),
            (0x2d, _) if m.shift => self.paste(),
            (0x2d, _) if m.ctrl => self.cut_text(false),
            (0x25 | 0x27, _) => self.field_do(|e, _| e.aside(vk == 0x27, m.ctrl, m.shift)),
            (0x23 | 0x24, _) => self.field_do(|e, l| e.edge(vk == 0x23, m.ctrl, m.shift, l)),
            (0x26 | 0x28, _) => {
                let Some((r, lines)) = self.field.clone() else { return true };
                let Some(e) = &self.m.edit else { return true };
                let line = lines.iter().rposition(|l| l.start <= e.to).unwrap_or(0);
                let to = if vk == 0x26 { line.checked_sub(1) } else { Some(line + 1).filter(|n| *n < lines.len()) };
                let at = match to {
                    None => if vk == 0x26 { 0 } else { e.text.len() },
                    Some(n) => self.measured(|c| {
                        let place = |i: usize| { let s = e.text[lines[i].clone()].trim_end_matches(' '); r.x + (r.w - c.measure(s, &look::NAME)).max(10.) / 2. };
                        let x = place(line) + c.measure(&e.text[lines[line].start..e.to], &look::NAME);
                        let up = look::field_top(&lines, e.to, r.h);
                        look::field_hit(c, e, r, x, r.y + 1. - up + 16. * n as f32 + 8.)
                    }),
                };
                self.field_do(|e, _| e.go(at, m.shift));
            }
            (_, Some('A')) if m.ctrl && !m.alt => self.field_do(|e, _| e.all()),
            (_, Some('C')) if m.ctrl && !m.alt => self.cut_text(false),
            (_, Some('X')) if m.ctrl && !m.alt => self.cut_text(true),
            (_, Some('V')) if m.ctrl && !m.alt => self.paste(),
            (_, Some('Z')) if m.ctrl && !m.alt => self.field_do(|e, _| if m.shift { e.redo() } else { e.undo() }),
            (_, Some('Y')) if m.ctrl && !m.alt => self.field_do(|e, _| e.redo()),
            _ => return false,
        }
        true
    }
    /// Sizes of words, outside of a picture.
    fn measured<T>(&self, f: impl FnOnce(&Canvas) -> T) -> T {
        let mut out = None;
        render(1., 1., self.k, |c| out = Some(f(c)));
        out.expect("a canvas always draws")
    }
    fn in_field(&self, x: f32, y: f32) -> bool { self.field.as_ref().is_some_and(|f| f.0.has(x, y)) }
    fn field_hit(&self, x: f32, y: f32) -> usize { match (&self.field, &self.m.edit) { (Some((r, _)), Some(e)) => self.measured(|c| look::field_hit(c, e, *r, x, y)), _ => 0 } }
    fn field_down(&mut self, x: f32, y: f32, button: u8, double: bool, shift: bool) {
        if button == 2 {
            let e = self.m.edit.as_ref();
            let (some, any) = (e.is_some_and(|e| !e.chosen().is_empty()), e.is_some_and(|e| !e.was.is_empty()));
            let row = |label: &str, off: bool, id: u32| Row::Item { label: label.into(), sign: "", off, on: None, dot: None, id };
            return self.open_menu(x, y, "New name".into(), vec![row("Undo", !any, 1), Row::Line, row("Cut", !some, 2), row("Copy", !some, 3), row("Paste", false, 4), Row::Line, row("Select All", false, 5)], For::Field);
        }
        if button != 0 { return; }
        let at = self.field_hit(x, y);
        self.field_do(|e, _| if double { e.word(at) } else { e.go(at, shift) });
        self.field_drag = !double;
    }

    // ---------- the view options ----------
    fn options_at(&self) -> R { R::new(self.m.w as f32 / 2. - 134., self.m.st.top as f32 + 60., sheets::WIDE, sheets::HIGH) }
    fn open_options(&mut self) {
        self.options = Some(Options { icon: self.m.st.icon, sort: self.m.st.sort.clone(), on: None, keys: Some(Part::Size), seen: self.m.keys, solid: self.solid });
        self.want_paper();
    }
    fn close_options(&mut self) { self.options = None; self.options_drag = false; self.opts.hide(); }
    /// The glass under our own sheets: the blurred wallpaper, held only while one of them shows.
    fn want_paper(&mut self) {
        if self.solid || self.paper.is_some() || self.paper_asked { return; }
        self.paper_asked = true;
        let (app, s) = (self.app.clone(), self.s.clone());
        if !away(move || s.send(Msg::Paper(pics::wallpaper(&app, false).and_then(|b| Image::decode(&b))))) { self.s.send(Msg::Paper(None)); }
    }
    fn options_key(&mut self, vk: u16, m: Mods, now: f64) -> bool {
        let Some(o) = &mut self.options else { return false };
        let Some(at) = o.keys else { return false };
        o.seen = true;
        match vk {
            0x1b => self.close_options(),
            0x09 => {
                const ALL: [Part; 3] = [Part::Close, Part::Size, Part::Sort];
                let i = ALL.iter().position(|p| *p == at).unwrap_or(0);
                o.keys = Some(ALL[(i + if m.shift { 2 } else { 1 }) % 3]);
            }
            0x0d | 0x20 if at == Part::Close => self.close_options(),
            0x0d | 0x20 if at == Part::Sort => self.sort_menu(),
            _ => { let to = (at == Part::Size).then(|| sheets::size_by(o.icon, vk)).flatten(); if let Some(v) = to { self.resize(v, now); } }
        }
        true
    }
    fn resize(&mut self, v: i32, now: f64) { if v != self.m.st.icon { self.m.size(v, now); } }
    fn sort_menu(&mut self) {
        let r = self.options_at();
        let b = self.measured(|c| sheets::pick_place(c, r));
        let rows = self.m.sort_menu();
        self.open_menu(b.x, b.bottom() + 6., "Sort by".into(), rows, For::Sort);
    }
    fn options_input(&mut self, i: Input, now: f64) {
        let r = R::new(sheets::RIM, sheets::RIM, sheets::WIDE, sheets::HIGH);
        let part = |d: &Desk, x: f32, y: f32| d.measured(|c| sheets::part_at(c, r, x, y));
        match i {
            Input::Move { x, y } => {
                if self.options_drag { return self.resize(sheets::size_of(r, x), now); }
                let on = part(self, x, y);
                if let Some(o) = &mut self.options { o.on = on; }
            }
            Input::Leave => if let Some(o) = &mut self.options { o.on = None; },
            Input::Down { x, y, button: 0, .. } => {
                let on = part(self, x, y);
                self.come();
                if let Some(o) = &mut self.options { o.seen = false; o.keys = on.or(o.keys).or(Some(Part::Size)); }
                if on == Some(Part::Size) { self.options_drag = true; self.resize(sheets::size_of(r, x), now); }
            }
            Input::Up { x, y, button: 0 } => {
                if std::mem::take(&mut self.options_drag) { return; }
                match part(self, x, y) { Some(Part::Close) => self.close_options(), Some(Part::Sort) => self.sort_menu(), _ => {} }
            }
            Input::Lost => self.options_drag = false,
            _ => {}
        }
    }
    /// The desktop gets the keys, as when it is clicked: our small windows never have them.
    fn come(&self) { let h = HWND(self.s.hwnd() as _); unsafe { if GetForegroundWindow() != h { let _ = SetForegroundWindow(h); } } }

    // ---------- mouse ----------
    fn pointed(&mut self) {
        let (x, y) = self.mouse;
        self.s.cursor(if self.in_field(x, y) { Cursor::Text } else { Cursor::Arrow });
        // The words that did not fit come when the mouse rests on them.
        self.hint.hide();
        self.hints += 1;
        if self.inside && self.m.carry.is_none() && self.m.lasso.is_none() && self.hint_for(x, y).is_some() { self.s.after(500., Msg::Hint(self.hints)); }
    }
    fn hint_for(&self, x: f32, y: f32) -> Option<String> {
        let (x, y) = (f64::from(x), f64::from(y));
        if self.m.edit.is_some() { return None; }
        if self.m.tile().is_some_and(|t| x >= t.x && y >= t.y && x < t.x + t.w && y < t.y + t.h) { return Some("Show all in the Finder".into()); }
        self.m.hit(x, y).filter(|h| h.1).and_then(|h| self.m.names.get(&h.0)).filter(|n| n.cut).map(|n| n.full.clone())
    }
    fn show_hint(&mut self) {
        let (x, y) = self.mouse;
        let Some(text) = self.hint_for(x, y).filter(|_| self.inside && !self.menu_open()) else { return };
        const F: Font = Font::new(12., 400).line(16.);
        let (lines, wide) = self.measured(|c| { let l = c.broken(&text, &F, 320., 4); let w = l.iter().fold(0f32, |a, b| a.max(b.1)).ceil(); (l, w) });
        let r = R::new(8., 8., wide + 16., lines.len() as f32 * 16. + 8.);
        let at = R::new((x + 2.).min(self.m.w as f32 - r.w - 12.), if y + 20. + r.h > self.m.h as f32 - 8. { y - r.h - 14. } else { y + 12. }, r.w + 16., r.h + 16.);
        let look = self.look;
        self.hint.show(&self.s, (self.at.x, self.at.y), at, Box::new(move |c| {
            let (ground, ink, edge) = match look.forced { Some((g, i, _)) => (g, i, i), None if look.dark => (Colour::hex(0x2c2c2c), Colour::WHITE.a(0.92), Colour::WHITE.a(0.14)), None => (Colour::hex(0xf7f7f7), Colour::hex(0x15141a), Colour::BLACK.a(0.12)) };
            c.crisp(true);
            c.shadow(r, 5., 7., 2., Colour::BLACK.a(0.22));
            c.fill(r, 5., ground);
            c.stroke(r, 5., 1., edge);
            for (i, l) in lines.iter().enumerate() { c.text(&l.0, &F, R::new(r.x + 8., r.y + 4. + 16. * i as f32, r.w, 16.), ink, Align::Left); }
        }), Box::new(Vec::new));
    }

    // ---------- the picture ----------
    /// All that was asked for is done, and what looks different now is drawn.
    fn after(&mut self) {
        let t = now();
        for _ in 0..40 {
            if self.m.out.is_empty() { break; }
            for d in std::mem::take(&mut self.m.out) { self.does(d, t); }
        }
        if self.m.unlaid { let k = self.k; render(1., 1., k, |c| self.m.lay_names(&|s| c.measure(s, &look::NAME))); }
        self.frame(t);
        self.sheets();
        if self.ready.is_some_and(|r| r <= t || self.shelf.all_came()) { self.ready = None; desktop::arrived(); }
        // Whoever takes the icons of Windows away waits for ours: the window comes when they stand, so the first picture that reaches the screen has them.
        if !self.waits.is_empty() && self.m.g.is_some() && !self.comes { self.comes = true; self.s.show(true); self.s.once_shown(Msg::Painted); }
        // One look at the clock for all that has a time.
        let caret = self.m.edit.as_ref().filter(|_| !self.m.away).map(|_| { let b = blink(); self.caret + (((t - self.caret) / b).floor() + 1.) * b });
        let due = [self.m.due(), self.shelf.due(), self.ready, caret].into_iter().flatten().fold(f64::INFINITY, f64::min);
        if due < self.timer - 0.5 { self.timer = due; self.s.after((due - t).max(0.) + 0.5, Msg::Tick); }
    }
    fn mark(&self, p: &str, k: Marks) -> u64 {
        let mut h = DefaultHasher::new();
        (k.sel, k.ring, k.drop, k.dim, k.writes, k.away && k.sel, self.dress).hash(&mut h);
        self.pic_turn.get(p).hash(&mut h);
        self.v.halo.get(p).map(|v| v.to_bits()).hash(&mut h);
        if let Some(n) = self.m.names.get(p) { n.said.hash(&mut h); }
        self.m.g.as_ref().map(|g| g.icon).hash(&mut h);
        h.finish()
    }
    fn frame(&mut self, t: f64) {
        let Some(g) = self.m.g.clone() else { return };
        let (glide, still) = self.glide.take().map_or((None, vec![]), |g| (Some(g.0), g.1));
        let around = look::around(g.cell as f32, g.high as f32);
        let held: &[String] = self.m.carry.as_ref().map_or(&[], |c| &c.cells);
        let mut now_: HashMap<String, Seen> = HashMap::with_capacity(self.m.place.len());
        for (p, s) in self.m.place.iter().filter(|(p, _)| !held.iter().any(|h| h == p)) {
            let r = g.rect(s);
            now_.insert(p.into(), Seen { x: look::whole(r.x, self.k), y: look::whole(r.y, self.k), look: self.mark(p, look::marks(&self.m, p)) });
        }
        let mut dirty: Vec<R> = vec![];
        for (p, old) in &self.seen { if !now_.contains_key(p) { let (x, y) = self.glides.remove(p).map_or((old.x, old.y), |g| g.at(t, self.k)); dirty.push(around.moved(x, y)); } }
        for (p, new) in &now_ {
            let to = (new.x, new.y);
            let Some(old) = self.seen.get(p) else { self.glides.remove(p); dirty.push(around.moved(to.0, to.1)); continue };
            let moved = (old.x, old.y) != to;
            if moved || (glide == Some(false) && self.glides.contains_key(p)) {
                let from = self.glides.get(p).map_or((old.x, old.y), |g| g.at(t, self.k));
                if glide == Some(true) && !still.contains(p) && from != to { self.glides.insert(p.clone(), Glide { from, to, since: t }); } else { self.glides.remove(p); }
                dirty.push(around.moved(from.0, from.1).with(&around.moved(to.0, to.1)));
            } else if old.look != new.look { let (x, y) = self.glides.get(p).map_or(to, |g| g.at(t, self.k)); dirty.push(around.moved(x, y)); }
        }
        self.seen = now_;
        // The name field, the outline, the lasso and the tile.
        self.field = self.m.edit.as_ref().and_then(|e| self.m.place.get(&e.path).map(|s| (e, g.rect(s)))).map(|(e, r)| self.measured(|c| { let f = look::field_at(c, &e.text, r, g.icon as f32, self.m.w as f32); (f, look::field_lines(c, &e.text, f.w - 10.)) }));
        if self.field.is_none() { self.field_drag = false; }
        let caret = self.caret_shows(t);
        let new = Rest {
            land: self.m.land, lasso: self.m.lasso.as_ref().map(|l| l.area), dress: self.dress,
            tile: self.m.tile().map(|r| { let (x, y) = (f64::from(self.mouse.0), f64::from(self.mouse.1)); (r, self.m.more, g.is_blocked(g.last_spot()), self.inside && x >= r.x && y >= r.y && x < r.x + r.w && y < r.y + r.h) }),
            field: self.field.as_ref().zip(self.m.edit.as_ref()).map(|(f, e)| (f.0, e.text.clone(), e.from, e.to, caret)),
        };
        let css = |a: Area, by: f32| R::new(a.x as f32, a.y as f32, a.w as f32, a.h as f32).inset(-by);
        if new.land != self.rest.land { dirty.extend(self.rest.land.into_iter().chain(new.land).map(|a| css(a, 3.))); }
        match (self.rest.lasso, new.lasso) {
            (Some(a), Some(b)) if a != b => dirty.extend(between(css(a, 2.), css(b, 2.))),
            (a, b) if a != b => dirty.extend(a.into_iter().chain(b).map(|a| css(a, 3.))),
            _ => {}
        }
        if new.tile != self.rest.tile || new.dress != self.rest.dress { dirty.extend(self.rest.tile.iter().chain(&new.tile).map(|a| css(a.0, 14.))); }
        if new.field != self.rest.field || new.dress != self.rest.dress { dirty.extend(self.rest.field.iter().chain(&new.field).map(|a| a.0.inset(-18.))); }
        self.rest = new;
        for d in dirty { self.s.redraw_part(d); }
        self.carry(&g);
    }
    fn caret_shows(&self, t: f64) -> bool { self.m.edit.is_some() && !self.m.away && ((t - self.caret) / blink()) as i64 % 2 == 0 }
    /// What is in the hand has a window of its own, over the widgets: to move it nothing has to be drawn.
    fn carry(&mut self, g: &super::places::Grid) {
        let Some(h) = self.m.carry.as_ref().filter(|h| !h.cells.is_empty()) else { self.hand_key = 0; return self.hand.hide() };
        let mut key = DefaultHasher::new();
        for p in &h.cells { p.hash(&mut key); self.mark(p, look::marks(&self.m, p)).hash(&mut key); }
        let key = key.finish() | 1;
        let (dx, dy) = (h.dx as f32, h.dy as f32);
        if key == self.hand_key { return self.hand.place(&self.s, (self.at.x, self.at.y), self.hand_from.moved(dx, dy)); }
        let around = look::around(g.cell as f32, g.high as f32);
        let cells: Vec<_> = h.cells.iter().filter_map(|p| {
            let r = g.rect(self.m.place.get(p)?);
            Some((look::whole(r.x, self.k), look::whole(r.y, self.k), self.m.names.get(p)?.clone(), self.v.pics.get(p).cloned(), look::marks(&self.m, p), self.v.halo.get(p).copied().unwrap_or(1.)))
        }).collect();
        let Some(all) = cells.iter().map(|c| around.moved(c.0, c.1)).reduce(|a, b| a.with(&b)) else { return };
        // Whole pixels, or all in it gets soft.
        let (x, y) = (look::whole(all.x.into(), self.k), look::whole(all.y.into(), self.k));
        let from = R::new(x, y, (all.w * self.k).ceil() / self.k, (all.h * self.k).ceil() / self.k);
        let (cell, icon, look_) = (g.cell as f32, g.icon as f32, self.look);
        self.hand.show(&self.s, (self.at.x, self.at.y), from.moved(dx, dy), Box::new(move |c| for (x, y, n, pic, k, halo) in &cells {
            let (x, y) = (x - from.x, y - from.y);
            c.save();
            c.fade(around.moved(x, y), 0.8);
            look::cell(c, x, y, cell, icon, n, pic.as_ref(), *k, *halo, &look_);
            c.restore();
        }), Box::new(Vec::new));
        (self.hand_key, self.hand_from) = (key, from);
    }
    /// The sentence, the view options, and the tile when it lies over a widget.
    fn sheets(&mut self) {
        let (origin, w, h, look_, solid) = ((self.at.x, self.at.y), self.m.w as f32, self.m.h as f32, self.look, self.solid);
        if self.m.words != self.words {
            self.words.clone_from(&self.m.words);
            self.said.hide();
            if let Some(t) = &self.words { spoken::say(self.s.hwnd(), t); }
        }
        if self.words.is_some() && self.said.at.is_none() { self.want_paper(); }
        if let Some(text) = self.words.clone().filter(|_| self.said.at.is_none() && (solid || self.paper.is_some() || !self.paper_asked)) {
            let (sw, sh) = self.measured(|c| sheets::say_size(c, &text, w));
            let at = R::new((w - sw) / 2., h - self.m.st.bottom as f32 - 18. - sh, sw, sh).inset(-sheets::RIM);
            let (paper, words) = (self.paper.clone().filter(|_| !solid), text.clone());
            self.said.show(&self.s, origin, at, Box::new(move |c| sheets::say(c, R::new(sheets::RIM, sheets::RIM, sw, sh), &text, &Paper { image: paper.as_ref(), screen: R::new(-at.x, -at.y, w, h) }, &look_, solid)), Box::new(move || vec![Name::window(Role::Text, &words)]));
        }
        if let Some(o) = &mut self.options { (o.icon, o.solid) = (self.m.st.icon, solid); o.sort.clone_from(&self.m.st.sort); }
        if let Some(o) = self.options.clone().filter(|_| solid || self.paper.is_some() || !self.paper_asked) {
            let at = self.options_at().inset(-sheets::RIM);
            let mut key = DefaultHasher::new();
            let (open, said, k) = (self.sort_opens(), o.clone(), self.k);
            (format!("{o:?}{at:?}"), self.dress, open).hash(&mut key);
            let key = key.finish();
            if self.opts.at.is_none() || self.opts_key != key {
                self.opts_key = key;
                let paper = self.paper.clone().filter(|_| !solid);
                self.opts.show(&self.s, origin, at, Box::new(move |c| sheets::options(c, R::new(sheets::RIM, sheets::RIM, sheets::WIDE, sheets::HIGH), &o, &Paper { image: paper.as_ref(), screen: R::new(-at.x, -at.y, w, h) }, &look_)), Box::new(move || names::options(R::new(sheets::RIM, sheets::RIM, sheets::WIDE, sheets::HIGH), &said, open, k)));
            }
        }
        if self.words.is_none() && self.options.is_none() { self.paper = None; }
        match (self.rest.tile, &self.m.g) {
            (Some((r, more, true, hot)), Some(g)) => {
                let (cell, high, icon, halo) = (g.cell as f32, g.high as f32, g.icon as f32, self.v.halo.get("").copied().unwrap_or(1.));
                let at = R::new(look::whole(r.x, self.k), look::whole(r.y, self.k), cell, high).inset(-12.);
                let mut key = DefaultHasher::new();
                (more, hot, self.dress, halo.to_bits(), format!("{at:?}")).hash(&mut key);
                if self.tile.at.is_none() || self.tile_key != key.finish() {
                    self.tile_key = key.finish();
                    let name = names::more(&self.m, R::new(12., 12., cell, high));
                    self.tile.show(&self.s, origin, at, Box::new(move |c| look::tile(c, 12., 12., cell, high, icon, more, true, hot, halo, &look_)), Box::new(move || vec![name.clone()]));
                }
            }
            _ => self.tile.hide(),
        }
    }
    // ---------- the old page over ours ----------
    fn page_comes(&mut self, why: Option<Why>, t: f64) {
        let old = self.coming.take().filter(|c| c.until > t);
        if old.is_none() {
            self.m.page_comes(t);
            (self.field_drag, self.in_field, self.double) = (false, 0, false);
            MENUS.fetch_add(1, SeqCst);
            if let Some((m, _)) = self.menu.take() { m.close(); }
        }
        // A widget never takes the keys. They come here, not to the program in front: the letters are for the note.
        if matches!(why, Some(Why::Write(_))) { self.come(); }
        let typed = old.as_ref().filter(|c| why.is_none() || why == c.why).map_or(String::new(), |c| c.typed.clone());
        self.coming = Some(Coming { why: why.or_else(|| old.and_then(|c| c.why)), until: t + PATIENCE, typed });
    }
    /// The keys and the clicks are not for the icons now.
    fn deaf(&self, t: f64) -> bool { self.m.editing || self.coming.as_ref().is_some_and(|c| c.until > t) }
    fn typed(&mut self, c: char) {
        let Some(k) = self.coming.as_mut().filter(|k| matches!(k.why, Some(Why::Write(_))) && k.typed.len() < 4000) else { return };
        match c { '\r' => k.typed.push('\n'), '\u{8}' => { k.typed.pop(); } c if !c.is_control() => k.typed.push(c), _ => {} }
    }
    /// The old page is over ours: nothing of ours shows. A name that nobody has finished is none. What waits is saved before, and nothing after.
    fn hide(&mut self) {
        self.m.end_edit(false, now());
        self.m.flush();
        (self.m.editing, self.m.asleep) = (true, true);
        self.m.let_go();
        self.m.words = None;
        self.close_options();
        if let Some((m, _)) = self.menu.take() { m.close(); }
        for h in [&mut self.hand, &mut self.said, &mut self.tile, &mut self.hint] { h.hide(); }
        self.s.show(false);
    }
    fn anew(&mut self, g: Given, before: Option<String>) {
        let old = std::mem::replace(&mut self.m, Model::new(Given::default(), 1., 1., None, 0.));
        self.m = old.again(g, before.as_deref(), now());
        self.coming = None;
        // Nothing of before is on the sheet any more: every icon is drawn again, also where it stood already.
        (self.seen, self.glides, self.rest, self.glide) = (HashMap::new(), HashMap::new(), Rest::default(), None);
        self.waits_for = None;
        self.covers();
        self.m.start();
    }
}
/// The strips that two rectangles with a corner in common do not share.
fn between(a: R, b: R) -> Vec<R> {
    let (all, mut out) = (a.with(&b), vec![]);
    let mut strip = |x1: f32, y1: f32, x2: f32, y2: f32| if x2 - x1 > 0.01 && y2 - y1 > 0.01 { out.push(R::new(x1 - 3., y1 - 3., x2 - x1 + 6., y2 - y1 + 6.)); };
    strip(a.x.min(b.x), all.y, a.x.max(b.x), all.bottom());
    strip(a.right().min(b.right()), all.y, a.right().max(b.right()), all.bottom());
    strip(all.x, a.y.min(b.y), all.right(), a.y.max(b.y));
    strip(all.x, a.bottom().min(b.bottom()), all.right(), a.bottom().max(b.bottom()));
    out
}
fn blink() -> f64 { let t = unsafe { GetCaretBlinkTime() }; if t == 0 || t > 5000 { 1e9 } else { f64::from(t) } }

fn item(r: Row) -> menu::Item {
    use menu::Item as I;
    match r {
        Row::Line => I::line(),
        Row::Item { label, sign, off, on, dot, id } => {
            let mut i = I::new(label, id).off(off);
            if !sign.is_empty() { i = i.symbol(sign); }
            if let Some(on) = on { i = i.checked(on); }
            if let Some(d) = dot { i = i.dot(look::tag_colour(&d)); }
            i
        }
        Row::Dots(l) => I::dots(l.into_iter().map(|(name, on, id)| I::new(name.clone(), id).dot(look::tag_colour(&name)).checked(on)).collect()),
        Row::Sub { label, sign, rows } => { let i = I::sub(label, rows.into_iter().map(item).collect()); if sign.is_empty() { i } else { i.symbol(sign) } }
    }
}

impl Face for Desk {
    type Msg = Msg;
    fn names(&self) -> Vec<Name> { self.said_names() }
    fn act(&mut self, id: u64, a: Act, s: &Sheet<Msg>) -> bool { self.asked_of(id, a, s) }
    fn paint(&mut self, c: &mut Canvas, t: f64) -> bool {
        // So little that nobody sees it, but the mouse does not go through.
        c.fill(c.part(), 0., Colour::BLACK.a(0.004));
        let k = self.k;
        look::icons(c, &self.m, &self.v, &self.look, &|p| self.glides.get(p).map(|g| g.at(t, k)));
        #[cfg(test)]
        self.drew(c.part());
        if let (Some((r, more, false, hot)), Some(g)) = (self.rest.tile, &self.m.g) { look::tile(c, look::whole(r.x, k), look::whole(r.y, k), g.cell as f32, g.high as f32, g.icon as f32, more, false, hot, self.v.halo.get("").copied().unwrap_or(1.), &self.look); }
        if let Some(l) = self.rest.lasso { look::lasso(c, l, &self.look); }
        if let (Some((r, _)), Some(e)) = (&self.field, &self.m.edit) { look::field(c, e, *r, self.rest.field.as_ref().is_some_and(|f| f.4), &self.look); }
        self.glides.values().any(|g| t < g.since + GLIDE)
    }
    fn input(&mut self, i: Input, _: &Sheet<Msg>) {
        let t = now();
        match i {
            Input::Move { x, y } => {
                (self.mouse, self.inside) = ((x, y), true);
                if self.field_drag { let at = self.field_hit(x, y); self.field_do(|e, _| e.go(at, true)); }
                else { let held = self.m.held & 1 == 1; self.m.moved(x.into(), y.into(), held, mods(), t); }
                self.pointed();
            }
            Input::Leave => { self.inside = false; self.pointed(); }
            Input::Down { .. } | Input::Up { .. } if self.deaf(t) => {}
            Input::Down { x, y, button, double, ctrl, shift } => {
                self.mouse = (x, y);
                self.hints += 1;
                self.hint.hide();
                MENUS.fetch_add(1, SeqCst); // one that is on its way does not open any more
                if let Some(o) = &mut self.options { o.keys = None; }
                if self.in_field(x, y) { self.in_field |= 1 << button; self.field_down(x, y, button, double, shift); }
                else { self.double = double && button == 0; self.m.down(x.into(), y.into(), button, Mods { ctrl, shift, alt: false }, t); }
                self.caret = if self.m.edit.is_some() { self.caret } else { t };
            }
            Input::Up { x, y, button } => {
                // Pressed in the name field: no icon was meant, and the field has a menu of its own.
                if self.in_field & 1 << button != 0 { self.in_field &= !(1 << button); self.field_drag = false; return self.after(); }
                self.m.up(x.into(), y.into(), button, mods(), t);
                if std::mem::take(&mut self.double) { self.m.double(x.into(), y.into(), t); }
            }
            Input::Lost => { (self.field_drag, self.in_field, self.double) = (false, 0, false); self.m.lost(); }
            _ => {}
        }
        self.after();
    }
    fn told(&mut self, m: Msg, s: &Sheet<Msg>) {
        let t = now();
        #[cfg(test)]
        { self.told += 1; }
        match m {
            Msg::Listed(l) => self.m.listed(l, t),
            Msg::Did(id, r) => self.m.did(id, r, t),
            Msg::Out(id, out) => self.m.went(id, out),
            Msg::Back(id, how) => self.m.came_back(id, how, t),
            Msg::Pic(p, w, g) => if self.shelf.came(&p, &w, &g, t) { self.v.pics.insert(p.clone(), g.pic); *self.pic_turn.entry(p).or_default() += 1; },
            Msg::Bin(full) => if self.full != full { self.full = full; self.pictures(); },
            Msg::Tags(v) => self.m.set_tags(&v),
            Msg::Given(g) => { let room = (g.top, g.bottom) != (self.m.st.top, self.m.st.bottom); self.m.changed(*g, t); if room { self.covers(); } }
            Msg::Folder => self.m.folder_changed(),
            Msg::Widgets(l, o) => { self.cards = (l, o); self.covers(); s.after(1500., Msg::Lend); if let Some(w) = &mut self.waits_for { w.0 = true; } self.read_first(false); }
            Msg::Begin => self.read_first(true),
            // Files can be let go on a widget as well: they come to the nearest place beside it, as in the page.
            Msg::Lend => self.drops.cards(),
            Msg::Dress => { self.dressed(); self.pictures(); }
            Msg::Wall(read) => self.lit(read),
            Msg::Light(turn, l) => if turn == self.light_turn { self.light = l; self.lit(false); if let Some(w) = &mut self.waits_for { w.1 = true; } self.read_first(false); },
            Msg::Signs(l) => { self.signs = l; if self.m.g.is_some() { self.m.draw(false, t); } }
            Msg::Over(files, x, y, force) => self.m.drag_over(files, x, y, force),
            Msg::Left => self.m.drag_left(),
            Msg::Fell(files, x, y, force) => self.m.drag_fell(files, x, y, force, t),
            Msg::Opened(turn, menu) => if MENUS.load(SeqCst) == turn { self.menu = Some((menu, self.menu_for)); } else { menu.close(); },
            Msg::Chose(turn, id) => if MENUS.load(SeqCst) == turn || id.is_some() { self.chose(id, t); },
            Msg::Paper(i) => { self.paper = i; self.paper_asked = false; if self.paper.is_none() { self.solid = true; } }
            Msg::Slip(_, Input::Down { .. } | Input::Up { .. }) if self.deaf(t) => {}
            Msg::Slip(Kind::Options, i) => self.options_input(i, t),
            Msg::Slip(Kind::Tile, i) => {
                // The tile over a widget: the same as when it lies in our own window.
                let Some(at) = self.tile.at else { return };
                match i {
                    Input::Move { x, y } => { (self.mouse, self.inside) = ((at.x + x, at.y + y), true); }
                    Input::Leave => self.inside = false,
                    Input::Down { x, y, button: 0, .. } => self.m.down((at.x + x).into(), (at.y + y).into(), 0, Mods::default(), t),
                    Input::Up { x, y, button: 0 } => self.m.up((at.x + x).into(), (at.y + y).into(), 0, Mods::default(), t),
                    Input::Lost => self.m.lost(),
                    _ => {}
                }
            }
            Msg::Slip(..) => {}
            Msg::Say(e) => self.m.fail(&e, t),
            Msg::Tick => { self.timer = f64::INFINITY; self.m.tick(t); for (p, w) in self.shelf.again(t) { self.fetch(p, w); } }
            Msg::Hint(n) => if n == self.hints { self.show_hint(); },
            Msg::Painted => { self.comes = false; for w in self.waits.drain(..) { let _ = w.send(()); } }
            Msg::Fit(at, k) => {
                let other = (at.x, at.y, at.w, at.h) != (self.at.x, self.at.y, self.at.w, self.at.h) || k as f32 != self.k;
                s.place(at.x, at.y, at.w, at.h);
                if other {
                    (self.at, self.k) = (at, k as f32);
                    if let Some((m, _)) = self.menu.take() { m.close(); }
                    self.m.unlaid = true;
                    self.m.resized(f64::from(at.w) / k, f64::from(at.h) / k, t);
                    self.covers();
                    self.lit(true); // the wallpaper is cut in another way now
                    s.redraw();
                }
            }
            Msg::Show(tx) => self.waits.push(tx),
            Msg::Away => { self.comes = false; self.waits.clear(); s.show(false); }
            Msg::Ping => desktop::alive_told(),
            Msg::Settle(tx) => { self.m.flush(); self.after(); return in_turn(move || { let _ = tx.send(()); }); }
            Msg::Coming(why) => self.page_comes(why, t),
            Msg::Stays => self.coming = None,
            Msg::Hide(tx) => { let typed = self.coming.take().map_or(String::new(), |c| c.typed); self.hide(); let _ = tx.send(typed); }
            Msg::Anew(g, before) => self.anew(*g, before),
            #[cfg(test)]
            Msg::Try(f) => f(self),
        }
        self.after();
    }
    fn message(&mut self, m: u32, w: usize, l: isize, s: &Sheet<Msg>) -> Option<isize> {
        let t = now();
        match m {
            WM_WINDOWPOSCHANGING => { slips::comes_where_it_lies(l); None }
            WM_MOUSEMOVE => { self.buttons(down_now(w)); None }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => { self.buttons(down_now(w) & !1); None }
            WM_MBUTTONDOWN | WM_MBUTTONDBLCLK => { self.buttons(down_now(w) & !2); None }
            WM_RBUTTONDOWN | WM_RBUTTONDBLCLK => { self.buttons(down_now(w) & !4); None }
            WM_KEYDOWN | WM_SYSKEYDOWN | WM_SYSCHAR if self.deaf(t) => { self.eat = false; Some(0) }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let (vk, mut k, repeat) = (w as u16, mods(), l >> 30 & 1 == 1);
                self.eat = false;
                if self.menu_open() { return Some(0); }
                // AltGr is Ctrl and Alt together, and makes letters.
                let altgr = k.ctrl && k.alt && down(VK_RMENU.0);
                if altgr { k = Mods { ctrl: false, alt: false, ..k }; }
                let done = if self.m.edit.is_some() { self.field_key(vk, k, t) } else if self.options_key(vk, k, t) { true } else if altgr { false } else { self.m.key(vk, k, repeat, t) };
                self.eat = done;
                let lead = self.m.lead.clone();
                self.after();
                if done { self.speak(lead); }
                (done || m == WM_KEYDOWN).then_some(0)
            }
            WM_CHAR => {
                let unit = w as u16;
                let first = std::mem::replace(&mut self.half, if (0xd800..0xdc00).contains(&unit) { unit } else { 0 });
                let both = [first, unit];
                let c = char::decode_utf16(both[usize::from(first == 0)..].iter().copied()).next().and_then(Result::ok);
                if self.deaf(t) { if let Some(c) = c { self.typed(c); } return Some(0); }
                let Some(c) = c.filter(|c| !c.is_control() && !self.eat && !self.menu_open()) else { return Some(0) };
                if self.m.edit.is_some() { self.field_do(|e, _| e.put(c.encode_utf8(&mut [0; 4]))); }
                else if self.options.as_ref().is_none_or(|o| o.keys.is_none()) { self.m.text(c, t); }
                self.after();
                Some(0)
            }
            WM_KEYUP => { self.eat = false; None }
            // Alt with a key that was ours: no sound.
            WM_SYSCHAR if self.eat => Some(0),
            WM_IME_STARTCOMPOSITION => { self.place_ime(s.hwnd()); None }
            WM_SETFOCUS => { self.m.front(true, t); self.caret = t; desktop::front_told(&self.app, true); self.after(); None }
            // Only grey, and the caret rests: a drag or a lasso goes on, and a name that is being written waits.
            WM_KILLFOCUS => { self.m.front(false, t); self.hints += 1; self.hint.hide(); desktop::front_told(&self.app, false); self.after(); Some(0) }
            WM_SETTINGCHANGE | WM_SYSCOLORCHANGE | WM_THEMECHANGED => { s.send(Msg::Dress); None }
            _ => None,
        }
    }
}
/// The buttons that Windows says are down, counted as the model does: left 1, middle 2, right 4.
fn down_now(w: usize) -> u8 { (w & 1 | (w >> 4 & 1) << 1 | (w >> 1 & 1) << 2) as u8 }
impl Desk {
    /// A button that came up where nobody heard it is not held any more. The kit thinks so too, as soon as the mouse is given back.
    fn buttons(&mut self, is: u8) {
        if self.in_field & !is != 0 { (self.field_drag, self.in_field) = (false, self.in_field & is); }
        if !self.m.buttons(is) { return; }
        self.double = false;
        unsafe { if GetCapture().0 as isize == self.s.hwnd() { let _ = ReleaseCapture(); } }
        self.after();
    }
    /// For a screen reader: which one the keys have chosen.
    fn speak(&self, before: Option<String>) {
        if self.m.lead == before { return; }
        let Some(e) = self.m.lead.as_ref().and_then(|p| self.m.entry(p)) else { return };
        spoken::say(self.s.hwnd(), &names::icon(&self.m, e));
    }
    /// The window in which Chinese or Japanese is put together stands at the caret.
    fn place_ime(&self, h: isize) {
        #[repr(C)]
        struct Form { style: u32, at: POINT, area: windows::Win32::Foundation::RECT }
        #[link(name = "imm32")]
        extern "system" { fn ImmGetContext(h: HWND) -> isize; fn ImmReleaseContext(h: HWND, c: isize) -> i32; fn ImmSetCompositionWindow(c: isize, f: *const Form) -> i32; }
        let (Some((r, lines)), Some(e)) = (&self.field, &self.m.edit) else { return };
        let line = lines.iter().rposition(|l| l.start <= e.to).unwrap_or(0);
        let x = self.measured(|c| { let s = e.text[lines[line].clone()].trim_end_matches(' '); r.x + (r.w - c.measure(s, &look::NAME)).max(10.) / 2. + c.measure(&e.text[lines[line].start..e.to], &look::NAME) });
        let y = r.y + 1. + 16. * line as f32 - look::field_top(lines, e.to, r.h);
        let at = POINT { x: (x * self.k) as i32, y: (y * self.k) as i32 };
        unsafe {
            let c = ImmGetContext(HWND(h as _));
            if c != 0 { ImmSetCompositionWindow(c, &Form { style: 2, at, area: Default::default() }); ImmReleaseContext(HWND(h as _), c); }
        }
    }
}
#[cfg(test)]
impl Desk {
    pub fn scale(&self) -> f64 { self.k.into() }
    fn drew(&mut self, part: R) {
        self.on_sheet.retain(|_, at| !part.has(at.0, at.1));
        if let Some(g) = &self.m.g { for (p, s) in self.m.place.iter() { let r = g.rect(s); let at = ((r.x + r.w / 2.) as f32, r.y as f32 + 30.); if part.has(at.0, at.1) { self.on_sheet.insert(p.into(), at); } } }
    }
    /// The icons that somebody sees now, by name.
    pub fn on_sheet(&self) -> Vec<String> { let mut l: Vec<String> = self.on_sheet.keys().map(|p| p.rsplit('\\').next().unwrap_or(p).to_string()).collect(); l.sort(); l }
    pub fn close_menu(&mut self) -> bool { self.menu.take().is_some_and(|m| { m.0.close(); m.1 == For::Field }) }
    pub fn field_middle(&self) -> Option<(i32, i32)> { self.field.as_ref().map(|f| (((f.0.x + f.0.w / 2.) * self.k) as i32, ((f.0.y + 9.) * self.k) as i32)) }
    pub fn typed_so_far(&self) -> String { self.coming.as_ref().map_or(String::new(), |c| c.typed.clone()) }
    pub fn is_deaf(&self) -> bool { self.deaf(now()) }
    pub fn told_so_far(&self) -> usize { self.told }
    pub fn pictures_there(&self) -> usize { self.v.pics.values().filter(|p| p.image.is_some()).count() }
    pub fn takers(&self) -> usize { self.drops.windows() }
    pub fn drop_target(&self) -> windows::Win32::System::Ole::IDropTarget { self.drops.target() }
}
impl Drop for Desk {
    fn drop(&mut self) {
        self.m.flush();
        for d in std::mem::take(&mut self.m.out) { if matches!(d, Do::Save { .. } | Do::Shows(_)) { self.does(d, 0.); } }
        for h in [&mut self.hand, &mut self.said, &mut self.opts, &mut self.tile, &mut self.hint] { h.close(); } if let Some((m, _)) = self.menu.take() { m.close(); } }
}
