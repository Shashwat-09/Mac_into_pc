//! Win+E and folders opened by other programs come in our Finder, while the setting `folders` is on.
//! Which Explorer windows it takes, and in what order, is in vt_win::folders.
use crate::lights::Switch;
use crate::state::{helper, lock, log, plain, AppState};
use crate::{finder, settings, windows_ui};
use std::sync::{atomic::{AtomicUsize, Ordering::SeqCst}, mpsc, Arc, Mutex, Once, Weak};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, WebviewWindow};
use vt_win::folders::{self, Desk, End, Folders, Look, View};
use windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::GetForegroundWindow};

/// `live` ends with the switch: a window that is being taken over at that moment stays in Explorer.
struct On { _heard: Folders, _live: Arc<()> }
static FOLDERS: Mutex<Switch<On>> = Mutex::new(Switch::new());

/// Never in a safe run: there nothing on the desktop may change.
pub fn start(app: &AppHandle) {
    if app.state::<AppState>().safe { return; }
    let handle = app.clone();
    crate::native::hear(app, "settings-changed", move |_| later(&handle));
    later(app);
}

/// Not on the thread that tells. The setting is read under the lock, so the last change wins.
fn later(app: &AppHandle) {
    let app = app.clone();
    crate::background::aside(move || {
        let mut switch = lock(&FOLDERS);
        let (on, finder) = { let st = app.state::<AppState>(); let s = lock(&st.settings); (s.folders, s.finder) };
        static FIRST: Once = Once::new();
        FIRST.call_once(folders::restore); // what a run that ended badly left behind, whatever the setting is now. Also for dialogs.rs, which comes after this
        // A window waits unseen until it is clear who opens its folder. If we die in that moment, the helper shows it again.
        let start = || {
            if !helper(&app) { return Err("Folders open in File Explorer: the safety helper did not start.".into()); }
            let live = Arc::new(());
            let (app, weak) = (app.clone(), Arc::downgrade(&live));
            Ok(On { _heard: folders::start(move |hwnd| heard(&app, hwnd, &weak))?, _live: live })
        };
        match switch.set(on && finder, start) {
            Ok(()) if on && !finder => settings::idles(&app, &["folders"], "Folders open in File Explorer while the Finder is off."),
            Ok(()) => settings::runs(&app, &["folders"]),
            Err(e) => { log(&e); settings::refused(&app, &["folders"], e); }
        }
        drop(switch);
        crate::dialogs::later(&app); // it hears of new windows on the thread of this one, when there is one
    });
}

pub fn stop() {
    lock(&FOLDERS).close();
    folders::restore();
}

// ---------- a new window of Explorer ----------
/// More at once are somebody's intention, or Explorer hangs.
const MOST: usize = 16;
static BUSY: AtomicUsize = AtomicUsize::new(0);
struct Busy;
impl Busy {
    fn new() -> Option<Busy> { let one = Busy; if BUSY.fetch_add(1, SeqCst) < MOST { Some(one) } else { None } }
}
impl Drop for Busy { fn drop(&mut self) { BUSY.fetch_sub(1, SeqCst); } }

fn heard(app: &AppHandle, hwnd: i64, live: &Weak<()>) {
    let Some(busy) = Busy::new() else { return folders::lift(hwnd) };
    let mut window = Window { app: app.clone(), hwnd, live: live.clone(), came: Instant::now(), ours: None, unread: false };
    let looks = crate::background::aside(move || {
        let _busy = busy;
        match folders::take_over(&mut window) {
            End::NotOpened(e) => log(&format!("a folder stays in File Explorer: {e}")),
            End::Left if window.unread => log("a folder stays in File Explorer: it did not say in time what it shows"),
            _ => {}
        }
    });
    if !looks { folders::lift(hwnd); } // it waits unseen for our answer
}

/// Explorer answers in a few milliseconds, or it hangs, or its folder is on a dead share. Shorter than the veil lasts, so that `hold` is in time.
const ANSWER: Duration = Duration::from_millis(1500);

/// Ours may take this long, then it has not opened. When it comes after all, both are there.
const OPENING: Duration = Duration::from_secs(4);

/// `ours`: the Finder window that takes the place. `unread`: the last look did not show what is in it.
struct Window { app: AppHandle, hwnd: i64, live: Weak<()>, came: Instant, ours: Option<String>, unread: bool }
impl Desk for Window {
    fn look(&mut self) -> Option<Look> {
        self.unread = false;
        self.live.upgrade()?;
        let hwnd = self.hwnd;
        // One that does not answer is slow or hangs: `take_over` knows how long to wait for it.
        let look = in_time(ANSWER, move || {
            let view = vt_files::explorer_view(hwnd).map(|v| View { shows: v.shows, is_dir: v.is_dir, chosen: v.chosen, chosen_file: v.chosen_file, picked: v.picked, editing: v.editing, filled: v.filled, tabs: v.tabs });
            folders::is_explorer(hwnd).then(|| Look { view, dialog: folders::has_dialog(hwnd) })
        }).unwrap_or_else(|| folders::is_explorer(hwnd).then(|| Look { view: None, dialog: folders::has_dialog(hwnd) }));
        self.unread = look.as_ref().is_some_and(|l| l.view.is_none() && !l.dialog);
        look
    }
    fn open(&mut self, path: &str) -> Result<(), String> {
        self.live.upgrade().ok_or("Mac_into_pc no longer takes folders over.")?;
        let (app, path) = (self.app.clone(), path.to_string());
        in_time(OPENING, move || finder::open(&app, Some(&path))).unwrap_or_else(|| Err("The Finder does not answer.".into()))?;
        self.ours = last(&self.app).map(|(label, _)| label);
        // Before theirs closes: else Windows gives the front to whatever is behind it.
        if in_front() == self.hwnd { to_front(&self.app); }
        Ok(())
    }
    fn close(&mut self) -> bool {
        let there = self.ours.as_ref().is_some_and(|l| self.app.get_webview_window(l).is_some());
        // The last look is a few milliseconds old: a tab may have come since.
        there && self.live.upgrade().is_some() && vt_files::explorer::is_at_rest(HWND(self.hwnd as isize as *mut _)) && folders::close(self.hwnd)
    }
    fn lift(&mut self) { folders::lift(self.hwnd); }
    fn hold(&mut self) { folders::hold(self.hwnd); }
    fn now(&self) -> Duration { self.came.elapsed() }
    fn rest(&mut self) { std::thread::sleep(Duration::from_millis(30)); }
}

