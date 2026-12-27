//! Our own icons on the desktop, while the setting `desktop` is on: a see-through window over the whole primary monitor, right above
//! the wallpaper (vt_win::deskicons). The page draws them and knows the rules; here is what it cannot do itself.
//!
//! One thread looks after the window and sleeps while nothing changes. The icons of Windows are hidden only once the page has drawn
//! its own, and they are back as soon as ours are not to be seen.
//!
//! The widgets are on the same page. While they are edited the window is lifted over the programs, and nothing here may lay it down
//! before that has ended.
//!
//! When we draw the desktop ourselves (native/desk.rs) the window is ours, and the page only comes over it for the time of editing (`Guest`).
use crate::{background, commands::{self, run}, finder, native::{self, desk::{self as own, Why}}, lights::Switch, settings::{self, DockHide}, state::{self, lock, log, AppState}, widgets, windows_ui};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    ffi::c_void,
    io::Write,
    os::windows::fs::MetadataExt,
    path::Path,
    sync::{atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, Ordering::SeqCst}, mpsc::{self, Receiver, RecvTimeoutError, Sender}, Arc, LazyLock, Mutex},
    time::{Duration, Instant},
};
use tauri::{webview::{NewWindowResponse, PlatformWebview}, AppHandle, DragDropEvent, Emitter, Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
use vt_files::{folder::{self, Watch}, ops::{self, What}};
use vt_win::{desk::{self, Signal}, deskicons::{self, Hidden, Icons, Shows}};
use windows::core::{w, IUnknown, Interface, GUID, HRESULT};
use windows::Win32::Foundation::{E_NOINTERFACE, E_POINTER, S_OK, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND};
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_LBUTTON, VK_RBUTTON, VK_SHIFT};
use windows::Win32::UI::Shell::{DefSubclassProc, FOLDERID_Desktop, FOLDERID_Profile, FOLDERID_PublicDesktop, SHGetKnownFolderPath, SetWindowSubclass, KF_FLAG_DONT_VERIFY};
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetClassNameW, GetCursorPos, GetForegroundWindow, GetWindow, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, PostMessageW, RegisterWindowMessageW,
    PeekMessageW, WindowFromPoint, GA_ROOT, GW_OWNER, MSG, PM_NOREMOVE,
};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};

const LABEL: &str = "desktop";

/// Where an icon stands: column from the right edge, row from the top.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Spot { pub path: String, pub col: u32, pub row: u32 }
/// An icon that is no file of the desktop: "computer", "home", "network" or "trash".
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct System { pub kind: &'static str, pub path: String, pub name: String }
/// `folders`: the desktop of the user and the one of all users. `system`, `hidden`: what Windows shows there besides, and whether
/// hidden files show. `top`, `bottom`: css px that the menu bar and the dock take. `icons`: false when "Show desktop icons" of Windows
/// is switched off; then there are only widgets.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct State { pub folders: Vec<String>, pub system: Vec<System>, pub hidden: bool, pub spots: Vec<Spot>, pub sort: String, pub icon: u32, pub top: f64, pub bottom: f64, pub icons: bool }

// ---------- what is kept: desktop.json in the data folder ----------
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
struct Kept { spots: Vec<Spot>, sort: String, icon: u32 }
impl Default for Kept {
    fn default() -> Kept { Kept { spots: Vec::new(), sort: "none".into(), icon: 64 } }
}
const SORTS: [&str; 6] = ["none", "name", "kind", "modified", "created", "size"];
impl Kept {
    /// One place for each path, and no more than anybody has.
    fn clean(mut self) -> Kept {
        let mut seen = HashSet::new();
        self.spots.retain(|s| !s.path.is_empty() && s.col < 500 && s.row < 500 && seen.insert(s.path.to_lowercase()));
        self.spots.truncate(5000);
        if !SORTS.contains(&self.sort.as_str()) { self.sort = "none".into(); }
        self.icon = self.icon.clamp(32, 128);
        self
    }
    fn read(dir: &Path) -> Kept { std::fs::read(dir.join("desktop.json")).ok().and_then(|b| serde_json::from_slice::<Kept>(&b).ok()).unwrap_or_default().clean() }
    fn write(&self, dir: &Path) -> Result<(), String> {
        let go = || -> std::io::Result<()> {
            let temp = dir.join("desktop.json.tmp");
            let mut f = std::fs::File::create(&temp)?;
            f.write_all(&serde_json::to_vec_pretty(self)?)?;
            f.sync_all()?;
            drop(f);
            std::fs::rename(&temp, dir.join("desktop.json"))
        };
        go().map_err(|e| state::plain(e.to_string(), "The places of the icons could not be saved."))
    }
}
static KEPT: Mutex<Option<Kept>> = Mutex::new(None);

fn known(id: &GUID) -> Option<String> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY, None).ok()?;
        let path = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        path.filter(|p| !p.is_empty())
    }
}
fn folders() -> Vec<String> { [&FOLDERID_Desktop, &FOLDERID_PublicDesktop].into_iter().filter_map(known).collect() }

/// `home`: the folder of the user. The Trash has its place in the dock, so here only when it is not there.
fn system(s: Shows, home: Option<String>, dock_bin: bool) -> Vec<System> {
    let at = |kind, path: &str, name: &str| System { kind, path: path.into(), name: name.into() };
    let mut all = Vec::new();
    if s.computer { all.push(at("computer", folder::COMPUTER, "This PC")); }
    if let Some(h) = home.filter(|_| s.home) { all.push(at("home", &h, h.rsplit('\\').find(|n| !n.is_empty()).unwrap_or("Home"))); }
    if s.network { all.push(at("network", "mac_into_pc:network", "Network")); }
    if s.trash && !dock_bin { all.push(at("trash", folder::TRASH, "Trash")); }
    all
}

/// The place of the dock, and a little air above it. A dock that always hides leaves its place to the icons.
fn dock_room(hide: DockHide, icon: u32) -> f64 { if hide == DockHide::Always { 10.0 } else { windows_ui::shelf(icon) + 8.0 } }

fn state_now(app: &AppHandle) -> State {
    let st = app.state::<AppState>();
    let kept = lock(&KEPT).get_or_insert_with(|| Kept::read(&st.dir)).clone();
    let (hide, icon, bin) = { let s = lock(&st.settings); (s.dock_hide, s.icon_size, s.dock_bin) };
    let shows = deskicons::shows();
    let ((m, k), work) = (vt_win::primary_monitor(), windows_ui::work_area(&st));
    // A taskbar that shows takes its place as well.
    let (above, below) = (f64::from(work.y - m.y) / k, f64::from(m.y + m.h - work.y - work.h) / k);
    State { folders: folders(), system: system(shows, known(&FOLDERID_Profile), bin), hidden: shows.hidden, spots: kept.spots, sort: kept.sort, icon: kept.icon, top: above.max(windows_ui::BAR), bottom: below.max(dock_room(hide, icon)), icons: !OFF.load(SeqCst) }
}

// ---------- the switch ----------
/// `over`: nothing may hide the icons of Windows any more.
#[derive(Default)]
struct Slot { over: bool, hidden: Option<Hidden> }
struct Running(Arc<Mutex<Slot>>);
impl Drop for Running {
    /// The thread of the window may be waiting for us here: nothing in this waits for it.
    fn drop(&mut self) {
        let hidden = { let mut slot = lock(&self.0); slot.over = true; slot.hidden.take() };
        desk::hide_soon(WINDOW.load(SeqCst));
        drop(hidden); // the icons of Windows are back
        if ours() { own::settle(); } // an icon that was moved a moment ago; it answers soon or is not waited for
        lock(&TELL).take(); // ends the thread
    }
}
static DESKTOP: Mutex<Switch<Running>> = Mutex::new(Switch::new());
static TELL: Mutex<Option<Sender<Msg>>> = Mutex::new(None);
static WINDOW: AtomicI64 = AtomicI64::new(0);
/// The window of the page while it is over our own desktop, else 0.
static PAGE: AtomicI64 = AtomicI64::new(0);
/// Whether we draw the desktop ourselves.
fn ours() -> bool { native::has(LABEL) }
/// The window in which the page is.
fn page_window() -> i64 { match PAGE.load(SeqCst) { 0 => WINDOW.load(SeqCst), p => p } }
/// The icons of Windows are switched off by the person.
static OFF: AtomicBool = AtomicBool::new(false);
/// `icons` as the page was told it last.
static GIVEN: AtomicBool = AtomicBool::new(true);
/// The window is over the programs, for editing the widgets.
static LIFTED: AtomicBool = AtomicBool::new(false);
/// Somebody wants to know whether the widgets can be seen: what may change that is passed on only then.
static LOOKS: AtomicBool = AtomicBool::new(false);
/// The clock screen is up.
static SAVER: AtomicBool = AtomicBool::new(false);

