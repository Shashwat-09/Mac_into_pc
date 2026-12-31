//! The menu bar, drawn: ui/menubar.js without a browser. Its window is as wide as the screen; what stands in it is in bar/drawn.rs. Here: what it hears,
//! the mouse, and the menus under it. The pages at the right (Control Center, notifications, weather, search) are opened as before.
use serde_json::Value;
use std::sync::Arc;
use tauri::{async_runtime::block_on, AppHandle, Manager};
use vt_draw::{menu::{self, Item, Menu, Style}, now, render, Canvas, Face, Font, Image, Input, Look2, Name, Sheet, R};
use vt_win::{tray::TrayIcon, Rect, WindowInfo};
use windows::Win32::UI::WindowsAndMessaging::{WM_SETTINGCHANGE, WM_SYSCOLORCHANGE, WM_TIMECHANGE};

use crate::{backdrop, commands, island, menus, mouse::{self, CssRect}, native::{self, hud::{asked, glass::{self, Behind, Wish}, spoken}, pics, Word}, state::{lock, log, AppState}, weather, windows_ui::{self, px}};

#[path = "bar/drawn.rs"]
mod drawn;
#[path = "bar/field.rs"]
mod field;
#[path = "bar/fit.rs"]
mod fit;
#[path = "bar/hint.rs"]
mod hint;
#[path = "bar/lists.rs"]
mod lists;
#[path = "bar/names.rs"]
mod names;
#[path = "bar/orders.rs"]
mod orders;
#[path = "bar/slip.rs"]
mod slip;
#[path = "bar/tone.rs"]
mod tone;
#[path = "bar/wifi.rs"]
mod wifi;
#[path = "bar/words.rs"]
mod words;

use drawn::{Drawn, Logo, Look, Set, Status, Step, SHADE};
use fit::{Part, BAR};
use lists::{Act, View};
use orders::{Does, Table};
use tone::Strip;
use words::Sky;

/// So long a sentence stands in the bar.
const SAID: f64 = 6000.;
/// The pointer that hurries past a title does not open its menu.
const PAST: f64 = 30.;
/// Pointer and button often arrive together: that click meant the menu the pointer has just opened.
const SLID: f64 = 400.;
/// The press that closes a menu also reaches the title it hangs under.
const SAME_CLICK: f64 = 250.;

/// What a sentence in the bar is about: the next success of the same kind takes it away.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum About { Menu, Panel, Search, Tray }
pub enum Told {
    Word(Word), Set(Box<Set>), Look(Look), Status(Box<Status>), Sky(Option<Sky>), Front(Option<WindowInfo>), Tray(Vec<TrayIcon>), Picture(String, u64, Option<[Image; 3]>), Logo(Logo),
    Strip(u32, Option<Strip>), Gap(Option<(f64, f64)>), Asked(bool),
    Say(String, About), Hush(About), Unsay(u32), Tick(u32),
    /// The page under the bar and the search, from outside.
    Page(Option<String>), Search(bool),
    Slide, Hint(u32),
    /// A menu is ready to be shown, or has other lines now, or has ended.
    Ready(Box<Ready>), Again(u32, Vec<Item>, Table), Done(u32, Option<u32>),
    /// The pictures of the recent files have come.
    Fresh(u32),
    /// A sheet of ours has gone, or the arrows lead to the menu beside it.
    /// Do Not Disturb is on, or not any more.
    Quiet(bool),
    Slip(u32, slip::End), Laid(Box<slip::Laid>), Air(Box<wifi::Laid>),
}
/// All that a menu needs. `turn`: of this opening.
pub struct Ready { turn: u32, view: View, items: Vec<Item>, table: Table, style: Style, behind: Option<Arc<Behind>> }

/// What hangs under the bar.
enum Hung { Menu(Menu, Table), Slip(Sheet<slip::Msg>), Air(Sheet<wifi::Msg>) }
struct Open { turn: u32, view: View, what: Hung }

struct Bar {
    app: AppHandle, me: Sheet<Told>, d: Drawn,
    area: Rect, scale: f64, shown: bool,
    /// Each of these is one higher for every use, so that what comes late can be told from what counts.
    turn: u32, ticks: u32, notes: u32, reading: u32, hints: u32,
    /// When the clock wakes next.
    due: f64,
    note: Option<About>,
    /// The menu that is there, the one that is on its way, and the one that has just gone with the time.
    open: Option<Open>, coming: Option<(u32, View)>, gone: Option<(View, f64, Option<Menu>)>,
    /// The picture behind the menus, kept while one follows the other: the next one must not see the last.
    behind: Option<Arc<Behind>>,
    /// The page that is open at the right, as its event names it.
    page: Option<String>, opener: Option<Part>,
    want: Option<View>, waiting: bool, slid: f64,
    /// The last press was the second one of two. The last one of the right button found the main menu open.
    twice: bool, shuts: bool,
    over: Option<Part>, mouse: (f32, f32), warm: bool, hot: Vec<CssRect>,
    hint: Option<Sheet<hint::Say>>,
}

