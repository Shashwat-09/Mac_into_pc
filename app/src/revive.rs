//! A sign-out that comes to nothing. Windows ends one program after the other, and any of them may stop it. By then the programs that
//! draw our pages can be gone, while Mac_into_pc lives on with dead bars over a hidden taskbar. So when they end, and when Windows says that
//! the session goes on, every page is asked. A bar without an answer is made anew; another window goes, and comes back when it is used.
//! A bar that is drawn here has no page and lives on: then only pages go. When the browser ends because nobody needs it, nothing is done.
use crate::{background::aside, mouse, saver, state::{self, lock, log}, windows_ui};
use std::{
    sync::{atomic::{AtomicBool, AtomicU32, Ordering::SeqCst}, mpsc::channel, Mutex},
    thread::sleep,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager};
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SHUTTINGDOWN};

/// A page that is only busy has answered by then.
const ANSWERS: Duration = Duration::from_secs(10);
/// So often in one run. What still ends after that is not cured by a new window.
const TIMES: u32 = 20;
const TRIES: u32 = 3;

#[derive(Debug, PartialEq)]
enum Fate { Stays, Anew, Goes }
fn fate(label: &str, answers: bool) -> Fate {
    match label {
        _ if answers => Fate::Stays,
        "desktop" | "wallpaper" | "saver" => Fate::Stays, // each has somebody who watches it
        "menubar" | "dock" => Fate::Anew,
        _ => Fate::Goes,
    }
}

/// What `mend` needs of the desktop, so that a test can have its own.
trait Desk {
    fn closes(&self) -> bool;
    /// Windows still ends programs, or the lock screen is up: nothing of ours may come up over that.
    fn waits(&self) -> bool;
    fn pause(&self);
    /// Every window, and whether its page answers.
    fn pages(&self) -> Vec<(String, bool)>;
    fn close(&self, label: &str);
    /// Hidden, until `show`.
    fn make(&self, label: &str) -> bool;
    fn show(&self);
    /// As the settings want it, or back because a bar is missing.
    fn taskbar(&self, back: bool);
}

fn mend(desk: &impl Desk) {
    let free = || {
        while !desk.closes() && desk.waits() { desk.pause(); }
        !desk.closes()
    };
    if !free() { return; }
    let pages = desk.pages();
    if !free() { return; }
    let (mut anew, mut missing) = (false, false);
    for (label, answers) in pages {
        let fate = fate(&label, answers);
        if fate != Fate::Stays { desk.close(&label); }
        if fate == Fate::Anew {
            anew = true;
            missing |= !(0..TRIES).any(|n| { if n > 0 { desk.pause(); } desk.make(&label) });
        }
    }
    if !free() { return; }
    if anew { desk.show(); }
    desk.taskbar(missing);
}

struct Ours<'a>(&'a AppHandle);
impl Desk for Ours<'_> {
    fn closes(&self) -> bool { state::is_closing() }
    fn waits(&self) -> bool { saver::covers() || unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) } != 0 }
    fn pause(&self) { sleep(Duration::from_secs(1)); }
    fn pages(&self) -> Vec<(String, bool)> {
        let (tx, rx) = channel();
        let mut pages: Vec<(String, bool)> = Vec::new();
        for (label, w) in self.0.webview_windows() {
            let (tx, me) = (tx.clone(), label.clone());
            let _ = w.eval_with_callback("!!document.body", move |a| if a == "true" { let _ = tx.send(me.clone()); });
            pages.push((label, false));
        }
        let until = Instant::now() + ANSWERS;
        while pages.iter().any(|p| !p.1) {
            let Ok(label) = rx.recv_timeout(until.saturating_duration_since(Instant::now())) else { break };
            for p in pages.iter_mut().filter(|p| p.0 == label) { p.1 = true; }
        }
        pages
    }
    fn close(&self, label: &str) {
        log(&format!("the page of {label} is gone"));
        if let Some(w) = self.0.get_webview_window(label) { let _ = w.destroy(); }
        let until = Instant::now() + Duration::from_secs(5);
        while self.0.get_webview_window(label).is_some() && Instant::now() < until { sleep(Duration::from_millis(20)); }
        mouse::forget(self.0, label); // before the new page says where it takes the mouse
    }
    fn make(&self, label: &str) -> bool {
        windows_ui::create(self.0, label).map_err(|e| log(&format!("{label} could not be made anew: {e}"))).is_ok()
    }
    fn show(&self) {
        windows_ui::place_bars(self.0);
        windows_ui::show_bars(self.0, mouse::bars_fit());
    }
    fn taskbar(&self, back: bool) { if back { state::restore_taskbar(); } else { state::apply_again(self.0); } }
}