enum Msg {
    Look,
    /// Windows moved, or the first widget came or the last one went: can they be seen?
    Around,
    /// Edit the widgets of this place.
    Lift(&'static str, Sender<Result<(), String>>),
    /// The editing has ended.
    PutDown(Sender<()>),
    /// Another window may be in front by now.
    Left,
    /// Something of ours takes the whole screen.
    Taken,
    Icons(Icons),
    Signal(Signal),
    /// The page has drawn the user's own files.
    Ready,
    /// It cannot read them yet and tries again.
    Unread,
    /// The process behind the page of this window has ended.
    Died(i64),
    /// The desktop came to the front, or WebView2 says that the page is busy for long.
    Front,
    /// The page has answered.
    Alive,
    /// The page for editing is there, over our own desktop; and: the person has finished there.
    Arrived,
    Done,
    /// Write into this widget, or choose for it.
    Edit(Why, Sender<Result<(), String>>),
}
fn tell(m: Msg) { if let Some(t) = lock(&TELL).as_ref() { let _ = t.send(m); } }

/// Never in a safe run: there nothing on the desktop may change.
pub fn start(app: &AppHandle) {
    if app.state::<AppState>().safe { return; }
    let handle = app.clone();
    native::hear(app, "settings-changed", move |_| later(&handle));
    native::hear(app, "front-changed", |said| {
        if said == "null" { tell(Msg::Front) } // no program is in front: the desktop is
        if LIFTED.load(SeqCst) { tell(Msg::Left) }
        look_around();
    });
    native::hear(app, "windows-changed", |_| look_around());
    // Each says so before it is quite there, and what it says is long: only read when it matters.
    for (event, word) in [("mission-changed", "open"), ("switcher-changed", "apps"), ("shot-open", "v"), ("saver-changed", "on")] {
        native::hear(app, event, move |said| {
            let saver = word == "on";
            if !saver && !LIFTED.load(SeqCst) { return; }
            let on = opens(said, word);
            if saver { SAVER.store(on, SeqCst); }
            if on { tell(Msg::Taken); }
            look_around();
        });
    }
    later(app);
}
/// Does this event say that something is open? `word`: true, a number or a list that is not empty.
fn opens(said: &str, word: &str) -> bool {
    match serde_json::from_str::<Value>(said).ok().as_ref().and_then(|v| v.get(word)) {
        Some(Value::Bool(on)) => *on,
        Some(Value::Array(all)) => !all.is_empty(),
        Some(Value::Number(_)) => true,
        _ => false,
    }
}

/// The widgets may be covered or free by now. Nobody is asked while there are none, or while they are switched off.
pub fn look_around() { if LOOKS.load(SeqCst) { tell(Msg::Around); } }

/// Over the windows of all programs and with the keys, to edit the widgets of `place`. Waits until it is there: never on the thread
/// of the windows.
pub fn lift(place: &'static str) -> Result<(), String> {
    let (tx, rx) = mpsc::channel();
    tell(Msg::Lift(place, tx));
    answer(&rx)
}
/// For native/desk.rs: the old page comes over ours. Waits until it is there.
pub fn edit(_: &AppHandle, why: Why) -> Result<(), String> {
    if why == Why::Widgets { return lift("desk"); }
    let (tx, rx) = mpsc::channel();
    tell(Msg::Edit(why, tx));
    answer(&rx)
}
fn answer(rx: &Receiver<Result<(), String>>) -> Result<(), String> {
    // Over our own desktop the page has to be made first, and perhaps the browser.
    match rx.recv_timeout(if ours() { COMES + Duration::from_secs(3) } else { Duration::from_secs(5) }) {
        Ok(done) => done,
        Err(RecvTimeoutError::Timeout) => Err(NOT_NOW.into()),
        Err(RecvTimeoutError::Disconnected) => Err(NO_DESKTOP.into()), // the setting is off, or this is a safe run
    }
}
/// Down again, if it is up. For whoever is about to take the screen, too: when this comes back the old window has the front again.
/// Never on the thread of the windows.
pub fn put_down() {
    if !LIFTED.load(SeqCst) { return; }
    let (tx, rx) = mpsc::channel();
    tell(Msg::PutDown(tx));
    let _ = rx.recv_timeout(Duration::from_millis(1500));
}
const NO_DESKTOP: &str = "Switch on Mac icons on the desktop first, in Settings under Desktop & Dock.";
const NO_WIDGETS: &str = "Switch on widgets first, in Settings under Desktop & Dock.";
const NOT_NOW: &str = "The widgets cannot be edited right now. Try again.";
/// So long the page may take to come.
const COMES: Duration = Duration::from_secs(20);

fn later(app: &AppHandle) {
    let app = app.clone();
    background::aside(move || {
        {
            let mut desktop = lock(&DESKTOP);
            // A run that was ended together with its helper left them hidden. They show until ours are there, or for good when ours fail.
            static FIRST: std::sync::Once = std::sync::Once::new();
            FIRST.call_once(deskicons::restore);
            let wanted = lock(&app.state::<AppState>().settings).desktop;
            if let Err(e) = desktop.set(wanted, || begin(&app)) { log(&e); return settings::refused(&app, &["desktop"], e); }
            if !wanted { deskicons::restore(); settings::runs(&app, &["desktop"]); } // a run that crashed may have left them hidden
        }
        tell(Msg::Look); // the dock may have another size
    });
}

fn begin(app: &AppHandle) -> Result<Running, String> {
    let (tx, rx) = mpsc::channel();
    let slot = Arc::new(Mutex::new(Slot::default()));
    let mut engine = Engine::new(app.clone(), slot.clone());
    std::thread::Builder::new().name("mac_into_pc desktop".into()).spawn(move || engine.run(&rx)).map_err(|e| state::plain(e.to_string(), "The desktop did not start."))?;
    *lock(&TELL) = Some(tx);
    Ok(Running(slot))
}

pub fn stop() { lock(&DESKTOP).close(); }

// ---------- what to do with the window ----------
#[derive(Debug, Clone, Copy, PartialEq)]
enum Todo { Rest, Back, Make, Hide, Lay, Drop, GiveUp, PutDown }
/// `following`: the icons of Windows are looked after, hidden when they show. `late`: the page has ended, or had all the time to draw
/// or to answer. `widgets`: the setting. `lifted`: over the programs, and `ends`: that has to end now.
struct Hand { icons: Icons, following: bool, made: bool, same_scale: bool, ready: bool, late: bool, lies: bool, resting: bool, widgets: bool, lifted: bool, ends: bool }

fn todo(h: &Hand) -> Todo {
    // While it is up nobody lays, drops or makes it anew: first it comes down.
    if h.lifted { return if h.ends || !h.widgets || !h.made || !h.same_scale || h.late { Todo::PutDown } else { Todo::Rest }; }
    // Switched off in Windows: ours stay away too, unless there are widgets to show. Following tells when that changes.
    if h.icons == Icons::Off && !h.widgets { return if h.made { Todo::Drop } else if h.following || h.resting { Todo::Rest } else { Todo::Hide }; }
    // The icons of Windows first: it may take long until ours are there again.
    if h.following && (!h.made || !h.same_scale || h.late) { return Todo::Back; }
    if h.made && !h.same_scale { return Todo::Drop; } // a window in another one is not told of a new scale
    if h.made && h.late { return Todo::GiveUp; }
    if h.resting { return Todo::Rest; }
    if !h.made { return Todo::Make; }
    if !h.ready { return Todo::Rest; }
    if !h.following { return Todo::Hide; } // only now: there is no moment without icons
    if h.icons == Icons::Away || h.lies { Todo::Rest } else { Todo::Lay }
}

const LOADS: Duration = Duration::from_secs(20);
const ANSWERS: Duration = Duration::from_secs(12);
/// The desktop comes to the front often: then the page is not asked every time.
fn may_ask(last: Option<Duration>) -> bool { last.is_none_or(|t| t >= Duration::from_secs(30)) }
fn patience(tries: u32) -> Duration { Duration::from_secs(1 << tries.min(9)) }
/// With the failure that has just come. `last`: how long ago the one before was; after a good while it counts from the start again.
fn tries_now(before: u32, last: Option<Duration>) -> u32 { if last.is_some_and(|t| t < patience(9) * 2 + LOADS + Duration::from_secs(90)) { before + 1 } else { 1 } }
/// Can anybody see the widgets? `idle`: the screen is dark, the PC locked or the clock screen up.
fn seen(idle: bool, lifted: bool, covered: impl FnOnce() -> bool) -> bool { !idle && (lifted || !covered()) }
/// How often to look, as windows can be moved without a word. Never while nobody asks or nobody is there: then a signal wakes it.
fn looks_again(asks: bool, idle: bool, lifted: bool) -> Option<Duration> { (asks && !idle && !lifted).then_some(Duration::from_secs(2)) }
/// What Windows says about the PC ends the editing: another screen, or nobody in front of it.
fn ends(s: Signal) -> bool { matches!(s, Signal::Display | Signal::Locked(true)) }
/// The person's own switch, where the thread that follows the icons cannot see it: a list that we have hidden stays as it is.
fn switched(known: Icons, now: Icons, widgets: bool) -> bool {
    match known { Icons::Hidden => widgets && now == Icons::Off, Icons::Off => matches!(now, Icons::Shown | Icons::Hidden), _ => false }
}
/// The user is back, or the desktop is new: is the page still well? Asked only then, so that nothing runs while nothing changes.
fn asks(s: Signal) -> bool { matches!(s, Signal::Locked(false) | Signal::Screen(true) | Signal::Resumed | Signal::Display | Signal::Explorer) }

struct Engine {
    app: AppHandle,
    slot: Arc<Mutex<Slot>>,
    icons: Icons,
    ears: Option<(Option<desk::Listener>, Option<deskicons::Heard>)>,
    /// The scale of the window, and since when there is one.
    made: Option<(f64, Instant)>,
    ready: bool,
    unread: bool,
    died: bool,
    asked: Option<Instant>,
    asked_last: Option<Instant>,
    tries: u32,
    /// The last failure.
    fell: Option<Instant>,
    rests: Option<Instant>,
    folders: Vec<String>,
    sent: Option<State>,
    /// Over the programs since somebody edits the widgets.
    lifted: Option<Lifted>,
    /// That has to end. Whether the window that was in front before gets the front again.
    ends: Option<bool>,
    dark: bool,
    locked: bool,
    /// What the page knows, and when to look again.
    seen: Option<bool>,
    looks: Option<Instant>,
    guest: Option<Guest>,
}
/// The old page over our own desktop. `over`: ours are hidden. `goes`: then ours come back, `gone`: and then the page ends.
/// `kept`: the places when the page was made, `tries`: how often.
struct Guest { kept: Option<Kept>, tries: u32, born: Instant, wish: Wish, reply: Option<Sender<Result<(), String>>>, over: bool, goes: Option<Instant>, gone: Option<Instant>, _page: native::browser::Making<'static> }
#[derive(Clone, PartialEq)]
enum Wish { Lift(&'static str), In(Why) }
/// `before`: the window that was in front, 0 for none.
struct Lifted { before: i64, place: &'static str }
/// Those of our windows that close when another one gets the keys.
const POPUPS: [&str; 4] = ["panel", "search", "apps", "launchpad"];

/// Windows refuses to change the order of windows for a moment now and then, for example while a menu is just going: seen about once in ten times.
/// Up to a second, on the thread of the engine. What was refused is written down.
fn patiently(what: &str, does: impl Fn() -> bool) -> bool {
    for n in 0..8 {
        if n > 0 { std::thread::sleep(Duration::from_millis(140)); }
        if does() { if n > 0 { log(&format!("{what} at once, but after {n} more tries")); } return true; }
    }
    log(what);
    false
}

impl Engine {
    fn new(app: AppHandle, slot: Arc<Mutex<Slot>>) -> Engine {
        Engine { app, slot, icons: Icons::Away, ears: None, made: None, ready: false, unread: false, died: false, asked: None, asked_last: None, tries: 0, fell: None, rests: None, folders: Vec::new(), sent: None, lifted: None, ends: None, dark: false, locked: false, seen: None, looks: None, guest: None }
    }

    fn run(&mut self, rx: &Receiver<Msg>) {
        self.icons = deskicons::look();
        let heard = |e: String| log(&e);
        self.ears = Some((desk::listen(|s| tell(Msg::Signal(s))).map_err(heard).ok(), deskicons::on_shows(|| tell(Msg::Look)).map_err(heard).ok()));
        let mut msg = Some(Msg::Look);
        loop {
            // A crash in one turn must not leave the window alone.
            crate::background::guard(|| self.turn(msg.take()));
            msg = match self.due() {
                None => match rx.recv() { Ok(m) => Some(m), Err(_) => break },
                Some(at) => match rx.recv_timeout(at.saturating_duration_since(Instant::now())) {
                    Ok(m) => Some(m),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => break,
                },
            };
        }
        watch(&self.app, Vec::new());
        self.leave();
    }

    /// When to look again although nobody says anything.
    fn due(&self) -> Option<Instant> { self.under_way().into_iter().chain(self.looks).min() }
    /// Only while something is under way.
    fn under_way(&self) -> Option<Instant> {
        let page = self.made.filter(|_| !self.ready && !self.unread).map(|(_, born)| born + LOADS + patience(self.tries));
        let guest = self.guest.as_ref().and_then(|g| g.gone.or(g.goes).or((!g.over).then(|| g.born + COMES)));
        [page, self.asked.map(|t| t + ANSWERS), self.rests, guest].into_iter().flatten().min()
    }

    fn turn(&mut self, msg: Option<Msg>) {
        // Every other second: nothing else is to be done for that.
        if matches!(msg, Some(Msg::Around)) || (msg.is_none() && self.under_way().is_none_or(|t| t > Instant::now())) { return self.look(); }
        let mut asked = None;
        match msg {
            Some(Msg::Icons(i)) => self.icons = i,
            Some(Msg::Ready) => (self.ready, self.unread, self.seen) = (true, false, None),
            Some(Msg::Unread) => self.unread = !self.ready,
            Some(Msg::Died(w)) if w != 0 && w == PAGE.load(SeqCst) => self.send_home(),
            Some(Msg::Died(w)) => self.died |= w != 0 && w == WINDOW.load(SeqCst),
            Some(Msg::Arrived) => self.arrived(),
            Some(Msg::Done) => self.guest_goes(),
            Some(Msg::Edit(why, reply)) => self.invite(Wish::In(why), reply),
            Some(Msg::Lift(place, reply)) if ours() => self.invite(Wish::Lift(place), reply),
            Some(Msg::Front) => if may_ask(self.asked_last.map(|t| t.elapsed())) { self.ask(); },
            Some(Msg::Alive) => self.asked = None,
            Some(Msg::Signal(s)) => {
                if asks(s) { self.ask(); (self.tries, self.rests) = (0, None); }
                match s { Signal::Locked(on) => self.locked = on, Signal::Screen(on) => self.dark = !on, _ => {} }
                if ends(s) { self.ends = Some(true); }
            }
            Some(Msg::Lift(place, reply)) => {
                // Somebody waits for it: tried again at once, and that does not make the next rest longer.
                if self.ready && self.rests.take().is_some() { self.tries = self.tries.saturating_sub(1); }
                asked = Some((place, reply));
            }
            Some(Msg::PutDown(done)) => {
                self.ends = Some(true);
                self.end();
                let _ = done.send(()); // whoever waits has something of his own to show: the rest comes after it
            }
            Some(Msg::Left) => if !stays(in_front(), page_window()) { self.ends = Some(false); if self.lifted.is_none() { self.guest_goes(); } },
            Some(Msg::Taken) => { self.ends = Some(false); if self.lifted.is_none() { self.guest_goes(); } }
            Some(Msg::Look) => {
                let now = deskicons::look();
                if switched(self.icons, now, self.widgets()) { self.icons = now; }
            }
            Some(Msg::Around) | None => {}
        }
        if self.rests.is_some_and(|t| t <= Instant::now()) { self.rests = None; }
        // Each step is one thing; none of them comes twice without a change in between.
        for _ in 0..8 {
            OFF.store(self.icons == Icons::Off, SeqCst); // before the page asks
            let todo = todo(&self.hand());
            match todo {
                Todo::Rest => break,
                Todo::Back => self.give_back(),
                Todo::Make => if let Err(e) = self.make() { self.failed(&e); },
                Todo::Drop => self.leave(),
                Todo::Hide => match self.shown().and_then(|()| self.follow()) { Ok(()) => {} Err(e) => self.failed(&e) },
                Todo::Lay => { self.fit(); if !deskicons::lay(WINDOW.load(SeqCst)) { self.failed(NO_PLACE); } }
                Todo::GiveUp => {
                    let why = if self.died { "the page of the desktop has ended, so it starts anew" } else { "the page of the desktop draws nothing or does not answer, so it starts anew" };
                    self.leave();
                    self.failed(why);
                }
                Todo::PutDown => self.end(),
            }
        }
        self.ends = None; // for what is up now, and not for what comes later
        self.guest_turn();
        if let Some((place, reply)) = asked { let _ = reply.send(self.lift(place)); }
        self.report();
        self.tell_page();
        self.look();
    }

    fn widgets(&self) -> bool { lock(&self.app.state::<AppState>().settings).widgets }

    /// Tells the page whether its widgets can be seen, once when it is ready and after every change.
    fn look(&mut self) {
        let (on, idle, lifted) = (self.ready && self.widgets(), self.dark || self.locked || SAVER.load(SeqCst), self.lifted.is_some());
        LOOKS.store(on, SeqCst);
        self.looks = looks_again(on && widgets::on_desk(&self.app), idle, lifted).map(|t| Instant::now() + t);
        // While there are none it does not matter, but the page is told once all the same.
        if !on || (self.looks.is_none() && !idle && !lifted && self.seen.is_some()) { return; }
        let now = seen(idle, lifted, || desk::covered() || (background::front_on_primary() && vt_win::fullscreen_in_front()));
        if self.seen.replace(now) != Some(now) { let _ = self.app.emit_to(LABEL, "widgets-seen", json!({ "seen": now })); }
    }

    fn lift(&mut self, place: &'static str) -> Result<(), String> {
        let window = page_window();
        if !self.widgets() { return Err(NO_WIDGETS.into()); }
        if self.made.is_none() || !self.ready || !alive(window) { return Err(NO_DESKTOP.into()); }
        // While it rests after a failure the icons of Windows show, and ours must not come beside them.
        if self.locked || SAVER.load(SeqCst) || self.rests.is_some() { return Err(NOT_NOW.into()); }
        let before = self.lifted.as_ref().map_or_else(|| self.before(window), |l| l.before);
        for label in POPUPS { windows_ui::hide(&self.app, label); }
        self.lifted = Some(Lifted { before, place });
        LIFTED.store(true, SeqCst);
        if !patiently("the desktop could not come up for its widgets", || deskicons::lift(window)) {
            self.ends = Some(true);
            self.end();
            tell(Msg::Look); // it may lie wrong now
            return Err(NOT_NOW.into());
        }
        // Never `set_focus`, see windows_ui::come_up.
        if !vt_win::focus_window(window) { log("the desktop has no keyboard while its widgets are edited"); }
        let _ = self.app.emit_to(LABEL, "widgets-edit", json!({ "on": true, "place": place }));
        Ok(())
    }
    /// The window that has the keys now. A popup of ours closes, so then it is the program behind it.
    fn before(&self, ours: i64) -> i64 {
        let front = in_front();
        let popup = || POPUPS.iter().any(|l| self.app.get_webview_window(l).and_then(|w| windows_ui::hwnd(&w)).is_some_and(|h| h.0 as i64 == front));
        if front == ours { 0 } else if front == 0 || popup() { lock(&self.app.state::<AppState>().front).as_ref().map_or(0, |w| w.hwnd) } else { front }
    }
    /// Down again: first the window, then the page hears it, so that nobody looks through the page at the programs under it.
    fn end(&mut self) {
        let give = self.ends.take().unwrap_or(true);
        LIFTED.store(false, SeqCst);
        let Some(Lifted { before, place }) = self.lifted.take() else { return };
        let window = page_window();
        let front = in_front() == window;
        // `sink` leaves a window alone that does not lie on the desktop of now. After a restart of Explorer, or on another screen, it is
        // laid anew instead, and goes out of sight when there is no desktop.
        if deskicons::lies(window) { deskicons::sink(window); } else { deskicons::lay(window); }
        if give && front && shows(before) { vt_win::focus_window(before); }
        let _ = self.app.emit_to(LABEL, "widgets-edit", json!({ "on": false, "place": place }));
        self.guest_goes(); // after the wallpaper in it has faded
    }

    fn hand(&self) -> Hand {
        let window = WINDOW.load(SeqCst);
        let late = self.died || self.made.is_some_and(|(_, born)| !self.ready && !self.unread && born.elapsed() >= LOADS + patience(self.tries)) || self.asked.is_some_and(|t| t.elapsed() >= ANSWERS);
        Hand {
            icons: self.icons,
            following: lock(&self.slot).hidden.is_some(),
            made: self.made.is_some() && alive(window),
            same_scale: self.made.is_none_or(|(k, _)| k == vt_win::primary_monitor().1),
            ready: self.ready,
            late,
            lies: deskicons::lies(window),
            resting: self.rests.is_some(),
            widgets: self.widgets(),
            lifted: self.lifted.is_some(),
            ends: self.ends.is_some(),
        }
    }

    /// Without ours the icons of Windows show, except when it is only for a moment.
    fn failed(&mut self, why: &str) {
        log(why);
        self.tries = tries_now(self.tries, self.fell.replace(Instant::now()).map(|t| t.elapsed()));
        self.rests = Some(Instant::now() + patience(self.tries));
        self.give_back();
    }

    fn give_back(&mut self) {
        let hidden = lock(&self.slot).hidden.take();
        drop(hidden);
        // Not looked at: Explorer shows them in its own time, and until then they seem to be switched off.
        if self.icons == Icons::Hidden { self.icons = Icons::Shown; }
    }

    fn follow(&mut self) -> Result<(), String> {
        // They stay hidden after a crash of ours, so the helper that shows them again must be there first.
        if !crate::state::helper(&self.app) { return Err("The desktop keeps the icons of Windows: the safety helper did not start.".into()); }
        let hidden = deskicons::hide_and_tell(|i| tell(Msg::Icons(i)))?;
        // Its first word comes as a message; until then this is how they stand.
        self.icons = deskicons::look();
        let mut slot = lock(&self.slot);
        if slot.over { drop(slot); drop(hidden); } else { slot.hidden = Some(hidden); }
        Ok(())
    }

    fn report(&self) {
        let window = WINDOW.load(SeqCst);
        if self.icons == Icons::Off && self.widgets() { settings::idles(&self.app, &["desktop"], "The desktop icons of Windows are switched off, so only the widgets show."); }
        else if self.icons == Icons::Off { settings::idles(&self.app, &["desktop"], "The desktop icons of Windows are switched off, so ours stay off as well."); }
        else if self.ready && deskicons::lies(window) { settings::runs(&self.app, &["desktop"]); }
        else if self.tries > 2 { settings::idles(&self.app, &["desktop"], "The desktop keeps the icons of Windows for now."); }
        else if self.unread { settings::idles(&self.app, &["desktop"], "The desktop folder cannot be read, so the icons of Windows stay."); }
    }

    /// The page hears of other folders, another dock or another bar.
    fn tell_page(&mut self) {
        let now = state_now(&self.app);
        if self.made.is_some() && now.folders != self.folders { self.folders.clone_from(&now.folders); watch(&self.app, now.folders.clone()); }
        let same = self.sent.as_ref().is_none_or(|s| (&s.folders, &s.system, s.hidden, s.top, s.bottom) == (&now.folders, &now.system, now.hidden, now.top, now.bottom));
        // The switch of Windows may have been used while the page was still loading.
        if (self.ready || self.unread) && (!same || GIVEN.load(SeqCst) != now.icons) {
            GIVEN.store(now.icons, SeqCst);
            let _ = self.app.emit_to(LABEL, "desktop-changed", &now);
        }
        if !same || self.sent.is_none() { self.sent = Some(now); }
    }

    /// A page that has crashed does not answer.
    fn ask(&mut self) {
        if !(self.ready || self.unread) || self.asked.is_some() { return; }
        if ours() { own::ping(); self.asked = Some(Instant::now()); self.asked_last = self.asked; return; }
        let Some(w) = self.app.get_webview_window(LABEL) else { return };
        if w.eval_with_callback("!!document.querySelector('#icons')", |a| if a == "true" { tell(Msg::Alive) }).is_ok() { self.asked = Some(Instant::now()); self.asked_last = self.asked; }
    }

    fn make(&mut self) -> Result<(), String> {
        if ours() { return self.make_ours(); }
        let _page = native::browser::making();
        self.leave(); // one that Explorer took with it may still have its name
        let scale = vt_win::primary_monitor().1;
        WINDOW.store(self.page(false, None)?, SeqCst);
        (self.made, self.ready, self.asked) = (Some((scale, Instant::now())), false, None);
        self.folders.clear(); // its page listens from now on
        Ok(())
    }
    /// The window that we draw ourselves. It says `Ready` like the page, and hears the same events.
    fn make_ours(&mut self) -> Result<(), String> {
        self.leave();
        let (m, scale) = vt_win::primary_monitor();
        let dir = self.app.state::<AppState>().dir.clone();
        let before = own::last_shows(&dir).or_else(|| old_shows(&self.app, &dir));
        let now = state_now(&self.app);
        GIVEN.store(now.icons, SeqCst);
        let raw = own::make(&self.app, &now, before, m, scale)?;
        WINDOW.store(raw as i64, SeqCst);
        native::register(LABEL, raw);
        let _ = self.app.emit("desktop-there", ());
        (self.made, self.ready, self.asked) = (Some((scale, Instant::now())), false, None);
        self.folders.clear();
        Ok(())
    }
    fn fit(&self) { if ours() { let (m, k) = vt_win::primary_monitor(); own::fit(m, k); } }
    /// Our own window has its first picture before the icons of Windows go, so there is no moment without icons.
    fn shown(&self) -> Result<(), String> {
        if !ours() { return Ok(()); }
        self.fit();
        if !deskicons::lay(WINDOW.load(SeqCst)) { return Err(NO_PLACE.into()); }
        if own::show(Duration::from_millis(1500)) { Ok(()) } else { Err(NO_PICTURE.into()) }
    }

    // ---------- the page over our own desktop ----------
    fn invite(&mut self, wish: Wish, reply: Sender<Result<(), String>>) {
        let may = if !self.widgets() { Err(NO_WIDGETS) } else if self.made.is_none() || !self.ready { Err(NO_DESKTOP) } else if self.locked || SAVER.load(SeqCst) || self.rests.is_some() { Err(NOT_NOW) } else { Ok(()) };
        if let Err(e) = may { let _ = reply.send(Err(e.into())); return; }
        if let Some(g) = &mut self.guest {
            if g.over && g.goes.is_none() { (g.wish, g.reply) = (wish, Some(reply)); return self.fulfil(""); }
            if g.goes.is_some() || g.gone.is_some() { let _ = reply.send(Err(NOT_NOW.into())); return; }
            if let Some(old) = g.reply.replace(reply) { let _ = old.send(Ok(())); }
            g.wish = wish;
            return;
        }
        self.welcome(wish, reply, 1);
    }
    fn welcome(&mut self, wish: Wish, reply: Sender<Result<(), String>>, tries: u32) {
        own::coming();
        let page = native::browser::making();
        own::settle();
        let kept = lock(&KEPT).clone();
        let seed = own::last_shows(&self.app.state::<AppState>().dir);
        match self.page(true, seed) {
            Ok(raw) => { PAGE.store(raw, SeqCst); self.guest = Some(Guest { kept, tries, born: Instant::now(), wish, reply: Some(reply), over: false, goes: None, gone: None, _page: page }); }
            Err(e) => { log(&e); own::stays(); let _ = reply.send(Err(NOT_NOW.into())); }
        }
    }
    /// The page shows the same as we do: it is laid under ours, and then ours go out of sight.
    fn arrived(&mut self) {
        if self.guest.as_ref().is_none_or(|g| g.over) { return; }
        // An icon was moved while the page came: it has read the old places and might save them. Once more, then.
        own::settle();
        if let Some(g) = self.guest.take_if(|g| g.tries < 4 && g.reply.is_some() && g.kept != *lock(&KEPT)) {
            desk::hide_soon(PAGE.swap(0, SeqCst));
            if let Some(r) = g.reply { return self.welcome(g.wish, r, g.tries + 1); }
        }
        let Some(g) = self.guest.as_mut() else { return };
        if !patiently("the page for the widgets did not get to the desktop", || deskicons::lay(PAGE.load(SeqCst))) { return self.send_home(); }
        g.over = true;
        // The keys go there first and ours goes then: in between they would be those of the program behind.
        if matches!(g.wish, Wish::In(_)) { vt_win::focus_window(PAGE.load(SeqCst)); }
        let typed = own::hide();
        let _ = self.app.emit("desktop-edit", own::editing(true));
        self.fulfil(&typed);
    }
    /// `typed`: what the person has written for it already.
    fn fulfil(&mut self, typed: &str) {
        let Some(g) = &mut self.guest else { return };
        let (wish, reply) = (g.wish.clone(), g.reply.take());
        let done = match wish {
            Wish::Lift(place) => self.lift(place),
            Wish::In(why) => {
                vt_win::focus_window(PAGE.load(SeqCst));
                if let Some(w) = self.app.get_webview_window(LABEL) { let _ = w.eval(own::within(&why, typed)); }
                Ok(())
            }
        };
        if let Err(e) = &done { log(&format!("the widgets cannot be edited: {e}")); self.guest_goes(); }
        if let Some(r) = reply { let _ = r.send(done); }
    }
    /// What it still wants to save is saved first, and its wallpaper fades.
    fn guest_goes(&mut self) { if let Some(g) = self.guest.as_mut().filter(|g| g.over && g.goes.is_none() && g.gone.is_none()) { g.goes = Some(Instant::now() + Duration::from_millis(450)); } }
    fn guest_turn(&mut self) {
        let now = Instant::now();
        let Some(g) = &mut self.guest else { return };
        if !alive(PAGE.load(SeqCst)) || (!g.over && now >= g.born + COMES) { log("the page for the widgets is gone or did not come"); return self.send_home(); }
        if g.gone.is_some_and(|t| t <= now) { return self.send_home(); }
        if g.goes.is_some_and(|t| t <= now) {
            // The page may have moved icons: ours begin anew with what it has saved.
            let shows = self.app.get_webview_window(LABEL).and_then(|w| shows_of(&w, Duration::from_millis(1500))).flatten();
            self.take_back(shows);
            if let Some(g) = &mut self.guest { (g.goes, g.gone) = (None, Some(Instant::now() + Duration::from_millis(500))); }
        }
    }
    fn take_back(&mut self, shows: Option<String>) {
        if let Some(s) = &shows { own::take_over(&self.app.state::<AppState>().dir, s); }
        let now = state_now(&self.app);
        GIVEN.store(now.icons, SeqCst);
        own::anew(&now, shows.or_else(|| own::last_shows(&self.app.state::<AppState>().dir)));
        self.sent = Some(now);
        // The page goes in any case. Without a picture of ours the icons of Windows come back, and it is tried again as at the start.
        // Laid first, under the page: a window that is shown and laid afterwards comes over the programs, with all the widgets.
        let there = deskicons::lay(WINDOW.load(SeqCst)) && own::show(Duration::from_secs(3));
        if !there { self.failed(NO_PICTURE); }
        let _ = self.app.emit("desktop-edit", own::editing(false));
    }
    /// The page ends, whatever it was doing. When ours were hidden they come back.
    fn send_home(&mut self) {
        let Some(g) = self.guest.take() else { return };
        self.lifted = None;
        LIFTED.store(false, SeqCst);
        if !g.over { own::stays(); } else if g.gone.is_none() { self.take_back(None); }
        if let Some(r) = g.reply { let _ = r.send(Err(NOT_NOW.into())); }
        desk::hide_soon(PAGE.swap(0, SeqCst));
        self.close_page();
    }

    /// The page in a window of its own, tamed and out of sight. `guest`: over our own desktop, with `shows`, where the icons are to show, in the way the page
    /// keeps it.
    fn page(&self, guest: bool, shows: Option<String>) -> Result<i64, String> {
        self.close_page();
        if self.app.get_webview_window(LABEL).is_some() { return Err("the old window of the desktop is still there".into()); }
        let (m, scale) = vt_win::primary_monitor();
        let mut w = WebviewWindowBuilder::new(&self.app, LABEL, WebviewUrl::App("desktop.html".into()))
            .title("Mac_into_pc desktop")
            .inner_size(m.w as f64 / scale, m.h as f64 / scale)
            .decorations(false)
            .skip_taskbar(true)
            .resizable(false)
            .maximizable(false)
            .minimizable(false)
            .shadow(false)
            .transparent(true)
            .background_color(tauri::window::Color(0, 0, 0, 0))
            .focused(false)
            .visible(false) // deskicons shows it, at its place under all programs
            .data_directory(self.app.state::<AppState>().dir.join("webview"))
            .additional_browser_args(windows_ui::BROWSER)
            .browser_accelerator_keys(false)
            .general_autofill_enabled(false)
            .on_navigation(windows_ui::allowed)
            .on_new_window(|_, _| NewWindowResponse::Deny);
        if guest { w = w.initialization_script(own::GUEST); }
        if let Some(s) = shows { w = w.initialization_script(format!("try {{ localStorage.setItem('desktop-shows', {}); }} catch {{}}", json!(s))); }
        let w = w.build().map_err(|e| format!("the window of the desktop did not open: {e}"))?;
        let h = windows_ui::hwnd(&w).ok_or("the window of the desktop has no handle")?;
        windows_ui::attribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND);
        windows_ui::attribute(h, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE);
        let raw = h.0 as i64;
        let app = self.app.clone();
        w.on_window_event(move |e| match e {
            WindowEvent::DragDrop(d) => dropped(&app, LABEL, d, None), // by a window of our own process, see drops.rs
            WindowEvent::Destroyed => tell(Msg::Look), // Explorer ended and took it along
            WindowEvent::Focused(true) => tell(Msg::Front),
            // Windows puts a window of its own in front for a moment while the focus passes.
            WindowEvent::Focused(false) if LIFTED.load(SeqCst) || PAGE.load(SeqCst) != 0 => { background::aside(|| { std::thread::sleep(Duration::from_millis(120)); tell(Msg::Left); }); }
            _ => {}
        });
        let (done, tamed) = mpsc::channel();
        w.run_on_main_thread(move || {
            let drags = unsafe { SetWindowSubclass(HWND(raw as _), Some(desktop_proc), 12, 0) }.as_bool();
            let _ = done.send(drags && deskicons::tame(raw));
        }).map_err(|e| e.to_string())?;
        crate::drops::listen(&w, h, dropped, |_, _| known(&FOLDERID_Desktop).unwrap_or_default());
        if let Err(e) = w.with_webview(move |v| if let Err(e) = follow_page(&v, raw, ended) { log(&format!("nobody hears when the page of the desktop ends: {e}")) }) { log(&e.to_string()); }
        // Untamed it would come in front of the programs with the first click.
        if tamed.recv_timeout(Duration::from_secs(5)) != Ok(true) { self.close_page(); return Err("the window of the desktop could not be set up".into()); }
        Ok(raw)
    }

    fn leave(&mut self) {
        (self.made, self.ready, self.unread, self.died, self.asked) = (None, false, false, false, None);
        (self.lifted, self.seen, self.looks) = (None, None, None);
        LIFTED.store(false, SeqCst);
        LOOKS.store(false, SeqCst);
        if let Some(g) = self.guest.take() {
            if let Some(r) = g.reply { let _ = r.send(Err(NOT_NOW.into())); }
            if g.over { let _ = self.app.emit("desktop-edit", own::editing(false)); }
        }
        desk::hide_soon(PAGE.swap(0, SeqCst));
        desk::hide_soon(WINDOW.swap(0, SeqCst));
        if ours() { native::register(LABEL, 0); own::unmake(); }
        self.close_page();
    }
    fn close_page(&self) {
        let Some(w) = self.app.get_webview_window(LABEL) else { return };
        let _ = w.destroy();
        let until = Instant::now() + Duration::from_secs(2);
        while self.app.get_webview_window(LABEL).is_some() && Instant::now() < until && !lock(&self.slot).over { std::thread::sleep(Duration::from_millis(20)); }
    }
}

const NO_PLACE: &str = "the desktop of Windows did not take our icons";
const NO_PICTURE: &str = "our icons did not reach the screen, so those of Windows stay";
/// `localStorage` of a page of ours. The outer None: it did not answer.
fn shows_of(w: &WebviewWindow, limit: Duration) -> Option<Option<String>> {
    let (tx, rx) = mpsc::channel();
    // Before the page is there the address is another one, and its store belongs to nobody.
    w.eval_with_callback("/tauri/.test(location.href) ? JSON.stringify({ shows: localStorage.getItem('desktop-shows') }) : null", move |a| { let _ = tx.send(a); }).ok()?;
    let text: String = serde_json::from_str(&rx.recv_timeout(limit).ok()?).ok()?;
    Some(serde_json::from_str::<Value>(&text).ok()?["shows"].as_str().map(String::from))
}
/// The first start with our own desktop: where the icons showed is still in the store of the browser. A file of ours without any script is opened out of
/// sight for that, once; an icon that stands away from its own place would move otherwise.
fn old_shows(app: &AppHandle, dir: &Path) -> Option<String> {
    if !dir.join("desktop.json").exists() || !dir.join("webview").is_dir() { return None; }
    let _page = native::browser::making();
    let w = WebviewWindowBuilder::new(app, "old-desktop", WebviewUrl::App("tokens.css".into())).title("Mac_into_pc").inner_size(200.0, 100.0).skip_taskbar(true).focused(false).visible(false)
        .data_directory(dir.join("webview")).additional_browser_args(windows_ui::BROWSER).on_navigation(windows_ui::allowed).build();
    let w = match w { Ok(w) => w, Err(e) => { log(&format!("the old places of the icons could not be read: {e}")); return None; } };
    let until = Instant::now() + Duration::from_secs(12);
    let mut found = None;
    while found.is_none() && Instant::now() < until { std::thread::sleep(Duration::from_millis(80)); found = shows_of(&w, Duration::from_secs(2)); }
    let _ = w.destroy();
    let shows = found?;
    own::take_over(dir, shows.as_deref().unwrap_or("{}")); // asked once
    shows
}
/// What WebView2 calls when a process behind the page ends (ICoreWebView2ProcessFailedEventHandler). Built by hand: the crate that
/// names these types belongs to Tauri and not to us.
#[repr(C)]
struct Mourner { calls: &'static Calls, held: AtomicU32, window: i64, tell: fn(i32, i64) }
#[repr(C)]
struct Calls {
    query: unsafe extern "system" fn(*mut Mourner, *const GUID, *mut *mut Mourner) -> HRESULT,
    hold: unsafe extern "system" fn(*mut Mourner) -> u32,
    release: unsafe extern "system" fn(*mut Mourner) -> u32,
    invoke: unsafe extern "system" fn(*mut Mourner, *mut c_void, *mut *const FailedArgs) -> HRESULT,
}
/// ICoreWebView2ProcessFailedEventArgs: the three of IUnknown, then the kind.
#[repr(C)]
struct FailedArgs { unknown: [usize; 3], kind: unsafe extern "system" fn(*mut *const FailedArgs, *mut i32) -> HRESULT }
impl Mourner {
    const ID: GUID = GUID::from_u128(0x79e0aea4_990b_42d9_aa1d_0fcc2e5bc7f1);
    const CALLS: Calls = Calls { query: Mourner::query, hold: Mourner::hold, release: Mourner::release, invoke: Mourner::invoke };
    /// Held once, by whoever asked for it.
    fn new(window: i64, tell: fn(i32, i64)) -> *mut Mourner { Box::into_raw(Box::new(Mourner { calls: &Mourner::CALLS, held: AtomicU32::new(1), window, tell })) }
    unsafe extern "system" fn query(me: *mut Mourner, id: *const GUID, out: *mut *mut Mourner) -> HRESULT {
        if out.is_null() || id.is_null() { return E_POINTER; }
        let known = [Mourner::ID, IUnknown::IID].contains(unsafe { &*id });
        unsafe { *out = if known { Mourner::hold(me); me } else { std::ptr::null_mut() } };
        if known { S_OK } else { E_NOINTERFACE }
    }
    unsafe extern "system" fn hold(me: *mut Mourner) -> u32 { unsafe { &*me }.held.fetch_add(1, SeqCst) + 1 }
    unsafe extern "system" fn release(me: *mut Mourner) -> u32 {
        let left = unsafe { &*me }.held.fetch_sub(1, SeqCst) - 1;
        if left == 0 { drop(unsafe { Box::from_raw(me) }); }
        left
    }
    unsafe extern "system" fn invoke(me: *mut Mourner, _: *mut c_void, args: *mut *const FailedArgs) -> HRESULT {
        let mut kind = -1;
        if !args.is_null() { let _ = unsafe { ((**args).kind)(args, &mut kind) }; }
        let me = unsafe { &*me };
        (me.tell)(kind, me.window);
        S_OK
    }
}
/// 0: the browser, 1: the page, 2: the page does not react. WebView2 starts its other helpers again by itself.
fn ended(kind: i32, window: i64) { match kind { 0 | 1 => tell(Msg::Died(window)), 2 => tell(Msg::Front), _ => {} } }
/// `tell`: is told the kind of end, and `window`. On the thread of the windows.
pub fn follow_page(view: &PlatformWebview, window: i64, tell: fn(i32, i64)) -> windows::core::Result<()> {
    unsafe {
        let core = view.controller().CoreWebView2()?;
        let (me, mut token) = (Mourner::new(window, tell), 0i64);
        let done = (core.vtable().add_ProcessFailed)(core.as_raw(), me.cast(), &mut token).ok();
        Mourner::release(me); // WebView2 holds it from now on
        done
    }
}
fn alive(hwnd: i64) -> bool { hwnd != 0 && unsafe { IsWindow(Some(HWND(hwnd as _))) }.as_bool() }
/// Not one that was closed, hidden or minimised meanwhile: that stays as the person left it.
fn shows(hwnd: i64) -> bool { alive(hwnd) && unsafe { IsWindowVisible(HWND(hwnd as _)).as_bool() && !IsIconic(HWND(hwnd as _)).as_bool() } }
fn in_front() -> i64 { unsafe { GetForegroundWindow() }.0 as i64 }

/// Does the editing go on with this window in front? With ours, and with what it asks: a window that belongs to it, or the one in which
/// a folder is chosen. 0: the front is just passing from one to the other.
fn stays(front: i64, ours: i64) -> bool {
    if front == 0 || front == ours { return true; }
    let (h, mut pid, mut class) = (HWND(front as _), 0, [0u16; 16]);
    let n = unsafe { GetWindowThreadProcessId(h, Some(&mut pid)); GetClassNameW(h, &mut class) }.max(0) as usize;
    if pid != std::process::id() { return false; }
    let owned = owners(h).any(|h| h.0 as i64 == ours);
    owned || String::from_utf16_lossy(&class[..n]) == "#32770"
}

/// Watches these folders and no others. Each on a thread of its own: a desktop on a dead share answers after a minute.
fn watch(app: &AppHandle, folders: Vec<String>) {
    static WATCHES: Mutex<Vec<Watch>> = Mutex::new(Vec::new());
    static TURN: AtomicU64 = AtomicU64::new(0);
    let mine = TURN.fetch_add(1, SeqCst) + 1;
    let old = std::mem::take(&mut *lock(&WATCHES));
    background::aside(move || drop(old));
    for path in folders {
        let app = app.clone();
        background::aside(move || {
            let (to, said) = (app.clone(), json!({ "path": path }));
            let new = folder::watch(&path, move || { let _ = to.emit_to(LABEL, "folder-changed", &said); });
            let mut all = lock(&WATCHES);
            if TURN.load(SeqCst) == mine { all.extend(new); } else { drop(all); drop(new); return; }
            drop(all);
            let _ = app.emit_to(LABEL, "folder-changed", json!({ "path": path })); // what changed before anybody listened
        });
    }
}

// ---------- dragging ----------
/// Files dragged over or dropped on the desktop, for the page as `finder-drop`: the same as for a window of the Finder.
fn dropped(app: &AppHandle, _: &str, event: &DragDropEvent, word: Option<&'static str>) {
    let Some((kind, x, y, paths, force)) = heard(event, word) else { return };
    let _ = app.emit_to(LABEL, "finder-drop", json!({ "kind": kind, "x": x, "y": y, "paths": paths, "copy": force == "copy", "force": force }));
}
/// The same news for the desktop that we draw ourselves.
fn dropped_on_ours(_: &AppHandle, _: &str, event: &DragDropEvent, word: Option<&'static str>) {
    match heard(event, word) { Some(("over", x, y, paths, force)) => own::held(Some(paths), x, y, force), Some(("drop", x, y, paths, force)) => own::fell(paths, x, y, force), Some(_) => own::left(), None => {} }
}
/// The window `h` of our own desktop takes files, with the rules of `drops`. On its thread.
pub fn takes_files(app: &AppHandle, h: isize) -> crate::drops::Ours { crate::drops::Ours::new(app, LABEL, h, dropped_on_ours, |_, _| known(&FOLDERID_Desktop).unwrap_or_default()) }
/// What happens ("over", "drop" or "leave"), where in css px, the files, and "copy", "move" or "". None: the same as before.
fn heard(event: &DragDropEvent, word: Option<&'static str>) -> Option<(&'static str, f64, f64, Vec<String>, &'static str)> {
    /// Windows names the files only when they arrive.
    static OVER: Mutex<(Vec<String>, Option<Over>)> = Mutex::new((Vec::new(), None));
    type Over = (f64, f64, &'static str);
    let held = |key: u16| unsafe { GetAsyncKeyState(i32::from(key)) } < 0;
    let names = |l: &[std::path::PathBuf]| l.iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>();
    let k = vt_win::primary_monitor().1;
    let force = word.unwrap_or_else(|| if held(VK_CONTROL.0) { "copy" } else if held(VK_SHIFT.0) { "move" } else { "" });
    {
        let mut over = lock(&OVER);
        let (kind, at): (_, PhysicalPosition<f64>) = match event {
            DragDropEvent::Enter { paths, position } => { *over = (names(paths), None); ("over", *position) }
            DragDropEvent::Over { position } => ("over", *position),
            DragDropEvent::Drop { paths, position } => { over.0 = names(paths); ("drop", *position) }
            DragDropEvent::Leave => ("leave", Default::default()),
            _ => return None,
        };
        let now = (at.x / k, at.y / k, force);
        // Windows repeats itself while the mouse rests.
        if kind == "over" && over.1.replace(now) == Some(now) { return None; }
        let paths = if kind == "over" { over.0.clone() } else { over.1 = None; std::mem::take(&mut over.0) };
        Some((kind, now.0, now.1, if kind == "leave" { Vec::new() } else { paths }, force))
    }
}

type Drag = (ops::Cargo, mpsc::Sender<Result<String, String>>);
static DRAG: Mutex<Option<Drag>> = Mutex::new(None);
static BEGIN_DRAG: LazyLock<u32> = LazyLock::new(|| unsafe { RegisterWindowMessageW(w!("MacIntoPcDesktopDrag")) });

/// A drag begins in a message of its own and not in `run_on_main_thread`, for the reason told at `finder::finder_proc`.
unsafe extern "system" fn desktop_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    if msg != 0 && msg == *BEGIN_DRAG {
        let mine = lock(&DRAG).take();
        if let Some((cargo, tell)) = mine {
            let ended = std::panic::catch_unwind(|| ops::drag(h.0 as i64, &cargo)).unwrap_or_else(|_| Err("Dragging does not work right now.".into()));
            let _ = tell.send(ended);
        }
        return LRESULT(0);
    }
    unsafe { DefSubclassProc(h, msg, wp, lp) }
}

fn buttons_held() -> bool { [VK_LBUTTON, VK_RBUTTON].iter().any(|k| unsafe { GetAsyncKeyState(i32::from(k.0)) } < 0) } // they may be swapped
/// Is our desktop the window under the mouse?
fn over_ours() -> bool {
    let mut p = POINT::default();
    if unsafe { GetCursorPos(&mut p) }.is_err() { return true; }
    let h = unsafe { WindowFromPoint(p) };
    if h.is_invalid() { return true; }
    // The widgets, and what is in the hand, are windows that belong to it.
    let top = unsafe { GetAncestor(h, GA_ROOT) };
    let (one, two) = (page_window(), WINDOW.load(SeqCst));
    owners(top).any(|h| h.0 as i64 == one || h.0 as i64 == two)
}
/// The window itself, its owner, the owner of that.
fn owners(h: HWND) -> impl Iterator<Item = HWND> { std::iter::successors(Some(h), |h| unsafe { GetWindow(*h, GW_OWNER) }.ok().filter(|o| !o.is_invalid())).take(9) }
/// For our own desktop: true as soon as the mouse is over another window with the button down.
pub fn goes_out() -> bool { way_out(buttons_held, over_ours, Duration::from_millis(25)) == "out" }
/// Two looks in a row: some windows pass by for a moment.
fn way_out(held: impl Fn() -> bool, ours: impl Fn() -> bool, gap: Duration) -> &'static str {
    let mut away = 0;
    while held() {
        away = if ours() { 0 } else { away + 1 };
        if away == 2 { return "out"; }
        std::thread::sleep(gap);
    }
    "here"
}

fn drag(paths: &[String]) -> Result<String, String> {
    let cargo = ops::load(paths, &|| {})?; // the disk is asked here: the thread of the windows must not wait for it
    let (tx, rx) = mpsc::channel();
    *lock(&DRAG) = Some((cargo, tx)); // one that never began is forgotten, and its command ends
    unsafe { PostMessageW(Some(HWND(page_window() as _)), *BEGIN_DRAG, WPARAM(0), LPARAM(0)) }.map_err(|_| "The desktop cannot drag files right now.")?;
    match rx.recv_timeout(Duration::from_secs(2)) {
        Err(RecvTimeoutError::Timeout) => {}
        answer => return answer.unwrap_or_else(|_| Ok("none".into())),
    }
    // Two seconds without a beginning: the mouse is somewhere else by now. Once begun, the user has all the time there is.
    if lock(&DRAG).take().is_some() { return Ok("none".into()); }
    rx.recv().unwrap_or_else(|_| Ok("none".into()))
}

/// A drag that begins on our own desktop. On a thread of its own, which shares the keys and the mouse with the window `h` meanwhile: while Windows drags,
/// that window has to go on drawing, because the files may come back over it.
pub fn drag_ours(app: &AppHandle, h: isize, paths: &[String], held: Option<ops::Held>) -> Result<String, String> {
    if app.state::<AppState>().safe { return Err(SAFE.into()); }
    let cargo = ops::load(paths, &|| {})?.with(held);
    unsafe {
        let (me, theirs) = (GetCurrentThreadId(), GetWindowThreadProcessId(HWND(h as _), None));
        let mut m = MSG::default();
        let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE); // now this thread has a queue
        let joined = theirs != 0 && AttachThreadInput(me, theirs, true).as_bool();
        let ended = std::panic::catch_unwind(|| ops::drag(h as i64, &cargo)).unwrap_or_else(|_| Err("Dragging does not work right now.".into()));
        if joined { let _ = AttachThreadInput(me, theirs, false); }
        ended
    }
}
const SAFE: &str = "This is a safe run: files are only shown, not changed.";

// ---------- what native/desk.rs says and asks ----------
pub fn arrived() { tell(Msg::Ready) }
pub fn unread() { tell(Msg::Unread) }
pub fn alive_told() { tell(Msg::Alive) }
/// The desktop has the keys, or another window. The widgets are in colour while it has them.
pub fn front_told(app: &AppHandle, on: bool) { if on { tell(Msg::Front); } let _ = app.emit("desktop-front", json!({ "on": on })); }
/// One command with files, as the page sends it with `desktop_menu "do …"`.
pub fn work_on(app: &AppHandle, what: &str, paths: Vec<String>, to: Option<String>, name: Option<String>) -> Result<Vec<String>, String> {
    let what = serde_json::from_value(json!(what)).map_err(|_| "The desktop cannot do that.")?;
    act(app, &Work { id: 0, what: Some(what), paths, to, name })
}
pub fn save(app: &AppHandle, spots: Vec<Spot>, sort: String, icon: u32) -> Result<(), String> {
    let new = Kept { spots, sort, icon }.clean();
    let mut kept = lock(&KEPT); // held while writing: the last one wins in the file, too
    if kept.as_ref() == Some(&new) { return Ok(()); }
    new.write(&app.state::<AppState>().dir)?;
    *kept = Some(new);
    Ok(())
}

// ---------- commands ----------
/// Also sent as the event `desktop-changed`.
#[tauri::command]
pub async fn desktop_state(app: AppHandle) -> Result<State, String> {
    run(move || {
        let now = state_now(&app);
        GIVEN.store(now.icons, SeqCst);
        Ok(now)
    })
    .await
}

#[tauri::command]
pub async fn desktop_save(app: AppHandle, spots: Vec<Spot>, sort: String, icon: u32) -> Result<(), String> {
    run(move || save(&app, spots, sort, icon)).await
}

/// Work with files: what `file_do` and `file_drag` do for a window of the Finder.
#[derive(Debug, Deserialize)]
struct Work { id: u64, #[serde(default)] what: Option<What>, paths: Vec<String>, #[serde(default)] to: Option<String>, #[serde(default)] name: Option<String> }
fn work(text: &str) -> Result<Work, String> { serde_json::from_str(text).map_err(|_| "The desktop cannot do that.".into()) }

/// A shortcut to a folder opens in our own Finder and not in Explorer.
fn leads_to(path: &str) -> Option<String> {
    let p = folder::full(path).ok()?;
    if folder::is_dir(path) { return Some(path.into()); }
    if !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) { return None; }
    folder::target(&p).filter(|t| t.is_dir()).map(|t| t.to_string_lossy().into_owned())
}
/// As in the Finder: our windows for copying and for names that are taken, and the tags go along. So the answer may come late, and it is the empty
/// error when the user said stop. A file with a program of its own (Get Info) opens with that.
fn act(app: &AppHandle, w: &Work) -> Result<Vec<String>, String> {
    act_with(w, app.state::<AppState>().safe, &|dir| finder::open(app, Some(dir)), &|what, files| {
        let left = if what == What::Open { finder::open_own(app, files.to_vec()) } else { files.to_vec() };
        // Whatever Windows shows for it must not take the desktop along to the front.
        let made = if what == What::Open && left.is_empty() { Ok(Vec::new()) } else { finder::act(app, deskicons::asker(), what, &left, w.to.as_deref(), w.name.as_deref()) };
        if !LIFTED.load(SeqCst) {
            deskicons::sink(WINDOW.load(SeqCst));
            tell(Msg::Look); // it is hidden now if that failed, and then somebody has to lay it again
        }
        made
    })
}
type Does<'a> = &'a dyn Fn(What, &[String]) -> Result<Vec<String>, String>;
fn act_with(w: &Work, safe: bool, opens: &dyn Fn(&str) -> Result<(), String>, does: Does) -> Result<Vec<String>, String> {
    let what = w.what.ok_or("The desktop cannot do that.")?;
    if safe && what != What::Open { return Err(SAFE.into()); }
    let (mut dirs, mut files) = (Vec::new(), Vec::new());
    for p in &w.paths { match if what == What::Open { leads_to(p) } else { None } { Some(d) => dirs.push(d), None => files.push(p.clone()) } }
    ops::check(what, &files, w.to.as_deref(), &|| {})?;
    for d in &dirs { opens(d)?; }
    if !dirs.is_empty() && files.is_empty() { return Ok(Vec::new()); }
    does(what, &files)
}
/// Hidden files, without those that Windows hides from everybody (hidden and system: Explorer has a switch of its own for them).
pub fn faint(paths: Vec<String>) -> Vec<String> {
    let both = (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM).0;
    paths.into_iter().filter(|p| std::fs::symlink_metadata(p).is_ok_and(|m| m.file_attributes() & both != both)).collect()
}

/// `what`: a word of the desktop menu that needs Windows, "wallpaper" or "display"; "ready" once the page has drawn the user's own files,
/// "unread" while it cannot; "done" when it was over our own desktop and nobody writes there any more; and, only from the desktop itself, "do {…}", "drag {…}" and "faint {…}" (see `Work`). These answer with the event `desktop-did` { id, made } first.
#[tauri::command]
pub async fn desktop_menu(app: AppHandle, window: WebviewWindow, what: String) -> Result<(), String> {
    let (word, more) = what.split_once(' ').unwrap_or((&what, ""));
    let mine = window.label() == LABEL;
    let did = |id: u64, made: Value| { let _ = app.emit_to(LABEL, "desktop-did", json!({ "id": id, "made": made })); };
    match word {
        "ready" if mine => { tell(if ours() { Msg::Arrived } else { Msg::Ready }); Ok(()) }
        "unread" if mine => { if !ours() { tell(Msg::Unread); } Ok(()) }
        "done" if mine => { tell(Msg::Done); Ok(()) }
        "faint" if mine => {
            let w = work(more)?;
            let id = w.id;
            let made = run(move || Ok(faint(w.paths))).await?;
            did(id, json!(made));
            Ok(())
        }
        "wallpaper" => { let app = app.clone(); run(move || commands::open_settings(&app, Some("Wallpaper".into()))).await }
        "display" => commands::launch(app, "ms-settings:display".into(), None).await,
        "do" if mine => {
            let (w, app2) = (work(more)?, app.clone());
            let id = w.id;
            let made = run(move || act(&app2, &w)).await?;
            did(id, json!(made));
            Ok(())
        }
        // The page moves its icons itself. This ends when the button is let go ("here") or the mouse is over another window ("out").
        "out" if mine => {
            let id = work(more)?.id;
            let how = run(|| Ok(way_out(buttons_held, over_ours, Duration::from_millis(25)))).await?;
            did(id, json!([how]));
            Ok(())
        }
        "drag" if mine => {
            if app.state::<AppState>().safe { return Err(SAFE.into()); }
            let w = work(more)?;
            let id = w.id;
            let how = run(move || drag(&w.paths)).await?;
            did(id, json!([how]));
            Ok(())
        }
        _ => Err("The desktop cannot do that.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The page of the desktop is made in one place, `page`, and only two ways lead there: the old pages (MAC_INTO_PC_WEB=1), and editing.
    #[test]
    fn no_page_of_the_desktop_while_we_draw_it() {
        assert_eq!(ours(), native::on(), "\"desktop\" is in PARTS");
        let all = include_str!("desktop.rs");
        let code = all.split("#[cfg(test)]\nmod tests").next().unwrap();
        assert_eq!(code.matches("WebviewUrl::App(\"desktop.html\"").count(), 1);
        assert_eq!(code.matches("self.page(").count(), 2);
        let make = code.split("fn make(&mut self)").nth(1).unwrap();
        assert!(make.find("if ours() { return self.make_ours(); }").unwrap() < make.find("self.page(false, None)").unwrap());
        assert!(code.split("fn welcome(").nth(1).unwrap().contains("self.page(true, seed)"));
    }

    #[test]
    fn an_icon_leaves_the_desktop_only_with_the_button_down() {
        use std::cell::Cell;
        let run = |held: usize, ours: &[bool]| { let (n, m) = (Cell::new(0), Cell::new(0)); way_out(|| { n.set(n.get() + 1); n.get() <= held }, || { m.set(m.get() + 1); ours.get(m.get() - 1).copied().unwrap_or(true) }, Duration::ZERO) };
        assert_eq!(run(0, &[false]), "here", "let go before anybody looked");
        assert_eq!(run(9, &[]), "here");
        assert_eq!(run(9, &[true, false, true, false, true]), "here", "something passed by");
        assert_eq!(run(9, &[true, true, false, false]), "out");
        assert_eq!(run(3, &[true, true, false, false]), "here", "let go just then");
    }

    #[test]
    fn what_comes_next_for_the_window() {
        let h = || Hand { icons: Icons::Shown, following: false, made: false, same_scale: true, ready: false, late: false, lies: false, resting: false, widgets: false, lifted: false, ends: false };
        // The way in: no moment without icons.
        assert_eq!(todo(&h()), Todo::Make);
        assert_eq!(todo(&Hand { made: true, ..h() }), Todo::Rest, "its page is on its way, the icons of Windows show");
        assert_eq!(todo(&Hand { made: true, ready: true, ..h() }), Todo::Hide);
        let up = || Hand { icons: Icons::Hidden, following: true, made: true, ready: true, lies: true, ..h() };
        assert_eq!(todo(&Hand { lies: false, ..up() }), Todo::Lay);
        assert_eq!(todo(&up()), Todo::Rest);
        // Explorer restarts: it takes the window along, or leaves it somewhere else.
        assert_eq!(todo(&Hand { icons: Icons::Away, lies: false, ..up() }), Todo::Rest);
        assert_eq!(todo(&Hand { made: false, lies: false, ..up() }), Todo::Back, "ours are gone: those of Windows first");
        // The user has switched off the icons of Windows.
        assert_eq!(todo(&Hand { icons: Icons::Off, ..h() }), Todo::Hide, "to hear when that changes");
        assert_eq!(todo(&Hand { icons: Icons::Off, following: true, ..h() }), Todo::Rest);
        assert_eq!(todo(&Hand { icons: Icons::Off, ..up() }), Todo::Drop);
        // What goes wrong.
        // The icons of Windows are back before the window goes, and hidden again only when the page of the new one is ready.
        assert_eq!(todo(&Hand { same_scale: false, ..up() }), Todo::Back);
        let back = || Hand { icons: Icons::Shown, following: false, ..up() };
        assert_eq!(todo(&Hand { same_scale: false, ..back() }), Todo::Drop);
        assert_eq!(todo(&Hand { made: false, ready: false, lies: false, ..back() }), Todo::Make);
        assert_eq!(todo(&Hand { ready: false, lies: false, ..back() }), Todo::Rest);
        assert_eq!(todo(&back()), Todo::Hide);
        assert_eq!(todo(&Hand { late: true, ..up() }), Todo::Back);
        assert_eq!(todo(&Hand { late: true, ..back() }), Todo::GiveUp);
        assert!(may_ask(None) && !may_ask(Some(Duration::from_secs(29))) && may_ask(Some(Duration::from_secs(30))));
        assert_eq!(todo(&Hand { resting: true, ..h() }), Todo::Rest);
        assert!(patience(1) < patience(4) && patience(40) == patience(9));
        // Right after the longest rest it goes on counting; one bad moment hours later is the first again.
        assert_eq!((tries_now(0, None), tries_now(9, Some(patience(9))), tries_now(9, Some(Duration::from_secs(3600)))), (1, 10, 1));
        assert_eq!(tries_now(9, Some(patience(9) + LOADS + patience(9))), 10, "a page that never draws");
        assert!(asks(Signal::Resumed) && asks(Signal::Locked(false)) && !asks(Signal::Locked(true)) && !asks(Signal::Power));
    }

    /// Every state there is, by its bits.
    fn hands() -> impl Iterator<Item = Hand> {
        [Icons::Shown, Icons::Hidden, Icons::Off, Icons::Away].into_iter().flat_map(|icons| (0..1024u32).map(move |n| {
            let b = |i: u32| n >> i & 1 == 1;
            Hand { icons, following: b(0), made: b(1), same_scale: b(2), ready: b(3), late: b(4), lies: b(5), resting: b(6), widgets: b(7), lifted: b(8), ends: b(9) }
        }))
    }

    #[test]
    fn while_it_is_lifted_it_only_stays_or_comes_down() {
        for h in hands().filter(|h| h.lifted) {
            let well = h.widgets && h.made && h.same_scale && !h.late && !h.ends;
            assert_eq!(todo(&h), if well { Todo::Rest } else { Todo::PutDown });
        }
        assert!(hands().filter(|h| !h.lifted).all(|h| todo(&h) != Todo::PutDown));
        // Explorer restarts and leaves the window alive: it stays up until the editing ends, and is laid on the new desktop then.
        let up = || Hand { icons: Icons::Hidden, following: true, made: true, same_scale: true, ready: true, late: false, lies: false, resting: false, widgets: true, lifted: true, ends: false };
        assert_eq!((todo(&up()), todo(&Hand { ends: true, ..up() }), todo(&Hand { lifted: false, ..up() })), (Todo::Rest, Todo::PutDown, Todo::Lay));
        assert_eq!(todo(&Hand { made: false, ..up() }), Todo::PutDown, "Explorer took it along");
        assert!(ends(Signal::Display) && ends(Signal::Locked(true)) && !ends(Signal::Locked(false)) && !ends(Signal::Explorer) && !ends(Signal::Power));
    }

    #[test]
    fn widgets_need_no_icons() {
        let off = || Hand { icons: Icons::Off, following: false, made: false, same_scale: true, ready: false, late: false, lies: false, resting: false, widgets: true, lifted: false, ends: false };
        // The way in, with nothing to hide but somebody to hear when the icons are wanted again.
        assert_eq!(todo(&off()), Todo::Make);
        assert_eq!(todo(&Hand { made: true, ..off() }), Todo::Rest);
        assert_eq!(todo(&Hand { made: true, ready: true, ..off() }), Todo::Hide);
        assert_eq!(todo(&Hand { made: true, ready: true, following: true, ..off() }), Todo::Lay);
        assert_eq!(todo(&Hand { made: true, ready: true, following: true, lies: true, ..off() }), Todo::Rest);
        // The widgets are switched on, or off, while the icons are off.
        assert_eq!(todo(&Hand { following: true, ..off() }), Todo::Back);
        assert_eq!(todo(&Hand { made: true, ready: true, following: true, lies: true, widgets: false, ..off() }), Todo::Drop);
        assert_eq!(todo(&Hand { following: true, widgets: false, ..off() }), Todo::Rest);
        // With icons the widgets change nothing.
        for h in hands().filter(|h| h.icons != Icons::Off && !h.lifted && h.widgets) { let with = todo(&h); assert_eq!(todo(&Hand { widgets: false, ..h }), with); }
        assert!(switched(Icons::Hidden, Icons::Off, true) && !switched(Icons::Hidden, Icons::Off, false), "without widgets as before");
        assert!(switched(Icons::Off, Icons::Hidden, false) && switched(Icons::Off, Icons::Shown, true) && !switched(Icons::Off, Icons::Off, true));
        assert!(!switched(Icons::Away, Icons::Off, true) && !switched(Icons::Shown, Icons::Off, true), "a new Explorer shows its icons a moment later");
    }

    #[test]
    fn who_can_see_the_widgets() {
        assert!(seen(false, false, || false) && !seen(false, false, || true));
        assert!(!seen(true, false, || panic!("nobody is there")) && seen(false, true, || panic!("it lies over all of them")) && !seen(true, true, || false));
        let every = Some(Duration::from_secs(2));
        assert_eq!((looks_again(true, false, false), looks_again(false, false, false), looks_again(true, true, false), looks_again(true, false, true)), (every, None, None, None));
        assert!(opens(r#"{"open":true}"#, "open") && !opens(r#"{"open":false,"apps":[]}"#, "open") && !opens(r#"{"open":false,"apps":[]}"#, "apps"));
        assert!(opens(r#"{"open":false,"apps":[{"name":"A"}]}"#, "apps") && opens(r#"{"v":3}"#, "v") && !opens("null", "v") && !opens("", "on"));
    }

    #[test]
    fn a_window_in_front_that_is_ours_or_not() {
        assert!(stays(0, 77) && stays(77, 77));
        let desktop = unsafe { windows::Win32::UI::WindowsAndMessaging::GetDesktopWindow() }.0 as i64;
        assert!(!stays(desktop, 77), "of another process");
        assert!(!stays(deskicons::asker(), 77), "ours, but another one");
        assert!(!shows(0) && !shows(deskicons::asker()), "hidden");
        put_down(); // not up: comes back at once
        for e in [NO_DESKTOP, NO_WIDGETS, NOT_NOW] { assert!(e.len() < 91 && e.ends_with('.')); }
    }

    #[test]
    fn places_come_back_and_nonsense_does_not() {
        let dir = std::env::temp_dir().join(format!("vt-desktop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(Kept::read(&dir), Kept::default(), "the first time");
        let s = |path: &str, col, row| Spot { path: path.into(), col, row };
        let kept = Kept { spots: vec![s("C:\\d\\a.txt", 0, 1), s("c:\\D\\A.txt", 3, 3), s("", 0, 0), s("C:\\d\\b", 9999, 0), s("C:\\d\\c", 2, 0)], sort: "colour".into(), icon: 5000 }.clean();
        assert_eq!(kept, Kept { spots: vec![s("C:\\d\\a.txt", 0, 1), s("C:\\d\\c", 2, 0)], sort: "none".into(), icon: 128 });
        kept.write(&dir).unwrap();
        assert_eq!(Kept::read(&dir), kept);
        assert!(!dir.join("desktop.json.tmp").exists());
        std::fs::write(dir.join("desktop.json"), "{ \"icon\": 48 }").unwrap();
        assert_eq!(Kept::read(&dir), Kept { icon: 48, ..Kept::default() });
        std::fs::write(dir.join("desktop.json"), "not json").unwrap();
        assert_eq!(Kept::read(&dir), Kept::default());
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(kept.write(&dir).unwrap_err().ends_with('.'));
    }

    #[test]
    fn the_end_of_the_page_is_heard() {
        unsafe extern "system" fn kind<const K: i32>(_: *mut *const FailedArgs, out: *mut i32) -> HRESULT { unsafe { *out = K }; S_OK }
        let args = |kind| FailedArgs { unknown: [0; 3], kind };
        let (tx, rx) = mpsc::channel();
        *lock(&TELL) = Some(tx);
        let me = Mourner::new(77, ended);
        let calls = unsafe { (*me).calls };
        let mut other = std::ptr::null_mut();
        unsafe {
            assert_eq!(((calls.query)(me, &Mourner::ID, &mut other), other), (S_OK, me));
            assert_eq!((calls.query)(me, &GUID::from_u128(5), &mut other), E_NOINTERFACE);
            for a in [args(kind::<0>), args(kind::<1>), args(kind::<2>), args(kind::<6>)] { let mut a: *const FailedArgs = &a; let _ = (calls.invoke)(me, std::ptr::null_mut(), &mut a); }
            assert_eq!(((calls.release)(me), (calls.release)(me)), (1, 0));
        }
        lock(&TELL).take();
        let told: Vec<Msg> = rx.iter().collect();
        assert!(matches!(told[..], [Msg::Died(77), Msg::Died(77), Msg::Front]), "{}", told.len());
    }

    #[test]
    fn windows_asks_with_an_owner_of_its_own() {
        let h = deskicons::asker();
        assert!(alive(h) && h == deskicons::asker() && h != WINDOW.load(SeqCst));
        assert!(!unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(HWND(h as _)) }.as_bool());
    }

    #[test]
    fn what_windows_shows_besides_files() {
        let all = Shows { computer: true, home: true, network: true, trash: true, hidden: false };
        let kinds = |s, bin| system(s, Some("C:\\Users\\Sam".into()), bin).into_iter().map(|s| s.kind).collect::<Vec<_>>();
        assert_eq!(kinds(all, false), ["computer", "home", "network", "trash"]);
        assert_eq!(kinds(all, true), ["computer", "home", "network"], "the Trash is in the dock");
        assert!(kinds(Shows::default(), false).is_empty());
        assert_eq!(system(all, Some("C:\\Users\\Sam\\".into()), true)[1].name, "Sam");
        let dir = std::env::temp_dir().join(format!("vt-faint-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |name: &str, a: u32| {
            let p = dir.join(name).to_string_lossy().into_owned();
            std::fs::write(&p, "x").unwrap();
            unsafe { windows::Win32::Storage::FileSystem::SetFileAttributesW(&windows::core::HSTRING::from(&p), windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(a)) }.unwrap();
            p
        };
        let (hidden, never) = (file("a.txt", 2), file("b.sys", 6));
        assert_eq!(faint(vec![hidden.clone(), never, "C:\\gone".into()]), [hidden]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn work_with_files_goes_the_way_of_the_finder() {
        let dir = std::env::temp_dir().join(format!("vt-desk-act-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Plans")).unwrap();
        std::fs::write(dir.join("a.txt"), "x").unwrap();
        let at = |n: &str| dir.join(n).to_string_lossy().into_owned();
        let of = |what: What, paths: &[&str]| Work { id: 1, what: Some(what), paths: paths.iter().map(|n| at(n)).collect(), to: Some(at("Plans")), name: Some("move".into()) };
        let (opened, done) = (Mutex::new(Vec::new()), Mutex::new(Vec::new()));
        let go = |w: &Work, safe: bool, answer: Result<Vec<String>, String>| {
            for l in [&opened, &done] { lock(l).clear(); }
            let made = act_with(w, safe, &|d| { lock(&opened).push(d.to_string()); Ok(()) }, &|what, files| { lock(&done).extend(files.iter().map(|f| format!("{what:?} {f}"))); answer.clone() });
            (made, lock(&opened).clone(), lock(&done).clone())
        };
        let new = Ok(vec![at("Plans\\a.txt")]);
        assert_eq!(go(&of(What::Drop, &["a.txt"]), false, new.clone()), (new.clone(), vec![], vec![format!("Drop {}", at("a.txt"))]));
        // Stop comes through as the empty error, which the page does not show.
        assert_eq!(go(&of(What::Drop, &["a.txt"]), false, Err(String::new())).0, Err(String::new()));
        // Folders open in our Finder, the rest with its program.
        assert_eq!(go(&of(What::Open, &["Plans", "a.txt"]), false, Ok(vec![])), (Ok(vec![]), vec![at("Plans")], vec![format!("Open {}", at("a.txt"))]));
        assert_eq!(go(&of(What::Open, &["Plans"]), true, new.clone()), (Ok(vec![]), vec![at("Plans")], vec![]));
        // Nothing is begun in a safe run, or with a file that is gone.
        for (w, safe) in [(of(What::Trash, &["a.txt"]), true), (of(What::Trash, &["gone.txt"]), false)] {
            let (made, opened, done) = go(&w, safe, new.clone());
            assert!(made.is_err_and(|e| !e.is_empty()) && opened.is_empty() && done.is_empty());
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn words_and_folders() {
        let w = work(r#"{"id":4,"what":"new-folder","paths":[],"to":"C:\\d"}"#).unwrap();
        assert_eq!((w.id, w.what, w.to.as_deref(), w.name), (4, Some(What::NewFolder), Some("C:\\d"), None));
        assert_eq!(work("{}").unwrap_err(), "The desktop cannot do that.");
        assert!(work(r#"{"id":4,"what":"shred","paths":[]}"#).is_err());
        assert!((1..=2).contains(&folders().len()));
        assert_eq!((dock_room(DockHide::Always, 54), dock_room(DockHide::Never, 54)), (10.0, 88.0));
        assert!(dock_room(DockHide::Maximized, 72) > 112.0, "a large dock covers no icon");
    }
}
