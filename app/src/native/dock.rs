//! The dock, drawn: ui/dock.js and ui/dock.css without a browser. This file has the window, the threads and the way to the rest of Mac_into_pc; what the dock
//! does is in dock/core.rs. Its window is as high as the row with its names; what opens above it has a sheet of its own (dock/above.rs).
use std::sync::{atomic::{AtomicBool, Ordering::SeqCst}, Arc, Mutex};
use tauri::{AppHandle, Manager};
use vt_draw::{menu::{self, Item, Menu}, now, Act, Canvas, Colour, Face, Image, Input, Look2, Name, Sheet, R};
use vt_files::ops::What as Work;
use vt_win::{Rect, WindowInfo};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::{Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL}, WindowsAndMessaging::*};

use super::{hud::{asked, glass::{self, Ground, Sort, Wish}, moves::EASE, spoken}, join, pics as pictures, Word};
use crate::{commands, dock::DockItem, finder, genie, lens, mouse, notes::Notes, peek, settings::{IconStyle, Skin, Theme}, state::{lock, log, AppState}};

mod above;
mod core;
mod drop;
mod faces;
mod fan;
mod geo;
mod pics;
mod plate;
mod row;
#[cfg(test)]
mod stage;
#[cfg(test)]
mod tests;

use above::{Above, Content, File, Say, Show};
use core::{Do, Dock, Kind, Line, Mark, Order, Pick, Set, What};
use pics::{Icons, Photo, Pic, Want};
use plate::Strip;

/// What the settings, the light of the desktop and Windows want of the dock.
#[derive(Clone, Debug, PartialEq)]
struct Mood { set: Set, dark: bool, skin: Skin, amount: f64, face: faces::Look, tiles: bool, lit: Colour, turn: u64, paper: u32, forced: Option<asked::Forced> }

enum Msg {
    /// Something that colours the plate has changed.
    Dress, Word(Word), Mood(Box<Mood>), Choices(core::Choices), Items(u64, Result<Vec<DockItem>, String>), Refresh, Front(Option<WindowInfo>), Notes(Option<Vec<String>>), Bin(Option<u64>),
    /// An icon has come, or none. False: it only stands in for a better one.
    Icon(Want, Option<Pic>, bool),
    Paper(Strip), Files(u64, Result<Vec<vt_files::Item>, String>), Pile(String, String, Vec<Photo>), Peeked(i64, Option<Image>), Done(Do, Result<(), String>),
    /// What lies behind the sheet that is to open, and where that picture was taken (css px of the room).
    Ground(u64, Option<Ground>), AppIcon(String, Option<Image>), Picture(u64, usize, Option<Image>),
    Menu(u64, Menu), Chosen(u64, Option<u32>), Picked(u64, String, Pick), OnSheet(bool),
    /// Files from outside are over the dock (css px of the room), have left it, or were let go.
    #[cfg(test)]
    Try(Box<dyn FnOnce(&mut Bar) + Send>),
    Over(f64, f64, Vec<String>), Gone, Dropped { x: f64, y: f64, files: Vec<String>, copy: bool },
}

const LOOK: Look2 = Look2 { title: "Mac_into_pc dock", topmost: true, through: false, focusable: false, class: "MacIntoPcDock" };
const SHEET: Look2 = Look2 { title: "Mac_into_pc dock sheet", topmost: true, through: false, focusable: false, class: "MacIntoPcDockSheet" };
const TIMER: usize = 0x5e1f;

pub fn start(app: &AppHandle) {
    let theirs = app.clone();
    let sheet = match vt_draw::open(LOOK, move |s| Bar::new(Some(theirs), s.clone())) { Ok(s) => s, Err(e) => return log(&format!("the dock is not there: {e}")) };
    sheet.lean(true);
    let hear = |name: &str, make: fn(&str) -> Option<Msg>| { let s = sheet.clone(); super::hear(app, name, move |p| if let Some(m) = make(p) { s.send(m); }); };
    hear("windows-changed", |_| Some(Msg::Refresh));
    hear("bin-changed", |p| Some(Msg::Bin(serde_json::from_str::<serde_json::Value>(p).ok()?["items"].as_u64())));
    hear("notes-changed", |p| { let v: serde_json::Value = serde_json::from_str(p).ok()?; Some(Msg::Notes(Some(if v["access"] == "allowed" { v["items"].as_array()?.iter().map(|n| n["app_id"].as_str().unwrap_or("").to_string()).collect() } else { vec![] }))) });
    for name in ["settings-changed", "look-changed", "front-changed"] {
        let (ours, s) = (app.clone(), sheet.clone());
        let front = name == "front-changed";
        super::hear(app, name, move |_| { let (app, s) = (ours.clone(), s.clone()); crate::background::aside(move || if front { s.send(Msg::Front(lock(&app.state::<AppState>().front).clone())) } else { tell_mood(&app, &s) }); });
    }
    if !app.state::<AppState>().dir.join(CHOICES).exists() { take_over(app, &sheet); }
    let (s, theirs) = (sheet.clone(), app.clone());
    crate::background::aside(move || tell_mood(&theirs, &s));
    let s = sheet.clone();
    join(app, "dock", sheet.hwnd(), move |w| s.send(Msg::Word(w)));
    ask(app, &sheet, Order::AskNotes);
}

