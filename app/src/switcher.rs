//! The app switcher: Alt+Tab shows the open apps as a row of icons, as Command+Tab does on the Mac. Alt+` goes through the windows of the app
//! in front, without a sheet. Win+Tab opens Mission Control.
//!
//! The keys come from vt_win::switchkeys, one after the other, on a thread of theirs. What takes long (the window, other
//! programs) runs on threads of its own, so that the next key is never kept waiting. native/switcher.rs draws the sheet, or with
//! MAC_INTO_PC_WEB=1 the page ui/switcher.html.
use crate::{
    backdrop::{self, Glass},
    commands::run,
    dock::{self, DockItem},
    native,
    settings::Skin,
    state::{self, lock, log, AppState},
    windows_ui::{self, px},
};
use serde::Serialize;
use serde_json::Value;
use std::{
    sync::{atomic::{AtomicBool, AtomicU64, Ordering::SeqCst}, mpsc::{channel, sync_channel}, Mutex, Once},
    time::{Duration, Instant},
};
use tauri::{webview::NewWindowResponse, AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use vt_win::{switchkeys::{self, Config, Key, Keys}, Rect, WindowInfo};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;

const LABEL: &str = "switcher";
/// Pressed and let go sooner than this: the other app comes, and no sheet shows.
const QUICK: Duration = Duration::from_millis(120);
/// The page needs a moment to paint itself empty: a window keeps its last picture and would show it at the next opening.
const EMPTIED: Duration = Duration::from_millis(60);
/// So long the UI thread may take before a key press is given up.
const PATIENCE: Duration = Duration::from_secs(2);

/// Css px. The picture of an icon, whose tile is 103/128 of it, and with it the room between two, beside the row and over it:
/// all of these get smaller together when there are many apps.
const ICON: (f64, f64) = (40.0, 128.0);
const GAP: f64 = 6.0;
const BESIDE: f64 = 24.0;
const OVER: f64 = 23.0;
/// As in ui/switcher.css: the line with the name, the room for the shadow, and how far around the sheet the glass looks.
const UNDER_ICON: f64 = 22.0;
const NARROW: f64 = 176.0;
const SIDE: f64 = 30.0;
const ABOVE: f64 = 16.0;
const UNDER: f64 = 44.0;
const LOOK: f64 = 48.0;
/// Between the sheet and the sides of the screen.
const EDGE: f64 = 40.0;

// ---------- which apps, in which order ----------
/// `hwnds`: last used first. `finder`: it cannot be quit, as on the Mac and on our dock.
#[derive(Debug, Clone, PartialEq, Serialize)]
struct App { name: String, target: String, hwnds: Vec<i64>, #[serde(skip)] id: String, #[serde(skip)] finder: bool }

/// Windows in the order in which they were in front, last first.
static USED: Mutex<Vec<i64>> = Mutex::new(Vec::new());

/// `alive`: is there still such a window? Windows gives the numbers of closed ones to new ones.
fn used(list: &mut Vec<i64>, hwnd: i64, alive: impl Fn(i64) -> bool) {
    list.retain(|h| *h != hwnd && alive(*h));
    list.insert(0, hwnd);
    list.truncate(300);
}

/// `all`: every window front to back; that decides about those that were not in front since we started. The Finder is always there, as on the
/// Mac: last when it has no windows.
fn in_order(items: Vec<DockItem>, used: &[i64], all: &[i64]) -> Vec<App> {
    let place = |h: &i64| used.iter().position(|u| u == h).unwrap_or_else(|| used.len() + all.iter().position(|a| a == h).unwrap_or(all.len()));
    let mut apps: Vec<App> = items.into_iter().enumerate().filter(|(i, d)| *i == 0 || !d.windows.is_empty()).map(|(i, d)| {
        let mut hwnds: Vec<i64> = d.windows.iter().map(|w| w.hwnd).collect();
        hwnds.sort_by_key(place);
        App { name: d.name, target: d.target, hwnds, id: d.id, finder: i == 0 } // merge() puts the Finder first
    }).collect();
    apps.sort_by_key(|a| a.hwnds.first().map_or(usize::MAX, place));
    apps
}

/// While the sheet is open nothing changes its place: closed apps go, new ones come at the end.
fn keep_places(old: &[App], new: Vec<App>) -> Vec<App> {
    let (mut kept, more): (Vec<App>, Vec<App>) = new.into_iter().partition(|a| old.iter().any(|o| o.id == a.id));
    kept.sort_by_key(|a| old.iter().position(|o| o.id == a.id));
    kept.extend(more);
    kept
}

/// The chosen app stays chosen; when it is gone, its neighbour is.
fn still_chosen(old: &[App], at: usize, new: &[App]) -> usize {
    old.get(at).and_then(|a| new.iter().position(|n| n.id == a.id)).unwrap_or(at.min(new.len().saturating_sub(1)))
}

/// `idle`: no app is in front, only the desktop; then the last one used is the one that is wanted.
fn first_choice(n: usize, back: bool, idle: bool) -> usize {
    if n < 2 { 0 } else if back { n - 1 } else { usize::from(!idle) }
}
fn step(at: usize, n: usize, back: bool) -> usize { if n == 0 { 0 } else { (at + if back { n - 1 } else { 1 }) % n } }

/// Which window comes after the one in front. In the order of their numbers, which never changes: so all of them have their turn, and back is
/// the same way back. None: there is no other one.
fn other_window(open: &[i64], front: i64, back: bool) -> Option<i64> {
    let mut all = open.to_vec();
    all.sort_unstable();
    let at = all.iter().position(|h| *h == front)?;
    Some(all[step(at, all.len(), back)]).filter(|h| *h != front)
}

/// A window that a person can see and use, or bring back: some helpers have an empty one that Windows calls visible.
fn real(minimised: bool, w: i32, h: i32) -> bool { minimised || (w > 8 && h > 8) }
fn is_real(w: &WindowInfo) -> bool {
    let mut r = RECT::default();
    // What cannot be asked is left in: better one too many than an app that cannot be reached.
    unsafe { GetWindowRect(handle(w.hwnd), &mut r) }.is_err() || real(w.minimized, r.right - r.left, r.bottom - r.top)
}

/// Our own Finder windows, which list_windows leaves out with everything else of ours.
fn finder_windows(app: &AppHandle) -> Vec<WindowInfo> {
    app.webview_windows().iter().filter(|(label, _)| windows_ui::is_finder(label)).filter_map(|(_, w)| {
        let h = windows_ui::hwnd(w)?;
        let (visible, minimized) = unsafe { (IsWindowVisible(h).as_bool(), IsIconic(h).as_bool()) };
        let explorer = "C:\\Windows\\explorer.exe";
        visible.then(|| WindowInfo {
            hwnd: h.0 as i64, title: "Finder".into(), exe: explorer.into(), aumid: "Microsoft.Windows.Explorer".into(), app_name: "Finder".into(),
            target: explorer.into(), minimized, maximized: false, focused: false,
        })
    }).collect()
}

fn apps(app: &AppHandle) -> Vec<App> {
    let mut windows = vt_win::list_windows();
    windows.retain(is_real);
    // That asks the thread of the windows, and the list has them all but for a page that has just come.
    let finder = if native::has(LABEL) { Vec::new() } else { finder_windows(app) };
    for w in finder { if !windows.iter().any(|o| o.hwnd == w.hwnd) { windows.push(w); } }
    let pins = lock(&app.state::<AppState>().settings).pins.clone();
    let all: Vec<i64> = windows.iter().map(|w| w.hwnd).collect();
    in_order(dock::merge(&pins, &windows, &mut Vec::new()), &lock(&USED), &all)
}

/// The window that was chosen last, while it is still on its way to the front: a second quick Alt+Tab counts from that one, not from the one
/// that is about to go behind it.
static COMING: Mutex<Option<(u64, i64, Instant)>> = Mutex::new(None);
fn coming(c: Option<(u64, i64, Instant)>) -> Option<i64> { c.filter(|c| c.2.elapsed() < TOO_OLD).map(|c| c.1) }
/// The window in front for whoever switches now; it is noted as the last used one.
fn front_now() -> i64 {
    let on_its_way = coming(*lock(&COMING)); // its own event may still be on the way too
    let h = on_its_way.map_or_else(|| unsafe { GetForegroundWindow() }, handle);
    note_front(h);
    root(h).0 as i64
}

/// Only the desktop is in front, or nothing at all.
fn idle() -> bool {
    if coming(*lock(&COMING)).is_some() { return false; }
    let front = unsafe { GetForegroundWindow() };
    let mut pid = 0;
    if !front.is_invalid() { unsafe { GetWindowThreadProcessId(front, Some(&mut pid)) }; }
    pid != std::process::id() && vt_win::foreground().is_none()
}

/// Notes every window that comes to the front, also ours: what is not in the list of windows is left out later.
struct Follow { thread: u32 }
impl Follow {
    fn start() -> Result<Follow, String> {
        let (tx, rx) = channel();
        std::thread::Builder::new().name("mac_into_pc last used".into()).spawn(move || unsafe {
            let mut msg = MSG::default();
            let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE); // makes the queue, so that a WM_QUIT is not lost
            let hook = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(came_forward), 0, 0, WINEVENT_OUTOFCONTEXT);
            let _ = tx.send(GetCurrentThreadId());
            while GetMessageW(&mut msg, None, 0, 0).0 > 0 { DispatchMessageW(&msg); }
            if !hook.is_invalid() { let _ = UnhookWinEvent(hook); }
        }).map_err(|e| format!("no thread for the order of apps: {e}"))?;
        rx.recv().map(|thread| Follow { thread }).map_err(|e| e.to_string())
    }
}
impl Drop for Follow {
    fn drop(&mut self) { let _ = unsafe { PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0)) }; }
}
unsafe extern "system" fn came_forward(_: HWINEVENTHOOK, _: u32, h: HWND, _: i32, _: i32, _: u32, _: u32) { note_front(h); }
/// A dialog counts for the window it belongs to.
fn note_front(h: HWND) {
    if !h.is_invalid() { used(&mut lock(&USED), root(h).0 as i64, is_window); }
}
fn root(h: HWND) -> HWND { let r = unsafe { GetAncestor(h, GA_ROOTOWNER) }; if r.is_invalid() { h } else { r } }

