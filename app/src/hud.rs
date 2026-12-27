//! The sheet for volume and brightness, and the volume keys, while the setting `hud` is on.
//!
//! Three parts. The keys (`send`): a key is only put in the line, and one worker takes all that waits as one change, so nothing
//! queues up and the last step always lands. The sheet (`Sheet`): when it shows, stays and goes, by a clock that is handed in.
//! The window (`live` and below): one thread that is there only as long as the sheet can be seen. native/hud.rs draws it, or with
//! MAC_INTO_PC_WEB=1 the page ui/hud.html.
//!
//! Brightness: vt_system only reads it every 2 s, which is too late for a sheet, so nothing here shows it. The page can.
use crate::{
    backdrop::{self, Glass},
    background::{front_on_primary, guard},
    native,
    settings::Skin,
    state::{self, lock, AppState},
    windows_ui::{self, px},
};
use serde::Serialize;
use std::{
    sync::{atomic::{AtomicBool, Ordering::SeqCst}, Condvar, Mutex},
    time::{Duration, Instant},
};
use tauri::{webview::NewWindowResponse, AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use vt_system::Volume as Level;
use vt_win::{hook::Volume, Rect};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowLongPtrW, SetWindowLongPtrW, GWL_EXSTYLE, MA_NOACTIVATE, STYLESTRUCT, SWP_NOACTIVATE, WINDOWPOS, WM_MOUSEACTIVATE, WM_STYLECHANGING,
    WM_WINDOWPOSCHANGING, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

const HUD: &str = "hud";
/// Css px. The sheet, the room for its shadow inside the window (same values as in ui/hud.css), and its place.
const SIZE: (f64, f64) = (290.0, 64.0);
/// Also the room beside and under the sheet of the banner (windows_ui.rs).
const SIDE: f64 = 30.0;
const UNDER: f64 = 44.0;
const ABOVE: f64 = 16.0;
const EDGE: f64 = 24.0;
const GAP: f64 = 10.0;
/// How far around the sheet its glass looks.
const LOOK: f64 = 48.0;

// ---------- the keys ----------
/// Of 100, as in Windows.
const STEP: u8 = 2;
/// More keys than this never wait: 50 steps go from one end to the other.
const MOST: usize = 100;
/// So long a key counts from what was asked for last, when Windows has not confirmed it.
const TRUST: Duration = Duration::from_secs(10);
/// vt_system waits 300 ms and then says Ok to a change that is still on its way, and gives the last known level for a reading.
const LATE: Duration = Duration::from_millis(280);
/// How vt_system begins when an older change hangs for more than 10 s. The new one waits for its turn all the same.
const STUCK: &str = "Windows is not responding";
/// Between two looks whether a late change has come: while the sheet is new, and after that.
const AGAIN: Duration = Duration::from_millis(50);
const SLOWER: Duration = Duration::from_millis(200);

enum Read { Level(Level), NoOutput, Silent }
enum Answer { Done, OnItsWay, Failed(String) }

/// What the keys need of the sound. The tests have stand-ins; none of them touches the real one.
trait Sound {
    fn read(&self) -> Read;
    /// None stays as it is. `on`: the output it is meant for.
    fn change(&self, on: &str, level: Option<u8>, muted: Option<bool>) -> Answer;
    /// Only what is so. None: there is no output.
    fn show(&self, now: Option<&Level>);
    fn now(&self) -> Instant;
    fn wait(&self, time: Duration);
}

struct Line { busy: bool, keys: Vec<Volume>, asked: Option<Asked> }
static LINE: Mutex<Line> = Mutex::new(Line::new());

/// `to` is on its way. `passed`: what was there or asked for before it, and may still be read meanwhile. All of one output.
struct Asked { to: Level, passed: Vec<Level>, since: Instant }

impl Line {
    const fn new() -> Line { Line { busy: false, keys: Vec::new(), asked: None } }
    /// What the next key counts from. Another output, a confirmation or somebody else's change end what was asked for.
    fn from(&mut self, read: &Level, now: Instant) -> Level {
        let Some(a) = self.asked.take().filter(|a| a.to.device == read.device && a.to != *read && now < a.since + TRUST) else { return read.clone() };
        let old = |same: fn(&Level, &Level) -> bool| same(&a.to, read) || a.passed.iter().any(|p| same(p, read));
        if !old(|x, y| x.level == y.level) { return read.clone(); }
        let to = Level { muted: if old(|x, y| x.muted == y.muted) { a.to.muted } else { read.muted }, ..a.to.clone() };
        self.asked = Some(a);
        to
    }
    fn ask(&mut self, read: Level, to: Level, now: Instant) {
        let (mut passed, before) = self.asked.take().map_or((Vec::new(), None), |a| (a.passed, Some(a.to)));
        for l in before.into_iter().chain([read]) { if !passed.contains(&l) { passed.push(l); } }
        self.asked = Some(Asked { to, passed, since: now });
    }
}

fn after(mut s: Level, keys: &[Volume]) -> Level {
    for key in keys {
        match key {
            Volume::Up => (s.level, s.muted) = (s.level.saturating_add(STEP).min(100), false),
            Volume::Down => s.level = s.level.saturating_sub(STEP),
            Volume::Mute => s.muted = !s.muted,
        }
    }
    s
}

/// Puts the key in the line and comes back at once. When nobody is at work a worker starts.
fn send<S: Sound + Send + 'static>(line: &'static Mutex<Line>, key: Volume, sound: S) {
    press(line, key, || std::thread::Builder::new().spawn(move || serve(line, &sound)).is_ok());
}

/// `begin`: start the worker. False when it did not start: the key stays in the line and the next one tries again.
fn press(line: &Mutex<Line>, key: Volume, begin: impl FnOnce() -> bool) {
    {
        let mut l = lock(line);
        if l.keys.len() >= MOST { l.keys.remove(0); }
        l.keys.push(key);
        if std::mem::replace(&mut l.busy, true) { return; } // whoever is at work takes this key as well
    }
    if !begin() { lock(line).busy = false; }
}

fn serve(line: &Mutex<Line>, sound: &impl Sound) {
    if guard(|| work(line, sound)).is_none() { lock(line).busy = false; }
}

fn work(line: &Mutex<Line>, sound: &impl Sound) {
    loop {
        let read = sound.read();
        let keys = std::mem::take(&mut lock(line).keys); // after the reading: what came during it belongs to this change
        match read {
            Read::Level(read) => turn(line, sound, read, &keys),
            Read::NoOutput => { lock(line).asked = None; sound.show(None); }
            Read::Silent => state::log("the volume did not change: Windows does not say what it is"),
        }
        let mut l = lock(line);
        if l.keys.is_empty() { l.busy = false; return; }
    }
}