/// One reading at a time, so that the newest one comes last.
fn tell_mood(app: &AppHandle, s: &Sheet<Msg>) {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = lock(&ONE);
    s.send(Msg::Mood(Box::new(mood(app))));
}
fn mood(app: &AppHandle) -> Mood {
    let st = app.state::<AppState>();
    let s = lock(&st.settings).clone();
    let look = lock(&st.look).clone();
    let [r, g, b] = glass::accent(app);
    let accent = Colour::rgb(r, g, b);
    let calm = asked::opaque() || asked::contrast();
    // Changes with all that gives an icon another picture.
    let turn = { use std::hash::{DefaultHasher, Hash, Hasher}; let mut h = DefaultHasher::new(); format!("{:?}{}{}{:?}{:?}", s.icon_style, s.icon_pack, s.icon_tiles, s.icon_custom, (s.icon_style == IconStyle::Tinted).then_some((r, g, b))).hash(&mut h); h.finish() };
    Mood {
        set: Set { size: if s.icon_size == 0 { 54. } else { s.icon_size as f64 }, magnify: s.magnify, still: asked::still(), date: s.dock_date, bin: s.dock_bin, finder: s.finder },
        dark: match s.theme { Theme::Auto => look.dark, Theme::Dark => true, Theme::Light => false }, skin: if calm { Skin::Solid } else { s.skin }, amount: s.glass_amount as f64 / 100.,
        face: faces::Look { style: s.icon_style, accent }, tiles: s.icon_tiles, lit: glass::lit(app), turn, paper: look.wallpaper, forced: asked::Forced::now(),
    }
}

// ---------- work that is not done on the thread of the window ----------
fn ask(app: &AppHandle, s: &Sheet<Msg>, o: Order) {
    let (app, s) = (app.clone(), s.clone());
    tauri::async_runtime::spawn(async move {
        s.send(match o {
            Order::Ask(turn) => Msg::Items(turn, commands::dock_items(app).await),
            Order::AskBin => Msg::Bin(peek::bin_state().await.ok().map(|b| b.items)),
            Order::AskNotes => Msg::Notes(crate::notes::notes(app).await.ok().map(|n: Notes| if n.access == "allowed" { n.items.into_iter().map(|n| n.app_id).collect() } else { vec![] })),
            Order::Files { turn, path } => Msg::Files(turn, commands::folder_items(path, ALL).await),
            Order::Do(d) => { let r = perform(&app, &d).await; Msg::Done(d, r) }
            _ => return,
        });
    });
}
/// `folder_items` gives no more.
const ALL: usize = 500;

async fn perform(app: &AppHandle, d: &Do) -> Result<(), String> {
    let app = app.clone();
    let name = |k: Kind| if k == Kind::Folder { "folder" } else { "app" }.to_string();
    match d.clone() {
        Do::Launch { target, .. } | Do::OpenFile(target) => commands::launch(app, target, None).await,
        Do::Finder { .. } => finder::finder_open(app, None).await,
        Do::Look(path) => commands::quicklook(app, path).await,
        Do::Window { hwnd, action } => commands::window_action(app, hwnd, action.into()).await,
        // When one refuses, the others still get their turn.
        Do::Each { all, action, .. } => { let mut bad = Ok(()); for hwnd in all { let r = commands::window_action(app.clone(), hwnd, action.into()).await; if bad.is_ok() { bad = r; } } bad }
        Do::Pin { target, name: n, kind, .. } => commands::dock_pin(app, target, n, name(kind)).await,
        Do::PinAt { e, ids } => {
            commands::dock_pin(app.clone(), e.target.clone(), e.name.clone(), name(e.kind)).await?;
            let made = commands::dock_items(app.clone()).await?.into_iter().find(|x| x.pinned && x.target == e.target);
            if let Some(m) = made { commands::dock_reorder(app, core::with_new_id(&ids, &e.id, &m.id)).await?; }
            Ok(())
        }
        Do::Unpin { e, .. } => commands::dock_unpin(app, e.id).await,
        Do::Reorder(ids) => commands::dock_reorder(app, ids).await,
        Do::Reveal { path, .. } => commands::reveal(path).await,
        Do::Launchpad => commands::open_window(app, "launchpad".into(), None).await,
        Do::Settings(page) => commands::open_window(app, "settings".into(), Some(page.into())).await,
        Do::Today(x) => commands::open_panel(app, "today".into(), x).await,
        Do::Files { files, to } => commands::run(move || put(&app, &files, to)).await,
    }
}
/// Files that were let go over an icon.
fn put(app: &AppHandle, files: &[String], to: core::Drop) -> Result<(), String> {
    let work = |what, dir: Option<&str>, how| finder::act(app, 0, what, files, dir, how).map(|_| ());
    match to {
        core::Drop::With { target, .. } => commands::open_target(app, &target, Some(&files.iter().map(|f| format!("\"{f}\"")).collect::<Vec<_>>().join(" "))),
        _ if app.state::<AppState>().safe => Err("This is a safe run: files are only shown, not changed.".into()),
        core::Drop::Trash => work(Work::Trash, None, None),
        core::Drop::Into { path, copy } => work(Work::Drop, Some(&path), copy.then_some("copy")),
    }
}