// ---------- the switch ----------
struct Switch { on: Option<(Config, Keys, Option<Follow>)>, closed: bool }
static KEYS: Mutex<Switch> = Mutex::new(Switch { on: None, closed: false });

/// Never in a safe run: there the keys stay with Windows.
pub fn start(app: &AppHandle) {
    if app.state::<AppState>().safe { return; }
    let handle = app.clone();
    native::hear(app, "settings-changed", move |_| later(&handle));
    if native::has(LABEL) { for (e, icons) in [("settings-changed", true), ("look-changed", false)] { let ours = app.clone(); native::hear(app, e, move |_| native::switcher::dress(&ours, icons)); } }
    follow_windows(app);
    later(app);
}
fn follow_windows(app: &AppHandle) {
    let handle = app.clone();
    native::hear(app, "windows-changed", move |_| if BEGUN.load(SeqCst) { again(&handle, &[0]) }); // never SHEET: whoever tells may hold it
}

/// Not on the thread that tells: it may be the one of the windows. The setting is read under the lock, so the last change wins.
fn later(app: &AppHandle) {
    let app = app.clone();
    crate::background::aside(move || {
        // The first list is slow, Windows has to look up every program. Before the keys are ours, so that the first press
        // is answered in time.
        static FIRST: Once = Once::new();
        FIRST.call_once(|| { crate::background::guard(vt_win::list_windows); });
        let mut keys = lock(&KEYS);
        let cfg = {
            let st = app.state::<AppState>();
            let s = lock(&st.settings);
            Config { switcher: s.switcher, mission: s.mission }
        };
        let wanted = Some(cfg).filter(|c| !keys.closed && (c.switcher || c.mission));
        if keys.on.as_ref().map(|k| k.0) == wanted { return; }
        keys.on = None; // first: the old hook goes before the new one comes
        close(&app);
        if wanted.is_none() { return; }
        let theirs = app.clone();
        match switchkeys::install(cfg, move |key| on_key(&theirs, key)) {
            Ok(k) => {
                let follow = if cfg.switcher { Follow::start().map_err(|e| log(&e)).ok() } else { None };
                keys.on = Some((cfg, k, follow));
                crate::settings::runs(&app, &["switcher", "mission"]);
            }
            Err(e) => { log(&e); crate::settings::refused(&app, &["switcher", "mission"], e); }
        }
        drop(keys);
        // Made now, so that it is there at once when it is wanted.
        if cfg.switcher && !native::has(LABEL) { if let Err(e) = window(&app) { log(&e); } }
    });
}