fn turn(line: &Mutex<Line>, sound: &impl Sound, read: Level, keys: &[Volume]) {
    let from = lock(line).from(&read, sound.now());
    let to = after(from.clone(), keys);
    // The level is set at the ends too: what reads as 100 may be 99.6.
    let level = keys.iter().any(|k| *k != Volume::Mute).then_some(to.level);
    match sound.change(&read.device, level, (to.muted != from.muted).then_some(to.muted)) {
        Answer::Done if lock(line).asked.is_none() => sound.show(Some(&to)),
        Answer::Done | Answer::OnItsWay => {
            lock(line).ask(read, to, sound.now());
            follow(line, sound);
        }
        Answer::Failed(e) => {
            state::log(&format!("the volume did not change: {e}"));
            match sound.read() {
                Read::NoOutput => sound.show(None),
                Read::Level(l) => sound.show(Some(&l)),
                Read::Silent => sound.show(Some(&read)),
            }
        }
    }
}

/// Shows what is there while a change is on its way, and the new level when it has come. Ends with the next key, or when what was
/// asked for no longer counts: a sheet that is held for longer would show the old level.
fn follow(line: &Mutex<Line>, sound: &impl Sound) {
    let (begun, mut shown) = (sound.now(), None);
    loop {
        match sound.read() {
            Read::Level(l) => {
                let _ = lock(line).from(&l, sound.now()); // forgets what was asked for when this is it
                if shown.as_ref() != Some(&l) { sound.show(Some(&l)); }
                shown = Some(l);
            }
            Read::NoOutput => { lock(line).asked = None; sound.show(None); }
            Read::Silent => {}
        }
        let l = lock(line);
        if l.asked.is_none() || !l.keys.is_empty() || sound.now() >= begun + TRUST { return; }
        drop(l);
        sound.wait(if sound.now() < begun + STAYS { AGAIN } else { SLOWER });
    }
}

// ---------- the sheet: when it shows, stays and goes ----------
/// Same times as in ui/hud.css.
const COMES: Duration = Duration::from_millis(160);
const STAYS: Duration = Duration::from_millis(1400);
/// 260 ms, and a moment for the page to paint itself empty: a window keeps its last picture.
const GOES: Duration = Duration::from_millis(300);
/// So long a page may take that is only just starting.
const PATIENCE: Duration = Duration::from_secs(5);
/// How often we look at the pointer and at what else is on the screen, while the sheet is there.
const GLANCE: Duration = Duration::from_millis(100);
/// A pointer that has not moved for so long is only lying there.
const RESTS: Duration = Duration::from_secs(3);

/// `kind`: volume | brightness. `level` 0 to 100. `v` goes up with every change. `device` is empty when there is no sound output.
/// `glass`: what lies behind the sheet, the same for all changes until it has gone.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Hud { pub v: u64, pub kind: &'static str, pub level: u32, pub muted: bool, pub device: String, pub glass: Option<Glass> }

/// `back`: a change while it goes brings it back where it is. Else its place is taken, and it opens anew.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Stage { Gone, Wanted, Here { until: Instant }, Going { end: Instant, back: bool } }
/// What the thread of the sheet does next.
#[derive(Debug, PartialEq)]
enum Next { Open, Tell(Hud), Fade, Hide, Wait(Duration), End }
/// What is on the screen besides the sheet. `banner`: ours, without its shadow. `button`: one of the mouse is down.
#[derive(Clone, Copy, Default)]
struct Glance { full: bool, banner: Option<Rect>, at: (i32, i32), button: bool }

/// `told`: the `v` the page has heard. `page`: it has asked once, so it hears us. `runs`: the thread is there.
/// `at`, `stirred`, `held`: the pointer at the last glance, when it last moved or pressed, and whether it holds the sheet.
struct Sheet { stage: Stage, hud: Option<Hud>, v: u64, told: u64, place: Rect, at: Option<(i32, i32)>, stirred: Option<Instant>, held: bool, page: bool, runs: bool, closed: bool }
static SHEET: Mutex<Sheet> = Mutex::new(Sheet::new());
static WAKE: Condvar = Condvar::new();

impl Sheet {
    const fn new() -> Sheet {
        let place = Rect { x: 0, y: 0, w: 0, h: 0 };
        Sheet { stage: Stage::Gone, hud: None, v: 0, told: 0, place, at: None, stirred: None, held: false, page: false, runs: false, closed: false }
    }
    fn news(&mut self, level: Option<&Level>, now: Instant) {
        if self.closed { return; }
        self.v += 1;
        let glass = self.hud.take().and_then(|h| h.glass);
        let (level, muted, device) = match level {
            Some(s) => (s.level.into(), s.muted, if s.device.trim().is_empty() { "Sound".into() } else { s.device.clone() }),
            None => (0, false, String::new()),
        };
        self.hud = Some(Hud { v: self.v, kind: "volume", level, muted, device, glass });
        self.stage = match self.stage {
            Stage::Gone | Stage::Wanted => Stage::Wanted,
            Stage::Here { until } => Stage::Here { until: until.max(now + STAYS) },
            Stage::Going { back: true, .. } => Stage::Here { until: now + COMES + STAYS },
            going => going, // `step` opens it anew when it has gone
        };
    }
    /// The window is on the screen, or is not.
    fn opened(&mut self, made: Result<(Option<Glass>, Rect), String>, now: Instant) {
        match made {
            Ok((glass, place)) => {
                (self.place, self.at, self.stirred, self.held) = (place, None, None, false);
                if let Some(h) = &mut self.hud { h.glass = glass; }
                let time = if self.page { COMES + STAYS } else { PATIENCE };
                self.stage = if self.stage == Stage::Wanted { Stage::Here { until: now + time } } else { Stage::Going { end: now, back: true } };
            }
            Err(e) => { state::log(&format!("the volume sheet: {e}")); (self.stage, self.hud) = (Stage::Gone, None); }
        }
    }
    /// The page has started: its time begins now.
    fn asked(&mut self, now: Instant) -> Option<Hud> {
        self.page = true;
        let Stage::Here { .. } = self.stage else { return None };
        self.stage = Stage::Here { until: now + COMES + STAYS };
        self.told = self.v;
        self.hud.clone()
    }
    /// Something else shows the volume, or nothing may: it goes now.
    fn away(&mut self, now: Instant) {
        match self.stage {
            Stage::Wanted => (self.stage, self.hud) = (Stage::Gone, None),
            Stage::Here { .. } => self.stage = Stage::Here { until: now },
            Stage::Going { back: false, .. } => self.hud = None,
            Stage::Gone | Stage::Going { .. } => {}
        }
    }
    /// The pointer is on the sheet, or has taken hold of the slider there and is still pulling. Not when it only lies there.
    fn holds(&mut self, now: Instant, g: &Glance) -> bool {
        let moved = self.at.replace(g.at).is_some_and(|p| p != g.at);
        if moved || g.button { self.stirred = Some(now); }
        let on = meets(self.place, Rect { x: g.at.0, y: g.at.1, w: 1, h: 1 });
        self.held = (on || (self.held && g.button)) && self.stirred.is_some_and(|t| now < t + RESTS);
        self.held
    }
    fn step(&mut self, now: Instant, g: &Glance) -> Next {
        match self.stage {
            Stage::Gone => Next::End,
            Stage::Wanted => Next::Open,
            Stage::Here { until } => {
                let covered = g.banner.is_some_and(|b| meets(b, self.place));
                if covered { self.hud = None; }
                if covered || g.full || until <= now {
                    self.stage = Stage::Going { end: now + GOES, back: !covered };
                    return Next::Fade;
                }
                let until = if self.holds(now, g) { until.max(now + STAYS) } else { until };
                self.stage = Stage::Here { until };
                match &self.hud {
                    Some(h) if self.told != self.v => { self.told = self.v; Next::Tell(h.clone()) }
                    _ => Next::Wait(GLANCE.min(until - now)),
                }
            }
            Stage::Going { end, .. } if now < end => Next::Wait(end - now),
            Stage::Going { back, .. } => {
                if back { self.hud = None; }
                self.stage = if self.hud.is_some() { Stage::Wanted } else { Stage::Gone };
                Next::Hide
            }
        }
    }
}