/// The choices of the user how folders are shown, by their path. The page kept them in the store of the browser.
const CHOICES: &str = "dock.json";
fn choices(dir: &std::path::Path) -> core::Choices { std::fs::read(dir.join(CHOICES)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default() }
fn save(dir: &std::path::Path, c: &core::Choices) {
    let temp = dir.join(format!("{CHOICES}.new"));
    let done = serde_json::to_vec_pretty(c).map_err(std::io::Error::other).and_then(|b| std::fs::write(&temp, b)).and_then(|()| std::fs::rename(&temp, dir.join(CHOICES)));
    if let Err(e) = done { log(&format!("how folders are shown in the dock could not be kept: {e}")); }
}

/// Brings over once what the page had kept: the first page that opens after the change is asked, since all pages share that store.
fn take_over(app: &AppHandle, s: &Sheet<Msg>) {
    static DONE: AtomicBool = AtomicBool::new(false);
    for (event, label) in [("panel-view", "panel"), ("search-open", "search"), ("apps-open", "apps")] {
        let (ours, s) = (app.clone(), s.clone());
        super::hear(app, event, move |_| {
            if DONE.load(SeqCst) { return; }
            let (app, s) = (ours.clone(), s.clone());
            crate::background::aside(move || {
                let Some(w) = app.get_webview_window(label) else { return };
                let _ = w.eval_with_callback("/tauri/.test(location.href) ? JSON.stringify(Object.fromEntries(['stack-views', 'stack-shows'].map((k) => [k, JSON.parse(localStorage.getItem(k)) ?? {}]))) : null", move |a| {
                    if let Some(c) = answered(&a) { if !DONE.swap(true, SeqCst) { s.send(Msg::Choices(c)); } }
                });
            });
        });
    }
}
/// The answer is a text in JSON that is JSON itself. None: that page was not there yet.
fn answered(a: &str) -> Option<core::Choices> { serde_json::from_str(&serde_json::from_str::<Option<String>>(a).ok()??).ok() }

// ---------- the glass under the plate ----------
/// Windows blurs what lies behind an empty window of its own, right under that of the dock: a window that is drawn as pixels can have none.
struct Pane { h: isize, on: bool, told: Option<String>, rest: Option<f64>, place: (i32, i32, i32, i32) }
unsafe extern "system" fn pane_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT { if m == WM_NCHITTEST { return LRESULT(HTTRANSPARENT as isize); } DefWindowProcW(h, m, w, l) }
impl Pane {
    fn new() -> Pane {
        let make = || -> windows::core::Result<HWND> { unsafe {
            let i = GetModuleHandleW(None)?;
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(pane_proc), hInstance: i.into(), lpszClassName: w!("MacIntoPcDockGlass"), ..Default::default() });
            let ex = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED;
            vt_win::upright::stay_up();
            CreateWindowExW(ex, w!("MacIntoPcDockGlass"), w!("Mac_into_pc dock glass"), WS_POPUP, 0, 0, 1, 1, None, None, Some(i.into()), None)
        } };
        Pane { h: make().map_or(0, |h| h.0 as isize), on: false, told: None, rest: None, place: (0, 0, 0, 0) }
    }
    /// Right under the dock, wherever that stands now.
    fn put(&self, dock: isize, show: bool) {
        if self.h == 0 { return; }
        let (x, y, w, h) = self.place;
        let _ = unsafe { SetWindowPos(HWND(self.h as _), Some(HWND(dock as _)), x, y, w, h, SWP_NOACTIVATE | SWP_NOOWNERZORDER | if show { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW }) };
    }
}
impl std::ops::Drop for Pane { fn drop(&mut self) { if self.h != 0 { unsafe { let _ = DestroyWindow(HWND(self.h as _)); } } } }

// ---------- the window ----------
struct Bar {
    app: Option<AppHandle>, s: Sheet<Msg>, core: Dock, icons: Icons, look: row::Look, mood: Option<Mood>, strip: Strip, strip_for: Option<(u32, [i64; 4])>, today: faces::Face,
    /// Of the whole room, physical px. high: of our window at present.
    area: Rect, high: i32, shown: bool, backed: bool, frosted: bool, pane: Option<Pane>, drops: Option<drop::Hold>,
    above: Option<Sheet<Say>>, ground: Option<Arc<Ground>>, ground_for: u64, ground_what: What, icon: Option<(String, Option<Image>)>,
    menu: Option<Menu>, picks: Vec<Pick>, timer: f64,
    /// Places above the row that were drawn last, and when all of ours will have left the screen where a sheet or a menu comes.
    flew: Vec<R>, clear: f64,
    /// Pictures of files on their way to the sheet, for which opening it stands there, and its glass with the place it was made for.
    came: Vec<(usize, Option<Image>)>, sheet_for: u64, kept: Option<(R, bool, glass::Pane)>,
}

impl Bar {
    fn new(app: Option<AppHandle>, s: Sheet<Msg>) -> Bar {
        let mut core = Dock::new();
        if let Some(a) = &app { core.choices = choices(&a.state::<AppState>().dir); }
        let drops = app.is_some().then(|| drop::Hold::new(s.clone()));
        Bar {
            app, s, core, icons: Icons::default(), look: row::Look::new(), mood: None, strip: Strip::default(), strip_for: None, today: faces::today(), area: Rect { x: 0, y: 0, w: 0, h: 0 }, high: 0, shown: false, backed: false, frosted: false,
            pane: None, drops, above: None, ground: None, ground_for: 0, ground_what: What::Menu, icon: None, menu: None, picks: vec![], timer: 0., flew: vec![], clear: 0., came: vec![], sheet_for: 0, kept: None,
        }
    }
    fn k(&self) -> f64 { self.core.g.k }
    /// Physical px of the screen to css px of the room.
    fn room(&self, x: i32, y: i32) -> (f64, f64) { ((x - self.area.x) as f64 / self.k(), (y - self.area.y) as f64 / self.k()) }
    /// A piece of the room, physical px of the screen.
    fn on_screen(&self, x: f64, y: f64, w: f64, h: f64) -> Rect { let p = |v: f64| geo::round(v * self.k()) as i32; Rect { x: self.area.x + p(x), y: self.area.y + p(y), w: p(x + w) - p(x), h: p(y + h) - p(y) } }