pub fn stop() {
    let mut keys = lock(&KEYS);
    keys.closed = true;
    keys.on = None;
}

/// It closed without a key: Q, H and the arrows are free again.
fn free_keys() { if let Some((_, keys, _)) = &lock(&KEYS).on { keys.closed(); } }

// ---------- the sheet ----------
/// `turn`: one higher for every opening and closing. `begun`: Alt+Tab is under way; `shown`: the sheet is told to open; `seen`: it is on the screen.
/// `hid`: H was the last thing that was done, so letting go must not bring that app back.
struct Sheet { turn: u64, begun: bool, shown: bool, seen: bool, hid: bool, at: usize, apps: Vec<App>, size: Size, glass: Option<Glass> }
static SHEET: Mutex<Sheet> = Mutex::new(Sheet { turn: 0, begun: false, shown: false, seen: false, hid: false, at: 0, apps: Vec::new(), size: FULL, glass: None });
/// `begun` as it was told last, for whoever may not wait for SHEET. An app can close before the sheet is there.
static BEGUN: AtomicBool = AtomicBool::new(false);
/// Held while the window shows or goes. Taken before SHEET, never after it.
static SCREEN: Mutex<()> = Mutex::new(());

impl Sheet {
    fn begin(&mut self, apps: Vec<App>, at: usize, size: Size) -> u64 {
        *self = Sheet { turn: self.turn + 1, begun: true, shown: false, seen: false, hid: false, at, apps, size, glass: None };
        self.turn
    }
    fn choose(&mut self, at: usize) { (self.at, self.hid) = (at, false); }
    fn chosen(&self) -> Option<App> { if self.begun { self.apps.get(self.at).cloned() } else { None } }
    /// The app that was chosen, unless it was hidden just now. A quick tap that showed nothing opens no Finder window that nobody asked for:
    /// with a single app open, the Finder is the next one. Backwards it is the first one: then the last app that has a window is meant.
    fn end(&mut self) -> Option<App> {
        let open = |a: &&App| !a.hwnds.is_empty();
        let chosen = self.chosen().filter(|_| !self.hid).and_then(|a| if self.seen || open(&&a) { Some(a) } else { self.apps.iter().skip(1).rev().find(open).cloned() });
        (self.turn, self.begun, self.shown, self.seen) = (self.turn + 1, false, false, false);
        chosen
    }
    /// True when the page has to know.
    fn renew(&mut self, apps: Vec<App>) -> bool {
        let apps = keep_places(&self.apps, apps);
        let at = still_chosen(&self.apps, self.at, &apps);
        let changed = apps != self.apps || at != self.at;
        if self.apps.get(self.at).map(|a| &a.id) != apps.get(at).map(|a| &a.id) { self.hid = false; }
        (self.apps, self.at) = (apps, at);
        changed
    }
    /// `apps` also comes before the sheet is open, so that the page can fetch the icons meanwhile.
    fn json(&self) -> Value {
        let apps: &[App] = if self.begun { &self.apps } else { &[] };
        let Size { icon, gap, side, over } = self.size;
        serde_json::json!({
            "open": self.shown, "at": self.at, "apps": apps, "icon": icon, "gap": gap, "side": side, "over": over,
            "glass": self.glass.filter(|_| self.shown),
        })
    }
    /// The same for the sheet that is drawn here.
    fn row(&self) -> native::switcher::Row {
        let apps: &[App] = if self.begun { &self.apps } else { &[] };
        let apps = apps.iter().map(|a| native::switcher::One { name: a.name.clone(), target: a.target.clone() }).collect();
        let Size { icon, gap, side, over } = self.size;
        native::switcher::Row { open: self.shown, at: self.at, apps, icon: icon as f32, gap: gap as f32, side: side as f32, over: over as f32 }
    }
    /// Said under the lock, so that the page hears it in the right order. The desktop hears it too.
    fn tell(&self, app: &AppHandle) {
        BEGUN.store(self.begun, SeqCst);
        if native::has(LABEL) { native::switcher::tell(self.row()); }
        let _ = app.emit("switcher-changed", self.json());
    }
}

/// Css px, but whole pixels of the screen, or the icons would not be sharp.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Size { icon: f64, gap: f64, side: f64, over: f64 }
const FULL: Size = Size { icon: ICON.1, gap: GAP, side: BESIDE, over: OVER };

/// The sizes and the width of the sheet. `room`: the most it may take; then the row scrolls. `k`: the scale of the screen.
fn measure(n: usize, room: f64, k: f64) -> (Size, f64) {
    let n = n.max(1) as f64;
    let much = (room / (n * ICON.1 + (n - 1.0) * GAP + 2.0 * BESIDE)).clamp(ICON.0 / ICON.1, 1.0);
    let whole = |v: f64| (v * much * k + 1e-6).floor() / k;
    let s = Size { icon: whole(ICON.1), gap: whole(GAP), side: whole(BESIDE), over: whole(OVER) };
    (s, (n * s.icon + (n - 1.0) * s.gap + 2.0 * s.side).max(NARROW).min(room))
}
fn room(m: Rect, k: f64) -> f64 { m.w as f64 / k - 2.0 * EDGE }

/// Does the UI thread answer? When it does not, this waits, and switchkeys gives the keys back to Windows meanwhile.
fn alive(app: &AppHandle) -> bool {
    let (tx, rx) = sync_channel(1);
    app.run_on_main_thread(move || { let _ = tx.try_send(()); }).is_ok() && rx.recv_timeout(PATIENCE).is_ok()
}

