//! The moving wallpaper: a window of ours behind the desktop icons. Scenes, pictures and films are drawn by native/wall.rs. A page,
//! ui/wallpaper.html, does it with MAC_INTO_PC_WEB=1, and for a picture or a film that Windows cannot read: the browser has readers of its own.
//!
//! One thread looks after it, and only while the setting `wallpaper` names something. The window is shown once a whole picture is
//! drawn, and it goes as soon as anything about the desktop is not as expected: then the picture of Windows is there.
use crate::{background::{self, guard}, commands::run, look, native::{self, wall::{Art, Heard, Order, Says, Second, Wall}}, settings::Theme, state::{self, lock, log, AppState}, windows_ui};
use serde::Serialize;
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    sync::{atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering::SeqCst}, mpsc::{channel, Receiver, RecvTimeoutError, Sender}, Arc, Mutex},
    time::{Duration, Instant},
};
use tauri::{webview::NewWindowResponse, AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use vt_win::desk::{self, Signal};
use windows::core::{w, HRESULT, PCWSTR};
use windows::Win32::Foundation::{ERROR_CANCELLED, FILETIME, HWND};
use windows::Win32::Graphics::Dwm::{DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Threading::GetSystemTimes;
use windows::Win32::UI::Shell::{
    Common::COMDLG_FILTERSPEC, FOLDERID_Pictures, FOLDERID_Videos, FileOpenDialog, IFileOpenDialog, IShellItem, SHGetKnownFolderItem,
    FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, KF_FLAG_DEFAULT, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{IsWindow, SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION};

const LABEL: &str = "wallpaper";
/// Only what the browser part of Windows can play.
const FILMS: [&str; 5] = ["mp4", "m4v", "mov", "webm", "mkv"];
const PICTURES: [&str; 8] = ["jpg", "jpeg", "jfif", "png", "webp", "gif", "bmp", "avif"];

// ---------- what the setting names ----------
#[derive(Debug, Clone, PartialEq, Default)]
enum What {
    /// The picture of Windows: no window of ours.
    #[default]
    Windows,
    Scene(String),
    Film(PathBuf),
    Picture(PathBuf),
}
impl What {
    /// A file that is gone, or that we cannot show, counts as nothing.
    fn read(setting: &str, is_file: impl Fn(&Path) -> bool) -> What {
        if let Some(name) = setting.strip_prefix("scene:") {
            let plain = !name.is_empty() && name.len() <= 40 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
            return if plain { What::Scene(name.into()) } else { What::Windows };
        }
        let path = PathBuf::from(setting);
        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let (film, picture) = (FILMS.contains(&&*ext), PICTURES.contains(&&*ext));
        if !path.is_absolute() || !(film || picture) || !is_file(&path) { return What::Windows; }
        if film { What::Film(path) } else { What::Picture(path) }
    }
    /// None: a file that nobody has looked for yet. The answer comes with `Msg::Look`.
    fn now(app: &AppHandle) -> Option<What> {
        let setting = lock(&app.state::<AppState>().settings).wallpaper.clone();
        match What::read(&setting, |_| true) {
            What::Film(p) | What::Picture(p) => {
                let known = lock(&FOUND).as_ref().filter(|f| f.0 == p).map(|f| (f.1, f.2.elapsed() > Duration::from_secs(10)));
                if known.is_none_or(|k| k.1) { look_for(p); }
                known.map(|k| What::read(&setting, |_| k.0))
            }
            sure => Some(sure),
        }
    }
    fn word(&self) -> String {
        match self {
            What::Windows => String::new(),
            What::Scene(name) => format!("scene:{name}"),
            What::Film(_) => "film".into(),
            What::Picture(_) => "picture".into(),
        }
    }
    /// What we draw ourselves. None: there is nothing.
    fn art(&self) -> Option<Art> {
        match self {
            What::Scene(name) => Some(Art::Scene(name.clone())),
            What::Picture(p) => Some(Art::Picture(p.clone())),
            What::Film(p) => Some(Art::Film(p.clone())),
            What::Windows => None,
        }
    }
}

/// The file of the setting, whether it was there, and when somebody looked.
static FOUND: Mutex<Option<(PathBuf, bool, Instant)>> = Mutex::new(None);
/// On a thread of its own: a dead network drive answers after a minute, and the wallpaper must be able to rest or go meanwhile.
fn look_for(path: PathBuf) {
    static UNDER_WAY: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
    {
        let mut under_way = lock(&UNDER_WAY);
        if under_way.contains(&path) { return; }
        under_way.push(path.clone());
    }
    let asked = path.clone();
    let looks = crate::background::aside(move || {
        let there = guard(|| path.is_file()).unwrap_or(false);
        lock(&UNDER_WAY).retain(|p| *p != path);
        *lock(&FOUND) = Some((path, there, Instant::now()));
        tell(Msg::Look);
    });
    if !looks { lock(&UNDER_WAY).retain(|p| *p != asked); } // the next look asks again
}

/// The film or picture that the setting `wallpaper` names: the only file `/film` may send. Whether it is there shows when it is read.
pub fn film(app: &AppHandle) -> Option<PathBuf> {
    let setting = lock(&app.state::<AppState>().settings).wallpaper.clone();
    match What::read(&setting, |_| true) { What::Film(p) | What::Picture(p) => Some(p), _ => None }
}

/// What lies on the desktop in place of the picture of Windows.
/// `File`: the picture of Windows. `Ours`: the film or picture of the user, with the `v` it has in `wallpaper_state`.
pub enum Seen { File(String), Ours(u64, String), Still(u64, Arc<Vec<u8>>) }
/// For look.rs. None while the picture of Windows shows.
pub fn seen(_app: &AppHandle) -> Option<Seen> {
    if !UP.load(SeqCst) { return None; }
    let still = || lock(&STILL).as_ref().map(|(v, png)| Seen::Still(*v, png.clone()));
    let (what, v) = lock(&CURRENT).clone();
    let file = |p: PathBuf| Seen::Ours(v, p.to_string_lossy().into_owned());
    match what {
        What::Windows => None,
        What::Scene(_) => still(),
        What::Film(p) => Some(still().unwrap_or_else(|| file(p))), // Windows has a small picture of most films
        What::Picture(p) => Some(file(p)),
    }
}

// ---------- when it rests ----------
#[derive(Debug, Clone, Default)]
struct Around { locked: bool, dark: bool, asked: Option<&'static str>, covered: bool, busy: bool, battery: bool, battery_ok: bool }

/// Why it does not move; "" when it does. A dark screen counts as locked, and a PC that works hard as covered: for the page
/// and the settings these are the same.
fn pause(a: &Around) -> &'static str {
    if a.locked || a.dark { return "locked"; }
    if let Some(why) = a.asked { return why; }
    if a.covered || a.busy { return "covered"; }
    if a.battery && !a.battery_ok { "battery" } else { "" }
}

/// Games in a window, long computations: five looks in a row above 85 %, until five in a row below 60 %.
#[derive(Default)]
struct Busy { last: Option<(u64, u64)>, run: u32, on: bool }
impl Busy {
    /// Time without and with work since the start of the PC, all processors together.
    fn feed(&mut self, idle: u64, total: u64) -> bool {
        let Some((i, t)) = self.last.replace((idle, total)) else { return self.on };
        let all = total.saturating_sub(t);
        if all == 0 { return self.on; }
        let load = 1.0 - (idle.saturating_sub(i) as f64 / all as f64).min(1.0);
        self.run = if if self.on { load < 0.60 } else { load > 0.85 } { self.run + 1 } else { 0 };
        if self.run >= 5 { (self.on, self.run) = (!self.on, 0); }
        self.on
    }
    fn look(&mut self) -> bool {
        let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
        let n = |t: FILETIME| (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64;
        if unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.is_err() { return self.on; }
        self.feed(n(idle), n(kernel) + n(user)) // the kernel's time holds the idle time
    }
}

// ---------- what to do with the window ----------
#[derive(Debug, Clone, Copy, PartialEq)]
enum Todo { Rest, Make, Put, Drop, GiveUp }

/// "The page" is whoever draws, also where that is native/wall.rs.
/// `drawn`: the page has a whole picture. `dead`: it had one and has none any more, or it no longer answers. `late`: it had all the
/// time to draw its first. `resting`: something failed, and the next try is not due yet.
struct Hand { wanted: bool, made: bool, drawn: bool, dead: bool, late: bool, there: bool, same_scale: bool, resting: bool }

/// More of it after each failure: a film from a slow drive needs its time.
const LOADS: Duration = Duration::from_secs(20);
/// Up for so long: nobody sees the window below it any more.
const SEEN: Duration = Duration::from_millis(1500);
/// Up for so long: what went wrong before is forgotten.
const STEADY: Duration = Duration::from_secs(300);

/// Asked of the page every few seconds: does a finished sheet stand there (ui/scenes/layer.js)? No answer comes from a page that has
/// crashed or hangs, and "false" from the page of Windows that says it crashed.
const QUESTION: &str = "!!document.querySelector('#stage > .layer.on')";

/// What the answers say. It counts time in which we ran: a PC that slept all night was not silent for a night. And behind a lock or
/// a dark screen Windows may hold the page up, so nothing is held against it there; what it does answer still counts.
#[derive(Debug, Default)]
struct Pulse {
    /// A question is open, and since when the last one was asked or answered.
    waiting: bool,
    since: Duration,
    silent: Duration,
    blank: Duration,
    stands: bool,
    stood: Duration,
    drawn: bool,
    /// Of the window, for `late`.
    age: Duration,
}
impl Pulse {
    const SILENT: Duration = Duration::from_secs(12);
    const BLANK: Duration = Duration::from_secs(6);
    const CALM: Duration = Duration::from_secs(5);
    /// One answer may get lost.
    const AGAIN: Duration = Duration::from_secs(4);
    /// The first sheet fades in for 800 ms. Counted here: the page may hold its own fade up while its window is hidden.
    const FADE: Duration = Duration::from_millis(900);
    /// `passed` since the last call, `dim`: locked or dark. True: ask now.
    fn step(&mut self, passed: Duration, dim: bool, answer: Option<bool>) -> bool {
        let passed = passed.min(Duration::from_millis(1500));
        let counts = if dim { Duration::ZERO } else { passed };
        self.age += counts;
        self.since += counts;
        if self.waiting { self.silent += counts; }
        if self.stands { self.stood += passed; } else if self.drawn { self.blank += counts; }
        if let Some(stands) = answer {
            (self.waiting, self.since, self.silent, self.stands) = (false, Duration::ZERO, Duration::ZERO, stands);
            if stands { self.blank = Duration::ZERO; } else { self.stood = Duration::ZERO; }
        }
        self.drawn |= self.stands && self.stood >= Self::FADE; // from here on only `dead` takes it back
        let ask = if self.waiting { self.since >= Self::AGAIN } else { !self.drawn || !self.stands || self.since >= Self::CALM };
        if ask { (self.waiting, self.since) = (true, Duration::ZERO); }
        ask
    }
    /// Light again: what was asked before may be lost, so ask at once and count anew.
    fn wake(&mut self) { (self.waiting, self.silent, self.blank, self.since) = (false, Duration::ZERO, Duration::ZERO, Self::CALM); }
    fn dead(&self) -> bool { self.silent >= Self::SILENT || self.blank >= Self::BLANK }
    /// It had all the time to draw its first sheet.
    fn late(&self, tries: u32) -> bool { self.age > LOADS + patience(tries) }
}

/// The user is back: whatever failed meanwhile is tried again at once.
fn wakes(s: Signal) -> bool { matches!(s, Signal::Locked(false) | Signal::Screen(true) | Signal::Resumed) }

fn todo(h: &Hand) -> Todo {
    if !h.wanted { return if h.made { Todo::Drop } else { Todo::Rest }; }
    if !h.made { return if h.resting { Todo::Rest } else { Todo::Make }; }
    if !h.same_scale { return Todo::Drop; } // a window in another one is not told of a new scale
    if h.dead || (!h.drawn && !h.there && h.late) { return Todo::GiveUp; }
    if h.there || !h.drawn || h.resting { Todo::Rest } else { Todo::Put }
}

/// How long to wait after so many failures.
fn patience(tries: u32) -> Duration { Duration::from_secs(1 << tries.min(9)) }

// ---------- the thread ----------
enum Msg { Look, Signal(Signal), Stumbled(u64) }

static TELL: Mutex<Option<Sender<Msg>>> = Mutex::new(None);
static ASKED: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
static STILL: Mutex<Option<(u64, Arc<Vec<u8>>)>> = Mutex::new(None);
static STILLS: AtomicU64 = AtomicU64::new(1);
/// The answer of a page to `QUESTION`, and which window it was.
static ANSWER: Mutex<Option<(i64, bool)>> = Mutex::new(None);
/// What the thread works with, and its `v`.
static CURRENT: Mutex<(What, u64)> = Mutex::new((What::Windows, 0));
/// The `v` that the page could not show, 0 for none: no window until the setting changes.
static FAILED: AtomicU64 = AtomicU64::new(0);
/// A `v`, and how often its page could not show it. Right after a sign-in the PC may only be too busy: the third time counts.
static STUMBLED: Mutex<(u64, u32)> = Mutex::new((0, 0));
fn gives_up(stumbled: &mut (u64, u32), v: u64) -> bool {
    *stumbled = if stumbled.0 == v { (v, stumbled.1 + 1) } else { (v, 1) };
    stumbled.1 >= 3
}
/// The `v` of a picture or film that only the page may be able to show.
static ONLY_PAGE: AtomicU64 = AtomicU64::new(0);
/// Our window lies on the desktop and is shown.
static UP: AtomicBool = AtomicBool::new(false);
static CLOSED: AtomicBool = AtomicBool::new(false);
static WINDOW: AtomicI64 = AtomicI64::new(0);
static NOW: Mutex<Now> = Mutex::new(Now { what: String::new(), v: 0, moving: false, why: "", rest: false, flow: 0, at: None, hour: None });
/// Counts how often the wallpaper was told to run on and come to rest again, and from which second and hour.
static FLOW: Mutex<(u64, Option<f64>, Option<f64>)> = Mutex::new((0, None, None));
/// Where the scene or film was when the clock screen came up over it.
static MOMENT: Mutex<Option<(f64, f64)>> = Mutex::new(None);

#[derive(Debug, Clone, PartialEq, Serialize)]
struct Now { what: String, v: u64, moving: bool, why: &'static str, rest: bool, flow: u64, at: Option<f64>, hour: Option<f64> }

fn tell(m: Msg) { if let Some(t) = lock(&TELL).as_ref() { let _ = t.send(m); } }

/// Never in a safe run: there nothing on the desktop may change.
pub fn start(app: &AppHandle) {
    if app.state::<AppState>().safe { return; }
    let (tx, rx) = channel();
    *lock(&TELL) = Some(tx);
    crate::native::hear(app, "settings-changed", |_| tell(Msg::Look));
    crate::native::hear(app, "look-changed", |_| tell(Msg::Look)); // a scene has a face for the night
    let app = app.clone();
    crate::background::aside(move || Engine::new(app).run(&rx));
}

/// The thread of the window may be waiting for us here, so nothing in this may wait for it. The window goes with the program.
pub fn stop() {
    CLOSED.store(true, SeqCst);
    desk::hide_soon(WINDOW.load(SeqCst));
    lock(&TELL).take(); // ends the thread
}

/// Somebody lies over the wallpaper: it does not move until the same `why` is taken back. The clock screen says "saver".
pub fn pause_for(why: &'static str, on: bool) {
    {
        let mut asked = lock(&ASKED);
        asked.retain(|w| *w != why);
        if on { asked.push(why); }
    }
    tell(Msg::Look);
}

/// Asks native/wall.rs instead, while that draws.
static SECOND: Mutex<Option<Second>> = Mutex::new(None);
/// What `ask_moment` asks of the page: [second, hour], or null.
const WHERE: &str = "window.moment?.() ?? null";
/// The clock screen begins where the wallpaper is. Asked before it is made; the answer takes a few ms.
pub fn ask_moment(app: &AppHandle) {
    if let Some(m) = &*lock(&SECOND) {
        *lock(&MOMENT) = m();
        return;
    }
    *lock(&MOMENT) = None;
    if let Some(w) = app.get_webview_window(LABEL) { let _ = w.eval_with_callback(WHERE, |a| *lock(&MOMENT) = read_moment(&a)); }
}
fn read_moment(answer: &str) -> Option<(f64, f64)> { serde_json::from_str::<(f64, f64)>(answer).ok().filter(|m| m.0.is_finite() && m.1.is_finite()) }
pub fn moment() -> Option<(f64, f64)> { *lock(&MOMENT) }

/// The lock screen goes away: the wallpaper runs on from where the scene there was, and with `wallpaper_rest` slows down to rest.
pub fn go_on(at: Option<f64>, hour: Option<f64>) {
    {
        let mut flow = lock(&FLOW);
        *flow = (flow.0 + 1, at.filter(|t| t.is_finite()), hour.filter(|h| h.is_finite()));
    }
    tell(Msg::Look);
}

struct Engine {
    app: AppHandle,
    what: What,
    around: Around,
    busy: Busy,
    ears: Option<desk::Listener>,
    /// There is a window, made for this scale. `wall`: it is not a page.
    made: Option<f64>,
    wall: Option<Wall>,
    /// What `wall` was told last.
    told: Option<Order>,
    /// The window before, when a film follows on a scene or a scene on a film: it stays until the new one is seen.
    old: Option<(i64, Option<Wall>)>,
    tries: u32,
    rests: Option<Instant>,
    /// The `v` that the colours of Mac_into_pc were last taken from.
    coloured: u64,
    pulse: Pulse,
    /// The last turn, and since when the window lies on the desktop.
    last: Instant,
    up_since: Option<Instant>,
}

impl Engine {
    fn new(app: AppHandle) -> Engine {
        Engine {
            app, what: What::Windows, around: Around::default(), busy: Busy::default(), ears: None, made: None, wall: None, told: None, old: None, tries: 0, rests: None, coloured: 0,
            pulse: Pulse::default(), last: Instant::now(), up_since: None,
        }
    }

    fn run(&mut self, rx: &Receiver<Msg>) {
        let mut msg = Some(Msg::Look);
        loop {
            // A crash in one turn must not leave the window alone.
            let turn = guard(|| self.turn(msg.take()));
            let named = !lock(&self.app.state::<AppState>().settings).wallpaper.is_empty();
            let wait = match turn {
                _ if !named && self.made.is_none() => Duration::from_secs(3600),
                Some(true) => Duration::from_millis(200), // the page is on its way
                _ if self.what == What::Windows => Duration::from_secs(10), // its file may come back: a stick, a network drive
                _ => Duration::from_secs(1),
            };
            msg = match rx.recv_timeout(wait) {
                Ok(m) => Some(m),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            };
        }
    }

    /// True when it should look again soon.
    fn turn(&mut self, msg: Option<Msg>) -> bool {
        if let Some(Msg::Stumbled(of)) = msg {
            let v = lock(&NOW).v;
            if of == v { // not a late word about the one before
                self.leave();
                self.failed("the page could not show the wallpaper, so it starts anew");
            }
        }
        if let Some(Msg::Signal(s)) = msg {
            match s {
                Signal::Locked(on) => {
                    if self.around.locked && !on { go_on(None, None); }
                    self.around.locked = on;
                }
                Signal::Screen(on) => self.around.dark = !on,
                _ => {}
            }
            if wakes(s) { self.pulse.wake(); }
            if wakes(s) || matches!(s, Signal::Explorer | Signal::Display) {
                (self.tries, self.rests) = (0, None);
                if let Some(w) = &self.wall { w.again(); }
            }
        }
        if CLOSED.load(SeqCst) { return false; }
        // A new file: what is there stays until somebody has looked for it.
        let what = What::now(&self.app).unwrap_or_else(|| self.what.clone());
        let mut v = lock(&NOW).v;
        if what != self.what {
            // From scene to scene the old colours stay until the page hands the new picture.
            if !matches!((&what, &self.what), (What::Scene(_), What::Scene(_))) { *lock(&STILL) = None; }
            self.what = what;
            v += 1;
            (self.tries, self.rests) = (0, None);
            *lock(&CURRENT) = (self.what.clone(), v);
            let mut flow = lock(&FLOW);
            (flow.1, flow.2) = (None, None); // that was in the old one
        }
        self.listen();
        self.publish(v);
        self.change_hands(v);
        self.tell_wall();
        self.feel();
        let todo = todo(&self.hand());
        match todo {
            Todo::Rest => {}
            Todo::Drop => self.leave(),
            Todo::Make => {
                if let Err(e) = self.make() { self.failed(&e); }
            }
            Todo::GiveUp => {
                self.leave();
                self.failed("the page of the wallpaper is gone or draws nothing, so it starts anew");
            }
            Todo::Put => {
                if desk::put_behind_icons(WINDOW.load(SeqCst)) {
                    self.rests = None; // the failures are forgotten later: a page that dies again and again must not come at once each time
                } else {
                    self.failed("the wallpaper could not be put behind the icons");
                    if self.tries > 3 { self.leave(); } // it takes memory, and this desktop may never be one we know
                }
            }
        }
        let up = self.made.is_some() && desk::still_there(WINDOW.load(SeqCst)) && self.apart();
        if !up {
            self.up_since = None;
        } else if self.up_since.get_or_insert_with(Instant::now).elapsed() > STEADY {
            self.tries = 0;
            *lock(&STUMBLED) = (0, 0);
        }
        if up && self.up_since.is_some_and(|t| t.elapsed() > SEEN) { self.drop_old(); }
        let stands = up || self.old.is_some();
        if UP.swap(stands, SeqCst) != stands || (stands && v != self.coloured) {
            self.coloured = v;
            look::refresh_wallpaper(&self.app);
        }
        matches!(todo, Todo::Drop | Todo::Make) || (self.made.is_some() && !up && self.rests.is_none())
    }

    /// Nothing of ours may ever wait for Explorer. False: it had to go for that.
    fn apart(&mut self) -> bool {
        match desk::keep_apart(WINDOW.load(SeqCst)) {
            Ok(joined) => {
                if joined { log("the wallpaper was joined with Explorer again, and is parted now"); }
                true
            }
            Err(e) => {
                self.leave();
                self.failed(&format!("the wallpaper cannot be parted from Explorer: {e}"));
                false
            }
        }
    }

    /// None: the page draws. What native/wall.rs draws, and how it shall look and move.
    fn order(&self, v: u64) -> Option<Order> {
        let art = self.what.art().filter(|_| native::on() && ONLY_PAGE.load(SeqCst) != v)?;
        let st = self.app.state::<AppState>();
        let theme = lock(&st.settings).theme;
        let dark = match theme { Theme::Auto => lock(&st.look).dark, t => t == Theme::Dark };
        let (now, mut moves) = (lock(&NOW).clone(), windows::core::BOOL(1));
        let _ = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut moves).cast()), Default::default()) };
        Some(Order { art, v, dark, says: Says { moving: now.moving, why: now.why, rest: now.rest, flow: now.flow, at: now.at, hour: now.hour, calm: !moves.as_bool() } })
    }
    /// A film follows on a scene, or a scene on a film: the other window is made, and the one that is there waits below it.
    fn change_hands(&mut self, v: u64) {
        if self.made.is_none() || self.what == What::Windows || self.order(v).is_some() == self.wall.is_some() { return; }
        self.drop_old();
        *lock(&SECOND) = None;
        self.old = Some((WINDOW.swap(0, SeqCst), self.wall.take()));
        (self.made, self.told, self.rests) = (None, None, None);
    }
    fn tell_wall(&mut self) {
        let v = lock(&NOW).v; // on a line of its own: `order` takes the same lock
        let Some(new) = self.order(v) else { return };
        let Some(w) = &self.wall else { return };
        if self.told.as_ref() == Some(&new) { return; }
        w.tell(new.clone());
        self.told = Some(new);
    }

    /// Asks the page how it is.
    fn feel(&mut self) {
        let passed = std::mem::replace(&mut self.last, Instant::now()).elapsed();
        if self.made.is_none() { return; }
        let window = WINDOW.load(SeqCst);
        let answer = lock(&ANSWER).take().filter(|a| a.0 == window).map(|a| a.1);
        let asks = self.pulse.step(passed, self.around.locked || self.around.dark, answer);
        if let Some(w) = &self.wall {
            self.pulse.drawn |= answer == Some(true); // it comes up by itself once it is shown
            if asks { w.ask(move |stands| *lock(&ANSWER) = Some((window, stands))); }
        } else if asks {
            let Some(w) = self.app.get_webview_window(LABEL) else { return };
            let _ = w.eval_with_callback(QUESTION, move |a| *lock(&ANSWER) = Some((window, a == "true")));
        }
    }

    fn hand(&self) -> Hand {
        let (wanted, made) = (self.what != What::Windows && FAILED.load(SeqCst) != lock(&NOW).v, self.made.is_some() && alive(WINDOW.load(SeqCst)));
        Hand {
            wanted,
            made: if wanted { made } else { self.made.is_some() || self.old.is_some() }, // a dead one still has to be cleared away
            drawn: self.pulse.drawn,
            dead: self.pulse.dead(),
            late: self.pulse.late(self.tries),
            there: made && desk::still_there(WINDOW.load(SeqCst)),
            same_scale: self.wall.is_some() || self.made.is_none_or(|k| k == vt_win::primary_monitor().1), // ours counts in pixels
            resting: self.rests.is_some_and(|t| t > Instant::now()),
        }
    }

    fn failed(&mut self, why: &str) {
        log(why);
        self.tries += 1;
        self.rests = Some(Instant::now() + patience(self.tries));
    }

    /// Only while there is a wallpaper of ours does anybody need to know.
    fn listen(&mut self) {
        if self.what == What::Windows {
            self.ears = None;
            (self.around.locked, self.around.dark) = (false, false);
        } else if self.ears.is_none() {
            match desk::listen(|s| tell(Msg::Signal(s))) {
                Ok(l) => self.ears = Some(l),
                Err(e) => log(&e),
            }
        }
    }

    fn publish(&mut self, v: u64) {
        let on = self.what != What::Windows;
        if on {
            self.around.asked = lock(&ASKED).last().copied();
            self.around.covered = desk::covered() || (background::front_on_primary() && vt_win::fullscreen_in_front());
            self.around.busy = self.busy.look();
            self.around.battery = desk::on_battery();
            self.around.battery_ok = lock(&self.app.state::<AppState>().settings).wallpaper_battery;
        }
        let why = if on { pause(&self.around) } else { "" };
        let (flow, at, hour) = *lock(&FLOW);
        let rest = lock(&self.app.state::<AppState>().settings).wallpaper_rest;
        let new = Now { what: self.what.word(), v, moving: on && why.is_empty() && FAILED.load(SeqCst) != v, why, rest, flow, at, hour };
        let changed = { let mut now = lock(&NOW); let changed = *now != new; *now = new.clone(); changed };
        if changed { let _ = self.app.emit("wallpaper-changed", &new); }
    }

    fn make(&mut self) -> Result<(), String> {
        self.clear(); // one that Explorer took with it may still have its name
        let v = lock(&NOW).v; // as in `tell_wall`
        if let Some(first) = self.order(v) { return self.make_wall(first); }
        if self.old.as_ref().is_some_and(|o| o.1.is_none()) { self.drop_old(); }
        let _page = native::browser::making();
        if self.app.get_webview_window(LABEL).is_some() { return Err("the old window of the wallpaper is still there".into()); }
        self.pulse = Pulse::default();
        let (m, scale) = vt_win::primary_monitor();
        let w = WebviewWindowBuilder::new(&self.app, LABEL, WebviewUrl::App("wallpaper.html".into()))
            .title("Mac_into_pc wallpaper")
            .inner_size(m.w as f64 / scale, m.h as f64 / scale)
            .decorations(false)
            .skip_taskbar(true)
            .resizable(false)
            .maximizable(false)
            .minimizable(false)
            .shadow(false)
            .transparent(true) // the page is see-through until its first picture stands
            .background_color(tauri::window::Color(0, 0, 0, 0))
            .focusable(false)
            .focused(false)
            .visible(false) // desk shows it; Tauri must not, it would give the window its old styles back
            .data_directory(self.app.state::<AppState>().dir.join("webview"))
            .additional_browser_args(windows_ui::BROWSER)
            .disable_drag_drop_handler() // files dropped on the desktop are for the desktop
            .browser_accelerator_keys(false)
            .general_autofill_enabled(false)
            .on_navigation(windows_ui::allowed)
            .on_new_window(|_, _| NewWindowResponse::Deny)
            .build()
            .map_err(|e| format!("the window of the wallpaper did not open: {e}"))?;
        let h = windows_ui::hwnd(&w).ok_or("the window of the wallpaper has no handle")?;
        self.has(h, scale);
        Ok(())
    }
    fn has(&mut self, h: HWND, scale: f64) {
        windows_ui::attribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND);
        windows_ui::attribute(h, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE);
        WINDOW.store(h.0 as i64, SeqCst);
        native::register(LABEL, h.0 as isize);
        self.made = Some(scale);
    }

    fn make_wall(&mut self, first: Order) -> Result<(), String> {
        self.pulse = Pulse::default();
        let (m, scale) = vt_win::primary_monitor();
        let app = self.app.clone();
        let w = Wall::open(m, first.clone(), move |heard| match heard {
            Heard::Still(v, jpeg) => {
                let app = app.clone();
                crate::background::aside(move || guard(|| take_still(&app, jpeg, Some(v)))); // the colours take a while
            }
            Heard::Failed(v) => {
                let app = app.clone();
                background::aside(move || {
                    // A file that is gone needs no browser: once somebody has looked for it the picture of Windows is there again.
                    let gone = film(&app).filter(|p| !guard(|| p.is_file()).unwrap_or(false));
                    if let Some(p) = gone { return look_for(p); }
                    log("this wallpaper is left to the browser");
                    ONLY_PAGE.store(v, SeqCst);
                    tell(Msg::Look);
                });
            }
        })?;
        self.has(HWND(w.hwnd() as _), scale);
        *lock(&SECOND) = Some(w.second());
        (self.wall, self.told) = (Some(w), Some(first));
        Ok(())
    }

    /// Off the desktop, then away. Also one that still waits below.
    fn leave(&mut self) {
        self.clear();
        self.drop_old();
    }
    fn drop_old(&mut self) {
        let Some((h, wall)) = self.old.take() else { return };
        desk::take_out(h);
        match wall { Some(w) => w.close(), None => self.close_page() }
    }
    fn clear(&mut self) {
        self.made = None;
        *lock(&SECOND) = None;
        native::register(LABEL, 0);
        desk::take_out(WINDOW.swap(0, SeqCst));
        self.told = None;
        if let Some(w) = self.wall.take() { return w.close(); }
        if self.old.as_ref().is_none_or(|o| o.1.is_some()) { self.close_page(); }
    }
    fn close_page(&self) {
        let Some(w) = self.app.get_webview_window(LABEL) else { return };
        let _ = w.destroy();
        let until = Instant::now() + Duration::from_secs(2);
        while self.app.get_webview_window(LABEL).is_some() && Instant::now() < until && !CLOSED.load(SeqCst) { std::thread::sleep(Duration::from_millis(20)); }
    }
}

