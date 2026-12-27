//! The browser behind our pages (WebView2, 150 MB and more). It starts by itself with the first page, and it ends when the last page is
//! destroyed: `Close` of a controller shuts it down "if no other WebViews are using it" (Microsoft). Nothing else holds it: the context that
//! tauri-runtime-wry keeps for each data folder is empty on Windows, and wry makes a new environment for every page.
//!
//! So this file only decides when all pages may go, and sees to it that no page is made or shown at that very moment.
use std::{
    sync::{atomic::{AtomicBool, AtomicU32, Ordering::SeqCst}, Condvar, Mutex},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager, WebviewWindow};
use windows::Win32::Foundation::{CloseHandle, WAIT_TIMEOUT};
use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};

use crate::{background::guard, native, protocol, revive, small, state::{self, lock, log}, windows_ui};

/// So long after the last page could be seen.
const REST: Duration = Duration::from_secs(120);
/// The longest wait for the windows of the pages to go, and after that for the browser itself.
const GOES: Duration = Duration::from_secs(5);
/// Whoever wants a page meanwhile waits for both, and a little more.
const WAITS: Duration = Duration::from_secs(12);
/// So many times the end is put off because a page still waits for a picture: a drive that is dead must not keep the browser for ever.
const PUT_OFF: u32 = 8;

// ---------- the door: either a page comes, or all go ----------
#[derive(Default)]
struct State { making: u32, ending: bool, used: Option<Instant>, seen: bool, known: Vec<String> }
struct Door { state: Mutex<State>, free: Condvar }
static DOOR: Door = Door::new();

/// While somebody holds it the pages stay, and for two minutes after that.
#[must_use]
pub struct Making<'a>(&'a Door);
impl Drop for Making<'_> {
    fn drop(&mut self) {
        let mut s = lock(&self.0.state);
        s.making -= 1;
        s.used = Some(Instant::now());
    }
}

impl Door {
    const fn new() -> Door { Door { state: Mutex::new(State { making: 0, ending: false, used: None, seen: false, known: Vec::new() }), free: Condvar::new() } }

    fn enter(&self, limit: Duration) -> Making<'_> {
        let until = Instant::now() + limit;
        let mut s = lock(&self.state);
        while s.ending {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() { break; } // Windows hangs: a page all the same
            s = self.free.wait_timeout(s, left).unwrap_or_else(|e| e.into_inner()).0;
        }
        s.making += 1;
        s.used = Some(Instant::now());
        Making(self)
    }

    fn touch(&self) { lock(&self.state).used = Some(Instant::now()); }

    /// `pages`: all there are, and whether each of them keeps the browser. True: from now on nobody comes in, until `ended`.
    fn may_end(&self, now: Instant, pages: &[(String, bool)]) -> bool {
        let mut s = lock(&self.state);
        let keeps = s.making > 0 || pages.iter().any(|p| p.1 || !s.known.contains(&p.0));
        // Seen a moment ago, that is some time after the last look: the two minutes begin now.
        if keeps || s.seen { s.used = Some(now); }
        s.seen = keeps;
        s.known = pages.iter().map(|p| p.0.clone()).collect();
        let used = *s.used.get_or_insert(now);
        if pages.is_empty() || s.ending || now.saturating_duration_since(used) < REST { return false; }
        s.ending = true;
        true
    }
    fn ended(&self) {
        lock(&self.state).ending = false;
        self.free.notify_all();
    }
}

/// Whoever makes a page, or takes a hidden one to show it, holds this until it is shown. Waits while the browser ends: never on the
/// thread of the windows once Mac_into_pc runs.
pub fn making() -> Making<'static> { DOOR.enter(WAITS) }
/// A page is used. Any thread, waits for nobody.
pub fn touch() { DOOR.touch(); }

/// A page that keeps the browser although nobody sees it: a part that is still drawn by its page, or a window of the Finder. A small window
/// that is out of sight shows how far the copying is and must be found again.
fn stays(label: &str, has: impl Fn(&str) -> bool) -> bool { (native::ALL.contains(&label) && !has(label)) || windows_ui::is_finder(label) || small::is_small(label) || crate::dialogs::is_panel(label) }