    // ---------- after everything that happened ----------
    /// `all`: more than the mouse has moved.
    fn after(&mut self, t: f64, all: bool) {
        loop {
            let all = std::mem::take(&mut self.core.out);
            if all.is_empty() { break; }
            for o in all { self.order(o, t); }
        }
        if all { self.dress(); }
        if self.core.tip.is_none() && self.look.tip_seen.goal() > 0. { self.clear = t + 100.; }
        self.look.prepare(&self.core, t);
        if self.core.press.is_none() && self.core.dropping.is_none() { self.icons.light(); }
        self.fit();
        self.glass(t);
        if self.core.kicked || self.look.runs(t) {
            let up = self.up() as f32;
            let now: Vec<R> = row::parts(&self.core, &self.look, self.core.g.high().min(self.high as f64 / self.k())).into_iter().map(|r| r.moved(0., -up)).collect();
            // Where something flew a moment ago it has to go.
            for r in now.iter().chain(&self.flew) { self.s.redraw_part(*r); }
            self.flew = now[1..].to_vec();
        }
        self.set_timer(t);
    }
    /// So much of the room lies above our window, css px.
    fn up(&self) -> f64 { (self.area.h - self.high) as f64 / self.k() }
    fn set_timer(&mut self, t: f64) {
        let next = [self.core.next(), self.icons.next(), self.pane.as_ref().and_then(|p| p.rest)].into_iter().flatten().fold(f64::INFINITY, f64::min);
        if next == self.timer { return; }
        self.timer = next;
        let h = Some(HWND(self.s.hwnd() as _));
        unsafe { if next.is_finite() { SetTimer(h, TIMER, (next - t).ceil().clamp(1., 1e9) as u32, None); } else { let _ = KillTimer(h, TIMER); } }
    }
    /// Our window is as high as the row; the whole room only while an icon is pulled out of it.
    fn fit(&mut self) {
        if self.core.g.w <= 0. { return; }
        let tall = self.core.drag.is_some() || self.core.puff.is_some() || self.core.items.iter().any(|i| i.y < -30.);
        let high = if tall { self.area.h } else { (geo::round(self.core.g.high() * self.k()) as i32).min(self.area.h) };
        if high == self.high { return; }
        self.high = high;
        self.s.place(self.area.x, self.area.y + self.area.h - high, self.area.w, high);
        self.s.redraw();
    }
    /// The icons, the colour of the plate and what else hangs on them.
    fn dress(&mut self) {
        let Some(m) = self.mood.clone() else { return };
        self.today = faces::today();
        self.icons.turn = m.turn;
        for w in self.icons.look(&self.core, &m.face, &self.today, m.tiles) { self.fetch(w); }
        let g = &self.core.g;
        if g.w <= 0. { return; }
        // The wallpaper behind it: anew with every other picture, and when the dock stands elsewhere.
        let key = (m.paper, [g.w, g.h, g.low, g.edge].map(|v| (v * 100.) as i64));
        if self.strip_for != Some(key) {
            self.strip_for = Some(key);
            if let Some(app) = self.app.clone() {
                let (s, g) = (self.s.clone(), g.clone());
                pictures::later(move || {
                    let (screen, k) = *lock(&app.state::<AppState>().monitor);
                    let paper = pictures::wallpaper(&app, false).and_then(|b| Image::decode(&b));
                    s.send(Msg::Paper(paper.map_or(Strip::default(), |p| Strip::of(&p, &g, (screen.w as f64 / k, screen.h as f64 / k)))));
                });
            }
        }
        let dots: Vec<f64> = self.core.items.iter().filter(|i| !i.e.windows.is_empty()).map(|i| i.tx).collect();
        let p = plate::plate(&self.strip, &self.core.g, &plate::Ask { dark: m.dark, skin: m.skin, amount: m.amount, frosted: self.frosted }, &dots);
        if p != self.look.plate || p.veil != self.look.veil.1 { let t = now(); self.look.dye(p, t, self.look.rim.is_some()); self.core.kicked = true; }
        let names = row::Names::new(m.dark, m.skin == Skin::Solid, m.lit, m.forced);
        if names != self.look.names { self.look.names = names; self.core.kicked = true; }
        self.look.forced = m.forced;
        let open: Vec<(String, f64)> = self.core.items.iter().filter(|i| i.unfolded).map(|i| (i.e.id.clone(), i.tx)).collect();
        if open.is_empty() { self.icons.shutters.clear(); }
        for (id, x) in open { let ink = p.arrow(plate::arrow_other(&self.strip, &p, x)); self.icons.shutter(&self.core, &id, ink, p.frosted && p.dark, &m.face); }
    }
    fn fetch(&self, w: Want) {
        let Some(app) = self.app.clone() else { return };
        let s = self.s.clone();
        pictures::later(move || { let (got, last) = pics::fetch(&app, &w); s.send(Msg::Icon(w, got, last)); });
    }
    /// The live blur follows the plate, also while that grows.
    fn glass(&mut self, t: f64) {
        let g = &self.core.g;
        if g.w <= 0. || (!self.backed && !self.frosted && self.pane.is_none()) { return; }
        let solid = self.mood.as_ref().is_none_or(|m| m.skin == Skin::Solid);
        let still = self.core.set.still;
        let on = self.backed && !solid && self.shown;
        let (l, r) = self.core.plate();
        let high = (geo::round(g.high() * g.k) as i32).min(self.area.h);
        let top = g.plate_top() - (self.area.h - high) as f64 / g.k;
        let plate = on.then_some(lens::Plate { x: l, y: top, w: r - l, h: g.plate, r: g.round });
        let low = if self.core.away { g.plate + geo::SINKS } else { 0. };
        let k = g.k;
        let place = (self.area.x, self.area.y + self.area.h - high, self.area.w, high);
        let key = format!("{l} {r} {on} {low} {still} {place:?} {}", g.plate);
        let dock = self.s.hwnd();
        let p = self.pane.get_or_insert_with(Pane::new);
        if p.told.as_ref() == Some(&key) { return; }
        p.told = Some(key);
        if p.place != place || p.on != on { p.place = place; if on || p.on { p.put(dock, true); } }
        let there = lens::glass(p.h, k, plate, low, still);
        p.on = on;
        p.rest = (!there).then_some(t + lens::REST_AFTER as f64 + 20.);
        // Not here: this may be in the middle of a picture.
        if there != self.frosted { self.frosted = there; self.s.send(Msg::Dress); }
    }