/// None when there is no answer in time, or it failed. The thread then ends by itself, whenever it can.
fn in_time<T: Send + 'static>(limit: Duration, work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new().name("mac_into_pc folders".into()).spawn(move || { let _ = tx.send(work()); }).ok()?;
    rx.recv_timeout(limit).ok()
}

fn in_front() -> i64 { unsafe { GetForegroundWindow() }.0 as i64 }

/// The Finder window opened last.
fn last(app: &AppHandle) -> Option<(String, WebviewWindow)> { app.webview_windows().into_iter().filter(|(l, _)| number(l).is_some()).max_by_key(|(l, _)| number(l)) }
/// Windows may have left it behind the others: the user was in another program.
fn to_front(app: &AppHandle) {
    if let Some(h) = last(app).and_then(|(_, w)| windows_ui::hwnd(&w)) { vt_win::focus_window(h.0 as i64); }
}
fn number(label: &str) -> Option<u32> { label.strip_prefix("finder-")?.parse().ok() }

/// Call this right before starting Explorer for somebody who wants Explorer itself: its next window stays.
pub fn by_name() { folders::by_name(); }

// ---------- Win+E ----------
/// Win+E. Runs on a thread of its own.
pub fn win_e(app: &AppHandle) {
    let app = app.clone();
    let ours = move || {
        if !lock(&app.state::<AppState>().settings).finder { return Err(String::new()); }
        finder::open(&app, None)?;
        to_front(&app);
        Ok(())
    };
    let explorer = || {
        by_name();
        let exe = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into()) + "\\explorer.exe";
        vt_win::launch(&exe, None).map_err(|e| plain(e, "Explorer did not open."))
    };
    if let Err(e) = never_dead(Duration::from_secs(3), ours, explorer) { log(&e); }
}

/// The key was taken from Windows: something has to open. When ours comes later after all, both are there.
fn never_dead(limit: Duration, ours: impl FnOnce() -> Result<(), String> + Send + 'static, explorer: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    match in_time(limit, ours) {
        Some(Ok(())) => return Ok(()),
        Some(Err(e)) => if !e.is_empty() { log(&format!("Win+E goes to File Explorer: {e}")); },
        None => log("Win+E goes to File Explorer: the Finder does not answer."),
    }
    explorer()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn win_e_always_opens_something() {
        let run = |ours: fn() -> Result<(), String>| {
            let mut started = false;
            let end = never_dead(Duration::from_millis(500), ours, || { started = true; Ok(()) });
            (end, started)
        };
        assert_eq!(run(|| Ok(())), (Ok(()), false));
        assert_eq!(run(|| Err("That window did not open. Try again.".into())), (Ok(()), true));
        assert_eq!(run(|| std::panic::resume_unwind(Box::new("failed"))), (Ok(()), true));
        let began = Instant::now();
        assert_eq!(run(|| { std::thread::sleep(Duration::from_secs(5)); Ok(()) }), (Ok(()), true), "ours hangs");
        assert!(began.elapsed() < Duration::from_secs(2));
        assert_eq!(never_dead(Duration::from_secs(5), || Err(String::new()), || Err("Explorer did not open.".into())), Err("Explorer did not open.".into()));
    }

    /// There is no window to close in a test, so this looks at the line.
    #[test]
    fn a_finder_window_that_is_gone_has_not_opened() {
        let open = include_str!("finder.rs").split("pub fn open(").nth(1).unwrap();
        let gone = open.lines().find(|l| l.contains("get_webview_window(window.label()).is_none()")).unwrap();
        assert!(gone.contains("return Err("));
    }

    #[test]
    fn no_more_than_some_at_once_and_a_hung_explorer_is_left() {
        let all: Vec<_> = (0..MOST + 3).map(|_| Busy::new()).collect();
        assert_eq!(all.iter().flatten().count(), MOST);
        drop(all);
        assert_eq!(BUSY.load(SeqCst), 0);
        let (_hold, wait) = mpsc::channel::<()>();
        assert_eq!(in_time(Duration::from_millis(50), move || wait.recv().is_ok()), None);
        assert_eq!(in_time(Duration::from_secs(5), || 7), Some(7));
        assert_eq!((number("finder-12"), number("panel"), number("finder-")), (Some(12), None, None));
    }
}