fn alive(hwnd: i64) -> bool { hwnd != 0 && unsafe { IsWindow(Some(HWND(hwnd as _))) }.as_bool() }

// ---------- commands ----------
/// { what: "" | "scene:<name>" | "film" | "picture", v, moving: bool, why: "" | "battery" | "covered" | "locked" | "saver" }. Also sent as `wallpaper-changed`.
/// And { rest: bool (it moves only for 3 s after `flow` changed), flow: number, at, hour: jump there first, or null }.
#[tauri::command]
pub async fn wallpaper_state(app: AppHandle) -> Result<Value, String> {
    run(move || {
        let mut now = lock(&NOW).clone();
        let st = app.state::<AppState>();
        if st.safe { // nobody keeps it up to date there
            let setting = lock(&st.settings).wallpaper.clone();
            now.what = What::read(&setting, Path::is_file).word();
        }
        serde_json::to_value(now).map_err(|e| state::plain(e.to_string(), "The wallpaper did not answer. Try again."))
    })
    .await
}

/// Is this about the wallpaper of now? `v`: of the state that the page worked from. A page that does not say so means the one of now.
fn of_now(v: Option<u64>, now: u64) -> bool { v.is_none_or(|v| v == now) }

/// The page of the wallpaper hands a small picture of what it draws, `png` or JPEG: the rest of Mac_into_pc takes its colours from it.
#[tauri::command]
pub async fn wallpaper_still(app: AppHandle, window: WebviewWindow, png: String, v: Option<u64>) -> Result<(), String> {
    if window.label() != LABEL { return Err("Only the wallpaper itself may do this.".into()); }
    run(move || {
        take_still(&app, still(&png).ok_or("That picture could not be read.")?, v);
        Ok(())
    })
    .await
}
fn take_still(app: &AppHandle, picture: Vec<u8>, v: Option<u64>) {
    if !of_now(v, lock(&NOW).v) { return; }
    *lock(&STILL) = Some((STILLS.fetch_add(1, SeqCst), Arc::new(picture)));
    if UP.load(SeqCst) { look::refresh_wallpaper(app); }
}

