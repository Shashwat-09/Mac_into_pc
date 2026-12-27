//! The windows of the cards and what goes on behind them: all on one thread. A sheet that is never seen hears the news of the app and sets the
//! one clock; every card is a sheet beside it. What asks Windows, a disk or the net runs on other threads and comes back as a message.
use super::{board::{self, At, Board}, events, face, files, ics, kit::*, live, shade::{self, Shade}, stand, weather::Weather, when::{self, Now, DAY, MIN}};
use crate::{
    commands, desktop, mission, native::{self, desk::{self, Why}, hud::{asked, glass}, pics}, saver, settings::{Settings, Skin, Theme, WidgetStyle}, shots, state::{lock, log, AppState}, wallpaper,
    weather::weather_now, widgets::{self, Device, Disk, Item, Reminder}, widgets_more::{self, Money}, windows_ui,
};
use serde_json::{json, Value};
use std::{cell::{Cell, RefCell}, collections::{HashMap, HashSet}, path::Path, sync::{atomic::{AtomicBool, AtomicI64, Ordering::SeqCst}, Mutex}};
use tauri::{async_runtime::block_on, AppHandle, Manager};
use vt_draw::{menu, Canvas, Colour, Cursor, Face, Image, Input, Look2, Name, Role, Sheet, R};
use vt_system::usage::ScreenTime;
use vt_win::Rect;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::{Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE}, WindowsAndMessaging::*};

const TITLE: &str = "Mac_into_pc widgets";
const TICK: usize = 7;
/// The clock of what moves all the time, and its step in ms.
const ROLL: (usize, u32) = (8, 50);
/// ms: a card glides to its place, comes, goes.
const GLIDE: f64 = 220.;
const COMES: f64 = 200.;
const GOES: f64 = 160.;
/// The mouse has to move so far (css px) before a press becomes a drag.
const FAR: f32 = 4.;
/// A second click on the same thing within this time starts nothing again.
const DOUBLE: i64 = 500;
/// After so many tries, five minutes apart, a folder is gone.
const AWAY: u32 = 3;
/// No movement of a card lasts longer, ms. One that still wants the next frame then gets it only now and then.
const RUSH: i64 = 4000;

// ---------- what is asked for, and how often ----------
/// Asked again after `every` while a card that needs it is there and can be seen, never otherwise.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum What { Devices, Disks, Screen, Rates, Files(String), Photos(String), Calendar(String) }
impl What {
    fn every(&self) -> i64 { match self { What::Devices => 2 * MIN, What::Disks => 5 * MIN, What::Screen => MIN, What::Rates => 60 * MIN, What::Files(_) => files::EVERY, What::Photos(_) => DAY, What::Calendar(_) => 15 * MIN } }
    /// What a card needs.
    fn of(i: &Item) -> Vec<What> {
        let word = |k: &str| i.opt[k].as_str().unwrap_or_default().to_owned();
        match i.kind.as_str() {
            "batteries" => vec![What::Devices], "system" => if i.size == "m" { vec![What::Disks] } else { vec![] }, "screen" => vec![What::Screen], "rates" => vec![What::Rates],
            "files" => vec![What::Files(Some(word("folder")).filter(|f| !f.is_empty()).unwrap_or_else(|| files::RECENTS.into()))], "photos" | "instant" => vec![What::Photos(word("folder"))],
            "events" => events::sources(&i.opt).into_iter().map(What::Calendar).collect(), _ => vec![],
        }
    }
}
#[derive(Default)]
struct Asks { last: HashMap<What, i64>, busy: HashSet<What> }
impl Asks {
    /// What has to be asked for now, and when to look again. `at`: when a thing that was asked for at the second time is due again.
    fn due(&mut self, wanted: &HashSet<What>, ms: i64, at: impl Fn(&What, i64) -> i64) -> (Vec<What>, Option<i64>) {
        self.last.retain(|w, _| wanted.contains(w));
        let (mut now, mut next) = (vec![], None::<i64>);
        for w in wanted.iter().filter(|w| !self.busy.contains(w)) {
            // Never asked for, or the clock of the PC was set back.
            let t = self.last.get(w).filter(|l| **l <= ms).map_or(ms, |l| at(w, *l));
            if t <= ms + 500 { now.push(w.clone()); } else { next = Some(next.map_or(t, |n| n.min(t))); }
        }
        for w in &now { self.last.insert(w.clone(), ms); self.busy.insert(w.clone()); }
        (now, next)
    }
}
enum Answer { Devices(Vec<Device>), Disks(Vec<Disk>), Screen(ScreenTime), Rates(Option<Money>), Files(Result<(String, Vec<File>), String>), Photos(Option<Vec<String>>), Calendar(Result<(String, Vec<ics::Appointment>, i64), String>), No }
fn ask(app: &AppHandle, w: &What) -> Answer {
    let app = app.clone();
    match w {
        What::Devices => block_on(widgets::widget_devices()).map_or(Answer::No, Answer::Devices),
        What::Disks => block_on(widgets::widget_disks()).map_or(Answer::No, Answer::Disks),
        What::Screen => block_on(widgets_more::widget_screen_time(app)).map_or(Answer::No, Answer::Screen),
        What::Rates => block_on(widgets_more::widget_rates(app)).map_or(Answer::No, Answer::Rates),
        What::Photos(f) => Answer::Photos(block_on(widgets::widget_photos(Some(f.clone()).filter(|f| !f.is_empty()))).ok().map(|p| p.paths)),
        What::Files(path) => Answer::Files(block_on(crate::finder::folder_list(app, path.clone(), false)).map(|f| {
            let file = |e: &vt_files::folder::Entry| File { path: e.path.clone(), name: e.name.clone(), what: e.type_name.clone(), kind: serde_json::to_value(e.kind).ok().and_then(|k| k.as_str().map(Into::into)).unwrap_or_default(), is_dir: e.is_dir, modified: e.modified, created: e.created, online: e.online_only };
            let mut all: Vec<File> = f.items.iter().filter(|e| !e.path.is_empty() && !e.name.is_empty()).map(file).collect();
            if path != files::RECENTS { all.sort_by_key(|e| std::cmp::Reverse(e.modified.max(e.created))); }
            all.truncate(7); // no card shows more
            (f.name, all)
        }).map_err(|e| if e.is_empty() || e.len() > 90 { "This folder cannot be read.".into() } else { e })),
        What::Calendar(source) => Answer::Calendar(block_on(widgets_more::widget_calendar(app, source.clone())).map(|i| {
            let (c, t) = (ics::parse(&i.text), Now::here().t);
            let found = c.between(when::midnight(&t, 0), when::midnight(&t, events::AHEAD));
            (c.name, found, i.at)
        })),
    }
}

// ---------- pictures ----------
/// A number for a cover without going through all of its megabyte.
pub fn number_of_art(s: &str) -> u64 { let b = s.as_bytes(); let step = (b.len() / 64).max(1); hash(&(b.len(), b.chunks(step).map(|c| &c[..c.len().min(48)]).collect::<Vec<_>>())) }
pub fn from_base64(s: &str) -> Vec<u8> {
    let of = |b: u8| match b { b'A'..=b'Z' => b - b'A', b'a'..=b'z' => b - b'a' + 26, b'0'..=b'9' => b - b'0' + 52, b'+' => 62, b'/' => 63, _ => 64 };
    let (mut out, mut n, mut bits) = (Vec::with_capacity(s.len() / 4 * 3), 0u32, 0);
    for v in s.bytes().map(of).filter(|v| *v < 64) { n = n << 6 | u32::from(v); bits += 6; if bits >= 8 { bits -= 8; out.push((n >> bits) as u8); } }
    out
}
/// No larger than it is seen when it fills w x h pixels.
pub(super) fn filling(i: Image, w: u32, h: u32) -> Image {
    let k = (w as f32 / i.w().max(1) as f32).max(h as f32 / i.h().max(1) as f32);
    if k >= 1. { i } else { i.scaled((i.w() as f32 * k).ceil() as u32, (i.h() as f32 * k).ceil() as u32) }
}
/// Gets a picture on a worker. `true` at the end: it is the last word; else it only stands in for a better one.
fn fetch(app: &AppHandle, w: Want, scale: f32, done: impl FnOnce(Want, Option<Image>, bool) + Send + 'static) {
    let app = app.clone();
    match w {
        Want::Icon { ref target, px, ref dir } => { let (target, dir) = (target.clone(), dir.clone()); pics::icon_later(&app, &target, px, dir.as_deref(), move |i| { let last = i.as_ref().is_some_and(|i| i.last); done(w, i.and_then(|i| Image::decode(&i.data)), last); }); }
        Want::Thumb { ref path, px, .. } => { let path = path.clone(); pics::later(move || { let i = pics::thumb(&app, &path, px).and_then(|b| Image::decode(&b)); done(w, i, true); }); }
        Want::Photo { ref path, px, w: wide, h } => { let path = path.clone(); pics::later(move || { let i = pics::thumb(&app, &path, px).and_then(|b| Image::decode(&b)).map(|i| filling(i, wide, h)); done(w, i, true); }); }
        Want::Cover(id) | Want::Back(id) => pics::later(move || {
            // The song may be another one by now: then somebody has asked for that already.
            let art = lock(&app.state::<AppState>().status).as_ref().and_then(|s| s.media.as_ref()?.art.clone()).filter(|a| number_of_art(a) == id);
            let i = art.and_then(|a| Image::decode(&from_base64(a.split_once(',')?.1)));
            let side = (164. * scale).ceil() as u32;
            let i = i.map(|i| if matches!(w, Want::Back(_)) { live::back(&i) } else { filling(i, side, side) });
            done(w, i, true);
        }),
        Want::Glow(_) => {} // made here, see `refresh`
    }
}
/// An icon that only stands in is asked for again after so long, then every five minutes; one that never comes only these three times.
const PAUSES: [i64; 3] = [4_000, 15_000, 60_000];