fn on_key(app: &AppHandle, key: Key) {
    match key {
        Key::Next { back } => next(app, back),
        Key::Edge { end } => {
            let mut s = lock(&SHEET);
            if s.begun { let at = if end { s.apps.len().saturating_sub(1) } else { 0 }; s.choose(at); s.tell(app); }
        }
        Key::Window { back } => {
            let front = front_now();
            // Minimised ones stay in the Dock, as on the Mac.
            let mine = apps(app).into_iter().find(|a| a.hwnds.contains(&front)).map(|a| a.hwnds).unwrap_or_default();
            let open: Vec<i64> = mine.into_iter().filter(|h| !unsafe { IsIconic(handle(*h)) }.as_bool()).collect();
            if let Some(h) = other_window(&open, front, back) { raise(h, move || { if !focus(h) { log("the next window did not come to the front"); } }); }
        }
        Key::Done => if let Some(chosen) = close(app) { go(app, chosen); },
        Key::Cancel => { close(app); }
        Key::Quit => {
            // The Finder is always there, as on the Mac. A window may ask first whether to save: then its app stays.
            let Some(chosen) = lock(&SHEET).chosen().filter(|a| !a.finder) else { return };
            for h in &chosen.hwnds { vt_win::close_window(*h); }
            again(app, &[150, 400, 1200]);
        }
        Key::Hide => {
            let chosen = { let mut s = lock(&SHEET); s.hid = s.begun; s.chosen() };
            for h in chosen.iter().flat_map(|a| &a.hwnds) { if !unsafe { IsIconic(handle(*h)) }.as_bool() { vt_win::minimize_window(*h); } }
        }
        Key::Mission => {
            if !alive(app) { return; }
            let app = app.clone();
            crate::background::aside(move || if let Err(e) = crate::mission::open(&app) { log(&e); });
        }
    }
}

fn next(app: &AppHandle, back: bool) {
    {
        let mut s = lock(&SHEET);
        if s.begun {
            let at = step(s.at, s.apps.len(), back);
            s.choose(at);
            return s.tell(app);
        }
    }
    let pressed = Instant::now();
    // The page needs the thread of the windows, which may be busy for seconds, as while the browser starts. What is drawn here does not.
    if !native::has(LABEL) && !alive(app) { return; }
    front_now();
    let apps = apps(app);
    if apps.is_empty() { return free_keys(); }
    let (m, k) = *lock(&app.state::<AppState>().monitor);
    let (n, size) = (apps.len(), measure(apps.len(), room(m, k), k).0);
    let turn = {
        let mut s = lock(&SHEET);
        let turn = s.begin(apps, first_choice(n, back, idle()), size);
        s.tell(app);
        turn
    };
    let app = app.clone();
    crate::background::aside(move || {
        if native::has(LABEL) { // made while the key is held, so that the icons can come
            if let Err(e) = native::switcher::ready(&app, k) { log(&e); }
            let s = lock(&SHEET);
            if s.turn == turn { native::switcher::tell(s.row()); }
        }
        std::thread::sleep(QUICK.saturating_sub(pressed.elapsed()));
        if let Err(e) = show(&app, turn) { log(&e); }
    });
}

/// Look at the open windows again, some ms later: closing takes its time.
fn again(app: &AppHandle, after: &'static [u64]) {
    let app = app.clone();
    crate::background::aside(move || {
        for ms in after {
            std::thread::sleep(Duration::from_millis(*ms));
            let turn = { let s = lock(&SHEET); if !s.begun { return; } s.turn };
            let new = apps(&app);
            let mut s = lock(&SHEET);
            if s.turn != turn { return; }
            if new.is_empty() {
                drop(s);
                close(&app);
                return free_keys();
            }
            if s.renew(new) { s.tell(&app); }
        }
    });
}

fn show(app: &AppHandle, turn: u64) -> Result<(), String> {
    let _screen = lock(&SCREEN);
    let (n, row) = { let s = lock(&SHEET); if s.turn != turn { return Ok(()); } (s.apps.len(), s.row()) };
    let page = if native::has(LABEL) { None } else { Some(window(app)?) };
    let st = app.state::<AppState>();
    let (m, k) = *lock(&st.monitor);
    let (size, width) = measure(n, room(m, k), k);
    let (sheet, place) = places(m, k, size, width);
    let more = px(LOOK, k);
    let (x, y) = ((sheet.x - more).max(m.x), (sheet.y - more).max(m.y));
    let area = Rect { x, y, w: (sheet.x + sheet.w + more).min(m.x + m.w) - x, h: (sheet.y + sheet.h + more).min(m.y + m.h) - y };
    let Some(w) = page else {
        native::switcher::lay(app, area, place, k, &row)?;
        {
            let mut s = lock(&SHEET);
            if s.turn != turn { return Ok(()); }
            (s.shown, s.size) = (true, size);
            s.tell(app);
        }
        native::switcher::icons_soon();
        if lock(&SHEET).turn == turn { native::switcher::show(); seen(turn); }
        return Ok(());
    };
    let solid = lock(&st.settings).skin == Skin::Solid;
    let glass = if solid { None } else { backdrop::take(app, LABEL, area, place, k) };
    windows_ui::place(&w, place);
    if let Some(h) = windows_ui::hwnd(&w) { // above our other sheets
        let _ = unsafe { SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS) };
    }
    {
        let mut s = lock(&SHEET);
        if s.turn != turn { backdrop::drop_shot(app, LABEL); return Ok(()); }
        (s.shown, s.size, s.glass) = (true, size, glass);
        s.tell(app);
    }
    w.show().map_err(|e| state::plain(e.to_string(), "The app switcher did not open."))?;
    seen(turn);
    Ok(())
}
fn seen(turn: u64) { let mut s = lock(&SHEET); if s.turn == turn { s.seen = true; } }

/// The sheet in the middle of the monitor, and its window around it.
fn places(m: Rect, k: f64, size: Size, width: f64) -> (Rect, Rect) {
    let (w, h) = (px(width, k), px(size.over + size.icon + UNDER_ICON, k));
    let sheet = Rect { x: m.x + (m.w - w) / 2, y: m.y + (m.h - h) / 2, w, h };
    let (side, above) = (px(SIDE, k), px(ABOVE, k));
    (sheet, Rect { x: sheet.x - side, y: sheet.y - above, w: w + 2 * side, h: h + above + px(UNDER, k) })
}