    fn order(&mut self, o: Order, t: f64) {
        let Some(app) = self.app.clone() else { return };
        match o {
            Order::Ask(_) | Order::AskBin | Order::AskNotes | Order::Files { .. } | Order::Do(_) => ask(&app, &self.s, o),
            Order::Newest { id, path } => {
                let (s, z) = (self.s.clone(), Icons::size(&self.core, false, true));
                let was = self.icons.pile_key(&id).map(String::from);
                pictures::later(move || {
                    let Ok(files) = vt_files::list_folder(std::path::Path::new(&path), 3) else { return };
                    let key = files.iter().map(|f| format!("{}{}|", f.path, f.modified)).collect::<String>() + &format!("{z:?}");
                    if was.as_ref() == Some(&key) { return; }
                    let all = pics::photos(&app, &z, &files);
                    s.send(Msg::Pile(id, key, all));
                });
            }
            Order::Peek(all) => for hwnd in all { let s = self.s.clone(); pictures::later(move || s.send(Msg::Peeked(hwnd, pictures::peek(hwnd).and_then(|b| Image::decode(&b)).map(Image::of_screen)))); },
            Order::Slots(all) => genie::dock_slots(app, all),
            Order::Hot(all, rest) => mouse::hot(&app, "dock", all, Some(rest)),
            Order::Save => { let (dir, c) = (app.state::<AppState>().dir.clone(), self.core.choices.clone()); pictures::later(move || save(&dir, &c)); }
            Order::Menu(lines) => self.open_menu(&app, lines),
            // The numbers go on: until the menu has its new lines, a click still brings one of the old.
            Order::SetMenu(lines) => { let items = items(lines, &mut self.picks); if let Some(m) = &self.menu { m.set(items); } }
            Order::CloseMenu => if let Some(m) = self.menu.take() { m.close(); },
            Order::Open(turn) => self.open(&app, turn),
            Order::Fill(turn) => if self.core.pop.as_ref().is_some_and(|p| p.turn == turn) && self.ground_for == turn { self.show(t); },
            Order::Close { swap } => {
                if swap { return; }
                self.sheet_goes(t);
            }
        }
    }
    fn sheet_goes(&mut self, t: f64) { if let Some(a) = self.above.take() { a.send(Say::Go); self.clear = t + 130.; } (self.ground, self.kept) = (None, None); }
    /// So long whoever looks at the screen has to wait until nothing of ours is there any more.
    fn wait(&self) -> std::time::Duration { std::time::Duration::from_millis((self.clear - now()).clamp(0., 130.) as u64) }

    // ---------- menus ----------
    fn open_menu(&mut self, app: &AppHandle, lines: Vec<Line>) {
        self.sheet_goes(now());
        let Some(p) = &self.core.pop else { return };
        let (turn, dark) = (p.turn, self.mood.as_ref().is_none_or(|m| m.dark));
        self.picks.clear();
        let items = items(lines, &mut self.picks);
        let at = self.on_screen(p.x, self.core.g.h - p.low, 0., 0.);
        let about = self.on_screen(p.x - 130., self.core.g.h - p.low - 260., 260., 260.);
        let (app, s, wait, name) = (app.clone(), self.s.clone(), self.wait(), self.core.menu_name());
        crate::background::aside(move || {
            std::thread::sleep(wait);
            let style = menu::Style { dark, ..glass::menu_style(&app, about) }; // of the plate, not of what lies behind
            let theirs = s.clone();
            s.send(Msg::Menu(turn, menu::open((at.x, at.y), menu::Anchor::Dock, items, style, move |id| theirs.send(Msg::Chosen(turn, id))).named(name)));
        });
    }