// ---------- the kinds, as their menus name them ----------
struct Kind { kind: &'static str, name: &'static str, sizes: &'static [&'static str], options: bool }
const fn kind(kind: &'static str, name: &'static str, sizes: &'static [&'static str], options: bool) -> Kind { Kind { kind, name, sizes, options } }
const KINDS: [Kind; 24] = [
    kind("batteries", "Batteries", &["s", "m"], false), kind("calendar", "Calendar", &["s", "m", "l"], false), kind("events", "Up Next", &["s", "m", "l"], true), kind("clock", "Clock", &["s"], true), kind("world", "World Clock", &["m"], true),
    kind("rates", "Currencies", &["s", "m", "l"], true), kind("files", "Files", &["m", "l"], true), kind("music", "Now Playing", &["s", "m"], false), kind("notes", "Notes", &["s", "m", "l"], true), kind("photos", "Photos", &["s", "m", "l"], true),
    kind("reminders", "Reminders", &["s", "m", "l"], false), kind("screen", "Screen Time", &["s", "m", "l"], false), kind("shortcuts", "Shortcuts", &["s", "m", "l"], true), kind("system", "Activity", &["s", "m"], false), kind("weather", "Weather", &["s", "m", "l"], false),
    kind("record", "Record Player", &["s", "m"], true), kind("moon", "Moon", &["s", "m"], true), kind("daylight", "Daylight", &["s", "m"], false), kind("flip", "Flip Clock", &["s", "m"], true), kind("year", "Year", &["s", "m", "l"], true),
    kind("instant", "Instant Photo", &["s", "l"], true), kind("words", "Words", &["s", "m", "l"], true), kind("date", "Date", &["s", "m"], true), kind("water", "Water", &["s"], true),
];
/// The menu of a card: what stands in it, and what each line does.
#[derive(Clone, Debug, PartialEq)]
enum Choice { Options, Size(&'static str), Remove, Widgets }
fn entries(i: &Item) -> Vec<(String, Option<bool>, Option<Choice>)> {
    let k = KINDS.iter().find(|k| k.kind == i.kind);
    let mut all = vec![];
    if let Some(k) = k.filter(|k| k.options) { all.push((format!("Edit \u{201c}{}\u{201d}…", k.name), None, Some(Choice::Options))); }
    for s in k.map_or(&[][..], |k| k.sizes) { all.push((match *s { "s" => "Small", "m" => "Medium", _ => "Large" }.into(), Some(*s == i.size), Some(Choice::Size(s)))); }
    all.push(("Remove Widget".into(), None, Some(Choice::Remove)));
    all.push((String::new(), None, None));
    all.push(("Edit Widgets…".into(), None, Some(Choice::Widgets)));
    all
}
/// Clear glass without colours: as the setting says, or while another window is in front.
fn clear(style: WidgetStyle, desktop_in_front: bool) -> bool { style == WidgetStyle::Mono || (style != WidgetStyle::Color && !desktop_in_front) }

/// A card of a kind that nobody here knows.
struct Newer;
impl Card for Newer {
    fn names(&self, x: &Ctx) -> Vec<Name> { let (w, _) = board::css(x.size()); vec![words(R::new(16., 16., w - 32., 48.), "This widget belongs to a newer Mac_into_pc.")] }
    fn paint(&self, c: &mut Canvas, x: &Ctx, l: &Look) { let (w, _) = board::css(x.size()); c.lines("This widget belongs to a newer Mac_into_pc.", &f(13., 500).line(16.), R::new(16., 16., w - 32., 100.), l.ink2, vt_draw::Align::Left, 6); }
    fn key(&self, _: &Ctx) -> u64 { 0 }
}

// ---------- the news ----------
pub enum Msg {
    Settings, Look, Front(bool), Weather(Option<vt_search::weather::Weather>), Status(Status), Past(u8), Reminders(Vec<Reminder>), List(Vec<Item>, Vec<Reminder>, Vec<R>), Seen(bool), Edit(bool), Room(f32, f32),
    Got(Got), Pic(Want, Option<Image>, bool), Paper(Option<Image>), Done { id: String, act: Act, ok: bool }, Chose(String, Choose),
    /// Something about the PC is another one: the screen, the contrast, the clock, the window of the desktop, or it has slept.
    World,
    /// A window of a card is gone.
    Lost,
    /// Each back right above the desktop, if it is not there.
    Down,
    #[cfg(test)]
    Try(Box<dyn FnOnce(&mut Engine) + Send>),
}
pub struct Got(What, Answer);
pub struct Choose(Choice);

/// Can anybody see the cards? What is told so often that it would cost something is only told then.
static SEEN: AtomicBool = AtomicBool::new(true);
/// There is a card with the line of the processor.
static LINE: AtomicBool = AtomicBool::new(false);
/// The window of the desktop on which the cards were laid.
static DESK: AtomicI64 = AtomicI64::new(0);

/// Never in a safe run: there nothing on the desktop may change.
pub fn start(app: &AppHandle) { if !app.state::<AppState>().safe { begin(app); } }
pub(super) fn begin(app: &AppHandle) {
    let own = app.clone();
    let look = Look2 { title: TITLE, topmost: false, through: true, focusable: false, class: "MacIntoPcCards" };
    let root = match vt_draw::open(look, move |s| { ENGINE.set(Some(Engine::new(own, s.clone()))); Root }) { Ok(s) => s, Err(e) => return log(&format!("no widgets: {e}")) };
    #[cfg(test)]
    { *lock(&super::stage::ROOT) = Some(root.clone()); }
    // First listen, then ask: what changes in between comes twice, and not never.
    let hear = |name: &str, f: fn(&AppHandle, &str) -> Option<Msg>| { let (app_, root) = (app.clone(), root.clone()); native::hear(app, name, move |p| if let Some(m) = f(&app_, p) { root.send(m); }); };
    hear("settings-changed", |_, _| Some(Msg::Settings));
    hear("look-changed", |_, _| Some(Msg::Look));
    hear("wallpaper-changed", |_, _| Some(Msg::Look));
    hear("desktop-there", |_, _| Some(Msg::World));
    hear("front-changed", |_, p| Some(Msg::Front(p == "null")));
    hear("weather-changed", |_, p| serde_json::from_str(p).ok().map(Msg::Weather));
    hear("status-changed", |app, _| status(app));
    hear("reminders-changed", |_, p| serde_json::from_str(p).ok().map(Msg::Reminders));
    hear("widgets-changed", |_, p| list(&serde_json::from_str(p).ok()?));
    hear("widgets-seen", |_, p| serde_json::from_str::<Value>(p).ok()?["seen"].as_bool().map(Msg::Seen));
    hear("desktop-edit", |_, p| serde_json::from_str::<Value>(p).ok()?["on"].as_bool().map(Msg::Edit));
    hear("desktop-changed", |_, p| { let v: Value = serde_json::from_str(p).ok()?; Some(Msg::Room(v["top"].as_f64()? as f32, v["bottom"].as_f64()? as f32)) });
    let app = app.clone();
    crate::background::aside(move || {
        if let Ok(s) = block_on(desktop::desktop_state(app.clone())) { root.send(Msg::Room(s.top as f32, s.bottom as f32)); }
        root.send(Msg::Weather(block_on(weather_now(app.clone())).unwrap_or_default()));
        let _ = block_on(commands::status(app.clone()));
        if let Some(m) = status(&app) { root.send(m); }
        read_list(&app, &root);
    });
}
/// Reads the list; when that does not work, again after 1, 2, 4 ... 30 seconds.
fn read_list(app: &AppHandle, root: &Sheet<Msg>) {
    let mut wait = 1;
    loop {
        match block_on(widgets::widgets_get(app.clone())) {
            Ok(s) => return root.send(Msg::List(s.items, s.reminders, s.others.iter().map(rect).collect())),
            Err(e) => { log(&e); std::thread::sleep(std::time::Duration::from_secs(wait)); wait = (wait * 2).min(30); }
        }
    }
}
fn rect(r: &[f64; 4]) -> R { R::new(r[0] as f32, r[1] as f32, r[2] as f32, r[3] as f32) }
fn list(v: &Value) -> Option<Msg> {
    let read = |k: &str| v[k].clone();
    Some(Msg::List(serde_json::from_value(read("items")).ok()?, serde_json::from_value(read("reminders")).unwrap_or_default(), serde_json::from_value::<Vec<[f64; 4]>>(read("others")).unwrap_or_default().iter().map(rect).collect()))
}
/// Told every other second while anything changes, with a cover of a megabyte in it: so only what the cards need, and only when that is new.
fn status(app: &AppHandle) -> Option<Msg> {
    static LAST: Mutex<Option<Status>> = Mutex::new(None);
    if !SEEN.load(SeqCst) {
        *lock(&LAST) = None;
        // Only the line of the last two minutes goes on.
        return if LINE.load(SeqCst) { lock(&app.state::<AppState>().status).as_ref().map(|s| Msg::Past(s.hardware.cpu)) } else { None };
    }
    let now = Status::of(lock(&app.state::<AppState>().status).as_ref()?);
    let mut last = lock(&LAST);
    if last.as_ref() == Some(&now) { return None; }
    *last = Some(now.clone());
    Some(Msg::Status(now))
}

struct Root;
impl Face for Root {
    type Msg = Msg;
    fn paint(&mut self, _: &mut Canvas, _: f64) -> bool { false }
    fn input(&mut self, _: Input, _: &Sheet<Msg>) {}
    fn told(&mut self, m: Msg, _: &Sheet<Msg>) { with(|e| e.told(m)); }
    fn message(&mut self, m: u32, w: usize, _: isize, s: &Sheet<Msg>) -> Option<isize> {
        match m {
            WM_TIMER if w == TICK => { with(Engine::refresh); return Some(0); }
            WM_TIMER if w == ROLL.0 => { with(Engine::roll); return Some(0); }
            WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE | WM_SYSCOLORCHANGE | WM_TIMECHANGE | WM_POWERBROADCAST => s.send(Msg::World),
            _ => {}
        }
        None
    }
}
/// The window of one card.
struct Pane { id: String, root: Sheet<Msg> }
impl Face for Pane {
    type Msg = ();
    fn paint(&mut self, c: &mut Canvas, now: f64) -> bool { with(|e| e.paint(&self.id, c, now)).unwrap_or(false) }
    fn input(&mut self, i: Input, _: &Sheet<()>) { with(|e| e.input(&self.id, i)); }
    fn names(&self) -> Vec<Name> { with(|e| e.names(&self.id)).unwrap_or_default() }
    fn act(&mut self, id: u64, a: vt_draw::Act, _: &Sheet<()>) -> bool { a == vt_draw::Act::Press && with(|e| e.press(&self.id, id)).unwrap_or(true) }
    fn told(&mut self, (): (), _: &Sheet<()>) {}
    fn message(&mut self, m: u32, _: usize, l: isize, _: &Sheet<()>) -> Option<isize> {
        match m { WM_WINDOWPOSCHANGING => stand::keep(l), WM_DESTROY => self.root.send(Msg::Lost), _ => {} }
        None
    }
}
/// The shadow of a card. It is drawn once and then only moved.
struct Under { id: String }
impl Face for Under {
    type Msg = ();
    fn paint(&mut self, c: &mut Canvas, _: f64) -> bool {
        with(|e| {
            let l = e.look(&self.id);
            let (Some(o), k) = (e.cards.get(&self.id), e.screen.1) else { return };
            let rim = if o.lifted { HELD_SHADE } else { SHADE };
            c.translate((rim.l * k).round() / k, (rim.t * k).round() / k);
            shadow(c, &o.item.size, &l, o.lifted);
        });
        false
    }
    fn input(&mut self, _: Input, _: &Sheet<()>) {}
    fn told(&mut self, (): (), _: &Sheet<()>) {}
    fn message(&mut self, m: u32, _: usize, l: isize, _: &Sheet<()>) -> Option<isize> { if m == WM_WINDOWPOSCHANGING { stand::keep(l); } None }
}
/// Where a card will land: light with a dark rim, so that it shows on every wallpaper.
struct Spotlight;
impl Face for Spotlight {
    type Msg = ();
    fn paint(&mut self, c: &mut Canvas, _: f64) -> bool {
        with(|e| if let Some((_, w, h)) = &e.spot {
            let r = R::new(2., 2., *w, *h);
            c.stroke_out(r, ROUND, 1., BLACK.a(0.38));
            c.fill(r, ROUND, WHITE.a(0.16));
            c.stroke(r, ROUND, 3., BLACK.a(0.2));
            c.stroke(r, ROUND, 2., WHITE.a(0.9));
        });
        false
    }
    fn input(&mut self, _: Input, _: &Sheet<()>) {}
    fn told(&mut self, (): (), _: &Sheet<()>) {}
}

thread_local! { static ENGINE: RefCell<Option<Engine>> = const { RefCell::new(None) }; }
/// None: it is busy, or this is not its thread.
fn with<T>(f: impl FnOnce(&mut Engine) -> T) -> Option<T> { ENGINE.with(|e| e.try_borrow_mut().ok()?.as_mut().map(f)) }

// ---------- the engine ----------
pub(super) struct One {
    item: Item, face: Box<dyn Card>, sheet: Sheet<()>, under: Sheet<()>, key: Option<u64>,
    /// Where the card is on the screen, css px, and its place.
    r: R,
    mouse: Option<(f32, f32)>, press: Option<Press>, lifted: bool, hot: Option<usize>, clicked: Option<(Act, i64)>,
    glide: Option<(R, f64)>, comes: Option<f64>, goes: Option<f64>, shown: bool,
    /// Since when it wants one frame after the other, unix ms.
    rush: Cell<Option<i64>>,
}
impl One {
    /// Both sheets to a place, css px.
    fn place(&self, screen: (Rect, f32), r: R) {
        let (a, b) = if self.lifted { (HELD, HELD_SHADE) } else { (BARE, SHADE) };
        for (s, rim) in [(&self.under, b), (&self.sheet, a)] { let to = px(screen, r, rim); s.place(to.0, to.1, to.2, to.3); }
    }
    fn alpha(&self, k: f32) { self.sheet.alpha(k); self.under.alpha(k); }
    fn close(&self) { self.sheet.close(); self.under.close(); }
    /// `shaded`: with its shadow.
    fn show(&self, on: bool, shaded: bool) { self.under.show(on && (shaded || self.lifted)); self.sheet.show(on); }
    fn lay(&self, desk: HWND, first: bool) { stand::lay(self.under.hwnd(), desk, first); stand::lay(self.sheet.hwnd(), desk, first); }
}
#[derive(Clone, Copy)]
struct Press { at: (f32, f32), screen: (f32, f32), from: R, may: bool }
pub(super) struct Engine {
    app: AppHandle, root: Sheet<Msg>, d: Data, items: Vec<Item>, others: Vec<R>, cards: HashMap<String, One>, asks: Asks,
    room: Option<(f32, f32)>, screen: (Rect, f32), front: bool, dark: bool, wish: Wish, seen: bool, editing: bool, known: bool,
    paper: Option<Image>, shade: Option<Shade>, papering: bool,
    fetching: HashSet<Want>, stale: HashSet<Want>, late: HashMap<Want, (usize, i64)>, icons: u64,
    /// How often a folder with pictures could not be read, one time after the other.
    away: HashMap<String, u32>,
    /// The outline while a card is dragged, and where it would land.
    spot: Option<(Sheet<()>, f32, f32)>, to: Option<At>, tries: u32,
    /// When the one clock rings, unix ms. None: it does not run.
    rings: Option<i64>,
    /// Does something move all the time?
    rolls: bool,
}
impl Engine {
    fn new(app: AppHandle, root: Sheet<Msg>) -> Engine {
        let st = app.state::<AppState>();
        let (settings, front, dark) = (lock(&st.settings).clone(), lock(&st.front).is_none(), lock(&st.look).dark);
        let language = when::language();
        let d = Data { week: when::week(&language), language, settings, ..Default::default() };
        let mut e = Engine {
            root, d, front, dark, items: vec![], others: vec![], cards: HashMap::new(), asks: Asks::default(), room: None, screen: (Rect { x: 0, y: 0, w: 0, h: 0 }, 1.), wish: Wish::default(), seen: true, editing: false, known: false,
            paper: None, shade: None, papering: false, fetching: HashSet::new(), stale: HashSet::new(), late: HashMap::new(), icons: 0, away: HashMap::new(), spot: None, to: None, tries: 0, rings: None, rolls: false, app: app.clone(),
        };
        e.world();
        e.icons = e.icon_turn();
        e
    }
    /// What the look of an icon depends on.
    fn icon_turn(&self) -> u64 { let s = &self.d.settings; hash(&(json!([s.icon_style, s.icon_pack, s.icon_tiles, s.icon_custom]).to_string(), &s.accent)) }
    fn world(&mut self) {
        let (m, k) = vt_win::primary_monitor();
        self.screen = (m, k as f32);
        self.d.calm = asked::still();
        self.dress();
    }
    fn dress(&mut self) {
        let s = &self.d.settings;
        let forced = asked::Forced::now().map(|f| Sys { canvas: f.canvas, text: f.text, light: f.highlight, on_light: f.canvas, grey: f.border, button: f.canvas, on_button: f.border });
        let dark = match s.theme { Theme::Auto => self.dark, Theme::Dark => true, Theme::Light => false };
        self.wish = Wish { dark, mono: clear(s.widget_style, self.front), solid: s.skin == Skin::Solid || asked::opaque(), more: forced.is_some(), calm: self.d.calm, forced };
        self.papers();
    }
    /// The softened wallpaper is only needed for clear glass: with coloured cards nobody reads it.
    fn papers(&mut self) {
        if !self.wish.mono || self.wish.solid { (self.paper, self.shade) = (None, None); return; }
        if self.paper.is_some() || self.papering { return; }
        self.papering = true;
        let (app, root) = (self.app.clone(), self.root.clone());
        // It is soft: a third of its pixels says the same.
        pics::later(move || { let i = pics::wallpaper(&app, false).and_then(|b| Image::decode(&b)); root.send(Msg::Paper(i.map(|i| { let k = 320. / i.w().max(320) as f32; i.scaled((i.w() as f32 * k) as u32, (i.h() as f32 * k) as u32) }))); });
    }
    fn css(&self) -> (f32, f32) { let (m, k) = self.screen; (m.w as f32 / k, m.h as f32 / k) }
    fn board(&self) -> Board { let ((w, h), (top, bottom)) = (self.css(), self.room.unwrap_or((34., 82.))); Board::new(w, h, top, bottom) }

    fn told(&mut self, m: Msg) {
        match m {
            Msg::Settings => {
                self.d.settings = lock(&self.app.state::<AppState>().settings).clone();
                let turn = self.icon_turn();
                if turn != self.icons { self.icons = turn; self.stale.extend(self.d.pics.keys().filter(|w| matches!(w, Want::Icon { .. })).cloned()); }
                self.dress();
                self.again();
                self.lay(false);
            }
            Msg::Look => { self.dark = lock(&self.app.state::<AppState>().look).dark; self.paper = None; self.dress(); self.again(); }
            Msg::Paper(i) => { let (w, h) = self.css(); self.papering = false; self.shade = i.as_ref().and_then(|i| Shade::new(i, w, h)); self.paper = i; self.again(); }
            Msg::Front(on) => if std::mem::replace(&mut self.front, on) != on { let was = self.wish; self.dress(); if was != self.wish { self.again(); } },
            Msg::World => { let was = (self.screen, self.wish, self.d.calm); self.world(); if was != (self.screen, self.wish, self.d.calm) { self.again(); self.lay(false); } }
            Msg::Weather(w) => self.d.weather = w,
            Msg::Status(s) => { live::remember(&mut self.d.past, Now::here().ms, s.cpu); self.d.status = Some(s); }
            Msg::Past(v) => return live::remember(&mut self.d.past, Now::here().ms, v),
            Msg::Reminders(l) => self.d.reminders = l,
            Msg::List(items, reminders, others) => { self.items = items.into_iter().filter(|i| i.place == "desk").collect(); (self.d.reminders, self.others) = (reminders, others); let first = !std::mem::replace(&mut self.known, true); self.lay(!first); }
            Msg::Room(top, bottom) => if self.room.replace((top, bottom)) != Some((top, bottom)) { self.lay(false); },
            Msg::Seen(on) => {
                self.seen = on;
                SEEN.store(on, SeqCst);
                if on {
                    // Files may have changed meanwhile, and nobody told the status.
                    self.asks.last.retain(|w, _| !matches!(w, What::Files(_)));
                    if let Some(Msg::Status(s)) = status(&self.app) { self.d.status = Some(s); }
                    self.lay(false);
                }
            }
            Msg::Edit(on) => {
                self.editing = on;
                self.put_back();
                let shaded = self.wish.shaded();
                // Out of sight, other windows have come and gone, and the desktop was laid anew: each back to its place first.
                let desk = HWND(DESK.load(SeqCst) as isize as _);
                for o in self.cards.values() { if !on { o.lay(desk, false); } o.show(!on, shaded); }
                // The desktop only sinks now, and Windows shows the windows of an owner that moves on top: seen on a real screen, over a program.
                if !on { for ms in [120., 500., 1500., 4000.] { self.root.after(ms, Msg::Down); } }
                if !on { let (app, root) = (self.app.clone(), self.root.clone()); crate::background::aside(move || read_list(&app, &root)); }
            }
            Msg::Got(Got(w, a)) => self.got(w, a),
            Msg::Pic(w, i, last) => {
                self.fetching.remove(&w);
                self.stale.remove(&w);
                if last || (i.is_none() && self.late.get(&w).is_some_and(|l| l.0 >= PAUSES.len())) { self.late.remove(&w); }
                else { let n = self.late.get(&w).map_or(0, |l| l.0); self.late.insert(w.clone(), (n + 1, Now::here().ms + PAUSES.get(n).copied().unwrap_or(5 * MIN))); }
                // One that could not be read does not take the place of one that is there.
                if i.is_some() || !self.d.pics.contains_key(&w) { self.d.pics.insert(w.clone(), i.map(Pic::new)); }
                for o in self.cards.values_mut() { if o.face.wants(&ctx(&o.item, &self.d, Now::here(), None, None, self.screen.1)).contains(&w) { o.key = None; } }
            }
            Msg::Done { id, act, ok } => {
                let (now, k) = (Now::here(), self.screen.1);
                if let Some(o) = self.cards.get_mut(&id) { o.face.done(&act, ok, &ctx(&o.item, &self.d, now, None, None, k)); }
                if !ok { if let Act::Launch(..) = act { self.asks.last.retain(|w, _| !matches!(w, What::Files(_))); } }
            }
            Msg::Chose(id, Choose(c)) => self.chose(&id, c),
            #[cfg(test)]
            Msg::Try(f) => return f(self),
            Msg::Down => if !self.editing { let desk = HWND(DESK.load(SeqCst) as isize as _); for o in self.cards.values() { o.lay(desk, false); } },
            // A card has faded away, or Windows has taken one.
            Msg::Lost => { self.cards.retain(|_, o| unsafe { IsWindow(Some(HWND(o.sheet.hwnd() as _))) }.as_bool()); self.lay(false); }
        }
        self.refresh();
    }
    /// All of them have to be drawn anew.
    fn again(&mut self) { let on = self.wish.shaded(); for o in self.cards.values_mut() { o.key = None; o.under.redraw(); if o.shown && !self.editing { o.under.show(on || o.lifted); } } }

    fn got(&mut self, w: What, a: Answer) {
        self.asks.busy.remove(&w);
        let now = Now::here();
        match (w, a) {
            (_, Answer::Devices(l)) => self.d.devices = l,
            (_, Answer::Disks(l)) => self.d.disks = l,
            (_, Answer::Screen(s)) => self.d.screen = Some(s),
            (_, Answer::Rates(m)) => self.d.rates = m,
            (What::Files(p), Answer::Files(l)) => { if l.is_ok() || !self.d.files.get(&p).is_some_and(Result::is_ok) { self.d.files.insert(p, l); } }
            // A drive that is away for a moment takes nothing off the desktop; one that stays away is told.
            (What::Photos(p), Answer::Photos(l)) => { let n = if l.is_some() { 0 } else { self.away.get(&p).map_or(1, |n| n + 1) }; if n == 0 || n >= AWAY || !self.d.photos.contains_key(&p) { self.d.photos.insert(p.clone(), l); } self.away.insert(p, n); }
            (What::Calendar(s), Answer::Calendar(l)) => self.d.calendars.entry(s).or_default().took(now.ms, now.t.day(), l),
            _ => {}
        }
    }

    // ---------- where they stand ----------
    /// Everything to its place on this screen. `soft`: what changes glides and fades.
    fn lay(&mut self, soft: bool) {
        let on = self.d.settings.widgets && self.d.settings.desktop && self.known && self.room.is_some();
        LINE.store(self.items.iter().any(|i| i.kind == "system" && i.size == "m"), SeqCst);
        let (b, others) = (self.board(), self.others.clone());
        let at = if on { b.settle(&self.items, &others) } else { HashMap::new() };
        let soft = soft && !self.d.calm && self.seen;
        let t = vt_draw::now();
        self.cards.retain(|id, o| {
            if at.contains_key(id) && o.sheet.hwnd() != 0 { return true; }
            if soft && o.goes.is_none() { o.goes = Some(t); o.sheet.redraw(); }
            if !soft { o.close(); }
            soft
        });
        let desk = if on && !at.is_empty() { desk_window(&self.app) } else { None };
        match desk {
            Some(d) => { DESK.store(d.0 as i64, SeqCst); self.tries = 0; }
            // Without the desktop they would stand alone among the windows: they come again with it.
            None => { for o in self.cards.values() { o.close(); } self.cards.clear(); }
        }
        for i in self.items.clone() {
            let (Some(p), Some(desk)) = (at.get(&i.id), desk) else { continue };
            let r = b.rect(&i.size, *p);
            if !self.cards.contains_key(&i.id) && !self.make(&i, r, soft) { continue; }
            let (screen, shaded, editing) = (self.screen, self.wish.shaded(), self.editing);
            let Some(o) = self.cards.get_mut(&i.id) else { continue };
            if o.item != i { if o.item.kind != i.kind { o.face = face(&i.kind).unwrap_or_else(|| Box::new(Newer)); } o.item = i.clone(); o.key = None; }
            if o.lifted { continue; }
            if o.r != r { if soft && o.shown { o.glide = Some((o.r, t)); o.sheet.redraw(); } o.r = r; }
            if o.glide.is_none() { o.place(screen, r); }
            o.lay(desk, false);
            if !o.shown && !editing { o.shown = true; if soft { o.comes = Some(t); o.alpha(0.); } o.show(true, shaded); }
        }
    }
    fn make(&mut self, i: &Item, r: R, _soft: bool) -> bool {
        let (id, root) = (i.id.clone(), self.root.clone());
        let look = Look2 { title: "Mac_into_pc widget", topmost: false, through: false, focusable: false, class: "MacIntoPcCard" };
        let under = Under { id: id.clone() };
        let both = self.root.beside(Look2 { title: "Mac_into_pc widget, its shadow", through: true, class: "MacIntoPcCardUnder", ..look }, move |_| under).and_then(|u| Ok((self.root.beside(look, move |_| Pane { id, root }).inspect_err(|_| u.close())?, u)));
        match both {
            Ok((sheet, under)) => {
                under.lean(true);
                if i.kind == "notes" { sheet.cursor(Cursor::Text); }
                let face = face(&i.kind).unwrap_or_else(|| Box::new(Newer));
                self.cards.insert(i.id.clone(), One { item: i.clone(), face, sheet, under, key: None, r, mouse: None, press: None, lifted: false, hot: None, clicked: None, glide: None, comes: None, goes: None, shown: false, rush: Cell::new(None) });
                true
            }
            Err(e) => { log(&format!("a widget has no window: {e}")); false }
        }
    }

    // ---------- the clock of all ----------
    /// Looks at everything once: asks for what is due, draws what is another one, and sets the clock for the next thing that will be.
    fn refresh(&mut self) {
        if !self.seen || self.editing { self.rolling(false); return self.ring(None, 0); }
        // Is it still the desktop on which they were laid? Nobody says so when it was made anew.
        if !self.cards.is_empty() && desk_window(&self.app).map_or(0, |h| h.0 as i64) != DESK.load(SeqCst) { self.lay(false); }
        let (now, k) = (Now::here(), self.screen.1);
        let mut next: Option<i64> = None;
        let mut soon = |t: i64| next = Some(next.map_or(t, |n: i64| n.min(t)));

        // What is asked for.
        let wanted: HashSet<What> = self.cards.values().flat_map(|o| What::of(&o.item)).collect();
        self.away.retain(|p, _| wanted.contains(&What::Photos(p.clone())));
        let (calendars, photos, away) = (&self.d.calendars, &self.d.photos, &self.away);
        let day = now.t.day();
        let (due, look) = self.asks.due(&wanted, now.ms, |w, last| match w {
            What::Calendar(s) => calendars.get(s).map_or(now.ms, |c| if c.due(now.ms, day) { now.ms } else { c.next() }),
            // Mixed anew every day; an empty folder may have got some meanwhile.
            What::Photos(f) => { let some = away.get(f).is_none_or(|n| *n == 0) && photos.get(f).is_some_and(|l| l.as_ref().is_some_and(|l| !l.is_empty())); if some { when::midnight(&when::local(last), 1) } else { last + 5 * MIN } }
            w => last + w.every(),
        });
        if let Some(t) = look { soon(t); }
        for w in due {
            if let What::Calendar(s) = &w { self.d.calendars.entry(s.clone()).or_default().asking = true; }
            let (app, root) = (self.app.clone(), self.root.clone());
            // Not on the five workers for pictures: a folder or a server that is far away may take its time.
            let (own, what) = (root.clone(), w.clone());
            let asks = crate::background::aside(move || { let a = crate::background::guard(|| ask(&app, &w)).unwrap_or(Answer::No); root.send(Msg::Got(Got(w, a))); });
            if !asks { own.send(Msg::Got(Got(what, Answer::No))); }
        }
        self.d.calendars.retain(|s, _| wanted.contains(&What::Calendar(s.clone())));

        // What is another one.
        let mut needed: HashSet<Want> = HashSet::new();
        for o in self.cards.values_mut() {
            o.face.hear(&ctx(&o.item, &self.d, now, o.mouse, None, k));
            needed.extend(o.face.wants(&ctx(&o.item, &self.d, now, None, None, k)));
        }
        self.d.pics.retain(|w, _| needed.contains(w));
        self.late.retain(|w, _| needed.contains(w));
        for w in &needed {
            let again = self.late.get(w).is_some_and(|l| l.1 <= now.ms) || self.stale.contains(w);
            if self.fetching.contains(w) || (self.d.pics.contains_key(w) && !again) { continue; }
            if matches!(w, Want::Glow(_)) { continue; }
            if let Some(l) = self.late.get_mut(w) { l.1 = i64::MAX; }
            self.fetching.insert(w.clone());
            let root = self.root.clone();
            fetch(&self.app, w.clone(), k, move |w, i, last| root.send(Msg::Pic(w, i, last)));
        }
        for l in self.late.values().filter(|l| l.1 < i64::MAX) { soon(l.1); }
        let mut rolls = false;
        for id in self.cards.keys().cloned().collect::<Vec<_>>() {
            let look = self.look(&id);
            let Some(o) = self.cards.get_mut(&id) else { continue };
            // The shadow under words: only on coloured ground, and made here, because nothing can be drawn while a card is.
            for w in o.face.wants(&ctx(&o.item, &self.d, now, None, None, k)).into_iter().filter(|w| matches!(w, Want::Glow(_)) && self.wish.shaded()) {
                if !self.d.pics.contains_key(&w) { let i = Weather::glow(&ctx(&o.item, &self.d, now, None, None, k), &look); self.d.pics.insert(w, i.map(Pic::new)); }
            }
            let x = ctx(&o.item, &self.d, now, o.mouse, None, k);
            let key = o.face.key(&x);
            if o.key.replace(key) != Some(key) { o.sheet.redraw(); }
            let n = o.face.next(&x);
            // What changes every second keeps its pixels, the others give them back.
            let moves = o.face.moves(&x).is_some();
            rolls |= moves;
            o.sheet.lean(!moves && n.is_none_or(|n| n - now.ms > 1500));
            match n { Some(n) if n - now.ms < 5 => { o.sheet.redraw(); soon(now.ms + 400); } Some(n) => soon(n), None => {} }
        }
        // The desktop is not there yet, or it is made anew.
        let waits = self.known && self.d.settings.widgets && self.d.settings.desktop && !self.items.is_empty() && self.cards.is_empty();
        if waits { self.tries += 1; if self.tries > 1 { self.lay(false); } soon(now.ms + 1000 * i64::from(self.tries.min(15))); }
        self.rolling(rolls);
        self.ring(next, now.ms);
    }
    fn rolling(&mut self, on: bool) {
        if std::mem::replace(&mut self.rolls, on) == on { return; }
        let root = Some(HWND(self.root.hwnd() as _));
        unsafe { if on { SetTimer(root, ROLL.0, ROLL.1, None); } else { let _ = KillTimer(root, ROLL.0); } }
    }
    /// One step of what moves all the time.
    fn roll(&mut self) {
        let (now, k) = (Now::here(), self.screen.1);
        for o in self.cards.values().filter(|o| self.rolls && o.shown) {
            let Some(r) = o.face.moves(&ctx(&o.item, &self.d, now, o.mouse, None, k)) else { continue };
            if o.lifted { o.sheet.redraw(); } else { o.sheet.redraw_part(r.moved((BARE.l * k).round() / k, (BARE.t * k).round() / k)); }
        }
    }
    fn ring(&mut self, at: Option<i64>, ms: i64) {
        self.rings = at;
        let root = Some(HWND(self.root.hwnd() as _));
        // A little late rather than early: then the second is really a new one.
        unsafe { match at { Some(t) => { SetTimer(root, TICK, (t - ms + 5).clamp(10, 0x7fff_0000) as u32, None); } None => { let _ = KillTimer(root, TICK); } } }
    }

    // ---------- drawing ----------
    fn look(&self, id: &str) -> Look {
        let ((w, h), r) = (self.css(), self.cards.get(id).map_or(R::default(), |o| o.r));
        let paper = self.paper.clone().filter(|_| self.wish.mono).map(|image| Paper { image, whole: R::new(-r.x, -r.y, w, h) });
        Look::new(self.wish, if self.wish.mono { shade::veil(self.shade.as_ref(), r) } else { 0. }, paper)
    }
    fn paint(&mut self, id: &str, c: &mut Canvas, t: f64) -> bool {
        let (l, now, k) = (self.look(id), Now::here(), self.screen.1);
        let Some(o) = self.cards.get_mut(id) else { return false };
        let mut more = false;
        if let Some(from) = o.comes { let p = ((t - from) / COMES).clamp(0., 1.); o.alpha(ease(p) as f32); if p < 1. { more = true; } else { o.comes = None; } }
        if let Some(from) = o.goes { let p = ((t - from) / GOES).clamp(0., 1.); o.alpha(1. - p as f32); if p < 1. { more = true; } else { o.close(); self.root.send(Msg::Lost); return false; } }
        if let Some((from, since)) = o.glide {
            let p = ((t - since) / GLIDE).clamp(0., 1.);
            let e = ease(p) as f32;
            let r = R { x: from.x + (o.r.x - from.x) * e, y: from.y + (o.r.y - from.y) * e, ..o.r };
            if p < 1. { more = true; } else { o.glide = None; }
            o.place(self.screen, r);
        }
        let Some(o) = self.cards.get(id) else { return false };
        let rim = if o.lifted { HELD } else { BARE };
        c.translate((rim.l * k).round() / k, (rim.t * k).round() / k);
        if o.lifted { c.zoom(1.03, o.r.w / 2., o.r.h / 2.); }
        let x = ctx(&o.item, &self.d, now, o.mouse, o.press.filter(|_| !o.lifted).map(|p| p.at), k);
        draw(o.face.as_ref(), c, &x, &l);
        let fast = o.face.next(&x).is_some_and(|n| n - now.ms < 5);
        more || rushes(&o.rush, fast, now.ms)
    }

    // ---------- the mouse ----------
    fn input(&mut self, id: &str, i: Input) {
        let (now, k) = (Now::here(), self.screen.1);
        let Some(o) = self.cards.get_mut(id) else { return };
        if o.goes.is_some() { return; }
        let rim = if o.lifted { HELD } else { BARE };
        let at = |x: f32, y: f32| (x - (rim.l * k).round() / k, y - (rim.t * k).round() / k);
        let inside = |p: (f32, f32), r: &R| R::new(0., 0., r.w, r.h).has(p.0, p.1);
        match i {
            Input::Move { x, y } => {
                let p = at(x, y);
                if o.lifted { return self.haul(id); }
                if let Some(press) = o.press.filter(|p| p.may) {
                    let c = cursor(self.screen);
                    if (c.0 - press.screen.0).hypot(c.1 - press.screen.1) > FAR { return self.take(id); }
                }
                let was = (o.mouse.is_some(), o.hot);
                o.mouse = inside(p, &o.r).then_some(p);
                let spots = o.face.spots(&ctx(&o.item, &self.d, now, o.mouse, None, k));
                o.hot = o.mouse.and_then(|(x, y)| spots.iter().rposition(|s| s.r.has(x, y)));
                if was != (o.mouse.is_some(), o.hot) { o.sheet.redraw(); }
            }
            Input::Leave => { if !o.lifted && o.mouse.take().is_some() { o.hot = None; o.sheet.redraw(); } }
            Input::Down { x, y, button: 0, .. } => {
                let p = at(x, y);
                if !inside(p, &o.r) { return; }
                let spots = o.face.spots(&ctx(&o.item, &self.d, now, None, None, k));
                let hit = spots.iter().rev().find(|s| s.r.has(p.0, p.1));
                // A small button belongs to itself; one that is nearly the whole card moves it all the same.
                let may = hit.is_none_or(|s| s.act == Act::Tasks || (s.r.w * s.r.h >= 0.6 * o.r.w * o.r.h && !matches!(s.act, Act::Edit(Why::Write(_)))));
                (o.mouse, o.press) = (Some(p), Some(Press { at: p, screen: cursor(self.screen), from: o.r, may }));
                o.sheet.redraw();
            }
            Input::Up { x, y, button: 0 } => {
                if o.lifted { return self.let_go(id); }
                let Some(press) = o.press.take() else { return };
                let p = at(x, y);
                o.sheet.redraw();
                let spots = o.face.spots(&ctx(&o.item, &self.d, now, None, None, k));
                let of = |p: (f32, f32)| spots.iter().rposition(|s| s.r.has(p.0, p.1));
                if let Some(n) = of(p).filter(|n| of(press.at) == Some(*n)) { let act = spots[n].act.clone(); self.click(id, act); }
            }
            Input::Up { x, y, button: 2 } => { let p = at(x, y); if inside(p, &o.r) { self.menu(id); } }
            Input::Wheel { by, .. } => { if o.face.wheel(by, &ctx(&o.item, &self.d, now, o.mouse, None, k)) { o.sheet.redraw(); } }
            Input::Lost => { if o.lifted { self.put_back(); } else if o.press.take().is_some() { o.sheet.redraw(); } }
            _ => {}
        }
    }
    /// For a screen reader: the kind and the size, and what the face says.
    fn names(&self, id: &str) -> Vec<Name> {
        let Some(o) = self.cards.get(id).filter(|o| o.goes.is_none()) else { return vec![] };
        let name = KINDS.iter().find(|k| k.kind == o.item.kind).map_or("Widget", |k| k.name);
        let mut out = vec![Name::window(Role::Group, format!("{name}, {}", match o.item.size.as_str() { "m" => "Medium", "l" => "Large", _ => "Small" }))];
        out.extend(o.face.names(&ctx(&o.item, &self.d, Now::here(), None, None, self.screen.1)));
        out
    }
    /// True: it was one that a click on its place would not have found.
    fn press(&mut self, id: &str, number: u64) -> bool {
        let act = self.cards.get(id).filter(|o| o.goes.is_none()).and_then(|o| o.face.press(number, &ctx(&o.item, &self.d, Now::here(), None, None, self.screen.1)));
        act.map(|a| self.click(id, a)).is_some()
    }
    fn click(&mut self, id: &str, act: Act) {
        if self.editing { return; } // the page is over ours and has the widgets
        let (now, k) = (Now::here(), self.screen.1);
        let Some(o) = self.cards.get_mut(id) else { return };
        let starts = matches!(act, Act::Launch(..) | Act::Do(..) | Act::Switch(..) | Act::Tasks);
        if starts && o.clicked.as_ref().is_some_and(|c| c.0 == act && now.ms - c.1 < DOUBLE) { return; }
        o.clicked = Some((act.clone(), now.ms));
        let reminder = if let Act::Tick(r) = &act { self.d.reminders.iter().find(|x| x.id == *r).map(|r| Reminder { done: if r.done > 0 { 0 } else { now.ms / 1000 }, ..r.clone() }) } else { None };
        o.face.took(&act, &ctx(&o.item, &self.d, now, None, None, k));
        let (app, root, id, item, wide) = (self.app.clone(), self.root.clone(), id.to_owned(), o.item.clone(), self.css().0);
        self.refresh();
        if matches!(act, Act::Month(_) | Act::Hint) { return; }
        crate::background::aside(move || {
            let done = crate::background::guard(|| perform(&app, &act, reminder, item, f64::from(wide))).unwrap_or_else(|| Err(String::new()));
            if let Err(e) = &done { say(&app, sentence(e, &act)); }
            root.send(Msg::Done { id, act, ok: done.is_ok() });
        });
    }

    // ---------- moving one ----------
    fn take(&mut self, id: &str) {
        let Some(o) = self.cards.get_mut(id) else { return };
        (o.lifted, o.glide, o.mouse, o.hot) = (true, None, None, None);
        o.lay(HWND(DESK.load(SeqCst) as isize as _), true);
        o.show(true, true);
        o.sheet.redraw();
        self.haul(id);
    }
    fn haul(&mut self, id: &str) {
        if unsafe { GetAsyncKeyState(i32::from(VK_ESCAPE.0)) } < 0 { return self.put_back(); }
        let (c, b, others) = (cursor(self.screen), self.board(), self.others.clone());
        let Some(o) = self.cards.get_mut(id) else { return };
        let Some(p) = o.press else { return };
        o.r = R { x: p.from.x + c.0 - p.screen.0, y: p.from.y + c.1 - p.screen.1, ..p.from };
        let (r, size) = (o.r, o.item.size.clone());
        // On clear glass the wallpaper under it is another one now.
        if self.wish.mono { o.sheet.redraw(); }
        o.place(self.screen, r);
        let land = b.land(&self.items, id, &size, r.x, r.y, &others);
        self.outline(land.map(|p| b.rect(&size, p)));
        self.to = land;
    }
    fn outline(&mut self, r: Option<R>) {
        let Some(r) = r else { if let Some((s, ..)) = self.spot.take() { s.close(); } return };
        if self.spot.as_ref().is_some_and(|s| (s.1, s.2) != (r.w, r.h)) { if let Some((s, ..)) = self.spot.take() { s.close(); } }
        if self.spot.is_none() {
            let look = Look2 { title: "Mac_into_pc widget lands here", topmost: false, through: true, focusable: false, class: "MacIntoPcCardSpot" };
            let Ok(s) = self.root.beside(look, |_| Spotlight) else { return };
            // Under all cards: they are laid above it again.
            let desk = HWND(DESK.load(SeqCst) as isize as _);
            stand::lay(s.hwnd(), desk, false);
            for lifted in [false, true] { for o in self.cards.values().filter(|o| o.lifted == lifted) { o.lay(desk, true); } }
            s.show(true);
            self.spot = Some((s, r.w, r.h));
        }
        let to = px(self.screen, r, Rim { l: 2., t: 2., r: 2., b: 2. });
        if let Some((s, ..)) = &self.spot { s.place(to.0, to.1, to.2, to.3); }
    }
    fn let_go(&mut self, id: &str) {
        let (to, b) = (self.to.take(), self.board());
        self.outline(None);
        let Some(o) = self.cards.get_mut(id) else { return };
        (o.lifted, o.press) = (false, None);
        let mut item = o.item.clone();
        let was = b.settle(&self.items, &self.others).get(id).copied();
        if let Some(p) = to.filter(|p| Some(*p) != was) { (item.x, item.y) = p; self.keep(item); }
        self.settle(id);
    }
    /// From where it is held it glides to where it belongs.
    fn settle(&mut self, id: &str) {
        let at = self.board().settle(&self.items, &self.others);
        let (b, t, calm) = (self.board(), vt_draw::now(), self.d.calm);
        let Some(o) = self.cards.get_mut(id) else { return };
        if let Some(p) = at.get(id) { let r = b.rect(&o.item.size, *p); if !calm { o.glide = Some((o.r, t)); } o.r = r; }
        if calm { o.place(self.screen, o.r); }
        o.show(true, self.wish.shaded());
        o.sheet.redraw();
    }
    fn put_back(&mut self) {
        self.to = None;
        self.outline(None);
        for id in self.cards.iter().filter(|(_, o)| o.lifted).map(|(id, _)| id.clone()).collect::<Vec<_>>() {
            if let Some(o) = self.cards.get_mut(&id) { (o.lifted, o.press) = (false, None); }
            self.settle(&id);
        }
    }
    /// Shown at once, then told to the app. When it says no all goes back.
    fn keep(&mut self, item: Item) {
        if let Some(i) = self.items.iter_mut().find(|i| i.id == item.id) { *i = item.clone(); }
        if let Some(o) = self.cards.get_mut(&item.id) { o.item = item.clone(); o.key = None; }
        self.wish_for("put", Some(item), None);
    }
    fn wish_for(&self, what: &'static str, item: Option<Item>, id: Option<String>) {
        let (app, root) = (self.app.clone(), self.root.clone());
        crate::background::aside(move || if let Err(e) = block_on(widgets::widgets_do(app.clone(), what.into(), item, id, None, None)) { say(&app, e); read_list(&app, &root); });
    }

    // ---------- its menu ----------
    fn menu(&mut self, id: &str) {
        let Some(o) = self.cards.get(id) else { return };
        let (all, id, app, root) = (entries(&o.item), id.to_owned(), self.app.clone(), self.root.clone());
        let mut p = POINT::default();
        let _ = unsafe { GetCursorPos(&mut p) };
        crate::background::aside(move || {
            let style = glass::menu_style(&app, Rect { x: p.x, y: p.y, w: 260, h: 240 });
            // No letter marks a line: letters typed in another program and then Space would remove a widget.
            let unseen = |t: &str| format!("\u{2060}{t}");
            let items = all.iter().enumerate().map(|(n, (text, on, c))| match (c, on) { (None, _) => menu::Item::line(), (Some(_), Some(on)) => menu::Item::new(unseen(text), n as u32).checked(*on), _ => menu::Item::new(unseen(text), n as u32) }).collect();
            menu::open((p.x, p.y), menu::Anchor::Point, items, style, move |n| if let Some(c) = n.and_then(|n| all.get(n as usize)).and_then(|e| e.2.clone()) { root.send(Msg::Chose(id, Choose(c))); });
        });
    }
    fn chose(&mut self, id: &str, c: Choice) {
        let Some(o) = self.cards.get(id) else { return };
        match c {
            Choice::Options => desk::edit(&self.app, Why::Options(id.into())),
            Choice::Widgets => desk::edit(&self.app, Why::Widgets),
            Choice::Remove => { self.items.retain(|i| i.id != id); self.wish_for("remove", None, Some(id.into())); self.lay(true); }
            Choice::Size(s) => {
                if o.item.size == s { return; }
                match self.board().land(&self.items, id, s, o.r.x, o.r.y, &self.others) {
                    Some((x, y)) => { let item = Item { size: s.into(), x, y, ..o.item.clone() }; self.keep(item); self.lay(true); }
                    None => say(&self.app, "There is no room for this size.".into()),
                }
            }
        }
    }
}
fn rushes(since: &Cell<Option<i64>>, fast: bool, ms: i64) -> bool {
    since.set(if fast { since.get().filter(|s| *s <= ms).or(Some(ms)) } else { None });
    since.get().is_some_and(|s| ms - s < RUSH)
}
/// Where the window of a card lies: physical px, with the room for its shadow.
fn px((m, k): (Rect, f32), r: R, rim: Rim) -> (i32, i32, i32, i32) {
    let n = |v: f32| v.round() as i32;
    let (l, t) = (n(rim.l * k), n(rim.t * k));
    (m.x + n(r.x * k) - l, m.y + n(r.y * k) - t, l + n(r.w * k) + n(rim.r * k), t + n(r.h * k) + n(rim.b * k))
}
/// The window of the desktop, whether it is drawn here or the old page.
fn desk_window(app: &AppHandle) -> Option<HWND> { native::window("desktop").or_else(|| windows_ui::part(app, "desktop")) }
fn ctx<'a>(item: &'a Item, d: &'a Data, now: Now, mouse: Option<(f32, f32)>, press: Option<(f32, f32)>, scale: f32) -> Ctx<'a> { Ctx { item, d, now, mouse, press, scale } }
/// The mouse in css px of the screen.
fn cursor((m, k): (Rect, f32)) -> (f32, f32) {
    let mut p = POINT::default();
    let _ = unsafe { GetCursorPos(&mut p) };
    #[cfg(test)]
    { p = lock(&super::stage::MOUSE).unwrap_or(p); }
    ((p.x - m.x) as f32 / k, (p.y - m.y) as f32 / k)
}
/// `cubic-bezier(.2, .8, .2, 1)`
fn ease(p: f64) -> f64 {
    let at = |a: f64, b: f64, t: f64| 3. * a * t * (1. - t).powi(2) + 3. * b * t * t * (1. - t) + t.powi(3);
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..20 { let m = (lo + hi) / 2.; if at(0.2, 0.2, m) < p { lo = m; } else { hi = m; } }
    at(0.8, 1., (lo + hi) / 2.)
}
fn say(app: &AppHandle, text: String) { crate::menus::bar_says(app, &text); }
/// What is told when a click did nothing: the words of the app when they are a sentence, else those of the card.
pub(super) fn sentence(e: &str, a: &Act) -> String {
    if !e.trim().is_empty() && e.chars().count() < 91 { return e.into(); }
    match a {
        Act::Panel(_, s) | Act::Do(_, s) | Act::Switch(_, _, s) => (*s).into(), Act::Look(_, s) | Act::Launch(_, s) => s.clone(), Act::Media(_) => "The player did not answer.".into(),
        Act::Tick(_) => "The reminder could not be changed.".into(), Act::Folder => "That window did not open. Try again.".into(), Act::Tasks => native::menubar::NO_TASKS.into(), _ => "That did not work. Try again.".into(),
    }
}
/// The card as it is kept right now.
pub(super) async fn newest(app: AppHandle, id: String) -> Result<Item, String> { widgets::widgets_get(app).await?.items.into_iter().find(|i| i.id == id).ok_or_else(|| "This widget is not there any more.".into()) }
/// What a click does, on a thread of its own: the functions behind the commands that the page called.
pub(super) fn perform(app: &AppHandle, act: &Act, reminder: Option<Reminder>, item: Item, wide: f64) -> Result<(), String> {
    let own = app.clone();
    match act {
        Act::Panel(view, _) => windows_ui::open_panel(app, view, wide),
        Act::Edit(why) => { desk::edit(app, why.clone()); Ok(()) }
        Act::Media(v) => commands::set_from(app, "cards", "media", &json!(v)),
        Act::Switch(name, on, _) => commands::set_from(app, "cards", name, &json!(on)),
        Act::Tick(_) => { let r = reminder.ok_or("This reminder is not there any more.")?; block_on(widgets::widgets_do(own, "remind".into(), None, None, None, Some(r))).map(drop) }
        Act::Look(path, _) => windows_ui::open_quicklook(app, Path::new(path)),
        Act::Launch(target, _) => commands::open_target(app, target, None),
        Act::Tasks => native::menubar::task_manager(app),
        Act::Do(what, _) => match *what {
            "launchpad" => windows_ui::open_launchpad(app), "search" => windows_ui::open_search(app), "mission" => mission::open(app), "settings" => commands::open_settings(app, None),
            "desktop" => { vt_win::show_desktop(); Ok(()) }
            "shot" => block_on(shots::shot_begin(own, "bar".into(), false)), "saver" => block_on(saver::saver_begin(own)),
            _ => commands::set_from(app, "cards", "media", &json!("playpause")),
        },
        Act::Folder => {
            let Some(path) = block_on(wallpaper::pick_file(own.clone(), "folder".into()))? else { return Ok(()) };
            // The window may have been open for long: the card can stand elsewhere by now, and have other words.
            let mut item = block_on(newest(own.clone(), item.id))?;
            if !item.opt.is_object() { item.opt = json!({}); }
            item.opt["folder"] = json!(path);
            block_on(widgets::widgets_do(own, "put".into(), Some(item), None, None, None)).map(drop)
        }
        Act::Keep(new) => {
            let mut item = block_on(newest(own.clone(), item.id))?;
            if !item.opt.is_object() { item.opt = json!({}); }
            for (k, v) in new.as_object().into_iter().flatten() { item.opt[k] = v.clone(); }
            block_on(widgets::widgets_do(own, "put".into(), Some(item), None, None, None)).map(drop)
        }
        Act::Month(_) | Act::Hint => Ok(()),
    }
}

#[cfg(test)]
impl Engine {
    pub fn shown(&self) -> (f32, f32) { self.room.unwrap_or_default() }
    pub fn rings(&self) -> Option<i64> { self.rings }
    pub fn try_click(&mut self, id: &str, a: Act) { self.click(id, a); }
    pub fn key_of(&self, id: &str) -> Option<u64> { self.cards.get(id).and_then(|o| o.key) }
}
#[cfg(test)]
mod tests {
    use super::*;
    use super::super::board::tests::{item, owner};
    fn at<'a>(i: &'a Item, d: &'a Data) -> Ctx<'a> { ctx(i, d, Now::at(1_797_900_000_000), None, None, 1.5) }
    fn acts(i: &Item, d: &Data) -> Vec<Act> { let mut f = face(&i.kind).unwrap(); f.hear(&at(i, d)); f.spots(&at(i, d)).into_iter().map(|s| s.act).collect() }

    #[test]
    fn a_card_that_never_comes_to_rest_does_not_draw_for_ever() {
        let c = Cell::new(None);
        assert!(!rushes(&c, false, 0) && rushes(&c, true, 1000) && rushes(&c, true, 1000 + RUSH - 1));
        assert!(!rushes(&c, true, 1000 + RUSH) && !rushes(&c, true, 90_000), "only now and then from here on");
        assert!(!rushes(&c, false, 90_001) && rushes(&c, true, 90_002), "the next movement is a new one");
        assert!(rushes(&c, true, 50), "the clock of the PC was set back");
    }
    #[test]
    fn what_a_click_on_each_kind_does() {
        let mut d = Data::default();
        let one = |k: &str, s: &str, d: &Data| acts(&item("w", k, s, 0, 0), d);
        for k in ["batteries", "clock", "world", "screen", "rates"] { for s in ["s", "m", "l"] { assert_eq!(one(k, s, &d), [], "{k}: nothing"); } }
        for s in ["s", "m"] { assert_eq!(one("system", s, &d), [Act::Tasks, Act::Tasks], "processor and memory"); }
        assert_eq!(one("calendar", "s", &d), [Act::Panel("today", "The calendar could not open.")]);
        assert_eq!(one("calendar", "l", &d), [Act::Panel("today", "The calendar could not open."), Act::Month(-1), Act::Month(1)]);
        assert_eq!(one("weather", "m", &d), [Act::Panel("weather", "The weather could not open.")]);
        assert_eq!(one("events", "m", &d), [Act::Edit(Why::Options("w".into()))], "no address yet: its options");
        let mut e = item("w", "events", "m", 0, 0);
        e.opt = json!({ "source": "https://a.example.com/x" });
        assert_eq!(acts(&e, &d), [Act::Panel("today", "The calendar could not open.")]);
        assert_eq!((one("music", "m", &d), one("notes", "s", &d), one("reminders", "s", &d)), (vec![], vec![Act::Edit(Why::Write("w".into()))], vec![Act::Edit(Why::Write("w".into()))]));
        d.status = Some(Status { dark: true, media: Some(Media { title: "A".into(), playing: true, ..Default::default() }), ..Default::default() });
        d.reminders = vec![Reminder { id: "r1".into(), text: "Call".into(), done: 0 }];
        assert_eq!((one("music", "s", &d), one("music", "m", &d)), (vec![Act::Media("playpause")], vec![Act::Media("prev"), Act::Media("playpause"), Act::Media("next")]));
        assert_eq!(one("reminders", "m", &d), [Act::Tick("r1".into()), Act::Edit(Why::Write("w".into()))]);
        d.files.insert(files::RECENTS.into(), Ok(("Recents".into(), vec![File { path: "C:\\a\\b.pdf".into(), name: "b.pdf".into(), ..Default::default() }])));
        assert_eq!(one("files", "m", &d), [Act::Launch("C:\\a\\b.pdf".into(), "\u{201c}b.pdf\u{201d} could not be opened.".into())]);
        d.photos.insert(String::new(), Some(vec![]));
        assert_eq!(one("photos", "s", &d), [Act::Folder]);
        assert_eq!(one("shortcuts", "s", &d), [Act::Do("launchpad", "Launchpad could not open.")]);
        let mut s = item("w", "shortcuts", "m", 0, 0);
        s.opt = json!({ "items": [{ "name": "Dark Mode", "kind": "action", "target": "dark" }, { "name": "Revit", "kind": "app", "target": "C:\\Revit.exe" }] });
        for k in ["moon", "flip", "year", "words"] { for s in ["s", "m", "l"] { assert_eq!(one(k, s, &d), [], "{k}: nothing"); } }
        assert_eq!((one("record", "s", &d), one("record", "m", &d), one("record", "m", &Data::default())), (vec![Act::Media("playpause")], vec![Act::Media("playpause")], vec![]));
        assert_eq!((one("date", "m", &d), one("daylight", "m", &d)), (vec![Act::Panel("today", "The calendar could not open.")], vec![Act::Panel("weather", "The weather could not open.")]));
        assert_eq!(one("instant", "l", &d), [Act::Folder]);
        let today = Now::at(1_797_900_000_000).t.day();
        assert_eq!(one("water", "s", &d), [Act::Keep(json!({ "day": today, "count": 1 }))]);
        let mut g = item("w", "water", "s", 0, 0);
        g.opt = json!({ "day": today, "count": 3 });
        assert_eq!(acts(&g, &d), [Act::Keep(json!({ "day": today, "count": 4 })), Act::Keep(json!({ "day": today, "count": 2 }))]);
        assert_eq!(acts(&s, &d), [Act::Switch("dark", false, "Dark Mode could not be changed."), Act::Launch("C:\\Revit.exe".into(), "\u{201c}Revit\u{201d} could not be opened.".into()), Act::Edit(Why::Options("w".into())), Act::Edit(Why::Options("w".into()))]);
    }
    #[test]
    fn clear_glass_as_the_setting_says_or_while_another_window_is_in_front() {
        use WidgetStyle::{Auto, Color, Mono};
        assert_eq!([(Auto, true), (Auto, false), (Color, true), (Color, false), (Mono, true), (Mono, false)].map(|(s, f)| clear(s, f)), [false, true, false, false, true, true]);
    }
    #[test]
    fn the_menu_of_a_card() {
        let words = |k: &str, s: &str| entries(&item("w", k, s, 0, 0)).into_iter().map(|e| if e.1 == Some(true) { format!("* {}", e.0) } else { e.0 }).collect::<Vec<_>>();
        assert_eq!(words("clock", "s"), ["Edit \u{201c}Clock\u{201d}…", "* Small", "Remove Widget", "", "Edit Widgets…"]);
        assert_eq!(words("weather", "m"), ["Small", "* Medium", "Large", "Remove Widget", "", "Edit Widgets…"]);
        assert_eq!(words("record", "m"), ["Edit \u{201c}Record Player\u{201d}…", "Small", "* Medium", "Remove Widget", "", "Edit Widgets…"]);
        assert_eq!(words("daylight", "s"), ["* Small", "Medium", "Remove Widget", "", "Edit Widgets…"]);
        assert_eq!(words("from the future", "m"), ["Remove Widget", "", "Edit Widgets…"]);
        for k in &KINDS { assert!(face(k.kind).is_some() && !k.sizes.is_empty()); }
        for k in super::super::show::DRAWN { assert!(KINDS.iter().any(|o| o.kind == k), "{k}"); }
    }
    #[test]
    fn asked_as_rarely_as_the_page_asks() {
        let all: HashSet<What> = owner().iter().flat_map(What::of).collect();
        assert_eq!(all, HashSet::from([What::Devices, What::Screen]), "the cards of the owner need only these two");
        let mut a = Asks::default();
        let none = |w: &What, last: i64| last + w.every();
        let (first, _) = a.due(&all, 0, none);
        assert_eq!((first.len(), a.due(&all, 0, none).0.len()), (2, 0), "not again while the answer is on its way");
        a.busy.clear();
        assert_eq!(a.due(&all, 30_000, none), (vec![], Some(MIN)));
        assert_eq!(a.due(&all, MIN, none).0, [What::Screen]);
        a.busy.clear();
        let (now, next) = a.due(&all, 2 * MIN, none);
        assert_eq!((now.len(), next), (2, None));
        a.busy.clear();
        assert_eq!(a.due(&HashSet::new(), 3 * MIN, none), (vec![], None), "no card, no question and no clock");
        assert_eq!(a.due(&all, 3 * MIN, none).0.len(), 2, "a new card asks at once");
    }
    #[test]
    fn when_something_has_to_be_drawn_next() {
        let (d, ms) = (Data::default(), 1_797_900_000_000 + 12_345);
        let next = |k: &str, opt: Value| { let mut i = item("w", k, "s", 0, 0); i.opt = opt; let d = &d; face(k).unwrap().next(&ctx(&i, d, Now::at(ms), None, None, 1.5)) };
        assert_eq!(next("clock", json!({})), Some(1_797_900_013_000), "every second");
        assert_eq!(next("clock", json!({ "style": "digital" })), Some(1_797_900_060_000), "every minute");
        assert_eq!(next("calendar", json!({})), Some(when::midnight(&Now::at(ms).t, 1)), "asleep until midnight");
        assert_eq!((next("batteries", json!({})), next("weather", json!({})), next("music", json!({})), next("system", json!({})), next("notes", json!({}))), (None, None, None, None, None), "only when there is news");
    }
    #[test]
    fn small_things() {
        assert_eq!((ease(0.), ease(1.)), (ease(0.), 1.0f64.min(ease(1.))));
        assert!(ease(0.) < 0.001 && ease(1.) > 0.999 && ease(0.3) > 0.7);
        assert_eq!(from_base64("SGVsbG8h"), b"Hello!");
        assert_eq!((sentence("", &Act::Media("next")), sentence("No.", &Act::Media("next"))), ("The player did not answer.".into(), "No.".into()));
        assert_ne!(number_of_art(&"a".repeat(1000)), number_of_art(&("a".repeat(500) + &"b".repeat(500))));
    }
}