/// The page of the wallpaper cannot show what the setting names, a film it cannot play for example. The picture of Windows is there
/// again until the user chooses something else. What it says about an older one comes too late to matter.
#[tauri::command]
pub async fn wallpaper_failed(window: WebviewWindow, why: String, v: Option<u64>) -> Result<(), String> {
    if window.label() != LABEL { return Err("Only the wallpaper itself may do this.".into()); }
    let (last, of) = {
        let now = lock(&NOW); // held, so that the wallpaper does not change in between
        if !of_now(v, now.v) { return Ok(()); }
        let last = gives_up(&mut lock(&STUMBLED), now.v);
        if last { FAILED.store(now.v, SeqCst); }
        (last, now.v)
    };
    log(&format!("wallpaper: {}", why.chars().take(120).collect::<String>()));
    tell(if last { Msg::Look } else { Msg::Stumbled(of) });
    Ok(())
}

/// A PNG or JPEG of a sensible size, with or without the "data:" in front of it that a canvas writes.
fn still(text: &str) -> Option<Vec<u8>> {
    if text.len() > 8 << 20 { return None; }
    let picture = base64(if text.starts_with("data:image/") { text.split_once(";base64,")?.1 } else { text })?;
    let reader = image::ImageReader::new(std::io::Cursor::new(&picture)).with_guessed_format().ok()?;
    if !matches!(reader.format(), Some(image::ImageFormat::Png | image::ImageFormat::Jpeg)) { return None; }
    let (w, h) = reader.into_dimensions().ok()?;
    ((8..=2560).contains(&w) && (8..=2560).contains(&h)).then_some(picture)
}