    // ---------- the sheet above ----------
    /// First what lies behind it, on another thread; then `show`. A fan has no glass of its own.
    fn open(&mut self, app: &AppHandle, turn: u64) {
        let Some(p) = &self.core.pop else { return };
        let (what, id, low) = (p.what, p.id.clone(), p.low);
        (self.came, self.kept) = (vec![], None);
        self.files_wanted(app, turn);
        if what == What::Card && self.icon.as_ref().is_none_or(|i| i.0 != id) {
            self.icon = Some((id.clone(), None));
            let (app, s, k) = (app.clone(), self.s.clone(), self.k());
            if let Some(target) = self.core.item(&id).map(|i| i.e.target.clone()) { pictures::later(move || { let i = pictures::icon(&app, &target, pics::sharp(60., k)).and_then(|b| Image::decode(&b)); s.send(Msg::AppIcon(id, i)); }); }
        }
        // Another kind of sheet begins with a clean screen; a card moves on to the next icon as it is.
        if self.above.is_some() && self.ground_what != what { self.sheet_goes(now()); }
        self.ground_what = what;
        if what == What::Fan || self.ground.is_some() { self.ground_for = turn; return self.show(now()); }
        // As wide as the room: a card moves from icon to icon over the same picture.
        let (g, s, app, k) = (&self.core.g, self.s.clone(), app.clone(), self.k());
        let high = (g.h - low - 8.).min(match what { What::Card => 260., What::Note => 140., _ => 1e4 });
        // Down to its lower edge and no further: below it are our own icons.
        let around = self.on_screen(0., g.h - low - high, g.w, high);
        let (room, wait) = (self.area, self.wait());
        crate::background::aside(move || {
            std::thread::sleep(wait);
            let (_, ground) = super::hud::ground(&app, "dock sheet", around, Rect { x: room.x, y: room.y, w: 1, h: 1 }, room, k, &Wish::of(&app));
            s.send(Msg::Ground(turn, ground));
        });
    }
    fn files_wanted(&self, app: &AppHandle, turn: u64) {
        let (k, css, most) = match self.core.fan_plan() { Some(p) => (self.k(), p.size, p.shown), None => (self.k(), above::grid_high(&self.core), 12) };
        for (i, f) in self.core.files.iter().take(most).enumerate() {
            let (f, app, s) = (File::new(f), app.clone(), self.s.clone());
            pictures::later(move || {
                let n = pics::sharp(css, k);
                let read = |b: Option<pictures::Bytes>| b.and_then(|b| Image::decode(&b));
                let got = if f.photo { read(pictures::thumb(&app, &f.path, n)).or_else(|| read(pictures::icon(&app, &f.path, n))) } else { read(pictures::icon(&app, &f.path, n)) };
                s.send(Msg::Picture(turn, i, got));
            });
        }
    }
    /// Puts the sheet where it belongs, with what is on it now.
    fn show(&mut self, t: f64) {
        let icon = self.icon.as_ref().filter(|i| self.core.pop.as_ref().is_some_and(|p| p.id == i.0)).and_then(|i| i.1.clone());
        let (Some(content), Some(m)) = (above::content(&self.core, icon), self.mood.clone()) else { return };
        let (Some(p), Some((left, top, w, h))) = (&self.core.pop, above::stand(&self.core, &content)) else { return };
        let (k, turn, id) = (self.k(), p.turn, p.id.clone());
        let names = if let Content::Fan { plan, files, words, .. } = &content { above::names(plan, files, words, k) } else { vec![] };
        let parts = above::parts(&content, &names, left, top, w, h);
        let (x, y, x1, y1) = above::room_for(&content, &parts, left, top, w, h);
        let window = self.on_screen(x, y, x1 - x, y1 - y);
        let sheet = self.on_screen(left, top, w, h);
        let at = R::new((sheet.x - window.x) as f32 / k as f32, (sheet.y - window.y) as f32 / k as f32, sheet.w as f32 / k as f32, sheet.h as f32 / k as f32);
        let wish = Wish { dark: Some(m.dark), skin: m.skin, usual: m.dark, amount: m.amount };
        // Where it lies over the picture of the room.
        let r = R::new((sheet.x - self.area.x) as f32 / k as f32, (sheet.y - self.area.y) as f32 / k as f32, at.w, at.h);
        if self.kept.as_ref().is_none_or(|w| w.0 != r || w.1 != m.dark) && p.what != What::Fan {
            let sort = Sort::default();
            let pane = match self.ground.as_deref().filter(|_| m.skin != Skin::Solid) {
                Some(g) => { let tint = g.tint(r, &wish, &sort); glass::Pane { glass: Some(glass::lens(g, r, 22., k as f32, &tint, &sort)), tint } }
                None => glass::pane(None, at.w, at.h, 22., k as f32, &sort, &wish),
            };
            self.kept = Some((r, m.dark, pane));
        }
        let pane = self.kept.as_ref().filter(|_| p.what != What::Fan).map(|w| w.2.clone());
        if let Content::Note { text, .. } = &content { if self.sheet_for != turn { spoken::say(self.s.hwnd(), text); } }
        self.core.placed(turn, mouse::CssRect { x: left, y: top.floor(), w, h: h.ceil() }, parts, t);
        if self.above.as_ref().is_none_or(|a| a.hwnd() == 0) {
            let dock = self.s.clone();
            self.above = self.s.beside(SHEET, move |s| Above::new(Some((s.clone(), dock)))).map_err(|e| log(&format!("nothing opens above the dock: {e}"))).ok();
        }
        let Some(a) = &self.above else { return };
        a.lean(true);
        a.place(window.x, window.y, window.w, window.h);
        a.send(Say::Show(Box::new(Show { turn, name: self.core.item(&id).map_or(String::new(), |i| i.e.name.clone()), id, content, names, at, k, pane, tones: self.look.names, dark: m.dark, still: self.core.set.still })));
        a.show(true);
        self.sheet_for = turn;
        self.pictures(turn);
    }
    fn pictures(&mut self, turn: u64) { if let Some(a) = &self.above { for (i, p) in self.came.drain(..) { a.send(Say::Picture(turn, i, p)); } } }

