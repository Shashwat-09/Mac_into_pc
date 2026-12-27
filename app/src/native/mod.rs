//! The parts of Mac_into_pc that are drawn here instead of by a web page: which of them there are, their windows, and what they are told
//! from outside. The browser is only needed for the other pages then, see `browser.rs`.
use std::sync::{mpsc::{channel, SendError, Sender}, Arc, Mutex, OnceLock};
use tauri::{AppHandle, Event, Listener};
use vt_win::Rect;
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dwm::DWMWA_CLOAK;
use windows::Win32::UI::WindowsAndMessaging::{EnumThreadWindows, GetWindowThreadProcessId, IsWindow, SWP_NOACTIVATE, WINDOWPOS, WM_WINDOWPOSCHANGING};

use crate::{background::{aside, guard}, mouse, state::{lock, log}, windows_ui};

pub mod browser;
pub mod cards;
pub mod corner;
pub mod desk;
pub mod dock;
pub mod held;
pub mod hud;
pub mod menubar;
pub mod pics;
pub mod switcher;
pub mod wall;

pub use browser::warm;

/// The parts that really are here. All others are still pages: whoever finishes a part takes the slashes away.
const PARTS: &[&str] = &[
    "menubar",
    "dock",
    "desktop",
    "wallpaper",
    "hud",
    "switcher",
];
/// All that will be drawn here one day. As long as one of them is a page, that page keeps the browser.
const ALL: [&str; 6] = ["menubar", "dock", "desktop", "wallpaper", "hud", "switcher"];

/// False with MAC_INTO_PC_WEB=1: the old pages are used, as before.
pub fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("MAC_INTO_PC_WEB").is_none_or(|v| v != "1"))
}
/// This part is drawn here, and its page is not made.
pub fn has(label: &str) -> bool { PARTS.contains(&label) && on() }
/// Nothing that is always on the screen needs the browser.
pub fn whole() -> bool { ALL.iter().all(|l| has(l)) }

/// The two bars, at the start of the program: they are there before the button Start of the welcome.
pub fn start(app: &AppHandle) {
    vt_draw::on_fault(log);
    if on() { vt_draw::screen::refresh(); } // before the first picture; the windows of the kit follow the display from then on
    if has("menubar") { menubar::start(app); }
    if has("dock") { dock::start(app); }
}
/// What shows only after that button. The moving wallpaper begins with its own file, wallpaper.rs.
pub fn start_rest(app: &AppHandle) {
    if has("desktop") { desk::start(app); cards::start(app); }
    if has("hud") { hud::start(app); }
    if has("switcher") { switcher::start(app); }
    corner::start(app);
}

// ---------- the events ----------
type Call = Box<dyn FnOnce() + Send>;
/// Every listener of ours, also outside of this folder; `f` gets what was said with the event, as JSON.
///
/// Tauri calls listeners while it holds the mutex of all of them, on the thread of whoever tells. One that panics there makes all others deaf
/// for good, and one that waits for a lock of the teller waits for ever; even news of other threads are told there. So under that mutex the
/// word is only passed on. `f` runs on one thread that is only for this, in the order of the events: nothing slow in it.
pub fn hear(app: &AppHandle, name: &str, f: impl Fn(&str) + Send + 'static) {
    let f = Arc::new(Mutex::new(f));
    app.listen_any(name, move |e: Event| {
        let f = f.clone();
        pass(Box::new(move || lock(&f)(e.payload())));
    });
}
fn pass(call: Call) {
    static EAR: OnceLock<Option<Sender<Call>>> = OnceLock::new();
    let ear = EAR.get_or_init(|| {
        let (tx, rx) = channel::<Call>();
        let made = std::thread::Builder::new().name("mac_into_pc events".into()).spawn(move || for call in rx { guard(call); });
        made.map_err(|e| log(&format!("no thread for the events, so they are heard where they are told: {e}"))).ok().map(|_| tx)
    });
    let left = match ear { Some(tx) => tx.send(call).err().map(|SendError(call)| call), None => Some(call) };
    if let Some(call) = left { guard(call); }
}