fn base64(text: &str) -> Option<Vec<u8>> {
    let text = text.trim_end_matches('=').as_bytes();
    if text.len() % 4 == 1 { return None; }
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    for four in text.chunks(4) {
        let mut n = 0u32;
        for i in 0..4 {
            let six = match four.get(i) {
                None => 0,
                Some(c @ b'A'..=b'Z') => c - b'A',
                Some(c @ b'a'..=b'z') => c - b'a' + 26,
                Some(c @ b'0'..=b'9') => c - b'0' + 52,
                Some(b'+') => 62,
                Some(b'/') => 63,
                Some(_) => return None,
            };
            n = n << 6 | six as u32;
        }
        out.extend(&n.to_be_bytes()[1..four.len()]);
    }
    Some(out)
}

// ---------- the dialog ----------
/// The Windows dialog for one file. `kind`: picture | film | both | folder. None when the user cancelled.
#[tauri::command]
pub async fn pick_file(app: AppHandle, kind: String) -> Result<Option<String>, String> {
    static OPEN: Mutex<()> = Mutex::new(());
    run(move || {
        let ask = Ask::new(&kind).ok_or("There is no such kind of file.")?;
        let _one = OPEN.try_lock().map_err(|_| "Another window that asks for a file is still open.".to_string())?;
        let owner = app.get_webview_window("settings").filter(|w| w.is_visible().unwrap_or(false));
        let owner = owner.as_ref().and_then(windows_ui::hwnd).map_or(0, |h| h.0 as isize);
        // A thread of its own: the dialog wants COM in its own way, and the threads we have here belong to others.
        const SORRY: &str = "That window did not open. Try again.";
        let made = std::thread::Builder::new().spawn(move || pick(&ask, owner)).map_err(|e| state::plain(e.to_string(), SORRY))?;
        made.join().unwrap_or_else(|_| Err(SORRY.into()))
    })
    .await
}