/// Every few seconds, from a thread of its own.
pub fn look(app: &AppHandle) {
    static OFF: AtomicU32 = AtomicU32::new(0);
    let windows = app.webview_windows();
    if PID.load(SeqCst) == 0 { if let Some(w) = windows.values().next() { follow(app, w); } }
    let kept = windows.keys().any(|l| stays(l, native::has)); // then nobody has to ask the thread of the windows
    let pages: Vec<(String, bool)> = windows.iter().map(|(l, w)| (l.clone(), kept || w.is_visible().unwrap_or(true))).collect();
    if state::is_closing() || !DOOR.may_end(Instant::now(), &pages) { return OFF.store(0, SeqCst); }
    let _open = Open(&DOOR);
    // An answer that is on its way holds the environment of its page.
    if protocol::busy() && OFF.fetch_add(1, SeqCst) < PUT_OFF { return; }
    OFF.store(0, SeqCst);
    end(app);
}
/// However it goes on, the door is open again after it.
struct Open<'a>(&'a Door);
impl Drop for Open<'_> { fn drop(&mut self) { self.0.ended(); } }

fn end(app: &AppHandle) {
    let pid = PID.load(SeqCst);
    // One that came up since, past the door, stays.
    for w in app.webview_windows().into_values() { if !w.is_visible().unwrap_or(false) { let _ = w.destroy(); } }
    let until = Instant::now() + GOES;
    while !app.webview_windows().is_empty() && Instant::now() < until { std::thread::sleep(Duration::from_millis(10)); }
    // A page that is wanted now gets a new browser, and not the one that is just going.
    crate::light::soon();
    if pid != 0 && app.webview_windows().is_empty() && !gone(pid, GOES) { log("the browser is still there although its last page is gone"); }
}

/// Has this process ended, at the latest after `limit`?
fn gone(pid: u32, limit: Duration) -> bool {
    let Ok(p) = (unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) }) else { return true };
    let late = unsafe { WaitForSingleObject(p, limit.as_millis() as u32) } == WAIT_TIMEOUT;
    let _ = unsafe { CloseHandle(p) };
    !late
}

// ---------- when it ends by itself ----------
/// The process behind the pages of now; 0: not known.
static PID: AtomicU32 = AtomicU32::new(0);

/// Asks a page for the process behind it, and hears of its end. Of each browser once.
pub fn follow(app: &AppHandle, w: &WebviewWindow) {
    let app = app.clone();
    let _ = w.with_webview(move |v| {
        let mut pid = 0;
        let said = unsafe { v.controller().CoreWebView2().and_then(|core| core.BrowserProcessId(&mut pid)) };
        if said.is_err() || pid == 0 || PID.swap(pid, SeqCst) == pid { return; }
        crate::background::aside(move || guard(|| {
            vt_win::taskbar::wait_for_exit(pid);
            let newest = PID.compare_exchange(pid, 0, SeqCst, SeqCst).is_ok();
            if fell(newest, app.webview_windows().len()) { revive::ended(&app); }
        }));
    });
}
/// Pages without their browser. When the last one went first it was meant to end, and the pages of a newer one are well.
fn fell(newest: bool, pages: usize) -> bool { newest && pages > 0 }

// ---------- a quick first opening ----------
/// One at a time. True: it was done.
struct Once(AtomicBool);
impl Once {
    fn run(&self, work: impl FnOnce()) -> bool {
        if self.0.swap(true, SeqCst) { return false; }
        guard(work);
        self.0.store(false, SeqCst);
        true
    }
}

