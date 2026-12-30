//! Mission Control: all open windows side by side, live.
//!
//! Two windows lie over each other: the stage (vt_win::thumbs) with the desktop and the live pictures, and above it our
//! see-through page with names, edges and clicks. One thread does everything in order; what comes next is decided by `Machine`.
use crate::{
    background::guard,
    commands::run,
    small,
    state::{self, lock, AppState},
    native::{self, browser},
    windows_ui::{self, part, px},
};
use desks::{Desk, Go};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    sync::{atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicUsize, Ordering::SeqCst}, mpsc::{channel, RecvTimeoutError, Sender}, Mutex},
    time::{Duration, Instant},
};
use tauri::{webview::NewWindowResponse, AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
use vt_win::{thumbs::{self, Event, Item, Stage}, Rect};
use windows::core::{w, BOOL};
use windows::Win32::Foundation::{HANDLE, HWND};
use windows::Win32::Graphics::Dwm::{DWMWA_BORDER_COLOR, DWMWA_CLOAK, DWMWA_COLOR_NONE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND};
use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindow, IsWindowVisible, SetForegroundWindow, SetPropW, SetWindowPos, GW_HWNDNEXT, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
};

mod desks;

/// So long the page may take to say where the pictures go, once its window is there.
const PATIENCE: Duration = Duration::from_secs(3);
/// The same for a page that has never answered yet: it may still be loading, on a slow PC for a while.
const FIRST: Duration = Duration::from_secs(10);
/// So long the UI thread may take to answer before it counts as busy.
const BUSY: Duration = Duration::from_millis(500);
/// While it is open the page asks for the state every second. After so long without that it is dead.
const LIFE: Duration = Duration::from_secs(3);
/// The way back takes 280 ms.
const WAY_BACK: Duration = Duration::from_secs(1);
/// Windows puts a window of its own in front for a moment while the focus passes.
const SETTLE: Duration = Duration::from_millis(120);
/// The page is made some time after the start, so that the first opening does not wait for it.
const EARLY: Duration = Duration::from_secs(12);
/// A small picture of a window in the strip: at most so many px wide, and so long its program may take to paint it.
const MINI: u32 = 320;
const PAINTS: Duration = Duration::from_millis(500);
/// So many programs may hang while they paint. Then there are no more pictures.
const PAINTERS: usize = 2;
const SAFE: &str = "This does nothing in a safe run.";

// ---------- what comes next, without Windows ----------
/// Css px of the screen. Minimised windows are not among them: they are in the Dock.
#[derive(Debug, Clone, Serialize, PartialEq)]
struct Win { hwnd: i64, title: String, app_name: String, target: String, ours: bool, x: f64, y: f64, w: f64, h: f64 }