/// Title, patterns with their names, and whether a folder is wanted.
#[derive(Debug, PartialEq)]
struct Ask { title: &'static str, kinds: Vec<(&'static str, String)>, folder: bool, films: bool }
impl Ask {
    fn new(kind: &str) -> Option<Ask> {
        let list = |ends: &[&str]| ends.iter().map(|e| format!("*.{e}")).collect::<Vec<_>>().join(";");
        let (films, pictures) = (list(&FILMS), list(&PICTURES));
        Some(match kind {
            "picture" => Ask { title: "Choose a Picture", kinds: vec![("Pictures", pictures)], folder: false, films: false },
            "film" => Ask { title: "Choose a Film", kinds: vec![("Films", films)], folder: false, films: true },
            "both" => Ask {
                title: "Choose a Picture or a Film",
                kinds: vec![("Pictures and films", format!("{pictures};{films}")), ("Pictures", pictures), ("Films", films)],
                folder: false,
                films: false,
            },
            "folder" => Ask { title: "Choose a Folder", kinds: Vec::new(), folder: true, films: false },
            _ => return None,
        })
    }
}

fn pick(ask: &Ask, owner: isize) -> Result<Option<String>, String> {
    let failed = |e: windows::core::Error| state::plain(e.to_string(), "That window did not open. Try again.");
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().map_err(failed)?;
        let answer = (|| {
            let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            let how = FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR;
            dialog.SetOptions(how | if ask.folder { FOS_PICKFOLDERS } else { FOS_FILEMUSTEXIST })?;
            dialog.SetTitle(PCWSTR(wide(ask.title).as_ptr()))?;
            dialog.SetOkButtonLabel(w!("Choose"))?;
            let text: Vec<_> = ask.kinds.iter().map(|(name, ends)| (wide(name), wide(ends))).collect();
            let kinds: Vec<_> = text.iter().map(|(n, e)| COMDLG_FILTERSPEC { pszName: PCWSTR(n.as_ptr()), pszSpec: PCWSTR(e.as_ptr()) }).collect();
            if !kinds.is_empty() { dialog.SetFileTypes(&kinds)?; }
            // Where it opens the first time; later Windows remembers the last folder.
            let home = if ask.films { &FOLDERID_Videos } else { &FOLDERID_Pictures };
            if let Ok(folder) = SHGetKnownFolderItem::<IShellItem>(home, KF_FLAG_DEFAULT, None) { let _ = dialog.SetDefaultFolder(&folder); }
            let owner = (owner != 0).then_some(HWND(owner as _));
            match dialog.Show(owner) {
                Err(e) if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) => return Ok(None),
                shown => shown?,
            }
            let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = name.to_string();
            CoTaskMemFree(Some(name.0.cast()));
            Ok(path.ok())
        })();
        CoUninitialize(); // everything of COM was dropped inside
        answer.map_err(failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wallpaper_gets_three_tries_and_a_new_one_gets_them_anew() {
        let mut s = (0, 0);
        assert_eq!([7, 7, 7, 7].map(|v| gives_up(&mut s, v)), [false, false, true, true]);
        assert_eq!([8, 8, 8].map(|v| gives_up(&mut s, v)), [false, false, true]);
    }

    #[test]
    fn the_moment_of_the_page() {
        assert_eq!(read_moment("[12.5,9]"), Some((12.5, 9.0)));
        for bad in ["null", "", "[1]", "[null,2]", "{}", "[1,2,3]"] { assert_eq!(read_moment(bad), None, "{bad}"); }
        let before = lock(&FLOW).0;
        go_on(Some(f64::NAN), Some(3.0));
        assert_eq!(*lock(&FLOW), (before + 1, None, Some(3.0)));
    }

    #[test]
    fn only_scenes_and_files_that_we_can_show() {
        let read = |s: &str| What::read(s, |p| !p.to_string_lossy().contains("gone"));
        assert_eq!(read(""), What::Windows);
        assert_eq!(read("scene:dunes"), What::Scene("dunes".into()));
        for bad in ["scene:", "scene:../x", "scene:a b", "dunes", "film.mp4", "C:\\gone.mp4", "C:\\a.html", "C:\\a.svg", "C:\\a", "C:\\a.exe"] {
            assert_eq!(read(bad), What::Windows, "{bad}");
        }
        assert_eq!(read("C:\\Films\\Sea.MP4"), What::Film("C:\\Films\\Sea.MP4".into()));
        assert_eq!(read("C:\\a.jpeg"), What::Picture("C:\\a.jpeg".into()));
        assert_eq!([read("scene:bay").word(), read("C:\\a.webm").word(), read("C:\\a.png").word(), read("").word()], ["scene:bay", "film", "picture", ""]);
    }

    #[test]
    fn scenes_pictures_and_films_are_all_ours() {
        let art = |s: &str| What::read(s, |_| true).art();
        assert_eq!(art("scene:bay"), Some(Art::Scene("bay".into())));
        for p in ["C:\\a.PNG", "C:\\a.GIF", "C:\\a.webp"] { assert_eq!(art(p), Some(Art::Picture(p.into()))); }
        for ext in FILMS { let p = format!("C:\\a.{ext}"); assert_eq!(art(&p), Some(Art::Film(p.into()))); }
        assert_eq!(art(""), None);
    }

    #[test]
    fn when_it_rests() {
        let a = Around::default();
        assert_eq!(pause(&a), "");
        assert_eq!(pause(&Around { battery: true, ..a.clone() }), "battery");
        assert_eq!(pause(&Around { battery: true, battery_ok: true, ..a.clone() }), "");
        assert_eq!(pause(&Around { battery: true, covered: true, ..a.clone() }), "covered");
        assert_eq!(pause(&Around { busy: true, ..a.clone() }), "covered");
        assert_eq!(pause(&Around { covered: true, asked: Some("saver"), ..a.clone() }), "saver");
        assert_eq!(pause(&Around { asked: Some("saver"), locked: true, ..a.clone() }), "locked");
        assert_eq!(pause(&Around { dark: true, ..a }), "locked");
    }

    #[test]
    fn a_short_burst_of_work_is_no_game() {
        let mut b = Busy::default();
        let (mut idle, mut total) = (0, 0);
        let mut look = |load: u64| { idle += 100 - load; total += 100; b.feed(idle, total) };
        assert!(!look(99), "the first look has nothing to compare with");
        for load in [99, 99, 99, 99, 20, 99, 99, 99, 99] { assert!(!look(load)); }
        assert!(look(99));
        for load in [70, 50, 50, 50, 50, 70, 50, 50, 50, 50] { assert!(look(load), "calm for a moment only"); }
        assert!(!look(50));
        assert!(!b.feed(0, 0), "no time has passed");
    }

    #[test]
    fn the_window_is_made_shown_made_anew_and_dropped() {
        let h = || Hand { wanted: true, made: true, drawn: true, dead: false, late: false, there: true, same_scale: true, resting: false };
        assert_eq!(todo(&Hand { wanted: false, made: false, ..h() }), Todo::Rest, "off: no window at all");
        assert_eq!(todo(&Hand { made: false, there: false, ..h() }), Todo::Make, "at the start, and after Explorer took it away");
        assert_eq!(todo(&Hand { made: false, resting: true, ..h() }), Todo::Rest);
        assert_eq!(todo(&Hand { drawn: false, there: false, ..h() }), Todo::Rest, "never shown before its first picture");
        assert_eq!(todo(&Hand { drawn: false, late: true, there: false, ..h() }), Todo::GiveUp, "however long that takes");
        assert_eq!(todo(&Hand { there: false, ..h() }), Todo::Put);
        assert_eq!(todo(&Hand { there: false, late: true, ..h() }), Todo::Put, "late counts only for the first picture");
        assert_eq!(todo(&Hand { there: false, resting: true, ..h() }), Todo::Rest);
        assert_eq!(todo(&h()), Todo::Rest);
        assert_eq!(todo(&Hand { dead: true, ..h() }), Todo::GiveUp, "off the desktop at once");
        assert_eq!(todo(&Hand { dead: true, drawn: false, there: false, ..h() }), Todo::GiveUp);
        assert_eq!(todo(&Hand { same_scale: false, ..h() }), Todo::Drop);
        assert_eq!(todo(&Hand { wanted: false, ..h() }), Todo::Drop);
        assert!(patience(1) < patience(3) && patience(99) == patience(9));
    }

    const SEC: Duration = Duration::from_secs(1);
    /// One turn of a page that answers every question in time.
    fn answers(p: &mut Pulse, dim: bool, stands: bool) -> bool { let a = p.waiting.then_some(stands); p.step(SEC, dim, a) }
    fn up() -> Pulse {
        let mut p = Pulse::default();
        assert!(p.step(SEC, false, None) && !p.step(SEC, false, None), "one question at a time");
        p.step(SEC, false, Some(true));
        assert!(!p.drawn, "the sheet is only just there");
        p.step(SEC, false, Some(true));
        assert!(p.drawn && !p.dead());
        p
    }

    #[test]
    fn a_page_that_dies_is_noticed() {
        let mut p = up();
        let asked = (0..30).filter(|_| { let ask = answers(&mut p, false, true); assert!(p.drawn && !p.dead()); ask }).count();
        assert!((4..=7).contains(&asked), "asked now and then, not all the time: {asked}");

        let mut p = up();
        let silent = (1..60).find(|_| { p.step(SEC, false, None); p.dead() });
        assert!(silent.is_some_and(|s| (12..=20).contains(&s)), "crashed, no answer: {silent:?}");

        let mut p = up();
        let blank = (1..60).find(|_| { answers(&mut p, false, false); p.dead() });
        assert!(blank.is_some_and(|s| (6..=16).contains(&s)), "another page in its place: {blank:?}");

        let mut p = Pulse::default();
        let late = (1..100).find(|_| { answers(&mut p, false, false); assert!(!p.dead() && !p.drawn, "still loading"); p.late(0) });
        assert!(late.is_some_and(|s| (20..=24).contains(&s)), "it never draws: {late:?}");
    }

    #[test]
    fn one_lost_answer_is_asked_for_again() {
        let mut p = up();
        while !answers(&mut p, false, true) {}
        // This one gets no answer. The next one does.
        let again = (1..12).find(|_| { let ask = p.step(SEC, false, None); assert!(!p.dead()); ask });
        assert_eq!(again, Some(4));
        assert!(p.silent > Duration::ZERO, "asking again does not count as an answer");
        for _ in 0..60 { answers(&mut p, false, true); assert!(!p.dead()); }
        assert_eq!(p.silent, Duration::ZERO);
    }

    #[test]
    fn a_lock_or_a_dark_screen_is_not_held_against_the_page() {
        // Made while locked, and it answers: ready before anybody is back, however long that takes.
        let mut p = Pulse::default();
        for s in 0..8 * 3600 { answers(&mut p, true, true); assert!(!p.dead() && !p.late(0) && (p.drawn || s < 4)); }
        p.wake();
        assert!(p.drawn && answers(&mut p, false, true) && !p.dead(), "there at once, and asked at once");

        // Made while locked, and Windows holds it up until the user is back.
        let mut p = Pulse::default();
        for _ in 0..8 * 3600 { p.step(SEC, true, None); assert!(!p.dead() && !p.late(0)); }
        p.wake();
        assert!(p.step(SEC, false, None), "the old question may be lost");
        for _ in 0..2 { answers(&mut p, false, true); }
        assert!(p.drawn && !p.dead());

        let mut p = up();
        while !p.waiting { p.step(SEC, false, None); }
        p.step(Duration::from_secs(30_000), false, None);
        assert!(!p.dead(), "the PC slept");

        for s in [Signal::Locked(false), Signal::Screen(true), Signal::Resumed] { assert!(wakes(s), "{s:?}"); }
        for s in [Signal::Locked(true), Signal::Screen(false), Signal::Power, Signal::Theme] { assert!(!wakes(s), "{s:?}"); }
    }

    #[test]
    fn what_comes_too_late_does_not_count() { assert!(of_now(Some(3), 3) && of_now(None, 3) && !of_now(Some(2), 3)); }

    #[test]
    fn a_file_is_looked_for_without_waiting() {
        let here = std::env::temp_dir().join(format!("mac_into_pc-test-{}-wall.png", std::process::id()));
        std::fs::write(&here, b"x").unwrap();
        for (path, there) in [(here.clone(), true), (here.with_extension("gone.png"), false)] {
            look_for(path.clone());
            let until = Instant::now() + Duration::from_secs(5);
            while lock(&FOUND).as_ref().is_none_or(|f| f.0 != path) && Instant::now() < until { std::thread::sleep(Duration::from_millis(5)); }
            assert_eq!(lock(&FOUND).as_ref().map(|f| (f.0.clone(), f.1)), Some((path, there)));
        }
        let _ = std::fs::remove_file(here);
    }

    #[test]
    fn the_picture_of_the_page() {
        assert_eq!(base64("SGVsbG8=").as_deref(), Some(&b"Hello"[..]));
        assert_eq!(base64("SGVsbG8h").as_deref(), Some(&b"Hello!"[..]));
        assert_eq!(base64("/+8=").as_deref(), Some(&[0xFF, 0xEF][..]));
        assert_eq!((base64("A"), base64("SG VsbG8="), base64("")), (None, None, Some(vec![])));
        // One by one black pixel: a real PNG, but no picture of a wallpaper.
        let dot = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";
        assert!(base64(dot).is_some() && still(dot).is_none() && still("SGVsbG8=").is_none());
        const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let text = |data: &[u8]| -> String {
            data.chunks(3).flat_map(|c| {
                let n = c.iter().chain([0, 0].iter()).take(3).fold(0u32, |n, b| n << 8 | *b as u32);
                (0..4).map(move |i| if i <= c.len() { LETTERS[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' })
            }).collect()
        };
        for (format, name) in [(image::ImageFormat::Png, "png"), (image::ImageFormat::Jpeg, "jpeg")] {
            let mut file = std::io::Cursor::new(Vec::new());
            image::RgbImage::from_pixel(30, 30, image::Rgb([9, 9, 9])).write_to(&mut file, format).unwrap();
            let (file, text) = (file.get_ref(), text(file.get_ref()));
            assert_eq!(still(&text).as_ref(), Some(file), "{name}");
            assert_eq!(still(&format!("data:image/{name};base64,{text}")).as_ref(), Some(file), "{name}");
        }
    }

    #[test]
    fn the_dialog_asks_for_what_is_wanted() {
        assert_eq!(Ask::new("anything"), None);
        let both = Ask::new("both").unwrap();
        assert!(both.kinds.len() == 3 && both.kinds[0].1.contains("*.jpg;") && both.kinds[0].1.contains("*.mp4;"));
        assert!(!Ask::new("picture").unwrap().kinds[0].1.contains("mp4"));
        assert!(Ask::new("folder").is_some_and(|a| a.folder && a.kinds.is_empty()));
    }
}