/// Windows told a bar that the session goes on after all. That thread is the one of the windows, which answers for the pages.
pub fn look_after(app: &AppHandle) {
    let app = app.clone();
    aside(move || one(&app));
}
/// One after the other: the second finds what the first has made.
fn one(app: &AppHandle) {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = lock(&ONE);
    mend(&Ours(app));
}

/// Windows says nothing to a program that it had not asked yet, so the end of the pages is what counts.
pub fn start(_app: &AppHandle) { STARTED.store(true, SeqCst); }
static STARTED: AtomicBool = AtomicBool::new(false);

/// The program behind all our pages has ended and left some of them behind, see native/browser.rs.
pub fn ended(app: &AppHandle) {
    static ENDS: AtomicU32 = AtomicU32::new(0);
    if STARTED.load(SeqCst) && !state::is_closing() && ENDS.fetch_add(1, SeqCst) < TIMES { look_after(app); }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    /// `busy`: so many looks at it until it is free. `closes`: from this look on Mac_into_pc goes. `fails`: so many times no window comes.
    #[derive(Default)]
    struct Fake { pages: Vec<(&'static str, bool)>, busy: Cell<u32>, closes: Option<u32>, fails: Cell<u32>, looks: Cell<u32>, done: RefCell<Vec<String>> }
    impl Fake {
        fn did(&self, what: String) { self.done.borrow_mut().push(what); }
        fn run(self) -> Vec<String> { mend(&self); self.done.into_inner() }
    }
    impl Desk for Fake {
        fn closes(&self) -> bool { self.looks.set(self.looks.get() + 1); self.closes.is_some_and(|n| self.looks.get() >= n) }
        fn waits(&self) -> bool { let n = self.busy.get(); self.busy.set(n.saturating_sub(1)); n > 0 }
        fn pause(&self) { self.did("pause".into()); }
        fn pages(&self) -> Vec<(String, bool)> { self.did("ask".into()); self.pages.iter().map(|(l, a)| (l.to_string(), *a)).collect() }
        fn close(&self, label: &str) { self.did(format!("close {label}")); }
        fn make(&self, label: &str) -> bool {
            let n = self.fails.get();
            self.fails.set(n.saturating_sub(1));
            self.did(format!("make {label}"));
            n == 0
        }
        fn show(&self) { self.did("show".into()); }
        fn taskbar(&self, back: bool) { self.did(if back { "taskbar back" } else { "taskbar as wanted" }.into()); }
    }

    #[test]
    fn dead_bars_come_back_after_a_sign_out_that_was_stopped() {
        let pages = vec![("menubar", false), ("panel", false), ("dock", false), ("settings", true), ("finder-1", false), ("desktop", false), ("wallpaper", false), ("saver", false)];
        assert_eq!(Fake { pages, ..Fake::default() }.run(),
            ["ask", "close menubar", "make menubar", "close panel", "close dock", "make dock", "close finder-1", "show", "taskbar as wanted"]);
        // All is well: only the taskbar is looked after.
        assert_eq!(Fake { pages: vec![("menubar", true), ("dock", true), ("panel", true)], ..Fake::default() }.run(), ["ask", "taskbar as wanted"]);
    }

    #[test]
    fn with_bars_drawn_here_only_pages_go() {
        let pages = vec![("panel", false), ("finder-1", false), ("mission", false)];
        assert_eq!(Fake { pages, ..Fake::default() }.run(), ["ask", "close panel", "close finder-1", "close mission", "taskbar as wanted"]);
    }

    #[test]
    fn nothing_comes_up_over_the_lock_screen_or_while_windows_ends_programs() {
        let done = Fake { pages: vec![("dock", false)], busy: Cell::new(3), ..Fake::default() }.run();
        assert_eq!(done, ["pause", "pause", "pause", "ask", "close dock", "make dock", "show", "taskbar as wanted"]);
    }

    #[test]
    fn a_mac_into_pc_that_goes_makes_nothing() {
        let fake = |busy, closes| Fake { pages: vec![("dock", false)], busy: Cell::new(busy), closes: Some(closes), ..Fake::default() }.run();
        assert!(fake(0, 1).is_empty());
        assert_eq!(fake(100, 3), ["pause", "pause"], "while it waits");
        assert_eq!(fake(0, 3), ["ask"], "while the pages were asked");
        assert!(!fake(0, 5).contains(&"show".to_string()), "while they were made");
    }

    #[test]
    fn without_a_bar_the_taskbar_of_windows_comes_back() {
        let fake = |fails| Fake { pages: vec![("menubar", false)], fails: Cell::new(fails), ..Fake::default() }.run();
        assert_eq!(fake(2), ["ask", "close menubar", "make menubar", "pause", "make menubar", "pause", "make menubar", "show", "taskbar as wanted"]);
        assert_eq!(fake(TRIES).last().unwrap(), "taskbar back");
    }
}