/// Returns the app that was chosen. The window goes on a thread of its own: nobody waits for it.
fn close(app: &AppHandle) -> Option<App> {
    let (chosen, was_shown) = {
        let mut s = lock(&SHEET);
        if !s.begun { return None; }
        let was_shown = s.shown;
        let chosen = s.end();
        s.tell(app);
        (chosen, was_shown)
    };
    // One that is drawn here was made already, also when it did not come to show it.
    if was_shown || native::has(LABEL) {
        let app = app.clone();
        crate::background::aside(move || {
            let _screen = lock(&SCREEN);
            if lock(&SHEET).shown { return; } // opened again meanwhile
            if native::has(LABEL) { return native::switcher::hide(); }
            std::thread::sleep(EMPTIED);
            if let Some(w) = app.get_webview_window(LABEL) { let _ = w.hide(); }
            backdrop::drop_shot(&app, LABEL);
        });
    }
    chosen
}

// ---------- other programs ----------
fn handle(hwnd: i64) -> HWND { HWND(hwnd as *mut _) }
fn is_window(hwnd: i64) -> bool { unsafe { IsWindow(Some(handle(hwnd))) }.as_bool() }

const TOO_OLD: Duration = Duration::from_millis(1000);
/// One job at a time, and of those that had to wait only the newest: the others are no longer what the user wants.
struct Newest { last: AtomicU64, one: Mutex<()> }
impl Newest {
    const fn new() -> Newest { Newest { last: AtomicU64::new(0), one: Mutex::new(()) } }
    fn ticket(&self) -> u64 { self.last.fetch_add(1, SeqCst) + 1 }
    fn run(&self, ticket: u64, job: impl FnOnce()) {
        let asked = Instant::now();
        let _one = lock(&self.one);
        // After a long wait behind a stuck program the person has moved on: no window may jump up then.
        if self.last.load(SeqCst) == ticket && asked.elapsed() < TOO_OLD { job(); }
    }
}

/// `h` counts as the window in front from now on, though `job` has yet to bring it there.
fn raise(h: i64, job: impl FnOnce() + Send + 'static) {
    static JOBS: Newest = Newest::new();
    let ticket = JOBS.ticket();
    *lock(&COMING) = (h != 0).then(|| (ticket, h, Instant::now()));
    crate::background::aside(move || {
        JOBS.run(ticket, job);
        let mut c = lock(&COMING);
        if c.is_some_and(|c| c.0 == ticket) { *c = None; }
    });
}
fn go(app: &AppHandle, chosen: App) {
    let app = app.clone();
    raise(chosen.hwnds.first().copied().unwrap_or(0), move || {
        if opens_new(&chosen, is_window) {
            if let Err(e) = crate::commands::open_target(&app, &chosen.target, None) { log(&e); }
        } else if !bring(&chosen.hwnds) { log(&format!("{} did not come to the front", chosen.name)); }
    });
}
/// The Finder without a window: a new one, as its icon in the Dock does.
fn opens_new(a: &App, alive: impl Fn(i64) -> bool) -> bool { a.finder && !a.hwnds.iter().any(|h| alive(*h)) }

fn focus(h: i64) -> bool {
    vt_win::focus_window(h) || {
        std::thread::sleep(Duration::from_millis(60));
        vt_win::focus_window(h)
    }
}

/// All windows of an app to the front, the last used one first. Minimised ones stay where they are unless all are.
fn bring(hwnds: &[i64]) -> bool {
    let alive: Vec<i64> = hwnds.iter().copied().filter(|h| is_window(*h)).collect();
    let open: Vec<i64> = alive.iter().copied().filter(|h| !unsafe { IsIconic(handle(*h)) }.as_bool()).collect();
    let Some(&first) = open.first().or(alive.first()) else { return false };
    if open.is_empty() { crate::genie::pour_out(first); }
    let came = focus(first);
    // The others right behind it. A window that is always on top stays out: next to one the others would become so too.
    let on_top = |h: i64| unsafe { GetWindowLongPtrW(handle(h), GWL_EXSTYLE) } as u32 & WS_EX_TOPMOST.0 != 0;
    let mut behind = if on_top(first) { HWND_TOP } else { handle(first) };
    for h in open.iter().skip(1).filter(|h| !on_top(**h)) {
        let goes = |place: HWND| unsafe { SetWindowPos(handle(*h), Some(place), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS) }.is_ok();
        // Nobody may go behind a window that runs as administrator: then to the front like that one.
        if goes(behind) || goes(HWND_TOP) { behind = handle(*h); }
    }
    came
}

// ---------- the window ----------
/// Made once, hidden afterwards. From a worker thread only.
fn window(app: &AppHandle) -> Result<WebviewWindow, String> {
    static MAKING: Mutex<()> = Mutex::new(());
    let _page = crate::native::browser::making();
    let _one = lock(&MAKING);
    if let Some(w) = app.get_webview_window(LABEL) { return Ok(w); }
    create(app).map_err(|e| state::plain(e.to_string(), "The app switcher did not open."))
}

fn create(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let w = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("switcher.html".into()))
        .title("Mac_into_pc app switcher")
        .inner_size(700.0, 220.0)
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
            if !SetWindowSubclass(h, Some(sheet_proc), 1, 0).as_bool() { log("the app switcher could not be set up"); }
            SetWindowLongPtrW(h, GWL_EXSTYLE, GetWindowLongPtrW(h, GWL_EXSTYLE)); // sheet_proc adds its styles
        })?;
    }
    Ok(w)
}

/// Never takes the focus, not even by a click, and is no window to switch to, whatever styles tao writes.
unsafe extern "system" fn sheet_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    match msg {
        WM_STYLECHANGING if wp.0 as i32 == GWL_EXSTYLE.0 && lp.0 != 0 => {
            let s = &mut *(lp.0 as *mut STYLESTRUCT);
            s.styleNew = (s.styleNew | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) & !WS_EX_APPWINDOW.0;
        }
        WM_WINDOWPOSCHANGING if lp.0 != 0 => (*(lp.0 as *mut WINDOWPOS)).flags |= SWP_NOACTIVATE,
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        _ => {}
    }
    DefSubclassProc(h, msg, wp, lp)
}