    fn hear(&mut self, m: Msg, t: f64) {
        match m {
            Msg::Dress => {}
            Msg::Choices(old) => self.core.take_over(old, t),
            Msg::Word(w) => self.word(w, t),
            Msg::Mood(m) => {
                let first = self.mood.is_none();
                let (set, other) = (m.set.clone(), self.mood.as_ref().map(|w| w.paper) != Some(m.paper));
                let faces = self.mood.as_ref().is_some_and(|w| w.turn != m.turn || w.set.size != m.set.size);
                menu::set_amount(m.amount as f32);
                self.mood = Some(*m);
                self.core.set(set, t);
                if faces { self.core.look_again(); }
                if other && !first { self.strip_for = None; }
                // An open sheet follows at once.
                self.kept = None;
                if self.core.pop.as_ref().is_some_and(|p| p.what != What::Menu && self.ground_for == p.turn) { self.show(t); }
                self.core.kick();
            }
            Msg::Items(turn, r) => self.core.heard(turn, r, t),
            Msg::Refresh => { self.core.now = t; self.core.refresh(); }
            Msg::Front(w) => self.core.fronted(w, t),
            Msg::Notes(n) => self.core.noted(n, t),
            Msg::Bin(b) => self.core.binned(b, t),
            Msg::Icon(w, p, last) => if let Some(m) = &self.mood { if self.icons.came(&self.core, &w, p, last, &m.face, t) { self.core.kick(); } },
            Msg::Paper(s) => { self.strip = s; }
            Msg::Files(turn, f) => self.core.filled(turn, f, t),
            Msg::Pile(id, key, all) => { self.icons.piled(&id, key, all); self.core.kick(); }
            Msg::Peeked(hwnd, p) => self.core.peeked(hwnd, p, t),
            Msg::Done(d, r) => self.core.done(d, r, t),
            Msg::Ground(turn, g) => if self.core.pop.as_ref().is_some_and(|p| p.turn == turn) { self.ground = g.map(Arc::new); self.ground_for = turn; self.show(t); },
            Msg::AppIcon(id, i) => if self.icon.as_ref().is_some_and(|w| w.0 == id) { self.icon = Some((id, i)); if self.core.pop.as_ref().is_some_and(|p| p.what == What::Card && p.turn == self.ground_for) { self.show(t); } },
            Msg::Picture(turn, i, p) => if self.core.pop.as_ref().is_some_and(|w| w.turn == turn) { self.came.push((i, p)); if self.sheet_for == turn { self.pictures(turn); } },
            Msg::Menu(turn, m) => if self.core.pop.as_ref().is_some_and(|p| p.turn == turn) { self.menu = Some(m); } else { m.close(); },
            Msg::Chosen(turn, id) => {
                let pick = id.and_then(|i| self.picks.get(i as usize).cloned());
                match (self.core.pop.as_ref().filter(|p| p.what == What::Menu && p.turn == turn).map(|p| p.id.clone()), pick) { (Some(id), Some(p)) => { self.menu = None; self.core.menu_closed(turn, t); self.core.pick(&id, p, t); } (Some(_), None) => { self.menu = None; self.core.menu_closed(turn, t); } _ => {} }
            }
            Msg::Picked(turn, id, p) => if self.core.pop.as_ref().is_some_and(|w| w.turn == turn) { self.core.pick(&id, p, t); },
            Msg::OnSheet(on) => self.core.on_sheet(on, t),
            #[cfg(test)]
            Msg::Try(f) => f(self),
            Msg::Over(x, y, files) => { let takes = self.core.over(x, y, &files, t); drop::say(takes); }
            Msg::Gone => self.core.over_end(t),
            Msg::Dropped { x, y, files, copy } => self.core.dropped(x, y, files, copy, t),
        }
    }
    #[cfg(test)]
    fn state(&self) -> String { format!("{} icons, {} pictures, strip {}, {:?}, mood {}, high {}", self.core.items.len(), self.core.items.iter().filter(|i| self.icons.pic(&i.e.id).is_some_and(|p| p.grown.is_some())).count(), self.strip != Strip::default(), self.area, self.mood.is_some(), self.high) }
    fn word(&mut self, w: Word, t: f64) {
        match w {
            Word::Place { area, scale } => {
                let other = (area.x, area.y, area.w, area.h) != (self.area.x, self.area.y, self.area.w, self.area.h);
                self.area = area;
                drop::place(area.x, area.y, scale);
                self.core.place(area.w as f64 / scale, area.h as f64 / scale, scale, t);
                if other { self.high = 0; self.fit(); }
                self.core.look_again();
            }
            Word::Show(on) => {
                self.shown = on;
                self.s.show(on);
                if on { self.core.kick(); }
                if let Some(p) = &mut self.pane { p.told = None; if !on { p.put(self.s.hwnd(), false); p.on = false; } }
            }
            Word::Slide(up) => { self.core.slide(up, t); self.look.slide.go(if up { 0. } else { 1. }, t, if self.core.set.still { 1. } else { 240. }, EASE); }
            Word::Behind(yes) => { self.backed = yes; if let Some(p) = &mut self.pane { p.told = None; } }
            Word::Dismiss => self.core.dismiss(t),
            Word::Out => if !self.core.blocks() { self.core.leave(t); },
            Word::End => {
                if let Some(m) = self.menu.take() { m.close(); }
                if let Some(a) = self.above.take() { a.close(); }
                self.s.close();
            }
        }
    }
}