// ---------- the start ----------
pub fn start(app: &AppHandle) {
    let look = Look2 { title: "Mac_into_pc menu bar", topmost: true, through: false, focusable: false, class: "MacIntoPcMenuBar" };
    let st = app.state::<AppState>();
    let (set, seen) = (serde_json::to_value(&*lock(&st.settings)).ok().and_then(|v| serde_json::from_value::<Set>(v).ok()), serde_json::to_value(&*lock(&st.look)).ok().and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default());
    let Some(set) = set else { return log("the menu bar does not understand the settings") };
    amount(&set);
    let ours = app.clone();
    let sheet = match vt_draw::open(look, move |s| Bar::new(ours, s.clone(), set, seen)) { Ok(s) => s, Err(e) => return log(&format!("no menu bar: {e}")) };
    listen(app, &sheet);
    let s = sheet.clone();
    native::join(app, "menubar", sheet.hwnd(), move |w| s.send(Told::Word(w)));
    // What was there before anybody listened.
    let app = app.clone();
    crate::background::aside(move || {
        sheet.send(Told::Asked(asked::opaque() || asked::contrast()));
        if let Ok(s) = block_on(commands::status(app.clone())) { sheet.send(Told::Status(Box::new(small(&s)))); }
        if let Ok(w) = block_on(weather::weather_now(app.clone())) { sheet.send(Told::Sky(w.map(|w| Sky { temp: w.temp, code: w.code, day: w.day, place: w.place.name }))); }
        if let Ok(t) = block_on(crate::tray::tray_items(app.clone())) { if !t.is_empty() { sheet.send(Told::Tray(t)); } }
        sheet.send(Told::Gap(island::island(app.clone()).map(|g| (g.x, g.w))));
        sheet.send(Told::Front(orders::front(&app)));
        if crate::dnd::on() == Some(true) { sheet.send(Told::Quiet(true)); }
        if let Some(word) = menus::menu_word() { sheet.send(Told::Say(word, About::Menu)); }
        orders::prepare(&app);
    });
}
/// How much tint the menus have: the slider "Liquid Glass".
fn amount(s: &Set) { menu::set_amount(if s.skin == "smoke" { 0.82 } else { s.glass_amount / 100. }); }
fn small(s: &vt_system::Status) -> Status {
    Status { wifi: s.wifi.clone(), ethernet: s.ethernet, battery: s.battery.clone(), hardware: Some(s.hardware.clone()), awake: s.keep_awake, media: s.media.as_ref().map(words::media) }
}

/// The same events as the page: only read, and passed on.
fn listen(app: &AppHandle, sheet: &Sheet<Told>) {
    let on = |name: &str, f: fn(&str) -> Option<Told>| { let s = sheet.clone(); native::hear(app, name, move |p| if let Some(m) = f(p) { s.send(m); }); };
    on("settings-changed", |p| Some(Told::Set(Box::new(serde_json::from_str(p).ok()?))));
    on("look-changed", |p| Some(Told::Look(serde_json::from_str(p).ok()?)));
    on("front-changed", |p| Some(Told::Front(serde_json::from_str(p).ok()?)));
    on("tray-changed", |p| Some(Told::Tray(serde_json::from_str::<Vec<Icon>>(p).ok()?.into_iter().map(|i| TrayIcon { id: i.id, tip: i.tip, exe: i.exe, v: i.v }).collect())));
    on("island-changed", |p| { let v: Value = serde_json::from_str(p).ok()?; Some(Told::Gap(v["x"].as_f64().zip(v["w"].as_f64()))) });
    on("weather-changed", |p| Some(Told::Sky(serde_json::from_str::<Option<Air>>(p).ok()?.map(|w| Sky { temp: w.temp, code: w.code, day: w.day, place: w.place.name }))));
    on("dnd-changed", |p| Some(Told::Quiet(p == "true")));
    on("menu-failed", |p| { let v: Value = serde_json::from_str(p).ok()?; Some(Told::Say(words::why(v.as_str().unwrap_or(""), "That did not work."), About::Menu)) });
    let view = |p: &str| serde_json::from_str::<Named>(p).ok().and_then(|v| v.view);
    let (a, b) = (sheet.clone(), sheet.clone());
    native::hear(app, "panel-view", move |p| a.send(Told::Page(view(p))));
    native::hear(app, "search-open", move |p| b.send(Told::Search(view(p).is_some())));
    // The status carries the cover of the song: it is not read from the event but where it is kept.
    let (s, ours) = (sheet.clone(), app.clone());
    native::hear(app, "status-changed", move |_| { let now = lock(&ours.state::<AppState>().status).as_ref().map(small); if let Some(n) = now { s.send(Told::Status(Box::new(n))); } });
    // A title can change without a change of window.
    let (s, ours) = (sheet.clone(), app.clone());
    native::hear(app, "windows-changed", move |_| s.send(Told::Front(orders::front(&ours))));
}
#[derive(serde::Deserialize)]
struct Icon { id: String, tip: String, exe: String, v: u64 }
#[derive(serde::Deserialize)]
struct Air { temp: f32, code: u8, day: bool, place: Town }
#[derive(serde::Deserialize)]
struct Town { name: String }
#[derive(serde::Deserialize)]
struct Named { view: Option<String> }