/// In a full-screen game or film nothing of ours shows, and an open Control Center has a slider of its own.
fn may_show(full_screen: bool, control_center: bool) -> bool { !full_screen && !control_center }

fn meets(a: Rect, b: Rect) -> bool { a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h }

/// Under the menu bar at the right, and under a banner that is there already.
fn sheet_place(m: Rect, room: Rect, k: f64, banner: Option<Rect>) -> Rect {
    let (w, h) = (px(SIZE.0, k), px(SIZE.1, k));
    let top = (m.y + px(windows_ui::BAR, k)).max(room.y).max(banner.map_or(i32::MIN, |b| b.y + b.h));
    Rect { x: (m.x + m.w - px(EDGE, k) - w).max(m.x), y: top + px(GAP, k), w, h }
}

// ---------- the thread of the sheet ----------
trait Hands {
    /// Look at what is behind, then show the window. Its glass, and where the sheet is.
    fn open(&self) -> Result<(Option<Glass>, Rect), String>;
    fn tell(&self, hud: Option<&Hud>);
    fn hide(&self);
    fn glance(&self) -> Glance;
}

/// Runs from the first change until the sheet has gone. After that there is no thread and no clock.
fn live(sheet: &Mutex<Sheet>, wake: &Condvar, hands: &impl Hands) {
    while guard(|| keep(sheet, wake, hands)).is_none() {
        // Something broke: the window must not stay. Then once more, for what came meanwhile, else to end.
        { let mut s = lock(sheet); (s.stage, s.hud) = (Stage::Gone, None); }
        let _ = guard(|| hands.tell(None));
        let _ = guard(|| hands.hide());
    }
}

fn keep(sheet: &Mutex<Sheet>, wake: &Condvar, hands: &impl Hands) {
    let mut s = lock(sheet);
    loop {
        // Never under the lock what asks the thread of the windows: it must not wait for us while we wait for it.
        let mut g = Glance::default();
        if matches!(s.stage, Stage::Here { .. }) {
            drop(s);
            g = hands.glance();
            s = lock(sheet);
        }
        match s.step(Instant::now(), &g) {
            Next::Open => {
                drop(s);
                let made = hands.open();
                s = lock(sheet);
                s.opened(made, Instant::now());
            }
            Next::Hide => { drop(s); hands.hide(); s = lock(sheet); }
            Next::Tell(h) => hands.tell(Some(&h)),
            Next::Fade => hands.tell(None),
            Next::Wait(d) => s = wake.wait_timeout(s, d).unwrap_or_else(|e| e.into_inner()).0,
            Next::End => { s.runs = false; return; }
        }
    }
}

fn change(app: &AppHandle, f: impl FnOnce(&mut Sheet)) {
    let mut s = lock(&SHEET);
    f(&mut s);
    if s.runs { return WAKE.notify_one(); }
    if s.stage == Stage::Gone { return; }
    let app = app.clone();
    s.runs = std::thread::Builder::new().spawn(move || live(&SHEET, &WAKE, &app)).is_ok();
    if !s.runs { (s.stage, s.hud) = (Stage::Gone, None); }
}

// ---------- the real ones ----------
/// Whether the Control Center is open, as it was told last. To ask its window would be to wait for the thread of the windows, and
/// when that hangs the volume keys would be dead.
static CONTROL: AtomicBool = AtomicBool::new(false);
fn panel_view(told: &str) {
    let control = told.contains("\"view\":\"control\"");
    CONTROL.store(control, SeqCst);
    if control { leave(); }
}

fn full_screen() -> bool { vt_win::fullscreen_in_front() && front_on_primary() }

/// Our own banner while it is on the screen, without the shadow around it.
fn banner(app: &AppHandle, k: f64) -> Option<Rect> {
    let w = app.get_webview_window("banner")?;
    if windows_ui::opening(app, "banner")["view"] != "banner" { return None; }
    let (p, s, side) = (w.outer_position().ok()?, w.outer_size().ok()?, px(SIDE, k));
    Some(Rect { x: p.x + side, y: p.y, w: s.width as i32 - 2 * side, h: s.height as i32 - px(UNDER, k) })
}

impl Sound for AppHandle {
    fn read(&self) -> Read {
        let t = Instant::now();
        match vt_system::audio::get() {
            Some(l) => Read::Level(l),
            None if t.elapsed() < LATE => Read::NoOutput,
            None => Read::Silent, // no answer in time, and nothing known from before
        }
    }

    /// As `set_control` of the pages does it: one change at a time.
    fn change(&self, on: &str, level: Option<u8>, muted: Option<bool>) -> Answer {
        let st = self.state::<AppState>();
        let mut late = false;
        let mut set = |f: &dyn Fn() -> Result<(), String>| {
            let t = Instant::now();
            match f() {
                Err(e) if !e.starts_with(STUCK) => return Err(e),
                r => late |= r.is_err() || t.elapsed() >= LATE,
            }
            Ok(())
        };
        let _one_at_a_time = lock(&st.control);
        // The level first: when the mute ends, the sound comes back at the new one.
        let done = level.map_or(Ok(()), |l| set(&|| vt_system::audio::set_level_on(on, l))).and_then(|_| muted.map_or(Ok(()), |m| set(&|| vt_system::audio::set_muted_on(on, m))));
        match done { Err(e) => Answer::Failed(e), Ok(()) if late => Answer::OnItsWay, Ok(()) => Answer::Done }
    }