/// The lines of a menu for the kit; `picks`: what each number stands for. The kit marks a line by the first letter of its words, and Space or Enter then
/// chooses it: whoever goes on typing in another program would quit an app. So every line begins with a sign that nobody sees and no key writes.
fn items(lines: Vec<Line>, picks: &mut Vec<Pick>) -> Vec<Item> {
    let unseen = |t: &str| format!("\u{2060}{t}");
    lines.into_iter().map(|l| match l {
        Line::Rule => Item::line(), Line::Head(t) => Item::head(t), Line::Sub(t, l) => Item::sub(unseen(t), items(l, picks)),
        Line::Row { text, mark, does } => {
            // Of a window the mark says how it is: for a screen reader in words.
            let how = if !matches!(does, Pick::Do(Do::Window { .. })) { String::new() } else { format!("{text}{}", match mark { Mark::Check => ", in front", Mark::Low => ", minimized", _ => "" }) };
            let i = Item::new(unseen(&text), picks.len() as u32).said(how);
            picks.push(does);
            match mark { Mark::None => i, Mark::Room => i.checked(false), Mark::Check => i.checked(true), Mark::Low => i.checked(false).low() }
        }
    }).collect()
}

impl Face for Bar {
    type Msg = Msg;
    fn names(&self) -> Vec<Name> { let up = self.up() as f32; self.core.names().into_iter().map(|n| Name { r: if n.r.w > 0. { n.r.moved(0., -up) } else { n.r }, ..n }).collect() }
    fn act(&mut self, id: u64, a: Act, _: &Sheet<Msg>) -> bool {
        let t = now();
        if !matches!(a, Act::Set(_)) { self.core.press(id, a == Act::Menu, t); self.after(t, true); }
        true
    }
    fn paint(&mut self, c: &mut Canvas, t: f64) -> bool {
        #[cfg(test)]
        stage::PICTURES.fetch_add(1, SeqCst);
        let moving = self.core.frame(t);
        // Only where the mouse is taken comes out of a picture.
        for o in std::mem::take(&mut self.core.out) { self.order(o, t); }
        self.glass(t);
        c.save();
        c.translate(0., -self.up() as f32);
        row::paint(c, &self.core, &mut self.icons, &self.look, t);
        c.restore();
        moving || self.look.runs(t) || self.core.kicked
    }
    fn input(&mut self, i: Input, s: &Sheet<Msg>) {
        let t = now();
        // The window grows and shrinks under the mouse: from its own corner to the screen, and from there to the room.
        let at = |x: f32, y: f32| { let k = s.scale(); let mut p = POINT { x: (x * k).round() as i32, y: (y * k).round() as i32 }; unsafe { let _ = ClientToScreen(HWND(s.hwnd() as _), &mut p); } self.room(p.x, p.y) };
        match i {
            Input::Move { x, y } => { let (x, y) = at(x, y); self.core.moved(x, y, t); }
            Input::Down { x, y, button, .. } => { let (x, y) = at(x, y); self.core.down(x, y, button, t); }
            Input::Up { x, y, button } => { let (x, y) = at(x, y); self.core.up(x, y, button, unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0, t); }
            Input::Leave => if !self.core.blocks() { self.core.leave(t); },
            Input::Lost => self.core.lost(t),
            _ => {}
        }
        self.after(t, !matches!(i, Input::Move { .. }) || self.core.drag.is_some());
    }
    fn told(&mut self, m: Msg, _: &Sheet<Msg>) { let t = now(); self.hear(m, t); self.after(t, true); }
    fn message(&mut self, m: u32, w: usize, l: isize, s: &Sheet<Msg>) -> Option<isize> {
        super::bar_message(m, w, l);
        match m {
            // It was let go where nobody told us, behind a question of Windows or the lock screen: then nothing sticks to the mouse.
            WM_MOUSEMOVE if w & 1 == 0 && self.core.holds() => { let t = now(); self.core.lost(t); self.after(t, true); }
            WM_TIMER if w == TIMER => {
                let t = now();
                self.timer = 0.;
                self.core.run(t);
                if let Some(m) = &self.mood { for w in self.icons.again(&self.core, t, m.tiles) { self.fetch(w); } }
                if let Some(p) = self.pane.as_mut().filter(|p| p.rest.is_some_and(|r| r <= t)) { p.rest = None; lens::rest(); if !p.on { p.put(s.hwnd(), false); } }
                self.after(t, true);
                return Some(0);
            }
            // Less motion, a contrast theme, no transparency: Windows says so here.
            WM_SETTINGCHANGE | WM_THEMECHANGED | WM_SYSCOLORCHANGE => if let Some(app) = self.app.clone() { let s = s.clone(); crate::background::aside(move || tell_mood(&app, &s)); },
            // Somebody has put us elsewhere in the order of the windows: the glass comes along.
            WM_WINDOWPOSCHANGED if l != 0 => { let f = unsafe { (*(l as *const WINDOWPOS)).flags }; if !f.contains(SWP_NOZORDER) { if let Some(p) = self.pane.as_ref().filter(|p| p.on) { p.put(s.hwnd(), true); } } }
            WM_DESTROY => { self.drops = None; self.pane = None; }
            _ => {}
        }
        None
    }
}