// ---------- commands ----------
/// { open: bool, at: number, apps: [{ name, target, hwnds }], icon, gap, side, over: css px, glass }. Also sent as `switcher-changed`.
#[tauri::command]
pub async fn switcher_state(_app: AppHandle) -> Result<Value, String> { Ok(lock(&SHEET).json()) }
/// The pointer chose app number `at`; `go`: open it now.
#[tauri::command]
pub async fn switcher_pick(app: AppHandle, at: usize, go: bool) -> Result<(), String> {
    run(move || { pick(&app, at, None, go); Ok(()) }).await
}
/// From a worker thread. `target`: which app was seen there; the row may have changed since.
pub fn pick(app: &AppHandle, at: usize, target: Option<&str>, go: bool) {
    {
        let mut s = lock(&SHEET);
        let Some(at) = place_of(&s.apps, at, target).filter(|_| s.shown) else { return };
        s.choose(at);
    }
    if !go { return; }
    let chosen = close(app);
    free_keys();
    if let Some(chosen) = chosen { self::go(app, chosen); }
}
fn place_of(apps: &[App], at: usize, target: Option<&str>) -> Option<usize> {
    let same = |a: &App| target.is_none_or(|t| a.target == t);
    if apps.get(at).is_some_and(same) { Some(at) } else { target.and_then(|_| apps.iter().position(same)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn win(hwnd: i64, name: &str) -> WindowInfo {
        let exe = if name == "Finder" { "C:\\Windows\\explorer.exe".into() } else { format!("C:\\Apps\\{name}.exe") };
        WindowInfo { hwnd, title: format!("w{hwnd}"), exe: exe.clone(), aumid: String::new(), app_name: name.into(), target: exe, minimized: false, maximized: false, focused: false }
    }
    fn order(windows: &[WindowInfo], used: &[i64]) -> Vec<App> {
        let all: Vec<i64> = windows.iter().map(|w| w.hwnd).collect();
        in_order(dock::merge(&[], windows, &mut vec![]), used, &all)
    }
    /// Without the Finder that has no windows.
    fn shape(apps: &[App]) -> Vec<(&str, Vec<i64>)> { apps.iter().filter(|a| !a.hwnds.is_empty()).map(|a| (a.name.as_str(), a.hwnds.clone())).collect() }
    fn plain(names: &[(&str, i64)]) -> Vec<App> { order(&names.iter().map(|(n, h)| win(*h, n)).collect::<Vec<_>>(), &[]) }
    fn sheet(names: &[(&str, i64)], at: usize) -> Sheet {
        let mut s = Sheet { turn: 0, begun: false, shown: false, seen: false, hid: false, at: 0, apps: vec![], size: FULL, glass: None };
        s.begin(plain(names), at, FULL);
        s
    }

    /// Both use the real sheet.
    static ONE: Mutex<()> = Mutex::new(());

    /// Tauri runs the events of other threads on the thread that tells, and `tell` holds SHEET.
    #[test]
    fn the_list_of_windows_changes_while_alt_tab_tells() {
        let _one = lock(&ONE);
        let here = native::pics::tests::Here::new("tab", |_, _| {});
        let app = here.app.handle().clone();
        follow_windows(&app);
        let (told, end) = (std::sync::Arc::new(AtomicU64::new(0)), std::sync::Arc::new(AtomicBool::new(false)));
        let (a, e) = (app.clone(), end.clone());
        let changes = std::thread::spawn(move || while !e.load(SeqCst) { let _ = a.emit("windows-changed", ()); std::thread::sleep(Duration::from_micros(300)); });
        let (a, t, e) = (app.clone(), told.clone(), end.clone());
        let tells = std::thread::spawn(move || while !e.load(SeqCst) {
            { let mut s = lock(&SHEET); (s.begun, s.shown) = (true, true); s.tell(&a); }
            t.fetch_add(1, SeqCst);
        });
        let mut last = 0;
        for second in 0..4 {
            std::thread::sleep(Duration::from_secs(1));
            let now = told.load(SeqCst);
            assert!(now > last, "stuck in second {second} after {now} times"); // the threads stay behind, and with them SHEET
            last = now;
        }
        end.store(true, SeqCst);
        for t in [changes, tells] { t.join().unwrap(); }
        let mut s = lock(&SHEET);
        s.end();
        s.tell(&app);
        assert!(!BEGUN.load(SeqCst));
    }

    /// The thread of the windows is in the middle of starting the browser: here it never answers at all.
    #[test]
    fn alt_tab_does_not_wait_for_the_thread_of_the_windows() {
        if !native::has(LABEL) { return; }
        let _one = lock(&ONE);
        let here = native::pics::tests::Here::new("busy", |_, _| {});
        let app = here.app.handle().clone();
        let _screen = lock(&SCREEN); // so nothing comes up on the screen of whoever tests
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            assert!(!alive(&app));
            let there = !apps(&app).is_empty();
            let pressed = Instant::now();
            next(&app, false);
            let took = pressed.elapsed();
            let begun = lock(&SHEET).begun;
            close(&app);
            let _ = tx.send((there, begun, took));
        });
        let (there, begun, took) = rx.recv_timeout(Duration::from_secs(30)).unwrap();
        assert_eq!(begun, there, "a PC without any window has nothing to switch to");
        assert!(took < PATIENCE, "{took:?}");
    }

    /// Alt is let go while the sheet is still being made: what comes later finds another turn, and nothing shows.
    #[test]
    fn let_go_before_the_sheet_is_there() {
        let _one = lock(&ONE);
        let here = native::pics::tests::Here::new("early", |_, _| {});
        let app = here.app.handle().clone();
        let turn = lock(&SHEET).begin(plain(&[("Word", 1), ("Mail", 2)]), 1, FULL);
        assert_eq!(close(&app).map(|a| a.name), Some("Mail".into()), "it is chosen all the same");
        assert!(show(&app, turn).is_ok());
        let s = lock(&SHEET);
        assert!(!s.shown && !s.begun && s.turn == turn + 1 && !BEGUN.load(SeqCst));
        assert!(close_again(s, &app).is_none(), "a second release does nothing");
    }
    fn close_again(s: std::sync::MutexGuard<Sheet>, app: &AppHandle) -> Option<App> { drop(s); close(app) }

    #[test]
    fn last_used_first_whatever_lies_on_top() {
        let windows = [win(1, "Word"), win(2, "Chrome"), win(3, "Finder"), win(4, "Word"), win(5, "Chrome")];
        let mut seen = vec![];
        for h in [1, 3, 5, 4] { used(&mut seen, h, |_| true); }
        // 2 was never in front since the start: after the others.
        assert_eq!(shape(&order(&windows, &seen)), [("Word", vec![4, 1]), ("Chrome", vec![5, 2]), ("Finder", vec![3])]);
        used(&mut seen, 3, |_| true);
        assert_eq!(seen, [3, 4, 5, 1]);
        assert_eq!(shape(&order(&windows, &seen))[0], ("Finder", vec![3]));
        assert!(order(&windows, &seen)[0].finder && !order(&windows, &seen)[1].finder);
    }

    #[test]
    fn without_a_history_the_windows_from_front_to_back() {
        assert_eq!(shape(&plain(&[("Mail", 7), ("Word", 8), ("Mail", 9)])), [("Mail", vec![7, 9]), ("Word", vec![8])]);
    }

    #[test]
    fn the_finder_is_always_there() {
        let names = |a: &[App]| a.iter().map(|a| a.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&order(&[], &[1, 2])), ["Finder"]);
        let apps = plain(&[("Mail", 7), ("Word", 8)]);
        assert_eq!(names(&apps), ["Mail", "Word", "Finder"], "last without a window");
        assert_eq!(names(&plain(&[("Finder", 6), ("Mail", 7)])), ["Finder", "Mail"], "in its place with one");
        assert!(opens_new(&apps[2], |_| true) && !opens_new(&apps[0], |_| false), "only the Finder opens a window");
        let finder = &plain(&[("Finder", 6)])[0];
        assert!(!opens_new(finder, |_| true) && opens_new(finder, |_| false), "its window closed meanwhile");
        // Chosen on the sheet it comes; a quick tap that showed nothing leaves everything as it is.
        for (seen, comes) in [(true, Some("Finder")), (false, None)] {
            let mut s = sheet(&[("Mail", 7)], 1);
            (s.shown, s.seen) = (true, seen);
            assert_eq!(s.end().map(|a| a.name).as_deref(), comes);
        }
        // A quick one backwards: the Finder is the last in the row, but the last app with a window is meant.
        let mut s = sheet(&[("Mail", 7), ("Word", 8), ("Chat", 9)], first_choice(4, true, false));
        assert_eq!((s.chosen().map(|a| a.name).as_deref(), s.end().map(|a| a.name).as_deref()), (Some("Finder"), Some("Chat")));
        // It opened a window meanwhile: it stays where it is, and what is chosen stays chosen.
        let mut s = sheet(&[("Mail", 7), ("Word", 8)], 1);
        assert!(s.renew(plain(&[("Finder", 9), ("Mail", 7), ("Word", 8)])));
        assert_eq!((names(&s.apps), s.at), (vec!["Mail".into(), "Word".into(), "Finder".into()], 1));
    }

    #[test]
    fn a_second_quick_tap_goes_back_to_where_it_began() {
        let c = |h, ago: u64| Some((1, h, Instant::now().checked_sub(Duration::from_millis(ago)).unwrap()));
        assert_eq!((coming(c(5, 0)), coming(None), coming(c(5, 1100))), (Some(5), None, None));
        // Mail was in front, Word is on its way: it counts as the last used one, so the next tap means Mail.
        let windows = [win(1, "Mail"), win(2, "Word")];
        let mut seen = vec![1];
        assert_eq!(order(&windows, &seen)[first_choice(3, false, false)].name, "Word");
        used(&mut seen, 2, |_| true);
        assert_eq!(order(&windows, &seen)[first_choice(3, false, false)].name, "Mail");
        // It is remembered until its job is done, and only by its own job.
        let (tx, rx) = channel::<()>();
        raise(77, move || { let _ = rx.recv(); });
        assert_eq!(coming(*lock(&COMING)), Some(77));
        raise(78, || {});
        assert_eq!(coming(*lock(&COMING)), Some(78));
        tx.send(()).unwrap();
        for _ in 0..200 { if lock(&COMING).is_none() { return; } std::thread::sleep(Duration::from_millis(5)); }
        panic!("never done");
    }

    #[test]
    fn the_windows_of_one_app_have_their_turn() {
        let next = |front, back| other_window(&[30, 10, 20], front, back);
        assert_eq!([next(10, false), next(20, false), next(30, false)], [Some(20), Some(30), Some(10)]);
        assert_eq!([next(10, true), next(20, true), next(30, true)], [Some(30), Some(10), Some(20)]);
        assert_eq!((other_window(&[10], 10, false), other_window(&[], 10, false), next(11, false)), (None, None, None));
        assert!(real(false, 300, 200) && real(true, 0, 0) && !real(false, 0, 0) && !real(false, 1, 400));
    }

    #[test]
    fn the_pointer_means_the_app_it_was_on() {
        let apps = plain(&[("Word", 1), ("Mail", 2), ("Chrome", 3)]);
        assert_eq!((place_of(&apps, 1, None), place_of(&apps, 9, None)), (Some(1), None));
        assert_eq!(place_of(&apps, 2, Some(&apps[2].target)), Some(2));
        assert_eq!(place_of(&apps, 2, Some(&apps[1].target)), Some(1), "one before it closed");
        assert_eq!(place_of(&apps, 1, Some("C:\\gone.exe")), None);
    }

    #[test]
    fn closed_and_minimised_ones() {
        let word = WindowInfo { minimized: true, ..win(2, "Word") };
        // 9 is gone: it does not count. A minimised window keeps its place in time, though Windows lists it last.
        assert_eq!(shape(&order(&[win(1, "Mail"), win(3, "Chrome"), word], &[9, 1, 2, 3])), [("Mail", vec![1]), ("Word", vec![2]), ("Chrome", vec![3])]);
        let mut many = vec![];
        for h in 0..1000 { used(&mut many, h, |_| true); }
        assert_eq!((many.len(), many[0]), (300, 999));
        used(&mut many, 5, |h| h % 100 == 0);
        assert_eq!(many, [5, 900, 800, 700], "windows that are gone are forgotten");
        assert!(!is_window(0));
    }

    #[test]
    fn only_the_newest_of_the_waiting_jobs_runs() {
        let jobs = Newest::new();
        let done = Mutex::new(vec![]);
        let job = |n: u64| jobs.run(n, || lock(&done).push(n));
        let first = jobs.ticket();
        job(first);
        let waiting = [jobs.ticket(), jobs.ticket(), jobs.ticket()];
        for n in waiting { job(n); }
        assert_eq!(*lock(&done), [first, waiting[2]]);
        // The newest one waits behind a stuck program: too late, it is left out.
        let late = jobs.ticket();
        std::thread::scope(|s| {
            let stuck = lock(&jobs.one);
            s.spawn(|| job(late));
            std::thread::sleep(TOO_OLD + Duration::from_millis(200));
            drop(stuck);
        });
        assert_eq!(*lock(&done), [first, waiting[2]]);
    }

    #[test]
    fn nothing_moves_while_the_sheet_is_open() {
        let mut s = sheet(&[("Word", 1), ("Mail", 2), ("Chrome", 3)], 1);
        // Mail closes: its neighbour is chosen. A new app comes at the end, whatever is in front.
        assert!(s.renew(plain(&[("Notes", 9), ("Chrome", 3), ("Word", 1)])));
        assert_eq!(shape(&s.apps), [("Word", vec![1]), ("Chrome", vec![3]), ("Notes", vec![9])]);
        assert_eq!(s.at, 1);
        assert!(!s.renew(plain(&[("Word", 1), ("Chrome", 3), ("Notes", 9)])), "the same: the page is left alone");
        s.at = 2;
        assert!(s.renew(plain(&[("Word", 1)])) && s.apps[s.at].finder, "the last ones closed: their neighbour");
        s.at = 0;
        assert!(s.renew(plain(&[("New", 5), ("Word", 1)])) && s.at == 0);
    }

    #[test]
    fn the_first_choice_and_the_steps() {
        assert_eq!((first_choice(3, false, false), first_choice(3, true, false), first_choice(1, false, false), first_choice(1, true, true)), (1, 2, 0, 0));
        assert_eq!(first_choice(3, false, true), 0, "from the desktop back to the last app");
        assert_eq!((step(2, 3, false), step(0, 3, true), step(1, 3, false), step(0, 0, true), step(0, 1, true)), (0, 2, 2, 0, 0));
    }

    #[test]
    fn letting_go_opens_the_chosen_one_unless_it_was_hidden() {
        let names = [("Word", 1), ("Mail", 2)];
        assert_eq!(sheet(&names, 1).end().map(|a| a.name), Some("Mail".into()));
        let mut s = sheet(&names, 1);
        s.hid = true;
        assert_eq!(s.end(), None);
        assert_eq!(s.end(), None, "closed already");
        let mut s = sheet(&names, 1);
        s.hid = true;
        s.choose(0);
        assert_eq!(s.end().map(|a| a.name), Some("Word".into()));
        assert_eq!(s.json()["apps"].as_array().map(Vec::len), Some(0));
    }

    /// Which programs get into the row on this PC, and which ones with a visible window with a name do not. Only looks; prints the names of
    /// programs, never a title.
    #[test]
    #[ignore = "prints the names of the open programs"]
    fn who_is_in_the_row_here() {
        unsafe extern "system" fn each(h: HWND, to: LPARAM) -> windows::core::BOOL { (*(to.0 as *mut Vec<HWND>)).push(h); true.into() }
        let mut windows = vt_win::list_windows();
        windows.retain(is_real);
        let all: Vec<i64> = windows.iter().map(|w| w.hwnd).collect();
        let row = in_order(dock::merge(&[], &windows, &mut vec![]), &[], &all);
        println!("in the row: {:?}", row.iter().map(|a| (a.name.as_str(), a.hwnds.len())).collect::<Vec<_>>());
        let (mut top, mut out) = (Vec::<HWND>::new(), Vec::new());
        let _ = unsafe { EnumWindows(Some(each), LPARAM(&raw mut top as isize)) };
        for h in top.into_iter().filter(|h| !all.contains(&(h.0 as i64)) && unsafe { IsWindowVisible(*h).as_bool() && GetWindowTextLengthW(*h) > 0 }) {
            let (mut pid, mut r) = (0, RECT::default());
            let _ = unsafe { GetWindowThreadProcessId(h, Some(&mut pid)); GetWindowRect(h, &mut r) };
            out.push(format!("{pid}: {}x{} ex {:x}", r.right - r.left, r.bottom - r.top, unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) }));
        }
        println!("left out, by the number of the program: {out:#?}");
        assert!(row.iter().filter(|a| a.finder).count() == 1);
    }

    #[test]
    fn the_size_follows_the_number_of_apps() {
        // Three apps on a screen of 1408 x 881, as measured on a Mac.
        let m = Rect { x: 0, y: 0, w: 1408, h: 881 };
        assert_eq!(room(m, 1.0), 1328.0);
        assert_eq!(measure(3, 1328.0, 1.0), (FULL, 444.0));
        assert_eq!(places(m, 1.0, FULL, 444.0).0, Rect { x: 482, y: 354, w: 444, h: 173 });
        assert_eq!(measure(1, 1200.0, 1.0), (FULL, NARROW));
        assert_eq!(measure(40, 1200.0, 1.0), (Size { icon: 40.0, gap: 1.0, side: 7.0, over: 7.0 }, 1200.0), "the row scrolls");
        for k in [1.0, 1.25, 1.5, 1.75, 2.0] {
            let mut last = ICON.1;
            for n in 0..=25 {
                let (s, w) = measure(n, 1200.0, k);
                let row = n as f64 * (s.icon + s.gap) - s.gap + 2.0 * s.side;
                assert!((ICON.0..=last).contains(&s.icon) && w <= 1200.0 && (n < 2 || (w - row).abs() < 1e-6), "{n} at {k}: all of them can be seen");
                assert!([s.icon, s.gap, s.side, s.over].iter().all(|v| (v * k - (v * k).round()).abs() < 1e-6), "whole pixels");
                assert!(n < 9 || w > 1080.0, "{n} at {k}: {w}, the room is used");
                last = s.icon;
            }
        }
        let (sheet, window) = places(Rect { x: 0, y: 0, w: 1920, h: 1080 }, 1.5, FULL, 984.0);
        assert_eq!(sheet, Rect { x: 222, y: 410, w: 1476, h: 260 });
        assert_eq!(window, Rect { x: 177, y: 386, w: 1566, h: 350 });
    }
}