/// Somebody is about to open a panel: the browser starts now, with a hidden page for it. Shows nothing, waits for nothing, and may be called
/// as often as one likes. For Alt + Space `windows_ui::toggle_search` does it at key down, with the page of the search itself.
pub fn warm(app: &AppHandle) {
    static ONE: Once = Once(AtomicBool::new(false));
    let app = app.clone();
    crate::background::aside(move || ONE.run(|| if let Err(e) = windows_ui::ready(&app, "panel") { log(&e); }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{atomic::AtomicUsize, mpsc::channel, Arc};

    fn pages(all: &[(&str, bool)]) -> Vec<(String, bool)> { all.iter().map(|p| (p.0.to_string(), p.1)).collect() }
    /// The door after a look at these pages at `t`.
    fn looked(all: &[(&str, bool)], t: Instant) -> Door {
        let d = Door::new();
        assert!(!d.may_end(t, &pages(all)), "they are new");
        assert!(!d.may_end(t, &pages(all)), "it was in use until now");
        d
    }

    #[test]
    fn it_ends_two_minutes_after_the_last_page_was_seen() {
        let (t, s) = (Instant::now(), Duration::from_secs);
        let hidden = [("panel", false), ("search", false)];
        let d = looked(&hidden, t);
        assert!(!d.may_end(t + s(119), &pages(&hidden)));
        assert!(!d.may_end(t + s(119), &pages(&[("panel", true), ("search", false)])), "one is seen");
        // It was closed some time after that look, nobody knows when.
        assert!(!d.may_end(t + s(134), &pages(&hidden)) && !d.may_end(t + s(253), &pages(&hidden)));
        assert!(d.may_end(t + s(254), &pages(&hidden)));
        assert!(!d.may_end(t + s(400), &pages(&hidden)), "once");
        d.ended();
        assert!(!d.may_end(t + s(900), &[]), "there is nothing to end");
    }

    #[test]
    fn a_page_that_is_made_or_new_or_used_keeps_it() {
        let (t, s) = (Instant::now(), Duration::from_secs);
        let hidden = [("panel", false)];
        let d = looked(&hidden, t);
        let making = d.enter(s(1));
        assert!(!d.may_end(t + s(500), &pages(&hidden)), "a page is being made");
        drop(making);
        assert!(!d.may_end(t + s(501), &pages(&hidden)) && !d.may_end(t + s(620), &pages(&hidden)) && d.may_end(t + s(621), &pages(&hidden)));
        let d = looked(&hidden, t);
        assert!(!d.may_end(t + s(200), &pages(&[("panel", false), ("shot", false)])), "one that nobody has seen before");
        let d = looked(&hidden, t);
        lock(&d.state).used = Some(t + s(100)); // `touch`, later
        assert!(!d.may_end(t + s(219), &pages(&hidden)) && d.may_end(t + s(220), &pages(&hidden)));
    }

    #[test]
    fn what_is_not_drawn_here_yet_and_open_windows_keep_it() {
        let all = |_: &str| true;
        assert!(stays("dock", |_| false) && !stays("dock", all) && !stays("desktop", all), "the old desktop, opened to edit, is a page like any other");
        assert!(stays("finder-2", all) && stays("small-copy-1", all) && stays("chooser-3", all), "a program waits for that one, also while it is minimised");
        for l in ["panel", "search", "launchpad", "settings", "mission", "mission-2", "tile", "alert", "shot"] { assert!(!stays(l, |_| false), "{l}"); }
    }

    #[test]
    fn a_page_wanted_while_it_ends_waits_and_comes() {
        let t = Instant::now();
        let hidden = [("panel", false)];
        let d = Arc::new(looked(&hidden, t));
        assert!(d.may_end(t + REST, &pages(&hidden)));
        let (tx, rx) = channel();
        let theirs = d.clone();
        let opens = std::thread::spawn(move || {
            let _page = theirs.enter(Duration::from_secs(20));
            tx.send(Instant::now()).unwrap();
        });
        assert!(rx.recv_timeout(Duration::from_millis(80)).is_err(), "not while the old one goes");
        let gone = Instant::now();
        drop(Open(&d));
        assert!(rx.recv_timeout(Duration::from_secs(10)).unwrap() >= gone);
        opens.join().unwrap();
        assert!(!d.may_end(t + REST, &pages(&hidden)), "and it has its two minutes");
        // One that hangs while it ends: the page comes all the same.
        lock(&d.state).ending = true;
        let asked = Instant::now();
        let _page = d.enter(Duration::from_millis(50));
        assert!(asked.elapsed() >= Duration::from_millis(50));
    }

    #[test]
    fn warm_twice_makes_one_page() {
        let (once, made, (tx, rx)) = (Arc::new(Once(AtomicBool::new(false))), Arc::new(AtomicUsize::new(0)), channel::<()>());
        let (o, m) = (once.clone(), made.clone());
        let (began, begins) = channel();
        let first = std::thread::spawn(move || o.run(|| { m.fetch_add(1, SeqCst); began.send(()).unwrap(); let _ = rx.recv(); }));
        begins.recv().unwrap();
        for _ in 0..5 { assert!(!once.run(|| { made.fetch_add(1, SeqCst); }), "one is on its way"); }
        drop(tx);
        assert!(first.join().unwrap());
        assert_eq!(made.load(SeqCst), 1);
        assert!(once.run(|| panic!("a test")) && once.run(|| { made.fetch_add(1, SeqCst); }), "a failure does not keep it shut");
    }

    #[test]
    fn only_a_browser_that_leaves_pages_behind_has_fallen() {
        assert!(fell(true, 3) && !fell(true, 0) && !fell(false, 3));
    }

    #[test]
    fn the_end_of_a_process_is_seen_and_not_waited_for_too_long() {
        assert!(!gone(std::process::id(), Duration::from_millis(30)));
        let mut child = std::process::Command::new("cmd").args(["/c", "exit"]).spawn().unwrap();
        child.wait().unwrap();
        assert!(gone(child.id(), Duration::from_secs(5)));
    }

    /// With a real browser, in a folder of its own and never on the screen. By hand: `cargo test -p mac_into_pc the_real_browser -- --ignored`.
    #[test]
    #[ignore = "starts WebView2"]
    fn the_real_browser_ends_with_its_last_page_and_comes_again() {
        use tauri::{RunEvent, WebviewUrl, WebviewWindowBuilder};
        let dir = std::env::temp_dir().join(format!("mac_into_pc-browser-{}", std::process::id()));
        let app = tauri::Builder::default().any_thread().build(crate::context()).unwrap();
        let (handle, folder, (tx, rx)) = (app.handle().clone(), dir.clone(), channel());
        std::thread::spawn(move || {
            let turn = || -> Result<Duration, String> {
                let page = |l: &str| WebviewWindowBuilder::new(&handle, l, WebviewUrl::App("search.html".into())).visible(false).focused(false).skip_taskbar(true)
                    .data_directory(folder.clone()).additional_browser_args(windows_ui::BROWSER).build().map_err(|e| e.to_string());
                let (a, _b) = (page("search")?, page("panel")?);
                let (said, pid) = channel();
                a.with_webview(move |v| { let mut p = 0; let _ = unsafe { v.controller().CoreWebView2().and_then(|c| c.BrowserProcessId(&mut p)) }; let _ = said.send(p); }).map_err(|e| e.to_string())?;
                let pid = pid.recv_timeout(Duration::from_secs(20)).ok().filter(|p| *p != 0).ok_or("no process")?;
                std::thread::sleep(Duration::from_secs(2));
                for w in handle.webview_windows().into_values() { let _ = w.destroy(); }
                let began = Instant::now();
                while !handle.webview_windows().is_empty() && began.elapsed() < GOES { std::thread::sleep(Duration::from_millis(5)); }
                if gone(pid, Duration::from_secs(20)) { Ok(began.elapsed()) } else { Err(format!("process {pid} is still there")) }
            };
            let _ = tx.send([turn(), turn(), turn()]); // each makes its pages right after the last browser went
            handle.exit(0);
        });
        app.run_return(|_, e| if let RunEvent::ExitRequested { code: None, api, .. } = e { api.prevent_exit(); });
        let took = rx.try_recv().unwrap();
        let _ = std::fs::remove_dir_all(dir);
        println!("the browser ended after {took:?}");
        assert!(took.iter().all(Result::is_ok), "{took:?}");
    }
}