// ---------- their windows ----------
/// What a part is told from outside. It comes on the thread of whoever tells it, so it is only passed on: `move |w| sheet.send(Msg::Word(w))`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Word {
    /// The place on the screen that belongs to this bar, physical px, and the scale. Of the dock that is the whole room for menus and fans;
    /// its window may be smaller. Everything told to `mouse::hot` and `lens::plate` counts from the upper left corner of this place.
    Place { area: Rect, scale: f64 },
    /// False while a window fills the screen.
    Show(bool),
    /// The dock slides away, or comes back.
    Slide(bool),
    /// A window lies behind the plate of the dock, and Windows can make glass now.
    Behind(bool),
    /// Another place was clicked, or Esc was pressed: menus and fans close.
    Dismiss,
    /// The mouse has left what was told to `mouse::hot`.
    Out,
    /// Another one has taken its place, since this one did not answer: it closes all its windows.
    End,
}
type Hear = Arc<Mutex<Box<dyn Fn(Word) + Send>>>;
struct Part { label: &'static str, hwnd: isize, hear: Option<Hear> }
static WINDOWS: Mutex<Vec<Part>> = Mutex::new(Vec::new());

/// A part has a window from now on. 0 takes it away.
pub fn register(label: &'static str, hwnd: isize) { put(label, hwnd, None); }
fn put(label: &'static str, hwnd: isize, hear: Option<Hear>) {
    let mut all = lock(&WINDOWS);
    all.retain(|p| p.label != label);
    if hwnd != 0 { all.push(Part { label, hwnd, hear }); }
}
/// The same for the menu bar and the dock: they are told where they stand and whether they show, at once and after every change.
/// Hidden until then.
pub fn join(app: &AppHandle, label: &'static str, hwnd: isize, hear: impl Fn(Word) + Send + 'static) {
    put(label, hwnd, Some(Arc::new(Mutex::new(Box::new(hear)))));
    let app = app.clone();
    aside(move || {
        mouse::forget(&app, label);
        windows_ui::place_bars(&app);
        tell(label, Word::Show(mouse::bars_fit()));
    });
}
/// This bar is gone, or it hangs: what it has on the screen goes out of sight, and a new one comes. Waits for neither.
pub fn anew(app: &AppHandle, label: &'static str) {
    if let Some(old) = window(label) { out_of_sight(old); }
    tell(label, Word::End); // should it wake up again
    register(label, 0);
    let app = app.clone();
    aside(move || match label { "menubar" => menubar::start(&app), "dock" => dock::start(&app), _ => {} });
}
/// All windows of the thread that made this one. The screen does it, so that thread need not answer.
fn out_of_sight(h: HWND) {
    unsafe extern "system" fn cloak(h: HWND, _: LPARAM) -> BOOL { windows_ui::attribute(h, DWMWA_CLOAK, BOOL::from(true)); BOOL::from(true) }
    let thread = unsafe { GetWindowThreadProcessId(h, None) };
    if thread != 0 { let _ = unsafe { EnumThreadWindows(thread, Some(cloak), LPARAM(0)) }; }
}
pub fn window(label: &str) -> Option<HWND> {
    let h = lock(&WINDOWS).iter().find(|p| p.label == label).map(|p| HWND(p.hwnd as _))?;
    unsafe { IsWindow(Some(h)) }.as_bool().then_some(h)
}
/// False: this part is a page, and hears it by an event.
pub fn tell(label: &str, w: Word) -> bool {
    let hear = lock(&WINDOWS).iter().find(|p| p.label == label).and_then(|p| p.hear.clone());
    if let Some(h) = hear { guard(|| lock(&h)(w)); }
    has(label)
}

/// The two bars call this first of all in `Face::message`: the end of the session, a taskbar that moved, Explorer that has started anew. They
/// go on with the message as if nothing had been.
pub fn bar_message(msg: u32, w: usize, l: isize) {
    if msg == WM_WINDOWPOSCHANGING && l != 0 { unsafe { (*(l as *mut WINDOWPOS)).flags |= SWP_NOACTIVATE } }
    windows_ui::bar_hears(msg, WPARAM(w), LPARAM(l));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{mouse::CssRect, state::AppState};
    use std::{sync::mpsc::channel, time::Duration};
    use tauri::Manager;

    #[test]
    fn a_part_is_a_page_until_it_is_in_the_list() {
        assert!(PARTS.iter().all(|p| ALL.contains(p)), "a name that nobody asks for");
        for l in ALL { assert_eq!(has(l), on() && PARTS.contains(&l)); }
        assert_eq!(whole(), on() && PARTS.len() == ALL.len());
        assert!(!has("panel"));
    }

    /// The mutex of Tauri is poisoned by a panic under it, and is held while a listener waits.
    #[test]
    fn one_listener_that_panics_or_waits_does_not_make_the_others_deaf() {
        use tauri::Emitter;
        let here = pics::tests::Here::new("ears", |_, _| {});
        let app = here.app.handle();
        let (tx, rx) = channel();
        let held = Arc::new(Mutex::new(()));
        hear(app, "test-bad", |_| panic!("a test"));
        let theirs = held.clone();
        hear(app, "test-waits", move |_| drop(lock(&theirs)));
        hear(app, "test-counted", move |p| tx.send(p.to_string()).unwrap());
        let _ = app.emit("test-bad", 1);
        for n in 0..100 { let _ = app.emit("test-counted", n); }
        let next = || rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!((0..100).map(|_| next()).collect::<Vec<_>>(), (0..100).map(|n| n.to_string()).collect::<Vec<_>>(), "all, in their order");
        // Whoever tells holds what the listener wants: it still comes back at once.
        let mine = lock(&held);
        let _ = app.emit("test-waits", ());
        let _ = app.emit("test-counted", "after it");
        assert!(rx.recv_timeout(Duration::from_millis(50)).is_err());
        drop(mine);
        assert_eq!(next(), "\"after it\"");
    }

    /// Only through `hear` and `aside`: a panic under the mutex of Tauri makes every part deaf until the next start.
    #[test]
    fn nobody_listens_or_starts_threads_past_the_two_doors() {
        fn walk(dir: &std::path::Path, all: &mut Vec<(String, String)>) {
            for f in std::fs::read_dir(dir).unwrap().flatten().map(|f| f.path()) {
                if f.is_dir() { walk(&f, all); }
                else if f.extension().is_some_and(|e| e == "rs") { all.push((f.to_string_lossy().replace('\\', "/"), std::fs::read_to_string(&f).unwrap())); }
            }
        }
        let mut files = Vec::new();
        walk(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src")), &mut files);
        // `hear` itself, and four places that wait for their thread.
        const LISTEN: [(&str, usize); 1] = [("/native/mod.rs", 1)];
        const SPAWN: [(&str, usize); 4] = [("/src/finder.rs", 1), ("/src/lockscreen.rs", 1), ("/src/main.rs", 2), ("/src/wallpaper.rs", 1)];
        for (name, text) in files.iter().filter(|(n, _)| !["tests.rs", "stage.rs"].iter().any(|t| n.ends_with(t))) {
            let code = text.split("\nmod tests {").next().unwrap_or_default().split("\npub(crate) mod tests {").next().unwrap_or_default();
            let most = |of: &[(&str, usize)]| of.iter().find(|o| name.ends_with(o.0)).map_or(0, |o| o.1);
            let listens = code.lines().filter(|l| l.contains(".listen_any(") || l.contains("app.listen(")).count();
            assert!(listens <= most(&LISTEN), "{name}: {listens} listeners past native::hear");
            let spawns = code.lines().filter(|l| l.contains("thread::spawn(") && !l.trim_start().starts_with("//")).count();
            assert!(spawns <= most(&SPAWN), "{name}: {spawns} threads past background::aside");
        }
    }

    /// A window that nobody ever sees, on a thread that hangs.
    #[test]
    fn a_bar_that_hangs_goes_out_of_sight() {
        use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
        use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP};
        let ((tx, rx), (end, ends)) = (channel(), channel::<()>());
        let t = std::thread::spawn(move || unsafe {
            let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, windows::core::w!("STATIC"), windows::core::w!("a test"), WS_POPUP, 0, 0, 1, 1, None, None, None, None).unwrap();
            tx.send(h.0 as isize).unwrap();
            let _ = ends.recv();
            DestroyWindow(h).unwrap();
        });
        let h = HWND(rx.recv().unwrap() as _);
        let cloaked = || { let mut c = 0u32; unsafe { DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&raw mut c).cast(), 4) }.unwrap(); c != 0 };
        assert!(!cloaked());
        out_of_sight(h);
        assert!(cloaked(), "its thread did nothing for it");
        drop(end);
        t.join().unwrap();
        out_of_sight(h); // of a window that is gone
    }

    #[test]
    fn a_part_hears_until_its_window_is_gone() {
        let (tx, rx) = channel();
        // The window of the desktop of Windows stands in: it is always there.
        let there = unsafe { windows::Win32::UI::WindowsAndMessaging::GetDesktopWindow() };
        put("a test", there.0 as isize, Some(Arc::new(Mutex::new(Box::new(move |w| tx.send(w).unwrap())))));
        assert_eq!(window("a test"), Some(there));
        assert!(!tell("a test", Word::Dismiss) && !tell("nobody", Word::Out), "neither is in the list, so the page is asked too");
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), [Word::Dismiss]);
        register("a test", 0);
        tell("a test", Word::Out);
        assert!(window("a test").is_none() && rx.recv().is_err());
        register("another test", 0x7fff_fff0);
        assert!(window("another test").is_none(), "a window that died without a word");
        register("another test", 0);
    }

    #[test]
    fn a_bar_is_told_its_place_and_whether_it_shows() {
        let here = pics::tests::Here::new("bars", |_, _| {});
        let app = here.app.handle();
        let (m, k) = *lock(&app.state::<AppState>().monitor);
        let there = unsafe { windows::Win32::UI::WindowsAndMessaging::GetDesktopWindow() }; // nobody moves it: only the part itself would
        let (tx, rx) = channel();
        join(app, "menubar", there.0 as isize, move |w| { let _ = tx.send(w); });
        let next = || rx.recv_timeout(Duration::from_secs(10)).unwrap();
        let Word::Place { area, scale } = next() else { panic!("the place comes first") };
        assert_eq!((area.x, area.w, area.h, scale), (m.x, m.w, windows_ui::px(windows_ui::BAR, k), k));
        assert!(matches!(next(), Word::Show(_)));
        windows_ui::show_bars(app, false);
        windows_ui::place_bars(app);
        assert_eq!((next(), next()), (Word::Show(false), Word::Place { area, scale }));
        assert_eq!(lock(&app.state::<AppState>().mouse).bars[0].place, area, "what it says to mouse::hot counts from there");
        // Where the dock takes the mouse. It slid away before it said so for the first time.
        let (tx, rx) = channel();
        put("dock", there.0 as isize, Some(Arc::new(Mutex::new(Box::new(move |w| { let _ = tx.send(w); })))));
        lock(&app.state::<AppState>().mouse).dock_shown = false;
        let plate = CssRect { x: 1.0, y: 2.0, w: 3.0, h: 4.0 };
        mouse::hot(app, "dock", vec![plate], Some(plate));
        mouse::hot(app, "dock", vec![plate, plate], None);
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), [Word::Slide(false)], "once");
        let st = app.state::<AppState>();
        let mouse = lock(&st.mouse);
        assert_eq!((mouse.bars[1].hot.as_ref().map(Vec::len), mouse.plate), (Some(2), Some(plate)));
        drop(mouse);
        for l in ["menubar", "dock"] { register(l, 0); }
    }

    #[test]
    fn a_part_that_panics_costs_nobody_anything() {
        let there = unsafe { windows::Win32::UI::WindowsAndMessaging::GetDesktopWindow() };
        put("a bad test", there.0 as isize, Some(Arc::new(Mutex::new(Box::new(|_| panic!("a test"))))));
        for _ in 0..2 { tell("a bad test", Word::Out); }
        register("a bad test", 0);
    }
}