    /// The pages hear the same: an open Control Center moves its slider.
    fn show(&self, level: Option<&Level>) {
        let st = self.state::<AppState>();
        st.status_turn.fetch_add(1, SeqCst); // a status read before this is old news
        let news = lock(&st.status).as_mut().filter(|s| s.volume.as_ref() != level).map(|s| { s.volume = level.cloned(); s.clone() });
        if let Some(s) = news { let _ = self.emit("status-changed", &s); }
        let may = may_show(full_screen(), CONTROL.load(SeqCst));
        change(self, |s| if may { s.news(level, Instant::now()) } else { s.away(Instant::now()) });
    }
    fn now(&self) -> Instant { Instant::now() }
    fn wait(&self, time: Duration) { std::thread::sleep(time); }
}

impl Hands for AppHandle {
    fn open(&self) -> Result<(Option<Glass>, Rect), String> {
        let page = if native::has(HUD) { None } else { Some(window(self)?) };
        let st = self.state::<AppState>();
        let (m, k) = *lock(&st.monitor);
        let sheet = sheet_place(m, windows_ui::work_area(&st), k, banner(self, k));
        let (side, above, more) = (px(SIDE, k), px(ABOVE, k), px(LOOK, k));
        let place = Rect { x: sheet.x - side, y: sheet.y - above, w: sheet.w + 2 * side, h: sheet.h + above + px(UNDER, k) };
        let (x, y) = ((sheet.x - more).max(m.x), (sheet.y - more).max(m.y));
        let look = Rect { x, y, w: (sheet.x + sheet.w + more).min(m.x + m.w) - x, h: (sheet.y + sheet.h + more).min(m.y + m.h) - y };
        let Some(w) = page else { native::hud::show(self, look, place, k)?; return Ok((None, sheet)) };
        let solid = lock(&st.settings).skin == Skin::Solid;
        let glass = if solid { None } else { backdrop::take(self, HUD, look, place, k) };
        windows_ui::place(&w, place);
        w.show().map_err(|e| e.to_string())?; // without the focus, see `hud_proc`
        Ok((glass, sheet))
    }
    fn tell(&self, hud: Option<&Hud>) { if native::has(HUD) { native::hud::tell(hud) } else { let _ = self.emit_to(HUD, "hud-changed", hud); } }
    fn hide(&self) {
        if native::has(HUD) { return native::hud::hide(); }
        if let Some(w) = self.get_webview_window(HUD) { let _ = w.hide(); }
        backdrop::drop_shot(self, HUD);
    }
    fn glance(&self) -> Glance {
        let k = lock(&self.state::<AppState>().monitor).1;
        let button = [VK_LBUTTON, VK_RBUTTON].into_iter().any(|b| unsafe { GetAsyncKeyState(b.0.into()) } < 0);
        Glance { full: full_screen(), banner: banner(self, k), at: vt_win::cursor(), button }
    }
}

/// Made when the switch is on, so that the first key does not wait for it. Hidden while nothing is shown. From a worker thread only.
fn window(app: &AppHandle) -> Result<WebviewWindow, String> {
    static MAKING: Mutex<()> = Mutex::new(());
    let _page = crate::native::browser::making();
    let _one = lock(&MAKING);
    if let Some(w) = app.get_webview_window(HUD) { return Ok(w); }
    create(app).map_err(|e| e.to_string())
}

fn create(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let w = WebviewWindowBuilder::new(app, HUD, WebviewUrl::App("hud.html".into()))
        .title("Mac_into_pc volume")
        .inner_size(SIZE.0 + 2.0 * SIDE, SIZE.1 + ABOVE + UNDER)
        .decorations(false)
        .skip_taskbar(true)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .transparent(true)
        .background_color(tauri::window::Color(0, 0, 0, 0))
        .always_on_top(true)
        .shadow(false)
        .focusable(false)
        .focused(false)
        .visible(false)
        .data_directory(app.state::<AppState>().dir.join("webview"))
        .additional_browser_args(windows_ui::BROWSER)
        .disable_drag_drop_handler()
        .browser_accelerator_keys(false)
        .general_autofill_enabled(false)
        .on_navigation(windows_ui::allowed)
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .build()?;
    if let Some(h) = windows_ui::hwnd(&w) {
        windows_ui::attribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND);
        windows_ui::attribute(h, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE);
        let raw = h.0 as isize;
        w.run_on_main_thread(move || unsafe {
            let h = HWND(raw as *mut _);
            if !SetWindowSubclass(h, Some(hud_proc), 1, 0).as_bool() { state::log("the volume sheet could not be set up"); }
            SetWindowLongPtrW(h, GWL_EXSTYLE, GetWindowLongPtrW(h, GWL_EXSTYLE)); // hud_proc adds its styles
        })?;
    }
    Ok(w)
}

/// Never takes the focus from the app in front and never shows up in Alt+Tab, whatever styles tao writes.
unsafe extern "system" fn hud_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    match msg {
        WM_STYLECHANGING if wp.0 as i32 == GWL_EXSTYLE.0 && lp.0 != 0 => {
            let s = &mut *(lp.0 as *mut STYLESTRUCT);
            s.styleNew = (s.styleNew | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) & !WS_EX_APPWINDOW.0;
        }
        WM_WINDOWPOSCHANGING if lp.0 != 0 => (*(lp.0 as *mut WINDOWPOS)).flags |= SWP_NOACTIVATE,
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize), // the slider moves, the keyboard stays where it is
        _ => {}
    }
    DefSubclassProc(h, msg, wp, lp)
}

// ---------- the doors ----------
/// Never in a safe run: there the keys are left to Windows.
pub fn start(app: &AppHandle) {
    if app.state::<AppState>().safe { return; }
    if native::has(HUD) {
        lock(&SHEET).page = true; // it hears us from the first word on
        for e in ["settings-changed", "look-changed"] { let ours = app.clone(); native::hear(app, e, move |_| native::hud::dress(&ours)); }
    }
    let handle = app.clone();
    native::hear(app, "settings-changed", move |_| later(&handle));
    // The Control Center opens where the sheet is, and shows the same.
    native::hear(app, "panel-view", panel_view);
    later(app);
}

/// Not on the thread that tells: it may be the one of the windows.
fn later(app: &AppHandle) {
    let app = app.clone();
    crate::background::aside(move || {
        if !lock(&app.state::<AppState>().settings).hud { return leave(); }
        if native::has(HUD) { return; }
        if let Err(e) = window(&app) { state::log(&format!("the volume sheet: {e}")); } // the keys work without it
    });
}

fn leave() {
    lock(&SHEET).away(Instant::now());
    WAKE.notify_one();
}

pub fn stop() {
    lock(&SHEET).closed = true;
    leave();
}

/// A volume key. Called on the one thread of the keys, in the order they were pressed: it puts the key in the line and comes back
/// at once, and never waits for the sound. A worker thread does the rest, one for all keys that come while it is busy.
pub fn volume(app: &AppHandle, key: Volume) {
    if app.state::<AppState>().safe { return; }
    send(&LINE, key, app.clone());
}