/// Said when it did not come.
pub const NO_TASKS: &str = "The task manager could not open.";
/// The Task Manager of Windows, for the numbers here and on the widget Activity; it comes to the front by itself when it runs. From a worker thread.
pub fn task_manager(app: &AppHandle) -> Result<(), String> {
    #[cfg(test)]
    { let _ = app; TASKS.fetch_add(1, std::sync::atomic::Ordering::SeqCst); Ok(()) }
    #[cfg(not(test))]
    commands::open_target(app, "taskmgr.exe", None).map_err(|e| words::why(&e, NO_TASKS))
}
/// How often a test would have opened it.
#[cfg(test)]
pub static TASKS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// The pages that it would have shown.
#[cfg(test)]
pub static PAGES: std::sync::Mutex<Vec<&str>> = std::sync::Mutex::new(vec![]);

// ---------- slow work, each on a thread of its own ----------
fn work(f: impl FnOnce() + Send + 'static) { crate::background::aside(f); }

/// The sheets that close when something else opens. True: one of them was there, and is gone now.
fn shut_pages(app: &AppHandle) -> bool {
    let there = |l: &&str| app.get_webview_window(l).is_some_and(|w| w.is_visible().unwrap_or(false));
    let open: Vec<&str> = ["panel", "search", "apps", "launchpad"].into_iter().filter(there).collect();
    for l in &open { windows_ui::hide(app, l); }
    let until = std::time::Instant::now() + std::time::Duration::from_millis(400);
    while open.iter().any(there) && std::time::Instant::now() < until { std::thread::sleep(std::time::Duration::from_millis(10)); }
    if !open.is_empty() { backdrop::settle(); } // or the glass would show it
    !open.is_empty()
}

impl Ready {
    /// at: the title, x and width in css px of the bar. behind: from the menu before.
    fn make(app: &AppHandle, turn: u32, view: View, at: (f32, f32), behind: Option<Arc<Behind>>, tray: &[(TrayIcon, Option<Image>)]) -> Ready {
        shut_pages(app);
        let (mut table, wish) = (Table::default(), Wish::of(app));
        let items = lines(app, view, &mut table, tray);
        let behind = behind.or_else(|| glass::behind(app, &wish).map(Arc::new));
        // About where it will be: that decides between white and black words.
        let (m, k) = *lock(&app.state::<AppState>().monitor);
        let high: f64 = 10. + items.iter().map(|i| if matches!(i.kind, menu::Kind::Line) { 11. } else { 24. }).sum::<f64>();
        let wide = view.wide().0.max(240.) as f64;
        let left = if view == View::Tray { (at.0 + at.1) as f64 - wide } else { at.0 as f64 };
        let place = Rect { x: m.x + px(left, k), y: m.y + px(36., k), w: px(wide, k), h: px(high, k) };
        let accent = glass::lit(app);
        let style = match &behind {
            Some(b) => Style { dark: b.dark(place, &wish), solid: false, accent, behind: Some(b.picture()) },
            None => Style { dark: wish.dark.unwrap_or(wish.usual), solid: true, accent, behind: None },
        };
        Ready { turn, view, items, table, style, behind }
    }
}
fn lines(app: &AppHandle, view: View, table: &mut Table, tray: &[(TrayIcon, Option<Image>)]) -> Vec<Item> {
    table.again();
    if view == View::Tray { return table.tray(&tray.iter().map(|t| t.0.clone()).collect::<Vec<_>>(), |i| tray.iter().find(|t| t.0.id == i.id).and_then(|t| t.1.clone())); }
    let (now, files) = orders::now(app, view);
    table.items(&now.lines(view), &files)
}
/// How wide the menu of the tray becomes: its right edge lines up with the arrow it hangs under. `widthOf` in ui/panel/menu.js.
fn tray_wide(items: &[Item], dark: bool, scale: f32) -> f32 {
    let mut words = 0f32;
    let font = Font::new(13., if dark { 400 } else { 500 }).em(-0.02);
    render(1., 1., scale, |c| for i in items { let sign = if i.picture.is_some() || !i.symbol.is_empty() { 25.5 } else { 0. }; words = words.max(11. + sign + c.measure(&i.text, &font)); });
    (words + 4. + 23.).clamp(120., 420.).ceil()
}

// ---------- the window ----------
impl Bar {
    fn new(app: AppHandle, me: Sheet<Told>, set: Set, look: Look) -> Bar {
        let mut d = Drawn::new(set, look);
        (d.still, d.forced) = (asked::still(), asked::Forced::now());
        let b = Bar {
            app, me, d, area: Rect { x: 0, y: 0, w: 1, h: 1 }, scale: 1., shown: false, turn: 0, ticks: 0, notes: 0, reading: 0, hints: 0, due: 0., note: None, open: None, coming: None, gone: None, behind: None,
            page: None, opener: None, want: None, waiting: false, slid: f64::MIN, twice: false, shuts: false, over: None, mouse: (0., 0.), warm: false, hot: vec![], hint: None,
        };
        b.read_logo();
        b
    }
    fn fit(&mut self) {
        if self.d.whole <= 0. { return; } // it has no place yet
        self.d.fit();
        // Where the bar takes the mouse.
        let hot: Vec<CssRect> = self.d.plan.parts.iter().map(|(_, r)| { let x = r.x.floor(); CssRect { x: x as f64, y: 0., w: (r.right().ceil() - x) as f64, h: BAR as f64 } }).collect();
        if hot != self.hot { self.hot.clone_from(&hot); mouse::hot(&self.app, "menubar", hot, None); }
        self.me.redraw();
    }
    fn redraw(&self, p: Option<Part>) { if let Some(r) = p.and_then(|p| self.d.plan.of(p)) { self.me.redraw_part(R::new(r.x - SHADE, 0., r.w + 2. * SHADE, BAR)); } }

    /// The clock: only its own part is drawn, and nothing while a window hides the bar.
    fn tick(&mut self) {
        match self.d.tick() { Step::All => self.fit(), Step::Clock => self.redraw(Some(Part::Clock)), Step::Seconds => if let Some(r) = self.d.seconds_at() { self.me.redraw_part(r) }, Step::Same => {} }
        if !self.shown { return; }
        // One alarm at a time: this is also asked for by every news of the battery.
        let (t, wait) = (now(), words::step(&words::now(), self.d.set.clock_seconds) as f64);
        if self.due > t && (self.due - t - wait).abs() < 40. { return; }
        (self.ticks, self.due) = (self.ticks.wrapping_add(1), t + wait);
        self.me.after(wait, Told::Tick(self.ticks));
    }

    // ---------- one sentence when something the user clicked did not work ----------
    fn say(&mut self, text: String, about: About) {
        spoken::say(self.me.hwnd(), &text);
        (self.note, self.d.note) = (Some(about), Some(text));
        self.notes += 1;
        self.me.after(SAID, Told::Unsay(self.notes));
        self.fit();
    }
    fn hush(&mut self) { if self.note.take().is_some() { self.d.note = None; self.fit(); } }

    // ---------- pictures ----------
    fn read_strip(&mut self) {
        self.reading += 1;
        let (me, app, mine, whole) = (self.me.clone(), self.app.clone(), self.reading, self.d.whole);
        let (m, k) = *lock(&self.app.state::<AppState>().monitor);
        work(move || {
            // Four tries. After that the next change of the look tries again.
            for wait in [2, 4, 8, 0] {
                let read = pics::wallpaper(&app, false).and_then(|b| Image::decode(&b)).and_then(|i| Strip::of(&i, whole, m.h as f64 / k, BAR as f64));
                if read.is_some() || wait == 0 { return me.send(Told::Strip(mine, read)); }
                std::thread::sleep(std::time::Duration::from_secs(wait));
            }
        });
    }
    fn read_logo(&self) {
        let (me, app) = (self.me.clone(), self.app.clone());
        work(move || {
            let logo = pics::pack(&app, "logo", 64).and_then(|b| Image::decode(&b)).map(drawn::logo);
            // Our own sign.
            if let Some(l) = logo.or_else(|| Some(Logo::Picture(Image::decode(include_bytes!("../../../ui/logo.png"))?.scaled(72, 72)))) { me.send(Told::Logo(l)); }
        });
    }
    fn tray(&mut self, list: Vec<TrayIcon>) {
        self.d.pictures.retain(|p| list.iter().any(|t| t.id == p.0));
        for t in &list {
            // The old picture stays until the new one is there.
            if self.d.pictures.iter().any(|p| p.0 == t.id && p.1 == t.v) { continue; }
            let (me, id, v) = (self.me.clone(), t.id.clone(), t.v);
            pics::later(move || { let both = pics::tray(&id).and_then(|b| Image::decode(&b)).map(drawn::dyed); me.send(Told::Picture(id, v, both)); });
        }
        self.d.tray = list;
        self.fit();
        self.again(&[View::Tray]);
    }

    // ---------- menus ----------
    fn view_of(p: Part) -> Option<View> {
        Some(match p {
            Part::Logo => View::Logo, Part::App => View::App, Part::Menu(v) => v, Part::More => View::Tray, Part::Media | Part::Numbers | Part::Moon | Part::Battery | Part::Control => View::Control, Part::Wifi => View::Wifi,
            Part::Weather => View::Weather, Part::Clock => View::Notes, Part::Note | Part::Search | Part::Tray(_) => return None,
        })
    }
    fn part_of(v: View) -> Part { match v { View::Logo => Part::Logo, View::App => Part::App, View::Tray => Part::More, View::Wifi => Part::Wifi, View::Control => Part::Control, View::Weather => Part::Weather, View::Notes => Part::Clock, v => Part::Menu(v) } }
    /// The title with the light behind it. Several buttons open the Control Center: the one that was pressed, or its own when it came from elsewhere.
    fn light(&mut self) {
        let now = self.coming.map(|c| c.1).or(self.open.as_ref().map(|o| o.view)).map(Self::part_of).or_else(|| {
            let page = self.page.as_deref()?;
            let views = [View::Control, View::Weather, View::Notes];
            self.opener.filter(|p| Self::view_of(*p).is_some_and(|v| v.name() == page)).or_else(|| views.into_iter().find(|v| v.name() == page).map(Self::part_of))
        });
        if now == self.d.open { return; }
        for p in [std::mem::replace(&mut self.d.open, now), now] { self.redraw(p); }
    }
    /// The menus of the left side that are there, from the left.
    fn left(&self) -> Vec<View> { self.d.plan.parts.iter().filter(|p| p.0.left()).filter_map(|p| Self::view_of(p.0)).collect() }
    fn hanging(&self) -> Option<View> { self.coming.map(|c| c.1).or(self.open.as_ref().map(|o| o.view)) }

    fn show(&mut self, view: View) {
        self.unhint();
        let Some(r) = self.d.plan.of(Self::part_of(view)) else { return };
        self.turn += 1;
        self.coming = Some((self.turn, view));
        self.light();
        let (me, app, turn, behind) = (self.me.clone(), self.app.clone(), self.turn, self.behind.clone());
        let tray = if view == View::Tray { self.d.tray.iter().map(|t| (t.clone(), self.picture(t))).collect() } else { vec![] };
        // The one that has just gone may still be fading: it must not be seen in the glass.
        let old = self.gone.take().filter(|g| now() - g.1 < 300.).and_then(|g| g.2);
        if view == View::Wifi {
            let corner = self.corner(view, wifi::WIDE);
            return work(move || {
                if let Some(m) = old { m.close(); backdrop::settle(); }
                shut_pages(&app);
                me.send(Told::Air(Box::new(wifi::lay(&app, turn, corner))));
            });
        }
        work(move || {
            if let Some(m) = old { m.close(); backdrop::settle(); }
            me.send(Told::Ready(Box::new(Ready::make(&app, turn, view, (r.x, r.w), behind, &tray))));
            if view == View::Logo && orders::pictures(&app) { me.send(Told::Fresh(turn)); }
        });
    }
    fn picture(&self, t: &TrayIcon) -> Option<Image> { self.d.pictures.iter().find(|p| p.0 == t.id)?.2.as_ref().map(|p| p[2].clone()) }
    /// Under its title. On the left a menu begins 1 before the capsule of the title, on the right the right edges line up.
    fn corner(&self, view: View, wide: f32) -> (i32, i32) {
        let r = self.d.plan.of(Self::part_of(view)).unwrap_or_default();
        let x = if matches!(view, View::Tray | View::Wifi) { (r.right() - wide).round() } else { (r.x - 4.).round() }.max(0.);
        let st = self.app.state::<AppState>();
        let room = windows_ui::work_area(&st);
        (self.area.x + px(x as f64, self.scale), (self.area.y + px(BAR as f64 + 2., self.scale)).max(room.y + px(2., self.scale)))
    }
    fn ready(&mut self, r: Ready) {
        if self.coming != Some((r.turn, r.view)) { return; } // another one was asked for meanwhile, or none
        self.coming = None;
        let (me, turn) = (self.me.clone(), r.turn);
        let (wide, slim) = r.view.wide();
        let at = self.corner(r.view, if r.view == View::Tray { tray_wide(&r.items, r.style.dark, self.scale as f32) } else { 0. });
        let menu = menu::open_beside(&self.me, at, menu::Anchor::Bar, r.items, r.style, menu::Bar { wide, slim }, move |id| me.send(Told::Done(turn, id))).named(names::of_menu(r.view, lists::name_of(self.d.front.as_ref())));
        // First the new one, then the old one goes: nothing flickers.
        self.close();
        self.behind = r.behind;
        self.open = Some(Open { turn, view: r.view, what: Hung::Menu(menu, r.table) });
        self.light();
        self.next();
    }
    /// What hangs there goes at once.
    fn close(&mut self) {
        match self.open.take() { Some(Open { what: Hung::Menu(m, _), .. }) => m.close(), Some(Open { what: Hung::Slip(s), .. }) => s.send(slip::Msg::Go), Some(Open { what: Hung::Air(s), .. }) => s.send(wifi::Msg::Go), None => {} }
    }
    /// Nothing hangs there any more, and nothing is on its way.
    fn shut(&mut self) {
        self.close();
        (self.coming, self.want, self.behind) = (None, None, None);
        self.light();
    }
    fn done(&mut self, turn: u32, id: Option<u32>) {
        let Some(o) = self.open.take_if(|o| o.turn == turn) else { return };
        let Hung::Menu(menu, table) = o.what else { return };
        if let Some(step) = match id { Some(menu::NEXT) => Some(1), Some(menu::PREVIOUS) => Some(-1), _ => None } { return self.neighbour(o.view, step); }
        self.gone = Some((o.view, now(), Some(menu)));
        // Another one is on its way: this was only the press that asked for it. A line that was chosen counts more.
        if id.is_none() && self.coming.is_some() { return; }
        self.shut();
        let Some(id) = id else { return };
        // Its number is only known to the menu that was open: a key or a click that comes late finds nothing.
        let Some((does, sorry)) = table.of(id & !(menu::RIGHT | menu::DOUBLE)).cloned() else { return };
        match does {
            Does::Act(Act::Card(card)) => self.slip(o.view, card),
            Does::Act(act) => { let app = self.app.clone(); self.start(About::Menu, move || orders::run(&app, &act, sorry)); }
            Does::Tray(tray) => { let (app, button) = (self.app.clone(), if id & menu::RIGHT != 0 { "right" } else if id & menu::DOUBLE != 0 { "double" } else { "left" }); self.start(About::Tray, move || orders::tray_click(&app, &tray, button)); }
        }
    }
    /// Does it, and says what failed.
    fn start(&self, about: About, f: impl FnOnce() -> Result<(), String> + Send + 'static) {
        let me = self.me.clone();
        work(move || me.send(match f() { Ok(()) => Told::Hush(about), Err(e) => Told::Say(e, about) }));
    }
    /// The menu beside this one, round and round.
    fn neighbour(&mut self, from: View, step: i32) {
        let all = self.left();
        match all.iter().position(|v| *v == from) { Some(at) => { self.slid = now(); self.show(all[(at as i32 + step).rem_euclid(all.len() as i32) as usize]) } None => self.shut() }
    }
    /// Another menu without a click. One opening at a time, and a pointer that hurries past opens only the last one.
    fn slide(&mut self, v: View) {
        self.want = Some(v);
        if !std::mem::replace(&mut self.waiting, true) { self.me.after(PAST, Told::Slide); }
    }
    fn next(&mut self) {
        if self.waiting || self.coming.is_some() { return; }
        let Some(v) = self.want.take() else { return };
        if self.open.as_ref().is_none_or(|o| o.view == v) { return; }
        self.slid = now();
        self.show(v);
    }
    /// The lines of these menus may be others now.
    fn again(&self, views: &[View]) {
        let Some(Open { turn, view, what: Hung::Menu(_, table) }) = &self.open else { return };
        if !views.contains(view) { return; }
        let (me, app, turn, view, mut table) = (self.me.clone(), self.app.clone(), *turn, *view, table.clone());
        let tray = if view == View::Tray { self.d.tray.iter().map(|t| (t.clone(), self.picture(t))).collect() } else { vec![] };
        work(move || { let items = lines(&app, view, &mut table, &tray); me.send(Told::Again(turn, items, table)); });
    }

    // ---------- the sheets of ours: Go to Folder, the list of keys, About, the volume ----------
    fn slip(&mut self, view: View, card: lists::Card) {
        self.turn += 1;
        self.coming = Some((self.turn, view));
        self.light();
        let (me, app, turn) = (self.me.clone(), self.app.clone(), self.turn);
        let corner = self.corner(view, 0.);
        let of = |f: fn(&WindowInfo) -> &String| self.d.front.as_ref().map(f).cloned().unwrap_or_default();
        let ask = slip::Ask::new(&self.app, card, turn, lists::name_of(self.d.front.as_ref()), of(|w| &w.exe), of(|w| &w.target), self.scale as f32);
        // The menu fades: the sheet in its place must not see it.
        let old = self.gone.take().and_then(|g| g.2);
        work(move || {
            if let Some(m) = old { m.close(); backdrop::settle(); }
            match slip::lay(&app, ask, corner) { Some(l) => me.send(Told::Laid(Box::new(l))), None => me.send(Told::Slip(turn, slip::End::Gone)) }
        });
    }
    fn laid(&mut self, l: slip::Laid) {
        let Some((turn, view)) = self.coming.filter(|c| c.0 == l.turn) else { return };
        self.coming = None;
        let me = self.me.clone();
        match slip::open(&self.me, self.app.clone(), l, move |e| me.send(Told::Slip(turn, e))) {
            Ok(s) => self.open = Some(Open { turn, view, what: Hung::Slip(s) }),
            Err(e) => log(&e),
        }
        self.light();
    }

    /// The networks in reach.
    fn air(&mut self, l: wifi::Laid) {
        let Some((turn, view)) = self.coming.filter(|c| c.0 == l.turn) else { return };
        self.coming = None;
        let me = self.me.clone();
        let made = wifi::open(&self.me, self.app.clone(), l, move |e| me.send(Told::Slip(turn, e)));
        self.close();
        match made { Ok(s) => self.open = Some(Open { turn, view, what: Hung::Air(s) }), Err(e) => log(&e) }
        self.light();
    }

    // ---------- pages ----------
    fn page(&mut self, p: Part, view: View) {
        // What floats freely has its place 14 from the edge of the screen. Widths as in windows_ui.rs.
        let wide = match view { View::Notes => 344., _ => match self.d.set.control_style.as_str() { "mac" => 292., "horizon" => 360., _ => 316. } };
        let x = (self.d.whole - 14. - wide).round().max(0.);
        self.opener = Some(p);
        let old = self.gone.take().and_then(|g| g.2);
        self.shut();
        #[cfg(test)]
        if true { return lock(&PAGES).push(view.name()); } // a page would start the browser
        let app = self.app.clone();
        self.start(About::Panel, move || { if let Some(m) = old { m.close(); backdrop::settle(); } windows_ui::open_panel(&app, view.name(), x).map_err(|e| words::why(&e, "The menu could not open.")) });
    }

    // ---------- the mouse ----------
    fn pressed(&mut self, p: Option<Part>) { let was = std::mem::replace(&mut self.d.pressed, p); if was != p { self.redraw(was); self.redraw(p); } }
    fn down(&mut self, p: Part, double: bool) {
        self.pressed(Some(p));
        self.unhint();
        self.twice = double;
        // Our own menus open with the press, as on the Mac: one can hold the button and let go on a line.
        let Some(v) = Self::view_of(p).filter(|v| v.is_menu()) else { return };
        // The press closes what hangs there by itself. So its title only opens it again when the pointer had just opened it.
        if self.was_open(v) && now() - self.slid >= SLID { return self.shut(); }
        self.show(v);
    }
    /// This view hangs there, or did until this press.
    fn was_open(&self, v: View) -> bool { self.gone.as_ref().filter(|g| now() - g.1 < SAME_CLICK).map(|g| g.0).or(self.hanging()) == Some(v) }
    fn up(&mut self, p: Part) {
        match p {
            Part::Note => self.hush(),
            Part::Search => { self.shut(); let app = self.app.clone(); self.start(About::Search, move || windows_ui::open_search(&app).map_err(|e| words::why(&e, "Search could not open."))); }
            Part::Tray(i) => self.click(i, if self.twice { "double" } else { "left" }),
            Part::Numbers => { let app = self.app.clone(); self.start(About::Panel, move || task_manager(&app)); }
            p => if let Some(v) = Self::view_of(p).filter(|v| !v.is_menu()) { self.page(p, v) },
        }
    }
    fn click(&self, i: usize, button: &'static str) {
        let Some(id) = self.d.icons().get(i).map(|t| t.id.clone()) else { return };
        let app = self.app.clone();
        self.start(About::Tray, move || orders::tray_click(&app, &id, button));
    }
    fn moved(&mut self, x: f32, y: f32) {
        self.mouse = (x, y);
        // The pages at the right need the browser: it starts now, so that it is there when one of them opens.
        let right = self.d.plan.right.1 > 0. && x as f64 >= self.d.plan.right.0;
        if right != self.warm { self.warm = right; if right { native::warm(&self.app); } }
        let p = self.d.plan.at(x, y);
        if p == self.over { return; }
        self.over = p;
        self.unhint();
        if p.is_some() && self.d.pressed.is_none() { self.hints += 1; self.me.after(hint::REST, Told::Hint(self.hints)); }
        // Along the open menus.
        let (Some(v), Some(open)) = (p.filter(|p| p.left()).and_then(Self::view_of), self.hanging()) else { return };
        if open == v { self.want = None; } else if self.left().contains(&open) { self.slide(v); }
    }
    fn left_it(&mut self) { (self.over, self.warm) = (None, false); self.unhint(); }

    // ---------- hints ----------
    fn unhint(&mut self) { self.hints += 1; if let Some(h) = self.hint.take() { h.close(); } }
    fn hinted(&mut self) {
        let Some(text) = self.over.filter(|_| self.hanging().is_none() && self.d.pressed.is_none()).map(|p| self.d.hint(p)).filter(|t| !t.trim().is_empty()) else { return };
        let at = (self.area.x + (self.mouse.0 * self.scale as f32) as i32, self.area.y + self.area.h);
        match hint::open(&self.me, text, at, self.area, self.scale as f32, self.d.look.dark, self.d.forced) { Ok(h) => self.hint = Some(h), Err(e) => log(&e) }
    }
}

impl Face for Bar {
    type Msg = Told;
    fn paint(&mut self, c: &mut Canvas, now: f64) -> bool { self.d.paint(c, now) }
    fn names(&self) -> Vec<Name> { self.d.names() }
    fn input(&mut self, i: Input, _: &Sheet<Told>) {
        match i {
            Input::Move { x, y } => self.moved(x, y),
            Input::Leave => self.left_it(),
            Input::Down { x, y, button: 0, double, .. } => if let Some(p) = self.d.plan.at(x, y) { self.down(p, double) },
            Input::Up { x, y, button: 0 } => {
                let was = self.d.pressed;
                self.pressed(None);
                if let Some(p) = was.filter(|p| self.d.plan.at(x, y) == Some(*p)) { self.up(p); }
            }
            Input::Down { button: 2, .. } => self.shuts = self.was_open(View::Logo),
            Input::Up { x, y, button: 2 } => match self.d.plan.at(x, y) { Some(Part::Logo | Part::App) => if self.shuts { self.shut() } else { self.show(View::Logo) }, Some(Part::Tray(i)) => self.click(i, "right"), Some(Part::Numbers) => self.page(Part::Numbers, View::Control), _ => {} },
            Input::Lost => self.pressed(None),
            _ => {}
        }
    }
    fn told(&mut self, m: Told, _: &Sheet<Told>) {
        match m {
            Told::Word(Word::Place { area, scale }) => {
                let whole = area.w as f64 / scale;
                let other = whole != self.d.whole;
                (self.area, self.scale) = (area, scale);
                (self.d.whole, self.d.scale) = (whole, scale as f32);
                self.me.place(area.x, area.y, area.w, area.h);
                self.d.tick();
                self.fit();
                if other { self.read_strip(); } // another screen size
            }
            Told::Word(Word::Show(on)) => {
                if on == self.shown { return; }
                self.shown = on;
                if !on { self.shut(); self.unhint(); } // no menu outlives a full-screen window
                self.me.show(on);
                self.tick();
            }
            Told::Word(Word::Dismiss) => self.shut(),
            Told::Word(Word::Out) => self.left_it(),
            Told::Word(Word::Slide(_) | Word::Behind(_)) => {}
            Told::Word(Word::End) => { self.shut(); self.unhint(); self.me.close(); }
            Told::Set(s) => {
                if self.d.set == *s { return; }
                let (icons, start) = (s.icons() != self.d.set.icons(), s.welcomed && !self.d.set.welcomed);
                amount(&s);
                self.d.set = *s;
                if icons { self.read_logo(); }
                // From now on the key for Force Quit is ours.
                if start { let app = self.app.clone(); work(move || orders::prepare(&app)); }
                self.tick();
                self.fit();
            }
            Told::Look(l) => {
                let again = l.wallpaper != self.d.look.wallpaper || (self.d.look.bar_color.is_some() && l.bar_color.is_none());
                if self.d.look == l { return; }
                self.d.look = l;
                self.fit();
                if again { self.read_strip(); }
            }
            // The tick also corrects the clock after sleep.
            Told::Status(s) => { if self.d.status.as_ref() != Some(&*s) { self.d.status = Some(*s); self.fit(); } self.tick(); }
            Told::Sky(s) => if self.d.sky != s { self.d.sky = s; self.fit(); },
            Told::Front(w) => {
                if self.d.front != w { self.d.front = w; self.fit(); }
                self.again(&[View::App, View::Window]);
            }
            Told::Tray(t) => self.tray(t),
            Told::Picture(id, v, both) => {
                // An older one that comes late must not take the place of the new one.
                if self.d.tray.iter().any(|t| t.id == id && t.v == v) { self.d.pictures.retain(|p| p.0 != id); self.d.pictures.push((id, v, both)); self.me.redraw(); }
            }
            Told::Logo(l) => { self.d.logo = Some(l); self.redraw(Some(Part::Logo)); }
            Told::Strip(n, s) => if n == self.reading { self.d.strip = s; self.fit(); },
            Told::Gap(g) => if self.d.gap != g { self.d.gap = g; self.fit(); },
            Told::Quiet(on) => if self.d.quiet != on { self.d.quiet = on; self.fit(); },
            Told::Asked(opaque) => { self.d.opaque = opaque; self.d.forced = asked::Forced::now(); self.d.still = asked::still(); self.fit(); }
            Told::Say(text, about) => self.say(text, about),
            Told::Hush(about) => if self.note == Some(about) { self.hush(); },
            Told::Unsay(n) => if n == self.notes { self.hush(); },
            Told::Tick(n) => if n == self.ticks { self.tick(); },
            Told::Page(v) => { if v.is_some() { self.shut(); } self.page = v; self.light(); }
            Told::Search(on) => if self.d.search != on { if on { self.shut(); } self.d.search = on; self.redraw(Some(Part::Search)); },
            Told::Slide => { self.waiting = false; self.next(); }
            Told::Hint(n) => if n == self.hints { self.hinted(); },
            Told::Ready(r) => self.ready(*r),
            Told::Again(turn, items, new) => if let Some(Open { turn: t, what: Hung::Menu(menu, table), .. }) = &mut self.open { if *t == turn { *table = new; menu.set(items); } },
            Told::Fresh(turn) => if self.open.as_ref().is_some_and(|o| o.turn == turn) { self.again(&[View::Logo]); },
            Told::Done(turn, id) => self.done(turn, id),
            Told::Laid(l) => self.laid(*l),
            Told::Air(l) => self.air(*l),
            Told::Slip(_, slip::End::Sorry(e)) => self.say(e, About::Menu),
            Told::Slip(turn, end) => {
                let coming = self.coming.take_if(|c| c.0 == turn).map(|c| c.1);
                let Some(view) = coming.or_else(|| self.open.take_if(|o| o.turn == turn).map(|o| o.view)) else { return };
                match end {
                    slip::End::Gone | slip::End::Sorry(_) => { self.gone = Some((view, now(), None)); if self.coming.is_none() { self.shut(); } }
                    slip::End::Turn(step) => self.neighbour(view, step),
                    slip::End::Back => self.show(view),
                    slip::End::Launch(target, sorry) => {
                        self.shut();
                        #[cfg(test)]
                        if true { let _ = sorry; return lock(&PAGES).push(target); } // nothing of Windows opens in a test
                        let app = self.app.clone();
                        self.start(About::Menu, move || orders::run(&app, &Act::Launch(target.into(), None), sorry));
                    }
                }
            }
        }
    }
    fn message(&mut self, m: u32, w: usize, l: isize, _: &Sheet<Told>) -> Option<isize> {
        native::bar_message(m, w, l);
        match m {
            WM_SETTINGCHANGE | WM_SYSCOLORCHANGE => { let me = self.me.clone(); work(move || me.send(Told::Asked(asked::opaque() || asked::contrast()))); }
            WM_TIMECHANGE => self.me.send(Told::Tick(self.ticks)),
            _ => {}
        }
        None
    }
}