/// Css px of the screen. `hwnd` 0: the small picture of the desktop.
#[derive(Debug, Clone, Copy, Deserialize, PartialEq)]
struct Slot { hwnd: i64, x: f64, y: f64, w: f64, h: f64 }
impl Slot {
    /// None: that is no place. Never left out for being small: a window without a place stays as large as it is, over all others.
    fn sane(self) -> Option<Slot> {
        let real = [self.x, self.y, self.w, self.h].iter().all(|v| v.is_finite() && v.abs() < 1e5);
        real.then_some(Slot { w: self.w.max(1.0), h: self.h.max(1.0), ..self })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
enum Phase {
    #[default]
    Closed,
    /// On the screen, but the page has not said yet where the pictures go.
    Asked,
    Open,
    /// Everything is on its way back.
    Back,
}

#[derive(Debug, PartialEq)]
enum Say {
    Open(Vec<Win>),
    /// Both windows are on the screen.
    Shown,
    Place(Vec<Slot>),
    /// The pointer carries a window: it is here now.
    Carry(Slot),
    /// The page has asked for something: it lives.
    Alive,
    Close(Option<i64>),
    Desk(Go),
    /// A window has gone to another desktop: this is what lies on them now.
    Desks(Vec<Desk>),
    /// Another program came to the front: it keeps the focus.
    Left,
    Gone(i64),
    /// All pictures are back at their true places.
    Arrived,
    /// Monitors changed, the PC was locked, Mac_into_pc closes.
    Broken,
    /// The time of this phase is over. `ui`: the UI thread answers. While it does not, a page that is well cannot be heard either.
    Late { ui: bool },
}

#[derive(Debug, PartialEq)]
enum Act {
    Show,
    /// Tell the page what there is.
    Tell,
    Place(Vec<Slot>),
    Carry(Slot),
    Desks(Vec<Desk>),
    Remove(i64),
    /// All back to their true places, this one above the others.
    Back(Option<i64>),
    /// Bring this window to the front, or the one that was there before.
    Front(Option<i64>),
    /// Both windows away, at once.
    Off,
    /// To another desktop, now that nothing of ours is in the way.
    Desk(Go),
    /// The page is dead: away with its window. The next opening makes a new one.
    Bury,
}

#[derive(Default)]
struct Machine {
    phase: Phase,
    windows: Vec<Win>,
    then: Option<Go>,
    until: Option<Instant>,
    /// This page has answered before.
    known: bool,
}
impl Machine {
    fn enter(&mut self, phase: Phase, until: Option<Instant>) { (self.phase, self.until) = (phase, until); }

    fn has(&self, hwnd: i64) -> bool { self.windows.iter().any(|w| w.hwnd == hwnd) }

    fn close(&mut self, hwnd: Option<i64>, focus: bool, now: Instant) -> Vec<Act> {
        let top = hwnd.filter(|&h| self.has(h));
        self.enter(Phase::Back, Some(now + WAY_BACK));
        let mut acts = vec![Act::Tell, Act::Back(top)];
        // Under the pictures, so nobody sees the windows change their order.
        if focus { acts.push(Act::Front(top)); }
        acts
    }

    fn off(&mut self) -> Vec<Act> {
        self.enter(Phase::Closed, None);
        self.windows.clear();
        let mut acts = vec![Act::Off];
        acts.extend(self.then.take().map(Act::Desk));
        acts
    }

    /// The page is dead, unless the UI thread was only too busy to pass on what it said.
    fn bury(&mut self, ui: bool) -> Option<Act> {
        if !ui { return None; }
        self.known = false;
        Some(Act::Bury)
    }

    fn say(&mut self, what: Say, now: Instant) -> Vec<Act> {
        use Phase::*;
        self.known |= matches!(what, Say::Place(_) | Say::Alive);
        match (self.phase, what) {
            (Closed, Say::Open(windows)) => {
                self.windows = windows;
                self.enter(Asked, None); // the time begins when the window is there: making it may take a while
                vec![Act::Show]
            }
            (Asked, Say::Shown) => {
                self.until = Some(now + if self.known { PATIENCE } else { FIRST });
                vec![Act::Tell]
            }
            (Asked | Open, Say::Open(_)) => self.close(None, true, now), // the same key again
            (Asked | Open, Say::Place(slots)) => {
                let slots = slots.into_iter().filter_map(Slot::sane).filter(|s| s.hwnd == thumbs::DESKTOP || self.has(s.hwnd)).collect();
                self.enter(Open, Some(now + LIFE));
                vec![Act::Place(slots)]
            }
            (Open, Say::Carry(slot)) => slot.sane().filter(|s| self.has(s.hwnd)).map(Act::Carry).into_iter().collect(),
            (Open, Say::Desks(desks)) => vec![Act::Desks(desks), Act::Tell],
            (Open, Say::Alive) => {
                self.until = Some(now + LIFE);
                Vec::new()
            }
            (Asked | Open, Say::Close(hwnd)) => self.close(hwnd, true, now),
            // The desktop that comes has a window of its own in front.
            (Open, Say::Desk(go)) => {
                self.then = Some(go);
                self.close(None, false, now)
            }
            (Asked | Open, Say::Left) => self.close(None, false, now),
            (Asked | Open, Say::Gone(hwnd)) if self.has(hwnd) => {
                self.windows.retain(|w| w.hwnd != hwnd);
                vec![Act::Remove(hwnd), Act::Tell]
            }
            (Back, Say::Gone(hwnd)) => vec![Act::Remove(hwnd)],
            // Before there is anything to go back from. A page that is dead must not keep the screen.
            (Asked, Say::Late { ui }) => {
                let mut acts = self.off();
                acts.extend([Act::Tell, Act::Front(None)]);
                acts.extend(self.bury(ui));
                acts
            }
            // It died later: nobody can click any more.
            (Open, Say::Late { ui }) => {
                let mut acts = self.close(None, true, now);
                acts.extend(self.bury(ui));
                acts
            }
            (Back, Say::Arrived | Say::Late { .. }) => self.off(),
            (Asked | Open | Back, Say::Broken) => {
                self.then = None;
                let mut acts = self.off();
                acts.push(Act::Tell);
                acts
            }
            _ => Vec::new(),
        }
    }
}

// ---------- the thread ----------
enum Msg { Open(Sender<Result<(), String>>), Say(Say), Quit(Sender<()>) }

static WORKER: Mutex<Option<Sender<Msg>>> = Mutex::new(None);
/// What the page was told last.
static NOW: Mutex<Option<Value>> = Mutex::new(None);
static MAKING: Mutex<()> = Mutex::new(());
/// From the opening until the windows fly back.
static ON: AtomicBool = AtomicBool::new(false);
/// Is it on the screen? Then the dock shows also over a maximized window (mouse.rs).
pub fn on_screen() -> bool { ON.load(SeqCst) }

fn send(msg: Msg) -> bool { lock(&WORKER).as_ref().is_some_and(|tx| tx.send(msg).is_ok()) }
fn closed() -> Value { serde_json::json!({ "open": false, "windows": [] }) }

struct Worker { app: AppHandle, machine: Machine, stage: Option<Stage>, before: isize, turn: u64, desks: Vec<Desk> }
impl Worker {
    fn open(&mut self) -> Result<(), String> {
        match self.machine.phase {
            Phase::Closed => {}
            Phase::Back => return Ok(()), // the key was pressed too fast
            _ => return self.say(Say::Open(Vec::new())),
        }
        if screen_taken() { return Err("Mission Control waits until the full-screen window is closed.".into()); }
        crate::desktop::put_down();
        self.before = in_front();
        for label in ["panel", "search", "apps", "launchpad"] { windows_ui::hide(&self.app, label); }
        let windows = gather(&self.app);
        let (monitor, k) = *lock(&self.app.state::<AppState>().monitor);
        self.desks = desks::read(monitor, k);
        self.say(Say::Open(windows))?;
        self.say(Say::Shown)
    }

    fn say(&mut self, what: Say) -> Result<(), String> {
        for act in self.machine.say(what, Instant::now()) {
            let done = guard(|| self.act(act)).unwrap_or_else(|| Err("Mission Control did not open. Try again.".into()));
            if let Err(e) = done {
                for act in self.machine.say(Say::Broken, Instant::now()) { let _ = guard(|| self.act(act)); }
                return Err(e);
            }
        }
        Ok(())
    }

    fn act(&mut self, act: Act) -> Result<(), String> {
        let (monitor, k) = *lock(&self.app.state::<AppState>().monitor);
        match act {
            Act::Show => {
                self.show(monitor, k)?;
                ON.store(true, SeqCst);
            }
            Act::Tell => self.tell(monitor, k),
            Act::Place(slots) => if let Some(s) = &self.stage { s.place(slots.iter().map(|s| (s.hwnd, real(s, monitor, k))).collect()); },
            Act::Carry(slot) => if let Some(s) = &self.stage { s.carry(slot.hwnd, real(&slot, monitor, k)); },
            Act::Desks(desks) => self.desks = desks,
            Act::Remove(hwnd) => if let Some(s) = &self.stage { s.remove(hwnd); },
            Act::Back(top) => {
                ON.store(false, SeqCst);
                menu_bar_up(&self.app);
                if let Some(s) = &self.stage { s.back(top); }
            }
            Act::Front(Some(hwnd)) => if !vt_win::focus_window(hwnd) { state::log("the window did not come to the front"); },
            Act::Front(None) => self.front_again(),
            Act::Off => {
                ON.store(false, SeqCst);
                if let Some(s) = &self.stage { s.hide(); }
                // Hiding waits for the UI thread. Should that hang, the page must not stay on top and take the clicks.
                cloak_page(true);
                menu_bar_up(&self.app);
                if let Some(w) = self.app.get_webview_window(&label()) { let _ = w.hide(); }
            }
            Act::Bury => {
                cloak_page(true);
                PAGE.store(0, SeqCst);
                let dead = self.app.get_webview_window(&label());
                TURN.fetch_add(1, SeqCst); // the old name is only free once the window is really gone
                if let Some(w) = dead { let _ = w.destroy(); }
            }
            Act::Desk(go) => {
                crate::background::aside(move || if let Some(Err(e)) = guard(|| desks::go(go)) { state::log(&e); });
            }
        }
        Ok(())
    }

    fn show(&mut self, monitor: Rect, k: f64) -> Result<(), String> {
        let sorry = |e: String| state::plain(e, "Mission Control did not open. Try again.");
        if self.stage.is_none() { self.stage = Some(thumbs::stage(heard).map_err(sorry)?); }
        let _page = browser::making();
        if self.app.get_webview_window(&label()).is_none() { self.machine.known = false; } // it went with the browser: the new one may take its time
        let page = window(&self.app)?;
        let h = windows_ui::hwnd(&page).ok_or("Mission Control did not open. Try again.")?;
        let raw = h.0 as i64;
        windows_ui::place(&page, monitor);
        cloak_page(false);
        windows_ui::come_up(&page).map_err(sorry)?; // it is still empty
        // Coming to the front has put it above everything. The dock stays above; the menu bar goes, as on the Mac: the strip has its place.
        if let Some(dock) = part(&self.app, "dock") { under(h, dock); }
        if let Some(menus) = part(&self.app, "menubar") { under(menus, h); }
        let items = self.machine.windows.iter().filter_map(|w| {
            Some(Item { hwnd: w.hwnd, at: thumbs::frame(w.hwnd)? })
        });
        let items = items.collect();
        if self.stage.as_ref().is_some_and(|s| s.show(items, monitor, k, raw)) { return Ok(()); }
        self.stage = None; // its thread has ended: a new one next time
        Err("Mission Control did not open. Try again.".into())
    }

    fn tell(&mut self, monitor: Rect, k: f64) {
        self.turn += 1;
        let open = matches!(self.machine.phase, Phase::Asked | Phase::Open);
        let now = if open {
            let st = self.app.state::<AppState>();
            let icon = lock(&st.settings).icon_size;
            let area = area(monitor, windows_ui::work_area(&st), k, icon);
            serde_json::json!({ "open": true, "turn": self.turn, "windows": self.machine.windows, "desks": self.desks, "area": area, "screen": { "w": monitor.w as f64 / k, "h": monitor.h as f64 / k } })
        } else {
            serde_json::json!({ "open": false, "turn": self.turn, "windows": [] })
        };
        *lock(&NOW) = Some(now.clone());
        let _ = self.app.emit("mission-changed", now);
    }

    /// The focus goes back to where it was.
    fn front_again(&self) {
        let before = HWND(self.before as _);
        let there = !before.is_invalid() && unsafe { IsWindowVisible(before) }.as_bool();
        if there && unsafe { SetForegroundWindow(before) }.as_bool() { return; }
        if let Some(w) = self.machine.windows.first() { vt_win::focus_window(w.hwnd); }
    }
}

/// Does the UI thread answer?
fn answers(app: &AppHandle) -> bool {
    let (tx, rx) = channel();
    app.run_on_main_thread(move || { let _ = tx.send(()); }).is_ok() && rx.recv_timeout(BUSY).is_ok()
}

/// From the thread of the stage: only passes it on.
fn heard(event: Event) {
    match event {
        Event::Back => { send(Msg::Say(Say::Arrived)); }
        Event::Esc => { send(Msg::Say(Say::Close(None))); }
        Event::Broken => { send(Msg::Say(Say::Broken)); }
        Event::Gone(hwnd) => { send(Msg::Say(Say::Gone(hwnd))); }
        Event::Front(_) => left_later(),
        Event::NoEsc => state::log("another program has the Esc key, so only the page of Mission Control hears it"),
    }
}

/// Looks a moment later whether the focus is really somewhere else.
fn left_later() {
    crate::background::aside(|| {
        std::thread::sleep(SETTLE);
        let ours = PAGE.load(SeqCst);
        if ours != 0 && in_front() != ours { send(Msg::Say(Say::Left)); }
    });
}
/// The window of the page. Kept here because asking Tauri for it waits for the UI thread.
static PAGE: AtomicIsize = AtomicIsize::new(0);
/// How many pages have died: each one gets a name of its own.
static TURN: AtomicU32 = AtomicU32::new(0);
fn label() -> String {
    match TURN.load(SeqCst) { 0 => "mission".into(), n => format!("mission-{n}") }
}
/// Works from any thread, and whether or not the UI thread answers.
fn cloak_page(on: bool) {
    let h = HWND(PAGE.load(SeqCst) as _);
    if !h.is_invalid() { windows_ui::attribute(h, DWMWA_CLOAK, BOOL::from(on)); }
}

pub fn start(app: &AppHandle) {
    let (tx, rx) = channel();
    *lock(&WORKER) = Some(tx);
    let safe = app.state::<AppState>().safe;
    let theirs = app.clone();
    crate::background::aside(move || {
        let mut worker = Worker { app: theirs, machine: Machine::default(), stage: None, before: 0, turn: 0, desks: Vec::new() };
        let mut waiting = None; // a message that came while we asked the UI thread
        loop {
            let wait = worker.machine.until.map_or(Duration::from_secs(3600), |t| t.saturating_duration_since(Instant::now()));
            match waiting.take().map_or_else(|| rx.recv_timeout(wait), Ok) {
                Ok(Msg::Open(reply)) => {
                    let done = guard(|| worker.open()).unwrap_or_else(|| Err("Mission Control did not open. Try again.".into()));
                    let _ = reply.send(done);
                }
                Ok(Msg::Say(what)) => { let _ = worker.say(what); }
                Ok(Msg::Quit(done)) => {
                    let _ = worker.say(Say::Broken);
                    worker.stage = None;
                    let _ = done.send(());
                    return;
                }
                Err(RecvTimeoutError::Timeout) => {
                    if worker.machine.until.is_none() { continue; }
                    let asks = worker.machine.phase != Phase::Back;
                    let ui = asks && answers(&worker.app);
                    if ui {
                        // It may have been busy until just now: then what the page said comes in at this moment.
                        waiting = rx.recv_timeout(SETTLE).ok();
                        if waiting.is_some() { continue; }
                    }
                    state::log(match worker.machine.phase {
                        _ if asks && !ui => "Mac_into_pc is busy, so Mission Control is closed",
                        Phase::Asked => "the page of Mission Control did not answer, so it is closed",
                        Phase::Open => "the page of Mission Control gives no sign of life, so it is closed",
                        _ => "the way back from Mission Control took too long",
                    });
                    let _ = worker.say(Say::Late { ui });
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    });
    if safe { return; }
    let app = app.clone();
    crate::background::aside(move || {
        std::thread::sleep(EARLY);
        if !native::whole() && lock(&app.state::<AppState>().settings).mission && lock(&WORKER).is_some() { let _ = guard(|| window(&app)); }
    });
}

pub fn stop() {
    let Some(tx) = lock(&WORKER).take() else { return };
    let (done, end) = channel();
    if tx.send(Msg::Quit(done)).is_ok() { let _ = end.recv_timeout(Duration::from_millis(1200)); }
}

/// Opens it, or closes it when it is open. Waits until it is on the screen: never call it on the UI thread.
pub fn open(_app: &AppHandle) -> Result<(), String> {
    let (tx, rx) = channel();
    let busy = "Mission Control did not open. Try again.";
    if !send(Msg::Open(tx)) { return Err(busy.into()); }
    rx.recv_timeout(Duration::from_secs(12)).unwrap_or_else(|_| Err(busy.into()))
}

// ---------- commands ----------
#[tauri::command]
pub async fn mission_open(app: AppHandle) -> Result<(), String> { run(move || open(&app)).await }
/// { open: bool, windows: [{ hwnd, title, app_name, target, x, y, w, h }] } css px of the screen. Also sent as `mission-changed`.
/// More for the page: `turn` (one higher each time), `area` that is free, `screen`, and
/// `desks`: [{ id, name, now, windows: [{ hwnd, x, y, w, h }] }] from left to right (`windows` only of the others).
#[tauri::command]
pub async fn mission_state(_app: AppHandle) -> Result<Value, String> {
    send(Msg::Say(Say::Alive)); // only its own page asks: that is its sign of life
    Ok(lock(&NOW).clone().unwrap_or_else(closed))
}
/// Where the page wants the live pictures: [{ hwnd, x, y, w, h }] css px, all at once.
#[tauri::command]
pub async fn mission_place(_app: AppHandle, slots: Value) -> Result<(), String> {
    let slots: Vec<Slot> = serde_json::from_value(slots).map_err(|e| state::plain(e.to_string(), "Those are not places for windows."))?;
    if send(Msg::Say(Say::Place(slots))) { Ok(()) } else { Err("Mission Control is not running.".into()) }
}
/// The pointer carries a window: { hwnd, x, y, w, h } css px. It stays there until `mission_place` names it again.
#[tauri::command]
pub async fn mission_drag(_app: AppHandle, slot: Value) -> Result<(), String> {
    let slot: Slot = serde_json::from_value(slot).map_err(|e| state::plain(e.to_string(), "That is no place for a window."))?;
    if send(Msg::Say(Say::Carry(slot))) { Ok(()) } else { Err("Mission Control is not running.".into()) }
}
/// Lays a window on the desktop `id` of `desks`. Windows lets a program do that with its own windows only: for all others this is an error.
#[tauri::command]
pub async fn mission_move(app: AppHandle, hwnd: i64, id: String) -> Result<(), String> {
    if !lock(&NOW).as_ref().is_some_and(|n| told(n, hwnd)) { return Err("That window is no longer there.".into()); }
    run(move || {
        let st = app.state::<AppState>();
        if st.safe { return Err(SAFE.into()); }
        desks::carry(hwnd, &id)?;
        let (monitor, k) = *lock(&st.monitor);
        send(Msg::Say(Say::Desks(desks::read(monitor, k))));
        Ok(())
    })
    .await
}
/// Ends it, and brings `hwnd` to the front when there is one.
#[tauri::command]
pub async fn mission_close(_app: AppHandle, hwnd: Option<i64>) -> Result<(), String> {
    if send(Msg::Say(Say::Close(hwnd))) { Ok(()) } else { Err("Mission Control is not running.".into()) }
}
/// Ends it and goes to the desktop `id` of `desks`; without one a new desktop is made.
#[tauri::command]
pub async fn mission_desk(app: AppHandle, id: Option<String>) -> Result<(), String> {
    let known: Vec<Desk> = lock(&NOW).as_ref().and_then(|n| serde_json::from_value(n["desks"].clone()).ok()).unwrap_or_default();
    let Some(go) = way(&known, id.as_deref(), app.state::<AppState>().safe)? else { return mission_close(app, None).await };
    if send(Msg::Say(Say::Desk(go))) { Ok(()) } else { Err("Mission Control is not running.".into()) }
}
/// How to get to the desktop `id`. None: it is the one on the screen. A safe run changes nothing, so it stays there.
fn way(known: &[Desk], id: Option<&str>, safe: bool) -> Result<Option<Go>, String> {
    let go = match id {
        None => Go::New,
        Some(id) => match desks::steps(known, id).ok_or("That desktop is no longer there.")? {
            0 => return Ok(None),
            n => Go::Steps(n),
        },
    };
    if safe { Err(SAFE.into()) } else { Ok(Some(go)) }
}
/// A window of the strip as a small JPEG. Only of those that the page was told about, one after the other.
#[tauri::command]
pub async fn mission_shot(hwnd: i64) -> Result<tauri::ipc::Response, String> {
    run(move || {
        let sorry = || "That window has no picture.".to_string();
        if !lock(&NOW).as_ref().is_some_and(|n| told(n, hwnd)) { return Err(sorry()); }
        paint(hwnd).map(tauri::ipc::Response::new).ok_or_else(sorry)
    })
    .await
}
fn told(now: &Value, hwnd: i64) -> bool {
    let has = |v: &Value| v.as_array().is_some_and(|l| l.iter().any(|w| w["hwnd"] == hwnd));
    has(&now["windows"]) || now["desks"].as_array().is_some_and(|l| l.iter().any(|d| has(&d["windows"])))
}
/// The program that owns the window has to paint it, and may never answer.
fn paint(hwnd: i64) -> Option<Vec<u8>> {
    static BUSY: AtomicUsize = AtomicUsize::new(0);
    struct Done;
    impl Drop for Done { fn drop(&mut self) { BUSY.fetch_sub(1, SeqCst); } }
    if BUSY.fetch_add(1, SeqCst) >= PAINTERS { BUSY.fetch_sub(1, SeqCst); return None; }
    let done = Done;
    let (tx, rx) = channel();
    std::thread::Builder::new().spawn(move || {
        let _done = done;
        let _ = tx.send(guard(|| vt_win::shot::window(hwnd, MINI)).flatten());
    }).ok()?;
    let p = rx.recv_timeout(PAINTS).ok().flatten()?;
    let rgb: Vec<u8> = p.rgba.as_chunks::<4>().0.iter().flat_map(|c| [c[0], c[1], c[2]]).collect();
    let mut file = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut file, 82).encode(&rgb, p.w, p.h, image::ExtendedColorType::Rgb8).ok()?;
    Some(file)
}

// ---------- the desktop ----------
fn in_front() -> isize { unsafe { GetForegroundWindow() }.0 as isize }

/// A game, a film or a presentation fills the screen.
fn screen_taken() -> bool {
    let state = unsafe { SHQueryUserNotificationState() };
    state.is_ok_and(|s| s == QUNS_RUNNING_D3D_FULL_SCREEN || s == QUNS_PRESENTATION_MODE) || (crate::background::front_on_primary() && vt_win::fullscreen_in_front())
}

/// Name and target of a window of our own that counts like any other. None: a bar, a popup, the page of this file.
fn own(label: &str) -> Option<(&'static str, bool)> {
    match label {
        "settings" => Some(("System Settings", false)),
        "quicklook" => Some(("Quick Look", false)),
        l if windows_ui::is_finder(l) => Some(("Finder", true)),
        // Small windows: these two belong to Mac_into_pc, the others to the Finder.
        l => small::what(l).map(|what| if matches!(what, "about" | "force") { ("Mac_into_pc", false) } else { ("Finder", true) }),
    }
}

/// The windows on the primary monitor, front to back, and our own among them.
fn gather(app: &AppHandle) -> Vec<Win> {
    let (m, k) = *lock(&app.state::<AppState>().monitor);
    let mut found: Vec<Win> = vt_win::list_windows().into_iter()
        .map(|w| Win { hwnd: w.hwnd, title: w.title, app_name: w.app_name, target: w.target, ours: false, x: 0.0, y: 0.0, w: 0.0, h: 0.0 })
        .collect();
    for (label, w) in app.webview_windows() {
        let Some((name, finder)) = own(&label) else { continue };
        let Some(h) = windows_ui::hwnd(&w).filter(|_| w.is_visible().unwrap_or(false)) else { continue };
        // The Finder and the settings are in the list of Windows already.
        if found.iter().any(|f| f.hwnd == h.0 as i64) { continue; }
        let target = if finder { "C:\\Windows\\explorer.exe".into() } else { std::env::current_exe().unwrap_or_default().to_string_lossy().into_owned() };
        found.push(Win { hwnd: h.0 as i64, title: w.title().unwrap_or_default(), app_name: name.into(), target, ours: true, x: 0.0, y: 0.0, w: 0.0, h: 0.0 });
    }
    found.retain_mut(|w| {
        // A minimised one has no frame: it is in the Dock.
        let Some(r) = thumbs::frame(w.hwnd).filter(|_| thumbs::on_primary(w.hwnd)) else { return false };
        (w.x, w.y, w.w, w.h) = ((r.x - m.x) as f64 / k, (r.y - m.y) as f64 / k, r.w as f64 / k, r.h as f64 / k);
        // Only these can be carried to another desktop.
        let mut pid = 0;
        unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(windows::Win32::Foundation::HWND(w.hwnd as _), Some(&mut pid)) };
        w.ours = pid == std::process::id();
        true
    });
    let order = z_order(found.iter().map(|w| w.hwnd).collect());
    found.sort_by_key(|w| order.iter().position(|&h| h == w.hwnd).unwrap_or(usize::MAX));
    found
}

/// These windows, front to back.
fn z_order(mut of: Vec<i64>) -> Vec<i64> {
    let mut out = Vec::with_capacity(of.len());
    let mut next = unsafe { windows::Win32::UI::WindowsAndMessaging::GetTopWindow(None) }.ok();
    // The order may change while we walk through it: never for ever.
    for _ in 0..5000 {
        let Some(h) = next.filter(|_| !of.is_empty()) else { break };
        if let Some(i) = of.iter().position(|&x| x == h.0 as i64) { out.push(of.swap_remove(i)); }
        next = unsafe { GetWindow(h, GW_HWNDNEXT) }.ok();
    }
    out
}

/// Right under `above` in the order of windows.
fn under(h: HWND, above: HWND) { let _ = unsafe { SetWindowPos(h, Some(above), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) }; }
/// The menu bar comes back over the stage, which is still there for a moment.
fn menu_bar_up(app: &AppHandle) {
    if let Some(menus) = part(app, "menubar") { under(menus, part(app, "dock").unwrap_or(HWND_TOPMOST)); }
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
struct Area { x: f64, y: f64, w: f64, h: f64 }
/// What the bars leave free, css px of the screen. The place of the dock stays free even while it is away.
fn area(m: Rect, work: Rect, k: f64, icon: u32) -> Area {
    let top = work.y.max(m.y + px(windows_ui::BAR, k));
    let bottom = (work.y + work.h).min(m.y + m.h - px(windows_ui::shelf(icon), k)).max(top);
    let (left, right) = (work.x.max(m.x), (work.x + work.w).min(m.x + m.w));
    let css = |v: i32| v as f64 / k;
    Area { x: css(left - m.x), y: css(top - m.y), w: css(right - left), h: css(bottom - top) }
}

/// Css px of the page to px of the screen. The edges are rounded, not the size.
fn real(s: &Slot, m: Rect, k: f64) -> Rect {
    let (x, y) = (px(s.x, k), px(s.y, k));
    Rect { x: m.x + x, y: m.y + y, w: px(s.x + s.w, k) - x, h: px(s.y + s.h, k) - y }
}

fn window(app: &AppHandle) -> Result<WebviewWindow, String> {
    let _page = browser::making();
    let _one = lock(&MAKING);
    if let Some(w) = app.get_webview_window(&label()) { return Ok(w); }
    create(app).map_err(|e| state::plain(e.to_string(), "Mission Control did not open. Try again."))
}

fn create(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let w = WebviewWindowBuilder::new(app, label(), WebviewUrl::App("mission.html".into()))
        .title("Mission Control")
        .inner_size(800.0, 600.0)
        .decorations(false)
        .skip_taskbar(true)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .transparent(true)
        .background_color(tauri::window::Color(0, 0, 0, 0))
        .always_on_top(true)
        .shadow(false)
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
        // It fills the screen, but it is no full-screen program: the taskbar need not go.
        let _ = unsafe { SetPropW(h, w!("NonRudeHWND"), Some(HANDLE(1 as _))) };
        PAGE.store(h.0 as isize, SeqCst);
    }
    let own = windows_ui::hwnd(&w).map_or(0, |h| h.0 as isize);
    w.on_window_event(move |e| match e {
        WindowEvent::Destroyed => { let _ = PAGE.compare_exchange(own, 0, SeqCst, SeqCst); } // another window may get its number
        WindowEvent::Focused(false) => left_later(),
        WindowEvent::CloseRequested { .. } => { send(Msg::Say(Say::Close(None))); } // Alt+F4
        _ => {}
    });
    Ok(w)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn win(hwnd: i64) -> Win {
        Win { hwnd, title: format!("Window {hwnd}"), app_name: "App".into(), target: "a.exe".into(), ours: false, x: 0.0, y: 0.0, w: 100.0, h: 80.0 }
    }
    fn slot(hwnd: i64) -> Slot { Slot { hwnd, x: 10.0, y: 20.0, w: 30.0, h: 40.0 } }
    fn asked() -> (Machine, Instant) {
        let (mut m, now) = (Machine { known: true, ..Machine::default() }, Instant::now());
        assert_eq!(m.say(Say::Open(vec![win(1), win(2)]), now), [Act::Show]);
        assert_eq!(m.say(Say::Shown, now), [Act::Tell]);
        assert_eq!((m.phase, m.until), (Phase::Asked, Some(now + PATIENCE)));
        (m, now)
    }
    fn opened() -> (Machine, Instant) {
        let (mut m, now) = asked();
        assert_eq!(m.say(Say::Place(vec![slot(1), slot(2), slot(0)]), now), [Act::Place(vec![slot(1), slot(2), slot(0)])]);
        assert_eq!((m.phase, m.until), (Phase::Open, Some(now + LIFE)));
        (m, now)
    }

    #[test]
    fn a_window_is_chosen() {
        let (mut m, now) = opened();
        assert_eq!(m.say(Say::Close(Some(2)), now), [Act::Tell, Act::Back(Some(2)), Act::Front(Some(2))]);
        assert!(m.say(Say::Left, now).is_empty(), "that is the window we brought to the front");
        assert!(m.say(Say::Close(Some(1)), now).is_empty() && m.say(Say::Place(vec![slot(1)]), now).is_empty() && m.say(Say::Open(vec![]), now).is_empty());
        assert_eq!(m.say(Say::Arrived, now), [Act::Off]);
        assert_eq!(m.phase, Phase::Closed);
        assert!(m.say(Say::Arrived, now).is_empty() && m.say(Say::Close(None), now).is_empty() && m.say(Say::Late { ui: true }, now).is_empty());
    }

    #[test]
    fn closing_in_the_middle_of_opening() {
        // Before the page has answered, and while the pictures are still on their way: both the same.
        for (mut m, now) in [asked(), opened()] {
            assert_eq!(m.say(Say::Open(vec![]), now), [Act::Tell, Act::Back(None), Act::Front(None)], "the same key again");
            assert_eq!(m.phase, Phase::Back);
            assert!(m.say(Say::Place(vec![slot(1)]), now).is_empty(), "the answer of the page comes too late");
            assert_eq!(m.say(Say::Arrived, now), [Act::Off]);
        }
    }

    #[test]
    fn another_program_keeps_the_focus() {
        let (mut m, now) = opened();
        assert_eq!(m.say(Say::Left, now), [Act::Tell, Act::Back(None)]);
    }

    #[test]
    fn a_window_is_carried_only_while_it_is_open() {
        let (mut m, now) = opened();
        assert_eq!(m.say(Say::Carry(slot(2)), now), [Act::Carry(slot(2))]);
        assert!(m.say(Say::Carry(slot(9)), now).is_empty() && m.say(Say::Carry(Slot { x: f64::NAN, ..slot(1) }), now).is_empty());
        // It lies on another desktop now: Windows hides it, and the page hears what lies where.
        assert_eq!(m.say(Say::Gone(2), now), [Act::Remove(2), Act::Tell]);
        assert_eq!(m.say(Say::Desks(vec![]), now), [Act::Desks(vec![]), Act::Tell]);
        m.say(Say::Close(None), now);
        assert!(m.say(Say::Carry(slot(1)), now).is_empty() && m.say(Say::Desks(vec![]), now).is_empty());
        let (mut m, now) = asked();
        assert!(m.say(Say::Carry(slot(1)), now).is_empty(), "nothing has a place yet");
    }

    #[test]
    fn another_desktop_comes_when_everything_of_ours_has_gone() {
        for go in [Go::Steps(-2), Go::New] {
            let (mut m, now) = opened();
            assert_eq!(m.say(Say::Desk(go), now), [Act::Tell, Act::Back(None)], "that desktop has a window of its own in front");
            assert!(m.say(Say::Desk(go), now).is_empty(), "a second click");
            assert_eq!(m.say(Say::Arrived, now), [Act::Off, Act::Desk(go)]);
            assert_eq!(m.then, None);
        }
        let (mut m, now) = opened();
        m.say(Say::Desk(Go::New), now);
        assert_eq!(m.say(Say::Broken, now), [Act::Off, Act::Tell], "no keys are pressed behind a lock");
        assert!(Machine::default().say(Say::Desk(Go::New), now).is_empty());
    }

    #[test]
    fn our_own_windows_that_count() {
        for l in ["finder-1", "small-info-1", "small-copy-4", "small-replace-5"] { assert_eq!(own(l), Some(("Finder", true)), "{l}"); }
        for l in ["small-about-2", "small-force-3"] { assert_eq!(own(l), Some(("Mac_into_pc", false)), "{l}"); }
        assert_eq!(own("settings"), Some(("System Settings", false)));
        for l in ["dock", "menubar", "mission", "panel", "hud", "smallish", "small-copy"] { assert_eq!(own(l), None, "{l}"); }
    }

    #[test]
    fn a_safe_run_stays_on_its_desktop() {
        let desk = |id: &str, now| Desk { id: id.into(), name: id.into(), now, windows: vec![] };
        let known = [desk("a", false), desk("b", true), desk("c", false)];
        assert_eq!((way(&known, Some("a"), false), way(&known, None, false)), (Ok(Some(Go::Steps(-1))), Ok(Some(Go::New))));
        for id in [Some("a"), Some("c"), None] { assert_eq!(way(&known, id, true), Err(SAFE.into()), "{id:?}"); }
        for safe in [false, true] {
            assert_eq!(way(&known, Some("b"), safe), Ok(None), "the one on the screen only closes Mission Control");
            assert_eq!(way(&known, Some("x"), safe), Err("That desktop is no longer there.".into()));
        }
    }

    #[test]
    fn only_windows_the_page_knows_are_painted() {
        let now = serde_json::json!({ "windows": [{ "hwnd": 5 }], "desks": [{ "windows": [] }, { "windows": [{ "hwnd": 7 }] }] });
        assert!(told(&now, 5) && told(&now, 7) && !told(&now, 6) && !told(&closed(), 5));
        assert_eq!(paint(0), None);
    }

    #[test]
    fn windows_die_while_it_is_open() {
        let (mut m, now) = opened();
        assert_eq!(m.say(Say::Gone(1), now), [Act::Remove(1), Act::Tell]);
        assert!(m.say(Say::Gone(1), now).is_empty() && m.say(Say::Gone(77), now).is_empty());
        assert_eq!(m.say(Say::Place(vec![slot(1), slot(2)]), now), [Act::Place(vec![slot(2)])], "the page did not know yet");
        assert_eq!(m.say(Say::Gone(2), now), [Act::Remove(2), Act::Tell]);
        assert_eq!(m.say(Say::Close(Some(2)), now), [Act::Tell, Act::Back(None), Act::Front(None)], "chosen, but gone");
        assert_eq!(m.say(Say::Gone(1), now), [Act::Remove(1)], "on the way back it only goes");
    }

    #[test]
    fn a_dead_page_does_not_keep_the_screen() {
        let (mut m, now) = asked();
        assert_eq!(m.say(Say::Late { ui: true }, now), [Act::Off, Act::Tell, Act::Front(None), Act::Bury], "and the next opening makes a new page");
        assert_eq!((m.phase, m.until), (Phase::Closed, None));
        assert_eq!(m.say(Say::Open(vec![win(1)]), now), [Act::Show]);
        let (mut m, now) = opened();
        m.say(Say::Close(None), now);
        assert_eq!(m.say(Say::Late { ui: true }, now), [Act::Off], "the stage does not answer, but the page is well");
    }

    #[test]
    fn a_page_that_dies_while_it_is_open_is_noticed() {
        let (mut m, now) = opened();
        let later = now + Duration::from_secs(2);
        assert!(m.say(Say::Alive, later).is_empty());
        assert_eq!((m.phase, m.until), (Phase::Open, Some(later + LIFE)), "every sign gives it more time");
        assert_eq!(m.say(Say::Late { ui: true }, later + LIFE), [Act::Tell, Act::Back(None), Act::Front(None), Act::Bury]);
        assert_eq!(m.say(Say::Arrived, later + LIFE), [Act::Off]);
        // A sign of life is no answer to where the pictures go, and wakes nothing.
        let (mut m, now) = asked();
        assert!(m.say(Say::Alive, now + Duration::from_secs(1)).is_empty());
        assert_eq!(m.until, Some(now + PATIENCE));
        assert!(Machine::default().say(Say::Alive, now).is_empty());
    }

    #[test]
    fn a_new_page_may_take_longer_than_one_that_has_answered() {
        let now = Instant::now();
        let time = |m: &mut Machine| {
            m.say(Say::Open(vec![win(1)]), now);
            m.say(Say::Shown, now);
            m.until.map(|t| t - now)
        };
        let mut m = Machine::default();
        assert_eq!(time(&mut m), Some(FIRST), "it is still loading");
        m.say(Say::Place(vec![slot(1)]), now);
        m.say(Say::Close(None), now);
        m.say(Say::Arrived, now);
        assert_eq!(time(&mut m), Some(PATIENCE), "it has answered before");
        assert!(m.say(Say::Late { ui: true }, now).contains(&Act::Bury));
        assert_eq!(time(&mut m), Some(FIRST), "that one is dead, this is a new one");
        // Made ahead of time: it asks for the state as soon as it is loaded.
        let mut m = Machine::default();
        assert!(m.say(Say::Alive, now).is_empty());
        assert_eq!(time(&mut m), Some(PATIENCE));
    }

    #[test]
    fn a_busy_ui_thread_does_not_cost_the_page_its_life() {
        let (mut m, now) = opened();
        assert_eq!(m.say(Say::Late { ui: false }, now), [Act::Tell, Act::Back(None), Act::Front(None)]);
        assert_eq!(m.say(Say::Arrived, now), [Act::Off]);
        assert!(m.known, "the same page next time");
        let (mut m, now) = asked();
        assert_eq!(m.say(Say::Late { ui: false }, now), [Act::Off, Act::Tell, Act::Front(None)]);
        assert!(m.known);
    }

    #[test]
    fn the_patience_begins_when_the_window_is_there() {
        let (mut m, now) = (Machine::default(), Instant::now());
        assert_eq!(m.say(Say::Open(vec![win(1)]), now), [Act::Show]);
        assert_eq!((m.phase, m.until), (Phase::Asked, None));
        let made = now + Duration::from_secs(5);
        assert_eq!(m.say(Say::Shown, made), [Act::Tell]);
        assert_eq!(m.until, Some(made + FIRST));
    }

    #[test]
    fn a_tiny_place_is_raised_and_not_left_out() {
        let (mut m, now) = asked();
        let tiny = Slot { w: 0.4, h: 0.0, ..slot(1) };
        assert_eq!(m.say(Say::Place(vec![tiny, slot(2)]), now), [Act::Place(vec![Slot { w: 1.0, h: 1.0, ..slot(1) }, slot(2)])]);
    }

    #[test]
    fn a_locked_pc_ends_it_at_once() {
        for (mut m, now) in [asked(), opened()] {
            assert_eq!(m.say(Say::Broken, now), [Act::Off, Act::Tell]);
            assert!(m.say(Say::Broken, now).is_empty());
        }
        let (mut m, now) = opened();
        m.say(Say::Close(None), now);
        assert_eq!(m.say(Say::Broken, now), [Act::Off, Act::Tell], "on the way back too");
    }

    #[test]
    fn places_that_make_no_sense_are_left_out() {
        let (mut m, now) = asked();
        let bad = [Slot { x: f64::NAN, ..slot(1) }, Slot { h: 1e9, ..slot(2) }, slot(3), slot(9)];
        assert_eq!(m.say(Say::Place(bad.to_vec()), now), [Act::Place(vec![])]);
    }

    #[test]
    fn the_free_area_lies_between_the_bars() {
        let m = Rect { x: 0, y: 0, w: 1920, h: 1080 };
        let free = area(m, Rect { x: 0, y: 51, w: 1920, h: 909 }, 1.5, 54);
        assert_eq!(free, Area { x: 0.0, y: 34.0, w: 1280.0, h: 606.0 });
        // The dock is away and nothing is reserved: its place stays free.
        assert_eq!(area(m, m, 1.5, 54), free, "the same as with its place kept free by Windows");
        assert_eq!(area(m, m, 1.5, 72).h, (1080 - 51 - 157) as f64 / 1.5);
        assert_eq!(area(Rect { x: -1920, ..m }, Rect { x: -1920, ..m }, 1.0, 48).x, 0.0);
    }

    #[test]
    fn neighbours_never_overlap_by_a_pixel() {
        let m = Rect { x: 0, y: 0, w: 1920, h: 1080 };
        let (a, b) = (Slot { hwnd: 1, x: 10.3, y: 0.0, w: 100.4, h: 50.0 }, Slot { hwnd: 2, x: 110.7, y: 0.0, w: 50.0, h: 50.0 });
        let (a, b) = (real(&a, m, 1.25), real(&b, m, 1.25));
        assert_eq!(a.x + a.w, b.x);
    }
}