/// For the page. None while nothing is shown. Also sent as the event `hud-changed`.
#[tauri::command]
pub async fn hud_state() -> Result<Option<Hud>, String> { Ok(lock(&SHEET).asked(Instant::now())) }

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{atomic::AtomicUsize, mpsc::{channel, Receiver}, Arc};
    use Volume::{Down, Mute, Up};

    const MS: Duration = Duration::from_millis(1);
    fn at(level: u8, muted: bool) -> Level { Level { level, muted, device: "Speakers".into() } }

    #[test]
    fn steps_of_two_and_the_rules_of_mute() {
        for (from, keys, to) in [
            ((40, false), &[Up][..], (42, false)), ((40, false), &[Down], (38, false)), ((45, false), &[Up, Up], (49, false)),
            ((99, false), &[Up], (100, false)), ((100, false), &[Up], (100, false)), ((1, false), &[Down], (0, false)), ((0, false), &[Down], (0, false)),
            ((40, true), &[Up], (42, false)), ((100, true), &[Up], (100, false)), ((40, true), &[Down], (38, true)),
            ((40, false), &[Mute], (40, true)), ((40, true), &[Mute], (40, false)), ((40, false), &[Mute, Mute], (40, false)), ((40, false), &[Mute, Up], (42, false)),
        ] {
            assert_eq!(after(at(from.0, from.1), keys), at(to.0, to.1), "{from:?} {keys:?}");
        }
    }

    type Change = (Option<u8>, Option<bool>);
    /// Like vt_system. `hangs`: until then a change is Ok but only waits, the newest of each kind, and the old level is read.
    /// `gate`: every change waits for a word from it. `fails`: what a change says.
    struct Fake {
        clock: Mutex<Instant>, real: Mutex<Option<Level>>, hangs: Option<Instant>, waiting: Mutex<Change>, fails: Option<&'static str>, silent: bool,
        gate: Option<Mutex<Receiver<()>>>, begun: AtomicUsize, changes: Mutex<Vec<Change>>, shown: Mutex<Vec<Option<(u8, bool)>>>,
    }
    impl Fake {
        fn new(real: Option<Level>) -> Fake {
            Fake {
                clock: Mutex::new(Instant::now()), real: Mutex::new(real), hangs: None, waiting: Mutex::default(), fails: None, silent: false,
                gate: None, begun: AtomicUsize::new(0), changes: Mutex::default(), shown: Mutex::default(),
            }
        }
        fn hanging(real: Level, time: Duration) -> (Fake, Instant) {
            let f = Fake::new(Some(real));
            let t = f.now();
            (Fake { hangs: Some(t + time), ..f }, t)
        }
        fn changes(&self) -> Vec<Change> { lock(&self.changes).clone() }
        fn shown(&self) -> Vec<Option<(u8, bool)>> { lock(&self.shown).clone() }
        fn apply(&self, (level, muted): Change) { if let Some(s) = lock(&self.real).as_mut() { (s.level, s.muted) = (level.unwrap_or(s.level), muted.unwrap_or(s.muted)); } }
        fn stuck(&self) -> bool {
            let stuck = self.hangs.is_some_and(|t| self.now() < t);
            if !stuck { let w = std::mem::take(&mut *lock(&self.waiting)); self.apply(w); }
            stuck
        }
        /// These keys, pressed when the clock says so. The worker runs here and has ended after each.
        fn keys(&self, line: &Mutex<Line>, at: Instant, keys: &[Volume]) {
            *lock(&self.clock) = at;
            for key in keys { press(line, *key, || { serve(line, self); true }); }
        }
        fn real(&self) -> Option<(u8, bool)> { self.stuck(); lock(&self.real).as_ref().map(|l| (l.level, l.muted)) }
    }
    impl Sound for Fake {
        fn read(&self) -> Read {
            self.stuck();
            if self.silent { return Read::Silent; }
            lock(&self.real).clone().map_or(Read::NoOutput, Read::Level)
        }
        fn change(&self, on: &str, level: Option<u8>, muted: Option<bool>) -> Answer {
            self.begun.fetch_add(1, SeqCst);
            assert!(lock(&self.real).as_ref().is_none_or(|l| l.device == on), "meant for {on}");
            if let Some(g) = &self.gate { let _ = lock(g).recv_timeout(Duration::from_secs(3)); }
            lock(&self.changes).push((level, muted));
            if let Some(e) = self.fails { return Answer::Failed(e.into()); }
            if self.stuck() {
                let mut w = lock(&self.waiting);
                *w = (level.or(w.0), muted.or(w.1));
                return Answer::OnItsWay;
            }
            self.apply((level, muted));
            Answer::Done
        }
        fn show(&self, now: Option<&Level>) { lock(&self.shown).push(now.map(|s| (s.level, s.muted))); }
        fn now(&self) -> Instant { *lock(&self.clock) }
        fn wait(&self, time: Duration) { *lock(&self.clock) += time; }
    }
    impl Sound for Arc<Fake> {
        fn read(&self) -> Read { (**self).read() }
        fn change(&self, on: &str, level: Option<u8>, muted: Option<bool>) -> Answer { (**self).change(on, level, muted) }
        fn show(&self, now: Option<&Level>) { (**self).show(now) }
        fn now(&self) -> Instant { (**self).now() }
        fn wait(&self, time: Duration) { (**self).wait(time) }
    }
    fn line() -> Mutex<Line> { Mutex::new(Line::new()) }
    /// With the real `send`: a line for the whole program, and a sound that waits at each change until told.
    fn gated(real: Level) -> (&'static Mutex<Line>, Arc<Fake>, std::sync::mpsc::Sender<()>) {
        let (open, gate) = channel();
        (Box::leak(Box::new(line())), Arc::new(Fake { gate: Some(Mutex::new(gate)), ..Fake::new(Some(real)) }), open)
    }
    fn until(what: impl Fn() -> bool) {
        let t = Instant::now();
        while !what() { assert!(t.elapsed() < Duration::from_secs(10), "it never comes"); std::thread::sleep(MS); }
    }

    #[test]
    fn a_key_changes_the_sound_and_then_shows_it_also_at_the_ends() {
        let (l, f) = (line(), Fake::new(Some(at(98, true))));
        f.keys(&l, f.now(), &[Up, Up, Mute, Down]);
        assert_eq!(f.changes(), [(Some(100), Some(false)), (Some(100), None), (None, Some(true)), (Some(98), None)]);
        assert_eq!(f.shown(), [Some((100, false)), Some((100, false)), Some((100, true)), Some((98, true))]);
        *lock(&f.real) = Some(at(10, false)); // somebody else changed it
        f.keys(&l, f.now(), &[Up]);
        assert_eq!(f.shown().last(), Some(&Some((12, false))), "counts from what is there now");
    }

    /// All on one thread, as the hook does it: the call comes back at once, and the order of the presses is kept.
    #[test]
    fn keys_only_stand_in_the_line_and_keep_their_order() {
        for (keys, end) in [([Up, Mute, Up], (44, false)), ([Up, Up, Mute], (44, true)), ([Mute, Up, Mute], (42, true))] {
            let (l, f, open) = gated(at(40, false));
            let t = Instant::now();
            for key in keys { send(l, key, f.clone()); }
            assert!(t.elapsed() < 500 * MS, "waited for the sound: {:?}", t.elapsed());
            for _ in 0..3 { let _ = open.send(()); }
            until(|| !lock(l).busy);
            assert_eq!(f.shown().last(), Some(&Some(end)), "{keys:?}");
        }
    }

    #[test]
    fn a_worker_that_does_not_start_leaves_the_key_for_the_next_one() {
        let (l, f) = (line(), Fake::new(Some(at(40, false))));
        press(&l, Up, || false);
        assert!(!lock(&l).busy);
        f.keys(&l, f.now(), &[Up]);
        assert_eq!(f.shown(), [Some((44, false))]);
    }

    /// The first change hangs. All that is pressed meanwhile becomes ONE more change.
    #[test]
    fn a_burst_over_a_slow_sound_is_two_changes_and_the_last_step_lands() {
        let (l, f, open) = gated(at(40, false));
        send(l, Up, f.clone());
        until(|| f.begun.load(SeqCst) == 1);
        for key in [Up; 9].into_iter().chain([Down]) { send(l, key, f.clone()); }
        assert!(f.changes().is_empty());
        for _ in 0..2 { open.send(()).unwrap(); }
        until(|| !lock(l).busy);
        assert_eq!(f.changes(), [(Some(42), None), (Some(58), None)]);
        assert_eq!(f.shown(), [Some((42, false)), Some((58, false))]);
    }

    #[test]
    fn a_sound_that_never_answers_costs_one_thread_and_a_few_bytes() {
        let (l, f, open) = gated(at(40, false));
        send(l, Down, f.clone());
        until(|| f.begun.load(SeqCst) == 1);
        for _ in 0..5000 { send(l, Up, f.clone()); }
        assert_eq!((lock(l).keys.len(), f.begun.load(SeqCst), f.shown().len()), (MOST, 1, 0));
        drop(open); // it gives up at last
        until(|| !lock(l).busy);
        assert_eq!(f.changes(), [(Some(38), None), (Some(100), None)]);
    }

    #[test]
    fn another_output_counts_from_its_own_level() {
        for (level, asks) in [(10, 12), (40, 42)] { // also when it happens to stand where the old one was
            let (l, (f, t)) = (line(), Fake::hanging(at(40, false), 60_000 * MS));
            f.keys(&l, t, &[Up]);
            *lock(&f.real) = Some(Level { device: "Headphones".into(), ..at(level, false) });
            f.keys(&l, t + 1500 * MS, &[Up]);
            assert_eq!(f.changes(), [(Some(42), None), (Some(asks), None)]);
        }
    }

    #[test]
    fn while_the_audio_hangs_every_key_counts_from_what_was_asked_for() {
        for (keys, end) in [
            (&[(Up, 0), (Up, 2600)][..], (44, false)), (&[(Up, 0), (Up, 2600), (Up, 4900)], (46, false)), (&[(Mute, 0), (Mute, 2600)], (40, false)),
            (&[(Mute, 0), (Up, 2600)], (42, false)), (&[(Up, 0), (Mute, 2000), (Down, 4000)], (40, true)),
        ] {
            let (l, (f, t)) = (line(), Fake::hanging(at(40, false), 6000 * MS));
            for (key, ms) in keys { f.keys(&l, t + *ms * MS, &[*key]); }
            *lock(&f.clock) = t + 6000 * MS;
            assert_eq!(f.real(), Some(end), "{keys:?}");
        }
        let (l, (f, t)) = (line(), Fake::hanging(at(40, false), 60_000 * MS));
        f.keys(&l, t, &[Up]);
        f.keys(&l, t + TRUST, &[Up]);
        assert_eq!(f.changes(), [(Some(42), None), (Some(42), None)], "after 10 s what is read counts again");
    }

    #[test]
    fn a_late_change_that_came_and_a_change_by_others_end_the_waiting() {
        let (l, (f, t)) = (line(), Fake::hanging(at(40, false), 3000 * MS));
        f.keys(&l, t, &[Up]);
        assert_eq!(f.shown(), [Some((40, false)), Some((42, false))], "what is there, and the new level however late it comes");
        assert_eq!((f.real(), lock(&l).asked.is_none()), (Some((42, false)), true));
        *lock(&f.real) = Some(at(44, false)); // by hand, close by: nothing old may count any more
        f.keys(&l, t + 3800 * MS, &[Up]);
        assert_eq!(f.real(), Some((46, false)));
        *lock(&f.real) = Some(at(80, false)); // the slider of the Control Center
        f.keys(&l, t + 4000 * MS, &[Up]);
        assert_eq!((f.shown().last(), lock(&l).asked.is_none()), (Some(&Some((82, false))), true));
        let (l, (f, t)) = (line(), Fake::hanging(at(40, false), 500 * MS));
        f.keys(&l, t, &[Up]);
        assert_eq!((f.shown(), lock(&l).asked.is_none()), (vec![Some((40, false)), Some((42, false))], true), "shown as soon as it has come");
    }

    #[test]
    fn whether_the_control_center_is_open_is_known_without_asking_its_window() {
        for (told, open) in [("{\"view\":\"control\",\"glass\":null}", true), ("{\"view\":\"clock\"}", false), ("{\"glass\":null,\"view\":\"control\"}", true), ("{\"view\":null}", false)] {
            panel_view(told);
            assert_eq!(CONTROL.load(SeqCst), open, "{told}");
        }
    }

    #[test]
    fn no_sound_output_is_said_only_when_there_is_none() {
        let (l, f) = (line(), Fake::new(None));
        f.keys(&l, f.now(), &[Up]);
        assert_eq!((f.shown(), f.changes().len()), (vec![None], 0));
        *lock(&f.real) = Some(at(40, false)); // plugged in
        f.keys(&l, f.now(), &[Up]);
        assert_eq!(f.shown(), [None, Some((42, false))]);
        let (l, f) = (line(), Fake { fails: Some("Access is denied."), ..Fake::new(Some(at(40, false))) });
        f.keys(&l, f.now(), &[Up, Up]);
        assert_eq!((f.shown(), f.changes()), (vec![Some((40, false)); 2], vec![(Some(42), None); 2]), "it failed: the level that is there");
        let (l, (f, t)) = (line(), Fake::hanging(at(40, true), 60_000 * MS));
        f.keys(&l, t, &[Up]);
        f.keys(&l, t + 2000 * MS, &[Up]);
        assert_eq!(f.shown(), [Some((40, true)); 2], "it hangs: still the level that is there");
        let (l, f) = (line(), Fake { silent: true, ..Fake::new(None) });
        f.keys(&l, f.now(), &[Up]);
        assert_eq!((f.shown(), f.changes().len(), lock(&l).busy), (vec![], 0, false), "nothing is known: nothing is said");
    }

    #[test]
    fn a_panic_in_the_sound_does_not_jam_the_keys() {
        struct Bad;
        impl Sound for Bad {
            fn read(&self) -> Read { panic!("a stand-in that breaks") }
            fn change(&self, _: &str, _: Option<u8>, _: Option<bool>) -> Answer { Answer::Done }
            fn show(&self, _: Option<&Level>) {}
            fn now(&self) -> Instant { Instant::now() }
            fn wait(&self, _: Duration) {}
        }
        let (l, f) = (line(), Fake::new(Some(at(40, false))));
        press(&l, Up, || { serve(&l, &Bad); true });
        assert!(!lock(&l).busy);
        f.keys(&l, f.now(), &[Up]);
        assert_eq!(f.shown(), [Some((44, false))], "the key that broke is not lost either");
    }

    const PLACE: Rect = Rect { x: 1606, y: 44, w: 290, h: 64 };
    const FREE: Glance = Glance { full: false, banner: None, at: (500, 500), button: false };
    fn on(x: i32) -> Glance { Glance { at: (1700 + x, 70), ..FREE } }
    /// On the screen since `t`, the page knows it.
    fn here(t: Instant) -> Sheet {
        let mut s = Sheet { page: true, ..Sheet::new() };
        s.news(Some(&at(40, false)), t);
        assert_eq!(s.step(t, &FREE), Next::Open);
        s.opened(Ok((None, PLACE)), t);
        assert!(matches!(s.step(t, &FREE), Next::Tell(h) if (h.v, h.level, h.kind) == (1, 40, "volume")));
        s
    }
    /// From `t` on a glance every 100 ms, `n` times. How long it stayed, None: it is still there.
    fn watch(s: &mut Sheet, t: Instant, n: u32, look: impl Fn(u32) -> Glance) -> Option<Duration> {
        (1..=n).map(|i| i * GLANCE).find(|d| s.step(t + *d, &look((d.as_millis() / 100) as u32)) == Next::Fade)
    }

    #[test]
    fn it_comes_stays_and_goes() {
        let t = Instant::now();
        let mut s = here(t);
        assert_eq!(s.step(t, &FREE), Next::Wait(GLANCE), "told once");
        assert_eq!(s.step(t + 1559 * MS, &FREE), Next::Wait(MS), "160 to come and 1400 to stay");
        assert_eq!(s.step(t + 1560 * MS, &FREE), Next::Fade);
        assert_eq!(s.step(t + 1600 * MS, &FREE), Next::Wait(260 * MS));
        assert_eq!(s.step(t + 1860 * MS, &FREE), Next::Hide);
        assert_eq!((s.step(t + 1860 * MS, &FREE), s.hud.is_none()), (Next::End, true));
    }

    #[test]
    fn every_change_gives_it_the_full_time_again_and_is_told() {
        let t = Instant::now();
        let mut s = here(t);
        s.news(Some(&at(42, true)), t + 1500 * MS);
        assert!(matches!(s.step(t + 1500 * MS, &FREE), Next::Tell(h) if (h.v, h.level, h.muted) == (2, 42, true)));
        assert_eq!(s.step(t + 2899 * MS, &FREE), Next::Wait(MS));
        assert_eq!(s.step(t + 2900 * MS, &FREE), Next::Fade);
    }

    #[test]
    fn it_stays_under_a_pointer_that_moves_and_while_the_slider_is_pulled() {
        let t = Instant::now();
        let mut s = here(t);
        assert_eq!(watch(&mut s, t, 600, |i| on(i as i32 % 7)), None, "for a minute");
        assert_eq!(watch(&mut s, t + 600 * GLANCE, 600, |_| FREE), Some(1400 * MS), "the pointer has left");
        assert!(matches!(s.step(t + 6145 * GLANCE / 10, &on(3)), Next::Wait(_)) && matches!(s.stage, Stage::Going { .. }), "too late to hold it");
        let mut s = here(t);
        let pulled = |i| if i < 5 { on(i as i32) } else { Glance { at: (100, 900), button: i < 300, ..FREE } };
        assert_eq!(watch(&mut s, t, 4, |i| Glance { button: true, ..pulled(i) }), None);
        assert_eq!(watch(&mut s, t + 4 * GLANCE, 600, |i| pulled(i + 4)), Some((299 + 14 - 4) * GLANCE), "away from it with the button down, then let go");
        let mut s = here(t);
        assert_eq!(watch(&mut s, t, 600, |_| Glance { button: true, ..FREE }), Some(1600 * MS), "a button pressed elsewhere");
    }

    #[test]
    fn a_pointer_that_only_lies_there_does_not_hold_it() {
        let t = Instant::now();
        assert_eq!(watch(&mut here(t), t, 600, |_| on(0)), Some(4400 * MS), "it came with the first glance: the last one within 3 s is at 3.0, and then 1.4 s");
        let mut s = here(t);
        s.at = Some(on(0).at);
        assert_eq!(watch(&mut s, t, 600, |_| on(0)), Some(1600 * MS), "it lay there before");
        assert_eq!(watch(&mut here(t), t, 864_000, |i| on((i / 20 % 7) as i32)), None, "one that moves every 2 s does, all day");
    }

    #[test]
    fn a_film_that_goes_to_full_screen_sends_it_away_at_the_next_glance() {
        let t = Instant::now();
        let film = |i: u32| Glance { full: i >= 5, ..on(i as i32) };
        assert_eq!(watch(&mut here(t), t, 600, film), Some(500 * MS), "also under the pointer");
    }

    #[test]
    fn a_change_while_it_goes_brings_it_back_without_opening_anew() {
        let t = Instant::now();
        let mut s = here(t);
        assert_eq!(s.step(t + 1560 * MS, &FREE), Next::Fade);
        s.news(Some(&at(42, false)), t + 1700 * MS);
        assert!(matches!(s.step(t + 1700 * MS, &FREE), Next::Tell(h) if h.level == 42));
        assert_eq!(s.step(t + 3259 * MS, &FREE), Next::Wait(MS));
        assert_eq!(s.step(t + 3260 * MS, &FREE), Next::Fade);
        assert_eq!(s.step(t + 3560 * MS, &FREE), Next::Hide);
        s.news(Some(&at(44, false)), t + 3561 * MS); // while the window is being hidden
        assert_eq!(s.step(t + 3561 * MS, &FREE), Next::Open);
    }

    const BANNER: Rect = Rect { x: 1564, y: 40, w: 344, h: 82 };
    #[test]
    fn a_banner_sends_it_away_and_a_held_key_opens_it_anew_below() {
        let t = Instant::now();
        let mut s = here(t);
        let g = Glance { banner: Some(BANNER), ..on(1) };
        assert_eq!(s.step(t + 100 * MS, &g), Next::Fade);
        for i in 1..9 {
            s.news(Some(&at(40 + 2 * i, false)), t + (100 + 33 * u32::from(i)) * MS);
            assert!(matches!(s.step(t + (100 + 33 * u32::from(i)) * MS, &g), Next::Wait(_)), "it does not turn round under the banner");
        }
        assert_eq!((s.step(t + 400 * MS, &g), s.step(t + 400 * MS, &g)), (Next::Hide, Next::Open));
        s.opened(Ok((None, Rect { y: 132, ..PLACE })), t + 420 * MS);
        assert!(matches!(s.step(t + 420 * MS, &g), Next::Tell(h) if h.level == 56), "the last step is shown");
        assert_eq!(s.step(t + 430 * MS, &g), Next::Wait(GLANCE), "both have room");
        assert_eq!(s.step(t + 500 * MS, &Glance { banner: Some(Rect { h: 120, ..BANNER }), ..FREE }), Next::Fade, "a longer message needs the room");
        assert_eq!((s.step(t + 800 * MS, &g), s.step(t + 800 * MS, &g)), (Next::Hide, Next::End), "without a key it stays away");
    }

    #[test]
    fn a_page_that_is_still_starting_gets_its_time_from_when_it_asks() {
        let t = Instant::now();
        let mut s = Sheet::new();
        assert_eq!(s.asked(t), None);
        s.page = false;
        s.news(Some(&at(40, false)), t);
        s.opened(Ok((None, PLACE)), t);
        assert!(matches!(s.step(t, &FREE), Next::Tell(_)), "nobody hears it");
        assert_eq!(s.step(t + 3000 * MS, &FREE), Next::Wait(GLANCE));
        assert_eq!(s.asked(t + 3000 * MS).map(|h| h.level), Some(40));
        assert_eq!(s.step(t + 4560 * MS, &FREE), Next::Fade);
        assert_eq!(s.asked(t + 4600 * MS), None, "nothing is shown any more");
    }

    #[test]
    fn it_goes_at_once_when_something_else_shows_the_volume_and_stays_away_once_closed() {
        let t = Instant::now();
        let mut s = here(t);
        s.away(t + 100 * MS);
        assert_eq!(s.step(t + 100 * MS, &on(1)), Next::Fade, "also under the pointer");
        let mut s = Sheet::new();
        s.news(None, t);
        assert_eq!(s.hud.as_ref().map(|h| h.device.as_str()), Some(""), "no output");
        s.away(t); // while its window opens
        s.opened(Ok((None, PLACE)), t);
        assert_eq!((s.step(t, &FREE), s.step(t, &FREE)), (Next::Hide, Next::End));
        s.closed = true;
        s.news(None, t);
        assert_eq!(s.step(t, &FREE), Next::End);
        s.closed = false;
        s.news(None, t);
        s.opened(Err("a stand-in that breaks".into()), t);
        assert_eq!(s.step(t, &FREE), Next::End, "no window, no sheet");
        assert!(may_show(false, false) && !may_show(true, false) && !may_show(false, true));
    }

    /// `breaks`: telling the page panics so many times.
    #[derive(Default)]
    struct Log { did: Mutex<Vec<&'static str>>, breaks: AtomicUsize }
    impl Hands for Log {
        fn open(&self) -> Result<(Option<Glass>, Rect), String> { lock(&self.did).push("open"); Ok((None, PLACE)) }
        fn tell(&self, hud: Option<&Hud>) {
            if self.breaks.load(SeqCst) > 0 { self.breaks.fetch_sub(1, SeqCst); panic!("a stand-in that breaks"); }
            lock(&self.did).push(if hud.is_some() { "tell" } else { "fade" });
        }
        fn hide(&self) { lock(&self.did).push("hide"); }
        fn glance(&self) -> Glance { FREE }
    }

    /// The thread with the real clock: it ends by itself, and with it the only clock there is.
    #[test]
    fn nothing_runs_once_the_sheet_has_gone() {
        let (sheet, wake, log) = (Mutex::new(Sheet { page: true, runs: true, ..Sheet::new() }), Condvar::new(), Log::default());
        lock(&sheet).news(Some(&at(40, false)), Instant::now());
        let t = Instant::now();
        live(&sheet, &wake, &log); // returns
        let took = t.elapsed();
        assert!(took >= COMES + STAYS + GOES && took < Duration::from_secs(4), "{took:?}");
        assert_eq!(*lock(&log.did), ["open", "tell", "fade", "hide"]);
        assert!(!lock(&sheet).runs && lock(&sheet).hud.is_none());
    }

    #[test]
    fn after_a_panic_the_window_is_hidden_and_the_next_key_shows_it_again() {
        let (sheet, wake, log) = (Mutex::new(Sheet { page: true, runs: true, ..Sheet::new() }), Condvar::new(), Log { breaks: 2.into(), ..Log::default() });
        lock(&sheet).news(Some(&at(40, false)), Instant::now());
        live(&sheet, &wake, &log);
        assert_eq!(*lock(&log.did), ["open", "hide"]);
        { let mut s = lock(&sheet); assert!(!s.runs && s.stage == Stage::Gone && s.hud.is_none()); s.news(Some(&at(42, false)), Instant::now()); s.runs = true; }
        live(&sheet, &wake, &log);
        assert_eq!(*lock(&log.did), ["open", "hide", "open", "tell", "fade", "hide"]);
    }

    #[test]
    fn the_place_under_the_menu_bar_and_under_a_banner() {
        let m = Rect { x: 0, y: 0, w: 1920, h: 1080 };
        let under = |k: f64| { let bar = px(34.0, k); Rect { y: bar, h: m.h - bar, ..m } };
        for (k, x, y, w, h) in [(1.0, 1606, 44, 290, 64), (1.5, 1449, 66, 435, 96), (2.0, 1292, 88, 580, 128)] {
            assert_eq!(sheet_place(m, under(k), k, None), Rect { x, y, w, h }, "{k}");
        }
        assert_eq!(sheet_place(m, m, 1.0, None).y, 44, "also when no room is reserved for the bar");
        let left = Rect { x: -1280, y: 200, w: 1280, h: 1024 };
        assert_eq!(sheet_place(left, left, 1.0, None), Rect { x: -314, y: 244, w: 290, h: 64 });
        let below = sheet_place(m, under(1.0), 1.0, Some(BANNER));
        assert_eq!(below, Rect { y: 132, ..PLACE });
        assert!(meets(PLACE, BANNER) && !meets(below, BANNER) && !meets(below, Rect { y: 132 - 82, ..BANNER }), "touching is not covering");
    }

    /// The names are those of CONTRACT.md.
    #[test]
    fn the_page_gets_these_names() {
        let json = serde_json::to_value(Hud { v: 3, kind: "volume", level: 40, muted: false, device: "Speakers".into(), glass: None }).unwrap();
        assert_eq!(json, serde_json::json!({ "v": 3, "kind": "volume", "level": 40, "muted": false, "device": "Speakers", "glass": null }));
    }
}
